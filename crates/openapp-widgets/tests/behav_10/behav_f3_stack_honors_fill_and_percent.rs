//! CARD F3 — `Stack` HONORS a child's declared fill / `Percent(1.0)` instead of
//! forcing every child to its intrinsic solved size.
//!
//! # What this pins (the fill-vs-intrinsic PER-CHILD placement contract)
//!
//! `Stack::structural_placement(own_solved_size, solved_children)` is the
//! driver-independent post-solve hook the connected-tree layout pass calls with
//! the Stack's own SOLVED box + each child's SOLVED intrinsic size. Before F3 it
//! placed EVERY child at its intrinsic solved size, aligned by the single
//! `self.align` — so a child that declared `.fill()` (or `Percent(1.0)`)
//! COLLAPSED to its intrinsic size instead of filling the box (the G11
//! "fill child + floating corner overlay" composition was impossible).
//!
//! F3 decides fill-vs-intrinsic PER CHILD PER AXIS from its DECLARED sizing:
//!   * the axis-less `.fill()` (`flex_grow > 0` OR `align_self Stretch`) fills
//!     BOTH axes; a per-axis `Percent(1.0)` fills its OWN axis only — each
//!     filled axis spans the box inset by the child's `.margin()`;
//!   * an intrinsic axis keeps the child's solved size, aligned by `self.align`
//!     WITHIN the margin-inset box — so a margin is an inset from whichever
//!     edge the alignment anchors (a BottomRight toggle floats INSIDE the
//!     corner, never past the box edge).
//!
//! # Why these are band-aid-immune
//!
//! Each test REGISTERS a real `Stack` through the production
//! `WidgetArena::insert_dyn` path (which runs `Stack::register_children`, the
//! ONLY place the per-child declared sizing is captured), then calls the REAL
//! `Widget::structural_placement` hook — the exact method the connected-solve
//! pass calls in `ShadowTree::solve` — with the container's solved box + the
//! children's solved intrinsic sizes. The observable is the returned
//! `StructuralChildPlacement.rect` per child, keyed by the child's REAL arena id.
//! A placement that ignores the declared fill (stamps the intrinsic rect) re-REDs
//! test #1/#2; a placement that stops honoring `self.align` for a plain child
//! re-REDs test #3.
//!
//! # AP#18 revert-replay (verified by the maker)
//!
//! Reverting the F3 fill branch in `Stack::structural_placement` (place a fill
//! child at its intrinsic solved size again) re-REDs `fill_child_fills_box` and
//! `percent_full_child_fills_box`; the regression test stays green (it declares
//! no fill), proving the fill path is the sole behavioral delta.
//!
//! # F3-fix arms (per-axis fill + alignment-aware margin)
//!
//! Two further tests pin the F3-fix semantics (both RED at the original F3
//! commit `33f078130`, confirmed by scratch repro before the fix):
//!   * `bottom_right_margin_toggle_floats_inset_inside_box` — a
//!     `.align(BottomRight)` + `.margin(12)` toggle is inset 12px INSIDE the
//!     corner (the pre-fix `+left/+top` translate pushed it 12px PAST the box
//!     edge);
//!   * `percent_width_only_banner_keeps_intrinsic_height` — a width-only
//!     `Percent(1.0)` child fills the width but keeps its intrinsic height
//!     (the pre-fix all-or-nothing fill snapped it to the full box height).
//!
//! Run (single named target only — the whole-crate suite carries a spec-RED
//! backlog):
//!
//! ```text
//! cargo nextest run -p openapp-widgets --test behav_f3_stack_honors_fill_and_percent
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Dimension, LayoutStyle, PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{stack, Stack};

// ── `on_main` single-worker serializer (canonical crate template): the
//    `openapp-signals` runtime is main-thread-pinned, so every body runs on ONE
//    worker thread (task_7cb0d392 flake shield). ──────────────────────────────

use openapp_widgets_testkit::on_main;

// ── A Sizable test leaf that DECLARES an intrinsic size (via IntrinsicLeaf) and
//    carries a `Sizing` so `.fill()` / `.width()` / `.margin()` write real
//    declared LayoutStyle the Stack reads at register time. ────────────────────
struct DeclLeaf {
    sizing: LayoutStyle,
    w: f32,
    h: f32,
}
impl DeclLeaf {
    fn new(w: f32, h: f32) -> Self {
        Self {
            sizing: LayoutStyle::default(),
            w,
            h,
        }
    }
    /// Inherent margin builder (mirrors Container/Row/Column — `.margin()` is NOT
    /// a `Sizable` trait method) so the toggle can declare its float inset.
    fn margin(mut self, m: Insets) -> Self {
        self.sizing.margin = Some(m.into());
        self
    }
}
impl Renderable for DeclLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Sizable for DeclLeaf {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for DeclLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> LayoutStyle {
        Sizable::into_layout_style(self)
    }
    fn type_name(&self) -> &'static str {
        "DeclLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

// The Stack's own SOLVED box (non-square so an x/y swap surfaces).
const BOX: Size = Size {
    width: 120.0,
    height: 90.0,
};
// The fill child's (small, DISTINCT-from-box) intrinsic solved size.
const FILL_INTRINSIC: Size = Size {
    width: 24.0,
    height: 18.0,
};
// The floating toggle's intrinsic solved size + its float inset.
const TOGGLE_INTRINSIC: Size = Size {
    width: 16.0,
    height: 16.0,
};
const TOGGLE_MARGIN: f32 = 12.0;

/// Register the Stack `build` produces as a fresh arena root (running
/// `Stack::register_children`), then call the REAL `structural_placement` hook
/// with `BOX` + the supplied per-child solved intrinsic sizes (paired to the
/// children in `Widget::children` declaration order). Returns the per-child
/// placement rects in that order.
///
/// `build` runs INSIDE the worker so the (non-`Send`) `Stack` is never sent
/// across threads (mirrors the p61 witness harness).
fn placement_rects<F>(
    build: F,
    intrinsics: &[Size],
) -> Vec<(
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Local>,
)>
where
    F: FnOnce() -> Stack + Send + 'static,
{
    let intrinsics = intrinsics.to_vec();
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(311).unwrap()));
            let s = runtime.scope_run(build);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(s));

            let arena_ref = runtime.arena();
            let stack_w = arena_ref.get(root_id).expect("stack root present in arena");

            let mut child_ids: Vec<WidgetId> = Vec::new();
            stack_w.children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                intrinsics.len(),
                "test wiring: child count must match supplied intrinsics"
            );

            let solved_children: Vec<openapp_widget::SolvedChild> = child_ids
                .iter()
                .copied()
                .zip(intrinsics.iter().copied())
                .map(|(id, size)| {
                    openapp_widget::SolvedChild::new(
                        id,
                        size,
                        arena_ref
                            .get(id)
                            .unwrap()
                            .layout_style_resolved(&openapp_style::ComputedStyle::root_default()),
                    )
                })
                .collect();

            let placement = stack_w
                .structural_placement(
                    openapp_geo::LayoutDirection::Ltr,
                    &openapp_style::ComputedStyle::root_default(),
                    BOX,
                    &solved_children,
                )
                .expect("a Stack with children must return a structural placement");

            // Return each child's placed rect in declaration order.
            child_ids
                .iter()
                .map(|id| {
                    let rect = placement
                        .children
                        .iter()
                        .find(|c| c.id == *id)
                        .map(|c| c.rect)
                        .expect("every child must have a placement entry");
                    (*id, rect)
                })
                .collect()
        })
    })
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}
fn rect_approx<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    approx(a.origin.x, b.origin.x)
        && approx(a.origin.y, b.origin.y)
        && approx(a.size.width, b.size.width)
        && approx(a.size.height, b.size.height)
}

/// (a) G11 composition — a `.fill()` editor FILLS the box; a `.margin(12)` toggle
/// floats at the box top-left inset by 12px at its intrinsic size. RED before F3
/// (the fill editor collapses to its 24×18 intrinsic rect).
#[test]
fn fill_child_fills_box_and_margin_toggle_floats_top_left() {
    let rects = placement_rects(
        || {
            stack()
                .align(Alignment::TopLeft)
                .child(DeclLeaf::new(FILL_INTRINSIC.width, FILL_INTRINSIC.height).fill())
                .child(
                    DeclLeaf::new(TOGGLE_INTRINSIC.width, TOGGLE_INTRINSIC.height)
                        .margin(Insets::uniform(TOGGLE_MARGIN)),
                )
        },
        &[FILL_INTRINSIC, TOGGLE_INTRINSIC],
    );

    let editor = rects[0].1;
    let toggle = rects[1].1;

    // The fill editor's placement rect == the full box.
    let want_editor = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: BOX,
    };
    assert!(
        rect_approx(editor, want_editor),
        "F3: a child that declared .fill() must be placed at the FULL box \
         ({want_editor:?}), got {editor:?}. An intrinsic-sized rect ({:?}) means \
         Stack::structural_placement is still forcing the child to its solved \
         intrinsic size instead of honoring the declared fill.",
        FILL_INTRINSIC
    );

    // The floating toggle: TopLeft align + 12px margin, at its intrinsic size.
    let want_toggle = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(TOGGLE_MARGIN, TOGGLE_MARGIN),
        size: TOGGLE_INTRINSIC,
    };
    assert!(
        rect_approx(toggle, want_toggle),
        "F3: the non-fill toggle must float at top-left + 12px margin inset at its \
         intrinsic {TOGGLE_INTRINSIC:?} size ({want_toggle:?}), got {toggle:?}."
    );
}

/// (a′) `Percent(1.0)` width/height ALSO fills the box (the card's second
/// collapse: "Percent(1.0) never resolves"). RED before F3.
#[test]
fn percent_full_child_fills_box() {
    let rects = placement_rects(
        || {
            stack().align(Alignment::TopLeft).child(
                DeclLeaf::new(FILL_INTRINSIC.width, FILL_INTRINSIC.height)
                    .width(Dimension::Percent(1.0))
                    .height(Dimension::Percent(1.0)),
            )
        },
        &[FILL_INTRINSIC],
    );

    let child = rects[0].1;
    let want = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: BOX,
    };
    assert!(
        rect_approx(child, want),
        "F3: a child that declared width/height Percent(1.0) must resolve to the \
         FULL box ({want:?}), got {child:?}."
    );
}

/// (b) REGRESSION — a plain `stack().child(a).child(b)` with NO fill declaration
/// keeps BOTH children at their intrinsic solved size, centered by the default
/// `Alignment::Center`. Must stay GREEN across F3 (byte-identical to HEAD).
#[test]
fn plain_children_stay_intrinsic_and_centered() {
    let a = Size {
        width: 40.0,
        height: 40.0,
    };
    let b = Size {
        width: 20.0,
        height: 20.0,
    };
    let rects = placement_rects(
        move || {
            stack()
                .child(DeclLeaf::new(a.width, a.height))
                .child(DeclLeaf::new(b.width, b.height))
        },
        &[a, b],
    );

    // Default align = Center: each child's intrinsic-sized rect is centered in
    // the shared box (origin = (box - child) / 2), keeping its intrinsic size.
    let want_a = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            (BOX.width - a.width) / 2.0,
            (BOX.height - a.height) / 2.0,
        ),
        size: a,
    };
    let want_b = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            (BOX.width - b.width) / 2.0,
            (BOX.height - b.height) / 2.0,
        ),
        size: b,
    };
    assert!(
        rect_approx(rects[0].1, want_a),
        "F3 regression: plain child #0 must stay intrinsic + centered ({want_a:?}), \
         got {:?}",
        rects[0].1
    );
    assert!(
        rect_approx(rects[1].1, want_b),
        "F3 regression: plain child #1 must stay intrinsic + centered ({want_b:?}), \
         got {:?}",
        rects[1].1
    );
}

/// (c) F3-fix — margin is an INSET from the alignment-anchored edge: a
/// `.align(BottomRight)` + `.margin(12)` toggle floats 12px INSIDE the
/// bottom-right corner. RED at the original F3 commit (`33f078130`): the
/// unconditional `+left/+top` translate placed it at (116, 86) — 12px PAST the
/// 120×90 box edge.
#[test]
fn bottom_right_margin_toggle_floats_inset_inside_box() {
    let rects = placement_rects(
        || {
            stack().align(Alignment::BottomRight).child(
                DeclLeaf::new(TOGGLE_INTRINSIC.width, TOGGLE_INTRINSIC.height)
                    .margin(Insets::uniform(TOGGLE_MARGIN)),
            )
        },
        &[TOGGLE_INTRINSIC],
    );

    let toggle = rects[0].1;
    let want = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            BOX.width - TOGGLE_MARGIN - TOGGLE_INTRINSIC.width,
            BOX.height - TOGGLE_MARGIN - TOGGLE_INTRINSIC.height,
        ),
        size: TOGGLE_INTRINSIC,
    };
    assert!(
        rect_approx(toggle, want),
        "F3 fix: a BottomRight-aligned toggle with .margin(12) must float 12px \
         INSIDE the corner ({want:?}), got {toggle:?}. An origin past \
         ({x}, {y}) means the margin was applied as a raw +left/+top translate \
         (pushing an End-anchored child OUT of the box) instead of an inset \
         resolved within the margin-inset box.",
        x = BOX.width - TOGGLE_INTRINSIC.width,
        y = BOX.height - TOGGLE_INTRINSIC.height,
    );
}

/// (d) F3-fix — PER-AXIS fill: a width-only `Percent(1.0)` child (a
/// "full-width banner") fills the box WIDTH but keeps its intrinsic HEIGHT,
/// aligned by `self.align` on the intrinsic axis. RED at the original F3
/// commit (`33f078130`): the all-or-nothing fill branch snapped the banner to
/// the full box on BOTH axes (height 18 → 90).
#[test]
fn percent_width_only_banner_keeps_intrinsic_height() {
    let rects = placement_rects(
        || {
            stack().align(Alignment::TopLeft).child(
                DeclLeaf::new(FILL_INTRINSIC.width, FILL_INTRINSIC.height)
                    .width(Dimension::Percent(1.0)),
            )
        },
        &[FILL_INTRINSIC],
    );

    let banner = rects[0].1;
    let want = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BOX.width,
            height: FILL_INTRINSIC.height,
        },
    };
    assert!(
        rect_approx(banner, want),
        "F3 fix: a width-only Percent(1.0) banner must fill the WIDTH but keep \
         its intrinsic {h}-px height ({want:?}), got {banner:?}. A full-box \
         height means the fill decision is still all-or-nothing instead of \
         per-axis.",
        h = FILL_INTRINSIC.height,
    );
}
