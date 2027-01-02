//! The dialog that connects a host to the shared settings: the address of the repository, whether it
//! is empty, and what the connection means for the host. Both pages about the shared settings open it.
use super::note::Note;
use super::operations::{CONNECTING, NOT_SAVED};
use super::popup::Popup;
use super::rows::*;
use super::*;
use gtk::Orientation;
use subyard_veranda::operation::Asked;
use subyard_veranda::repository::ADDRESS_RULE;
use subyard_veranda::shared::joining::{Join, Stands, Told};
use subyard_veranda::shared::SharedHosts;
use subyard_veranda::state::repository_url;
use subyard_veranda::wording::within;
use veranda_lib::actions::GitAddress;
use veranda_lib::shared::joining::{connect, Repository};
use veranda_lib::shared::plan::Request;
use veranda_lib::shared::state::HostKey;

const TITLE: &str = "Connect the shared settings";
const KEYS: &str =
    "Git signs in with the keys of the host. Veranda keeps no password and no key for it.";

/// What the user did in the dialog.
#[derive(Clone)]
pub enum Event {
    /// The address is another one.
    Written,
    /// Another host was chosen; this one was it before.
    Host(Option<HostKey>),
    Repository,
    Review,
    Read,
}
type Send = Rc<RefCell<Option<Rc<dyn Fn(Event)>>>>;

pub struct ConnectDialog {
    pub dialog: Popup,
    title: gtk::Label,
    about: gtk::Label,
    host: adw::ComboRow,
    address: adw::EntryRow,
    question: gtk::Box,
    empty: (gtk::CheckButton, adw::ActionRow),
    has_list: gtk::CheckButton,
    /// Nobody said yet what is in the repository.
    unsaid: gtk::CheckButton,
    text: gtk::Label,
    values: Group<usize, Line>,
    note: Note,
    review: gtk::Button,
    /// The hosts to choose from, and the one that is chosen.
    hosts: RefCell<Vec<HostKey>>,
    chosen: RefCell<Option<HostKey>>,
    /// A password was taken out of the address.
    refused: Cell<bool>,
    /// What the text below the address is about.
    said_of: RefCell<Option<(HostKey, String, Repository)>>,
    writing: Cell<bool>,
    send: Send,
}
impl ConnectDialog {
    pub fn new() -> Rc<Self> {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        let about = quiet_text("");
        let head = gtk::Box::new(Orientation::Vertical, 6);
        head.append(&title);
        head.append(&about);
        let fields = boxed();
        let host = combo_row();
        host.set_title("First host");
        let address = entry_row();
        address.set_title("Git address of the repository");
        // Undo would bring a password back.
        if let Some(text) = address.delegate().and_downcast::<gtk::Text>() {
            text.set_enable_undo(false);
        }
        fields.append(&host);
        fields.append(&address);
        let question = gtk::Box::new(Orientation::Vertical, 12);
        let caption = heading("heading");
        const ASKS: &str = "What is in the repository?";
        caption.set_text(ASKS);
        let choices = boxed();
        choices.update_property(&[gtk::accessible::Property::Label(ASKS)]);
        question.append(&caption);
        question.append(&choices);
        let unsaid = gtk::CheckButton::new();
        unsaid.set_active(true);
        let choice = |title: &str, about: &str| {
            let button = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .group(&unsaid)
                .build();
            set_name(&button, title);
            let row = row();
            set_row(&row, title, about);
            row.add_prefix(&button);
            row.set_activatable_widget(Some(&button));
            choices.append(&row);
            (button, row)
        };
        let empty = choice(EMPTY, "");
        let (has_list, _) = choice("Shared settings", "Another host started the list there.");
        let text = text("body");
        let values = Group::new("Values that change");
        for part in [
            head.upcast_ref::<gtk::Widget>(),
            fields.upcast_ref(),
            question.upcast_ref(),
            text.upcast_ref(),
            values.root.upcast_ref(),
        ] {
            content.append(part);
        }
        let (dialog, note, buttons) = super::operation_bar::noted(TITLE, &content, "dim-label");
        let review = gtk::Button::with_mnemonic("_Review plan");
        review.add_css_class("suggested-action");
        buttons.append(&review);
        let view = Rc::new(Self {
            dialog,
            title,
            about,
            host,
            address,
            question,
            empty,
            has_list,
            unsaid,
            text,
            values,
            note,
            review,
            hosts: RefCell::default(),
            chosen: RefCell::default(),
            refused: Cell::new(false),
            said_of: RefCell::default(),
            writing: Cell::new(false),
            send: Send::default(),
        });
        let act = |act: fn(&Self)| {
            let weak = Rc::downgrade(&view);
            move || {
                if let Some(view) = weak.upgrade().filter(|view| !view.writing.get()) {
                    act(&view);
                }
            }
        };
        let written = act(Self::written);
        view.address.connect_changed(move |_| written());
        let chosen = act(Self::choose);
        view.host.connect_selected_notify(move |_| chosen());
        for button in [&view.empty.0, &view.has_list] {
            let said = act(|view| view.tell(Event::Repository));
            button.connect_toggled(move |button| {
                if button.is_active() {
                    said();
                }
            });
        }
        let ask = act(|view| {
            if view.review.is_sensitive() {
                view.tell(Event::Review);
            }
        });
        let enter = ask.clone();
        view.review.connect_clicked(move |_| ask());
        view.address.connect_entry_activated(move |_| enter());
        let again = act(|view| view.tell(Event::Read));
        view.note.again.connect_clicked(move |_| again());
        // An unfinished entry can hold the beginning of a password.
        let closed = act(|view| {
            if view.address().is_none() {
                view.write("");
            }
        });
        view.dialog.connect_closed(move |_| closed());
        view
    }
    pub fn connect(&self, act: impl Fn(Event) + 'static) {
        *self.send.borrow_mut() = Some(Rc::new(act));
    }
    fn tell(&self, event: Event) {
        let send = self.send.borrow().clone();
        if let Some(send) = send {
            send(event);
        }
    }
    fn write(&self, address: &str) {
        let before = self.writing.replace(true);
        self.address.set_text(address);
        self.writing.set(before);
    }
    fn written(&self) {
        if GitAddress::exposes(&self.address.text()) {
            self.refused.set(true);
            self.write("");
        } else if self.address().is_some() {
            self.refused.set(false);
        }
        self.tell(Event::Written);
    }
    fn choose(&self) {
        let hosts = self.hosts.borrow();
        let now = hosts.get(self.host.selected() as usize).cloned();
        drop(hosts);
        if now.is_some() && *self.chosen.borrow() != now {
            let before = self.chosen.replace(now);
            self.tell(Event::Host(before));
        }
    }
    pub fn host(&self) -> Option<HostKey> {
        self.chosen.borrow().clone()
    }
    /// Only an address that cannot hold a password.
    pub fn address(&self) -> Option<String> {
        let text = self.address.text();
        let text = text.trim();
        repository_url(text).then(|| text.to_owned())
    }
    fn said(&self) -> Option<Repository> {
        if self.empty.0.is_active() {
            Some(Repository::Empty)
        } else {
            self.has_list.is_active().then_some(Repository::HasList)
        }
    }
    /// What the plan would be asked for.
    pub fn wanted(&self, shared: &SharedHosts) -> Option<(HostKey, String, Repository)> {
        let address = self.address()?;
        let repository = match shared.asks(&address) {
            true => self.said()?,
            false => Repository::HasList,
        };
        Some((self.host()?, address, repository))
    }
    /// For one host, or to choose the first one.
    pub fn open(
        &self,
        parent: &impl IsA<gtk::Widget>,
        host: Option<HostKey>,
        chosen: Option<HostKey>,
        (address, repository): (&str, Option<Repository>),
    ) {
        self.writing.set(true);
        self.host.set_visible(host.is_none());
        *self.chosen.borrow_mut() = host.or(chosen);
        self.hosts.borrow_mut().clear();
        self.refused.set(false);
        *self.said_of.borrow_mut() = None;
        self.address.set_text(address);
        match repository {
            None => self.unsaid.set_active(true),
            Some(Repository::Empty) => self.empty.0.set_active(true),
            Some(Repository::HasList) => self.has_list.set_active(true),
        }
        self.writing.set(false);
        self.dialog.present_on(parent, &self.address);
    }
    /// `reading`: the answer of the host is an old one, and whether the next one is on its way.
    pub fn render(&self, shared: &SharedHosts, closed: Option<&str>, reading: Option<bool>) {
        self.writing.set(true);
        if self.host.is_visible() {
            self.fill_hosts(shared);
        }
        let key = self.host();
        let mut hosts = shared.hosts().iter();
        let host = hosts.find(|host| Some(&host.key) == key.as_ref());
        let name = host.map_or("", |host| within(&host.name));
        if self.host.is_visible() {
            set_text(&self.title, "Set up the shared settings");
            set_text(&self.about, "Create an empty private repository at your Git service and enter its address. The first host starts the list there; the others are connected after it.");
        } else {
            set_text(
                &self.title,
                &format!("Connect {name} to the shared settings"),
            );
            set_text(
                &self.about,
                "They are kept in a private Git repository of yours.",
            );
        }
        let (empty, about) = (
            &self.empty.1,
            format!(
                "It was just created at the Git service. {} starts the list there.",
                host.map_or("This host", |host| &host.name)
            ),
        );
        set_row(empty, EMPTY, &about);
        self.address.set_sensitive(closed.is_none());
        let address = self.address();
        let asks = address.as_deref().is_some_and(|it| shared.asks(it));
        self.question.set_visible(asks);
        let wanted = self.wanted(shared);
        let told = wanted
            .as_ref()
            .map(|(host, address, repository)| shared.joining(host, address, *repository));
        // What was said stays while the hosts are read once more.
        let other = self.said_of.replace(wanted.clone()) != wanted;
        if other || !matches!(told, Some(Told::Reading)) {
            let join = match &told {
                Some(Told::Open(join)) => Some(join),
                _ => None,
            };
            let said = join.map(|join| match &join.needs {
                Some(needs) => format!("{}\n{needs}", join.text),
                None => join.text.clone(),
            });
            set_text(&self.text, said.as_deref().unwrap_or_default());
            self.text.set_visible(join.is_some());
            fill_values(&self.values, join);
        }
        let typed = self.address.text();
        let typed = typed.trim();
        let lacks = shared.lacks_user(typed);
        let nobody = host.is_none().then(|| shared.no_start()).flatten();
        let again = matches!(&told, Some(Told::Closed(_))) || nobody.is_some();
        let again = again && closed.is_none();
        let note = match (&told, closed) {
            (_, Some(closed)) => closed,
            _ if nobody.is_some() => nobody.as_deref().unwrap_or_default(),
            _ if self.refused.get() => ADDRESS_RULE,
            _ if address.is_none() && !typed.is_empty() => lacks.unwrap_or(ADDRESS_RULE),
            (None, _) if asks => "Say what is in the repository.",
            (Some(Told::Reading), _) => "The hosts are being read. One moment.",
            (Some(Told::Closed(why)), _) => why,
            _ => lacks.unwrap_or(KEYS),
        };
        match reading.filter(|_| closed.is_none()) {
            Some(reading) => self.note.old(reading),
            None => self.note.set(note, again),
        }
        let open = matches!(told, Some(Told::Open(_))) && closed.is_none() && reading.is_none();
        self.review.set_sensitive(open);
        self.writing.set(false);
    }
    fn fill_hosts(&self, shared: &SharedHosts) {
        let found = shared.candidates();
        let keys: Vec<_> = found.iter().map(|host| host.key.clone()).collect();
        let names = found.iter().map(|host| &*host.name);
        if *self.hosts.borrow() != keys {
            self.host.set_model(Some(&choices(names)));
            *self.hosts.borrow_mut() = keys.clone();
        }
        let mut chosen = self.chosen.borrow_mut();
        let at = keys.iter().position(|key| Some(key) == chosen.as_ref());
        if at.is_none() {
            *chosen = keys.first().cloned();
        }
        let at = at.unwrap_or_default() as u32;
        if self.host.selected() != at && !keys.is_empty() {
            self.host.set_selected(at);
        }
    }
}
const EMPTY: &str = "Nothing yet";

/// The same list stands in the dialog and in the plan.
pub fn fill_values(group: &Group<usize, Line>, join: Option<&Join>) {
    let values = join.map_or(&[][..], |join| &join.values);
    let lines = values.iter().enumerate();
    let lines = lines.map(|(at, (title, text))| (at, None, title.clone(), text.clone()));
    group.say(lines.collect());
    group.set_count(values.len());
    group.root.set_visible(!values.is_empty());
}

impl Window {
    /// The dialog for this host, or to start with the first one.
    pub(super) fn open_joining(&self, host: Option<HostKey>) {
        let draft = |host: &HostKey| {
            let key = self.model.borrow().state_key_for(&host.0, None)?;
            self.state.borrow().value(&key, ADDRESS).map(str::to_owned)
        };
        let (chosen, address) = {
            let shared = self.shared.borrow();
            let (chosen, kept) = shared.kept_address().cloned().unzip();
            let own = host.as_ref().map_or(kept, draft);
            (chosen, own.or_else(|| shared.address()))
        };
        self.show_joining(host, chosen, address.as_deref().unwrap_or_default(), None);
    }
    fn show_joining(
        &self,
        host: Option<HostKey>,
        chosen: Option<HostKey>,
        address: &str,
        repository: Option<Repository>,
    ) {
        self.shared.borrow_mut().read_to_join();
        self.joining
            .open(&self.window, host, chosen, (address, repository));
        self.draw_joining();
        self.render();
    }
    pub(super) fn render_joining(&self) {
        if self.joining.dialog.is_mapped() {
            self.draw_joining();
        }
    }
    fn draw_joining(&self) {
        let now = self.shared_moment();
        let closed = now.taken.then_some("No repository can be connected now.");
        // The list of hosts decides which one is chosen.
        let shared = self.shared.borrow();
        let reading = self
            .joining
            .host()
            .filter(|host| shared.current(host).is_none());
        let reading = reading.map(|key| {
            let model = self.model.borrow();
            let mut hosts = model.hosts.iter();
            let host = hosts.find(|host| host.connection == key.0);
            let busy = host.is_some_and(|host| host.phase != subyard_veranda::model::Phase::Idle);
            busy || shared.checks(&key)
        });
        self.joining.render(&shared, closed, reading);
    }
    pub(super) fn joining_event(&self, event: Event) {
        if self.closing.get() {
            return;
        }
        match event {
            Event::Written => self.keep_address(None),
            Event::Host(before) => self.keep_address(before),
            Event::Repository => {}
            Event::Read => self.read_hosts(),
            Event::Review => {
                let wanted = self.joining.wanted(&self.shared.borrow());
                if let Some((host, address, repository)) = wanted {
                    if let Err(reason) = self.plan_joining(&host, &address, repository, false) {
                        self.notice(&reason);
                    }
                }
                return;
            }
        }
        self.render();
    }
    /// "Try again": every host, also those whose connection is gone.
    fn read_hosts(&self) {
        self.shared.borrow_mut().read_to_join();
        let loads = {
            let mut model = self.model.borrow_mut();
            model.load_others(|host| failure(host).is_some())
        };
        self.worker.borrow().load(loads);
        if failure(self.model.borrow().host()).is_some() {
            self.read(true);
        }
    }
    /// Only an address that cannot hold a password is saved as a draft. It moves with the host.
    fn keep_address(&self, before: Option<HostKey>) {
        if !self.state_writable.get() {
            return;
        }
        let key = |host: HostKey| self.model.borrow().state_key_for(&host.0, None);
        let (before, now) = (before.and_then(key), self.joining.host().and_then(key));
        let field = [ADDRESS.to_owned()];
        let mut state = self.state.borrow_mut();
        let mut changed = before.is_some_and(|before| state.forget(&before, &field));
        let mut failed = None;
        if let Some(now) = now {
            match self.joining.address() {
                Some(address) => match state.remember(now, field[0].clone(), address) {
                    Ok(()) => changed = true,
                    Err(error) => failed = Some(error),
                },
                None => changed |= state.forget(&now, &field),
            }
        }
        drop(state);
        if let Some(error) = failed {
            self.report(&error);
        }
        if changed {
            self.save_state();
        }
    }
    /// The page says how far the user got.
    pub(super) fn follow_kept_address(&self) {
        let mut shared = self.shared.borrow_mut();
        let (model, state) = (self.model.borrow(), self.state.borrow());
        let kept = shared.candidates().into_iter().find_map(|host| {
            let key = model.state_key_for(&host.key.0, None)?;
            let address = state.value(&key, ADDRESS)?;
            Some((host.key.clone(), address.to_owned()))
        });
        shared.keep_address(kept);
    }

    /// Asks for the plan. Meanwhile the hosts are read once more, and the plan can be confirmed only
    /// if what the dialog said is still true.
    fn plan_joining(
        &self,
        host: &HostKey,
        address: &str,
        repository: Repository,
        enter: bool,
    ) -> Result<(), String> {
        if self.flow.borrow().is_some() {
            return Err(CONNECTING.into());
        }
        if !self.state_writable.get() {
            return Err(NOT_SAVED.into());
        }
        let told = self.shared.borrow().joining(host, address, repository);
        let join = match told {
            Told::Open(join) => join,
            Told::Closed(why) => return Err(why),
            Told::Reading => return Err("The hosts are being read. One moment.".into()),
        };
        let place = match self.front.get() {
            Front::Shared => Asked::Shared,
            _ => Asked::Object,
        };
        let scope = Scope {
            connection: host.0.clone(),
            yard: None,
        };
        let request = connect(address, repository);
        let wanted = (request.command, request.arguments, None);
        self.send_plan(scope, wanted, (place, false), enter)?;
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.join = Some(join);
        }
        if repository == Repository::HasList {
            self.shared.borrow_mut().read_to_confirm(host);
            self.render();
        }
        Ok(())
    }
    /// The same connection once more. If it means something else by now, the dialog says that first.
    pub(super) fn join_again(
        &self,
        host: &HostKey,
        (address, repository): (&str, Repository),
        enter: bool,
    ) -> Result<(), String> {
        let before = self
            .operation
            .borrow()
            .as_ref()
            .and_then(|it| it.join.clone());
        let told = self.shared.borrow().joining(host, address, repository);
        if matches!(&told, Told::Open(join) if Some(join) == before.as_ref()) {
            return self.plan_joining(host, address, repository, enter);
        }
        self.show_joining(Some(host.clone()), None, address, Some(repository));
        Ok(())
    }
    /// Why the plan of a connection cannot be confirmed now.
    pub(super) fn join_obstacle(&self, operation: &Operation) -> Option<(&'static str, bool)> {
        let before = operation.join.as_ref()?;
        let request = Request::of(None, &operation.command, &operation.arguments);
        let (address, repository) = request.connects()?;
        let host = HostKey(operation.key.connection.clone());
        let connects = (address, repository);
        match self.shared.borrow().stands(&host, connects, before) {
            Stands::Yes => None,
            Stands::Reading => Some(("The hosts are being read again. One moment.", false)),
            Stands::No => Some((
                "What the connection changes is not the same any more, or cannot be told now. Discard this plan and connect the host again.",
                false,
            )),
        }
    }
    /// An answer shows that the host is connected, also after an operation whose end nobody knows.
    pub(super) fn joined_by_reading(&self, host: &HostKey) {
        let connected = {
            let shared = self.shared.borrow();
            shared.read(host).is_some_and(|read| read.copy().is_some())
        };
        let key = self.model.borrow().state_key_for(&host.0, None);
        let Some(key) = key.filter(|_| connected) else {
            return;
        };
        let address = self.state.borrow().value(&key, ADDRESS).map(str::to_owned);
        if let Some(address) = address {
            self.joined(host, &address);
        }
    }
    /// The host follows the shared settings now, so its address is no draft any more.
    pub(super) fn joined(&self, host: &HostKey, address: &str) {
        self.shared.borrow_mut().connected_to(address);
        let key = self.model.borrow().state_key_for(&host.0, None);
        let field = [ADDRESS.to_owned()];
        if key.is_some_and(|key| self.state.borrow_mut().forget(&key, &field)) {
            self.save_state();
        }
    }
}
