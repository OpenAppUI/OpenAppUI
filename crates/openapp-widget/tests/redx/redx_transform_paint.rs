//! **T-2 — transform-aware PAINT witnesses (design branch `transform-hit-test-design`).**
//!
//! `Widget::transform()` (`widget.rs:402`) is contracted as an affine applied to
//! a widget's CHILDREN for painting, anchored at the widget's own committed
//! identity-frame origin `o`. The per-node EFFECTIVE child transform is
//!
//! ```text
//!   E = Affine::translate(o) · T · Affine::translate(−o)     T = widget.mapping().resolve(openapp_geo::LayoutDirection::Ltr, openapp_geo::Rect::default()).transform
//! ```
//!
//! so a child whose committed identity-frame rect is `r` must land its on-screen
//! ink at `E · r` (anchoring at `o` cancels ancestor translations, leaving
//! layout — the translation-only `shadow.rs::absolute_rects` walk — untouched).
//!
//! At the pre-fix tree (`transform()` is a DEAD method — paint never applies it)
//! a transformed subtree paints at its UNtransformed identity rect, so every
//! witness below is RED **for the right reason: the child's ink does not land at
//! `E · r`** (not a compile error, not the v0.1 hit-test `debug_assert` — these
//! bodies never hit-test, they drive `Runtime::paint` directly).
//!
//! ## Seam — a CTM-recording `Painter` (the strongest cross-platform observer)
//!
//! A local [`CtmRecorder`] models the painter's current transform matrix (CTM)
//! by composing the primitive transform ops onto a save/restore stack — the same
//! technique the `openapp-paint` `CtmPainter` test uses to exercise the trait's
//! affine plumbing, extended with a real save/restore stack (the paint bracket
//! wraps the child recursion in `save(); concat(E); … restore()`) and a capture
//! of the CTM in force at each `fill_rect`. Every fixture leaf fills its bounds
//! with a UNIQUE solid tag, so the recorder can recover the CTM under which each
//! leaf's ink was drawn.
//!
//! The witness is robust to any global frame transform `G` (device scale, etc.):
//! the parent paints its OWN tag at CTM `G` (its own paint body runs OUTSIDE the
//! child transform bracket — the transform applies to CHILDREN only), and the
//! child paints its tag at CTM `G · E`. The RELATIVE map
//! `G⁻¹ · (G · E) = E` is what the assertions pin — canceling `G` entirely.
//!
//! ## What each test pins
//!
//!   * `paint_scale_child_ink_lands_at_effective_transform` — a `scale(2,2)`
//!     parent: the child ink's mapped corners equal `E · r`. RED pre-fix
//!     (relative map is identity ⇒ corner unmoved).
//!   * `paint_rotate_child_ink_lands_at_effective_transform` — a `rotate(0.5)`
//!     parent: same, with a rotation (non-axis-aligned) `E`. RED pre-fix.
//!   * `paint_identity_transform_is_byte_identical_fast_path` — an IDENTITY
//!     parent adds ZERO `concat` ops and leaves child-relative CTM identity: the
//!     fast path must not save/concat. GREEN both sides (a fix-direction guard so
//!     the transform bracket cannot regress the identity path).
//!   * `paint_singular_transform_skips_child_but_parent_paints` — a `scale(0,0)`
//!     (singular `E`) parent: the child's paint body does NOT run, the parent's
//!     OWN paint DOES. RED pre-fix (the dead-transform tree paints the child
//!     normally at identity ⇒ the child tag is wrongly present).

#![deny(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Affine, Rect, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker (signal thread-affinity routing) ───────────────────────
//
// The signal runtime binds thread affinity to the first thread that touches a
// Signal; `Runtime`/`SignalScope` touch it internally. The default nextest
// harness spreads `#[test]` fns across threads, so every body funnels through
// ONE worker thread to keep the affinity + env state single-threaded. Mirrors
// `partial_repaint_skip_path_seam.rs`.

use openapp_test_worker::on_main;

// ── Geometry / tags ─────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// The transform-declaring parent's committed identity-frame rect.
const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

/// The child's committed identity-frame rect — corners AWAY from the parent
/// anchor `o = (40,40)` so a scale/rotate `E` visibly moves them.
const CHILD_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(60.0, 60.0),
    size: Size {
        width: 40.0,
        height: 40.0,
    },
};

const PARENT_TAG: Color = Color::rgba(0x11, 0x22, 0x33, 0xFF);
const CHILD_TAG: Color = Color::rgba(0xC0, 0x40, 0x80, 0xFF);

// ── CTM-recording painter ───────────────────────────────────────────────────

/// A `Painter` that tracks the current transform matrix across a save/restore
/// stack and records `(tag_color, ctm)` at every solid `fill_rect`, plus a count
/// of general-affine `concat` calls (the identity fast-path guard reads it).
struct CtmRecorder {
    ctm: Affine,
    stack: Vec<Affine>,
    fills: Vec<(Color, Affine)>,
    concat_calls: usize,
}

impl CtmRecorder {
    fn new() -> Self {
        Self {
            ctm: Affine::IDENTITY,
            stack: Vec::new(),
            fills: Vec::new(),
            concat_calls: 0,
        }
    }

    /// The CTM under which the leaf tagged `tag` drew its fill (first match).
    fn ctm_of(&self, tag: Color) -> Option<Affine> {
        self.fills.iter().find(|(c, _)| *c == tag).map(|(_, m)| *m)
    }

    fn tag_present(&self, tag: Color) -> bool {
        self.fills.iter().any(|(c, _)| *c == tag)
    }
}

impl openapp_paint::PainterSealForTest for CtmRecorder {}
impl Painter for CtmRecorder {
    fn save(&mut self) {
        self.stack.push(self.ctm);
    }
    fn restore(&mut self) {
        if let Some(m) = self.stack.pop() {
            self.ctm = m;
        }
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.ctm = self.ctm.compose(Affine::translate(dx, dy));
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.ctm = self.ctm.compose(Affine::scale(sx, sy));
    }
    fn rotate(&mut self, radians: f32) {
        self.ctm = self.ctm.compose(Affine::rotate(radians));
    }
    // Override the trait default (a TRS decomposition) so the CTM tracks the
    // FULL affine exactly regardless of how the fix chooses to push `E`.
    fn concat(&mut self, transform: Affine) {
        self.concat_calls += 1;
        self.ctm = self.ctm.compose(transform);
    }
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        if let Paint::Solid(c) = paint {
            self.fills.push((*c, self.ctm));
        }
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    fn clear_active_clip(&mut self, _color: Color) {}
    fn clip_to_damage_rects(&mut self, _rects: &[Rect]) {}
}

// ── Fixture widgets ─────────────────────────────────────────────────────────

/// A solid-color leaf that fills its committed bounds with [`CHILD_TAG`].
struct ChildLeaf;

impl Renderable for ChildLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(CHILD_TAG));
    }
}
impl Widget for ChildLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ChildLeaf"
    }
}

/// A structural container that declares a non-identity `transform()` and places
/// its single [`ChildLeaf`] at [`CHILD_RECT`]. Paints its OWN tag at its bounds
/// (the parent's own ink must stay UNtransformed — the transform is for
/// children only).
struct TransformParent {
    xform: Affine,
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
}

impl Renderable for TransformParent {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(PARENT_TAG));
    }
}
impl Widget for TransformParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TransformParent"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_xform = self.xform;
            openapp_widget::MappingValue::computed(move |_bounds| input_xform)
        })
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let mut children = Vec::new();
        if let Some(id) = self.child_id {
            children.push(StructuralChildPlacement::new(id, CHILD_RECT));
        }
        Some(StructuralPlacement::new(children))
    }
}

/// Root: places the single [`TransformParent`] at [`PANEL_RECT`].
struct Root {
    parent: Option<Box<dyn Widget>>,
    parent_id: Option<WidgetId>,
}

impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.parent_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.parent.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.parent_id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let mut children = Vec::new();
        if let Some(id) = self.parent_id {
            children.push(StructuralChildPlacement::new(id, PANEL_RECT));
        }
        Some(StructuralPlacement::new(children))
    }
}

// ── Drive helper ─────────────────────────────────────────────────────────────

/// Result of building + painting the fixture once (partial repaint OFF ⇒ full
/// frame, both parent and child paint).
struct Painted {
    recorder: CtmRecorder,
    /// The parent's committed identity-frame origin `o` (the transform anchor).
    parent_origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
}

/// Build a Root→TransformParent(`xform`)→ChildLeaf tree, layout at [`VIEWPORT`],
/// and paint ONE full frame through a fresh [`CtmRecorder`].
#[allow(unsafe_code)]
fn paint_with_transform(xform: Affine) -> Painted {
    // Force a full whole-tree paint so BOTH the parent and child paint — the
    // relative-CTM read needs both tags. (The default is ON; OFF must be
    // explicit.)
    let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "0") };

    let out = {
        let child = ChildLeaf;
        let parent = TransformParent {
            xform,
            child: Some(Box::new(child) as Box<dyn Widget>),
            child_id: None,
        };
        let root = Root {
            parent: Some(Box::new(parent) as Box<dyn Widget>),
            parent_id: None,
        };

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(701).unwrap()));
        let (root_id, _h) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime.layout(VIEWPORT);

        // Resolve the parent id + its committed origin (the transform anchor).
        let mut kids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root resident")
            .children(&mut kids);
        let parent_id = kids[0];
        let parent_origin = runtime
            .bounds_for_test_support()
            .get(parent_id)
            .expect("parent bounded after layout")
            .origin;

        let mut recorder = CtmRecorder::new();
        runtime.paint(&mut recorder);

        Painted {
            recorder,
            parent_origin,
        }
    };

    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe {
            openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", v)
        },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe {
            openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
        },
    }
    out
}

/// The effective child transform `E = translate(o) · T · translate(−o)`.
fn effective(o: openapp_geo::space::Point<openapp_geo::space::Committed>, t: Affine) -> Affine {
    Affine::translate(o.x, o.y)
        .compose(t)
        .compose(Affine::translate(-o.x, -o.y))
}

fn points_close(
    a: openapp_geo::space::Point<openapp_geo::space::Local>,
    b: openapp_geo::space::Point<openapp_geo::space::Local>,
    tol: f32,
) -> bool {
    (a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol
}

/// Assert that the child's ink (recorded CTM) maps [`CHILD_RECT`]'s corners to
/// `E`'s corners, where `E` is anchored at the parent origin. Fails at the
/// pre-fix tree because the transform is never applied (relative map = identity
/// ⇒ corners unmoved).
fn assert_child_ink_at_effective(p: &Painted, t: Affine) {
    let e = effective(p.parent_origin, t);

    let g = p
        .recorder
        .ctm_of(PARENT_TAG)
        .expect("parent's own tag must be painted (its paint body runs)");
    let c = p
        .recorder
        .ctm_of(CHILD_TAG)
        .expect("child tag must be painted");
    let g_inv = g
        .invert()
        .expect("the global frame transform G must be invertible");
    // relative = G⁻¹ · C — cancels the global frame transform; must equal E.
    let relative = g_inv.compose(c);

    // Probe corners AWAY from the anchor so a scale/rotate visibly moves them.
    let corners = [
        CHILD_RECT.origin,
        openapp_geo::space::Point::new(
            CHILD_RECT.origin.x + CHILD_RECT.size.width,
            CHILD_RECT.origin.y + CHILD_RECT.size.height,
        ),
        openapp_geo::space::Point::new(
            CHILD_RECT.origin.x + CHILD_RECT.size.width,
            CHILD_RECT.origin.y,
        ),
    ];
    for corner in corners {
        let want = e.transform_point(corner);
        let got = relative.transform_point(corner);
        assert!(
            points_close(got, want, 0.05),
            "T-2: the transformed child's ink must land at E·r. Child corner \
             {corner:?} must map to {want:?} (E anchored at parent origin \
             {po:?}), but the recorded child CTM maps it to {got:?}. \
             Pre-fix this is identity — the child ink never moves — because \
             `Widget::transform()` is not applied in paint. (relative CTM = \
             {relarr:?}, E = {earr:?})",
            po = p.parent_origin,
            relarr = relative.as_array(),
            earr = e.as_array(),
        );
    }
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[test]
fn paint_scale_child_ink_lands_at_effective_transform() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let t = Affine::scale(2.0, 2.0);
            let painted = paint_with_transform(t);
            assert!(
                painted.recorder.tag_present(PARENT_TAG),
                "fixture: the parent's own paint must run"
            );
            assert!(
                painted.recorder.tag_present(CHILD_TAG),
                "fixture: the child must paint under a non-singular transform"
            );
            assert_child_ink_at_effective(&painted, t);
        });
    });
}

#[test]
fn paint_rotate_child_ink_lands_at_effective_transform() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let t = Affine::rotate(0.5);
            let painted = paint_with_transform(t);
            assert!(
                painted.recorder.tag_present(CHILD_TAG),
                "fixture: the child must paint under a non-singular rotation"
            );
            assert_child_ink_at_effective(&painted, t);
        });
    });
}

#[test]
fn paint_identity_transform_is_byte_identical_fast_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let painted = paint_with_transform(Affine::IDENTITY);

            // The identity fast path must add NO general-affine concat op.
            assert_eq!(
                painted.recorder.concat_calls, 0,
                "T-2 fast path: an IDENTITY transform must not push a `concat` — \
                 the identity path stays byte-identical (zero new painter ops). \
                 Saw {} concat call(s).",
                painted.recorder.concat_calls
            );

            // And the child's CTM equals the parent's (relative map = identity):
            // the child ink is not displaced under an identity transform.
            let g = painted
                .recorder
                .ctm_of(PARENT_TAG)
                .expect("parent tag painted");
            let c = painted
                .recorder
                .ctm_of(CHILD_TAG)
                .expect("child tag painted");
            let relative = g.invert().expect("G invertible").compose(c);
            assert!(
                relative.is_identity(),
                "T-2 fast path: under an identity transform the child-relative \
                 CTM must be identity; got {:?}",
                relative.as_array()
            );
        });
    });
}

#[test]
fn paint_singular_transform_skips_child_but_parent_paints() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // scale(0,0) ⇒ E is singular (E.invert() == None): children are
            // unpaintable, but the parent's own paint body still runs.
            let painted = paint_with_transform(Affine::scale(0.0, 0.0));

            assert!(
                painted.recorder.tag_present(PARENT_TAG),
                "T-2 singular: the parent's OWN paint body must still run under a \
                 singular child transform — its tag is absent."
            );
            assert!(
                !painted.recorder.tag_present(CHILD_TAG),
                "T-2 singular: a singular effective transform (scale(0,0)) must \
                 SKIP painting children — the child's paint body must NOT run, \
                 yet its tag is present. Pre-fix the dead transform paints the \
                 child normally at its identity rect, so this is RED."
            );
        });
    });
}
