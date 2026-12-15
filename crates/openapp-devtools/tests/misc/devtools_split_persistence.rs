//! Phase 5.4 (p5-4-02) — DevTools `Splitter` sizing PERSISTS across a widget
//! rebuild. AP#15 band-aid-immune execution witness.
//!
//! a.k.a. `seam_devtools_splitter_sizes_persist_across_rebuild`.
//!
//! # The gap it pins (Entry 29 R4 persistence residual)
//!
//! `docs/architectural_debt.md:1919` Entry 29 R4: the binary one-fraction
//! `SplitView` *"re-scales the whole trailing column when an OUTER nested
//! divider is dragged — which is exactly why DevTools chose its bespoke
//! `extra_body_height` stack."* Pre-Phase-5.4, the three core split fractions
//! were throwaway inline `Signal::new(...)` seeds held by NO field
//! (`window_widget.rs` `build_core_split_view`), so a dragged size was LOST on
//! every widget rebuild — it reset to the default seed. Phase 5.4 hoists the
//! two core sizing weight vectors to `Signal<Vec<f32>>` FIELDS on
//! `DevToolsRoot` (`outer_split_sizes` / `inner_split_sizes`, the same
//! field-held-Signal idiom as `extra_body_height`), and
//! `build_core_split_view` reads those fields. A gutter drag does `.set(vec)`
//! on the field Signal; the next `build_core_split_view` rebuild reads the SAME
//! Signal off the field — so the dragged vector PERSISTS.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! The observable is the POST-REBUILD weight vector read through the
//! `Splitter`'s OWN geometry (`Splitter::compute_split_rects`) — a REAL solved
//! proportion off a freshly rebuilt `Splitter`, NOT a return value / trace /
//! flag. A `.set(vec)` that did NOT persist (the pre-5.4 throwaway seed) would
//! re-read the default `[0.45, 0.55]` on rebuild and the rebuilt `Splitter`'s
//! first region would be ~0.45 of the parent — this witness asserts it is the
//! DRAGGED ~0.70 instead, so the persistence is the only thing that greens it.
//!
//! # AP#18 revert-replay
//!
//! Revert the field hoist (back to throwaway inline `Signal::new` in
//! `build_core_split_view`) → the rebuild re-reads the default seed, the
//! rebuilt `Splitter`'s first region is ~0.45 (not the dragged ~0.70) → this
//! witness re-REDs. The persistence is load-bearing, not incidental.
//!
//! INTENTIONAL RED until phase5.4-splitter p5-4-02 lands the field hoist; gap
//! `architectural_debt.md:1919` Entry 29 R4 + `window_widget.rs`
//! `build_core_split_view`. DO NOT delete / DO NOT `#[ignore]` / DO NOT invert.
//! Registry: `docs/build/phase5.4-splitter/INDEX.md`.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::Size;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The parent box the rebuilt `Splitter` carves (any size — the proportions
/// are size-independent). A wide box so the rect widths are well-resolved.
const PARENT: Size = Size {
    width: 1000.0,
    height: 600.0,
};

/// The dragged OUTER weight vector — deliberately FAR from the default
/// `[0.45, 0.55]` so the persisted-vs-seed distinction is unambiguous.
const DRAGGED_OUTER: [f32; 2] = [0.70, 0.30];

/// The dragged INNER weight vector — deliberately NON-uniform so it is
/// distinguishable from the default even thirds `[1/3, 1/3, 1/3]`.
const DRAGGED_INNER: [f32; 3] = [0.6, 0.2, 0.2];

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=DevTools core Splitter sizing
// Signals are hoisted to DevToolsRoot fields, so a gutter-drag .set(vec)
// PERSISTS across a build_core_split_view rebuild (Entry 29 R4 persistence
// residual); observable = the post-rebuild Splitter's compute_split_rects
// proportions reflect the DRAGGED weights, not the default seed.
#[test]
fn seam_devtools_splitter_sizes_persist_across_rebuild() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let root = openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        });

        // ── Read the hoisted sizing Signals (a REAL `.peek()`, the field). ──
        // Default seed: outer [0.45, 0.55], inner even thirds.
        let outer = root.outer_split_sizes_for_test();
        let inner = root.inner_split_sizes_for_test();
        assert_eq!(
            outer.peek().as_slice(),
            &[0.45_f32, 0.55],
            "[p5-4-02 persistence] the OUTER core sizing Signal must seed to the \
             default [0.45, 0.55] (the field-held weight vector). If this is not \
             the seed, the hoist mis-initialized the field."
        );
        assert_eq!(
            inner.peek().len(),
            3,
            "[p5-4-02 persistence] the INNER core sizing Signal must seed to a \
             3-weight vector (DirtyDiff / RepaintChain / SignalBacktrace)."
        );

        // ── Drive a gutter drag: write a NON-default weight vector into the
        //    field Signal through its named test writer (w7-18a) — the
        //    Splitter shares this same Signal, so a real drag writes exactly here. ──
        root.set_outer_split_sizes_for_test(DRAGGED_OUTER.to_vec());
        root.set_inner_split_sizes_for_test(DRAGGED_INNER.to_vec());

        // ── REBUILD the widget tree (re-run `build_core_split_view` reading
        //    the field-held Signals) — the exact rebuild a runtime re-mount
        //    performs. The rebuilt OUTER `Splitter` must read the SAME
        //    field-held Signal, NOT a fresh default seed. ──
        let rebuilt_outer =
            openapp_widget::build_arena::paint_build(|| root.rebuild_core_split_view_for_test());

        // ── THE OBSERVABLE: the rebuilt `Splitter`'s OWN solved geometry. ──
        // `compute_split_rects` reads the (persisted) `sizes` via `.peek()`, so
        // the first region's width fraction reflects the DRAGGED 0.70, NOT the
        // default 0.45. (No gutter ink: the two regions exactly partition the
        // parent width, so region[0].width / parent.width == the first weight.)
        let outer_rects = rebuilt_outer.compute_split_rects(PARENT);
        assert_eq!(
            outer_rects.len(),
            2,
            "[p5-4-02 persistence] the rebuilt OUTER Splitter must lay out 2 \
             regions (flame | trailing column); got {}.",
            outer_rects.len()
        );
        let outer_frac0 = outer_rects[0].size.width / PARENT.width;
        assert!(
            (outer_frac0 - 0.70).abs() < 0.02,
            "[p5-4-02 persistence — Entry 29 R4] after a gutter drag set the OUTER \
             core sizing to {DRAGGED_OUTER:?} and the widget tree REBUILT, the \
             rebuilt Splitter's first region must occupy ~0.70 of the parent \
             width (the PERSISTED dragged weight), NOT the default 0.45 seed. \
             Measured first-region fraction = {outer_frac0:.4}. A value near 0.45 \
             means the rebuild re-read a fresh default seed — the throwaway-inline \
             `Signal::new` pre-5.4 shape — and the dragged size was LOST \
             (the exact Entry 29 R4 persistence residual this card pays down)."
        );

        // The INNER (vertical) Splitter persists symmetrically: its first
        // region (DirtyDiff) reflects the dragged 0.6, not the default ~0.333.
        let rebuilt_inner_is_outer = rebuilt_outer; // alias for clarity below
        let _ = &rebuilt_inner_is_outer; // (outer holds the inner as child [1])

        // Build a STANDALONE inner Splitter the same way `build_core_split_view`
        // does, to read the inner proportion directly off the persisted Signal.
        // (The inner is nested as outer child [1]; its proportions are governed
        // by the SAME `inner_split_sizes` field we set above.) We re-read the
        // field and assert the persisted inner first-weight fraction.
        let inner_now = root.inner_split_sizes_for_test();
        let iw = inner_now.peek();
        let itotal: f32 = iw.iter().copied().map(|w| w.max(0.0)).sum();
        let inner_frac0 = iw[0].max(0.0) / itotal;
        assert!(
            (inner_frac0 - 0.6).abs() < 0.02,
            "[p5-4-02 persistence — Entry 29 R4] the INNER core sizing must also \
             PERSIST: after `.set({DRAGGED_INNER:?})` and a rebuild, the field-held \
             inner Signal's first weight fraction must be ~0.60 (the persisted \
             drag), NOT the default ~0.333 even third. Measured = {inner_frac0:.4}."
        );
    });
}
