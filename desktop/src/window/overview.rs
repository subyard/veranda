//! The Overview of a host or a yard: header, checks, yards or projects, details.
use super::action::{Action, Sender};
use super::rows::*;
use super::*;
use subyard_veranda::checks::{
    host_checks, problem_count, yard_checks, Check, CheckState, HostFacts, Known, When, YardFacts,
};
use subyard_veranda::follow_ups::Left;
use subyard_veranda::sections::Gate;
use subyard_veranda::status::{
    failure, hides_yards, host_state, said, shown, yard_state, Icon, Power as Can,
};
use subyard_veranda::wording::{self, plural};
use veranda_lib::actions::Place;
use veranda_lib::client::Part;
use veranda_lib::local_fleet::YardKey;

/// Opens the plan that creates a yard which Subyard only knows by its settings.
const CREATE: &str = "Create…";
const CREATE_YARD: &str = "Create yard…";
const ADD_PROJECT: &str = "Add project…";

struct CheckRow {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    next: gtk::Image,
    /// The way out that the host offers.
    repair: gtk::Button,
    offer: Rc<RefCell<Option<Action>>>,
    target: Rc<Cell<Option<Section>>>,
}
impl Row for CheckRow {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl CheckRow {
    fn new(sender: &Sender) -> Self {
        let row = row();
        let icon = image(Icon::Info);
        let next = next();
        row.add_prefix(&icon);
        let repair = gtk::Button::builder().valign(gtk::Align::Center).build();
        row.add_suffix(&repair);
        row.add_suffix(&next);
        let offer = Rc::new(RefCell::new(None::<Action>));
        let (send, offered) = (sender.clone(), offer.clone());
        repair.connect_clicked(move |_| {
            let action = offered.borrow().clone();
            if let Some(action) = action {
                send.send(action);
            }
        });
        let target = Rc::new(Cell::new(None::<Section>));
        let (sender, opens) = (sender.clone(), target.clone());
        row.connect_activated(move |_| {
            if let Some(section) = opens.get() {
                sender.send(Action::Open(section));
            }
        });
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            next,
            repair,
            offer,
            target,
        }
    }
    /// `changes` is whether a plan can be asked for now.
    fn set(&self, check: &Check, connection: &Option<String>, changes: &Gate, advanced: bool) {
        let request = check.offer.as_ref().map(|offer| {
            let label = format!("{}…", offer.action().button());
            name_button(&self.repair, &label);
            Action::request(connection.clone(), offer.request())
        });
        self.repair.set_visible(request.is_some());
        allow(&self.repair, changes, true);
        *self.offer.borrow_mut() = request;
        let checked = check.time.as_ref().map(|(said, time)| {
            let time = match time {
                When::Text(time) => moment(time),
                When::Unix(time) => unix_moment(*time),
            };
            format!("{said} {time}")
        });
        let parts: Vec<_> = check.detail.iter().chain(&checked).cloned().collect();
        let mut lines = vec![parts.join(" · ")];
        lines.extend(check.raw.clone().filter(|_| advanced));
        lines.retain(|line| !line.is_empty());
        set_row(&self.row, &check.sentence, &lines.join("\n"));
        set_icon(&self.icon, check.state.icon());
        // What belongs to the row above is told by its place.
        self.icon.set_opacity(if check.nested { 0.0 } else { 1.0 });
        let state = (check.state != CheckState::Info).then(|| check.state.label());
        set_tooltip(&self.row, state);
        self.target.set(check.target);
        self.next.set_visible(check.target.is_some());
        self.row.set_activatable(check.target.is_some());
    }
}

/// The actions on the state of a yard.
struct Power {
    root: gtk::Box,
    start: gtk::Button,
    stop: gtk::Button,
    create: gtk::Button,
}
impl Power {
    fn new(start: gtk::Button, stop: gtk::Button, create: gtk::Button) -> Self {
        let root = gtk::Box::new(Orientation::Horizontal, 8);
        root.set_valign(gtk::Align::Center);
        root.append(&start);
        root.append(&stop);
        root.append(&create);
        Self {
            root,
            start,
            stop,
            create,
        }
    }
    fn connect(&self, sender: &Sender, yard: impl Fn() -> Option<YardKey> + Clone + 'static) {
        for (button, command) in [
            (&self.start, "start"),
            (&self.stop, "stop"),
            (&self.create, "init"),
        ] {
            let (sender, yard) = (sender.clone(), yard.clone());
            button.connect_clicked(move |_| {
                if let Some(yard) = yard() {
                    sender.send(Action::Power(yard, command));
                }
            });
        }
    }
    fn set(&self, can: Can, gate: &Gate) {
        for (button, shown) in [
            (&self.start, can.start),
            (&self.stop, can.stop),
            (&self.create, can.create),
        ] {
            button.set_visible(shown);
            allow(button, gate, true);
        }
    }
}

struct YardLine {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    problems: gtk::Label,
    power: Power,
}
impl Row for YardLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl YardLine {
    fn new(key: &YardKey, sender: &Sender) -> Self {
        let row = row();
        row.set_activatable(true);
        let icon = image(Icon::Unknown);
        row.add_prefix(&icon);
        let problems = gtk::Label::builder()
            .valign(gtk::Align::Center)
            .css_classes(["caption", "warning"])
            .build();
        row.add_suffix(&problems);
        let start = gtk::Button::with_label("Start");
        let stop = gtk::Button::from_icon_name("veranda-power-symbolic");
        stop.add_css_class("flat");
        let power = Power::new(start, stop, gtk::Button::with_label(CREATE));
        let yard = key.clone();
        power.connect(sender, move || Some(yard.clone()));
        row.add_suffix(&power.root);
        let (sender, yard) = (sender.clone(), key.clone());
        row.connect_activated(move |_| sender.send(Action::Select(yard.clone())));
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            problems,
            power,
        }
    }
}

struct ProjectLine {
    root: gtk::Widget,
    row: adw::ActionRow,
    code: gtk::Button,
    terminal: gtk::Button,
    remove: gtk::Button,
}
impl Row for ProjectLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl ProjectLine {
    fn new(id: &str, sender: &Sender) -> Self {
        let row = row();
        let folder = gtk::Image::from_icon_name("veranda-folder-symbolic");
        folder.set_accessible_role(gtk::AccessibleRole::Presentation);
        row.add_prefix(&folder);
        let button = |icon, kind: &'static str| {
            let button = icon_button(icon, "");
            let (sender, id) = (sender.clone(), id.to_owned());
            button.connect_clicked(move |_| sender.send(Action::Project(id.clone(), kind)));
            row.add_suffix(&button);
            button
        };
        let code = button("veranda-code-symbolic", "vscode");
        let terminal = button("veranda-terminal-symbolic", "shell");
        let remove = icon_button("veranda-remove-symbolic", "");
        let (send, id) = (sender.clone(), id.to_owned());
        remove.connect_clicked(move |_| send.send(Action::RemoveProject(id.clone())));
        row.add_suffix(&remove);
        Self {
            root: row.clone().upcast(),
            row,
            code,
            terminal,
            remove,
        }
    }
}

/// What an operation left to do on the host.
struct LeftLine {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    done: gtk::Button,
}
impl Row for LeftLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl LeftLine {
    fn new(left: &Left, sender: &Sender) -> Self {
        let row = row();
        let icon = image(Icon::Info);
        row.add_prefix(&icon);
        let done = gtk::Button::with_label("Done");
        done.set_valign(gtk::Align::Center);
        let (sender, left) = (sender.clone(), left.clone());
        done.connect_clicked(move |_| sender.send(Action::Done(left.clone())));
        row.add_suffix(&done);
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            done,
        }
    }
}

/// A row at the end of a list that adds to it.
fn adding(title: &str, sender: &Sender, action: Action) -> adw::ActionRow {
    let line = row();
    line.set_title(title);
    let plus = gtk::Image::from_icon_name("veranda-add-symbolic");
    plus.set_accessible_role(gtk::AccessibleRole::Presentation);
    line.add_prefix(&plus);
    line.set_activatable(true);
    let send = sender.clone();
    line.connect_activated(move |_| send.send(action.clone()));
    line
}

pub struct Overview {
    pub root: gtk::ScrolledWindow,
    title: gtk::Label,
    icon: gtk::Image,
    state: gtk::Label,
    facts: gtk::Label,
    /// The state and the facts.
    line: gtk::Box,
    power: Power,
    checks: Group<String, CheckRow>,
    yards: Group<YardKey, YardLine>,
    create: adw::ActionRow,
    projects: Group<String, ProjectLine>,
    add: adw::ActionRow,
    left: Group<Left, LeftLine>,
    no_projects: gtk::Label,
    details: Facts,
    support: Facts,
    /// The yard of the header.
    yard: Rc<RefCell<Option<YardKey>>>,
    sender: Sender,
}
impl Overview {
    pub fn new() -> Self {
        let sender = Sender::default();
        let title = heading("title-1");
        let icon = image(Icon::Unknown);
        let state = text("heading");
        let facts = text("dim-label");
        let now = gtk::Box::new(Orientation::Horizontal, 8);
        now.append(&icon);
        now.append(&state);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.append(&now);
        line.append(&facts);
        let names = gtk::Box::new(Orientation::Vertical, 6);
        names.set_hexpand(true);
        names.append(&title);
        names.append(&line);
        let button = |text: &str| {
            let content = adw::ButtonContent::builder()
                .icon_name("veranda-power-symbolic")
                .label(text)
                .build();
            let button = gtk::Button::builder().child(&content).build();
            set_name(&button, text);
            button
        };
        let create = gtk::Button::with_label(CREATE);
        create.add_css_class("suggested-action");
        let power = Power::new(button("Start"), button("Stop…"), create);
        power.root.set_valign(gtk::Align::Start);
        let yard = Rc::new(RefCell::new(None::<YardKey>));
        let current = yard.clone();
        power.connect(&sender, move || current.borrow().clone());
        let head = gtk::Box::new(Orientation::Horizontal, 12);
        head.append(&names);
        head.append(&power.root);

        let checks = Group::new("Checks");
        let yards = Group::new("Yards");
        let create = adding(CREATE_YARD, &sender, Action::Create);
        yards.list.append(&create);
        let projects = Group::new("Projects");
        let no_projects = text("dim-label");
        no_projects.set_text("No projects in this yard yet.");
        projects
            .root
            .insert_child_after(&no_projects, Some(&projects.head));
        let add = adding(ADD_PROJECT, &sender, Action::AddProject);
        projects.list.append(&add);
        let left = Group::new("Still to do");
        let details = Facts::new("Details");
        let support = Facts::new("Details for support");

        let page = gtk::Box::new(Orientation::Vertical, 24);
        page.append(&head);
        page.append(&left.root);
        page.append(&checks.root);
        page.append(&yards.root);
        page.append(&projects.root);
        page.append(&details.root);
        page.append(&support.root);
        Self {
            root: clamped(&page),
            title,
            icon,
            state,
            facts,
            line,
            power,
            checks,
            yards,
            create,
            projects,
            add,
            left,
            no_projects,
            details,
            support,
            yard,
            sender,
        }
    }

    /// A narrow window has the facts below the state.
    pub fn fold(&self, point: &adw::Breakpoint) {
        let vertical = Orientation::Vertical.to_value();
        point.add_setter(&self.line, "orientation", Some(&vertical));
    }

    /// `host` is the open one, as sentences name it.
    fn set_left(&self, left: &[Left], host: Place<'_>, writable: bool) {
        self.left
            .update(left.to_vec(), |left| LeftLine::new(left, &self.sender));
        for ((_, line), left) in self.left.rows.borrow().iter().zip(left) {
            let text = left.text(host);
            let asks = left.asks_user(host);
            let ends = if asks {
                ""
            } else {
                "This line goes away when it is done."
            };
            set_row(&line.row, &text, ends);
            let user = left.needs_user(host);
            set_icon(&line.icon, if user { Icon::Attention } else { Icon::Info });
            set_name(&line.done, &format!("Done: {text}"));
            line.done.set_visible(asks);
            line.done.set_sensitive(writable);
        }
        self.left.set_count(left.len());
        self.left.root.set_visible(!left.is_empty());
    }

    fn set_checks(
        &self,
        checks: &[Check],
        connection: &Option<String>,
        changes: &Gate,
        advanced: bool,
    ) {
        self.checks.update(
            checks.iter().map(|check| check.id.clone()).collect(),
            |_| CheckRow::new(&self.sender),
        );
        for ((_, row), check) in self.checks.rows.borrow().iter().zip(checks) {
            row.set(check, connection, changes, advanced);
        }
        self.checks.root.set_visible(!checks.is_empty());
    }
}

/// The column of a section: as wide as text reads well.
pub fn clamped(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder()
        .maximum_size(760)
        .tightening_threshold(760)
        .child(child)
        .margin_start(18)
        .margin_end(18)
        .margin_top(18)
        .margin_bottom(24)
        .build();
    gtk::ScrolledWindow::builder()
        .child(&clamp)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build()
}

impl Window {
    /// What an operation of this window does to a yard now.
    pub(super) fn working(&self, key: &NavKey) -> Option<&'static str> {
        let operation = self.operation.borrow();
        let operation = operation.as_ref().filter(|operation| {
            operation.submitted()
                && operation.scope.connection == key.0
                && operation.key.yard == key.1
        })?;
        key.1.as_ref()?;
        Some(subyard_veranda::status::working(&operation.command))
    }

    pub(super) fn render_overview(&self) {
        let page = &self.overview;
        let advanced = self.advanced();
        let model = self.model.borrow();
        let host = model.host();
        let state = host_state(host);
        let failed = failure(host).is_some();
        let hidden = hides_yards(host);
        let scope = self.scope();
        page.sender.set(self.callback(model.basis()));
        // A page keeps the last answers for its object while they are read again.
        let details = self.details.borrow();
        let (current, known) = known(&model, &details).unzip();
        let current = current.unwrap_or(false);
        let slow = self.slow.borrow();
        let (slow_current, slow) = super::known(&model, &slow).unzip();
        let slow_current = slow_current.unwrap_or(false);
        let looked = self.looked.borrow();
        let look = super::known(&model, &looked);
        let fresh = model.basis().is_some();
        let asked = !failed && !matches!(&known, Some(Err(_)) if current);
        let known = known.and_then(|details| details.as_ref().ok());
        fn part<T>(part: Option<&Part<T>>, current: bool, asked: bool) -> Known<'_, T> {
            Known {
                part,
                current,
                asked,
            }
        }
        let gates = self.gates(&model);
        let (changes, sessions) = (&gates.changes, &gates.sessions);
        let mut checks = vec![];
        if let Some(yard) = model.yard().filter(|_| !hidden) {
            let key = (scope.connection.clone(), Some(yard.key()));
            let now = yard_state(yard, self.working(&key));
            let (icon, text) = shown(host, &now, &seen_at);
            set_text(&page.title, &yard.name);
            set_icon(&page.icon, icon);
            set_text(&page.state, &text);
            set_text(
                &page.facts,
                &format!("{} · {}", wording::kind(yard), wording::on(host.label())),
            );
            *page.yard.borrow_mut() = Some(yard.key());
            let power = if failed { Can::default() } else { now.power() };
            page.power.set(power, changes);
            page.projects
                .update(yard.projects.iter().map(|p| p.id.clone()).collect(), |id| {
                    ProjectLine::new(id, &page.sender)
                });
            for ((_, line), project) in page.projects.rows.borrow().iter().zip(&yard.projects) {
                let origin = wording::origin(project.mode.as_ref()).unwrap_or_default();
                set_row(&line.row, &project.name, origin);
                set_name(&line.code, &format!("Open {} in VS Code", project.name));
                set_name(
                    &line.terminal,
                    &format!("Open a terminal in {}", project.name),
                );
                allow(&line.code, sessions, true);
                allow(&line.terminal, sessions, true);
                set_name(&line.remove, &format!("Remove {}", project.name));
                allow(&line.remove, &gates.removing, true);
            }
            page.projects.set_count(yard.projects.len());
            let adding = &gates.adding;
            set_row(
                &page.add,
                ADD_PROJECT,
                adding.reason.as_deref().unwrap_or_default(),
            );
            page.add.set_sensitive(adding.open);
            page.add.set_visible(!failed);
            // An empty list would be a line.
            page.projects
                .list
                .set_visible(!yard.projects.is_empty() || !failed);
            page.no_projects.set_visible(yard.projects.is_empty());
            let mut facts = vec![("Type".into(), wording::kind(yard).into())];
            if let Some(role) = &yard.role {
                facts.push(("Role".into(), role.label().replace('-', " ")));
            }
            let known = match known {
                Some(Details::Yard(details)) => Some(details),
                _ => None,
            };
            match known.map(|details| details.diagnostics().value()) {
                Some(Ok(more)) => facts.extend(wording::details(more)),
                Some(Err(text)) => facts.push(("More".into(), text)),
                None => {}
            }
            if let Some(id) = yard.id.clone().filter(|_| advanced) {
                facts.push(("Yard ID".into(), id));
            }
            page.details.set(&facts);
            let snapshot = host.snapshot.as_ref().expect("a yard comes from one");
            checks = yard_checks(&YardFacts {
                fresh,
                host: host.label(),
                yard,
                subyard: &snapshot.subyard,
                yards: snapshot.owner.yards.len(),
                readiness: part(
                    slow.and_then(|parts| parts.readiness.as_ref()),
                    slow_current,
                    asked,
                ),
                settings: part(known.map(|details| details.settings()), current, asked),
                profiles: part(known.map(|details| details.profiles()), current, asked),
                network: part(slow.map(|parts| &parts.network), slow_current, asked),
            });
        } else {
            set_text(&page.title, host.label());
            set_icon(&page.icon, state.icon());
            set_text(&page.state, &said(host, &seen_at));
            let local = host.connection.is_none();
            set_text(
                &page.facts,
                if local {
                    "Yards run on this computer"
                } else {
                    "Server"
                },
            );
            page.yard.take();
            page.power.set(Can::default(), changes);
            let snapshot = host.snapshot.as_ref().filter(|_| !hidden);
            let yards = snapshot.map_or(&[][..], |snapshot| &snapshot.owner.yards);
            page.yards
                .update(yards.iter().map(LocalYard::key).collect(), |key| {
                    YardLine::new(key, &page.sender)
                });
            for ((_, line), yard) in page.yards.rows.borrow().iter().zip(yards) {
                let key = (scope.connection.clone(), Some(yard.key()));
                let now = yard_state(yard, self.working(&key));
                let (icon, text) = shown(host, &now, &seen_at);
                set_icon(&line.icon, icon);
                let projects = plural(yard.projects.len(), "project");
                let facts = format!("{text} · {} · {projects}", wording::kind(yard));
                set_row(&line.row, &yard.name, &facts);
                let problems = problem_count(yard);
                line.problems.set_visible(problems > 0);
                // The number keeps its place while the host is read again.
                let mut said = plural(problems, "problem");
                if !fresh && !failed {
                    said = "being checked".into();
                }
                set_text(&line.problems, &said);
                set_name(&line.power.start, &format!("Start {}", yard.name));
                set_name(&line.power.stop, &format!("Stop {}", yard.name));
                set_name(&line.power.create, &format!("Create {}", yard.name));
                let power = if failed { Can::default() } else { now.power() };
                line.power.set(power, changes);
            }
            page.yards.set_count(yards.len());
            let known = match known {
                Some(Details::Host(details)) => Some(details),
                _ => None,
            };
            let creation = &gates.creation;
            set_row(
                &page.create,
                CREATE_YARD,
                creation.reason.as_deref().unwrap_or_default(),
            );
            page.create.set_sensitive(creation.open);
            page.create.set_visible(!failed);
            let mut facts = vec![];
            if let Some(snapshot) = snapshot {
                facts = vec![
                    ("Subyard".into(), snapshot.engine_version.clone()),
                    ("Veranda".into(), product_version().into()),
                    ("Read".into(), moment(&snapshot.observed_at)),
                ];
                if advanced {
                    facts.push(("Host ID".into(), snapshot.owner.id.clone()));
                }
                if let Err(answer) = snapshot.subyard.offers(Function::LiveUpdates) {
                    facts.push(("Live updates".into(), answer.text));
                }
                checks = host_checks(&HostFacts {
                    fresh,
                    local,
                    subyard: &snapshot.subyard,
                    yards,
                    release: part(
                        slow.and_then(|parts| parts.release.as_ref()),
                        slow_current,
                        asked,
                    ),
                    sync: part(known.map(|details| details.sync()), current, asked),
                    look: look.and_then(|(current, part)| part.value().ok().filter(|_| current)),
                    network: part(slow.map(|parts| &parts.network), slow_current, asked),
                });
            }
            if let Some(address) = &host.address {
                facts.insert(0, ("Address".into(), address.clone()));
            }
            page.details.set(&facts);
        }
        let seen = host.snapshot.as_ref().map(|read| moment(&read.observed_at));
        page.support
            .set(&subyard_veranda::failure::support(host, seen, advanced));
        // Nothing is concluded about a host that does not answer.
        if failed {
            checks.clear();
        }
        let yard = page.yard.borrow().is_some();
        page.yards
            .root
            .set_visible(!yard && host.snapshot.is_some() && !hidden);
        page.projects.root.set_visible(yard);
        page.set_checks(&checks, &scope.connection, changes, advanced);
        let place = match &host.connection {
            None => Place::Here,
            Some(_) => Place::Server(host.label()),
        };
        let left: Vec<_> = {
            let state = self.state.borrow();
            let left = state.follow_ups.iter();
            let key = model.state_key_for(&host.connection, None);
            left.filter(|left| Some(&left.scope) == key.as_ref())
                .cloned()
                .collect()
        };
        page.set_left(&left, place, self.state_writable.get());
        let left = left.iter().filter(|left| left.needs_user(place));
        let left: Vec<_> = left.map(|left| left.text(place)).collect();
        for section in Section::ALL {
            let of = |check: &&Check| check.target.unwrap_or(Section::Overview) == section;
            // The dot of this page stays as it is until the new answer is there.
            let shown = known.is_some() || slow.is_some();
            if shown
                && checks
                    .iter()
                    .filter(of)
                    .any(|check| check.state == CheckState::Checking)
            {
                continue;
            }
            let needs = checks.iter().filter(of);
            let needs = needs
                .filter(|check| matches!(check.state, CheckState::Attention | CheckState::Problem));
            let needs = needs.map(|check| check.sentence.as_str());
            let own = left.iter().filter(|_| section == Section::Overview);
            let needs: Vec<_> = own.map(String::as_str).chain(needs).collect();
            self.mark(section, &needs);
        }
    }
}
