//! The shared settings of a host: how its copy stands, what changed, and a look at the Git server.
use super::action::{Action, Callback, Sender};
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::RefCell;
use std::rc::Rc;
use subyard_veranda::checks::{Known, Missing};
use subyard_veranda::repository::{
    change_row, details, last_look, looked, overall, shared, sync_notes, List,
};
use subyard_veranda::sections::Gate;
use subyard_veranda::state::Scope;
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
