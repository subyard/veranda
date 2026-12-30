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
        let fix = fix.filter(|b| b.shown());
        self.button.set_visible(fix.is_some());
        self.action.replace(fix.map(|b| b.action.clone()));
        if let Some(b) = fix {
            rows::name_button(&self.button, &b.label);
            if matches!(b.label.as_str(), "Repair" | "Turn off") {
                set_name(&self.button, &format!("{} {name}", b.label));
            }
            self.button.set_sensitive(match controls {
                Controls::Earlier => false,
                Controls::ReadOnly => !matches!(b.action, apps::Action::Plan(_)),
                Controls::Open => true,
            });
        }
    }
    fn below(&self, list: &gtk::ListBox) -> gtk::ListBoxRow {
        let (buttons, _) = bottom::buttons(6, true);
        buttons.append(&self.button);
        buttons.set_margin_end(12);
        buttons.set_margin_top(6);
        buttons.set_margin_bottom(6);
        let line = gtk::ListBoxRow::builder()
            .child(&buttons)
            .activatable(false)
            .focusable(false)
            .build();
        list.append(&line);
        line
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
    pub fn new(sender: &Sender) -> Self {
        let line = row();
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
            self.toggle.set_active(active);
            self.toggle.set_state(active);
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
struct Check {
    list: gtk::ListBox,
    group: adw::ActionRow,
    line: adw::ActionRow,
    icon: gtk::Image,
    fix: Fix,
    buttons: gtk::ListBoxRow,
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
        let fix = Fix::new(sender);
        let buttons = fix.below(&list);
        Self {
            list,
            group,
            line,
            icon,
            fix,
            buttons,
        }
    }
}
pub(super) struct Service {
    list: gtk::ListBox,
    main: SwitchLine,
    icon: gtk::Image,
    note: adw::ActionRow,
    fix: Fix,
    buttons: gtk::ListBoxRow,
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
        let main = SwitchLine::new(sender);
        let icon = rows::image(Icon::Unknown);
        main.line.add_prefix(&icon);
        list.append(&main.line);
        let note = row();
        list.append(&note);
        let fix = Fix::new(sender);
        let buttons = fix.below(&list);
        let checks = rows::expander("Checks");
        let inside = gtk::Box::new(Orientation::Vertical, 0);
        checks.add_row(&inside);
        list.append(&checks);
        Self {
            list,
            main,
            icon,
            note,
            fix,
            buttons,
            checks,
            inside,
            items: RefCell::default(),
        }
    }
    pub fn set(&self, app: &apps::Row, sender: &Sender, controls: Controls, report: &mut String) {
        self.main
            .set(&app.name, &app.sentence, app.switch.as_ref(), controls);
        rows::set_icon(&self.icon, app.state.icon());
        rows::describe(&self.main.line, app.state.label());
        report.push_str(&format!("\n{} — {}\n", app.name, app.sentence));
        self.note.set_visible(app.detail.is_some());
        if let Some(note) = &app.detail {
            set_row(&self.note, note, "");
            report.push_str(&format!("{note}\n"));
        }
        self.fix.set(&app.name, app.button.as_ref(), controls);
        self.buttons.set_visible(self.fix.button.get_visible());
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
            let fix = check
                .button
                .as_ref()
                .filter(|b| check.answer == Answer::Failed && Some(*b) != app.button.as_ref());
            item.fix.set(&app.name, fix, controls);
            item.buttons.set_visible(item.fix.button.get_visible());
        }
        self.checks.set_visible(group.is_some());
    }
}
