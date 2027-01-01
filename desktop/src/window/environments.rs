//! The environments of a yard: which ones are on, what the host found, and their setup.
use super::action::{Action, Callback, Sender};
use super::app_rows::SwitchLine;
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::checks::Known;
use subyard_veranda::connection::{Connection, Lead, SWITCH};
use subyard_veranda::profiles::{
    difference, drafts, hidden_choices, rows, EnvironmentRow, ProfileForm,
};
use subyard_veranda::sections::Gate;
use subyard_veranda::status::Icon;
use subyard_veranda::wording;
use veranda_lib::client::{Part, Profiles, Setting};
use veranda_lib::profile_setup::Operation;

struct EnvironmentLine {
    root: gtk::Widget,
    row: adw::ActionRow,
    check: gtk::CheckButton,
    icon: gtk::Image,
    state: gtk::Label,
    setup: gtk::Button,
}
impl Row for EnvironmentLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}

pub struct EnvironmentsPage {
    pub root: gtk::Box,
    about: gtk::Label,
    placeholder: crate::placeholder::Placeholder,
    checking: gtk::Label,
    content: gtk::Box,
    notes: gtk::Label,
    /// The connections that environments need on the host.
    connections: gtk::Box,
    lines: RefCell<Rows<String, ConnectionLines>>,
    environments: Group<String, EnvironmentLine>,
    empty: gtk::Label,
    bar: gtk::Box,
    change: gtk::Label,
    discard: gtk::Button,
    review: gtk::Button,
    form: Rc<RefCell<ProfileForm>>,
    drafts: Rc<RefCell<Vec<String>>>,
    /// The program sets the ticks.
    writing: Rc<Cell<bool>>,
    scope: Rc<RefCell<Option<subyard_veranda::state::Scope>>>,
    sender: Sender,
    folds: Folds,
}
impl EnvironmentsPage {
    pub fn new() -> Self {
        let sender = Sender::default();
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let about = page_head(&page, "Environments");
        let placeholder = crate::placeholder::Placeholder::new();
        page.append(&placeholder.root);
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let environments = Group::new("Environments");
        let checking = quiet_text("being checked");
        let explanation = quiet_text("");
        explanation.set_text("A tick turns an environment on for this yard. The state is what the host found in the yard.");
        environments
            .root
            .insert_child_after(&explanation, environments.root.first_child().as_ref());
        let empty = quiet_text("Subyard offers no environments for this yard.");
        environments.root.append(&empty);
        let notes = quiet_text("");
        content.append(&environments.root);
        content.append(&notes);
        let connections = gtk::Box::new(Orientation::Vertical, 18);
        content.append(&connections);
        page.append(&checking);
        page.append(&content);

        let bar = gtk::Box::new(Orientation::Horizontal, 12);
        bar.add_css_class("operation");
        let change = quiet_text("");
        change.set_hexpand(true);
        change.set_accessible_role(gtk::AccessibleRole::Status);
        let discard = gtk::Button::with_mnemonic("_Discard draft");
        let review = gtk::Button::with_mnemonic("_Review change");
        review.add_css_class("suggested-action");
        bar.append(&change);
        for button in [&discard, &review] {
            button.set_valign(gtk::Align::Center);
            bar.append(button);
        }
        let root = gtk::Box::new(Orientation::Vertical, 0);
        root.append(&super::clamped(&page));
        root.append(&bar);
        let form = Rc::new(RefCell::new(ProfileForm::default()));
        let fields = Rc::new(RefCell::new(vec![]));
        let scope = Rc::new(RefCell::new(None));
        let (send, forgotten) = (sender.clone(), fields.clone());
        discard.connect_clicked(move |_| {
            let fields = forgotten.borrow().clone();
            send.send(Action::Forget(fields));
        });
        let (send, chosen, yard) = (sender.clone(), form.clone(), scope.clone());
        review.connect_clicked(move |_| {
            let change = chosen.borrow().change();
            if let (Some(arguments), Some(scope)) = (change, yard.borrow().clone()) {
                send.send(Action::Plan(scope, "config".into(), arguments));
            }
        });
        Self {
            root,
            about,
            placeholder,
            checking,
            content,
            notes,
            connections,
            lines: RefCell::default(),
            environments,
            empty,
            bar,
            change,
            discard,
            review,
            form,
            drafts: fields,
            writing: Rc::default(),
            scope,
            sender,
            folds: Folds::default(),
        }
    }

    /// A window without room for them has the buttons below the text, and the state and the
    /// button of an environment below its name.
    pub fn fold(&self, point: &adw::Breakpoint) {
        let vertical = Orientation::Vertical.to_value();
        point.add_setter(&self.bar, "orientation", Some(&vertical));
        self.folds.follow(point);
    }

    fn line(&self, name: &str) -> EnvironmentLine {
        let row = row();
        set_row(&row, name, "");
        let check = gtk::CheckButton::builder()
            .valign(gtk::Align::Center)
            .build();
        set_name(&check, name);
        row.add_prefix(&check);
        row.set_activatable_widget(Some(&check));
        // It is broken into lines only when there is no room beside the button.
        let state = gtk::Label::builder()
            .xalign(0.0)
            .natural_wrap_mode(gtk::NaturalWrapMode::None)
            .build();
        let icon = image(Icon::Info);
        let setup = gtk::Button::builder().valign(gtk::Align::Center).build();
        let found = gtk::Box::new(Orientation::Horizontal, 8);
        found.append(&icon);
        found.append(&state);
        found.append(&setup);
        let (line, part, words) = (row.downgrade(), found.clone(), state.clone());
        self.folds.add(move |narrow| {
            let Some(row) = line.upgrade() else {
                return false;
            };
            if let Some(place) = part.parent().and_downcast::<gtk::Box>() {
                place.remove(&part);
            }
            words.set_wrap(narrow);
            match title_box(&row).filter(|_| narrow) {
                Some(place) => place.append(&part),
                None => row.add_suffix(&part),
            }
            true
        });
        let (sender, form, writing) =
            (self.sender.clone(), self.form.clone(), self.writing.clone());
        let own = name.to_owned();
        check.connect_toggled(move |check| {
            if !writing.get() {
                let (field, value) = form.borrow_mut().toggle(&own, check.is_active());
                sender.send(Action::Draft(field, value));
            }
        });
        let (sender, scope, own) = (self.sender.clone(), self.scope.clone(), name.to_owned());
        setup.connect_clicked(move |_| {
            if let Some(scope) = scope.borrow().clone() {
                sender.send(Action::Plan(scope, "provision".into(), vec![own.clone()]));
            }
        });
        EnvironmentLine {
            root: row.clone().upcast(),
            row,
            check,
            icon,
            state,
            setup,
        }
    }

    pub fn render(
        &self,
        object: &Object<'_>,
        known: Known<'_, Profiles>,
        (settings, connections): (Option<&Part<Vec<Setting>>>, &[Connection]),
        resources: Option<&Part<veranda_lib::resources::Resources>>,
        callback: Callback,
    ) {
        self.sender.set(callback);
        *self.scope.borrow_mut() = Some(object.scope.clone());
        let yard = object.scope.yard.as_deref().unwrap_or_default();
        let about = format!(
            "Toolchains prepared in yard {yard} {}.",
            wording::on(object.host)
        );
        set_text(&self.about, &about);
        let (list, missing) = known.split(object.state.advanced);
        self.placeholder.show(missing.as_ref());
        self.checking
            .set_visible(list.is_none() && missing.is_none() && known.asked);
        let (Some(list), Some(key), Some(subyard)) = (list, object.key, object.subyard) else {
            self.content.set_visible(false);
            self.bar.set_visible(false);
            return;
        };
        self.content.set_visible(true);
        let missing = || Err("They are not known.".to_owned());
        let form = ProfileForm::new(
            &list.profiles,
            &list.selection,
            settings.map_or_else(missing, |part| part.value().map(Vec::as_slice)),
            subyard.newer(),
            object.state,
            key,
        );
        let mut shown = rows(&list.profiles, &form, known.current);
        shown.retain(|row| subyard_veranda::apps::in_environments(&row.name, subyard, resources));
        let keys = shown.iter().map(|row| row.name.clone()).collect();
        let mut notes: Vec<_> = form.blocked().map(str::to_owned).into_iter().collect();
        notes.extend(hidden_choices(&list.profiles));
        set_text(&self.notes, &notes.join("\n"));
        self.notes.set_visible(!notes.is_empty());
        let change = difference(&list.profiles, &form);
        let changed = form.change().is_some();
        *self.drafts.borrow_mut() = drafts(object.state, key);
        *self.form.borrow_mut() = form;

        self.render_connections(object, connections);
        self.environments.update(keys, |name| self.line(name));
        self.environments.list.set_visible(!shown.is_empty());
        self.empty.set_visible(shown.is_empty());
        self.writing.set(true);
        for ((_, line), row) in self.environments.rows.borrow().iter().zip(&shown) {
            set_line(line, row, object, known.current);
        }
        self.writing.set(false);

        self.bar.set_visible(change.is_some());
        let text = change.map_or_else(String::new, |change| {
            format!("Selection changed: {change}. Turning an environment off does not uninstall anything.")
        });
        set_text(&self.change, &text);
        self.discard.set_sensitive(object.writable);
        allow(&self.review, object.changes, known.current && changed);
    }
}

/// The connection of one environment: what is done of it, the button that leads on and the switch.
struct ConnectionLines {
    root: gtk::ListBox,
    line: Line,
    lead: gtk::Button,
    /// What that button does now.
    leads: Rc<RefCell<Option<Lead>>>,
    again: gtk::Button,
    row: adw::ActionRow,
    switch: SwitchLine,
}
impl Row for ConnectionLines {
    fn root(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }
}
impl EnvironmentsPage {
    fn connection(&self, profile: &str) -> ConnectionLines {
        let root = boxed();
        let line = Line::new();
        let lead = gtk::Button::builder().valign(gtk::Align::Center).build();
        let again = gtk::Button::with_label("Check again");
        again.set_valign(gtk::Align::Center);
        let buttons = gtk::Box::new(Orientation::Horizontal, 8);
        buttons.append(&lead);
        buttons.append(&again);
        let (row, part) = (line.row.downgrade(), buttons.clone());
        self.folds.add(move |narrow| {
            let Some(row) = row.upgrade() else {
                return false;
            };
            if let Some(place) = part.parent().and_downcast::<gtk::Box>() {
                place.remove(&part);
            }
            match title_box(&row).filter(|_| narrow) {
                Some(place) => place.append(&part),
                None => row.add_suffix(&part),
            }
            part.set_orientation(match narrow {
                true => Orientation::Vertical,
                false => Orientation::Horizontal,
            });
            true
        });
        let leads = Rc::new(RefCell::new(None::<Lead>));
        let (sender, scope, wanted) = (self.sender.clone(), self.scope.clone(), leads.clone());
        let own = profile.to_owned();
        lead.connect_clicked(move |_| {
            let (wanted, scope) = (wanted.borrow().clone(), scope.borrow().clone());
            match (wanted, scope) {
                (Some(Lead::Connect(_)), _) => sender.send(Action::Connect(own.clone())),
                (Some(Lead::Plan(_, (command, arguments))), Some(scope)) => {
                    sender.send(Action::Plan(scope, command, arguments));
                }
                _ => {}
            }
        });
        let sender = self.sender.clone();
        again.connect_clicked(move |_| sender.send(Action::Read));
        let row = super::rows::row();
        let switch = SwitchLine::new(&self.sender, row.clone());
        root.append(line.root());
        root.append(&row);
        ConnectionLines {
            root,
            line,
            lead,
            leads,
            again,
            row,
            switch,
        }
    }
    fn render_connections(&self, object: &Object<'_>, connections: &[Connection]) {
        let keys = connections.iter().map(|one| one.profile.clone()).collect();
        self.connections.set_visible(!connections.is_empty());
        let mut lines = self.lines.borrow_mut();
        lines.update(&self.connections, keys, |profile| self.connection(profile));
        for ((_, line), connection) in lines.iter().zip(connections) {
            let (shown, current) = (&connection.shown, connection.current);
            line.line.set(Some(shown.icon), &shown.title, &shown.text);
            line.lead.set_visible(shown.button.is_some());
            if let Some(lead) = &shown.button {
                name_button(
                    &line.lead,
                    match lead {
                        Lead::Connect(label) => label,
                        Lead::Plan(label, _) => label,
                    },
                );
            }
            *line.leads.borrow_mut() = shown.button.clone();
            allow(&line.lead, object.changes, current);
            line.again.set_visible(shown.again);
            line.again.set_sensitive(current);
            line.row.set_visible(shown.switch.is_some());
            let change = shown.switch.as_ref().map(|switch| {
                let ask = |(command, arguments): &Operation| {
                    Action::Plan(object.scope.clone(), command.clone(), arguments.clone())
                };
                (
                    switch.on,
                    switch.change.as_ref().map(ask).map_err(String::as_str),
                )
            });
            set_row(&line.row, SWITCH, SWITCH_TEXT);
            line.switch
                .turn(SWITCH, change, object.changes.open && current);
        }
    }
}
const SWITCH_TEXT: &str =
    "Clones, pulls and pushes here then work with the repositories that the connection allows. The switch shows what is saved.";

fn set_line(line: &EnvironmentLine, row: &EnvironmentRow, object: &Object<'_>, current: bool) {
    set_row(&line.row, &row.name, &row.detail);
    if line.check.is_active() != row.on {
        line.check.set_active(row.on);
    }
    line.check.set_sensitive(row.free && object.writable);
    let (icon, state) = row.state;
    set_icon(&line.icon, icon);
    set_text(&line.state, state);
    line.setup.set_visible(row.setup.is_some());
    if let Some(label) = row.setup {
        if line.setup.label().as_deref() != Some(label) {
            line.setup.set_label(label);
        }
        set_name(&line.setup, &format!("Set up {}", row.name));
    }
    let gate: &Gate = object.changes;
    allow(&line.setup, gate, current);
}
