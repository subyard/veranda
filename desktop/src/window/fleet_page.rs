//! "Hosts and yards". Its rows lead to an object; nothing is started or stopped from here.
use super::rows::*;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::RefCell;
use std::rc::Rc;
use subyard_veranda::fleet::{Filter, Group, Page};
use subyard_veranda::navigator::NavKey;
use subyard_veranda::status::Icon;
use subyard_veranda::wording::{names, plural};
use veranda_lib::local_fleet::YardKey;

type Open = Rc<dyn Fn(NavKey)>;

/// What a row of a host stands for: a yard, or the host itself.
type Entry = Option<YardKey>;

struct EntryRow {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    problems: gtk::Label,
}
impl Row for EntryRow {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl EntryRow {
    fn new(key: NavKey, open: &Open) -> Self {
        let row = row();
        row.set_activatable(true);
        let icon = image(Icon::Unknown);
        row.add_prefix(&icon);
        let problems = gtk::Label::builder()
            .valign(gtk::Align::Center)
            .css_classes(["caption", "warning"])
            .build();
        row.add_suffix(&problems);
        row.add_suffix(&next());
        let open = open.clone();
        row.connect_activated(move |_| open(key.clone()));
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            problems,
        }
    }
    fn say(&self, icon: Icon, title: &str, text: &str, problems: usize) {
        set_icon(&self.icon, icon);
        set_row(&self.row, title, text);
        set_text(&self.problems, &plural(problems, "problem"));
        self.problems.set_visible(problems > 0);
    }
}

struct HostPart {
    root: gtk::Widget,
    label: gtk::Label,
    icon: gtk::Image,
    state: gtk::Label,
    version: gtk::Label,
    list: gtk::ListBox,
    rows: RefCell<Rows<Entry, EntryRow>>,
}
impl Row for HostPart {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl HostPart {
    fn new(connection: &Option<String>, open: &Open, folds: &Folds) -> Self {
        let label = gtk::Label::new(None);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let kind = gtk::Image::from_icon_name(match connection {
            None => "veranda-computer-symbolic",
            Some(_) => "veranda-server-symbolic",
        });
        kind.set_accessible_role(gtk::AccessibleRole::Presentation);
        let name = gtk::Box::new(Orientation::Horizontal, 8);
        name.append(&kind);
        name.append(&label);
        let host = gtk::Button::builder()
            .child(&name)
            .css_classes(["flat", "heading"])
            .halign(gtk::Align::Start)
            .build();
        let (open, key) = (open.clone(), (connection.clone(), None));
        host.connect_clicked(move |_| open(key.clone()));
        let icon = image(Icon::Unknown);
        let state = gtk::Label::new(None);
        state.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let version = gtk::Label::new(None);
        version.add_css_class("dim-label");
        version.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.set_margin_start(9);
        line.append(&icon);
        line.append(&state);
        line.append(&version);
        let head = gtk::Box::new(Orientation::Horizontal, 0);
        head.append(&host);
        head.append(&line);
        folds.stack(&head);
        let list = boxed();
        let root = gtk::Box::new(Orientation::Vertical, 8);
        root.append(&head);
        root.append(&list);
        Self {
            root: root.upcast(),
            label,
            icon,
            state,
            version,
            list,
            rows: RefCell::default(),
        }
    }
    fn set(&self, group: &Group, open: &Open) {
        set_cut_text(&self.label, &group.label);
        // The least that is seen of them; the version can give way completely.
        for (label, text, most) in [
            (&self.label, &group.label, 15),
            (&self.state, &group.state, 10),
        ] {
            label.set_width_chars(text.chars().count().min(most) as i32);
        }
        set_icon(&self.icon, group.icon);
        set_cut_text(&self.state, &group.state);
        set_cut_text(&self.version, &group.version);
        let note = group.note.iter().map(|_| None);
        let keys = note.chain(group.yards.iter().map(|yard| Some(yard.key.clone())));
        let mut rows = self.rows.borrow_mut();
        rows.update(&self.list, keys.collect(), |entry| {
            EntryRow::new((group.connection.clone(), entry.clone()), open)
        });
        let note = group.note.iter();
        let note = note.map(|(icon, title, text)| (*icon, title, text, 0));
        let yards = group.yards.iter();
        let yards = yards.map(|yard| (yard.icon, &yard.name, &yard.text, yard.problems));
        for ((_, row), (icon, title, text, problems)) in rows.iter().zip(note.chain(yards)) {
            row.say(icon, title, text, problems);
        }
        self.list
            .set_visible(group.note.is_some() || !group.yards.is_empty());
    }
}

pub struct FleetPage {
    pub root: gtk::ScrolledWindow,
    summary: gtk::Label,
    chips: gtk::Box,
    filters: [(Filter, gtk::ToggleButton); 4],
    list: gtk::Box,
    hosts: RefCell<Rows<Option<String>, HostPart>>,
    open: RefCell<Option<Open>>,
    connect: adw::ActionRow,
    folds: Folds,
}
impl FleetPage {
    pub fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 24);
        let summary = page_head(&page, names::ALL);
        let chips = gtk::Box::new(Orientation::Horizontal, 6);
        let pairs = [(); 2].map(|()| gtk::Box::new(Orientation::Horizontal, 6));
        for pair in &pairs {
            chips.append(pair);
        }
        chips.update_property(&[gtk::accessible::Property::Label("Filter yards by state")]);
        let filters = Filter::ALL.map(|filter| (filter, gtk::ToggleButton::new()));
        for (index, (_, button)) in filters.iter().enumerate() {
            button.add_css_class("chip");
            pairs[index / 2].append(button);
        }
        for (_, button) in &filters[1..] {
            button.set_group(Some(&filters[0].1));
        }
        filters[0].1.set_active(true);
        let list = gtk::Box::new(Orientation::Vertical, 24);
        let connect = row();
        connect.set_title(&format!("{}…", names::CONNECT));
        connect.set_activatable(true);
        let plus = gtk::Image::from_icon_name("veranda-add-symbolic");
        plus.set_accessible_role(gtk::AccessibleRole::Presentation);
        connect.add_prefix(&plus);
        let more = boxed();
        more.append(&connect);
        page.append(&chips);
        page.append(&list);
        page.append(&more);
        let root = super::clamped(&page);
        root.set_visible(false);
        Self {
            root,
            summary,
            chips,
            filters,
            list,
            hosts: RefCell::default(),
            open: RefCell::new(None),
            connect,
            folds: Folds::default(),
        }
    }

    /// A window without room for them has two filters in a line.
    pub fn fold_filters(&self, point: &adw::Breakpoint) {
        let vertical = Orientation::Vertical.to_value();
        point.add_setter(&self.chips, "orientation", Some(&vertical));
    }
    /// A narrow window has the state of a host below its name.
    pub fn fold(&self, point: &adw::Breakpoint) {
        self.folds.follow(point);
    }

    pub fn connect(
        &self,
        open: impl Fn(NavKey) + 'static,
        connect: impl Fn() + 'static,
        filter: impl Fn() + Clone + 'static,
    ) {
        *self.open.borrow_mut() = Some(Rc::new(open));
        self.connect.connect_activated(move |_| connect());
        for (_, button) in &self.filters {
            let filter = filter.clone();
            button.connect_toggled(move |button| {
                if button.is_active() {
                    filter();
                }
            });
        }
    }

    pub fn filter(&self) -> Filter {
        let active = self.filters.iter().find(|(_, button)| button.is_active());
        active.map_or_else(Filter::default, |(filter, _)| *filter)
    }

    /// `trusts` tells that a server can be connected now.
    pub fn render(&self, page: &Page, trusts: bool) {
        let open = self.open.borrow();
        let Some(open) = &*open else {
            return;
        };
        set_text(&self.summary, &page.summary);
        self.chips.set_visible(!page.counts.is_empty());
        for ((filter, count), (_, button)) in page.counts.iter().zip(&self.filters) {
            let label = format!("{} {count}", filter.label());
            if button.label().as_deref() != Some(&label) {
                button.set_label(&label);
            }
        }
        let mut hosts = self.hosts.borrow_mut();
        let keys = page.groups.iter().map(|group| group.connection.clone());
        hosts.update(&self.list, keys.collect(), |key| {
            HostPart::new(key, open, &self.folds)
        });
        for ((_, host), group) in hosts.iter().zip(&page.groups) {
            host.set(group, open);
        }
        self.connect.set_sensitive(trusts);
    }
}
