//! Keep the accessible objects of a service, its checks and each tool across reads.
use super::action::Sender;
use super::rows::{self, boxed, row, Row, Rows};
use super::*;
use subyard_veranda::apps::{self, Answer};
use subyard_veranda::status::Icon;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Controls {
    Earlier,
    ReadOnly,
    Open,
}

struct Fix {
    button: gtk::Button,
    action: Rc<RefCell<Option<apps::Action>>>,
}
impl Fix {
    fn new(sender: &Sender) -> Self {
        let button = gtk::Button::builder().valign(gtk::Align::Center).build();
        let action = Rc::new(RefCell::new(None::<apps::Action>));
        let current = action.clone();
        let send = sender.clone();
        button.connect_clicked(move |_| {
            let action = current.borrow().clone();
            if let Some(action) = action {
                send.send(Action::App(Box::new(action)));
            }
        });
        Self { button, action }
    }
    fn set(&self, name: &str, fix: Option<&apps::Button>, controls: Controls) {
        self.button.set_visible(fix.is_some());
        self.action.replace(fix.map(|b| b.action.clone()));
        if let Some(b) = fix {
            rows::name_button(&self.button, &b.label);
            if matches!(
                b.label.as_str(),
                "Repair" | "Turn off" | "Connect" | "Remove…"
            ) {
                let does = b.label.trim_end_matches('…');
                set_name(&self.button, &format!("{does} {name}"));
            }
            self.button.set_sensitive(match controls {
                Controls::Earlier => false,
                Controls::ReadOnly => !b.action.changes(),
                Controls::Open => true,
            });
        }
    }
}

// Keep a slot before the switch even when the action is below the text.
struct RowFix {
    /// The second one is for another place that the problem can have.
    fixes: [Fix; 2],
    beside: gtk::Box,
    below: gtk::Box,
    line: gtk::ListBoxRow,
}
impl RowFix {
    fn new(sender: &Sender, list: &gtk::ListBox, row: &adw::ActionRow) -> Self {
        let beside = gtk::Box::new(Orientation::Horizontal, 0);
        row.add_suffix(&beside);
        let fixes = [Fix::new(sender), Fix::new(sender)];
        beside.set_spacing(6);
        for fix in &fixes {
            beside.append(&fix.button);
        }
        let (buttons, _) = bottom::buttons(6, true);
        buttons.set_margin_end(12);
        buttons.set_margin_top(6);
        buttons.set_margin_bottom(6);
        let line = gtk::ListBoxRow::builder()
            .child(&buttons)
            .activatable(false)
            .focusable(false)
            .build();
        list.append(&line);
        Self {
            fixes,
            beside,
            below: buttons,
            line,
        }
    }
    fn set(
        &self,
        name: &str,
        actions: [Option<&apps::Button>; 2],
        controls: Controls,
        narrow: bool,
    ) {
        let (from, to) = if narrow {
            (&self.beside, &self.below)
        } else {
            (&self.below, &self.beside)
        };
        for (fix, action) in self.fixes.iter().zip(actions) {
            fix.set(name, action, controls);
        }
        // Hiding a place takes the focus away, and a hidden place takes none.
        let mut buttons = self.fixes.iter().map(|fix| &fix.button);
        let focus = buttons.find(|button| button.is_ancestor(from) && button.has_focus());
        let shown = actions.iter().any(Option::is_some);
        self.line.set_visible(narrow && shown);
        self.beside.set_visible(!narrow && shown);
        for Fix { button, .. } in &self.fixes {
            if button.is_ancestor(from) {
                from.remove(button);
                to.append(button);
            }
        }
        if let Some(button) = focus {
            button.grab_focus();
        }
    }
}

pub(super) struct SwitchLine {
    line: adw::ActionRow,
    toggle: gtk::Switch,
    change: Rc<RefCell<Option<apps::Switch>>>,
    off: Fix,
}
impl Row for SwitchLine {
    fn root(&self) -> &gtk::Widget {
        self.line.upcast_ref()
    }
}
impl SwitchLine {
    pub fn new(sender: &Sender, line: adw::ActionRow) -> Self {
        let toggle = gtk::Switch::builder().valign(gtk::Align::Center).build();
        let change = Rc::new(RefCell::new(None::<apps::Switch>));
        let current = change.clone();
        let send = sender.clone();
        toggle.connect_state_set(move |toggle, value| {
            let change = current.borrow().clone();
            if let Some(apps::Switch {
                on: Some(on),
                change: Ok(plan),
            }) = change
            {
                if value != on {
                    // GTK publishes the requested accessible state after state-set returns.
                    // Restore the slider and its checked state together after that, using
                    // the latest confirmed position even if a read arrived meanwhile.
                    let toggle = toggle.downgrade();
                    glib::idle_add_local_once(move || {
                        if let Some(toggle) = toggle.upgrade() {
                            toggle.set_active(toggle.state());
                        }
                    });
                    send.send(Action::App(Box::new(apps::Action::Plan(plan))));
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        line.add_suffix(&toggle);
        let off = Fix::new(sender);
        line.add_suffix(&off.button);
        Self {
            line,
            toggle,
            change,
            off,
        }
    }
    pub fn set(&self, name: &str, text: &str, change: Option<&apps::Switch>, controls: Controls) {
        set_row(&self.line, name, text);
        self.change.take();
        let on = change.and_then(|c| c.on);
        self.toggle.set_visible(on.is_some());
        let off = change
            .filter(|c| c.on.is_none())
            .and_then(|c| c.change.as_ref().ok())
            .map(|plan| apps::Button {
                label: "Turn off".into(),
                action: apps::Action::Plan(plan.clone()),
            });
        self.off.set(name, off.as_ref(), controls);
        if let (Some(active), Some(change)) = (on, change) {
            // A switch tells of a press only after it has moved. Setting it ends the movement and the press.
            if self.toggle.is_active() != active || self.toggle.state() != active {
                self.toggle.set_active(active);
                self.toggle.set_state(active);
            }
            let verb = if active { "Turn off" } else { "Turn on" };
            set_name(&self.toggle, &format!("{verb} {name}"));
            self.toggle
                .set_sensitive(controls == Controls::Open && change.change.is_ok());
            let why = change.change.as_ref().err().map(String::as_str);
            set_tooltip(&self.toggle, why);
            rows::describe(&self.toggle, why.unwrap_or_default());
            self.change.replace(Some(change.clone()));
        }
    }
}
/// What an app can do besides its main button.
struct More {
    button: gtk::MenuButton,
    shown: Rc<RefCell<Vec<apps::Button>>>,
    actions: gtk::gio::SimpleActionGroup,
}
impl More {
    fn new(sender: &Sender) -> Self {
        let button = gtk::MenuButton::builder()
            .icon_name("veranda-more-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let shown = Rc::new(RefCell::new(Vec::<apps::Button>::new()));
        let actions = gtk::gio::SimpleActionGroup::new();
        for place in 0..2 {
            let action = gtk::gio::SimpleAction::new(&format!("do-{place}"), None);
            let (shown, send) = (shown.clone(), sender.clone());
            action.connect_activate(move |_, _| {
                let wanted = shown.borrow().get(place).map(|one| one.action.clone());
                if let Some(wanted) = wanted {
                    send.send(Action::App(Box::new(wanted)));
                }
            });
            actions.add_action(&action);
        }
        button.insert_action_group("app", Some(&actions));
        Self {
            button,
            shown,
            actions,
        }
    }
    fn set(&self, name: &str, entries: &[apps::Button], controls: Controls) {
        self.button.set_visible(!entries.is_empty());
        set_name(&self.button, &format!("More for {name}"));
        for (place, entry) in entries.iter().enumerate() {
            let open = match controls {
                Controls::Earlier => false,
                Controls::ReadOnly => !entry.action.changes(),
                Controls::Open => true,
            };
            let action = self.actions.lookup_action(&format!("do-{place}"));
            if let Some(action) = action.and_downcast::<gtk::gio::SimpleAction>() {
                action.set_enabled(open);
            }
        }
        let same = self.shown.borrow().as_slice() == entries;
        if !same {
            let menu = gtk::gio::Menu::new();
            for (place, entry) in entries.iter().enumerate() {
                menu.append(Some(&entry.label), Some(&format!("app.do-{place}")));
            }
            self.button.set_menu_model(Some(&menu));
            self.shown.replace(entries.to_vec());
        }
    }
}

/// A computer that the yard lets in.
pub(super) struct PersonLine {
    line: adw::ActionRow,
    remove: Fix,
}
impl Row for PersonLine {
    fn root(&self) -> &gtk::Widget {
        self.line.upcast_ref()
    }
}
impl PersonLine {
    pub fn new(sender: &Sender) -> Self {
        let line = row();
        let remove = Fix::new(sender);
        line.add_suffix(&remove.button);
        Self { line, remove }
    }
    pub fn set(&self, person: &apps::Person, controls: Controls) {
        set_row(&self.line, &person.name, &person.text);
        let remove = person.remove.as_ref().ok().map(|plan| apps::Button {
            label: "Remove…".into(),
            action: apps::Action::Plan(plan.clone()),
        });
        self.remove.set(&person.name, remove.as_ref(), controls);
    }
}
struct Check {
    list: gtk::ListBox,
    group: adw::ActionRow,
    line: adw::ActionRow,
    icon: gtk::Image,
    fix: RowFix,
}
impl Row for Check {
    fn root(&self) -> &gtk::Widget {
        self.list.upcast_ref()
    }
}
impl Check {
    fn new(sender: &Sender) -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        let group = row();
        let line = row();
        let icon = rows::image(Icon::Unknown);
        line.add_prefix(&icon);
        list.append(&group);
        list.append(&line);
        let fix = RowFix::new(sender, &list, &line);
        Self {
            list,
            group,
            line,
            icon,
            fix,
        }
    }
}
pub(super) struct Service {
    list: gtk::ListBox,
    main: SwitchLine,
    more: More,
    icon: gtk::Image,
    note: adw::ActionRow,
    fix: RowFix,
    checks: adw::ExpanderRow,
    inside: gtk::Box,
    items: RefCell<Rows<String, Check>>,
}
impl Row for Service {
    fn root(&self) -> &gtk::Widget {
        self.list.upcast_ref()
    }
}
impl Service {
    pub fn new(sender: &Sender) -> Self {
        let list = boxed();
        let line = row();
        let icon = rows::image(Icon::Unknown);
        line.add_prefix(&icon);
        list.append(&line);
        let more = More::new(sender);
        let note = row();
        list.append(&note);
        let fix = RowFix::new(sender, &list, &line);
        let main = SwitchLine::new(sender, line);
        main.line.add_suffix(&more.button);
        let checks = rows::expander("Checks");
        let inside = gtk::Box::new(Orientation::Vertical, 0);
        checks.add_row(&inside);
        list.append(&checks);
        Self {
            list,
            main,
            more,
            icon,
            note,
            fix,
            checks,
            inside,
            items: RefCell::default(),
        }
    }
    pub fn set(
        &self,
        app: &apps::Row,
        sender: &Sender,
        controls: Controls,
        narrow: bool,
        report: &mut String,
    ) {
        if narrow {
            self.main.line.remove_css_class("app-wide");
        } else {
            self.main.line.add_css_class("app-wide");
        }
        let combined = app
            .detail
            .as_ref()
            .filter(|_| !narrow)
            .map(|note| format!("{}\n{note}", app.sentence));
        self.main.set(
            &app.name,
            combined.as_deref().unwrap_or(&app.sentence),
            app.switch.as_ref(),
            controls,
        );
        rows::set_icon(&self.icon, app.state.icon());
        rows::describe(&self.main.line, app.state.label());
        report.push_str(&format!("\n{} — {}\n", app.name, app.sentence));
        self.note.set_visible(narrow && app.detail.is_some());
        if let Some(note) = &app.detail {
            set_row(&self.note, note, "");
            report.push_str(&format!("{note}\n"));
        }
        let actions = [app.button.as_ref(), app.other.as_ref()];
        self.fix.set(&app.name, actions, controls, narrow);
        self.more.set(&app.name, &app.menu, controls);
        self.checks
            .set_title(app.summary.as_deref().unwrap_or("Checks"));
        rows::describe(&self.checks, &format!("Checks for {}", app.name));
        let listed = app.checks.iter().filter(|c| c.listed());
        let mut items = self.items.borrow_mut();
        items.update(
            &self.inside,
            listed.clone().map(|c| c.id.clone()).collect(),
            |_| Check::new(sender),
        );
        let mut group = None;
        for ((_, item), check) in items.iter().zip(listed) {
            item.group.set_visible(group != Some(check.group));
            if group != Some(check.group) {
                group = Some(check.group);
                set_row(&item.group, check.group.title(), "");
                report.push_str(&format!("{}\n", check.group.title()));
            }
            let (icon, status) = match check.answer {
                Answer::Passed => (Icon::Ok, "Passed"),
                Answer::Failed => (Icon::Attention, "Problem"),
                Answer::Unknown => (Icon::Unknown, "Could not check"),
                Answer::Waiting => (Icon::Waiting, "Waiting"),
            };
            rows::set_icon(&item.icon, icon);
            let cause = check
                .cause
                .as_ref()
                .map_or_else(|| status.to_string(), |why| format!("{status} · {why}"));
            set_row(&item.line, &check.title, &cause);
            report.push_str(&format!("{} — {cause}\n", check.title));
            // Not once more what the row offers already.
            let offers = [&check.button, &check.other].map(|button| {
                button
                    .as_ref()
                    .filter(|button| !actions.contains(&Some(*button)))
            });
            item.fix.set(&app.name, offers, controls, narrow);
        }
        self.checks.set_visible(group.is_some());
    }
}
