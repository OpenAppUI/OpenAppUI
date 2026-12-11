//! The committed `.cargo/config.toml` holds no absolute path.
//!
//! Every clone reads this file. An absolute value (a `[build] target-dir` naming
//! one developer's checkout, say) makes `cargo run` in a fresh clone write into
//! that path or fail where it cannot be created, and on Windows a POSIX-absolute
//! path resolves drive-relative. Machine-specific settings belong in the
//! user-level `~/.cargo/config.toml` or in `CARGO_TARGET_DIR`.

use std::path::PathBuf;

fn config() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".cargo/config.toml");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Whether a quoted TOML string value is an absolute path on some host.
fn is_absolute_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.starts_with('/')
        || value.starts_with('~')
        || value.starts_with("\\\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/'))
}

/// Every `key = "value"` line whose value is an absolute path.
fn absolute_values(text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let code = line.split('#').next().unwrap_or("");
            let (key, value) = code.split_once('=')?;
            let value = value.trim().trim_matches('"').trim_matches('\'');
            is_absolute_value(value).then(|| format!(":{} {} = {value}", index + 1, key.trim()))
        })
        .collect()
}

// SEAM-WITNESS-DIAGNOSTIC: reads a checked-in file; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the committed cargo config carries no absolute path value
#[test]
fn the_committed_cargo_config_has_no_absolute_path_value() {
    let found = absolute_values(&config());
    assert!(
        found.is_empty(),
        ".cargo/config.toml sets absolute paths that only exist on one machine (put them in the \
         user-level ~/.cargo/config.toml or CARGO_TARGET_DIR):\n{}",
        found.join("\n")
    );
}

// SEAM-WITNESS-DIAGNOSTIC: reads a checked-in file; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the committed cargo config names no developer home directory, comments included
#[test]
fn the_committed_cargo_config_names_no_home_directory() {
    let found: Vec<String> = config()
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("/Users/") || line.contains("/home/"))
        .map(|(index, line)| format!(":{} {}", index + 1, line.trim()))
        .collect();
    assert!(
        found.is_empty(),
        ".cargo/config.toml names a developer's home directory:\n{}",
        found.join("\n")
    );
}

// SEAM-WITNESS-DIAGNOSTIC: feeds synthetic text to a pure function; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the absolute-path matcher fires on POSIX, home, UNC and drive paths and is silent on relative values (discriminator control)
#[test]
fn the_absolute_path_matcher_discriminates() {
    let text = "a = \"/abs/target\"\nb = \"~/x\"\nc = 'C:\\\\t'\nd = \"\\\\\\\\srv\\\\x\"\n\
                e = \"target\"\nf = \"scripts/test_runner.sh\"\ng = \"14.0\"\n# h = \"/in/comment\"\n";
    let found = absolute_values(text);
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(found
        .iter()
        .all(|line| !line.contains(" e ") && !line.contains(" f ")));
}
