//! What stands at the bottom of a page or a dialog, with room for lines that wrap.
use adw::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, Orientation};
use std::cell::Cell;

mod imp {
    use super::*;

    /// libadwaita 1.5 asks a bar only how high it is without a given width, where no line wraps,
    /// and cuts off what a narrower bar needs. This answers for the width that the bar has.
    #[derive(Default)]
    pub struct AsWide(Cell<i32>);
    #[glib::object_subclass]
    impl ObjectSubclass for AsWide {
        const NAME: &'static str = "VerandaAsWide";
        type Type = super::AsWide;
        type ParentType = gtk::LayoutManager;
    }
    impl ObjectImpl for AsWide {}
    impl LayoutManagerImpl for AsWide {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }
        fn measure(
            &self,
            bar: &gtk::Widget,
            orientation: Orientation,
            size: i32,
        ) -> (i32, i32, i32, i32) {
            let Some(child) = bar.first_child().filter(WidgetExt::should_layout) else {
                return (0, 0, -1, -1);
            };
            if orientation == Orientation::Horizontal {
                return child.measure(orientation, size);
            }
            let mut width = if size < 0 { self.0.get() } else { size };
            if width > 0 {
                width = width.max(child.measure(Orientation::Horizontal, -1).0);
            } else {
                width = -1;
            }
            let (least, all, ..) = child.measure(orientation, width);
            (least, all, -1, -1)
        }
        fn allocate(&self, bar: &gtk::Widget, width: i32, height: i32, baseline: i32) {
            if let Some(child) = bar.first_child().filter(WidgetExt::should_layout) {
                child.allocate(width, height, baseline, None);
            }
            if self.0.replace(width) != width {
                let bar = bar.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(bar) = bar.upgrade() {
                        bar.queue_resize();
                    }
                });
            }
        }
    }

    /// Children beside each other. If they may fold they stand below each other where they do not
    /// fit, as with large text.
    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::Buttons)]
    pub struct Buttons {
        #[property(get, set = Self::set_folds)]
        folds: Cell<bool>,
        #[property(get, set, construct_only)]
        spacing: Cell<i32>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Buttons {
        const NAME: &'static str = "VerandaButtons";
        type Type = super::Buttons;
        type ParentType = gtk::LayoutManager;
    }
    #[glib::derived_properties]
    impl ObjectImpl for Buttons {}
    impl Buttons {
        fn set_folds(&self, folds: bool) {
            self.folds.set(folds);
            self.obj().layout_changed();
        }
        fn gaps(&self, shown: &[gtk::Widget]) -> i32 {
            self.spacing.get() * (shown.len().max(1) as i32 - 1)
        }
        fn row(&self, shown: &[gtk::Widget]) -> i32 {
            shown.iter().map(wide).sum::<i32>() + self.gaps(shown)
        }
    }
    impl LayoutManagerImpl for Buttons {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }
        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: Orientation,
            size: i32,
        ) -> (i32, i32, i32, i32) {
            let shown = shown(widget);
            let row = self.row(&shown);
            let (least, all) = if orientation == Orientation::Horizontal {
                let widest = shown.iter().map(wide).max().unwrap_or(0);
                (if self.folds.get() { widest } else { row }, row)
            } else {
                let heights = shown.iter().map(|one| one.measure(orientation, -1).1);
                let height = if size < 0 || size >= row {
                    heights.max().unwrap_or(0)
                } else {
                    heights.sum::<i32>() + self.gaps(&shown)
                };
                (height, height)
            };
            (least, all, -1, -1)
        }
        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _: i32) {
            let shown = shown(widget);
            let beside = width >= self.row(&shown);
            let backwards = widget.direction() == gtk::TextDirection::Rtl;
            let (mut x, mut y) = (0, 0);
            for child in shown {
                let own = wide(&child).min(width);
                let high = child.measure(Orientation::Vertical, -1).1;
                let (left, top) = if beside {
                    (x, (height - high) / 2)
                } else {
                    (width - own, y)
                };
                let left = if backwards { width - own - left } else { left };
                child.size_allocate(&gtk::Allocation::new(left, top, own, high), -1);
                x += own + self.spacing.get();
                y += high + self.spacing.get();
            }
        }
    }
    fn shown(widget: &gtk::Widget) -> Vec<gtk::Widget> {
        std::iter::successors(widget.first_child(), WidgetExt::next_sibling)
            .filter(WidgetExt::should_layout)
            .collect()
    }
    fn wide(child: &gtk::Widget) -> i32 {
        child.measure(Orientation::Horizontal, -1).1
    }
}
glib::wrapper! {
    pub struct Buttons(ObjectSubclass<imp::Buttons>) @extends gtk::LayoutManager;
}
glib::wrapper! {
    pub struct AsWide(ObjectSubclass<imp::AsWide>) @extends gtk::LayoutManager;
}

/// Gives `child` the height that it needs, for a bar of `adw::ToolbarView`.
pub fn bottom(child: &impl IsA<gtk::Widget>) -> gtk::Box {
    let bar = gtk::Box::new(Orientation::Vertical, 0);
    bar.append(child);
    bar.set_layout_manager(Some(glib::Object::new::<AsWide>()));
    bar
}
/// A box for buttons at the end of a line, and its layout. Only buttons that have the line for
/// themselves can fold: a box divides its width otherwise when it measures than when it allocates.
pub fn buttons(spacing: i32, folds: bool) -> (gtk::Box, Buttons) {
    let layout: Buttons = glib::Object::builder()
        .property("spacing", spacing)
        .property("folds", folds)
        .build();
    let buttons = gtk::Box::new(Orientation::Horizontal, 0);
    buttons.set_halign(gtk::Align::End);
    buttons.set_layout_manager(Some(layout.clone()));
    (buttons, layout)
}
/// The same as [`bottom`], and it scrolls where the window has no room for all of it.
pub fn scrolling(child: &impl IsA<gtk::Widget>) -> gtk::Box {
    let scroll = gtk::ScrolledWindow::builder()
        .child(child)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let bar = bottom(&scroll);
    child
        .bind_property("visible", &bar, "visible")
        .sync_create()
        .build();
    bar
}
