//! PROVE-IT — BUG #08 [P3] — `DirtyBits` sidecar HashMap grows unbounded:
//! removed widgets are never pruned from `WidgetArena.dirty`.
//!
//! # Bug
//!
//! `WidgetArena::remove` (crates/openapp-widget/src/arena.rs:~1521) sweeps EVERY
//! sidecar for the removed widget — `pseudo_state_bits`, `parent_of`,
//! `drop_target_registry`, `drag_source_registry`, `size_reporter_registry`,
//! `caret_position_registry`, `caret_view_registry` — EXCEPT `dirty`. The
//! in-source comment promises that a deferred "P3.9 end-of-frame cleanup drops
//! both maps in lockstep when the arena slot is genuinely gone", but that prune
//! DOES NOT EXIST. The only end-of-frame dirty hook,
//! `WidgetArena::clear_all_dirty_bits` (arena.rs:~1939), iterates `dirty.values()`
//! and calls `bits.clear()` — it clears the VALUES, never removes ENTRIES.
//!
//! Since `WidgetId`s are minted monotonically (`next_id.checked_add(1)`,
//! arena.rs:~1493) and `insert_inner` stamps a fresh `dirty` entry per insert
//! (arena.rs:~1507), every insert+remove churn leaks exactly one permanent
//! `(WidgetId, DirtyBits)` entry. Over sustained churn (popup/find-bar
//! open→dismiss, `for_each`/`dynamic` row swaps) the `dirty` map grows without
//! bound while the live arena stays small.
//!
//! # What this asserts (the CORRECT post-fix behavior — Style A RED witness)
//!
//! Drive the GENUINE realistic teardown path: `Runtime::remove_widget(id)` (the
//! public API a dismissing popup / swapping `for_each` row uses), which defers to
//! the next `Runtime::tick`'s top-of-frame drop-queue drain →
//! `remove_widget_now` → `arena.remove(w)`. Each `tick` also runs the genuine
//! end-of-frame `clear_all_dirty_bits` hook. We churn N insert→settle→remove
//! cycles (each through a real `tick`), then assert:
//!
//!   `arena.dirty_sidecar_len() == arena.len()`
//!
//! i.e. the `dirty` sidecar is BOUNDED by the live slot count, with one
//! permanently-resident widget keeping the live count non-zero so the equality is
//! decisive (must equal exactly 1, not 0 and not N+1).
//!
//! # Predicted outcome on buggy origin/main: RED (FAIL_ASSERT)
//!
//! On origin/main, `dirty_sidecar_len()` accumulates ~`CHURNS` leaked entries
//! (one per removed widget) on top of the live count, so the assert fails with a
//! left value ≈ `CHURNS + 1` against a right value of `1`. After the fix (prune
//! the `dirty` entry when the slot is genuinely gone) it stays at the live count.
//!
//! # Why this is NOT a tautology
//!
//! It does not call the private `clear_all_dirty_bits` line or poke
//! `arena.dirty` directly. It exercises the real `Runtime` churn path an app
//! hits (insert → set_root → tick → remove_widget → tick) and reads the
//! independent public `dirty_sidecar_len()` accessor (arena.rs:~2075, which had
//! zero callers before this test). The live-baseline widget makes the comparison
//! non-vacuous: a buggy arena that NEVER cleaned the sidecar and a buggy arena
//! that cleaned EVERYTHING (including live entries) would BOTH fail it.
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT use `#[should_panic]`.
//! DO NOT weaken/invert the assertions. RED on origin/main; GREEN after the
//! sidecar-prune fix lands.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── `on_main` single-worker serializer (canonical template) ──────────────────
// Inserting widgets into the arena touches the per-runtime signal machinery,
// which is thread-affine (openapp-signals asserts every access happens on the
// thread that first touched it). libtest schedules each `#[test]` on a distinct
// worker, so route the body through a singleton worker thread. Same shim
// `ax_dirty_set_per_window.rs` / `behav_p5_3_for_each_churn_no_leak.rs` use.

use openapp_test_worker::on_main;

// ── Minimal leaf widget (no-op bodies; never `unimplemented!()`) ──────────────

struct Leaf;

impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

const VIEWPORT: Size = Size {
    width: 100.0,
    height: 100.0,
};

/// Number of insert→remove churn cycles. Each leaks one permanent `dirty`
/// entry on buggy origin/main; the gap (~CHURNS) is enormous vs. the live
/// count of 1, so the RED is decisive (not a one-off off-by-one).
const CHURNS: usize = 64;

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// BUG #08 — the `dirty` sidecar must not accumulate entries for removed
/// widgets across sustained insert/remove churn.
#[test]
fn dirty_sidecar_stays_bounded_under_insert_remove_churn() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
        let mut painter = MockPainter::new();

        // A persistent root widget that lives for the whole test. It keeps the
        // live slot count non-zero so the final equality (`dirty_sidecar_len ==
        // arena.len()`) is decisive: it must land at exactly 1, ruling out both
        // an arena that never prunes (left ≈ CHURNS+1) AND a hypothetical arena
        // that over-prunes live entries (left would be 0).
        let (root_id, _) = rt.arena_mut().insert_dyn(Box::new(Leaf));
        rt.set_root(root_id);

        // Settle the initial build so the root's freshly-inserted dirty bits get
        // cleared by the end-of-frame `clear_all_dirty_bits` hook.
        pump(&mut rt, &mut painter, 2);

        // Realistic churn: a transient widget is inserted, painted (so it earns
        // its own `dirty` entry + end-of-frame clear), then torn down through the
        // PUBLIC `remove_widget` deferral path — exactly what a popup/find-bar
        // dismiss or a `for_each` row swap drives. After each removal we pump
        // extra frames so the deferred drop-queue drain AND any end-of-frame
        // sidecar prune fully settle before the next cycle.
        for _ in 0..CHURNS {
            let (transient_id, _) = rt.arena_mut().insert_dyn(Box::new(Leaf));
            // Paint it once so the transient widget has a live, cleared dirty
            // entry before removal (mirrors a widget that rendered ≥1 frame).
            pump(&mut rt, &mut painter, 1);

            // Public teardown — records the intent; the genuine teardown
            // (`remove_widget_now` → `arena.remove`) runs at the top of the next
            // tick.
            rt.remove_widget(transient_id);

            // Drain the deferred removal + run two end-of-frame clears so any
            // (post-fix) deferred sidecar prune lands well within the window.
            pump(&mut rt, &mut painter, 2);
        }

        // Final settle.
        pump(&mut rt, &mut painter, 2);

        let live = rt.arena().len();
        let sidecar = rt.arena().dirty_sidecar_len();

        // Sanity: the churn genuinely tore the transients out of the arena, so
        // only the persistent root remains live. (Non-vacuity guard — if this
        // tripped, the churn never actually removed anything and the headline
        // assert would be meaningless.)
        assert_eq!(
            live, 1,
            "setup: after the churn only the persistent root should be live \
             (got {live}); the transient widgets must have been torn out"
        );

        // HEADLINE (BUG #08). The `dirty` sidecar must be bounded by the live
        // slot count. On buggy origin/main it instead holds the live root PLUS
        // one leaked entry per removed transient (~{CHURNS}), so this fails with
        // left ≈ CHURNS+1 vs. right = 1.
        assert_eq!(
            sidecar,
            live,
            "BUG #08: the `dirty` sidecar HashMap must be pruned when a widget's \
             arena slot is genuinely removed. Expected dirty_sidecar_len == \
             arena.len() == {live} (only the persistent root), but got \
             dirty_sidecar_len == {sidecar}. A value of ~{} (== {CHURNS} leaked \
             entries + 1 live root) is the unbounded-growth defect: \
             `WidgetArena::remove` never sweeps `dirty`, and \
             `clear_all_dirty_bits` clears VALUES not ENTRIES — so every \
             insert/remove churn leaks one permanent (WidgetId, DirtyBits) entry.",
            CHURNS + 1
        );
    });
}
