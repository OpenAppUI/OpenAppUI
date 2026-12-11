//! `CountingPainter` — a transparent [`crate::Painter`] tee that forwards
//! every trait method to an inner painter and counts the drawing operations
//! it issued.
//!
//! Headless frame transparency uses it as the paint-op meter behind
//! `openapp_platform::FrameReport::paint_ops`: the headless harness wraps
//! the frame's real [`crate::SkiaPainter`] in a `CountingPainter` for the
//! duration of `App::draw`, so the actual pixels still land on the Skia
//! surface (every call forwards) while the harness learns how many drawing
//! ops the frame issued — `0` on an idle-skipped paint, `> 0` when a widget
//! repainted.
//!
//! Only DRAWING operations bump the counter (`fill_*`, `stroke_*`,
//! `draw_paragraph[_cached]`, `draw_image[_cached]`, `fill_circle`,
//! `draw_shadow`, `push_layer`, `glass_rrect` and `fill_rect_effect`). Pure
//! canvas-state ops (`save`/`restore`/`translate`/`scale`/`rotate`/`clip_*`)
//! forward without counting, so the meter reflects "did this frame paint
//! anything", not transform bookkeeping.
//!
//! Per Q18 (__test-support exemption) this lives in `test_support`; production
//! is never routed through the tee.

use std::cell::Cell;
use std::sync::Arc;

use openapp_geo::Affine;

use crate::{
    Color, EffectParams, Image, ImageDecodeError, ImageHash, Paint, Painter, Paragraph, Path,
    Shadow, Stroke,
};

/// A [`Painter`] that wraps `&mut dyn Painter`, forwards every call, and
/// counts the drawing operations it issued. See the module docs.
pub struct CountingPainter<'a> {
    inner: &'a mut dyn Painter,
    /// Drawing-op count, readable through a shared borrow. Native metadata
    /// observation never increments this drawing count.
    count: Cell<usize>,
    native_fills: Option<(Vec<super::NativeFillProbe>, f32)>,
}

impl<'a> CountingPainter<'a> {
    /// Wrap `inner`, starting the drawing-op count at zero.
    pub fn new(inner: &'a mut dyn Painter) -> Self {
        Self {
            inner,
            count: Cell::new(0),
            native_fills: None,
        }
    }

    /// Attach opted-in harness probes and the actual native device scale.
    /// Ordinary counting uses no capture allocation or canvas query.
    pub fn with_native_fill_probes(
        mut self,
        probes: &[super::NativeFillProbe],
        scale: f32,
    ) -> Self {
        assert!(
            scale.is_finite() && scale > 0.0,
            "native fill observation requires the actual positive device scale"
        );
        if !probes.is_empty() {
            self.native_fills = Some((probes.to_vec(), scale));
        }
        self
    }

    #[cfg(feature = "skia")]
    fn observe_fill(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        let Some((probes, scale)) = &self.native_fills else {
            return;
        };
        let Paint::Solid(color) = paint else {
            return;
        };
        // Query the real backend CTM/clip just before forwarding the same draw.
        // No mirrored transform stack or capability escapes this scope.
        let native = self
            .inner
            .native_geometry_for_test()
            .expect("native fill observation requires a real Skia backend");
        let matrix = skia_safe::Matrix::new_all(
            native.matrix[0],
            native.matrix[1],
            native.matrix[2],
            native.matrix[3],
            native.matrix[4],
            native.matrix[5],
            native.matrix[6],
            native.matrix[7],
            native.matrix[8],
        );
        let input = skia_safe::Rect::from_xywh(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
        let (mapped, _) = matrix.map_rect(input);
        let normalize = |r: skia_safe::Rect| {
            openapp_geo::space::Rect::<openapp_geo::space::Window>::new(
                r.left / *scale,
                r.top / *scale,
                r.width() / *scale,
                r.height() / *scale,
            )
        };
        let clip = native.clip.map(|r| {
            normalize(skia_safe::Rect::from_xywh(
                r[0] as f32,
                r[1] as f32,
                (r[2] - r[0]) as f32,
                (r[3] - r[1]) as f32,
            ))
        });
        let fill = super::NativeRectFill {
            rect: normalize(mapped),
            clip,
            color: *color,
        };
        for probe in probes {
            probe.push(fill);
        }
    }
    #[cfg(not(feature = "skia"))]
    fn observe_fill(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
    ) {
        assert!(
            self.native_fills.is_none(),
            "native fill observation requires Skia"
        );
    }

    /// The number of drawing operations forwarded through this tee so far.
    pub fn count(&self) -> usize {
        self.count.get()
    }

    #[inline]
    fn bump(&self) {
        self.count.set(self.count.get() + 1);
    }
}

impl crate::painter::sealed::Painter for CountingPainter<'_> {
    #[cfg(feature = "__runtime-internal")]
    fn prepare_overlay_target(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
        crate::__private::prepare_overlay_target(self.inner)
    }
    #[cfg(feature = "__runtime-internal")]
    fn is_overlay_target(&self, _permit: crate::__private::CompositionPermit) -> bool {
        crate::__private::is_overlay_target(self.inner)
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_begin(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
        crate::__private::ink_begin(self.inner)
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_owner(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        owner: u64,
        phase: crate::ink::InkPhase,
        bounds: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    ) {
        crate::__private::ink_owner(self.inner, owner, phase, bounds);
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_scope(&mut self, _permit: crate::__private::CompositionPermit, key: Option<u64>) {
        crate::__private::ink_scope(self.inner, key);
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_pinned(&mut self, _permit: crate::__private::CompositionPermit, on: bool) {
        crate::__private::ink_pinned(self.inner, on);
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_take(
        &mut self,
        _permit: crate::__private::CompositionPermit,
    ) -> Option<Vec<crate::ink::InkEvent>> {
        crate::__private::ink_take(self.inner)
    }
    #[cfg(feature = "__runtime-internal")]
    fn shift_pixels(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        rect: crate::ink::DeviceRect,
        dx: i32,
        dy: i32,
    ) -> bool {
        crate::__private::shift_pixels(self.inner, rect, dx, dy)
    }
    #[cfg(feature = "__runtime-internal")]
    fn record_material(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        material: crate::BackdropMaterial,
        opacity: Option<f32>,
    ) -> bool {
        self.bump();
        if opacity.is_some() {
            self.bump();
        }
        crate::__private::begin_composition(self.inner, bounds, radius, material, opacity, false);
        true
    }
}
impl Painter for CountingPainter<'_> {
    // ── Canvas state (forwarded, NOT counted) ──────────────────────────
    fn save(&mut self) {
        self.inner.save();
    }
    fn restore(&mut self) {
        self.inner.restore();
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.inner.translate(dx, dy);
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.inner.scale(sx, sy);
    }
    fn rotate(&mut self, radians: f32) {
        self.inner.rotate(radians);
    }
    fn concat(&mut self, transform: Affine) {
        self.inner.concat(transform);
    }
    fn clip_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.inner.clip_rect(rect);
    }
    fn clip_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.inner.clip_rrect(rect, radius);
    }

    // ── Drawing ops (forwarded AND counted) ────────────────────────────
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.observe_fill(rect, paint);
        self.bump();
        self.inner.fill_rect(rect, paint);
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.bump();
        self.inner.fill_rrect(rect, radius, paint);
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.bump();
        self.inner.stroke_rect(rect, paint, stroke);
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.bump();
        self.inner.stroke_rrect(rect, radius, paint, stroke);
    }
    fn fill_path(&mut self, path: &Path, paint: &Paint) {
        self.bump();
        self.inner.fill_path(path, paint);
    }
    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.bump();
        self.inner.stroke_path(path, paint, stroke);
    }
    fn stroke_glyph(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.bump();
        self.inner.stroke_glyph(path, paint, stroke);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.bump();
        self.inner.fill_circle(center, radius, paint);
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_paragraph(paragraph, origin);
    }
    fn draw_paragraph_cached(
        &mut self,
        paragraph: Arc<dyn Paragraph>,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        // Forward to the inner cache-aware path (do NOT let the trait default
        // re-route through `draw_paragraph`, which would bypass the inner
        // painter's paragraph LRU).
        self.bump();
        self.inner.draw_paragraph_cached(paragraph, origin);
    }
    fn draw_recorded_paragraph(
        &mut self,
        paragraph: &crate::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_recorded_paragraph(paragraph, origin);
    }
    fn draw_recorded_paragraph_cached(
        &mut self,
        paragraph: crate::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_recorded_paragraph_cached(paragraph, origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_image(image, dst);
    }
    fn draw_image_cached(
        &mut self,
        key: ImageHash,
        decoder: &dyn Fn() -> Result<Image, ImageDecodeError>,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_image_cached(key, decoder, dst);
    }
    fn push_layer(&mut self, opacity: f32) {
        self.bump();
        self.inner.push_layer(opacity);
    }
    fn pop_layer(&mut self) {
        // The paired teardown of `push_layer`; forward without counting so a
        // layer bracket is one op, not two.
        self.inner.pop_layer();
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        self.bump();
        self.inner.draw_shadow(path, shadow);
    }

    fn fill_rect_effect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        params: &EffectParams,
    ) {
        self.bump();
        self.inner.fill_rect_effect(rect, params);
    }

    // ── Escape hatch + queries (forwarded) ─────────────────────────────
    fn cached_image_for_test(&mut self, key: ImageHash) -> Option<Image> {
        self.inner.cached_image_for_test(key)
    }
    fn native_geometry_for_test(&mut self) -> Option<super::NativeGeometry> {
        self.inner.native_geometry_for_test()
    }
    fn glyph_count_since_frame_start(&self) -> u32 {
        self.inner.glyph_count_since_frame_start()
    }
    fn fill_pixel_count_since_frame_start(&self) -> u64 {
        self.inner.fill_pixel_count_since_frame_start()
    }
    fn clear_active_clip(&mut self, color: Color) {
        // A whole-clip clear is a surface-lifecycle op (the frame-entry
        // background wipe), not a widget draw — forward without counting so an
        // idle frame that only clears reports `0` paint ops.
        self.inner.clear_active_clip(color);
    }
    fn clip_to_damage_rects(&mut self, rects: &[openapp_geo::Rect]) {
        self.inner.clip_to_damage_rects(rects);
    }
    fn target_retains_content(&self) -> bool {
        self.inner.target_retains_content()
    }
}

#[cfg(all(test, feature = "skia"))]
mod native_fill_controls {
    use super::*;
    use crate::test_support::{build_test_painter, NativeFillProbe};
    use openapp_geo::space::{Committed, Rect, Window};

    #[test]
    fn native_fill_uses_backend_transform_clip_and_device_scale_without_changing_counts() {
        let surface = skia_safe::surfaces::raster_n32_premul((160, 120)).unwrap();
        let mut backend = build_test_painter(surface);
        // The actual headless frame installs DPI before the counting tee.
        backend.scale(2.0, 2.0);
        let probe = NativeFillProbe::default();
        let color = Color::rgb(20, 160, 90);
        {
            let mut painter = CountingPainter::new(&mut backend)
                .with_native_fill_probes(std::slice::from_ref(&probe), 2.0);
            painter.clip_rect(Rect::<Committed>::new(10.0, 10.0, 20.0, 20.0));
            painter.translate(11.25, 7.5);
            painter.scale(1.5, 2.0);
            painter.fill_rect(
                Rect::<Committed>::new(3.125, 2.25, 9.5, 4.25),
                &Paint::Solid(color),
            );
            assert_eq!(
                painter.count(),
                1,
                "read-only observation cannot add a paint operation"
            );
        }
        let records = probe.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].color, color);
        assert_eq!(
            records[0].rect,
            Rect::<Window>::new(15.9375, 12.0, 14.25, 8.5)
        );
        assert_eq!(
            records[0].clip,
            Some(Rect::<Window>::new(10.0, 10.0, 20.0, 20.0))
        );
        assert_eq!(
            records[0].clipped_rect(),
            Some(Rect::<Window>::new(15.9375, 12.0, 14.0625, 8.5))
        );
    }

    #[test]
    fn unattached_probe_records_nothing_and_empty_backend_clip_stays_empty() {
        let surface = skia_safe::surfaces::raster_n32_premul((80, 60)).unwrap();
        let mut backend = build_test_painter(surface);
        let untouched = NativeFillProbe::default();
        let observed = NativeFillProbe::default();
        let rect = Rect::<Committed>::new(3.125, 4.5, 9.5, 8.25);
        let color = Paint::Solid(Color::rgb(210, 20, 170));
        {
            let mut painter = CountingPainter::new(&mut backend);
            painter.fill_rect(rect, &color);
            assert_eq!(painter.count(), 1);
        }
        assert!(untouched.records().is_empty());
        {
            let mut painter = CountingPainter::new(&mut backend)
                .with_native_fill_probes(std::slice::from_ref(&observed), 1.0);
            painter.clip_rect(Rect::<Committed>::new(0.0, 0.0, 0.0, 0.0));
            painter.fill_rect(rect, &color);
            assert_eq!(painter.count(), 1);
        }
        let records = observed.records();
        assert_eq!(
            records.len(),
            1,
            "the real draw was issued even when clipped"
        );
        assert!(records[0].clip.is_none());
        assert!(records[0].clipped_rect().is_none());
    }
}
