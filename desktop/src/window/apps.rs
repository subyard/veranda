//! Reads belong to the open yard or to the switch being checked. Local detection is shared.
use super::app_rows::{Controls, PersonLine, Service, SwitchLine};
use super::rows::{boxed, heading, quiet_text};
use super::*;
use std::time::Instant;
use subyard_veranda::apps::{self, Again, Asked, Connections, Facts, Running};
use subyard_veranda::linking::{App, Do};
use subyard_veranda::result::Finding;
use veranda_lib::client::{Verified, YardApps};
use veranda_lib::installed::Installed;
use veranda_lib::local_fleet::LocalFleetSnapshot;

#[derive(Clone, PartialEq, Eq)]
enum Read {
    Services(Basis),
    Readiness(Basis),
    Result(u64),
}
type Reply = Result<YardApps, NativeError>;
struct Arrive {
    request: u64,
    key: StateKey,
    opened: subyard_veranda::operation::Opened,
}
struct Creation {
    key: StateKey,
    ended: Instant,
    profiles: Vec<String>,
}
pub(super) struct Apps {
    unplaced: RefCell<Vec<Creation>>,
    status: gtk::Stack,
    pub root: gtk::ScrolledWindow,
    message: gtk::Label,
    content: gtk::Box,
    services: RefCell<rows::Rows<String, Service>>,
    tools: gtk::ListBox,
    switches: RefCell<rows::Rows<String, SwitchLine>>,
    note: gtk::Label,
    computers: gtk::ListBox,
    people: RefCell<rows::Rows<String, PersonLine>>,
    others: gtk::Label,
    another: gtk::Button,
    sender: action::Sender,
    report: Rc<RefCell<String>>,
    save: gtk::Button,
    pending: Cell<bool>,
    serial: Cell<u64>,
    drawn: RefCell<Option<(Basis, Controls, apps::Page)>>,
    pub installed: Cell<Option<Installed>>,
    pub detecting: Cell<bool>,
    pub ended: RefCell<Option<(StateKey, Instant)>>,
    asked: Cell<Asked>,
    request: RefCell<Option<Basis>>,
    pub(super) answer: RefCell<Option<(Basis, Reply)>>,
    timer: RefCell<Option<(Again, Read, glib::SourceId)>>,
    checking: RefCell<Option<(u64, Option<Basis>)>>,
    arrival: RefCell<Option<Arrive>>,
    wanted: Rc<RefCell<Vec<(StateKey, String)>>>,
    showing: Rc<RefCell<Option<StateKey>>>,
    narrow: Cell<bool>,
    notice: gtk::Box,
    missing: gtk::Label,
}
impl Apps {
    pub fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let head = gtk::Box::new(Orientation::Vertical, 6);
        let title = heading("title-1");
        title.set_text("Apps");
        head.append(&title);
        // Reserve the same height for the explanation and both refresh messages.
        let status = gtk::Stack::new();
        status.add_named(
            &quiet_text("Apps that open this yard: agent workspaces and editors on your computer."),
            Some("about"),
        );
        status.add_named(&quiet_text(earlier(true)), Some("checking"));
        status.add_named(&quiet_text(earlier(false)), Some("earlier"));
        head.append(&status);
        page.append(&head);
        let content = gtk::Box::new(Orientation::Vertical, 16);
        let message = quiet_text("");
        let notice = gtk::Box::new(Orientation::Horizontal, 6);
        let missing = quiet_text("");
        missing.set_hexpand(true);
        notice.append(&missing);
        let dismiss = gtk::Button::with_label("Dismiss notice");
        dismiss.set_halign(gtk::Align::Start);
        dismiss.set_valign(gtk::Align::Center);
        notice.append(&dismiss);
        notice.set_visible(false);
        page.append(&notice);
        let wanted = Rc::new(RefCell::new(Vec::<(StateKey, String)>::new()));
        let showing = Rc::new(RefCell::new(None));
        let (items, key, panel) = (wanted.clone(), showing.clone(), notice.downgrade());
        dismiss.connect_clicked(move |_| {
            items
                .borrow_mut()
                .retain(|(yard, _)| Some(yard) != key.borrow().as_ref());
            if let Some(panel) = panel.upgrade() {
                panel.set_visible(false);
            }
        });
        page.append(&message);
        page.append(&content);
        let title = heading("title-3");
        title.set_text("Coding tools");
        page.append(&title);
        let tools = boxed();
        page.append(&tools);
        let note = quiet_text("");
        page.append(&note);
        let sender = action::Sender::default();
        let title = heading("title-3");
        title.set_text("Computers with access");
        page.append(&title);
        let computers = boxed();
        page.append(&computers);
        let others = quiet_text("");
        page.append(&others);
        let another = gtk::Button::with_label("Allow another computer…");
        another.set_halign(gtk::Align::Start);
        let send = sender.clone();
        another.connect_clicked(move |_| {
            let wanted = apps::Action::Do(Do::Device(App::Herdr));
            send.send(Action::App(Box::new(wanted)));
        });
        page.append(&another);
        let send = sender.clone();
        let report = Rc::new(RefCell::new(String::new()));
        let (buttons, _) = bottom::buttons(8, true);
        let again = gtk::Button::with_label("Check again");
        again.connect_clicked(move |_| send.send(Action::CheckApps));
        buttons.append(&again);
        let save = gtk::Button::with_label("Save report");
        let text = report.clone();
        let heading = status.clone();
        save.connect_clicked(move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            let chooser = gtk::FileDialog::builder().initial_name("apps.txt").build();
            let mut body = text.borrow().clone();
            if let Some(name @ ("checking" | "earlier")) = heading.visible_child_name().as_deref() {
                body = format!(
                    "{}\n{}",
                    earlier(name == "checking"),
                    body.trim_start_matches('\n')
                );
            }
            let bytes = visible(&body).into_owned().into_bytes();
            let weak = button.downgrade();
            let write = move |answer: Result<gio::File, glib::Error>| {
                if let Ok(file) = answer {
                    file.replace_contents_async(
                        bytes,
                        None,
                        false,
                        gio::FileCreateFlags::PRIVATE,
                        gio::Cancellable::NONE,
                        move |saved| {
                            if saved.is_err() {
                                if let Some(button) = weak.upgrade() {
                                    button.set_label("Save failed · Try again");
                                }
                            }
                        },
                    );
                }
            };
            #[cfg(test)]
            if let Some(path) = std::env::var_os("VERANDA_TEST_APP_REPORT") {
                return write(Ok(gio::File::for_path(path)));
            }
            chooser.save(parent.as_ref(), gio::Cancellable::NONE, write);
        });
        buttons.append(&save);
        page.append(&buttons);
        Self {
            root: clamped(&page),
            unplaced: RefCell::default(),
            status,
            content,
            services: RefCell::default(),
            tools,
            switches: RefCell::default(),
            message,
            note,
            computers,
            people: RefCell::default(),
            others,
            another,
            sender,
            save,
            report,
            pending: Cell::default(),
            serial: Cell::default(),
            drawn: RefCell::default(),
            installed: Cell::default(),
            detecting: Cell::default(),
            ended: RefCell::default(),
            asked: Cell::default(),
            request: RefCell::default(),
            answer: RefCell::default(),
            timer: RefCell::default(),
            checking: RefCell::default(),
            arrival: RefCell::default(),
            wanted,
            showing,
            narrow: Cell::default(),
            notice,
            missing,
        }
    }
    fn assign(
        &self,
        key: &StateKey,
        names: &mut Vec<String>,
        fleet: &LocalFleetSnapshot,
    ) -> Option<StateKey> {
        if fleet.connection_id != key.connection || fleet.owner.id != key.host {
            return None;
        }
        let YardKey::Name(name) = key.yard.as_ref()? else {
            return None;
        };
        let yard = fleet.owner.yard(name).filter(|yard| yard.id.is_some())?;
        let mut key = key.clone();
        key.yard = Some(yard.key());
        self.wanted
            .borrow_mut()
            .extend(names.drain(..).map(|name| (key.clone(), name)));
        Some(key)
    }

    // The operation bar can be replaced before the navigator finishes reading the host.
    pub(super) fn retire(&self, op: &mut Operation, model: &Model) {
        if op.command != "init"
            || op.outcome != Some(subyard_veranda::operation::Outcome::Completed)
            || op.next_apps.is_empty()
        {
            return;
        }
        if let Some((_, ended)) = self
            .ended
            .borrow()
            .as_ref()
            .filter(|(key, _)| *key == op.key)
        {
            self.unplaced.borrow_mut().push(Creation {
                key: op.key.clone(),
                ended: *ended,
                profiles: std::mem::take(&mut op.next_apps),
            });
            self.settle_choices(model);
        }
    }

    pub(super) fn settle_choices(&self, model: &Model) {
        self.unplaced.borrow_mut().retain_mut(|creation| {
            let Some(host) = model
                .hosts
                .iter()
                .find(|h| h.connection == creation.key.connection)
            else {
                return false;
            };
            let Some(fleet) = host
                .snapshot
                .as_ref()
                .filter(|s| s.read.since(creation.ended))
            else {
                return true;
            };
            // Only the first fresh list can identify this creation. The name may be reused later.
            self.assign(&creation.key, &mut creation.profiles, fleet);
            false
        });
    }

    fn show_notice(&self, key: Option<StateKey>) {
        let wanted = self.wanted.borrow();
        let names = wanted
            .iter()
            .filter(|(k, _)| Some(k) == key.as_ref())
            .map(|(_, profile)| match profile.as_str() {
                "herdr" => "Herdr",
                "orca" => "Orca",
                other => other,
            })
            .collect::<Vec<_>>();
        self.showing.replace(key);
        self.notice.set_visible(!names.is_empty());
        rows::set_text(
            &self.missing,
            &format!(
                "Chosen for this yard, not turned on yet: {}.",
                names.join(", ")
            ),
        );
    }
    pub fn reset(&self) {
        self.invalidate();
        self.answer.take();
        self.clear();
    }
    fn cancel_timer(&self) {
        if !self
            .timer
            .borrow()
            .as_ref()
            .is_some_and(|(_, read, _)| matches!(read, Read::Result(_)))
        {
            self.stop_timer();
        }
    }
    fn stop_timer(&self) {
        if let Some((_, _, timer)) = self.timer.take() {
            timer.remove();
        }
    }
    pub fn invalidate(&self) {
        self.asked.set(Asked::default());
        self.request.take();
        self.pending.set(false);
        self.cancel_timer();
    }
    fn clear(&self) {
        self.status.set_visible_child_name("about");
        self.drawn.take();
        self.services
            .borrow_mut()
            .update(&self.content, vec![], |_| unreachable!());
        self.switches
            .borrow_mut()
            .update(&self.tools, vec![], |_| unreachable!());
        self.note.set_visible(false);
        self.people
            .borrow_mut()
            .update(&self.computers, vec![], |_| unreachable!());
        self.others.set_visible(false);
        self.another.set_sensitive(false);
        self.save.set_sensitive(false);
    }
    fn say(&self, message: &str) {
        rows::set_text(&self.message, message);
        self.message.set_visible(!message.is_empty());
    }
    pub fn fold(self: &Rc<Self>, point: &adw::Breakpoint) {
        point.add_setter(
            &self.notice,
            "orientation",
            Some(&Orientation::Vertical.to_value()),
        );
        let fold = |narrow| {
            let view = Rc::downgrade(self);
            move |_: &adw::Breakpoint| {
                if let Some(view) = view.upgrade() {
                    view.narrow.set(narrow);
                    if let Some((_, controls, page)) = view.drawn.borrow().as_ref() {
                        view.draw(page, *controls);
                    }
                }
            }
        };
        point.connect_apply(fold(true));
        point.connect_unapply(fold(false));
    }

    fn draw(&self, page: &apps::Page, controls: Controls) {
        let mut report = page.unread.clone().unwrap_or_default();
        self.say(&report);
        let mut services = self.services.borrow_mut();
        services.update(
            &self.content,
            page.apps.iter().map(|a| a.id.clone()).collect(),
            |_| Service::new(&self.sender),
        );
        for ((_, line), app) in services.iter().zip(&page.apps) {
            line.set(app, &self.sender, controls, self.narrow.get(), &mut report);
        }
        let tools = page.tools.as_deref().unwrap_or_default();
        let mut switches = self.switches.borrow_mut();
        switches.update(
            &self.tools,
            tools.iter().map(|t| t.name.clone()).collect(),
            |_| SwitchLine::new(&self.sender, rows::row()),
        );
        for ((_, line), tool) in switches.iter().zip(tools) {
            let name = veranda_lib::actions::ToolId::parse(&tool.name)
                .map_or_else(|_| tool.name.clone(), |id| id.name());
            line.set(&name, tool.sentence, Some(&tool.switch), controls);
            report.push_str(&format!("\n{name} — {}", tool.sentence));
        }
        let note = match &page.tools {
            Err(reason) => {
                report.push_str(reason);
                reason.as_str()
            }
            Ok(t) if t.is_empty() => "No coding tools are listed for this yard.",
            _ => "Sign in to a tool in its app.",
        };
        rows::set_text(&self.note, note);
        self.note.set_visible(true);
        let none = vec![];
        let computers = page.computers.as_ref().unwrap_or(&none);
        let mut people = self.people.borrow_mut();
        people.update(
            &self.computers,
            computers
                .iter()
                .map(|one| one.fingerprint.clone())
                .collect(),
            |_| PersonLine::new(&self.sender),
        );
        report.push_str("\n\nComputers with access");
        for ((_, line), one) in people.iter().zip(computers) {
            line.set(one, controls);
            report.push_str(&format!("\n{} — {}", one.name, one.text));
        }
        self.computers.set_visible(!computers.is_empty());
        let others = match &page.computers {
            Err(reason) => Some(reason.as_str()),
            Ok(list) if list.is_empty() && page.others.is_none() => {
                Some("No other computer has access to this yard.")
            }
            Ok(_) => page.others,
        };
        rows::set_text(&self.others, others.unwrap_or_default());
        self.others.set_visible(others.is_some());
        self.another
            .set_sensitive(controls == Controls::Open && page.computers.is_ok());
        self.save.set_sensitive(true);
        self.report.replace(report);
    }
}
fn earlier(reading: bool) -> &'static str {
    if reading {
        "These are earlier results. Checking again…"
    } else {
        "These are earlier results."
    }
}
impl Window {
    pub(super) fn apps_open(&self) -> bool {
        self.front.get() == Front::Object
            && self.stack.visible_child_name().as_deref() == Some("Apps")
    }
    pub(super) fn detect_apps(&self) {
        if !self.apps.detecting.replace(true) {
            self.worker.borrow().detect_apps();
        }
    }
    pub(super) fn render_apps(&self, model: &Model, settings: Option<&Part<Vec<Setting>>>) {
        let view = &self.apps;
        if !self.apps_open() {
            view.invalidate();
            return;
        }
        let (Some(yard), Some(snapshot)) = (model.yard(), model.host().snapshot.as_ref()) else {
            return;
        };
        view.show_notice(model.state_key());
        if view.installed.get().is_none() {
            self.detect_apps();
        }
        let basis = model.basis();
        view.sender.set(self.callback(basis.clone()));
        let checking = self.checking_here(model);
        if let Some(b) = basis.as_ref().filter(|_| !checking) {
            if view.request.borrow().as_ref() != Some(b) {
                view.request.replace(Some(b.clone()));
                view.pending.set(true);
                view.serial.set(view.serial.get() + 1);
                self.worker.borrow().apps(b.clone(), view.serial.get());
            }
        }
        let answer = view.answer.borrow();
        let Some((b, result)) = answer
            .as_ref()
            .filter(|(b, _)| model.standing(b) != Standing::Other)
        else {
            view.clear();
            view.say("Checking apps…");
            return;
        };
        let apps = match result {
            Ok(a) => a,
            Err(e) => {
                view.clear();
                view.say(&e.plain());
                return;
            }
        };
        if basis.as_ref() == Some(b) && !view.pending.get() && !checking {
            if let Ok(list) = apps.resources.value() {
                view.wanted.borrow_mut().retain(|(key, profile)| {
                    apps.host != key.host
                        || apps.connection != key.connection
                        || apps.yard != key.yard
                        || !list
                            .resources
                            .iter()
                            .any(|r| r.profile == *profile && apps::position(r) == Some(true))
                });
                view.show_notice(model.state_key());
            }
        }
        let slow = self.slow.borrow();
        let parts = known(model, &slow)
            .filter(|(current, _)| *current)
            .map(|(_, parts)| parts);
        let operation = self.operation.borrow();
        let key = model.state_key();
        let running = operation
            .as_ref()
            .filter(|op| op.submitted() && Some(&op.key) == key.as_ref());
        let ended = view
            .ended
            .borrow()
            .as_ref()
            .filter(|(k, _)| Some(k) == key.as_ref())
            .map(|(_, time)| *time);
        let links = key.as_ref().map_or_else(Connections::default, |key| {
            self.links(model, key, Some(apps))
        });
        let facts = Facts {
            connection: model.selection.connection_id.as_deref(),
            yard,
            seen: snapshot.read,
            operation: running.map(|op| Running {
                command: &op.command,
                arguments: &op.arguments,
            }),
            ended,
            apps,
            readiness: parts.and_then(|slow| slow.readiness.as_ref()),
            checked: parts.map_or(apps.read, |slow| slow.read),
            asked: &view.asked.get(),
            settings,
            installed: &view.installed.get().unwrap_or_default(),
            connections: &links,
        };
        let Some(page) = apps::page(&facts).filter(|_| apps.host == snapshot.owner.id) else {
            view.clear();
            view.say("The yard changed. Refresh to check its apps.");
            return;
        };
        let current = basis.as_ref() == Some(b) && !view.pending.get() && !checking;
        let stale = !current || ended.is_some_and(|time| !apps.read.since(time));
        view.status.set_visible_child_name(if !stale {
            "about"
        } else if basis.is_some() && (checking || view.pending.get())
            || current && page.outdated.is_some()
            || model.host().phase != subyard_veranda::model::Phase::Idle
        {
            "checking"
        } else {
            "earlier"
        });
        let controls = if stale {
            Controls::Earlier
        } else if self.gates(model).changes.open {
            Controls::Open
        } else {
            Controls::ReadOnly
        };
        let again = page.outdated.or(page.unchecked);
        let list = page.outdated.is_some();
        let mut drawn = view.drawn.borrow_mut();
        match drawn.as_mut() {
            Some((old, mode, shown)) if old == b && stale => {
                // Keep all the previous lines, including checks that can still be expanded.
                let finished = running.is_none() && ended.is_some() && shown.finish_change();
                if finished || *mode != controls {
                    view.draw(shown, controls);
                    *mode = controls;
                }
            }
            Some((old, mode, shown)) if old == b && *mode == controls && *shown == page => {}
            _ => {
                view.draw(&page, controls);
                *drawn = Some((b.clone(), controls, page));
            }
        }
        if !current {
            view.cancel_timer();
            return;
        }
        if running.is_none() && !stale {
            self.go_on_later();
        }
        if let Some(again) = again {
            self.again(
                again,
                if list {
                    Read::Services(b.clone())
                } else {
                    Read::Readiness(b.clone())
                },
            );
        } else {
            view.cancel_timer();
        }
    }
    fn checking_here(&self, model: &Model) -> bool {
        self.apps
            .checking
            .borrow()
            .as_ref()
            .is_some_and(|(request, _)| {
                self.operation.borrow().as_ref().is_some_and(|op| {
                    op.request == *request && Some(&op.key) == model.state_key().as_ref()
                })
            })
    }

    pub(super) fn schedule_app_result(&self) {
        let next = self
            .operation
            .borrow()
            .as_ref()
            .and_then(|op| op.app_retry.map(|again| (again, op.request)));
        if let Some((again, request)) = next {
            self.again(again, Read::Result(request));
        } else if self
            .apps
            .timer
            .borrow()
            .as_ref()
            .is_some_and(|(_, read, _)| matches!(read, Read::Result(_)))
        {
            self.apps.stop_timer();
        }
    }

    fn again(&self, again: Again, read: Read) {
        if self
            .apps
            .timer
            .borrow()
            .as_ref()
            .is_some_and(|(waiting, target, _)| {
                (*waiting == again && *target == read)
                    || matches!(target, Read::Result(_))
                        && !matches!(read, Read::Result(_))
                        && self
                            .operation
                            .borrow()
                            .as_ref()
                            .is_some_and(|op| op.app_retry.is_some())
            })
        {
            return;
        }
        self.apps.stop_timer();
        let weak = self.weak.borrow().clone();
        let target = read.clone();
        let pause = again.pause;
        #[cfg(test)]
        let pause = if matches!(read, Read::Result(_)) {
            std::time::Duration::from_millis(if std::env::var_os("VERANDA_SLOW_RETRY").is_some() {
                1800
            } else {
                100
            })
        } else {
            pause
        };
        let timer = glib::timeout_add_local_once(pause, move || {
            let Some(view) = weak.upgrade() else { return };
            view.apps.timer.take();
            if view.closing.get() {
                return;
            }
            let (basis, list) = match target {
                Read::Services(basis) => (basis, true),
                Read::Readiness(basis) => (basis, false),
                Read::Result(request) => {
                    if let Some(op) = view
                        .operation
                        .borrow_mut()
                        .as_mut()
                        .filter(|op| op.request == request && op.app_retry == Some(again))
                    {
                        op.retry_apps(again);
                        view.read_app_result(op);
                    }
                    return;
                }
            };
            if !view.apps_open() || view.model.borrow().standing(&basis) != Standing::Current {
                return;
            }
            let mut asked = view.apps.asked.get();
            if list {
                asked.apps.begin(&again);
                view.worker.borrow().apps(basis, view.apps.serial.get());
            } else {
                asked.yard.begin(&again);
                view.worker.borrow().slow_parts(basis);
            }
            view.apps.asked.set(asked);
        });
        self.apps.timer.replace(Some((again, read, timer)));
    }
    // A result read belongs to the operation, so changing tabs cannot cancel it.
    // Share its answer with the page only if that inventory is still current.
    pub(super) fn read_app_result(&self, op: &Operation) {
        let model = self.model.borrow();
        let basis = model
            .basis()
            .filter(|_| self.apps_open() && model.state_key().as_ref() == Some(&op.key));
        self.apps.checking.replace(Some((op.request, basis)));
        self.worker
            .borrow()
            .verify_apps(op.request, op.scope.clone());
    }

    fn observe_apps(&self, op: &mut Operation, apps: &YardApps) -> bool {
        let ended = self.apps.ended.borrow();
        let Some((_, time)) = ended.as_ref().filter(|(key, _)| key == &op.key) else {
            return false;
        };
        op.apps_read(*time, apps)
    }

    pub(super) fn app_result(&self, request: u64, answer: Reply) {
        if !self
            .apps
            .checking
            .borrow()
            .as_ref()
            .is_some_and(|(id, _)| *id == request)
        {
            return;
        }
        let (_, basis) = self.apps.checking.take().unwrap();
        let mut looks = false;
        let mut operations = self.operation.borrow_mut();
        if let Some(op) = operations.as_mut().filter(|op| op.request == request) {
            let accepted = answer
                .as_ref()
                .is_ok_and(|apps| self.observe_apps(op, apps));
            if !accepted && op.finding.is_none() {
                op.finding = Some(Finding::Unread);
            }
            if let Some(b) = basis.filter(|b| {
                accepted && self.apps_open() && self.model.borrow().standing(b) == Standing::Current
            }) {
                self.apps.serial.set(self.apps.serial.get() + 1);
                self.apps.pending.set(false);
                self.apps.request.replace(Some(b.clone()));
                self.apps.answer.replace(Some((b, answer)));
                looks = true;
            }
        }
        drop(operations);
        if looks {
            self.look();
        }
        self.render();
    }

    pub(super) fn apps_answer(&self, basis: Basis, serial: u64, answer: Reply) {
        if serial != self.apps.serial.get() || self.apps.request.borrow().as_ref() != Some(&basis) {
            return;
        }
        self.apps.pending.set(false);
        if self.model.borrow().standing(&basis) == Standing::Current {
            if let (Ok(apps), Some(op)) = (&answer, self.operation.borrow_mut().as_mut()) {
                self.observe_apps(op, apps);
            }
            self.apps.answer.replace(Some((basis, answer)));
            self.look();
        }
        self.render();
    }
    pub(super) fn app_action(&self, basis: Option<&Basis>, action: apps::Action) {
        match action {
            apps::Action::Plan(plan) => {
                let again = Action::App(Box::new(apps::Action::Plan(plan.clone())));
                if self.disconnect_first(plan.command(), plan.arguments(), again) {
                    return;
                }
                if let Err(reason) = self.app_plan(basis, &plan) {
                    self.notice(&reason);
                }
            }
            apps::Action::ShowOperation => self.show_operation(),
            apps::Action::ShowProjects => self.stack.set_visible_child_name("Overview"),
            apps::Action::Get(url) => gtk::UriLauncher::new(url).launch(
                Some(&self.window),
                gio::Cancellable::NONE,
                |_| {},
            ),
            apps::Action::CheckAgain => self.action(basis, Action::CheckApps),
            apps::Action::Do(what) => self.link(basis, what),
        }
    }
    pub(super) fn app_plan(&self, basis: Option<&Basis>, plan: &apps::Plan) -> Result<(), String> {
        if self.apps.pending.get() {
            return Err("Checking apps…".into());
        }
        let scope = self.scope();
        if &(
            scope.connection.clone(),
            self.model.borrow().yard().map(LocalYard::key),
        ) != plan.yard()
        {
            return Err(operations::GONE.into());
        }
        self.request_plan(
            basis,
            scope,
            (plan.command().into(), plan.arguments().to_vec(), None),
            false,
        )?;
        if let Some(op) = self.operation.borrow_mut().as_mut() {
            op.app_change = plan.app_change;
            op.ends = plan.ends().map(Into::into);
            op.fingerprint.clone_from(&plan.fingerprint);
            op.after.clone_from(&plan.then);
        }
        Ok(())
    }
    // Until the host confirms the new identity, Refresh can still settle this creation.
    pub(super) fn verified_apps(&self, op: &mut Operation, verified: Option<&Verified>) {
        if op.command != "init" || !matches!(op.finding, Some(Finding::Confirmed | Finding::Silent))
        {
            return;
        }
        let Some(key) =
            verified.and_then(|now| self.apps.assign(&op.key, &mut op.next_apps, &now.fleet))
        else {
            return;
        };
        if op.from == self.model.borrow().opened() {
            self.apps.arrival.replace(Some(Arrive {
                request: op.request,
                key,
                opened: op.from.clone(),
            }));
        }
    }

    // Verification and the navigator refresh can finish in either order. Only navigation
    // depends on the user staying here. The choices already belong to the new yard.
    pub(super) fn arrive(&self) {
        let Some(arrival) = self.apps.arrival.take() else {
            return;
        };
        if self.closing.get()
            || self.front.get() != Front::Object
            || self.flow.borrow().is_some()
            || self.model.borrow().opened() != arrival.opened
            || !self
                .operation
                .borrow()
                .as_ref()
                .is_some_and(|op| op.request == arrival.request)
        {
            return;
        }
        if let Some(dialog) = self.window.visible_dialog() {
            // The creation review may still be closing.
            if dialog == *self.plan.dialog && !self.plan.open() {
                self.apps.arrival.replace(Some(arrival));
            }
            return;
        }
        if self.model.borrow().find(&arrival.key).is_none() {
            let model = self.model.borrow();
            let waiting = self.apps.ended.borrow().as_ref().is_some_and(|(_, time)| {
                model
                    .host()
                    .snapshot
                    .as_ref()
                    .is_none_or(|snapshot| !snapshot.read.since(*time))
            });
            // Refresh keeps the previous error visible while it reads the host.
            if model.host().phase == subyard_veranda::model::Phase::Reading
                || waiting && model.host().error().is_none()
            {
                self.apps.arrival.replace(Some(arrival));
            }
            return;
        }
        self.choose(arrival.key.connection, arrival.key.yard);
        self.stack.set_visible_child_name("Apps");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn earlier_results_say_checking_only_during_a_read() {
        assert_eq!(super::earlier(false), "These are earlier results.");
        assert_eq!(
            super::earlier(true),
            "These are earlier results. Checking again…"
        );
    }
}
