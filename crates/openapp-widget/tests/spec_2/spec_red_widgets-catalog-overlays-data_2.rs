//! HARD-RED architecture-conformance guards for documented-but-missing Phase 4
//! overlay APIs in the `openapp-widget` crate (Popup / Tooltip, WIDGETS.md §24).
//!
//! Each test reads the owning source file via CARGO_MANIFEST_DIR and asserts the
//! DOCUMENTED symbol/signature is present. They COMPILE today (no nonexistent
//! symbol is referenced in code) and FAIL today (the symbols are absent); they
//! turn GREEN when the feature is implemented per docs/WIDGETS.md §24.

use std::fs;

fn popup_src() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/popup.rs"))
        .expect("crates/openapp-widget/src/popup.rs must be readable")
}

// SPEC-RED: Popup::offset(self, offset: Point) -> Self — ARCH docs/WIDGETS.md §24 L980
// status=missing: popup.rs builder has no `offset` method (offset lives inside
// each PopupAnchor variant). Source-presence guard.
#[test]
fn popup_offset_builder_method_exists() {
    let src = popup_src();
    let has_offset_fn = src.contains("fn offset");
    let has_point_arg = src.contains("offset: Point") || src.contains("offset : Point");
    assert!(
        has_offset_fn && has_point_arg,
        "WIDGETS.md §24 L980 specifies `Popup::offset(self, offset: Point) -> Self`, \
         but crates/openapp-widget/src/popup.rs has no such builder method \
         (has_offset_fn={has_offset_fn}, has_point_arg={has_point_arg}). \
         Offset is currently only a field inside PopupAnchor variants."
    );
}

// A tooltip is declared through
// `MountCtx::tooltip`; the window's `TooltipOverlay` places and times it.
// Inverted: popup.rs carries no Tooltip type (the whole census is
// openapp-widgets conf_8 `conf_w531_one_tooltip_door`).
#[test]
fn tooltip_carrier_is_a_tombstone() {
    let src = popup_src();
    let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
    let live = lexed
        .without_comments()
        .lines()
        .any(|l| l.contains("struct Tooltip") || l.contains("impl Tooltip"));
    assert!(
        !live,
        "[w5-31] crates/openapp-widget/src/popup.rs declares a `Tooltip` carrier again"
    );
}
