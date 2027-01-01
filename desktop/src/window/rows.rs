//! Rows that keep their widgets, and so their focus and accessible objects, while
//! the data behind them changes.
use super::action::{Action, Sender};
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::sections::Gate;
use subyard_veranda::status::Icon;
pub use veranda_lib::words::visible;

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
    let name = cut_name(button);
    let text = gate.reason.as_deref().or(name.as_deref());
    set_tooltip(button, text);
}

// What the window draws comes through these functions, which make each hidden character of a host
// visible. The data behind them stays as it was received.

/// Whether it is another one now.
pub fn set_tooltip(widget: &impl IsA<gtk::Widget>, text: Option<&str>) -> bool {
    let text = text.map(visible);
    let new = widget.tooltip_text().as_deref() != text.as_deref();
    if new {
        widget.set_tooltip_text(text.as_deref());
    }
    new
}
/// What assistive tools read after the name.
pub fn describe(widget: &impl IsA<gtk::Accessible>, text: &str) {
    widget.update_property(&[gtk::accessible::Property::Description(&visible(text))]);
}
/// The items of a row with a choice.
pub fn choices<'a>(names: impl Iterator<Item = &'a str>) -> gtk::StringList {
    let list = gtk::StringList::new(&[]);
    names.for_each(|name| list.append(&visible(name)));
    list
}
/// The text of a field. If it has a hidden character, the field shows it with signs and cannot be
/// edited, so nobody saves the signs.
pub fn fill(field: &impl IsA<gtk::Editable>, text: &str) {
    let drawn = visible(text);
    if field.text() != *drawn {
        field.set_text(&drawn);
    }
    field.set_editable(drawn == text);
}

/// Writes a label only when its text differs, so an unchanged row stays silent.
pub fn set_text(label: &gtk::Label, text: &str) {
    let text = visible(text);
    if label.text() != *text {
        label.set_text(&text);
    }
}

/// The same for a label that may be cut: the tooltip has all of it, as assistive tools do.
pub fn set_cut_text(label: &gtk::Label, text: &str) {
    set_text(label, text);
    set_tooltip(label, Some(text));
}

/// Parts of rows, which come and go, that lie differently in a narrow window.
#[derive(Clone, Default)]
pub struct Folds(Rc<(Cell<bool>, RefCell<Vec<Part>>)>);
/// Places a part for a narrow window or a wide one; false once the part is gone.
type Part = Box<dyn Fn(bool) -> bool>;
impl Folds {
    pub fn follow(&self, point: &adw::Breakpoint) {
        let turn = |narrow| {
            let folds = self.clone();
            move |_: &adw::Breakpoint| {
                folds.0 .0.set(narrow);
                folds.0 .1.borrow_mut().retain(|place| place(narrow));
            }
        };
        point.connect_apply(turn(true));
        point.connect_unapply(turn(false));
    }
    pub fn add(&self, place: impl Fn(bool) -> bool + 'static) {
        place(self.0 .0.get());
        self.0 .1.borrow_mut().push(Box::new(place));
    }
    /// The children of this box are below each other in a narrow window.
    pub fn stack(&self, part: &gtk::Box) {
        let part = part.downgrade();
        self.add(move |narrow| {
            let part = part.upgrade();
            if let Some(part) = &part {
                part.set_orientation(match narrow {
                    true => gtk::Orientation::Vertical,
                    false => gtk::Orientation::Horizontal,
                });
            }
            part.is_some()
        });
    }
}

/// An icon button with its name as accessible name and tooltip.
pub fn icon_button(icon: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    set_tooltip(&button, Some(name));
    set_name(&button, name);
    button
}

/// The accessible name; the widget name lets the tests of this crate find it.
pub fn set_name(widget: &impl IsA<gtk::Accessible>, name: &str) {
    let Some(widget) = widget.dynamic_cast_ref::<gtk::Widget>() else {
        return;
    };
    let name = visible(name);
    if widget.widget_name() != *name {
        widget.set_widget_name(&name);
        widget.update_property(&[gtk::accessible::Property::Label(&name)]);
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
    let (title, subtitle) = (visible(title), visible(subtitle));
    if row.title() != *title {
        row.set_title(&title);
    }
    if row.subtitle().unwrap_or_default() != *subtitle {
        row.set_subtitle(&subtitle);
    }
}
/// The most letters of a button that names something of a host.
const NAMED: usize = 28;
/// A name of so many letters is never cut, however narrow the window is.
const SHORT: usize = 18;
/// Names a button after something of a host, whose name can be long: a part of it is seen, and the
/// tooltip and assistive tools have all of it.
pub fn name_button(button: &gtk::Button, text: &str) {
    let text = &*visible(text);
    let label = button.child().and_downcast::<gtk::Label>();
    let label = label
        .filter(|label| label.max_width_chars() == NAMED as i32)
        .unwrap_or_else(|| {
            let label = gtk::Label::builder().max_width_chars(NAMED as i32).build();
            button.set_child(Some(&label));
            label
        });
    if label.text() != text {
        label.set_ellipsize(match text.chars().count() <= SHORT {
            true => gtk::pango::EllipsizeMode::None,
            false => gtk::pango::EllipsizeMode::Middle,
        });
        label.set_text(text);
        set_name(button, text);
        button.set_tooltip_text(cut_name(button).as_deref());
    }
}
/// What the tooltip of a button says that does not show its whole name.
fn cut_name(button: &gtk::Button) -> Option<glib::GString> {
    let label = button.child().and_downcast::<gtk::Label>();
    let cut = label.is_some_and(|label| {
        label.max_width_chars() == NAMED as i32 && label.text().chars().count() > NAMED
    });
    (cut || button.icon_name().is_some()).then(|| button.widget_name())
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
/// Sends the action of each choice in a row after the row is done with it: what follows can replace
/// the items, and the row does not survive that in the middle of its own work. The action is made
/// at once, because the page can be written again before it is sent. It is none when it is not the
/// user who chooses.
pub fn on_choice(
    row: &adw::ComboRow,
    sender: &Sender,
    action: impl Fn() -> Option<Action> + 'static,
) {
    let sender = sender.clone();
    row.connect_selected_notify(move |_| {
        if let Some(action) = action() {
            let sender = sender.clone();
            glib::idle_add_local_once(move || sender.send(action));
        }
    });
}
/// The first part of a widget that is asked for.
pub fn find(root: &gtk::Widget, wanted: &impl Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    if wanted(root) {
        return Some(root.clone());
    }
    let mut child = root.first_child();
    while let Some(part) = child {
        if let Some(found) = find(&part, wanted) {
            return Some(found);
        }
        child = part.next_sibling();
    }
    None
}
/// The text of a row is a box of its own, in which the title comes first.
pub fn title_box(row: &adw::ActionRow) -> Option<gtk::Box> {
    let titles = |part: &gtk::Widget| part.is::<gtk::Box>() && part.has_css_class("title");
    find(row.upcast_ref(), &titles).and_downcast()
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
/// A page that says one thing. Its text is markup in libadwaita, so only `set_status` writes it.
pub fn status_page(child: &impl IsA<gtk::Widget>) -> adw::StatusPage {
    adw::StatusPage::builder()
        .child(child)
        .vexpand(true)
        .build()
}
pub fn set_status(page: &adw::StatusPage, icon: Icon, title: &str, text: &str) {
    if page.icon_name().as_deref() != Some(icon.name()) {
        page.set_icon_name(Some(icon.name()));
    }
    let title = visible(title);
    if page.title() != *title {
        page.set_title(&title);
    }
    let text = glib::markup_escape_text(&visible(text));
    if page.description().as_deref() != Some(&*text) {
        page.set_description(Some(&text));
    }
}
pub fn banner() -> adw::Banner {
    let banner = adw::Banner::builder().use_markup(false).build();
    reveal(&banner, false);
    banner
}
pub fn set_banner(banner: &adw::Banner, text: &str) {
    banner.set_title(&visible(text));
}
/// A banner that is only folded away still tells assistive tools its text.
pub fn reveal(banner: &adw::Banner, shown: bool) {
    banner.set_visible(shown);
    banner.set_revealed(shown);
}
/// A toast cuts its title off, so the text is a label of its own.
pub fn toast(text: &str) -> adw::Toast {
    let label = gtk::Label::builder()
        .label(&*visible(text))
        .wrap(text.chars().count() > 26)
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
    on_this_day(raw, &format!("today {clock}"), &format!("%Y-%m-%d {clock}"))
}
/// "at 10:42", for the state of what was read then.
pub fn seen_at(raw: &str) -> String {
    on_this_day(raw, "at %H:%M", "on %Y-%m-%d at %H:%M")
}
fn on_this_day(raw: &str, today: &str, earlier: &str) -> String {
    let local = glib::DateTime::from_iso8601(raw, Some(&glib::TimeZone::utc()))
        .and_then(|time| time.to_local());
    let (Ok(time), Ok(now)) = (local, glib::DateTime::now_local()) else {
        return raw.into();
    };
    let text = time.format(if time.ymd() == now.ymd() {
        today
    } else {
        earlier
    });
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
    /// The line of the title, for a button at its end.
    pub head: gtk::Box,
    pub list: gtk::ListBox,
    count: gtk::Label,
    pub rows: RefCell<Rows<K, W>>,
}
impl<K: PartialEq, W: Row> Group<K, W> {
    pub fn new(title: &str) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = heading("heading");
        label.set_text(title);
        // A button beside it leaves room enough, which a text that wraps does not ask for.
        label.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
        let count = gtk::Label::new(None);
        count.add_css_class("dim-label");
        count.set_xalign(0.0);
        count.set_hexpand(true);
        head.append(&label);
        head.append(&count);
        let list = boxed();
        list.update_property(&[gtk::accessible::Property::Label(title)]);
        root.append(&head);
        root.append(&list);
        Self {
            root,
            head,
            list,
            count,
            rows: RefCell::default(),
        }
    }
    /// The list, or the sentence in its place.
    pub fn show(&self, empty: &gtk::Label) {
        let filled = self.rows.borrow().iter().next().is_some();
        self.list.set_visible(filled);
        empty.set_visible(!filled);
    }
    pub fn set_count(&self, count: usize) {
        set_text(&self.count, &count.to_string());
    }
    pub fn update(&self, keys: Vec<K>, create: impl Fn(&K) -> W) {
        self.rows.borrow_mut().update(&self.list, keys, create);
    }
}

/// A row that says one thing and does nothing.
pub struct Line {
    root: gtk::Widget,
    pub row: adw::ActionRow,
    icon: gtk::Image,
}
impl Row for Line {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl Line {
    pub fn new() -> Self {
        let row = row();
        Self {
            root: row.clone().upcast(),
            row,
            icon: image(Icon::Info),
        }
    }
    /// Without an icon the row makes no judgement.
    pub fn set(&self, icon: Option<Icon>, title: &str, detail: &str) {
        self.icon.set_visible(icon.is_some());
        if let Some(icon) = icon {
            // A hidden one would still take its room.
            if self.icon.parent().is_none() {
                self.row.add_prefix(&self.icon);
            }
            set_icon(&self.icon, icon);
        }
        set_row(&self.row, title, detail);
    }
}
impl<K: PartialEq> Group<K, Line> {
    /// Shows these lines, each under its key.
    pub fn say(&self, lines: Vec<(K, Option<Icon>, String, String)>) {
        let (keys, texts): (Vec<_>, Vec<_>) = lines
            .into_iter()
            .map(|(key, icon, title, detail)| (key, (icon, title, detail)))
            .unzip();
        self.update(keys, |_| Line::new());
        for ((_, line), (icon, title, detail)) in self.rows.borrow().iter().zip(&texts) {
            line.set(*icon, title, detail);
        }
    }
}

/// The rows inside of an expander.
struct Inside<'a>(&'a adw::ExpanderRow);
impl Parent for Inside<'_> {
    fn place(&self, child: &gtk::Widget, _index: usize, _previous: Option<&gtk::Widget>) {
        self.0.add_row(child);
    }
    fn take(&self, child: &gtk::Widget) {
        self.0.remove(child);
    }
}

/// Names and values that are folded away.
pub struct Facts {
    pub root: gtk::ListBox,
    rows: RefCell<Rows<String, Line>>,
    expander: adw::ExpanderRow,
}
impl Facts {
    pub fn new(title: &str) -> Self {
        let expander = expander(title);
        let root = boxed();
        root.append(&expander);
        Self {
            root,
            rows: RefCell::default(),
            expander,
        }
    }
    pub fn set(&self, facts: &[(String, String)]) {
        let mut rows = self.rows.borrow_mut();
        let keys: Vec<_> = facts.iter().map(|(label, _)| label.clone()).collect();
        // An expander only appends, so another list of facts starts anew.
        if !rows.iter().map(|(key, _)| key).eq(&keys) {
            rows.update(&Inside(&self.expander), vec![], |_| unreachable!());
        }
        rows.update(&Inside(&self.expander), keys, |_| {
            let line = Line::new();
            line.row.add_css_class("property");
            line.row.set_subtitle_selectable(true);
            line
        });
        for ((_, line), (label, value)) in rows.iter().zip(facts) {
            line.set(None, label, value);
        }
        self.root.set_visible(!facts.is_empty());
    }
}
