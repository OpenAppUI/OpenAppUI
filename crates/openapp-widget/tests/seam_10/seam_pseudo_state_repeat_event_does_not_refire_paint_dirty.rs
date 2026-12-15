//! P3.3 dedup-gate boundary test — AC #4.
//!
//! Pseudo-state transitions are deduped via the
//! [`openapp_widget::WidgetArena`]'s `set_pseudo_state_bit` return-bool.
//! A repeat MouseMove with the cursor STAYING over the same widget MUST
//! NOT re-arm the wake — the second MouseMove finds the HOVER bit already
//! set; the dedup gate returns `false`; the runtime does NOT call
//! `mark_paint_dirty`.
//!
//! # AP#9 mutation-resistance witness
//!
//! Reverting the `if changed { mark_paint_dirty }` wrapper to an
//! unconditional `mark_paint_dirty` call in the T1 transition arm
//! makes this test fail RED (after a `flush()` the second MouseMove
//! re-arms the wake, so `has_pending()` reads true).
//!
//! # Phase 4.2 P4.2.3 re-point — the dedup gate is the `changed` guard,
//! NOT the wake
//!
//! Pre-P4.2.3 the wake was the `repaint_request` closure and this test
//! asserted "no second closure fire". P4.2.3 reroutes the wake onto the
//! framework's own one-state pending-work channel
//! (`SignalRuntime::mark_pending_paint` → `has_pending()`). The
//! load-bearing dedup property is UNCHANGED — it lives in the `if changed`
//! guard on `set_pseudo_state_bit`, not in the wake mechanism — so the
//! assertion re-points from "closure fired 0 extra times" to "after a
//! `flush()`, a no-op repeat event leaves `has_pending() == false`".

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

struct PlainWidget;

impl Renderable for PlainWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn seam_pseudo_state_repeat_event_does_not_refire_paint_dirty() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // P4.2.3 — `Runtime::new` still needs a closure, but it is no
            // longer the wake; the wake observable is `has_pending()`.

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(37).unwrap()));
            let (id, _h) = runtime.arena_mut().insert(Box::new(PlainWidget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Drain the pending-work channel so the first MouseMove's wake
            // is isolated.
            SignalRuntime::flush();

            // First MouseMove inside bounds — arms the wake exactly once.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(50.0, 50.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                pseudo::HOVER,
                "P3.3 dedup setup: HOVER must be set after first MouseMove"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 dedup setup (P4.2.3): first MouseMove arms has_pending()"
            );

            // Drain the first MouseMove's wake. The dedup-gate property is
            // about whether a NO-OP REPEAT re-arms it AFTER a flush.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 dedup: pending-work channel drained after the first MouseMove"
            );

            // Second MouseMove inside SAME widget at a different
            // position. HOVER bit is already set; T1 arm should
            // detect no transition and NOT call mark_paint_dirty.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(70.0, 70.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                pseudo::HOVER,
                "P3.3 dedup: HOVER must remain set after second MouseMove on same widget"
            );
            // THE LOAD-BEARING ASSERTION (P4.2.3 re-point): a no-op repeat
            // does NOT re-arm the wake.
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 dedup gate AC #4 — a second MouseMove inside the same \
                 widget (HOVER already set) MUST NOT re-arm has_pending() \
                 after a flush(). If has_pending() reads true here, the \
                 `if changed {{ mark_paint_dirty }}` dedup wrapper around \
                 `set_pseudo_state_bit` has been removed."
            );

            // Third MouseMove with the SAME position — also no re-arm.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(70.0, 70.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 dedup: three MouseMoves on the same widget leave \
                 has_pending() false after the initial transition's flush \
                 (no no-op repeat re-arms the wake)."
            );
        });
    });
}
