//! The checks of an Overview: one row per question, answered from what the host reported. An
//! unknown value is never shown as a good one, and a check without data is not made up.
use crate::sections::Section;
use crate::status::Icon;
use crate::wording::{list, plural, problem};
use veranda_lib::client::{HostSyncStatus, Part, Profiles, Setting, SyncPeer};
use veranda_lib::functions::Subyard;
use veranda_lib::local_fleet::LocalYard;
use veranda_lib::network::Network;
use veranda_lib::protocol::{NetworkConvergence, ReadinessFreshness, RecordKind, RecordState};
use veranda_lib::readiness::Readiness;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// Stable, so that its row survives a refresh.
    pub id: String,
    pub state: CheckState,
    pub sentence: String,
    pub detail: Option<String>,
    /// When the host looked, as it sent the time.
    pub checked: Option<String>,
    /// The section that the row opens.
    pub target: Option<Section>,
    /// It belongs to the check above it.
    pub nested: bool,
}
impl Check {
    fn new(id: &str, state: CheckState, sentence: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            state,
            sentence: sentence.into(),
            detail: None,
            checked: None,
            target: None,
            nested: false,
        }
    }
    fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }
    fn opens(mut self, section: Section) -> Self {
        self.target = Some(section);
        self
    }
    fn checked(mut self, time: Option<&String>) -> Self {
        self.checked = time.cloned();
        self
    }
    fn nested(mut self) -> Self {
        self.nested = true;
        self
    }
}

/// The value of a part, or the check that stands in its place: which side to update, or that the
/// host did not answer this time.
fn answer<'a, T>(part: &'a Part<T>, id: &str, title: &str) -> Result<&'a T, Check> {
    match part {
        Part::Read(value) => Ok(value),
        Part::Unavailable(answer) => {
            Err(
                Check::new(id, CheckState::Info, format!("{title}: not available"))
                    .detail(&answer.text),
            )
        }
        Part::Failed(error) => Err(Check::new(
            id,
            CheckState::Unknown,
            format!("{title}: could not be read"),
        )
        .detail(&error.message)),
    }
}

/// The place of a part that was asked for and did not answer yet.
fn checking(id: &str, title: &str) -> Check {
    Check::new(id, CheckState::Checking, format!("{title}: being checked"))
}

/// The answer to a part, or its place while the answer is on its way.
fn part<'a, T>(
    part: Option<&'a Part<T>>,
    asked: bool,
    (id, title): (&str, &str),
    say: impl FnOnce(&'a T) -> Check,
) -> Option<Check> {
    match part {
        Some(part) => Some(answer(part, id, title).map_or_else(|missing| missing, say)),
        None => asked.then(|| checking(id, title)),
    }
}

/// What the Overview of a host knows. The parts are missing until they were read once.
pub struct HostFacts<'a> {
    /// Missing parts were asked for and are on their way.
    pub asked: bool,
    pub local: bool,
    pub subyard: &'a Subyard,
    pub yards: &'a [LocalYard],
    pub sync: Option<&'a Part<HostSyncStatus>>,
    pub network: Option<&'a Part<Network>>,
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
    let version = facts.subyard.version();
    let subyard = if facts.subyard.newer() {
        Check::new(
            "subyard",
            CheckState::Attention,
            format!("Subyard {version}: newer than this Veranda"),
        )
        .detail("What this Veranda does not know stays read-only until you update it")
    } else {
        Check::new(
            "subyard",
            CheckState::Ok,
            format!("Subyard {version}: works with this Veranda"),
        )
    };
    let mut checks = vec![connection, subyard];
    if let Some(sync) = facts.sync {
        match answer(sync, "shared-settings", "Shared settings") {
            Ok(sync) => {
                checks.push(shared_settings(sync).opens(Section::Repository));
                checks.push(secrets(sync).opens(Section::Repository));
            }
            Err(missing) => checks.push(missing.opens(Section::Repository)),
        }
    } else if facts.asked {
        checks.push(checking("shared-settings", "Shared settings").opens(Section::Repository));
        checks.push(checking("secrets", "Secrets").opens(Section::Repository));
    }
    if facts.yards.len() > 1 {
        let name = ("network", "Network");
        checks.extend(part(facts.network, facts.asked, name, host_network));
    }
    checks
}

fn shared_settings(sync: &HostSyncStatus) -> Check {
    let check = |state, text: &str| {
        Check::new("shared-settings", state, format!("Shared settings: {text}"))
    };
    let git = match (sync.registration(), sync.git()) {
        ("not-configured", _) => {
            return check(CheckState::Info, "not set up")
                .detail("The settings of this host are kept on it only");
        }
        ("configured", Some(git)) if git.available() => git,
        ("configured" | "broken", _) => {
            return check(CheckState::Problem, "their copy on this host does not work");
        }
        _ => return check(CheckState::Unknown, "their state is unknown"),
    };
    let fetched = Some(git.last_fetch().to_owned()).filter(|time| !time.is_empty());
    let (ahead, behind) = (git.ahead() as usize, git.behind() as usize);
    let changed = git.staged() + git.unstaged() + git.untracked();
    if sync.recovery_required() || git.conflicts() > 0 {
        check(CheckState::Problem, "a change is not finished")
            .detail("Files in their copy on this host contradict each other")
    } else if ahead > 0 && behind > 0 {
        check(
            CheckState::Problem,
            "this host differs from the shared copy",
        )
        .detail(format!(
            "{} made here, {behind} made elsewhere",
            plural(ahead, "change")
        ))
    } else if behind > 0 {
        let verb = if behind == 1 { "is" } else { "are" };
        let waiting = format!("{} {verb} waiting", plural(behind, "newer change"));
        check(CheckState::Attention, &waiting).checked(fetched.as_ref())
    } else if ahead > 0 || changed > 0 {
        check(CheckState::Attention, "changes of this host are not shared")
            .checked(fetched.as_ref())
    } else if git.upstream().is_empty() {
        check(CheckState::Unknown, "not compared with the shared copy")
    } else {
        check(CheckState::Ok, "up to date").checked(fetched.as_ref())
    }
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
        .filter(|peer| peer.failed())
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
    } else {
        check(CheckState::Ok, "in sync").detail(shared)
    }
}

/// Whether the network is applied; `None` if it is, so that the caller says what it is.
fn network_fault(network: &Network) -> Option<Check> {
    let check = |state, text: &str| Check::new("network", state, format!("Network: {text}"));
    match &network.convergence {
        NetworkConvergence::Converged => None,
        NetworkConvergence::Drifted => Some(
            check(
                CheckState::Attention,
                "not as it is set for the yards of this host",
            )
            .detail("Something else changed it, or a change is not applied yet"),
        ),
        _ => {
            let mut unread: Vec<_> = network.unread.iter().map(|yard| &*yard.yard).collect();
            unread.dedup();
            let check = check(CheckState::Unknown, "could not be compared");
            Some(if unread.is_empty() {
                check
            } else {
                check.detail(format!("{} could not be read", list(&unread)))
            })
        }
    }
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

/// What the Overview of a yard knows. The parts are missing until they were read once.
pub struct YardFacts<'a> {
    /// Missing parts were asked for and are on their way.
    pub asked: bool,
    /// The label of its host.
    pub host: &'a str,
    pub yard: &'a LocalYard,
    /// All yards of the host.
    pub yards: usize,
    pub readiness: Option<&'a Part<Readiness>>,
    pub settings: Option<&'a Part<Vec<Setting>>>,
    pub profiles: Option<&'a Part<Profiles>>,
    pub network: Option<&'a Part<Network>>,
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
    let settings = part(facts.settings, facts.asked, named, |settings| {
        changed_settings(settings)
    });
    checks.extend(settings.map(|check| check.opens(Section::Settings)));
    let named = ("environments", "Environments");
    let profiles = part(facts.profiles, facts.asked, named, environments);
    checks.extend(profiles.map(|check| check.opens(Section::Environments)));
    if facts.yards > 1 {
        let named = ("network", "Network");
        checks.extend(part(facts.network, facts.asked, named, |network| {
            yard_network(network, &facts.yard.name)
        }));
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

/// The inventory has the numbers of the last check, and `yard.readiness` the problems one by one.
fn problems(facts: &YardFacts) -> Vec<Check> {
    let check = |state, text: &str| Check::new("problems", state, format!("Problems: {text}"));
    let part = match facts.readiness.map(|part| (part, part.value().ok())) {
        Some((_, Some(readiness))) => Some(readiness),
        Some((part, None)) if facts.yard.readiness.is_none() => {
            return answer(part, "problems", "Problems")
                .err()
                .into_iter()
                .collect();
        }
        _ => None,
    };
    let (freshness, observed) = match (part, &facts.yard.readiness) {
        (Some(readiness), _) => (&readiness.freshness, readiness.observed_at.as_ref()),
        (None, Some(readiness)) => (&readiness.freshness, readiness.observed_at.as_ref()),
        (None, None) if facts.asked => return vec![checking("problems", "Problems")],
        (None, None) => return vec![],
    };
    let waits = facts.asked && facts.readiness.is_none();
    if waits && *freshness != ReadinessFreshness::Current {
        return vec![checking("problems", "Problems")];
    }
    if *freshness == ReadinessFreshness::Absent {
        return vec![check(CheckState::Unknown, "not checked yet")];
    }
    if *freshness != ReadinessFreshness::Current {
        return vec![check(CheckState::Unknown, "checked earlier")
            .detail("The yard may have changed since then. Refresh asks again")
            .checked(observed)];
    }
    let mut rows = vec![];
    let (count, unknown, security) = match part {
        Some(readiness) => {
            let mut unknown = 0;
            let mut security = false;
            for record in &readiness.records {
                match (&record.kind, &record.state) {
                    (_, RecordState::Ready | RecordState::Absent) => {}
                    (RecordKind::Security, RecordState::Drift) => security = true,
                    (_, RecordState::Drift) => {
                        let profile = record.profile.as_deref();
                        for finding in &record.findings {
                            let (sentence, meaning) = problem(finding, profile);
                            let id = format!(
                                "problem:{}/{}/{}",
                                profile.unwrap_or_default(),
                                record.name.as_deref().unwrap_or_default(),
                                finding.id
                            );
                            rows.push(
                                Check::new(&id, CheckState::Attention, sentence)
                                    .detail(meaning)
                                    .nested(),
                            );
                        }
                    }
                    _ => unknown += 1,
                }
            }
            (rows.len(), unknown, security)
        }
        None => {
            let known = facts.yard.readiness.as_ref();
            known.map_or((0, 0, false), |known| {
                (
                    known.findings as usize,
                    known.unknown as usize,
                    known.security_fail,
                )
            })
        }
    };
    if security {
        rows.insert(
            0,
            Check::new(
                "problem:security",
                CheckState::Problem,
                "A security check of this yard did not pass",
            )
            .detail(format!(
                "{} keeps the details and does not send them.",
                facts.host
            ))
            .nested(),
        );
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
    }
    .checked(observed);
    if total > 0 && unknown > 0 {
        first = first.detail(format!("{} gave no answer", plural(unknown, "check")));
    }
    if let (None, Some(Part::Unavailable(answer)), true) = (part, facts.readiness, count > 0) {
        first = first.detail(format!("To see them: {}", answer.text));
    }
    rows.insert(0, first);
    rows
}

/// Whether the value comes from anywhere but Subyard itself.
fn changed(setting: &Setting) -> bool {
    setting
        .provenance()
        .iter()
        .any(|level| level.status() == "effective" && level.scope() != "shipped")
}

fn changed_settings(settings: &[Setting]) -> Check {
    match settings.iter().filter(|setting| changed(setting)).count() {
        0 => Check::new(
            "settings",
            CheckState::Info,
            "Settings: all at their defaults",
        ),
        count => Check::new(
            "settings",
            CheckState::Info,
            format!("Settings: {count} changed from the defaults"),
        ),
    }
    .detail("Ports, limits and tools of this yard")
}

fn environments(profiles: &Profiles) -> Check {
    let check =
        |state, text: &str| Check::new("environments", state, format!("Environments: {text}"));
    let used: Vec<_> = profiles
        .profiles
        .iter()
        .filter(|profile| profile.effective())
        .collect();
    let of = |state: &str| -> Vec<&str> {
        used.iter()
            .filter(|profile| profile.convergence() == state)
            .map(|profile| profile.name())
            .collect()
    };
    let (waiting, unknown) = (of("changes-required"), of("unknown"));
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
    } else {
        check(CheckState::Ok, &format!("{} ready", used.len()))
    }
}

fn yard_network(network: &Network, yard: &str) -> Check {
    network_fault(network).unwrap_or_else(|| {
        let linked: Vec<_> = network.linked(yard).collect();
        let text = match (network.isolation.applied, linked.is_empty()) {
            (false, _) => "Network: reaches the other yards".into(),
            (true, true) => "Network: separated from other yards".into(),
            (true, false) => format!(
                "Network: separated from other yards, linked with {}",
                list(&linked)
            ),
        };
        Check::new("network", CheckState::Info, text).detail("Set on the host")
    })
}

#[cfg(test)]
#[path = "checks_tests.rs"]
mod tests;
