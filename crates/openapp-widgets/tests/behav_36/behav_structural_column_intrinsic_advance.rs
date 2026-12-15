// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ Structural containers ADVANCE a column flow (the CrossFade         ║
//! ║ post-restamp 0×0 trap, fixed for the whole own-size-none family).  ║
//! ║                                                                    ║
//! ║ A structural container (`Stack`, `ThemeScope`) lays out in two     ║
//! ║ phases: its children are first solved IN-FLOW for their intrinsic  ║
//! ║ sizes, then re-stamped `position: Absolute` at the rects           ║
//! ║ `structural_placement` returns, and the tree is re-solved. After   ║
//! ║ the re-stamp the container's `Auto` box has NO in-flow child left, ║
//! ║ so the re-solve collapses it to 0×0 — it paints its ink but        ║
//! ║ advances the surrounding column 0px, and the next sibling paints   ║
//! ║ OVER it (the widget-showcase Theme-Scope band overlap; the reason  ║
//! ║ for its hard-coded 52-px `container().height(..)` workaround).     ║
//! ║                                                                    ║
//! ║ `CrossFade` hit this exact trap in the animation-hardening         ║
//! ║ campaign and self-pins `own_size: Some(own_solved_size)` through   ║
//! ║ the re-solve (reactive.rs `structural_placement` rustdoc names     ║
//! ║ the mechanism). These witnesses pin the SAME contract for `Stack`  ║
//! ║ + `ThemeScope`: the first-solve box (child-derived intrinsic in a  ║
//! ║ column flow) survives the re-stamp re-solve, so the flow advances. ║
//! ║                                                                    ║
//! ║ Guards: the pin must NOT change declared-fill geometry — a         ║
//! ║ `.fill()` Stack in a Row still claims the leftover (the G11        ║
//! ║ contract, byte-identical), because `own_solved_size` post-window-  ║
//! ║ solve IS the flex-assigned box.                                    ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target only — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_structural_column_intrinsic_advance
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::ThemeSpec;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{column, stack, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for `Rect` comparisons (logical px). Every fixture is even-integral
/// and the collapse under test is a ≥30-px signal, so 0.5 never admits a real
/// regression.
const EPS: f32 = 0.5;

/// Viewport strictly larger than every fixture on both axes.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// The structural container's child height — the intrinsic the column must
/// advance by.
const BAND_H: f32 = 45.0;
/// The marker box placed AFTER the structural container in the column.
const MARKER_H: f32 = 30.0;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "structural-advance seam — node `{label}` (id {raw}) has NO entry in \
             the WidgetBounds sidecar after Runtime::layout(...). The connected \
             solve did not reach this widget (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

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

fn nodes_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect()
}

fn single_node_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> WidgetId {
    let matches = nodes_of_type(arena, root, type_name);
    assert_eq!(
        matches.len(),
        1,
        "structural-advance seam — expected exactly one `{type_name}` node; \
         found {n}. (Precondition failure.)",
        n = matches.len(),
    );
    matches[0]
}

// ─────────────────────────────────────────────────────────────────────────
// (a) THE SHOWCASE SYMPTOM — a `with_theme` (ThemeScope) band in a column
//     commits its child's height and pushes the next sibling below itself.
// ─────────────────────────────────────────────────────────────────────────

/// `column(gap 0).child(with_theme(spec, box(120×45))).child(box(50×30))`:
/// the ThemeScope must commit the 45-px child intrinsic and the marker must
/// start at y = 45 — NOT overlap the band at y = 0 (the pre-fix collapse:
/// the scope solves to 0-height on the post-restamp re-solve, paints 45 px
/// of ink, and the column advances 0).
#[test]
fn theme_scope_band_advances_the_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Phase 7.3: construction is session-only — build under the
            // runtime's ambient arena (`scope_run`), then insert.
            let mut rt = make_runtime(0x5C001);
            let view = rt.scope_run(|| {
                column()
                    .child(with_theme(
                        ThemeSpec::for_surface(Color::rgb(0x3f, 0x76, 0xb6)),
                        test_box(120.0, BAND_H),
                    ))
                    .child(test_box(50.0, MARKER_H))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let scope_id = single_node_of_type(&rt.arena(), root, "ThemeScope");
            let scope_rect = bounds_of(&rt, scope_id, "theme-scope-band");

            // The scope commits its child's intrinsic height.
            assert!(
                (scope_rect.size.height - BAND_H).abs() <= EPS,
                "structural-advance — a ThemeScope wrapping a {BAND_H}-px child \
                 in a column must commit that height, NOT collapse. A measured 0 \
                 means the post-restamp re-solve lost the first-solve box \
                 (own_size: None — the CrossFade trap). scope = {scope_rect:?}",
            );

            // The NEXT sibling starts below the band — the flow advanced.
            let boxes = nodes_of_type(&rt.arena(), root, "TestBox");
            let marker_rect = boxes
                .iter()
                .map(|id| bounds_of(&rt, *id, "column-box"))
                .find(|r| (r.size.height - MARKER_H).abs() <= EPS)
                .expect("structural-advance seam — the 30-px marker box was not solved");
            assert!(
                marker_rect.origin.y >= BAND_H - EPS,
                "structural-advance — the marker after the ThemeScope band must \
                 start at y ≥ {BAND_H} (the band advanced the flow), NOT overlap \
                 it at y = {y}. marker = {marker_rect:?}",
                y = marker_rect.origin.y,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (b) THE FAMILY MECHANISM — a plain `stack()` in a column commits the MAX
//     of its children's intrinsic heights (overlay semantics) and advances.
// ─────────────────────────────────────────────────────────────────────────

/// `column(gap 0).child(stack().child(box(40×30)).child(box(60×45))).child(box(50×30))`:
/// the Stack commits the 45-px MAX child height (overlay = tallest child) and
/// the marker starts at y ≥ 45. Pre-fix both collapse to 0 / overlap at 0.
#[test]
fn plain_stack_advances_the_column_by_its_tallest_child() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Phase 7.3: construction is session-only — build under the
            // runtime's ambient arena (`scope_run`), then insert.
            let mut rt = make_runtime(0x5C002);
            let view = rt.scope_run(|| {
                column()
                    .child(
                        stack()
                            .child(test_box(40.0, MARKER_H))
                            .child(test_box(60.0, BAND_H)),
                    )
                    .child(test_box(50.0, MARKER_H))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let stack_id = single_node_of_type(&rt.arena(), root, "Stack");
            let stack_rect = bounds_of(&rt, stack_id, "column-stack");

            assert!(
                stack_rect.size.height >= BAND_H - EPS,
                "structural-advance — a plain `stack()` in a column must commit \
                 at least its tallest ({BAND_H}-px) child, NOT collapse to 0. \
                 stack = {stack_rect:?}",
            );

            // The marker (the SIBLING 30-px box, y > 0) starts below the stack.
            let boxes = nodes_of_type(&rt.arena(), root, "TestBox");
            let marker_rect = boxes
                .iter()
                .map(|id| bounds_of(&rt, *id, "column-box"))
                .filter(|r| (r.size.height - MARKER_H).abs() <= EPS)
                .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
                .expect("structural-advance seam — no 30-px box was solved");
            assert!(
                marker_rect.origin.y >= BAND_H - EPS,
                "structural-advance — the marker after the stack must start at \
                 y ≥ {BAND_H}, NOT overlap it at y = {y}. marker = {marker_rect:?}",
                y = marker_rect.origin.y,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (c) GUARD — the pin does NOT change declared-fill geometry: a `.fill()`
//     Stack in a Row still claims the leftover (the G11 contract).
// ─────────────────────────────────────────────────────────────────────────

/// `row(Start).child(box(200×400)).child(stack().fill().child(box(40×30)))` at
/// 600×500 solves the Stack to the 400-px leftover × 500-px stretch — the exact
/// G11 numbers. `own_solved_size` post-window-solve IS the flex-assigned box,
/// so pinning it through the re-solve is identity here; a diverging measurement
/// means the pin fed back into the flex distribution (regression).
#[test]
fn fill_stack_in_row_geometry_is_unchanged_by_the_pin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            use openapp_layout::AlignItems;
            use openapp_widget::Sizable;
            use openapp_widgets::row;

            // Phase 7.3: construction is session-only — build under the
            // runtime's ambient arena (`scope_run`), then insert.
            let mut rt = make_runtime(0x5C003);
            let view = rt.scope_run(|| {
                let z = stack().child(test_box(40.0, 30.0)).fill();
                row()
                    .align(AlignItems::Start)
                    .child(test_box(200.0, 400.0))
                    .child(z)
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let stack_id = single_node_of_type(&rt.arena(), root, "Stack");
            let rect = bounds_of(&rt, stack_id, "fill-stack-guard");
            assert!(
                (rect.size.width - 400.0).abs() <= EPS
                    && (rect.size.height - VIEW.height).abs() <= EPS,
                "structural-advance GUARD — `.fill()` Stack in a Row must keep \
                 the G11 leftover-fill geometry (400×500). rect = {rect:?}",
            );
        });
    });
}
