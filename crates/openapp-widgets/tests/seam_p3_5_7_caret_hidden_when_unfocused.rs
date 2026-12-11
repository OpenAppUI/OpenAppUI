//! **P3.5.7 mechanism-witness — TextField caret hidden when unfocused.**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-7-textfield-textarea-caret-hidden-when-unfocused.md`.
//! Cell sub-axis: **D6 × L5 — focus × paint**.
//!
//! # Pre-fix RED → post-fix GREEN (closure-sharing protocol §5)
//!
//! Pre-fix: `TextField::paint`
//! (`crates/openapp-widgets/src/text_field.rs`) gated the caret-rect
//! fill on `caret.visible_signal().get()` — the blink state. The
//! Caret is allocated at arena insertion (SA49) regardless of focus
//! state, and its `visible` signal toggles regardless of focus, so the
//! caret blinks immediately. Result: an UNFOCUSED TextField paints a blinking
//! caret. User observation: "the caret never disappears even when the
//! text area isn't selected."
//!
//! Post-fix (this card): paint additionally gates on
//! `(arena_bits & pseudo::FOCUS) != 0` — the FOCUS bit is maintained
//! by the runtime's focus-event dispatch (P3.7b runtime.rs:2269+2287).
//! TextArea has the mirrored fix in the sibling paint body.
//!
//! # AP#18 mechanism-witness load-bearing
//!
//! Reverting either of the two paint-body gates (removing
//! `is_focused && ` from the caret branch) flips every test below RED.
//! `cargo xtask audit-mechanism-witness --strict` runs the revert pass
//! at ship-audit.

#![forbid(unsafe_code)]

#[path = "support/native_paint_recorder.rs"]
mod native_paint_recorder;

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::EditHistory;
use openapp_widget::{pseudo, WidgetArena};
use openapp_widgets::{text_area, text_field};

// ── Singleton-worker harness (mirrors openapp-widgets test pattern) ──

use openapp_widgets_testkit::on_main;

/// Search a recorded paint call list for the narrow caret fill_rect
/// (caret width is `TextField::CARET_WIDTH` = 2.0, so any fill_rect
/// with width < 10 is the caret).
fn caret_rect_present(calls: &[PaintCall]) -> bool {
    calls.iter().any(|c| match c {
        PaintCall::FillRect { rect, .. } => rect.size.width < 10.0,
        _ => false,
    })
}

/// Build a fresh TextField, register its TextModel through the
/// production `__register_text_model` path (which allocates a Caret
/// per SA49 + starts the blink driver per SA62 J4), and paint it into
/// a MockPainter under the given arena + widget_id. The arena lets the
/// caller seed the FOCUS pseudo-state bit.
fn render_textfield(
    arena: &WidgetArena,
    widget_id: WidgetId,
    seed: &str,
    bounds_size: Size,
) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::from(seed));
    let field = text_field(model).build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    // Ensure the blink driver has the caret in the visible-on phase.
    // `__register_text_model` allocates `Caret::new(...)` which starts
    // with `visible_signal() == true`; we read but don't set so we
    // exercise the production blink-state path.
    let caret = field
        .probe()
        .caret()
        .expect("P3.5.7: caret installed post-register (SA49)");
    assert!(
        caret.visible_signal().peek(),
        "blink driver starts in 'on' phase post-Caret::new"
    );

    let mut painter = MockPainter::new();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
        &mut painter as &mut dyn openapp_paint::Painter,
        widget_id,
        arena,
    );
    let _geometry_owner = prepared_body_fixture::paint(&field, &mut paint_ctx, bounds, bounds_size);

    painter.calls
}

// ────────────────────────────────────────────────────────────────────
// Test 1 — the diagnostic, flipped from RED to GREEN.
//
// Pre-P3.5.7 RED shape (the marker the P3.5.0 foundation landed):
//   build a TextField, do NOT set the FOCUS bit, paint, expect the
//   caret rect to PRESENT → assertion fails because the fix gates
//   caret paint on FOCUS.
//
// Post-P3.5.7 GREEN shape (this body): same setup; assert caret rect
// is ABSENT. Symmetric: seed FOCUS bit, repaint, assert caret rect
// PRESENT.
// ────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=mechanism-witness; mechanism=focus-bit-gates-caret-paint
#[test]
fn seam_p3_5_7_caret_absent_when_textfield_unfocused() {
    on_main(|| {
        let bounds_size = Size {
            width: 200.0,
            height: 40.0,
        };

        // (a) UNFOCUSED: arena has the sidecar entry seeded at 0; no
        // FOCUS bit set. Caret MUST NOT paint.
        let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        // A declared drawing input.
        let arena = WidgetArena::for_detached_paint(widget_id, 0);
        let unfocused_calls = render_textfield(&arena, widget_id, "hello", bounds_size);
        assert!(
            !caret_rect_present(&unfocused_calls),
            "P3.5.7 BINDING — unfocused TextField MUST NOT paint a \
             caret rect. Pre-fix this assertion FAILED because the \
             paint body gated solely on `caret.visible_signal().get()` \
             (the blink state — set the moment a Caret is installed via \
             SA49). Post-fix the gate ANDs with `(bits & pseudo::FOCUS) \
             != 0`; the FOCUS bit is 0 here so the caret-rect branch \
             does not fire. Saw {} paint calls; any narrow fill_rect \
             would be the caret.",
            unfocused_calls.len()
        );

        // (b) FOCUSED: seed the FOCUS bit. Caret MUST paint.
        let widget_id = WidgetId::from_raw(NonZeroU64::new(2).unwrap());
        // A declared drawing input.
        let arena = WidgetArena::for_detached_paint(widget_id, pseudo::FOCUS);
        let focused_calls = render_textfield(&arena, widget_id, "hello", bounds_size);
        assert!(
            caret_rect_present(&focused_calls),
            "P3.5.7 BINDING — focused TextField MUST paint a caret \
             rect (both the FOCUS bit AND the blink signal are on). \
             Saw {} calls but none had width < 10 (the caret width).",
            focused_calls.len()
        );
    });
}

// ────────────────────────────────────────────────────────────────────
// Test 2 — focus transition: focused → blur → focus, caret appears /
// disappears / reappears each step. Closes "blink continues only on
// focused" by sampling at each transition with the blink driver in
// its initial "on" phase.
// ────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=mechanism-witness; mechanism=focus-bit-gates-caret-paint
#[test]
fn p3_5_7_caret_appears_disappears_across_focus_blur_cycle() {
    on_main(|| {
        let bounds_size = Size {
            width: 200.0,
            height: 40.0,
        };
        let widget_id = WidgetId::from_raw(NonZeroU64::new(3).unwrap());

        // Step 1 — focused: caret PRESENT.
        // A declared drawing input.
        let arena = WidgetArena::for_detached_paint(widget_id, pseudo::FOCUS);
        let calls = render_textfield(&arena, widget_id, "step1", bounds_size);
        assert!(
            caret_rect_present(&calls),
            "Step 1 (focused) — caret MUST be present"
        );

        // Step 2 — blur: clear FOCUS bit, paint again, caret ABSENT.
        // A declared drawing input.
        let arena = WidgetArena::for_detached_paint(widget_id, 0);
        let calls = render_textfield(&arena, widget_id, "step2", bounds_size);
        assert!(
            !caret_rect_present(&calls),
            "Step 2 (blurred) — caret MUST disappear when FOCUS bit \
             clears. Pre-P3.5.7 this failed: the blink signal kept \
             toggling, so the caret kept painting after blur."
        );

        // Step 3 — refocus: set FOCUS bit again, caret PRESENT.
        // A declared drawing input.
        let arena = WidgetArena::for_detached_paint(widget_id, pseudo::FOCUS);
        let calls = render_textfield(&arena, widget_id, "step3", bounds_size);
        assert!(
            caret_rect_present(&calls),
            "Step 3 (refocused) — caret MUST reappear when FOCUS bit \
             flips back on"
        );
    });
}

// ────────────────────────────────────────────────────────────────────
// Test 3 — multi-widget: two TextFields side-by-side; only the
// focused one paints a caret. Pins the "only the focused field paints
// a caret" invariant under multi-widget composition. Drives both
// fields through separate paint passes with distinct WidgetIds.
// ────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=mechanism-witness; mechanism=focus-bit-gates-caret-paint
#[test]
fn p3_5_7_multi_text_field_only_focused_paints_caret() {
    on_main(|| {
        use openapp_widget::Sizable;
        use openapp_widgets_testkit::{drive, mount};
        // One real window owns both fields, and its FocusManager performs the
        // focus swap.
        let mut h = mount(
            Size {
                width: 320.0,
                height: 100.0,
            },
            || {
                openapp_widgets::column()
                    .child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from("aaa")))
                            .build()
                            .height(40.0),
                    )
                    .child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from("bbb")))
                            .build()
                            .height(40.0),
                    )
            },
        );
        let window = h.window_id();
        let fields = h
            .app()
            .runtime(window)
            .unwrap()
            .find(openapp_platform::query::Query::type_name("TextField"));
        assert_eq!(fields.len(), 2, "fixture must have two actual field owners");
        let field_a_id = fields[0];
        let field_b_id = fields[1];
        let observe = |h: &mut openapp_platform::headless::HeadlessHarness<
            openapp_widget::WidgetApp,
        >| {
            let a = h.widget_bounds(field_a_id).expect("field A bounds");
            let b = h.widget_bounds(field_b_id).expect("field B bounds");
            let mut painter = native_paint_recorder::NativePaintRecorder::new();
            h.app()
                .runtime(window)
                .unwrap()
                .mark_window_paint_dirty_for_test();
            h.app_mut().runtime_mut(window).unwrap().paint(&mut painter);
            // MockPainter drops the CTM, so two locally drawn carets could
            // appear in the same field: observe the actual window
            // submissions.
            let caret_in = |id, bounds: openapp_geo::Rect| {
                let size = h
                    .app()
                    .runtime(window)
                    .unwrap()
                    .arena()
                    .caret_view_for(id, |view| view.local_rect())
                    .flatten()
                    .expect("actual prepared caret recipe")
                    .size;
                // Width alone also matches English spelling dots. Pin the
                // actual caret geometry recipe, then inspect native submissions.
                painter.fills.iter().any(|(rect, _)| {
                    rect.size == size
                        && rect.origin.x >= bounds.origin.x
                        && rect.origin.x < bounds.origin.x + bounds.size.width
                        && rect.origin.y >= bounds.origin.y
                        && rect.origin.y < bounds.origin.y + bounds.size.height
                })
            };
            let answer = (caret_in(field_a_id, a), caret_in(field_b_id, b));
            if answer
                != (
                    h.focused_widget() == Some(field_a_id),
                    h.focused_widget() == Some(field_b_id),
                )
            {
                panic!("caret submissions disagree with actual focus: ids={field_a_id:?}/{field_b_id:?}, bounds={a:?}/{b:?}, focus={:?}, bits={}/{}, native narrow fills={:?}",
                    h.focused_widget(), h.app().runtime(window).unwrap().arena().pseudo_state_bits(field_a_id),
                    h.app().runtime(window).unwrap().arena().pseudo_state_bits(field_b_id),
                    painter.fills.iter().filter(|(rect, _)| rect.size.width < 10.0).collect::<Vec<_>>());
            }
            answer
        };
        drive::focus(&mut h, field_a_id);
        let (a, b) = observe(&mut h);
        assert!(a, "Field A (focused) MUST paint a caret");
        assert!(
            !b,
            "Field B (UNFOCUSED) MUST NOT paint a caret — one window has one focus owner"
        );
        drive::focus(&mut h, field_b_id);
        let (a, b) = observe(&mut h);
        assert!(
            !a,
            "After focus swap, Field A (now unfocused) MUST NOT paint a caret"
        );
        assert!(
            b,
            "After focus swap, Field B (now focused) MUST paint a caret"
        );
    });
}

// ────────────────────────────────────────────────────────────────────
// Test 4 — TextArea sibling pin: same invariant for TextArea's paint
// body. Pre-P3.5.7 TextArea had the mirrored bug (its paint body's
// caret branch at text_area.rs:746 used the same blink-signal-only
// gate); post-fix the same `is_focused` AND is in place. The matching
// pin closes the cross-widget "focus-bit gates caret paint" invariant
// for the TextField/TextArea pair.
// ────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=mechanism-witness; mechanism=focus-bit-gates-caret-paint
#[test]
fn p3_5_7_text_area_caret_also_focus_gated() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let bounds_size = Size {
            width: 320.0,
            height: 80.0,
        };
        let widget_id = WidgetId::from_raw(NonZeroU64::new(20).unwrap());

        // Helper: build + register + paint a TextArea under a given
        // FOCUS-bit value, return the recorded call list.
        let paint_area_with_focus = |focus: bool| -> Vec<PaintCall> {
            let model = EditHistory::new(openapp_text::GapBuffer::from("text"));
            let area = text_area(model).build();
            let mut registry = TextModelRegistryImpl::new();
            area.probe().register_model(&mut registry);

            // A declared drawing input.
            let arena =
                WidgetArena::for_detached_paint(widget_id, if focus { pseudo::FOCUS } else { 0 });

            let mut painter = MockPainter::new();
            let bounds =
                openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

            let style_fixture =
                openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
            let _style = style_fixture.computed_style().clone();

            let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
                &mut painter as &mut dyn openapp_paint::Painter,
                widget_id,
                &arena,
            );
            let _geometry_owner =
                prepared_body_fixture::paint(&area, &mut paint_ctx, bounds, bounds_size);
            painter.calls
        };

        let unfocused_calls = paint_area_with_focus(false);
        assert!(
            !caret_rect_present(&unfocused_calls),
            "TextArea P3.5.7 sibling pin — unfocused TextArea MUST \
             NOT paint a caret rect (text_area.rs paint body mirror \
             of text_field.rs)"
        );

        let focused_calls = paint_area_with_focus(true);
        assert!(
            caret_rect_present(&focused_calls),
            "TextArea P3.5.7 sibling pin — focused TextArea MUST \
             paint a caret rect"
        );
    });
}

#[path = "style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
