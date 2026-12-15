// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ G11 — a `.fill()` StructuralContainer GROWS in its flex parent.    ║
//! ║                                                                    ║
//! ║ Full-SOLVE behavioral witnesses for the G11 defect + its unify     ║
//! ║ fix. A `stack().fill()` (any `StructuralContainer`) nested in a     ║
//! ║ `row()` MUST claim the row's free main-axis width and stretch the   ║
//! ║ cross axis — so a fill child inside it (here a `ScrollArea` editor)  ║
//! ║ spans the box and the "editor fills + floating corner toggle"       ║
//! ║ composition works.                                                  ║
//! ║                                                                    ║
//! ║ ROOT CAUSE these pin: `style_from_contribution`'s                   ║
//! ║ `C::StructuralContainer` arm built `taffy::Style { size, min, max,  ║
//! ║ ..Default::default() }` — dropping the declared `flex_grow` /       ║
//! ║ `flex_shrink` / `align_self` (`..Default` ⇒ `flex_grow 0`,          ║
//! ║ `align_self None`). The W1b overlay that would have composed the     ║
//! ║ declared flex is SUPPRESSED for this size-authoritative             ║
//! ║ contribution (`layout_overlay_applies == false`), and SWEEP-01      ║
//! ║ re-implemented only the SIZE half. So `stack().fill()` kept taffy's  ║
//! ║ `flex_grow 0` default and collapsed to 0×0 in a Row, dragging every ║
//! ║ fill child down with it. The fix routes EVERY in-flow arm through   ║
//! ║ the shared `apply_declared_flex_overrides` helper (the CSZ-1         ║
//! ║ main-axis suppression is a SEPARATE helper the StructuralContainer   ║
//! ║ arm deliberately skips — see shadow.rs).                            ║
//! ║                                                                    ║
//! ║ Every observable is a SOLVED absolute `Rect` from the production    ║
//! ║ `WidgetBounds` sidecar (`Runtime::bounds_for_test_support`) — the   ║
//! ║ same sidecar paint / hit-test consume.                             ║
//! ║                                                                    ║
//! ║ AP#18 revert-replay (verified by the maker): reverting the          ║
//! ║ `apply_declared_flex_overrides(&mut style, &ls)` call in the        ║
//! ║ `C::StructuralContainer` arm back to `..Default::default()`         ║
//! ║ re-REDs the two fill tests (`stack_fill_grows_to_leftover_in_row`,   ║
//! ║ `stack_fill_child_scrollarea_fills_leftover_box`; stack → 0×0) AND   ║
//! ║ the A/B contrast `plain_stack_does_not_fill_but_fill_stack_does`     ║
//! ║ (the `.fill()` arm collapses, erasing the >300px gap), proving the   ║
//! ║ fill path is the sole delta.                                        ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target only — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_g11_stack_fill_in_flex_row
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Alignment, Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Sizable, WidgetArena};
use openapp_widgets::{row, scroll_area, stack};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for `Rect` comparisons (logical px). Every fixture is even-integral
/// and every pinned signal diverges from the bug by ≥ 50 px, so 0.5 never admits
/// a real regression.
const EPS: f32 = 0.5;

/// Viewport strictly larger than every fixture on both axes.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};
/// Fixed sidebar width — the Stack must claim the REMAINDER on the Row's main axis.
const SIDEBAR_W: f32 = 200.0;
/// The Row's free width the fill Stack must claim (`VIEW.width − SIDEBAR_W`).
const LEFTOVER_W: f32 = VIEW.width - SIDEBAR_W; // 400

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

fn bounds_of(
    rt: &Runtime,
    id: WidgetId,
    label: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "G11 seam — node `{label}` (id {raw}) has NO entry in the WidgetBounds \
             sidecar after Runtime::layout(...). The connected solve did not reach \
             this widget (precondition failure).",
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
        "G11 seam — expected exactly one `{type_name}` node; found {n}. \
         (Precondition failure.)",
        n = matches.len(),
    );
    matches[0]
}

// ─────────────────────────────────────────────────────────────────────────
// (a) THE G11 COMPOSITION — a `.fill()` ScrollArea editor inside a
//     `stack().fill()` inside a `row()` FILLS the leftover box.
// ─────────────────────────────────────────────────────────────────────────

/// `row(Start).child(sidebar).child(stack(TopLeft).fill().child(editor.fill()).child(toggle))`
/// at VIEW 600×500, sidebar 200 wide, editor = `scroll_area(tall).horizontal(true)`:
/// the Stack must claim the 400-px leftover width AND stretch to the 500-px row
/// height, and the fill editor must span that whole box. Before the fix the Stack
/// collapsed to 0×0 (its `.fill()` flex was dropped) and the editor collapsed with
/// it — the exact G11 symptom (blank editor, floating toggle impossible).
#[test]
fn stack_fill_child_scrollarea_fills_leftover_box() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Phase 7.3: construction is session-only — build under the
            // runtime's ambient arena (`scope_run`), then insert.
            let mut rt = make_runtime(0x61101);
            let view = rt.scope_run(|| {
                let editor = scroll_area(test_box(300.0, 2000.0)).horizontal(true).fill();
                let toggle = test_box(48.0, 48.0);
                let z = stack()
                    .align(Alignment::TopLeft)
                    .child(editor)
                    .child(toggle)
                    .fill();
                row()
                    .align(AlignItems::Start)
                    .child(test_box(SIDEBAR_W, 400.0))
                    .child(z)
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let stack_id = single_node_of_type(&rt.arena(), root, "Stack");
            let sa_id = single_node_of_type(&rt.arena(), root, "ScrollArea");
            let stack_rect = bounds_of(&rt, stack_id, "g11-stack");
            let sa_rect = bounds_of(&rt, sa_id, "g11-editor-scrollarea");

            // The Stack claims the leftover width AND stretches to the row height.
            assert!(
                (stack_rect.size.width - LEFTOVER_W).abs() <= EPS,
                "G11 — a `stack().fill()` in a Row must claim the {LEFTOVER_W}-px \
                 leftover width (viewport {vw} − sidebar {SIDEBAR_W}), NOT collapse. \
                 A measured 0 means the StructuralContainer arm dropped the declared \
                 flex_grow. stack = {stack_rect:?}",
                vw = VIEW.width,
            );
            assert!(
                (stack_rect.size.height - VIEW.height).abs() <= EPS,
                "G11 — a `stack().fill()` must stretch to the {vh}-px row cross axis \
                 (align_self: Stretch). A measured 0 means the declared align_self was \
                 dropped. stack = {stack_rect:?}",
                vh = VIEW.height,
            );
            // The fill editor spans the whole Stack box.
            assert!(
                (sa_rect.size.width - LEFTOVER_W).abs() <= EPS
                    && (sa_rect.size.height - VIEW.height).abs() <= EPS,
                "G11 — the `.fill()` ScrollArea editor must span the whole Stack box \
                 ({LEFTOVER_W}×{vh}). A collapsed editor means the Stack box it fills \
                 into is itself collapsed. editor = {sa_rect:?}",
                vh = VIEW.height,
            );
            // Non-vacuity: the editor is strictly inside the viewport (it did not
            // silently grab the whole window) and strictly positive.
            assert!(
                sa_rect.size.width > EPS
                    && sa_rect.size.width + EPS < VIEW.width
                    && sa_rect.origin.x >= SIDEBAR_W - EPS,
                "G11 (non-vacuous) — editor width in (0, {vw}) and offset past the \
                 sidebar. editor = {sa_rect:?}",
                vw = VIEW.width,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (b) THE ISOLATED CAUSE — a `stack().fill()` GROWS in a Row even with a
//     plain (non-fill) child, so the defect is pinned at the Stack level.
// ─────────────────────────────────────────────────────────────────────────

/// `row(Start).child(box(200,400)).child(stack().fill().child(box(40,30)))`: the
/// Stack must grow to the 400-px leftover width and stretch to 500 tall, even
/// though its single child is a plain intrinsic box (no fill). Isolates the
/// Stack-grows behavior from any child-fill interaction.
#[test]
fn stack_fill_grows_to_leftover_in_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Phase 7.3: construction is session-only — build under the
            // runtime's ambient arena (`scope_run`), then insert.
            let mut rt = make_runtime(0x61102);
            let view = rt.scope_run(|| {
                let z = stack().child(test_box(40.0, 30.0)).fill();
                row()
                    .align(AlignItems::Start)
                    .child(test_box(SIDEBAR_W, 400.0))
                    .child(z)
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let stack_id = single_node_of_type(&rt.arena(), root, "Stack");
            let rect = bounds_of(&rt, stack_id, "g11-plain-child-fill-stack");

            assert!(
                (rect.size.width - LEFTOVER_W).abs() <= EPS,
                "G11 — `stack().fill()` in a Row must grow to the {LEFTOVER_W}-px \
                 leftover width, NOT collapse to its child's intrinsic. rect = {rect:?}",
            );
            assert!(
                (rect.size.height - VIEW.height).abs() <= EPS,
                "G11 — `stack().fill()` must stretch to the {vh}-px cross axis. \
                 rect = {rect:?}",
                vh = VIEW.height,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (c) OPT-IN REGRESSION — a PLAIN `stack()` (NO `.fill()`) does NOT grow.
//     The fix is opt-in: only a declared `.fill()` changes behavior.
// ─────────────────────────────────────────────────────────────────────────

/// The OPT-IN proof, as a direct A/B contrast on the SAME composition: two Rows,
/// each `child(box(200,400)).child(stack().child(box(40,30)))` — identical except
/// one Stack adds `.fill()`. The `.fill()` Stack claims the 400-px leftover; the
/// plain Stack does NOT (it stays at its ungrown, own-size-only default — a plain
/// `StructuralContainer` carries taffy's `flex_grow 0`, so it collapses rather
/// than grows). This pins that the fix honors DECLARED flex ONLY: reverting the
/// `apply_declared_flex_child` call collapses the `.fill()` arm too, erasing the
/// contrast. (The absolute plain-Stack size is pre-existing behavior the fix does
/// not touch; the load-bearing assertion is the >300-px GAP between the two.)
#[test]
fn plain_stack_does_not_fill_but_fill_stack_does() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            fn solve_stack_width(seed: u64, fill: bool) -> f32 {
                // Phase 7.3: construction is session-only — build under the
                // runtime's ambient arena (`scope_run`), then insert.
                let mut rt = make_runtime(seed);
                let view = rt.scope_run(|| {
                    let z = {
                        let s = stack().child(test_box(40.0, 30.0));
                        if fill {
                            s.fill()
                        } else {
                            s
                        }
                    };
                    row()
                        .align(AlignItems::Start)
                        .child(test_box(SIDEBAR_W, 400.0))
                        .child(z)
                });
                let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
                rt.set_root(root);
                rt.layout(VIEW);
                let stack_id = single_node_of_type(&rt.arena(), root, "Stack");
                bounds_of(&rt, stack_id, "g11-optin-stack").size.width
            }

            let plain_w = solve_stack_width(0x61103, false);
            let fill_w = solve_stack_width(0x61104, true);

            assert!(
                (fill_w - LEFTOVER_W).abs() <= EPS,
                "G11 opt-in — the `.fill()` Stack must claim the {LEFTOVER_W}-px \
                 leftover. fill_w = {fill_w}",
            );
            assert!(
                plain_w + EPS < LEFTOVER_W,
                "G11 opt-in — a PLAIN `stack()` (no `.fill()`) must NOT claim the \
                 leftover. A plain_w ≈{LEFTOVER_W} means the fix grows EVERY \
                 StructuralContainer, not just `.fill()`ed ones. plain_w = {plain_w}",
            );
            assert!(
                fill_w - plain_w > 300.0,
                "G11 opt-in — `.fill()` must be the SOLE trigger: the fill Stack must \
                 be >300px wider than the plain one. plain_w = {plain_w}, \
                 fill_w = {fill_w}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (d) SCROLLVIEWPORT FOLD — `.fill()` on a ScrollArea == the default grow-fill.
//     Proves folding the ScrollViewport arm onto the shared helper is
//     byte-identical for the default path (a `.fill()` declares flex_grow 1,
//     which equals the arm's own default, so the geometry is unchanged).
// ─────────────────────────────────────────────────────────────────────────

/// A `scroll_area(x).fill()` as a Row child solves to the SAME leftover-fill box
/// as a bare `scroll_area(x)` — the ScrollViewport arm's grow-fill default and a
/// declared `.fill()` agree. Guards the ScrollViewport fold onto
/// `apply_declared_flex_child`: the arm still defaults to grow-fill, and composing
/// a `.fill()` (flex_grow 1) over it is a no-op.
#[test]
fn scrollarea_fill_matches_default_grow_fill() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Bare (default grow-fill). Phase 7.3: build under `scope_run`.
            let mut rt_bare = make_runtime(0x61104);
            let bare = rt_bare.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .child(test_box(SIDEBAR_W, 400.0))
                    .child(scroll_area(test_box(300.0, 2000.0)).horizontal(true))
            });
            let (root_bare, _hb) = rt_bare.insert_dyn_scoped(Box::new(bare));
            rt_bare.set_root(root_bare);
            rt_bare.layout(VIEW);
            let bare_rect = bounds_of(
                &rt_bare,
                single_node_of_type(&rt_bare.arena(), root_bare, "ScrollArea"),
                "g11-bare-scrollarea",
            );

            // Explicit `.fill()`. Phase 7.3: build under `scope_run`.
            let mut rt_fill = make_runtime(0x61105);
            let filled = rt_fill.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .child(test_box(SIDEBAR_W, 400.0))
                    .child(scroll_area(test_box(300.0, 2000.0)).horizontal(true).fill())
            });
            let (root_fill, _hf) = rt_fill.insert_dyn_scoped(Box::new(filled));
            rt_fill.set_root(root_fill);
            rt_fill.layout(VIEW);
            let fill_rect = bounds_of(
                &rt_fill,
                single_node_of_type(&rt_fill.arena(), root_fill, "ScrollArea"),
                "g11-filled-scrollarea",
            );

            assert!(
                (bare_rect.size.width - LEFTOVER_W).abs() <= EPS,
                "G11 fold — a bare ScrollArea in a Row keeps its grow-fill default \
                 (≈{LEFTOVER_W}). rect = {bare_rect:?}",
            );
            assert!(
                (fill_rect.size.width - bare_rect.size.width).abs() <= EPS
                    && (fill_rect.size.height - bare_rect.size.height).abs() <= EPS,
                "G11 fold — `scroll_area(x).fill()` must solve to the SAME box as a \
                 bare `scroll_area(x)` (a declared flex_grow 1 == the arm default). \
                 bare = {bare_rect:?}, filled = {fill_rect:?}",
            );
        });
    });
}
