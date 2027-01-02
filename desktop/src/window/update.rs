use super::*;
use crate::proxy::proxy;
use std::sync::atomic::{AtomicBool, Ordering};
use subyard_veranda::update;
use veranda_lib::install::Failure;
use veranda_lib::update::Offer;
use veranda_lib::update::{Code, Frame};

pub(super) struct Updates {
    pub banner: adw::Banner,
    pub details: gtk::Button,
    pub dismiss: gtk::Button,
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
    can_install: Cell<bool>,
}

fn now() -> i64 {
    glib::DateTime::now_utc().unwrap().to_unix()
}

fn release_link(page: &str) -> gtk::LinkButton {
    gtk::LinkButton::with_label(
        &format!("https://github.com/subyard/veranda/releases/{page}"),
        "Open the release page",
    )
}

fn release_help(view: &Window, message: &str) {
    if !view.updates.waiting.get() && view.state.borrow().update.pending.is_none() {
        view.updates.line("", None);
    }
    let content = gtk::Box::new(Orientation::Vertical, 12);
    let text = rows::text("");
    text.set_label(message);
    content.append(&text);
    let (dialog, _, buttons) = operation_bar::noted("Update Veranda", &content, "dim-label");
    let link = release_link("latest");
    buttons.append(&link);
    dialog.present_on(&view.window, &link);
}

impl Updates {
    pub(super) fn cancel_transfer(&self) {
        if let Some(cancel) = self.cancel.borrow().as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn new(menu: gtk::MenuButton, root: PathBuf) -> Self {
        let check = gio::SimpleAction::new("check", None);
        check.set_enabled(false);
        Self {
            banner: rows::banner(),
            details: icon_button("dialog-information-symbolic", "Show package manager output"),
            dismiss: icon_button("window-close-symbolic", "Dismiss update message"),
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
            can_install: Cell::new(false),
        }
    }
    fn line(&self, text: &str, button: Option<&str>) {
        let (text, detail) = text.split_once('\n').unwrap_or((text, ""));
        self.details
            .set_action_target_value(Some(&detail.to_variant()));
        self.details.set_visible(!detail.is_empty());
        self.dismiss
            .set_visible(button == Some("Try again") && !self.locked.get());
        rows::set_banner(&self.banner, text);
        self.banner.set_button_label(button);
        reveal(&self.banner, !text.is_empty());
    }
}

impl Window {
    pub(super) fn connect_updates(&self, group: &gio::SimpleActionGroup) {
        let u = &self.updates;
        #[cfg(all(test, target_os = "linux"))]
        {
            let weak = self.weak.borrow().clone();
            let starts = weak.clone();
            crate::window_tests::update_examples(
                group,
                move |v, n, s, i| weak.upgrade().unwrap().question(v, n, s, i),
                move |old, target| {
                    let view = starts.upgrade().unwrap();
                    let pending = (old.into(), target.into());
                    view.state.borrow_mut().update.pending = Some(pending);
                    view.start_version(target.into());
                },
            );
        }
        u.details.set_visible(false);
        let output = gio::SimpleAction::new("package-output", Some(glib::VariantTy::STRING));
        let weak = self.weak.borrow().clone();
        output.connect_activate(move |_, value| {
            let Some(view) = weak.upgrade() else { return };
            let content = gtk::Box::new(Orientation::Vertical, 0);
            let text = rows::text("monospace");
            text.set_selectable(true);
            text.set_label(value.unwrap().str().unwrap());
            content.append(&text);
            content.set_focusable(true);
            operation_bar::dialog("Package manager output", &content)
                .0
                .present_on(&view.window, &content);
        });
        group.add_action(&output);
        u.details.set_action_target_value(Some(&"".to_variant()));
        u.details.set_action_name(Some("window.package-output"));
        u.dismiss.set_visible(false);
        let weak = self.weak.borrow().clone();
        u.dismiss.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.updates.line("", None)
            }
        });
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
        u.banner.connect_button_clicked(move |banner| {
            if let Some(view) = weak.upgrade() {
                if view.updates.locked.get() {
                    return;
                }
                let pending = view.state.borrow().update.pending.clone();
                if banner.button_label().as_deref() == Some("Cancel") {
                    view.updates.cancel_transfer();
                } else if let Some((old, target)) = pending {
                    view.recovery(old, target)
                } else if view.updates.offer.borrow().is_some() {
                    view.review_update()
                } else {
                    view.check_updates(true)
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
        if let Some((old, _)) = pending {
            u.check.set_enabled(false);
            let weak = self.weak.borrow().clone();
            glib::spawn_future_local(async move {
                let (packaged, ok) = gio::spawn_blocking(|| {
                    (update::packaged(), update::installed(product_version()))
                })
                .await
                .unwrap();
                if let Some(view) = weak.upgrade() {
                    if !packaged {
                        view.state.borrow_mut().update.pending = None;
                        view.updates.check.set_enabled(true);
                        view.check_updates(false);
                        return;
                    }
                    if ok && old != product_version() {
                        let target = product_version();
                        let note = if view.state.borrow().update.skipped.as_ref() == Some(&old) {
                            format!(" Veranda {old} did not start on this computer.")
                        } else {
                            String::new()
                        };
                        view.show_toast(&format!("Veranda {target} runs now.{note}"), 8);
                        view.state.borrow_mut().update.pending = None;
                        view.save_state();
                        view.updates.check.set_enabled(true);
                    } else {
                        view.interrupted()
                    }
                }
            });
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
        if self.closing.get() || !u.check.is_enabled() || self.window.visible_dialog().is_some() {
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
        let cancel = Arc::new(AtomicBool::new(false));
        u.cancel.replace(Some(cancel.clone()));
        if manual {
            u.offer.take();
            u.line("Checking for Veranda updates…", None);
        }
        let weak = self.weak.borrow().clone();
        let hold = self.window.application().map(|app| app.hold());
        glib::spawn_future_local(async move {
            let _hold = hold;
            let checking = cancel.clone();
            let (result, can_install) = gio::spawn_blocking(move || {
                let found = update::check(&proxy, skipped, &cancel);
                let can_install = matches!(found, Ok(Some(_)))
                    && update::packaged()
                    && update::installed(product_version());
                (found, can_install)
            })
            .await
            .unwrap();
            let Some(view) = weak.upgrade().filter(|v| !v.closing.get()) else {
                return;
            };
            let u = &view.updates;
            if !u
                .cancel
                .borrow()
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &checking))
            {
                return;
            }
            u.check.set_enabled(true);
            u.cancel.take();
            if result.is_ok() {
                view.state.borrow_mut().update.checked = now();
                u.menu.set_menu_model(Some(&menu::main_menu(now())));
                view.save_state();
            }
            if !manual && u.dismiss.is_visible() {
                return;
            }
            match result {
                Ok(Some(offer))
                    if manual
                        || view.state.borrow().update.skipped
                            != Some(offer.version.to_string()) =>
                {
                    u.line(
                        &format!("Veranda {} is available.", offer.version),
                        Some("Review update"),
                    );
                    u.can_install.set(can_install);
                    u.offer.replace(Some(offer));
                }
                Ok(None) if manual => {
                    u.line("", None);
                    view.show_toast("Veranda is up to date.", 5);
                }
                Err(Failure::CannotCheck(_)) if manual => {
                    release_help(&view, "This Veranda cannot check the new release.")
                }
                Err(e) if manual => {
                    u.line(
                        match e {
                            Failure::Limited { .. } => "Too many update checks. Try again later.",
                            Failure::NotOriginal(_) => "This is not the original release.",
                            _ => {
                                "Could not check for updates. Check your connection and try again."
                            }
                        },
                        Some("Try again"),
                    );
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
        self.question(
            &offer.version.to_string(),
            &offer.notes,
            offer.size,
            self.updates.can_install.get(),
        );
    }

    fn question(&self, version: &str, notes: &str, size: u64, can_install: bool) {
        let content = gtk::Box::new(Orientation::Vertical, 12);
        let title = rows::heading("title-2");
        title.set_label(&if can_install {
            format!("Update to Veranda {version}?")
        } else {
            format!("Veranda {version} is available")
        });
        content.append(&title);
        let change = rows::text("");
        change.set_label(&format!(
            "Download {:.1} MB and replace Veranda {}. Veranda closes and opens again.",
            size as f64 / 1e6,
            product_version()
        ));
        if can_install {
            content.append(&change);
        }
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
        for button in [&later, &skip] {
            buttons.append(button);
            let close = dialog.closer();
            button.connect_clicked(move |_| close());
        }
        if can_install {
            buttons.append(&install);
        } else {
            buttons.append(&release_link(&format!("tag/v{version}")));
        }
        let expected = version.to_string();
        let close = dialog.closer();
        let weak = self.weak.borrow().clone();
        install.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                close();
                if view
                    .updates
                    .offer
                    .borrow()
                    .as_ref()
                    .is_some_and(|o| o.version.to_string() == expected)
                {
                    view.download();
                } else {
                    view.check_updates(true)
                }
            }
        });
        let version = version.to_string();
        let weak = self.weak.borrow().clone();
        skip.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.state.borrow_mut().update.skipped = Some(version.clone());
                view.save_state();
                if !view.updates.waiting.get() && view.state.borrow().update.pending.is_none() {
                    view.updates.line("", None);
                }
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
    fn update_busy(&self) -> bool {
        self.executing()
            || self.removing.get()
            || self.shared.borrow().again()
            || self
                .operation
                .borrow()
                .as_ref()
                .is_some_and(Operation::busy)
            || self
                .flow
                .borrow()
                .as_ref()
                .is_some_and(|f| f.phase != Phase::Done)
    }

    fn download(&self) {
        let u = &self.updates;
        let Some(offer) = u.offer.take() else { return };
        let version = offer.version.to_string();
        let size = offer.size;
        let old = self
            .state
            .borrow()
            .update
            .pending
            .as_ref()
            .map(|p| p.0.clone());
        let installed = old.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        u.cancel_transfer();
        u.cancel.replace(Some(cancel.clone()));
        u.check.set_enabled(false);
        u.line("Downloading Veranda…", Some("Cancel"));
        let weak = self.weak.borrow().clone();
        glib::spawn_future_local(async move {
            let (send, recv) = async_channel::bounded(1);
            let stop = cancel.clone();
            let job = gio::spawn_blocking(move || {
                update::fetch(&proxy, &stop, offer, installed, |n| {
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
                Err(Failure::CannotCheck(_)) => {
                    view.resume("");
                    release_help(&view, "This Veranda cannot check the new release.");
                    return;
                }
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
                if view.closing.get() {
                    return;
                }
                if cancel.load(Ordering::Relaxed) {
                    view.resume("");
                    return;
                }
                if !view.update_busy() && view.window.visible_dialog().is_none() {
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
            view.state.borrow_mut().update.pending =
                Some((old.unwrap_or_else(|| product_version().into()), version));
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
        if self.state.borrow().update.pending.is_some() {
            u.check.set_enabled(false);
            if message.is_empty() {
                self.interrupted()
            } else {
                u.line(message, Some("Review"))
            }
        } else {
            u.line(message, (!message.is_empty()).then_some("Try again"))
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
            if view.closing.get() {
                return;
            }
            if result.code == Code::Ok {
                let (_, target) = view.state.borrow().update.pending.clone().unwrap();
                view.start_version(target);
            } else {
                if result.unchanged() {
                    view.state.borrow_mut().update.pending = None;
                    view.save_state();
                }
                if matches!(result.code, Code::NoAgent | Code::CannotCheck) {
                    view.resume("");
                    release_help(&view, &result.reason(false));
                } else {
                    view.resume(&result.reason(false));
                }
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

    fn start_version(&self, target: String) {
        self.updates.restart.replace(Some(target));
        self.closing.set(true);
        self.leave();
        self.worker.borrow_mut().close();
    }

    fn interrupted(&self) {
        self.updates.check.set_enabled(false);
        self.updates
            .line("The update was interrupted.", Some("Review"));
    }

    fn recovery(&self, old: String, target: String) {
        let content = gtk::Box::new(Orientation::Vertical, 12);
        let text = rows::text("");
        text.set_label(&format!("The update to Veranda {target} was interrupted. Restore Veranda {old} or restore it and try the update again."));
        content.append(&text);
        let (dialog, _, buttons) =
            operation_bar::noted("Interrupted update", &content, "dim-label");
        for (label, retry) in [
            (format!("Go back to {old}"), false),
            ("Install again".into(), true),
        ] {
            let button = gtk::Button::with_label(&label);
            buttons.append(&button);
            let close = dialog.closer();
            let weak = self.weak.borrow().clone();
            let old = old.clone();
            let target = target.clone();
            button.connect_clicked(move |_| {
                close();
                let Some(view) = weak.upgrade() else { return };
                if view.update_busy() {
                    view.trouble("Finish the current operation first.");
                    return;
                }
                let old = old.clone();
                let target = target.clone();
                view.updates.waiting.set(true);
                view.updates.locked.set(true);
                view.split.set_sensitive(false);
                view.updates.line("Checking the installed version…", None);
                glib::spawn_future_local(async move {
                    let expected = old.clone();
                    if !gio::spawn_blocking(move || update::installed(&expected))
                        .await
                        .unwrap()
                    {
                        let result = view.authorize(None).await;
                        if result.code != Code::Ok
                            || result.installed != format!("{old} (installed)")
                        {
                            view.resume(&result.reason(true));
                            if matches!(result.code, Code::Backup | Code::NoAgent) {
                                release_help(&view, &result.reason(true));
                            }
                            return;
                        }
                    }
                    if view.closing.get() {
                        return;
                    }
                    if retry {
                        view.updates.line("Checking the release…", None);
                        // Nothing is being changed here, so the window can be closed.
                        view.updates.locked.set(false);
                        let result = gio::spawn_blocking(move || update::again(&proxy, &target))
                            .await
                            .unwrap();
                        if view.closing.get() {
                            return;
                        }
                        view.resume("");
                        if let Ok(offer) = result {
                            view.updates.offer.replace(Some(offer));
                            view.download();
                        } else {
                            view.resume("Could not check the release. Try again.")
                        }
                    } else {
                        view.state.borrow_mut().update.pending = Some((target, old.clone()));
                        view.save_state();
                        view.start_version(old);
                    }
                });
            });
        }
        dialog.present_on(&self.window, &buttons);
    }

    async fn retry_start(&self, reason: &str, button: &str) {
        self.updates.line(reason, Some(button));
        let (send, recv) = async_channel::bounded(1);
        let handler = self.updates.banner.connect_button_clicked(move |_| {
            let _ = send.try_send(());
        });
        let _ = recv.recv().await;
        self.updates.banner.disconnect(handler);
        self.updates.line("", None);
    }

    pub(super) async fn restart(&self, mut target: String) {
        use veranda_lib::{connections::BeforeRestart, download::Version};
        let old = self
            .state
            .borrow()
            .update
            .pending
            .as_ref()
            .unwrap()
            .0
            .clone();
        let copy = loop {
            let root = self.updates.root.clone();
            if let Ok(saved) = gio::spawn_blocking(move || BeforeRestart::copy(root))
                .await
                .unwrap()
            {
                break Arc::new(saved);
            }
            self.retry_start(
                "Could not copy your settings before restarting.",
                "Try again",
            )
            .await;
        };
        loop {
            self.updates
                .line(&format!("Starting Veranda {target}…"), None);
            let wanted = target.clone();
            if gio::spawn_blocking(move || update::restart(&wanted))
                .await
                .unwrap()
            {
                break;
            }
            let mut reason = format!("Veranda {target} does not start on this computer.");
            if Version::parse(&old) >= Version::parse(&target) {
                self.retry_start(&reason, "Try again").await;
                continue;
            }
            loop {
                self.retry_start(&reason, &format!("Go back to {old}"))
                    .await;
                let result = self.authorize(None).await;
                if result.code == Code::Ok && result.installed == format!("{old} (installed)") {
                    break;
                }
                reason = result.reason(true);
                if matches!(result.code, Code::Backup | Code::NoAgent) {
                    release_help(self, &reason);
                }
            }
            loop {
                let root = self.updates.root.clone();
                let (saved, failed, version) = (copy.clone(), target.clone(), old.clone());
                if gio::spawn_blocking(move || {
                    update::restore(&saved, root, &failed, &version).is_ok()
                })
                .await
                .unwrap()
                {
                    break;
                }
                self.retry_start("Could not restore your settings.", "Try again")
                    .await;
            }
            target = old.clone();
        }
        self.closed.set(true);
        self.window.close();
    }
}
