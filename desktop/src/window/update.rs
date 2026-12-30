use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use subyard_veranda::update;
use veranda_lib::install::Failure;
use veranda_lib::update::Offer;
use veranda_lib::update::{Code, Frame};

pub(super) struct Updates {
    pub banner: adw::Banner,
    pub(super) restart: RefCell<Option<String>>,
    pub(super) waiting: Cell<bool>,
    pub(super) locked: Cell<bool>,
    ready: RefCell<Option<(u64, Frame)>>,
    cancel: RefCell<Option<Arc<AtomicBool>>>,
    root: PathBuf,
    menu: gtk::MenuButton,
    check: gio::SimpleAction,
    automatic: gio::SimpleAction,
    offer: RefCell<Option<Offer>>,
}

fn now() -> i64 {
    glib::DateTime::now_utc().unwrap().to_unix()
}

use crate::proxy::proxy;
impl Updates {
    pub fn new(menu: gtk::MenuButton, root: PathBuf) -> Self {
        let check = gio::SimpleAction::new("check", None);
        check.set_enabled(false);
        Self {
            banner: rows::banner(),
            root,
            restart: Default::default(),
            waiting: Cell::new(false),
            locked: Cell::new(false),
            ready: Default::default(),
            cancel: Default::default(),
            menu,
            check,
            automatic: gio::SimpleAction::new_stateful("automatic", None, &true.to_variant()),
            offer: Default::default(),
        }
    }
    fn line(&self, text: &str, button: Option<&str>) {
        rows::set_banner(&self.banner, text);
        self.banner.set_button_label(button);
        reveal(&self.banner, !text.is_empty());
    }
}

impl Window {
    pub(super) fn connect_updates(&self, group: &gio::SimpleActionGroup) {
        let u = &self.updates;
        group.add_action(&u.check);
        group.add_action(&u.automatic);
        u.automatic.set_enabled(false);
        let weak = self.weak.borrow().clone();
        u.automatic.connect_activate(move |action, _| {
            if let Some(view) = weak.upgrade() {
                let enabled = view.state.borrow().update.disabled;
                view.state.borrow_mut().update.disabled = !enabled;
                action.set_state(&enabled.to_variant());
                view.save_state();
                view.check_updates(false);
            }
        });
        let weak = self.weak.borrow().clone();
        u.check.connect_activate(move |_, _| {
            if let Some(view) = weak.upgrade() {
                view.check_updates(true);
            }
        });
        let weak = self.weak.borrow().clone();
        u.banner.connect_button_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                if let Some(cancel) = view.updates.cancel.borrow().as_ref() {
                    cancel.store(true, Ordering::Relaxed);
                } else {
                    view.review_update();
                }
            }
        });
    }

    pub(super) fn start_updates(&self) {
        let u = &self.updates;
        u.menu
            .set_menu_model(Some(&menu::main_menu(self.state.borrow().update.checked)));
        u.check.set_enabled(true);
        u.automatic.set_enabled(self.state_writable.get());
        u.automatic
            .set_state(&(!self.state.borrow().update.disabled).to_variant());
        let pending = self.state.borrow().update.pending.clone();
        if let Some((_, target)) = pending {
            if target == product_version() {
                self.show_toast(&format!("Veranda {target} runs now."), 8);
                self.state.borrow_mut().update.pending = None;
                self.save_state();
            }
        }
        if cfg!(test) {
            return;
        }
        self.check_updates(false);
        let weak = self.weak.borrow().clone();
        glib::timeout_add_seconds_local(3600, move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            view.check_updates(false);
            glib::ControlFlow::Continue
        });
    }

    fn check_updates(&self, manual: bool) {
        let u = &self.updates;
        if self.closing.get() || !u.check.is_enabled() {
            return;
        }
        let mut state = self.state.borrow_mut();
        let prefs = &mut state.update;
        if !manual && (!self.state_writable.get() || !prefs.due(now())) {
            return;
        }
        let skipped = if manual { None } else { prefs.skipped.clone() };
        prefs.attempted = now();
        drop(state);
        self.save_state();
        u.check.set_enabled(false);
        if manual {
            u.line("Checking for Veranda updates…", None);
        }
        let weak = self.weak.borrow().clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || update::check(&proxy, skipped))
                .await
                .unwrap();
            let Some(view) = weak.upgrade().filter(|v| !v.closing.get()) else {
                return;
            };
            let u = &view.updates;
            u.check.set_enabled(true);
            if result.is_ok() {
                view.state.borrow_mut().update.checked = now();
                u.menu.set_menu_model(Some(&menu::main_menu(now())));
                view.save_state();
            }
            match result {
                Ok(Some(offer)) => {
                    u.line(
                        &format!("Veranda {} is available.", offer.version),
                        Some("Review update"),
                    );
                    u.offer.replace(Some(offer));
                }
                Ok(None) if manual => {
                    u.line("", None);
                    view.show_toast("Veranda is up to date.", 5);
                }
                Err(e) if manual => {
                    u.line("", None);
                    view.trouble(match e {
                        Failure::Limited { .. } => "Too many update checks. Try again later.",
                        Failure::NotOriginal(_) => "This is not the original release.",
                        Failure::CannotCheck(_) => "This Veranda cannot check the new release.",
                        _ => "Could not check for updates. Check your connection and try again.",
                    });
                }
                _ => {}
            }
        });
    }

    fn review_update(&self) {
        let binding = self.updates.offer.borrow();
        let Some(offer) = binding.as_ref() else {
            return;
        };
        self.question(&offer.version.to_string(), &offer.notes, offer.size);
    }

    fn question(&self, version: &str, notes: &str, size: u64) {
        let content = gtk::Box::new(Orientation::Vertical, 12);
        let title = rows::heading("title-2");
        title.set_label(&format!("Update to Veranda {version}?"));
        content.append(&title);
        let change = rows::text("");
        change.set_label(&format!(
            "Download {:.1} MB and replace Veranda {}. Veranda closes and opens again.",
            size as f64 / 1e6,
            product_version()
        ));
        content.append(&change);
        let heading = rows::heading("heading");
        heading.set_label("What’s new");
        content.append(&heading);
        let body = rows::text("");
        body.set_label(&visible(notes));
        content.append(&body);
        let (dialog, note, buttons) = operation_bar::noted("Update Veranda", &content, "dim-label");
        let later = gtk::Button::with_label("Later");
        let skip = gtk::Button::with_label("Skip this version");
        let install = gtk::Button::with_label("Download and install");
        install.add_css_class("suggested-action");
        for button in [&later, &skip, &install] {
            buttons.append(button);
            let close = dialog.closer();
            button.connect_clicked(move |_| close());
        }
        let weak = self.weak.borrow().clone();
        install.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.download();
            }
        });
        let version = version.to_string();
        let weak = self.weak.borrow().clone();
        skip.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.state.borrow_mut().update.skipped = Some(version.clone());
                view.save_state();
                view.updates.line("", None);
                view.updates.offer.take();
            }
        });
        if !self.state_writable.get() {
            note.say(operations::NOT_SAVED);
            skip.set_sensitive(false);
            install.set_sensitive(false);
        }
        dialog.present_on(&self.window, &later);
    }
}

impl Window {
    fn download(&self) {
        let u = &self.updates;
        let Some(offer) = u.offer.take() else { return };
        let version = offer.version.to_string();
        let size = offer.size;
        let cancel = Arc::new(AtomicBool::new(false));
        u.cancel.replace(Some(cancel.clone()));
        u.check.set_enabled(false);
        u.line("Downloading Veranda…", Some("Cancel"));
        let weak = self.weak.borrow().clone();
        glib::spawn_future_local(async move {
            let (send, recv) = async_channel::bounded(1);
            let stop = cancel.clone();
            let job = gio::spawn_blocking(move || {
                update::fetch(&proxy, &stop, offer, |n| {
                    let _ = send.try_send(n);
                })
            });
            while let Ok(n) = recv.recv().await {
                let Some(view) = weak.upgrade().filter(|v| !v.closing.get()) else {
                    cancel.store(true, Ordering::Relaxed);
                    return;
                };
                view.updates.line(
                    &format!(
                        "Downloading Veranda {version} · {:.1} of {:.1} MB",
                        n as f64 / 1e6,
                        size as f64 / 1e6
                    ),
                    Some("Cancel"),
                );
            }
            let result = job.await.unwrap();
            let Some(view) = weak.upgrade().filter(|v| !v.closing.get()) else {
                return;
            };
            let u = &view.updates;
            let frame = match result {
                Ok(frame) => frame,
                Err(e) => {
                    view.resume(match e {
                        Failure::Cancelled => "",
                        Failure::NotOriginal(_) => "This is not the original release.",
                        _ => "Download failed. Try again.",
                    });
                    return;
                }
            };
            u.waiting.set(true);
            let drafts = view
                .state
                .borrow()
                .drafts
                .iter()
                .map(|d| match d.field.as_str() {
                    "create:name" => "yard name".into(),
                    "create:preset" => "preset".into(),
                    "remote:destination" => "server".into(),
                    "sync:repository" => "repository".into(),
                    field => field.strip_prefix("setting:").map_or_else(
                        || "profiles".into(),
                        |name| veranda_lib::words::title(name).0,
                    ),
                })
                .collect::<Vec<_>>();
            let kept = if drafts.is_empty() {
                String::new()
            } else {
                format!(" Keeping drafts for {}.", drafts.join(", "))
            };
            u.line(
                &format!("Waiting for operations to finish.{kept}"),
                Some("Cancel"),
            );
            loop {
                glib::timeout_future(Duration::from_millis(if drafts.is_empty() {
                    250
                } else {
                    1600
                }))
                .await;
                if cancel.load(Ordering::Relaxed) || view.closing.get() {
                    view.resume("");
                    return;
                }
                if !view.executing()
                    && !view
                        .operation
                        .borrow()
                        .as_ref()
                        .is_some_and(Operation::busy)
                    && view
                        .flow
                        .borrow()
                        .as_ref()
                        .is_none_or(|f| f.phase == Phase::Done)
                    && view.window.visible_dialog().is_none()
                {
                    break;
                }
            }
            if !view.state_writable.get() {
                view.resume(operations::NOT_SAVED);
                return;
            }
            u.cancel.take();
            u.locked.set(true);
            view.split.set_sensitive(false);
            u.line("Saving your work…", None);
            view.state.borrow_mut().update.pending = Some((product_version().into(), version));
            view.save_state();
            u.ready.replace(Some((view.state_revision.get(), frame)));
        });
    }

    fn resume(&self, message: &str) {
        let u = &self.updates;
        u.cancel.take();
        u.waiting.set(false);
        u.locked.set(false);
        self.split.set_sensitive(true);
        u.check.set_enabled(true);
        u.line("", None);
        if !message.is_empty() {
            self.trouble(message);
        }
        self.render();
    }

    pub(super) fn update_saved(&self, revision: u64, saved: bool) {
        let u = &self.updates;
        if u.ready.borrow().as_ref().is_none_or(|(r, _)| revision < *r) {
            return;
        }
        let (_, frame) = u.ready.take().unwrap();
        if !saved {
            self.state.borrow_mut().update.pending = None;
            self.resume(operations::NOT_SAVED);
            return;
        }
        let view = self.weak.borrow().upgrade().unwrap();
        glib::spawn_future_local(async move {
            let result = view.authorize(Some(frame)).await;
            if result.code == Code::Ok {
                let (_, target) = view.state.borrow().update.pending.clone().unwrap();
                view.updates.restart.replace(Some(target));
                view.closing.set(true);
                view.worker.borrow_mut().close();
            } else {
                view.state.borrow_mut().update.pending = None;
                view.save_state();
                view.resume(&format!(
                    "Could not install Veranda. {} {}",
                    result.installed,
                    visible(&result.detail)
                ));
            }
        });
    }

    async fn authorize(&self, frame: Option<Frame>) -> update::ResultLine {
        self.updates
            .line("Waiting for administrator approval…", None);
        let (send, recv) = async_channel::unbounded();
        let job = gio::spawn_blocking(move || {
            update::install(frame, |name| {
                let _ = send.try_send(name.to_owned());
            })
        });
        while let Ok(stage) = recv.recv().await {
            self.updates.line(
                match stage.as_str() {
                    "verify" => "Checking the download…",
                    "backup" => "Saving the current version…",
                    _ => "Installing Veranda…",
                },
                None,
            );
        }
        job.await.unwrap()
    }

    pub(super) async fn restart(&self, target: String) {
        self.updates
            .line(&format!("Starting Veranda {target}…"), None);
        let root = self.updates.root.clone();
        let started = gio::spawn_blocking(move || update::restart(&target))
            .await
            .unwrap();
        if !started {
            self.trouble(&format!(
                "Could not start Veranda. Your files are in {}.",
                root.display()
            ));
        }
        self.closed.set(true);
        self.window.close();
    }
}
