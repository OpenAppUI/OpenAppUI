//! **`Row::justify` / `Column::justify` honor `JustifyContent::SpaceAround`
//! and `SpaceEvenly` through the PRODUCTION widget layout path.**
//!
//! The bridge-level oracle
//! (`openapp-layout/tests/spec_justify_space_around_evenly_distribution.rs`)
//! pins the `to_taffy_justify_content` converter. It is NOT sufficient: the
//! widget path carries `justify` through a SECOND, independent mapping that
//! the bridge oracle never touches —
//!
//! ```text
//! Row::justify(JustifyContent::SpaceAround)
//!   ├─ live layout  → flex_helper::FlexParams{justify}
//!   │                   → LayoutCtxExt::flex().justify()
//!   │                     → openapp_layout::to_taffy_justify_content   ← bridge oracle
//!   └─ shadow tree  → Row::taffy_style_contribution
//!                       → flex_helper::justify_to_style               ← ONLY here
//!                         → openapp_widget::JustifyContent
//!                           → shadow.rs::to_taffy_justify             ← ONLY here
//! ```
//!
//! `flex_helper::justify_to_style` matches on the `#[non_exhaustive]`
//! `openapp_layout::JustifyContent` from a DIFFERENT crate, so it is forced to
//! carry a wildcard arm — and that arm reads `_ => JustifyContent::Start`.
//! Adding the two variants to the layout enum ALONE therefore leaves this path
//! silently resolving both new modes to `Start`: the builder compiles, the
//! bridge oracle passes, and `row().justify(SpaceAround)` still renders
//! flush-left. This file is the witness for that gap, and it is the reason the
//! fix cannot stop at `taffy_integration.rs`.
//!
//! # Fixture & observable
//!
//! Two `test_box(60, 60)` leaves (a genuine FIXED intrinsic — not a Spacer, so
//! `flex_grow: 0` and Taffy will not grow them past 60px) in a 480px main axis
//! ⇒ slack = 360px. Child origins are read from the runtime's `WidgetBounds`
//! sidecar (`Runtime::bounds_for_test_support`), the same committed-geometry
//! oracle every other `behav_*` layout test uses.
//!
//! | mode           | child 0 | child 1 |
//! |----------------|---------|---------|
//! | `Start`        |       0 |      60 |
//! | `SpaceBetween` |       0 |     420 |
//! | `SpaceAround`  |      90 |     330 |
//! | `SpaceEvenly`  |     120 |     300 |
//!
//! Asserted on BOTH axes: `Row` (main axis = x) and `Column` (main axis = y),
//! since the two builders thread `justify` through independently.
//!
//! `SpaceBetween` and `Start` are the in-test CONTROLS — identical fixture,
//! only the justify knob differs — so every new-mode assertion is non-vacuous
//! and a fallback to EITHER control fails on an exact coordinate.
//!
//! Run (single named target only — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_justify_space_around_evenly_builder
//! ```
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=widgets×flex-justify; kind=correctness; mechanism=Row-and-Column-
//! justify-SpaceAround-and-SpaceEvenly-must-resolve-committed-child-origins-to-
//! their-exact-CSS-offsets-through-the-production-runtime-layout-proving-the-
//! flex_helper-justify_to_style-wildcard-arm-no-longer-silently-collapses-them-
//! to-Start`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::JustifyContent;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{column, row};

use common::{on_main, test_box};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// Main-axis extent of the flex parent (logical px).
const MAIN: f32 = 480.0;
/// Cross-axis extent of the viewport (logical px).
const CROSS: f32 = 200.0;
/// Each child's fixed edge length (logical px). Two of them ⇒ 360px slack.
const BOX: f32 = 60.0;
/// Coordinate tolerance. Every oracle is an exact integer and the closest two
/// modes differ by 30px, so 0.5 can never admit a wrong mode.
const EPS: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

fn collect_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        collect_preorder(arena, k, out);
    }
}

/// The two `TestBox` leaves, in declaration order (preorder visits the flex
/// parent first, then its children left-to-right).
fn box_ids(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all = Vec::new();
    collect_preorder(arena, root, &mut all);
    let boxes: Vec<WidgetId> = all
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "TestBox")
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        boxes.len(),
        2,
        "fixture precondition: expected exactly two TestBox leaves, found {n}",
        n = boxes.len(),
    );
    boxes
}

fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "justify seam — TestBox (id {raw}) has NO entry in the WidgetBounds sidecar \
             after Runtime::layout(...). The connected solve did not reach it \
             (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

/// Which axis a flex container distributes along.
#[derive(Clone, Copy, Debug)]
enum Axis {
    /// `Row` — main axis is x.
    Row,
    /// `Column` — main axis is y.
    Column,
}

/// Lay out two fixed `BOX`-sized children in a `MAIN`-long flex container of
/// the given axis under `justify`, and return their MAIN-AXIS origins in
/// declaration order.
fn main_axis_origins(axis: Axis, justify: JustifyContent, seed: u64) -> Vec<f32> {
    let mut out = Vec::new();
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = make_runtime(seed);

        // phase7.3 (ADR §3.1): widget construction is SESSION-ONLY — the tree
        // must be built inside the runtime's build session so children are
        // adopted into the real arena.
        let (view, viewport): (Box<dyn openapp_widget::Widget>, Size) = match axis {
            Axis::Row => (
                Box::new(rt.scope_run(|| {
                    row()
                        .justify(justify)
                        .gap(0.0)
                        .child(test_box(BOX, BOX))
                        .child(test_box(BOX, BOX))
                })),
                Size {
                    width: MAIN,
                    height: CROSS,
                },
            ),
            Axis::Column => (
                Box::new(rt.scope_run(|| {
                    column()
                        .justify(justify)
                        .gap(0.0)
                        .child(test_box(BOX, BOX))
                        .child(test_box(BOX, BOX))
                })),
                Size {
                    width: CROSS,
                    height: MAIN,
                },
            ),
        };

        let (root, _h) = rt.insert_dyn_scoped(view);
        rt.set_root(root);
        rt.layout(viewport);

        let ids = box_ids(&rt.arena(), root);
        for (i, id) in ids.iter().enumerate() {
            let r = bounds_of(&rt, *id);
            // Non-vacuity: the child must stay BOX-sized on the main axis. A
            // grown child leaves no slack for justify to distribute and would
            // make every origin oracle below vacuous.
            let main_extent = match axis {
                Axis::Row => r.size.width,
                Axis::Column => r.size.height,
            };
            assert!(
                (main_extent - BOX).abs() <= EPS,
                "fixture precondition: {axis:?} child {i} under {justify:?} must stay \
                 {BOX}px on the main axis (flex_grow 0); got {main_extent}. rect = {r:?}",
            );
            out.push(match axis {
                Axis::Row => r.origin.x,
                Axis::Column => r.origin.y,
            });
        }
    });
    out
}

fn assert_mode(axis: Axis, justify: JustifyContent, seed: u64, expected: [f32; 2]) -> Vec<f32> {
    let got = main_axis_origins(axis, justify, seed);
    for (i, e) in expected.iter().enumerate() {
        assert!(
            (got[i] - e).abs() <= EPS,
            "{axis:?}::justify({justify:?}) — child {i} must commit to main-axis origin \
             {e}, got {g}.\n  expected = {expected:?}\n  got      = {got:?}\n\
             If these match the Start oracle [0, {BOX}], `flex_helper::justify_to_style` \
             is still collapsing this mode onto `JustifyContent::Start` via its \
             wildcard arm. If they match the SpaceBetween oracle [0, {far}], the \
             converter is falling back to SpaceBetween.",
            g = got[i],
            far = MAIN - BOX,
        );
    }
    got
}

// ─────────────────────────────────────────────────────────────────────
// Row — main axis = x.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify; kind=correctness; mechanism=Row-justify-SpaceAround-commits-child-origins-at-90-and-330-half-share-edges-and-SpaceEvenly-at-120-and-300-equal-gaps-both-distinct-from-the-Start-and-SpaceBetween-controls
#[test]
fn row_justify_honors_space_around_and_space_evenly() {
    on_main(|| {
        // ── CONTROLS: the two modes a silent fallback would land on. ──
        let start = assert_mode(Axis::Row, JustifyContent::Start, 0x5A_01, [0.0, BOX]);
        let between = assert_mode(
            Axis::Row,
            JustifyContent::SpaceBetween,
            0x5A_02,
            [0.0, MAIN - BOX],
        );

        // ── SpaceAround: slack 360; share = 360/2 = 180; half = 90. ───
        //    x0 = 90; x1 = 90 + 60 + (90 + 90) = 330.
        let around = assert_mode(
            Axis::Row,
            JustifyContent::SpaceAround,
            0x5A_03,
            [90.0, 330.0],
        );
        // ── SpaceEvenly: slack 360; gaps = 3; each = 120. ─────────────
        //    x0 = 120; x1 = 120 + 60 + 120 = 300.
        let evenly = assert_mode(
            Axis::Row,
            JustifyContent::SpaceEvenly,
            0x5A_04,
            [120.0, 300.0],
        );

        // ── Structural invariants through the PRODUCTION path. ────────
        let a_lead = around[0];
        let a_gap = around[1] - (around[0] + BOX);
        assert!(
            (a_gap - 2.0 * a_lead).abs() <= EPS,
            "Row SpaceAround: the inter-child gap ({a_gap}) must be TWICE the leading \
             edge ({a_lead}) — the half-share rule that separates it from SpaceEvenly.",
        );
        let e_lead = evenly[0];
        let e_gap = evenly[1] - (evenly[0] + BOX);
        let e_trail = MAIN - (evenly[1] + BOX);
        assert!(
            (e_lead - e_gap).abs() <= EPS && (e_gap - e_trail).abs() <= EPS,
            "Row SpaceEvenly: all three gaps must be identical — leading ({e_lead}), \
             inter-child ({e_gap}), trailing ({e_trail}).",
        );

        // ── Anti-fallback: all four modes are pairwise distinct. ──────
        let differs = |a: &[f32], b: &[f32]| a.iter().zip(b).any(|(x, y)| (x - y).abs() > EPS);
        assert!(
            differs(&around, &start)
                && differs(&around, &between)
                && differs(&evenly, &start)
                && differs(&evenly, &between)
                && differs(&around, &evenly),
            "Row: the four justify modes must produce four DISTINCT layouts. Got \
             Start {start:?}, SpaceBetween {between:?}, SpaceAround {around:?}, \
             SpaceEvenly {evenly:?}.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Column — main axis = y. Threads `justify` independently of Row.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify; kind=correctness; mechanism=Column-justify-SpaceAround-and-SpaceEvenly-distribute-along-the-VERTICAL-main-axis-committing-child-origin-y-at-90/330-and-120/300-proving-the-Column-builder-threads-the-new-modes-independently-of-Row
#[test]
fn column_justify_honors_space_around_and_space_evenly() {
    on_main(|| {
        let start = assert_mode(Axis::Column, JustifyContent::Start, 0x5C_01, [0.0, BOX]);
        let between = assert_mode(
            Axis::Column,
            JustifyContent::SpaceBetween,
            0x5C_02,
            [0.0, MAIN - BOX],
        );
        let around = assert_mode(
            Axis::Column,
            JustifyContent::SpaceAround,
            0x5C_03,
            [90.0, 330.0],
        );
        let evenly = assert_mode(
            Axis::Column,
            JustifyContent::SpaceEvenly,
            0x5C_04,
            [120.0, 300.0],
        );

        let a_lead = around[0];
        let a_gap = around[1] - (around[0] + BOX);
        assert!(
            (a_gap - 2.0 * a_lead).abs() <= EPS,
            "Column SpaceAround: the inter-child gap ({a_gap}) must be TWICE the leading \
             edge ({a_lead}).",
        );
        let e_lead = evenly[0];
        let e_gap = evenly[1] - (evenly[0] + BOX);
        assert!(
            (e_lead - e_gap).abs() <= EPS,
            "Column SpaceEvenly: the leading edge ({e_lead}) must EQUAL the inter-child \
             gap ({e_gap}).",
        );

        let differs = |a: &[f32], b: &[f32]| a.iter().zip(b).any(|(x, y)| (x - y).abs() > EPS);
        assert!(
            differs(&around, &start)
                && differs(&around, &between)
                && differs(&evenly, &start)
                && differs(&evenly, &between)
                && differs(&around, &evenly),
            "Column: the four justify modes must produce four DISTINCT layouts. Got \
             Start {start:?}, SpaceBetween {between:?}, SpaceAround {around:?}, \
             SpaceEvenly {evenly:?}.",
        );
    });
}
