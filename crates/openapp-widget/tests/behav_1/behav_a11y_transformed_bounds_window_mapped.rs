//! a11y-airtight (T-4) — AX bounds fold the ancestor `Widget::transform()`
//! tree, not just enclosing scroll offsets.
//!
//! # What this pins (ledger P2 — ax-bounds-window-mapping)
//!
//! Paint/hit-test map a widget's OFFSET-FREE committed rect to window space
//! through the FULL ROOT→NODE paint transform `M`
//! (`hit_test::accumulated_paint_transform_for` + `map_rect_aabb`), lifted from
//! the scroll-only `−off` translate when the transform tree replaced the v0.1
//! forbid (ca7fe95dd). The AX `bounds_of` closures were NEVER updated: they
//! folded ONLY `accumulated_scroll_offset_for` + `accumulated_sticky_pin_for`
//! (pure translation), so inside a rotated/scaled subtree (e.g. a
//! `reorderable_column` drag animation) the published `accesskit::Node.bounds`
//! reported the UNTRANSFORMED committed frame — VoiceOver's cursor box and its
//! geometric hit-test landed off-target.
//!
//! The fix routes both `bounds_of` closures (and the inbound `Action::Click`
//! press-synthesis) through the shared `ax_window_rect` SSOT, which folds the
//! same four-corner AABB transform paint/hit use.
//!
//! ## Arms
//!
//!   * ARM 1 (helper oracle) — `ax_window_rect` on a synthetic arena with a
//!     rotate·scale ancestor equals the INDEPENDENTLY `Affine`-computed
//!     four-corner AABB of `E · leaf_rect`, and DIFFERS from the leaf's
//!     unmapped rect (non-vacuity: the transform is actually folded).
//!   * ARM 2 (published bounds, end-to-end) — the SAME synthetic tree driven
//!     through the REAL `publish_full_ax_tree`: the leaf's published
//!     `accesskit::Node.bounds` equals the AABB oracle (scale == 1 in the bare
//!     runtime). This is the observable VoiceOver consumes.
//!
//! The scroll half is pinned by
//! `openapp-widgets/tests/behav_a11y_scrolled_bounds_window_mapped.rs`; the
//! transform arm lives HERE because a genuine (non-translation) scale/rotate
//! ancestor needs the synthetic `XformNode` fixture + the bounds seam, both
//! reachable only from this crate (no production widget exposes a rotate/scale
//! `transform()` — `reorderable_column` only translates, which is
//! byte-identical under either mapping).
//!
//! ## AP#18 revert-replay
//!
//! Restoring either `bounds_of` closure to the scroll-only `origin − off`
//! mapping re-REDs ARM 2 (the published frame collapses back to the unmapped
//! `leaf_rect`); reverting `ax_window_rect`'s transform arm to the additive
//! path re-REDs ARM 1. Both stay GREEN for every transform-free tree (the
//! fast-path fold is byte-identical).
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Affine, Point, Rect, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_widget::test_support::{ax_window_rect, WidgetBounds};
use openapp_widget::{
    AccessibilityNode, AxRole, PaintCtx, Renderable, Runtime, Widget, WidgetArena,
};

// ── Singleton main-thread worker (the signals runtime + Runtime are
//    main-thread-pinned). Identical scaffolding to
//    `seam_transform_paint_hit_consistency.rs`. ──────────────────────────

use openapp_test_worker::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

// ── Synthetic fixtures (mirror `seam_transform_paint_hit_consistency`). ──

/// A childless AX-publishing leaf (a Button node — its published bounds are
/// the observable).
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("Deep".to_string())))
    }
}

/// A transparent transform-carrying container: `transform()` returns `T`
/// (applied to its child for painting), publishes NO AX node (the leaf floats
/// up through it). The production analog is any widget folding a non-identity
/// `transform()`.
struct XformNode {
    child: WidgetId,
    t: Affine,
}
impl Renderable for XformNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for XformNode {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "XformNode"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.child);
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_t = self.t;
            openapp_widget::MappingValue::computed(move |_bounds| input_t)
        })
    }
}

/// The transparent root container.
struct Container {
    child: WidgetId,
}
impl Renderable for Container {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Container {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Container"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.child);
    }
}

/// `E = translate(o) · T · translate(−o)` — the effective per-node child
/// transform, anchored at the transform carrier's own committed origin `o`.
/// Built purely from the `Affine` API so the oracle carries no baked matrix.
fn effective(o: openapp_geo::space::Point<openapp_geo::space::Committed>, t: Affine) -> Affine {
    Affine::translate(o.x, o.y)
        .compose(t)
        .compose(Affine::translate(-o.x, -o.y))
}

/// A rotate-then-scale `T` (scale FIRST, rotate SECOND — `compose` is
/// "A after B"). Non-singular for non-zero scales, so `E` inverts and the
/// corners diverge from any axis-aligned mapping.
fn rotate_scale(radians: f32, sx: f32, sy: f32) -> Affine {
    Affine::rotate(radians).compose(Affine::scale(sx, sy))
}

/// Independent four-corner AABB oracle: the window-space bounding box of
/// `m · r`, computed by hand from the `Affine` corner maps (NOT a call to the
/// production `map_rect_aabb`, so a bug there would be caught).
fn aabb_oracle(m: Affine, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> Rect {
    // Independent expected Committed -> Window map. Keep the affine multiply
    // and addition grouping; no production mapping helper or marker retag.
    let [a, b, c, d, e, f] = m.as_array();
    let map = |p: openapp_geo::space::Point<openapp_geo::space::Committed>| -> Point {
        openapp_geo::space::Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    };
    let corners = [
        map(r.origin),
        map(openapp_geo::space::Point::new(
            r.origin.x + r.size.width,
            r.origin.y,
        )),
        map(openapp_geo::space::Point::new(
            r.origin.x,
            r.origin.y + r.size.height,
        )),
        map(openapp_geo::space::Point::new(
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        )),
    ];
    let mut min = corners[0];
    let mut max = corners[0];
    for p in &corners[1..] {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    openapp_geo::space::Rect {
        origin: min,
        size: Size {
            width: max.x - min.x,
            height: max.y - min.y,
        },
    }
}

const LEAF_RECT: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(160.0, 160.0),
        size: Size {
            width: 80.0,
            height: 80.0,
        },
    };
const NODE_RECT: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(40.0, 40.0),
        size: Size {
            width: 320.0,
            height: 320.0,
        },
    };
const ROOT_RECT: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 400.0,
            height: 400.0,
        },
    };

/// ARM 1 — the `ax_window_rect` SSOT folds the ancestor transform.
#[test]
fn ax_window_rect_folds_ancestor_transform_aabb() {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    let (leaf_id, _hl) = arena.insert(Box::new(Leaf));
    bounds.insert(leaf_id, LEAF_RECT);

    let t = rotate_scale(0.4, 1.3, 0.8);
    let (node_id, _hn) = arena.insert(Box::new(XformNode { child: leaf_id, t }));
    bounds.insert(node_id, NODE_RECT);

    let (_root_id, _hr) = arena.insert(Box::new(Container { child: node_id }));

    // Oracle: E anchored at the node's committed origin, AABB of E·leaf_rect.
    let e = effective(NODE_RECT.origin, t);
    let expected = aabb_oracle(e, LEAF_RECT);

    let got = ax_window_rect(&arena, &bounds, leaf_id).expect("leaf has committed bounds");

    assert!(
        (got.origin.x - expected.origin.x).abs() < 1e-3
            && (got.origin.y - expected.origin.y).abs() < 1e-3
            && (got.size.width - expected.size.width).abs() < 1e-3
            && (got.size.height - expected.size.height).abs() < 1e-3,
        "ax_window_rect must fold the ancestor transform as the four-corner AABB \
         of E·leaf_rect: expected {expected:?}, got {got:?}. RED (scroll-only \
         additive map): the leaf's rect is returned UNMAPPED ({LEAF_RECT:?}).",
    );

    // Non-vacuity: the rotate·scale actually moves the rect off its unmapped
    // frame (else the arm could pass under the buggy additive mapping).
    let moved = (got.origin.x - LEAF_RECT.origin.x).abs() > 1.0
        || (got.origin.y - LEAF_RECT.origin.y).abs() > 1.0
        || (got.size.width - LEAF_RECT.size.width).abs() > 1.0
        || (got.size.height - LEAF_RECT.size.height).abs() > 1.0;
    assert!(
        moved,
        "NON-VACUITY: the rotate·scale ancestor must move the mapped rect off \
         the unmapped leaf_rect {LEAF_RECT:?} — got {got:?}"
    );
}

/// ARM 2 — the PUBLISHED `accesskit::Node.bounds` (what VoiceOver consumes)
/// is the transform-mapped AABB, driven end-to-end through the real
/// `publish_full_ax_tree`.
#[test]
fn published_ax_bounds_fold_ancestor_transform() {
    let (published, expected) = on_main(|| {
        let mut runtime = Runtime::new(wid(4711));

        // Build the synthetic tree bottom-up so `insert` records the parent
        // links (`accumulated_paint_transform_for` walks parent_of upward).
        let t = rotate_scale(0.4, 1.3, 0.8);
        let (leaf_id, _hl) = runtime.arena_mut().insert(Box::new(Leaf));
        let (node_id, _hn) = runtime
            .arena_mut()
            .insert(Box::new(XformNode { child: leaf_id, t }));
        let (root_id, _hr) = runtime
            .arena_mut()
            .insert(Box::new(Container { child: node_id }));
        runtime.set_root(root_id);

        // Seed committed geometry (offset-free identity-frame rects).
        runtime.seed_committed_bounds_for_test_support(leaf_id, LEAF_RECT);
        runtime.seed_committed_bounds_for_test_support(node_id, NODE_RECT);
        runtime.seed_committed_bounds_for_test_support(root_id, ROOT_RECT);

        let update = runtime.publish_full_ax_tree().into_accesskit();
        let node_bounds = update
            .nodes
            .iter()
            .find(|(nid, _)| *nid == accesskit::NodeId(leaf_id.raw().get()))
            .and_then(|(_, n)| n.bounds())
            .expect("the leaf publishes with bounds");

        let e = effective(NODE_RECT.origin, t);
        let expected = aabb_oracle(e, LEAF_RECT); // scale == 1 in the bare runtime
        (node_bounds, expected)
    });

    assert!(
        (published.x0 - expected.origin.x as f64).abs() < 1e-2
            && (published.y0 - expected.origin.y as f64).abs() < 1e-2
            && (published.x1 - (expected.origin.x + expected.size.width) as f64).abs() < 1e-2
            && (published.y1 - (expected.origin.y + expected.size.height) as f64).abs() < 1e-2,
        "the PUBLISHED accesskit bounds must be the transform-mapped AABB \
         (x0={},y0={},x1={},y1={}) — got {published:?}. RED (scroll-only \
         `bounds_of`): the published frame is the UNMAPPED leaf_rect \
         {LEAF_RECT:?}, so VoiceOver's box lands off the transformed control.",
        expected.origin.x,
        expected.origin.y,
        expected.origin.x + expected.size.width,
        expected.origin.y + expected.size.height,
    );

    // Non-vacuity: the published frame is NOT the unmapped leaf_rect.
    let unmapped_off = (published.x0 - LEAF_RECT.origin.x as f64).abs() > 1.0
        || (published.y0 - LEAF_RECT.origin.y as f64).abs() > 1.0;
    assert!(
        unmapped_off,
        "NON-VACUITY: the published frame must differ from the unmapped \
         leaf_rect {LEAF_RECT:?} — got {published:?}"
    );
}
