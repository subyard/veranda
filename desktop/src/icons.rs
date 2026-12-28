//! `--check-icons`: whether this computer can draw every icon of the window. The icons are SVG
//! files, for which GTK needs a loader that some systems have in a package of its own.
use adw::prelude::*;
use gtk::{gdk, gio, glib, graphene, gsk};

const OWN: &str = "/org/subyard/Veranda/icons/scalable/actions/";
/// What GTK and libadwaita draw in this window.
const FOREIGN: [&str; 11] = [
    "adw-expander-arrow-symbolic",
    "edit-clear-symbolic",
    "go-previous-symbolic",
    "object-select-symbolic",
    "pan-down-symbolic",
    "pan-end-symbolic",
    "system-search-symbolic",
    "window-close-symbolic",
    "window-maximize-symbolic",
    "window-minimize-symbolic",
    "window-restore-symbolic",
];

/// The name of each icon that the window can show.
pub fn all() -> Vec<String> {
    let own = gio::resources_enumerate_children(OWN, gio::ResourceLookupFlags::NONE)
        .expect("the resources are registered");
    let own = own.iter().filter_map(|file| file.strip_suffix(".svg"));
    own.chain(FOREIGN).map(str::to_owned).collect()
}

fn picture(icon: &gtk::IconPaintable) -> Option<Vec<u8>> {
    const SIZE: i32 = 32;
    let snapshot = gtk::Snapshot::new();
    icon.snapshot(&snapshot, f64::from(SIZE), f64::from(SIZE));
    let renderer = gsk::CairoRenderer::new();
    renderer.realize(None::<&gdk::Surface>).ok()?;
    let area = graphene::Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32);
    let texture = snapshot
        .to_node()
        .map(|node| renderer.render_texture(node, Some(&area)));
    renderer.unrealize();
    let mut pixels = vec![0; (SIZE * SIZE * 4) as usize];
    texture?.download(&mut pixels, SIZE as usize * 4);
    pixels.iter().any(|value| *value != 0).then_some(pixels)
}

/// The icons that are missing, or whose file cannot be drawn. GTK shows its own picture for both.
pub fn missing(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let display = gdk::Display::default().expect("GTK is initialized");
    let theme = gtk::IconTheme::for_display(&display);
    theme.add_resource_path("/org/subyard/Veranda/icons");
    let broken = gio::File::for_uri("resource:///org/subyard/Veranda/no-such-symbolic.svg");
    let broken = picture(&gtk::IconPaintable::for_file(&broken, 16, 1));
    let drawn = |name: &str| {
        let icon = theme.lookup_icon(
            name,
            &[],
            16,
            1,
            gtk::TextDirection::Ltr,
            gtk::IconLookupFlags::empty(),
        );
        let picture = picture(&icon);
        theme.has_icon(name) && picture.is_some() && picture != broken
    };
    names.into_iter().filter(|name| !drawn(name)).collect()
}

pub fn check() -> glib::ExitCode {
    if let Err(error) = adw::init() {
        eprintln!("{error}");
        return glib::ExitCode::FAILURE;
    }
    let all = all();
    let count = all.len();
    let missing = missing(all);
    if missing.is_empty() {
        println!("{count} icons can be drawn");
        glib::ExitCode::SUCCESS
    } else {
        eprintln!("Icons that cannot be drawn: {}", missing.join(", "));
        glib::ExitCode::FAILURE
    }
}
