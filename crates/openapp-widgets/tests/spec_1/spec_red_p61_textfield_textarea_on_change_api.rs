//! Source-presence witness for the Phase 6.1 `TextField::on_change` +
//! `TextArea::on_change` builder API (p61-02, work-area "A2-onchange").
//!
//! ## INTENTIONAL RED
//!
//! EXPECTED TO FAIL until phase6.1 p61-02 (`TextField::on_change` +
//! `TextArea::on_change` land).
//!
//! ## Gap (re-derived on 142b10c5)
//!
//! - `crates/openapp-widgets/src/text_field.rs:551` has `on_submit`
//!   (`pub fn on_submit(mut self, handler: impl FnMut(&str) + 'static) -> Self`)
//!   but NO `fn on_change` (`grep -n 'fn on_change'` returns nothing).
//! - `crates/openapp-widgets/src/text_area.rs` has NEITHER `on_submit` NOR
//!   `on_change` (Enter inserts a literal `\n` at ~line 1385; no submit handler
//!   exists at all).
//! - Spec (authoritative): `docs/WIDGETS.md:434` (TextField) and
//!   `docs/WIDGETS.md:506` (TextArea) both =
//!   `pub fn on_change(self, handler: impl Fn(&str) + 'static) -> Self;`.
//!
//! ## Why a source-presence witness
//!
//! `on_change` is ABSENT, so a BEHAVIORAL RED cannot compile against it
//! (greenfield idiom). This guard mirrors the established
//! `spec_red_p5_3_list_view_api.rs` shape: read the owning crate source via
//! `std::fs::read_to_string`, STRIP comments (`//` line AND `/* */` block),
//! normalize whitespace, and assert the FULL spec'd signature is present in
//! live code. It references NO crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and asserts
//! presence STRUCTURALLY — NOT a compile error, NOT a missing-file panic
//! dressed up as the assertion.
//!
//! The load-bearing BEHAVIORAL acceptance (committed-edit fires `on_change`
//! with the new plaintext; caret-only move does NOT fire; a cancelled IME
//! pre-edit fires nothing) is authored by the EXECUTION maker once the API
//! exists — NOT here. See the observable in
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` (work-area A2-onchange).
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED now because neither method exists. Greens on the SAME commit p61-02
//! adds `TextField::on_change` (text_field.rs) AND `TextArea::on_change`
//! (text_area.rs) with the spec'd `impl Fn(&str) + 'static -> Self` shape.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment or commented-out stub cannot false-GREEN. The spec'd signature
//! fragments are pinned as the FULL signature, not a loose substring.
//!
//! ## AP#18 revert-replay
//!
//! Deleting the landed `TextField::on_change` re-REDs Guard 1; deleting the
//! landed `TextArea::on_change` re-REDs Guard 2. Each guard is independent.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. RED on `main` is the point — flip it
//! GREEN only by landing the real p61-02 production wiring.
//!
//! ## Registry
//! docs/build/phase6.1-AppPrimitives/INDEX.md (work-area A2-onchange,
//! source-presence registry entry).

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — `TextField::on_change` lands in
//           crates/openapp-widgets/src/text_field.rs with the spec'd shape:
//           `pub fn on_change(self, handler: impl Fn(&str) + 'static) -> Self`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn text_field_has_no_on_change_builder_and_publishes_text_signal() {
    let src = match try_read_relative("src/text_field.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/text_field.rs — \
             re-anchor this witness if the crate moved. (INDEX \
             docs/build/phase6.1-AppPrimitives/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The builder fn name + receiver (`self`-by-value, matching the documented
    // `pub fn on_change(self, ...) -> Self` builder surface at WIDGETS.md:434).
    // `normalize_ws` only collapses runs of whitespace to single spaces — it
    // does NOT pad punctuation — so `on_change(self` stays adjacent (mirrors how
    // the real `on_submit(mut self` normalizes in this same file).
    // OWNER RULING #1 (audit 2026-09, A6-15) INVERTS the p61-02 pin: the
    // committed text is STATE on `text_signal()` — there is NO `on_change`
    // callback builder, and a resurrected one re-REDs this.
    assert!(
        !(norm.contains("pub fn on_change(self") || norm.contains("pub fn on_change(mut self")),
        "owner ruling #1: src/text_field.rs must NOT declare a `pub fn on_change(..)` \
         callback builder — the committed text is published on `text_signal()` \
         (observe it with an `effect`)."
    );
    // The `text_signal()` accessor IS the change channel; it lends `TextView` and explicit
    // snapshots.
    assert!(
        norm.contains("pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView>"),
        "owner ruling #1: TextField's change channel is `text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView>` \
         on the handle; the accessor is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `TextArea::on_change` lands in
//           crates/openapp-widgets/src/text_area.rs with the same spec'd shape:
//           `pub fn on_change(self, handler: impl Fn(&str) + 'static) -> Self`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn text_area_has_no_on_change_builder_and_publishes_text_signal() {
    let src = match try_read_relative("src/text_area.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/text_area.rs — \
             re-anchor this witness if the crate moved. (INDEX \
             docs/build/phase6.1-AppPrimitives/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        !(norm.contains("pub fn on_change(self") || norm.contains("pub fn on_change(mut self")),
        "owner ruling #1: src/text_area.rs must NOT declare a `pub fn on_change(..)` \
         callback builder — the committed text is published on `text_signal()`."
    );
    assert!(
        norm.contains("pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView>"),
        "owner ruling #1: TextArea's change channel is `text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView>` \
         on the handle; the accessor is absent in live code."
    );
}
