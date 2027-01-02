//! The navigator: a list of hosts and their yards, a filter for many yards, and the position of
//! the list.
use super::rows::{
    describe, image, set_cut_text, set_icon, set_name, set_text, set_tooltip, Row, Rows,
};
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::navigator::{NavKey, NavRow};
use subyard_veranda::status::Icon;
use subyard_veranda::wording::names;

/// What a row leads to: an object, or the page about all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    All,
    /// The settings that several hosts share.
    Shared,
    Object(NavKey),
}

struct Line {
    root: gtk::Widget,
    row: gtk::ListBoxRow,
    /// Not focusable: Left and Right do the same for the focused host.
    fold: gtk::Button,
    /// What the button shows; nothing before the first time.
    open: Cell<Option<Option<bool>>>,
    icon: gtk::Image,
    label: gtk::Label,
    address: Option<gtk::Label>,
    mark: gtk::Image,
    state: RefCell<String>,
}
impl Row for Line {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl Line {
    fn new(target: &Target) -> Self {
        let every = (None, None);
        let (page, (connection, yard)) = match target {
            Target::All => (Some((names::ALL, "veranda-hosts-symbolic")), &every),
            Target::Shared => (Some((names::SHARED, "veranda-repository-symbolic")), &every),
            Target::Object(key) => (None, key),
        };
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let fold = gtk::Button::builder()
            .icon_name("veranda-open-symbolic")
            .focusable(false)
            .focus_on_click(false)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let icon = if yard.is_some() {
            line.set_margin_start(28);
            image(Icon::Unknown)
        } else {
            line.append(&fold);
            let icon = gtk::Image::from_icon_name(match connection {
                _ if page.is_some() => page.unwrap_or_default().1,
                None => "veranda-computer-symbolic",
                Some(_) => "veranda-server-symbolic",
            });
            icon.set_accessible_role(gtk::AccessibleRole::Presentation);
            icon
        };
        let label = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let mark = image(Icon::Attention);
        line.append(&icon);
        let address = if page.is_none() && connection.is_some() && yard.is_none() {
            let address = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .css_classes(["caption", "dim-label"])
                .visible(false)
                .build();
            let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
            titles.set_hexpand(true);
            titles.set_valign(gtk::Align::Center);
            titles.append(&label);
            titles.append(&address);
            line.append(&titles);
            Some(address)
        } else {
            line.append(&label);
            None
        };
        line.append(&mark);
        let row = gtk::ListBoxRow::builder().child(&line).build();
        if let Some((name, _)) = page {
            fold.set_visible(false);
            mark.set_visible(false);
            set_text(&label, name);
            set_name(&row, name);
        } else if yard.is_none() {
            row.add_css_class("host");
        }
        Self {
            root: row.clone().upcast(),
            row,
            fold,
            open: Cell::new(None),
            icon,
            label,
            address,
            mark,
            state: RefCell::default(),
        }
    }
    fn set(&self, new: &NavRow) {
        if let Some(address) = &self.address {
            set_cut_text(&self.label, &new.label);
            set_cut_text(address, new.address.as_deref().unwrap_or_default());
            address.set_visible(new.address.is_some());
        } else {
            set_text(&self.label, &new.label);
        }
        set_name(&self.row, &new.name);
        if *self.state.borrow() != new.state {
            describe(&self.row, &new.state);
            set_tooltip(&self.row, Some(&new.state));
            *self.state.borrow_mut() = new.state.clone();
        }
        if new.key.1.is_some() {
            set_icon(&self.icon, new.icon);
            if let Some(icon) = new.problems {
                set_icon(&self.mark, icon);
            }
            self.mark.set_visible(new.problems.is_some());
            return;
        }
        // The glyph of a host tells its kind, so its state stands at the end of the row.
        set_icon(&self.mark, new.icon);
        self.mark.set_visible(new.icon != Icon::Ok);
        if self.open.get() != Some(new.open) {
            self.open.set(Some(new.open));
            // It keeps its place, so that the names of all hosts line up.
            self.fold
                .set_opacity(if new.open.is_some() { 1.0 } else { 0.0 });
            self.fold.set_sensitive(new.open.is_some());
            let open = new.open != Some(false);
            self.fold.set_icon_name(if open {
                "veranda-open-symbolic"
            } else {
                "veranda-next-symbolic"
            });
            self.fold.set_tooltip_text(Some(if open {
                "Hide the yards"
            } else {
                "Show the yards"
            }));
        }
    }
}

pub struct Navigator {
    pub root: gtk::Box,
    pub list: gtk::ListBox,
    pub filter: gtk::SearchEntry,
    visibility: Visibility,
    lines: RefCell<Rows<Target, Line>>,
    /// The selection shown by the last update.
    shown: RefCell<Option<Target>>,
}
impl Navigator {
    pub fn new() -> Self {
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.add_css_class("navigation-sidebar");
        list.add_css_class("navigator");
        list.update_property(&[gtk::accessible::Property::Label(names::NAVIGATOR)]);
        // Tab leaves the list, where it would select row after row. GTK has a property for this
        // only since 4.18.
        let keys = gtk::ShortcutController::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        for (key, direction) in [
            ("Tab", gtk::DirectionType::TabForward),
            ("<Shift>Tab", gtk::DirectionType::TabBackward),
        ] {
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(key),
                Some(gtk::CallbackAction::new(move |list, _| {
                    leave(list, direction);
                    glib::Propagation::Stop
                })),
            ));
        }
        list.add_controller(keys);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let filter = gtk::SearchEntry::builder()
            .placeholder_text(names::FILTER)
            .margin_start(12)
            .margin_end(12)
            .margin_bottom(6)
            .visible(false)
            .build();
        filter.update_property(&[gtk::accessible::Property::Label(names::FILTER)]);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&filter);
        root.append(&scroll);
        Self {
            root,
            visibility: Visibility::new(&list, &scroll),
            list,
            filter,
            lines: RefCell::default(),
            shown: RefCell::default(),
        }
    }
    pub fn target(&self, row: &gtk::ListBoxRow) -> Option<Target> {
        self.lines.borrow().key(row.index() as usize).cloned()
    }
    /// A host whose yards can be folded, and whether they are shown.
    pub fn foldable(&self, key: &NavKey) -> Option<bool> {
        let lines = self.lines.borrow();
        lines.get(&Target::Object(key.clone()))?.open.get()?
    }
    pub fn focus_selected(&self) -> bool {
        self.list.selected_row().is_some_and(|row| row.grab_focus())
    }
    pub fn stop(&self) {
        self.visibility.cancel();
        self.list.set_sensitive(false);
    }
    /// The caller ignores the selection signal meanwhile. `fold` gets the host of a clicked fold
    /// control.
    /// `shared` tells whether a shared setting needs attention, if there is a page for them.
    pub fn show(
        &self,
        new: &[NavRow],
        shared: Option<bool>,
        selection: &Target,
        fold: &Rc<dyn Fn(Option<String>)>,
    ) {
        let follow = self.visibility.following();
        let mut lines = self.lines.borrow_mut();
        let focused = self.list.focus_child();
        lines.update(
            &self.list,
            std::iter::once(Target::All)
                .chain(shared.map(|_| Target::Shared))
                .chain(new.iter().map(|row| Target::Object(row.key.clone())))
                .collect(),
            |target| {
                let line = Line::new(target);
                if let Target::Object((connection, _)) = target {
                    let (fold, connection) = (fold.clone(), connection.clone());
                    line.fold.connect_clicked(move |_| fold(connection.clone()));
                }
                line
            },
        );
        if let (Some(line), Some(attention)) = (lines.get(&Target::Shared), shared) {
            line.mark.set_visible(attention);
            let state = if attention {
                "A setting needs attention"
            } else {
                ""
            };
            if *line.state.borrow() != state {
                describe(&line.row, state);
                *line.state.borrow_mut() = state.into();
            }
        }
        let objects = lines
            .iter()
            .filter(|(target, _)| matches!(target, Target::Object(_)));
        for ((_, line), new) in objects.zip(new) {
            line.set(new);
        }
        // A yard that is hidden with its host leaves the selection to the host.
        let row = lines
            .get(selection)
            .or_else(|| match selection {
                Target::All | Target::Shared => None,
                Target::Object((host, _)) => lines.get(&Target::Object((host.clone(), None))),
            })
            .map(|line| line.row.clone());
        drop(lines);
        let Some(row) = row else {
            return;
        };
        if self.list.selected_row().as_ref() != Some(&row) {
            self.list.select_row(Some(&row));
        }
        // A removed focused row hands its focus to the selection.
        if focused.is_some_and(|focused| focused.parent().is_none()) {
            row.grab_focus();
        }
        let changed = self.shown.replace(Some(selection.clone())).as_ref() != Some(selection);
        if changed || follow {
            self.visibility.reveal(&row);
        } else {
            // Keeps the scroll position that the user chose.
            self.visibility.cancel();
        }
    }
}

/// Moves the focus from `list` to what comes before or after it, around the end of the window.
fn leave(list: &gtk::Widget, direction: gtk::DirectionType) {
    let Some(root) = list.root() else {
        return;
    };
    list.set_can_focus(false);
    if !root.child_focus(direction) {
        root.set_focus(gtk::Widget::NONE);
        root.child_focus(direction);
    }
    list.set_can_focus(true);
}

struct Pending {
    clock: gtk::gdk::FrameClock,
    handler: glib::SignalHandlerId,
}

#[derive(Default)]
struct State {
    pending: RefCell<Option<Pending>>,
}

impl State {
    fn cancel(&self) {
        let pending = self.pending.borrow_mut().take();
        if let Some(pending) = pending {
            pending.clock.disconnect(pending.handler);
        }
    }
}

/// Reveals the current focused selection after changed navigator rows are allocated.
/// Only one request can survive; it never changes focus or schedules frames.
pub struct Visibility {
    state: Rc<State>,
    navigation: glib::WeakRef<gtk::ListBox>,
    scroll: glib::WeakRef<gtk::ScrolledWindow>,
    unmap: Option<glib::SignalHandlerId>,
}

impl Visibility {
    /// The focused selection is in view, or about to be. Ask before changing rows.
    pub fn following(&self) -> bool {
        self.state.pending.borrow().is_some() || self.focused_selection_visible()
    }
    fn focused_selection_visible(&self) -> bool {
        let (Some(nav), Some(scroll)) = (self.navigation.upgrade(), self.scroll.upgrade()) else {
            return false;
        };
        if !nav.is_mapped() || !scroll.is_mapped() {
            return false;
        }
        let Some(row) = nav.selected_row() else {
            return true;
        };
        let focused = row.root().and_then(|root| root.focus());
        if !focused.is_some_and(|focus| focus == row || focus.is_ancestor(&row)) {
            return true;
        }
        let Some(bounds) = row.compute_bounds(&nav) else {
            return false;
        };
        let adjustment = scroll.vadjustment();
        let top = f64::from(bounds.y());
        let bottom = top + f64::from(bounds.height());
        top.is_finite()
            && bottom.is_finite()
            && bottom > top
            && adjustment.page_size() > 0.0
            && top >= adjustment.value()
            && bottom <= adjustment.value() + adjustment.page_size()
    }
    pub fn new(navigation: &gtk::ListBox, scroll: &gtk::ScrolledWindow) -> Self {
        let state = Rc::new(State::default());
        let weak = Rc::downgrade(&state);
        let unmap = navigation.connect_unmap(move |_| {
            if let Some(state) = weak.upgrade() {
                state.cancel();
            }
        });
        Self {
            state,
            navigation: navigation.downgrade(),
            scroll: scroll.downgrade(),
            unmap: Some(unmap),
        }
    }

    pub fn cancel(&self) {
        self.state.cancel();
    }

    pub fn reveal(&self, row: &gtk::ListBoxRow) {
        self.cancel();
        let Some(navigation) = self.navigation.upgrade().filter(|nav| nav.is_mapped()) else {
            return;
        };
        let Some(clock) = navigation.frame_clock() else {
            return;
        };
        let weak = Rc::downgrade(&self.state);
        let navigation = self.navigation.clone();
        let scroll = self.scroll.clone();
        let row = row.downgrade();
        let handler = clock.connect_after_paint(move |_| {
            let Some(state) = weak.upgrade() else {
                return;
            };
            state.cancel();
            let (Some(navigation), Some(scroll), Some(row)) =
                (navigation.upgrade(), scroll.upgrade(), row.upgrade())
            else {
                return;
            };
            if !navigation.is_mapped()
                || !scroll.is_mapped()
                || row.parent().as_ref() != Some(navigation.upcast_ref())
                || navigation.selected_row().as_ref() != Some(&row)
            {
                return;
            }
            let focused = row.root().and_then(|root| root.focus());
            if !focused.is_some_and(|focus| focus == row || focus.is_ancestor(&row)) {
                return;
            }
            // after-paint follows layout. Coordinates in the list are content
            // coordinates, independent of its viewport's current translation.
            let Some(bounds) = row.compute_bounds(&navigation) else {
                return;
            };
            let adjustment = scroll.vadjustment();
            let top = f64::from(bounds.y());
            let bottom = top + f64::from(bounds.height());
            let page = adjustment.page_size();
            if !top.is_finite() || !bottom.is_finite() || bottom <= top || page <= 0.0 {
                return;
            }
            let mut value = adjustment.value();
            if value + page < bottom {
                value = bottom - page;
            }
            if value > top {
                value = top;
            }
            value = value.clamp(
                adjustment.lower(),
                adjustment.lower().max(adjustment.upper() - page),
            );
            // set_value also cancels GTK's earlier focus-scroll animation.
            // clamp_page leaves that animation alive to overwrite this value.
            adjustment.set_value(value);
        });
        *self.state.pending.borrow_mut() = Some(Pending { clock, handler });
    }
}

impl Drop for Visibility {
    fn drop(&mut self) {
        self.cancel();
        if let (Some(navigation), Some(handler)) = (self.navigation.upgrade(), self.unmap.take()) {
            navigation.disconnect(handler);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn rows(navigation: &gtk::ListBox) -> gtk::ListBoxRow {
        while let Some(child) = navigation.first_child() {
            navigation.remove(&child);
        }
        for index in 0..42 {
            let label = gtk::Label::new(Some(&index.to_string()));
            label.set_margin_top(8);
            label.set_margin_bottom(8);
            let row = gtk::ListBoxRow::new();
            row.set_child(Some(&label));
            navigation.append(&row);
        }
        let row = navigation.row_at_index(21).unwrap();
        navigation.select_row(Some(&row));
        row
    }

    fn wait(predicate: impl Fn() -> bool) {
        let context = glib::MainContext::default();
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            while context.pending() {
                context.iteration(false);
            }
            if predicate() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("GTK navigation observation did not complete");
    }

    #[test]
    #[ignore = "requires a private X11 display; run the explicit GTK widget check"]
    fn rebuilt_selection_is_visible_without_stealing_or_stale_callbacks() {
        gtk::init().unwrap();
        let navigation = gtk::ListBox::new();
        let scroll = gtk::ScrolledWindow::builder()
            .child(&navigation)
            .vexpand(true)
            .build();
        let label = gtk::Label::new(Some("control"));
        let entry = gtk::Entry::new();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&label);
        content.append(&scroll);
        content.append(&entry);
        let window = gtk::Window::builder()
            .child(&content)
            .default_width(400)
            .default_height(500)
            .build();
        rows(&navigation);
        window.present();
        wait(|| navigation.is_mapped() && scroll.vadjustment().upper() > 500.0);
        let clock = navigation.frame_clock().unwrap();
        let paints = Rc::new(Cell::new(0));
        let observed = paints.clone();
        let painted = clock.connect_after_paint(move |_| observed.set(observed.get() + 1));
        let visibility = Rc::new(Visibility::new(&navigation, &scroll));
        let row = navigation.row_at_index(21).unwrap();
        row.grab_focus();
        visibility.cancel();
        let row = rows(&navigation);
        row.grab_focus();
        scroll.vadjustment().set_value(0.0);
        visibility.reveal(&row);
        assert!(!visibility.focused_selection_visible());
        let before = paints.get();
        wait(|| {
            let bounds = row.compute_bounds(&scroll).unwrap();
            visibility.state.pending.borrow().is_none()
                && paints.get() > before
                && bounds.y() >= 0.0
                && bounds.y() + bounds.height() <= scroll.height() as f32
        });
        assert!(visibility.focused_selection_visible());
        assert_eq!(navigation.selected_row().as_ref(), Some(&row));
        assert_eq!(RootExt::focus(&window).as_ref(), Some(row.upcast_ref()));

        // A moved focus and a changed selected identity are both stale work.
        for moved_focus in [true, false] {
            navigation.select_row(Some(&row));
            row.grab_focus();
            scroll.vadjustment().set_value(0.0);
            visibility.reveal(&row);
            if moved_focus {
                entry.grab_focus();
            } else {
                navigation.select_row(navigation.row_at_index(20).as_ref());
            }
            let before = paints.get();
            wait(|| visibility.state.pending.borrow().is_none() && paints.get() > before);
            assert_eq!(scroll.vadjustment().value(), 0.0);
            if moved_focus {
                assert!(RootExt::focus(&window).unwrap().is_ancestor(&entry));
            }
        }

        // Replacement/close cancellation owns no work after the next real paint.
        navigation.select_row(Some(&row));
        row.grab_focus();
        scroll.vadjustment().set_value(0.0);
        visibility.reveal(&row);
        visibility.cancel();
        let replacement = rows(&navigation);
        replacement.grab_focus();
        scroll.vadjustment().set_value(0.0);
        label.set_text("replacement");
        let before = paints.get();
        wait(|| paints.get() > before);
        assert!(visibility.state.pending.borrow().is_none());
        assert_eq!(scroll.vadjustment().value(), 0.0);

        visibility.reveal(&replacement);
        window.set_visible(false);
        assert!(visibility.state.pending.borrow().is_none());
        window.present();
        wait(|| navigation.is_mapped());
        replacement.grab_focus();
        scroll.vadjustment().set_value(0.0);
        visibility.reveal(&replacement);
        let state = visibility.state.clone();
        drop(visibility);
        assert!(state.pending.borrow().is_none());
        label.set_text("disposed");
        let before = paints.get();
        wait(|| paints.get() > before);
        assert_eq!(scroll.vadjustment().value(), 0.0);
        clock.disconnect(painted);
        window.close();
        wait(|| !window.is_mapped());
        println!("navigation_readiness_checks=passed natural_close=true pending=0");
    }
}
