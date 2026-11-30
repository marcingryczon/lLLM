fn main() {
    // The exe icon and the window icon are embedded at build time; without this
    // a changed icon set is ignored until the build script happens to rerun.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
