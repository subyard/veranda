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
/// The same, and it scrolls where the window has no room for all of it.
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
