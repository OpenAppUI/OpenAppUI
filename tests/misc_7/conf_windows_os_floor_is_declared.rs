//! The Windows floor is declared once and every statement of it agrees.
//!
//! macOS has one pinned floor (`MACOSX_DEPLOYMENT_TARGET` in
//! `.cargo/config.toml` `[env]`). The Windows floor sits next to it as
//! `OPENAPP_WINDOWS_MIN_BUILD` (a Windows 10/11 build number), the
//! application manifest's `supportedOS` set is exactly the one GUID that build
//! belongs to (Windows 10 and 11 share it), and `CONTRIBUTING.md` names the
//! same build number.

use std::path::{Path, PathBuf};

const FLOOR_KEY: &str = "OPENAPP_WINDOWS_MIN_BUILD";
/// The `supportedOS` GUID of Windows 10 and Windows 11.
const WINDOWS_10_GUID: &str = "{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}";
/// The first Windows 10 build.
const WINDOWS_10_FIRST_BUILD: u32 = 10240;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The declared floor: `OPENAPP_WINDOWS_MIN_BUILD = "<build>"` in the cargo
/// config's `[env]` table.
fn declared_floor(root: &Path) -> Option<u32> {
    let config = read(root, ".cargo/config.toml");
    let mut in_env = false;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_env = line == "[env]";
            continue;
        }
        if !in_env {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == FLOOR_KEY {
                return value.trim().trim_matches('"').parse().ok();
            }
        }
    }
    None
}

/// Every `supportedOS Id` in the manifest.
fn supported_os(manifest: &str) -> Vec<String> {
    manifest
        .split("<supportedOS Id=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_owned))
        .collect()
}

// SEAM-WITNESS-DIAGNOSTIC: reads checked-in files; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=one Windows floor is declared in the cargo config and the manifest's supportedOS set and CONTRIBUTING.md agree with it
#[test]
fn the_windows_floor_is_declared_once_and_agreed_on() {
    let root = root();
    let floor = declared_floor(&root).unwrap_or_else(|| {
        panic!(".cargo/config.toml [env] declares no {FLOOR_KEY} = \"<Windows build number>\"")
    });
    assert!(
        floor >= WINDOWS_10_FIRST_BUILD,
        "{FLOOR_KEY} = {floor} is below the first Windows 10 build; the manifest declares Windows 10/11 only"
    );
    let manifest = read(&root, "packaging/windows/openapp.manifest");
    assert_eq!(
        supported_os(&manifest),
        [WINDOWS_10_GUID],
        "the manifest's supportedOS set must be exactly the Windows 10/11 GUID the {floor} floor belongs to"
    );
    let contributing = read(&root, "CONTRIBUTING.md");
    assert!(
        contributing.contains(&format!("build {floor}")),
        "CONTRIBUTING.md does not name the Windows floor (build {floor})"
    );
}

// SEAM-WITNESS-DIAGNOSTIC: reads a checked-in file; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=only the cargo config sets the Windows floor (one source, like the macOS deployment target)
#[test]
fn only_the_cargo_config_sets_the_windows_floor() {
    let root = root();
    let mut setters = Vec::new();
    for rel in [".cargo/config.toml", "Cargo.toml", "rust-toolchain.toml"] {
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        for line in text.lines() {
            let code = line.split('#').next().unwrap_or("");
            if code.contains(FLOOR_KEY) && code.contains('=') {
                setters.push(rel);
            }
        }
    }
    assert_eq!(
        setters,
        [".cargo/config.toml"],
        "{FLOOR_KEY} must be set exactly once, in .cargo/config.toml [env]"
    );
}
