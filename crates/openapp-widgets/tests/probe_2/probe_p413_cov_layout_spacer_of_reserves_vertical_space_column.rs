//! **P4.13 coverage probe — `spacer_of(N)` between two siblings in a
//! real `Column` reserves EXACTLY `N` logical px of VERTICAL (main-axis)
//! space through the PRODUCTION Runtime path (positive-path /
//! correctness; GREEN if the fixed-spacer contract holds, RED if it does
//! not).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/spacer.rs` (`spacer_of(n)` ->
//! `Spacer { fixed: Some(n) }`; its standalone `Spacer::layout` fixed
//! arm `c.constrain(Size{width:n,height:n})` ~:89) placed as a middle
//! child of a `Column`. Through the flex path the placement is decided
//! by `crates/openapp-widgets/src/flex_helper.rs` —
//! `constrain_child_for_flex` (~:396) and the Spacer-detection seam
//! (`is_spacer = child.type_name() == "Spacer"`, ~:112) — then
//! `lay_out_flex_with_rects_runtime` reads Taffy's per-child location
//! back and the runtime applies the ABSOLUTE translate
//! (`crates/openapp-widget/src/runtime.rs`). Driven through the
//! production `Runtime::layout(viewport)` entry point with the production
//! tight root viewport. Per-child geometry is read back via the CORRECT
//! accessor `Runtime::bounds_for_test_support()` — the real
//! `WidgetBounds` sidecar keyed by canonical arena ids, NOT the
//! corrupted `bounds_snapshot_for_test()` which enumerates synthetic
//! keys and misses real flex-child bounds (DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! `column().gap(0).child(button(A)).child(spacer_of(N)).child(button(B))`
//! under a GENEROUS viewport. The LOAD-BEARING observable is the
//! VERTICAL (main-axis) space the fixed spacer reserves BETWEEN its two
//! intrinsic-leaf siblings, read from the runtime bounds sidecar:
//!
//!   separation = B.origin.y - (A.origin.y + A.size.height)
//!
//! and the probe asserts `|separation - N| <= EPS`. With `gap(0)` and two
//! intrinsic (non-spacer, `flex_grow:0.0`) leaves flanking the spacer,
//! the ONLY thing that can sit between A's bottom and B's top is the
//! spacer's reserved extent — so the separation IS the spacer's
//! main-axis size. The check reads `A.origin.y + A.size.height` and
//! `B.origin.y` from the ACTUAL resolved ABSOLUTE rects, so it is immune
//! to the host's font-dependent button height: whatever each button
//! measures, B's absolute top must sit exactly `N` px below A's absolute
//! bottom.
//!
//! Supporting (non-vacuity) checks:
//!   * STRICT ORDER — `B.origin.y > A.origin.y` (B is genuinely below A;
//!     rules out a collapsed/stacked layout where the separation claim
//!     would be vacuous).
//!   * POSITIVE LEAF HEIGHTS — both buttons resolved to a positive
//!     height (host-capability precondition; a zero-height leaf would
//!     make the separation arithmetic uninformative).
//!
//! Both observables are measured Rect geometry pulled from the runtime's
//! real bounds sidecar after a full production `layout` walk — NOT a
//! return value, a trace, or a source grep.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct fixed-spacer behavior): a `spacer_of(N)` reserves
//!   EXACTLY `N` logical px on the parent's main axis, so B's top is
//!   exactly `N` below A's bottom. This probe is GREEN if the fixed
//!   spacer's main-axis reservation is honored through the Column flex
//!   path.
//! - If the measured separation is NOT `N` — e.g. the spacer GROWS to
//!   absorb all the column's vertical slack (separation >> N), or
//!   collapses to 0 (the fixed size is dropped) — this probe FAILS RED,
//!   surfacing that the `spacer_of(N)` fixed-size main-axis contract is
//!   not honored when placed inside a Column. That RED would be a NEW
//!   bug witness beyond the known set; it is NOT to be weakened,
//!   #[ignore]d, or "fixed" by this probe.
//!
//! # Distinctness (DEDUP)
//!
//! - `spacer_divider.rs::spacer_of_returns_fixed_size` asserts only the
//!   STANDALONE leaf reports `(20, 20)` via `lay_out_leaf` — the spacer
//!   is NEVER placed inside a Column and the production flex /
//!   Runtime::layout path is never exercised.
//! - `probe_p413_cov_layout_symmetric_spacer_pair_equal_extent.rs` and
//!   `seam_p3_7_c5_column_with_spacer_stays_within_parent_bounds.rs` /
//!   `probe_p413_layout_spacer_within_parent.rs` (L5) cover the
//!   FLEX-GROW `spacer()` (`flex_grow:1.0`) absorbing slack — never the
//!   FIXED `spacer_of(n)` reserving a SPECIFIC main-axis extent.
//! - `probe_p413_cov_layout_column_gap_exact_separation_runtime.rs` pins
//!   the Column `.gap()` separation between Button leaves through the
//!   same Runtime path — a DIFFERENT mechanism (Taffy `style.gap`), not
//!   the spacer child's own reserved extent. THIS probe inserts NO gap
//!   (`gap(0)`) so the entire inter-sibling separation is attributable
//!   to the `spacer_of(N)` child.
//!
//! This probe is the FIRST to pin a FIXED `spacer_of(N)`'s vertical
//! (main-axis) space reservation BETWEEN Column siblings through
//! `Runtime::layout` + `bounds_for_test_support`.
//!
//! # Phase-1 cross-axis caveat
//!
//! `spacer_of(n)` reports `(n, n)` on BOTH axes standalone (it does not
//! know which axis is "main"); the parent's flex compute is expected to
//! clamp the cross axis. This probe asserts the MAIN axis (vertical) only
//! — it never touches the spacer's cross-axis (horizontal) extent.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=spacer_of(N)-between-
//! two-intrinsic-Column-leaves-with-gap-0-must-reserve-EXACTLY-N-logical-
//! px-of-vertical-(main-axis)-space-through-the-production-Runtime-rects-
//! out-path; P4.13 positive-path coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, column, spacer_of};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Fixed spacer main-axis extent under test (logical px). The
/// load-bearing quantity this probe pins: the inter-sibling VERTICAL
/// separation MUST equal this exactly. 30 reads clearly in failure
/// output and is unmistakably distinct from a dropped (0) or grown
/// (>> 30, soaking up the column's hundreds of px of slack) extent.
const SPACER_N: f32 = 30.0;

/// Distinct button labels so each flanking leaf is identifiable in
/// failure output.
const LABEL_A: &str = "Above";
const LABEL_B: &str = "Below";

/// Generous viewport — far TALLER than the two short buttons + the 30 px
/// spacer (well under 200 px on a normal host) so the column has ample
/// vertical slack. This is deliberate: a fixed `spacer_of(30)` must
/// reserve EXACTLY 30 px regardless of available slack. If the spacer
/// instead absorbs the slack (flex-grow behavior), the separation will
/// balloon far past 30 and this probe will catch it RED. Width is
/// generous; the cross axis is irrelevant to the main-axis reservation
/// under test.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 1000.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default; a 1.0 px window absorbs sub-pixel
/// boundary drift without ever admitting a real reservation regression —
/// a dropped fixed size collapses the separation to ~0 (a 30 px miss); a
/// flex-grow blow-up pushes it into the hundreds.
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime`. Mirrors the sibling cov probes'
/// `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). Used to locate the Button leaves in declaration order.
fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// Find every Button widget id in declaration order (the two flanking
/// leaves). Mirrors the Column-gap probe's `find_button_ids_in_order`.
fn find_button_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "Button")
                .unwrap_or(false)
        })
        .collect()
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support` — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the rects-out path failed to reach the leaf),
/// surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov spacer_of-column — Column leaf `{label}` (id {id_raw}) \
                 has NO entry in the WidgetBounds sidecar after \
                 Runtime::layout({VIEWPORT:?}). The Column flex rects-out path did \
                 not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 column.rs::Column::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=spacer_of(N)-between-two-intrinsic-Column-leaves-with-gap-0-must-reserve-EXACTLY-N-logical-px-of-vertical-(main-axis)-space-through-the-production-Runtime-rects-out-path
#[test]
fn spacer_of_reserves_exact_vertical_space_between_column_siblings() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── column().gap(0).child(button(A)).child(spacer_of(N)).
            //    child(button(B)). gap(0) so the spacer is the ONLY thing
            //    that can sit between A's bottom and B's top — the
            //    inter-sibling separation is therefore attributable
            //    entirely to the spacer's reserved main-axis extent. The
            //    two buttons are non-spacer (`flex_grow:0.0`) intrinsic
            //    leaves; under the generous viewport they neither grow
            //    nor shrink and resolve to their intrinsic height.
            let mut runtime = make_runtime(0x0413_5AC0);
            let col = runtime.scope_run(|| {
                column()
                    .gap(0.0)
                    .child(button(LABEL_A))
                    .child(spacer_of(SPACER_N))
                    .child(button(LABEL_B))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport ->
            // Column::__lay_out_children -> lay_out_flex_with_rects_runtime
            // -> runtime absolute translate -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Enumerate the two Button leaves in declaration order
            //    ([0] = A / above, [1] = B / below) and pull each
            //    resolved (ABSOLUTE) rect from the real bounds sidecar.
            let leaf_ids = find_button_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                leaf_ids.len(),
                2,
                "P4.13 cov spacer_of-column — expected exactly 2 Button leaves \
                 flanking the spacer under Runtime::layout({VIEWPORT:?}); found \
                 {found}.",
                found = leaf_ids.len(),
            );

            let a = bounds_of(&runtime, leaf_ids[0], LABEL_A);
            let b = bounds_of(&runtime, leaf_ids[1], LABEL_B);

            // ── Precondition (host capability): both buttons resolved to a
            //    positive height. A zero-height leaf would make the
            //    separation arithmetic uninformative (B's top would differ
            //    from A's top only by the spacer extent regardless). This
            //    guards the precondition with a clear message — it is NOT
            //    the observable.
            assert!(
                a.size.height > EPS && b.size.height > EPS,
                "P4.13 cov spacer_of-column PRECONDITION — both Button leaves must \
                 have positive resolved height; got A.height = {ah}, B.height = \
                 {bh}. A zero-height leaf means the host font collection yields \
                 zero-height glyphs, so the vertical-reservation observable cannot \
                 be witnessed. A = {a:?}, B = {b:?}",
                ah = a.size.height,
                bh = b.size.height,
            );

            // ── Non-vacuity: B is genuinely BELOW A. Rules out a
            //    collapsed / stacked layout in which the separation claim
            //    would be meaningless.
            assert!(
                b.origin.y > a.origin.y,
                "P4.13 cov spacer_of-column — Below button must sit lower than \
                 Above button (B.origin.y {by} must exceed A.origin.y {ay}); a \
                 non-strict order means the column collapsed or reversed. A = \
                 {a:?}, B = {b:?}",
                by = b.origin.y,
                ay = a.origin.y,
            );

            // ── OBSERVABLE (LOAD-BEARING) — the VERTICAL space the
            //    spacer_of(N) reserves between its two siblings equals
            //    EXACTLY N. separation = B.top - A.bottom, read from the
            //    actual resolved ABSOLUTE rects, so it pins the spacer's
            //    main-axis reservation regardless of the host-dependent
            //    button height.
            let a_bottom = a.origin.y + a.size.height;
            let separation = b.origin.y - a_bottom;
            assert!(
                (separation - SPACER_N).abs() <= EPS,
                "P4.13 cov spacer_of-column — spacer_of({SPACER_N}) must reserve \
                 EXACTLY {SPACER_N} logical px of VERTICAL (main-axis) space \
                 between its two Column siblings (gap = 0).\n\
                 \n\
                   fixed spacer extent : {SPACER_N} px\n\
                   measured separation : {separation} px  \
                   (= B.origin.y - (A.origin.y + A.size.height))\n\
                   A bottom            : {a_bottom} px  \
                   (= A.origin.y + A.size.height)\n\
                   B top               : {by} px  (= B.origin.y)\n\
                   A rect              : {a:?}\n\
                   B rect              : {b:?}\n\
                   viewport (generous) : {VIEWPORT:?}\n\
                 \n\
                 The fixed `spacer_of(N)` (spacer.rs `Spacer {{ fixed: \
                 Some(n) }}`) is expected to occupy EXACTLY N px on the \
                 parent's main axis. A measured separation of ~0 means the \
                 fixed size was dropped; a separation MUCH larger than N (it \
                 absorbs the column's vertical slack) means the spacer is being \
                 grown via flex_grow instead of pinned to its fixed extent — \
                 either is a NEW bug in the fixed-spacer-in-Column contract. \
                 See flex_helper.rs::constrain_child_for_flex (the \
                 type_name()==\"Spacer\" detection seam) + spacer.rs.",
                by = b.origin.y,
            );
        });
    });
}
