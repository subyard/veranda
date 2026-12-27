//! Latencies from a start inside the application to the painted frame that shows its result.
//!
//! The application names a kind and an opaque scope: `started`, then `finished` once the
//! widgets show the result, or `discarded` if they never will. The next frame that the
//! window paints ends a finished latency. Every other start is reported as unknown.
//! The output holds only numbers and fixed words.
use gtk::{gdk, glib, prelude::*};
use serde::Serialize;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Names the output file. Without it nothing is recorded.
pub const OUTPUT_ENV: &str = "SUBYARD_VERANDA_TRACE";
/// Finished latencies kept in one run; later ones are only counted as unknown.
const MAX_LATENCIES: usize = 8192;
/// Starts that wait at the same time. The oldest gives way and becomes unknown.
const MAX_WAITING: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The user selects another view, which replaces everything that still waits.
    Selection,
    LocalRequest,
    OwnerEvent,
    Reconnect,
}

struct Waiting {
    kind: Kind,
    scope: u64,
    started: Instant,
    /// The widgets show the result; the next painted frame ends the latency.
    finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Latency {
    pub kind: Kind,
    pub micros: u64,
}

/// Starts without a latency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Unknown {
    pub selection: u64,
    pub local_request: u64,
    pub owner_event: u64,
    pub reconnect: u64,
}

impl Unknown {
    fn count(&mut self, kind: Kind) {
        *match kind {
            Kind::Selection => &mut self.selection,
            Kind::LocalRequest => &mut self.local_request,
            Kind::OwnerEvent => &mut self.owner_event,
            Kind::Reconnect => &mut self.reconnect,
        } += 1;
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub exit_success: bool,
    /// `cairo`, `gl`, `vulkan`, `other` or `unknown`.
    pub renderer: &'static str,
    /// `x11`, `wayland`, `other` or `unknown`.
    pub display: &'static str,
    pub latencies: Vec<Latency>,
    pub unknown: Unknown,
}

struct State {
    waiting: Vec<Waiting>,
    latencies: Vec<Latency>,
    unknown: Unknown,
    renderer: &'static str,
    display: &'static str,
    /// The window was unmapped and paints nothing.
    hidden: bool,
    view: Option<u64>,
    clock: Option<glib::SendWeakRef<gdk::FrameClock>>,
}

impl State {
    fn started(&mut self, kind: Kind, scope: u64, now: Instant) {
        if kind == Kind::Selection {
            self.retire(|_| true);
        }
        let repeated = self
            .waiting
            .iter()
            .any(|start| !start.finished && start.kind == kind && start.scope == scope);
        if repeated {
            // The answer to the first start may come before the one to this start.
            self.unknown.count(kind);
            return;
        }
        if self.waiting.len() == MAX_WAITING {
            let oldest = self.waiting.remove(0);
            self.unknown.count(oldest.kind);
        }
        self.waiting.push(Waiting {
            kind,
            scope,
            started: now,
            finished: false,
        });
    }

    fn finished(&mut self, kind: Kind, scope: u64) {
        for start in &mut self.waiting {
            start.finished |= start.kind == kind && start.scope == scope;
        }
        if self.hidden {
            self.retire(|start| start.finished);
        }
    }

    fn retire(&mut self, which: impl Fn(&Waiting) -> bool) {
        let unknown = &mut self.unknown;
        self.waiting.retain(|start| {
            let retired = which(start);
            if retired {
                unknown.count(start.kind);
            }
            !retired
        });
    }

    fn painted(&mut self, now: Instant) {
        let (latencies, unknown) = (&mut self.latencies, &mut self.unknown);
        self.waiting.retain(|start| {
            if start.finished {
                if latencies.len() < MAX_LATENCIES {
                    let elapsed = now.saturating_duration_since(start.started);
                    latencies.push(Latency {
                        kind: start.kind,
                        micros: elapsed.as_micros().try_into().unwrap_or(u64::MAX),
                    });
                } else {
                    unknown.count(start.kind);
                }
            }
            !start.finished
        });
    }
}

/// One run of the application. Clones share it, and any thread may start a latency.
#[derive(Clone)]
pub struct Recorder(Arc<Mutex<State>>);

impl Default for Recorder {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            waiting: Vec::with_capacity(MAX_WAITING),
            latencies: vec![],
            unknown: Unknown::default(),
            renderer: "unknown",
            display: "unknown",
            hidden: false,
            view: None,
            clock: None,
        })))
    }
}

/// Only equality of scopes matters, so nothing of them is kept.
fn opaque(scope: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    scope.hash(&mut hasher);
    hasher.finish()
}

impl Recorder {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn started(&self, kind: Kind, scope: impl Hash) {
        let now = Instant::now();
        self.state().started(kind, opaque(scope), now);
    }

    /// Call it from the GTK thread, in the same turn that changed the widgets.
    pub fn finished(&self, kind: Kind, scope: impl Hash) {
        let mut state = self.state();
        state.finished(kind, opaque(scope));
        let waits = state.waiting.iter().any(|start| start.finished);
        // A weak reference may only be used on the thread of its object.
        if waits && gtk::is_initialized_main_thread() {
            if let Some(clock) = state.clock.as_ref().and_then(|clock| clock.upgrade()) {
                // Without a visible change GTK would paint no frame.
                clock.request_phase(gdk::FrameClockPhase::PAINT);
            }
        }
    }

    pub fn discarded(&self, kind: Kind, scope: impl Hash) {
        let scope = opaque(scope);
        self.state()
            .retire(|start| start.kind == kind && start.scope == scope);
    }

    /// Call it whenever the widgets are filled. If that is another view than before, everything
    /// that waited for the previous one is lost, except the selection that causes it.
    pub fn shows(&self, view: impl Hash) {
        let view = Some(opaque(view));
        let mut state = self.state();
        if state.view != view {
            state.view = view;
            state.retire(|start| start.finished || start.kind != Kind::Selection);
        }
    }

    /// The view was covered before its next frame.
    pub fn hides(&self) {
        self.state().retire(|_| true);
    }

    /// Watches the frames of a window that is not shown yet.
    pub fn attach(&self, window: &impl IsA<gtk::Window>) {
        let window = window.upcast_ref::<gtk::Window>();
        let recorder = self.clone();
        window.connect_realize(move |window| {
            recorder.natives(window);
            if let Some(clock) = window.frame_clock() {
                recorder.state().clock = Some(clock.downgrade().into());
                let recorder = recorder.clone();
                clock.connect_after_paint(move |_| {
                    let now = Instant::now();
                    recorder.state().painted(now);
                });
            }
        });
        // A hidden window paints nothing, so what waits for its next frame is lost.
        let recorder = self.clone();
        window.connect_unmap(move |_| {
            let mut state = recorder.state();
            state.hidden = true;
            state.retire(|start| start.finished);
        });
        let recorder = self.clone();
        window.connect_map(move |_| recorder.state().hidden = false);
    }

    fn natives(&self, window: &gtk::Window) {
        let mut state = self.state();
        if let Some(renderer) = window.renderer() {
            state.renderer = match renderer.type_().name() {
                "GskCairoRenderer" => "cairo",
                "GskGLRenderer" | "GskNglRenderer" => "gl",
                "GskVulkanRenderer" => "vulkan",
                _ => "other",
            };
        }
        if let Some(surface) = window.surface() {
            state.display = match surface.type_().name() {
                "GdkX11Toplevel" => "x11",
                "GdkWaylandToplevel" => "wayland",
                _ => "other",
            };
        }
    }

    /// What the run measured so far. Starts that still wait count as unknown.
    pub fn report(&self, exit_success: bool) -> Report {
        let state = self.state();
        let mut unknown = state.unknown;
        for start in &state.waiting {
            unknown.count(start.kind);
        }
        Report {
            schema_version: 1,
            exit_success,
            renderer: state.renderer,
            display: state.display,
            latencies: state.latencies.clone(),
            unknown,
        }
    }
}

/// A recorder and the new private file for its report.
#[derive(Clone)]
pub struct Run {
    pub recorder: Recorder,
    output: PathBuf,
}

impl Run {
    pub fn from_environment() -> Option<Self> {
        std::env::var_os(OUTPUT_ENV).map(Self::new)
    }

    pub fn new(output: OsString) -> Self {
        Self {
            recorder: Recorder::default(),
            output: output.into(),
        }
    }

    /// Writes the report after the application has ended. A failure is only announced.
    pub fn write(&self, exit_success: bool) {
        if self.try_write(exit_success).is_err() {
            // `eprintln!` would panic without a writable stderr and change the exit status.
            let _ = writeln!(io::stderr(), "Veranda trace: UNKNOWN");
        }
    }

    fn try_write(&self, exit_success: bool) -> io::Result<()> {
        if !self.output.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let report = serde_json::to_vec(&self.recorder.report(exit_success))?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&self.output)?.write_all(&report)
    }
}

#[cfg(test)]
mod tests;
