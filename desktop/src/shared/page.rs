//! What the page "Shared settings" shows: the table of settings, one setting, and the hosts.
use super::SharedHosts;
use crate::status::{Clock, Icon};
use crate::wording::{list, plural, within};
use std::collections::BTreeMap;
use veranda_lib::functions::Function;
use veranda_lib::protocol::SettingApplication;
use veranda_lib::shared::plan::{
    one_repository, same_repository, save_for_all, take_shared, without_shared, Action, Keep,
    Request,
};
use veranda_lib::shared::state::{
    cell, cells, names, next, Away, Broken, Cell, Host, HostKey, HostRead, Layer, Link, Newer,
    Place, Reading, Server, SettingValue, State,
};
use veranda_lib::shared::texts::{self, Verdict};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Settings,
    Hosts,
    One(String),
}

/// What a control of the page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Show(View),
    /// A plan of this host. `take`: the refusal of the host leads on to the shared version.
    Ask {
        host: HostKey,
        request: Request,
        take: bool,
    },
    /// The page Repository of the host.
    Repository(HostKey),
    /// The dialog that connects this host.
    Connect(HostKey),
    /// The same for a host that is chosen there: none is connected yet.
    Start,
    /// The dialog of the setting on this host.
    Setting(HostKey, String),
    /// What each host has without the shared value, and then a plan.
    Removal,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    /// Unique among all buttons of the page.
    pub name: String,
    pub press: Press,
    pub suggested: bool,
    /// It can be used now.
    pub open: bool,
    /// Why the host does not offer it.
    pub reason: Option<String>,
}

/// More hosts than this are glyphs instead of columns.
pub const COLUMNS: usize = 3;
/// More hosts than this are glyphs without names.
pub const NAMED: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Attention,
    Shared,
}
impl Filter {
    pub const EACH: [Self; 3] = [Self::All, Self::Attention, Self::Shared];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Attention => "Need attention",
            Self::Shared => "Shared",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub about: String,
    /// No host is connected: the page says what it is for, and how far the user got.
    pub first: Option<String>,
    /// A host can start the list.
    pub start: bool,
    /// The hosts in the order of the cells.
    pub hosts: Vec<String>,
    pub counts: [usize; 3],
    pub rows: Vec<TableRow>,
    /// Hosts that are not connected.
    pub apart: Option<String>,
    pub apart_text: String,
    /// Connects the next one of them.
    pub connect: Option<Button>,
    /// In place of the rows.
    pub empty: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub name: String,
    pub title: String,
    pub icon: Icon,
    pub text: String,
    pub cells: Vec<TableCell>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    pub host: String,
    pub value: String,
    pub state: String,
    pub icon: Icon,
    /// From an earlier answer.
    pub old: bool,
}

/// One setting on all hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct One {
    pub title: String,
    pub about: String,
    pub icon: Icon,
    /// The shared value, or that there is none.
    pub shared: String,
    pub verdict: String,
    pub remove: Option<Button>,
    pub removal: Option<Removal>,
    pub hosts: Vec<HostRow>,
    /// Hosts that are not connected.
    pub apart: Vec<Line>,
    pub note: Option<&'static str>,
}
/// The shared value is removed on this host, and the others receive that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub press: Press,
    pub text: String,
    /// What each host has afterwards.
    pub after: Vec<(HostKey, String, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRow {
    pub key: HostKey,
    pub name: String,
    pub icon: Icon,
    pub state: &'static str,
    pub value: String,
    pub old: bool,
    pub lines: Vec<String>,
    pub buttons: Vec<Button>,
    /// Each yard: its name, and its value with the place that it comes from.
    pub yards: Vec<(String, String)>,
}

pub struct Hosts {
    pub rows: Vec<Line>,
    /// Where the shared settings are.
    pub facts: Vec<(String, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub key: HostKey,
    pub name: String,
    pub icon: Icon,
    pub text: String,
    /// The row leads to the page Repository of the host.
    pub opens: bool,
    pub connect: Option<Button>,
}

/// What decides whether a change can be asked for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    /// Something else has the window: a server is being connected, or nothing can be saved.
    pub taken: bool,
    pub advanced: bool,
}

/// Only a current answer says that a host is not connected.
pub(super) fn apart(host: &Host) -> bool {
    let link = host.read().map(|read| &read.link);
    matches!(link, Some(Ok(Link::NotConnected)))
}
fn checking(host: &Host) -> bool {
    matches!(
        host.away(),
        Some(Away::Checking | Away::NotRead | Away::Changing)
    )
}

fn needs_attention(icon: Icon) -> bool {
    matches!(icon, Icon::Attention | Icon::Unknown)
}

fn state_icon(cell: &Cell) -> Icon {
    match cell.state {
        State::Unknown => match cell.away {
            Some(Away::Checking | Away::Changing | Away::NotRead) => Icon::Busy,
            _ => Icon::Unknown,
        },
        State::Stuck => Icon::Error,
        State::NotReceived => Icon::Waiting,
        _ if cell.needs_attention() => Icon::Attention,
        State::Shared => Icon::Ok,
        State::Default => Icon::Stopped,
        _ => Icon::Info,
    }
}
fn state_text(cell: &Cell) -> &'static str {
    match cell.away {
        Some(Away::Checking) => "Checking…",
        Some(Away::Changing) => "Being changed",
        _ => cell.state.label(),
    }
}
/// The least that a row of the table says is the most urgent of its hosts.
fn row_icon(cells: &[Cell], verdict: &Verdict) -> Icon {
    let has = |wanted: fn(&Cell) -> bool| cells.iter().any(wanted);
    let own = |cell: &Cell| !matches!(cell.state, State::NotShared | State::Default);
    if has(Cell::needs_attention) || (verdict.differs && !cells.iter().any(own)) {
        Icon::Attention
    } else if has(|cell| state_icon(cell) == Icon::Busy) {
        Icon::Busy
    } else if has(|cell| cell.state == State::Unknown) {
        Icon::Unknown
    } else if has(|cell| matches!(cell.state, State::Shared | State::Exception)) {
        Icon::Ok
    } else if cells.iter().all(|cell| cell.state == State::Default) {
        Icon::Stopped
    } else {
        Icon::Info
    }
}

impl SharedHosts {
    fn any(&self, name: &str) -> Option<&Reading> {
        let hosts = self.hosts().iter();
        hosts
            .filter_map(|host| host.read().or(host.earlier()))
            .find_map(|read| read.any(name))
    }
    /// The hosts of the table: those that follow the shared settings, or perhaps do.
    fn members(&self) -> impl Iterator<Item = &Host> {
        self.hosts().iter().filter(|host| !apart(host))
    }

    pub fn table(&self, filter: Filter) -> Table {
        let members: Vec<_> = self.members().collect();
        let left: Vec<_> = self.hosts().iter().filter(|host| apart(host)).collect();
        let left: Vec<_> = left.iter().map(|host| &*host.name).collect();
        let checks = members.iter().filter(|host| checking(host)).count();
        // One that was interrupted follows the shared settings all the same.
        let broken = |host: &&Host| {
            let link = host.read().map(|read| &read.link);
            matches!(
                link,
                Some(Ok(Link::Broken(Broken::Unreadable | Broken::Unlinked)))
            )
        };
        if members.iter().all(broken) {
            return Table {
                first: Some(self.first(&members)),
                start: !self.candidates().is_empty(),
                ..Table::default()
            };
        }
        let mut counts = [0; 3];
        let mut rows = vec![];
        for name in names(self.hosts()) {
            let cells: Vec<_> = members
                .iter()
                .filter_map(|host| cell(&name, host))
                .collect();
            let verdict = texts::verdict(&name, self.hosts());
            let icon = row_icon(&cells, &verdict);
            let any = self.any(&name);
            let shared = self
                .shared_value(&name)
                .is_some_and(|shared| shared.value.is_some());
            let passes = Filter::EACH.map(|filter| match filter {
                Filter::All => true,
                Filter::Attention => needs_attention(icon),
                Filter::Shared => shared,
            });
            for (count, passes) in counts.iter_mut().zip(passes) {
                *count += usize::from(passes);
            }
            let chosen = Filter::EACH.iter().position(|each| *each == filter);
            if !passes[chosen.unwrap_or_default()] {
                continue;
            }
            rows.push(TableRow {
                title: any.map_or_else(|| name.clone(), |any| any.title.clone()),
                icon,
                text: verdict.text,
                cells: cells.iter().map(|cell| table_cell(cell, any)).collect(),
                name,
            });
        }
        rows.sort_by_cached_key(|row| row.title.to_lowercase());
        let about = match members.len() {
            1 => "What the connected host has for each setting that can be shared.".into(),
            count => format!("What {count} hosts have for each setting that can be shared."),
        };
        Table {
            about: match checks {
                0 => about,
                _ => format!("{about} Checking {}…", plural(checks, "host")),
            },
            first: None,
            start: false,
            hosts: members.iter().map(|host| host.name.clone()).collect(),
            counts,
            empty: rows.is_empty().then(|| match counts[0] {
                0 if checks > 0 => "The hosts are being read.".into(),
                0 => "No host could be read.".into(),
                _ => "No setting is in this filter.".into(),
            }),
            rows,
            apart_text: match left.as_slice() {
                [] | [_] => "Its settings are kept only there.".into(),
                [next, ..] => format!(
                    "The settings of each are kept only there. The next one is {}.",
                    within(next)
                ),
            },
            connect: self.apart().next().map(connect),
            apart: (!left.is_empty()).then(|| match left.as_slice() {
                [one] => format!("{one} is not connected to the shared settings"),
                several => format!(
                    "{} hosts are not connected to the shared settings",
                    several.len()
                ),
            }),
        }
    }

    /// What is left of an earlier attempt, below what the page is for.
    fn first(&self, broken: &[&Host]) -> String {
        let mut lines = vec![FIRST.to_owned()];
        if !broken.is_empty() {
            let each = broken.iter();
            lines.extend(each.map(|host| format!("{}: {}", host.name, texts::standing(host))));
            lines.push(match self.candidates().is_empty() {
                true => "No other host is left that could start the list.".into(),
                false => "Another host can start the list.".into(),
            });
        } else if let Some((key, address)) = self.kept_address() {
            let host = self.hosts().iter().find(|host| host.key == *key);
            lines.extend(host.map(|host| {
                format!(
                    "You entered {address} for {}. Nothing is connected yet.",
                    within(&host.name)
                )
            }));
        }
        lines.join("\n\n")
    }

    /// Some setting is in the filter "Need attention".
    pub fn attention(&self) -> bool {
        names(self.hosts()).iter().any(|name| {
            let cells: Vec<_> = self.members().filter_map(|host| cell(name, host)).collect();
            needs_attention(row_icon(&cells, &texts::verdict(name, self.hosts())))
        })
    }

    /// The shared value as the Git server has it, as far as a host knows: `Some(None)` if there is
    /// none. A host that has something of its own does not tell it. Unknown while the hosts follow
    /// different repositories. Only a fresh answer, or a receive, tells what it is now.
    fn shared_value(&self, name: &str) -> Option<Shared> {
        if !one_repository(self.hosts()) {
            return None;
        }
        let reads = || {
            self.members().filter_map(Host::read).filter(|read| {
                let copy = read.copy();
                copy.is_some_and(|copy| !copy.unsent && copy.stuck.is_none())
            })
        };
        let waiting = reads().find_map(|read| match &read.server {
            Server::Answered(news) if news.behind > 0 && !read.kept => news
                .changes
                .iter()
                .find_map(|change| change.shared.get(name)),
            _ => None,
        });
        if let Some(value) = waiting {
            let value = value.clone();
            return Some(Shared { value, now: true });
        }
        // One that has everything says more than one that cannot tell.
        let of = |now: bool| {
            let tells = |read: &&HostRead| match read.newer(name) {
                Newer::No => now != read.kept,
                Newer::CannotTell => !now,
                Newer::Waits => false,
            };
            let mut reads = reads().filter(tells);
            let value = reads.find_map(|read| Some(read.any(name)?.at(Place::Shared).cloned()))?;
            Some(Shared { value, now })
        };
        of(true).or_else(|| of(false))
    }

    pub fn one(&self, name: &str, now: Moment, clock: Clock) -> One {
        let any = self.any(name);
        let verdict = texts::verdict(name, self.hosts());
        let cells = cells(name, self.hosts());
        let icon = row_icon(&cells, &verdict);
        let shared = self.shared_value(name);
        let suggested = next(name, self.hosts()).map(|cell| cell.host);
        let hosts = cells.iter().map(|cell| {
            let read = self.read(&cell.host);
            let first = suggested.as_ref() == Some(&cell.host);
            host_row(name, cell, any, read, (first, now), clock)
        });
        let hosts = hosts.collect();
        let left = self.hosts().iter().filter(|host| apart(host));
        let left = left.map(|host| {
            let own = host.read().and_then(|read| read.any(name));
            let value = own.map(|own| texts::of(any, own.value.as_ref()));
            let text = format!(
                "{} Keeps its settings on itself.",
                value.map_or(String::new(), |value| format!("{value} ·"))
            );
            Line {
                key: host.key.clone(),
                name: host.name.clone(),
                icon: Icon::Stopped,
                text: text.trim().to_owned(),
                opens: false,
                connect: Some(connect(host)),
            }
        });
        let left = left.collect();
        let effect = any.map(|any| match any.application {
            SettingApplication::NextCommand => "Takes effect with the next action of Subyard.",
            SettingApplication::YardInit | SettingApplication::ConfigApply => {
                "Takes effect when it is applied in each yard."
            }
            SettingApplication::Unknown(_) => "This Veranda does not know when it takes effect.",
        });
        let effect = effect.unwrap_or("No host that was read has this setting.");
        let applies = any.is_some_and(|any| {
            matches!(
                any.application,
                SettingApplication::YardInit | SettingApplication::ConfigApply
            )
        });
        let removal = shared.as_ref().filter(|shared| shared.value.is_some());
        let removal = removal.and_then(|_| self.removal(name, any));
        One {
            title: any.map_or_else(|| crate::wording::named(name), |any| any.title.clone()),
            about: match now.advanced {
                true => format!("{name} · {effect}"),
                false => effect.into(),
            },
            icon,
            shared: match &shared {
                Some(Shared { value: Some(value), now }) => {
                    let when = if *now { "" } else { " as of the last look" };
                    format!("Shared value{when}: {}", texts::of(any, Some(value)))
                }
                Some(Shared { now: true, .. }) => "Not shared: each host uses its own value".into(),
                Some(_) => "Not shared as of the last look: each host uses its own value".into(),
                None => "The shared value is not known".into(),
            },
            verdict: verdict.text,
            remove: removal.as_ref().map(|_| Button {
                label: "Remove the shared value…",
                name: "Remove the shared value…".into(),
                press: Press::Removal,
                suggested: false,
                open: !now.taken,
                reason: None,
            }),
            removal,
            hosts,
            apart: left,
            note: applies.then_some(
                "Coding tool sessions that are already open keep the old value until they are started again.",
            ),
        }
    }

    /// The first host that can remove the shared value now.
    fn removal(&self, name: &str, any: Option<&Reading>) -> Option<Removal> {
        any.filter(|any| any.shareable && any.editable && !any.file)?;
        let able = |read: &HostRead| {
            let copy = read.copy();
            copy.is_some_and(|copy| copy.stuck.is_none() && !copy.unsent)
                && read.any(name).is_some()
                && read.subyard.offers(Function::ReceiveAndSave).is_ok()
        };
        let mut hosts = self.members();
        let host = hosts.find(|host| host.read().is_some_and(able))?;
        let after = self.members().map(|host| {
            let text = match host.read() {
                Some(read) => afterwards(name, any, read),
                None => NOT_READ.into(),
            };
            (host.key.clone(), host.name.clone(), text)
        });
        Some(Removal {
            press: Press::Ask {
                host: host.key.clone(),
                request: save_for_all(name, None),
                take: false,
            },
            text: format!(
                "It is removed through {}. Every other host keeps the value until it receives the shared settings.",
                within(&host.name)
            ),
            after: after.collect(),
        })
    }

    pub fn hosts_page(&self) -> Hosts {
        let rows = self.hosts().iter().map(|host| {
            let read = host.read();
            let copy = read.and_then(HostRead::copy);
            let icon = match (read, copy) {
                (None, _) if checking(host) => Icon::Busy,
                (None, _) => Icon::Offline,
                (Some(_), None) if apart(host) => Icon::Stopped,
                (Some(read), None) if read.link.is_err() => Icon::Unknown,
                (Some(_), None) => Icon::Error,
                (Some(_), Some(copy)) if copy.stuck.is_some() => Icon::Error,
                (Some(_), Some(copy)) if copy.unsent => Icon::Attention,
                (Some(_), Some(copy)) if copy.behind > 0 => Icon::Waiting,
                (Some(read), _)
                    if matches!(read.server, Server::Answered(_) | Server::Received) =>
                {
                    Icon::Ok
                }
                _ => Icon::Unknown,
            };
            Line {
                key: host.key.clone(),
                name: host.name.clone(),
                icon,
                text: texts::standing(host),
                opens: read.is_some() && !apart(host),
                connect: apart(host).then(|| connect(host)),
            }
        });
        let mut addresses: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for host in self.members() {
            if let Some(copy) = host.read().and_then(HostRead::copy) {
                let address = match same_repository(&copy.address, &copy.address) {
                    true => copy.address.clone(),
                    false => "A folder on the host, which Subyard does not show".into(),
                };
                addresses.entry(address).or_default().push(&host.name);
            }
        }
        let mut facts = vec![];
        for (address, hosts) in &addresses {
            facts.push((format!("Repository of {}", list(hosts)), address.clone()));
        }
        if !facts.is_empty() {
            for (label, value) in [
                ("Contains", "settings only, never secrets"),
                ("Is brought up to date", "only when you ask, host by host"),
            ] {
                facts.push((label.into(), value.into()));
            }
        }
        Hosts {
            rows: rows.collect(),
            facts,
        }
    }

    /// Whether the page still offers this, by what is known now. A press can come late.
    pub fn offers(&self, view: &View, now: Moment, press: &Press) -> bool {
        let View::One(name) = view else {
            return !matches!(press, Press::Ask { .. } | Press::Removal);
        };
        let one = self.one(name, now, &|time| time.into());
        let removal = one.removal.as_ref().is_some_and(|it| it.press == *press) && !now.taken;
        let hosts = one.hosts.iter().flat_map(|host| &host.buttons);
        let mut buttons = hosts.chain(&one.remove);
        removal || buttons.any(|button| button.open && button.press == *press)
    }
}

fn connect(host: &Host) -> Button {
    Button {
        label: "Connect…",
        name: format!("Connect {} to the shared settings…", within(&host.name)),
        press: Press::Connect(host.key.clone()),
        suggested: false,
        open: true,
        reason: None,
    }
}
fn table_cell(cell: &Cell, any: Option<&Reading>) -> TableCell {
    TableCell {
        host: cell.name.clone(),
        value: shown(cell, any),
        state: state_text(cell).into(),
        icon: state_icon(cell),
        old: cell.away.is_some(),
    }
}
/// The value of the host; a dash where there is no answer to take it from.
fn shown(cell: &Cell, any: Option<&Reading>) -> String {
    match cell.yards.is_empty() {
        true => "–".into(),
        false => texts::of(any, cell.value.as_ref()),
    }
}

fn host_row(
    name: &str,
    cell: &Cell,
    any: Option<&Reading>,
    read: Option<&HostRead>,
    (first, now): (bool, Moment),
    clock: Clock,
) -> HostRow {
    let mut lines = texts::cell(cell);
    if let Some(line) = read.and_then(|read| arrives(name, any, read, clock)) {
        lines.insert(1.min(lines.len()), line);
    }
    if let Some(Action::Update(needs)) = &cell.action {
        lines.push(needs.clone());
    }
    if now.advanced {
        let why = cell.unread.iter();
        lines.extend(why.map(|(yard, why)| format!("Yard {yard}: {why}")));
    }
    let changes = read.map(|read| read.subyard.offers(Function::Changes).err());
    let reason = changes.flatten().map(|needs| needs.text);
    let button = |label: &'static str, press: Press| {
        let asks = matches!(press, Press::Ask { .. });
        let reason = reason.clone().filter(|_| asks);
        Button {
            label,
            name: format!("{label} ({})", cell.name),
            open: !asks || (!now.taken && reason.is_none()),
            press,
            suggested: false,
            reason,
        }
    };
    let host = &cell.host;
    let ask = |request, take| Press::Ask {
        host: host.clone(),
        request,
        take,
    };
    let mut buttons = vec![];
    if let Some((label, action)) = cell.action.as_ref().and_then(|it| Some((it.label()?, it))) {
        let press = match action {
            Action::TakeShared => Some(ask(take_shared(), true)),
            Action::Send => Some(Press::Repository(host.clone())),
            action => action.request(name).map(|request| ask(request, false)),
        };
        buttons.extend(press.map(|press| button(label, press)));
    }
    if cell.receive {
        let receive = Action::Receive;
        let request = receive.request(name);
        let label = receive.label();
        buttons.extend(
            label
                .zip(request)
                .map(|(label, request)| button(label, ask(request, false))),
        );
    }
    if let Some(button) = buttons.first_mut() {
        button.suggested = first;
    }
    if let Keep::Offered(request) = &cell.keep {
        buttons.push(button(
            "Keep this host’s value…",
            ask(request.clone(), false),
        ));
    }
    let editable = any.is_some_and(|any| any.own) && !cell.yards.is_empty() && cell.away.is_none();
    if editable {
        buttons.push(button(
            "Change on this host…",
            Press::Setting(host.clone(), name.into()),
        ));
    }
    let yards = cell.yards.iter().map(|yard| {
        let top = yard.layers.last().map(|layer| place(layer.place));
        let mut text = format!(
            "{} · {}",
            texts::of(any, yard.value.as_ref()),
            top.unwrap_or("not set anywhere")
        );
        if now.advanced {
            for layer in yard.layers.iter().rev().skip(1) {
                let value = texts::of(any, Some(&layer.value));
                text += &format!("\nHidden: {value} · {}", place(layer.place));
            }
        }
        (yard.yard.clone(), text)
    });
    HostRow {
        key: host.clone(),
        name: cell.name.clone(),
        icon: state_icon(cell),
        state: state_text(cell),
        value: shown(cell, any),
        old: cell.away.is_some(),
        lines,
        buttons,
        yards: yards.collect(),
    }
}
fn place(place: Place) -> &'static str {
    match place {
        Place::Default => "default of Subyard",
        Place::Template => "template of this yard, which comes with Subyard",
        Place::Shared => "shared settings",
        Place::Exception => "exception of this host in the shared settings",
        Place::YardException => "exception of this yard in the shared settings",
        Place::SavedForAll => "saved on this host, above the shared settings",
        Place::SavedForHost => "saved on this host",
        Place::SavedForYard => "saved on this host for this yard",
        Place::Elsewhere => "from a place that this Veranda does not know",
    }
}
/// The newest change of this setting that waits for the host. Who made it is a statement of the
/// change and no proof.
fn arrives(name: &str, any: Option<&Reading>, read: &HostRead, clock: Clock) -> Option<String> {
    let Server::Answered(news) = &read.server else {
        return None;
    };
    let mut changes = news.changes.iter().filter(|_| news.behind > 0);
    let (change, value) = changes.find_map(|change| Some((change, change.shared.get(name)?)))?;
    let host = change.host.as_ref();
    let by = host.map_or(String::new(), |host| format!(", as it says on {host}"));
    let what = match value {
        Some(value) => format!("the shared value became {}", texts::of(any, Some(value))),
        None => "the shared value was removed".into(),
    };
    Some(format!("Waiting: {what} ({}{by}).", clock(&change.time)))
}
const FIRST: &str = "It is kept in a private Git repository of yours. Create an empty one at your Git service; the first host starts the list there, and then the others are connected one by one. A value can then be saved for all of them at once, and this page shows where they differ. Secrets are never in it.";
const NOT_READ: &str = "It is not known what it has now.";
/// The shared value, and whether it is that of now.
struct Shared {
    value: Option<SettingValue>,
    now: bool,
}
/// What a host has without the shared value. A yard that was not read can have any.
fn afterwards(name: &str, any: Option<&Reading>, read: &HostRead) -> String {
    let left = without_shared(name, read);
    let unread = read.yards.iter().filter(|yard| yard.settings.is_err());
    let unread: Vec<_> = unread.map(|yard| yard.name.as_str()).collect();
    if left.is_empty() && !unread.is_empty() {
        return NOT_READ.into();
    }
    if !left.is_empty() && any.is_some_and(|any| any.adds_up) {
        return "It is not known what is left: the values from all places add up.".into();
    }
    let say = |layer: Option<&Layer>| {
        let value = texts::of(any, layer.map(|layer| &layer.value));
        match layer {
            Some(layer) => format!("{value} · {}", place(layer.place)),
            None => value,
        }
    };
    let mut different: Vec<(String, Vec<&str>)> = vec![];
    for (yard, layer) in left {
        let text = say(layer);
        match different.iter_mut().find(|(known, _)| *known == text) {
            Some((_, yards)) => yards.push(yard),
            None => different.push((text, vec![yard])),
        }
    }
    if !unread.is_empty() {
        different.push(("not known".into(), unread));
    }
    match different.as_slice() {
        [] => "This host does not know the setting.".into(),
        [(text, _)] => text.clone(),
        several => {
            let lines = several
                .iter()
                .map(|(text, yards)| format!("{}: {text}", list(yards)));
            lines.collect::<Vec<_>>().join("\n")
        }
    }
}
