use crate::checks::count_problems;
use crate::sections::Section;
use crate::state::{Scope, StateKey};
use crate::worker::Load;
use veranda_lib::connections::{server_label, ConnectionSummary, NavigationSelection};
use veranda_lib::functions::Unavailable;
use veranda_lib::local_fleet::{LocalFleetSnapshot, LocalYard, NativeError, YardKey};
use veranda_lib::readiness::Readiness;

/// Stable owner identity for native session preparation; names are display text.
pub fn session_project(project: &veranda_lib::local_fleet::LocalProject) -> String {
    project.id.clone()
}

/// What happens to the connection of a host now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Reading,
    Reconnecting,
}

pub struct Host {
    pub connection: Option<String>,
    /// Pinned at registration; the local owner reports it with its inventory.
    host_id: Option<String>,
    pub address: Option<String>,
    pub name: Option<String>,
    pub snapshot: Option<LocalFleetSnapshot>,
    pub phase: Phase,
    /// Nothing changed since the inventory that is shown. The window asks for a `Basis` instead.
    pub(crate) fresh: bool,
    /// The session of the last read is open, so a change is heard of. Otherwise the inventory is
    /// only what was seen then.
    pub(crate) session: bool,
    /// The number of inventories that were applied to this host.
    inventory: u64,
    /// The last failure, kept until a read succeeds.
    error: Option<NativeError>,
    /// How often it was opened. An answer from before the last time is older than what is shown.
    visits: u64,
}

/// What an answer stands on: the open object, and the inventory of its host that was shown when it
/// was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Basis {
    generation: u64,
    scope: Scope,
    inventory: u64,
}
impl Basis {
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
}

/// How an answer stands to what is open now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It is about now: it can conclude something, and a change can be made with it.
    Current,
    /// About this object, but something may have changed since.
    Earlier,
    /// About something else.
    Other,
}

/// What the native monitor does with a lost connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Reconnecting,
    Failed(NativeError),
    /// Its session made room for another one. What was read stays, but no change is heard of.
    Dropped,
}

impl Host {
    pub fn label(&self) -> &str {
        match self.address.as_deref() {
            Some(address) => server_label(self.name.as_deref(), address),
            None => crate::wording::names::LOCAL,
        }
    }

    /// For plans and questions: a server with a name is told with its address.
    pub fn named(&self) -> String {
        label_with_address(self.label(), self.address.as_deref())
    }

    /// When it was read, if its state can have changed since without a word.
    pub fn seen(&self) -> Option<&str> {
        let read = self.snapshot.as_ref().filter(|_| !self.session)?;
        Some(&read.observed_at)
    }
    pub fn error(&self) -> Option<&NativeError> {
        self.error.as_ref()
    }
    #[cfg(test)]
    pub(crate) fn set_error(&mut self, error: NativeError) {
        self.error = Some(error);
    }
    /// Set while Veranda does not admit the Subyard of this host: what its page says instead.
    pub fn refused(&self) -> Option<&Unavailable> {
        self.error.as_ref()?.unavailable.as_ref()
    }
    fn yard_named(&self, name: &str) -> Option<&LocalYard> {
        self.snapshot.as_ref()?.owner.yard(name)
    }
    fn yard_keyed(&self, key: &YardKey) -> Option<&LocalYard> {
        let yards = &self.snapshot.as_ref()?.owner.yards;
        yards.iter().find(|yard| yard.key() == *key)
    }
    fn current_yard(&self) -> Option<&LocalYard> {
        self.yard_named(&self.snapshot.as_ref()?.current_yard_name)
    }
}

pub fn label_with_address(label: &str, address: Option<&str>) -> String {
    match address.filter(|address| *address != label) {
        Some(address) => format!("{label} ({address})"),
        None => label.to_owned(),
    }
}

pub struct Model {
    pub hosts: Vec<Host>,
    pub selection: NavigationSelection,
    /// A reply for an older user selection must never replace the workspace.
    pub generation: u64,
    /// The same for what is read of a whole host: another yard of it leaves such a reply valid.
    pub epoch: u64,
    pub initialized: bool,
    /// The name of a yard that was open and is gone. It is said until the user opens something;
    /// meanwhile its host is open, and nothing takes the place of the yard.
    pub gone: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum ReadAction {
    Ignored,
    Applied,
    Retry,
}

impl Model {
    pub fn new(connections: Vec<ConnectionSummary>) -> Self {
        let mut hosts = vec![Host {
            connection: None,
            host_id: None,
            address: None,
            name: None,
            snapshot: None,
            phase: Phase::Reading,
            fresh: false,
            session: false,
            inventory: 0,
            error: None,
            visits: 0,
        }];
        hosts.extend(connections.into_iter().map(|connection| Host {
            connection: Some(connection.id),
            host_id: Some(connection.host_id),
            address: Some(connection.destination),
            name: connection.name,
            snapshot: None,
            phase: Phase::Idle,
            fresh: false,
            session: false,
            inventory: 0,
            error: None,
            visits: 0,
        }));
        Self {
            hosts,
            selection: NavigationSelection::new(None, "Overview"),
            generation: 0,
            epoch: 0,
            initialized: false,
            gone: None,
        }
    }

    pub fn host(&self) -> &Host {
        self.hosts
            .iter()
            .find(|host| host.connection == self.selection.connection_id)
            .unwrap_or(&self.hosts[0])
    }

    /// How the open object is addressed.
    pub fn scope(&self) -> Scope {
        Scope {
            connection: self.selection.connection_id.clone(),
            yard: self.selection.yard_name.clone(),
        }
    }

    fn shown(&self) -> Basis {
        Basis {
            generation: self.generation,
            scope: self.scope(),
            inventory: self.host().inventory,
        }
    }

    /// What a question about the open object stands on now. None until its host was read, and
    /// after something changed there.
    pub fn basis(&self) -> Option<Basis> {
        (self.initialized && self.host().fresh).then(|| self.shown())
    }

    /// The one question about every stored and every arriving answer.
    pub fn standing(&self, basis: &Basis) -> Standing {
        let shown = self.shown();
        if self.basis().as_ref() == Some(basis) {
            Standing::Current
        } else if (basis.generation, &basis.scope) == (shown.generation, &shown.scope) {
            Standing::Earlier
        } else {
            Standing::Other
        }
    }

    pub fn yard(&self) -> Option<&LocalYard> {
        self.host().yard_keyed(&self.selection.yard_key()?)
    }

    /// The current name of a yard, which addresses it in requests.
    pub fn yard_name(&self, connection: &Option<String>, key: &YardKey) -> Option<String> {
        let host = self.hosts.iter().find(|h| h.connection == *connection)?;
        host.yard_keyed(key).map(|yard| yard.name.clone())
    }

    /// Where saved drafts and operation notes of the selection belong. None
    /// until the owner host is known.
    pub fn state_key(&self) -> Option<StateKey> {
        self.state_key_for(
            &self.selection.connection_id,
            self.selection.yard_name.as_deref(),
        )
    }

    /// A yard outside the inventory, such as one being created, has only a name.
    pub fn state_key_for(
        &self,
        connection: &Option<String>,
        yard: Option<&str>,
    ) -> Option<StateKey> {
        let host = self.hosts.iter().find(|h| h.connection == *connection)?;
        Some(StateKey {
            connection: connection.clone(),
            host: host.host_id.clone()?,
            yard: yard.map(|name| {
                host.yard_named(name)
                    .map_or_else(|| YardKey::Name(name.into()), LocalYard::key)
            }),
        })
    }

    /// What is open now, for a reply that is only welcome there.
    pub fn opened(&self) -> crate::operation::Opened {
        (self.generation, self.state_key())
    }

    pub fn knows(&self, connection: &Option<String>) -> bool {
        self.hosts.iter().any(|host| host.connection == *connection)
    }

    /// How the object of this key is addressed now. A yard keeps its ID when it is renamed; a yard
    /// that took over a name is another object.
    pub fn find(&self, key: &StateKey) -> Option<Scope> {
        let yard = match &key.yard {
            None => None,
            Some(YardKey::Name(name)) => Some(name.clone()),
            Some(id) => Some(self.yard_name(&key.connection, id)?),
        };
        let found = self.state_key_for(&key.connection, yard.as_deref());
        (found.as_ref() == Some(key)).then(|| Scope {
            connection: key.connection.clone(),
            yard,
        })
    }

    pub fn yard_of(&self, connection: &Option<String>, name: &str) -> Option<&LocalYard> {
        let host = self.hosts.iter().find(|h| h.connection == *connection)?;
        host.yard_named(name)
    }

    /// The name of a host for the user.
    pub fn label(&self, connection: &Option<String>) -> &str {
        let mut hosts = self.hosts.iter();
        hosts
            .find(|host| host.connection == *connection)
            .map_or("a removed server", Host::label)
    }
    /// The same for plans and questions.
    pub fn named(&self, connection: &Option<String>) -> String {
        let mut hosts = self.hosts.iter();
        hosts
            .find(|host| host.connection == *connection)
            .map_or_else(|| self.label(connection).to_owned(), Host::named)
    }

    /// The host and yard that a saved note is about, by the names that they have now. A yard that
    /// is gone and was known by its ID has none.
    pub fn note_place(&self, key: &StateKey) -> (String, Option<String>) {
        let yard = key.yard.as_ref().map(|yard| match yard {
            YardKey::Name(name) => name.clone(),
            YardKey::Id(_) => self
                .yard_name(&key.connection, yard)
                .unwrap_or_else(|| "that is gone".into()),
        });
        // Notes about several servers stand below each other.
        let mut hosts = self.hosts.iter();
        let host = hosts.find(|host| host.connection == key.connection);
        let host = host.map(|host| self.listed_label(host));
        let host = host.unwrap_or_else(|| self.label(&key.connection).to_owned());
        (host, yard)
    }

    fn select_yard(&mut self, yard: Option<(String, Option<String>)>) {
        (self.selection.yard_name, self.selection.yard_id) = match yard {
            Some((name, id)) => (Some(name), id),
            None => (None, None),
        };
    }

    pub fn update(
        &mut self,
        connection: &Option<String>,
        result: Result<LocalFleetSnapshot, NativeError>,
    ) {
        let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| &host.connection == connection)
        else {
            return;
        };
        host.phase = Phase::Idle;
        host.session = result.is_ok();
        match result {
            Ok(snapshot) => {
                host.host_id = Some(snapshot.owner.id.clone());
                host.snapshot = Some(snapshot);
                host.fresh = true;
                host.inventory += 1;
                host.error = None;
            }
            Err(error) => {
                // Retain the last authoritative view, visibly marked unavailable.
                host.fresh = false;
                host.error = Some(error);
            }
        }
        if self.selection.connection_id == *connection {
            self.normalize();
        }
    }

    pub fn initialize(&mut self, saved: Option<NavigationSelection>) {
        if !self.initialized {
            self.restore(saved);
            self.initialized = true;
        }
    }

    pub fn select_tab(&mut self, tab: String) -> bool {
        if !self.initialized {
            return false;
        }
        self.selection.tab = tab;
        self.normalize();
        true
    }

    /// Preserve inactive inventory as explicitly stale. A failed read remains
    /// visible until a successful native hint or an explicit user read, so an
    /// opening failure's disconnect hints cannot create an immediate retry loop.
    pub fn invalidate(&mut self, connection: &Option<String>, available: bool) -> bool {
        let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| &host.connection == connection)
        else {
            return false;
        };
        host.fresh = false;
        self.initialized
            && self.selection.connection_id == *connection
            && (host.error.is_none() || available)
    }

    /// The problems of a yard one by one, which its numbers in the lists must not contradict.
    pub fn readiness(&mut self, connection: &Option<String>, yard: &str, answer: &Readiness) {
        let mut hosts = self.hosts.iter_mut();
        let host = hosts.find(|host| host.connection == *connection);
        let snapshot = host.and_then(|host| host.snapshot.as_mut());
        let yard = snapshot.and_then(|read| read.owner.yards.iter_mut().find(|y| y.name == yard));
        if let Some(yard) = yard {
            count_problems(yard, answer);
        }
    }

    /// Asks for the hosts that were never read and are not being read, one attempt for each start.
    pub fn load_missing(&mut self) -> Vec<Load> {
        self.load_others(|host| {
            host.phase == Phase::Idle && host.snapshot.is_none() && host.error.is_none()
        })
    }

    /// Asks for these hosts in the background. The open one is read by itself.
    pub fn load_others(&mut self, wanted: impl Fn(&Host) -> bool) -> Vec<Load> {
        let open = self.selection.connection_id.clone();
        let hosts = self.hosts.iter_mut();
        hosts
            .filter(|host| host.connection != open && wanted(host))
            .map(|host| {
                host.phase = Phase::Reading;
                Load {
                    connection: host.connection.clone(),
                    visit: host.visits,
                    open: true,
                }
            })
            .collect()
    }

    /// Nothing is open on the screen any more. The last object stays selected and its host is
    /// still read, but no answer is welcome there until it is opened again.
    pub fn leave(&mut self) {
        self.gone = None;
        self.generation += 1;
    }

    /// Asks again for a host that is not open and where something happened. No connection is
    /// opened for that.
    pub fn load_changed(&self, connection: &Option<String>) -> Option<Load> {
        if !self.initialized || self.selection.connection_id == *connection {
            return None;
        }
        let mut hosts = self.hosts.iter();
        let host = hosts.find(|host| host.connection == *connection)?;
        Some(Load {
            connection: connection.clone(),
            visit: host.visits,
            open: false,
        })
    }

    /// Applies what was read in the background. False if the host is open, was open meanwhile or
    /// is gone: its own read is newer.
    pub fn loaded(
        &mut self,
        load: &Load,
        (session, current): (bool, bool),
        result: Result<LocalFleetSnapshot, NativeError>,
    ) -> bool {
        let open = self.selection.connection_id == load.connection;
        let find = |host: &&mut Host| host.connection == load.connection;
        let answers = |host: &mut Host| {
            let unread = host.snapshot.is_none() && host.error.is_none();
            unread || host.visits == load.visit
        };
        if open || !self.hosts.iter_mut().find(find).is_some_and(answers) {
            return false;
        }
        self.update(&load.connection, result);
        if let Some(host) = self.hosts.iter_mut().find(find) {
            host.session = session;
        }
        if !current {
            self.invalidate(&load.connection, false);
        }
        true
    }

    /// Shows a read of the selected owner that has started.
    pub fn reading(&mut self) {
        let selected = self.selection.connection_id.clone();
        let mut hosts = self.hosts.iter_mut();
        if let Some(host) = hosts.find(|host| host.connection == selected) {
            host.phase = Phase::Reading;
        }
    }

    /// Shows an automatic reconnect. The cause of the last failure stays visible.
    pub fn link(&mut self, connection: &Option<String>, link: Link) {
        let mut hosts = self.hosts.iter_mut();
        let Some(host) = hosts.find(|host| &host.connection == connection) else {
            return;
        };
        if link == Link::Dropped {
            host.session = false;
            if host.phase == Phase::Reconnecting {
                host.phase = Phase::Idle;
            }
            return;
        }
        if host.fresh {
            return;
        }
        host.phase = match link {
            Link::Reconnecting => Phase::Reconnecting,
            Link::Failed(_) | Link::Dropped => Phase::Idle,
        };
        if let Link::Failed(error) = link {
            host.error = Some(error);
        }
    }

    pub fn read_complete(
        &mut self,
        epoch: u64,
        connection: &Option<String>,
        current: bool,
        result: Result<LocalFleetSnapshot, NativeError>,
    ) -> ReadAction {
        if !self.accepts_reply(epoch, connection) {
            return ReadAction::Ignored;
        }
        // Errors are retained instead of endlessly retrying an opening failure
        // whose own transport callback invalidated the read. No callback payload
        // can supersede a successful read; only a subsequent explicit read can.
        if result.is_err() || current {
            self.update(connection, result);
            ReadAction::Applied
        } else {
            ReadAction::Retry
        }
    }

    pub fn restore(&mut self, saved: Option<NavigationSelection>) {
        if let Some(saved) = saved.filter(|saved| {
            self.hosts
                .iter()
                .any(|host| host.connection == saved.connection_id && host.snapshot.is_some())
        }) {
            self.selection = saved;
        } else {
            self.selection.connection_id = None;
            let current = self.hosts[0].current_yard().map(name_and_id);
            self.select_yard(current);
            self.selection.tab = "Overview".into();
        }
        self.normalize();
    }

    /// Forgets a removed connection. If it was selected, the local owner replaces it
    /// and the result says whether that needs a read.
    pub fn removed(&mut self, connection: &str) -> Option<bool> {
        self.hosts
            .retain(|host| host.connection.as_deref() != Some(connection));
        (self.selection.connection_id.as_deref() == Some(connection)).then(|| {
            let yard = self.hosts[0].current_yard().map(|yard| yard.name.clone());
            self.select(None, yard)
        })
    }

    pub fn select(&mut self, connection: Option<String>, yard: Option<String>) -> bool {
        if !self.initialized || !self.hosts.iter().any(|host| host.connection == connection) {
            return false;
        }
        let changed_owner = self.selection.connection_id != connection;
        if changed_owner {
            self.epoch += 1;
            // The reply to its read is not applied any more.
            let left = self.selection.connection_id.clone();
            if let Some(host) = self.hosts.iter_mut().find(|host| host.connection == left) {
                host.phase = Phase::Idle;
            }
        }
        self.gone = None;
        self.selection.connection_id = connection;
        let yard = yard.map(|name| {
            let id = self
                .host()
                .yard_named(&name)
                .and_then(|yard| yard.id.clone());
            (name, id)
        });
        self.select_yard(yard);
        self.selection.tab = "Overview".into();
        self.generation += 1;
        self.normalize();
        if changed_owner {
            let host = self
                .hosts
                .iter_mut()
                .find(|host| host.connection == self.selection.connection_id)
                .unwrap();
            host.fresh = false;
            host.phase = Phase::Reading;
            host.visits += 1;
        }
        changed_owner || !self.host().fresh
    }

    fn normalize(&mut self) {
        if let Some(name) = self.selection.yard_name.clone() {
            let id = self.selection.yard_id.clone();
            let host = self.host();
            let yard = self
                .yard()
                // The owner started or stopped reporting IDs: stay on the yard.
                .or_else(|| {
                    host.yard_named(&name)
                        .filter(|yard| yard.id.is_none() || id.is_none())
                })
                .map(name_and_id);
            if yard.is_none() && host.snapshot.is_some() {
                self.gone = Some(name.clone());
            }
            // The scope alone cannot tell a yard from its namesake, so details
            // and forms of the previous yard are retired by generation.
            if yard
                .as_ref()
                .is_some_and(|(next, next_id)| *next == name && *next_id != id)
            {
                self.generation += 1;
            }
            self.select_yard(yard);
        }
        // Whether there is a network page is known later, and then the saved choice counts.
        let sections = Section::of(self.selection.yard_name.is_some(), true);
        let tab = Section::named(&self.selection.tab, sections);
        if self.selection.tab != tab.title() {
            self.selection.tab = tab.title().into();
        }
    }

    pub fn accepts_reply(&self, epoch: u64, connection: &Option<String>) -> bool {
        self.epoch == epoch && self.selection.connection_id == *connection
    }

    pub fn listed_address<'a>(&self, host: &'a Host) -> Option<&'a str> {
        host.address.as_deref().filter(|address| {
            *address != host.label()
                && self.hosts.iter().any(|other| {
                    other.connection != host.connection && other.label() == host.label()
                })
        })
    }

    /// Lists keep duplicate display names distinct without changing their keys.
    pub fn listed_label(&self, host: &Host) -> String {
        label_with_address(host.label(), self.listed_address(host))
    }

    pub fn renamed(&mut self, connection: ConnectionSummary) {
        if let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| host.connection.as_deref() == Some(&connection.id))
        {
            host.name = connection.name;
        }
    }

    pub fn connected(&mut self, connection: ConnectionSummary) {
        if let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| host.connection.as_deref() == Some(&connection.id))
        {
            host.host_id = Some(connection.host_id);
            host.address = Some(connection.destination);
            host.name = connection.name;
            self.epoch += 1;
            host.snapshot = None;
            host.fresh = false;
            host.error = None;
        } else {
            self.hosts.push(Host {
                connection: Some(connection.id.clone()),
                host_id: Some(connection.host_id),
                address: Some(connection.destination),
                name: connection.name,
                snapshot: None,
                phase: Phase::Reading,
                fresh: false,
                session: false,
                inventory: 0,
                error: None,
                visits: 0,
            });
        }
        self.select(Some(connection.id), None);
    }
}

fn name_and_id(yard: &LocalYard) -> (String, Option<String>) {
    (yard.name.clone(), yard.id.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::status::{host_state, HostState};

    fn state(model: &Model) -> HostState {
        host_state(model.host())
    }
    fn cause(model: &Model) -> String {
        model.host().error().unwrap().summary()
    }
    use veranda_lib::compatibility::{admit, Protocol};
    use veranda_lib::local_fleet::{LocalOwnerHost, LocalProject};
    pub(crate) fn fleet(connection: Option<String>) -> LocalFleetSnapshot {
        LocalFleetSnapshot {
            read: veranda_lib::read_start::ReadStart::before(|| ()).0,
            engine_version: "test".into(),
            observed_at: "now".into(),
            current_yard_name: "default".into(),
            owner: LocalOwnerHost {
                id: "host".into(),
                yards: vec![LocalYard {
                    id: None,
                    name: "default".into(),
                    kind: "local".into(),
                    role: None,
                    state: "RUNNING".into(),
                    start_state: None,
                    waiting_for_addresses: vec![],
                    projects: vec![LocalProject {
                        id: "p".into(),
                        name: "Project α".into(),
                        mode: None,
                    }],
                    readiness: None,
                }],
            },
            connection_id: connection,
            subyard: Default::default(),
            veranda_version: None,
            session_began: None,
        }
    }
    #[test]
    fn server_labels_use_the_address_for_fallback_and_duplicate_names() {
        let first = remote();
        let mut second = first.clone();
        second.id = "second".into();
        second.destination = "other.example".into();
        let mut model = Model::new(vec![first.clone(), second.clone()]);
        assert_eq!(model.hosts[0].label(), "This computer");
        assert_eq!(model.hosts[1].label(), first.destination);
        let mut named = first.clone();
        named.name = Some("Workshop".into());
        model.renamed(named);
        assert_eq!(model.listed_label(&model.hosts[1]), "Workshop");
        second.name = Some("Workshop".into());
        model.renamed(second);
        assert_eq!(model.hosts[1].label(), "Workshop");
        assert_eq!(
            model.listed_label(&model.hosts[1]),
            format!("Workshop ({})", first.destination)
        );
        assert_eq!(
            model.listed_label(&model.hosts[2]),
            "Workshop (other.example)"
        );
        let note = StateKey {
            connection: Some("second".into()),
            host: String::new(),
            yard: None,
        };
        assert_eq!(model.note_place(&note).0, "Workshop (other.example)");
        assert_eq!(
            model.named(&Some("second".into())),
            "Workshop (other.example)"
        );
        // A name can be the address of another server, which has none of its own.
        let mut other = first.clone();
        other.name = Some("other.example".into());
        model.renamed(other);
        model.hosts[2].name = None;
        assert_eq!(
            model.listed_label(&model.hosts[1]),
            format!("other.example ({})", first.destination)
        );
        assert_eq!(model.listed_label(&model.hosts[2]), "other.example");
        assert_eq!(model.named(&Some("second".into())), "other.example");
        assert_eq!(model.named(&None), "This computer");
        model.hosts[2].name = Some("Workshop".into());
        model.renamed(first.clone());
        assert_eq!(model.listed_label(&model.hosts[1]), first.destination);
        assert_eq!(model.listed_label(&model.hosts[2]), "Workshop");
    }

    fn remote() -> ConnectionSummary {
        ConnectionSummary {
            id: "remote".into(),
            host_id: "host".into(),
            destination: "dev@example".into(),
            name: None,
            auth_label: "SSH agent".into(),
        }
    }
    #[test]
    fn a_key_finds_its_yard_under_another_name_and_never_its_namesake() {
        let read = |yards: &[(&str, Option<&str>)]| {
            let mut read = fleet(None);
            let first = read.owner.yards.remove(0);
            read.owner.yards = yards
                .iter()
                .map(|(name, id)| LocalYard {
                    name: (*name).into(),
                    id: id.map(Into::into),
                    ..first.clone()
                })
                .collect();
            read
        };
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(read(&[("web", Some("a"))])));
        model.initialize(None);
        let key = model.state_key_for(&None, Some("web")).unwrap();
        let new = model.state_key_for(&None, Some("new")).unwrap();
        let host = model.state_key_for(&None, None).unwrap();
        let name = |model: &Model, key| model.find(key).map(|scope| scope.yard);
        assert_eq!(name(&model, &key), Some(Some("web".into())));
        assert_eq!(name(&model, &new), Some(Some("new".into())));
        assert_eq!(name(&model, &host), Some(None));
        model.update(&None, Ok(read(&[("lab", Some("a")), ("web", Some("b"))])));
        assert_eq!(name(&model, &key), Some(Some("lab".into())));
        model.update(&None, Ok(read(&[("web", Some("b")), ("new", Some("c"))])));
        assert_eq!(name(&model, &key), None, "another yard has the name");
        assert_eq!(name(&model, &new), None, "somebody created it meanwhile");
        let elsewhere = StateKey {
            connection: Some("removed".into()),
            ..host
        };
        assert!(!model.knows(&elsewhere.connection) && model.find(&elsewhere).is_none());
    }
    #[test]
    fn an_answer_counts_only_for_the_object_and_the_inventory_it_was_asked_with() {
        use Standing::{Current, Earlier, Other};
        let yards = |work: &str| {
            let mut read = fleet_with(&[("work", Some(work)), ("lab", Some("c"))]);
            read.owner.yards[0].id = Some("d".into());
            read
        };
        let far = Some("remote".to_owned());
        type Change = fn(&mut Model, &dyn Fn(&str) -> LocalFleetSnapshot, &Option<String>);
        let table: [(&str, Standing, Change); 12] = [
            ("nothing", Current, |_, _, _| {}),
            ("an inventory without a hint", Earlier, |model, read, _| {
                model.update(&None, Ok(read("a")));
            }),
            ("a hint", Earlier, |model, _, _| {
                model.invalidate(&None, true);
            }),
            ("a hint and its read", Earlier, |model, read, _| {
                model.invalidate(&None, true);
                model.update(&None, Ok(read("a")));
            }),
            ("a failed read", Earlier, |model, _, _| {
                let error = NativeError::new("disconnected", "Lost.");
                model.update(&None, Err(error));
            }),
            ("another yard", Other, |model, _, _| {
                model.select(None, Some("lab".into()));
            }),
            ("another yard and back", Other, |model, _, _| {
                model.select(None, Some("lab".into()));
                model.select(None, Some("work".into()));
            }),
            ("another host", Other, |model, _, far| {
                model.select(far.clone(), None);
            }),
            ("a namesake", Other, |model, read, _| {
                model.update(&None, Ok(read("b")));
            }),
            ("an inventory of another host", Current, |model, _, far| {
                model.update(far, Ok(fleet(far.clone())));
            }),
            ("a hint of another host", Current, |model, _, far| {
                model.invalidate(far, true);
            }),
            ("the problems of the yard", Current, |model, _, _| {
                let answer = serde_json::from_value(serde_json::json!({
                    "schemaVersion": 1, "running": true, "freshness": "current", "records": []
                }));
                model.readiness(&None, "work", &answer.unwrap());
            }),
        ];
        for (what, standing, change) in table {
            let mut model = Model::new(vec![remote()]);
            model.update(&None, Ok(yards("a")));
            assert_eq!(model.basis(), None, "nothing is open yet");
            model.initialize(None);
            model.select(None, Some("work".into()));
            let basis = model.basis().unwrap();
            change(&mut model, &yards, &far);
            assert_eq!(model.standing(&basis), standing, "{what}");
            // Only a host that was read, and did not change since, can be asked.
            assert_eq!(model.basis().is_some(), model.host().fresh, "{what}");
        }
    }
    #[test]
    fn a_refused_subyard_answers_for_the_whole_host_until_a_read_succeeds() {
        let refusal = |revision| {
            let protocol = Protocol {
                version: 1,
                min: 1,
                max: 1,
            };
            admit("test", "0.42.1", protocol, &[], Some(revision)).unwrap_err()
        };
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        let connection = Some("remote".to_owned());
        model.update(&connection, Ok(fleet(connection.clone())));
        model.select(connection.clone(), Some("default".into()));
        model.update(&connection, Err(refusal(6)));
        // The host and its last known yards stay in the navigator, and so does the selection.
        assert_eq!(model.host().connection, connection);
        assert!(model.yard().is_some());
        let text = |model: &Model| model.host().refused().map(|answer| answer.text.clone());
        let old = "Needs Subyard 0.46.0 or newer. This server has 0.42.1.";
        assert_eq!(text(&model).as_deref(), Some(old));
        assert_eq!(state(&model), HostState::Incompatible);
        model.link(&connection, Link::Reconnecting);
        assert_eq!(state(&model), HostState::Reconnecting);
        model.link(&connection, Link::Failed(refusal(8)));
        assert!(text(&model).unwrap().ends_with("Update Veranda."));
        // Any other failure is a connection error.
        let lost = NativeError::new("disconnected", "Lost.");
        model.link(&connection, Link::Failed(lost));
        assert_eq!(text(&model), None);
        assert_eq!(state(&model), HostState::Unreachable);
        assert_eq!(cause(&model), "disconnected: Lost.");
        model.update(&connection, Err(refusal(6)));
        model.update(&connection, Ok(fleet(connection.clone())));
        assert_eq!(text(&model), None);
        assert_eq!(state(&model), HostState::Connected);
    }
    #[test]
    fn project_sessions_use_ids_even_when_labels_are_other_ids_or_unicode() {
        let projects = [
            LocalProject {
                id: "project-a".into(),
                name: "project-b".into(),
                mode: None,
            },
            LocalProject {
                id: "project-b".into(),
                name: "庭院 Project α with spaces".into(),
                mode: None,
            },
        ];
        assert_eq!(super::session_project(&projects[0]), "project-a");
        assert_eq!(super::session_project(&projects[1]), "project-b");
        assert_eq!(projects[1].name, "庭院 Project α with spaces");
    }
    /// The current yard "default" without an ID, and the given named yards.
    fn fleet_with(yards: &[(&str, Option<&str>)]) -> LocalFleetSnapshot {
        let mut fleet = fleet(None);
        for (name, id) in yards {
            let mut yard = fleet.owner.yards[0].clone();
            yard.name = (*name).into();
            yard.id = id.map(str::to_owned);
            fleet.owner.yards.push(yard);
        }
        fleet
    }
    fn on_work(id: Option<&str>) -> Model {
        let mut model = Model::new(vec![]);
        model.update(&None, Ok(fleet_with(&[("work", id)])));
        model.initialize(None);
        model.select(None, Some("work".into()));
        model
            .hosts
            .iter()
            .for_each(|host| assert!(host.host_id.is_some()));
        model
    }
    #[test]
    fn a_renamed_yard_keeps_its_selection_and_saved_state() {
        let mut model = on_work(Some("id-a"));
        let key = model.state_key();
        let saved = model.selection.clone();
        let renamed = fleet_with(&[("other", Some("id-b")), ("lab", Some("id-a"))]);
        model.update(&None, Ok(renamed.clone()));
        assert_eq!(model.selection.yard_name.as_deref(), Some("lab"));
        assert_eq!(model.yard().unwrap().name, "lab");
        assert_eq!(model.state_key(), key);

        let mut restarted = Model::new(vec![]);
        restarted.update(&None, Ok(renamed));
        restarted.initialize(Some(saved));
        assert_eq!(restarted.selection, model.selection);
        assert_eq!(restarted.state_key(), key);
    }
    #[test]
    fn a_yard_that_reuses_a_name_inherits_neither_selection_nor_saved_state() {
        let mut model = on_work(Some("id-a"));
        let key = model.state_key();
        let saved = model.selection.clone();
        let reused = fleet_with(&[("work", Some("id-b"))]);
        model.update(&None, Ok(reused.clone()));
        let gone = |model: &Model| {
            assert_eq!(model.selection.yard_name, None);
            assert_eq!(model.gone.as_deref(), Some("work"));
        };
        gone(&model);
        assert_ne!(model.state_key_for(&None, Some("work")), key);
        // It is said until the user opens something, and reading again changes nothing.
        model.update(&None, Ok(reused.clone()));
        gone(&model);
        model.select(None, Some("work".into()));
        assert_eq!(model.gone, None);
        let mut restarted = Model::new(vec![]);
        restarted.update(&None, Ok(reused));
        restarted.initialize(Some(saved));
        gone(&restarted);

        // The selected current yard is replaced under its own name.
        let current = |id: &str| {
            let mut fleet = fleet(None);
            fleet.owner.yards[0].id = Some(id.into());
            fleet
        };
        let mut model = Model::new(vec![]);
        model.update(&None, Ok(current("id-a")));
        model.initialize(None);
        let generation = model.generation;
        model.update(&None, Ok(current("id-a")));
        assert_eq!((model.generation, &model.gone), (generation, &None));
        model.update(&None, Ok(current("id-b")));
        assert_eq!(model.selection.yard_name, None);
        assert_eq!(model.gone.as_deref(), Some("default"));
    }
    #[test]
    fn a_yard_without_an_id_is_keyed_by_a_name_that_no_id_matches() {
        let mut model = on_work(None);
        let key = model.state_key().unwrap();
        assert_eq!(key.yard, Some(YardKey::Name("work".into())));
        let (saved, generation) = (model.selection.clone(), model.generation);
        assert_eq!(saved.yard_id, None);

        // The open yard stays selected when its ID appears; its key changes.
        let identified = fleet_with(&[("work", Some("work"))]);
        model.update(&None, Ok(identified.clone()));
        assert_eq!(model.selection.yard_name.as_deref(), Some("work"));
        assert_eq!(
            model.state_key().unwrap().yard,
            Some(YardKey::Id("work".into()))
        );
        assert!(model.generation > generation);

        let mut restarted = Model::new(vec![]);
        restarted.update(&None, Ok(identified));
        restarted.initialize(Some(saved));
        assert_eq!(restarted.selection.yard_name.as_deref(), Some("work"));
    }
    #[test]
    fn owners_that_report_the_same_host_id_keep_separate_saved_state() {
        let mut model = Model::new(vec![remote()]);
        let remote = Some("remote".to_owned());
        assert_eq!(model.state_key(), None);
        assert!(model.state_key_for(&remote, None).is_some());
        model.update(&None, Ok(fleet(None)));
        model.update(&remote, Ok(fleet(remote.clone())));
        assert_eq!(model.hosts[0].host_id, model.hosts[1].host_id);
        let mut state = crate::state::AppState::default();
        for yard in [None, Some("default"), Some("new")] {
            let local = model.state_key_for(&None, yard).unwrap();
            let other = model.state_key_for(&remote, yard).unwrap();
            state
                .remember(local, "setting:LABEL".into(), "local".into())
                .unwrap();
            assert_eq!(state.value(&other, "setting:LABEL"), None);
        }
        for (connection, label) in [(None, "This computer"), (remote, "dev@example")] {
            let key = model.state_key_for(&connection, None).unwrap();
            assert_eq!(model.note_place(&key), (label.into(), None));
        }
    }
    #[test]
    fn restores_an_available_remote_and_its_section() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.update(&Some("remote".into()), Ok(fleet(Some("remote".into()))));
        let saved = NavigationSelection {
            yard_name: Some("default".into()),
            ..NavigationSelection::new(Some("remote".into()), "Environments")
        };
        model.restore(Some(saved.clone()));
        assert_eq!(model.selection, saved);
        assert_eq!(model.yard().unwrap().projects[0].name, "Project α");
    }
    #[test]
    fn page_restoration_remains_scoped_to_host_or_yard() {
        for (yard, tabs) in [
            (
                Some("default"),
                vec!["Overview", "Apps", "Settings", "Environments"],
            ),
            (None, vec!["Overview", "Settings", "Repository"]),
        ] {
            for tab in tabs {
                let mut model = Model::new(vec![]);
                model.update(&None, Ok(fleet(None)));
                model.initialize(Some(NavigationSelection {
                    yard_name: yard.map(str::to_owned),
                    ..NavigationSelection::new(None, tab)
                }));
                assert_eq!(model.selection.tab, tab);
                model.select_tab(
                    if yard.is_some() {
                        "Repository"
                    } else {
                        "Environments"
                    }
                    .into(),
                );
                assert_eq!(model.selection.tab, "Overview");
            }
        }
    }
    #[test]
    fn a_saved_choice_that_is_gone_opens_nothing_else_in_its_place() {
        for (connection, name) in [("missing", None), ("remote", Some("missing".to_owned()))] {
            let mut model = Model::new(vec![remote()]);
            model.update(&None, Ok(fleet(None)));
            model.update(&Some("remote".into()), Ok(fleet(Some("remote".into()))));
            let saved = NavigationSelection {
                yard_name: name.clone(),
                ..NavigationSelection::new(Some(connection.into()), "Environments")
            };
            model.restore(Some(saved));
            // A server that was removed is not missed: the local host opens as on the first start.
            let removed = name.is_none();
            let opened = &model.selection;
            assert_eq!(opened.connection_id.is_none(), removed);
            assert_eq!(opened.yard_name.as_deref(), removed.then_some("default"));
            assert_eq!(model.gone, name);
        }
    }
    #[test]
    fn unavailable_saved_remote_falls_back_without_removing_the_saved_owner() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.update(
            &Some("remote".into()),
            Err(NativeError::new("disconnected", "Connection lost.")),
        );
        model.initialize(Some(NavigationSelection {
            yard_name: Some("default".into()),
            ..NavigationSelection::new(Some("remote".into()), "Environments")
        }));
        assert_eq!(model.selection.connection_id, None);
        assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
        assert_eq!(model.hosts.len(), 2);
        assert!(model.select(Some("remote".into()), None));
        assert_eq!(state(&model), HostState::Connecting);
    }

    #[test]
    fn reconnecting_is_distinct_and_keeps_the_cause_until_a_read_succeeds() {
        let mut model = Model::new(vec![remote()]);
        let connection = Some("remote".to_string());
        model.initialize(None);
        assert!(model.select(connection.clone(), None));
        model.reading();
        assert_eq!(state(&model), HostState::Connecting);
        model.update(&connection, Ok(fleet(connection.clone())));
        model.reading();
        assert_eq!(state(&model), HostState::Refreshing);
        // A late monitor event cannot replace the state of a live connection.
        model.link(&connection, Link::Reconnecting);
        assert_eq!(state(&model), HostState::Refreshing);
        model.invalidate(&connection, false);
        model.link(&connection, Link::Reconnecting);
        assert_eq!(state(&model), HostState::Reconnecting);
        let failure = NativeError::new("ssh_host_key_changed", "Repair the key.");
        model.link(&connection, Link::Failed(failure));
        assert_eq!(state(&model), HostState::KeyChanged);
        model.link(&connection, Link::Reconnecting);
        assert_eq!(state(&model), HostState::Reconnecting);
        assert_eq!(cause(&model), "ssh_host_key_changed: Repair the key.");
        model.update(&connection, Ok(fleet(connection.clone())));
        assert_eq!(state(&model), HostState::Connected);
    }

    #[test]
    fn removing_the_selected_connection_returns_to_the_local_yard() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        assert_eq!(model.removed("absent"), None);
        model.select(Some("remote".into()), None);
        let generation = model.generation;
        assert_eq!(model.removed("remote"), Some(true));
        assert_eq!(model.hosts.len(), 1);
        assert_eq!(model.selection.connection_id, None);
        assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
        assert!(model.generation > generation);
    }

    #[test]
    fn owner_refusals_reach_the_host_status_without_a_command() {
        let mut model = Model::new(vec![remote()]);
        let mut error = NativeError::new("owner_repair_required", "Repair the host.");
        error.refusals = Some(Box::new(veranda_lib::refusals::Refusals {
            items: vec![veranda_lib::refusals::Refusal {
                source: "release-gate".into(),
                code: "precondition-blocked".into(),
                resource: None,
                text: "yard default has a pending configuration change".into(),
                next: None,
                command: Some("yard migrate".into()),
                names: vec![],
                repair: None,
            }],
            omitted: 0,
            incomplete: false,
        }));
        model.update(&Some("remote".into()), Err(error));
        let status = model.hosts[1].error().unwrap().plain();
        assert_eq!(
            status,
            "Repair the host.\nSomething on this host must be done before Subyard accepts changes."
        );
    }

    #[test]
    fn registration_and_repair_replace_cache_and_select_only_the_native_id() {
        let mut model = Model::new(vec![]);
        model.initialize(None);
        model.connected(remote());
        assert_eq!(model.hosts.len(), 2);
        assert_eq!(model.selection.connection_id.as_deref(), Some("remote"));
        let old = model.epoch;
        model.update(&Some("remote".into()), Ok(fleet(Some("remote".into()))));
        model.connected(remote());
        assert_eq!(model.hosts.len(), 2);
        assert!(model.host().snapshot.is_none());
        assert!(!model.host().fresh);
        assert!(!model.accepts_reply(old, &Some("remote".into())));
    }

    #[test]
    fn stale_scope_reply_cannot_replace_new_selection() {
        let mut model = Model::new(vec![remote()]);
        model.initialize(None);
        model.select(None, None);
        let old = model.epoch;
        model.select(Some("remote".into()), None);
        assert!(!model.accepts_reply(old, &None));
        assert!(model.accepts_reply(model.epoch, &Some("remote".into())));
    }
    #[test]
    fn another_yard_during_a_read_of_its_host_leaves_the_reply_valid() {
        let mut model = on_work(Some("id-a"));
        model.reading();
        let asked = model.epoch;
        let generation = model.generation;
        assert!(
            !model.select(None, Some("default".into())),
            "no second read"
        );
        assert!(model.generation > generation, "the page is another one");
        assert_eq!(model.host().phase, Phase::Reading);
        let reply = fleet_with(&[("work", Some("id-a"))]);
        let action = model.read_complete(asked, &None, true, Ok(reply));
        assert_eq!(action, ReadAction::Applied);
        assert_eq!(model.host().phase, Phase::Idle);
        assert_eq!(state(&model), HostState::Connected);
        assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
    }
    #[test]
    fn failure_keeps_names_and_explicit_error() {
        let mut model = Model::new(vec![]);
        model.update(&None, Ok(fleet(None)));
        model.update(
            &None,
            Err(NativeError::new(
                "incompatible_engine",
                "Install matching releases.",
            )),
        );
        assert_eq!(model.host().snapshot.as_ref().unwrap().owner.yards.len(), 1);
        assert_eq!(state(&model), HostState::Incompatible);
    }

    #[test]
    fn review_regression_hint_before_queued_read_cannot_restore_old_inventory() {
        let mut model = Model::new(vec![]);
        model.initialize(None);
        let mut hints = crate::worker::Invalidations::default();
        let started = hints.version(&None);
        // A newer native state or disconnect invalidates the in-flight read.
        hints.hint(None, false);
        assert!(model.invalidate(&None, false));
        let action =
            model.read_complete(0, &None, started == hints.version(&None), Ok(fleet(None)));
        assert_eq!(action, ReadAction::Retry);
        assert!(model.host().snapshot.is_none());
        let mut newer = fleet(None);
        newer.owner.yards[0].projects[0].name = "newer".into();
        let quiet = hints.version(&None);
        assert_eq!(
            model.read_complete(0, &None, quiet == hints.version(&None), Ok(newer)),
            ReadAction::Applied
        );
        assert_eq!(
            model.host().snapshot.as_ref().unwrap().owner.yards[0].projects[0].name,
            "newer"
        );
        assert!(model.host().fresh);
    }

    #[test]
    fn review_regression_delayed_hint_cannot_replace_newer_read() {
        let mut model = Model::new(vec![]);
        model.initialize(None);
        let mut hints = crate::worker::Invalidations::default();
        let mut newer = fleet(None);
        newer.owner.yards[0].projects[0].name = "newer".into();
        assert_eq!(
            model.read_complete(0, &None, true, Ok(newer.clone())),
            ReadAction::Applied
        );
        // An older callback payload arriving after the read is only a hint.
        // The UI never consumes the callback's snapshot or observed_at.
        hints.hint(None, true);
        assert!(model.invalidate(&None, true));
        assert_eq!(
            model.host().snapshot.as_ref().unwrap().owner.yards[0].projects[0].name,
            "newer"
        );
        assert!(!model.host().fresh);
        let quiet = hints.version(&None);
        assert_eq!(
            model.read_complete(0, &None, quiet == hints.version(&None), Ok(newer)),
            ReadAction::Applied
        );
        assert!(model.host().fresh);
    }

    #[test]
    fn review_regression_owner_reselection_must_not_reuse_unvalidated_cache() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.update(&Some("remote".into()), Ok(fleet(Some("remote".into()))));
        model.initialize(None);
        assert!(model.select(Some("remote".into()), None));
        assert!(!model.invalidate(&None, true)); // Inactive owner retained stale.
        assert!(!model.hosts[0].fresh);
        assert!(
            model.select(None, None),
            "returning owner needs authoritative read"
        );
        assert!(!model.host().fresh);
        let mut newer = fleet(None);
        newer.owner.yards[0].projects[0].name = "newer".into();
        assert_eq!(
            model.read_complete(model.epoch, &None, true, Ok(newer)),
            ReadAction::Applied
        );
        assert_eq!(
            model.host().snapshot.as_ref().unwrap().owner.yards[0].projects[0].name,
            "newer"
        );
    }

    #[test]
    fn review_regression_late_startup_cannot_replace_user_selection() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None))); // Local finishes before slow remote.
        assert!(!model.select(None, Some("default".into())));
        assert!(model.selection.yard_name.is_none()); // Navigation is gated.
        model.initialize(None);
        model.select(None, Some("default".into()));
        model.selection.tab = "Environments".into();
        let user = model.selection.clone();
        let generation = model.generation;
        model.initialize(None); // Even a duplicate initialization is harmless.
        assert_eq!(model.selection, user);
        assert_eq!(model.generation, generation);
    }

    #[test]
    fn startup_tab_choice_cannot_save_before_selection_restoration() {
        let mut model = Model::new(vec![]);
        let initial = model.selection.clone();
        assert!(!model.select_tab("Repository".into()));
        assert_eq!(model.selection, initial);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        assert!(model.select_tab("Environments".into()));
        assert_eq!(model.selection.tab, "Environments");
    }

    #[test]
    fn failed_opening_with_hints_stops_until_recovery_or_explicit_refresh() {
        let mut model = Model::new(vec![]);
        model.initialize(None);
        let mut hints = crate::worker::Invalidations::default();
        let started = hints.version(&None);
        hints.hint(None, false); // Transport error from the opening read.
        assert_eq!(
            model.read_complete(
                0,
                &None,
                started == hints.version(&None),
                Err(NativeError::new("disconnected", "Unavailable"))
            ),
            ReadAction::Applied
        );
        assert_eq!(state(&model), HostState::Unreachable);
        for _ in 0..3 {
            hints.hint(None, false);
            assert!(!model.invalidate(&None, false));
        }
        assert!(model.invalidate(&None, true)); // Native monitor recovered.
        let quiet = hints.version(&None);
        assert_eq!(
            model.read_complete(0, &None, quiet == hints.version(&None), Ok(fleet(None))),
            ReadAction::Applied
        );
        assert!(model.host().fresh);
    }

    #[test]
    fn hosts_are_loaded_once_in_the_background_and_never_over_a_newer_read() {
        let server = |id: &str| ConnectionSummary {
            id: id.into(),
            host_id: "host".into(),
            destination: id.into(),
            name: None,
            auth_label: String::new(),
        };
        let mut model = Model::new(vec![server("a"), server("b")]);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        let (a, b) = (Some("a".to_owned()), Some("b".to_owned()));
        let loads = model.load_missing();
        assert_eq!(loads.len(), 2, "the open host is read by itself");
        assert_eq!(host_state(&model.hosts[1]), HostState::Connecting);

        let read = || Ok(fleet(Some("a".into())));
        assert!(model.loaded(&loads[0], (false, true), read()));
        assert_eq!(host_state(&model.hosts[1]), HostState::Seen);
        let said =
            |model: &Model| crate::status::said(&model.hosts[1], &|time| format!("at {time}"));
        assert_eq!(said(&model), "Seen at now");
        assert!(model.scope().connection.is_none(), "nothing was opened");
        let failure = || Err(NativeError::new("ssh_timeout", ""));
        assert!(model.loaded(&loads[1], (false, true), failure()));
        assert_eq!(host_state(&model.hosts[2]), HostState::Unreachable);
        assert!(
            model.load_missing().is_empty(),
            "one attempt for each start"
        );

        // Something happens there: it is read again, and once more if that repeats meanwhile.
        model.invalidate(&a, true);
        let load = model.load_changed(&a).unwrap();
        assert!(!load.open, "an event opens no connection");
        assert!(model.loaded(&load, (true, true), read()));
        assert_eq!(said(&model), "Connected");
        assert!(model.loaded(&load, (true, false), read()));
        assert_eq!(host_state(&model.hosts[1]), HostState::Changed);

        // The user opens it, and its own read is newer than the one on its way.
        let load = model.load_changed(&a).unwrap();
        model.select(a.clone(), None);
        assert!(model.load_changed(&a).is_none());
        assert!(!model.loaded(&load, (true, true), failure()));
        model.update(&a, read());
        model.select(b, None);
        assert_eq!(said(&model), "Connected", "its session stays open");
        assert!(!model.loaded(&load, (true, true), failure()));
        assert!(model.hosts[1].error().is_none());
        model.removed("a");
        assert!(!model.loaded(&load, (true, true), read()));
    }

    #[test]
    fn a_host_that_was_left_before_its_first_answer_is_read_in_the_background() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        let far = Some("remote".to_owned());
        let start = model.load_missing();
        assert!(model.load_missing().is_empty(), "it is being read");
        model.select(far.clone(), None);
        let epoch = model.epoch;
        let read = || Ok(fleet(Some("remote".into())));
        assert!(!model.loaded(&start[0], (true, true), read()), "it is open");
        assert!(model.load_missing().is_empty(), "the open host");
        model.select(None, None);
        assert_eq!(
            model.read_complete(epoch, &far, true, read()),
            ReadAction::Ignored
        );
        let loads = model.load_missing();
        assert_eq!(loads.len(), 1);
        assert_eq!(host_state(&model.hosts[1]), HostState::Connecting);
        assert!(model.loaded(&loads[0], (true, true), read()));
        assert!(model.load_missing().is_empty());
    }
}
