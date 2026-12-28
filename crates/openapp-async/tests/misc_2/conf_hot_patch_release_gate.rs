//! Code hot patching (`hot-patch`) loads machine code a dev server sends into
//! the running process, so it is development-only: a release build of an app
//! with the feature on does not compile, and the compiler error says why and
//! how to turn the feature off.
//!
//! - the refusal is ONE `compile_error!` in `openapp_async::hot_patch` (every
//!   hot-patch build compiles it: the umbrella's and `openapp-widget`'s
//!   `hot-patch` both enable `openapp-async/hot-patch`), keyed on the absence
//!   of `debug_assertions` (the condition `subsecond` patches under);
//! - its text names the risk (machine code from a dev server, full authority),
//!   says development-only, and says how to build without it;
//! - the feature matrix gate builds that world and passes only when the build
//!   FAILS with the rationale (scripts/feature_matrix_gate.py
//!   `RELEASE_REFUSALS`), so the refusal is proved by cargo, not only read.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `rel`'s code with comments blanked and whitespace collapsed to one space.
fn code(rel: &str) -> String {
    let path = workspace_root().join(rel);
    let lexed = openapp_test_source::walk::read_source(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    lexed
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The string literal of the `compile_error!` that follows `gate` in `code`.
fn refusal_text(code: &str, gate: &str) -> Option<String> {
    let at = code.find(gate)? + gate.len();
    let rest = code[at..]
        .trim_start()
        .strip_prefix("compile_error!(")?
        .trim_start();
    let body = rest.strip_prefix('"')?;
    // The literal ends at the first quote no backslash escapes.
    let mut escaped = false;
    for (at, c) in body.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some(body[..at].to_owned()),
            _ => escaped = false,
        }
    }
    None
}

const GATE: &str = r#"#[cfg(all(feature = "hot-patch", not(debug_assertions)))]"#;

// SEAM-TEST-TAXONOMY: cell=ASYNC×HotPatch; kind=source-arm; mechanism=the hot-patch client's module carries a compile_error! keyed on hot-patch without debug_assertions, and its text gives the security rationale and the way out
#[test]
fn a_release_build_with_hot_patch_is_a_compile_error_that_says_why() {
    let client = code("crates/openapp-async/src/hot_patch.rs");
    let text = refusal_text(&client, GATE).unwrap_or_else(|| {
        panic!("crates/openapp-async/src/hot_patch.rs has no `{GATE} compile_error!(\"…\")` at its module root")
    });
    let lower = text.to_lowercase();
    for need in [
        "machine code",
        "dev server",
        "development-only",
        "release",
        "--features hot-patch",
    ] {
        assert!(
            lower.contains(need),
            "the refusal must say `{need}`; it reads:\n{text}"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×HotPatch; kind=source-arm; mechanism=the feature matrix gate checks the umbrella in release with hot-patch and expects the compile_error's own rationale in the failure
#[test]
fn the_feature_matrix_proves_the_release_refusal() {
    let script = std::fs::read_to_string(workspace_root().join("scripts/feature_matrix_gate.py"))
        .expect("scripts/feature_matrix_gate.py");
    let start = script
        .find("RELEASE_REFUSALS = [")
        .expect("scripts/feature_matrix_gate.py names its refusal legs in RELEASE_REFUSALS");
    let end = script[start..]
        .find("\n]\n")
        .expect("RELEASE_REFUSALS closes at column 0");
    let legs = script[start..start + end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let leg = r#"("hot-patch-release", ["check", "-p", "openapp", "--release", "--features", "hot-patch"], "#;
    let at = legs
        .find(leg)
        .unwrap_or_else(|| panic!("RELEASE_REFUSALS has no `{leg}…` row:\n{legs}"));
    let expected = legs[at + leg.len()..]
        .strip_prefix('"')
        .and_then(|rest| rest.split('"').next())
        .expect("the row ends with the rationale text the failure must print");
    let client = code("crates/openapp-async/src/hot_patch.rs");
    let text = refusal_text(&client, GATE).unwrap_or_default();
    assert!(
        !expected.is_empty() && text.contains(expected),
        "the gate expects `{expected}` in the failure, but the compile_error! reads:\n{text}"
    );
}
