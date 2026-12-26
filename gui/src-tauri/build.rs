use std::{env, fs, path::Path};

fn main() {
    // A setup carries the command line beside the app (bundle.externalBin), and
    // `cargo tauri build` makes it first. The app itself does not need it: built
    // from its package alone (cargo install) there is none, and that is fine.
    let target = env::var("TARGET").unwrap_or_default();
    let exe = if target.contains("windows") {
        ".exe"
    } else {
        ""
    };
    let cli = format!("binaries/diskghost-{target}{exe}");
    if !Path::new(&cli).exists() && env::var_os("TAURI_CONFIG").is_none() {
        env::set_var("TAURI_CONFIG", r#"{"bundle":{"externalBin":[]}}"#);
    }

    // It also writes schemas for editors into gen/. They are kept in the
    // repository; a package has none and has to stay as it was.
    let schemas = Path::new("gen").exists();
    tauri_build::build();
    if !schemas {
        let _ = fs::remove_dir_all("gen");
    }
}
