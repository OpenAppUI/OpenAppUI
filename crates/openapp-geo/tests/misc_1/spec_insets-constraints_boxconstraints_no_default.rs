//! W8 — `BoxConstraints` intentionally does NOT implement `Default`.
//!
//! src/constraints.rs:14-16 documents the deliberate omission: a zero-min /
//! zero-max default "would silently swallow bugs in callers that forgot to set
//! max." This guard catches a future accidental `#[derive(Default)]` or
//! `impl Default for BoxConstraints` that would re-introduce that footgun.
//!
//! A *negative* trait bound (`BoxConstraints: !Default`) cannot be asserted at
//! the type level without `static_assertions` (not a workspace dep), so this
//! uses a SOURCE-PRESENCE guard, consistent with the shipped `spec_red_*`
//! files.
//!
//! CLASSIFICATION: GREEN_COVERAGE (regression guard — no `Default` today).

use std::fs;

#[test]
fn box_constraints_does_not_derive_or_impl_default() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/constraints.rs");
    let src = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));

    // 1) No explicit `impl Default for BoxConstraints`.
    let normalized: String = src.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        !normalized.contains("impl Default for BoxConstraints"),
        "BoxConstraints must NOT impl Default (src/constraints.rs:14-16): a \
         zero-min/zero-max default silently swallows caller bugs."
    );

    // 2) The `BoxConstraints` derive line must not list `Default`. Locate the
    //    `#[derive(...)]` that immediately precedes `pub struct BoxConstraints`
    //    and check it. This is robust to other derives in the file.
    let struct_marker = "pub struct BoxConstraints";
    let struct_pos = src
        .find(struct_marker)
        .unwrap_or_else(|| panic!("`{struct_marker}` not found in {path}"));
    let preamble = &src[..struct_pos];
    let derive_pos = preamble
        .rfind("#[derive(")
        .unwrap_or_else(|| panic!("no #[derive(...)] precedes {struct_marker} in {path}"));
    let derive_close = preamble[derive_pos..]
        .find(')')
        .map(|off| derive_pos + off)
        .unwrap_or_else(|| panic!("unterminated #[derive( before {struct_marker} in {path}"));
    let derive_line = &preamble[derive_pos..=derive_close];
    assert!(
        !derive_line.contains("Default"),
        "BoxConstraints derive line `{derive_line}` must NOT include `Default` \
         (src/constraints.rs:14-16)."
    );
}
