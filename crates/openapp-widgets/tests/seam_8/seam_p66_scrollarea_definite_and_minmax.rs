#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ INTENTIONAL RED — Phase 6.6 (Umbrella reachability, Tier 2), stream    ║
//! ║ **A — Layout sizing** (`Sizable`). BEHAVIORAL seam for card **A7**:    ║
//! ║ the ScrollArea viewport node honors a DECLARED definite size +         ║
//! ║ min/max through the `C::ScrollViewport` reconciler arm.                ║
//! ║                                                                        ║
//! ║ EXPECTED TO FAIL until phase6.6 A7 wires a Some-gated definite size    ║
//! ║ + min/max override — sourced from the ScrollArea's own sizing — INTO   ║
//! ║ the `C::ScrollViewport` arm of `style_from_contribution`               ║
//! ║ (`crates/openapp-widget/src/shadow.rs:1565-1632`), atop A1/A2/A3/A5    ║
//! ║ (Dimension `From<f32>`, `LayoutStyle.width/height`, the `Sizable`      ║
//! ║ trait, and the ScrollArea per-axis sizing builders).                   ║
//! ║                                                                        ║
//! ║ This is the BEHAVIORAL twin of the runnable-RED-now SOURCE-PRESENCE    ║
//! ║ witness `openapp-widget/tests/spec_red_p66_scrollviewport_size_stamp   ║
//! ║ .rs` (which pins the in-arm `style.size.*` / min/max stamps as TEXT).  ║
//! ║ Where that twin reads the source, THIS file drives the production      ║
//! ║ connected solve and asserts the SOLVED viewport `Rect`.                ║
//! ║                                                                        ║
//! ║ ── WHY RED TODAY (compile-gate, the right reason for an absent API) ── ║
//! ║                                                                        ║
//! ║  * `ScrollArea` (`openapp-widgets/src/scroll.rs` impl Widget) exposed  ║
//! ║    ONLY `.with_controller()` / `.horizontal()` — NO `.height()` /      ║
//! ║    `.min_height()` / `.width()` / `.max_*()` sizing builders, and NO   ║
//! ║    `layout_style()` override in the pre-A5/A7 state. (gap → A5 the     ║
//! ║    builders / A7 the                                                   ║
//! ║    viewport-arm wiring.)                                               ║
//! ║  * So `scroll_area(child).height(250.0).min_height(...)` does not name ║
//! ║    methods that exist; the crate does not compile. That compile        ║
//! ║    failure IS the genuine, band-aid-immune RED: a sized ScrollArea     ║
//! ║    simply cannot be EXPRESSED yet, so its clip box cannot be pinned.   ║
//! ║    This follows the repo's blessed COMPILE-NOTE behavioral-seam model  ║
//! ║    (sibling `tests/seam_p66_definite_size_real_geometry.rs`; the       ║
//! ║    margin-card `tests/seam_layout_margin_minmax_real_geometry.rs`).    ║
//! ║                                                                        ║
//! ║ ── WHY THE VIEWPORT ARM, NOT `layout_style()` (the motivating gap) ─── ║
//! ║                                                                        ║
//! ║  The W1b overlay-STAMP gate (`shadow.rs:674-680`,                      ║
//! ║  `layout_overlay_applies`) EXPLICITLY SUPPRESSES the `ScrollViewport`  ║
//! ║  contribution, so routing ScrollArea sizing through the existing       ║
//! ║  `Widget::layout_style()` hook is a SILENT NO-OP for the viewport      ║
//! ║  node. The declared size must therefore be consulted INSIDE the        ║
//! ║  `C::ScrollViewport` arm itself — which today reads NOTHING from the   ║
//! ║  widget and emits `Length(viewport)` at the root / `Auto` non-root +   ║
//! ║  `flex_grow 1 + flex_shrink 1 + align_self Stretch`. That `flex_grow`  ║
//! ║  is exactly why a NON-root, undeclared ScrollArea GROW-FILLS its       ║
//! ║  parent's free main-axis space instead of honoring a declared box —    ║
//! ║  the motivating collapse this seam pins the FIX for (the size reached  ║
//! ║  the `C::ScrollViewport` arm, NOT the suppressed W1b overlay).         ║
//! ║                                                                        ║
//! ║ ── HOW IT GREENS (and ONLY this greens it) ─────────────────────────── ║
//! ║                                                                        ║
//! ║  A5 adds the ScrollArea per-axis sizing builders (`.height()`,         ║
//! ║  `.min_height()`, …) routing the declared `Dimension` into the         ║
//! ║  widget's `Sizing`/`layout_style()`. A7 makes the `C::ScrollViewport`  ║
//! ║  arm READ that sizing and, per axis when `Some`, override the          ║
//! ║  viewport node's `style.size.{width,height}` + `style.min_size.*` +    ║
//! ║  `style.max_size.*` via the finitizing `dim_to_taffy` (shadow.rs:2654) ║
//! ║  — replacing the unconditional `flex_grow`-fill selection for that     ║
//! ║  axis. Taffy then resolves the viewport box to the declared size,      ║
//! ║  clamped by min/max (PREFERRED size, NOT min==max).                    ║
//! ║                                                                        ║
//! ║ ── AP#18 revert-replay teeth ──────────────────────────────────────── ║
//! ║                                                                        ║
//! ║  After A5+A7 land, reverting the `shadow.rs:1565` `C::ScrollViewport`  ║
//! ║  `style.size.height` definite override (the neuter the planning brief  ║
//! ║  names) drops the viewport back to its `flex_grow`-fill rect (440 px   ║
//! ║  on the DEFINITE fixture, ≠ the declared 250) → re-REDs                ║
//! ║  `definite_height_pins_viewport_node_not_grow_fill`. Reverting the     ║
//! ║  in-arm min-clamp stamp re-REDs                                        ║
//! ║  `min_height_floor_raises_collapsed_viewport`. Reverting the           ║
//! ║  `ScrollArea::height/.min_height` builder routing means the declared   ║
//! ║  value never reaches the arm → both RED. The observable is a SOLVED    ║
//! ║  absolute `Rect` pulled from the production `WidgetBounds` sidecar      ║
//! ║  (`bounds_for_test_support`) — the same sidecar paint / hit-test       ║
//! ║  consume — never a return value, trace, `NextWake`, or source grep.    ║
//! ║                                                                        ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken EPS / fixtures /      ║
//! ║   assertions. Flip GREEN only by landing A5 + A7 (read                 ║
//! ║   `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are    ║
//! ║   the point").                                                         ║
//! ║                                                                        ║
//! ║ Registry: docs/build/phase6.6/INDEX.md (Stream A — Layout sizing;     ║
//! ║   card A7; behavioral-seam cluster A8).                                ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # What these witnesses pin (SOLVED viewport rects, never source strings)
//!
//! Both `#[test]`s mount a NON-root `ScrollArea` inside a `Column`
//! (`align_items: Start`) — the exact motivating composition — drive the
//! PRODUCTION connected solve (`Runtime::layout(viewport)` →
//! `crate::shadow::ShadowTree::reconcile` →
//! `compute_layout_with_measure`), then read back the viewport node's
//! resolved absolute `Rect` via `Runtime::bounds_for_test_support()`. The
//! ScrollArea node IS the viewport node (its `taffy_style_contribution`
//! returns `ScrollViewport`; `scroll.rs:1313`, `type_name() == "ScrollArea"`),
//! so its sidecar rect is the clip box.
//!
//! The Column carries a SECOND child (a fixed leaf) so the Column has
//! main-axis (height) slack: with no declared size the viewport's
//! `flex_grow: 1` grabs ALL the free main-axis height. That is the today
//! behavior the fixtures distinguish a declared definite size FROM.
//!
//! - **DEFINITE HEIGHT pins the viewport (not grow-fill).** A
//!   `scroll_area(content).height(250.0)` nested in a `Column(Start)` whose
//!   other child is 60 px tall, at a 500-px-tall viewport, must solve the
//!   viewport node's height to ≈250 — NOT the ≈440 px (`500 - 60`)
//!   `flex_grow`-fill rect a size-less ScrollArea resolves to today. The
//!   witness pins height≈250 AND (band-aid-immunity) that it is STRICTLY
//!   below the grow-fill height, so a regression that dropped the
//!   `shadow.rs:1565` `style.size.height` override (viewport reverts to
//!   grow-fill) is caught: a filled viewport is ≈440, an order of magnitude
//!   off the 0.5-px EPS.
//! - **MIN_HEIGHT floor raises a short declared box.** A
//!   `scroll_area(content).height(120.0).min_height(300.0)` declares a
//!   definite height BELOW its min floor; taffy clamps the preferred size UP
//!   to the min (preferred-size semantics), so the solved viewport height
//!   must be ≈300 — strictly ABOVE the declared 120 (proving the floor took
//!   effect) and strictly BELOW the 440 grow-fill (proving a definite size,
//!   not a grow-fill, is in play). This pins that A7 stamps `style.min_size`
//!   on the viewport node, NOT only `style.size`.
//!
//! All fixtures are even-integral; taffy's whole-pixel rounding is the
//! identity on them, so the 0.5-px EPS never admits a real regression (every
//! genuine divergence here is ≥ 50 px).
//!
//! # COMPILE NOTE
//!
//! This file COMPILES only after A5 + A7 land — it names the PINNED
//! interface (`ScrollArea`'s `.height()` / `.min_height()` per-axis sizing
//! builders, taking `impl Into<Dimension>` so a bare `f32` is pixels via the
//! A1 `Dimension: From<f32>` ergonomic, surfaced through the new
//! `Sizing`/`Widget::layout_style()` path and honored in the
//! `C::ScrollViewport` arm). That is BY DESIGN: it is authored against the
//! pinned interface and is the acceptance gate for it (the repo's
//! COMPILE-NOTE behavioral-seam model, sibling
//! `tests/seam_p66_definite_size_real_geometry.rs`). Until then the RED is a
//! compile failure on the absent API — the genuine, band-aid-immune signal
//! that the sized-ScrollArea feature does not exist yet.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test seam_p66_scrollarea_definite_and_minmax
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Sizable, WidgetArena};
use openapp_widgets::{column, scroll_area};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point `Rect` comparisons (logical px). Every fixture
/// is even-integral by construction (taffy's whole-pixel rounding is the
/// identity on these values), so a 0.5-px window never admits a real
/// regression: the declared-vs-grow-fill signal here is ≥ 50 px
/// (250 vs 440, or 300 vs 120 / 440).
const EPS: f32 = 0.5;

/// Column main-axis (height) viewport. Far taller than every declared box so
/// the grow-fill rect (≈ `VIEW.height - SIBLING_H`) is unmistakably distinct
/// from any honored definite/min height.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// The Column's SECOND child height — gives the Column main-axis slack so the
/// viewport's `flex_grow: 1` (the today behavior) would consume the rest. The
/// grow-fill height a size-less ScrollArea resolves to is therefore
/// `VIEW.height - SIBLING_H` = 440 px.
const SIBLING_H: f32 = 60.0;

/// The grow-fill height a size-less ScrollArea resolves to today (the rect the
/// declared-size fixtures must diverge FROM). Re-derived here so the
/// band-aid-immunity assertions can reference it by name.
const GROW_FILL_H: f32 = VIEW.height - SIBLING_H; // 440.0

/// Mint a per-test `Runtime` with a distinct window seed (isolation under the
/// shared signals singleton scope). Mirrors the sibling p66 seam.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). Mirrors the P4.13 Row probe.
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

/// Find the single `ScrollArea` node id (the viewport node — its
/// `taffy_style_contribution` returns `ScrollViewport`; `type_name() ==
/// "ScrollArea"`). Panics if not exactly one is present (a precondition
/// failure, not the size observable).
fn scroll_viewport_id(arena: &WidgetArena, root: WidgetId) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    let matches: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "ScrollArea")
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "p66 ScrollArea seam — expected exactly one ScrollArea (viewport) node \
         in the tree; found {n}. (Precondition failure, not the size \
         observable.)",
        n = matches.len(),
    );
    matches[0]
}

/// Read the viewport node's resolved ABSOLUTE rect from the production
/// `WidgetBounds` sidecar (`bounds_for_test_support`) — the same sidecar paint
/// / hit-test consume. A missing entry is a PRECONDITION failure (the solve
/// never reached the node), not the size observable this witness pins.
fn viewport_rect(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "p66 ScrollArea seam — the ScrollArea (viewport) node (id {raw}) has \
             NO entry in the WidgetBounds sidecar after Runtime::layout(...). The \
             connected solve did not reach the viewport (precondition failure, \
             not the size observable).",
            raw = id.raw().get(),
        )
    })
}

// ─────────────────────────────────────────────────────────────────────────
// DEFINITE HEIGHT — a declared `.height(250)` pins the viewport node, NOT the
// `flex_grow`-fill of the parent Column's free main-axis space.
// ─────────────────────────────────────────────────────────────────────────

/// A NON-root `scroll_area(content).height(250.0)` inside a
/// `Column(Start)` whose other child is 60 px tall, at a 500-px viewport,
/// must solve the viewport node's height to ≈250 — NOT the ≈440 px grow-fill.
///
/// Band-aid-immunity: the assertion pins BOTH height≈250 AND that the solved
/// height is STRICTLY below the grow-fill height (440). A regression that
/// dropped the `shadow.rs:1565` `style.size.height` override leaves the
/// `flex_grow: 1` viewport consuming the Column's free main-axis space → ≈440,
/// failing both "≈250" and "strictly below grow-fill". The ONLY thing that
/// produces ≈250 here is the definite override routed from
/// `ScrollArea::height()` into the `C::ScrollViewport` arm.
#[test]
fn definite_height_pins_viewport_node_not_grow_fill() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DEF_H: f32 = 250.0;

            // Fixture/vacuity: the declared height is strictly between 0 and
            // the grow-fill height, so a measured 250 can be neither a
            // collapse-to-0 nor a grow-fill artefact.
            assert!(
                EPS < DEF_H && DEF_H + EPS < GROW_FILL_H,
                "p66 PRECONDITION — declared height ({DEF_H}) must be strictly \
                 between 0 and the grow-fill height ({GROW_FILL_H}) so a measured \
                 {DEF_H} is unambiguously the honored definite size.",
            );

            // NON-root ScrollArea carrying a DEFINITE height, nested in a
            // Start-aligned Column with a 60-px sibling (so the Column has
            // main-axis slack the viewport's flex_grow would otherwise eat).
            let mut rt = make_runtime(0x66_07_01);
            let area = rt.scope_run(|| scroll_area(test_box(120.0, 800.0)).height(DEF_H));
            let tree = rt.scope_run(|| {
                column()
                    .align(AlignItems::Start)
                    .child(area)
                    .child(test_box(80.0, SIBLING_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(tree));
            rt.set_root(root);
            rt.layout(VIEW);

            let vp_id = scroll_viewport_id(&rt.arena(), root);
            let rect = viewport_rect(&rt, vp_id);

            // ── OBSERVABLE — the SOLVED viewport height equals the DECLARED
            //    definite height.
            assert!(
                (rect.size.height - DEF_H).abs() <= EPS,
                "p66 A7 DEFINITE height — the solved viewport height ({h}) must be \
                 the declared {DEF_H} px, NOT the {gf} px `flex_grow`-fill rect a \
                 size-less ScrollArea resolves to (VIEW.height {vh} - sibling \
                 {sib}). A measured ~{gf} means the shadow.rs:1565 \
                 `C::ScrollViewport` `style.size.height` override was dropped (the \
                 viewport reverted to grow-fill — the W1b overlay is suppressed \
                 for ScrollViewport, so the override MUST live in the arm). \
                 rect = {rect:?}",
                h = rect.size.height,
                gf = GROW_FILL_H,
                vh = VIEW.height,
                sib = SIBLING_H,
            );

            // ── BAND-AID-IMMUNITY — strictly below the grow-fill height, so the
            //    witness cannot be vacuously satisfied by the today grow-fill.
            assert!(
                rect.size.height + EPS < GROW_FILL_H,
                "p66 A7 DEFINITE height (non-vacuous) — solved viewport height \
                 ({h}) must be strictly below the {gf} px grow-fill height; \
                 equal-to-grow-fill means the definite size never took effect in \
                 the `C::ScrollViewport` arm. rect = {rect:?}",
                h = rect.size.height,
                gf = GROW_FILL_H,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// MIN_HEIGHT FLOOR — a declared height BELOW its min floor resolves UP to the
// min (preferred-size clamp), proving the arm stamps `style.min_size`.
// ─────────────────────────────────────────────────────────────────────────

/// `scroll_area(content).height(120.0).min_height(300.0)` declares a definite
/// height of 120 but floors it at `min_height(300)`. Taffy clamps the
/// PREFERRED size UP by min (preferred-size semantics — NOT min==max), so the
/// solved viewport height must be ≈300.
///
/// This is the sibling that proves A7 stamps `style.min_size` on the viewport
/// node, not only `style.size`. The solved 300 is strictly ABOVE the declared
/// 120 (the floor took effect, so a min-clamp-less implementation that left it
/// at 120 is caught) AND strictly BELOW the 440 grow-fill (a definite size,
/// not a grow-fill, is in play — so a regression that dropped BOTH the size
/// and min overrides, reverting to grow-fill 440, is caught too). Reverting
/// the in-arm `style.min_size.height` stamp drops the box back to the declared
/// 120; reverting `ScrollArea::min_height` routing means 300 never reaches the
/// arm. Either way the floored signal moves off 300.
#[test]
fn min_height_floor_raises_collapsed_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DEF_H: f32 = 120.0;
            const MIN_H: f32 = 300.0;

            // Fixture/vacuity: the min floor is strictly above the declared
            // height (so the clamp-UP is observable) and strictly below the
            // grow-fill (so a measured 300 cannot be a grow-fill artefact).
            assert!(
                DEF_H + EPS < MIN_H,
                "p66 PRECONDITION — declared height ({DEF_H}) must be strictly \
                 below the min floor ({MIN_H}) so the clamp-up is observable.",
            );
            assert!(
                MIN_H + EPS < GROW_FILL_H,
                "p66 PRECONDITION — min floor ({MIN_H}) must be strictly below the \
                 grow-fill height ({GROW_FILL_H}) so a measured {MIN_H} cannot be a \
                 grow-fill artefact.",
            );

            let mut rt = make_runtime(0x66_07_02);
            let area = rt.scope_run(|| {
                scroll_area(test_box(120.0, 800.0))
                    .height(DEF_H)
                    .min_height(MIN_H)
            });
            let tree = rt.scope_run(|| {
                column()
                    .align(AlignItems::Start)
                    .child(area)
                    .child(test_box(80.0, SIBLING_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(tree));
            rt.set_root(root);
            rt.layout(VIEW);

            let vp_id = scroll_viewport_id(&rt.arena(), root);
            let rect = viewport_rect(&rt, vp_id);

            // ── OBSERVABLE — the declared 120 is FLOORED UP to the 300 min
            //    (preferred-size clamp). NOT 120 (would mean the min floor was
            //    not stamped) and NOT 440 (would mean no definite size applied
            //    at all — reverted to grow-fill).
            assert!(
                (rect.size.height - MIN_H).abs() <= EPS,
                "p66 A7 MIN_HEIGHT floor — the solved viewport height ({h}) must be \
                 the declared min ({MIN_H}), NOT the declared definite {DEF_H} (the \
                 `style.min_size.height` stamp was missing) and NOT the {gf} px \
                 grow-fill (no definite/min override reached the \
                 `C::ScrollViewport` arm at all). Taffy clamps the preferred \
                 `style.size` UP by `style.min_size` natively (preferred-size, NOT \
                 min==max). rect = {rect:?}",
                h = rect.size.height,
                gf = GROW_FILL_H,
            );

            // ── BAND-AID-IMMUNITY — strictly ABOVE the declared 120 (the floor
            //    did something) and strictly BELOW the 440 grow-fill (a definite
            //    size, not a grow-fill, is in play).
            assert!(
                rect.size.height > DEF_H + EPS,
                "p66 A7 MIN_HEIGHT floor (non-vacuous) — solved viewport height \
                 ({h}) must be strictly ABOVE the declared {DEF_H} (else the min \
                 floor did nothing). rect = {rect:?}",
                h = rect.size.height,
            );
            assert!(
                rect.size.height + EPS < GROW_FILL_H,
                "p66 A7 MIN_HEIGHT floor (non-vacuous) — solved viewport height \
                 ({h}) must be strictly BELOW the {gf} px grow-fill (else no \
                 definite/min override applied and the viewport simply \
                 grow-filled). rect = {rect:?}",
                h = rect.size.height,
                gf = GROW_FILL_H,
            );
        });
    });
}
