//! Test-only actual-frame scene observation; forwarding never substitutes ink.
//! The text companion is diagnostic attribution, not the scene equality oracle.
mod replay;
use crate::{
    Color, EffectParams, Image, ImageDecodeError, ImageHash, Paint, Painter, Paragraph, Path,
    Shadow, Stroke,
};
use openapp_geo::Affine;
use replay::Command;
pub use replay::RecordedScene;
use std::sync::Arc;

/// An explicit operation with the actual native transform and clip envelope.
#[derive(Clone, Debug)]
pub struct SceneOperation {
    /// Operation name and complete facade operands.
    pub operation: String,
    /// Actual native transform immediately before the operation.
    pub matrix: [f32; 9],
    /// Actual device clip envelope (not a substitute for a shaped clip).
    pub clip: Option<[i32; 4]>,
}
/// Transparent facade recorder with a text-only attribution companion.
pub struct SceneRecorder<'a> {
    inner: &'a mut dyn Painter,
    text: &'a mut dyn Painter,
    operations: Vec<SceneOperation>,
    text_ops: usize,
    scene: RecordedScene,
}
impl<'a> SceneRecorder<'a> {
    /// Wrap actual native drawing and a same-size text-only diagnostic target.
    pub fn new(inner: &'a mut dyn Painter, text: &'a mut dyn Painter) -> Self {
        Self {
            inner,
            text,
            operations: Vec::new(),
            text_ops: 0,
            scene: RecordedScene::default(),
        }
    }
    /// Consume the observation after the real App::draw finishes.
    pub fn finish(self) -> (Vec<SceneOperation>, usize, RecordedScene) {
        assert_eq!(
            self.operations.len(),
            self.scene.operation_count(),
            "every actual operation needs a typed replay command"
        );
        (self.operations, self.text_ops, self.scene)
    }
    fn record(&mut self, operation: String) {
        let native = self
            .inner
            .native_geometry_for_test()
            .expect("scene oracle requires an actual Skia backend");
        let (matrix, clip) = (native.matrix, native.clip);
        self.scene.initial_matrix.get_or_insert(matrix);
        self.operations.push(SceneOperation {
            operation,
            matrix,
            clip,
        });
    }
}
impl crate::painter::sealed::Painter for SceneRecorder<'_> {
    #[cfg(feature = "__runtime-internal")]
    fn prepare_overlay_target(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
        self.record("prepare_overlay_target".into());
        let actual = crate::__private::prepare_overlay_target(self.inner);
        let after = self
            .inner
            .native_geometry_for_test()
            .expect("actual composite target");
        self.scene
            .commands
            .push(Command::Overlay(actual, after.matrix));
        assert_eq!(actual, crate::__private::prepare_overlay_target(self.text));
        actual
    }
    #[cfg(feature = "__runtime-internal")]
    fn is_overlay_target(&self, _permit: crate::__private::CompositionPermit) -> bool {
        crate::__private::is_overlay_target(self.inner)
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
        self.record(format!(
            "material {bounds:?} {radius:?} {material:?} {opacity:?}"
        ));
        if let Some(opacity) = opacity {
            self.text.push_layer(opacity);
        }
        self.scene
            .commands
            .push(Command::Material(bounds, radius, material, opacity));
        crate::__private::begin_composition(self.inner, bounds, radius, material, opacity, false);
        true
    }
}
impl Painter for SceneRecorder<'_> {
    // ── Canvas state (forwarded, NOT counted) ──────────────────────────
    fn save(&mut self) {
        self.record("save".into());
        self.scene.commands.push(Command::Save);
        self.text.save();
        self.inner.save();
    }
    fn restore(&mut self) {
        self.record("restore".into());
        self.scene.commands.push(Command::Restore);
        self.text.restore();
        self.inner.restore();
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.record(format!("translate {dx:?} {dy:?}"));
        self.scene.commands.push(Command::Translate(dx, dy));
        self.text.translate(dx, dy);
        self.inner.translate(dx, dy);
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.record(format!("scale {sx:?} {sy:?}"));
        self.scene.commands.push(Command::Scale(sx, sy));
        self.text.scale(sx, sy);
        self.inner.scale(sx, sy);
    }
    fn rotate(&mut self, radians: f32) {
        self.record(format!("rotate {radians:?}"));
        self.scene.commands.push(Command::Rotate(radians));
        self.text.rotate(radians);
        self.inner.rotate(radians);
    }
    fn concat(&mut self, transform: Affine) {
        self.record(format!("concat {transform:?}"));
        self.scene.commands.push(Command::Concat(transform));
        self.text.concat(transform);
        self.inner.concat(transform);
    }
    fn clip_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.record(format!("clip_rect {rect:?}"));
        self.scene.commands.push(Command::ClipRect(rect));
        self.text.clip_rect(rect);
        self.inner.clip_rect(rect);
    }
    fn clip_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.record(format!("clip_rrect {rect:?} {radius:?}"));
        self.scene.commands.push(Command::ClipRounded(rect, radius));
        self.text.clip_rrect(rect, radius);
        self.inner.clip_rrect(rect, radius);
    }

    // ── Drawing ops (forwarded AND counted) ────────────────────────────
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.record(format!("fill_rect {rect:?} {paint:?}"));
        self.scene
            .commands
            .push(Command::FillRect(rect, paint.clone()));
        self.inner.fill_rect(rect, paint);
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.record(format!("fill_rrect {rect:?} {radius:?} {paint:?}"));
        self.scene
            .commands
            .push(Command::FillRounded(rect, radius, paint.clone()));
        self.inner.fill_rrect(rect, radius, paint);
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.record(format!("stroke_rect {rect:?} {paint:?} {stroke:?}"));
        self.scene
            .commands
            .push(Command::StrokeRect(rect, paint.clone(), *stroke));
        self.inner.stroke_rect(rect, paint, stroke);
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.record(format!(
            "stroke_rrect {rect:?} {radius:?} {paint:?} {stroke:?}"
        ));
        self.scene
            .commands
            .push(Command::StrokeRounded(rect, radius, paint.clone(), *stroke));
        self.inner.stroke_rrect(rect, radius, paint, stroke);
    }
    fn fill_path(&mut self, path: &Path, paint: &Paint) {
        self.record(format!("fill_path {path:?} {paint:?}"));
        self.scene
            .commands
            .push(Command::FillPath(path.clone(), paint.clone()));
        self.inner.fill_path(path, paint);
    }
    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.record(format!("stroke_path {path:?} {paint:?} {stroke:?}"));
        self.scene
            .commands
            .push(Command::StrokePath(path.clone(), paint.clone(), *stroke));
        self.inner.stroke_path(path, paint, stroke);
    }
    fn stroke_glyph(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.record(format!("stroke_glyph {path:?} {paint:?} {stroke:?}"));
        self.scene
            .commands
            .push(Command::StrokeGlyph(path.clone(), paint.clone(), *stroke));
        self.inner.stroke_glyph(path, paint, stroke);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.record(format!("fill_circle {center:?} {radius:?} {paint:?}"));
        self.scene
            .commands
            .push(Command::Circle(center, radius, paint.clone()));
        self.inner.fill_circle(center, radius, paint);
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.record(format!(
            "draw_paragraph {origin:?} {:?} {:?}",
            paragraph.intrinsic_size(),
            paragraph.cache_key()
        ));
        self.scene
            .commands
            .push(Command::Paragraph(paragraph.recorded(), origin));
        self.text_ops += 1;
        self.text.draw_paragraph(paragraph, origin);
        self.inner.draw_paragraph(paragraph, origin);
    }
    fn draw_paragraph_cached(
        &mut self,
        paragraph: Arc<dyn Paragraph>,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.record(format!(
            "draw_paragraph_cached {origin:?} {:?} {:?}",
            paragraph.intrinsic_size(),
            paragraph.cache_key()
        ));
        self.scene
            .commands
            .push(Command::Paragraph(paragraph.recorded(), origin));
        self.text_ops += 1;
        self.text.draw_paragraph_cached(paragraph.clone(), origin);
        // Forward to the inner cache-aware path (do NOT let the trait default
        // re-route through `draw_paragraph`, which would bypass the inner
        // painter's paragraph LRU).
        self.inner.draw_paragraph_cached(paragraph, origin);
    }
    fn draw_recorded_paragraph(
        &mut self,
        paragraph: &crate::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.record(format!(
            "draw_recorded_paragraph {origin:?} {:?} {:?}",
            paragraph.intrinsic_size(),
            paragraph.cache_key()
        ));
        self.scene
            .commands
            .push(Command::Paragraph(paragraph.clone(), origin));
        self.text_ops += 1;
        self.text.draw_recorded_paragraph(paragraph, origin);
        self.inner.draw_recorded_paragraph(paragraph, origin);
    }
    fn draw_recorded_paragraph_cached(
        &mut self,
        paragraph: crate::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.record(format!(
            "draw_recorded_paragraph_cached {origin:?} {:?} {:?}",
            paragraph.intrinsic_size(),
            paragraph.cache_key()
        ));
        self.scene
            .commands
            .push(Command::Paragraph(paragraph.clone(), origin));
        self.text_ops += 1;
        self.text
            .draw_recorded_paragraph_cached(paragraph.clone(), origin);
        self.inner.draw_recorded_paragraph_cached(paragraph, origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.record(format!(
            "draw_image {dst:?} {}x{}",
            image.width(),
            image.height()
        ));
        self.scene.commands.push(Command::Image(image.clone(), dst));
        self.inner.draw_image(image, dst);
    }
    fn draw_image_cached(
        &mut self,
        key: ImageHash,
        decoder: &dyn Fn() -> Result<Image, ImageDecodeError>,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.record(format!("draw_image_cached {dst:?} {key:?}"));
        self.inner.draw_image_cached(key, decoder, dst);
        self.scene
            .commands
            .push(match self.inner.cached_image_for_test(key) {
                Some(image) => Command::Image(image, dst),
                None => Command::MissingImage,
            });
    }
    fn push_layer(&mut self, opacity: f32) {
        self.record(format!("push_layer {opacity:?}"));
        self.scene.commands.push(Command::PushLayer(opacity));
        self.text.push_layer(opacity);
        self.inner.push_layer(opacity);
    }
    fn pop_layer(&mut self) {
        self.record("pop_layer".into());
        self.scene.commands.push(Command::PopLayer);
        self.text.pop_layer();
        // The paired teardown of `push_layer`; forward without counting so a
        // layer bracket is one op, not two.
        self.inner.pop_layer();
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        self.record(format!("draw_shadow {path:?} {shadow:?}"));
        self.scene
            .commands
            .push(Command::Shadow(path.clone(), *shadow));
        self.inner.draw_shadow(path, shadow);
    }

    fn fill_rect_effect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        params: &EffectParams,
    ) {
        self.record(format!("fill_rect_effect {rect:?} {params:?}"));
        self.scene
            .commands
            .push(Command::Effect(rect, params.clone()));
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
        self.record(format!("clear_active_clip {color:?}"));
        self.scene.commands.push(Command::Clear(color));
        self.text.clear_active_clip(Color::rgba(0, 0, 0, 0));
        // A whole-clip clear is a surface-lifecycle op (the frame-entry
        // background wipe), not a widget draw — forward without counting so an
        // idle frame that only clears reports `0` paint ops.
        self.inner.clear_active_clip(color);
    }
    fn clip_to_damage_rects(&mut self, rects: &[openapp_geo::Rect]) {
        self.record(format!("clip_to_damage_rects {rects:?}"));
        self.scene.commands.push(Command::Damage(rects.to_vec()));
        self.text.clip_to_damage_rects(rects);
        self.inner.clip_to_damage_rects(rects);
    }
    fn target_retains_content(&self) -> bool {
        self.inner.target_retains_content()
    }
}

/// Retained plain observations, populated at the existing harness draw seam.
#[derive(Clone, Default)]
pub struct SceneProbe(std::rc::Rc<std::cell::RefCell<ProbeState>>);
#[derive(Default)]
struct ProbeState {
    frame: SceneFrame,
    retained: Option<crate::WindowPainterState>,
}
/// Read-only metadata and diagnostic text bytes from one actual frame.
#[derive(Default)]
pub struct SceneFrame {
    /// Complete explicit facade operation sequence.
    pub operations: Vec<SceneOperation>,
    /// Number of actual paragraph submissions, including empty runs.
    pub text_ops: usize,
    /// Same-size text-only diagnostic raster; never the scene equality oracle.
    pub text_pixels: Vec<u8>,
    /// Immutable explicit submissions of this actual draw.
    pub scene: RecordedScene,
}
impl SceneProbe {
    /// Borrow plain observations after a tick; no painter or callback escapes.
    pub fn frame(&self) -> std::cell::Ref<'_, SceneFrame> {
        std::cell::Ref::map(self.0.borrow(), |state| &state.frame)
    }
    /// Internal test-driver seam. The recorder sits below CountingPainter so
    /// native state queries cannot manufacture reported application work.
    #[doc(hidden)]
    pub fn observe_frame(
        &self,
        actual: &mut dyn Painter,
        size: (u32, u32),
        scale: f32,
        force_full_clear: bool,
        draw: impl FnOnce(&mut dyn Painter),
    ) {
        let mut state = self
            .0
            .borrow_mut()
            .retained
            .take()
            .unwrap_or_else(|| crate::WindowPainterState::for_test_raster(size));
        if force_full_clear {
            state.arm_full_clear_for_test();
        }
        let mut text =
            crate::SkiaPainter::begin_test_frame_into(state, size, scale, Color::rgba(0, 0, 0, 0));
        let mut recorder = SceneRecorder::new(actual, &mut text);
        draw(&mut recorder);
        let (operations, text_ops, scene) = recorder.finish();
        let mut state = text.end_test_frame_into();
        let surface = state
            .surface_mut_for_test()
            .expect("retained diagnostic surface");
        let info = skia_safe::ImageInfo::new(
            (size.0 as i32, size.1 as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut text_pixels = vec![0; size.0 as usize * size.1 as usize * 4];
        assert!(surface.read_pixels(&info, &mut text_pixels, size.0 as usize * 4, (0, 0)));
        *self.0.borrow_mut() = ProbeState {
            frame: SceneFrame {
                operations,
                text_ops,
                text_pixels,
                scene,
            },
            retained: Some(state),
        };
    }
}
