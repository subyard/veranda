//! The page Apps of a yard: for each app that opens it one row with a sentence, at most one main
//! button, a switch and the checks behind them; and the coding tools of the yard.
//!
//! A check passes only if something says so. One that could not be made says that instead.
//!
//! Names, titles, details and causes can hold text of the host or of an app, so a row shows them
//! as plain text (`rows::row`), never as markup.
use crate::checks::CheckState;
use crate::linking::{After, App, Do};
use crate::navigator::NavKey;
use crate::status::{yard_state, YardState};
use crate::wording::{app, plural, problem};
use std::time::{Duration, Instant};
use veranda_lib::access::{Access, Computer};
use veranda_lib::client::{Part, Setting, YardApps};
use veranda_lib::connect::checks as connecting;
use veranda_lib::connect::checks::Repair;
use veranda_lib::connect::orca::Pairing;
use veranda_lib::functions::{Function, Subyard};
use veranda_lib::installed::{Installed, Presence};
use veranda_lib::integrations::{is_name, Integrations};
use veranda_lib::local_fleet::{LocalYard, NativeError};
use veranda_lib::protocol::{
    AccessStatus, AppKind, AppRoute, ReadinessFreshness, RecordKind, RecordState, ResourceState,
    UnsupportedCode, YardKind,
};
use veranda_lib::read_start::ReadStart;
use veranda_lib::readiness::{Finding, Readiness, Record};
use veranda_lib::resources::{Resource, Resources};

const HERDR: &str = "herdr";
const ORCA: &str = "orca";
const VSCODE: &str = "VS Code";
/// The setting whose levels name the coding tools.
const TOOLS: &str = "CODING_TOOL_INTEGRATIONS";
/// The verb that this page knows besides the two that the host names.
const SYNC: &str = "sync";
/// The pauses before the page reads something again by itself. A check of the yard after an
/// operation was seen to take about a minute.
const PAUSES: [u64; 5] = [0, 5, 15, 30, 60];
const OLD_CHECK: &str = "The last check of the yard is old. Choose “Check again”.";
/// The command that turns a coding tool on and off.
const INTEGRATION: &str = "integration";
/// The one that lets a computer in and takes it out.
const ACCESS: &str = "access";
const REVOKED: &str = "Apps on that computer cannot log in to this yard any more. A connection that is open now can stay until it ends.";

const STOPPED: &str = "Start the yard to see its apps.";
const UNKNOWN: &str = "Veranda cannot tell the state of this app.";
const CHANGING: &str = "A change is running.";
const UNKNOWN_TOOL: &str = "Veranda cannot tell the state of this tool.";

/// A request for a plan of the yard. Only this module makes one, so that none which ends sessions
/// is without the text that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    yard: NavKey,
    command: String,
    arguments: Vec<String>,
    ends: Option<String>,
    pub app_change: bool,
    /// The key that is let in or taken out, as the review shows it.
    pub fingerprint: Option<String>,
    /// What goes on by itself when it is done.
    pub then: Option<After>,
}
impl Plan {
    /// For what ends no session.
    fn new(facts: &Facts, command: &str, arguments: &[&str]) -> Self {
        Self {
            yard: facts.key(),
            command: command.into(),
            arguments: arguments.iter().map(|word| (*word).into()).collect(),
            ends: None,
            app_change: false,
            fingerprint: None,
            then: None,
        }
    }
    /// Lets a key into the yard under this name.
    pub fn allow(yard: NavKey, public: &str, fingerprint: &str, label: &str) -> Self {
        let arguments = ["add", "--key", public, "--label", label];
        Self::access(yard, &arguments, fingerprint, None)
    }
    /// Takes a computer out of it again.
    fn revoke(facts: &Facts, computer: &Computer) -> Self {
        let arguments = ["revoke", &computer.fingerprint];
        // The request does not name the computer, so the review does.
        let named = format!("{} · {}", computer.label, computer.fingerprint);
        Self::access(facts.key(), &arguments, &named, Some(REVOKED.into()))
    }
    fn access(yard: NavKey, arguments: &[&str], fingerprint: &str, ends: Option<String>) -> Self {
        Self {
            yard,
            command: ACCESS.into(),
            arguments: arguments.iter().map(|word| (*word).into()).collect(),
            ends,
            app_change: true,
            fingerprint: Some(fingerprint.into()),
            then: None,
        }
    }
    /// The start that follows the stop of a restart.
    pub fn restart(yard: NavKey) -> Self {
        Self {
            yard,
            command: "start".into(),
            arguments: vec![],
            ends: None,
            app_change: false,
            fingerprint: None,
            then: Some(After::Restarted),
        }
    }
    pub fn then(mut self, then: Option<After>) -> Self {
        self.then = then;
        self
    }
    /// It ends what Herdr of this computer uses while it is connected.
    pub fn disturbs(command: &str, arguments: &[String]) -> bool {
        match command {
            "stop" | "teardown" => true,
            HERDR => arguments == ["down"],
            _ => false,
        }
    }
    /// None if the host does not accept it.
    fn of(facts: &Facts, resource: &Resource, verb: &str) -> Option<Self> {
        if !resource.plans(verb) {
            return None;
        }
        let mut plan = Self::new(facts, &resource.command, &[verb]);
        if verb == resource.shutdown {
            plan.ends = Some(ends(resource, &facts.yard.name));
        }
        Some(plan)
    }
    fn change(facts: &Facts, resource: &Resource, verb: &str) -> Option<Self> {
        let mut plan = Self::of(facts, resource, verb)?;
        plan.app_change = true;
        Some(plan)
    }
    /// The yard that it is for, whatever is selected now.
    pub fn yard(&self) -> &NavKey {
        &self.yard
    }
    pub fn command(&self) -> &str {
        &self.command
    }
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }
    /// What it ends; its confirmation says this.
    pub fn ends(&self) -> Option<&str> {
        self.ends.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Plan(Plan),
    /// Opens the page of the app in the browser.
    Get(&'static str),
    /// The running operation.
    ShowOperation,
    /// The Overview of the yard.
    ShowProjects,
    /// Reads the yard and the apps of this computer again.
    CheckAgain,
    /// What Veranda does on this computer, maybe after a plan.
    Do(Do),
}
impl Action {
    /// It needs a host that takes changes now.
    pub fn changes(&self) -> bool {
        match self {
            Self::Plan(_) => true,
            Self::Do(what) => what.needs_host(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    pub action: Action,
}
impl Button {
    fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            action,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    /// None if nobody knows its position now.
    pub on: Option<bool>,
    /// The plan of the other position, or why there is none.
    pub change: Result<Plan, String>,
}
impl Switch {
    fn blocked(on: Option<bool>, reason: &str) -> Self {
        Self {
            on,
            change: Err(reason.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    ThisComputer,
    Yard,
    Route,
    InTheApp,
}
impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::ThisComputer => "This computer",
            Self::Yard => "Yard",
            Self::Route => "Route",
            Self::InTheApp => "In the app",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Passed,
    Failed,
    /// It could not be made.
    Unknown,
    /// It has no sense before an earlier one passes, or before the user takes the next step.
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppCheck {
    /// Stable, so that its row survives a refresh.
    pub id: String,
    pub group: Group,
    pub answer: Answer,
    pub title: String,
    /// Why it did not pass.
    pub cause: Option<String>,
    pub button: Option<Button>,
    /// For the second place that it can be.
    pub other: Option<Button>,
}
impl AppCheck {
    fn new(id: &str, group: Group, title: impl Into<String>, answer: Answer) -> Self {
        Self {
            id: id.into(),
            group,
            answer,
            title: title.into(),
            cause: None,
            button: None,
            other: None,
        }
    }
    fn cause(mut self, text: impl Into<String>) -> Self {
        self.cause = Some(text.into());
        self
    }
    fn button(mut self, button: Option<Button>) -> Self {
        self.button = button;
        self
    }
    /// What the yard itself is asked and answers well is not worth a line.
    pub fn listed(&self) -> bool {
        match self.answer {
            Answer::Failed | Answer::Unknown => true,
            Answer::Passed => self.group != Group::Yard,
            Answer::Waiting => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Stable, so that the row survives a refresh.
    pub id: String,
    pub name: String,
    pub state: CheckState,
    pub sentence: String,
    in_progress: bool,
    pub detail: Option<String>,
    pub button: Option<Button>,
    pub other: Option<Button>,
    /// None if nothing runs in the yard for the app, or nothing can.
    pub switch: Option<Switch>,
    pub menu: Vec<Button>,
    /// In the fixed order: this computer, yard, route, app.
    pub checks: Vec<AppCheck>,
    /// The line that opens the checks.
    pub summary: Option<String>,
}
impl Row {
    fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            state: CheckState::Unknown,
            sentence: UNKNOWN.into(),
            in_progress: false,
            detail: None,
            button: None,
            other: None,
            switch: None,
            menu: vec![],
            checks: vec![],
            summary: None,
        }
    }
    fn says(&mut self, state: CheckState, sentence: impl Into<String>, button: Option<Button>) {
        self.state = state;
        self.sentence = sentence.into();
        self.button = button;
        self.other = None;
    }
    fn with_checks(mut self, checks: Vec<AppCheck>) -> Self {
        let count = |answer| checks.iter().filter(|check| check.answer == answer).count();
        let (failed, unknown) = (count(Answer::Failed), count(Answer::Unknown));
        let open = format!("{} could not be made", plural(unknown, "check"));
        self.summary = Some(match (failed, unknown) {
            (0, 0) => "No problems found".into(),
            (0, _) => open,
            (_, 0) => format!("{} found", plural(failed, "problem")),
            _ => format!("{} found, {open}", plural(failed, "problem")),
        });
        self.checks = checks;
        self
    }
}

/// Whether an app on this computer knows the yard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// The app gave no clear answer.
    #[default]
    Unknown,
    /// This computer is being looked at.
    Looking,
    /// Veranda has not connected it, and did not ask the app.
    Never,
    /// Veranda has connected it once, and did not ask the app since.
    Unasked,
    NotConnected,
    /// The name of the yard in the app.
    Connected(String),
}

/// What is known of the way from this computer to the yard. Everything is unknown by default.
#[derive(Clone, Debug, Default)]
pub struct Connections {
    pub herdr: Link,
    pub orca: Link,
    /// Whether the port of Orca answered this computer.
    pub orca_port: Option<bool>,
    /// The fingerprints of the keys that this computer offers.
    pub keys: Option<Vec<String>>,
    /// An entry or a way of Veranda for Herdr is there, so it can be taken away.
    pub ours: bool,
    /// Without them the page says what the host alone tells.
    pub herdr_checks: Vec<connecting::Check>,
    pub orca_checks: Vec<connecting::Check>,
    /// Why the last start of the yard was refused.
    pub start_refused: Option<NativeError>,
    /// What Veranda does on this computer now, and what came of it.
    pub working: Option<(App, String)>,
    pub said: Option<(App, String)>,
}
impl Connections {
    fn checks(&self, profile: &str) -> &[connecting::Check] {
        match App::of(profile) {
            Some(App::Herdr) => &self.herdr_checks,
            Some(App::Orca) => &self.orca_checks,
            None => &[],
        }
    }
}

/// What Veranda itself runs in the yard now, wherever it was started.
#[derive(Clone, Copy)]
pub struct Running<'a> {
    pub command: &'a str,
    pub arguments: &'a [String],
}

pub struct Facts<'a> {
    /// None if the yard is on this computer.
    pub connection: Option<&'a str>,
    /// As the host listed it last, without what an operation does to it.
    pub yard: &'a LocalYard,
    /// `LocalFleetSnapshot::read` of that list.
    pub seen: ReadStart,
    pub operation: Option<Running<'a>>,
    /// When Veranda learned that its last operation in this yard ended.
    pub ended: Option<Instant>,
    pub apps: &'a YardApps,
    pub readiness: Option<&'a Part<Readiness>>,
    /// `YardDetails::read` of `readiness`.
    pub checked: ReadStart,
    pub asked: &'a Asked,
    pub settings: Option<&'a Part<Vec<Setting>>>,
    pub installed: &'a Installed,
    pub connections: &'a Connections,
}
impl Facts<'_> {
    fn key(&self) -> NavKey {
        (self.connection.map(Into::into), Some(self.yard.key()))
    }
    /// Whether nothing of Veranda changed the yard after this.
    fn holds(&self, read: ReadStart) -> bool {
        self.ended.is_none_or(|ended| read.since(ended))
    }
}

/// Why something is read again. The same cause gives only a few reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    Ended(Instant),
    /// What this list of the apps says.
    List(ReadStart),
}

/// A read that the page needs, after a pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Again {
    cause: Cause,
    pub pause: Duration,
}

/// How often one thing was read again for its last cause.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tries(Option<(Cause, usize)>);
impl Tries {
    /// To call when such a read begins, so that a failed one counts too.
    pub fn begin(&mut self, again: &Again) {
        self.0 = Some((again.cause, self.made(again.cause) + 1));
    }
    fn made(&self, cause: Cause) -> usize {
        self.0
            .filter(|(known, _)| *known == cause)
            .map_or(0, |(_, made)| made)
    }
    /// None if it was tried often enough.
    fn next(&self, cause: Cause) -> Option<Again> {
        let pause = Duration::from_secs(*PAUSES.get(self.made(cause))?);
        Some(Again { cause, pause })
    }
    pub(crate) fn after_change(&self, ended: Instant) -> Option<Again> {
        self.next(Cause::Ended(ended))
    }
    fn given_up(&self, cause: Option<Cause>) -> bool {
        cause.is_some_and(|cause| self.next(cause).is_none())
    }
}

/// What the page has read again by itself. The window keeps one for the yard it shows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asked {
    pub apps: Tries,
    pub yard: Tries,
}

#[derive(PartialEq, Eq)]
pub struct Page {
    /// `YardApps` is older than the last change of the yard: `Client::apps` has to be read again.
    pub outdated: Option<Again>,
    /// The check of the yard is older than its state: `Client::yard` has to be read again.
    pub unchecked: Option<Again>,
    pub apps: Vec<Row>,
    /// Why the apps of the yard are missing in the list.
    pub unread: Option<String>,
    pub tools: Result<Vec<Tool>, String>,
    pub computers: Result<Vec<Person>, String>,
    /// What the list of the computers leaves out.
    pub others: Option<&'static str>,
}

/// A computer that the yard lets in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub fingerprint: String,
    pub name: String,
    pub text: String,
    /// Takes its access away, or why that is not possible now.
    pub remove: Result<Plan, String>,
}

impl Page {
    /// Keep the last positions and layout until a new list arrives, but retire progress text.
    pub fn finish_change(&mut self) -> bool {
        const UNCHECKED: &str = "State not checked.";
        let mut changed = false;
        for row in &mut self.apps {
            if std::mem::take(&mut row.in_progress) {
                row.sentence = UNCHECKED.into();
                if let Some(switch) = &mut row.switch {
                    switch.change = Err(UNCHECKED.into());
                }
                changed = true;
            }
        }
        for tool in self.tools.iter_mut().flatten() {
            if std::mem::take(&mut tool.in_progress) {
                tool.sentence = UNCHECKED;
                tool.switch.change = Err(UNCHECKED.into());
                changed = true;
            }
        }
        changed
    }
}

/// None if the answer is for another yard, because the user has selected this one since.
pub fn page(facts: &Facts) -> Option<Page> {
    let (connection, yard) = facts.key();
    if facts.apps.connection != connection || facts.apps.yard != yard {
        return None;
    }
    let mut apps = vec![];
    let mut unread = None;
    match facts.apps.resources.value() {
        Ok(list) => {
            let shown = list.resources.iter().filter(|resource| is_app(resource));
            apps.extend(shown.map(|resource| service(facts, resource)));
            // An app offered at creation can be absent from the new yard's list.
            for (profile, name, presence) in [
                (HERDR, "Herdr", facts.installed.herdr),
                (ORCA, "Orca", facts.installed.orca),
            ] {
                if presence == Presence::Installed
                    && !list.resources.iter().any(|r| r.profile == profile)
                {
                    let mut row = Row::new(profile, name);
                    row.says(
                        CheckState::Info,
                        format!("This host does not offer {name} in this yard."),
                        None,
                    );
                    apps.push(row);
                }
            }
        }
        Err(text) => unread = Some(text),
    }
    apps.push(vscode(facts));
    Some(Page {
        outdated: outdated(facts).and_then(|cause| facts.asked.apps.next(cause)),
        unchecked: unchecked(facts).and_then(|cause| facts.asked.yard.next(cause)),
        apps,
        unread,
        tools: facts
            .apps
            .tools
            .value()
            .and_then(|tools| coding_tools(facts, tools)),
        computers: facts
            .apps
            .access
            .value()
            .map(|access| computers(facts, access)),
        others: facts
            .apps
            .access
            .value()
            .is_ok_and(|access| !access.complete())
            .then_some("Others can log in too. This list does not name them."),
    })
}

fn computers(facts: &Facts, access: &Access) -> Vec<Person> {
    let blocked = power(facts).blocks();
    let mine = facts.connections.keys.as_deref().unwrap_or_default();
    let person = |computer: &Computer| {
        let state = match computer.status {
            AccessStatus::Active => None,
            AccessStatus::Stale => Some("Works only from an earlier address of the host."),
            AccessStatus::Changed => Some("Its entry was changed in the yard."),
            AccessStatus::Unknown(_) => Some("Veranda cannot tell whether it can log in."),
        };
        let here = mine
            .contains(&computer.fingerprint)
            .then_some("This computer.");
        let said = here.into_iter().chain(state).map(str::to_owned);
        let text = said.chain([computer.fingerprint.clone()]);
        Person {
            fingerprint: computer.fingerprint.clone(),
            name: computer.label.clone(),
            text: text.collect::<Vec<_>>().join(" "),
            remove: match blocked {
                Some(reason) => Err(reason.into()),
                None => Ok(Plan::revoke(facts, computer)),
            },
        }
    };
    access.computers.iter().map(person).collect()
}

/// Other services of a yard are part of its environments.
fn is_app(resource: &Resource) -> bool {
    resource.client.is_some() || known(&resource.profile)
}

fn known(profile: &str) -> bool {
    matches!(profile, HERDR | ORCA)
}

/// Whether Environments lists a profile. An app has its switch on the page Apps instead, but only
/// if this host lets that page have it.
pub fn in_environments(
    profile: &str,
    subyard: &Subyard,
    resources: Option<&Part<Resources>>,
) -> bool {
    match resources {
        Some(Part::Read(list)) => !list
            .resources
            .iter()
            .any(|resource| resource.profile == profile && is_app(resource)),
        Some(Part::Unavailable(_)) => true,
        Some(Part::Failed(_)) | None => !(known(profile) && subyard.offers(Function::Apps).is_ok()),
    }
}

/// Presets do not disclose the kind until the host creates the yard.
pub fn candidates<'a>(
    offered: &[&'a str],
    kind: Option<&YardKind>,
    installed: &Installed,
) -> Vec<&'a str> {
    let fits = |profile: &&&str| match **profile {
        HERDR => {
            installed.herdr == Presence::Installed
                && kind.is_none_or(|kind| *kind == YardKind::Container)
        }
        ORCA => installed.orca == Presence::Installed,
        _ => false,
    };
    offered.iter().filter(fits).copied().collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Power {
    Running,
    Starting,
    /// An operation works in it.
    Changing,
    /// It has changed and was not read since.
    Outdated,
    /// The same, and reading it again did not help.
    Old,
    Stopped,
    NotCreated,
    Unknown,
}
impl Power {
    /// Why nothing can be changed now; None if it can.
    fn blocks(self) -> Option<&'static str> {
        Some(match self {
            Self::Running => return None,
            Self::Starting => "The yard is starting.",
            Self::Changing => CHANGING,
            Self::Outdated => "Veranda is checking this yard.",
            Self::Old => "The last known state of the yard is old.",
            Self::Stopped => "The yard is not running.",
            Self::NotCreated => "The yard is not created yet.",
            Self::Unknown => "The state of the yard is unknown.",
        })
    }
}

fn power(facts: &Facts) -> Power {
    let now = known_power(facts);
    let Some(operation) = facts.operation else {
        let given_up = facts.asked.apps.given_up(outdated(facts));
        return match now {
            Power::Outdated if given_up => Power::Old,
            _ => now,
        };
    };
    let of_an_app = facts.apps.resources.value().is_ok_and(|list| {
        let mut commands = list.resources.iter().map(|resource| &resource.command);
        commands.any(|command| command == operation.command)
    });
    match operation.command {
        "start" => Power::Starting,
        // These change one app or tool and leave the rest as it is.
        INTEGRATION | ACCESS if now == Power::Running => now,
        _ if of_an_app && now == Power::Running => now,
        _ => Power::Changing,
    }
}

/// The state of the yard and the list of its apps are read at different times; the newer one
/// counts, and neither if the yard was changed after it.
fn known_power(facts: &Facts) -> Power {
    let read = facts.apps.read;
    let state = yard_state(facts.yard, None);
    let list = facts.apps.resources.value().ok();
    let list = list
        .filter(|_| facts.holds(read))
        .map(|list| (list.running, facts.seen > read));
    match (state, list) {
        (state, Some((running, false))) => match (running, state) {
            (true, YardState::Waiting) => Power::Starting,
            (true, _) => Power::Running,
            (false, YardState::NotCreated) => Power::NotCreated,
            (false, _) => Power::Stopped,
        },
        _ if !facts.holds(facts.seen) => Power::Outdated,
        (YardState::Running, Some((true, _))) => Power::Running,
        (YardState::Running, Some((false, _))) => Power::Outdated,
        (YardState::Running, None) if facts.holds(read) => Power::Running,
        (YardState::Running, None) => Power::Outdated,
        (YardState::Waiting, _) => Power::Starting,
        (YardState::Stopped, _) => Power::Stopped,
        (YardState::NotCreated, _) => Power::NotCreated,
        (YardState::Unknown(_) | YardState::Working(_), _) => Power::Unknown,
    }
}

/// Why the list of the apps has to be read again.
fn outdated(facts: &Facts) -> Option<Cause> {
    if facts.operation.is_some() {
        return None;
    }
    let read = facts.apps.read;
    if let Some(ended) = facts.ended.filter(|_| !facts.holds(read)) {
        return Some(Cause::Ended(ended));
    }
    // An old state of the yard comes with the list of the yards; the apps cannot answer for it.
    let contradicted = facts.holds(facts.seen) && known_power(facts) == Power::Outdated;
    contradicted.then_some(Cause::List(read))
}

/// Why the yard has to be checked again: after an operation, and if an app is down for a reason
/// that only a check of now can tell.
fn unchecked(facts: &Facts) -> Option<Cause> {
    if facts.operation.is_some() {
        return None;
    }
    let settled = match facts.readiness? {
        Part::Read(readiness) => readiness.freshness == ReadinessFreshness::Current,
        Part::Unavailable(_) => true,
        Part::Failed(_) => false,
    };
    if settled && facts.holds(facts.checked) {
        return None;
    }
    let list = facts.apps.resources.value().ok();
    let down = known_power(facts) == Power::Running
        && list.is_some_and(|list| {
            let mut apps = list.resources.iter().filter(|resource| is_app(resource));
            apps.any(|app| app.selected && position(app) == Some(false))
        });
    if down && facts.holds(facts.checked) {
        return Some(Cause::List(facts.apps.read));
    }
    facts.ended.map(Cause::Ended)
}

/// What a row says while the yard does not run; false if it does.
fn not_running(facts: &Facts, power: Power, row: &mut Row) -> bool {
    let (state, sentence) = match power {
        Power::Running => return false,
        Power::Starting => (CheckState::Info, "The yard is starting…"),
        Power::Changing => (CheckState::Info, "Changing…"),
        Power::Outdated => (CheckState::Info, "Checking this yard…"),
        Power::Old => (
            CheckState::Unknown,
            "The last known state is old. Choose “Check again”.",
        ),
        Power::Stopped => (CheckState::Unknown, STOPPED),
        Power::NotCreated => (CheckState::Info, "This yard is not created yet."),
        Power::Unknown => (CheckState::Unknown, UNKNOWN),
    };
    let start = (power == Power::Stopped)
        .then(|| Button::new("Start yard", Action::Plan(Plan::new(facts, "start", &[]))));
    row.in_progress =
        facts.operation.is_some() && matches!(power, Power::Changing | Power::Starting);
    row.says(state, sentence, start);
    if power == Power::Stopped && facts.connections.start_refused.is_some() {
        let gone = "The yard could not be started. It may be gone.";
        row.says(CheckState::Attention, gone, row.button.clone());
        row.other = Some(Button::new("Refresh", Action::CheckAgain));
    }
    true
}

/// How this computer and the yard are connected to one app.
struct Here<'a> {
    presence: Presence,
    /// A part that was found without the app.
    only: Option<&'static str>,
    page: Option<&'static str>,
    link: &'a Link,
}

fn here<'a>(facts: &'a Facts, profile: &str) -> Here<'a> {
    let (installed, connections) = (facts.installed, facts.connections);
    match profile {
        HERDR => Here {
            presence: installed.herdr,
            only: (installed.hc == Presence::Installed).then_some("command-line tool"),
            page: Some("https://herdr.dev"),
            link: &connections.herdr,
        },
        ORCA => Here {
            presence: installed.orca,
            only: None,
            page: Some("https://www.onorca.dev"),
            link: &connections.orca,
        },
        _ => Here {
            presence: Presence::Unknown,
            only: None,
            page: None,
            link: &Link::Unknown,
        },
    }
}

fn service_name(resource: &Resource) -> String {
    if known(&resource.profile) {
        app(Some(&resource.profile))
    } else if resource.title.trim().is_empty() {
        veranda_lib::words::said(&resource.name)
    } else {
        veranda_lib::words::said(&resource.title)
    }
}

/// The sessions that stop with the service.
fn ends(resource: &Resource, yard: &str) -> String {
    match resource.profile.as_str() {
        HERDR => format!(
            "This ends all terminal sessions in Herdr in yard {yard}, with the agents that run in them."
        ),
        ORCA => format!("This ends all agents and terminals that Orca runs in yard {yard}."),
        _ => format!("This ends all sessions of this app in yard {yard}. {}",service_name(resource)),
    }
}

fn service(facts: &Facts, resource: &Resource) -> Row {
    let name = service_name(resource);
    let mut row = Row::new(format!("{}/{}", resource.profile, resource.name), &name);
    if !resource.unsupported.is_empty() {
        unsupported(facts, resource, &mut row);
        return row;
    }
    let power = power(facts);
    if not_running(facts, power, &mut row) {
        row.switch = blocked_app(facts, power, resource);
        return row;
    }
    if let Some(verb) = facts.operation.and_then(|plan| match plan.arguments {
        [verb] if plan.command == resource.command => Some(verb),
        _ => None,
    }) {
        let what = if *verb == resource.bring_up {
            format!("Setting up {name} in this yard…")
        } else if *verb == resource.shutdown {
            format!("Turning {name} off in this yard…")
        } else {
            format!("Changing {name} in this yard…")
        };
        let details = Button::new("Details", Action::ShowOperation);
        row.in_progress = true;
        row.says(CheckState::Info, what, Some(details));
        row.switch = Some(Switch::blocked(position(resource), CHANGING));
        return row;
    }
    let position = position(resource);
    let verb = match position {
        Some(true) => Some(&resource.shutdown),
        Some(false) => Some(&resource.bring_up),
        None => None,
    };
    let missing = || "This server does not offer the change here.".to_owned();
    row.switch = Some(Switch {
        on: position,
        change: verb
            .ok_or_else(|| UNKNOWN.to_owned())
            .and_then(|verb| Plan::change(facts, resource, verb).ok_or_else(missing)),
    });
    let here = here(facts, &resource.profile);
    if position == Some(false) {
        row = off(facts, resource, &here, row);
    } else {
        row.menu = menu(facts, resource, &here);
        let checks = service_checks(facts, resource, &name, &here);
        judge(facts, resource, &here, &checks, &mut row);
        row = row.with_checks(checks);
    }
    if resource.selected && row.detail.is_none() && facts.asked.yard.given_up(unchecked(facts)) {
        row.detail = Some(OLD_CHECK.into());
    }
    row
}

/// What the list says of the service now: None if it does not know.
pub fn position(resource: &Resource) -> Option<bool> {
    match resource.state {
        _ if !resource.selected => Some(false),
        Some(ResourceState::Up) => Some(true),
        Some(ResourceState::Down | ResourceState::Absent) => Some(false),
        _ => None,
    }
}

/// An app that does not run in a yard that does.
fn off(facts: &Facts, resource: &Resource, here: &Here, mut row: Row) -> Row {
    let name = row.name.clone();
    let findings = findings(facts, resource, &name);
    // Clean readiness can predate a crash even when the host labels it current.
    let sentence = if resource.selected {
        "Not running in this yard."
    } else {
        "Not set up in this yard."
    };
    row.says(CheckState::Info, sentence, None);
    row.detail = if !resource.plans(&resource.bring_up) {
        Some(format!("This host does not offer a way to start {name}."))
    } else {
        needs(resource, &name)
    };
    if has_known_kind(resource) {
        row.checks = vec![installed(&name, here)];
        row.summary = Some("Checks on this computer".into());
    }
    if resource.selected && findings.is_ok_and(|found| found.findings.iter().any(is_stopped)) {
        let start = Plan::change(facts, resource, &resource.bring_up)
            .map(|plan| Button::new(format!("Start {name}"), Action::Plan(plan)));
        let cause = format!("{name} stopped by itself.");
        row.says(CheckState::Attention, &cause, start.clone());
        let title = format!("{name} service");
        let service = AppCheck::new("service", Group::Yard, title, Answer::Failed);
        let mut checks = std::mem::take(&mut row.checks);
        checks.push(service.cause(cause).button(start));
        return row.with_checks(checks);
    }
    row
}

/// What has to be there before the app is worth turning on, as far as the host shows it.
fn needs(resource: &Resource, name: &str) -> Option<String> {
    let client = resource.client.as_ref();
    let client = client.filter(|client| client.kind == AppKind::PairingLink)?;
    match client.endpoint.as_ref().map(|endpoint| &endpoint.route) {
        Some(AppRoute::Tailscale) => None,
        Some(AppRoute::Loopback) => Some(only_tailscale(name)),
        // Without an address the host may refuse the plan.
        _ => Some(format!(
            "{name} needs a server that is connected to Tailscale."
        )),
    }
}

fn only_tailscale(name: &str) -> String {
    format!("{name} connects only through Tailscale.")
}

fn unsupported(facts: &Facts, resource: &Resource, row: &mut Row) {
    let kind = resource
        .unsupported
        .iter()
        .any(|reason| reason.code == UnsupportedCode::YardKind);
    let name = &row.name;
    let sentence = if kind && facts.yard.kind == YardKind::Vm {
        format!("{name} works with container yards only.")
    } else {
        format!("{name} cannot run in this yard.")
    };
    if !kind || facts.yard.kind != YardKind::Vm || resource.unsupported.len() > 1 {
        let texts: Vec<_> = resource
            .unsupported
            .iter()
            .filter(|one| !one.text.trim().is_empty())
            .map(|one| veranda_lib::words::said(&one.text))
            .collect();
        row.detail = Some(texts.join(" ")).filter(|text| !text.trim().is_empty());
    }
    row.says(CheckState::Info, sentence, None);
    // Nothing can turn it on here, but one that may be on can still be turned off.
    let position = position(resource);
    if position == Some(false) {
        return;
    }
    row.switch = Plan::change(facts, resource, &resource.shutdown).map(|plan| {
        let blocked = blocked_app(facts, power(facts), resource);
        let changing = || Switch::blocked(position, CHANGING);
        let blocked = blocked.or_else(|| facts.operation.map(|_| changing()));
        blocked.unwrap_or(Switch {
            on: position,
            change: Ok(plan),
        })
    });
}

/// The switch of an app while the yard does not run. One that is `selected` can be off all the
/// same, and nothing tells that before the yard runs.
fn blocked_app(facts: &Facts, power: Power, resource: &Resource) -> Option<Switch> {
    let reason = match power {
        Power::Stopped => STOPPED,
        _ => power.blocks()?,
    };
    let on = match power {
        Power::Outdated
            if !facts.holds(facts.apps.read)
                && facts.apps.resources.value().is_ok_and(|list| list.running) =>
        {
            position(resource)
        }
        Power::Outdated | Power::Old => None,
        _ => (!resource.selected).then_some(false),
    };
    Some(Switch::blocked(on, reason))
}

fn has_known_kind(resource: &Resource) -> bool {
    resource
        .client
        .as_ref()
        .is_some_and(|client| !matches!(client.kind, AppKind::Unknown(_)))
}

fn menu(facts: &Facts, resource: &Resource, here: &Here) -> Vec<Button> {
    let mut menu = vec![];
    let Some(app) = App::of(&resource.profile).filter(|_| has_known_kind(resource)) else {
        return menu;
    };
    if app == App::Herdr || through_tailscale(resource) {
        let label = "Connect a phone or another computer…";
        menu.push(Button::new(label, Action::Do(Do::Device(app))));
    }
    let ours =
        matches!(here.link, Link::Connected(_)) || app == App::Herdr && facts.connections.ours;
    if ours {
        let label = "Disconnect this computer…";
        menu.push(Button::new(label, Action::Do(Do::Disconnect(app))));
    }
    menu
}
fn through_tailscale(resource: &Resource) -> bool {
    let client = resource.client.as_ref();
    let endpoint = client.and_then(|client| client.endpoint.as_ref());
    endpoint.is_some_and(|endpoint| endpoint.route == AppRoute::Tailscale)
}

/// The button of a repair. None where the page has it elsewhere.
fn repair(facts: &Facts, resource: &Resource, app: App, repair: &Repair) -> Option<Button> {
    let does = |label: &str, what| Some(Button::new(label, Action::Do(what)));
    match repair {
        Repair::StartYard | Repair::StartApp | Repair::RefreshProjects => None,
        Repair::Refresh => Some(Button::new("Refresh", Action::CheckAgain)),
        Repair::Reconnect => Some(Button::new("Reconnect", Action::CheckAgain)),
        Repair::RestartYard => {
            let mut plan = Plan::new(facts, "stop", &[]).then(Some(After::Start));
            plan.ends = Some(connecting::WORK_ENDS.into());
            Some(Button::new("Restart yard…", Action::Plan(plan)))
        }
        Repair::Reconcile => Some(Button::new(
            "Apply settings…",
            Action::Plan(Plan::new(facts, "init", &[])),
        )),
        Repair::CreateKey => does("Create key", Do::CreateKey),
        Repair::AllowComputer => does("Allow computer…", Do::Allow),
        Repair::UseKey(key) => does("Use the other key…", Do::UseKey(key.clone())),
        Repair::Connect => {
            let can =
                app == App::Herdr || through_tailscale(resource) && pairing(resource).is_some();
            can.then(|| does("Connect", Do::Connect(app))).flatten()
        }
        Repair::EndHerdrService => does("End service…", Do::EndService),
        Repair::RemoveMachine(own) => does("Remove entry…", Do::RemoveMachine(own.clone())),
        Repair::RemoveServer(own) => does("Remove entry…", Do::RemoveServer(own.clone())),
    }
}

/// The request for a pairing link, if the host plans it.
pub fn pairing(resource: &Resource) -> Option<Pairing> {
    let client = resource.client.as_ref();
    let client = client.filter(|client| client.kind == AppKind::PairingLink)?;
    Some(Pairing {
        command: resource.command.clone(),
        verb: client.verb.clone()?,
        route: client
            .endpoint
            .as_ref()
            .map(|endpoint| endpoint.route.as_str().to_owned()),
    })
}

/// What this computer and the yard say about each other, as lines of the page.
fn connections(facts: &Facts, resource: &Resource, app: App, link: &Link) -> Vec<AppCheck> {
    use connecting::Id;
    let name = app.name();
    let untaken = matches!(link, Link::Never | Link::NotConnected | Link::Looking);
    let line = |check: &connecting::Check| {
        let (id, group, title) = match check.id {
            Id::KeyAccepted => ("key", Group::Route, KEY.to_owned()),
            Id::AddressReachable if app == App::Orca => {
                ("port", Group::Route, format!("Connection to {name}"))
            }
            Id::AddressReachable => ("address", Group::Route, "Login to the yard".into()),
            Id::YardKnown if app == App::Orca => {
                ("link", Group::InTheApp, format!("Pairing with {name}"))
            }
            Id::YardKnown => ("link", Group::InTheApp, format!("Yard listing in {name}")),
            Id::NoOldEntry => ("old", Group::InTheApp, "Entries of earlier yards".into()),
            // The host tells both, and the page has them already.
            Id::Running | Id::ProjectsVisible => return None,
        };
        let button = |wanted: &Option<Repair>| {
            let wanted = wanted.as_ref()?;
            repair(facts, resource, app, wanted)
        };
        // A step that the user has not taken is no problem, and what comes after it waits.
        let waits = match check.id {
            Id::KeyAccepted => check.answer == connecting::Answer::Unknown,
            Id::AddressReachable => {
                app == App::Herdr && check.answer == connecting::Answer::Unknown
            }
            Id::YardKnown => check.repair == Some(Repair::Connect) || *link == Link::Never,
            Id::NoOldEntry => check.answer == connecting::Answer::Unknown,
            _ => false,
        };
        let answer = match check.answer {
            _ if *link == Link::Looking => Answer::Waiting,
            _ if untaken && waits => Answer::Waiting,
            connecting::Answer::Passed => Answer::Passed,
            connecting::Answer::Failed => Answer::Failed,
            connecting::Answer::Unknown => Answer::Unknown,
        };
        let mut line = AppCheck::new(id, group, title, answer);
        if answer != Answer::Passed {
            let entry = check.entry.as_ref();
            let entry = entry.map(|entry| format!(" Its name there is “{entry}”."));
            let cause = check.cause.unwrap_or(UNKNOWN);
            line = line
                .cause(format!("{cause}{}", entry.unwrap_or_default()))
                .button(button(&check.repair));
            line.other = button(&check.other);
        }
        Some(line)
    };
    let checks = facts.connections.checks(&resource.profile);
    checks.iter().filter_map(line).collect()
}

fn installed(name: &str, here: &Here) -> AppCheck {
    let title = format!("{name} on this computer");
    let check = |answer| AppCheck::new("installed", Group::ThisComputer, title, answer);
    let only = here
        .only
        .map(|part| format!("Veranda found {name}’s {part} only."));
    match here.presence {
        Presence::Installed => check(Answer::Passed),
        Presence::NotFound => check(Answer::Failed)
            .cause(only.unwrap_or_else(|| format!("{name} was not found on this computer.")))
            .button(
                here.page
                    .map(|page| Button::new(format!("Get {name}"), Action::Get(page))),
            ),
        Presence::Unknown => check(Answer::Unknown).cause(only.unwrap_or_else(|| {
            format!("Veranda cannot tell whether {name} is installed on this computer.")
        })),
    }
}

/// Whether the yard accepts a key of this computer.
const KEY: &str = "Key of this computer";
fn key(facts: &Facts) -> AppCheck {
    let title = KEY;
    let check = |answer| AppCheck::new("key", Group::Route, title, answer);
    let unknown = |cause: &str| check(Answer::Unknown).cause(cause);
    let access = match facts.apps.access.value() {
        Ok(access) => access,
        Err(text) => return unknown(&text),
    };
    let Some(keys) = &facts.connections.keys else {
        return unknown("Veranda does not know which key this computer uses.");
    };
    let mine: Vec<_> = access
        .computers
        .iter()
        .filter(|computer| keys.contains(&computer.fingerprint))
        .map(|computer| &computer.status)
        .collect();
    if mine.contains(&&AccessStatus::Active) {
        check(Answer::Passed)
    } else if mine.contains(&&AccessStatus::Stale) {
        check(Answer::Failed)
            .cause("The key of this computer works only from an earlier address of the host.")
    } else if !mine.is_empty() {
        unknown("The entry of this computer was changed in the yard.")
    } else if access.complete() {
        check(Answer::Failed)
            .cause("The key of this computer is missing in this yard.")
            .button(Some(if keys.is_empty() {
                Button::new("Create key", Action::Do(Do::CreateKey))
            } else {
                Button::new("Allow computer…", Action::Do(Do::Allow))
            }))
    } else {
        unknown("Some accepted keys are missing from the list.")
    }
}

/// What the last check of the yard says about a service: nothing known, or its findings.
fn findings<'a>(facts: &'a Facts, resource: &Resource, name: &str) -> Result<&'a Record, String> {
    let not_checked = || "No check of this yard is available yet.".to_owned();
    let changed = || "The yard may have changed since its last check.".to_owned();
    let readiness = facts.readiness.ok_or_else(not_checked)?.value()?;
    match readiness.freshness {
        _ if !facts.holds(facts.checked) => return Err(changed()),
        ReadinessFreshness::Current => {}
        ReadinessFreshness::Absent => return Err(not_checked()),
        _ => return Err(changed()),
    }
    let record = readiness.records.iter().find(|record| {
        record.kind == RecordKind::Resource
            && record.profile.as_ref() == Some(&resource.profile)
            && record.name.as_ref() == Some(&resource.name)
    });
    // The list asks the service itself, now. A record that says the opposite is older.
    let up = resource.state == Some(ResourceState::Up);
    let contradicts = |found: &[Finding]| up && found.iter().any(is_stopped);
    if let Some(record) = record.filter(|record| {
        readiness.running
            && match record.state {
                RecordState::Ready => record.findings.is_empty(),
                RecordState::Drift => !record.findings.is_empty(),
                _ => false,
            }
    }) {
        if contradicts(&record.findings) {
            return Err(changed());
        }
        return Ok(record);
    }
    Err(format!("The check of {name} gave no answer."))
}

fn is_stopped(finding: &Finding) -> bool {
    matches!(finding.id.as_str(), "core-stopped" | "service")
}

fn finding(facts: &Facts, record: &Record, finding: &Finding, resource: &Resource) -> AppCheck {
    let profile = Some(resource.profile.as_str());
    let (title, meaning) = problem(finding, profile);
    let group = match finding.id.as_str() {
        "route" | "owner-route" => Group::Route,
        "registration" => Group::InTheApp,
        _ => Group::Yard,
    };
    let sync = (finding.id == "registration")
        .then(|| Plan::of(facts, resource, SYNC))
        .flatten()
        .map(|plan| Button::new("Refresh projects", Action::Plan(plan)));
    let repair = record
        .offer(finding, &facts.apps.subyard, &facts.yard.name)
        .and_then(|offer| {
            let request = offer.request();
            let arguments = request
                .arguments()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            let plan = if request.command() == resource.command {
                let [verb] = arguments.as_slice() else {
                    return None;
                };
                Plan::of(facts, resource, verb)?
            } else {
                Plan::new(facts, request.command(), &arguments)
            };
            Some(Button::new("Repair", Action::Plan(plan)))
        });
    AppCheck::new(
        &format!("finding:{}", finding.id),
        group,
        title,
        Answer::Failed,
    )
    .cause(meaning)
    .button(sync.or(repair))
}

fn service_checks(facts: &Facts, resource: &Resource, name: &str, here: &Here) -> Vec<AppCheck> {
    let kind = resource.client.as_ref().map(|client| &client.kind);
    let (machine, pairing) = (
        kind == Some(&AppKind::SshMachine),
        kind == Some(&AppKind::PairingLink),
    );
    let mut checks = vec![];
    if machine || pairing {
        checks.push(installed(name, here));
    }

    checks.push(AppCheck::new(
        "running",
        Group::Yard,
        "Yard state",
        Answer::Passed,
    ));
    checks.push(AppCheck::new(
        "selected",
        Group::Yard,
        format!("{name} setup"),
        Answer::Passed,
    ));
    let service = |answer| AppCheck::new("service", Group::Yard, format!("{name} service"), answer);
    let up = position(resource) == Some(true);
    checks.push(if up {
        service(Answer::Passed)
    } else {
        service(Answer::Unknown).cause(UNKNOWN)
    });
    let findings = findings(facts, resource, name);
    let healthy = findings
        .as_ref()
        .is_ok_and(|found| found.findings.is_empty());
    let mut found: Vec<_> = findings
        .as_ref()
        .into_iter()
        .flat_map(|record| {
            record
                .findings
                .iter()
                .map(move |one| finding(facts, record, one, resource))
        })
        .collect();
    let mut take = |group| {
        let (these, rest) = found.drain(..).partition(|check| check.group == group);
        found = rest;
        these
    };
    let mut of_the_yard: Vec<AppCheck> = take(Group::Yard);
    let health = format!("{name} uptime and version");
    let health = |answer| AppCheck::new("health", Group::Yard, health, answer);
    match &findings {
        Err(cause) => of_the_yard.push(health(Answer::Unknown).cause(cause)),
        Ok(_) if healthy => of_the_yard.push(health(Answer::Passed)),
        Ok(_) => {}
    }
    checks.append(&mut of_the_yard);

    checks.append(&mut take(Group::Route));
    let app = App::of(&resource.profile);
    let mut between = app.map_or(vec![], |app| connections(facts, resource, app, here.link));
    let asked = !between.is_empty();
    let in_app = between
        .iter()
        .position(|check| check.group == Group::InTheApp);
    let in_app = between.split_off(in_app.unwrap_or(between.len()));
    // A yard on this computer is opened with the key of its own Subyard, which is in no list.
    if machine && asked {
        checks.append(&mut between);
    } else if machine && facts.connection.is_some() {
        checks.push(key(facts));
    }
    let mut reachable = true;
    if pairing {
        let [address, mut port] = tailscale(facts, resource, name, up);
        if address.answer == Answer::Passed && up {
            port = between.pop().unwrap_or(port);
        }
        reachable = address.answer != Answer::Failed && port.answer != Answer::Failed;
        checks.extend([address, port]);
    }

    checks.append(&mut take(Group::InTheApp));
    if machine || pairing {
        let ready = up && reachable && here.presence != Presence::NotFound;
        if asked && ready {
            checks.extend(in_app);
        } else {
            checks.push(link(name, here, machine, ready));
        }
        let connected = ready && matches!(here.link, Link::Connected(_));
        let title = format!("Projects in {name}");
        let projects = |answer| AppCheck::new("projects", Group::InTheApp, title, answer);
        match &findings {
            Ok(_) if healthy && connected => checks.push(projects(Answer::Passed)),
            Err(cause) if connected => checks.push(projects(Answer::Unknown).cause(cause)),
            _ if checks
                .iter()
                .any(|check| check.id == "finding:registration") => {}
            _ => checks.push(projects(Answer::Waiting)),
        }
    }
    checks
}

/// Orca connects only through Tailscale. Veranda cannot change that, so there is no button.
fn tailscale(facts: &Facts, resource: &Resource, name: &str, up: bool) -> [AppCheck; 2] {
    let endpoint = resource
        .client
        .as_ref()
        .and_then(|client| client.endpoint.as_ref());
    let title = "Tailscale address of the server";
    let address = |answer| AppCheck::new("tailscale", Group::Route, title, answer);
    let address = match endpoint.map(|endpoint| &endpoint.route) {
        Some(AppRoute::Tailscale) => address(Answer::Passed),
        Some(AppRoute::Loopback) => address(Answer::Failed).cause(only_tailscale(name)),
        _ => address(Answer::Unknown).cause(format!(
            "Veranda cannot tell at which address {name} answers."
        )),
    };
    let title = format!("Connection to {name}");
    let port = |answer| AppCheck::new("port", Group::Route, title, answer);
    let port = match (facts.connections.orca_port, endpoint) {
        _ if !up || address.answer == Answer::Failed => port(Answer::Waiting),
        (Some(true), _) => port(Answer::Passed),
        (Some(false), Some(endpoint)) => port(Answer::Failed).cause(format!(
            "Port {} of the server does not answer this computer. The rules of Tailscale may block it.",
            endpoint.port
        )),
        _ => port(Answer::Unknown).cause(format!(
            "Veranda did not try the port of {name} from this computer."
        )),
    };
    [address, port]
}

fn link(name: &str, here: &Here, machine: bool, ready: bool) -> AppCheck {
    let title = if machine {
        format!("Yard listing in {name}")
    } else {
        format!("Pairing with {name}")
    };
    let check = |answer| AppCheck::new("link", Group::InTheApp, title, answer);
    match here.link {
        _ if !ready => check(Answer::Waiting),
        Link::Connected(_) => check(Answer::Passed),
        // A step that the user has not taken is no problem.
        Link::NotConnected | Link::Never | Link::Looking => check(Answer::Waiting),
        Link::Unknown | Link::Unasked => check(Answer::Unknown).cause(format!(
            "Veranda cannot tell whether {name} on this computer knows this yard."
        )),
    }
}

/// The sentence of a service that is turned on: the first thing that is wrong, or the success.
fn judge(facts: &Facts, resource: &Resource, here: &Here, checks: &[AppCheck], row: &mut Row) {
    let name = row.name.clone();
    let failed = |id: &str| {
        checks
            .iter()
            .find(|check| check.id == id && check.answer == Answer::Failed)
    };
    let says = |row: &mut Row, check: &AppCheck, before: &str| {
        let cause = check.cause.as_deref().unwrap_or(&check.title);
        let sentence = format!("{before}{cause}");
        row.says(CheckState::Attention, sentence, check.button.clone());
    };
    if position(resource) != Some(true) {
        return; // The row says from the beginning that nobody knows.
    }
    let ready = "Ready in this yard. ";
    let app = App::of(&resource.profile);
    let of_app = |said: &Option<(App, String)>| {
        let (for_app, text) = said.as_ref()?;
        (Some(*for_app) == app).then(|| text.clone())
    };
    // Letting this computer in is a part of connecting.
    let stuck = ["key", "address", "link", "old"].into_iter();
    let stuck = stuck.filter_map(failed).find(|check| {
        let action = check.button.as_ref().map(|button| &button.action);
        let first = matches!(here.link, Link::Never | Link::NotConnected);
        !(first && matches!(action, Some(Action::Do(Do::Allow | Do::Connect(_)))))
    });
    row.detail = of_app(&facts.connections.said);
    let wrong = checks.iter().find(|check| check.id.starts_with("finding:"));
    if let Some(finding) = wrong {
        row.detail.clone_from(&finding.cause);
        let sentence = format!("{}.", finding.title);
        row.says(CheckState::Attention, sentence, finding.button.clone());
    } else if !has_known_kind(resource) {
        row.detail = Some("Connect this app from the app itself.".into());
    } else if let Some(missing) = failed("installed") {
        says(row, missing, ready);
    } else if let Some(address) = failed("tailscale").or_else(|| failed("port")) {
        says(row, address, "");
    } else if let Some(now) = of_app(&facts.connections.working) {
        row.says(CheckState::Info, now, None);
    } else if *here.link == Link::Looking {
        row.says(
            CheckState::Info,
            format!("{ready}Looking at {name} on this computer…"),
            None,
        );
    } else if let Some(check) = stuck {
        says(row, check, "");
        row.other.clone_from(&check.other);
    } else if matches!(here.link, Link::Never | Link::NotConnected) {
        let sentence = if *here.link == Link::Never {
            format!("{ready}Veranda has not connected it to {name} on this computer yet.")
        } else {
            format!("{ready}Not connected to {name} on this computer yet.")
        };
        let offered = app.filter(|app| *app == App::Herdr || pairing(resource).is_some());
        let connect = offered.map(|app| Button::new("Connect", Action::Do(Do::Connect(app))));
        row.says(CheckState::Attention, sentence, connect);
    } else if *here.link == Link::Unasked {
        let sentence = format!("{ready}Veranda connected it to {name} on this computer before.");
        let look = Button::new(format!("Check {name}"), Action::Do(Do::Look));
        row.says(CheckState::Info, sentence, Some(look));
    } else if let Link::Connected(known) = here.link {
        let projects = match facts.yard.projects.len() {
            0 => "no projects yet".into(),
            count => plural(count, "project"),
        };
        let pairing = resource
            .client
            .as_ref()
            .is_some_and(|client| client.kind == AppKind::PairingLink);
        let sentence = if pairing {
            format!("Paired with {name} on this computer · {projects}.")
        } else {
            format!("Connected as “{known}” · {projects}.")
        };
        let state = if checks.iter().all(|check| check.answer == Answer::Passed) {
            CheckState::Ok
        } else {
            CheckState::Unknown
        };
        let open = app.map(|app| Button::new(format!("Open {name}"), Action::Do(Do::Open(app))));
        row.says(state, sentence, open);
    } else {
        // What the app answered says more than that it is unclear.
        let link = checks.iter().find(|check| check.id == "link");
        let link = link.filter(|_| !facts.connections.checks(&resource.profile).is_empty());
        let (cause, button) = link.map_or((None, None), |link| {
            (link.cause.clone(), link.button.clone())
        });
        let cause = cause.unwrap_or_else(|| {
            format!("Veranda cannot tell whether {name} on this computer is connected.")
        });
        row.says(CheckState::Unknown, format!("{ready}{cause}"), button);
    }
}

/// Nothing runs in the yard for VS Code, so it has no switch and is not in the answer of the host.
fn vscode(facts: &Facts) -> Row {
    let mut row = Row::new("vscode", VSCODE);
    if not_running(facts, power(facts), &mut row) {
        return row;
    }
    let here = Here {
        presence: facts.installed.vscode,
        only: None,
        page: Some("https://code.visualstudio.com/download"),
        link: &Link::Unknown,
    };
    let title = "Remote - SSH extension";
    let extension = |answer| AppCheck::new("extension", Group::ThisComputer, title, answer);
    let extension = match (here.presence, facts.installed.remote_ssh) {
        (Presence::NotFound | Presence::Unknown, _) => extension(Answer::Waiting),
        (_, Presence::Installed) => extension(Answer::Passed),
        (_, Presence::NotFound) => extension(Answer::Failed)
            .cause("VS Code needs its Remote - SSH extension.")
            .button(Some(Button::new("Install extension", Action::Get("https://marketplace.visualstudio.com/items?itemName=ms-vscode-remote.remote-ssh")))),
        (_, Presence::Unknown) => extension(Answer::Unknown)
            .cause("Veranda cannot tell whether VS Code has its Remote - SSH extension."),
    };
    let running = AppCheck::new("running", Group::Yard, "Yard state", Answer::Passed);
    let mut checks = vec![installed(VSCODE, &here), extension, running];
    if facts.connection.is_some() {
        checks.push(key(facts));
    }
    let first = |answer| checks.iter().find(|check| check.answer == answer);
    let projects = || Some(Button::new("Show projects", Action::ShowProjects));
    if let Some(wrong) = first(Answer::Failed) {
        let sentence = wrong.cause.as_deref().unwrap_or(&wrong.title);
        row.says(CheckState::Attention, sentence, wrong.button.clone());
    } else if let Some(open) = first(Answer::Unknown) {
        if open.id == "key" {
            let sentence = "Veranda cannot tell whether the key of this computer is accepted.";
            row.says(CheckState::Unknown, sentence, projects());
        } else {
            let sentence = open.cause.as_deref().unwrap_or(UNKNOWN);
            row.says(CheckState::Unknown, sentence, None);
        }
    } else {
        let sentence = "Ready. Open a project from Overview.";
        row.says(CheckState::Ok, sentence, projects());
    }
    row.with_checks(checks)
}

/// A coding tool in the yard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// Its name, as the host has it.
    pub name: String,
    pub sentence: &'static str,
    in_progress: bool,
    pub switch: Switch,
}

/// The tools that are on, and those that a level of the setting names. The host lists no others.
fn coding_tools(facts: &Facts, tools: &Integrations) -> Result<Vec<Tool>, String> {
    if !tools.allowed() {
        return Err("Coding tools cannot run in this yard.".into());
    }
    let mut names: Vec<&str> = vec![];
    let on = tools.effective().iter().chain(tools.requested());
    let settings = facts.settings.and_then(|part| part.value().ok());
    let setting = settings
        .into_iter()
        .flatten()
        .find(|setting| setting.name() == TOOLS);
    let levels = setting.into_iter().flat_map(|setting| {
        let values = setting
            .provenance()
            .iter()
            .filter_map(|level| level.value());
        setting.default().into_iter().chain(values)
    });
    let named = levels
        .flat_map(str::split_whitespace)
        .filter(|name| is_name(name));
    for name in on.map(String::as_str).chain(named) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.sort_unstable();
    let power = power(facts);
    Ok(names
        .into_iter()
        .map(|name| tool(facts, tools, name, power))
        .collect())
}

fn tool(facts: &Facts, tools: &Integrations, name: &str, power: Power) -> Tool {
    let has = |names: &[String]| names.iter().any(|one| one == name);
    let (requested, on) = (has(tools.requested()), has(tools.effective()));
    let changing = facts.operation.is_some_and(|plan| {
        plan.command == INTEGRATION && plan.arguments.get(1).is_some_and(|one| one == name)
    });
    let (sentence, blocked) = if let Some(reason) = power.blocks() {
        let sentence = match power {
            Power::Starting => "The yard is starting…",
            Power::Changing => "Changing…",
            Power::Outdated => "Checking this yard…",
            Power::Stopped => "Start the yard to see its state.",
            Power::NotCreated => "This yard is not created yet.",
            Power::Old => "The last known state is old. Choose “Check again”.",
            Power::Unknown | Power::Running => UNKNOWN_TOOL,
        };
        (sentence, Some(reason))
    } else if changing {
        ("Changing…", Some(CHANGING))
    } else {
        match (requested, on) {
            (true, true) => ("Turned on in this yard.", None),
            (false, true) => (
                "Turned on because another tool needs it.",
                Some("Another tool needs it."),
            ),
            (false, false) => ("Off.", None),
            (true, false) => (UNKNOWN_TOOL, Some("Its state is unknown.")),
        }
    };

    Tool {
        name: name.into(),
        sentence,
        in_progress: changing
            || facts.operation.is_some() && matches!(power, Power::Changing | Power::Starting),
        switch: blocked.map_or_else(
            || Switch {
                on: Some(on),
                change: veranda_lib::actions::Action::turn_tool(name, !on)
                    .map(|action| {
                        let (_, command, arguments) = action.request(&facts.yard.name).into_parts();
                        Plan {
                            yard: facts.key(),
                            command,
                            arguments,
                            ends: None,
                            app_change: true,
                            fingerprint: None,
                            then: None,
                        }
                    })
                    .map_err(|_| UNKNOWN_TOOL.to_owned()),
            },
            |reason| {
                let visible = (power == Power::Running && sentence != UNKNOWN_TOOL)
                    || (power == Power::Outdated
                        && !facts.holds(facts.apps.read)
                        && (on || !requested));
                Switch::blocked(visible.then_some(on), reason)
            },
        ),
    }
}

/// Only an unambiguous reading can settle a completed switch operation.
pub fn matches_change(apps: &YardApps, command: &str, arguments: &[String]) -> Option<bool> {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words[..] {
        [verb @ ("enable" | "disable"), name] if command == INTEGRATION => {
            let tools = apps.tools.value().ok()?;
            let has = |names: &[String]| names.iter().any(|one| one == name);
            if verb == "disable" {
                return Some(!has(tools.requested()));
            }
            let on = has(tools.effective());
            if !tools.allowed() || (!on && has(tools.requested())) {
                return None;
            }
            Some(on)
        }
        ["add", "--key", _, "--label", label] if command == ACCESS => {
            let mut computers = apps.access.value().ok()?.computers.iter();
            let active = |one: &Computer| one.status == AccessStatus::Active;
            Some(computers.any(|one| one.label == *label && active(one)))
        }
        ["revoke", fingerprint] if command == ACCESS => {
            let mut computers = apps.access.value().ok()?.computers.iter();
            Some(!computers.any(|one| one.fingerprint == *fingerprint))
        }
        [verb] => {
            let list = apps.resources.value().ok()?;
            let mut matching = list
                .resources
                .iter()
                .filter(|r| r.command == command && (r.shutdown == verb || r.bring_up == verb));
            let resource = matching.next()?;
            if !list.running || matching.next().is_some() {
                return None;
            }
            Some(position(resource)? == (resource.bring_up == verb))
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "apps_tests.rs"]
mod tests;
