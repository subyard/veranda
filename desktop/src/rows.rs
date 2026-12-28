//! Rows that keep their widgets, and so their focus and accessible objects, while
//! the data behind them changes.
use gtk::prelude::*;
use subyard_veranda::presentation::Gate;
use veranda_lib::local_fleet::YardKey;

pub trait Parent {
    fn place(&self, child: &gtk::Widget, index: usize, previous: Option<&gtk::Widget>);
    fn take(&self, child: &gtk::Widget);
}
impl Parent for gtk::ListBox {
    fn place(&self, child: &gtk::Widget, index: usize, _previous: Option<&gtk::Widget>) {
        self.insert(child, index as i32);
    }
    fn take(&self, child: &gtk::Widget) {
        self.remove(child);
    }
}
impl Parent for gtk::Box {
    fn place(&self, child: &gtk::Widget, _index: usize, previous: Option<&gtk::Widget>) {
        self.insert_child_after(child, previous);
    }
    fn take(&self, child: &gtk::Widget) {
        self.remove(child);
    }
}

pub trait Row {
    fn root(&self) -> &gtk::Widget;
}

/// The only children of one parent, in order, each under a key.
pub struct Rows<K, W> {
    items: Vec<(K, W)>,
}
impl<K, W> Default for Rows<K, W> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}
impl<K: PartialEq, W: Row> Rows<K, W> {
    /// Removes rows whose key is gone and creates missing ones. A kept row leaves its
    /// parent only if the order of the kept keys changed.
    pub fn update(&mut self, parent: &impl Parent, keys: Vec<K>, create: impl Fn(&K) -> W) {
        self.items.retain(|(key, row)| {
            let kept = keys.contains(key);
            if !kept {
                parent.take(row.root());
            }
            kept
        });
        for (index, key) in keys.into_iter().enumerate() {
            let found = self.items[index.min(self.items.len())..]
                .iter()
                .position(|(existing, _)| *existing == key);
            let item = match found {
                Some(0) => continue,
                Some(offset) => {
                    let item = self.items.remove(index + offset);
                    parent.take(item.1.root());
                    item
                }
                None => {
                    let row = create(&key);
                    (key, row)
                }
            };
            let previous = index
                .checked_sub(1)
                .map(|previous| self.items[previous].1.root());
            parent.place(item.1.root(), index, previous);
            self.items.insert(index, item);
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &(K, W)> {
        self.items.iter()
    }
    pub fn key(&self, index: usize) -> Option<&K> {
        self.items.get(index).map(|(key, _)| key)
    }
    pub fn get(&self, key: &K) -> Option<&W> {
        self.items
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, row)| row)
    }
}

/// A button that is disabled because the host does not offer its function says so.
pub fn allow(button: &gtk::Button, gate: &Gate, usable: bool) {
    button.set_sensitive(gate.open && usable);
    if button.tooltip_text().as_deref() != gate.reason.as_deref() {
        button.set_tooltip_text(gate.reason.as_deref());
    }
}

/// Writes a label only when its text differs, so an unchanged row stays silent.
pub fn set_text(label: &gtk::Label, text: &str) {
    if label.text() != text {
        label.set_text(text);
    }
}

/// A navigator row's identity: the connection and, for a yard, its key.
pub type NavigationKey = (Option<String>, Option<YardKey>);

pub struct NavigationRow {
    pub row: gtk::ListBoxRow,
    root: gtk::Widget,
    label: gtk::Label,
    named: std::cell::RefCell<String>,
    described: std::cell::RefCell<Option<String>>,
}
impl Row for NavigationRow {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl NavigationRow {
    pub fn new(yard: bool) -> Self {
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_wrap(yard);
        label.set_margin_start(if yard { 28 } else { 12 });
        label.set_margin_end(12);
        label.set_margin_top(if yard { 8 } else { 10 });
        label.set_margin_bottom(if yard { 8 } else { 10 });
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&label));
        Self {
            root: row.clone().upcast(),
            row,
            label,
            named: Default::default(),
            described: Default::default(),
        }
    }
    pub fn set(&self, text: &str, accessible: Option<&str>, description: Option<String>) {
        set_text(&self.label, text);
        if let Some(name) = accessible.filter(|name| *self.named.borrow() != **name) {
            self.row
                .update_property(&[gtk::accessible::Property::Label(name)]);
            *self.named.borrow_mut() = name.into();
        }
        if *self.described.borrow() != description {
            match &description {
                Some(text) => self
                    .row
                    .update_property(&[gtk::accessible::Property::Description(text)]),
                None => self
                    .row
                    .reset_property(gtk::AccessibleProperty::Description),
            }
            *self.described.borrow_mut() = description;
        }
    }
}

/// What a row of the Yards or Projects page stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListKey {
    Empty(&'static str),
    Yard(YardKey),
    Project(String),
}
pub struct ListRow {
    root: gtk::Widget,
    name: gtk::Label,
    actions: Vec<(&'static str, gtk::Button)>,
}
impl Row for ListRow {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl ListRow {
    pub fn name(text: &str) -> Self {
        let name = gtk::Label::new(Some(text));
        name.set_xalign(0.0);
        name.set_selectable(true);
        name.set_wrap(true);
        Self {
            root: name.clone().upcast(),
            name,
            actions: vec![],
        }
    }
    /// A project name with its session actions; `open` receives the session kind.
    pub fn project(open: std::rc::Rc<dyn Fn(&'static str)>) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name = gtk::Label::new(None);
        name.set_xalign(0.0);
        name.set_wrap(true);
        name.set_hexpand(true);
        root.append(&name);
        let actions = [("Code", "vscode"), ("Shell", "shell")]
            .map(|(title, kind)| {
                let button = gtk::Button::with_mnemonic(&format!("_{title}"));
                let open = open.clone();
                button.connect_clicked(move |_| open(kind));
                root.append(&button);
                (title, button)
            })
            .into();
        Self {
            root: root.upcast(),
            name,
            actions,
        }
    }
    pub fn set(&self, text: &str) {
        if self.name.text() == text {
            return;
        }
        self.name.set_text(text);
        for (title, button) in &self.actions {
            button.update_property(&[gtk::accessible::Property::Label(&format!("{title} {text}"))]);
        }
    }
    pub fn set_actions(&self, gate: &Gate) {
        for (_, button) in &self.actions {
            allow(button, gate, true);
        }
    }
}

/// One unknown outcome, kept until the user dismisses it.
pub struct OutcomeRow {
    root: gtk::Widget,
    label: gtk::Label,
    pub dismiss: gtk::Button,
}
impl Row for OutcomeRow {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl OutcomeRow {
    pub fn new(name: &str) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_selectable(true);
        label.set_hexpand(true);
        let dismiss = gtk::Button::with_label("Dismiss");
        dismiss.set_valign(gtk::Align::Center);
        dismiss.update_property(&[gtk::accessible::Property::Label(name)]);
        root.append(&label);
        root.append(&dismiss);
        Self {
            root: root.upcast(),
            label,
            dismiss,
        }
    }
    pub fn set(&self, text: &str) {
        set_text(&self.label, text);
    }
}
