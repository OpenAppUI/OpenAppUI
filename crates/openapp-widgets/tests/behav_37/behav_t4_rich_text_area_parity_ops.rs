//! **T4 word-processor parity — `RichTextArea` run-level style ops.**
//!
//! The CoWriter-on-OpenApp port's per-run `RunStyle` is family / size / color /
//! bold / italic / underline / strikethrough / superscript / subscript /
//! highlight / link. `RichTextArea`'s handle carries the programmatic ops for
//! the valued axes (`set_color`, `set_highlight`, `set_font_family`,
//! `set_run_font_size`) and the format toggles (`toggle_format`) beside the
//! Cmd+B/I/U keyboard toggles.
//!
//! Each witness drives the REAL production method and asserts on the model's
//! run list read straight back via `StyledTextModel::style_at` (the same
//! observable the p6-05a colour witnesses use — never a return value, so a
//! band-aid that returns the right thing without mutating the model FAILS).
//!
//! Contract (documented at the handle doors):
//! SELECTION-ONLY (a collapsed caret is a no-op — RichTextArea has NO
//! pending-at-caret slot, unlike RichDocArea/T3), programmatic (stays live
//! under `read_only`), undoable + idempotent through `StyledString::set_style`.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, RichStyle, RunFormat, StyledString,
    StyledTextModel, TextModel,
};
use openapp_widgets::{rich_text_area, RichTextArea, RichTextAreaHandle};
use openapp_widgets_testkit::EditorProbeExt as _;

use openapp_widgets_testkit::on_main;

/// Build a `RichTextArea<StyledString>` over `text`, install the caret via the
/// production register path (so `apply_*` can resolve a selection), and return
/// the live area. Caller sets the selection then drives the op.
fn build_area(text: &str) -> (RichTextArea<StyledString>, RichTextAreaHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();
    let builder = rich_text_area(StyledString::with_text(text, RichStyle::plain()));
    let handle = builder.handle();
    let area = builder.build();
    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);
    (area, handle)
}

/// Select the whole model (USV `0..len`) so a valued op has a span to write.
fn select_all(area: &RichTextArea<StyledString>) {
    let usv_len = {
        let m = area.model_rc_for_test();
        let m = m.borrow();
        m.byte_to_caret_pos(m.len())
    };
    let caret = area.probe().caret().expect("caret installed post-register");
    caret.set_position(CaretPos(0));
    caret.set_selection(CaretPos(0)..usv_len);
}

/// Collapse the caret at USV `pos` (no selection).
fn collapse_at(area: &RichTextArea<StyledString>, pos: usize) {
    let caret = area.probe().caret().expect("caret installed post-register");
    caret.set_position(CaretPos(pos));
}

/// The owned `RichStyle` at byte `pos` of the bound model.
fn style_at(area: &RichTextArea<StyledString>, pos: usize) -> RichStyle {
    area.model_rc_for_test()
        .borrow()
        .style_at(BytePos(pos))
        .clone()
}

const YELLOW: Color = Color::rgb(0xFF, 0xE0, 0x40);

// ── apply_highlight ──────────────────────────────────────────────────────

#[test]
fn apply_highlight_sets_then_clears_over_selection() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        handle.set_highlight(Some(YELLOW));
        assert_eq!(
            style_at(&area, 0).highlight,
            Some(YELLOW),
            "apply_highlight(Some) sets the per-run highlight wash"
        );
        // Untouched sibling axes stay default.
        assert_eq!(
            style_at(&area, 0).color,
            None,
            "highlight must not touch color"
        );
        handle.set_highlight(None);
        assert_eq!(
            style_at(&area, 0).highlight,
            None,
            "apply_highlight(None) clears the wash back to inherit"
        );
    });
}

#[test]
fn apply_highlight_collapsed_caret_is_noop() {
    on_main(|| {
        let (area, handle) = build_area("abc");
        collapse_at(&area, 1);
        handle.set_highlight(Some(YELLOW));
        assert_eq!(
            style_at(&area, 0).highlight,
            None,
            "apply_highlight over a collapsed caret must be a no-op (no pending slot)"
        );
    });
}

// ── apply_font_family ────────────────────────────────────────────────────

#[test]
fn apply_font_family_sets_normalizes_empty_and_clears() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        handle.set_font_family(Some("Menlo".to_string()));
        assert_eq!(
            style_at(&area, 0).font_family.as_deref(),
            Some("Menlo"),
            "apply_font_family(Some) sets the per-run family override"
        );
        // Empty string is a footgun → normalized to None (hardened surface).
        handle.set_font_family(Some(String::new()));
        assert_eq!(
            style_at(&area, 0).font_family,
            None,
            "apply_font_family(Some(\"\")) must normalize to None (no nameless family stored)"
        );
        handle.set_font_family(Some("Helvetica Neue".to_string()));
        assert_eq!(
            style_at(&area, 0).font_family.as_deref(),
            Some("Helvetica Neue")
        );
        handle.set_font_family(None);
        assert_eq!(
            style_at(&area, 0).font_family,
            None,
            "apply_font_family(None) clears the override"
        );
    });
}

// ── apply_run_font_size (hardened) ───────────────────────────────────────

#[test]
fn apply_run_font_size_sets_and_clears() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        handle.set_run_font_size(Some(20.0));
        assert_eq!(
            style_at(&area, 0).font_size,
            Some(20.0),
            "apply_run_font_size(Some) sets the per-run size override"
        );
        handle.set_run_font_size(None);
        assert_eq!(
            style_at(&area, 0).font_size,
            None,
            "apply_run_font_size(None) clears the override"
        );
    });
}

#[test]
fn apply_run_font_size_rejects_garbage() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0] {
            handle.set_run_font_size(Some(bad));
            assert_eq!(
                style_at(&area, 0).font_size,
                None,
                "apply_run_font_size(Some({bad})) must be rejected — nothing stored"
            );
        }
        // A finite positive size still lands after the rejections.
        handle.set_run_font_size(Some(12.5));
        assert_eq!(
            style_at(&area, 0).font_size,
            Some(12.5),
            "a finite positive size lands after garbage is rejected"
        );
    });
}

// ── superscript / subscript toggles with exclusivity ─────────────────────

#[test]
fn toggle_superscript_flips_and_is_reversible() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        handle.toggle_format(RunFormat::Superscript);
        assert!(
            style_at(&area, 0).superscript,
            "toggle turns superscript ON"
        );
        assert!(!style_at(&area, 0).subscript, "subscript stays off");
        handle.toggle_format(RunFormat::Superscript);
        assert!(
            !style_at(&area, 0).superscript,
            "re-toggle turns superscript back OFF"
        );
    });
}

#[test]
fn toggle_superscript_clears_subscript_and_vice_versa() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        // Establish subscript, then toggle superscript ON → subscript must clear.
        handle.toggle_format(RunFormat::Subscript);
        assert!(style_at(&area, 0).subscript, "subscript on");
        handle.toggle_format(RunFormat::Superscript);
        assert!(style_at(&area, 0).superscript, "superscript on");
        assert!(
            !style_at(&area, 0).subscript,
            "enabling superscript must CLEAR subscript (mutual exclusion, decision 3)"
        );
        // And the reverse: toggle subscript ON → superscript clears.
        handle.toggle_format(RunFormat::Subscript);
        assert!(style_at(&area, 0).subscript, "subscript on again");
        assert!(
            !style_at(&area, 0).superscript,
            "enabling subscript must CLEAR superscript"
        );
    });
}

#[test]
fn script_toggles_collapsed_caret_is_noop() {
    on_main(|| {
        let (area, handle) = build_area("abc");
        collapse_at(&area, 1);
        handle.toggle_format(RunFormat::Superscript);
        handle.toggle_format(RunFormat::Subscript);
        let s = style_at(&area, 0);
        assert!(
            !s.superscript && !s.subscript,
            "script toggles over a collapsed caret must be a no-op (no pending slot)"
        );
    });
}

// ── undo restores the run list byte-identical (StyledString styled undo) ──

#[test]
fn new_ops_are_undoable() {
    on_main(|| {
        let (area, handle) = build_area("hello");
        select_all(&area);
        handle.set_run_font_size(Some(20.0));
        handle.set_highlight(Some(YELLOW));
        handle.toggle_format(RunFormat::Superscript);
        let styled = style_at(&area, 0);
        assert_eq!(styled.font_size, Some(20.0));
        assert_eq!(styled.highlight, Some(YELLOW));
        assert!(styled.superscript);
        // Three undos peel the three edits back to plain.
        assert!(area.undo_for_test(), "undo the superscript toggle");
        assert!(!style_at(&area, 0).superscript, "superscript undone");
        assert!(area.undo_for_test(), "undo the highlight");
        assert_eq!(style_at(&area, 0).highlight, None, "highlight undone");
        assert!(area.undo_for_test(), "undo the run size");
        assert_eq!(style_at(&area, 0).font_size, None, "run size undone");
        assert_eq!(style_at(&area, 0), RichStyle::plain(), "back to plain");
        // …and three redos replay the edits forward again (the redo sibling
        // seam) — the round-trip proves the redo stack carries the styled ops.
        assert!(area.redo_for_test(), "redo the run size");
        assert_eq!(style_at(&area, 0).font_size, Some(20.0), "run size redone");
        assert!(area.redo_for_test(), "redo the highlight");
        assert_eq!(
            style_at(&area, 0).highlight,
            Some(YELLOW),
            "highlight redone"
        );
        assert!(area.redo_for_test(), "redo the superscript toggle");
        assert!(style_at(&area, 0).superscript, "superscript redone");
    });
}
