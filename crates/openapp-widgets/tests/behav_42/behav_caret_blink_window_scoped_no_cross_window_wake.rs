//! **C3 — BEHAVIORAL witness: a caret blink in window MAIN makes ONLY MAIN owe a
//! repaint (window-scoped wake) — it does NOT drag a sibling window B into a
//! redraw, and the redraw demand is read through the PRODUCTION
//! `App::window_needs_redraw` decision (the exact predicate the platform `Soon`
//! fan-out consults).**
//!
//! ## What this pins
//!
//! The clean-caret-redesign C3 invariant: a focus-gated caret blink must produce
//! a DURABLE, WINDOW-SCOPED repaint demand on the focused window ONLY. Two
//! coupled facts:
//!   - the blink makes its OWN window owe a redraw
//!     (`window_needs_redraw(MAIN) == true`) — durably, surviving until the
//!     repaint is actually drawn; and
//!   - it does NOT make a sibling window owe a redraw
//!     (`window_needs_redraw(B) == false`).
//!
//! ## Why it is RED on pre-C3 HEAD (the bug)
//!
//! Pre-C3 `Runtime::on_blink_tick` signalled the repaint through the
//! PROCESS-GLOBAL `SignalRuntime::mark_pending_paint()`. That flag is NOT
//! window-scoped (it has no window attribution; `App::window_needs_redraw`'s
//! catch-all arm wakes EVERY window on it) AND it is NOT durable: the very same
//! `advance_intervals_at` call that fires the blink then calls
//! `SignalRuntime::flush()`, and `flush_graph` CLEARS `pending_paint`
//! (`graph.rs`). So by the time the production redraw decision
//! (`App::window_needs_redraw`) runs, the blink's only repaint signal has been
//! erased — the focused window does NOT owe a redraw
//! (`window_needs_redraw(MAIN) == false` ← the RED arm), and the caret's
//! repaint was erratic (the live openapp-trace symptom). When the flag DID
//! survive to the decision, it woke every window indiscriminately (the
//! cross-window leak this witness's B arm guards against forever).
//!
//! ## What GREEN means (after the fix)
//!
//! `on_blink_tick` sets the WINDOW-SCOPED `Runtime::caret_needs_redraw`
//! (OR-ed into `Runtime::needs_redraw`, cleared at end-of-paint), NOT the
//! global `mark_pending_paint`. `App::window_needs_redraw(MAIN)` reads `true`
//! (MAIN owes its caret sliver, durably until painted); `(B)` reads `false`
//! (B has no caret blink of its own and the blink sets no global flag).
//!
//! ## Band-aid immunity
//!
//! A naive "set `caret_needs_redraw` on every runtime" band-aid would satisfy
//! the MAIN arm but FAIL the B arm. To keep the B arm from passing VACUOUSLY
//! (B inert for unrelated reasons), the test also drives a POSITIVE CONTROL:
//! marking a widget dirty in B's own arena makes `window_needs_redraw(B) ==
//! true` — proving B's wake predicate is live and the `false` reading above is
//! a genuine "MAIN's blink did not reach B", not a dead probe.
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, invert, or relax either arm. The blink must be
//! established through a REAL synthesized click on MAIN's field (production
//! focus → arm path); both windows' repaint demand must be read through the
//! PRODUCTION `App::window_needs_redraw` decision BEFORE any paint clears MAIN's
//! flag.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App, Modifiers, MouseButton, WindowConfig, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, text, text_field, TextFieldHandle};
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// No-op painter over a real raster surface; we read the wake decision, not
/// pixels.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((800, 600), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Draw `window` once (lay out + paint). Drains the painter.
fn draw_window(app: &mut WidgetApp, window: WindowId) {
    let mut p = make_painter();
    app.draw(window, &mut p, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(p);
}

/// The MAIN field's laid-out rect (after a draw).
fn field_rect(app: &WidgetApp, field_id: WidgetId) -> Rect {
    openapp_platform::App::widget_bounds(app, WindowId::MAIN, field_id)
        .flatten()
        .expect("MAIN field has receiving-window bounds")
}

#[test]
fn caret_blink_in_window_a_does_not_demand_redraw_on_window_b() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        // MAIN hosts a focusable text field. The secondary window B ALSO hosts a
        // focusable text field (so the symmetry positive control below can arm
        // B's OWN blink and prove B's wake predicate is live — see the file
        // rustdoc "Band-aid immunity"). The B factory exposes B's field handle
        // through a shared cell so the test can hit-test + focus it.
        let field_b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )));
        let field_h = field_b.handle();
        let field_w = field_b.build();
        let main_body = || WidgetApp::root(column().child(text("MAIN")).child(field_w));

        let b_field_handle: Rc<
            RefCell<Option<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>,
        > = Rc::new(RefCell::new(None));
        let b_field_handle_factory = Rc::clone(&b_field_handle);
        let mut app = WidgetApp::new_once(main_body).with_per_window_body(
            move |_id: WindowId| -> Box<dyn Widget> {
                let bf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "world".to_string(),
                )));
                *b_field_handle_factory.borrow_mut() = Some(bf.handle());
                Box::new(column().child(text("window B")).child(bf.build()))
            },
        );

        let window_b = WindowId::from_raw(NonZeroU64::new(2).expect("nz"));
        let cfg = WindowConfig::default();
        let handle_b = empty_window_handle_for_test_support(window_b);
        app.window_created(window_b, &cfg, &handle_b);
        assert!(
            app.runtime(window_b).is_some(),
            "[setup] window B's runtime must be registered"
        );

        // Lay out + paint both windows so the field has bounds and both are
        // quiescent. Several frames settle any initial mint.
        for _ in 0..3 {
            draw_window(&mut app, WindowId::MAIN);
            draw_window(&mut app, window_b);
        }

        let field_id = field_h.widget_id().expect("MAIN field minted a WidgetId");
        let fr = field_rect(&app, field_id);

        // Quiescent precondition: neither window owes a redraw, no global
        // pending_paint.
        // (Drain a couple more frames to fully settle.)
        for _ in 0..2 {
            draw_window(&mut app, WindowId::MAIN);
            draw_window(&mut app, window_b);
        }
        assert!(
            !SignalRuntime::has_pending_paint(),
            "[setup] no global pending_paint when quiescent (got true)"
        );
        assert!(
            !app.window_needs_redraw(window_b),
            "[setup] window B must NOT owe a redraw when quiescent"
        );

        // Focus MAIN's field with a REAL click at its centre → arms the blink.
        let cx = fr.origin.x + fr.size.width / 2.0;
        let cy = fr.origin.y + fr.size.height / 2.0;
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = WindowId::MAIN;
            let __w606_input_2 = cx;
            let __w606_input_3 = cy;
            let app: &mut WidgetApp = __w606_input_0;
            let window: WindowId = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;

            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = app.on_event(window, &ev);
            }
        };
        // Settle the focus frame (this paints MAIN; clears MAIN's caret flag).
        draw_window(&mut app, WindowId::MAIN);
        draw_window(&mut app, window_b);

        let focused = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .focus()
            .focused()
            .map(|h| h.id());
        assert_eq!(
            focused,
            Some(field_id),
            "PRECONDITION: the centre click must focus MAIN's field (else the \
             blink never arms); got {focused:?}"
        );

        // ── Quiesce again so the measured wake is caused ONLY by the blink. ──
        for _ in 0..2 {
            draw_window(&mut app, WindowId::MAIN);
            draw_window(&mut app, window_b);
        }
        assert!(
            !app.window_needs_redraw(window_b),
            "[setup] window B must be quiescent right before the blink fires"
        );

        // ── Fire one blink period via the synthetic interval clock. This drives
        //    EVERY window's `advance_intervals_at`, but only MAIN has an armed
        //    blink timer, so only MAIN's `on_blink_tick` runs. We do NOT paint
        //    afterwards — `window_needs_redraw` is read BEFORE any frame clears
        //    MAIN's caret flag. ──
        let now = Instant::now() + Duration::from_millis(600);
        app.advance_intervals(now);

        let main_wants = app.window_needs_redraw(WindowId::MAIN);
        let b_wants = app.window_needs_redraw(window_b);
        let global_pending_paint = SignalRuntime::has_pending_paint();
        let main_caret_visible = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .focused_caret_visible_for_test();
        eprintln!(
            "WITNESS after-blink: window_needs_redraw(MAIN)={main_wants} \
             window_needs_redraw(B)={b_wants} has_pending_paint={global_pending_paint} \
             main_caret_visible={main_caret_visible:?}"
        );

        // ── THE PIN (RED on pre-C3 HEAD). ──
        // The blink toggled MAIN's caret, so MAIN owes the sliver repaint.
        assert!(
            main_wants,
            "C3: after a blink in MAIN, `window_needs_redraw(MAIN)` must be true \
             (MAIN owes its caret sliver). Got false — the blink's window-scoped \
             wake (`Runtime::caret_needs_redraw`) did not fire."
        );
        // The sibling window B must NOT be dragged into a repaint by MAIN's blink.
        assert!(
            !b_wants,
            "C3 CROSS-WINDOW-WAKE BUG: a caret blink in window MAIN demanded a \
             redraw on the SIBLING window B (`window_needs_redraw(B)` returned \
             true). A focus-gated caret blink must wake ONLY the focused window. \
             Pre-fix root cause: `on_blink_tick` called the PROCESS-GLOBAL \
             `SignalRuntime::mark_pending_paint`, so `has_pending_paint()` was true \
             and the global catch-all arm of `window_needs_redraw` woke EVERY \
             window. The fix sets the WINDOW-SCOPED `Runtime::caret_needs_redraw` \
             instead (OR-ed into `Runtime::needs_redraw`)."
        );
        // And the global pending_paint flag (reserved for pseudo-state + the
        // §12.4 race) must NOT be set by a blink anymore.
        assert!(
            !global_pending_paint,
            "C3: a caret blink must NOT set the process-global `pending_paint` \
             flag (got true). That flag is reserved for pseudo-state \
             (HOVER/PRESS/FOCUS) + the §12.4 animation race; a blink leaning on it \
             is exactly what woke every window cross-window."
        );

        // ════════════════════════════════════════════════════════════════════
        // POSITIVE CONTROL / SYMMETRY — prove window B's wake predicate is LIVE,
        // so the `b_wants == false` arm above is a genuine "MAIN's blink did not
        // reach B", not a vacuous read of a dead probe. Focus B's OWN field and
        // fire a blink in B: now `window_needs_redraw(B)` MUST become true (B
        // owes ITS caret sliver) by the SAME window-scoped mechanism — and MAIN
        // (no longer blinking after we paint it) does not re-arm spuriously.
        // ════════════════════════════════════════════════════════════════════

        // Paint MAIN once to consume its standing caret demand (so the symmetric
        // check below reads MAIN's state cleanly).
        draw_window(&mut app, WindowId::MAIN);

        let b_field_id = b_field_handle
            .borrow()
            .as_ref()
            .and_then(|h| h.widget_id())
            .expect("B's field minted a WidgetId");
        let b_fr = app
            .runtime(window_b)
            .expect("B runtime")
            .bounds_snapshot_for_test()
            .iter()
            .find(|(i, _)| *i == b_field_id)
            .map(|(_, r)| *r)
            .expect("B field must be laid out");
        let b_cx = b_fr.origin.x + b_fr.size.width / 2.0;
        let b_cy = b_fr.origin.y + b_fr.size.height / 2.0;
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = window_b;
            let __w606_input_2 = b_cx;
            let __w606_input_3 = b_cy;
            let app: &mut WidgetApp = __w606_input_0;
            let window: WindowId = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;

            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = app.on_event(window, &ev);
            }
        };
        draw_window(&mut app, window_b);
        // Quiesce both windows so the symmetric blink is the only cause.
        for _ in 0..2 {
            draw_window(&mut app, WindowId::MAIN);
            draw_window(&mut app, window_b);
        }
        let b_focused = app
            .runtime(window_b)
            .unwrap()
            .focus()
            .focused()
            .map(|h| h.id());
        assert_eq!(
            b_focused,
            Some(b_field_id),
            "PRECONDITION (symmetry): the centre click must focus B's field; got \
             {b_focused:?}"
        );

        let now2 = Instant::now() + Duration::from_millis(1200);
        app.advance_intervals(now2);
        let b_wants_after_b_blink = app.window_needs_redraw(window_b);
        eprintln!("WITNESS symmetry: window_needs_redraw(B)_after_B_blink={b_wants_after_b_blink}");
        assert!(
            b_wants_after_b_blink,
            "C3 POSITIVE CONTROL: after a blink in window B's OWN focused field, \
             `window_needs_redraw(B)` must be true — proving B's wake predicate is \
             live and the earlier `window_needs_redraw(B) == false` (under MAIN's \
             blink) was a genuine cross-window NON-wake, not a dead probe. Got \
             false: the window-scoped caret wake did not fire for B."
        );
    });
}
