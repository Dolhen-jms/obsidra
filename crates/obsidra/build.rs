fn main() {
    // Cargo takes three numbers only, so the fork's own one stands behind a plus there (packaging/version.sh).
    println!("cargo:rustc-env=OBSIDRA_VERSION={}", std::env::var("CARGO_PKG_VERSION").unwrap().replace('+', "."));
    glib_build_tools::compile_resources(&["style", "icons", "po", "../../data"], "resources.gresource.xml", "obsidra.gresource");
}
