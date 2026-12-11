//! BEHAVIORAL witness — **sizing-ssot-43, the inert-family-stretch rule**,
//! observed on COMMITTED absolute rects through the production connected solve.
//!
//! A non-root fill-family node (`Container`, `ScrollArea`) is stamped
//! `align_self: Stretch` so an auto-cross-size child cross-FILLS its flex
//! parent. When the child DECLARES a definite cross extent, stretch can do no
//! work — pre-43 the stamp survived anyway and (per the CSS degenerate rule)
//! pinned the child to flex-START, silently defeating the parent's declared
//! `align_items: Center`/`End`. The discovery case was the Sonata top-bar
//! divider: a `container().width(1).height(20)` in a `.align(Center)` row
//! glued to the bar's top edge, reading as a phantom title-bar accessory in
//! every framedump.
//!
//! Post-43 the ONE composition point (`resolve_child_sizing`) drops the
//! FAMILY-default `Stretch` when the node declares a definite (`Px`/`Percent`)
//! extent on the parent's cross axis — the child then inherits the parent's
//! `align_items`, exactly like a CSS `align-self: auto` definite-size item.
//! Parents that declare no `align` are byte-identical (their child-facing
//! default is `Stretch`, which degenerates to the same flex-start), and the
//! cross-fill LAW for auto-cross-size children is untouched (arm (b); the full
//! three-way law lives in `behav_container_align_self_vs_parent_align_items`).
//!
//! The band-aid-immune observable is each child's COMMITTED absolute `Rect`
//! from the runtime's `bounds_for_test_support()` sidecar AFTER the genuine
//! production connected solve — the very rects the runtime paints from and
//! hit-tests against.
//!
//! # Fixture A — `column().width(600).align(Center)`, five children
//!
//! | child                                                  | committed x | committed w |
//! |--------------------------------------------------------|-------------|-------------|
//! | (a) `container().flex_grow(0).width(120).height(20)`   | **240**     | 120         |
//! | (b) `container().flex_grow(0)` (auto cross, leaf child) | 0           | 600         |
//! | (c) as (a) + `.align_self(SelfAlign::Stretch)`          | 0           | 120         |
//! | (d) `scroll_area(leaf).flex_grow(0).width(120).height(40)` | **240**  | 120         |
//! | (e) `container().flex_grow(0).min_width(120)`           | 0           | 600         |
//!
//! (a)/(d) are THE RULE (Container / ScrollViewport arms); (b) pins the intact
//! cross-fill law; (c) pins that a DECLARED Stretch is never stripped (an
//! author choice keeps the CSS degenerate start); (e) pins that a min-only
//! clamp keeps the family stretch (stretch still does real work there).
//!
//! # Fixture B — `row().align(End)` at the 600×200 window root
//!
//! `container().flex_grow(0).width(30).height(40)` must commit y = 160
//! (bottom-aligned), not y = 0 — the other physical axis and a non-Center
//! parent alignment.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_inert_family_stretch_defers_to_parent_align
//! ```

#![forbid(unsafe_code)]
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{PaintCtx, Renderable, Runtime, SelfAlign, Sizable, Widget};
use openapp_widgets::{column, container, row, scroll_area};

// ── `on_main` single-worker serializer (canonical crate template). ───────────

use openapp_widgets_testkit::on_main;

// ── A fixed-size intrinsic leaf (content for the auto-cross-size arms). ──────

const LEAF_W: f32 = 20.0;
const LEAF_H: f32 = 20.0;

struct FixedLeaf;
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(0x00_C0_40_FF)));
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: LEAF_W,
            height: LEAF_H,
        }))
    }
}

// ── Fixture geometry. ────────────────────────────────────────────────────────

const COL_W: f32 = 600.0;
const VIEW: Size = Size {
    width: 600.0,
    height: 200.0,
};
const DECL_W: f32 = 120.0;
/// Where the parent's `Center` places a 120-wide child in the 600 column.
const CENTER_X: f32 = (COL_W - DECL_W) / 2.0; // 240
/// Every fixture value is even-integral; the rule under test diverges by
/// 240 px / 480 px on these fixtures, so a 0.5 px window admits no real
/// regression.
const EPS: f32 = 0.5;

/// Mount fixture A as the connected-tree root, drive the production
/// `Runtime::layout`, and return the five children's committed rects in
/// declaration order.
fn fixture_a_rects() -> [openapp_geo::space::Rect<openapp_geo::space::Committed>; 5] {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0xA1_4301).expect("non-zero window seed"),
        ));
        let col = rt.scope_run(|| {
            column()
                .width(Dimension::Px(COL_W))
                .align(AlignItems::Center)
                // (a) THE RULE — definite cross extent, no declared align_self:
                // the inert family Stretch drops; the parent's Center governs.
                .child(
                    container()
                        .flex_grow(0.0)
                        .width(Dimension::Px(DECL_W))
                        .height(Dimension::Px(20.0)),
                )
                // (b) LAW CONTROL — auto cross size: family Stretch is REAL and
                // must keep cross-filling (the pre-existing law witness's arm).
                .child(container().flex_grow(0.0).body(FixedLeaf))
                // (c) DECLARED Stretch — never stripped, even where degenerate.
                .child(
                    container()
                        .flex_grow(0.0)
                        .width(Dimension::Px(DECL_W))
                        .height(Dimension::Px(20.0))
                        .align_self(SelfAlign::Stretch),
                )
                // (d) THE RULE on the ScrollViewport arm (overlay-suppressed —
                // its own resolve route must apply the same drop).
                .child(
                    scroll_area(FixedLeaf)
                        .flex_grow(0.0)
                        .width(Dimension::Px(DECL_W))
                        .height(Dimension::Px(40.0)),
                )
                // (e) MIN-ONLY clamp — stretch still does real work; kept.
                .child(container().flex_grow(0.0).min_width(Dimension::Px(DECL_W)))
        });

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(col));
        rt.set_root(root_id);
        rt.layout(VIEW);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("column root present in arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            5,
            "the fixture Column must register exactly FIVE children, got {}",
            child_ids.len()
        );

        let bounds = rt.bounds_for_test_support();
        let rect_of = |id: WidgetId| {
            bounds
                .get(id)
                .expect("every child must have a committed bounds entry after Runtime::layout")
        };
        [
            rect_of(child_ids[0]),
            rect_of(child_ids[1]),
            rect_of(child_ids[2]),
            rect_of(child_ids[3]),
            rect_of(child_ids[4]),
        ]
    })
}

fn a_rects() -> [openapp_geo::space::Rect<openapp_geo::space::Committed>; 5] {
    on_main(fixture_a_rects)
}

// ── Fixture A arms. ──────────────────────────────────────────────────────────

#[test]
fn definite_cross_container_centers_under_parent_center() {
    let r = a_rects()[0];
    assert!(
        (r.origin.x - CENTER_X).abs() <= EPS && (r.size.width - DECL_W).abs() <= EPS,
        "sizing-ssot-43 (Container/W1b route): a container declaring a definite \
         cross extent carries an INERT family `Stretch` — the resolver must \
         drop it so the parent's `align_items: Center` places the declared \
         {DECL_W}px box at x={CENTER_X}. Got x={} w={} (x=0 means the stamp \
         still degenerates to flex-start — the Sonata-divider bug class).",
        r.origin.x,
        r.size.width
    );
}

#[test]
fn auto_cross_container_still_cross_fills() {
    let r = a_rects()[1];
    assert!(
        r.origin.x.abs() <= EPS && (r.size.width - COL_W).abs() <= EPS,
        "LAW CONTROL: with an AUTO cross size the family `Stretch` is REAL and \
         must keep cross-filling the {COL_W}px column (x=0) — the 43 rule must \
         not weaken the cross-fill law (P4.15.18-d #22(a); \
         `seam_input_scroll_inside_container`). Got x={} w={}.",
        r.origin.x,
        r.size.width
    );
}

#[test]
fn declared_stretch_keeps_css_degenerate_start() {
    let r = a_rects()[2];
    assert!(
        r.origin.x.abs() <= EPS && (r.size.width - DECL_W).abs() <= EPS,
        "DECLARED `.align_self(Stretch)` is an author choice — it survives the \
         43 rule and (per the standard CSS degenerate) pins the definite-size \
         box to flex-start x=0. Got x={} w={} (a centered result means the \
         rule stripped a DECLARATION, which it must never do).",
        r.origin.x,
        r.size.width
    );
}

#[test]
fn definite_cross_scroll_area_centers_under_parent_center() {
    let r = a_rects()[3];
    assert!(
        (r.origin.x - CENTER_X).abs() <= EPS && (r.size.width - DECL_W).abs() <= EPS,
        "sizing-ssot-43 (ScrollViewport arm — overlay-suppressed, own resolve \
         route): a sized `scroll_area` under a Center parent must center at \
         x={CENTER_X} exactly like the container in arm (a). Got x={} w={}.",
        r.origin.x,
        r.size.width
    );
}

#[test]
fn min_only_cross_clamp_keeps_family_stretch() {
    let r = a_rects()[4];
    assert!(
        r.origin.x.abs() <= EPS && (r.size.width - COL_W).abs() <= EPS,
        "MIN-ONLY cross clamp: stretch still does real work (stretched then \
         floored), so the family `Stretch` must survive and cross-fill the \
         {COL_W}px column. Got x={} w={}.",
        r.origin.x,
        r.size.width
    );
}

// ── Fixture B — the other physical axis + `End`. ─────────────────────────────

const B_DECL_H: f32 = 40.0;
/// Where `align_items: End` places a 40-tall child in the 200-tall row.
const END_Y: f32 = VIEW.height - B_DECL_H; // 160

fn fixture_b_rect() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0xA1_4302).expect("non-zero window seed"),
        ));
        let r = rt.scope_run(|| {
            row().align(AlignItems::End).child(
                container()
                    .flex_grow(0.0)
                    .width(Dimension::Px(30.0))
                    .height(Dimension::Px(B_DECL_H)),
            )
        });

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(r));
        rt.set_root(root_id);
        rt.layout(VIEW);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("row root present in arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            1,
            "the fixture Row must register ONE child"
        );

        rt.bounds_for_test_support()
            .get(child_ids[0])
            .expect("the child must have a committed bounds entry")
    })
}

#[test]
fn definite_cross_container_bottom_aligns_under_parent_end() {
    let r = on_main(fixture_b_rect);
    assert!(
        (r.origin.y - END_Y).abs() <= EPS && (r.size.height - B_DECL_H).abs() <= EPS,
        "sizing-ssot-43 (Row parent, `align_items: End`): the {B_DECL_H}px-tall \
         definite-cross container must bottom-align at y={END_Y} in the \
         {}px-tall row. Got y={} h={} (y=0 means the inert stamp still \
         defeats the parent's End).",
        VIEW.height,
        r.origin.y,
        r.size.height
    );
}
