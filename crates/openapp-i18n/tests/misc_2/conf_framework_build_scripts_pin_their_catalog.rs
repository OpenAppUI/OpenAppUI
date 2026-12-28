//! A framework crate checks its own `tr!` calls against its own catalog, always.
//!
//! An app may set `OPENAPP_I18N_DIR` for its whole build (shell or
//! `.cargo/config.toml` `[env]`). If a framework build script let that value
//! through, the framework's `tr!` calls would be checked against the app's
//! catalog and the framework would fail to compile. So every framework build
//! script that sets the variable sets it unconditionally and never reads it
//! from the environment: the only mention of `OPENAPP_I18N_DIR` in its code is
//! the `cargo:rustc-env=OPENAPP_I18N_DIR=…` line it prints.

use std::path::{Path, PathBuf};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ is the parent of this crate")
        .to_path_buf()
}

#[test]
fn framework_build_scripts_never_read_openapp_i18n_dir() {
    let mut scripts = Vec::new();
    let mut offenders = Vec::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(crates_dir())
        .expect("read crates/")
        .filter_map(|e| e.ok().map(|e| e.path().join("build.rs")))
        .filter(|p| p.is_file())
        .collect();
    entries.sort();
    for script in entries {
        let lexed = openapp_test_source::walk::read_source(&script).expect("build script lexes");
        let code = lexed.without_comments();
        let mentions = code.matches("OPENAPP_I18N_DIR").count();
        if mentions == 0 {
            continue;
        }
        let name = script
            .parent()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .expect("crate dir name");
        scripts.push(name.clone());
        let emits = code.matches("cargo:rustc-env=OPENAPP_I18N_DIR=").count();
        if emits == 0 || mentions != emits {
            offenders.push(format!(
                "{name}/build.rs: {mentions} mention(s) of OPENAPP_I18N_DIR in code, {emits} of \
                 them the rustc-env line it prints (the rest read or track the build environment)"
            ));
        }
    }
    for expected in ["openapp", "openapp-i18n", "openapp-widgets"] {
        assert!(
            scripts.iter().any(|s| s == expected),
            "{expected}/build.rs no longer pins OPENAPP_I18N_DIR; found {scripts:?}"
        );
    }
    assert!(
        offenders.is_empty(),
        "framework build scripts must pin their own catalog unconditionally:\n{}",
        offenders.join("\n")
    );
}
