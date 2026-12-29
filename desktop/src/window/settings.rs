//! The settings of a host or a yard, and the dialog of one of them.
use super::action::{Action, Sender};
use super::note::Note;
use super::rows::*;
use super::Popup;
use adw::prelude::*;
use gtk::{glib, Orientation};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::checks::{Known, Missing};
use subyard_veranda::sections::{Gate, Section};
use subyard_veranda::settings::{
    environments, nothing, rows, set_arguments, unset_arguments, view, Editor, Filter, Layer,
    SettingRow, SettingView, Topic, DRAFT,
};
use subyard_veranda::shared::ForAll;
use subyard_veranda::state::{AppState, Scope, StateKey};
use subyard_veranda::status::Icon;
use subyard_veranda::wording;
use veranda_lib::client::Setting;
use veranda_lib::functions::Subyard;
use veranda_lib::words::hidden;

/// The open object, for a page and its dialog.
#[derive(Clone, Copy)]
pub struct Object<'a> {
    pub generation: u64,
    pub scope: &'a Scope,
    pub host: &'a str,
    /// Where its drafts are saved.
    pub key: Option<&'a StateKey>,
    pub state: &'a AppState,
    /// Drafts can be saved.
    pub writable: bool,
    pub changes: &'a Gate,
    /// The host or this object is being read now.
    pub reading: bool,
    pub subyard: Option<&'a Subyard>,
    /// What a setting offers for all hosts; none while there is one host only.
    pub everywhere: Option<&'a dyn Fn(&Setting) -> Everywhere>,
}

/// Whether the dialog of a setting can save for all hosts.
pub struct Everywhere {
    pub choice: ForAll,
    /// The host is read once more before the plan.
    pub saving: bool,
    /// Why the last attempt did not go on.
    pub said: Option<String>,
}
impl Everywhere {
    const NO: Self = Self {
        choice: ForAll::No,
        saving: false,
        said: None,
    };
}

/// The most characters of a value beside its title.
const VALUE_CHARS: i32 = 24;

struct SettingLine {
    root: gtk::Widget,
    row: adw::ActionRow,
    value: gtk::Label,
    /// The value in a narrow window: below the title, where it has the whole line.
    below: gtk::Label,
    badges: gtk::Box,
    changed: gtk::Label,
    draft: gtk::Label,
}
impl Row for SettingLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl SettingLine {
    fn new(name: &str, sender: &Sender) -> Self {
        let row = row();
        row.set_activatable(true);
        let value = |most| {
            gtk::Label::builder()
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .max_width_chars(most)
                .xalign(0.0)
                .css_classes(["monospace"])
                .build()
        };
        let (value, below) = (value(VALUE_CHARS), value(-1));
        below.set_visible(false);
        if let Some(text) = title_box(&row) {
            below.insert_after(&text, text.first_child().as_ref());
        }
        let badge = |text| {
            gtk::Label::builder()
                .label(text)
                .valign(gtk::Align::Center)
                .css_classes(["caption", "badge"])
                .build()
        };
        let (changed, draft) = (badge("changed"), badge("not saved yet"));
        draft.add_css_class("accent");
        row.add_suffix(&value);
        let badges = gtk::Box::new(Orientation::Horizontal, 6);
        badges.append(&changed);
        badges.append(&draft);
        row.add_suffix(&badges);
        row.add_suffix(&next());
        let (sender, name) = (sender.clone(), name.to_owned());
        row.connect_activated(move |_| sender.send(Action::Setting(name.clone())));
        Self {
            root: row.clone().upcast(),
            row,
            value,
            below,
            badges,
            changed,
            draft,
        }
    }
    /// The badges stand below the value in a narrow window.
    fn move_badges(&self, narrow: bool) {
        let Some(text) = title_box(&self.row) else {
            return;
        };
        let parent = self.badges.parent();
        if narrow == (parent.as_ref() == Some(text.upcast_ref())) {
            return;
        }
        self.badges.unparent();
        match narrow {
            true => self.badges.insert_after(&text, Some(&self.below)),
            false => self.badges.insert_after(
                &self.value.parent().expect("the value is in the row"),
                Some(&self.value),
            ),
        }
    }
    fn set(&self, setting: &SettingRow, narrow: bool) {
        set_row(&self.row, &setting.title, &setting.detail);
        for value in [&self.value, &self.below] {
            set_text(value, &setting.value);
        }
        self.value.set_visible(!narrow);
        self.below.set_visible(narrow && !setting.value.is_empty());
        // Only a value that is longer than its place is cut.
        let chars = (visible(&setting.value).chars().count() as i32).min(VALUE_CHARS);
        if self.value.width_chars() != chars {
            self.value.set_width_chars(chars);
        }
        self.move_badges(narrow);
        self.badges.set_visible(setting.changed || setting.draft);
        self.changed.set_visible(setting.changed);
        self.draft.set_visible(setting.draft);
    }
}

pub struct SettingsPage {
    pub root: gtk::ScrolledWindow,
    pub dialog: Rc<SettingDialog>,
    about: gtk::Label,
    placeholder: crate::placeholder::Placeholder,
    content: gtk::Box,
    search: gtk::SearchEntry,
    filters: [(Filter, gtk::ToggleButton); 2],
    checking: gtk::Label,
    empty: gtk::Label,
    environments: gtk::ListBox,
    groups: Vec<(Topic, Group<String, SettingLine>)>,
    rows: Rc<RefCell<Vec<SettingRow>>>,
    narrow: Cell<bool>,
    /// The object that the search and the filter were chosen for.
    object: RefCell<Option<(u64, Scope)>>,
    sender: Sender,
}
impl SettingsPage {
    pub fn new() -> Rc<Self> {
        let sender = Sender::default();
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let about = page_head(&page, "Settings");
        let placeholder = crate::placeholder::Placeholder::new();
        page.append(&placeholder.root);
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search by name or value")
            .build();
        set_name(&search, "Search settings");
        content.append(&search);
        let bar = gtk::Box::new(Orientation::Horizontal, 12);
        let chips = gtk::Box::new(Orientation::Horizontal, 0);
        chips.add_css_class("linked");
        chips.update_property(&[gtk::accessible::Property::Label("Filter settings")]);
        let filters = [Filter::Changed, Filter::All].map(|filter| {
            let button = gtk::ToggleButton::new();
            chips.append(&button);
            (filter, button)
        });
        filters[1].1.set_group(Some(&filters[0].1));
        filters[0].1.set_active(true);
        let checking = quiet_text("being checked");
        bar.append(&chips);
        bar.append(&checking);
        content.append(&bar);
        let empty = quiet_text("");
        empty.set_accessible_role(gtk::AccessibleRole::Status);
        content.append(&empty);
        let groups: Vec<_> = Topic::ALL
            .into_iter()
            .map(|topic| (topic, Group::new(topic.title())))
            .collect();
        let environments = boxed();
        let environments_row = row();
        environments_row.set_activatable(true);
        let where_to = "Turned on and off on a page of their own";
        set_row(&environments_row, "Environments", where_to);
        environments_row.add_suffix(&next());
        environments.append(&environments_row);
        for (_, group) in &groups {
            content.append(&group.root);
        }
        content.append(&environments);
        page.append(&content);
        let send = sender.clone();
        environments_row.connect_activated(move |_| send.send(Action::Open(Section::Environments)));
        let view = Rc::new(Self {
            root: super::clamped(&page),
            dialog: SettingDialog::new(&sender),
            about,
            placeholder,
            content,
            search,
            filters,
            checking,
            empty,
            environments,
            groups,
            rows: Rc::default(),
            narrow: Cell::default(),
            object: RefCell::default(),
            sender,
        });
        let weak = Rc::downgrade(&view);
        view.search.connect_search_changed(move |_| {
            if let Some(view) = weak.upgrade() {
                view.list();
            }
        });
        for (_, button) in &view.filters {
            let weak = Rc::downgrade(&view);
            button.connect_toggled(move |button| {
                if let Some(view) = weak.upgrade().filter(|_| button.is_active()) {
                    view.list();
                }
            });
        }
        view
    }

    pub fn render(
        &self,
        object: &Object<'_>,
        known: Known<'_, Vec<Setting>>,
        callback: super::action::Callback,
    ) {
        self.sender.set(callback);
        let scope = object.scope;
        let opened = (object.generation, scope.clone());
        if self.object.borrow().as_ref() != Some(&opened) {
            *self.object.borrow_mut() = Some(opened);
            self.search.set_text("");
            self.filters[0].1.set_active(true);
        }
        let about = match &scope.yard {
            Some(yard) => format!("What applies to yard {yard} {}.", wording::on(object.host)),
            None => format!(
                "Values of {} and values for {}.",
                wording::within(object.host),
                wording::SHARED
            ),
        };
        set_text(&self.about, &about);
        let (settings, missing) = known.split(object.state.advanced);
        self.placeholder.show(missing.as_ref());
        self.content.set_visible(missing.is_none());
        self.checking.set_visible(!known.current && known.asked);
        for filter in &self.filters {
            filter.1.set_sensitive(settings.is_some());
        }
        self.search.set_sensitive(settings.is_some());
        let link = scope.yard.is_some() && settings.is_some_and(|list| environments(list));
        self.environments.set_visible(link);
        *self.rows.borrow_mut() = match (settings, object.key) {
            (Some(settings), Some(key)) => rows(settings, scope, object.state, key),
            _ => vec![],
        };
        self.list();
        if settings.is_none() && known.part.is_none() {
            set_text(&self.empty, "");
            self.empty.set_visible(false);
        }
        self.dialog.render(object, settings, known.current);
    }

    /// A narrow window has the values below their titles.
    pub fn fold(self: &Rc<Self>, point: &adw::Breakpoint) {
        let fold = |narrow| {
            let view = Rc::downgrade(self);
            move |_: &adw::Breakpoint| {
                if let Some(view) = view.upgrade() {
                    view.narrow.set(narrow);
                    view.list();
                }
            }
        };
        point.connect_apply(fold(true));
        point.connect_unapply(fold(false));
    }

    /// The rows that pass the filter and the search. A kept row keeps its widget.
    fn list(&self) {
        let all = self.rows.borrow();
        let query = self.search.text();
        let chosen = self.filters.iter().find(|(_, button)| button.is_active());
        let filter = chosen.map_or(Filter::Changed, |(filter, _)| *filter);
        for (filter, button) in &self.filters {
            let count = all.iter().filter(|row| row.passes(*filter)).count();
            let name = match filter {
                Filter::Changed => "Changed",
                Filter::All => "All",
            };
            let label = format!("{name} {count}");
            if button.label().as_deref() != Some(&label) {
                button.set_label(&label);
            }
        }
        let shown: Vec<_> = all
            .iter()
            .filter(|row| row.passes(filter) && row.found(&query))
            .collect();
        for (topic, group) in &self.groups {
            let shown: Vec<_> = shown.iter().filter(|row| row.topic == *topic).collect();
            let keys = shown.iter().map(|row| row.name.clone()).collect();
            group.update(keys, |name| SettingLine::new(name, &self.sender));
            for ((_, line), row) in group.rows.borrow().iter().zip(&shown) {
                line.set(row, self.narrow.get());
            }
            group.root.set_visible(!shown.is_empty());
        }
        let text = nothing(&all, filter, &query);
        set_text(&self.empty, if shown.is_empty() { &text } else { "" });
        self.empty.set_visible(shown.is_empty());
    }
}

struct LayerLine {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    value: gtk::Label,
    reset: gtk::Button,
}
impl Row for LayerLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl LayerLine {
    fn new() -> Self {
        let row = row();
        let icon = image(Icon::Stopped);
        row.add_prefix(&icon);
        // The whole text is here, however long it is.
        let value = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .width_chars(8)
            .max_width_chars(28)
            .xalign(1.0)
            .selectable(true)
            .css_classes(["monospace"])
            .build();
        row.add_suffix(&value);
        let reset = gtk::Button::with_label("Reset");
        reset.set_valign(gtk::Align::Center);
        row.add_suffix(&reset);
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            value,
            reset,
        }
    }
    fn set(&self, layer: &Layer, usable: bool, gate: &Gate) {
        let used = if layer.used {
            "in use"
        } else {
            "hidden by the one above"
        };
        let detail = match &layer.reset {
            Some(reset) => format!("{used} · {reset}"),
            None => used.into(),
        };
        set_row(&self.row, &layer.place, &detail);
        set_icon(
            &self.icon,
            if layer.used { Icon::Ok } else { Icon::Stopped },
        );
        set_text(&self.value, &layer.value);
        self.reset.set_visible(layer.reset.is_some());
        allow(&self.reset, gate, usable);
    }
}

/// One setting: where its value comes from, and a new one.
pub struct SettingDialog {
    pub dialog: Popup,
    title: gtk::Label,
    origin: gtk::Label,
    layers: Group<String, LayerLine>,
    editors: gtk::Box,
    line: adw::EntryRow,
    choice: adw::ComboRow,
    text: gtk::TextView,
    text_box: gtk::Box,
    text_label: gtk::Label,
    locked: gtk::Label,
    placeholder: crate::placeholder::Placeholder,
    effect: gtk::Label,
    /// Where to save: on the host, or for all that share its settings.
    places: gtk::Box,
    here: gtk::CheckButton,
    all: gtk::CheckButton,
    all_row: adw::ActionRow,
    compare: gtk::Button,
    /// The value of all hosts, while a new one can be saved for them.
    shared: RefCell<Option<Option<String>>>,
    note: Note,
    discard: gtk::Button,
    review: gtk::Button,
    /// The setting that is shown, for the object that it was opened on.
    open: RefCell<Option<(u64, Scope, String)>>,
    view: RefCell<Option<SettingView>>,
    /// The values of the choice, and what the user reads for them.
    values: RefCell<Vec<(String, String)>>,
    /// A text that the editor shows with signs and does not let edit.
    raw: RefCell<Option<String>>,
    /// What to say about the save for all hosts.
    said: RefCell<Option<String>>,
    /// The program writes into the editors.
    writing: Cell<bool>,
    sender: Sender,
}
impl SettingDialog {
    fn new(sender: &Sender) -> Rc<Self> {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        let origin = quiet_text("");
        origin.set_selectable(true);
        content.append(&title);
        content.append(&origin);
        let layers = Group::new("Where the value comes from");
        content.append(&layers.root);
        let editors = gtk::Box::new(Orientation::Vertical, 12);
        let caption = heading("heading");
        caption.set_text("New value");
        editors.append(&caption);
        let fields = boxed();
        let line = entry_row();
        let choice = combo_row();
        fields.append(&line);
        fields.append(&choice);
        editors.append(&fields);
        let text_box = gtk::Box::new(Orientation::Vertical, 6);
        let text_label = quiet_text("");
        let text = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .monospace(true)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(8)
            .right_margin(8)
            .height_request(120)
            .css_classes(["card"])
            .build();
        text_box.append(&text_label);
        text_box.append(&text);
        editors.append(&text_box);
        content.append(&editors);
        let locked = quiet_text("");
        content.append(&locked);
        let placeholder = crate::placeholder::Placeholder::new();
        content.append(&placeholder.root);
        let places = gtk::Box::new(Orientation::Vertical, 12);
        let caption = heading("heading");
        caption.set_text("Where to save it");
        places.append(&caption);
        let choices = boxed();
        choices.update_property(&[gtk::accessible::Property::Label("Where to save it")]);
        let place = |title: &str| {
            let button = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .build();
            set_name(&button, title);
            let row = row();
            set_row(&row, title, "");
            row.add_prefix(&button);
            row.set_activatable_widget(Some(&button));
            choices.append(&row);
            (button, row)
        };
        let (here, here_row) = place("Only on this host");
        set_row(
            &here_row,
            "Only on this host",
            "It stays when the shared value changes.",
        );
        let (all, all_row) = place("On all hosts that share these settings");
        all.set_group(Some(&here));
        here.set_active(true);
        places.append(&choices);
        content.append(&places);
        let effect = quiet_text("");
        content.append(&effect);
        let compare = gtk::Button::builder()
            .label("Compare all hosts")
            .halign(gtk::Align::Start)
            .build();
        content.append(&compare);
        let (dialog, note, buttons) = super::operation_bar::noted("Setting", &content, "dim-label");
        let send = sender.clone();
        note.again.connect_clicked(move |_| send.send(Action::Read));
        let discard = gtk::Button::with_mnemonic("_Discard draft");
        let review = gtk::Button::with_mnemonic("_Review change");
        review.add_css_class("suggested-action");
        for button in [&discard, &review] {
            button.set_valign(gtk::Align::Center);
            buttons.append(button);
        }
        let view = Rc::new(Self {
            dialog,
            title,
            origin,
            layers,
            editors,
            line,
            choice,
            text,
            text_box,
            text_label,
            locked,
            placeholder,
            effect,
            places,
            here,
            all,
            all_row,
            compare,
            shared: RefCell::default(),
            note,
            discard,
            review,
            open: RefCell::default(),
            view: RefCell::default(),
            values: RefCell::default(),
            raw: RefCell::default(),
            said: RefCell::default(),
            writing: Cell::new(false),
            sender: sender.clone(),
        });
        view.connect();
        view
    }
    fn connect(self: &Rc<Self>) {
        let act = |act: fn(&Self)| {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(view) = weak.upgrade() {
                    act(&view);
                }
            }
        };
        let written = act(Self::written);
        self.line.connect_changed(move |_| written());
        let weak = Rc::downgrade(self);
        on_choice(&self.choice, &self.sender, move || weak.upgrade()?.draft());
        let written = act(Self::written);
        self.text.buffer().connect_changed(move |_| written());
        let review = act(Self::ask);
        self.review.connect_clicked(move |_| review());
        let review = act(|view| {
            if view.review.is_sensitive() {
                view.ask();
            }
        });
        self.line.connect_entry_activated(move |_| review());
        let turned = act(Self::turned);
        self.all.connect_toggled(move |_| turned());
        let compare = act(|view| {
            let name = view.open.borrow().as_ref().map(|(_, _, name)| name.clone());
            view.sender.send(Action::Shared(name));
        });
        self.compare.connect_clicked(move |_| compare());
        let discard = act(|view| {
            if let Some((_, _, name)) = &*view.open.borrow() {
                view.sender
                    .send(Action::Forget(vec![format!("{DRAFT}{name}")]));
            }
        });
        self.discard.connect_clicked(move |_| discard());
        let closed = act(|view| {
            view.open.take();
        });
        self.dialog.connect_closed(move |_| closed());
    }
    /// The next render fills it in; only then it is presented.
    pub fn choose(&self, generation: u64, scope: &Scope, name: String) {
        *self.open.borrow_mut() = Some((generation, scope.clone(), name));
        self.view.take();
    }
    /// The place that is chosen when the dialog opens.
    pub fn choose_place(&self, all: bool) {
        self.all.set_active(all);
        self.here.set_active(!all);
    }
    /// A setting is shown, or will be.
    pub fn chosen(&self) -> bool {
        self.open.borrow().is_some()
    }
    /// Whether there is something to present after `choose`.
    pub fn ready(&self) -> bool {
        self.view.borrow().is_some()
    }
    fn editor(&self) -> Option<Editor> {
        self.view.borrow().as_ref()?.editor.clone()
    }
    fn written_text(&self) -> Option<String> {
        Some(match self.editor()? {
            Editor::Line | Editor::Text if self.raw.borrow().is_some() => {
                self.raw.borrow().clone()?
            }
            Editor::Line => self.line.text().into(),
            Editor::Text => {
                let buffer = self.text.buffer();
                let (start, end) = buffer.bounds();
                buffer.text(&start, &end, true).into()
            }
            Editor::Choice(_) => {
                let chosen = self.choice.selected() as usize;
                self.values.borrow().get(chosen)?.0.clone()
            }
        })
    }
    /// The user wrote something. It is saved as a draft until the host has it.
    fn written(&self) {
        if let Some(action) = self.draft() {
            self.sender.send(action);
        }
    }
    fn draft(&self) -> Option<Action> {
        if self.writing.get() {
            return None;
        }
        let name = self
            .open
            .borrow()
            .as_ref()
            .map(|(_, _, name)| name.clone())?;
        let text = self.written_text()?;
        let field = format!("{DRAFT}{name}");
        let same = self
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.value == text);
        Some(if same {
            Action::Forget(vec![field])
        } else {
            Action::Draft(field, text)
        })
    }
    fn ask(&self) {
        let open = self.open.borrow().clone();
        if let (Some((_, scope, name)), Some(text)) = (open, self.written_text()) {
            if self.all.is_active() {
                self.sender.send(Action::SaveForAll(text));
                return;
            }
            let arguments = set_arguments(&name, &text, &scope);
            self.sender
                .send(Action::Plan(scope, "config".into(), arguments));
        }
    }
    /// The user chose another place, which decides anew whether there is something to save.
    fn turned(&self) {
        self.sender.send(Action::Place);
    }
    fn reset(&self) {
        let open = self.open.borrow().clone();
        if let Some((_, scope, name)) = open {
            let arguments = unset_arguments(&name, &scope);
            self.sender
                .send(Action::Plan(scope, "config".into(), arguments));
        }
    }
    fn render(
        self: &Rc<Self>,
        object: &Object<'_>,
        settings: Option<&Vec<Setting>>,
        current: bool,
    ) {
        let open = self.open.borrow().clone();
        let Some((generation, scope, name)) = open else {
            return;
        };
        let same = generation == object.generation && scope == *object.scope;
        let all = settings.into_iter().flatten();
        let setting = all.into_iter().find(|setting| setting.name() == name);
        let gone = settings.is_some() && setting.is_none();
        if !same || gone {
            self.dialog.close();
            return;
        }
        let (Some(setting), Some(subyard), Some(key)) = (setting, object.subyard, object.key)
        else {
            // Its last values stay, and nothing can be done with them.
            self.allow(object, false, false);
            return;
        };
        let shown = view(setting, &scope, object.host, subyard, object.state.advanced);
        let field = format!("{DRAFT}{name}");
        let draft = object.state.value(key, &field);
        self.show(&shown, draft);
        *self.view.borrow_mut() = Some(shown);
        self.offer(object, setting);
        self.allow(object, current, draft.is_some());
    }
    /// The second place to save, and why it cannot be chosen.
    fn offer(&self, object: &Object<'_>, setting: &Setting) {
        let everywhere = object.everywhere.map(|ask| ask(setting));
        self.compare
            .set_visible(everywhere.is_some() && setting.syncable());
        let everywhere = everywhere.unwrap_or(Everywhere::NO);
        let editor = self.editor().is_some();
        self.places
            .set_visible(editor && everywhere.choice != ForAll::No);
        let (text, value) = match everywhere.choice {
            ForAll::No => (String::new(), None),
            ForAll::Reading => ("The host is being checked…".into(), None),
            ForAll::Closed(why) => (why, None),
            ForAll::Open { text, value } => (text, Some(value)),
        };
        set_row(
            &self.all_row,
            "On all hosts that share these settings",
            &text,
        );
        let open = value.is_some();
        *self.shared.borrow_mut() = value.filter(|_| !everywhere.saving);
        // What was chosen stays chosen while the host is read once more.
        self.all_row
            .set_sensitive(object.writable && (open || self.all.is_active()));
        self.places.set_sensitive(!everywhere.saving);
        *self.said.borrow_mut() = match everywhere.saving {
            true => Some("Checking that nothing changed on the host since. One moment.".into()),
            false => everywhere.said,
        };
    }
    fn show(self: &Rc<Self>, shown: &SettingView, draft: Option<&str>) {
        set_text(&self.title, &shown.title);
        set_text(&self.origin, &shown.origin);
        let keys = shown.layers.iter().map(|layer| layer.place.clone());
        self.layers.update(keys.collect(), |_| {
            let line = LayerLine::new();
            let weak = Rc::downgrade(self);
            line.reset.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.reset();
                }
            });
            line
        });
        self.layers.root.set_visible(!shown.layers.is_empty());
        set_text(&self.effect, &shown.effect);
        set_text(&self.locked, shown.locked.as_deref().unwrap_or_default());
        self.locked.set_visible(shown.locked.is_some());
        let missing = shown.missing.clone().map(Missing::NotYet);
        self.placeholder.show(missing.as_ref());
        self.editors.set_visible(shown.editor.is_some());
        let label = match &shown.range {
            Some(range) => format!("New value · {range}"),
            None => "New value".into(),
        };
        let text = draft.unwrap_or(&shown.value);
        self.writing.set(true);
        self.line.set_visible(shown.editor == Some(Editor::Line));
        self.text_box
            .set_visible(shown.editor == Some(Editor::Text));
        let choices = match &shown.editor {
            Some(Editor::Choice(choices)) => Some(choices),
            _ => None,
        };
        self.choice.set_visible(choices.is_some());
        *self.raw.borrow_mut() =
            (choices.is_none() && text.contains(hidden)).then(|| text.to_owned());
        match &shown.editor {
            Some(Editor::Line) => {
                if self.line.title() != label {
                    self.line.set_title(&label);
                }
                fill(&self.line, text);
            }
            Some(Editor::Text) => {
                set_text(&self.text_label, &label);
                let buffer = self.text.buffer();
                let (start, end) = buffer.bounds();
                let drawn = visible(text);
                if buffer.text(&start, &end, true) != *drawn {
                    buffer.set_text(&drawn);
                }
                self.text.set_editable(drawn == text);
            }
            Some(Editor::Choice(choices)) => {
                let mut choices = choices.clone();
                // A value that the host does not offer any more can still be in force or a draft.
                if !choices.iter().any(|(value, _)| value == text) {
                    let state = match text == shown.value {
                        true => "now",
                        false => "not offered any more",
                    };
                    choices.insert(0, (text.to_owned(), format!("{text} ({state})")));
                }
                if *self.values.borrow() != choices {
                    let names = choices.iter().map(|(_, name)| &**name);
                    self.choice.set_model(Some(&super::rows::choices(names)));
                    *self.values.borrow_mut() = choices;
                }
                let values = self.values.borrow();
                let chosen = values.iter().position(|(value, _)| value == text);
                self.choice.set_selected(chosen.unwrap_or(0) as u32);
            }
            None => {}
        }
        self.writing.set(false);
    }
    /// `current` tells that nothing changed since the setting was read.
    fn allow(&self, object: &Object<'_>, current: bool, draft: bool) {
        let view = self.view.borrow();
        let Some(view) = view.as_ref() else {
            return;
        };
        self.editors.set_sensitive(object.writable);
        for ((_, line), layer) in self.layers.rows.borrow().iter().zip(&view.layers) {
            line.set(layer, current, object.changes);
        }
        let text = self.written_text();
        let changes = text.is_some_and(|text| match self.all.is_active() {
            true => {
                let shared = self.shared.borrow();
                shared
                    .as_ref()
                    .is_some_and(|now| now.as_ref() != Some(&text))
            }
            false => view.changes(&text),
        });
        allow(&self.review, object.changes, current && changes);
        self.discard.set_sensitive(draft && object.writable);
        self.review.set_visible(view.editor.is_some());
        self.discard.set_visible(view.editor.is_some() || draft);
        let said = self.said.borrow();
        if !current {
            self.note.old(object.reading);
        } else if let Some(said) = said.as_ref().filter(|_| self.all.is_active()) {
            self.note.say(said);
        } else if draft && view.editor.is_none() {
            self.note
                .say("A draft is kept here, but the setting cannot be changed. You can discard the draft.");
        } else if draft && self.raw.borrow().is_some() {
            self.note.say(
                "The text has an invisible character, shown as a sign. Discard the draft to write another one.",
            );
        } else if draft {
            self.note
                .say("Your text is kept here until it is saved on the host.");
        } else {
            self.note.say("");
        }
    }
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        let first: gtk::Widget = match self.editor() {
            Some(Editor::Line) => self.line.clone().upcast(),
            Some(Editor::Text) => self.text.clone().upcast(),
            Some(Editor::Choice(_)) => self.choice.clone().upcast(),
            None => self.origin.clone().upcast(),
        };
        self.dialog.present_on(parent, &first);
        if let Some(line) = first.downcast_ref::<adw::EntryRow>() {
            let line = line.clone();
            // The whole old value is replaced by the first key.
            glib::idle_add_local_once(move || line.select_region(0, -1));
        }
    }
}
