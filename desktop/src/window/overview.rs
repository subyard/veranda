//! The Overview of a host or a yard: header, checks, yards or projects, details.
use super::rows::*;
use super::*;
use crate::pages::{Action, Callback};
use subyard_veranda::checks::{
    host_checks, problem_count, yard_checks, Check, CheckState, HostFacts, Known, When, YardFacts,
};
use subyard_veranda::status::{
    failure, hides_yards, host_state, shown, yard_state, Icon, Power as Can,
};
use subyard_veranda::wording::{self, plural};
use veranda_lib::client::Part;
use veranda_lib::local_fleet::YardKey;

/// Opens the plan that creates a yard which Subyard only knows by its settings.
const CREATE: &str = "Create…";

/// The callback of the last render. The widgets are made once and send through it.
#[derive(Clone, Default)]
struct Sender(Rc<RefCell<Option<Callback>>>);
impl Sender {
    fn send(&self, action: Action) {
        let callback = self.0.borrow().clone();
        if let Some(callback) = callback {
            callback(action);
        }
    }
}

struct CheckRow {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    next: gtk::Image,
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
        let next = gtk::Image::from_icon_name("veranda-next-symbolic");
        next.set_accessible_role(gtk::AccessibleRole::Presentation);
        row.add_prefix(&icon);
        row.add_suffix(&next);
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
            target,
        }
    }
    fn set(&self, check: &Check) {
        let checked = check.time.as_ref().map(|(said, time)| {
            let time = match time {
                When::Text(time) => moment(time),
                When::Unix(time) => unix_moment(*time),
            };
            format!("{said} {time}")
        });
        let parts: Vec<_> = check.detail.iter().chain(&checked).cloned().collect();
        set_row(&self.row, &check.sentence, &parts.join(" · "));
        set_icon(&self.icon, check.state.icon());
        // What belongs to the row above is told by its place.
        self.icon.set_opacity(if check.nested { 0.0 } else { 1.0 });
        let state = (check.state != CheckState::Info).then(|| check.state.label());
        if self.row.tooltip_text().as_deref() != state {
            self.row.set_tooltip_text(state);
        }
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
        Self {
            root: row.clone().upcast(),
            row,
            code,
            terminal,
        }
    }
}

struct DetailLine {
    root: gtk::Widget,
    row: adw::ActionRow,
}
impl Row for DetailLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
/// The rows inside of an expander.
struct Inside<'a>(&'a adw::ExpanderRow);
impl Parent for Inside<'_> {
    fn place(&self, child: &gtk::Widget, _index: usize, _previous: Option<&gtk::Widget>) {
        self.0.add_row(child);
    }
    fn take(&self, child: &gtk::Widget) {
        self.0.remove(child);
    }
}

pub struct Overview {
    pub root: gtk::ScrolledWindow,
    title: gtk::Label,
    icon: gtk::Image,
    state: gtk::Label,
    facts: gtk::Label,
    power: Power,
    checks: Group<String, CheckRow>,
    yards: Group<YardKey, YardLine>,
    create: adw::ActionRow,
    projects: Group<String, ProjectLine>,
    no_projects: gtk::Label,
    details: adw::ExpanderRow,
    detail_rows: RefCell<Rows<String, DetailLine>>,
    /// The yard of the header.
    yard: Rc<RefCell<Option<YardKey>>>,
    sender: Sender,
}
impl Overview {
    pub fn new() -> Self {
        let sender = Sender::default();
        let text = |class: &str| {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .build();
            label.add_css_class(class);
            label
        };
        let title = text("title-1");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        let icon = image(Icon::Unknown);
        let state = text("heading");
        state.set_wrap(false);
        let facts = text("dim-label");
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.append(&icon);
        line.append(&state);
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
        let create = row();
        create.set_title("Create yard…");
        let plus = gtk::Image::from_icon_name("veranda-add-symbolic");
        plus.set_accessible_role(gtk::AccessibleRole::Presentation);
        create.add_prefix(&plus);
        create.set_activatable(true);
        let send = sender.clone();
        create.connect_activated(move |_| send.send(Action::Create));
        yards.list.append(&create);
        let projects = Group::new("Projects");
        let no_projects = text("dim-label");
        no_projects.set_text("No projects in this yard yet.");
        projects.root.append(&no_projects);
        let details = expander("Details");
        let detail_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        detail_list.append(&details);

        let page = gtk::Box::new(Orientation::Vertical, 24);
        page.append(&head);
        page.append(&checks.root);
        page.append(&yards.root);
        page.append(&projects.root);
        page.append(&detail_list);
        Self {
            root: clamped(&page),
            title,
            icon,
            state,
            facts,
            power,
            checks,
            yards,
            create,
            projects,
            no_projects,
            details,
            detail_rows: RefCell::default(),
            yard,
            sender,
        }
    }

    fn set_checks(&self, checks: &[Check]) {
        self.checks.update(
            checks.iter().map(|check| check.id.clone()).collect(),
            |_| CheckRow::new(&self.sender),
        );
        for ((_, row), check) in self.checks.rows.borrow().iter().zip(checks) {
            row.set(check);
        }
        self.checks.root.set_visible(!checks.is_empty());
    }

    fn set_details(&self, facts: Vec<(String, String)>) {
        let mut rows = self.detail_rows.borrow_mut();
        let keys: Vec<_> = facts.iter().map(|(label, _)| label.clone()).collect();
        // An expander only appends, so another list of facts starts anew.
        if !rows.iter().map(|(key, _)| key).eq(&keys) {
            rows.update(&Inside(&self.details), vec![], |_| unreachable!());
        }
        rows.update(&Inside(&self.details), keys, |label| {
            let row = row();
            row.add_css_class("property");
            row.set_subtitle_selectable(true);
            row.set_title(label);
            DetailLine {
                root: row.clone().upcast(),
                row,
            }
        });
        for ((_, line), (label, value)) in rows.iter().zip(&facts) {
            set_row(&line.row, label, value);
        }
        self.details.set_visible(!facts.is_empty());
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
                && operation.key.as_ref().map(|key| &key.yard) == Some(&key.1)
        })?;
        key.1.as_ref()?;
        Some(subyard_veranda::status::working(&operation.command))
    }

    pub(super) fn render_overview(&self) {
        let page = &self.overview;
        let model = self.model.borrow();
        let host = model.host();
        let state = host_state(host);
        let failed = failure(host).is_some();
        let hidden = hides_yards(host);
        let scope = self.scope();
        *page.sender.0.borrow_mut() = Some(self.callback());
        // A page keeps the last answers for its object while they are read again.
        let details = self.details.borrow();
        let known = details
            .as_ref()
            .filter(|(generation, asked, ..)| *generation == model.generation && *asked == scope)
            .map(|(generation, asked, invalidation, details)| {
                let current = self.details_are_current(*generation, asked, *invalidation);
                (current, details)
            });
        let (current, known) = known.unzip();
        let current = current.unwrap_or(false);
        let slow = self.slow.borrow();
        let slow = slow
            .as_ref()
            .filter(|(generation, asked, ..)| *generation == model.generation && *asked == scope)
            .map(|(generation, asked, invalidation, parts)| {
                let current = self.details_are_current(*generation, asked, *invalidation);
                (current && !self.slow_old.get(), parts)
            });
        let (slow_current, slow) = slow.unzip();
        let slow_current = slow_current.unwrap_or(false);
        let asked = !failed && self.details_error.borrow().is_none();
        fn part<T>(part: Option<&Part<T>>, current: bool, asked: bool) -> Known<'_, T> {
            Known {
                part,
                current,
                asked,
            }
        }
        let free = host.fresh && self.flow.borrow().is_none();
        let gate = |function, ready| {
            host.snapshot.as_ref().map_or(
                Gate {
                    open: false,
                    reason: None,
                },
                |snapshot| Gate::new(&snapshot.subyard, function, ready),
            )
        };
        let changes = gate(Function::Changes, free && self.state_writable.get());
        let mut checks = vec![];
        if let Some(yard) = model.yard().filter(|_| !hidden) {
            let key = (scope.connection.clone(), Some(yard.key()));
            let now = yard_state(yard, self.working(&key));
            let (icon, text) = shown(host, &now);
            set_text(&page.title, &yard.name);
            set_icon(&page.icon, icon);
            set_text(&page.state, &text);
            set_text(
                &page.facts,
                &format!("{} · {}", wording::kind(yard), wording::on(&host.label)),
            );
            *page.yard.borrow_mut() = Some(yard.key());
            let power = if failed { Can::default() } else { now.power() };
            page.power.set(power, &changes);
            page.projects
                .update(yard.projects.iter().map(|p| p.id.clone()).collect(), |id| {
                    ProjectLine::new(id, &page.sender)
                });
            let sessions = gate(Function::Sessions, free);
            for ((_, line), project) in page.projects.rows.borrow().iter().zip(&yard.projects) {
                let origin = wording::origin(project.mode.as_ref()).unwrap_or_default();
                set_row(&line.row, &project.name, origin);
                set_name(&line.code, &format!("Open {} in VS Code", project.name));
                set_name(
                    &line.terminal,
                    &format!("Open a terminal in {}", project.name),
                );
                allow(&line.code, &sessions, true);
                allow(&line.terminal, &sessions, true);
            }
            page.projects.set_count(yard.projects.len());
            page.projects.list.set_visible(!yard.projects.is_empty());
            page.no_projects.set_visible(yard.projects.is_empty());
            let mut facts = vec![("Type".into(), wording::kind(yard).into())];
            if let Some(role) = &yard.role {
                facts.push(("Role".into(), role.label().into()));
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
            page.set_details(facts);
            let snapshot = host.snapshot.as_ref().expect("a yard comes from one");
            checks = yard_checks(&YardFacts {
                fresh: host.fresh,
                host: &host.label,
                yard,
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
            set_text(&page.title, &host.label);
            set_icon(&page.icon, state.icon());
            set_text(&page.state, state.label());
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
            page.power.set(Can::default(), &changes);
            let snapshot = host.snapshot.as_ref().filter(|_| !hidden);
            let yards = snapshot.map_or(&[][..], |snapshot| &snapshot.owner.yards);
            page.yards
                .update(yards.iter().map(LocalYard::key).collect(), |key| {
                    YardLine::new(key, &page.sender)
                });
            for ((_, line), yard) in page.yards.rows.borrow().iter().zip(yards) {
                let key = (scope.connection.clone(), Some(yard.key()));
                let now = yard_state(yard, self.working(&key));
                let (icon, text) = shown(host, &now);
                set_icon(&line.icon, icon);
                let projects = plural(yard.projects.len(), "project");
                let facts = format!("{text} · {} · {projects}", wording::kind(yard));
                set_row(&line.row, &yard.name, &facts);
                let problems = problem_count(yard);
                line.problems.set_visible(problems > 0);
                // The number keeps its place while the host is read again.
                let mut said = plural(problems, "problem");
                if !host.fresh && !failed {
                    said = "being checked".into();
                }
                set_text(&line.problems, &said);
                set_name(&line.power.start, &format!("Start {}", yard.name));
                set_name(&line.power.stop, &format!("Stop {}", yard.name));
                set_name(&line.power.create, &format!("Create {}", yard.name));
                let power = if failed { Can::default() } else { now.power() };
                line.power.set(power, &changes);
            }
            page.yards.set_count(yards.len());
            let known = match known {
                Some(Details::Host(details)) => Some(details),
                _ => None,
            };
            let creation = gate(Function::YardCreation, changes.open);
            set_row(
                &page.create,
                "Create yard…",
                creation.reason.as_deref().unwrap_or_default(),
            );
            page.create.set_sensitive(creation.open);
            page.create.set_visible(!failed);
            let mut facts = vec![];
            if let Some(snapshot) = snapshot {
                facts = vec![
                    ("Host ID".into(), snapshot.owner.id.clone()),
                    ("Subyard".into(), snapshot.engine_version.clone()),
                    ("Veranda".into(), product_version().into()),
                    ("Read".into(), moment(&snapshot.observed_at)),
                ];
                if let Err(answer) = snapshot.subyard.offers(Function::LiveUpdates) {
                    facts.push(("Live updates".into(), answer.text));
                }
                checks = host_checks(&HostFacts {
                    fresh: host.fresh,
                    local,
                    subyard: &snapshot.subyard,
                    yards,
                    sync: part(known.map(|details| details.sync()), current, asked),
                    network: part(slow.map(|parts| &parts.network), slow_current, asked),
                });
            }
            page.set_details(facts);
        }
        // Nothing is concluded about a host that does not answer.
        if failed {
            checks.clear();
        }
        let yard = page.yard.borrow().is_some();
        page.yards
            .root
            .set_visible(!yard && host.snapshot.is_some() && !hidden);
        page.projects.root.set_visible(yard);
        page.set_checks(&checks);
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
            let needs = checks
                .iter()
                .filter(of)
                .any(|check| matches!(check.state, CheckState::Attention | CheckState::Problem));
            self.section(section).set_needs_attention(needs);
        }
    }
}
