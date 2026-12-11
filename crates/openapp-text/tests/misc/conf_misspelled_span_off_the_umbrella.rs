//! `MisspelledSpan` is not public API: no umbrella item produces or takes
//! one. The squiggle spans are the editor widgets' internal state; an app
//! reaches spell-checking through `SpellCheckProvider` / `WordVerdict` and the
//! editors' `spellcheck` builders.
//!
//! The observable is the rendered public-API baseline `api/openapp.txt`
//! (`cargo xtask api-baseline --write`), the one record of what `openapp::`
//! resolves.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

#[test]
fn misspelled_span_is_not_on_the_umbrella() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    let api =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    // A trait's implementer list (`openapp::Trait: impl Trait for <crate path>`)
    // shows every implementer, on the umbrella or not; any other mention is an
    // item or a signature an app would reach it through.
    let lines: Vec<&str> = api
        .lines()
        .filter(|line| line.contains("MisspelledSpan"))
        .filter(|line| {
            !line
                .split_once(": ")
                .is_some_and(|(_, rest)| rest.starts_with("impl "))
                || line.starts_with("openapp::MisspelledSpan")
        })
        .collect();
    assert!(
        lines.is_empty(),
        "the umbrella still exports `MisspelledSpan`, which no public item produces or takes: {lines:?}"
    );
}
