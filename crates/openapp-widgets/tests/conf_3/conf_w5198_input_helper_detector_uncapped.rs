//! Card `w5-198` (RED-first) — the w6-06b4 input-helper detector inspects the
//! WHOLE body of a __test-support fn.
//!
//! The detector (support/w606_source_census.rs) flagged a consumer-local input
//! wrapper only up to three statements (`direct_input_wrapper`), and a
//! delegating helper only up to three (`delegating_input_helpers`): a wrapper
//! long enough was invisible — a ledger by another name. Fifteen such wrappers
//! hid under the cap (the w6-05b1 report, "The w6-06b4 ruling"). The control
//! arm pins a long wrapper and a long delegating helper as findings, and a long
//! scenario that asserts as not one. (conf_7, the detector's home family, is
//! at its line cap; this arm loads the same census module.)
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use super::w606_source_census as census;

// SEAM-TEST-TAXONOMY: cell=TEST-DOORS × L2; kind=guard; mechanism=w5-198 — the w6-06b4 input-helper detector inspects every statement of a __test-support fn: a wrapper of six injections and ticks, and a helper that computes three values before delegating to it, are input helpers; precondition: a long scenario that asserts is not
#[test]
fn the_input_helper_detector_sees_wrappers_of_any_length() {
    let source = r#"
    fn clear_text(h: &mut HeadlessHarness<WidgetApp>) {
        let _ = h.press_key(Key::Tab);
        h.tick_n(2);
        let _ = h.chord(Modifiers::CMD, Key::Character("a".into()));
        h.tick_n(2);
        let _ = h.press_key(Key::Backspace);
        h.tick_n(4);
    }
    fn left_click(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
        let down = input_recipe::MouseDown { pos, button: MouseButton::Left, modifiers: Default::default(), click_count: 1 }.build();
        let _ = h.dispatch_event(&down);
        let up = input_recipe::MouseUp { pos, button: MouseButton::Left, modifiers: Default::default() }.build();
        let _ = h.dispatch_event(&up);
    }
    fn click_cell(h: &mut HeadlessHarness<WidgetApp>, row: usize, col: usize) {
        let x = col as f32 * 40.0;
        let y = row as f32 * 20.0;
        let pos = Point::new(x, y);
        left_click(h, pos)
    }
    fn scenario(h: &mut HeadlessHarness<WidgetApp>) {
        let _ = h.press_key(Key::Tab);
        h.tick_n(2);
        let _ = h.press_key(Key::Tab);
        h.tick_n(2);
        assert_eq!(h.focused_widget(), None);
    }"#;
    let rows = census::inspect("crates/sample/tests/long_wrappers.rs", source);
    let flagged = |name: &str| {
        rows.iter()
            .any(|row| row.kind == "local-input-helper" && row.owner == name)
    };
    assert!(
        flagged("clear_text"),
        "a six-statement wrapper of injections and ticks is an input helper: {rows:?}"
    );
    assert!(
        flagged("left_click"),
        "a four-statement build-and-dispatch gesture is an input helper: {rows:?}"
    );
    assert!(
        flagged("click_cell"),
        "a helper computing three values before delegating is an input helper: {rows:?}"
    );
    assert!(
        !flagged("scenario"),
        "precondition: a scenario that asserts is not an input helper: {rows:?}"
    );
}
