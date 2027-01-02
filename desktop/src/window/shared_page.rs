//! "Shared settings": the settings of all hosts side by side, one setting, and the hosts. It asks
//! for everything through [`Press`]; the window decides whether it is done.
use super::popup::Popup;
use super::rows::*;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::shared::page::{
    self as model, Button, Filter, HostRow, Line as HostLine, Moment, Press, Removal, Table,
    TableCell, TableRow, View, COLUMNS, NAMED,
};
use subyard_veranda::shared::SharedHosts;
use subyard_veranda::status::Icon;
use subyard_veranda::wording::names;
use veranda_lib::shared::state::HostKey;

/// The room of a value beside the title.
const COLUMN: i32 = 128;
/// So many glyphs fit in a line of the narrowest window.
const GLYPHS: usize = 10;

type Send = Rc<RefCell<Option<Rc<dyn Fn(Press)>>>>;
fn press(send: &Send, press: Press) {
    let send = send.borrow().clone();
    if let Some(send) = send {
        send(press);
    }
}

/// A button whose press can change while it stays where it is.
struct Control {
    root: gtk::Widget,
    button: gtk::Button,
    press: Rc<RefCell<Option<Press>>>,
}
impl Row for Control {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl Control {
    fn new(send: &Send) -> Self {
        let button = gtk::Button::builder().valign(gtk::Align::Center).build();
        let asked = Rc::new(RefCell::new(None::<Press>));
        let (send, wanted) = (send.clone(), asked.clone());
        button.connect_clicked(move |_| {
            let wanted = wanted.borrow().clone();
            if let Some(wanted) = wanted {
                press(&send, wanted);
            }
        });
        Self {
            root: button.clone().upcast(),
            button,
            press: asked,
        }
    }
    fn set(&self, new: &Button) {
        if self.button.label().as_deref() != Some(new.label) {
            self.button.set_label(new.label);
        }
        set_name(&self.button, &new.name);
        self.button.set_sensitive(new.open);
        set_tooltip(&self.button, new.reason.as_deref());
        match new.suggested {
            true => self.button.add_css_class("suggested-action"),
            false => self.button.remove_css_class("suggested-action"),
        }
        *self.press.borrow_mut() = Some(new.press.clone());
    }
}

fn cut(class: &str) -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes([class])
        .build()
}

/// What one host has, in a column of the table.
struct Column {
    root: gtk::Box,
    value: gtk::Label,
    icon: gtk::Image,
    state: gtk::Label,
}
impl Column {
    fn new() -> Self {
        let value = cut("shared-value");
        let icon = image(Icon::Unknown);
        let state = cut("caption");
        let line = gtk::Box::new(Orientation::Horizontal, 6);
        line.append(&icon);
        line.append(&state);
        let root = gtk::Box::new(Orientation::Vertical, 2);
        root.set_width_request(COLUMN);
        // The state inside fills the column, and the column stays under its head.
        root.set_hexpand(false);
        root.set_valign(gtk::Align::Center);
        root.append(&value);
        root.append(&line);
        value.set_max_width_chars(1);
        state.set_max_width_chars(1);
        state.set_hexpand(true);
        Self {
            root,
            value,
            icon,
            state,
        }
    }
    fn set(&self, cell: &TableCell) {
        set_cut_text(&self.value, &cell.value);
        set_cut_text(&self.state, &cell.state);
        set_icon(&self.icon, cell.icon);
        match cell.old {
            true => self.value.add_css_class("dim-label"),
            false => self.value.remove_css_class("dim-label"),
        }
    }
}

/// A setting in the table. It is made for a number of hosts.
struct SettingLine {
    root: gtk::Widget,
    row: gtk::ListBoxRow,
    icon: gtk::Image,
    title: gtk::Label,
    text: gtk::Label,
    columns: Vec<Column>,
    /// Each host as a glyph, with its name where there is room for it.
    glyphs: Vec<(gtk::Image, Option<gtk::Label>)>,
    /// What the row was filled with last. Hundreds of parts are not compared one by one.
    filled: Rc<RefCell<Option<TableRow>>>,
}
impl Row for SettingLine {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl SettingLine {
    fn new(hosts: usize, folds: &Folds) -> Self {
        let icon = image(Icon::Unknown);
        let (title, about) = (text("shared-title"), text("caption"));
        about.add_css_class("dim-label");
        let texts = gtk::Box::new(Orientation::Vertical, 2);
        texts.set_hexpand(true);
        texts.set_valign(gtk::Align::Center);
        texts.append(&title);
        texts.append(&about);
        let line = gtk::Box::new(Orientation::Horizontal, 12);
        line.add_css_class("shared-line");
        line.append(&icon);
        line.append(&texts);
        let columns: Vec<_> = (0..if hosts <= COLUMNS { hosts } else { 0 })
            .map(|_| Column::new())
            .collect();
        for column in &columns {
            line.append(&column.root);
        }
        let grid = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(6)
            .margin_top(6)
            .build();
        let filled = Rc::new(RefCell::new(None::<TableRow>));
        let glyphs = (0..hosts).map(|place| {
            let glyph = image(Icon::Unknown);
            let name = (hosts > COLUMNS && hosts <= NAMED).then(|| cut("caption"));
            let part = gtk::Box::new(Orientation::Horizontal, 4);
            part.append(&glyph);
            if let Some(name) = &name {
                name.set_max_width_chars(16);
                part.set_margin_end(8);
                part.append(name);
            }
            // Asked for when the pointer is there: GTK searches the whole window again for each
            // tooltip that is set, and a new answer changes hundreds of them.
            part.set_has_tooltip(true);
            let row = filled.clone();
            part.connect_query_tooltip(move |_, _, _, _, tooltip| {
                let row = row.borrow();
                let cell = row.as_ref().and_then(|row| row.cells.get(place));
                let said = cell.map(|cell| format!("{}: {}", cell.host, cell.state));
                tooltip.set_text(said.as_deref().map(visible).as_deref());
                said.is_some()
            });
            grid.attach(
                &part,
                (place % GLYPHS) as i32,
                (place / GLYPHS) as i32,
                1,
                1,
            );
            (glyph, name)
        });
        let glyphs: Vec<_> = glyphs.collect();
        texts.append(&grid);
        line.append(&next());
        let row = gtk::ListBoxRow::builder().child(&line).build();
        // A narrow window has no room for columns and names.
        let wide: Vec<_> = columns
            .iter()
            .map(|column| column.root.downgrade())
            .collect();
        let named: Vec<_> = glyphs
            .iter()
            .filter_map(|(_, name)| Some(name.as_ref()?.downgrade()))
            .collect();
        let grid = grid.downgrade();
        let columned = !columns.is_empty();
        folds.add(move |narrow| {
            let Some(grid) = grid.upgrade() else {
                return false;
            };
            grid.set_visible(narrow || !columned);
            wide.iter()
                .filter_map(|part| part.upgrade())
                .for_each(|part| part.set_visible(!narrow));
            named
                .iter()
                .filter_map(|part| part.upgrade())
                .for_each(|part| part.set_visible(!narrow));
            true
        });
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            title,
            text: about,
            columns,
            glyphs,
            filled,
        }
    }
    fn set(&self, new: &TableRow) {
        if self.filled.borrow().as_ref() == Some(new) {
            return;
        }
        set_icon(&self.icon, new.icon);
        set_text(&self.title, &new.title);
        set_text(&self.text, &new.text);
        set_name(&self.row, &new.title);
        for (column, cell) in self.columns.iter().zip(&new.cells) {
            column.set(cell);
        }
        for ((glyph, name), cell) in self.glyphs.iter().zip(&new.cells) {
            set_icon(glyph, cell.icon);
            if let Some(name) = name {
                set_text(name, &cell.host);
            }
        }
        // The glyphs have no text of their own.
        let hosts = new
            .cells
            .iter()
            .map(|cell| format!("{}: {}, {}", cell.host, cell.value, cell.state));
        let said = std::iter::once(new.text.clone())
            .chain(hosts)
            .collect::<Vec<_>>()
            .join("\n");
        describe(&self.row, &said);
        *self.filled.borrow_mut() = Some(new.clone());
    }
}

struct Yard {
    root: gtk::Widget,
    name: gtk::Label,
    text: gtk::Label,
}
impl Row for Yard {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl Yard {
    fn new() -> Self {
        let (name, about) = (text("shared-title"), text("caption"));
        about.add_css_class("dim-label");
        about.set_selectable(true);
        let root = gtk::Box::new(Orientation::Vertical, 2);
        root.add_css_class("shared-yard");
        root.append(&name);
        root.append(&about);
        Self {
            root: root.upcast(),
            name,
            text: about,
        }
    }
}

/// One host of a setting: what it has, what that means, and what can be asked of it.
struct HostPart {
    root: gtk::Widget,
    fold: gtk::ToggleButton,
    icon: gtk::Image,
    name: gtk::Label,
    text: gtk::Label,
    value: gtk::Label,
    state: gtk::Label,
    actions: gtk::Box,
    buttons: RefCell<Rows<usize, Control>>,
    inside: gtk::Box,
    yards: RefCell<Rows<String, Yard>>,
}
impl Row for HostPart {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl HostPart {
    fn new(folds: &Folds) -> Self {
        let fold = gtk::ToggleButton::builder()
            .icon_name("veranda-next-symbolic")
            .valign(gtk::Align::Start)
            .css_classes(["flat"])
            .build();
        let name = text("heading");
        let about = text("caption");
        about.add_css_class("dim-label");
        let texts = gtk::Box::new(Orientation::Vertical, 2);
        texts.set_hexpand(true);
        texts.append(&name);
        texts.append(&about);
        let value = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(20)
            .css_classes(["shared-value"])
            .build();
        let icon = image(Icon::Unknown);
        let state = gtk::Label::builder().xalign(0.0).build();
        let has = gtk::Box::new(Orientation::Horizontal, 6);
        has.set_valign(gtk::Align::Start);
        for part in [
            value.upcast_ref::<gtk::Widget>(),
            icon.upcast_ref(),
            state.upcast_ref(),
        ] {
            has.append(part);
        }
        let head = gtk::Box::new(Orientation::Horizontal, 12);
        head.set_hexpand(true);
        head.append(&texts);
        head.append(&has);
        let actions = gtk::Box::new(Orientation::Horizontal, 8);
        actions.set_halign(gtk::Align::End);
        let inside = gtk::Box::new(Orientation::Vertical, 8);
        inside.set_visible(false);
        let body = gtk::Box::new(Orientation::Vertical, 10);
        body.set_hexpand(true);
        for part in [&head, &actions, &inside] {
            body.append(part);
        }
        let line = gtk::Box::new(Orientation::Horizontal, 6);
        line.add_css_class("shared-line");
        line.append(&fold);
        line.append(&body);
        let part = inside.downgrade();
        fold.connect_toggled(move |fold| {
            let open = fold.is_active();
            fold.set_icon_name(match open {
                true => "veranda-open-symbolic",
                false => "veranda-next-symbolic",
            });
            fold.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
            if let Some(part) = part.upgrade() {
                part.set_visible(open);
            }
        });
        folds.stack(&head);
        folds.stack(&actions);
        let (has, buttons) = (has.downgrade(), actions.downgrade());
        let label = state.downgrade();
        folds.add(move |narrow| {
            let align = |start| {
                if start {
                    gtk::Align::Start
                } else {
                    gtk::Align::End
                }
            };
            // Beside the texts it would wrap at once, whatever room there is.
            if let Some(label) = label.upgrade() {
                label.set_wrap(narrow);
            }
            if let Some(buttons) = buttons.upgrade() {
                buttons.set_halign(if narrow {
                    gtk::Align::Fill
                } else {
                    gtk::Align::End
                });
            }
            has.upgrade()
                .map(|has| has.set_halign(align(narrow)))
                .is_some()
        });
        let row = gtk::ListBoxRow::builder()
            .child(&line)
            .activatable(false)
            .focusable(false)
            .build();
        Self {
            root: row.upcast(),
            fold,
            icon,
            name,
            text: about,
            value,
            state,
            actions,
            buttons: RefCell::default(),
            inside,
            yards: RefCell::default(),
        }
    }
    fn set(&self, new: &HostRow, send: &Send) {
        set_text(&self.name, &new.name);
        set_text(&self.text, &new.lines.join("\n"));
        set_icon(&self.icon, new.icon);
        set_text(&self.state, new.state);
        set_cut_text(&self.value, &new.value);
        // It is cut only if it is long, whatever stands beside it.
        let room = new.value.chars().count().min(12) as i32;
        self.value.set_width_chars(room);
        match new.old {
            true => self.value.add_css_class("dim-label"),
            false => self.value.remove_css_class("dim-label"),
        }
        let mut buttons = self.buttons.borrow_mut();
        buttons.update(&self.actions, (0..new.buttons.len()).collect(), |_| {
            Control::new(send)
        });
        for ((_, control), button) in buttons.iter().zip(&new.buttons) {
            control.set(button);
        }
        self.actions.set_visible(!new.buttons.is_empty());
        let mut yards = self.yards.borrow_mut();
        let keys = new.yards.iter().map(|(name, _)| name.clone());
        yards.update(&self.inside, keys.collect(), |_| Yard::new());
        for ((_, yard), (name, about)) in yards.iter().zip(&new.yards) {
            set_text(&yard.name, name);
            set_text(&yard.text, about);
        }
        let name = format!("Yards of {}", new.name);
        set_name(&self.fold, &name);
        set_tooltip(&self.fold, Some(&name));
        // The names of the hosts line up.
        self.fold
            .set_opacity(if new.yards.is_empty() { 0.0 } else { 1.0 });
        self.fold.set_sensitive(!new.yards.is_empty());
    }
}

/// A row that leads to a host, or has a button to connect it.
struct Leading {
    root: gtk::Widget,
    row: adw::ActionRow,
    icon: gtk::Image,
    next: gtk::Image,
    connect: Control,
}
impl Row for Leading {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl Leading {
    fn new(key: &HostKey, send: &Send) -> Self {
        let row = row();
        let icon = image(Icon::Unknown);
        row.add_prefix(&icon);
        let connect = Control::new(send);
        row.add_suffix(&connect.root);
        let next = next();
        row.add_suffix(&next);
        let (send, key) = (send.clone(), key.clone());
        row.connect_activated(move |_| press(&send, Press::Repository(key.clone())));
        Self {
            root: row.clone().upcast(),
            row,
            icon,
            next,
            connect,
        }
    }
    fn set(&self, new: &HostLine) {
        set_icon(&self.icon, new.icon);
        set_row(&self.row, &new.name, &new.text);
        self.row.set_activatable(new.opens);
        self.next.set_visible(new.opens);
        self.connect.root.set_visible(new.connect.is_some());
        if let Some(connect) = &new.connect {
            self.connect.set(connect);
        }
    }
}

/// What the page was filled with last; the same needs no second look at every host.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Filled {
    changes: u64,
    view: View,
    filter: Filter,
    now: Moment,
}

/// The table.
struct Settings {
    root: gtk::ScrolledWindow,
    about: gtk::Label,
    chips: gtk::Box,
    filters: [(Filter, gtk::ToggleButton); 3],
    head: gtk::ListBoxRow,
    names: Vec<gtk::Label>,
    list: gtk::ListBox,
    empty: gtk::Label,
    apart: adw::ActionRow,
    connect: Control,
    apart_list: gtk::ListBox,
    /// The settings in the order of the list.
    shown: Rc<RefCell<Vec<String>>>,
    /// The rows, and for how many hosts they are.
    rows: RefCell<(usize, Rows<String, SettingLine>)>,
}
impl Settings {
    fn new(send: &Send, folds: &Folds) -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let about = page_head(&page, names::SHARED);
        let chips = gtk::Box::new(Orientation::Horizontal, 6);
        chips.update_property(&[gtk::accessible::Property::Label("Filter settings")]);
        let pair = gtk::Box::new(Orientation::Horizontal, 6);
        chips.append(&pair);
        // A narrow window has the last one in a line of its own.
        folds.stack(&chips);
        let filters = Filter::EACH.map(|filter| (filter, gtk::ToggleButton::new()));
        for (index, (_, button)) in filters.iter().enumerate() {
            button.add_css_class("chip");
            if index < 2 { &pair } else { &chips }.append(button);
            button.set_halign(gtk::Align::Start);
            if index > 0 {
                button.set_group(Some(&filters[0].1));
            }
        }
        filters[0].1.set_active(true);
        let line = gtk::Box::new(Orientation::Horizontal, 12);
        line.add_css_class("shared-line");
        let label = cut("caption");
        label.add_css_class("dim-label");
        label.set_text("Setting");
        label.set_hexpand(true);
        label.set_margin_start(28);
        line.append(&label);
        let names = (0..COLUMNS).map(|_| {
            let name = cut("caption");
            name.add_css_class("dim-label");
            name.set_max_width_chars(1);
            name.set_width_request(COLUMN);
            line.append(&name);
            name
        });
        let names: Vec<_> = names.collect();
        let end = next();
        end.set_opacity(0.0);
        line.append(&end);
        let head = gtk::ListBoxRow::builder()
            .child(&line)
            .activatable(false)
            .focusable(false)
            .build();
        // The names of hosts are said with each row.
        let heads = boxed();
        heads.append(&head);
        heads.add_css_class("shared-head");
        heads.set_accessible_role(gtk::AccessibleRole::Presentation);
        let list = boxed();
        list.update_property(&[gtk::accessible::Property::Label(
            "Settings that can be shared",
        )]);
        let shown = Rc::new(RefCell::new(Vec::<String>::new()));
        let (to, lines) = (send.clone(), shown.clone());
        list.connect_row_activated(move |_, row| {
            let name = lines.borrow().get(row.index() as usize).cloned();
            if let Some(name) = name {
                press(&to, Press::Show(View::One(name)));
            }
        });
        let table = gtk::Box::new(Orientation::Vertical, 6);
        table.append(&heads);
        table.append(&list);
        let weak = heads.downgrade();
        folds.add(move |narrow| {
            weak.upgrade()
                .map(|part| part.set_visible(!narrow))
                .is_some()
        });
        let empty = quiet_text("");
        let apart = row();
        apart.set_activatable(true);
        apart.add_prefix(&image(Icon::Info));
        let connect = Control::new(send);
        apart.add_suffix(&connect.root);
        apart.add_suffix(&next());
        let to = send.clone();
        apart.connect_activated(move |_| press(&to, Press::Show(View::Hosts)));
        let apart_list = boxed();
        apart_list.append(&apart);
        for part in [
            chips.upcast_ref::<gtk::Widget>(),
            table.upcast_ref(),
            empty.upcast_ref(),
            apart_list.upcast_ref(),
        ] {
            page.append(part);
        }
        Self {
            root: super::clamped(&page),
            about,
            chips,
            filters,
            head,
            names,
            list,
            empty,
            apart,
            connect,
            apart_list,
            shown,
            rows: RefCell::default(),
        }
    }
    fn filter(&self) -> Filter {
        let active = self.filters.iter().find(|(_, button)| button.is_active());
        active.map_or_else(Filter::default, |(filter, _)| *filter)
    }
    fn set(&self, table: &Table, folds: &Folds) {
        set_text(&self.about, &table.about);
        for ((filter, button), count) in self.filters.iter().zip(table.counts) {
            let label = format!("{} {count}", filter.label());
            if button.label().as_deref() != Some(&label) {
                button.set_label(&label);
            }
        }
        let hosts = table.hosts.len();
        for (place, name) in self.names.iter().enumerate() {
            let host = table.hosts.get(place).filter(|_| hosts <= COLUMNS);
            name.set_visible(host.is_some());
            set_cut_text(name, host.map_or("", String::as_str));
        }
        self.head
            .set_visible(hosts <= COLUMNS && !table.rows.is_empty());
        let mut rows = self.rows.borrow_mut();
        // The rows of another number of hosts have other parts.
        if rows.0 != hosts {
            rows.1.update(&self.list, vec![], |_| unreachable!());
            rows.0 = hosts;
        }
        let keys = table.rows.iter().map(|row| row.name.clone());
        let keys: Vec<_> = keys.collect();
        *self.shown.borrow_mut() = keys.clone();
        rows.1
            .update(&self.list, keys, |_| SettingLine::new(hosts, folds));
        for ((_, line), row) in rows.1.iter().zip(&table.rows) {
            line.set(row);
        }
        self.list.set_visible(!table.rows.is_empty());
        set_text(&self.empty, table.empty.as_deref().unwrap_or_default());
        self.empty.set_visible(table.empty.is_some());
        if let Some(apart) = &table.apart {
            set_row(&self.apart, apart, &table.apart_text);
        }
        self.connect.root.set_visible(table.connect.is_some());
        if let Some(connect) = &table.connect {
            self.connect.set(connect);
        }
        self.apart_list.set_visible(table.apart.is_some());
        self.chips.set_visible(table.counts[0] > 0);
    }
}

/// One setting on all hosts.
struct Setting {
    root: gtk::ScrolledWindow,
    back: gtk::Button,
    title: gtk::Label,
    about: gtk::Label,
    shared: Line,
    remove: Control,
    hosts: Group<HostKey, HostPart>,
    apart: Group<HostKey, Leading>,
    note: gtk::Label,
}
impl Setting {
    fn new(send: &Send) -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let back = gtk::Button::builder()
            .child(
                &adw::ButtonContent::builder()
                    .icon_name("go-previous-symbolic")
                    .label(names::SHARED)
                    .build(),
            )
            .halign(gtk::Align::Start)
            .css_classes(["flat"])
            .build();
        set_name(&back, "Back to all shared settings");
        let to = send.clone();
        back.connect_clicked(move |_| press(&to, Press::Show(View::Settings)));
        page.append(&back);
        let title = heading("title-1");
        let about = quiet_text("");
        about.set_selectable(true);
        let head = gtk::Box::new(Orientation::Vertical, 6);
        head.append(&title);
        head.append(&about);
        page.append(&head);
        let shared = Line::new();
        let remove = Control::new(send);
        let actions = gtk::Box::new(Orientation::Horizontal, 0);
        actions.set_halign(gtk::Align::End);
        actions.append(&remove.root);
        let list = boxed();
        list.append(shared.root());
        let top = gtk::Box::new(Orientation::Vertical, 8);
        top.append(&list);
        top.append(&actions);
        page.append(&top);
        let hosts = Group::new("Hosts");
        page.append(&hosts.root);
        let apart = Group::new("Not connected to the shared settings");
        page.append(&apart.root);
        let note = quiet_text("");
        page.append(&note);
        Self {
            root: super::clamped(&page),
            back,
            title,
            about,
            shared,
            remove,
            hosts,
            apart,
            note,
        }
    }
    fn set(&self, one: &model::One, send: &Send, folds: &Folds) {
        set_text(&self.title, &one.title);
        set_text(&self.about, &one.about);
        self.shared.set(Some(one.icon), &one.shared, &one.verdict);
        self.remove.root.set_visible(one.remove.is_some());
        if let Some(remove) = &one.remove {
            self.remove.set(remove);
        }
        let keys = one.hosts.iter().map(|host| host.key.clone());
        self.hosts.update(keys.collect(), |_| HostPart::new(folds));
        self.hosts.set_count(one.hosts.len());
        for ((_, part), host) in self.hosts.rows.borrow().iter().zip(&one.hosts) {
            part.set(host, send);
        }
        self.hosts.root.set_visible(!one.hosts.is_empty());
        let keys = one.apart.iter().map(|host| host.key.clone());
        self.apart
            .update(keys.collect(), |key| Leading::new(key, send));
        self.apart.set_count(one.apart.len());
        for ((_, line), host) in self.apart.rows.borrow().iter().zip(&one.apart) {
            line.set(host);
        }
        self.apart.root.set_visible(!one.apart.is_empty());
        set_text(&self.note, one.note.unwrap_or_default());
        self.note.set_visible(one.note.is_some());
    }
}

/// The hosts, and where the shared settings are.
struct Hosts {
    root: gtk::ScrolledWindow,
    list: gtk::ListBox,
    rows: RefCell<Rows<HostKey, Leading>>,
    facts: Facts,
}
impl Hosts {
    fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let about = page_head(&page, "Hosts");
        about.set_text("Which hosts follow the shared settings.");
        let list = boxed();
        list.update_property(&[gtk::accessible::Property::Label("Hosts")]);
        page.append(&list);
        let facts = Facts::new("Where the shared settings are");
        page.append(&facts.root);
        Self {
            root: super::clamped(&page),
            list,
            rows: RefCell::default(),
            facts,
        }
    }
    fn set(&self, new: &model::Hosts, send: &Send) {
        let mut rows = self.rows.borrow_mut();
        let keys = new.rows.iter().map(|row| row.key.clone());
        rows.update(&self.list, keys.collect(), |key| Leading::new(key, send));
        for ((_, line), row) in rows.iter().zip(&new.rows) {
            line.set(row);
        }
        self.facts.set(&new.facts);
    }
}

/// What each host has without the shared value, before its plan.
pub struct RemovalDialog {
    pub dialog: Popup,
    title: gtk::Label,
    text: gtk::Label,
    after: Group<HostKey, Line>,
    note: super::note::Note,
    review: gtk::Button,
    /// The setting it is open for.
    name: RefCell<Option<String>>,
    asks: Rc<RefCell<Option<Press>>>,
}
impl RemovalDialog {
    fn new(send: &Send) -> Self {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        let text = quiet_text("");
        content.append(&title);
        content.append(&text);
        let after = Group::new("What each host has then");
        content.append(&after.root);
        let (dialog, note, buttons) =
            super::operation_bar::noted("Remove the shared value", &content, "dim-label");
        let review = gtk::Button::with_mnemonic("_Review plan");
        buttons.append(&review);
        let asks = Rc::new(RefCell::new(None::<Press>));
        let (to, wanted) = (send.clone(), asks.clone());
        review.connect_clicked(move |_| {
            let wanted = wanted.borrow().clone();
            if let Some(wanted) = wanted {
                press(&to, wanted);
            }
        });
        Self {
            dialog,
            title,
            text,
            after,
            note,
            review,
            name: RefCell::default(),
            asks,
        }
    }
    fn set(&self, title: &str, removal: Option<&Removal>, open: bool) {
        set_text(
            &self.title,
            &format!("Remove the shared value of “{title}”?"),
        );
        // The list stays while the hosts are read again, and nothing can be asked for.
        if let Some(removal) = removal {
            set_text(&self.text, &removal.text);
            let after = removal.after.iter();
            let after =
                after.map(|(key, name, text)| (key.clone(), None, name.clone(), text.clone()));
            self.after.say(after.collect());
            self.after.set_count(removal.after.len());
        }
        *self.asks.borrow_mut() = removal.map(|removal| removal.press.clone());
        self.review.set_sensitive(removal.is_some() && open);
        self.note.say(match removal {
            Some(_) => "",
            None => "No host can remove it now.",
        });
    }
}

pub struct SharedPage {
    pub root: gtk::Box,
    /// The sections, for the switchers of the window.
    pub stack: adw::ViewStack,
    settings: Settings,
    setting: Setting,
    hosts: Hosts,
    first: adw::StatusPage,
    start: gtk::Button,
    pub removal: RemovalDialog,
    view: RefCell<View>,
    filled: RefCell<Option<Filled>>,
    attention: Cell<bool>,
    folds: Folds,
    send: Send,
}
impl SharedPage {
    pub fn new() -> Self {
        let (send, folds) = (Send::default(), Folds::default());
        let settings = Settings::new(&send, &folds);
        let choose = gtk::Button::builder()
            .label("Set up shared settings…")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let to = send.clone();
        choose.connect_clicked(move |_| press(&to, Press::Start));
        let first = status_page(&choose);
        first.set_visible(false);
        let table = gtk::Box::new(Orientation::Vertical, 0);
        table.append(&first);
        table.append(&settings.root);
        let hosts = Hosts::new();
        let stack = adw::ViewStack::new();
        stack.set_vexpand(true);
        for (page, title, icon) in [
            (
                table.upcast_ref::<gtk::Widget>(),
                SETTINGS,
                "veranda-settings-symbolic",
            ),
            (hosts.root.upcast_ref(), HOSTS, "veranda-hosts-symbolic"),
        ] {
            stack.add_titled_with_icon(page, Some(title), title, icon);
        }
        let to = send.clone();
        let setting = Setting::new(&send);
        setting.root.set_visible(false);
        let root = gtk::Box::new(Orientation::Vertical, 0);
        root.append(&stack);
        root.append(&setting.root);
        root.set_visible(false);
        stack.connect_visible_child_name_notify(move |stack| {
            press(&to, Press::Show(section(stack)));
        });
        Self {
            root,
            stack,
            settings,
            setting,
            hosts,
            first,
            start: choose,
            removal: RemovalDialog::new(&send),
            view: RefCell::default(),
            filled: RefCell::default(),
            attention: Cell::new(false),
            folds,
            send,
        }
    }
    /// A narrow window has glyphs in place of columns, and the parts of a host below each other.
    pub fn fold(&self, point: &adw::Breakpoint) {
        self.folds.follow(point);
    }
    pub fn connect(&self, act: impl Fn(Press) + 'static, filter: impl Fn() + Clone + 'static) {
        *self.send.borrow_mut() = Some(Rc::new(act));
        for (_, button) in &self.settings.filters {
            let filter = filter.clone();
            button.connect_toggled(move |button| {
                if button.is_active() {
                    filter();
                }
            });
        }
    }
    pub fn view(&self) -> View {
        self.view.borrow().clone()
    }
    /// Returns whether it is another one. The caller renders the page.
    pub fn show(&self, view: View) -> bool {
        let old = self.view.replace(view.clone());
        if old == view {
            return false;
        }
        match &view {
            View::Settings => self.stack.set_visible_child_name(SETTINGS),
            View::Hosts => self.stack.set_visible_child_name(HOSTS),
            View::One(_) => self.setting.root.vadjustment().set_value(0.0),
        }
        if !matches!(view, View::One(_)) {
            self.removal.dialog.close();
        }
        true
    }
    /// The keyboard goes to what a view starts with, and back to the setting that it came from.
    pub fn focus(&self, before: &View) {
        match (&*self.view.borrow(), before) {
            (View::One(_), _) => {
                self.setting.back.grab_focus();
            }
            (View::Settings, View::One(name)) => {
                let rows = self.settings.rows.borrow();
                if let Some(line) = rows.1.get(name) {
                    line.row.grab_focus();
                }
            }
            _ => {}
        }
    }
    /// A setting needs attention, as far as the page looked.
    pub fn attention(&self) -> bool {
        self.attention.get()
    }
    pub fn ask_removal(&self, parent: &impl IsA<gtk::Widget>, shared: &SharedHosts, now: Moment) {
        let View::One(name) = self.view() else {
            return;
        };
        *self.removal.name.borrow_mut() = Some(name);
        // The page is the same, and the dialog has nothing yet.
        self.filled.take();
        self.render(shared, now);
        self.removal.dialog.present_on(parent, &self.removal.text);
    }

    fn wanted(&self, shared: &SharedHosts, now: Moment) -> Filled {
        Filled {
            changes: shared.changes(),
            view: self.view(),
            filter: self.settings.filter(),
            now,
        }
    }
    /// The same page is shown, and only answers of hosts are new. Many can come at once, so they
    /// are drawn together.
    pub fn can_wait(&self, shared: &SharedHosts, now: Moment) -> bool {
        let filled = self.filled.borrow();
        filled.as_ref().is_some_and(|filled| {
            let wanted = self.wanted(shared, now);
            let changes = filled.changes;
            changes != wanted.changes && *filled == Filled { changes, ..wanted }
        })
    }
    /// Asks the hosts only for what changed since the last time.
    pub fn render(&self, shared: &SharedHosts, now: Moment) {
        let filled = self.wanted(shared, now);
        let view = filled.view.clone();
        if self.filled.borrow().as_ref() == Some(&filled) {
            return;
        }
        let one = matches!(view, View::One(_));
        self.stack.set_visible(!one);
        self.setting.root.set_visible(one);
        match &view {
            View::One(name) => {
                let one = shared.one(name, now, &moment);
                self.setting.set(&one, &self.send, &self.folds);
                if self.removal.name.borrow().as_ref() == Some(name) {
                    self.removal
                        .set(&one.title, one.removal.as_ref(), !now.taken);
                }
            }
            View::Hosts => self.hosts.set(&shared.hosts_page(), &self.send),
            View::Settings => {
                let table = shared.table(filled.filter);
                if let Some(text) = &table.first {
                    set_status(&self.first, Icon::Info, FIRST, text);
                    self.start.set_visible(table.start);
                }
                self.first.set_visible(table.first.is_some());
                self.settings.root.set_visible(table.first.is_none());
                self.settings.set(&table, &self.folds);
            }
        }
        self.attention.set(shared.attention());
        *self.filled.borrow_mut() = Some(filled);
    }
}
const FIRST: &str = "One list of settings for all your hosts";
const SETTINGS: &str = "Settings";
const HOSTS: &str = "Hosts";
fn section(stack: &adw::ViewStack) -> View {
    match stack.visible_child_name().as_deref() {
        Some(HOSTS) => View::Hosts,
        _ => View::Settings,
    }
}
