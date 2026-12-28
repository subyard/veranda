//! Rows that keep their widgets, and so their focus and accessible objects, while
//! the data behind them changes.
use adw::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use subyard_veranda::sections::Gate;
use subyard_veranda::status::Icon;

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

/// A button that is disabled because the host does not offer its function says so. Otherwise an
/// icon button keeps its name as tooltip.
pub fn allow(button: &gtk::Button, gate: &Gate, usable: bool) {
    button.set_sensitive(gate.open && usable);
    let name = button.icon_name().map(|_| button.widget_name());
    let text = gate.reason.as_deref().or(name.as_deref());
    if button.tooltip_text().as_deref() != text {
        button.set_tooltip_text(text);
    }
}

/// Writes a label only when its text differs, so an unchanged row stays silent.
pub fn set_text(label: &gtk::Label, text: &str) {
    if label.text() != text {
        label.set_text(text);
    }
}

/// An icon button with its name as accessible name and tooltip.
pub fn icon_button(icon: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    button.set_tooltip_text(Some(name));
    set_name(&button, name);
    button
}

/// The accessible name; the widget name lets the tests of this crate find it.
pub fn set_name(widget: &impl IsA<gtk::Accessible>, name: &str) {
    let Some(widget) = widget.dynamic_cast_ref::<gtk::Widget>() else {
        return;
    };
    if widget.widget_name() != name {
        widget.set_widget_name(name);
        widget.update_property(&[gtk::accessible::Property::Label(name)]);
    }
}

pub fn image(icon: Icon) -> gtk::Image {
    let image = gtk::Image::new();
    image.set_accessible_role(gtk::AccessibleRole::Presentation);
    set_icon(&image, icon);
    image
}
pub fn set_icon(image: &gtk::Image, icon: Icon) {
    if image.icon_name().as_deref() != Some(icon.name()) {
        image.set_icon_name(Some(icon.name()));
        image.set_css_classes(&[icon.style()]);
    }
}

/// The text comes from a host, so it is never markup.
pub fn row() -> adw::ActionRow {
    adw::ActionRow::builder()
        .use_markup(false)
        .title_lines(0)
        .subtitle_lines(0)
        .build()
}
pub fn set_row(row: &adw::ActionRow, title: &str, subtitle: &str) {
    if row.title() != title {
        row.set_title(title);
    }
    if row.subtitle().unwrap_or_default() != subtitle {
        row.set_subtitle(subtitle);
    }
}
/// The mark of a row that opens something.
pub fn next() -> gtk::Image {
    let next = gtk::Image::from_icon_name("veranda-next-symbolic");
    next.set_accessible_role(gtk::AccessibleRole::Presentation);
    next
}
pub fn entry_row() -> adw::EntryRow {
    adw::EntryRow::builder().use_markup(false).build()
}
pub fn combo_row() -> adw::ComboRow {
    adw::ComboRow::builder()
        .use_markup(false)
        .title("New value")
        .build()
}
pub fn boxed() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build()
}
pub fn text(class: &str) -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .css_classes([class])
        .build()
}
pub fn quiet_text(said: &str) -> gtk::Label {
    let label = text("dim-label");
    label.set_text(said);
    label
}
pub fn heading(class: &str) -> gtk::Label {
    let label = text(class);
    label.set_accessible_role(gtk::AccessibleRole::Heading);
    label
}
/// The title of a section, and the returned line that says what it is about.
pub fn page_head(page: &gtk::Box, title: &str) -> gtk::Label {
    let head = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let heading = heading("title-1");
    heading.set_text(title);
    let about = quiet_text("");
    head.append(&heading);
    head.append(&about);
    page.append(&head);
    about
}
pub fn expander(title: &str) -> adw::ExpanderRow {
    adw::ExpanderRow::builder()
        .use_markup(false)
        .title(title)
        .build()
}
pub fn banner() -> adw::Banner {
    adw::Banner::builder().use_markup(false).build()
}
/// A toast cuts its title off, so the text is a label of its own.
pub fn toast(text: &str) -> adw::Toast {
    let label = gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .build();
    adw::Toast::builder().custom_title(&label).build()
}

/// A time of a host on the clock of this computer. It is not counted from now, which would need
/// a timer.
pub fn moment(raw: &str) -> String {
    on_this_clock(raw, "%H:%M")
}
pub fn unix_moment(seconds: i64) -> String {
    let time = glib::DateTime::from_unix_utc(seconds).and_then(|time| time.format_iso8601());
    time.map_or_else(|_| "at an unknown time".into(), |time| moment(&time))
}
/// The same with seconds, where two reads in a minute differ.
pub fn exact_moment(raw: &str) -> String {
    on_this_clock(raw, "%H:%M:%S")
}
fn on_this_clock(raw: &str, clock: &str) -> String {
    let local = glib::DateTime::from_iso8601(raw, Some(&glib::TimeZone::utc()))
        .and_then(|time| time.to_local());
    let (Ok(time), Ok(now)) = (local, glib::DateTime::now_local()) else {
        return raw.into();
    };
    let day = if time.ymd() == now.ymd() {
        "today"
    } else {
        "%Y-%m-%d"
    };
    let text = time.format(&format!("{day} {clock}"));
    text.map_or_else(|_| raw.into(), Into::into)
}

/// The time of day that much later.
pub fn clock(later: std::time::Duration) -> String {
    let time = glib::DateTime::now_local()
        .and_then(|now| now.add_seconds(later.as_secs_f64()))
        .and_then(|time| time.format("%H:%M"));
    time.map_or_else(|_| "unknown".into(), Into::into)
}

/// A titled list whose rows survive a refresh.
pub struct Group<K, W> {
    pub root: gtk::Box,
    pub list: gtk::ListBox,
    count: gtk::Label,
    pub rows: RefCell<Rows<K, W>>,
}
impl<K: PartialEq, W: Row> Group<K, W> {
    pub fn new(title: &str) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(Some(title));
        label.add_css_class("heading");
        label.set_accessible_role(gtk::AccessibleRole::Heading);
        let count = gtk::Label::new(None);
        count.add_css_class("dim-label");
        head.append(&label);
        head.append(&count);
        let list = boxed();
        list.update_property(&[gtk::accessible::Property::Label(title)]);
        root.append(&head);
        root.append(&list);
        Self {
            root,
            list,
            count,
            rows: RefCell::default(),
        }
    }
    pub fn set_count(&self, count: usize) {
        set_text(&self.count, &count.to_string());
    }
    pub fn update(&self, keys: Vec<K>, create: impl Fn(&K) -> W) {
        self.rows.borrow_mut().update(&self.list, keys, create);
    }
}
