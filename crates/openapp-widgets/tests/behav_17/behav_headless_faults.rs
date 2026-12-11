//! **hu-10 — fault injection via `HeadlessHarness::faults()`.**
//!
//! Witness that the fault knobs a live window can suffer — but the
//! deterministic harness otherwise never reproduces — drive genuine downstream
//! widget / pixel / surface state, and that the harness's own oracles
//! discriminate a broken frame from a healthy one (never a mechanism counter or
//! return value):
//!
//! - **`swallow_damage_next()`** (load-bearing): with the fault armed, a
//!   keystroke's `assert_repaint_confined` PANICS — the frame still paints
//!   whole-canvas so a pixel changes, but the recorded damage is empty, so the
//!   changed pixel is proven unconfined. Without the fault the SAME keystroke
//!   passes: the oracle is shown to DISCRIMINATE.
//! - **`force_full_clear_next()`** (load-bearing): the next painted frame takes
//!   the whole-surface full-clear path (`last_frame_was_full_clear()` true) for
//!   exactly one frame, and the harness records the WHOLE window as that
//!   frame's damage instead of the edit sliver.
//! - **`slow_paint(100ms)`** (invariant): a stalled paint advances the clock
//!   inside the frame, yet the focused caret toggles the SAME number of times
//!   over the same clock span as without the fault — the interval driver
//!   re-anchors (timer.rs J3) and never bursts.
//! - **`drop_frames(n)`** (alias of `skip_paint_for`): the surface stays
//!   byte-identical across the skipped frames.
//! - **`stale_scale(2.0)`**: the app's paint/layout scale is pinned to 2.0 for
//!   exactly the next frame while the harness surface stays at 1.0, then
//!   restores.
//!
//! AP#18: reverting the `paint_one_frame` fault-consumption block (keeping this
//! witness) turns `swallow_damage_next` back into a no-op (the keystroke's
//! damage is recorded, so `assert_repaint_confined` no longer bites → the
//! swallow test's `is_err()` fails) and leaves `force_full_clear_next` inert
//! (`last_frame_was_full_clear()` stays false → RED).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use common::{mount, on_main};
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

const WINDOW: Size = Size {
    width: 320.0,
    height: 140.0,
};

/// Mount `column[ text("label"), text_field(content) ]`, focus the field
/// through the production click path (so the caret blink arms), and settle.
fn focused_field_harness(content: &str) -> HeadlessHarness<WidgetApp> {
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        content.to_string(),
    )));
    let handle = builder.handle();
    let field = builder.build();
    let mut h = mount(WINDOW, move || column().child(text("label")).child(field));
    let field_id = handle.widget_id().expect("the field minted a WidgetId");
    h.click(field_id);
    h.tick_until_idle();
    h
}

// ── (a) swallow_damage_next — the confinement oracle is shown to bite ────────

#[test]
fn swallow_damage_next_makes_the_confinement_oracle_bite() {
    on_main(|| {
        // Control: without the fault, a keystroke's repaint is confined to the
        // damage the frame reported — `assert_repaint_confined` returns cleanly.
        let mut ctrl = focused_field_harness("ab");
        ctrl.assert_repaint_confined(|h| h.type_str("x"));

        // Fault: swallow the frame's damage. The keystroke still paints
        // whole-canvas (an empty damage set falls through to a whole-tree
        // paint), so the 'x' glyph pixels change — but the recorded damage is
        // empty, so those pixels are unconfined and the oracle PANICS.
        let mut faulted = focused_field_harness("ab");
        faulted.faults().swallow_damage_next();
        let bit = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            faulted.assert_repaint_confined(|h| h.type_str("x"));
        }));
        assert!(
            bit.is_err(),
            "swallow_damage_next() must make assert_repaint_confined bite: the \
             keystroke changed pixels that the swallowed (empty) damage does not \
             cover. Without the fault the same gesture passed (control above)."
        );
    });
}

// ── (b) force_full_clear_next — one full-clear frame, whole-window damage ────

#[test]
fn force_full_clear_next_forces_exactly_one_full_clear_frame() {
    on_main(|| {
        let mut h = focused_field_harness("ab");
        assert!(
            h.partial_repaint_engaged(),
            "precondition: partial repaint must be engaged for a steady tick to \
             be distinguishable from a full clear"
        );

        // Reach steady state: a same-size tick that retains its pixels is NOT a
        // full clear.
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !h.last_frame_was_full_clear(),
            "precondition: a steady same-size tick is a partial repaint, not a \
             full clear"
        );

        // Arm the fault and drive a CONTENT edit on the forced frame: normally
        // the edit reports a caret/glyph sliver, but the forced full clear makes
        // the harness record the WHOLE window as this frame's damage.
        let before = h.damage_log().len();
        h.faults().force_full_clear_next();
        h.type_str("z");

        assert!(
            h.last_frame_was_full_clear(),
            "force_full_clear_next() must make the next painted frame take the \
             whole-surface full-clear path"
        );
        let this_frame = &h.damage_log()[before..];
        let whole_window = Rect {
            origin: Point::new(0.0, 0.0),
            size: WINDOW,
        };
        assert_eq!(
            this_frame.last().copied(),
            Some(whole_window),
            "the forced full-clear frame must record the whole window as its \
             damage, not the edit sliver a partial repaint would; got {this_frame:?}"
        );

        // Self-consumes: the next frame is a partial repaint again.
        h.tick();
        assert!(
            !h.last_frame_was_full_clear(),
            "force_full_clear_next() forces EXACTLY one frame; the following tick \
             is a partial repaint again"
        );
    });
}

// ── (c) slow_paint — the blink never bursts on catch-up ─────────────────────

/// Advance in 16 ms steps until the synthetic clock has moved forward by
/// `span`, counting how many times the focused caret's `visible` state flipped.
fn count_caret_toggles_over_span(h: &mut HeadlessHarness<WidgetApp>, span: Duration) -> usize {
    let start = h.now();
    let mut last = h
        .focused_caret_visible()
        .expect("a caret-bearing field is focused");
    let mut toggles = 0usize;
    while h.now().duration_since(start) < span {
        let _ = h.advance(Duration::from_millis(16));
        let cur = h
            .focused_caret_visible()
            .expect("a caret-bearing field is focused");
        if cur != last {
            toggles += 1;
            last = cur;
        }
    }
    toggles
}

#[test]
fn slow_paint_does_not_burst_the_caret_blink() {
    on_main(|| {
        // Control run — no fault. Count blink toggles over a fixed clock span.
        set_reduce_motion_for_test(false);
        let mut ctrl = focused_field_harness("hello");
        let control = count_caret_toggles_over_span(&mut ctrl, Duration::from_millis(1100));
        assert!(
            control >= 1,
            "precondition: a focused caret must blink over ~1.1s; got {control} toggles"
        );

        // Fault run — every frame's paint stalls the clock by 100 ms. Over the
        // SAME clock span the caret must toggle the SAME number of times: the
        // interval re-anchors (J3) and never fires a catch-up burst.
        set_reduce_motion_for_test(false);
        let mut faulted = focused_field_harness("hello");
        faulted.faults().slow_paint(Duration::from_millis(100));
        let with_fault = count_caret_toggles_over_span(&mut faulted, Duration::from_millis(1100));

        assert_eq!(
            with_fault, control,
            "slow_paint(100ms) must not change the caret blink toggle count over \
             the same clock span — a stalled paint advances the clock, but the \
             interval driver re-anchors and never bursts. control={control} \
             with_fault={with_fault}"
        );
    });
}

// ── drop_frames — alias of skip_paint_for (dropped/coalesced redraw) ─────────

#[test]
fn drop_frames_keeps_the_surface_byte_identical() {
    on_main(|| {
        let mut h = mount(WINDOW, || column().child(text("label")));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let before = h.framebuffer_rgba();

        // Drop the next two frames: the paint pass is skipped, so the surface is
        // byte-identical across them (a dropped / coalesced live redraw).
        h.faults().drop_frames(2);
        let _ = h.tick();
        assert_eq!(
            h.framebuffer_rgba(),
            before,
            "drop_frames(2): the first skipped frame must leave the surface \
             byte-identical"
        );
        let _ = h.tick();
        assert_eq!(
            h.framebuffer_rgba(),
            before,
            "drop_frames(2): the second skipped frame must leave the surface \
             byte-identical"
        );

        // Resumed: a normal tick paints again (the surface is still valid).
        let _ = h.tick();
        assert_eq!(
            h.framebuffer_rgba().len(),
            before.len(),
            "after the drop budget is spent, painting resumes over the same surface"
        );
    });
}

// ── stale_scale — the app's context scale is pinned for exactly one frame ────

#[test]
fn stale_scale_pins_the_context_scale_for_one_frame() {
    on_main(|| {
        let mut h = mount(WINDOW, || column().child(text("label")));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().scale_factor(),
            1.0,
            "precondition: the harness mounts at scale 1.0"
        );

        // Arm a stale scale of 2.0. The NEXT painted frame reads 2.0 in its
        // paint/layout contexts while the surface stays at the real 1.0.
        h.faults().stale_scale(2.0);
        h.tick();
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().scale_factor(),
            2.0,
            "stale_scale(2.0) must pin the app's context scale to 2.0 for the \
             stale frame while the surface stays at the harness's real scale"
        );

        // Exactly one frame: the following tick restores the real scale.
        h.tick();
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().scale_factor(),
            1.0,
            "stale_scale pins EXACTLY one frame; the next tick restores the real \
             scale"
        );
    });
}
