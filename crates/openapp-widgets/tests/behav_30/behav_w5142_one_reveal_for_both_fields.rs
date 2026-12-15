//! **One reveal for both single-line fields, and it counts the caret** (card
//! `w5-142`).
//!
//! A single-line field keeps its caret in view by scrolling an overflowing
//! line (the "reveal"). TextField and RichTextField each carried their own
//! copy of the arithmetic, and both revealed the caret's glyph x only: a caret
//! at the end of a line that fills the field stood its own width outside the
//! content box (RichTextField: outside the field; TextField: 1 px into its
//! border — measured, card `w5-142`).
//!
//! The reveal is ONE function, `editor::reveal::field_offset`, which
//! counts the caret's width in the reveal and in the scroll range. This source
//! arm (AP#15, source presence) holds that both fields call it and neither
//! keeps its own reveal arithmetic. The behaviour is the w5-105a witness
//! (`behav_w5105a_the_caret_stays_inside_the_field`), re-pointed to each
//! field's real content box.
//!
//! RED before the card: two copies, no shared function.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

fn src(file: &str) -> String {
    std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).expect(file)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=TextField and RichTextField reveal the caret through the ONE shared editor::reveal::field_offset (which counts the caret's width), and neither keeps its own reveal arithmetic (`caret_in_box`)
#[test]
fn both_fields_reveal_the_caret_through_one_function() {
    let mut failures = Vec::new();
    let shared = src("editor/reveal.rs");
    if !shared.contains("pub(crate) fn field_offset(") {
        failures.push(
            "editor/reveal.rs: no `pub(crate) fn field_offset(` — the shared reveal".to_owned(),
        );
    }
    for file in ["text_field.rs", "rich_text_field.rs"] {
        let s = src(file);
        let cut = s.find("#[cfg(test)]\nmod tests").unwrap_or(s.len());
        let s = &s[..cut];
        if !s.contains("editor::reveal::field_offset(") {
            failures.push(format!(
                "{file}: does not call `editor::reveal::field_offset(`"
            ));
        }
        if s.contains("caret_in_box") {
            failures.push(format!(
                "{file}: keeps its own reveal arithmetic (`caret_in_box`)"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-142] the fields' reveal is not the one shared function\n{}",
        failures.join("\n")
    );
}
