//! **T-4 — transform-aware DAMAGE / partial-repaint witnesses (design branch
//! `transform-hit-test-design`).**
//!
//! The thorniest coupling in the transform lift: a transformed subtree's
//! on-screen ink is `M · r` (the composed ROOT→NODE map). The engaged
//! partial-repaint pipeline damages + repaints ONLY the mapped ink, so BOTH the
//! damage-set contribution and the per-widget `skip_self` filter
//! (`runtime.rs:17270`) must map a dirtied widget's rect through `M` — the
//! pre-fix filter compares the UNtransformed identity rect, so once paint moves
//! the ink the filter mis-skips.
//!
//! This file pins the fixed behavior on the ENGAGED (dirtied) frame:
//!
//!   * `damage_dirtied_transformed_child_repaints_at_effective_transform` — a
//!     `scale(2,2)` parent wraps a signal-reading `DirtyLeaf`. After the leaf's
//!     paint-only signal flips, the engaged partial-repaint frame must (a)
//!     RE-RUN the child's paint body (no mis-skip) AND (b) draw its ink at
//!     `E · r`. RED pre-fix — the child DOES re-run, but at its identity rect
//!     (the transform is a dead method), so its ink does not land at `E · r`
//!     (the same RED family as the T-2 paint witnesses).
//!   * `damage_clean_disjoint_widget_still_skips` — a clean sibling leaf placed
//!     spatially DISJOINT from BOTH the child's identity rect and its mapped ink
//!     is STILL skipped on the engaged frame (no damage-everything regression).
//!     A fix-direction guard (GREEN both sides): it must never flip to
//!     damage-everything once the damage set maps through `M`.
//!
//! The seam is the recording-`Painter` engaged-path drive from
//! `partial_repaint_skip_path_seam.rs` (warm frame OFF to register the
//! PaintOnly edge + clear dirty bits, flip the signal, then an engaged frame
//! ON through a fresh recorder), extended to a CTM-tracking recorder so the
//! child ink's transform is observable cross-platform.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Affine, Insets, Point, Rect, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker (signal thread-affinity) ────────────────────────────────

use openapp_test_worker::on_main;

// Process-global env mutation serialized across this binary's test fns.
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

fn engaged_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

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

/// The dirtied child's committed identity-frame rect (inside the parent, corners
/// away from the anchor `o = (40,40)`).
const CHILD_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(60.0, 60.0),
    size: Size {
        width: 40.0,
        height: 40.0,
    },
};

/// The clean sibling's rect — disjoint from PANEL_RECT AND from the child's
/// mapped ink `E·r = (160,160)…(240,240)` under `scale(2)` (the child's
/// ABSOLUTE identity rect is `PANEL + CHILD = (100,100)…(140,140)`; placement
/// rects are parent-relative).
const DISJOINT_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(4.0, 4.0),
        size: Size {
            width: 20.0,
            height: 20.0,
        },
    };

/// The MIS-SKIP witness sibling rect (root-relative = absolute; the root sits
/// at the origin). [`StructuralChildPlacement`] rects are PARENT-relative, so
/// the child's ABSOLUTE committed rect is `PANEL + CHILD = (100,100)…(140,140)`
/// and its MAPPED ink under `scale(2)` anchored at the panel origin `(40,40)`
/// is `E·r = (160,160)…(240,240)`. This sibling `(150,150)…(180,180)` overlaps
/// the mapped ink (the 160…180 band) but is DISJOINT from the identity rect —
/// a dirty leaf here makes the damage bbox miss the identity rect while
/// intersecting the mapped ink, the exact geometry the T-2-era witnesses above
/// never exercise (their dirty widget IS the transformed child, so
/// identity-rect vs identity-rect trivially intersects).
const SIB_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(150.0, 150.0),
    size: Size {
        width: 30.0,
        height: 30.0,
    },
};

const PARENT_TAG: Color = Color::rgba(0x11, 0x22, 0x33, 0xFF);
const DIRTY_TAG: Color = Color::rgba(0xAA, 0x00, 0x00, 0xFF);
const DISJOINT_TAG: Color = Color::rgba(0x00, 0x00, 0xBB, 0xFF);
const CLEAN_CHILD_TAG: Color = Color::rgba(0x00, 0xCC, 0x00, 0xFF);

// ── CTM + clip recording painter ─────────────────────────────────────────────

struct CtmClipRecorder {
    ctm: Affine,
    stack: Vec<Affine>,
    fills: Vec<(Color, Affine)>,
    /// Every rect handed to `clip_to_damage_rects` (the engaged multi-clip —
    /// the DamageSet's WINDOW-space rects), accumulated across the frame. The
    /// T-4 damage-set-mapping witness asserts these cover the MAPPED ink.
    damage_clips: Vec<Rect>,
}

impl CtmClipRecorder {
    fn new() -> Self {
        Self {
            ctm: Affine::IDENTITY,
            stack: Vec::new(),
            fills: Vec::new(),
            damage_clips: Vec::new(),
        }
    }
    fn ctm_of(&self, tag: Color) -> Option<Affine> {
        self.fills.iter().find(|(c, _)| *c == tag).map(|(_, m)| *m)
    }
    fn tag_present(&self, tag: Color) -> bool {
        self.fills.iter().any(|(c, _)| *c == tag)
    }
}

impl openapp_paint::PainterSealForTest for CtmClipRecorder {}
impl Painter for CtmClipRecorder {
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
    fn concat(&mut self, transform: Affine) {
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
    fn clip_to_damage_rects(&mut self, rects: &[Rect]) {
        self.damage_clips.extend_from_slice(rects);
    }
}

// ── Fixture widgets ─────────────────────────────────────────────────────────

/// Reads `color` in `paint()` (a PaintOnly edge) so a later `color.set()` flips
/// paint_dirty on THIS leaf only. Fills [`DIRTY_TAG`].
struct DirtyLeaf {
    color: Signal<u32>,
}
impl Renderable for DirtyLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.color.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(DIRTY_TAG));
    }
}
impl Widget for DirtyLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DirtyLeaf"
    }
}

/// A CLEAN child (no signal subscription) for the mis-skip witness. Fills
/// [`CLEAN_CHILD_TAG`].
struct CleanLeaf;
impl Renderable for CleanLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(CLEAN_CHILD_TAG));
    }
}
impl Widget for CleanLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CleanLeaf"
    }
}

/// A CLEAN child that declares a `paint_overflow()` halo (the focus-ring /
/// drop-shadow class) — for the scaled-halo skip-filter witness. Its halo ink
/// is drawn UNDER the ancestor's concat'd CTM, so under `scale(2)` the true
/// halo band reaches `2·HALO` past the mapped AABB. Fills
/// [`CLEAN_CHILD_TAG`].
struct CleanHaloLeaf;

/// The declared halo outset of [`CleanHaloLeaf`].
const HALO: f32 = 10.0;

impl Renderable for CleanHaloLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(CLEAN_CHILD_TAG));
    }
}
impl Widget for CleanHaloLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CleanHaloLeaf"
    }
    fn paint_overflow(&self) -> Insets {
        Insets::uniform(HALO)
    }
}

/// A clean sibling with no signal subscription. Fills [`DISJOINT_TAG`].
struct StaticDisjointLeaf;
impl Renderable for StaticDisjointLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(DISJOINT_TAG));
    }
}
impl Widget for StaticDisjointLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "StaticDisjointLeaf"
    }
}

/// The transform-declaring parent. Wraps the [`DirtyLeaf`] at [`CHILD_RECT`],
/// paints its OWN [`PARENT_TAG`] at its bounds (untransformed).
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

/// The ANIMATED-transform parent: `transform()` reads a `Signal<f32>` scale —
/// the exact idiom `paint_subtree` advertises at its `transform()` read (the
/// read happens under the parent's PaintOnly tracking guard, so a `scale.set`
/// marks ONLY this owner paint-dirty; the wrapped child stays CLEAN). Same
/// shape as [`TransformParent`] otherwise: wraps one child at [`CHILD_RECT`],
/// paints its OWN [`PARENT_TAG`] at its (untransformed) bounds.
struct AnimatedTransformParent {
    scale: Signal<f32>,
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
}
impl Renderable for AnimatedTransformParent {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(PARENT_TAG));
    }
}
impl Widget for AnimatedTransformParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "AnimatedTransformParent"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_scale = self.scale.clone();
            openapp_widget::MappingValue::computed(move |_bounds| {
                let s = input_scale.get();
                Affine::scale(s, s)
            })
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

/// Root: places the [`TransformParent`] at [`PANEL_RECT`] and the clean
/// [`StaticDisjointLeaf`] at [`DISJOINT_RECT`] (a SIBLING of the parent so its
/// own ink is never transformed).
struct Root {
    parent: Option<Box<dyn Widget>>,
    disjoint: Option<Box<dyn Widget>>,
    parent_id: Option<WidgetId>,
    disjoint_id: Option<WidgetId>,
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
        if let Some(id) = self.disjoint_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.parent.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.parent_id = Some(id);
        }
        if let Some(child) = self.disjoint.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.disjoint_id = Some(id);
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
        if let Some(id) = self.disjoint_id {
            children.push(StructuralChildPlacement::new(id, DISJOINT_RECT));
        }
        Some(StructuralPlacement::new(children))
    }
}

/// Mis-skip witness root: places the [`TransformParent`] (wrapping a CLEAN
/// child) at [`PANEL_RECT`] and a DIRTY [`DirtyLeaf`] sibling at `sib_rect` —
/// the sibling geometry decides which skip-filter arm the witness exercises
/// (overlapping the child's mapped ink, its scaled halo band, or nothing).
struct SiblingRoot {
    parent: Option<Box<dyn Widget>>,
    sibling: Option<Box<dyn Widget>>,
    sib_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    parent_id: Option<WidgetId>,
    sibling_id: Option<WidgetId>,
}
impl Renderable for SiblingRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SiblingRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SiblingRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.parent_id {
            out.push(id);
        }
        if let Some(id) = self.sibling_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.parent.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.parent_id = Some(id);
        }
        if let Some(child) = self.sibling.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.sibling_id = Some(id);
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
        if let Some(id) = self.sibling_id {
            children.push(StructuralChildPlacement::new(id, self.sib_rect));
        }
        Some(StructuralPlacement::new(children))
    }
}

// ── Engaged-frame drive ──────────────────────────────────────────────────────

/// Outcome of a warm→dirty→engaged sequence.
struct DirtyFrame {
    /// Fresh recorder for the ENGAGED (dirtied) frame.
    engaged: CtmClipRecorder,
    /// The global frame transform `G` captured from the WARM full frame
    /// (parent's own tag — deterministic across frames, cancels out).
    warm_global: Affine,
    /// The parent's committed identity-frame origin `o` (transform anchor).
    parent_origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    /// Exactly-one-dirty fixture sanity.
    dirty_widget_count: usize,
}

/// Build Root→[TransformParent(`xform`)→DirtyLeaf, StaticDisjointLeaf], warm the
/// tree (flag OFF, registers the PaintOnly edge + captures `G`), flip the
/// dirty-leaf signal, then paint an ENGAGED frame (flag ON) through a fresh
/// recorder.
#[allow(unsafe_code)]
fn drive_dirty_frame(xform: Affine) -> DirtyFrame {
    let _env_guard = engaged_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let saved = std::env::var(ENV_FLAG).ok();

    let scope = SignalScope::new();
    let out = scope.run(|| {
        let color = Signal::new(0xff_00_00_ffu32);

        let parent = TransformParent {
            xform,
            child: Some(Box::new(DirtyLeaf {
                color: color.clone(),
            }) as Box<dyn Widget>),
            child_id: None,
        };
        let root = Root {
            parent: Some(Box::new(parent) as Box<dyn Widget>),
            disjoint: Some(Box::new(StaticDisjointLeaf) as Box<dyn Widget>),
            parent_id: None,
            disjoint_id: None,
        };

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(741).unwrap()));
        let (root_id, _h) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime.layout(VIEWPORT);

        // Resolve ids + parent anchor.
        let mut root_kids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root resident")
            .children(&mut root_kids);
        let parent_id = root_kids[0];
        let disjoint_id = root_kids[1];
        let parent_origin = runtime
            .bounds_for_test_support()
            .get(parent_id)
            .expect("parent bounded")
            .origin;
        let mut parent_kids = Vec::new();
        runtime
            .arena()
            .get(parent_id)
            .expect("parent resident")
            .children(&mut parent_kids);
        let dirty_id = parent_kids[0];

        // ── Warm frame (flag OFF ⇒ full paint): registers the PaintOnly edge,
        //    clears dirty bits, and captures the global frame transform G from
        //    the parent's own (untransformed) tag.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        let mut warm = CtmClipRecorder::new();
        runtime.paint(&mut warm);
        let warm_global = warm
            .ctm_of(PARENT_TAG)
            .expect("warm frame: parent's own tag must paint (captures G)");

        // ── Dirty the child (PaintOnly write) + flush.
        color.set(0x00_ff_00_ffu32);
        let _ = runtime.flush_signals();

        let dirty_widget_count = {
            let mut n = 0usize;
            for id in [root_id, parent_id, dirty_id, disjoint_id] {
                if let Some(bits) = runtime.arena().dirty_bits_for(id) {
                    if bits.paint_dirty() {
                        n += 1;
                    }
                }
            }
            n
        };

        // ── Engaged frame (flag ON ⇒ partial repaint) through a fresh recorder.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let mut engaged = CtmClipRecorder::new();
        runtime.paint(&mut engaged);

        DirtyFrame {
            engaged,
            warm_global,
            parent_origin,
            dirty_widget_count,
        }
    });

    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    out
}

/// Build SiblingRoot→[TransformParent(`xform`)→`clean_child`,
/// DirtyLeaf@`sib_rect`], warm the tree (flag OFF: registers the SIBLING's
/// PaintOnly edge + captures `G`), flip the SIBLING's signal, then paint an
/// ENGAGED frame (flag ON) through a fresh recorder. The transformed child
/// stays CLEAN — whether it repaints is decided purely by the damage-bbox
/// intersect (`skip_self`); the caller picks the sibling geometry (and the
/// clean child's halo) to aim at one filter arm.
#[allow(unsafe_code)]
fn drive_dirty_sibling_frame(
    xform: Affine,
    sib_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    clean_child: Box<dyn Widget>,
) -> DirtyFrame {
    let _env_guard = engaged_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let saved = std::env::var(ENV_FLAG).ok();

    let scope = SignalScope::new();
    let out = scope.run(|| {
        let color = Signal::new(0xff_00_00_ffu32);

        let parent = TransformParent {
            xform,
            child: Some(clean_child),
            child_id: None,
        };
        let root = SiblingRoot {
            parent: Some(Box::new(parent) as Box<dyn Widget>),
            sibling: Some(Box::new(DirtyLeaf {
                color: color.clone(),
            }) as Box<dyn Widget>),
            sib_rect,
            parent_id: None,
            sibling_id: None,
        };

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(742).unwrap()));
        let (root_id, _h) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime.layout(VIEWPORT);

        // Resolve ids + parent anchor.
        let mut root_kids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root resident")
            .children(&mut root_kids);
        let parent_id = root_kids[0];
        let sibling_id = root_kids[1];
        let parent_origin = runtime
            .bounds_for_test_support()
            .get(parent_id)
            .expect("parent bounded")
            .origin;
        let mut parent_kids = Vec::new();
        runtime
            .arena()
            .get(parent_id)
            .expect("parent resident")
            .children(&mut parent_kids);
        let clean_id = parent_kids[0];

        // ── Warm frame (flag OFF ⇒ full paint): registers the sibling's
        //    PaintOnly edge, clears dirty bits, captures G.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        let mut warm = CtmClipRecorder::new();
        runtime.paint(&mut warm);
        let warm_global = warm
            .ctm_of(PARENT_TAG)
            .expect("warm frame: parent's own tag must paint (captures G)");

        // ── Dirty the SIBLING (PaintOnly write) + flush.
        color.set(0x00_ff_00_ffu32);
        let _ = runtime.flush_signals();

        let dirty_widget_count = {
            let mut n = 0usize;
            for id in [root_id, parent_id, clean_id, sibling_id] {
                if let Some(bits) = runtime.arena().dirty_bits_for(id) {
                    if bits.paint_dirty() {
                        n += 1;
                    }
                }
            }
            n
        };

        // ── Engaged frame (flag ON ⇒ partial repaint) through a fresh recorder.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let mut engaged = CtmClipRecorder::new();
        runtime.paint(&mut engaged);

        DirtyFrame {
            engaged,
            warm_global,
            parent_origin,
            dirty_widget_count,
        }
    });

    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    out
}

/// Viewport for the transform-VALUE-change witnesses — large enough that both
/// the OLD `E_old·r` band and the NEW `E_new·r` band of a `scale 2→3` change
/// fit on-screen (`scale(3)` maps the child to `(220,220)…(340,340)`).
const ANIM_VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

/// Build Root→[AnimatedTransformParent(scale `s_old`)→CleanLeaf,
/// StaticDisjointLeaf], warm the tree (flag OFF: the parent's `transform()`
/// read registers the PaintOnly edge on the OWNER + the end-of-frame snapshot
/// records `E_old`; captures `G`), write `s_new` into the SCALE signal (the
/// animated-transform idiom — dirties ONLY the owner, the child stays CLEAN),
/// then paint an ENGAGED frame (flag ON) through a fresh recorder.
#[allow(unsafe_code)]
fn drive_transform_change_frame(s_old: f32, s_new: f32) -> DirtyFrame {
    let _env_guard = engaged_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let saved = std::env::var(ENV_FLAG).ok();

    let scope = SignalScope::new();
    let out = scope.run(|| {
        let scale = Signal::new(s_old);

        let parent = AnimatedTransformParent {
            scale: scale.clone(),
            child: Some(Box::new(CleanLeaf) as Box<dyn Widget>),
            child_id: None,
        };
        let root = Root {
            parent: Some(Box::new(parent) as Box<dyn Widget>),
            disjoint: Some(Box::new(StaticDisjointLeaf) as Box<dyn Widget>),
            parent_id: None,
            disjoint_id: None,
        };

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(743).unwrap()));
        let (root_id, _h) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime.layout(ANIM_VIEWPORT);

        // Resolve ids + parent anchor.
        let mut root_kids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root resident")
            .children(&mut root_kids);
        let parent_id = root_kids[0];
        let disjoint_id = root_kids[1];
        let parent_origin = runtime
            .bounds_for_test_support()
            .get(parent_id)
            .expect("parent bounded")
            .origin;
        let mut parent_kids = Vec::new();
        runtime
            .arena()
            .get(parent_id)
            .expect("parent resident")
            .children(&mut parent_kids);
        let clean_id = parent_kids[0];

        // ── Warm frame (flag OFF ⇒ full paint): the parent's `transform()`
        //    read registers the OWNER's PaintOnly edge, the end-of-frame
        //    snapshot records `E_old`, dirty bits clear, G is captured.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        let mut warm = CtmClipRecorder::new();
        runtime.paint(&mut warm);
        let warm_global = warm
            .ctm_of(PARENT_TAG)
            .expect("warm frame: parent's own tag must paint (captures G)");

        // ── Animate: write the NEW scale (dirties ONLY the owner) + flush.
        scale.set(s_new);
        let _ = runtime.flush_signals();

        let dirty_widget_count = {
            let mut n = 0usize;
            for id in [root_id, parent_id, clean_id, disjoint_id] {
                if let Some(bits) = runtime.arena().dirty_bits_for(id) {
                    if bits.paint_dirty() {
                        n += 1;
                    }
                }
            }
            n
        };

        // ── Engaged frame (flag ON ⇒ partial repaint) through a fresh recorder.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let mut engaged = CtmClipRecorder::new();
        runtime.paint(&mut engaged);

        DirtyFrame {
            engaged,
            warm_global,
            parent_origin,
            dirty_widget_count,
        }
    });

    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    out
}

fn effective(o: openapp_geo::space::Point<openapp_geo::space::Committed>, t: Affine) -> Affine {
    Affine::translate(o.x, o.y)
        .compose(t)
        .compose(Affine::translate(-o.x, -o.y))
}

fn points_close(a: Point, b: Point, tol: f32) -> bool {
    (a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[test]
fn damage_dirtied_transformed_child_repaints_at_effective_transform() {
    on_main(|| {
        let t = Affine::scale(2.0, 2.0);
        let frame = drive_dirty_frame(t);

        // Fixture sanity: exactly one widget (the dirty leaf) is paint-dirty.
        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the dirty leaf) must be paint-dirty \
             after the PaintOnly write — got {}.",
            frame.dirty_widget_count
        );

        // (a) The dirtied child RE-RAN on the engaged partial-repaint frame
        //     (no mis-skip): its tag is present.
        assert!(
            frame.engaged.tag_present(DIRTY_TAG),
            "T-4 (a): the dirtied transformed child must RE-RUN its paint body on \
             the engaged partial-repaint frame — its tag is absent (mis-skipped)."
        );

        // (b) Its ink lands at E·r. RED pre-fix: the child re-runs but at its
        //     identity rect (transform is a dead method) ⇒ relative CTM = identity.
        let e = effective(frame.parent_origin, t);
        let c = frame
            .engaged
            .ctm_of(DIRTY_TAG)
            .expect("dirty child tag painted on engaged frame");
        let g_inv = frame
            .warm_global
            .invert()
            .expect("warm global transform G must be invertible");
        let relative = g_inv.compose(c);

        let corner = openapp_geo::space::Point::new(
            CHILD_RECT.origin.x + CHILD_RECT.size.width,
            CHILD_RECT.origin.y + CHILD_RECT.size.height,
        );
        let want = e.transform_point(corner);
        let got = relative.transform_point(corner);
        assert!(
            points_close(got, want, 0.05),
            "T-4 (b): on the engaged repaint the dirtied child's ink must land at \
             E·r. Child corner {corner:?} must map to {want:?} (E anchored at \
             parent origin {po:?}), but the recorded child CTM maps it to {got:?}. \
             Pre-fix the child re-runs at its identity rect — the skip_self filter \
             + damage set compare the UNtransformed rect — so the moved ink is \
             never produced. (relative CTM = {relarr:?}, E = {earr:?})",
            po = frame.parent_origin,
            relarr = relative.as_array(),
            earr = e.as_array(),
        );
    });
}

#[test]
fn damage_clean_disjoint_widget_still_skips() {
    on_main(|| {
        // Guard (GREEN both sides): the fix must not regress to damage-everything
        // when the damage set maps through M. A clean sibling disjoint from BOTH
        // the child's identity rect and its mapped ink stays skipped.
        let frame = drive_dirty_frame(Affine::scale(2.0, 2.0));

        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget must be paint-dirty — got {}.",
            frame.dirty_widget_count
        );
        assert!(
            frame.engaged.tag_present(DIRTY_TAG),
            "fixture: the dirty leaf must paint on the engaged frame."
        );
        assert!(
            !frame.engaged.tag_present(DISJOINT_TAG),
            "T-4 guard: the clean sibling disjoint from the dirtied child's ink \
             must be SKIPPED on the engaged partial-repaint frame (no \
             damage-everything regression) — its tag is present."
        );
    });
}

/// T-4 core (skip_self mapping) — a CLEAN child under a `scale(2)` ancestor
/// whose UNTRANSFORMED absolute identity rect `(100,100)…(140,140)` misses the
/// damage bbox, while its MAPPED ink `E·r = (160,160)…(240,240)` intersects it
/// (the dirty sibling sits at `(150,150)…(180,180)`). The engaged frame must
/// REPAINT the child (at `E·r`): the full-repaint path draws the child's ink
/// over the damaged band, so the partial path leaves that band stale if the
/// `skip_self` filter compares the identity rect. RED pre-fix — the additive
/// `rect − off + pin` window mapping never applies `M`, so the child
/// mis-skips and its tag is absent.
#[test]
fn skip_filter_repaints_clean_transformed_child_overlapping_mapped_ink() {
    on_main(|| {
        let t = Affine::scale(2.0, 2.0);
        let frame = drive_dirty_sibling_frame(t, SIB_RECT, Box::new(CleanLeaf));

        // Fixture sanity: exactly the SIBLING is paint-dirty.
        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the dirty sibling) must be paint-dirty \
             after the PaintOnly write — got {}.",
            frame.dirty_widget_count
        );
        assert!(
            frame.engaged.tag_present(DIRTY_TAG),
            "fixture: the dirty sibling must paint on the engaged frame."
        );

        // (a) The CLEAN transformed child re-paints — its mapped ink intersects
        //     the damage region even though its identity rect does not.
        assert!(
            frame.engaged.tag_present(CLEAN_CHILD_TAG),
            "T-4 (skip_self): a clean child under a transformed ancestor whose \
             MAPPED ink E·r intersects the damage region must REPAINT on the \
             engaged frame — its tag is absent (the filter compared the \
             UNTRANSFORMED identity rect and mis-skipped it)."
        );

        // (b) …and its ink lands at E·r (the T-2 bracket applies to the
        //     re-painted child too — position sanity, not the RED core).
        let e = effective(frame.parent_origin, t);
        let c = frame
            .engaged
            .ctm_of(CLEAN_CHILD_TAG)
            .expect("clean child tag painted on engaged frame");
        let g_inv = frame
            .warm_global
            .invert()
            .expect("warm global transform G must be invertible");
        let relative = g_inv.compose(c);
        let corner = openapp_geo::space::Point::new(
            CHILD_RECT.origin.x + CHILD_RECT.size.width,
            CHILD_RECT.origin.y + CHILD_RECT.size.height,
        );
        let want = e.transform_point(corner);
        let got = relative.transform_point(corner);
        assert!(
            points_close(got, want, 0.05),
            "T-4 (skip_self): the re-painted clean child's ink must land at E·r \
             — corner {corner:?} must map to {want:?}, got {got:?}."
        );
    });
}

/// T-4 core (damage-set mapping) — the DIRTIED transformed child's damage
/// contribution must be the 4-corner AABB of `M·rect`, not the identity rect:
/// the engaged multi-clip (`clip_to_damage_rects`) must cover the MAPPED ink
/// `E·r = (160,160)…(240,240)` (absolute identity rect `(100,100)…(140,140)`,
/// see [`SIB_RECT`]'s geometry note), or the Skia clip trims the re-painted
/// child's ink outside the identity rect and the moved band goes stale. RED
/// pre-fix — `map_content_rect_to_window` folds scroll offsets + sticky pins
/// but never an ancestor `E`, so the probe point deep in the mapped ink is
/// outside every damage rect.
#[test]
fn damage_set_maps_dirty_transformed_child_ink_through_effective_transform() {
    on_main(|| {
        let t = Affine::scale(2.0, 2.0);
        let frame = drive_dirty_frame(t);

        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the dirty leaf) must be paint-dirty \
             — got {}.",
            frame.dirty_widget_count
        );
        // Fixture sanity: the engaged frame ran the multi-clip path (partial
        // repaint engaged, damage set non-empty, not full-repaint).
        assert!(
            !frame.engaged.damage_clips.is_empty(),
            "fixture: the engaged frame must apply the damage multi-clip \
             (clip_to_damage_rects received no rects)."
        );

        // The probe sits deep inside the MAPPED ink (E·r spans 160…240 on both
        // axes; the 160…200 band is inside the 200×200 viewport) and far
        // outside the identity rect (100…140): covered post-fix, uncovered
        // pre-fix.
        let probe = openapp_geo::space::Point::new(170.0, 170.0);
        let covered = frame.engaged.damage_clips.iter().any(|r| r.contains(probe));
        assert!(
            covered,
            "T-4 (damage set): the dirtied transformed child's contribution must \
             map through M (4-corner AABB of E·rect) — probe {probe:?} inside \
             the mapped ink E·r = (160,160)…(240,240) is outside every damage \
             rect {rects:?} (the contribution was the UNTRANSFORMED identity \
             rect).",
            rects = frame.engaged.damage_clips,
        );
    });
}

/// T-4 fix (transform-VALUE-change promotion) — the ANIMATED-transform idiom
/// `paint_subtree` advertises at its `transform()` read: a `scale 2→3` signal
/// write dirties ONLY the transform OWNER, yet it moves the CLEAN child's ink
/// from `E_old·r = (160,160)…(240,240)` to `E_new·r = (220,220)…(340,340)` —
/// both bands escape the owner's own rect `(40,40)…(160,160)`. The engaged
/// partial frame must (a) damage BOTH bands (erase the stale one, admit the
/// fresh one through the multi-clip) and (b) REPAINT the clean child at
/// `E_new·r`. RED pre-fix: `compute_damage_set` contributes only the owner's
/// own identity bounds (a node's transform applies to its CHILDREN, not
/// itself), so the child's mapped ink never enters the damage set and its
/// `skip_self` mis-skips — stale `E_old` ink stays, `E_new` ink never draws.
#[test]
fn transform_value_change_repaints_children_old_and_new_bands() {
    on_main(|| {
        let frame = drive_transform_change_frame(2.0, 3.0);

        // Fixture sanity: exactly the OWNER is paint-dirty (the PaintOnly
        // edge registered at the paint-walk `transform()` read).
        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the transform OWNER) must be \
             paint-dirty after the scale-signal write — got {}.",
            frame.dirty_widget_count
        );
        // Fixture sanity: the engaged frame ran the multi-clip path.
        assert!(
            !frame.engaged.damage_clips.is_empty(),
            "fixture: the engaged frame must apply the damage multi-clip \
             (clip_to_damage_rects received no rects)."
        );

        // (a) The CLEAN child re-paints — its mapped ink moved even though
        //     nothing dirtied the child itself.
        assert!(
            frame.engaged.tag_present(CLEAN_CHILD_TAG),
            "T-4 (transform-value-change): the transform owner's CLEAN child \
             must REPAINT on the engaged frame after the owner's transform \
             changed (its ink moved from E_old·r to E_new·r) — its tag is \
             absent (the damage set held only the owner's own rect, so the \
             child mis-skipped and the moved band went stale)."
        );

        // (b) …and its ink lands at E_new·r (the live transform).
        let e_new = effective(frame.parent_origin, Affine::scale(3.0, 3.0));
        let c = frame
            .engaged
            .ctm_of(CLEAN_CHILD_TAG)
            .expect("clean child tag painted on engaged frame");
        let g_inv = frame
            .warm_global
            .invert()
            .expect("warm global transform G must be invertible");
        let relative = g_inv.compose(c);
        let corner = openapp_geo::space::Point::new(
            CHILD_RECT.origin.x + CHILD_RECT.size.width,
            CHILD_RECT.origin.y + CHILD_RECT.size.height,
        );
        let want = e_new.transform_point(corner);
        let got = relative.transform_point(corner);
        assert!(
            points_close(got, want, 0.05),
            "T-4 (transform-value-change): the re-painted child's ink must \
             land at E_new·r — corner {corner:?} must map to {want:?}, got \
             {got:?}."
        );

        // (c) The damage multi-clip covers BOTH bands: a probe in the
        //     OLD-band-exclusive region (inside E_old·r = 160…240, outside
        //     E_new·r = 220…340 and outside the owner's rect 40…160) and one
        //     in the NEW-band-exclusive region.
        let old_probe = openapp_geo::space::Point::new(170.0, 170.0);
        let new_probe = openapp_geo::space::Point::new(300.0, 300.0);
        for (label, probe) in [
            ("OLD (E_old·r, stale ink to erase)", old_probe),
            ("NEW (E_new·r, fresh ink to admit)", new_probe),
        ] {
            let covered = frame.engaged.damage_clips.iter().any(|r| r.contains(probe));
            assert!(
                covered,
                "T-4 (transform-value-change): the {label} band must enter \
                 the damage set when the owner's transform value changes — \
                 probe {probe:?} is outside every damage rect {rects:?}.",
                rects = frame.engaged.damage_clips,
            );
        }

        // (d) Tightness guard (GREEN both sides): the promotion must stay a
        //     SUBTREE promotion, not damage-everything — the clean sibling
        //     OUTSIDE the transformed subtree, disjoint from both bands and
        //     the owner's rect, stays skipped.
        assert!(
            !frame.engaged.tag_present(DISJOINT_TAG),
            "T-4 guard: the clean out-of-subtree sibling disjoint from the \
             owner's rect and from BOTH moved-ink bands must stay SKIPPED on \
             the engaged frame (the transform-change promotion must not \
             degrade to damage-everything) — its tag is present."
        );
    });
}

/// T-4 fix (transform-value-change, identity-reset arm) — animating the scale
/// BACK to identity (`2 → 1`) must still erase the OLD `E_old·r` band: after
/// the reset the child's ink returns to its identity rect
/// `(100,100)…(140,140)`, and the stale scaled ghost at
/// `E_old·r = (160,160)…(240,240)` is only cleared if the damage set covers
/// it. This pins the `transform_prev` snapshot channel specifically (post-
/// reset the LIVE transform is identity — nothing about the live tree knows
/// the old band existed). RED pre-fix: the owner contributes only its own
/// rect `(40…160)`, which misses the old-band-exclusive region.
#[test]
fn transform_reset_to_identity_erases_old_band() {
    on_main(|| {
        let frame = drive_transform_change_frame(2.0, 1.0);

        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the transform OWNER) must be \
             paint-dirty after the scale-signal write — got {}.",
            frame.dirty_widget_count
        );
        assert!(
            !frame.engaged.damage_clips.is_empty(),
            "fixture: the engaged frame must apply the damage multi-clip \
             (clip_to_damage_rects received no rects)."
        );

        // The child re-paints at its identity rect (relative CTM ≈ identity).
        assert!(
            frame.engaged.tag_present(CLEAN_CHILD_TAG),
            "T-4 (identity reset): the clean child must repaint after the \
             owner's transform resets to identity — its tag is absent."
        );
        let c = frame
            .engaged
            .ctm_of(CLEAN_CHILD_TAG)
            .expect("clean child tag painted on engaged frame");
        let g_inv = frame
            .warm_global
            .invert()
            .expect("warm global transform G must be invertible");
        let relative = g_inv.compose(c);
        let corner = openapp_geo::space::Point::new(
            CHILD_RECT.origin.x + CHILD_RECT.size.width,
            CHILD_RECT.origin.y + CHILD_RECT.size.height,
        );
        let got = relative.transform_point(corner);
        assert!(
            points_close(got, corner, 0.05),
            "T-4 (identity reset): the re-painted child's ink must land at \
             its identity rect (relative CTM ≈ identity) — corner {corner:?} \
             maps to {got:?}."
        );

        // THE RED CORE — the stale scaled band must be damaged for erasure.
        // Probe inside E_old·r = 160…240 but outside the owner's rect 40…160
        // and outside the child's identity rect 100…140. Only the
        // `transform_prev` snapshot can know this band existed.
        let old_probe = openapp_geo::space::Point::new(170.0, 170.0);
        let covered = frame
            .engaged
            .damage_clips
            .iter()
            .any(|r| r.contains(old_probe));
        assert!(
            covered,
            "T-4 (identity reset): the OLD E_old·r band must enter the damage \
             set when the owner's transform resets to identity (the stale \
             scaled ghost is otherwise never erased) — probe {old_probe:?} is \
             outside every damage rect {rects:?}.",
            rects = frame.engaged.damage_clips,
        );
    });
}

/// T-4 skip-filter TIGHTNESS guard (GREEN both sides) — a clean child UNDER a
/// transformed ancestor whose MAPPED ink misses the damage region must STILL
/// be skipped. The dirty sibling sits at `(4,4)…(24,24)`, disjoint from the
/// clean child's identity rect `(100,100)…(140,140)` AND its mapped ink
/// `E·r = (160,160)…(240,240)`. This blocks the conservative band-aid "never
/// skip when `has_transformed_ancestor`" from greening the mapped-ink mis-skip
/// witness above: the matrix arm must actually INTERSECT the mapped AABB, not
/// blanket-repaint transformed subtrees.
#[test]
fn skip_filter_still_skips_clean_transformed_child_when_mapped_ink_misses_damage() {
    on_main(|| {
        let far_rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(4.0, 4.0),
            size: Size {
                width: 20.0,
                height: 20.0,
            },
        };
        let frame =
            drive_dirty_sibling_frame(Affine::scale(2.0, 2.0), far_rect, Box::new(CleanLeaf));

        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the dirty sibling) must be \
             paint-dirty — got {}.",
            frame.dirty_widget_count
        );
        assert!(
            frame.engaged.tag_present(DIRTY_TAG),
            "fixture: the dirty sibling must paint on the engaged frame."
        );
        assert!(
            !frame.engaged.tag_present(CLEAN_CHILD_TAG),
            "T-4 tightness: a clean child under a transformed ancestor whose \
             MAPPED ink (and identity rect) is disjoint from the damage \
             region must stay SKIPPED on the engaged frame — its tag is \
             present (the matrix arm blanket-repaints transformed subtrees \
             instead of intersecting the mapped AABB)."
        );
    });
}

/// T-4 fix (skip-side halo inflate space) — the `paint_overflow()` halo is
/// drawn UNDER the ancestor's concat'd CTM, so under `scale(2)` a `HALO = 10`
/// child's true halo band reaches `2·HALO = 20` past the mapped AABB
/// `(160,160)…(240,240)`, i.e. out to `(140,140)…(260,260)`. The dirty
/// sibling at `(140,140)…(146,146)` lands ONLY in that gap band: inside the
/// scaled halo, outside `mapped ⊕ HALO = (150,150)…(250,250)`. The engaged
/// frame must REPAINT the clean halo child (the full-repaint path draws its
/// halo ink over the damaged band). RED pre-fix: the matrix arm inflated
/// AFTER the map — the post-map `+10` under-covers the scaled halo, so the
/// child false-skips (the exact class the filter must never produce).
/// Post-fix the arm inflates BEFORE the map, in the widget's own frame — the
/// same space `compute_damage_set` inflates in.
#[test]
fn skip_filter_repaints_clean_scaled_halo_child_when_damage_hits_only_scaled_halo_band() {
    on_main(|| {
        let gap_band_rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(140.0, 140.0),
            size: Size {
                width: 6.0,
                height: 6.0,
            },
        };
        let frame = drive_dirty_sibling_frame(
            Affine::scale(2.0, 2.0),
            gap_band_rect,
            Box::new(CleanHaloLeaf),
        );

        assert_eq!(
            frame.dirty_widget_count, 1,
            "fixture: exactly one widget (the dirty sibling) must be \
             paint-dirty — got {}.",
            frame.dirty_widget_count
        );
        assert!(
            frame.engaged.tag_present(DIRTY_TAG),
            "fixture: the dirty sibling must paint on the engaged frame."
        );
        assert!(
            frame.engaged.tag_present(CLEAN_CHILD_TAG),
            "T-4 (halo inflate space): a clean `paint_overflow` child under a \
             scale(2) ancestor whose ONLY damage intersection is the SCALED \
             halo band (damage {gap_band_rect:?} ⊂ M·(rect ⊕ overflow) = \
             (140,140)…(260,260), disjoint from mapped ⊕ overflow = \
             (150,150)…(250,250)) must REPAINT — its tag is absent (the \
             post-map inflate under-covered the scaled halo and false-skipped \
             it)."
        );
    });
}
