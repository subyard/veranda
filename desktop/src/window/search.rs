//! The search dialog: an entry with the results below it. The focus stays in the entry.
use super::popup::Popup;
use super::rows::*;
use adw::prelude::*;
use gtk::{gdk, glib, Orientation};
use std::cell::RefCell;
use std::rc::Rc;
use subyard_veranda::search::{Hit, Place};

pub struct SearchDialog {
    popup: Popup,
    entry: gtk::SearchEntry,
    list: gtk::ListBox,
    empty: gtk::Label,
    hits: RefCell<Vec<Hit>>,
}
impl SearchDialog {
    pub fn new() -> Rc<Self> {
        let entry = gtk::SearchEntry::builder()
            .placeholder_text("Hosts, yards, settings…")
            .hexpand(true)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(
            "Search hosts, yards, sections and settings",
        )]);
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Browse);
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label("Results")]);
        let empty = quiet_text("Nothing matches. Try the name of a host, a yard or a setting.");
        empty.set_accessible_role(gtk::AccessibleRole::Status);
        empty.set_margin_start(18);
        empty.set_margin_end(18);
        empty.set_margin_top(18);
        let results = gtk::Box::new(Orientation::Vertical, 0);
        results.append(&empty);
        results.append(&list);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&results)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let bar = adw::HeaderBar::builder().title_widget(&entry).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&bar);
        view.set_content(Some(&scroll));
        let dialog = adw::Dialog::builder()
            .title("Search")
            .content_width(520)
            .content_height(440)
            .child(&view)
            .build();
        let search = Rc::new(Self {
            popup: Popup::new(dialog),
            entry,
            list,
            empty,
            hits: RefCell::default(),
        });
        let weak = Rc::downgrade(&search);
        search.list.set_header_func(move |row, before| {
            let Some(search) = weak.upgrade() else {
                return;
            };
            let hits = search.hits.borrow();
            let group =
                |row: &gtk::ListBoxRow| hits.get(row.index() as usize).map(|hit| &hit.group);
            let new = group(row).filter(|new| before.and_then(group) != Some(new));
            row.set_header(
                new.map(|group| {
                    gtk::Label::builder()
                        .label(&*visible(group))
                        .xalign(0.0)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .css_classes(["caption-heading", "dim-label"])
                        .margin_start(12)
                        .margin_top(12)
                        .margin_bottom(6)
                        .build()
                })
                .as_ref(),
            );
        });
        search
    }

    /// `find` answers a query, `open` goes to a place.
    pub fn connect(
        self: &Rc<Self>,
        find: impl Fn(&str) -> Vec<Hit> + 'static,
        open: impl Fn(Place) + 'static,
    ) {
        let weak = Rc::downgrade(self);
        self.entry.connect_changed(move |entry| {
            if let Some(search) = weak.upgrade() {
                search.show(find(&entry.text()));
            }
        });
        let weak = Rc::downgrade(self);
        let open = Rc::new(move |index: i32| {
            let Some(search) = weak.upgrade() else {
                return;
            };
            let hit = search.hits.borrow().get(index as usize).cloned();
            if let Some(hit) = hit {
                search.popup.close();
                open(hit.place);
            }
        });
        let chosen = open.clone();
        self.list
            .connect_row_activated(move |_, row| chosen(row.index()));
        let list = self.list.clone();
        self.entry.connect_activate(move |_| {
            if let Some(row) = list.selected_row() {
                open(row.index());
            }
        });
        let popup = self.popup.clone();
        self.entry.connect_stop_search(move |_| popup.close());
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = match key {
                gdk::Key::Down | gdk::Key::KP_Down => 1,
                gdk::Key::Up | gdk::Key::KP_Up => -1,
                _ => return glib::Propagation::Proceed,
            };
            if let Some(search) = weak.upgrade() {
                let now = search.list.selected_row().map_or(-1, |row| row.index());
                if let Some(row) = search.list.row_at_index(now + step) {
                    search.select(&row);
                }
            }
            glib::Propagation::Stop
        });
        self.entry.add_controller(keys);
    }

    /// Starts a new search.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>, hits: Vec<Hit>) {
        self.entry.set_text("");
        self.show(hits);
        self.popup.set_focus(Some(&self.entry));
        self.popup.present(parent);
        self.entry.grab_focus();
    }

    /// What was found can change while the dialog is open. The chosen place stays chosen.
    pub fn follow(&self, find: impl Fn(&str) -> Vec<Hit>) {
        if !self.entry.is_mapped() {
            return;
        }
        let hits = find(&self.entry.text());
        if hits == *self.hits.borrow() {
            return;
        }
        let chosen = self.list.selected_row().map(|row| row.index() as usize);
        let chosen = chosen.and_then(|index| self.hits.borrow().get(index).cloned());
        let place = |hit: &Hit| chosen.as_ref().is_some_and(|old| old.place == hit.place);
        let index = hits.iter().position(place);
        self.show(hits);
        if let Some(row) = index.and_then(|index| self.list.row_at_index(index as i32)) {
            self.select(&row);
        }
    }

    pub fn is(&self, dialog: &adw::Dialog) -> bool {
        &*self.popup == dialog
    }

    pub fn close(&self) {
        self.popup.close();
    }

    fn show(&self, hits: Vec<Hit>) {
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        self.empty.set_visible(hits.is_empty());
        *self.hits.borrow_mut() = hits;
        for hit in &*self.hits.borrow() {
            self.list.append(&line(hit));
        }
        self.list.invalidate_headers();
        if let Some(row) = self.list.row_at_index(0) {
            self.select(&row);
        }
    }

    fn select(&self, row: &gtk::ListBoxRow) {
        self.list.select_row(Some(row));
        // The focus is in the entry, so a screen reader follows this.
        self.entry
            .update_relation(&[gtk::accessible::Relation::ActiveDescendant(
                row.upcast_ref(),
            )]);
        // The list scrolls by itself only to a row with the focus.
        let scroll = self.list.ancestor(gtk::ScrolledWindow::static_type());
        let bounds = row.compute_bounds(&self.list);
        if let (Some(scroll), Some(bounds)) = (scroll.and_downcast::<gtk::ScrolledWindow>(), bounds)
        {
            let (top, height) = (f64::from(bounds.y()), f64::from(bounds.height()));
            scroll.vadjustment().clamp_page(top, top + height);
        }
    }
}

fn line(hit: &Hit) -> gtk::ListBoxRow {
    let icon = gtk::Image::from_icon_name(hit.icon);
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    let words = gtk::Box::new(Orientation::Vertical, 2);
    for (said, classes) in [
        (&hit.title, &["body"][..]),
        (&hit.detail, &["caption", "dim-label"]),
    ] {
        let label = gtk::Label::builder()
            .label(&*visible(said))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(classes.to_vec())
            .visible(!said.is_empty())
            .build();
        words.append(&label);
    }
    let content = gtk::Box::new(Orientation::Horizontal, 12);
    content.set_margin_top(6);
    content.set_margin_bottom(6);
    content.append(&icon);
    content.append(&words);
    let row = gtk::ListBoxRow::builder().child(&content).build();
    set_name(&row, &hit.title);
    row
}
