//! The only place where the application meets performance measurement.
//!
//! The feature `measurement` is off in every shipped build. Then `Probe` is empty and so are
//! its functions. No call has an effect on the application.
use crate::state::Scope;
use veranda_lib::client::VerandaEvent;
use veranda_lib::local_fleet::YardKey;

#[cfg(feature = "measurement")]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(feature = "measurement")]
use veranda_measurement::{Kind, Run};

/// One read that the user caused. The reply to it carries the same value.
#[derive(Clone, Copy, Default)]
pub struct Request {
    #[cfg(feature = "measurement")]
    number: u64,
}

#[derive(Clone, Default)]
pub struct Probe {
    #[cfg(feature = "measurement")]
    run: Option<Run>,
}

#[cfg(not(feature = "measurement"))]
impl Probe {
    #[inline]
    pub fn from_environment() -> Self {
        Self {}
    }
    #[cfg(feature = "desktop")]
    #[inline]
    pub fn attach(&self, _: &gtk::ApplicationWindow) {}
    #[inline]
    pub fn selection_started(&self, _: &Scope) {}
    #[inline]
    pub fn selection_finished(&self, _: &Scope, _: bool) {}
    #[inline]
    pub fn view_shown(&self, _: u64, _: &(Option<String>, Option<YardKey>)) {}
    #[inline]
    pub fn view_hidden(&self) {}
    #[inline]
    pub fn read_started(&self, _: &Option<String>) -> Request {
        Request {}
    }
    #[inline]
    pub fn read_finished(&self, _: &Option<String>, _: Option<Request>, _: impl Fn() -> bool) {}
    #[inline]
    pub fn read_discarded(&self, _: &Option<String>, _: Option<Request>) {}
    #[inline]
    pub fn event_received(&self, _: &VerandaEvent) {}
    #[inline]
    pub fn event_discarded(&self, _: &Option<String>) {}
    #[inline]
    pub fn write(&self, _: bool) {}
}

#[cfg(feature = "measurement")]
impl Probe {
    pub fn from_environment() -> Self {
        Self {
            run: Run::from_environment(),
        }
    }
    pub fn attach(&self, window: &gtk::ApplicationWindow) {
        if let Some(run) = &self.run {
            run.recorder.attach(window);
        }
    }

    pub fn selection_started(&self, scope: &Scope) {
        if let Some(run) = &self.run {
            run.recorder
                .started(Kind::Selection, (&scope.connection, &scope.yard));
        }
    }
    /// `shown` is false if the window has no fleet to show for the selection yet.
    pub fn selection_finished(&self, scope: &Scope, shown: bool) {
        if let Some(run) = &self.run {
            let scope = (&scope.connection, &scope.yard);
            if shown {
                run.recorder.finished(Kind::Selection, scope);
            } else {
                run.recorder.discarded(Kind::Selection, scope);
            }
        }
    }

    /// The widgets show this selection. The generation tells two selections of it apart.
    pub fn view_shown(
        &self,
        generation: u64,
        (connection, yard): &(Option<String>, Option<YardKey>),
    ) {
        if let Some(run) = &self.run {
            let yard = yard.as_ref().map(|yard| match yard {
                YardKey::Id(id) => (true, id),
                YardKey::Name(name) => (false, name),
            });
            run.recorder.shows((generation, connection, yard));
        }
    }
    /// Something else takes the place of the selection.
    pub fn view_hidden(&self) {
        if let Some(run) = &self.run {
            run.recorder.hides();
        }
    }

    /// A read that the user caused. Only those of the local owner are measured.
    pub fn read_started(&self, connection: &Option<String>) -> Request {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Some(run) = self.run.as_ref().filter(|_| connection.is_none()) {
            run.recorder.started(Kind::LocalRequest, number);
        }
        Request { number }
    }
    /// The window shows this read, which also answers what the owner reported before it.
    /// An automatic read has no request and ends none. `current` is asked afterwards: an
    /// event that arrived meanwhile is not answered.
    pub fn read_finished(
        &self,
        connection: &Option<String>,
        request: Option<Request>,
        current: impl Fn() -> bool,
    ) {
        if let Some(run) = &self.run {
            if let Some(Request { number }) = request {
                run.recorder.finished(Kind::LocalRequest, number);
            }
            run.recorder.finished(Kind::OwnerEvent, connection);
            run.recorder.finished(Kind::Reconnect, connection);
            if !current() {
                self.read_discarded(connection, request);
            }
        }
    }
    pub fn read_discarded(&self, connection: &Option<String>, request: Option<Request>) {
        if let (Some(run), Some(Request { number })) = (&self.run, request) {
            run.recorder.discarded(Kind::LocalRequest, number);
        }
        self.event_discarded(connection);
    }

    /// Called where the worker receives the event from the client. Sessions of single yards
    /// repeat what the session of their owner reports.
    pub fn event_received(&self, event: &VerandaEvent) {
        let Some(run) = self.run.as_ref().filter(|_| event.yard.is_none()) else {
            return;
        };
        let connection = &event.connection_id;
        match event.state.as_str() {
            // The client starts to connect again.
            "reconnecting" => run.recorder.started(Kind::Reconnect, connection),
            // Only an event of the owner carries its name.
            "running" | "stale" if event.message.is_some() => {
                run.recorder.started(Kind::OwnerEvent, connection);
            }
            "stale" | "connected" => {}
            _ => run.recorder.discarded(Kind::Reconnect, connection),
        }
    }
    /// Nothing on screen will show what the owner reported.
    pub fn event_discarded(&self, connection: &Option<String>) {
        if let Some(run) = &self.run {
            run.recorder.discarded(Kind::OwnerEvent, connection);
            run.recorder.discarded(Kind::Reconnect, connection);
        }
    }

    pub fn write(&self, exit_success: bool) {
        if let Some(run) = &self.run {
            run.write(exit_success);
        }
    }
}

#[cfg(all(test, feature = "measurement"))]
mod tests {
    use super::*;

    #[test]
    fn only_events_of_an_owner_start_a_latency_and_each_ends_as_unknown_without_a_frame() {
        let probe = Probe {
            run: Some(Run::new("/unused".into())),
        };
        let event = |state: &str, yard: Option<&str>, message: Option<&str>| VerandaEvent {
            connection_id: Some("remote".into()),
            yard: yard.map(Into::into),
            operation_id: None,
            state: state.into(),
            message: message.map(Into::into),
            error: None,
            follow_ups: vec![],
            answer: None,
            snapshot: None,
        };
        let unknown = || {
            let report = probe.run.as_ref().unwrap().recorder.report(true);
            assert!(report.latencies.is_empty());
            (report.unknown.owner_event, report.unknown.reconnect)
        };
        // A yard's session, the client's own failed read and its successful one.
        probe.event_received(&event("running", Some("default"), Some("incus.lifecycle")));
        probe.event_received(&event("stale", None, None));
        probe.event_received(&event("connected", None, None));
        assert_eq!(unknown(), (0, 0));
        probe.event_received(&event("running", None, Some("incus.lifecycle")));
        assert_eq!(unknown(), (1, 0));
        probe.event_received(&event("reconnecting", None, None));
        probe.event_received(&event("disconnected", None, Some("Connection lost")));
        assert_eq!(unknown(), (1, 1));
        // An event during the read: the frame does not answer it.
        probe.read_finished(&Some("remote".into()), None, || false);
        assert_eq!(unknown(), (1, 1));
    }
}
