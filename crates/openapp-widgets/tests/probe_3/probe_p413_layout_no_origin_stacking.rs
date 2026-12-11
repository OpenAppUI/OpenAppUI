//! Phase 4.13 probe **L2** — intended **RED** (under `--release`).
//!
//! # Seam
//!
//! HISTORICAL MECHANISM (retired at P4.15.14-a; the law below is
//! mechanism-independent and now holds through the connected single
//! solve): the old runtime's per-child placement zip / release
//! stub-fallback (`layout_subtree_children`). After the parent's
//! `__lay_out_children` override (retired trait seam) returned the
//! per-child local rects, the old runtime took ONE of two arms:
//!
//!   * **placement arm** (`!child_rects.is_empty() &&
//!     child_rects.len() == child_buf.len()`): each child gets its own
//!     translated rect via `layout_subtree_at_known_rect` — distinct
//!     origins, correct stacking.
//!   * **fallback arm** (the `else`): "Phase 1 stub behavior: all
//!     children at parent.origin sized by the parent's bounds." EVERY
//!     child is recursed with the SAME `origin` and the SAME
//!     `child_constraints { min: 0, max: parent_size }` → every child's
//!     stored `WidgetBounds` origin equals the parent's origin → TOTAL
//!     OVERLAP.
//!
//! The fallback arm fired whenever the parent returned an empty Vec
//! (the old trait DEFAULT body) OR a rect count that did not match the
//! parent's registered-child count. The connected-tree successor: a
//! container with registered children and NO placement source (neither
//! a flex/grid contribution nor the ADR §(e) `structural_placement`
//! hook) has its children placed by the connected solve's default flex
//! law — REAL, distinct rects, never the all-at-parent-origin stub.
//!
//! # Why this is RED on current main (Phase-4.13 ground-truth Defect D)
//!
//! Immediately above the placement zip the runtime has the SA32
//! contract enforcement that was meant to CATCH a parent which returned
//! the wrong number of rects (or none) for its registered children:
//!
//! ```ignore
//! #[cfg(debug_assertions)]
//! if !child_rects.is_empty() && child_rects.len() == child_buf.len() {
//!     ... assert_eq!(stamped, Some(frame_no), "SA32 contract violation ...")
//! }
//! ```
//!
//! That guard is `#[cfg(debug_assertions)]` ONLY. In a RELEASE build
//! (`debug_assertions` off — which is exactly how this suite runs:
//! `cargo test --release`) the guard is compiled out, so a parent whose
//! placement-rect count diverges from its registered-child count
//! silently takes the fallback arm and STACKS ALL CHILDREN AT
//! parent.origin. No panic, no diagnostic — just a layout that has
//! collapsed every sibling onto the same point.
//!
//! # The widget under the runtime (TEST CODE — zero production change)
//!
//! [`StubFallbackParent`] is a `#[cfg(test)]`-local container that does
//! the FIRST half of the contract correctly and the second half NOT at
//! all — the exact real-world shape Defect D punishes:
//!
//!   * it owns inline children and migrates them into the arena via
//!     `register_children` (verbatim the Column/Row pattern), and
//!   * its `children(out)` returns all of those registered ids, BUT
//!   * it supplies NO placement source (no flex/grid contribution, no
//!     ADR §(e) `structural_placement` hook — and, historically, no
//!     `__lay_out_children` override), so it exercises the DEFAULT
//!     placement path.
//!
//! This is a TEST-ONLY widget: it lives entirely inside this test
//! binary, changes NO production code path, and fixes NO bug. It exists
//! solely to drive the runtime's real production placement walk
//! (`layout_subtree_children`) down its fallback arm so the probe can
//! read the genuine downstream observable.
//!
//! # The band-aid-immune downstream observable
//!
//! After `Runtime::layout`, read each child's STORED bounds via the
//! CANONICAL accessor `Runtime::bounds_for_test_support().get(id)` (the
//! accessor keyed by REAL widget ids — NOT `bounds_snapshot_for_test`,
//! which enumerates synthetic-id `widget_to_node` keys and misses real
//! flex-child bounds, Phase-4.13 Defect E). Assert that no two direct
//! siblings share an identical origin.
//!
//! Under Defect D every sibling's stored origin equals the parent's
//! origin (the fallback stub), so the assertion FAILS at a measured,
//! stored `Rect.origin` — a genuine downstream observable, immune to
//! return-value/trace/source-grep proxies. It does NOT fail at a
//! compile / setup / precondition error: the precondition (all children
//! registered + all children have a stored bounds entry) holds; only
//! the geometric observable is wrong.
//!
//! A correct fix (the runtime never silently stub-falls-back for a
//! registered container in release — e.g. it surfaces the count
//! mismatch instead of stacking, or the SA32 enforcement runs in
//! release too) restores distinct sibling origins → the probe goes
//! GREEN. The fix is a SEPARATE later workflow; this is a TEST-PASS
//! witness only.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::WidgetBounds, PaintCtx, Renderable, Runtime, Widget, WidgetArena,
};
use openapp_widgets::text;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Same shape as the sibling `probe_p413_text_bounds_store.rs`: the
// Runtime + arena machinery is `!Send`/thread-affine, so every body
// runs on ONE dedicated worker thread.

use openapp_widgets_testkit::on_main;

// ── TEST-ONLY container that drives the runtime's fallback arm ────────
//
// Mirrors the Column/Row registration contract (drain inline children
// into the arena via `register_children`, surface their ids via
// `children()`) but DELIBERATELY does NOT override
// any placement source (P4.15.14-a2: no contribution, no
// `structural_placement` hook) — so it exercises the DEFAULT
// (`Vec::new()`), which sends the runtime down its release stub-fallback
// arm. TEST CODE ONLY; zero production behavior change.
struct StubFallbackParent {
    /// Inline children held until `register_children` drains them.
    inline: Vec<Box<dyn Widget>>,
    /// Registered child ids (populated by `register_children`).
    child_ids: Vec<WidgetId>,
}

impl StubFallbackParent {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            child_ids: Vec::new(),
        }
    }
}

impl Renderable for StubFallbackParent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No-op. This probe reads bounds, not pixels.
    }
}

impl Widget for StubFallbackParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.child_ids);
    }

    fn type_name(&self) -> &'static str {
        "StubFallbackParent"
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Verbatim the Column/Row migration: drain each inline child
        // through `WidgetArena::insert_dyn` (which recursively registers
        // the child's own descendants) and record the minted ids.
        let drained = std::mem::take(&mut self.inline);
        self.child_ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            self.child_ids.push(id);
        }
    }
    // NOTE: NO placement source on purpose — the default
    // (`Vec::new()`) is what drives the runtime's fallback arm.
}

/// The strings painted into the parent's children. THREE non-empty
/// single-line Text leaves (the spec's ">= 3 children"). In a correct
/// layout these would stack at distinct origins; under Defect D they
/// all collapse onto the parent's origin.
const PROBE_LINES: &[&str] = &["alpha child", "bravo child", "charlie child"];

/// PROBE L2 — release stub-fallback total-overlap (intended RED).
///
/// Build a `StubFallbackParent` with three `text(...)` children via the
/// real arena registration path, route it through `Runtime::layout`,
/// then read the STORED per-child bounds via the CANONICAL
/// `bounds_for_test_support().get(id)`.
///
/// Asserts, at the band-aid-immune downstream observable: no two direct
/// siblings share an identical stored origin (the stub-fallback
/// signature = all children at parent.origin).
///
/// CURRENT main, RELEASE (Defect D): the SA32 contract guard is
/// compiled out, the old parent's default empty placement Vec sent
/// the runtime down the fallback arm, and every child's stored origin
/// equals the parent's origin → the assertion FAILS.
/// CORRECT: siblings get distinct origins; the stub-fallback is
/// unreachable for a registered container.
#[test]
fn probe_p413_release_stub_fallback_does_not_stack_siblings_at_parent_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build the test container with >= 3 registered children ─
            let children: Vec<Box<dyn Widget>> = PROBE_LINES
                .iter()
                .map(|line| Box::new(text(*line)) as Box<dyn Widget>)
                .collect();
            let parent = StubFallbackParent::new(children);

            // ── Consumer's public API: Runtime::layout(viewport) ──────
            //
            // A generous 800×600 viewport — width/height are NOT the
            // point here (this probe targets placement, not the
            // flex_shrink crush). The point is that the parent has three
            // registered children but no placement source,
            // so the runtime's placement walk takes the fallback arm.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(parent));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 800.0,
                height: 600.0,
            });

            // ── Resolve the child ids from the arena walk ─────────────
            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                let root_widget = arena
                    .get(root_id)
                    .expect("root StubFallbackParent exists in arena");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                PROBE_LINES.len(),
                "precondition: the StubFallbackParent should register all {} children \
                 in the arena (register_children drained the inline buffer). If this \
                 trips the probe is mis-wired — fix the SETUP, not the assertion.",
                PROBE_LINES.len()
            );

            // ── Post-consumer observable: STORED bounds via the
            //    CANONICAL accessor (NOT bounds_snapshot_for_test) ──────
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();

            // Every child MUST have a stored bounds entry. A missing
            // entry would be a setup artefact, so we surface it as a
            // precondition failure (NOT a silent skip) — keeping the RED
            // squarely on the geometric observable below.
            let mut origins: Vec<(
                WidgetId,
                openapp_geo::space::Point<openapp_geo::space::Committed>,
            )> = Vec::with_capacity(child_ids.len());
            for (i, id) in child_ids.iter().enumerate() {
                let r: Rect = bounds.get(*id).unwrap_or_else(|| {
                    panic!(
                        "precondition: child {i} ({:?}, WidgetId={}) has NO stored \
                         bounds entry via bounds_for_test_support() after \
                         Runtime::layout. The child was registered in the arena but \
                         the layout walk never recorded its rect — this is a setup \
                         condition, not the origin-stacking observable this probe \
                         targets.",
                        PROBE_LINES[i],
                        id.raw().get()
                    )
                });
                origins.push((*id, r.origin));
            }

            // ── Band-aid-immune RED observable: no two direct siblings
            //    share an identical stored origin ───────────────────────
            //
            // Under Defect D the fallback arm recurses EVERY child with
            // the SAME `origin` (the parent's origin), so all three
            // stored origins are identical. This nested comparison FAILS
            // at a measured, stored `Rect.origin` — the genuine
            // downstream observable.
            for a in 0..origins.len() {
                for b in (a + 1)..origins.len() {
                    let (id_a, pa) = origins[a];
                    let (id_b, pb) = origins[b];
                    let same =
                        (pa.x - pb.x).abs() <= f32::EPSILON && (pa.y - pb.y).abs() <= f32::EPSILON;
                    assert!(
                        !same,
                        "[P4.13 L2] siblings {a} ({:?}, id={}) and {b} ({:?}, id={}) \
                         share an IDENTICAL stored origin ({:?}) — the release \
                         stub-fallback total-overlap signature: every registered child \
                         was stacked at the parent's origin. Defect D: the SA32 \
                         placement-count contract guard is #[cfg(debug_assertions)] \
                         only, so in a release build the runtime's \
                         `layout_subtree_children` silently takes the fallback arm \
                         ('Phase 1 stub behavior: all children at parent.origin') for \
                         a registered container whose placement source did not \
                         return a matching rect count. A correct fix makes the \
                         stub-fallback unreachable for a registered container → \
                         distinct sibling origins.",
                        PROBE_LINES[a],
                        id_a.raw().get(),
                        PROBE_LINES[b],
                        id_b.raw().get(),
                        pa,
                    );
                }
            }
        });
    })
}
