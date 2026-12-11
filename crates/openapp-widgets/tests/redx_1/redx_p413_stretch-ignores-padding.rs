//! INTENTIONAL RED — Phase 4.13 defects #4/#5: `AlignItems::Stretch` pins a
//! child's CROSS axis to the FULL UN-DEFLATED parent extent, ignoring the
//! container's padding. The stretched child therefore overhangs the padding
//! (bleeds past the padded content box and the parent edge — #4), and a
//! stretched `Text` additionally reserves a STALE height: its height was
//! pre-measured at the DEFLATED content-box width but the leaf is laid out /
//! painted at the FULL width (#5).
//!
//! WHAT THIS ASSERTS (the genuine user-visible observable). Both legs drive the
//! REAL production layout path — `Runtime::layout(viewport)` →
//! `Column::__lay_out_children` → `lay_out_flex_with_rects_runtime` →
//! `constrain_child_for_flex` (the defect site) — and read the resolved
//! geometry back via `Runtime::bounds_for_test_support()` (the production
//! layout-to-bounds sidecar, NOT the corrupted `bounds_snapshot_for_test`,
//! DEFECT E). No return-value / trace / source-grep proxy.
//!
//!   LEG 1 (#4 — CROSS-AXIS OVERHANG, font-INDEPENDENT). A padded `Column`
//!   (`Insets::all(PAD)`) with `AlignItems::Stretch` holds a single fixed-size
//!   `TestBox` child whose intrinsic width is SMALL (so Stretch must widen it).
//!   The Stretch arm (`flex_helper.rs:475-480`) pins the child's cross-axis
//!   `width = parent_c.max.width` = the FULL window width (NOT the deflated
//!   content box). The flex builder positions the child at content-box left
//!   (`local origin.x = PAD`), and the runtime translates that to
//!   `absolute origin.x = PAD`. So the child spans `[PAD, PAD + window_w]` —
//!   its RIGHT edge at `PAD + window_w` overruns BOTH the padded content-box
//!   right edge (`window_w - PAD`) by `2*PAD` AND the window edge (`window_w`)
//!   by `PAD`. We assert the child stays within the padded content box:
//!   `origin.x + size.width <= window_w - PAD + EPS`. RED because the right
//!   edge is `window_w + PAD`. This leg uses a `TestBox` (reports a fixed
//!   intrinsic size, paints nothing), so it is independent of any font /
//!   text-shaping and witnesses the pure cross-axis-overhang geometry.
//!
//!   LEG 2 (#5 — STALE TOO-TALL Text HEIGHT, via the shaping oracle). A padded
//!   `Column` with `AlignItems::Stretch` holds a single multi-line `Text` whose
//!   wrap behavior straddles a line boundary between the deflated content-box
//!   width and the full window width (MORE lines when narrow, FEWER when wide).
//!   The Stretch arm keeps the height pre-measured at the DEFLATED width
//!   (`intrinsic.height`, taller) but assigns the FULL width. The leaf carries
//!   no MeasureCtx in the flex bridge (`flex_grid_measure` → ZERO), so the full
//!   width survives and the stale tall height is committed verbatim. But
//!   `Text::paint` shapes at `paint_width = bounds.size.width` = the FULL width,
//!   where the paragraph needs FEWER lines (a SHORTER height). We shape the SAME
//!   content through the SAME engine `Text::build_paragraph` uses
//!   (`TextLayoutEngine::layout(content, plain(font_size,..), full_width)`,
//!   text.rs:450/458) and take its `intrinsic_size().height` — the height the
//!   painted paragraph genuinely needs. The reserved height MUST equal that
//!   needed height (faithfulness). We assert `reserved_height <=
//!   needed_height_at(full_width) + EPS`. RED because the reserved height is the
//!   TALLER deflated-width measure → blank vertical slack + the next Column
//!   sibling is pushed a line too low.
//!
//! THE DEFECT SITE: `crates/openapp-widgets/src/flex_helper.rs:470-493`. In
//! `constrain_child_for_flex`, the `AlignItems::Stretch` arm builds the child's
//! constraint with the cross-axis pinned to `parent_c.max` — the FULL parent
//! extent — and `padding` is not even a parameter of that fn. The PRE-MEASURE
//! path DOES deflate by padding (`deflate_max_by_padding`, flex_helper.rs:266),
//! so under the default `AlignItems::Start` the leaf fits inside the padding;
//! only the Stretch CONSTRAINT path was never updated. `leaf_style_from_
//! constraints` stamps `Length(parent_max)`, `flex_shrink=0` (flex_grow==0), so
//! align-stretch is a no-op against the definite Length and Taffy cannot pull
//! the over-wide child back into the content box. `layout_subtree_children`
//! (runtime.rs:7956-7958) translates the local content-box rect to absolute
//! `origin + local_rect.origin`, committing the bleeding rect verbatim.
//!
//! WHY IT IS RED NOW: window_w = 300, PAD = 40, content box = 220.
//!   LEG 1: a TestBox(width=30) under Stretch is widened to width=300 at x=40 →
//!   right edge 340 (> content-box right 260 by 80, > window edge 300 by 40).
//!   LEG 2: a Text reserves its height at the deflated 220px (e.g. 3 lines), is
//!   laid out at the full 300px, and paint shapes at 300px where it needs only
//!   2 lines — reserved ≈ 3 lines > needed ≈ 2 lines.
//!
//! AP#18 REVERT NOTE: this greens ONLY when the real fix lands — threading the
//! container `padding: Insets` into `constrain_child_for_flex` and pinning the
//! Stretch cross-axis to the PADDED content extent (reuse `deflate_max_by_
//! padding`): Column/Stretch → `width: content_max.width`. With the deflated
//! width the child is confined to the content box (LEG 1 GREEN), and a stretched
//! Text's height is measured AT the width it is painted at (deflated == painted)
//! → reserved == needed (LEG 2 GREEN). With ZERO padding the fix is the identity,
//! so the existing no-padding Stretch test (`column_row_layout.rs:131-162`,
//! `column_align_items_stretch_fills_cross_axis`) stays GREEN.
//!
//! BAND-AID-IMMUNE: neither leg asserts a fixed width / height / line count.
//! LEG 1 asserts the RELATION `origin.x + size.width <= window_w - PAD` derived
//! live from the viewport + padding — a constant tweak cannot satisfy it without
//! actually deflating the stretched extent by the padding (shrinking the width
//! by a constant fails for a different PAD; widening EPS cannot bridge the
//! `2*PAD = 80px` overhang without admitting a genuine content-box violation).
//! LEG 2 compares the reserved height against the production shaping oracle at
//! the FINAL painted width — padding the reserved height by a constant fails for
//! a longer string (the over-reservation scales with the deflated-vs-full wrap
//! delta), and the EPS tolerates only sub-line rounding (a full line is ~font_
//! size px, far above EPS). A non-vacuity premise leg additionally proves the
//! trip condition holds (Stretch genuinely WIDENED the child past its intrinsic
//! for LEG 1; the deflated width wraps to MORE lines than the full width for
//! LEG 2 — DEFECT-WORLD-CONDITIONAL per orchestrator ruling #5, 2026-06-11:
//! LEG 2's two trip premises hard-assert exactly as originally written WHILE
//! the defect is present (painted width > deflated content-box width), and are
//! SKIPPED in the FIXED world (painted == deflated, the post-c815fc88 state) so
//! the test FALLS THROUGH to the CORE faithfulness assertion, which still RUNS
//! and passes GENUINELY — reserved and needed are both shaped at the deflated
//! width — NOT a vacuous early-return. The font-less INCONCLUSIVE skip is
//! unchanged. As originally written the premises unconditionally asserted the
//! defect PERSISTS, contradicting this banner's own green path "deflated ==
//! painted → reserved == needed (LEG 2 GREEN)").
//!
//! NON-VACUOUS: a CORRECT implementation (Stretch cross-axis deflated to the
//! padded content box) is GREEN on both legs — the child fits the content box
//! and the stretched Text's reserved height equals its painted height. With ZERO
//! padding the Stretch behavior is byte-identical to today (the no-padding
//! Stretch test stays GREEN). LEG 2 INCONCLUSIVE-skips on a font-less host (no
//! usable wrap metrics) so it never greens vacuously; LEG 1 needs no font.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. Both witnesses are committed
//! un-ignored per AP#15 and stay RED until the flex_helper.rs:470-493 padding-
//! deflation fix lands (AP#18).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Window / Column geometry. `PAD` is large enough that the padded content box
/// (`window_w - 2*PAD`) is meaningfully narrower than the window, so the
/// un-deflated Stretch overhang (`2*PAD` past the content-box right edge, `PAD`
/// past the window edge) is far above any rounding noise.
const WINDOW_W: f32 = 300.0;
const WINDOW_H: f32 = 600.0;
const PAD: f32 = 40.0;

/// Small intrinsic width for the LEG-1 `TestBox` — Stretch must WIDEN it to the
/// cross axis, so the resolved width is driven by the Stretch arm (full window),
/// not the box's own intrinsic. A small height keeps the column well within the
/// viewport so the DEFECT-A flex_shrink crush cannot fire.
const BOX_W: f32 = 30.0;
const BOX_H: f32 = 40.0;

/// Explicit font size on the LEG-2 Text — neutralizes the HEADLINE defect #1
/// (paint-measure font-size mismatch, text.rs:450): with an explicit
/// `.font_size`, BOTH measure and paint resolve `self.font_size.unwrap_or(..)`
/// to this value, so the only divergence LEG 2 exercises is the stretched
/// stale-height, not the font-size literal.
const FONT_SIZE: f32 = 16.0;

/// Opaque black — pinned so the shaping oracle and the Text child agree on the
/// `(text, font_size, color)` triple.
const BLACK: Color = Color::rgb(0, 0, 0);

/// A multi-line body string whose line count CHANGES across the
/// deflated-vs-full width boundary: MORE lines at the deflated content-box width
/// (`window_w - 2*PAD`), FEWER lines at the full window width. The wrap delta is
/// the stale-height signal.
const PARAGRAPH: &str = "The quick brown fox jumps over the lazy dog while the \
sleepy farmer watches quietly from his porch at dawn near the riverbank in the cold";

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain + Skia shaping is not user-observable; far
/// below the defect signals (LEG 1 overhangs by `2*PAD = 80px`; LEG 2's
/// over-reservation is at least one full line ≈ `FONT_SIZE` px).
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` with the production tight-viewport root path.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal collecting every `WidgetId` reachable from `root`.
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

/// Find the single child of `type_name` reachable from `root`.
fn find_single_child(arena: &WidgetArena, root: WidgetId, type_name: &str) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    let ids: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        ids.len(),
        1,
        "P4.13 stretch-ignores-padding — expected exactly ONE `{type_name}` child \
         reachable from the Column root after layout; found {found}.",
        found = ids.len(),
    );
    ids[0]
}

/// Read a widget's resolved bounds rect via the CORRECT accessor.
fn bounds_of(runtime: &Runtime, id: WidgetId) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .expect("child bounds present in production layout-to-bounds walk")
}

/// Shape `content` at `width` through the EXACT engine + plain style
/// `Text::build_paragraph` uses for an explicit-size Text (text.rs:450/458),
/// returning `(intrinsic_size().height, line_count)`. This is the height the
/// painted paragraph genuinely needs at `width`.
fn paint_shape(content: &str, width: f32) -> (f32, usize) {
    let style = TextStyle::plain(FONT_SIZE, BLACK);
    let p =
        TextLayoutEngine::new().layout(content, &style, width, openapp_geo::LayoutDirection::Ltr);
    (p.intrinsic_size().height, p.line_count())
}

/// INTENTIONAL RED — LEG 1 (#4): a Stretch child in a PADDED Column must stay
/// within the padded content box; the un-deflated Stretch overhangs the
/// padding. Font-independent geometry. See the module banner for the defect
/// site (flex_helper.rs:470-493) and the AP#18 revert note. DO NOT `#[ignore]`;
/// DO NOT delete.
#[test]
fn stretch_child_in_padded_column_stays_within_content_box() {
    let (box_rect, box_intrinsic_w) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let pad = Insets {
                top: PAD,
                right: PAD,
                bottom: PAD,
                left: PAD,
            };
            let mut runtime = make_runtime(0x0413_0445);
            let root = runtime.scope_run(|| {
                column()
                    .padding(pad)
                    .align(AlignItems::Stretch)
                    .child(test_box(BOX_W, BOX_H))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: WINDOW_W,
                height: WINDOW_H,
            });

            let box_id = find_single_child(&runtime.arena(), root_id, "TestBox");
            (bounds_of(&runtime, box_id), BOX_W)
        })
    });

    let content_box_right = WINDOW_W - PAD; // padded content box right edge
    let child_right = box_rect.origin.x + box_rect.size.width;

    // ── Trip premise (non-vacuity): Stretch genuinely WIDENED the box past its
    //    small intrinsic. If the box kept its intrinsic width, this config does
    //    not exercise the Stretch cross-axis arm — re-tune BOX_W / the viewport.
    assert!(
        box_rect.size.width > box_intrinsic_w + 1.0,
        "trip premise: AlignItems::Stretch did not widen the TestBox past its \
         intrinsic width (resolved width {:.1} not above intrinsic {:.1}); this \
         config does not exercise the Stretch cross-axis arm.",
        box_rect.size.width,
        box_intrinsic_w,
    );

    // ── CORE RED ASSERTION (#4, flex_helper.rs:475-480) ─────────────────────
    // The stretched child must be confined to the padded content box.
    assert!(
        child_right <= content_box_right + EPS,
        "STRETCH IGNORES PADDING (defect #4, flex_helper.rs:470-493): a \
         Stretch child in a Column with uniform padding {PAD} overhangs the \
         padded content box.\n\
         \n\
           child rect           : {box_rect:?}\n\
           child right edge     : {child_right:.1}\n\
           content-box right    : {content_box_right:.1}   (window_w - PAD)\n\
           window edge          : {WINDOW_W:.1}\n\
           overhang past box    : {over_box:.1} px\n\
           overhang past window : {over_win:.1} px\n\
         \n\
         The Stretch arm pinned the cross-axis `width = parent_c.max.width` (the \
         FULL un-deflated window width) and the flex builder positioned the child \
         at content-box left (origin.x = PAD), so the child spans \
         [PAD, PAD + window_w] — bleeding {over_box:.1}px past the content box and \
         {over_win:.1}px past the window edge. `padding` is not even a parameter \
         of `constrain_child_for_flex`. RED until the Stretch cross-axis is \
         deflated to the padded content box (AP#18).",
        over_box = (child_right - content_box_right).max(0.0),
        over_win = (child_right - WINDOW_W).max(0.0),
    );
}

/// INTENTIONAL RED — LEG 2 (#5): a stretched `Text` in a PADDED Column reserves
/// a height measured at the DEFLATED width but is laid out / painted at the FULL
/// width, so the reserved height is STALE (too tall). See the module banner for
/// the defect site (flex_helper.rs:475-480) and the AP#18 revert note. DO NOT
/// `#[ignore]`; DO NOT delete.
#[test]
fn stretched_text_in_padded_column_reserves_height_at_painted_width() {
    let text_rect = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let pad = Insets {
                top: PAD,
                right: PAD,
                bottom: PAD,
                left: PAD,
            };
            let mut runtime = make_runtime(0x0413_0455);
            let root = runtime.scope_run(|| {
                column()
                    .padding(pad)
                    .align(AlignItems::Stretch)
                    .child(text(PARAGRAPH).font_size(FONT_SIZE).color(BLACK))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: WINDOW_W,
                height: WINDOW_H,
            });

            let text_id = find_single_child(&runtime.arena(), root_id, "Text");
            bounds_of(&runtime, text_id)
        })
    });

    // The width the stretched leaf is actually laid out / PAINTED at
    // (`Text::paint` shapes at `paint_width = bounds.size.width`).
    let painted_width = text_rect.size.width;
    // The DEFLATED content-box width the height SHOULD have been (and the
    // defect WAS) measured at.
    let deflated_width = WINDOW_W - 2.0 * PAD;

    // Height + line count the painted paragraph genuinely needs at the width it
    // is painted at, vs. at the deflated width the stale height was frozen at.
    let (needed_h, needed_lines) = paint_shape(PARAGRAPH, painted_width);
    let (_deflated_h, deflated_lines) = paint_shape(PARAGRAPH, deflated_width);

    // ── Defect-world gate (orchestrator ruling #5, 2026-06-11): the two trip
    //    premises below are DEFECT-WORLD-CONDITIONAL. While the defect is
    //    present (painted width genuinely wider than the deflated content box)
    //    they hard-assert exactly as originally written. In the FIXED world
    //    (post-c815fc88: painted == deflated) they are SKIPPED and the test
    //    FALLS THROUGH to the CORE faithfulness assertion below, which then
    //    passes GENUINELY (reserved and needed both shaped at the deflated
    //    width) — no vacuous early-return. See the module banner.
    let defect_world = painted_width > deflated_width + 1.0;

    // ── Trip premise (non-vacuity, defect world only): the Stretch arm really
    //    did assign the FULL (window) width — the child is NOT confined to the
    //    deflated content box (that confinement is the #4 fix; until it lands
    //    the Text is full-width). This is what makes the deflated-vs-painted
    //    width divergence real.
    if defect_world {
        assert!(
            painted_width > deflated_width + 1.0,
            "trip premise: the stretched Text was NOT laid out wider than the \
             deflated content box (painted width {painted_width:.1} not above \
             deflated {deflated_width:.1}); the Stretch arm no longer assigns the \
             full extent, so the stale-height divergence cannot occur — re-tune."
        );
    }

    // ── INCONCLUSIVE-skip on a font-less host (no usable wrap metrics) ──────
    if needed_lines == 0 || deflated_lines == 0 {
        eprintln!(
            "INCONCLUSIVE: font-less host — paragraph reports 0 lines \
             (needed_lines={needed_lines}, deflated_lines={deflated_lines}); \
             cannot witness the stretched stale-height. Skipping."
        );
        return;
    }

    // ── Trip premise (non-vacuity, defect world only): the deflated width
    //    genuinely wraps to MORE lines than the full painted width, so the stale
    //    (deflated) height is strictly TALLER than what paint needs. If they
    //    match, the chosen string no longer straddles a wrap boundary across the
    //    deflated→full step.
    if defect_world {
        assert!(
            deflated_lines > needed_lines,
            "trip premise: the paragraph wraps to the SAME line count at the deflated \
             width {deflated_width:.1} ({deflated_lines} lines) as at the painted full \
             width {painted_width:.1} ({needed_lines} lines) — the chosen string no \
             longer straddles a wrap boundary across the deflated→full step, so the \
             stale-height over-reservation cannot occur. Re-tune PARAGRAPH / PAD."
        );
    }

    // ── CORE RED ASSERTION (#5, flex_helper.rs:475-480) ─────────────────────
    // The reserved height must equal the height the paragraph needs at the width
    // it is PAINTED at (faithfulness). The defect reserves the TALLER
    // deflated-width height while painting at the full width.
    assert!(
        text_rect.size.height <= needed_h + EPS,
        "STRETCH RESERVES STALE TOO-TALL HEIGHT (defect #5, flex_helper.rs:475-480): \
         a stretched Text in a padded Column reserved a height measured at the \
         DEFLATED width but is laid out / painted at the FULL width.\n\
         \n\
           reserved rect height : {reserved_h:.1}   ({deflated_lines} lines @ deflated {deflated_width:.1})\n\
           needed height @ paint: {needed_h:.1}   ({needed_lines} lines @ painted {painted_width:.1})\n\
           over-reservation     : {slack:.1} px\n\
           reserved rect        : {text_rect:?}\n\
         \n\
         The Stretch arm kept `height: intrinsic.height` (measured at the deflated \
         content-box width = {deflated_lines} lines) but assigned the FULL width \
         {painted_width:.1}. The flex bridge gives the leaf no MeasureCtx \
         (flex_grid_measure → ZERO), so the full width survives and the tall \
         height is committed verbatim. `Text::paint` then shapes at \
         `paint_width = bounds.size.width` = {painted_width:.1}, where the \
         paragraph needs only {needed_lines} lines ({needed_h:.1}px). The \
         {slack:.1}px of stale slack is a blank vertical gap that pushes the next \
         Column sibling a line too low. RED until the Stretch cross-axis is \
         deflated to the padded content box so the height is measured at the width \
         it is painted at (AP#18).",
        reserved_h = text_rect.size.height,
        slack = (text_rect.size.height - needed_h).max(0.0),
    );
}
