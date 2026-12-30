use super::*;
use subyard_veranda::update;
use veranda_lib::install::Failure;
use veranda_lib::update::Offer;

pub(super) struct Updates {
    pub banner: adw::Banner,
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
    pub fn new(menu: gtk::MenuButton) -> Self {
        let check = gio::SimpleAction::new("check", None);
        check.set_enabled(false);
        Self {
            banner: rows::banner(),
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
                view.review_update();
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
