//! hu-06 — TRANSLATOR-PATH INPUT WITNESS
//! (docs/build/harness-upgrade/hu-06-translator-path-input.md).
//!
//! The harness no longer hand-stamps `UiEvent`s (the `double_click_at` helper
//! literally hard-codes `click_count: 2`). `HeadlessHarness::raw_mouse` /
//! `raw_key` / `raw_scroll` feed raw input through the SAME production
//! `TranslateState` a live winit event takes: the multi-click `click_count` is
//! synthesized by the production `ClickCounter`, whose double-click window is
//! now read from `openapp_platform::clock::now()` — the harness clock — and the
//! `TextInput` suppression gate (`text_input_payload`) runs on the real key
//! path. Every observable below is widget/model state the mechanism must
//! PRODUCE, never the translator's own counters, return values or trace events.
//!
//! Band-aid-immune observables (AP#15):
//!
//!   (1) MULTI-CLICK ON THE HARNESS CLOCK — two presses at the same point with
//!       `advance(100 ms)` between them (inside the translator's double-click
//!       window) mint `click_count 2` on the SECOND press, which selects the
//!       word under it (`rich_text_field("alpha beta")` caret selection
//!       `Some(0..5)`). The count is not hand-supplied — it comes out of the
//!       `ClickCounter` fed by `raw_mouse`.
//!   (2) THE WINDOW IS THE HARNESS CLOCK — the SAME two presses with
//!       `advance(900 ms)` between them (outside the window) mint `click_count
//!       1` on the second press: a collapsed caret, no selection. This is the
//!       clock-routing pin — the 900 ms only elapses on the synthetic clock, so
//!       a translator that still read wall-clock `Instant::now()` would see the
//!       two presses microseconds apart and STILL select the word.
//!   (3) SUMMED SCROLL DELTAS MOVE THE OFFSET — a `Started`/`Moved`/`Ended`
//!       scroll burst of `dy = 40` each through `raw_scroll` advances
//!       `ScrollController.offset.y` by the summed 120 logical px.
//!   (4) THE KEY TEXT-GATE RUNS ON THE REAL PATH — `raw_key` of a plain letter
//!       emits `KeyDown` + `TextInput` and inserts the letter; a `Cmd`-chorded
//!       letter is text-suppressed (only `KeyDown`), so `Cmd+A` selects all and
//!       inserts NOTHING.
//!
//! The 100 ms / 900 ms durations bracket the translator's `ClickCounter`
//! double-click window (its private `INTERVAL`, 500 ms) from either side
//! without re-declaring the constant, so the witness survives a reasonable
//! change of that default.
//!
//! AP#18 revert-replay: reverting the `crate::clock::now()` routing in
//! `ClickCounter::observe_press` (back to `std::time::Instant::now()`) re-REDs
//! observable (2) at its genuine assertion — the 900 ms-apart presses would
//! again be microseconds apart in wall time and mint `click_count 2`, selecting
//! the word instead of leaving a collapsed caret.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::{mount, on_main};

use std::time::Duration;

use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, ScrollPhase};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widgets::{column, rich_text_field, scroll_area, text, text_field, ScrollController};

const SIZE: Size = Size {
    width: 320.0,
    height: 240.0,
};

#[test]
fn two_presses_inside_the_double_click_window_select_the_word() {
    on_main(|| {
        let builder = rich_text_field(StyledString::with_text("alpha beta", RichStyle::plain()));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        let b = h.widget_bounds(id).expect("field bounds");
        let pt = Point::new(b.origin.x + 12.0, b.origin.y + b.size.height / 2.0);

        // First press/release: focuses + places a collapsed caret (count 1).
        h.raw_mouse(MouseButton::Left, true, pt, Modifiers::NONE);
        h.raw_mouse(MouseButton::Left, false, pt, Modifiers::NONE);
        // Well inside the double-click window on the synthetic clock.
        h.advance(Duration::from_millis(100));
        // Second press: the translator's ClickCounter mints count 2.
        h.raw_mouse(MouseButton::Left, true, pt, Modifiers::NONE);
        h.raw_mouse(MouseButton::Left, false, pt, Modifiers::NONE);

        assert_eq!(
            handle.caret().and_then(|c| c.selection()),
            Some(0..5),
            "the second press carried click_count 2 THROUGH the translator's window, \
             selecting the word 'alpha'"
        );
    });
}

#[test]
fn two_presses_outside_the_double_click_window_leave_a_collapsed_caret() {
    on_main(|| {
        let builder = rich_text_field(StyledString::with_text("alpha beta", RichStyle::plain()));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        let b = h.widget_bounds(id).expect("field bounds");
        let pt = Point::new(b.origin.x + 12.0, b.origin.y + b.size.height / 2.0);

        h.raw_mouse(MouseButton::Left, true, pt, Modifiers::NONE);
        h.raw_mouse(MouseButton::Left, false, pt, Modifiers::NONE);
        // Past the double-click window on the synthetic clock. Only the harness
        // clock advances — wall time does not — so this is the load-bearing pin
        // that the multi-click window reads `clock::now()`.
        h.advance(Duration::from_millis(900));
        h.raw_mouse(MouseButton::Left, true, pt, Modifiers::NONE);
        h.raw_mouse(MouseButton::Left, false, pt, Modifiers::NONE);

        assert_eq!(
            handle.caret().and_then(|c| c.selection()),
            None,
            "past the window the second press is click_count 1 — a collapsed caret, no word select"
        );
    });
}

#[test]
fn raw_scroll_burst_moves_the_offset_by_the_summed_deltas() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let c = ctrl.clone();
        let mut h = mount(SIZE, move || {
            let mut col = column();
            for i in 0..60 {
                col = col.child(text(format!("row {i}")));
            }
            scroll_area(col).with_controller(c)
        });
        assert_eq!(ctrl.offset_signal().peek().y, 0.0, "starts at the top");

        let pt = Point::new(SIZE.width / 2.0, SIZE.height / 2.0);
        h.raw_scroll(ScrollPhase::Started, 0.0, 40.0, pt, Modifiers::NONE);
        h.raw_scroll(ScrollPhase::Moved, 0.0, 40.0, pt, Modifiers::NONE);
        h.raw_scroll(ScrollPhase::Ended, 0.0, 40.0, pt, Modifiers::NONE);

        let y = ctrl.offset_signal().peek().y;
        assert!(
            (y - 120.0).abs() < 0.01,
            "the three-phase burst summed its 40 px deltas into the offset, got {y}"
        );
    });
}

#[test]
fn raw_key_inserts_text_but_command_chords_are_suppressed() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hi".to_string(),
        )));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        h.click(id);
        handle.caret_to_end();
        h.tick_until_idle();

        // A plain letter emits KeyDown + TextInput; the field inserts it.
        h.raw_key(
            Key::Character("x".to_string()),
            true,
            Modifiers::NONE,
            Some("x"),
        );
        h.raw_key(
            Key::Character("x".to_string()),
            false,
            Modifiers::NONE,
            None,
        );
        assert_eq!(
            handle.text(),
            "hix",
            "a plain letter through raw_key reaches the field as text"
        );

        // Cmd+A: the text-gate suppresses the TextInput, only KeyDown flows —
        // select-all, and NO 'a' inserted.
        h.raw_key(
            Key::Character("a".to_string()),
            true,
            Modifiers::ACCELERATOR,
            Some("a"),
        );
        h.raw_key(
            Key::Character("a".to_string()),
            false,
            Modifiers::ACCELERATOR,
            None,
        );
        assert_eq!(
            handle.caret().and_then(|c| c.selection()),
            Some(0..3),
            "Cmd+A through raw_key selects the whole text"
        );
        assert_eq!(
            handle.text(),
            "hix",
            "the command chord inserted no character — the real text-gate ran"
        );
    });
}
