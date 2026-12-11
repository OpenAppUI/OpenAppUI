//! INTENTIONAL RED — the transform-aware paint↔hit-test CONSISTENCY seam
//! (T-5). Pins the ship-gate — "paint and hit-test agree on the same node
//! set AND apply exactly-inverse transforms" (ARCHITECTURE.md:676 spirit,
//! lifted from the SceneView cull to the widget tree) — for the new
//! transform tree that lifts the v0.1 forbid.
//!
//! ════════════════════════════════════════════════════════════════════
//!  ARMS 1 + 2 EXPECTED TO FAIL at 201d17aa3 (origin/main) until the
//!  transform-hit-test-design execution lands. ARM 3 is GREEN at
//!  201d17aa3 — it is the no-regression pin for the identity fast path.
//! ════════════════════════════════════════════════════════════════════
//!
//! # The contract under test (blessed design spec)
//!
//! `Widget::transform()` (`widget.rs:402`) is an affine applied to a
//! widget's CHILDREN for painting — NOT to the widget's own ink or bounds.
//! It anchors at the widget's own committed origin `o`, so the EFFECTIVE
//! per-node child transform is
//!
//! ```text
//!   E = Affine::translate(o) · T · Affine::translate(−o)     (T = widget.mapping().resolve(openapp_geo::LayoutDirection::Ltr, openapp_geo::Rect::default()).transform)
//! ```
//!
//! Anchoring at `o` cancels ancestor translations, so the identity-frame
//! absolute bounds layout already stores (translation-only walk) STAY
//! VALID — layout is untouched. Paint composes `concat(E)` (OUTER) around
//! the child recursion; a scroll translate `Tr(−off)` nests INSIDE it. So a
//! child's on-screen ink is `E · Tr(−off) · rect`, and the exact inverse
//! resolves a screen point back to content space:
//!
//! ```text
//!   p_content = Tr(off) · E⁻¹ · p_screen          (inverse-transform FIRST, THEN +off)
//! ```
//!
//! This file drives the TWO halves of the ship-gate against the REAL
//! production seams:
//!
//!   * GEOMETRY (exactly-inverse) — the resolved hit-test path
//!     (`openapp_widget::test_support::hit_test`, the thin shim around
//!     `crate::hit_test::hit_test`, `lib.rs:606`), the exact `Vec<WidgetId>`
//!     dispatch walks. A point PAINTED inside a leaf's transformed ink
//!     (`E · rect`) must hit that leaf; a point just OUTSIDE that ink but
//!     still inside the axis-aligned STORED bounds (`rect`) must NOT — proof
//!     that hit-test applies `E⁻¹`, not the naive AABB test.
//!   * NODE SET (paint == hit-test) — the REAL recorded paint-op stream
//!     (`MockPainter.calls`, the canonical cross-crate recorder driven by
//!     `Runtime::paint`) AND the REAL hit-test path, over the SAME singular
//!     subtree. A SINGULAR `E` (`E.invert() == None`) makes children neither
//!     PAINTED nor HITTABLE, while the transformed node ITSELF stays both
//!     painted and hittable.
//!
//! The expected screen points are computed INSIDE each test via the `Affine`
//! API (`translate(o) · T · translate(−o)`, `compose`, `invert`,
//! `transform_point`) — never hand-baked constants — so the witness tracks
//! the contract, not a snapshot.
//!
//! # Why arms 1 + 2 are RED at 201d17aa3 (the genuine downstream failure)
//!
//! At `201d17aa3` `transform()` is a DEAD method: paint never folds it,
//! layout never folds it, and hit-test consults it ONLY in the v0.1
//! `debug_assert!` at `hit_test.rs:411-416` that FORBIDS a non-identity
//! transform on a widget with hit-testable children. So:
//!
//!   * every hit-test probe against a transformed-with-children node
//!     debug-PANICS with `"non-identity transform AND has children"` — that
//!     panic IS the red (the v0.1 forbid this campaign lifts); and
//!   * `paint_subtree` (`runtime.rs`) ignores `transform()` entirely, so a
//!     SINGULAR subtree's children are STILL painted — the recorded stream
//!     carries the leaf body fill, so the arm-2 "leaf not painted" assertion
//!     fails on a measured `PaintCall`, not a proxy.
//!
//! These are genuine spec-mandated effects being absent, NOT compile / setup
//! / proxy errors: the arenas + bounds are real registered structure, and
//! every arm's setup-sanity gates (leaf painted end-to-end; identity path
//! already resolves) pass, proving the machinery ran.
//!
//! # Production mechanism arms 1 + 2 green on
//!
//! The execution deletes the `hit_test.rs:411-416` `debug_assert!` (and the
//! pinned `nonidentity_transform_with_children_debug_panics` test), teaches
//! `hit_test::visit` to descend `p_child = (E⁻¹ · p) + off`, and teaches
//! `paint_subtree` to bracket a non-identity subtree in `save()/concat(E)/…
//! restore()` (identity ⇒ byte-identical fast path) and to SKIP a singular
//! subtree's children while still running the node's OWN paint body. When
//! that lands, the transformed-ink probes resolve to the leaf, the
//! AABB-gap probes miss it, and the singular subtree's children vanish from
//! BOTH the paint stream and the hit path — GREEN.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `visit` inverse-transform descent (or restoring the
//! forbid) re-PANICS the geometry / node-set hit probes; reverting the
//! `paint_subtree` singular-skip re-RECORDS the leaf body fill. The arms are
//! falsifiable acceptance gates, not proxies.
//!
//! # v1 limitations (documented, NOT exercised here — out of scope per the
//!   design spec): a11y bounds, IME caret rect, and cursor-rect consumers
//!   stay AABB under transforms; window-delta / window-clip mapping folds a
//!   PURE-TRANSLATION `E` only (tooltip/window mapping under a rotated or
//!   scaled subtree stays untransformed); sticky-inside-rotated is
//!   unsupported. None of those consumers are asserted below.
//!
//! # DO NOT delete / DO NOT `#[ignore]` arms 1 + 2.
//! Their RED status at `201d17aa3` is the entire mechanism (a falsifiable,
//! executable acceptance gate for the transform tree). They flip GREEN only
//! when the real paint + hit-test wiring lands — never by editing,
//! weakening, or inverting the assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Affine, Alignment, Point, Size, WidgetId};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::test_support::{hit_test, WidgetBounds};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker (P1.1 thread-affinity routing). The synthetic-arena
//    arms touch no signals runtime, but the arm-2 PAINT arm builds a real
//    `Runtime` (main-thread-pinned), so every test routes through one worker
//    thread that becomes "main" — identical scaffolding to
//    `tests/p58_group_opacity_push_pop_balance.rs`. ──────────────────────

use openapp_test_worker::on_main;

// ══════════════════════════════════════════════════════════════════════
//  Synthetic-arena fixtures (hit-test arms).
//
//  The synthetic arena + hand-placed `WidgetBounds` is the sanctioned
//  hit-test witness shape (`tests/behav_p58_crossfade_outgoing_inert_to_hit_test.rs`,
//  `tests/hit_test_proptest.rs`): it gives EXACT control of the committed
//  identity-frame rects, so the `Affine`-computed screen points are exact
//  and the post-fix GREEN is guaranteed by construction. Referencing a
//  not-yet-existent transform BUILDER would invert the crate dep direction
//  and fail to compile (the wrong RED reason), so the transform node is an
//  inline fixture — exactly as `OpacityBox` mirrors the production
//  `style()` override in the opacity witness.
// ══════════════════════════════════════════════════════════════════════

/// A childless leaf. Its presence (or absence) in a resolved hit path is
/// the whole observable — it paints nothing in the synthetic arms.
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
}

/// A transform-carrying container: `transform()` returns `T` (applied to
/// its child for painting), optionally also a scroll viewport
/// (`scroll_offset()` → `Some(off)`). This is the in-test analog of a
/// production widget that folds a non-identity `transform()` — the shape the
/// v0.1 `debug_assert!` forbids and the execution lifts.
struct XformNode {
    child: WidgetId,
    t: Affine,
    scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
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
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(offset) = self.scroll {
            declare_scroll::<Self>(mount, offset);
        }
    }
}

/// A plain single-child container (the ROOT of the synthetic trees). Covers
/// the whole viewport so a probe first hits it, then descends.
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
/// transform, anchored at the transform-carrier's own committed origin `o`.
/// Built purely from the `Affine` API so the witness carries no baked
/// matrix.
fn effective(o: openapp_geo::space::Point<openapp_geo::space::Committed>, t: Affine) -> Affine {
    Affine::translate(o.x, o.y)
        .compose(t)
        .compose(Affine::translate(-o.x, -o.y))
}

/// A rotate-then-scale `T` (scale FIRST, rotate SECOND — `compose` is
/// "A after B"). Non-singular for the given non-zero scales, so `E` inverts.
fn rotate_scale(radians: f32, sx: f32, sy: f32) -> Affine {
    Affine::rotate(radians).compose(Affine::scale(sx, sy))
}

// Independent fixture oracle: the actual effective affine maps committed child
// coordinates into the receiving native window. This is not a generic marker cast.
fn projected_window_point(
    e: Affine,
    p: openapp_geo::space::Point<openapp_geo::space::Committed>,
) -> Point {
    let [a, b, c, d, x, y] = e.as_array();
    Point::new(a * p.x + c * p.y + x, b * p.x + d * p.y + y)
}
fn committed_preimage(
    inverse: Affine,
    p: Point,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    let [a, b, c, d, x, y] = inverse.as_array();
    openapp_geo::space::Point::new(a * p.x + c * p.y + x, b * p.x + d * p.y + y)
}
// These ancestors' own bodies have no ancestor transform/scroll in this fixture;
// their committed allocation is the independent native-window containment oracle.
fn window_ancestor_contains(
    r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    p: Point,
) -> bool {
    p.x >= r.origin.x
        && p.x < r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y < r.origin.y + r.size.height
}

/// Half-open containment mirror of `Rect::contains` (`[origin, origin+size)`)
/// — used only for the in-test geometry search / setup gates.
fn rect_contains(
    r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    p: openapp_geo::space::Point<openapp_geo::space::Committed>,
) -> bool {
    p.x >= r.origin.x
        && p.x < r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y < r.origin.y + r.size.height
}

// ── Marker colors for the real-paint node-set arm. ────────────────────
/// The SINGULAR node's own body fill (must stay painted).
const NODE_FILL: u32 = 0xFF_00_00_FF; // opaque red
/// The child leaf's body fill (must vanish under the singular transform).
const CHILD_FILL: u32 = 0x00_FF_00_FF; // opaque green

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

// ══════════════════════════════════════════════════════════════════════
//  ARM 1 — EXACT-INVERSE geometry.
// ══════════════════════════════════════════════════════════════════════

/// Rotate+scale ancestor. A point painted INSIDE the leaf's transformed ink
/// (`E · rect`) hits the leaf; a point just OUTSIDE that ink but inside the
/// stored axis-aligned AABB does NOT.
///
/// ```text
///   Container (root, 400×400)
///    └─ XformNode  o=(40,40), T = rotate(0.4)·scale(1.3,0.8)   ← carries transform
///        └─ Leaf   committed rect (160,160)–(240,240)
/// ```
///
/// RED at `201d17aa3`: hit-testing the transformed-with-children node
/// debug-PANICS (`"non-identity transform AND has children"`). GREEN once
/// `visit` descends `E⁻¹ · p`.
#[test]
fn arm1_rotate_scale_transformed_ink_hits_leaf_aabb_gap_misses() {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    let root_rect = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 400.0);
    let node_rect = openapp_geo::space::Rect::new(40.0, 40.0, 320.0, 320.0); // o = (40,40)
    let leaf_rect = openapp_geo::space::Rect::new(160.0, 160.0, 80.0, 80.0);

    let (leaf_id, _hl) = arena.insert(Box::new(Leaf));
    bounds.insert(leaf_id, leaf_rect);

    let t = rotate_scale(0.4, 1.3, 0.8);
    let (node_id, _hn) = arena.insert(Box::new(XformNode {
        child: leaf_id,
        t,
        scroll: None,
    }));
    bounds.insert(node_id, node_rect);

    let (root_id, _hr) = arena.insert(Box::new(Container { child: node_id }));
    bounds.insert(root_id, root_rect);

    // Effective child transform, anchored at the node's committed origin.
    let o = node_rect.origin;
    let e = effective(o, t);
    let e_inv = e
        .invert()
        .expect("rotate·scale with non-zero scales inverts");

    // ── INSIDE-INK probes: map interior LOCAL points through E. Because
    //    E⁻¹·(E·p_local) == p_local ∈ leaf_rect, each must resolve to the
    //    leaf post-fix. (`E·rect` is exactly where paint composes the ink.) ─
    let interior_locals = [
        openapp_geo::space::Point::new(200.0, 200.0), // center
        openapp_geo::space::Point::new(175.0, 175.0),
        openapp_geo::space::Point::new(225.0, 225.0),
        openapp_geo::space::Point::new(175.0, 225.0),
        openapp_geo::space::Point::new(225.0, 175.0),
    ];
    for pl in interior_locals {
        assert!(
            rect_contains(leaf_rect, pl),
            "test setup: interior sample {pl:?} must be inside the leaf's stored rect {leaf_rect:?}"
        );
        let q = projected_window_point(e, pl);
        // Setup gate: the transformed ink point must fall inside every
        // ancestor's OWN (unmapped) rect, else the descent could never reach
        // the leaf even post-fix (the ancestor rects are tested un-transformed).
        assert!(
            window_ancestor_contains(node_rect, q) && window_ancestor_contains(root_rect, q),
            "test setup: transformed ink point {q:?} (from local {pl:?}) must fall inside the \
             transform node {node_rect:?} and root {root_rect:?}"
        );

        let path = hit_test(&arena, &bounds, root_id, q);
        assert_eq!(
            path.last().copied(),
            Some(leaf_id),
            "exact-inverse: a screen point {q:?} painted INSIDE the leaf's transformed ink \
             (E·{leaf_rect:?}, local {pl:?}) must hit-test to the leaf (WidgetId={}). Got path \
             {path:?}. RED at 201d17aa3: hit_test::visit debug-panics on the non-identity \
             transform (hit_test.rs:411-416); GREEN once visit descends E⁻¹·p.",
            leaf_id.raw().get(),
        );
    }

    // ── OUTSIDE-INK-INSIDE-AABB probes: screen points inside the stored
    //    axis-aligned leaf rect whose PREIMAGE E⁻¹·q lies OUTSIDE the leaf.
    //    Under the naive AABB test these would (wrongly) hit; under the
    //    inverse-transform descent they correctly miss. Found by search so
    //    the witness carries no baked constants. ─────────────────────────
    let mut gap_points: Vec<Point> = Vec::new();
    let mut y = leaf_rect.origin.y;
    while y < leaf_rect.origin.y + leaf_rect.size.height {
        let mut x = leaf_rect.origin.x;
        while x < leaf_rect.origin.x + leaf_rect.size.width {
            let q = openapp_geo::space::Point::new(x, y);
            // Inside the AABB by construction; keep only those whose preimage
            // is OUTSIDE the leaf (i.e. outside the rotated/scaled ink).
            if !rect_contains(leaf_rect, committed_preimage(e_inv, q)) {
                gap_points.push(q);
            }
            x += 2.0;
        }
        y += 2.0;
    }
    assert!(
        !gap_points.is_empty(),
        "test setup: the rotate·scale transform must leave AABB-interior points OUTSIDE the ink \
         (corners diverge under rotation) — found none, so the gap probe would be vacuous."
    );

    // Probe a handful (the geometry is uniform; a few pin the contract).
    for q in gap_points.iter().take(5).copied() {
        // Sanity: each gap point IS inside every ancestor's own rect, so the
        // ONLY reason it must miss the leaf is the inverse-transform descent.
        assert!(
            window_ancestor_contains(node_rect, q) && window_ancestor_contains(root_rect, q),
            "test setup: gap point {q:?} must be inside the ancestor rects"
        );
        let path = hit_test(&arena, &bounds, root_id, q);
        assert!(
            !path.contains(&leaf_id),
            "exact-inverse: a screen point {q:?} OUTSIDE the leaf's transformed ink but INSIDE \
             its stored AABB {leaf_rect:?} must NOT hit the leaf (WidgetId={}). Got path {path:?}. \
             A hit here means hit-test used the naive axis-aligned bounds instead of E⁻¹.",
            leaf_id.raw().get(),
        );
        assert!(
            path.contains(&node_id),
            "exact-inverse: the gap point {q:?} still lies inside the transform node's OWN rect \
             {node_rect:?} (tested UNMAPPED — the transform applies to children only), so the \
             resolved path {path:?} must still contain the node (WidgetId={}).",
            node_id.raw().get(),
        );
    }
}

/// Rotate+scale ancestor that is ALSO a scroll viewport (transform + scroll
/// on ONE node). Exercises the per-node compose order the spec pins:
/// `p_child = (E⁻¹ · p) + off` — inverse transform FIRST, then the scroll
/// offset, because paint composes transform-OUTER / scroll-INNER. The leaf's
/// committed bounds are anchored OFFSET-FREE at the viewport origin, so its
/// on-screen ink is `E · Tr(−off) · rect`.
///
/// RED at `201d17aa3`: same debug-panic. GREEN once `visit` composes the
/// inverse transform before the offset add.
#[test]
fn arm1_rotate_scale_with_scroll_viewport_in_chain() {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    let root_rect = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 400.0);
    // Node anchored at the origin (o = (0,0) ⇒ E = T) so the arm isolates
    // the transform·scroll COMPOSE; arm 1a already covers a non-zero anchor.
    let node_rect = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 400.0);
    let leaf_rect = openapp_geo::space::Rect::new(160.0, 160.0, 80.0, 80.0); // committed OFFSET-FREE
    let off = openapp_geo::space::Point::new(0.0, 30.0); // scrolled down 30px

    let (leaf_id, _hl) = arena.insert(Box::new(Leaf));
    bounds.insert(leaf_id, leaf_rect);

    let t = rotate_scale(0.4, 1.3, 0.8);
    let (node_id, _hn) = arena.insert(Box::new(XformNode {
        child: leaf_id,
        t,
        scroll: Some(off),
    }));
    bounds.insert(node_id, node_rect);

    let (root_id, _hr) = arena.insert(Box::new(Container { child: node_id }));
    bounds.insert(root_id, root_rect);

    let o = node_rect.origin;
    let e = effective(o, t);

    // Painted ink point for an interior LOCAL point: q = E · Tr(−off) · p_local
    // = E · (p_local − off). The descent recovers E⁻¹·q + off == p_local ∈ leaf.
    let interior_locals = [
        openapp_geo::space::Point::new(200.0, 200.0),
        openapp_geo::space::Point::new(180.0, 170.0),
        openapp_geo::space::Point::new(220.0, 200.0),
    ];
    for pl in interior_locals {
        assert!(
            rect_contains(leaf_rect, pl),
            "test setup: interior sample {pl:?} must be inside the leaf's offset-free rect \
             {leaf_rect:?}"
        );
        let scrolled = openapp_geo::space::Point::new(pl.x - off.x, pl.y - off.y);
        let q = projected_window_point(e, scrolled);
        assert!(
            window_ancestor_contains(node_rect, q) && window_ancestor_contains(root_rect, q),
            "test setup: transformed+scrolled ink point {q:?} (local {pl:?}) must fall inside the \
             viewport {node_rect:?} and root {root_rect:?}"
        );

        let path = hit_test(&arena, &bounds, root_id, q);
        assert_eq!(
            path.last().copied(),
            Some(leaf_id),
            "exact-inverse (scroll in chain): a screen point {q:?} painted at \
             E·Tr(−off)·(local {pl:?}) must hit-test to the leaf (WidgetId={}). Got path {path:?}. \
             This pins the per-node compose p_child = (E⁻¹·p) + off — inverse transform FIRST, \
             then scroll offset. RED at 201d17aa3: the transform forbid panics; GREEN once visit \
             composes E⁻¹ before adding off.",
            leaf_id.raw().get(),
        );
    }
}

// ══════════════════════════════════════════════════════════════════════
//  ARM 2 — NODE-SET parity (paint == hit-test) under a SINGULAR transform.
// ══════════════════════════════════════════════════════════════════════

/// The SINGULAR-transform middle node for the REAL paint arm. Carries a
/// non-invertible `transform()` (`scale(0, 1)` ⇒ `det == 0`), paints its OWN
/// body, and holds one inline child drained on insert (mirrors `OpacityBox`
/// in `tests/p58_group_opacity_push_pop_balance.rs`).
struct SingularBox {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl SingularBox {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            inline: vec![Box::new(child)],
            ids: Vec::new(),
        }
    }
}
impl Renderable for SingularBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(NODE_FILL)));
    }
}
impl Widget for SingularBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SingularBox"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            openapp_widget::MappingValue::computed(move |_bounds| {
                // Singular: scale-by-zero on X ⇒ det == 0 ⇒ E.invert() == None.
                Affine::scale(0.0, 1.0)
            })
        })
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                            // reactive wrapper.
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

/// The child leaf of the singular subtree. Paints one body fill in its
/// marker color so its presence/absence in the recorded stream is decisive.
struct SingularLeaf;
impl Renderable for SingularLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(CHILD_FILL)));
    }
}
impl Widget for SingularLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SingularLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: 80.0,
        }))
    }
}

/// The fixed-size ROOT for the real paint arm.
struct PaintRoot {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl PaintRoot {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![Box::new(child)],
            ids: Vec::new(),
        }
    }
}
impl Renderable for PaintRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PaintRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PaintRoot"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

/// First index in `calls` of a solid `FillRect`/`FillRrect` of color `want`.
fn fill_index(calls: &[PaintCall], want: u32) -> Option<usize> {
    calls.iter().position(
        |c| matches!(c.fill_paint(), Some(Paint::Solid(col)) if col.to_rgba_u32() == want),
    )
}

/// PAINT half of node-set parity: under a SINGULAR transform the runtime
/// paints the node's OWN body but SKIPS its children — the recorded stream
/// carries `NODE_FILL` but NOT `CHILD_FILL`.
///
/// RED at `201d17aa3`: `paint_subtree` ignores `transform()`, so the child
/// leaf IS painted and `CHILD_FILL` appears — the "child not painted"
/// assertion fails on a measured `PaintCall`. GREEN once `paint_subtree`
/// skips a singular subtree's children.
#[test]
fn arm2_singular_transform_children_not_painted_node_is() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let root = PaintRoot::new(SingularBox::new(SingularLeaf));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            runtime.layout(VIEWPORT);
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);
            let calls = &spy.calls;

            // Setup sanity + the GREEN half: the SINGULAR node's OWN body is
            // painted (the node itself is never skipped). Also proves the
            // paint path ran end-to-end.
            assert!(
                fill_index(calls, NODE_FILL).is_some(),
                "node-set: the SINGULAR node's OWN body fill (color {NODE_FILL:#010x}) must be \
                 recorded — a singular transform skips CHILDREN, never the node's own paint body. \
                 Recorded calls: {calls:?}"
            );

            // LOAD-BEARING (the RED point): the child leaf under the singular
            // transform must NOT be painted.
            assert!(
                fill_index(calls, CHILD_FILL).is_none(),
                "node-set: the child leaf under a SINGULAR transform (E.invert() == None) must \
                 NOT be painted — its body fill (color {CHILD_FILL:#010x}) must be ABSENT from the \
                 recorded stream. RED at 201d17aa3: paint_subtree ignores transform() entirely, \
                 so the child is painted anyway. GREEN once paint_subtree skips a singular \
                 subtree's children (paint and hit-test agree on the node set). Recorded calls: \
                 {calls:?}"
            );
        });
    });
}

/// HIT-TEST half of node-set parity: under the SAME singular transform the
/// child is UNHITTABLE while the transformed node itself stays hittable —
/// the exact mirror of the paint skip (paint & hit-test agree on the node
/// set).
///
/// RED at `201d17aa3`: hit-testing the transformed-with-children node
/// debug-PANICS. GREEN once `visit` treats a singular `E` as
/// children-unhittable (node still hittable).
#[test]
fn arm2_singular_transform_children_not_hittable_node_is() {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    let root_rect = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 400.0);
    let node_rect = openapp_geo::space::Rect::new(40.0, 40.0, 320.0, 320.0);
    let leaf_rect = openapp_geo::space::Rect::new(160.0, 160.0, 80.0, 80.0);

    let (leaf_id, _hl) = arena.insert(Box::new(Leaf));
    bounds.insert(leaf_id, leaf_rect);

    // Singular effective transform (E.invert() == None): scale-by-zero on X.
    let (node_id, _hn) = arena.insert(Box::new(XformNode {
        child: leaf_id,
        t: Affine::scale(0.0, 1.0),
        scroll: None,
    }));
    bounds.insert(node_id, node_rect);

    let (root_id, _hr) = arena.insert(Box::new(Container { child: node_id }));
    bounds.insert(root_id, root_rect);

    // A point inside the leaf's stored rect (and inside every ancestor).
    let probe = openapp_geo::space::Point::new(200.0, 200.0);
    let e = effective(node_rect.origin, Affine::scale(0.0, 1.0));
    assert!(
        e.invert().is_none(),
        "test setup: the effective transform must be SINGULAR (E.invert() == None) for this arm"
    );

    let path = hit_test(&arena, &bounds, root_id, probe);
    assert!(
        path.contains(&node_id),
        "node-set: the transformed node ITSELF (WidgetId={}) is hittable at {probe:?} — its OWN \
         rect is tested UNMAPPED (transform applies to children only). Got path {path:?}. RED at \
         201d17aa3: hit_test::visit debug-panics on the non-identity transform.",
        node_id.raw().get(),
    );
    assert!(
        !path.contains(&leaf_id),
        "node-set: under a SINGULAR transform the child (WidgetId={}) must be UNHITTABLE — the \
         mirror of the paint-side singular-children skip. Got path {path:?}. GREEN once visit \
         treats a singular E as children-unhittable.",
        leaf_id.raw().get(),
    );
}

// ══════════════════════════════════════════════════════════════════════
//  ARM 3 — IDENTITY regression (GREEN at 201d17aa3): an untransformed tree
//  resolves byte-identically. The no-regression pin for the identity fast
//  path (paint emits no save/concat/restore; hit-test tests raw AABBs).
// ══════════════════════════════════════════════════════════════════════

#[test]
fn arm3_identity_transform_resolves_byte_identically() {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    let root_rect = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 400.0);
    let node_rect = openapp_geo::space::Rect::new(40.0, 40.0, 320.0, 320.0);
    let leaf_rect = openapp_geo::space::Rect::new(160.0, 160.0, 80.0, 80.0);

    let (leaf_id, _hl) = arena.insert(Box::new(Leaf));
    bounds.insert(leaf_id, leaf_rect);

    // IDENTITY transform ⇒ no v0.1 forbid, no panic: the fast path.
    let (node_id, _hn) = arena.insert(Box::new(XformNode {
        child: leaf_id,
        t: Affine::IDENTITY,
        scroll: None,
    }));
    bounds.insert(node_id, node_rect);

    let (root_id, _hr) = arena.insert(Box::new(Container { child: node_id }));
    bounds.insert(root_id, root_rect);

    // A point inside the leaf hits the leaf (identity ⇒ E⁻¹ is a no-op, so
    // the resolution is identical to a plain AABB descent).
    let inside = openapp_geo::space::Point::new(200.0, 200.0);
    let path = hit_test(&arena, &bounds, root_id, inside);
    assert_eq!(
        path.last().copied(),
        Some(leaf_id),
        "identity regression: a point {inside:?} inside the leaf's rect {leaf_rect:?} must resolve \
         to the leaf (WidgetId={}) byte-identically. Got path {path:?}.",
        leaf_id.raw().get(),
    );
    assert_eq!(
        path.first().copied(),
        Some(root_id),
        "identity regression: the resolved path {path:?} must start at the root (WidgetId={}).",
        root_id.raw().get(),
    );

    // A point inside the node but OUTSIDE the leaf resolves to [root, node]
    // (no leaf) — exactly the pre-transform behavior.
    let outside_leaf = openapp_geo::space::Point::new(60.0, 60.0);
    assert!(
        window_ancestor_contains(node_rect, outside_leaf)
            && !window_ancestor_contains(leaf_rect, outside_leaf),
        "test setup: {outside_leaf:?} must be inside the node but outside the leaf"
    );
    let path2 = hit_test(&arena, &bounds, root_id, outside_leaf);
    assert!(
        path2.contains(&node_id) && !path2.contains(&leaf_id),
        "identity regression: a point {outside_leaf:?} inside the node but outside the leaf must \
         resolve to the node WITHOUT the leaf. Got path {path2:?}.",
    );
}

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
