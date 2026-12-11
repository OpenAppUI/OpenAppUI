//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ Phase 6.6 AIRTIGHT (shadow-sizing unit) — main-axis-aware sizing.  ║
//! ║                                                                    ║
//! ║ Behavioral regression witnesses for the unifying main-axis bug     ║
//! ║ cluster in `style_from_contribution` (CSZ-1, SWEEP-01, SA-ARM-1,   ║
//! ║ SA-ARM-2). Every observable is a SOLVED absolute `Rect` pulled     ║
//! ║ from the production `WidgetBounds` sidecar                         ║
//! ║ (`Runtime::bounds_for_test_support`) — the very sidecar paint /    ║
//! ║ hit-test consume — never a return value, trace, or source grep.    ║
//! ║                                                                    ║
//! ║ THE ROOT CAUSE these pin: `flex_grow`/`flex_shrink` govern ONLY    ║
//! ║ the PARENT flex line's MAIN axis. Before the fix neither the W1b   ║
//! ║ overlay (CSZ-1: a non-root sized Container kept `flex_grow: 1` and  ║
//! ║ grew past its declared width), the `C::StructuralContainer` arm     ║
//! ║ (SWEEP-01: a Stack-with-children dropped its declared own size),    ║
//! ║ nor the `C::ScrollViewport` arm (SA-ARM-1: a CROSS-axis-only        ║
//! ║ declaration zeroed grow-fill on the UNDECLARED main axis, and       ║
//! ║ SA-ARM-2: `Dimension::Auto` tripped the `is_some()` gate)           ║
//! ║ knew the parent main axis. The fix threads the parent flex          ║
//! ║ direction in and zeroes flex / honors a declared own-size ONLY on   ║
//! ║ a DEFINITE-or-MIN declaration of the parent's MAIN axis.            ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test seam_p66_shadow_sizing_main_axis
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable, WidgetArena};
use openapp_widgets::{column, container, row, scroll_area, stack};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point `Rect` comparisons (logical px). Every fixture
/// is even-integral by construction (taffy's whole-pixel rounding is the
/// identity on these values), so a 0.5-px window never admits a real
/// regression: every signal pinned here diverges by ≥ 50 px from the bug.
const EPS: f32 = 0.5;

/// A viewport STRICTLY larger than every declared box on both axes, so a
/// dropped declared extent (box reverts to FILL / grow-fill) is unmistakable.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar (`bounds_for_test_support`). A missing entry is a PRECONDITION
/// failure (the solve never reached the node), not the size observable.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "p66 shadow-sizing seam — node `{label}` (id {raw}) has NO entry in \
             the WidgetBounds sidecar after Runtime::layout(...). The connected \
             solve did not reach this widget (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

/// Pre-order traversal of every reachable `WidgetId`.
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

/// Find the single child node carrying `type_name`. Panics unless exactly one.
fn single_node_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    let matches: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "p66 shadow-sizing seam — expected exactly one `{type_name}` node; found \
         {n}. (Precondition failure.)",
        n = matches.len(),
    );
    matches[0]
}

// ─────────────────────────────────────────────────────────────────────────
// (a) CSZ-1 — a NON-root definite-sized Container on the parent's MAIN axis
//     solves to its declared box, NOT the viewport-fill.
// ─────────────────────────────────────────────────────────────────────────

/// `row().child(container().width(Px(200)).height(Px(100)))` at VIEW 600×500
/// must solve the inner Container to ~200 wide on the MAIN axis (the Row's X
/// axis), NOT the 600 px viewport-fill a `flex_grow: 1` FillContainer grabs.
///
/// Band-aid-immunity: pins width≈200 AND strictly below the viewport width.
/// Before the fix the FillContainer kept `flex_grow: 1` and consumed the whole
/// Row main axis → ~600.
#[test]
fn nonroot_container_definite_width_solves_on_main_axis_not_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DEF_W: f32 = 200.0;
            const DEF_H: f32 = 100.0;

            let inner = container()
                .width(Dimension::Px(DEF_W))
                .height(Dimension::Px(DEF_H));
            // Wrap in a Row so the Container is a NON-root flex child whose
            // parent main axis is X (width).
            let mut rt = make_runtime(0x66_5a_01);
            let view = rt.scope_run(|| row().align(AlignItems::Start).child(inner));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let inner_id = single_node_of_type(&rt.arena(), root, "Container");
            let rect = bounds_of(&rt, inner_id, "csz1-inner-container");

            assert!(
                (rect.size.width - DEF_W).abs() <= EPS,
                "CSZ-1 — non-root Container declared .width({DEF_W}) in a Row must \
                 solve to {DEF_W} on the MAIN axis, NOT the {vw} px viewport-fill. \
                 A measured ~{vw} means the FillContainer kept flex_grow:1 and grew \
                 past the declared width. rect = {rect:?}",
                vw = VIEW.width,
            );
            assert!(
                (rect.size.height - DEF_H).abs() <= EPS,
                "CSZ-1 — non-root Container declared .height({DEF_H}) must solve to \
                 {DEF_H}. rect = {rect:?}",
            );
            assert!(
                rect.size.width + EPS < VIEW.width,
                "CSZ-1 (non-vacuous) — solved width ({w}) must be strictly below the \
                 viewport width ({vw}). rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (b) SA-ARM-1 — a CROSS-axis-only ScrollArea declaration keeps the UNDECLARED
//     main-axis grow-fill (the regression: the undeclared axis collapsed to 0).
// ─────────────────────────────────────────────────────────────────────────

/// `row().child(scroll_area(content).height(250.0)).child(test_box(60,80))`
/// at VIEW 600×500: the ScrollArea declares ONLY its CROSS axis (height, in a
/// Row), so its UNDECLARED main axis (width) MUST keep grow-fill ≈540 px
/// (600 viewport − 60 px sibling), NOT collapse to 0.
///
/// Band-aid-immunity: pins width≈540 (grow-fill honored) AND strictly above 0.
/// Before the fix `has_declared_extent` fired on the cross-axis height and
/// zeroed `flex_grow` on BOTH axes → the undeclared width collapsed to 0.
#[test]
fn scrollarea_cross_axis_only_keeps_undeclared_main_axis_grow_fill() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DECLARED_CROSS_H: f32 = 250.0;
            const SIBLING_W: f32 = 60.0;
            const EXPECTED_MAIN_W: f32 = VIEW.width - SIBLING_W; // 540

            let mut rt = make_runtime(0x66_5a_02);
            let area =
                rt.scope_run(|| scroll_area(test_box(120.0, 800.0)).height(DECLARED_CROSS_H));
            let view = rt.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .child(area)
                    .child(test_box(SIBLING_W, 80.0))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let vp_id = single_node_of_type(&rt.arena(), root, "ScrollArea");
            let rect = bounds_of(&rt, vp_id, "saarm1-viewport");

            assert!(
                rect.size.width > EPS,
                "SA-ARM-1 — a ScrollArea declaring ONLY its cross axis (.height) in \
                 a Row must NOT collapse its undeclared main axis (width) to 0. A \
                 measured 0 means has_declared_extent zeroed flex_grow on BOTH axes. \
                 rect = {rect:?}",
            );
            assert!(
                (rect.size.width - EXPECTED_MAIN_W).abs() <= EPS,
                "SA-ARM-1 — the undeclared main axis (width) must keep grow-fill \
                 ≈{EXPECTED_MAIN_W} (viewport {vw} − sibling {SIBLING_W}), NOT 0. \
                 rect = {rect:?}",
                vw = VIEW.width,
            );
            // The DECLARED cross axis (height) is still honored.
            assert!(
                (rect.size.height - DECLARED_CROSS_H).abs() <= EPS,
                "SA-ARM-1 — the declared cross axis (.height {DECLARED_CROSS_H}) must \
                 still be honored via style.size + align_self:Stretch. rect = {rect:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (c) SWEEP-01 — a Stack WITH children honors its declared OWN size as root,
//     NOT the viewport-fill.
// ─────────────────────────────────────────────────────────────────────────

/// `stack().child(test_box(..)).width(Px(200)).height(Px(100))` as the Runtime
/// root at VIEW 600×500 must solve the Stack's own box to ≈200×100, NOT the
/// viewport-fill 600×500.
///
/// Band-aid-immunity: pins both axes AND strictly below the viewport. Before
/// the fix the `C::StructuralContainer` arm ignored `node_sizing`, so a
/// Stack-with-children dropped its declared own size and filled the viewport.
#[test]
fn structural_container_with_children_honors_declared_own_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DEF_W: f32 = 200.0;
            const DEF_H: f32 = 100.0;

            let mut rt = make_runtime(0x66_5a_03);
            let view = rt.scope_run(|| {
                stack()
                    .child(test_box(40.0, 30.0))
                    .width(Dimension::Px(DEF_W))
                    .height(Dimension::Px(DEF_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "sweep01-stack-root");

            assert!(
                (rect.size.width - DEF_W).abs() <= EPS,
                "SWEEP-01 — a Stack WITH children declared .width({DEF_W}) must solve \
                 to {DEF_W}, NOT the {vw} px viewport-fill (the StructuralContainer \
                 arm dropped node_sizing). rect = {rect:?}",
                vw = VIEW.width,
            );
            assert!(
                (rect.size.height - DEF_H).abs() <= EPS,
                "SWEEP-01 — Stack declared .height({DEF_H}) must solve to {DEF_H}. \
                 rect = {rect:?}",
            );
            assert!(
                rect.size.width + EPS < VIEW.width && rect.size.height + EPS < VIEW.height,
                "SWEEP-01 (non-vacuous) — both axes strictly below the viewport \
                 ({vw}×{vh}). rect = {rect:?}",
                vw = VIEW.width,
                vh = VIEW.height,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (d) SA-ARM-2 — `Dimension::Auto` on a ScrollArea axis is a NO-OP (treated as
//     undeclared), NOT a collapse to 0.
// ─────────────────────────────────────────────────────────────────────────

/// `scroll_area(content).height(Dimension::Auto)` in a `Column(Start)` with a
/// 60-px sibling, at VIEW 600×500: `.height(Auto)` is semantically identical to
/// declaring nothing, so the viewport's main axis (height) must keep grow-fill
/// ≈440 (500 − 60), NOT collapse to 0.
///
/// Band-aid-immunity: pins height≈440 AND strictly above 0. Before the fix
/// `Some(Auto)` tripped `is_some()`, zeroed flex_grow, and the childless
/// viewport collapsed to 0.
#[test]
fn scrollarea_explicit_auto_axis_is_a_noop_not_a_collapse() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const SIBLING_H: f32 = 60.0;
            const GROW_FILL_H: f32 = VIEW.height - SIBLING_H; // 440

            let mut rt = make_runtime(0x66_5a_04);
            let area = rt.scope_run(|| scroll_area(test_box(120.0, 800.0)).height(Dimension::Auto));
            let view = rt.scope_run(|| {
                column()
                    .align(AlignItems::Start)
                    .child(area)
                    .child(test_box(80.0, SIBLING_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let vp_id = single_node_of_type(&rt.arena(), root, "ScrollArea");
            let rect = bounds_of(&rt, vp_id, "saarm2-viewport");

            assert!(
                rect.size.height > EPS,
                "SA-ARM-2 — .height(Dimension::Auto) must be a NO-OP (Auto == \
                 declare-nothing), NOT a collapse to 0. A measured 0 means the \
                 Some(Auto) tripped the is_some() flex gate. rect = {rect:?}",
            );
            assert!(
                (rect.size.height - GROW_FILL_H).abs() <= EPS,
                "SA-ARM-2 — an Auto-height ScrollArea must keep grow-fill \
                 ≈{GROW_FILL_H} (byte-identical to declaring nothing), NOT 0. \
                 rect = {rect:?}",
            );
        });
    });
}

/// SA-ARM-2 second arm (the size-STAMP filter, not the flex gate): a ROOT
/// ScrollArea has NO flex parent, so the flex-zeroing gate never fires — but a
/// `.height(Dimension::Auto)` size STAMP would still override the root's
/// `Length(viewport.height)` base size with `Auto`, collapsing the childless
/// viewport to 0. `.height(Auto)` must be byte-identical to declaring nothing:
/// the root viewport fills the full 500-px viewport height.
///
/// Band-aid-immunity: pins height≈VIEW.height. Reverting the
/// `dimension_is_definite_extent` filter on the size stamp re-overrides the
/// base size with `Auto` → 0 → RED.
#[test]
fn scrollarea_root_explicit_auto_height_does_not_override_viewport_fill() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x66_5a_05);
            let area = rt.scope_run(|| scroll_area(test_box(120.0, 800.0)).height(Dimension::Auto));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(area));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "saarm2-root-viewport");

            assert!(
                (rect.size.height - VIEW.height).abs() <= EPS,
                "SA-ARM-2 (size stamp) — a ROOT ScrollArea with .height(Auto) must \
                 keep the full viewport height ({vh}) (Auto == declare-nothing), NOT \
                 collapse to 0 via the size stamp. A measured 0 means the Auto value \
                 overrode the root's Length(viewport.height) base size. rect = {rect:?}",
                vh = VIEW.height,
            );
        });
    });
}
