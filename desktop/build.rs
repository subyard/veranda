fn main() {
    // The library and its tests build without GTK.
    #[cfg(feature = "desktop")]
    glib_build_tools::compile_resources(
        &["resources"],
        "resources/veranda.gresource.xml",
        "veranda.gresource",
    );
}
