//! `MockPainter` — recording [`crate::Painter`] implementation for
//! cross-crate paint-call assertions.
//!
//! This module lives in
//! `openapp-paint` (published via the `__test-support` feature, not as
//! per-test-binary scaffolding) so the seam tests
//! in `openapp-widget/tests/seam_*.rs` and `openapp-paint/tests/
//! seam_*.rs` can share one canonical recording painter.
//!
//! Per Q18 (__test-support exemption) the `test_support` module is the
//! sanctioned home for cross-crate test scaffolding that must leak
//! foreign or otherwise-unstable types in its public signatures —
//! `MockPainter` itself does not leak any foreign type, but the
//! exemption is the precedent for cross-crate test-only `pub`
//! surfaces. The `openapp-widgets/tests/common/mod.rs` MockPainter
//! definition is now a re-export of this canonical type to keep its
//! existing test surface untouched (a single source of truth for the mock).

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use crate::{
    Color, EffectParams, Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke,
};

/// One element of the call sequence recorded by [`MockPainter`].
///
/// Carries enough information for tests to assert on shapes
/// (background fills under the right corner radius, shadows drawn
/// before backgrounds, divider lines of the right thickness) AND on
/// the post-bounds rect each widget received from the runtime.
#[derive(Clone, Debug)]
pub enum PaintCall {
    /// `Painter::fill_rect(rect, paint)`.
    FillRect {
        /// The bounding rect.
        rect: Rect,
        /// The fill paint.
        paint: Paint,
    },
    /// `Painter::fill_rrect(rect, radius, paint)`.
    FillRrect {
        /// The bounding rect.
        rect: Rect,
        /// Corner radius in logical pixels.
        radius: f32,
        /// The fill paint.
        paint: Paint,
    },
    /// `Painter::stroke_rrect(rect, radius, paint)`. Captures the
    /// bounding rect, the corner radius, and the stroke paint so border
    /// tests can assert the stroke honors the widget's `corner_radius`
    /// and stroke color. (The `Stroke` argument — width / cap / join — is
    /// not recorded, so only these three fields are observable here.)
    StrokeRrect {
        /// The bounding rect.
        rect: Rect,
        /// Corner radius in logical pixels.
        radius: f32,
        /// The stroke paint.
        paint: Paint,
    },
    /// `Painter::draw_shadow(...)`. Path contents are not captured.
    DrawShadow {
        /// The shadow shape.
        shadow: Shadow,
    },
    /// `Painter::draw_paragraph(_, origin)`. Captures the paragraph's
    /// intrinsic size at draw-time (the only structural property
    /// reachable through the object-safe [`Paragraph`] trait surface)
    /// plus the origin point. The intrinsic size doubles as the
    /// "non-empty" indicator for the LaidOutParagraph→Widget label
    /// seam (#6) — a shaped paragraph reports a non-zero intrinsic
    /// size; an empty `LaidOutParagraph::new_empty()` reports zero.
    DrawParagraph {
        /// The origin where the paragraph was drawn.
        origin: Point,
        /// Intrinsic size from `Paragraph::intrinsic_size()`.
        intrinsic_size: openapp_geo::Size,
    },
    /// `Painter::push_layer(opacity)` — the OPEN of a group-composite
    /// layer (Skia `save_layer_alpha_f`). Captures the opacity so a
    /// group-opacity witness can assert the runtime bracketed a subtree
    /// at the cascaded `computed.opacity` value (e.g. `0.5`).
    ///
    /// Before phase5.8-StyleCascade this variant is never produced by
    /// the runtime's `paint_subtree` (no group-opacity bracket exists);
    /// it is recorded here only when a widget/runtime calls
    /// [`crate::Painter::push_layer`]. The pre-existing per-element leaf
    /// opacity (`image.rs`) and the future runtime group bracket both
    /// flow through here. Paired with [`PaintCall::PopLayer`]; a
    /// balanced subtree records one `PopLayer` per `PushLayer`.
    PushLayer {
        /// The layer opacity in `[0.0, 1.0]`.
        opacity: f32,
    },
    /// `Painter::pop_layer()` — the CLOSE of a group-composite layer
    /// (Skia `restore()`). The LIFO counterpart of
    /// [`PaintCall::PushLayer`].
    PopLayer,
    /// Internal persistence boundary of a legacy retained renderer.
    BeginOverlayPhase,
    /// Resolved style material recorded before its foreground content.
    Material {
        /// The bounding rect (post-bounds, as passed).
        rect: Rect,
        /// Corner radius in logical pixels (as passed).
        radius: f32,
        /// The glass parameters, recorded by owned value UNALTERED.
        params: crate::BackdropMaterial,
    },
    /// `Painter::stroke_path(path, paint, stroke)` — recorded first-class
    /// (2026-07-18, the ProgressSpinner arc redesign) so stroked-arc
    /// witnesses can discriminate geometry: the spinner's rotating arc
    /// starts at a phase-dependent point, so the recorded path's first
    /// `MoveTo` advances as the rotation ticks (the rotation-reaches-paint
    /// witness) and the loading-button differential can count spinner arcs
    /// instead of the retired blade `FillRrect`s.
    StrokePath {
        /// The stroked path, cloned verbatim.
        path: crate::Path,
        /// The stroke paint.
        paint: Paint,
        /// The stroke parameters (width/cap/join).
        stroke: crate::Stroke,
    },
    /// Any other call we don't care to differentiate at this granularity.
    Other,
}

impl PaintCall {
    /// If this call is a [`PaintCall::FillRrect`] or
    /// [`PaintCall::FillRect`], return its bounding rect.
    pub fn rect(&self) -> Option<Rect> {
        match self {
            PaintCall::FillRect { rect, .. } | PaintCall::FillRrect { rect, .. } => Some(*rect),
            _ => None,
        }
    }

    /// If this call is a [`PaintCall::DrawParagraph`], return its
    /// origin point.
    pub fn paragraph_origin(&self) -> Option<Point> {
        match self {
            PaintCall::DrawParagraph { origin, .. } => Some(*origin),
            _ => None,
        }
    }

    /// If this call is a [`PaintCall::DrawParagraph`], return the
    /// captured intrinsic size of the paragraph.
    pub fn paragraph_intrinsic_size(&self) -> Option<openapp_geo::Size> {
        match self {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(*intrinsic_size),
            _ => None,
        }
    }

    /// If this call has a fill paint (rect or rrect), return it.
    pub fn fill_paint(&self) -> Option<&Paint> {
        match self {
            PaintCall::FillRect { paint, .. } | PaintCall::FillRrect { paint, .. } => Some(paint),
            _ => None,
        }
    }

    /// If this call is a [`PaintCall::PushLayer`], return its opacity.
    pub fn push_layer_opacity(&self) -> Option<f32> {
        match self {
            PaintCall::PushLayer { opacity } => Some(*opacity),
            _ => None,
        }
    }

    /// `true` for a [`PaintCall::PushLayer`] (group-composite open).
    pub fn is_push_layer(&self) -> bool {
        matches!(self, PaintCall::PushLayer { .. })
    }

    /// `true` for a [`PaintCall::PopLayer`] (group-composite close).
    pub fn is_pop_layer(&self) -> bool {
        matches!(self, PaintCall::PopLayer)
    }
}

/// **Additive text-identity side-channel** (phase7.7 FT-10) — one recorded
/// `draw_paragraph` call, carrying enough to assert WHICH text was painted, not
/// just its geometry.
///
/// The `PaintCall::DrawParagraph` variant deliberately captures only
/// `origin` + `intrinsic_size` (the sole structural property reachable through
/// the object-safe [`Paragraph`] trait at that variant's introduction). Some
/// witnesses — the SheetView header-label proof, say — must assert the EXACT
/// glyph string a band painted (that column 0's header reads `"A"`, column 27's
/// reads `"AB"`), which a size/position capture cannot discriminate. This record
/// is a PARALLEL, additive channel populated in [`Painter::draw_paragraph`]
/// alongside the unchanged `PaintCall` push: it reads the trait's
/// [`Paragraph::cache_key`] (which, for the canonical
/// `openapp_text::LaidOutParagraph`, fingerprints the exact `(text, family,
/// size, color, …)` inputs — so two paragraphs built from the same string +
/// style compare equal) and [`Paragraph::glyph_count`] (the char count). A
/// witness matches a captured record's [`cache_key`](Self::cache_key) against a
/// reference paragraph built from a known string to prove the exact label.
#[derive(Clone, Debug)]
pub struct ParagraphRecord {
    /// The origin where the paragraph was drawn (mirrors the `PaintCall`).
    pub origin: Point,
    /// Intrinsic size from `Paragraph::intrinsic_size()` (mirrors the
    /// `PaintCall`; a witness reads `.width` to compute a centered label's
    /// expected x-origin).
    pub intrinsic_size: openapp_geo::Size,
    /// The paragraph's rendering-input fingerprint from
    /// [`Paragraph::cache_key`], or `None` for a cache-bypass paragraph. Two
    /// paragraphs built from the same `(text, family, size, color, max_width)`
    /// map to the SAME key — the load-bearing text-identity oracle.
    pub cache_key: Option<PaintCacheKey>,
    /// Approximate glyph (char) count from [`Paragraph::glyph_count`] — cheap
    /// discriminant of label LENGTH (a single letter `"A"` vs the AA-rollover
    /// `"AB"`, or row `"1"` vs scrolled `"101"`), independent of the key match.
    pub glyph_count: u32,
    /// The paragraph's INK box from [`Paragraph::ink_bounds`], in the
    /// paragraph's own coordinates (add [`origin`](Self::origin) for the
    /// painted box). A witness that pins where a label LOOKS centred reads
    /// this rather than the advance box: for a lone glyph or a pair of
    /// initials the two differ by the side bearings and the missing descender.
    pub ink_bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    /// The paragraph's cap band from [`Paragraph::text_box_trim_insets`] —
    /// `(top, bottom)` insets into the advance box. The band a control label
    /// is centred on, so a centring witness can state its invariant
    /// about the same band the paint path used.
    pub trim_insets: (f32, f32),
}

/// **Additive runtime-effect side-channel** (C1) — one recorded
/// `fill_rect_effect` call, carrying the fill rect + the full
/// [`EffectParams`] (SkSL source, uniforms, fallback) so a headless witness can
/// assert that a runtime EFFECT — not a plain fill — was issued, and with which
/// shader + uniforms.
///
/// This is a PARALLEL, additive channel (mirroring [`ParagraphRecord`]): the
/// [`MockPainter::fill_rect_effect`] override pushes one of these AND a
/// [`PaintCall::Other`] marker onto the ordered `calls` stream (so the op still
/// appears in order + call-count), leaving every existing `PaintCall` assertion
/// untouched. A dedicated [`PaintCall`] variant was deliberately NOT added — the
/// enum is matched exhaustively by many downstream test crates, and an additive
/// side-channel keeps the op's full identity without perturbing them.
#[derive(Clone, Debug)]
pub struct EffectRecord {
    /// The fill rect (post-bounds, as passed).
    pub rect: Rect,
    /// The runtime-effect parameters, recorded by owned value UNALTERED
    /// (SkSL source + uniforms + fallback color).
    pub params: EffectParams,
}

/// One recorded `Painter::stroke_rect` — an **additive side-channel**
/// ([`MockPainter::stroke_rects`]) beside the [`PaintCall::Other`] marker the
/// call still pushes onto `calls` (same reasoning as [`EffectRecord`]: no new
/// `PaintCall` variant, so no exhaustive downstream match and no `Other` count
/// moves). Carries what a witness needs to check a sharp-cornered border's
/// ink — the rect and the paint — plus where the call sits in `calls`.
#[derive(Clone, Debug)]
pub struct StrokeRectRecord {
    /// Index of this call's [`PaintCall::Other`] marker in
    /// [`MockPainter::calls`], so a witness can place it in the stream (e.g.
    /// before or after the overlay phase).
    pub call_index: usize,
    /// The stroked rect, as passed.
    pub rect: Rect,
    /// The stroke paint, as passed.
    pub paint: Paint,
}

/// One recorded `Painter::fill_circle` — an additive side-channel
/// ([`MockPainter::circles`]) beside the [`PaintCall::Other`] marker the call
/// still pushes onto `calls` (the [`StrokeRectRecord`] reasoning): a knob's
/// fill (a slider thumb) is observable without a new `PaintCall` variant.
#[derive(Clone, Debug)]
pub struct CircleRecord {
    /// Index of this call's [`PaintCall::Other`] marker in
    /// [`MockPainter::calls`].
    pub call_index: usize,
    /// The circle's center, as passed.
    pub center: Point,
    /// The circle's radius, as passed.
    pub radius: f32,
    /// The fill paint, as passed.
    pub paint: Paint,
}

/// One [`crate::Painter::stroke_glyph`] call: the stroke is
/// recorded on `calls` as the [`PaintCall::StrokePath`] it draws, and this
/// side channel names that call as a GLYPH (ink), not a border or rule.
#[derive(Clone, Debug)]
pub struct GlyphStrokeRecord {
    /// Index of this call's [`PaintCall::StrokePath`] in [`MockPainter::calls`].
    pub call_index: usize,
}

/// One transform / clip op the [`MockPainter::ops`] channel records.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaintOp {
    /// `Painter::save()`.
    Save,
    /// `Painter::restore()`.
    Restore,
    /// `Painter::translate(dx, dy)`.
    Translate(f32, f32),
    /// `Painter::scale(sx, sy)`.
    Scale(f32, f32),
    /// `Painter::rotate(radians)`.
    Rotate(f32),
    /// `Painter::clip_rect(rect)`.
    ClipRect(Rect),
    /// `Painter::clip_rrect(rect, radius)`.
    ClipRrect(Rect, f32),
}

/// One recorded transform / clip op — an additive side channel
/// ([`MockPainter::ops`]) beside the [`PaintCall::Other`] marker the call still
/// pushes onto `calls` (the [`StrokeRectRecord`] reasoning). A `concat` arrives
/// as the translate / rotate / scale steps the trait default decomposes it into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpRecord {
    /// Index of this call's [`PaintCall::Other`] marker in [`MockPainter::calls`].
    pub call_index: usize,
    /// The op, with its arguments as passed.
    pub op: PaintOp,
}

/// One step of [`MockPainter::ordered`]: a transform / clip op, or any other
/// recorded call, in invocation order.
#[derive(Clone, Debug)]
pub enum Recorded {
    /// A transform / clip op (from [`MockPainter::ops`]).
    Op(PaintOp),
    /// Any call that is not a transform / clip op (`PaintCall::Other` markers of
    /// the other side channels included).
    Call(PaintCall),
}

/// Recording painter — pushes every drawing call into a `Vec<PaintCall>`
/// for later assertion.
///
/// Construct via [`MockPainter::new`] or [`MockPainter::default`]; pass
/// to a widget's `paint(...)` body via a [`crate::Painter`] trait
/// object (`&mut painter as &mut dyn Painter`); read back the
/// [`MockPainter::calls`] sequence and assert on its contents.
pub struct MockPainter {
    /// Recorded call sequence in invocation order.
    pub calls: Vec<PaintCall>,
    /// **Additive text-identity side-channel** (phase7.7 FT-10) — one
    /// [`ParagraphRecord`] per `draw_paragraph`, in invocation order, carrying
    /// the paragraph's `cache_key`/`glyph_count` so a witness can assert the
    /// EXACT painted string (not just the `PaintCall`'s geometry). Purely
    /// additive: `calls` is unchanged, so every existing `PaintCall` assertion
    /// is untouched.
    pub paragraph_records: Vec<ParagraphRecord>,
    /// Destination rectangles passed to `draw_image`, in invocation order.
    pub image_rects: Vec<Rect>,
    /// **Additive runtime-effect side-channel** (C1) — one [`EffectRecord`] per
    /// `fill_rect_effect`, in invocation order, carrying the rect + full
    /// [`EffectParams`]. Purely additive alongside `calls` (which gets a
    /// [`PaintCall::Other`] marker per effect call for stream ordering).
    pub effect_calls: Vec<EffectRecord>,
    /// **Additive stroke-rect side-channel** — one [`StrokeRectRecord`] per
    /// `stroke_rect`, in invocation order; `calls` keeps its
    /// [`PaintCall::Other`] marker per call for stream ordering.
    pub stroke_rects: Vec<StrokeRectRecord>,
    /// **Additive circle side-channel** — one [`CircleRecord`] per
    /// `fill_circle`, in invocation order; `calls` keeps its
    /// [`PaintCall::Other`] marker per call.
    pub circles: Vec<CircleRecord>,
    /// **Glyph side-channel** — one [`GlyphStrokeRecord`] per
    /// `stroke_glyph`, naming its `StrokePath` in `calls` as a glyph.
    pub glyph_strokes: Vec<GlyphStrokeRecord>,
    /// **Transform / clip side channel** — one [`OpRecord`] per save /
    /// restore / translate / scale / rotate / clip_rect / clip_rrect; `calls`
    /// keeps its [`PaintCall::Other`] marker per call.
    pub ops: Vec<OpRecord>,
    /// **Damage-clip side channel** — one entry per
    /// `clip_to_damage_rects` call, its rect set as passed (grouping kept). The
    /// hook is a trait no-op, so it pushes nothing onto `calls`.
    pub damage_clips: Vec<Vec<openapp_geo::Rect>>,
    /// **Clip-clear side channel** — one colour per `clear_active_clip`.
    /// Like the damage clip, it pushes nothing onto `calls`.
    pub clears: Vec<Color>,
    /// The [`Painter::target_retains_content`] answer; set with
    /// [`MockPainter::retains_content`] (default `true`, the trait's default).
    retains: bool,
}

impl MockPainter {
    /// Construct an empty recording painter.
    pub fn new() -> Self {
        Self {
            calls: Vec::new(),
            paragraph_records: Vec::new(),
            image_rects: Vec::new(),
            effect_calls: Vec::new(),
            stroke_rects: Vec::new(),
            circles: Vec::new(),
            glyph_strokes: Vec::new(),
            ops: Vec::new(),
            damage_clips: Vec::new(),
            clears: Vec::new(),
            retains: true,
        }
    }

    /// This painter, answering `retains` from [`Painter::target_retains_content`]
    /// (`false` models a target that keeps no pixels between frames, which the
    /// runtime full-walks).
    pub fn retains_content(mut self, retains: bool) -> Self {
        self.retains = retains;
        self
    }

    /// Every recorded call in invocation order, the transform / clip ops in
    /// place of their `PaintCall::Other` markers.
    pub fn ordered(&self) -> Vec<Recorded> {
        let mut ops = self.ops.iter().peekable();
        self.calls
            .iter()
            .enumerate()
            .map(
                |(index, call)| match ops.next_if(|record| record.call_index == index) {
                    Some(record) => Recorded::Op(record.op),
                    None => Recorded::Call(call.clone()),
                },
            )
            .collect()
    }

    /// Every flattened `clip_to_damage_rects` rect, in call order (the
    /// [`damage_clips`](Self::damage_clips) groups joined).
    pub fn damage_rects(&self) -> Vec<openapp_geo::Rect> {
        self.damage_clips.iter().flatten().copied().collect()
    }

    /// The solid colour of every `fill_rect`, in call order (a gradient or
    /// image fill is skipped) — the leaf-tag oracle of the damage witnesses.
    pub fn fill_rect_colors(&self) -> Vec<Color> {
        self.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRect {
                    paint: Paint::Solid(c),
                    ..
                } => Some(*c),
                _ => None,
            })
            .collect()
    }

    fn record_op(&mut self, op: PaintOp) {
        self.ops.push(OpRecord {
            call_index: self.calls.len(),
            op,
        });
        self.calls.push(PaintCall::Other);
    }

    /// Number of recorded calls (any variant).
    pub fn call_count(&self) -> usize {
        self.calls.len()
    }

    /// Iterator over recorded paragraph calls (post-bounds origin +
    /// captured intrinsic size). Used by seam #2 + #6 spy assertions.
    pub fn paragraph_calls(&self) -> impl Iterator<Item = (Point, openapp_geo::Size)> + '_ {
        self.calls.iter().filter_map(|c| match c {
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } => Some((*origin, *intrinsic_size)),
            _ => None,
        })
    }

    /// Recorded [`ParagraphRecord`]s (origin + intrinsic size + `cache_key` +
    /// `glyph_count`) in `draw_paragraph` invocation order — the additive
    /// text-identity side-channel (phase7.7 FT-10). A witness reads this to
    /// assert the EXACT string a paint band drew (matching a record's
    /// `cache_key` against a reference paragraph built from a known string),
    /// which the geometry-only [`PaintCall::DrawParagraph`] cannot express.
    pub fn paragraph_records(&self) -> &[ParagraphRecord] {
        &self.paragraph_records
    }

    /// Recorded [`EffectRecord`]s (rect + [`EffectParams`]) in
    /// `fill_rect_effect` invocation order — the additive runtime-effect
    /// side-channel (C1). A headless witness reads this to assert a runtime
    /// EFFECT was issued (not a plain fill), with which SkSL + uniforms.
    pub fn effect_calls(&self) -> &[EffectRecord] {
        &self.effect_calls
    }

    /// Iterator over recorded rect-fill calls (rect + paint). Used by
    /// seam #5 (theme→widget) to verify the button's background fill
    /// carries the theme's base background color.
    pub fn rect_fill_calls(&self) -> impl Iterator<Item = (Rect, &Paint)> + '_ {
        self.calls.iter().filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
                Some((*rect, paint))
            }
            _ => None,
        })
    }
}

impl Default for MockPainter {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::painter::sealed::Painter for MockPainter {
    #[cfg(feature = "__runtime-internal")]
    fn prepare_overlay_target(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
        self.calls.push(PaintCall::BeginOverlayPhase);
        false
    }
    #[cfg(feature = "__runtime-internal")]
    fn record_material(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        rect: Rect,
        radius: f32,
        params: crate::BackdropMaterial,
        opacity: Option<f32>,
    ) -> bool {
        if let Some(opacity) = opacity {
            self.calls.push(PaintCall::PushLayer { opacity });
        }
        self.calls.push(PaintCall::Material {
            rect,
            radius,
            params,
        });
        true
    }
}
impl Painter for MockPainter {
    fn save(&mut self) {
        self.record_op(PaintOp::Save);
    }
    fn restore(&mut self) {
        self.record_op(PaintOp::Restore);
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.record_op(PaintOp::Translate(dx, dy));
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.record_op(PaintOp::Scale(sx, sy));
    }
    fn rotate(&mut self, radians: f32) {
        self.record_op(PaintOp::Rotate(radians));
    }
    fn clip_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.record_op(PaintOp::ClipRect(rect));
    }
    fn clip_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.record_op(PaintOp::ClipRrect(rect, radius));
    }
    fn clip_to_damage_rects(&mut self, rects: &[openapp_geo::Rect]) {
        self.damage_clips.push(rects.to_vec());
    }
    fn clear_active_clip(&mut self, color: Color) {
        self.clears.push(color);
    }
    fn target_retains_content(&self) -> bool {
        self.retains
    }
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.calls.push(PaintCall::FillRect {
            rect,
            paint: paint.clone(),
        });
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.calls.push(PaintCall::FillRrect {
            rect,
            radius,
            paint: paint.clone(),
        });
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
        _: &Stroke,
    ) {
        self.stroke_rects.push(StrokeRectRecord {
            call_index: self.calls.len(),
            rect,
            paint: paint.clone(),
        });
        self.calls.push(PaintCall::Other);
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
        _: &Stroke,
    ) {
        self.calls.push(PaintCall::StrokeRrect {
            rect,
            radius,
            paint: paint.clone(),
        });
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {
        self.calls.push(PaintCall::Other);
    }
    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.calls.push(PaintCall::StrokePath {
            path: path.clone(),
            paint: paint.clone(),
            stroke: *stroke,
        });
    }
    fn stroke_glyph(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.glyph_strokes.push(GlyphStrokeRecord {
            call_index: self.calls.len(),
        });
        self.stroke_path(path, paint, stroke);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.circles.push(CircleRecord {
            call_index: self.calls.len(),
            center,
            radius,
            paint: paint.clone(),
        });
        self.calls.push(PaintCall::Other);
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let intrinsic_size = paragraph.intrinsic_size();
        self.calls.push(PaintCall::DrawParagraph {
            origin,
            intrinsic_size,
        });
        // Additive text-identity side-channel (phase7.7 FT-10) — record the
        // paragraph's fingerprint alongside the unchanged `PaintCall` so a
        // witness can assert WHICH string was painted. Does not perturb `calls`.
        self.paragraph_records.push(ParagraphRecord {
            origin,
            intrinsic_size,
            cache_key: paragraph.cache_key(),
            glyph_count: paragraph.glyph_count(),
            ink_bounds: paragraph.ink_bounds(),
            trim_insets: paragraph.text_box_trim_insets(),
        });
    }
    fn draw_recorded_paragraph(
        &mut self,
        paragraph: &crate::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let intrinsic_size = paragraph.intrinsic_size();
        self.calls.push(PaintCall::DrawParagraph {
            origin,
            intrinsic_size,
        });
        // Additive text-identity side-channel (phase7.7 FT-10) — record the
        // paragraph's fingerprint alongside the unchanged `PaintCall` so a
        // witness can assert WHICH string was painted. Does not perturb `calls`.
        self.paragraph_records.push(ParagraphRecord {
            origin,
            intrinsic_size,
            cache_key: paragraph.cache_key(),
            glyph_count: paragraph.glyph_count(),
            ink_bounds: paragraph.ink_bounds(),
            trim_insets: paragraph.text_box_trim_insets(),
        });
    }
    fn draw_image(
        &mut self,
        _: &Image,
        dest: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.image_rects.push(dest);
        self.calls.push(PaintCall::Other);
    }
    fn push_layer(&mut self, opacity: f32) {
        self.calls.push(PaintCall::PushLayer { opacity });
    }
    fn pop_layer(&mut self) {
        self.calls.push(PaintCall::PopLayer);
    }
    fn draw_shadow(&mut self, _: &Path, shadow: &Shadow) {
        self.calls.push(PaintCall::DrawShadow { shadow: *shadow });
    }

    fn fill_rect_effect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        params: &EffectParams,
    ) {
        // C1 — record the op VERBATIM in the additive side-channel (full
        // EffectParams: SkSL + uniforms + fallback), and push a `PaintCall::Other`
        // marker onto the ordered stream so the effect appears in call order +
        // call-count. Overriding the trait's fallback-fill DEFAULT (which would
        // record a plain `FillRect` and lose the op's identity + payload) is the
        // whole point of this method — a witness must be able to prove a runtime
        // EFFECT, not a solid fill, was issued.
        self.effect_calls.push(EffectRecord {
            rect,
            params: params.clone(),
        });
        self.calls.push(PaintCall::Other);
    }
}

/// Convenience: extract the solid-color of a [`Paint::Solid`] paint,
/// or `None` for non-solid paints. Seam #5 uses this to assert the
/// button's background fill matches `ButtonTheme::light().base.background`'s
/// solid blue.
pub fn paint_solid_color(p: &Paint) -> Option<Color> {
    match p {
        Paint::Solid(c) => Some(*c),
        _ => None,
    }
}
