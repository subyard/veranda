//! The apps of this computer and the open yard: what is asked here, and what follows from the
//! answers. What they mean is `subyard_veranda::linking`.
use super::device::DeviceDialog;
use super::*;
use subyard_veranda::apps::{self, Connections};
use subyard_veranda::linking::{
    self, After, Answer, App, Do, Job, Memory, Outcome, Pair, Target, To,
};
use subyard_veranda::operation::Asked;
use subyard_veranda::password::{Next, Told};
use veranda_lib::client::YardApps;
use veranda_lib::connect::herdr::SERVICE_ENDS;
use veranda_lib::connect::keys::{self, Access, ComputerKey, Listed};
use veranda_lib::connect::{orca, valid_name, Running, YardRef};
use veranda_lib::protected;
use veranda_lib::resources::Resource;

/// A pairing link opens the yard, so it does not stay in the clipboard.
const LINK_STAYS: Duration = Duration::from_secs(60);
const STILL: &str = "Veranda is still busy with an app of this computer. Try again in a moment.";

struct Work {
    serial: u64,
    key: StateKey,
    job: Job,
}
/// Goes on when what it waits for is done and its yard is still open.
enum Later {
    After(After),
    Act(Action),
}
pub(super) struct Linking {
    /// What is known of each yard that was looked at.
    yards: RefCell<Vec<(StateKey, Memory)>>,
    work: RefCell<Option<Work>>,
    serial: Cell<u64>,
    /// The next look asks Herdr too: the user wants to know.
    ask: Cell<bool>,
    /// A look that had to wait.
    stale: Cell<bool>,
    /// The yard of a planned pairing link, and its request.
    linkable: RefCell<Option<(u64, orca::Target)>>,
    /// The operation whose link goes to Orca, and its yard.
    pairing: RefCell<Option<(String, StateKey, String)>>,
    next: RefCell<Option<(StateKey, Later)>>,
    waiting: Cell<bool>,
    /// The user has decided about the connection of Herdr already.
    decided: Cell<bool>,
    pub device: DeviceDialog,
}
impl Linking {
    pub fn new() -> Self {
        Self {
            yards: RefCell::default(),
            work: RefCell::default(),
            serial: Cell::default(),
            ask: Cell::default(),
            stale: Cell::default(),
            linkable: RefCell::default(),
            pairing: RefCell::default(),
            next: RefCell::default(),
            waiting: Cell::default(),
            decided: Cell::default(),
            device: DeviceDialog::new(),
        }
    }
    pub fn check_again(&self) {
        self.ask.set(true);
    }
    fn with<T>(&self, key: &StateKey, act: impl FnOnce(&mut Memory) -> T) -> T {
        let mut yards = self.yards.borrow_mut();
        let place = yards.iter().position(|(yard, _)| yard == key);
        let place = place.unwrap_or_else(|| {
            yards.push((key.clone(), Memory::default()));
            yards.len() - 1
        });
        act(&mut yards[place].1)
    }
    /// A job that the user asked for, not a look by the way.
    fn busy(&self) -> bool {
        let work = self.work.borrow();
        work.as_ref()
            .is_some_and(|work| !matches!(work.job, Job::Look { ask: false }))
    }
}

fn of<'a>(apps: Option<&'a YardApps>, profile: &str) -> Option<&'a Resource> {
    let list = apps?.resources.value().ok()?;
    list.resources.iter().find(|one| one.profile == profile)
}
/// What the host says about the yard with this key. Without its apps nobody knows what runs.
fn target(model: &Model, key: &StateKey, apps: Option<&YardApps>) -> Option<Target> {
    let scope = model.find(key)?;
    let yard = model.yard_of(&scope.connection, scope.yard.as_deref()?)?;
    let mut hosts = model.hosts.iter();
    let host = hosts.find(|host| host.connection == key.connection)?;
    let owner = &host.snapshot.as_ref()?.owner;
    let apps = apps.filter(|apps| {
        apps.host == key.host && apps.connection == key.connection && apps.yard == key.yard
    });
    let list = apps.and_then(|apps| apps.resources.value().ok());
    let running = |profile| {
        let state = of(apps, profile).and_then(|one| one.state.as_ref());
        Running::of(
            list.map(|list| list.running),
            state.map(|state| state.as_str()),
        )
    };
    let endpoint = of(apps, "orca")
        .and_then(|orca| orca.client.as_ref())
        .and_then(|client| client.endpoint.as_ref());
    let tailscale =
        endpoint.filter(|endpoint| endpoint.route == veranda_lib::protocol::AppRoute::Tailscale);
    Some(Target {
        connection: key.connection.clone(),
        name: yard.name.clone(),
        yard: YardRef::new(owner, yard),
        herdr: running("herdr"),
        orca: running("orca"),
        listed: apps
            .and_then(|apps| apps.access.value().ok())
            .map(Listed::of),
        port: tailscale.map(|endpoint| (endpoint.host.clone(), endpoint.port)),
    })
}

impl Window {
    /// For the page: what this computer knows about the yard.
    pub(super) fn links(
        &self,
        model: &Model,
        key: &StateKey,
        apps: Option<&YardApps>,
    ) -> Connections {
        target(model, key, apps).map_or_else(Connections::default, |target| {
            self.linking.with(key, |memory| memory.connections(&target))
        })
    }
    fn target(&self, key: &StateKey) -> Option<Target> {
        let answer = self.apps.answer.borrow();
        let apps = answer.as_ref().and_then(|(_, answer)| answer.as_ref().ok());
        target(&self.model.borrow(), key, apps)
    }
    fn open_yard(&self) -> Option<StateKey> {
        let key = self.model.borrow().state_key();
        key.filter(|key| key.yard.is_some())
    }
    fn is_open(&self, key: &StateKey) -> bool {
        !self.closing.get()
            && self.front.get() == Front::Object
            && self.open_yard().as_ref() == Some(key)
    }

    /// The apps of the yard were read, so what this computer has of it is looked at too.
    pub(super) fn look(&self) {
        let Some(key) = self.open_yard() else {
            return;
        };
        let apps = self.apps.answer.borrow();
        let apps = apps.as_ref().and_then(|(_, answer)| answer.as_ref().ok());
        if of(apps, "herdr").is_none() && of(apps, "orca").is_none() {
            return;
        }
        if self.linking.busy() {
            self.linking.stale.set(true);
            return;
        }
        let ask = self.linking.ask.take();
        self.start(key, Job::Look { ask });
    }
    /// One at a time. A look by the way gives way to what the user wants.
    fn start(&self, key: StateKey, job: Job) {
        if self.closing.get() {
            return;
        }
        if self.linking.busy() {
            self.notice(STILL);
            return;
        }
        let Some(target) = self.target(&key) else {
            // Nobody asked for a look by the way.
            if !matches!(job, Job::Look { ask: false }) {
                self.notice(operations::GONE);
            }
            return;
        };
        let serial = self.linking.serial.get() + 1;
        self.linking.serial.set(serial);
        self.linking.with(&key, |memory| {
            memory.working = job.working();
            if memory.working.is_some() {
                memory.said = None;
            }
        });
        self.worker.borrow().link(serial, target, job.clone());
        self.linking.work.replace(Some(Work { serial, key, job }));
        self.render_pages();
    }

    /// What a button of the page does. `basis` is what the page was made from.
    pub(super) fn link(&self, basis: Option<&Basis>, what: Do) {
        let Some(key) = self.open_yard() else {
            return;
        };
        if what.needs_host() {
            if let Some(reason) = self.refusal(basis, Function::Changes) {
                self.notice(&reason);
                return;
            }
        }
        match what {
            Do::Look => self.start(key, Job::Look { ask: true }),
            Do::CreateKey => self.start(key, Job::CreateKey),
            Do::Allow => match self.offered(&key) {
                Some(own) => self.allow(basis, &key, &own, None),
                None => self.start(key, Job::CreateKey),
            },
            Do::UseKey(other) => {
                let text = format!(
                    "Herdr then logs in to the yard with this key:\n{}",
                    other.fingerprint
                );
                self.ask_user(
                    &key,
                    ("Connect with another key?", &text),
                    ("Use this key", false),
                    move |view, key| view.connect_herdr(key, &other, None),
                );
            }
            Do::Connect(App::Herdr) => match self.offered(&key) {
                Some(own) => self.connect_herdr(&key, &own, None),
                None => self.start(key, Job::CreateKey),
            },
            Do::Connect(App::Orca) => {
                let name = self.suggested(&key, "orca");
                self.pair(basis, To::Orca(name));
            }
            Do::Device(App::Orca) => self.pair(basis, To::Clipboard),
            Do::Device(App::Herdr) => self.start(key, Job::Device),
            Do::Open(app) => self.start(key, Job::Open(app)),
            Do::Disconnect(app) => self.start(key, Job::Find(app)),
            Do::RemoveMachine(own) => {
                let text = format!(
                    "Herdr on this computer forgets “{}”. Nothing changes in a yard.",
                    own.name()
                );
                self.ask_user(
                    &key,
                    ("Remove the old entry?", &text),
                    ("Remove", true),
                    move |view, key| {
                        let own = own.clone();
                        view.start(key.clone(), Job::RemoveMachine { own, earlier: true });
                    },
                );
            }
            Do::RemoveServer(server) => {
                let text = format!(
                    "Orca on this computer forgets “{}”. Nothing changes in a yard.",
                    server.name()
                );
                self.ask_user(
                    &key,
                    ("Remove the old entry?", &text),
                    ("Remove", true),
                    move |view, key| {
                        let server = server.clone();
                        let job = Job::RemoveServer {
                            server,
                            earlier: true,
                        };
                        view.start(key.clone(), job);
                    },
                );
            }
            Do::EndService => self.ask_user(
                &key,
                ("End the Herdr service?", SERVICE_ENDS),
                ("End service", true),
                |view, key| view.start(key.clone(), Job::EndService),
            ),
        }
    }
    fn offered(&self, key: &StateKey) -> Option<ComputerKey> {
        let listed = self.target(key)?.listed;
        self.linking
            .with(key, |memory| memory.look.as_ref()?.key(listed.as_ref()))
    }
    /// The name that the host suggests, or one made from that of the yard.
    fn suggested(&self, key: &StateKey, profile: &str) -> String {
        let answer = self.apps.answer.borrow();
        let apps = answer.as_ref().and_then(|(_, answer)| answer.as_ref().ok());
        let client = of(apps, profile).and_then(|one| one.client.as_ref());
        let name = client.and_then(|client| client.name.clone());
        name.filter(|name| valid_name(name)).unwrap_or_else(|| {
            let scope = self.model.borrow().find(key);
            linking::orca_name(&scope.and_then(|scope| scope.yard).unwrap_or_default())
        })
    }
    fn allow(&self, basis: Option<&Basis>, key: &StateKey, own: &ComputerKey, then: Option<After>) {
        let yard = (key.connection.clone(), key.yard.clone());
        let label = keys::computer_name();
        let plan = apps::Plan::allow(yard, &own.public, &own.fingerprint, &label).then(then);
        if let Err(reason) = self.app_plan(basis, &plan) {
            self.notice(&reason);
        }
    }
    /// A yard that does not know the key has to let it in first, which is a plan of its own.
    fn connect_herdr(&self, key: &StateKey, own: &ComputerKey, name: Option<String>) {
        let name = name.unwrap_or_else(|| self.suggested(key, "herdr"));
        let listed = self.target(key).and_then(|target| target.listed);
        let access = listed.map_or(Access::Unknown, |listed| listed.access(&own.fingerprint));
        let (own, name) = (own.clone(), Some(name));
        if matches!(access, Access::NotListed | Access::Changed) {
            let now = self.model.borrow().basis();
            let then = After::Connect {
                key: own.clone(),
                name,
            };
            self.allow(now.as_ref(), key, &own, Some(then));
        } else {
            self.start(key.clone(), Job::Connect { key: own, name });
        }
    }

    /// Asks before something is removed or ended. The safe answer has the focus.
    fn ask_user(
        &self,
        key: &StateKey,
        (title, text): (&str, &str),
        (label, removes): (&str, bool),
        act: impl Fn(&Self, &StateKey) + 'static,
    ) {
        let question = adw::AlertDialog::new(Some(&visible(title)), Some(&visible(text)));
        question.add_responses(&[("keep", "Cancel"), ("go", label)]);
        question.set_response_appearance(
            "go",
            if removes {
                adw::ResponseAppearance::Destructive
            } else {
                adw::ResponseAppearance::Suggested
            },
        );
        question.set_default_response(Some("keep"));
        question.set_close_response("keep");
        self.hear(&question, key, move |view, key, answer| {
            if answer == "go" {
                act(view, key);
            }
        });
        Popup::question(question).present(&self.window);
    }
    /// An answer counts once, and only while its yard is still open.
    fn hear(
        &self,
        question: &adw::AlertDialog,
        key: &StateKey,
        act: impl Fn(&Self, &StateKey, &str) + 'static,
    ) {
        let (weak, key) = (self.weak.borrow().clone(), key.clone());
        let done = Cell::new(false);
        question.connect_response(None, move |_, answer| {
            if done.replace(true) {
                return;
            }
            if let Some(view) = weak.upgrade().filter(|view| view.is_open(&key)) {
                act(&view, &key, answer);
            }
        });
    }
    fn tell(&self, title: &str, text: &str) {
        let told = adw::AlertDialog::new(Some(title), Some(&visible(text)));
        told.add_response("close", "Close");
        Popup::question(told).present(&self.window);
    }
    fn ask_name(&self, key: &StateKey, own: ComputerKey, name: &str, why: &str) {
        let question = adw::AlertDialog::new(Some("Name of the yard in Herdr"), Some(why));
        let list = rows::boxed();
        let field = rows::entry_row();
        field.set_title("Name");
        field.set_text(name);
        field.set_activates_default(true);
        list.append(&field);
        question.set_extra_child(Some(&list));
        question.add_responses(&[("keep", "Cancel"), ("go", "Connect")]);
        question.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        question.set_response_enabled("go", false);
        question.set_default_response(Some("go"));
        question.set_close_response("keep");
        let (asks, old) = (question.downgrade(), name.to_owned());
        field.connect_changed(move |field| {
            if let Some(question) = asks.upgrade() {
                let name = field.text();
                question.set_response_enabled("go", valid_name(&name) && name != old);
            }
        });
        let typed = field.clone();
        self.hear(&question, key, move |view, key, answer| {
            if answer == "go" {
                view.connect_herdr(key, &own, Some(typed.text().into()));
            }
        });
        Popup::question(question).present_on(&self.window, &field);
    }

    /// Before the yard or its Herdr stops: an open connection of Herdr would make the host refuse.
    /// Returns whether the user is asked; `again` goes on after that.
    pub(super) fn disconnect_first(
        &self,
        command: &str,
        arguments: &[String],
        again: Action,
    ) -> bool {
        let Some(key) = self.open_yard() else {
            return false;
        };
        let here = match &again {
            Action::Plan(scope, ..) => *scope == self.scope(),
            _ => true,
        };
        let holds = self.linking.with(&key, |memory| {
            let look = memory.look.as_ref()?;
            look.holds().cloned()
        });
        let Some(own) = holds.filter(|_| {
            here && apps::Plan::disturbs(command, arguments) && !self.linking.decided.get()
        }) else {
            return false;
        };
        let question = adw::AlertDialog::new(
            Some("Herdr on this computer uses this yard"),
            Some(&visible(&format!(
                "Herdr has it as “{}”. While Herdr is connected, the yard is in use and the host refuses this.",
                own.name()
            ))),
        );
        question.add_responses(&[
            ("keep", "Cancel"),
            ("try", "Continue anyway"),
            ("go", "Disconnect and continue"),
        ]);
        question.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        question.set_default_response(Some("keep"));
        question.set_close_response("keep");
        let again = RefCell::new(Some(again));
        self.hear(&question, &key, move |view, key, answer| {
            let Some(again) = again.take() else {
                return;
            };
            match answer {
                "try" => view.decided(again),
                "go" => {
                    let wait = (key.clone(), Later::Act(again));
                    view.linking.next.replace(Some(wait));
                    let own = own.clone();
                    let job = Job::RemoveMachine {
                        own,
                        earlier: false,
                    };
                    view.start(key.clone(), job);
                }
                _ => {}
            }
        });
        Popup::question(question).present(&self.window);
        true
    }
    fn decided(&self, action: Action) {
        self.linking.decided.set(true);
        self.act(action);
        self.linking.decided.set(false);
    }
    /// From the details of a refusal: the yard of that operation.
    pub(super) fn disconnect(&self, key: &StateKey, app: App) {
        if self.go_to(key) && self.is_open(key) {
            self.start(key.clone(), Job::Find(app));
        } else {
            self.notice(operations::GONE);
        }
    }

    // A pairing link.
    fn pair(&self, basis: Option<&Basis>, to: To) {
        let pairing = {
            let answer = self.apps.answer.borrow();
            let apps = answer.as_ref().and_then(|(_, answer)| answer.as_ref().ok());
            of(apps, "orca").and_then(apps::pairing)
        };
        match pairing {
            Some(pairing) => self.plan_pair(basis, Pair { pairing, to }),
            None => self.notice(operations::READING),
        }
    }
    fn plan_pair(&self, basis: Option<&Basis>, pair: Pair) {
        let asked = match self.refusal(basis, Function::Changes) {
            Some(reason) => Err(reason),
            None => {
                let wanted = (
                    pair.pairing.command.clone(),
                    vec![pair.pairing.verb.clone()],
                    None,
                );
                let page = (Asked::Object, false);
                self.send_plan_for(self.scope(), wanted, page, false, Some(pair))
            }
        };
        if let Err(reason) = asked {
            self.notice(&reason);
        }
    }
    /// The same link once more; its yard is opened first.
    pub(super) fn pair_again(&self, key: &StateKey, pair: Pair) {
        let open = self.is_open(key);
        if !self.go_to(key) || !self.is_open(key) {
            self.say(operations::GONE);
        } else if !open {
            self.say(operations::OPENED);
        } else {
            let now = self.model.borrow().basis();
            self.plan_pair(now.as_ref(), pair);
        }
    }
    pub(super) fn pair_task(&self, scope: &Scope, pair: &Pair) -> Task {
        let model = self.model.borrow();
        let place = Place {
            host: model.label(&scope.connection),
            yard: scope.yard.as_deref(),
            new: false,
        };
        Task::pair(&App::Orca.name(), &pair.to, place)
    }
    pub(super) fn send_pairing(&self, id: &str, stream: Box<protected::Plan>, to: To) {
        let asked = self.operation.borrow().as_ref().map(|operation| {
            let yard = operation.scope.yard.clone().unwrap_or_default();
            (operation.request, operation.key.clone(), yard)
        });
        let target = self.linking.linkable.take();
        let fitting = asked.and_then(|(request, key, yard)| {
            let (_, target) = target.filter(|(planned, _)| *planned == request)?;
            Some((target, key, yard))
        });
        let Some((target, key, yard)) = fitting else {
            drop(stream);
            self.no_link(id, "The plan does not fit its yard any more.");
            return;
        };
        self.linking.pairing.replace(Some((id.into(), key, yard)));
        self.worker.borrow().pair(stream, target, to);
        self.render_operation();
    }
    fn no_link(&self, id: &str, why: &str) {
        let told = Told {
            text: format!("{why} No pairing link was issued."),
            next: Next::PlanAgain,
        };
        self.not_sent(id, told, false);
        self.render();
    }
    /// The link is in the clipboard for a minute, unless something else gets there.
    fn copy_link(&self, link: &protected::Secret) -> bool {
        let Ok(text) = std::str::from_utf8(link.expose()) else {
            self.notice("The pairing link cannot be copied.");
            return false;
        };
        let clipboard = self.window.clipboard();
        let content = gtk::gdk::ContentProvider::for_value(&text.to_value());
        if clipboard.set_content(Some(&content)).is_err() {
            self.notice("The pairing link cannot be copied.");
            return false;
        }
        self.notice("Copied the pairing link. It leaves the clipboard after one minute.");
        glib::timeout_add_local_once(LINK_STAYS, move || {
            if clipboard.content().as_ref() == Some(&content) {
                let _ = clipboard.set_content(gtk::gdk::ContentProvider::NONE);
            }
        });
        true
    }
    /// What came of the link is the result of its operation, which the host cannot show.
    fn paired(&self, id: Option<&str>) {
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            if id.is_some() && operation.operation_id.as_deref() == id {
                operation.confirmed_by_reading();
            }
        }
        self.render_operation();
    }

    /// An operation ended. It may be one that something waits for.
    pub(super) fn operation_linked(&self, completed: bool, error: Option<&NativeError>) {
        let Some((key, command, after)) = self.operation.borrow_mut().as_mut().map(|operation| {
            let after = operation.after.take();
            (operation.key.clone(), operation.command.clone(), after)
        }) else {
            return;
        };
        if key.yard.is_none() {
            return;
        }
        self.linking.with(&key, |memory| {
            if command == "start" {
                let refused = error.filter(|error| error.code == "owner_request_failed");
                memory.start_refused = refused.filter(|_| !completed).cloned();
            }
            if completed {
                memory.refused = None;
                memory.restarted |= after == Some(After::Restarted);
            }
        });
        let goes_on = after.filter(|after| completed && *after != After::Restarted);
        self.linking
            .next
            .replace(goes_on.map(|after| (key, Later::After(after))));
    }
    /// The page is being drawn, so what waits for its data goes on after that.
    pub(super) fn go_on_later(&self) {
        let waits = self.linking.next.borrow().is_some();
        if !waits || self.linking.busy() || self.linking.waiting.replace(true) {
            return;
        }
        let weak = self.weak.borrow().clone();
        glib::idle_add_local_once(move || {
            if let Some(view) = weak.upgrade() {
                view.linking.waiting.set(false);
                view.go_on();
            }
        });
    }
    fn go_on(&self) {
        let Some((key, later)) = self.linking.next.take() else {
            return;
        };
        // The user who left does not want it any more.
        if !self.is_open(&key) {
            return;
        }
        match later {
            Later::Act(action) => self.decided(action),
            Later::After(After::Connect { key: own, name }) => {
                self.start(key, Job::Connect { key: own, name });
            }
            Later::After(After::Start) => {
                let now = self.model.borrow().basis();
                let plan = apps::Plan::restart((key.connection.clone(), key.yard.clone()));
                if let Err(reason) = self.app_plan(now.as_ref(), &plan) {
                    self.notice(&reason);
                }
            }
            Later::After(After::Restarted) => {}
        }
    }

    pub(super) fn linking_update(&self, update: Update) {
        match update {
            Update::Linkable { request, target } => {
                self.linking.linkable.replace(Some((request, *target)));
            }
            Update::Linked { serial, answer } => self.linked(serial, *answer),
            Update::NotLinked { id, error } => {
                self.linking.pairing.take();
                self.no_link(&id, &error.plain());
            }
            Update::Paired { id, paired } => {
                let asked = self.linking.pairing.take();
                if matches!(*paired, orca::Paired::Added(_)) {
                    self.paired(Some(&id));
                }
                if let Some((_, key, yard)) = asked.filter(|(asked, ..)| *asked == id) {
                    self.came_out(&key, None, linking::paired(&paired, &yard));
                    if self.is_open(&key) {
                        self.look();
                    }
                    self.render_pages();
                }
            }
            Update::PairingLink(link) => {
                let asked = self.linking.pairing.take();
                let copied = self.copy_link(&link);
                let id = asked.as_ref().map(|(id, ..)| id.as_str());
                self.paired(id.filter(|_| copied));
            }
            _ => {}
        }
    }
    fn linked(&self, serial: u64, answer: Answer) {
        let current = |work: &Option<Work>| work.as_ref().is_some_and(|w| w.serial == serial);
        if !current(&self.linking.work.borrow()) {
            return;
        }
        let Some(Work { key, job, .. }) = self.linking.work.take() else {
            return;
        };
        let looked = answer.look.is_some();
        self.linking.with(&key, |memory| {
            memory.working = None;
            if matches!(job, Job::Look { ask: true } | Job::Connect { .. }) {
                memory.refused = None;
            }
            if let Some(look) = answer.look {
                memory.looked(look);
            }
        });
        let done = matches!(answer.outcome, Outcome::Done(_));
        let waits = matches!(&*self.linking.next.borrow(), Some((_, Later::Act(_))));
        self.came_out(&key, Some(job), answer.outcome);
        if waits && done {
            self.go_on_later();
        } else if waits {
            self.linking.next.take();
        }
        let again = self.linking.stale.take() || !looked;
        if again && self.is_open(&key) && !self.linking.busy() {
            self.look();
        }
        self.render_pages();
    }
    /// Shows how something ended: in the row of its yard, and as a dialog only over that yard.
    fn came_out(&self, key: &StateKey, job: Option<Job>, outcome: Outcome) {
        let quiet = matches!(job, Some(Job::Look { ask: false }));
        let (mut said, mut refused) = (None, None);
        let open = self.is_open(key);
        let yard = self.model.borrow().find(key).and_then(|scope| scope.yard);
        let yard = yard.unwrap_or_default();
        match outcome {
            Outcome::Looked => {}
            Outcome::Done(text) => self.notice(&text),
            Outcome::Problem(app, text) => said = Some((app, text)),
            Outcome::Refused(failed) => {
                said = linking::refused(&failed).map(|text| (App::Herdr, text.into()));
                refused = Some(failed);
            }
            _ if !open => {}
            Outcome::Name(why) => {
                if let Some(Job::Connect { key: own, name }) = job {
                    self.ask_name(key, own, name.as_deref().unwrap_or_default(), why);
                }
            }
            Outcome::Machine(found) => match linking::leaving(&found, &yard) {
                Ok(own) => {
                    let text = format!(
                        "Herdr on this computer forgets “{}”. Programs there keep running, and this computer can still log in.",
                        own.name()
                    );
                    self.ask_user(
                        key,
                        (&format!("Disconnect Herdr from yard {yard}?"), &text),
                        ("Disconnect", true),
                        move |view, key| {
                            let own = own.clone();
                            let job = Job::RemoveMachine {
                                own,
                                earlier: false,
                            };
                            view.start(key.clone(), job);
                        },
                    );
                }
                Err(text) => self.tell("Nothing to disconnect", &text),
            },
            Outcome::Server(Some(server)) => {
                let text = format!(
                    "Orca on this computer forgets “{}”. Programs there keep running.",
                    server.name()
                );
                self.ask_user(
                    key,
                    (&format!("Disconnect Orca from yard {yard}?"), &text),
                    ("Disconnect", true),
                    move |view, key| {
                        let server = server.clone();
                        let job = Job::RemoveServer {
                            server,
                            earlier: false,
                        };
                        view.start(key.clone(), job);
                    },
                );
            }
            Outcome::Server(None) => self.tell(
                "Nothing to disconnect",
                "Veranda did not add this yard to Orca on this computer. Look at the servers that Orca lists.",
            ),
            Outcome::Device(device) => self.linking.device.show(&self.window, &yard, &device),
            Outcome::NoDevice(text) => self.tell("The address of the yard is not known", &text),
            Outcome::Key {
                public,
                fingerprint,
            } => self.allow_device(key, &public, &fingerprint),
            Outcome::NoKey(text) => self.linking.device.say(&text),
        }
        if !quiet {
            self.linking.with(key, |memory| {
                memory.said = said;
                if refused.is_some() {
                    memory.refused = refused;
                }
            });
        }
    }

    /// The button of the dialog for another device.
    pub(super) fn add_device(&self) {
        let device = &self.linking.device;
        if device.label().is_none() {
            device.say("Enter a name for the device.");
        } else if self.linking.busy() {
            device.say(STILL);
        } else if let Some(key) = self.open_yard() {
            device.say("");
            self.start(key, Job::Paste(device.key()));
        }
    }
    fn allow_device(&self, key: &StateKey, public: &str, fingerprint: &str) {
        let device = &self.linking.device;
        let Some(label) = device.label().filter(|_| device.allow.is_mapped()) else {
            return;
        };
        let now = self.model.borrow().basis();
        let yard = (key.connection.clone(), key.yard.clone());
        let plan = apps::Plan::allow(yard, public, fingerprint, &label);
        // The dialog closes when the plan is asked for.
        if let Err(reason) = self.app_plan(now.as_ref(), &plan) {
            device.say(&reason);
        }
    }
}
