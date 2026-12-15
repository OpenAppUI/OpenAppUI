//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED WITNESS — Phase 4.11 Entry 18 (card P4.11.18a)
//! (Widget::mark_dirty accessibility-flag routing — the Entry-16 remainder)
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.11 card P4.11.18a** wires
//! `Widget::mark_dirty`'s accessibility-flag arm through to the per-widget
//! `accessibility_dirty` bit. This file is a runtime-assertion RED (it
//! COMPILES; the test panics on a load-bearing assertion), NOT a build or
//! setup failure.
//!
//! ── On-disk gap (re-derived on this tree, HEAD c009a61) ──────────────
//!
//! `crates/openapp-widget/src/widget.rs:784-797` — the `Widget::mark_dirty`
//! default body routes `paint` AND `accessibility` through the SAME
//! `FieldTag::PaintOnly` enqueue:
//!
//! ```ignore
//! } else if paint || accessibility {
//!     openapp_signals::SignalRuntime::enqueue_pending_widget_dirty(
//!         id, openapp_signals::FieldTag::PaintOnly,
//!     );
//! }
//! ```
//!
//! The drain consumer — `Runtime::apply_pending_signal_dirty`, the
//! `FieldTag::PaintOnly` arm at `crates/openapp-widget/src/runtime.rs:2000-2004`
//! — calls ONLY `bits.mark_paint()` (`crates/openapp-widget/src/dirty.rs:139`,
//! which sets `paint_dirty` and leaves `accessibility_dirty` UNCHANGED).
//! There is NO `bits.mark_accessibility()` call on this arm. So an
//! `accessibility: true` mark flows PaintOnly → `mark_paint()` →
//! `paint_dirty` flips, but `accessibility_dirty` STAYS FALSE. The
//! widget body's own rustdoc concedes this at `widget.rs:786-788`:
//! "The PaintOnly drain arm does NOT set accessibility_dirty — pure
//! accessibility-flag handling is left for a follow-on."
//!
//! ── Why RED (the spec-mandated downstream effect is absent) ──────────
//!
//! ARCH §12.3:5050-5057 names `Widget::mark_dirty(layout, paint,
//! accessibility)` the CANONICAL entry point for a NON-SIGNAL mutation to
//! route itself into the dirty pipeline. ARCH §12.6:5211-5216 makes the
//! per-widget `accessibility_dirty: Cell<bool>` the SOLE input the
//! incremental AccessKit publish step (step 10) keys on: the publish walk
//! emits a fresh `TreeUpdate` node ONLY for widgets whose
//! `accessibility_dirty` was flipped this frame (it is the bit that
//! gates `ax_dirty_set`). A custom widget that mutates AX-relevant state
//! outside the signal graph (e.g. a canvas widget whose `accessibility()`
//! name changes from a tick callback) and calls
//! `self.mark_dirty(accessibility=true)` MUST therefore have its
//! `accessibility_dirty` bit flip — otherwise the next publish never
//! re-reads `accessibility()` and the AT tree silently goes stale (the
//! screen reader announces the OLD name forever).
//!
//! The genuine spec-mandated effect is asserted via a REAL observable —
//! the per-widget arena `DirtyBits` for THIS widget id
//! (`WidgetArena::dirty_bits_for(id).accessibility_dirty()`), the actual
//! input the §12.6 publish walk reads — NEVER a return-value / trace /
//! NextWake proxy. Today the bit stays at its clean post-drain baseline
//! `false`; the assertion panics → RED-for-the-right-reason.
//!
//! ── Production-drive seam (the greenable route — Phase-4.8 lesson) ───
//!
//! CRITICAL: `mark_dirty(&self, ...)` is called FROM INSIDE the widget's
//! `paint()` body, NOT from outside via `arena().get(id).mark_dirty()`.
//! Widgets do NOT carry their own `WidgetId` (`widget.rs:369`); the id is
//! recoverable ONLY from the widget-tracking stack the runtime pushes at
//! the top of `paint_subtree` (`runtime.rs:7724`,
//! `SignalRuntime::push_widget_tracking(id, FieldTag::PaintOnly)`), so
//! INSIDE a paint body `SignalRuntime::current_widget_tracking()` resolves
//! THIS widget's `(id, tag)`. Driving `mark_dirty(accessibility=true)`
//! from inside `paint()` exercises the exact route the planned wiring
//! greens. The end-to-end greenable mechanism (traced for greenability):
//!   1. `widget.rs:793-797` — route the `accessibility` flag to a tag the
//!      drain can distinguish (e.g. enqueue an accessibility-aware tag, or
//!      enqueue PaintOnly *and* have the drain arm call
//!      `bits.mark_accessibility()` when the source flag was a11y).
//!   2. `runtime.rs:2000-2034` — the `PaintOnly`/a11y drain arm calls
//!      `bits.mark_accessibility()` (`dirty.rs:178`) in addition to /
//!      instead of `mark_paint()`, flipping `accessibility_dirty`.
//!      Both edits are reachable from the existing `peek_pending_widget_dirty`
//!      drain; the observable (`dirty_bits_for(id).accessibility_dirty()`) sits
//!      directly downstream. No structural blocker.
//!
//! ── AP#18 revert-replay arm ──────────────────────────────────────────
//!
//! When P4.11.18a wires the arm, REVERTING the wiring (restoring the
//! PaintOnly-only routing that calls only `mark_paint()`) MUST turn this
//! test RED again. The test asserts the live per-widget `accessibility_dirty`
//! bit by id — not a structural-absence / source-grep proxy. A band-aid
//! that flips `accessibility_dirty` GLOBALLY (e.g. marks every widget a11y-
//! dirty) is caught by assertion #2 (a SECOND, un-marked sibling widget's
//! `accessibility_dirty` MUST stay FALSE). A band-aid that over-routes the
//! a11y flag as LayoutAffecting is caught by assertion #3 (`layout_dirty`
//! MUST stay FALSE — the three bits are independent, ARCH §12.3).
//!
//! ── DO NOT delete / DO NOT #[ignore] ─────────────────────────────────
//!
//! This is an intentional pre-wiring RED gate, un-`#[ignore]`'d by design
//! so CI surfaces it as the live ship-gate for the Entry-18 a11y-flag
//! routing remainder. It greens ONLY when the canonical a11y-flag routing
//! lands.
//!
//! ── Registry ─────────────────────────────────────────────────────────
//!
//! Phase 4.11 card index: `docs/build/phase4.11/INDEX.md`
//! Card: `docs/build/phase4.11/p4-11-18a-mark-dirty-a11y-flag-routing.md`
//! Debt: `docs/architectural_debt.md` Entry 18 (~:1438), Entry 16 (~:1394).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (signal runtime is `!Send`) ──────────
//
// Pattern lifted verbatim from the sibling Entry-16 witness
// (`seam_p4_10_red_mark-dirty-canonical-routing.rs`): cargo spawns a
// fresh thread per test; routing the body through ONE worker satisfies
// the process-global single-thread contract of the signal runtime.

use openapp_test_worker::on_main;

// ── Fixture: a leaf widget that calls
//    `self.mark_dirty(accessibility=true)` FROM INSIDE its `paint()`. ──
//
// The widget reads NO signals, so it has no auto-tracked dirty edge; the
// ONLY route into the dirty pipeline is the explicit `mark_dirty` call
// inside `paint()`. A `Cell<bool>` arms the call for exactly ONE paint
// pass so the warmup paint (which converges layout + clears the insert-
// time all-dirty baseline) does NOT itself fire mark_dirty.
struct MarkA11yInPaint {
    repaint: std::cell::RefCell<Option<openapp_widget::RepaintHandle>>,
    /// `true` arms the `mark_dirty(accessibility=true)` call on the NEXT
    /// paint pass; the widget self-disarms after firing.
    arm: std::cell::Cell<bool>,
}

impl Renderable for MarkA11yInPaint {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Fire the canonical accessibility-only user-dirty call from
        // inside the paint body, exactly once. `accessibility=true`,
        // `paint=false`, `layout=false` — the pure-a11y mark the
        // PaintOnly drain arm currently fails to route to the a11y bit.
        if self.arm.replace(false) {
            self.repaint
                .borrow()
                .as_ref()
                .expect("mounted repaint")
                .accessibility();
        }
    }
}

impl Widget for MarkA11yInPaint {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.repaint.borrow_mut() = Some(mount.repaint_handle());
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// A second, NEVER-marked leaf used as the band-aid sentinel (assertion
// #2): a global "mark everything a11y-dirty" over-fix would flip this
// widget's bit too. It never calls mark_dirty.
struct QuietLeaf;

impl Renderable for QuietLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for QuietLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 30.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ═══════════════════════════════════════════════════════════════════════
// `mark_dirty(accessibility=true)` from inside paint() routes THIS
// widget's per-widget `accessibility_dirty` bit through the canonical
// pending-dirty drain (and ONLY accessibility — not layout).
//
// Band-aid-immune:
//   #1 asserts the real arena `DirtyBits.accessibility_dirty()` for THIS
//      widget id (the §12.6 publish-walk input) — not a trace / return.
//   #2 a SECOND un-marked sibling's `accessibility_dirty` MUST stay
//      FALSE (catches a global "mark everything a11y-dirty" over-fix).
//   #3 `layout_dirty` MUST stay FALSE (three bits independent; catches a
//      "route a11y as LayoutAffecting" over-fix).
//
// RED today: the PaintOnly drain arm (`runtime.rs:2000-2004`) calls only
// `mark_paint()`, never `mark_accessibility()`, so after the drain
// `accessibility_dirty()` reads FALSE. GREEN when the wiring routes the
// a11y flag through to `bits.mark_accessibility()`.
// ═══════════════════════════════════════════════════════════════════════
#[test]
fn mark_dirty_accessibility_routes_widget_a11y_bit_through_drain() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(411).unwrap()));

            let armed = MarkA11yInPaint {
                repaint: std::cell::RefCell::new(None),
                arm: std::cell::Cell::new(true),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(armed));
            let (quiet_id, _qh) = runtime.arena_mut().insert(Box::new(QuietLeaf));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Measured pass: the armed widget's body fires
            // `self.mark_dirty(accessibility=true)`. End-of-frame
            // `clear_all_dirty_bits` zeroes the per-widget arena bits
            // AFTER the enqueue (which targets the SEPARATE
            // PENDING_WIDGET_DIRTY queue), so the queue entry survives.
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Baseline: immediately post-paint (before the drain) the
            // arena bits are CLEAN — the end-of-frame clear ran. Proves
            // the assertion below observes the DRAIN's effect, not a
            // stale insert-time bit.
            let pre_drain = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a DirtyBits sidecar entry");
            assert!(
                !pre_drain.paint_dirty()
                    && !pre_drain.layout_dirty()
                    && !pre_drain.accessibility_dirty(),
                "[baseline] end-of-frame clear must zero all three bits \
                 before the drain (got layout={} paint={} a11y={}). If this \
                 fails, the test cannot distinguish the drain's effect from \
                 a stale insert-time bit.",
                pre_drain.layout_dirty(),
                pre_drain.paint_dirty(),
                pre_drain.accessibility_dirty(),
            );

            // Drain the pending-widget-dirty queue — the SAME drain the
            // runtime runs at the top of every frame.
            runtime.drain_pending_signal_dirty();

            let bits = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a DirtyBits sidecar entry");

            // #1 — accessibility_dirty MUST be true: the wired effect of an
            //      accessibility-flag user-dirty. This is the §12.6 publish-
            //      walk gate; without it the next AccessKit TreeUpdate never
            //      re-reads this widget's `accessibility()`.
            assert!(
                bits.accessibility_dirty(),
                "[#1] Entry 18 / Entry 16 remainder (ARCH §12.3:5050-5057 + \
                 §12.6:5211-5216): `Widget::mark_dirty(accessibility=true)` \
                 from inside paint() MUST flip THIS widget's per-widget \
                 `accessibility_dirty` bit so the step-10 AccessKit publish \
                 walk re-emits its node. RED until P4.11.18a routes the a11y \
                 flag through to `bits.mark_accessibility()`. The production \
                 PaintOnly drain arm at runtime.rs:2000-2004 calls only \
                 `mark_paint()` (dirty.rs:139), leaving accessibility_dirty \
                 false (concession at widget.rs:786-788)."
            );

            // #2 — the un-marked sibling's accessibility_dirty MUST stay
            //      FALSE. Catches a global "mark everything a11y-dirty"
            //      over-fix that would green #1 without per-widget routing.
            let quiet_bits = runtime
                .arena()
                .dirty_bits_for(quiet_id)
                .expect("quiet widget must have a DirtyBits sidecar entry");
            assert!(
                !quiet_bits.accessibility_dirty(),
                "[#2] an un-marked sibling widget MUST NOT have its \
                 accessibility_dirty flipped — the a11y mark must route the \
                 MARKING widget's id only, not a global flip."
            );

            // #3 — layout_dirty MUST stay FALSE on the marked widget: the
            //      three dirty bits are independent (ARCH §12.3). Guards
            //      against a "route a11y as LayoutAffecting" over-fix.
            assert!(
                !bits.layout_dirty(),
                "[#3] mark_dirty(layout=false, accessibility=true) MUST NOT \
                 flip layout_dirty (ARCH §12.3 — the three dirty bits are \
                 independent)."
            );
        });
    });
}
