//! The shared settings of a host: how its copy stands, what changed, and a look at the Git server.
use super::action::{Action, Callback, Sender};
use super::note::Note;
use super::popup::Popup;
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::checks::{Known, Missing};
use subyard_veranda::repository::{
    change_row, details, last_look, looked, overall, shared, sync_notes, List, ADDRESS,
};
use subyard_veranda::sections::Gate;
use subyard_veranda::state::{repository_url, Scope};
use subyard_veranda::status::Icon;
use veranda_lib::client::{HostSyncStatus, Part};
use veranda_lib::history::{Fetch, History};

/// What the Git server was asked for by the user.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    /// The answer, as long as nothing changed since.
    pub answer: Option<&'a Part<History>>,
    pub asking: bool,
    pub gate: &'a Gate,
}
impl<'a> Look<'a> {
    pub fn history(&self) -> Option<&'a History> {
        self.answer.and_then(|answer| answer.value().ok())
    }
}

/// The changes of one list.
struct Changes {
    list: List,
    group: Group<String, Line>,
    rest: gtk::Label,
}

pub struct RepositoryPage {
    pub root: gtk::ScrolledWindow,
    about: gtk::Label,
    placeholder: crate::placeholder::Placeholder,
    checking: gtk::Label,
    content: gtk::Box,
    state: Line,
    /// Those of the state.
    buttons: gtk::Box,
    connect: gtk::Button,
    receive: gtk::Button,
    save: gtk::Button,
    take: gtk::Button,
    compare: gtk::Button,
    looked: Line,
    refresh: gtk::Button,
    note: gtk::Label,
    /// In place of the history.
    missing: gtk::Label,
    no_history: crate::placeholder::Placeholder,
    changes: [Changes; 3],
    details: Facts,
    scope: Rc<RefCell<Option<Scope>>>,
    pub dialog: Rc<ConnectDialog>,
    sender: Sender,
}
impl RepositoryPage {
    pub fn new() -> Self {
        let sender = Sender::default();
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let about = page_head(&page, "Shared settings");
        let placeholder = crate::placeholder::Placeholder::new();
        let checking = quiet_text("being checked");
        let content = gtk::Box::new(Orientation::Vertical, 24);
        let list = boxed();
        list.update_property(&[gtk::accessible::Property::Label("Shared settings")]);
        let (state, looked) = (Line::new(), Line::new());
        let button = |line: &gtk::Box, label: &str, name: &str| {
            let button = gtk::Button::with_label(label);
            button.set_valign(gtk::Align::Center);
            set_name(&button, name);
            line.append(&button);
            button
        };
        let [buttons, look] = [&state, &looked].map(|line| {
            let buttons = gtk::Box::new(Orientation::Horizontal, 6);
            buttons.set_valign(gtk::Align::Center);
            line.row.add_suffix(&buttons);
            buttons
        });
        let connect = button(&buttons, "Connect…", "Connect a repository…");
        connect.add_css_class("suggested-action");
        let receive = button(&buttons, "Receive", "Receive the shared settings");
        let save = button(&buttons, "Save", "Save to the shared settings");
        // The button of the window has the name "Refresh".
        let refresh = button(&look, "Refresh", "Refresh from the Git server");
        list.append(state.root());
        list.append(looked.root());
        let top = gtk::Box::new(Orientation::Vertical, 12);
        let note = quiet_text("");
        top.append(&list);
        top.append(&note);
        // Beside the text above it there is no room for them in a narrow window.
        let below = |label: &str| {
            let button = gtk::Button::builder()
                .label(label)
                .halign(gtk::Align::Start);
            let button = button.build();
            top.append(&button);
            button
        };
        let take = below("Take the shared version…");
        let compare = below("Compare all hosts");
        content.append(&top);
        let missing = quiet_text("The history is being read.");
        content.append(&missing);
        let no_history = crate::placeholder::Placeholder::new();
        content.append(&no_history.root);
        let changes = List::ALL.map(|list| {
            let group = Group::new(list.title());
            let rest = quiet_text("");
            group.root.append(&rest);
            content.append(&group.root);
            Changes { list, group, rest }
        });
        let details = Facts::new("Repository details");
        content.append(&details.root);
        page.append(&placeholder.root);
        page.append(&checking);
        page.append(&content);
        let scope = Rc::new(RefCell::new(None::<Scope>));
        for (button, command) in [(&receive, "pull"), (&save, "push")] {
            let (send, host) = (sender.clone(), scope.clone());
            button.connect_clicked(move |_| {
                if let Some(scope) = host.borrow().clone() {
                    let arguments = ["sync", command].map(str::to_owned).into();
                    send.send(Action::Plan(scope, "config".into(), arguments));
                }
            });
        }
        for (button, action) in [
            (&connect, Action::Repository),
            (&refresh, Action::Look),
            (&take, Action::TakeShared),
            (&compare, Action::Shared(None)),
        ] {
            let send = sender.clone();
            button.connect_clicked(move |_| send.send(action.clone()));
        }
        Self {
            root: super::clamped(&page),
            about,
            placeholder,
            checking,
            content,
            state,
            buttons,
            connect,
            receive,
            save,
            take,
            compare,
            looked,
            refresh,
            note,
            missing,
            no_history,
            changes,
            details,
            dialog: ConnectDialog::new(&sender, &scope),
            scope,
            sender,
        }
    }

    /// A narrow window has the buttons below each other, which leaves room for large text.
    pub fn fold(&self, point: &adw::Breakpoint) {
        let vertical = Orientation::Vertical.to_value();
        point.add_setter(&self.buttons, "orientation", Some(&vertical));
    }

    /// `history` is the answer without the Git server.
    pub fn render(
        &self,
        object: &Object<'_>,
        known: Known<'_, HostSyncStatus>,
        history: Known<'_, History>,
        look: Look<'_>,
        taking: &Gate,
        callback: Callback,
    ) {
        self.sender.set(callback);
        *self.scope.borrow_mut() = Some(object.scope.clone());
        let about = format!(
            "Settings of {} that are kept in a Git repository, with their history. Secrets are never in it.",
            subyard_veranda::wording::within(object.host)
        );
        set_text(&self.about, &about);
        let (sync, missing) = known.split(object.state.advanced);
        self.placeholder.show(missing.as_ref());
        self.checking
            .set_visible(sync.is_none() && missing.is_none() && known.asked);
        self.content.set_visible(sync.is_some());
        let (Some(sync), Some(subyard)) = (sync, object.subyard) else {
            self.dialog.render(object, false, false);
            return;
        };
        let note = sync_notes(sync, subyard).git;
        set_text(&self.note, note.unwrap_or_default());
        self.note.set_visible(note.is_some());
        let state = shared(sync, look.history());
        let overall = overall(state);
        let icon = if known.current {
            overall.icon
        } else {
            Icon::Busy
        };
        self.state.set(Some(icon), &overall.title, &overall.detail);
        let connected = sync.registration() != "not-configured";
        self.connect.set_visible(overall.connect);
        // Where only the shared version leads on, the others would never be open.
        self.receive.set_visible(connected && !overall.take);
        self.save.set_visible(connected && !overall.take);
        self.take.set_visible(overall.take);
        self.compare.set_visible(object.everywhere.is_some());
        let usable = known.current && note.is_none();
        for (button, sensible) in [
            (&self.connect, overall.connect),
            (&self.receive, overall.receive),
            (&self.save, overall.save),
        ] {
            allow(button, object.changes, usable && sensible);
        }
        allow(&self.take, taking, usable && overall.take);
        self.dialog
            .render(object, known.current, usable && overall.connect);

        self.render_look(sync, history, look, connected, object.state.advanced);
        let (stored, missing) = history.split(object.state.advanced);
        let shown = look.history().or(stored).filter(|_| connected);
        let missing = missing.filter(|_| connected && shown.is_none());
        self.no_history.show(missing.as_ref());
        let reading = connected && shown.is_none() && missing.is_none() && history.asked;
        self.missing.set_visible(reading);
        for changes in &self.changes {
            changes.render(shown, sync, object.state.advanced);
        }
        let facts = details(sync, look.history());
        self.details.set(if connected { &facts } else { &[] });
    }

    /// The row that says how old all this is.
    fn render_look(
        &self,
        sync: &HostSyncStatus,
        history: Known<'_, History>,
        look: Look<'_>,
        connected: bool,
        advanced: bool,
    ) {
        self.looked.root().set_visible(connected);
        let last = last_look(sync, look.history()).map(moment);
        let answer = Known {
            part: look.answer,
            current: true,
            asked: false,
        };
        let failed = answer.split(advanced).1.map(Missing::text);
        let text = if look.asking {
            "The Git server is being asked. This can take a minute.".into()
        } else if let Some(failed) = failed {
            failed
        } else {
            let stored = history.split(advanced).0;
            let said = look.history().or(stored);
            looked(
                said.map_or(Fetch::Unknown, |said| said.fetch),
                last.as_deref(),
            )
        };
        self.looked.set(None, "The shared copy", &text);
        let known = history.current && !look.asking;
        allow(&self.refresh, look.gate, known);
    }
}

impl Changes {
    fn render(&self, history: Option<&History>, sync: &HostSyncStatus, advanced: bool) {
        let (commits, all) = match history {
            Some(history) => self.list.of(history),
            None => (vec![], None),
        };
        let rows = commits.into_iter().map(|commit| {
            let row = change_row(commit, sync.host_id(), &moment, advanced);
            let lines = row.settings.iter().map(|line| match &*line.text {
                "" => line.name.clone(),
                text => format!("{}: {text}", line.name),
            });
            let detail: Vec<_> = [row.detail].into_iter().chain(lines).collect();
            (row.id, None, row.title, detail.join("\n"))
        });
        let rows: Vec<_> = rows.collect();
        let shown = rows.len();
        self.group.root.set_visible(shown > 0);
        if let Some(all) = all {
            self.group.set_count(all as usize);
        }
        self.group.say(rows);
        let rest = history.and_then(|history| self.list.rest(history, shown));
        set_text(&self.rest, rest.as_deref().unwrap_or_default());
        self.rest.set_visible(rest.is_some());
    }
}

/// The address of the repository to connect.
pub struct ConnectDialog {
    pub dialog: Popup,
    origin: gtk::Label,
    fields: gtk::ListBox,
    address: adw::EntryRow,
    note: Note,
    review: gtk::Button,
    usable: Cell<bool>,
    /// Whether the host is being read, while its answer is not the one of now.
    old: Cell<Option<bool>>,
    writing: Cell<bool>,
    scope: Rc<RefCell<Option<Scope>>>,
    sender: Sender,
}
impl ConnectDialog {
    fn new(sender: &Sender, scope: &Rc<RefCell<Option<Scope>>>) -> Rc<Self> {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        title.set_text("Connect a settings repository");
        let origin = quiet_text("");
        let fields = boxed();
        let address = entry_row();
        address.set_title("Git address of the repository");
        fields.append(&address);
        content.append(&title);
        content.append(&origin);
        content.append(&fields);
        let title = "Connect a settings repository";
        let (dialog, note, buttons) = super::operation_bar::noted(title, &content, "dim-label");
        let send = sender.clone();
        note.again.connect_clicked(move |_| send.send(Action::Read));
        let review = gtk::Button::with_mnemonic("_Review plan");
        review.add_css_class("suggested-action");
        buttons.append(&review);
        let view = Rc::new(Self {
            dialog,
            origin,
            fields,
            address,
            note,
            review,
            usable: Cell::new(false),
            old: Cell::new(None),
            writing: Cell::new(false),
            scope: scope.clone(),
            sender: sender.clone(),
        });
        let weak = Rc::downgrade(&view);
        view.address.connect_changed(move |_| {
            if let Some(view) = weak.upgrade().filter(|view| !view.writing.get()) {
                view.written();
            }
        });
        let weak = Rc::downgrade(&view);
        view.review.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.ask();
            }
        });
        let weak = Rc::downgrade(&view);
        view.address.connect_entry_activated(move |_| {
            if let Some(view) = weak.upgrade().filter(|view| view.review.is_sensitive()) {
                view.ask();
            }
        });
        view
    }
    fn written_address(&self) -> Option<String> {
        let text = self.address.text();
        let text = text.trim();
        repository_url(text).then(|| text.to_owned())
    }
    /// Only an address that cannot hold a password is saved as a draft.
    fn written(&self) {
        let field = ADDRESS.to_owned();
        self.sender.send(match self.written_address() {
            Some(address) => Action::Draft(field, address),
            None => Action::Forget(vec![field]),
        });
        self.check();
    }
    fn ask(&self) {
        let scope = self.scope.borrow().clone();
        if let (Some(scope), Some(address)) = (scope, self.written_address()) {
            let arguments = vec!["sync".into(), "connect".into(), address];
            self.sender
                .send(Action::Plan(scope, "config".into(), arguments));
        }
    }
    fn check(&self) {
        let valid = self.written_address().is_some();
        if !self.address.text().trim().is_empty() && !valid {
            self.note.say("Use an SSH or HTTPS address without a password or token, such as git@git.example:team/settings.git.");
        } else if self.usable.get() {
            self.note.say("Git signs in with the keys of the host. Veranda keeps no password and no key for it.");
        } else if let Some(reading) = self.old.get() {
            self.note.old(reading);
        } else {
            // The page behind the dialog says why.
            self.note.say("No repository can be connected now.");
        }
        self.review.set_sensitive(valid && self.usable.get());
    }
    fn render(&self, object: &Object<'_>, current: bool, usable: bool) {
        let origin = subyard_veranda::wording::on(object.host);
        set_text(&self.origin, &format!("It is connected {origin}."));
        self.fields.set_sensitive(object.writable);
        self.usable.set(usable && object.changes.open);
        self.old.set((!current).then_some(object.reading));
        self.check();
    }
    /// The text of the field is that of the draft until the user writes.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>, draft: &str) {
        self.writing.set(true);
        self.address.set_text(draft);
        self.writing.set(false);
        self.check();
        self.dialog.present_on(parent, &self.address);
    }
}
