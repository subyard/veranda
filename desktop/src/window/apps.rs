//! Reads belong to the open yard or to the switch being checked. Local detection is shared.
use super::app_rows::{Service, SwitchLine};
use super::rows::{boxed, heading, page_head, quiet_text};
use super::*;
use std::time::Instant;
use subyard_veranda::apps::{self, Again, Asked, Connections, Facts, Running};
use subyard_veranda::result::Finding;
use veranda_lib::client::{Verified, YardApps};
use veranda_lib::installed::Installed;

#[derive(Clone, PartialEq, Eq)]
enum Read {
    Services(Basis),
    Readiness(Basis),
    Result(u64),
    Creation(Basis),
}
type Reply = Result<YardApps, NativeError>;
struct Chain {
    waiting: apps::Tries,
    since: Instant,
    request: u64,
    key: StateKey,
    profiles: Vec<String>,
    opened: subyard_veranda::operation::Opened,
}
pub(super) struct Apps {
    pub root: gtk::ScrolledWindow,
    message: gtk::Label,
    content: gtk::Box,
    services: RefCell<rows::Rows<String, Service>>,
    tools: gtk::ListBox,
    switches: RefCell<rows::Rows<String, SwitchLine>>,
    note: gtk::Label,
    sender: action::Sender,
    report: Rc<RefCell<String>>,
    save: gtk::Button,
    pending: Cell<bool>,
    serial: Cell<u64>,
    drawn: RefCell<Option<(Basis, bool, apps::Page)>>,
    pub installed: Cell<Option<Installed>>,
    pub detecting: Cell<bool>,
    pub ended: RefCell<Option<(StateKey, Instant)>>,
    asked: Cell<Asked>,
    request: RefCell<Option<Basis>>,
    pub(super) answer: RefCell<Option<(Basis, Reply)>>,
    timer: RefCell<Option<(Again, Read, glib::SourceId)>>,
    checking: RefCell<Option<(u64, Option<Basis>)>>,
    chain: RefCell<Option<Chain>>,
    skipped: Rc<RefCell<Vec<(StateKey, String)>>>,
    showing: Rc<RefCell<Option<StateKey>>>,
    notice: gtk::Box,
    missing: gtk::Label,
}
impl Apps {
    pub fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        page_head(&page, "Apps")
            .set_text("Apps that open this yard: agent workspaces and editors on your computer.");
        let content = gtk::Box::new(Orientation::Vertical, 16);
        let message = quiet_text("");
        let notice = gtk::Box::new(Orientation::Vertical, 6);
        let missing = quiet_text("");
        notice.append(&missing);
        let dismiss = gtk::Button::with_label("Dismiss notice");
        dismiss.set_halign(gtk::Align::Start);
        notice.append(&dismiss);
        notice.set_visible(false);
        page.append(&notice);
        let skipped = Rc::new(RefCell::new(Vec::<(StateKey, String)>::new()));
        let showing = Rc::new(RefCell::new(None));
        let (items, key, panel) = (skipped.clone(), showing.clone(), notice.downgrade());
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
        let send = sender.clone();
        let report = Rc::new(RefCell::new(String::new()));
        let (buttons, _) = bottom::buttons(8, true);
        let again = gtk::Button::with_label("Check again");
        again.connect_clicked(move |_| send.send(Action::CheckApps));
        buttons.append(&again);
        let save = gtk::Button::with_label("Save report");
        let text = report.clone();
        save.connect_clicked(move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            let chooser = gtk::FileDialog::builder().initial_name("apps.txt").build();
            let bytes = visible(&text.borrow()).into_owned().into_bytes();
            let weak = button.downgrade();
            chooser.save(parent.as_ref(), gio::Cancellable::NONE, move |answer| {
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
            });
        });
        buttons.append(&save);
        page.append(&buttons);
        Self {
            root: clamped(&page),
            content,
            services: RefCell::default(),
            tools,
            switches: RefCell::default(),
            message,
            note,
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
            chain: RefCell::default(),
            skipped,
            showing,
            notice,
            missing,
        }
    }
    fn skip(&self, key: &StateKey, profiles: impl IntoIterator<Item = String>) {
        let mut items = self.skipped.borrow_mut();
        for profile in profiles {
            let item = (key.clone(), profile);
            if !items.contains(&item) {
                items.push(item);
            }
        }
    }
    fn show_notice(&self, key: Option<StateKey>) {
        let skipped = self.skipped.borrow();
        let names = skipped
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
        rows::set_text(&self.missing, &format!("Not set up: {}.", names.join(", ")));
    }
    fn failed(&self, op: &mut Operation) {
        self.skip(
            &op.key,
            op.chosen_app
                .take()
                .into_iter()
                .chain(std::mem::take(&mut op.next_apps)),
        );
    }
    pub fn reset(&self) {
        self.invalidate();
        self.answer.take();
        self.clear();
    }
    fn cancel_timer(&self) {
        if !self.timer.borrow().as_ref().is_some_and(|(_, read, _)| {
            matches!(read, Read::Result(_))
                || matches!(read, Read::Creation(_)) && self.chain.borrow().is_some()
        }) {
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
        self.drawn.take();
        self.services
            .borrow_mut()
            .update(&self.content, vec![], |_| unreachable!());
        self.switches
            .borrow_mut()
            .update(&self.tools, vec![], |_| unreachable!());
        self.note.set_visible(false);
        self.save.set_sensitive(false);
    }
    fn say(&self, message: &str) {
        rows::set_text(&self.message, message);
        self.message.set_visible(!message.is_empty());
    }
    fn draw(&self, page: &apps::Page, enabled: bool) {
        let mut report = page.unread.clone().unwrap_or_default();
        self.say(&report);
        let mut services = self.services.borrow_mut();
        services.update(
            &self.content,
            page.apps.iter().map(|a| a.id.clone()).collect(),
            |_| Service::new(&self.sender),
        );
        for ((_, line), app) in services.iter().zip(&page.apps) {
            line.set(app, &self.sender, enabled, &mut report);
        }
        let tools = page.tools.as_deref().unwrap_or_default();
        let mut switches = self.switches.borrow_mut();
        switches.update(
            &self.tools,
            tools.iter().map(|t| t.name.clone()).collect(),
            |_| SwitchLine::new(&self.sender),
        );
        for ((_, line), tool) in switches.iter().zip(tools) {
            let name = veranda_lib::actions::ToolId::parse(&tool.name)
                .map_or_else(|_| tool.name.clone(), |id| id.name());
            line.set(&name, tool.sentence, Some(&tool.switch), enabled);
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
                view.skipped.borrow_mut().retain(|(key, profile)| {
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
            connections: &Connections::default(),
        };
        let Some(mut page) = apps::page(&facts).filter(|_| apps.host == snapshot.owner.id) else {
            view.clear();
            view.say("The yard changed. Refresh to check its apps.");
            return;
        };
        let current = basis.as_ref() == Some(b) && !view.pending.get() && !checking;
        if !current {
            page.unread = Some(
                earlier(
                    checking
                        || view.pending.get()
                        || model.host().phase != subyard_veranda::model::Phase::Idle,
                )
                .into(),
            );
        }
        let enabled = current && self.gates(model).changes.open;
        let again = page.outdated.or(page.unchecked);
        let list = page.outdated.is_some();
        let same = view
            .drawn
            .borrow()
            .as_ref()
            .is_some_and(|(old, open, shown)| old == b && *open == enabled && shown == &page);
        if !same {
            view.draw(&page, enabled);
            view.drawn.replace(Some((b.clone(), enabled, page)));
        }
        if !current {
            view.cancel_timer();
            return;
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
        use subyard_veranda::operation::Outcome;
        if let Some(op) = self.operation.borrow_mut().as_mut().filter(|op| {
            op.command != "init"
                && (op.chosen_app.is_some() || !op.next_apps.is_empty())
                && matches!(
                    op.outcome,
                    Some(
                        Outcome::Failed(_)
                            | Outcome::Unknown
                            | Outcome::NotPlanned(_)
                            | Outcome::ReviewEnded
                            | Outcome::NotSubmitted(_)
                    )
                )
        }) {
            self.apps.failed(op);
            self.apps.show_notice(self.model.borrow().state_key());
        }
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
                    || matches!(target, Read::Creation(_))
                        && !matches!(read, Read::Creation(_))
                        && self.apps.chain.borrow().is_some()
                    || matches!(target, Read::Result(_))
                        && !matches!(read, Read::Result(_) | Read::Creation(_))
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
        let pause = if matches!(read, Read::Result(_) | Read::Creation(_)) {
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
                Read::Creation(basis) => {
                    let mut chain = view.apps.chain.borrow_mut();
                    if let Some(chain) = chain
                        .as_mut()
                        .filter(|_| view.model.borrow().standing(&basis) == Standing::Current)
                    {
                        chain.waiting.begin(&again);
                    } else {
                        return;
                    }
                    drop(chain);
                    view.read(true);
                    return;
                }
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
        if !op.apps_read(*time, apps) {
            return false;
        }
        if op.app_retry.is_none() {
            if op.finding == Some(Finding::Denied) {
                self.apps.failed(op);
                self.apps.chain.take();
            } else if !op.next_apps.is_empty() && op.from == self.model.borrow().opened() {
                self.apps.chain.replace(Some(Chain {
                    waiting: Default::default(),
                    since: Instant::now(),
                    request: op.request,
                    key: op.key.clone(),
                    profiles: std::mem::take(&mut op.next_apps),
                    opened: op.from.clone(),
                }));
            }
            op.chosen_app = None;
        }
        true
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
        let mut operations = self.operation.borrow_mut();
        if let Some(op) = operations.as_mut().filter(|op| op.request == request) {
            let accepted = answer
                .as_ref()
                .is_ok_and(|apps| self.observe_apps(op, apps));
            if !accepted && op.finding.is_none() {
                op.finding = Some(Finding::Unread);
                self.apps.failed(op);
            }
            if let Some(b) = basis.filter(|b| {
                accepted && self.apps_open() && self.model.borrow().standing(b) == Standing::Current
            }) {
                self.apps.serial.set(self.apps.serial.get() + 1);
                self.apps.pending.set(false);
                self.apps.request.replace(Some(b.clone()));
                self.apps.answer.replace(Some((b, answer)));
            }
        }
        drop(operations);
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
        }
        self.render();
    }
    pub(super) fn app_action(&self, basis: Option<&Basis>, action: apps::Action) {
        match action {
            apps::Action::Plan(plan) => {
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
            apps::Action::NotYet => {}
        }
    }
    fn app_plan(&self, basis: Option<&Basis>, plan: &apps::Plan) -> Result<(), String> {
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
            op.chosen_app = None;
            op.next_apps.clear();
            op.app_change = plan.app_change;
            op.ends = plan.ends().map(Into::into);
        }
        Ok(())
    }
    pub(super) fn leave_chain(&self) {
        self.apps.chain.take();
        if let Some(op) = self.operation.borrow_mut().as_mut() {
            op.chosen_app = None;
            op.next_apps.clear();
        }
    }
    // Carry choices forward only from a completed operation verified on the same host.
    pub(super) fn verified_apps(&self, op: &mut Operation, verified: Option<&Verified>) {
        let profiles = std::mem::take(&mut op.next_apps);
        if op.command == "start" && op.finding != Some(Finding::Confirmed) {
            self.apps.skip(&op.key, profiles);
            self.apps.show_notice(self.model.borrow().state_key());
            return;
        }
        let Some(now) = verified else {
            return;
        };
        let Some(yard) = op
            .scope
            .yard
            .as_deref()
            .and_then(|name| now.fleet.owner.yard(name))
        else {
            return;
        };
        if yard.id.is_none()
            || op.key.host != now.fleet.owner.id
            || op.from != self.model.borrow().opened()
        {
            return;
        }
        let mut key = op.key.clone();
        if op.command == "start" && op.key.yard != Some(yard.key()) {
            self.apps.skip(&op.key, profiles);
            return;
        }
        if !matches!(op.command.as_str(), "init" | "start")
            || op.finding != Some(Finding::Confirmed)
        {
            return;
        }
        key.yard = Some(yard.key());
        self.apps.chain.replace(Some(Chain {
            waiting: Default::default(),
            since: Instant::now(),
            request: op.request,
            key,
            profiles,
            opened: op.from.clone(),
        }));
    }
    // Verification and the navigator refresh are independent. Wait for both, then use
    // the same plan path and focus rule as a press on a switch.
    pub(super) fn continue_apps(&self) {
        let Some(mut chain) = self.apps.chain.take() else {
            return;
        };
        if self.closing.get()
            || self.front.get() != Front::Object
            || self.flow.borrow().is_some()
            || self.model.borrow().opened() != chain.opened
            || !self
                .operation
                .borrow()
                .as_ref()
                .is_some_and(|op| op.request == chain.request)
        {
            return;
        }
        if self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(|op| op.app_retry.is_some() || op.verifying())
        {
            self.apps.chain.replace(Some(chain));
            return;
        }
        if let Some(dialog) = self.window.visible_dialog() {
            // A fast operation can finish during the previous review's closing animation.
            // Only that review can defer the next one. Any other dialog ends the sequence.
            if dialog == *self.plan.dialog && !self.plan.open() {
                self.apps.chain.replace(Some(chain));
            }
            return;
        }
        if chain.opened.1.as_ref() != Some(&chain.key) {
            let found = self.model.borrow().find(&chain.key).is_some();
            if !found {
                let model = self.model.borrow();
                let waiting = self.apps.ended.borrow().as_ref().is_some_and(|(_, time)| {
                    model
                        .host()
                        .snapshot
                        .as_ref()
                        .is_none_or(|snapshot| !snapshot.read.since(*time))
                });
                if waiting && model.host().error().is_none() {
                    self.apps.chain.replace(Some(chain));
                } else {
                    self.skip_chain(chain);
                }
                return;
            }
            self.choose(chain.key.connection.clone(), chain.key.yard.clone());
            self.stack.set_visible_child_name("Apps");
            chain.opened = self.model.borrow().opened();
            self.apps.chain.replace(Some(chain));
            return;
        }
        if !self.apps_open() {
            return;
        }
        let Some(basis) = self.model.borrow().basis() else {
            if failure(self.model.borrow().host()).is_none() {
                self.apps.chain.replace(Some(chain));
            } else {
                self.skip_chain(chain);
            }
            return;
        };
        let answer = self.apps.answer.borrow();
        let Some((_, result)) = answer.as_ref().filter(|(b, _)| b == &basis) else {
            self.apps.chain.replace(Some(chain));
            return;
        };
        let Ok(apps) = result else {
            drop(answer);
            self.skip_chain(chain);
            return;
        };
        if self.apps.pending.get() || self.checking_here(&self.model.borrow()) {
            self.apps.chain.replace(Some(chain));
            return;
        }
        if apps.host != chain.key.host
            || apps.yard != chain.key.yard
            || apps.connection != chain.key.connection
        {
            self.skip_chain(chain);
            return;
        }
        if self
            .apps
            .ended
            .borrow()
            .as_ref()
            .is_some_and(|(key, time)| key == &chain.key && !apps.read.since(*time))
        {
            self.apps.chain.replace(Some(chain));
            return;
        }
        let Ok(list) = apps.resources.value() else {
            drop(answer);
            self.skip_chain(chain);
            return;
        };
        use subyard_veranda::status::{yard_state, YardState};
        let state = self.model.borrow().yard().map(|y| yard_state(y, None));
        let started = self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(|op| op.command == "start");
        if state == Some(YardState::Stopped) && !list.running && !started {
            drop(answer);
            if self
                .request_plan(
                    Some(&basis),
                    self.scope(),
                    ("start".into(), vec![], None),
                    false,
                )
                .is_ok()
            {
                self.operation.borrow_mut().as_mut().unwrap().next_apps = chain.profiles;
            } else {
                self.skip_chain(chain);
            }
            return;
        }
        if !list.running || state != Some(YardState::Running) {
            drop(answer);
            if let Some(again) = chain.waiting.after_change(chain.since) {
                self.apps.chain.replace(Some(chain));
                self.again(again, Read::Creation(basis));
            } else {
                self.skip_chain(chain);
            }
            return;
        }
        let mut profiles = chain.profiles.into_iter();
        let plan = profiles.find_map(|profile| {
            if let Some(plan) = apps::start(apps, &profile) {
                return Some((profile, plan));
            }
            if !list
                .resources
                .iter()
                .any(|r| r.profile == profile && apps::position(r) == Some(true))
            {
                self.apps.skip(&chain.key, [profile]);
            }
            None
        });
        drop(answer);
        if let Some((profile, plan)) = plan {
            if self.app_plan(Some(&basis), &plan).is_ok() {
                let mut operations = self.operation.borrow_mut();
                let op = operations.as_mut().unwrap();
                op.chosen_app = Some(profile);
                op.next_apps = profiles.collect();
            } else {
                self.apps
                    .skip(&chain.key, std::iter::once(profile).chain(profiles));
            }
        }
        self.apps.show_notice(self.model.borrow().state_key());
    }
    fn skip_chain(&self, chain: Chain) {
        self.apps.skip(&chain.key, chain.profiles);
        self.apps.show_notice(self.model.borrow().state_key());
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
