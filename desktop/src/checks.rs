//! The checks of an Overview: one row per question, answered from what the host reported. An
//! unknown value is never shown as a good one, and a check without data is not made up: "in order"
//! needs a word that is known to be good, and everything else that comes stays unknown.
use crate::network::fault;
use crate::repository::{exchange, last_look, shared, Exchange, Shared};
use crate::sections::Section;
use crate::settings::{belongs, changed};
use crate::status::Icon;
use crate::wording::{list, plural, problem, trouble};
use veranda_lib::actions::Action;
use veranda_lib::client::{HostSyncStatus, Part, Profiles, Setting, SyncPeer};
use veranda_lib::functions::Subyard;
use veranda_lib::history::History;
use veranda_lib::local_fleet::{LocalYard, YardReadiness};
use veranda_lib::network::Network;
use veranda_lib::protocol::{ReadinessFreshness, RecordKind, RecordState};
use veranda_lib::readiness::Readiness;
use veranda_lib::release::{Release, ReleaseState};
use veranda_lib::repair::Offer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Ok,
    /// A fact that needs no judgement.
    Info,
    Attention,
    Problem,
    Unknown,
    /// The answer is on its way.
    Checking,
}
impl CheckState {
    pub fn icon(self) -> Icon {
        match self {
            Self::Ok => Icon::Ok,
            Self::Info => Icon::Info,
            Self::Attention => Icon::Attention,
            Self::Problem => Icon::Error,
            Self::Unknown => Icon::Unknown,
            Self::Checking => Icon::Busy,
        }
    }
    /// For those who do not see the icon.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "In order",
            Self::Info => "Information",
            Self::Attention => "Needs attention",
            Self::Problem => "Problem",
            Self::Unknown => "Unknown",
            Self::Checking => "Being checked",
        }
    }
}

/// A time as the host sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    Text(String),
    /// Seconds since 1970.
    Unix(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// Stable, so that its row survives a refresh.
    pub id: String,
    pub state: CheckState,
    pub sentence: String,
    pub detail: Option<String>,
    /// The code or the words of Subyard, for the advanced details.
    pub raw: Option<String>,
    /// What the row says about a time, and the time.
    pub time: Option<(&'static str, When)>,
    /// The section that the row opens.
    pub target: Option<Section>,
    /// It belongs to the check above it.
    pub nested: bool,
    /// The way out that the host offers for a problem.
    pub offer: Option<Box<Offer>>,
}
impl Check {
    fn new(id: &str, state: CheckState, sentence: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            state,
            sentence: sentence.into(),
            detail: None,
            raw: None,
            time: None,
            target: None,
            nested: false,
            offer: None,
        }
    }
    fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }
    fn raw(mut self, text: String) -> Self {
        self.raw = Some(text).filter(|text| !text.is_empty());
        self
    }
    fn opens(mut self, section: Section) -> Self {
        self.target = Some(section);
        self
    }
    fn checked(mut self, time: Option<&String>) -> Self {
        self.time = time.map(|time| ("Checked", When::Text(time.clone())));
        self
    }
    /// What the check knows is old, or changed since. Its row stays, and so does its text below,
    /// but it concludes nothing until the new answer is there.
    fn pending(mut self) -> Self {
        self.offer = None;
        self.state = CheckState::Checking;
        if !self.nested {
            let title = self.sentence.split(": ").next().unwrap_or_default();
            self.sentence = format!("{title}: being checked");
        }
        self
    }
    fn nested(mut self) -> Self {
        self.nested = true;
        self
    }
}

/// The check of a part, or the one that stands in its place: which side to update, or that the
/// host did not answer this time.
fn answer<'a, T>(
    part: &'a Part<T>,
    (id, title): (&str, &str),
    say: impl FnOnce(&'a T) -> Check,
) -> Check {
    match part {
        Part::Read(value) => say(value),
        Part::Unavailable(answer) => {
            Check::new(id, CheckState::Info, format!("{title}: not available")).detail(&answer.text)
        }
        Part::Failed(error) => Check::new(
            id,
            CheckState::Unknown,
            format!("{title}: could not be read"),
        )
        .detail(error.plain())
        .raw(format!("Error code: {}", error.code)),
    }
}

/// The place of a part that was asked for and did not answer yet.
fn checking(id: &str, title: &str) -> Check {
    Check::new(id, CheckState::Checking, format!("{title}: being checked"))
}

/// Why a page has nothing to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// Subyard does not offer it to Veranda: the reason.
    NotYet(String),
    /// It could not be read this time.
    Failed(String),
}
impl Missing {
    /// The reason alone, where it stands in a line of its own.
    pub fn text(self) -> String {
        match self {
            Self::NotYet(text) | Self::Failed(text) => text,
        }
    }
}

/// One part of a page.
pub struct Known<'a, T> {
    /// The last answer, if there is one.
    pub part: Option<&'a Part<T>>,
    /// Nothing changed since that answer.
    pub current: bool,
    /// A new answer is on its way.
    pub asked: bool,
}
impl<T> Clone for Known<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Known<'_, T> {}
impl<'a, T> Known<'a, T> {
    /// The value, or what a page says in its place.
    pub fn split(self, advanced: bool) -> (Option<&'a T>, Option<Missing>) {
        match self.part {
            Some(Part::Read(value)) => (Some(value), None),
            Some(Part::Unavailable(answer)) => (None, Some(Missing::NotYet(answer.text.clone()))),
            Some(Part::Failed(error)) => (None, Some(Missing::Failed(trouble(error, advanced)))),
            None => (None, None),
        }
    }
    fn check(self, (id, title): (&str, &str), say: impl FnOnce(&'a T) -> Check) -> Option<Check> {
        let Some(part) = self.part else {
            return self.asked.then(|| checking(id, title));
        };
        let check = answer(part, (id, title), say);
        Some(if self.current { check } else { check.pending() })
    }
}

/// What the Overview of a host knows.
pub struct HostFacts<'a> {
    /// The inventory of the host is the one of now.
    pub fresh: bool,
    pub local: bool,
    pub subyard: &'a Subyard,
    pub yards: &'a [LocalYard],
    pub release: Known<'a, Release>,
    pub sync: Known<'a, HostSyncStatus>,
    /// What the Git server said when the user asked for it, as long as nothing changed since.
    pub look: Option<&'a History>,
    pub network: Known<'a, Network>,
}

pub fn host_checks(facts: &HostFacts) -> Vec<Check> {
    let connection = if facts.local {
        Check::new("connection", CheckState::Ok, "Connection: on this computer")
            .detail("Veranda talks to Subyard here directly")
    } else {
        Check::new(
            "connection",
            CheckState::Ok,
            "Connection: this is the server you confirmed",
        )
        .detail("Its key is checked at every connection")
    };
    let subyard = installed(facts);
    let mut checks = vec![connection, subyard];
    let settings = ("shared-settings", "Shared settings");
    let say = |sync| shared_settings(sync, facts.look);
    let settings = facts.sync.check(settings, say);
    // One answer has both. If it is missing, one row says so.
    let read = facts.sync.part.is_none_or(|part| part.value().is_ok());
    let secrets = read.then(|| facts.sync.check(("secrets", "Secrets"), secrets));
    checks.extend(settings.map(|check| check.opens(Section::Repository)));
    checks.extend(secrets.flatten().map(|check| check.opens(Section::Keys)));
    if facts.yards.len() > 1 {
        let named = ("network", "Network");
        let network = facts.network.check(named, host_network);
        checks.extend(network.map(|check| check.opens(Section::Network)));
    }
    if !facts.fresh {
        checks = checks.into_iter().map(Check::pending).collect();
    }
    checks
}

/// Whether the Subyard of the host works with this Veranda, and whether an update of it is finished.
fn installed(facts: &HostFacts) -> Check {
    let title = format!("Subyard {}", facts.subyard.version());
    let check = |state, text: &str| Check::new("subyard", state, format!("{title}: {text}"));
    let works = || {
        if facts.subyard.newer() {
            check(CheckState::Attention, "newer than this Veranda")
                .detail("What this Veranda does not know stays read-only until you update it")
        } else {
            check(CheckState::Ok, "works with this Veranda")
        }
    };
    // An older Subyard finishes it as a part of the next update.
    let finish = || {
        [Action::FINISH_MIGRATION, Action::UPDATE_SUBYARD]
            .into_iter()
            .find_map(|action| Offer::of_host(action, facts.subyard))
            .map(Box::new)
    };
    let say = |release: &Release| {
        let mut check = match release.state() {
            ReleaseState::Ready => return works(),
            ReleaseState::Unfinished => {
                let mut check = check(CheckState::Problem, "its update is not finished");
                check.offer = finish();
                check.detail("Finish it before you change anything else on this host")
            }
            ReleaseState::NeedsCare => {
                let mut check = check(CheckState::Problem, "needs care");
                check.offer = finish();
                let look = "Whoever looks after the host has to put its Subyard in order there";
                let detail = match &check.offer {
                    Some(offer) => format!(
                        "{} can help. {look} if it does not",
                        offer.action().button()
                    ),
                    None => look.into(),
                };
                check.detail(detail)
            }
            ReleaseState::Unknown => check(CheckState::Unknown, "its state is unknown")
                .detail("The host cannot tell whether its last update is finished"),
        };
        check = check.raw(release.advanced().join("\n"));
        check
    };
    match facts.release.part {
        // The Subyard is known to work; only what it lacks to be asked is not a fault of it.
        Some(Part::Unavailable(answer)) if !facts.subyard.newer() => works().detail(format!(
            "Whether its last update is finished cannot be read. {}",
            answer.text
        )),
        Some(Part::Unavailable(_)) => works(),
        _ => facts
            .release
            .check(("subyard", &title), say)
            .unwrap_or_else(works),
    }
}

fn shared_settings(sync: &HostSyncStatus, look: Option<&History>) -> Check {
    let check = |state, text: &str| {
        Check::new("shared-settings", state, format!("Shared settings: {text}"))
    };
    let mut check = match shared(sync, look) {
        Shared::NotSetUp => {
            return check(CheckState::Info, "not set up")
                .detail("The settings of this host are kept on it only");
        }
        Shared::Broken(_) => {
            return check(CheckState::Problem, "their copy on this host does not work");
        }
        Shared::Unknown => return check(CheckState::Unknown, "their state is unknown"),
        Shared::NotCompared => {
            return check(CheckState::Unknown, "not compared with the shared copy");
        }
        Shared::Contradicting => check(CheckState::Problem, "a change is not finished")
            .detail("Files in their copy on this host contradict each other"),
        Shared::Interrupted => check(CheckState::Problem, "a change is not finished")
            .detail("An earlier change was interrupted"),
        Shared::Differs { ahead, behind } => check(
            CheckState::Problem,
            "this host differs from the shared copy",
        )
        .detail(format!(
            "{} made here, {behind} made elsewhere",
            plural(ahead, "change")
        )),
        Shared::Waiting(behind) => {
            let text = match behind {
                0 => "newer changes are waiting".into(),
                1 => "1 newer change is waiting".into(),
                _ => format!("{behind} newer changes are waiting"),
            };
            check(CheckState::Attention, &text)
        }
        Shared::NotShared(_) => check(CheckState::Attention, "changes of this host are not shared"),
        Shared::Same => check(CheckState::Ok, "up to date"),
    };
    // Without a look asked for, the host answers from its last one at the Git server.
    check.time = last_look(sync, look).map(|time| ("As of", When::Text(time.into())));
    check
}

fn secrets(sync: &HostSyncStatus) -> Check {
    let check = |state, text: &str| Check::new("secrets", state, format!("Secrets: {text}"));
    let credentials = sync.credentials();
    if credentials.state() != "available" {
        return check(CheckState::Unknown, "their state is unknown");
    }
    let peers: Vec<&SyncPeer> = credentials
        .peers()
        .iter()
        .filter(|peer| peer.trusted())
        .collect();
    let (records, conflicts) = (credentials.records(), credentials.conflicts());
    if peers.is_empty() && records == 0 {
        return check(CheckState::Info, "nothing shared yet")
            .detail("No other server is trusted and no secret is stored");
    }
    let shared = format!(
        "Shared with {} · {}",
        plural(peers.len(), "server"),
        plural(records as usize, "secret")
    );
    let failing: Vec<_> = peers
        .iter()
        .filter(|peer| exchange(peer) == Exchange::Failed)
        .map(|peer| peer.name())
        .collect();
    let never: Vec<_> = peers
        .iter()
        .filter(|peer| exchange(peer) == Exchange::Never)
        .map(|peer| peer.name())
        .collect();
    let open: Vec<_> = peers
        .iter()
        .filter(|peer| exchange(peer) == Exchange::Open)
        .map(|peer| peer.name())
        .collect();
    if conflicts > 0 {
        let text = format!("{} to resolve", plural(conflicts as usize, "conflict"));
        check(CheckState::Attention, &text).detail(shared)
    } else if !failing.is_empty() {
        let text = format!("the last exchange with {} failed", list(&failing));
        check(CheckState::Attention, &text).detail(shared)
    } else if peers.is_empty() {
        check(CheckState::Info, "kept on this host only").detail(plural(records as usize, "secret"))
    } else if !never.is_empty() {
        let text = format!("no exchange with {} yet", list(&never));
        check(CheckState::Unknown, &text).detail(shared)
    } else if !open.is_empty() {
        let text = format!("no result of the last exchange with {}", list(&open));
        check(CheckState::Unknown, &text).detail(shared)
    } else {
        let mut check = check(CheckState::Ok, "the last exchange succeeded").detail(shared);
        let oldest = peers.iter().map(|peer| peer.last_success()).min();
        check.time = oldest.map(|time| ("Exchanged", When::Unix(time)));
        check
    }
}

fn network_fault(network: &Network) -> Option<Check> {
    let (state, text, detail) = fault(network)?;
    let mut check = Check::new(
        "network",
        state,
        format!("Network: {}", text.trim_start_matches("is ")),
    );
    check.detail = detail;
    Some(check)
}

fn host_network(network: &Network) -> Check {
    network_fault(network).unwrap_or_else(|| {
        let text = if network.isolation.applied {
            let ways = network.links.len() + network.ports.len() + network.services.len();
            match (network.links.len(), ways) {
                (0, 0) => "Network: yards are separated".into(),
                (0, _) => format!(
                    "Network: yards are separated, {}",
                    plural(ways, "exception")
                ),
                (links, _) => format!("Network: yards are separated, {}", plural(links, "link")),
            }
        } else {
            "Network: yards reach each other".into()
        };
        Check::new("network", CheckState::Info, text).detail("Applied")
    })
}

/// What the Overview of a yard knows.
pub struct YardFacts<'a> {
    /// The inventory of the host is the one of now.
    pub fresh: bool,
    /// The label of its host.
    pub host: &'a str,
    pub yard: &'a LocalYard,
    pub subyard: &'a Subyard,
    /// All yards of the host.
    pub yards: usize,
    pub readiness: Known<'a, Readiness>,
    pub settings: Known<'a, Vec<Setting>>,
    pub profiles: Known<'a, Profiles>,
    pub network: Known<'a, Network>,
}

pub fn yard_checks(facts: &YardFacts) -> Vec<Check> {
    let projects = facts.yard.projects.len();
    let mut checks = vec![if projects == 0 {
        Check::new("projects", CheckState::Info, "Projects: none yet")
    } else {
        let text = format!("Projects: {projects} in this yard");
        Check::new("projects", CheckState::Info, text).detail("Listed below")
    }];
    checks.extend(problems(facts));
    let named = ("settings", "Settings");
    let settings = facts.settings.check(named, |all| changed_settings(all));
    checks.extend(settings.map(|check| check.opens(Section::Settings)));
    let named = ("environments", "Environments");
    let profiles = facts.profiles.check(named, environments);
    checks.extend(profiles.map(|check| check.opens(Section::Environments)));
    if facts.yards > 1 {
        let network = |network| yard_network(network, &facts.yard.name);
        checks.extend(facts.network.check(("network", "Network"), network));
    }
    if !facts.fresh {
        // The projects are listed as they were, so their number stays as well.
        let rest = checks.split_off(1);
        checks.extend(rest.into_iter().map(Check::pending));
    }
    checks
}

/// The number of problems that a list shows beside a yard: only a current answer is one.
pub fn problem_count(yard: &LocalYard) -> usize {
    yard.readiness.as_ref().map_or(0, |readiness| {
        if readiness.freshness == ReadinessFreshness::Current {
            readiness.findings as usize + usize::from(readiness.security_fail)
        } else {
            0
        }
    })
}

/// What a check of a yard found.
#[derive(Default)]
struct Found {
    problems: Vec<Check>,
    count: usize,
    unknown: usize,
    security: bool,
    /// What the host offers for a failed security check.
    secured: Option<Box<Offer>>,
}
impl Found {
    /// `asked` is the yard that was checked and the Subyard that answered. Without it no problem
    /// gets a button.
    fn in_records(readiness: &Readiness, asked: Option<(&Subyard, &str)>) -> Self {
        let mut found = Self::default();
        for record in &readiness.records {
            let profile = record.profile.as_deref();
            let place = format!(
                "{}/{}",
                profile.unwrap_or_default(),
                record.name.as_deref().unwrap_or_default()
            );
            let mut add = |id: &str, sentence: String, meaning: &str, raw: String, offer| {
                let mut check = Check::new(
                    &format!("problem:{place}/{id}"),
                    CheckState::Attention,
                    sentence,
                );
                check.offer = offer;
                found.problems.push(check.detail(meaning).raw(raw).nested());
            };
            let offer = |finding| {
                let (subyard, yard) = asked?;
                record.offer(finding, subyard, yard).map(Box::new)
            };
            match (&record.kind, &record.state) {
                // What is not installed has nothing to check.
                (_, RecordState::Ready | RecordState::Absent) => {}
                (RecordKind::Security, RecordState::Drift) => {
                    found.security = true;
                    let offer = record.findings.iter().find_map(offer);
                    found.secured = found.secured.take().or(offer);
                }
                (_, RecordState::Drift) if record.findings.is_empty() => {
                    let name = record.name.as_deref().or(profile).unwrap_or("A part");
                    let sentence = format!("{name} is not as it should be");
                    add(
                        "",
                        sentence,
                        "The host sent no details",
                        place.clone(),
                        None,
                    );
                }
                (_, RecordState::Drift) => {
                    for finding in &record.findings {
                        let (sentence, meaning) = problem(finding, profile);
                        let raw = format!(
                            "{place} · {} · the yard says: “{}”",
                            finding.id, finding.reason
                        );
                        add(&finding.id, sentence, meaning, raw, offer(finding));
                    }
                }
                _ => found.unknown += 1,
            }
        }
        found.count = found.problems.len();
        found
    }
}

/// Brings the numbers of a yard in line with the answer that has each problem, so that a list
/// never contradicts the page. A host that sends no numbers leaves the lists without.
pub fn count_problems(yard: &mut LocalYard, readiness: &Readiness) {
    if yard.readiness.is_none() {
        return;
    }
    let found = Found::in_records(readiness, None);
    let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
    yard.readiness = Some(YardReadiness {
        freshness: readiness.freshness.clone(),
        observed_at: readiness.observed_at.clone(),
        findings: count(found.count),
        unknown: count(found.unknown),
        security_fail: found.security,
    });
}

/// The inventory has the numbers of the last check, and `yard.readiness` the problems one by one.
fn problems(facts: &YardFacts) -> Vec<Check> {
    let check = |state, text: &str| Check::new("problems", state, format!("Problems: {text}"));
    let known = facts.readiness;
    let read = known.part.and_then(|part| part.value().ok());
    let counted = facts.yard.readiness.as_ref();
    let (freshness, observed, found) = match (read, counted) {
        (Some(readiness), _) => (
            &readiness.freshness,
            readiness.observed_at.as_ref(),
            Found::in_records(readiness, Some((facts.subyard, &facts.yard.name))),
        ),
        // The numbers alone, until the problems arrive or if they do not.
        (None, Some(counted))
            if known.part.is_some()
                || !known.asked
                || counted.freshness == ReadinessFreshness::Current =>
        {
            let found = Found {
                count: counted.findings as usize,
                unknown: counted.unknown as usize,
                security: counted.security_fail,
                ..Found::default()
            };
            (&counted.freshness, counted.observed_at.as_ref(), found)
        }
        _ => {
            let missing = known.check(("problems", "Problems"), |_| unreachable!("it is missing"));
            return missing.into_iter().collect();
        }
    };
    let mut rows = match freshness {
        ReadinessFreshness::Current => found_rows(facts, found),
        ReadinessFreshness::Absent => vec![check(CheckState::Unknown, "not checked yet")],
        _ => vec![check(CheckState::Unknown, "checked earlier")
            .detail("The yard may have changed since then. Refresh asks again")],
    };
    if *freshness != ReadinessFreshness::Absent {
        rows[0] = rows[0].clone().checked(observed);
    }
    if read.is_some() && !known.current {
        rows = rows.into_iter().map(Check::pending).collect();
    }
    rows
}

fn found_rows(facts: &YardFacts, found: Found) -> Vec<Check> {
    let check = |state, text: &str| Check::new("problems", state, format!("Problems: {text}"));
    let mut rows = found.problems;
    let listed = !rows.is_empty();
    let (count, unknown, security) = (found.count, found.unknown, found.security);
    if security {
        let mut row = Check::new(
            "problem:security",
            CheckState::Problem,
            "A security check of this yard did not pass",
        )
        .detail(format!(
            "{} keeps the details and does not send them.",
            facts.host
        ))
        .nested();
        row.offer = found.secured;
        rows.insert(0, row);
    }
    let total = count + usize::from(security);
    let mut first = match (total, unknown) {
        (0, 0) => check(CheckState::Ok, "none found"),
        (0, unknown) => check(
            CheckState::Unknown,
            &format!("{} gave no answer", plural(unknown, "check")),
        ),
        (total, _) => {
            let about = match (security, total) {
                (false, _) => "",
                (true, 1) => ", about security",
                (true, _) => ", 1 of them about security",
            };
            check(CheckState::Attention, &format!("{total} found{about}"))
        }
    };
    if total > 0 && unknown > 0 {
        first = first.detail(format!("{} gave no answer", plural(unknown, "check")));
    }
    if let (false, Some(Part::Unavailable(answer)), true) =
        (listed, facts.readiness.part, count > 0)
    {
        first = first.detail(format!("To see them: {}", answer.text));
    }
    rows.insert(0, first);
    rows
}

fn changed_settings(settings: &[Setting]) -> Check {
    let check = |state, text: &str| {
        Check::new("settings", state, format!("Settings: {text}"))
            .detail("Ports, limits and tools of this yard")
    };
    let listed = settings.iter().filter(|setting| belongs(setting, "yard"));
    let changed: Vec<_> = listed.map(changed).collect();
    let count = |wanted| changed.iter().filter(|changed| **changed == wanted).count();
    match (count(Some(true)), count(None)) {
        (0, 0) => check(CheckState::Info, "all at their defaults"),
        (0, unknown) => check(
            CheckState::Unknown,
            &format!("the source of {} is unknown", plural(unknown, "value")),
        ),
        (count, _) => check(
            CheckState::Info,
            &format!("{count} changed from the defaults"),
        ),
    }
}

fn environments(profiles: &Profiles) -> Check {
    let check =
        |state, text: &str| Check::new("environments", state, format!("Environments: {text}"));
    let used: Vec<_> = profiles
        .profiles
        .iter()
        .filter(|profile| profile.effective())
        .collect();
    let of = |wanted: &dyn Fn(&str) -> bool| -> Vec<&str> {
        used.iter()
            .filter(|profile| wanted(profile.convergence()))
            .map(|profile| profile.name())
            .collect()
    };
    let ready = of(&|state| state == "current");
    let waiting = of(&|state| state == "changes-required");
    // A profile without a setup of its own has no check either.
    let without = of(&|state| state == "not-applicable");
    let unknown = of(&|state| !matches!(state, "current" | "changes-required" | "not-applicable"));
    let nothing = || format!("{} has nothing to set up", list(&without));
    if used.is_empty() {
        check(CheckState::Info, "none turned on")
    } else if !waiting.is_empty() {
        let verb = if waiting.len() == 1 { "needs" } else { "need" };
        check(
            CheckState::Attention,
            &format!("{} {verb} setup", list(&waiting)),
        )
    } else if !unknown.is_empty() {
        check(
            CheckState::Unknown,
            &format!("the state of {} is unknown", list(&unknown)),
        )
    } else if ready.is_empty() {
        check(CheckState::Info, &format!("{} turned on", without.len())).detail(nothing())
    } else {
        let check = check(CheckState::Ok, &format!("{} ready", ready.len()));
        if without.is_empty() {
            check
        } else {
            check.detail(nothing())
        }
    }
}

fn yard_network(network: &Network, yard: &str) -> Check {
    network_fault(network).unwrap_or_else(|| {
        let say = |text: &str| Check::new("network", CheckState::Info, format!("Network: {text}"));
        if !network.isolation.applied {
            return say("reaches the other yards").detail("Set on the host");
        }
        let linked: Vec<_> = network.linked(yard).collect();
        let mut text = "separated from other yards".to_owned();
        if !linked.is_empty() {
            text = format!("{text}, linked with {}", list(&linked));
        }
        // A port is open in one direction only.
        let from = network.ports.iter().filter(|port| port.from == yard);
        let to = network.ports.iter().filter(|port| port.to == yard);
        let ways = from
            .map(|port| format!("Reaches port {} of {}", port.port, port.to))
            .chain(to.map(|port| format!("{} reaches port {} here", port.from, port.port)));
        let beyond = network.services.iter().filter(|way| way.from == yard);
        let beyond = Some(beyond.count()).filter(|count| *count > 0);
        let beyond =
            beyond.map(|count| format!("Reaches {} outside the yards", plural(count, "port")));
        let ways: Vec<_> = ways.chain(beyond).collect();
        if ways.is_empty() {
            return say(&text).detail("Set on the host");
        }
        say(&format!("{text}, with {}", plural(ways.len(), "exception"))).detail(ways.join(" · "))
    })
}

#[cfg(test)]
#[path = "checks_tests.rs"]
mod tests;
