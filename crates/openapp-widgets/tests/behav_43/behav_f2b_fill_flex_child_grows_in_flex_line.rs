// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ CARD F2b — the PAYOFF behavioral witness for the reconciler flex    ║
//! ║ CONSOLIDATION: a `.fill()` flex CHILD grows to absorb its flex       ║
//! ║ line's free MAIN-axis extent while a plain sibling keeps intrinsic.  ║
//! ║                                                                     ║
//! ║ WHY these fixtures (not the card's literal `container().fill()`):    ║
//! ║ `container()` is a `FillContainer` contribution that ALREADY carries ║
//! ║ `flex_grow: 1.0`, so it grows in a flex line WITH OR WITHOUT         ║
//! ║ `.fill()` — a `container()` witness is vacuously GREEN at F2a-HEAD    ║
//! ║ and proves nothing. The RED-first contract the card BINDS ("at       ║
//! ║ F2a-HEAD the fields are unread → `.fill()` does nothing → child      ║
//! ║ stays intrinsic") REQUIRES a widget whose DEFAULT flex-grow is 0.    ║
//! ║ `FlexLeaf` is a measure-context leaf (the `Text`/`Button` content-   ║
//! ║ leaf contract): the reconciler's None-arm measure-leaf path stamps   ║
//! ║ `flex_grow 0` + `flex_shrink 1`, so at F2a-HEAD a `FlexLeaf` in a     ║
//! ║ flex line stays at its intrinsic MAIN extent. The F2b W1b flex       ║
//! ║ composition (shadow.rs ~2119) is what reads `layout_style().flex_    ║
//! ║ grow == Some(1.0)` and stamps `style.flex_grow = 1.0` — flipping      ║
//! ║ this witness GREEN.                                                   ║
//! ║                                                                     ║
//! ║ BAND-AID-IMMUNE: every observable is a SOLVED absolute `Rect` from    ║
//! ║ the production `WidgetBounds` sidecar (`bounds_for_test_support`) —   ║
//! ║ the very rects paint + hit-test consume. Each fixture is engineered   ║
//! ║ so the grown child's MAIN extent lands ≥ 300 px ABOVE its 40-px       ║
//! ║ intrinsic while the plain sibling stays PINNED at its intrinsic, so   ║
//! ║ a 0.5-px EPS window admits no real regression and the two arms of     ║
//! ║ each assertion cannot BOTH be satisfied by the HEAD (bug) geometry.   ║
//! ║                                                                     ║
//! ║ AP#18: reverting the W1b `if let Some(g) = ls.flex_grow { ... }`      ║
//! ║ stamp re-REDs both `*_grows_*` assertions (the grown child collapses  ║
//! ║ back to its 40-px intrinsic).                                         ║
//! ║                                                                     ║
//! ║ NO production edits from this file. DO NOT delete / `#[ignore]` /     ║
//! ║ weaken EPS / fixtures / assertions.                                  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widget --features __test-support \
//!   --test behav_f2b_fill_flex_child_grows_in_flex_line
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{column, row};

// ── Singleton worker (thread-affinity for the main-thread-pinned signals
//    runtime) — identical idiom to the sibling p66 min/max cov witness. ──

use openapp_widgets_testkit::on_main;

const EPS: f32 = 0.5;

/// A viewport whose MAIN extent leaves generous free space after the two
/// leaves' intrinsics, so a grown child is unmistakable.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// Intrinsic MAIN/CROSS extent of every leaf (both the fill child and the
/// plain sibling report the SAME small intrinsic). 40 on the flex-line MAIN
/// axis, 60 on the cross axis.
const LEAF_MAIN: f32 = 40.0;
const LEAF_CROSS: f32 = 60.0;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// A `Sizable` measure-context leaf — the fill CHILD. It reports a fixed
/// `w × h` intrinsic at any proposed width (the `Text`/`Button` content-leaf
/// contract), so the reconciler routes it through the None-arm measure-leaf
/// path (`flex_grow 0` + `flex_shrink 1` at HEAD). `.fill()` writes
/// `flex_grow: Some(1)` into its `Sizing`; ONLY the F2b W1b composition reads
/// it back and stamps `style.flex_grow = 1.0`.
struct FlexLeaf {
    sizing: LayoutStyle,
    w: f32,
    h: f32,
}

impl FlexLeaf {
    fn new(w: f32, h: f32) -> Self {
        Self {
            sizing: LayoutStyle::default(),
            w,
            h,
        }
    }
}

impl Renderable for FlexLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Sizable for FlexLeaf {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for FlexLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FlexLeaf"
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        Sizable::into_layout_style(self)
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// The plain SIBLING — a measure-context leaf with NO `Sizing` override, so it
/// NEVER grows (its `flex_grow` stays taffy's `0.0` default on both HEAD and
/// F2b). Its intrinsic MAIN extent is the control the grown child is measured
/// against.
struct PlainLeaf {
    w: f32,
    h: f32,
}

impl Renderable for PlainLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PlainLeaf"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn collect_descendants_preorder(rt: &Runtime, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = rt.arena().get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(rt, child_id, out);
    }
}

fn single_node_of_type(rt: &Runtime, root: WidgetId, type_name: &str) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(rt, root, &mut all_ids);
    let matches: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            rt.arena()
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "F2b fill witness — expected exactly one `{type_name}` node; found {n}. \
         (Precondition failure.)",
        n = matches.len(),
    );
    matches[0]
}

fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "F2b fill witness — node `{label}` (id {raw}) has NO entry in the \
             WidgetBounds sidecar after Runtime::layout(...). The connected solve \
             did not reach this widget (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

// ─────────────────────────────────────────────────────────────────────────
// (A) ROW — a `.fill()` child grows to absorb the row's free WIDTH.
// ─────────────────────────────────────────────────────────────────────────

/// A `row()` (root ⇒ pinned to the 600-px viewport width) with `gap(0)` and two
/// children:
///   * a `FlexLeaf(40×60).fill()` — the fill child, and
///   * a `PlainLeaf(40×60)` — the plain sibling.
///
/// The fill child must GROW to absorb the row's free main-axis width
/// (≈ 600 − 40 = 560) while the sibling keeps its 40-px intrinsic. At F2a-HEAD
/// (fields unread) the fill child stays at 40 → RED.
#[test]
fn fill_child_grows_to_absorb_row_free_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fill = FlexLeaf::new(LEAF_MAIN, LEAF_CROSS).fill();
            let sibling = PlainLeaf {
                w: LEAF_MAIN,
                h: LEAF_CROSS,
            };
            let mut rt = make_runtime(0xf2b01);
            let view = rt.scope_run(|| row().gap(0.0).child(fill).child(sibling));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let fill_id = single_node_of_type(&rt, root, "FlexLeaf");
            let sib_id = single_node_of_type(&rt, root, "PlainLeaf");
            let fill_rect = bounds_of(&rt, fill_id, "row-fill-child");
            let sib_rect = bounds_of(&rt, sib_id, "row-plain-sibling");

            // The fill child ABSORBED the free width — strictly, hugely above its
            // 40-px intrinsic (the whole free extent, ~560).
            assert!(
                fill_rect.size.width >= VIEW.width - LEAF_MAIN - EPS,
                "F2b ROW grow — the `.fill()` child must GROW to absorb the row's \
                 free main-axis width (≈ {expected}), NOT keep its {LEAF_MAIN}-px \
                 intrinsic. A measured ~{LEAF_MAIN} means the W1b flex_grow \
                 composition was dropped (the fields are unread). rect = {fill_rect:?}",
                expected = VIEW.width - LEAF_MAIN,
            );
            assert!(
                fill_rect.size.width > LEAF_MAIN + 300.0,
                "F2b ROW grow (non-vacuous) — the grown width ({w}) must be far \
                 above the {LEAF_MAIN}-px intrinsic. rect = {fill_rect:?}",
                w = fill_rect.size.width,
            );
            // The plain sibling did NOT grow — pinned at its intrinsic.
            assert!(
                (sib_rect.size.width - LEAF_MAIN).abs() <= EPS,
                "F2b ROW control — the plain sibling (no `.fill()`) must keep its \
                 {LEAF_MAIN}-px intrinsic width, NOT grow. A grown sibling means the \
                 flex composition leaked onto a node with no declared flex_grow. \
                 rect = {sib_rect:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (B) COLUMN — a `.fill()` child grows to absorb the column's free HEIGHT.
// ─────────────────────────────────────────────────────────────────────────

/// The block-axis twin: a `column()` (root ⇒ pinned to the 500-px viewport
/// height) with `gap(0)` and a `FlexLeaf.fill()` + a `PlainLeaf`. The fill
/// child must GROW to absorb the column's free HEIGHT (≈ 500 − 40 = 460) while
/// the sibling keeps its 40-px intrinsic. RED at F2a-HEAD.
#[test]
fn fill_child_grows_to_absorb_column_free_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fill = FlexLeaf::new(LEAF_CROSS, LEAF_MAIN).fill();
            let sibling = PlainLeaf {
                w: LEAF_CROSS,
                h: LEAF_MAIN,
            };
            let mut rt = make_runtime(0xf2b02);
            let view = rt.scope_run(|| column().gap(0.0).child(fill).child(sibling));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let fill_id = single_node_of_type(&rt, root, "FlexLeaf");
            let sib_id = single_node_of_type(&rt, root, "PlainLeaf");
            let fill_rect = bounds_of(&rt, fill_id, "col-fill-child");
            let sib_rect = bounds_of(&rt, sib_id, "col-plain-sibling");

            assert!(
                fill_rect.size.height >= VIEW.height - LEAF_MAIN - EPS,
                "F2b COLUMN grow — the `.fill()` child must GROW to absorb the \
                 column's free main-axis height (≈ {expected}), NOT keep its \
                 {LEAF_MAIN}-px intrinsic. A measured ~{LEAF_MAIN} means the W1b \
                 flex_grow composition was dropped. rect = {fill_rect:?}",
                expected = VIEW.height - LEAF_MAIN,
            );
            assert!(
                fill_rect.size.height > LEAF_MAIN + 300.0,
                "F2b COLUMN grow (non-vacuous) — the grown height ({h}) must be far \
                 above the {LEAF_MAIN}-px intrinsic. rect = {fill_rect:?}",
                h = fill_rect.size.height,
            );
            assert!(
                (sib_rect.size.height - LEAF_MAIN).abs() <= EPS,
                "F2b COLUMN control — the plain sibling (no `.fill()`) must keep its \
                 {LEAF_MAIN}-px intrinsic height, NOT grow. rect = {sib_rect:?}",
            );
        });
    });
}
