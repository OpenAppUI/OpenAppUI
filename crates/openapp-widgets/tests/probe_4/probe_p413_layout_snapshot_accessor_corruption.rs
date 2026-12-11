//! Phase 4.13 probe **L6** — corrupted test accessor (intended **RED**).
//!
//! # Seam
//!
//! [`Runtime::bounds_snapshot_for_test`]
//! (`crates/openapp-widget/src/runtime.rs` — re-derived on this worktree
//! @ ~:6444) vs the CANONICAL [`Runtime::bounds_for_test_support`]
//! (`runtime.rs` @ ~:6350). The snapshot accessor builds its output by
//! enumerating `self.widget_to_node.keys()` and looking each up in
//! `self.bounds`:
//!
//! ```ignore
//! self.widget_to_node
//!     .keys()
//!     .filter_map(|wid| self.bounds.get(*wid).map(|rect| (*wid, rect)))
//!     .collect()
//! ```
//!
//! But `self.widget_to_node` (the per-window NodeId sidecar) is keyed by
//! the runtime flex path's SYNTHETIC ids, NOT the real arena child ids:
//! `lay_out_flex_with_rects_runtime`
//! (`crates/openapp-widgets/src/flex_helper.rs` @ ~:563/:589) mints
//! `synthetic_widget_id(i)` = `WidgetId::from_raw(i + 1)`
//! (`flex_helper.rs::synthetic_widget_id` @ ~:293) per DECLARATION INDEX
//! and installs those into the shared sidecar
//! (`layout_ctx.rs::compute_flex` `sidecar.insert(*child_id, node)` @
//! ~:498). Meanwhile `self.bounds` is keyed by the REAL arena child ids
//! the runtime placement walk records
//! (`runtime.rs::layout_subtree*` — `bounds.insert(id, rect)` @ ~:7638 /
//! ~:7923, where `id` is the real arena `WidgetId` from
//! `widget.children(&mut child_buf)`).
//!
//! Consequence (Defect E): `bounds_snapshot_for_test()` enumerates the
//! SYNTHETIC keys, so it MISSES the real flex-child ids entirely — a
//! flex container's real children are simply absent from the snapshot.
//! Any test that trusts that snapshot to enumerate flex-child bounds is
//! reading a false-green source. The CORRECT accessor (and the one every
//! Phase-4.13 probe reads through) is
//! `bounds_for_test_support().get(real_id)`, which borrows `&self.bounds`
//! directly and is keyed by the real ids.
//!
//! # What this probe pins (the band-aid-immune downstream observable)
//!
//! After ONE `Runtime::layout` of a flex container with >= 2 children,
//! for every REAL flex-child id returned by the arena walk:
//!
//!   (1) `bounds_for_test_support().get(real_id).is_some()` — the real
//!       child's rect IS present in `self.bounds` (the layout walk
//!       recorded it). This is the GREEN-side fact that proves the bounds
//!       genuinely exist; the snapshot accessor is what's broken, not the
//!       layout output.
//!
//!   (2) the set of ids in `bounds_snapshot_for_test()` CONTAINS that
//!       same real id. This is the RED observable: under Defect E the
//!       snapshot is keyed by synthetic ids and OMITS the real child ids,
//!       so this membership check FAILS — at a concrete, measured
//!       collection-membership observable (a real `WidgetId` missing from
//!       the snapshot's id set), NOT at a compile/setup/precondition
//!       error.
//!
//! ## Defeating numeric coincidence (why this RED is genuine, not faked)
//!
//! The arena mints ids post-order (children before parents —
//! `arena.rs::insert_dyn` calls `register_children` BEFORE
//! `insert_inner` @ ~:976/:1006) starting at `NonZeroU64::MIN` (= 1,
//! `arena.rs` @ ~:408). For a single Column inserted first, its real
//! children would get ids 1..N — which numerically COLLIDE with the
//! synthetic ids 1..N, so `self.bounds.get(synthetic_id)` would
//! coincidentally resolve to the real child's rect and MASK the defect
//! (exactly the "plausibly masked for a single Column" caveat in the
//! Phase-4.13 ground truth).
//!
//! To make the witness band-aid-immune this probe PUSHES the real
//! flex-child ids out of the synthetic range first: it inserts a run of
//! standalone filler leaves into the arena (consuming the low ids 1..K)
//! BEFORE inserting the real tree, so every real flex-child id is
//! comfortably > the max synthetic id the layout ever mints (the inline
//! children of each flex container are few). The probe asserts that
//! invariant up front (`real_id > max_synthetic`) and only THEN checks
//! snapshot membership — so a passing membership check could not be a
//! numeric-collision artefact. Under Defect E the snapshot's id set is a
//! subset of `{ synthetic 1..max } ∪ { real parent/container ids }` and
//! cannot contain a real flex-CHILD id that lies above the synthetic
//! range → (2) FAILS for real, witnessing the corrupted accessor.
//!
//! CURRENT (broken): `bounds_snapshot_for_test` misses real flex-child
//! ids (false-green source) → (2) RED.
//! CORRECT: the snapshot accessor enumerates real arena ids matching
//! `bounds_for_test_support` → every real flex-child id is present → (2)
//! GREEN.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::num::NonZeroU64;

use openapp_geo::Size as GeoSize;
use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Styled;
use openapp_widget::{test_support::WidgetBounds, Runtime};
use openapp_widgets::{column, row, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Same shape as `tests/probe_p413_text_bounds_store.rs` /
// `tests/probe_p413_layout_sibling_id_distinctness.rs`: the Runtime +
// arena machinery is `!Send`/thread-affine, so every body runs on ONE
// dedicated worker thread.

use openapp_widgets_testkit::on_main;

/// Explicit font size so each Text leaf has a comfortably non-degenerate
/// intrinsic — the flex containers get positive height and the children
/// genuinely participate in the layout walk (real bounds recorded).
const PROBE_FONT_SIZE: f32 = 20.0;

/// Number of standalone filler leaves inserted into the arena BEFORE the
/// real tree. Each consumes one low real id (1..=FILLER_LEAVES), so the
/// real tree's ids start at `FILLER_LEAVES + 1`. With at most 3 inline
/// children per flex container below, the max synthetic id the runtime
/// flex path mints is 3 (`synthetic_widget_id(2)` = `from_raw(3)`); 16
/// filler leaves push every real flex-child id far above that, defeating
/// the numeric-collision masking described in the module docs.
const FILLER_LEAVES: usize = 16;

/// PROBE L6 — corrupted snapshot accessor (intended RED).
///
/// Tree (one `Runtime::layout`, tight desktop viewport), built AFTER a
/// run of `FILLER_LEAVES` standalone filler leaves so the real ids are
/// pushed out of the synthetic range:
///
/// ```text
/// Column                              (real root)
///  ├─ Row 0  [ text, text, text ]     (3 real flex children)
///  └─ Row 1  [ text, text, text ]     (3 real flex children)
/// ```
///
/// Two sibling Rows guarantee the synthetic-id sidecar is exercised
/// (each Row mints `synthetic_widget_id(0..=2)`), and the filler prefix
/// guarantees every REAL grandchild id is > the max synthetic id (3).
///
/// Asserts, at the band-aid-immune downstream observable, for every real
/// flex-child (grandchild) id:
///   (1) `bounds_for_test_support().get(id).is_some()` — the rect exists
///       (GREEN-side proof the layout recorded it), and
///   (2) the `bounds_snapshot_for_test()` id-set CONTAINS that real id.
///
/// CURRENT main (Defect E): the snapshot enumerates synthetic
/// `widget_to_node.keys()` and OMITS the real flex-child ids → (2) FAILS.
/// CORRECT: the snapshot enumerates real arena ids → (2) passes.
#[test]
fn probe_p413_bounds_snapshot_omits_real_flex_child_ids() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // ── Push the low ids out of the synthetic range ────────────
            //
            // Insert FILLER_LEAVES standalone leaves into the arena
            // FIRST. Each consumes one low real id (1..=FILLER_LEAVES).
            // They are NOT wired into the root tree, so they never lay
            // out and never enter `widget_to_node` — they only burn the
            // low id space so the real flex children land above the
            // synthetic range. (Pure setup; if this trips it is a setup
            // failure, surfaced loudly below, not the accessor observable.)
            for _ in 0..FILLER_LEAVES {
                let _ =
                    runtime.insert_dyn_scoped(Box::new(text("filler").font_size(PROBE_FONT_SIZE)));
            }

            // ── Producer's public API: a Column of TWO sibling Rows,
            //    each Row with THREE Text leaves. ──────────────────────
            let body = runtime.scope_run(|| {
                column()
                    .child(
                        row()
                            .child(text("r0c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r0c1").font_size(PROBE_FONT_SIZE))
                            .child(text("r0c2").font_size(PROBE_FONT_SIZE)),
                    )
                    .child(
                        row()
                            .child(text("r1c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r1c1").font_size(PROBE_FONT_SIZE))
                            .child(text("r1c2").font_size(PROBE_FONT_SIZE)),
                    )
            });

            // ── Consumer's public API: Runtime::layout(tight viewport) ─
            //
            // 800x600 is roomy enough that NO flex_shrink crush (Defect
            // A) engages — the two Rows simply stack with positive
            // height, so the children genuinely participate in the layout
            // walk and their REAL rects land in `self.bounds`. The ONLY
            // seam under test here is the accessor corruption (Defect E).
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(GeoSize {
                width: 800.0,
                height: 600.0,
            });

            // ── Resolve the two Row ids (Column's direct children) ─────
            let row_ids: Vec<WidgetId> = {
                let arena = runtime.arena();
                let root = arena.get(root_id).expect("root Column exists in arena");
                let mut out = Vec::new();
                root.children(&mut out);
                out
            };
            assert_eq!(
                row_ids.len(),
                2,
                "precondition: the Column should register both sibling Rows in the \
                 arena (post-SA32 register_children walk). If this trips the probe \
                 is mis-wired — fix the SETUP, not the assertion."
            );

            // ── Resolve every real flex-child (grandchild) id ──────────
            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                for (ri, row_id) in row_ids.iter().enumerate() {
                    let row_widget = arena
                        .get(*row_id)
                        .unwrap_or_else(|| panic!("Row {ri} ({row_id:?}) exists in arena"));
                    let mut kids = Vec::new();
                    row_widget.children(&mut kids);
                    assert_eq!(
                        kids.len(),
                        3,
                        "precondition: Row {ri} should register all 3 Text children in \
                         the arena (post-SA32 register_children walk); got {}. Fix \
                         the SETUP, not the assertion.",
                        kids.len()
                    );
                    child_ids.extend(kids);
                }
            }
            assert_eq!(
                child_ids.len(),
                6,
                "precondition: expected 6 real flex-child ids across the two Rows; \
                 got {}. Fix the SETUP, not the assertion.",
                child_ids.len()
            );

            // ── Collision-defeat invariant: every real flex-child id is
            //    above the synthetic range, so a snapshot HIT could not be
            //    a numeric-collision artefact. ───────────────────────────
            //
            // The runtime flex path mints `synthetic_widget_id(i)` =
            // `from_raw(i + 1)` for inline child index `i`; with at most
            // 3 inline children per container the max synthetic id is 3.
            // (Defined as the count, not a hardcoded magic, for clarity.)
            const MAX_INLINE_CHILDREN: u64 = 3;
            let max_synthetic: u64 = MAX_INLINE_CHILDREN; // synthetic_widget_id(2) == from_raw(3)
            for (i, id) in child_ids.iter().enumerate() {
                assert!(
                    id.raw().get() > max_synthetic,
                    "precondition: real flex-child {i} (WidgetId={}) must be ABOVE the \
                     synthetic id range (<= {max_synthetic}) so a snapshot membership \
                     hit can't be a numeric-collision artefact. The {FILLER_LEAVES} \
                     filler leaves should have pushed it up — if not, raise \
                     FILLER_LEAVES. This is a SETUP invariant, not the accessor \
                     observable.",
                    id.raw().get()
                );
            }

            // ── Post-consumer observable A: the CANONICAL accessor ─────
            //    proves the real rects genuinely exist in `self.bounds`.
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();
            for (i, id) in child_ids.iter().enumerate() {
                assert!(
                    bounds.get(*id).is_some(),
                    "[P4.13 L6] real flex-child {i} (WidgetId={}) has NO entry via the \
                     CANONICAL bounds_for_test_support() after Runtime::layout. This \
                     probe targets the SNAPSHOT accessor corruption (Defect E); a \
                     missing canonical entry would instead be Defect B/E on the layout \
                     side and confound the witness. (If this trips, the real bounds \
                     themselves are gone — a different defect than the one under test.)",
                    id.raw().get()
                );
            }

            // ── Post-consumer observable B (the RED target): the
            //    bounds_snapshot_for_test() id-set MUST contain every real
            //    flex-child id. Under Defect E it is keyed by synthetic
            //    ids and OMITS them. ─────────────────────────────────────
            let snapshot: Vec<(WidgetId, Rect)> = runtime.bounds_snapshot_for_test();
            let snapshot_ids: HashSet<WidgetId> = snapshot.iter().map(|(id, _)| *id).collect();

            for (i, id) in child_ids.iter().enumerate() {
                assert!(
                    snapshot_ids.contains(id),
                    "[P4.13 L6] bounds_snapshot_for_test() OMITS real flex-child {i} \
                     (WidgetId={}). Defect E: the snapshot enumerates \
                     self.widget_to_node.keys() (SYNTHETIC ids minted by \
                     lay_out_flex_with_rects_runtime: synthetic_widget_id(i) = \
                     from_raw(i+1)) while self.bounds is keyed by REAL arena ids. The \
                     real child id ({}) is above the synthetic range (max {max_synthetic}), \
                     so it cannot collide numerically with a synthetic key — and the \
                     snapshot has no real-id key for it, so it is missing. \
                     bounds_for_test_support().get(id) DID find this rect (asserted \
                     above), proving the layout recorded it; the SNAPSHOT accessor is \
                     the corrupted one. CORRECT: the snapshot enumerates real arena \
                     ids matching bounds_for_test_support. No future test may trust \
                     bounds_snapshot_for_test for flex-child bounds.",
                    id.raw().get(),
                    id.raw().get(),
                );
            }
        });
    })
}
