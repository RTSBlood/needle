//! Compiles the Slint user interface into Rust code, with every translation bundled in.

fn main() {
    // Catalogs: lang/<language>/LC_MESSAGES/needle-app.po
    let configuration = slint_build::CompilerConfiguration::new().with_bundled_translations("lang");
    slint_build::compile_with_config("ui/app.slint", configuration)
        .expect("the Slint user interface compiles");
}
