//! `scripts/skia_prebuilt.py fetch` works for a reader without GitHub
//! credentials.
//!
//! The prebuilt Skia archives are release assets of the repository named by
//! the script's one default (`RELEASE_REPO`, overridable with `--repo`). A
//! reader following the build steps downloads them over plain HTTPS; the
//! consumer path needs no authenticated `gh`, and the script does not tell the
//! reader that the repository is private.

use std::path::PathBuf;

fn script() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/skia_prebuilt.py");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The body of the top-level Python function `name` (up to the next top-level
/// statement).
fn function_body(source: &str, name: &str) -> String {
    let head = format!("def {name}(");
    let start = source
        .find(&head)
        .unwrap_or_else(|| panic!("scripts/skia_prebuilt.py has no `{head}`"));
    let rest = &source[start + head.len()..];
    let end = rest
        .match_indices('\n')
        .map(|(at, _)| at + 1)
        .find(|&at| {
            rest[at..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace() && c != '#')
        })
        .unwrap_or(rest.len());
    rest[..end].to_owned()
}

/// Every helper `cmd_fetch` calls must stay off `gh`, so the check follows the
/// download helper by name.
fn fetch_path(source: &str) -> String {
    let mut text = function_body(source, "cmd_fetch");
    if source.contains("def download_release_assets(") {
        text.push_str(&function_body(source, "download_release_assets"));
    }
    text
}

// SEAM-WITNESS-DIAGNOSTIC: reads a checked-in script; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=skia_prebuilt.py fetch downloads release assets over unauthenticated HTTPS, never through gh
#[test]
fn fetch_downloads_without_gh() {
    let source = script();
    let fetch = fetch_path(&source);
    assert!(
        !fetch.contains("\"gh\""),
        "`skia_prebuilt.py fetch` shells out to `gh`, which needs an authenticated GitHub CLI; \
         a reader must be able to download the release assets over plain HTTPS:\n{fetch}"
    );
    assert!(
        fetch.contains("urllib.request") || fetch.contains("download_release_assets("),
        "`skia_prebuilt.py fetch` has no HTTPS download path:\n{fetch}"
    );
}

// SEAM-WITNESS-DIAGNOSTIC: reads a checked-in script; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=skia_prebuilt.py names its release repository once, as the --repo default, and never calls it private
#[test]
fn the_release_repository_is_one_named_default() {
    let source = script();
    assert!(
        !source.to_lowercase().contains("is private"),
        "scripts/skia_prebuilt.py still tells the reader the repository is private"
    );
    assert!(
        source.contains("\nRELEASE_REPO = \""),
        "scripts/skia_prebuilt.py has no `RELEASE_REPO` constant naming the repository that hosts the archives"
    );
    let literal = source
        .split("\nRELEASE_REPO = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("RELEASE_REPO value");
    assert_eq!(
        source.matches(literal).count(),
        1,
        "`{literal}` is spelled more than once; every use goes through RELEASE_REPO"
    );
    let fetch = function_body(&source, "main");
    assert!(
        fetch.contains("default=RELEASE_REPO"),
        "`fetch --repo` does not default to RELEASE_REPO"
    );
}
