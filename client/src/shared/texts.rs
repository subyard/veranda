//! The words for the page "Shared settings". They hold setting values, which are no secrets, but no
//! file contents, paths or commands, and nothing that a host sent as free text except why a part could
//! not be read.
use super::plan::{one_repository, Action, Keep, Peer};
use super::state::*;
use crate::words::hidden;

const LONGEST: usize = 60;
/// More hosts than this are counted in a sentence.
const NAMED: usize = 3;

/// The value of this setting in a sentence or a cell, in one line.
pub fn of(setting: Option<&Reading>, shown: Option<&SettingValue>) -> String {
    match (setting, shown.and_then(SettingValue::text)) {
        (Some(setting), _) if setting.file && shown.is_some() => "a file".into(),
        (Some(setting), Some("1")) if setting.yes_no => "yes".into(),
        (Some(setting), Some("0")) if setting.yes_no => "no".into(),
        _ => value(shown),
    }
}
fn value(value: Option<&SettingValue>) -> String {
    match value {
        None => "not set".into(),
        Some(SettingValue::Hidden) => "a value that is not shown".into(),
        Some(SettingValue::Text(text)) => short(text),
    }
}
fn short(text: &str) -> String {
    // A hidden character stays and gets its sign, although some count as space.
    let space = |c: char| c.is_whitespace() && !hidden(c);
    let words = text.split(space).filter(|word| !word.is_empty());
    let line = words.collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return "empty".into();
    }
    match line.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}
fn count(number: usize, one: &str) -> String {
    match number {
        1 => format!("1 {one}"),
        _ => format!("{number} {one}s"),
    }
}
fn yards(names: &[String]) -> String {
    match names {
        [one] => format!("yard {one}"),
        _ => format!("{}: {}", count(names.len(), "yard"), names.join(", ")),
    }
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "Shared",
            Self::Exception => "Exception",
            Self::OwnValue | Self::NotShared => "Own value",
            Self::YardDiffers => "Yard differs",
            Self::Stuck => "Differs from the shared copy",
            Self::NotReceived => "Not received",
            Self::NotApplied => "Not applied",
            Self::NotSent => "Not sent",
            Self::NotKnown => "Not known",
            Self::Unknown => "Unknown",
            Self::Default => "Default",
            Self::AddsUp => "Adds up",
        }
    }
}
impl Action {
    /// The one button of the row; none where only an update helps.
    pub fn label(&self) -> Option<&'static str> {
        Some(match self {
            Self::Receive => "Receive…",
            Self::Remove(..) => "Use shared value…",
            Self::Apply(_) => "Apply…",
            Self::TakeShared => "Take the shared version…",
            Self::Send => "Open Repository",
            Self::Update(_) => return None,
        })
    }
}

/// What a host that joins has now and afterwards; `some` are the yards, if it is not every one.
pub fn changes(
    setting: &Reading,
    before: Option<&SettingValue>,
    after: &SettingValue,
    some: Option<&Vec<String>>,
) -> String {
    let (now, then) = (of(Some(setting), before), of(Some(setting), Some(after)));
    let text = match setting.adds_up {
        true => format!("{then} is added to what it has now: {now}"),
        false => format!("{now} now, {then} afterwards"),
    };
    match some {
        Some(names) => format!("{text} ({})", yards(names)),
        None => text,
    }
}

/// The sentences of a host's row, the most important one first.
pub fn cell(cell: &Cell) -> Vec<String> {
    let host = match cell.host.0 {
        Some(_) => &cell.name,
        None => "this computer",
    };
    let with_own = cell.yards.iter().filter(|yard| {
        let mut layers = yard.layers.iter();
        layers.any(|layer| layer.place.of_a_yard())
    });
    let with_own: Vec<_> = with_own.map(|yard| yard.yard.clone()).collect();
    let of_template = cell.yards.iter();
    let of_template = of_template.filter(|yard| Layer::of_template(&yard.layers));
    let of_template: Vec<_> = of_template.map(|yard| yard.yard.clone()).collect();
    let unread: Vec<_> = cell.unread.iter().map(|(yard, _)| yard.clone()).collect();
    let state = match cell.state {
        State::Shared => format!("Follows the shared value · {}", applied(cell)),
        State::Exception => "Keeps its own value, as an exception in the shared settings.".into(),
        State::OwnValue => "A value saved on this host hides the shared one. It does not follow a later change.".into(),
        State::YardDiffers => format!("A value of its own is set for {}.", yards(&with_own)),
        State::Stuck => "This host has to take the shared version before anything else can be changed in its shared settings.".into(),
        State::NotReceived if cell.fresh => "Has not received the newest shared settings.".into(),
        State::NotReceived => "As of the last look it has not received the newest shared settings.".into(),
        State::NotApplied => format!("Saved · {}", applied(cell)),
        // The sentence below says it.
        State::NotSent => String::new(),
        State::NotKnown => "The Subyard on this host does not know this setting.".into(),
        State::Unknown => match &cell.away {
            Some(why) if cell.yards.is_empty() => away(why),
            Some(why) => format!("{} The value is from the last answer.", away(why)),
            None => "Veranda cannot tell whether this host follows the shared value.".into(),
        },
        State::Default if of_template.is_empty() => "Uses the default of Subyard.".into(),
        State::Default if of_template.len() == cell.yards.len() => {
            format!("Uses the template of {}, which comes with Subyard.", yards(&of_template))
        }
        State::Default => format!(
            "Uses the default of Subyard, and the template of {}.",
            yards(&of_template)
        ),
        State::NotShared => "Its own value. The setting is not shared.".into(),
        State::AddsUp => "The values from all places add up, so none replaces another.".into(),
    };
    let mut lines = vec![state];
    if cell.unsent {
        let when = if cell.fresh {
            "Something"
        } else {
            "As of the last look something"
        };
        // A host that differs can send nothing any more.
        let way = match cell.state {
            State::Stuck => String::new(),
            _ => format!(" Save it on the page Repository of {host}."),
        };
        lines.push(format!(
            "{when} saved on {host} is not on the Git server. It can be this setting.{way}"
        ));
    }
    if !unread.is_empty() {
        lines.push(format!("Not everything could be read: {}.", yards(&unread)));
    }
    if cell.newer == Newer::CannotTell {
        lines.push("Cannot tell whether newer settings wait.".into());
    }
    if let Keep::Changes(names) = &cell.keep {
        lines.push(format!(
            "The value of this host cannot be kept: it would also change {}.",
            yards(names)
        ));
    }
    lines.retain(|line| !line.is_empty());
    lines
}
/// The result of a save for all on a host that has something unsent now. `saved`: what is not sent is this
/// setting with this value, by a fresh answer. A host that differs can send nothing any more.
pub fn save_not_sent(host: &str, setting: &str, saved: bool, copy: &Copy) -> String {
    let what = match saved {
        true => format!("“{setting}” was saved on {host}, but it did not reach the Git server. The other hosts do not get it."),
        false => format!("Something saved on {host} is not on the Git server. It can be this setting."),
    };
    let way = match copy.stuck {
        Some(_) => "Take the shared version",
        None => "Save it",
    };
    format!("{what} {way} on the page Repository of {host}.")
}
fn named(hosts: &[&str]) -> String {
    match hosts {
        [rest @ .., last] if (1..NAMED).contains(&rest.len()) => {
            format!("{} and {last}", rest.join(", "))
        }
        [one] => (*one).into(),
        _ => {
            let (first, rest) = hosts.split_at(NAMED - 1);
            format!("{} and {} more hosts", first.join(", "), rest.len())
        }
    }
}
/// These hosts are being read, so nothing is said of them yet.
pub fn checking(hosts: &[&str]) -> String {
    format!("Checking {}…", named(hosts))
}
/// What a value saved for all means for these hosts, in one line for each kind. `at`: when the Git
/// server was looked at, if that was before.
pub fn peers(kind: Peer, at: Option<&str>, hosts: &[&str]) -> String {
    let named = named(hosts);
    let one = hosts.len() == 1;
    let of = |single: &str, several: &str| if one { single } else { several }.to_owned();
    match kind {
        Peer::Takes => {
            named
                + &of(
                    " takes the value when it receives the shared settings.",
                    " take the value when they receive the shared settings.",
                )
        }
        Peer::Keeps => {
            named
                + &of(
                    " keeps its own value until you use the shared one there.",
                    " keep their own values until you use the shared one there.",
                )
        }
        Peer::YardKeeps => {
            of("A yard of ", "Yards of ")
                + &named
                + &of(" has its own value.", " have their own values.")
        }
        Peer::Unsent(fresh) => {
            let when = match at {
                _ if fresh => String::new(),
                Some(at) => format!("As of {at} "),
                None => "As of the last look ".into(),
            };
            let text = of(
                " has something that is not sent; it cannot receive before that.",
                " have something that is not sent; they cannot receive before that.",
            );
            format!("{when}{named}{text}")
        }
        Peer::Stuck => {
            named
                + &of(
                    " has to take the shared version first.",
                    " have to take the shared version first.",
                )
        }
        Peer::Lacks => format!("The Subyard on {named} does not know this setting."),
        Peer::Unknown => format!("Nothing is known about {named}."),
    }
}
/// What a dialog says before its plan; `None` if it can go on.
pub fn still(still: Still) -> Option<&'static str> {
    match still {
        Still::Unchanged => None,
        Still::Changed => Some("The setting has changed on this host since this dialog was opened. Look at the new value first."),
        Still::CannotVerify => Some("Veranda cannot tell whether the setting has changed on this host: its value is not shown in full, or a part of the answer is missing."),
    }
}
/// Why a host has no current answer.
pub fn away(away: &Away) -> String {
    match away {
        Away::NotRead => "This host was not read yet.".into(),
        Away::Changing => "This host is being changed.".into(),
        Away::Checking => "Checking…".into(),
        Away::Failed(why) => why.clone(),
    }
}
fn applied(cell: &Cell) -> String {
    if !cell.apply.is_empty() {
        return format!("not applied yet in {}", yards(&cell.apply));
    }
    let why = match cell.unproven {
        None => "in force",
        Some(Why::NotAsked) => "not checked yet whether it is applied",
        Some(Why::NotOffered) => {
            "whether it is applied is not known: this needs a newer Subyard on the host"
        }
        Some(Why::NotTracked) => "Subyard does not report whether this setting is applied",
        Some(Why::Stopped) => "not applied or not compared where a yard is stopped",
        Some(Why::Missing) => "one of its yards does not exist yet",
        Some(Why::Failed) => "it could not be checked whether it is applied",
        Some(Why::NotCompared) => "whether it is applied is not known",
        Some(Why::NewerSubyard) => "Update Veranda to see whether it is applied",
    };
    why.into()
}

/// The line of a setting in the table: whether the hosts have the same, and what is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub text: String,
    /// Hosts that could be compared have other values.
    pub differs: bool,
}
pub fn verdict(setting: &str, hosts: &[Host]) -> Verdict {
    let mut differs = false;
    let text = compared(setting, hosts, &mut differs);
    Verdict { text, differs }
}
fn compared(setting: &str, hosts: &[Host], differs: &mut bool) -> String {
    let cells = cells(setting, hosts);
    if cells.is_empty() {
        return "No host is connected".into();
    }
    let on = |state: State| cells.iter().filter(|cell| cell.state == state).count();
    let one = one_repository(hosts);
    let any = hosts
        .iter()
        .filter_map(Host::read)
        .find_map(|read| read.any(setting));
    // `None` stands for a host whose yards differ. Values are compared in full, before they are cut.
    let mut values: Vec<(Option<Option<&SettingValue>>, usize)> = vec![];
    for cell in cells.iter().filter(|cell| cell.compares) {
        let mut own = cell.yards.iter().map(|yard| yard.value.as_ref());
        let first = own.next().flatten();
        let one = own.all(|value| value == first).then_some(first);
        let same = |known: &Option<Option<&SettingValue>>| match (*known, one) {
            (Some(known), Some(one)) => SettingValue::same(known, one),
            _ => false,
        };
        match values.iter_mut().find(|(known, _)| same(known)) {
            Some((_, number)) => *number += 1,
            None => values.push((one, 1)),
        }
    }
    let base = match values.as_slice() {
        _ if !one => {
            "Not compared: the hosts follow different repositories, or an address is not shown"
                .into()
        }
        _ if any.is_some_and(|any| any.adds_up) => "The values of each host add up".into(),
        _ if any.is_some_and(|any| any.file) => "A file · contents are not compared".into(),
        [] => "Not compared".into(),
        [(Some(one), number)] => format!("{} on {}", of(any, *one), count(*number, "host")),
        several => {
            *differs = true;
            let on = several.iter().map(|(one, number)| match one {
                Some(one) => format!("{} on {number}", of(any, *one)),
                None => format!("different values in the yards of {number}"),
            });
            format!("Differs: {}", on.collect::<Vec<_>>().join(", "))
        }
    };
    let checking = |cell: &&Cell| cell.away == Some(Away::Checking);
    // The contents of a file are compared nowhere, so there only what was not read counts.
    let file = any.is_some_and(|any| any.file);
    let left_out = |cell: &&Cell| {
        let compares = match file {
            true => cell.whole && cell.state != State::Unknown,
            false => cell.compares,
        };
        !compares && !checking(cell) && cell.state != State::NotKnown
    };
    let tells = |cell: &&Cell| cell.newer == Newer::CannotTell;
    let open = [
        (on(State::OwnValue), "own value in the way on"),
        (on(State::YardDiffers), "a yard differs on"),
        (on(State::Stuck), "differs from the shared copy on"),
        (on(State::NotReceived), "not received on"),
        (on(State::NotApplied), "not applied on"),
        (
            cells.iter().filter(|cell| cell.unsent).count(),
            "not sent on",
        ),
        (on(State::NotKnown), "not known on"),
        (
            cells.iter().filter(left_out).count(),
            "could not be compared on",
        ),
        (
            cells.iter().filter(tells).count(),
            "cannot tell whether newer settings wait on",
        ),
        (cells.iter().filter(checking).count(), "checking"),
    ];
    let open = open.iter().filter(|(number, _)| *number > 0);
    let open = open.map(|(number, text)| format!("{text} {number}"));
    let parts: Vec<_> = std::iter::once(base).chain(open).collect();
    parts.join(" · ")
}

/// The row of a host on the tab "Hosts".
pub fn standing(host: &Host) -> String {
    match host.read() {
        Some(read) => standing_of(read),
        None => host.away().map(away).unwrap_or_default(),
    }
}
/// How the host stands to the shared settings, by this answer.
pub fn standing_of(read: &HostRead) -> String {
    let copy = match &read.link {
        Ok(Link::NotConnected) => return "Not connected to the shared settings.".into(),
        Ok(Link::Broken(why)) => {
            let (what, way) = broken(*why);
            return format!("{what}. {way}");
        }
        Ok(Link::Connected(copy)) => copy,
        Err(why) => return why.clone(),
    };
    if let Some(why) = copy.stuck {
        return stuck(why).into();
    }
    if copy.unsent {
        return match &read.server {
            Server::Answered(_) if read.is_fresh() => {
                "Has a change that is not on the Git server yet."
            }
            _ => "Has a change that was not on the Git server at the last look.",
        }
        .into();
    }
    match &read.server {
        Server::Answered(news) if news.behind > 0 && read.is_fresh() => {
            let from = news.changes.first().and_then(|change| change.host.as_ref());
            let from = from.map_or(String::new(), |host| format!(" The last one names {host}."));
            let changes = usize::try_from(news.behind).unwrap_or(usize::MAX);
            format!("Has not received {}.{from}", count(changes, "change"))
        }
        _ if copy.behind > 0 => {
            "As of the last look it has not received the newest shared settings.".into()
        }
        Server::Answered(_) if read.kept => {
            "As of the last look it had the newest shared settings.".into()
        }
        Server::Answered(_) | Server::Received => "Has the newest shared settings.".into(),
        Server::Failed(why) => format!("{} It has the settings it received last.", cause(*why)),
        Server::Unavailable(why) => format!("Cannot tell whether newer settings wait. {why}"),
        Server::NotAsked => "Connected. The Git server was not asked for newer settings.".into(),
    }
}
/// What is wrong with the copy on a host, and what helps. Every page says it with these words.
pub fn broken(why: Broken) -> (&'static str, &'static str) {
    match why {
        Broken::Unreadable => (
            "The copy of the shared settings on this host cannot be read",
            "Connect the same repository again. If that does not help, the copy has to be repaired on the host.",
        ),
        Broken::Unlinked => (
            "The copy of the shared settings on this host has no connection to a repository",
            "This can happen if the Git server refused the first change. No operation of Subyard repairs it: the copy has to be repaired on the host.",
        ),
        Broken::Interrupted => (
            "An earlier change was interrupted",
            "Receiving finishes it first and shows that in the plan.",
        ),
    }
}
fn stuck(why: Stuck) -> &'static str {
    match why {
        Stuck::Diverged => "This host and the Git server both have changes that the other lacks.",
        Stuck::Changed => "Files of the shared settings were changed by hand on this host.",
    }
}

/// Why the Git server could not be used, and what helps.
pub fn cause(cause: Cause) -> &'static str {
    match cause {
        Cause::Network => {
            "This host cannot reach the Git server. Check its network, then try again."
        }
        Cause::SignIn => {
            "The Git server did not accept the key of this host, or the key is locked with a passphrase. The host signs in with its own key."
        }
        Cause::LockedKey => {
            "The key that this host uses for the Git server is locked. Unlock it on the host, then try again."
        }
        Cause::HostKey => {
            "This host does not know the key of the Git server, or the key has changed. Check it on the host before you go on."
        }
        Cause::Other => "This host could not use the Git server, and did not say why.",
    }
}
