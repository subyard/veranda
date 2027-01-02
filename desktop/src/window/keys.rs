//! Which computers a host trusts, and how many secrets it has. No value is ever shown.
use super::action::{Action, Callback, Sender};
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::{gio, Orientation};
use std::cell::RefCell;
use std::rc::Rc;
use subyard_veranda::checks::Known;
use subyard_veranda::operation::Request;
use subyard_veranda::repository::{known_row, peer_row, secret_rows, sync_notes, KeyRow};
use subyard_veranda::secret::{own_row, secret_row, with_identity, PUT_IN_USE};
use subyard_veranda::sections::Gate;
use subyard_veranda::state::Scope;
use subyard_veranda::status::Icon;
use veranda_lib::client::HostSyncStatus;
use veranda_lib::credentials::{Change, Ledger};
use veranda_lib::functions::Function;
use veranda_lib::hosts::KnownHosts;

pub struct KeysPage {
    pub root: gtk::ScrolledWindow,
    about: gtk::Label,
    own: Line,
    known: Group<usize, Line>,
    /// In place of the servers or of the peers and secrets.
    no_servers: gtk::Label,
    no_list: crate::placeholder::Placeholder,
    placeholder: crate::placeholder::Placeholder,
    checking: gtk::Label,
    shared: gtk::Box,
    peers: Group<usize, Line>,
    no_peers: gtk::Label,
    note: gtk::Label,
    sync: gtk::Button,
    /// What is known without the list, or the keys of the host itself.
    own_keys: gtk::ListBox,
    own_key: Line,
    counted: Group<usize, Line>,
    secrets: Group<String, SecretLine>,
    add: gtk::Button,
    /// Why no secret can be added now, and whether the page is the one of now.
    adding: RefCell<(Gate, bool)>,
    scope: Rc<RefCell<Option<Scope>>>,
    sender: Sender,
    menu: gtk::MenuButton,
}
impl KeysPage {
    pub fn new() -> Self {
        let sender = Sender::default();
        let page = gtk::Box::new(Orientation::Vertical, 24);
        let about = page_head(&page, "Keys and secrets");
        let own = Line::new();
        let entries = gio::Menu::new();
        entries.append(Some("Review server _key…"), Some("object.review-key"));
        entries.append(Some("_Remove server…"), Some("object.remove"));
        let menu = gtk::MenuButton::builder()
            .icon_name("veranda-more-symbolic")
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .menu_model(&entries)
            .build();
        let name = "More actions for this connection";
        set_tooltip(&menu, Some(name));
        set_name(&menu, name);
        own.row.add_suffix(&menu);
        let connection: Group<(), Line> = Group::new("This Veranda");
        connection.list.append(own.root());
        let known = Group::new("Servers this host knows");
        let no_servers = quiet_text("");
        known.root.append(&no_servers);
        let no_list = crate::placeholder::Placeholder::new();
        known.root.append(&no_list.root);
        let placeholder = crate::placeholder::Placeholder::new();
        let checking = quiet_text("being checked");
        let shared = gtk::Box::new(Orientation::Vertical, 24);
        let peers = Group::new("Shares secrets with");
        let sync = gtk::Button::with_label("Sync now");
        sync.set_valign(gtk::Align::Center);
        peers.head.append(&sync);
        let no_peers = quiet_text("This host shares its secrets with no other host.");
        let note = quiet_text("");
        peers.root.append(&no_peers);
        peers.root.append(&note);
        let own_keys = boxed();
        let own_key = Line::new();
        own_key.row.set_subtitle_selectable(true);
        own_keys.append(own_key.root());
        peers.root.append(&own_keys);
        let secrets: Group<String, SecretLine> = Group::new("Secrets");
        let add = gtk::Button::with_label("Add secret…");
        add.set_valign(gtk::Align::Center);
        secrets.head.append(&add);
        let counted: Group<usize, Line> = Group::new("Secrets");
        counted.head.set_visible(false);
        let explanation = quiet_text("Passwords, tokens and key files that yards on this host may use. Hosts that share secrets exchange them encrypted.");
        secrets
            .root
            .insert_child_after(&explanation, secrets.root.first_child().as_ref());
        secrets.root.append(&counted.root);
        shared.append(&peers.root);
        shared.append(&secrets.root);
        page.append(&connection.root);
        page.append(&known.root);
        page.append(&placeholder.root);
        page.append(&checking);
        page.append(&shared);
        let scope = Rc::new(RefCell::new(None::<Scope>));
        let (send, host) = (sender.clone(), scope.clone());
        sync.connect_clicked(move |_| {
            if let Some(scope) = host.borrow().clone() {
                let arguments = ["sync", "--all", "--now"].map(str::to_owned).into();
                send.send(Action::Plan(scope, "keys".into(), arguments));
            }
        });
        let send = sender.clone();
        add.connect_clicked(move |_| send.send(Action::AddSecret));
        Self {
            root: super::clamped(&page),
            about,
            own,
            known,
            no_servers,
            no_list,
            placeholder,
            checking,
            shared,
            peers,
            no_peers,
            note,
            sync,
            own_keys,
            own_key,
            counted,
            secrets,
            add,
            adding: RefCell::default(),
            scope,
            sender,
            menu,
        }
    }

    pub fn render(
        &self,
        object: &Object<'_>,
        destination: Option<&str>,
        known: Known<'_, HostSyncStatus>,
        (servers, ledger): (Known<'_, KnownHosts>, Known<'_, Ledger>),
        callback: Callback,
    ) {
        self.sender.set(callback);
        *self.scope.borrow_mut() = Some(object.scope.clone());
        let about = format!(
            "Which computers {} trusts, and which secrets are stored on it. Secret values are never shown.",
            subyard_veranda::wording::within(object.host)
        );
        set_text(&self.about, &about);
        self.menu.set_visible(destination.is_some());
        match destination {
            None => self.own.set(
                Some(Icon::Info),
                "On this computer",
                "Veranda talks to Subyard here directly. No key is involved.",
            ),
            Some(destination) => self.own.set(
                Some(Icon::Info),
                destination,
                "Veranda connects only while the server shows the key that you confirmed, and signs in with a key of this computer.",
            ),
        }

        let (list, missing) = servers.split(object.state.advanced);
        let hosts = list.map_or(&[][..], |list| &list.hosts);
        say(
            &self.known,
            hosts.iter().map(|host| known_row(host, &moment)),
        );
        let empty = match list {
            Some(_) => {
                "None yet. This is the list of the host itself; the one on the left is Veranda’s."
            }
            None if servers.asked => "being checked",
            None => "",
        };
        set_text(&self.no_servers, empty);
        self.known.show(&self.no_servers);
        self.no_list.show(missing.as_ref());
        if missing.is_some() {
            self.no_servers.set_visible(false);
        }

        let (sync, missing) = known.split(object.state.advanced);
        self.placeholder.show(missing.as_ref());
        self.checking
            .set_visible(sync.is_none() && missing.is_none() && known.asked);
        self.shared.set_visible(sync.is_some());
        let (Some(sync), Some(subyard)) = (sync, object.subyard) else {
            return;
        };
        let credentials = sync.credentials();
        let (list, _) = ledger.split(false);
        let trust = subyard.offers(Function::CredentialTrust).err();
        let advanced = object.state.advanced;
        let peers = credentials.peers().iter().map(|peer| {
            let row = peer_row(peer, &unix_moment);
            with_identity(row, peer.name(), list, advanced)
        });
        say(&self.peers, peers);
        for (_, line) in self.peers.rows.borrow().iter() {
            line.row.set_subtitle_selectable(true);
        }
        let own = list.and_then(own_row);
        self.own_keys.set_visible(own.is_some());
        if let Some(own) = own {
            self.own_key.set(Some(own.icon), &own.title, &own.detail);
        }
        let told = credentials.state() == "available";
        self.peers.show(&self.no_peers);
        if !told {
            self.no_peers.set_visible(false);
        }
        let missing = sync_notes(sync, subyard).credentials;
        // The fingerprints are beside the trust, and so is the reason if the host tells none.
        let fingerprints = trust
            .as_ref()
            .filter(|_| told && !credentials.peers().is_empty());
        let note = missing.or(fingerprints.map(|answer| &*answer.text));
        set_text(&self.note, note.unwrap_or_default());
        self.note.set_visible(note.is_some());
        allow(
            &self.sync,
            object.changes,
            known.current && missing.is_none(),
        );
        self.render_secrets(object, list, known.current && ledger.current);
        let counted = match list {
            // A conflict of the whole list is said beside its rows too.
            Some(list) if !list.credentials().is_empty() => vec![],
            _ => secret_rows(credentials),
        };
        self.counted.root.set_visible(!counted.is_empty());
        say(&self.counted, counted.into_iter());
    }
}

impl KeysPage {
    /// Whether a secret can be added now.
    pub fn adding(&self) -> (Gate, bool) {
        self.adding.borrow().clone()
    }
    fn render_secrets(&self, object: &Object<'_>, list: Option<&Ledger>, current: bool) {
        // Without the function its own answer stands at the buttons.
        let missing = object.subyard.and_then(|subyard| {
            let answer = subyard.offers(Function::Credentials).err()?;
            Some(Gate {
                open: false,
                reason: Some(answer.text),
            })
        });
        let gate = missing.unwrap_or_else(|| object.changes.clone());
        allow(&self.add, &gate, current);
        let credentials = list.map_or(&[][..], Ledger::credentials);
        let keys = credentials.iter().map(|one| one.id().to_owned()).collect();
        self.secrets.update(keys, |id| {
            let line = SecretLine::new();
            let (sender, scope, id) = (self.sender.clone(), self.scope.clone(), id.clone());
            line.replace.connect_clicked(move |_| {
                if let Some(scope) = scope.borrow().clone() {
                    let arguments = Change::Replace(id.clone()).arguments();
                    sender.send(Action::Plan(scope, "keys".into(), arguments));
                }
            });
            let (sender, scope, next) =
                (self.sender.clone(), self.scope.clone(), line.next.clone());
            line.put_in_use.connect_clicked(move |_| {
                if let Some((scope, (command, arguments))) =
                    scope.borrow().clone().zip(next.borrow().clone())
                {
                    sender.send(Action::Plan(scope, command, arguments));
                }
            });
            line
        });
        self.secrets.list.set_visible(!credentials.is_empty());
        for ((_, line), credential) in self.secrets.rows.borrow().iter().zip(credentials) {
            let (row, replaceable) = secret_row(credential);
            line.line.set(Some(row.icon), &row.title, &row.detail);
            set_name(&line.replace, &format!("Replace {}", row.title));
            set_name(&line.put_in_use, &format!("Put {} in use", row.title));
            let next = credential.put_in_use();
            line.put_in_use.set_visible(next.is_some());
            *line.next.borrow_mut() = next;
            allow(&line.put_in_use, object.changes, current);
            let gate = match replaceable {
                Err(reason) if gate.open => Gate {
                    open: false,
                    reason: Some(reason.into()),
                },
                _ => gate.clone(),
            };
            allow(&line.replace, &gate, current);
        }
        *self.adding.borrow_mut() = (gate, current);
    }
}

/// A stored secret, whose value can be replaced and handed to what uses it on the host.
struct SecretLine {
    line: Line,
    replace: gtk::Button,
    put_in_use: gtk::Button,
    next: Rc<RefCell<Option<Request>>>,
}
impl Row for SecretLine {
    fn root(&self) -> &gtk::Widget {
        self.line.root()
    }
}
impl SecretLine {
    fn new() -> Self {
        let line = Line::new();
        let replace = gtk::Button::with_label("Replace…");
        replace.set_valign(gtk::Align::Center);
        let put_in_use = gtk::Button::with_label(PUT_IN_USE);
        put_in_use.set_valign(gtk::Align::Center);
        line.row.add_suffix(&put_in_use);
        line.row.add_suffix(&replace);
        Self {
            line,
            replace,
            put_in_use,
            next: Rc::default(),
        }
    }
}

fn say(group: &Group<usize, Line>, rows: impl Iterator<Item = KeyRow>) {
    let rows = rows.enumerate();
    let rows = rows.map(|(index, row)| (index, Some(row.icon), row.title, row.detail));
    group.say(rows.collect());
}
