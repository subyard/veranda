use crate::state::StateKey;
use veranda_lib::connections::{ConnectionSummary, NavigationSelection};
use veranda_lib::functions::Unavailable;
use veranda_lib::local_fleet::{LocalFleetSnapshot, LocalYard, NativeError, YardKey};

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
    pub label: String,
    pub snapshot: Option<LocalFleetSnapshot>,
    pub status: String,
    pub phase: Phase,
    pub fresh: bool,
    /// The last failure, kept until a read succeeds.
    error: Option<NativeError>,
}

/// What the native monitor does with a lost connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Reconnecting,
    Failed(NativeError),
}

impl Host {
    pub fn host_key_changed(&self) -> bool {
        self.error
            .as_ref()
            .is_some_and(|error| error.code == "ssh_host_key_changed")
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
    fn failure(error: &NativeError) -> String {
        if error.unavailable.is_some() {
            // The page of the host says it.
            String::new()
        } else {
            error.summary()
        }
    }
    fn reading(&self) -> &'static str {
        if self.error.is_none() && self.snapshot.is_some() {
            "Refreshing…"
        } else {
            "Connecting…"
        }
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

pub struct Model {
    pub hosts: Vec<Host>,
    pub selection: NavigationSelection,
    /// A reply for an older user selection must never replace the workspace.
    pub generation: u64,
    pub initialized: bool,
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
            label: crate::wording::names::LOCAL.into(),
            snapshot: None,
            status: "Connecting…".into(),
            phase: Phase::Reading,
            fresh: false,
            error: None,
        }];
        hosts.extend(connections.into_iter().map(|connection| Host {
            connection: Some(connection.id),
            host_id: Some(connection.host_id),
            label: connection.destination,
            snapshot: None,
            status: "Not connected".into(),
            phase: Phase::Idle,
            fresh: false,
            error: None,
        }));
        Self {
            hosts,
            selection: NavigationSelection::new(None, "Overview"),
            generation: 0,
            initialized: false,
        }
    }

    pub fn host(&self) -> &Host {
        self.hosts
            .iter()
            .find(|host| host.connection == self.selection.connection_id)
            .unwrap_or(&self.hosts[0])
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

    /// The host ID alone may be shared by two owners.
    pub fn owner_name(&self, key: &StateKey) -> String {
        let label = self
            .hosts
            .iter()
            .find(|host| host.connection == key.connection)
            .map_or("connection removed", |host| &host.label);
        format!("{} ({label})", key.host)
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
        match result {
            Ok(snapshot) => {
                host.status = "Connected".into();
                host.host_id = Some(snapshot.owner.id.clone());
                host.snapshot = Some(snapshot);
                host.fresh = true;
                host.error = None;
            }
            Err(error) => {
                // Retain the last authoritative view, visibly marked unavailable.
                host.status = Host::failure(&error);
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
        if host.error.is_none() {
            host.status = "Inventory changed; refreshing…".into();
        }
        self.initialized
            && self.selection.connection_id == *connection
            && (host.error.is_none() || available)
    }

    /// Shows a read of the selected owner that has started.
    pub fn reading(&mut self) -> &'static str {
        let selected = self.selection.connection_id.clone();
        let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| host.connection == selected)
        else {
            return "Connecting…";
        };
        let status = host.reading();
        host.phase = Phase::Reading;
        host.status = status.into();
        status
    }

    /// Shows an automatic reconnect. The cause of the last failure stays visible.
    pub fn link(&mut self, connection: &Option<String>, link: Link) {
        let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| &host.connection == connection && !host.fresh)
        else {
            return;
        };
        host.phase = match link {
            Link::Reconnecting => Phase::Reconnecting,
            Link::Failed(_) => Phase::Idle,
        };
        host.status = match link {
            Link::Reconnecting => host.error.as_ref().map_or_else(
                || "Reconnecting…".into(),
                |error| {
                    let text = format!("Reconnecting…\n{}", Host::failure(error));
                    text.trim_end().into()
                },
            ),
            Link::Failed(error) => Host::failure(host.error.insert(error)),
        };
    }

    pub fn read_complete(
        &mut self,
        generation: u64,
        connection: &Option<String>,
        current: bool,
        result: Result<LocalFleetSnapshot, NativeError>,
    ) -> ReadAction {
        if !self.accepts_reply(generation, connection) {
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
            self.hosts.iter().any(|host| {
                host.connection == saved.connection_id
                    && host.snapshot.is_some()
                    && saved
                        .yard_key()
                        .is_none_or(|key| host.yard_keyed(&key).is_some())
            })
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
            // The reply to its read is not applied any more.
            let left = self.selection.connection_id.clone();
            if let Some(host) = self.hosts.iter_mut().find(|host| host.connection == left) {
                host.phase = Phase::Idle;
            }
        }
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
            host.status = host.reading().into();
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
                .or_else(|| host.current_yard())
                .map(name_and_id);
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
        let list_tab = if self.selection.yard_name.is_some() {
            "Projects"
        } else {
            "Yards"
        };
        if self.selection.tab != "Overview"
            && self.selection.tab != list_tab
            && self.selection.tab != "Settings"
            && self.selection.tab != "Diagnostics"
            && self.selection.tab
                != if self.selection.yard_name.is_some() {
                    "Profiles"
                } else {
                    "Sync"
                }
        {
            self.selection.tab = "Overview".into();
        }
    }

    pub fn accepts_reply(&self, generation: u64, connection: &Option<String>) -> bool {
        self.generation == generation && self.selection.connection_id == *connection
    }

    pub fn connected(&mut self, connection: ConnectionSummary) {
        if let Some(host) = self
            .hosts
            .iter_mut()
            .find(|host| host.connection.as_deref() == Some(&connection.id))
        {
            host.host_id = Some(connection.host_id);
            host.label = connection.destination;
            host.snapshot = None;
            host.fresh = false;
            host.error = None;
        } else {
            self.hosts.push(Host {
                connection: Some(connection.id.clone()),
                host_id: Some(connection.host_id),
                label: connection.destination,
                snapshot: None,
                status: "Connecting…".into(),
                phase: Phase::Reading,
                fresh: false,
                error: None,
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
    use veranda_lib::compatibility::{admit, Protocol};
    use veranda_lib::local_fleet::{LocalOwnerHost, LocalProject};
    pub(crate) fn fleet(connection: Option<String>) -> LocalFleetSnapshot {
        LocalFleetSnapshot {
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
        }
    }
    fn remote() -> ConnectionSummary {
        ConnectionSummary {
            id: "remote".into(),
            host_id: "host".into(),
            destination: "dev@example".into(),
            auth_label: "SSH agent".into(),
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
            admit("test", "0.38.0", protocol, &[], Some(revision)).unwrap_err()
        };
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        let connection = Some("remote".to_owned());
        model.update(&connection, Ok(fleet(connection.clone())));
        model.select(connection.clone(), Some("default".into()));
        model.update(&connection, Err(refusal(5)));
        // The host and its last known yards stay in the navigator, and so does the selection.
        assert_eq!(model.host().connection, connection);
        assert!(model.yard().is_some());
        let text = |model: &Model| model.host().refused().map(|answer| answer.text.clone());
        let old = "Needs Subyard 0.42.1 or newer. This server has 0.38.0.";
        assert_eq!(text(&model).as_deref(), Some(old));
        assert_eq!(model.host().status, "");
        model.link(&connection, Link::Reconnecting);
        assert_eq!(model.host().status, "Reconnecting…");
        model.link(&connection, Link::Failed(refusal(8)));
        assert!(text(&model).unwrap().ends_with("Update Veranda."));
        // Any other failure is a connection error.
        let lost = NativeError::new("disconnected", "Lost.");
        model.link(&connection, Link::Failed(lost));
        assert_eq!(text(&model), None);
        assert_eq!(model.host().status, "disconnected: Lost.");
        model.update(&connection, Err(refusal(5)));
        model.update(&connection, Ok(fleet(connection.clone())));
        assert_eq!(text(&model), None);
        assert_eq!(model.host().status, "Connected");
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
        assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
        assert_ne!(model.state_key_for(&None, Some("work")), key);
        let mut restarted = Model::new(vec![]);
        restarted.update(&None, Ok(reused));
        restarted.initialize(Some(saved));
        assert_eq!(restarted.selection.yard_name.as_deref(), Some("default"));

        // The selected current yard is replaced under its own name.
        let current = |id: &str| {
            let mut fleet = fleet(None);
            fleet.owner.yards[0].id = Some(id.into());
            fleet
        };
        let mut model = Model::new(vec![]);
        model.update(&None, Ok(current("id-a")));
        model.initialize(None);
        let (key, generation) = (model.state_key(), model.generation);
        model.update(&None, Ok(current("id-a")));
        assert_eq!(model.generation, generation);
        model.update(&None, Ok(current("id-b")));
        assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
        assert_ne!(model.state_key(), key);
        assert!(!model.accepts_reply(generation, &None));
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
        assert_eq!(restarted.selection.yard_name.as_deref(), Some("default"));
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
        assert_eq!(
            model.owner_name(&model.state_key_for(&None, None).unwrap()),
            "host (This computer)"
        );
        assert_eq!(
            model.owner_name(&model.state_key_for(&remote, None).unwrap()),
            "host (dev@example)"
        );
    }
    #[test]
    fn restores_available_remote_and_projects_tab() {
        let mut model = Model::new(vec![remote()]);
        model.update(&None, Ok(fleet(None)));
        model.update(&Some("remote".into()), Ok(fleet(Some("remote".into()))));
        let saved = NavigationSelection {
            yard_name: Some("default".into()),
            ..NavigationSelection::new(Some("remote".into()), "Projects")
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
                vec![
                    "Overview",
                    "Projects",
                    "Profiles",
                    "Diagnostics",
                    "Settings",
                ],
            ),
            (
                None,
                vec!["Overview", "Yards", "Sync", "Diagnostics", "Settings"],
            ),
        ] {
            for tab in tabs {
                let mut model = Model::new(vec![]);
                model.update(&None, Ok(fleet(None)));
                model.initialize(Some(NavigationSelection {
                    yard_name: yard.map(str::to_owned),
                    ..NavigationSelection::new(None, tab)
                }));
                assert_eq!(model.selection.tab, tab);
                model.select_tab(if yard.is_some() { "Sync" } else { "Profiles" }.into());
                assert_eq!(model.selection.tab, "Overview");
            }
        }
    }
    #[test]
    fn missing_remote_or_yard_falls_back_to_local_current_yard() {
        for (connection, name) in [("missing", None), ("remote", Some("missing".into()))] {
            let mut model = Model::new(vec![remote()]);
            model.update(&None, Ok(fleet(None)));
            model.update(&Some("remote".into()), Ok(fleet(Some("remote".into()))));
            let saved = NavigationSelection {
                yard_name: name,
                ..NavigationSelection::new(Some(connection.into()), "Projects")
            };
            model.restore(Some(saved));
            assert_eq!(model.selection.connection_id, None);
            assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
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
            ..NavigationSelection::new(Some("remote".into()), "Projects")
        }));
        assert_eq!(model.selection.connection_id, None);
        assert_eq!(model.selection.yard_name.as_deref(), Some("default"));
        assert_eq!(model.hosts.len(), 2);
        assert!(model.select(Some("remote".into()), None));
        assert_eq!(model.host().status, "Connecting…");
    }

    #[test]
    fn reconnecting_is_distinct_and_keeps_the_cause_until_a_read_succeeds() {
        let mut model = Model::new(vec![remote()]);
        let connection = Some("remote".to_string());
        model.initialize(None);
        assert!(model.select(connection.clone(), None));
        assert_eq!(model.reading(), "Connecting…");
        model.update(&connection, Ok(fleet(connection.clone())));
        assert_eq!(model.reading(), "Refreshing…");
        // A late monitor event cannot replace the state of a live connection.
        model.link(&connection, Link::Reconnecting);
        assert_eq!(model.host().status, "Refreshing…");
        model.invalidate(&connection, false);
        model.link(&connection, Link::Reconnecting);
        assert_eq!(model.host().status, "Reconnecting…");
        let failure = NativeError::new("ssh_host_key_changed", "Repair the key.");
        model.link(&connection, Link::Failed(failure));
        assert_eq!(model.host().status, "ssh_host_key_changed: Repair the key.");
        assert!(model.host().host_key_changed());
        model.link(&connection, Link::Reconnecting);
        assert_eq!(
            model.host().status,
            "Reconnecting…\nssh_host_key_changed: Repair the key."
        );
        model.update(&connection, Ok(fleet(connection.clone())));
        assert_eq!(model.host().status, "Connected");
        assert!(!model.host().host_key_changed());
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
    fn owner_refusals_and_next_steps_reach_the_host_status() {
        let mut model = Model::new(vec![remote()]);
        let mut error = NativeError::new("owner_repair_required", "Repair the owner.");
        error.refusals = Some(veranda_lib::refusals::Refusals {
            items: vec![veranda_lib::refusals::Refusal {
                source: "release-gate".into(),
                code: "precondition-blocked".into(),
                resource: None,
                text: "yard default has a pending configuration change".into(),
                next: None,
                command: Some("yard migrate".into()),
            }],
            omitted: 0,
            incomplete: false,
        });
        model.update(&Some("remote".into()), Err(error));
        let status = &model.hosts[1].status;
        assert_eq!(
            status,
            "owner_repair_required: Repair the owner.\n• yard default has a pending configuration change\n  Next: run yard migrate"
        );
    }

    #[test]
    fn registration_and_repair_replace_cache_and_select_only_the_native_id() {
        let mut model = Model::new(vec![]);
        model.initialize(None);
        model.connected(remote());
        assert_eq!(model.hosts.len(), 2);
        assert_eq!(model.selection.connection_id.as_deref(), Some("remote"));
        let old = model.generation;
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
        let old = model.generation;
        model.select(Some("remote".into()), None);
        assert!(!model.accepts_reply(old, &None));
        assert!(model.accepts_reply(model.generation, &Some("remote".into())));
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
        assert!(model.host().status.contains("incompatible_engine"));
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
            model.read_complete(model.generation, &None, true, Ok(newer)),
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
        model.selection.tab = "Projects".into();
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
        assert!(!model.select_tab("Yards".into()));
        assert_eq!(model.selection, initial);
        model.update(&None, Ok(fleet(None)));
        model.initialize(None);
        assert!(model.select_tab("Projects".into()));
        assert_eq!(model.selection.tab, "Projects");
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
        assert!(model.host().status.contains("disconnected"));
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
}
