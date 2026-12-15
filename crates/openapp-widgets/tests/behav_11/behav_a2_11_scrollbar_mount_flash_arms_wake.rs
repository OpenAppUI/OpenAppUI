//! Behavioral witness — **the `ScrollArea` MOUNT FLASH must arm a wake, so the
//! overlay scrollbar hides after `SCROLLBAR_AUTOHIDE` in an IDLE window with NO
//! scroll event** (audit A2-11 / Card W6).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS PINS  (the sibling `behav_fix61_scrollbar_autohide_schedules_
//!  wake` covers the SCROLL/`rearm` path; this covers the untested MOUNT path)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `ScrollArea::new` shows the overlay for `SCROLLBAR_AUTOHIDE` via
//! `ScrollbarAutohide::visible_for(..)` — the mount flash. `visible_for` set the
//! deadline `Signal` but armed NO interval, so nothing folded a
//! `NextWake::At(deadline)` into `about_to_wait`. A freshly-mounted scroll_area
//! in a window that then goes idle (no scroll, no other dirty work) parks `Idle`
//! forever: the flash lingers on screen past its 2s deadline until some unrelated
//! repaint happens by. (`visible_now_peek` / the paint gate compare the deadline
//! to the wall clock, but the wall clock does not tick a repaint — only a
//! scheduled wake does.)
//!
//! THE FIX: `visible_for` arms the SAME self-disabling interval `rearm` builds
//! (shared private `arm(window)`), so the mount flash schedules its own wake and
//! hide.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS PINS (drives the REAL `about_to_wait` + `window_needs_redraw` gate;
//!  NO scroll or any other event is ever dispatched)
//!
//!  A. WAKE ARMED — after the app settles idle, the REAL `about_to_wait` (via
//!     `advance_live`, the harness "blind-spot closer") returns
//!     `NextWake::At(deadline)` with `deadline` a future ~2s flash deadline. At
//!     HEAD `visible_for` arms nothing ⇒ `Idle` ⇒ RED.
//!  B. FIRES + HIDES WITHOUT AN EVENT — the flash timer FIRES at its deadline
//!     (`advance_intervals_at(now + 2s + ε)` → `(true, _)`), the fire's
//!     `visible_until.set(None)` drives `window_needs_redraw(MAIN)` true (it was
//!     asserted idle just before — the scheduled repaint the flash lacked), and
//!     the overlay is then GONE (0 track/thumb rrects). At HEAD nothing is armed
//!     ⇒ nothing fires AND the overlay LINGERS (≥1 rrects — the reported bug) ⇒
//!     RED. (`advance_live`'s `painted` cannot express a synthetic-clock timer
//!     fire — it advances intervals in its OWN call, so `about_to_wait` no longer
//!     sees the just-fired `Soon`; the direct fire is the faithful analogue of
//!     the sibling W-2.)
//!  C. NO PERPETUAL WAKE — once the flash fired + self-disabled, a quiescent
//!     `about_to_wait` is EXACTLY `Idle` (no 2s re-fire spin).
//!
//! `window_needs_redraw(MAIN)` is asserted FALSE right BEFORE the deadline
//! (the window is genuinely idle), so arm A's `At` can only come from the flash
//! interval and arm B's dirty can only come from the flash's `set(None)` hide.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay: revert `visible_for` to construct with no `arm(..)`
//!  call → arm A re-REDs (`about_to_wait` → `Idle`), arm B re-REDs (nothing
//!  fires, overlay lingers). Do NOT weaken / `#[ignore]`.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{App, NextWake, WindowId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const AUTOHIDE: Duration = Duration::from_secs(2);

// ── Recording painter — counts fill_rrect (overlay track/thumb) calls ──────
struct CountRecorder {
    rrects: usize,
}
impl openapp_paint::PainterSealForTest for CountRecorder {}
impl Painter for CountRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.rrects += 1;
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &openapp_paint::Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// Content 4000 > viewport ⇒ vertical overflow ⇒ the overlay shows on mount.
const LEAF_SIZE: Size = Size {
    width: 200.0,
    height: 4000.0,
};

struct TallChild;
impl Renderable for TallChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}
impl Widget for TallChild {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "TallChild"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(LEAF_SIZE))
    }
}

/// Record the mounted window's WHOLE frame and return its fill_rrect count —
/// the band-aid-immune "the scrollbar is / isn't showing" observable.
/// w5-14c — the bar is the declared viewport's, painted by the runtime in the
/// area's after-children slot, so the witness records the runtime's paint
/// walk (the widget no longer paints it).
fn overlay_rrects_mounted(harness: &mut HeadlessHarness<WidgetApp>) -> usize {
    let mut painter = CountRecorder { rrects: 0 };
    openapp_widgets_testkit::paint_frame_into(harness, &mut painter);
    painter.rrects
}

#[test]
fn mount_flash_arms_wake_and_hides_overlay_without_any_event() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(scroll_area(TallChild)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Settle the mount frames, then drain any residual repaints so the
        // window is genuinely idle (arm A's `At` can then only be the flash).
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        for _ in 0..8 {
            let f = harness.advance_live(Duration::from_millis(1));
            if !f.painted {
                break;
            }
        }

        // Locate the mounted area + confirm the flash overlay is visible.
        let _sa_id = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.find(openapp_platform::query::Query::type_name("ScrollArea"))
                .first()
                .copied()
                .expect("a ScrollArea is mounted")
        };
        {
            let visible = overlay_rrects_mounted(&mut harness);
            assert!(
                visible >= 1,
                "precondition: the mount flash overlay must be visible right \
                 after mount (content 4000 > viewport). Saw {visible} rrects."
            );
        }

        // The window is idle — no dirty work owed.
        assert!(
            !harness.app().window_needs_redraw(WindowId::MAIN),
            "precondition: after settling, the window must be idle (no owed \
             paint) — so the wake below can only be the flash deadline."
        );

        // ── ARM A — the mount flash ARMED a wake at a future ~2s deadline. ──
        let before = Instant::now();
        let f0 = harness.advance_live(Duration::from_millis(1));
        match f0.wake {
            NextWake::At(deadline) => {
                assert!(
                    deadline > Instant::now(),
                    "[A] the flash deadline must still be in the future \
                     (a ~2s mount flash). got At({deadline:?})."
                );
                assert!(
                    deadline <= before + AUTOHIDE + Duration::from_millis(200),
                    "[A] the flash wake must be the ~2s autohide deadline, not \
                     an unrelated far-future wake. got At({deadline:?})."
                );
            }
            other => panic!(
                "[A] the mount flash must ARM a wake — the REAL about_to_wait \
                 must return NextWake::At(~now+2s), NOT {other:?}. At HEAD \
                 visible_for arms no interval, so the loop parks Idle and the \
                 flash overlay lingers until an unrelated repaint."
            ),
        }

        // ── ARM B — the flash timer FIRES at its deadline with NO event,
        //    scheduling a repaint (window_needs_redraw true through the
        //    one-state path) and hiding the overlay. ──
        //
        // (The fire is driven directly on the deadline clock — the faithful
        // analogue of the sibling W-2. `advance_live`'s `painted` cannot express
        // it: `advance_live` advances intervals in its OWN call, so `about_to_wait`
        // no longer sees the just-fired timer's `Soon`.)
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            // Any instant past the flash deadline (armed at mount ≤ now): now+2s+ε.
            let past = Instant::now() + AUTOHIDE + Duration::from_millis(500);
            let fired = rt.advance_intervals_at(past);
            assert!(
                matches!(fired, (true, _)),
                "[B] the mount flash must arm a REAL timer that FIRES at its \
                 deadline with no event → (true, _); got {fired:?}. At HEAD \
                 visible_for arms nothing, so nothing ever fires and the overlay \
                 lingers past its deadline in the idle window — the reported bug."
            );
        }
        openapp_signals::SignalRuntime::flush();
        // The fire's visible_until.set(None) SCHEDULED a repaint — the window is
        // now dirty (it was idle before). This is the wake the flash lacked.
        // w5-14c — the bar's hide requests its STRIP's damage (the partial-
        // repaint door, `MountedNode::damage_rect`), which the event loop's
        // quiescence step resolves into the window's paint-need: take that live
        // step (`about_to_wait`) between the fire and the redraw gate.
        let _ = harness.app_mut().about_to_wait();
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "[B] the flash fire must schedule a repaint (window_needs_redraw \
             true via the subscribed visible_until Signal) — before the fire the \
             window was asserted idle."
        );
        {
            let after = overlay_rrects_mounted(&mut harness);
            assert_eq!(
                after, 0,
                "[B] after the flash deadline fires the overlay must be GONE — \
                 ZERO track/thumb rrects. Saw {after}. At HEAD the flash arms no \
                 timer, nothing fires, and the overlay lingers (≥1) past its \
                 deadline in the idle window — the reported bug."
            );
        }

        // ── ARM C — the self-disabling flash leaves no perpetual wake. ──
        // Paint the hide (consume the scheduled repaint), then a quiescent
        // about_to_wait must be EXACTLY Idle — the flash timer does not re-fire.
        harness.tick();
        let f2 = harness.advance_live(Duration::from_millis(1));
        assert!(
            matches!(f2.wake, NextWake::Idle),
            "[C] after the flash fired + self-disabled, a quiescent about_to_wait \
             must be EXACTLY Idle (no 2s re-fire spin). got {:?}.",
            f2.wake
        );
    });
}
