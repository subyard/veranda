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
        let button = gtk::Button::builder()
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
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
}

// Keep a slot before the switch even when the action is below the text.
struct RowFix {
    fix: Fix,
    beside: gtk::Box,
    below: gtk::Box,
    line: gtk::ListBoxRow,
}
impl RowFix {
    fn new(sender: &Sender, list: &gtk::ListBox, row: &adw::ActionRow) -> Self {
        let beside = gtk::Box::new(Orientation::Horizontal, 0);
        row.add_suffix(&beside);
        let fix = Fix::new(sender);
        beside.append(&fix.button);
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
            fix,
            beside,
            below: buttons,
            line,
        }
    }
    fn set(&self, name: &str, action: Option<&apps::Button>, controls: Controls, narrow: bool) {
        self.fix.set(name, action, controls);
        let button = &self.fix.button;
        let (from, to) = if narrow {
            (&self.beside, &self.below)
        } else {
            (&self.below, &self.beside)
        };
        let moving = button.is_ancestor(from);
        let focus = moving && button.has_focus();
        self.line.set_visible(narrow && button.get_visible());
        self.beside.set_visible(!narrow && button.get_visible());
        if moving {
            from.remove(button);
            to.append(button);
            if focus {
                button.grab_focus();
            }
        }
    }
}

pub(super) struct SwitchLine {
    line: adw::ActionRow,
    toggle: gtk::Switch,
    /// The position that is known, and what asks for the other one.
    change: Rc<RefCell<Option<(bool, Action)>>>,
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
        let change = Rc::new(RefCell::new(None::<(bool, Action)>));
        let current = change.clone();
        let send = sender.clone();
        toggle.connect_state_set(move |toggle, value| {
            let change = current.borrow().clone();
            if let Some((on, action)) = change {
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
                    send.send(action);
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
        let on = change.and_then(|c| c.on);
        let off = change
            .filter(|c| c.on.is_none())
            .and_then(|c| c.change.as_ref().ok())
            .map(|plan| apps::Button {
                label: "Turn off".into(),
                action: apps::Action::Plan(plan.clone()),
            });
        self.off.set(name, off.as_ref(), controls);
        let change = change.zip(on).map(|(change, on)| {
            let plan = change.change.as_ref().map_err(String::as_str);
            let ask = |plan: &apps::Plan| Action::App(Box::new(apps::Action::Plan(plan.clone())));
            (on, plan.map(ask))
        });
        self.turn(name, change, controls == Controls::Open);
    }
    /// The position, and what asks for the other one or why nothing does. None hides the switch.
    pub fn turn(&self, name: &str, change: Option<(bool, Result<Action, &str>)>, open: bool) {
        self.change.take();
        self.toggle.set_visible(change.is_some());
        if let Some((active, change)) = change {
            self.toggle.set_active(active);
            self.toggle.set_state(active);
            let verb = if active { "Turn off" } else { "Turn on" };
            set_name(&self.toggle, &format!("{verb} {name}"));
            self.toggle.set_sensitive(open && change.is_ok());
            let why = change.as_ref().err().copied();
            set_tooltip(&self.toggle, why);
            rows::describe(&self.toggle, why.unwrap_or_default());
            self.change
                .replace(change.ok().map(|action| (active, action)));
        }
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
        let note = row();
        list.append(&note);
        let fix = RowFix::new(sender, &list, &line);
        let main = SwitchLine::new(sender, line);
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
        self.fix
            .set(&app.name, app.button.as_ref(), controls, narrow);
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
            item.fix.set(&app.name, fix, controls, narrow);
        }
        self.checks.set_visible(group.is_some());
    }
}
