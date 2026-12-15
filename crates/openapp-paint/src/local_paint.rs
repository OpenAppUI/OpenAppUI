//! Owner-authorized local drawing. Native window controls are deliberately absent.
use crate::{
    Color, EffectParams, Image, ImageDecodeError, ImageHash, LinearGradient, Paint, Painter, Path,
    RadialGradient, RecordedParagraph, Shadow, Stroke,
};
use openapp_geo::{
    space::{Committed, Local, Point, Rect},
    Affine,
};
use std::{cell::RefCell, rc::Rc};

#[cfg(test)]
use crate::Paragraph;
#[cfg(test)]
use std::sync::Arc;

/// Opaque identity in one privately held owner domain. Numeric ids alone cannot
/// impersonate a key: equality also requires the same domain allocation.
#[derive(Clone)]
pub struct PaintOwnerKey {
    domain: Rc<()>,
    node: u64,
}
impl PaintOwnerKey {
    /// A framework derives this key from its private mounted-store identity.
    pub fn in_domain(domain: Rc<()>, node: u64) -> Self {
        Self { domain, node }
    }
    /// An explicit detached/export owner has its own identity namespace.
    pub fn unique() -> Self {
        Self {
            domain: Rc::new(()),
            node: 0,
        }
    }
    fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.domain, &other.domain) && self.node == other.node
    }
}
/// Private in the host's PaintCtx; a separate authority cannot open that host's
/// active owner. This carries permission only, never geometry or painter state.
#[derive(Clone, Default)]
pub struct PaintAuthority {
    active: Rc<RefCell<Option<PaintOwnerKey>>>,
}
impl PaintAuthority {
    /// Enter an actual host dispatch or explicit fixture. The guard restores
    /// the previous owner even when user painting unwinds.
    pub fn enter(&self, owner: Option<PaintOwnerKey>) -> PaintOwnerGuard {
        let previous = self.active.replace(owner);
        PaintOwnerGuard {
            active: self.active.clone(),
            previous,
        }
    }
    /// Read the current opaque owner to preserve it through delegated dispatch.
    pub fn current(&self) -> Option<PaintOwnerKey> {
        self.active.borrow().clone()
    }
    /// Validate a borrowed geometry capability against the current dispatch.
    pub fn assert_current(&self, owner: &PaintOwnerKey) {
        assert!(
            self.active
                .borrow()
                .as_ref()
                .is_some_and(|active| active.matches(owner)),
            "local paint geometry belongs to another owner or no owner is active"
        );
    }
    /// Install exactly one owner's committed origin, after checking permission.
    /// The adapter cannot reveal the native painter or return a retagged value.
    pub fn with_local<R>(
        &self,
        painter: &mut dyn Painter,
        owner: &PaintOwnerKey,
        origin: Point<Committed>,
        draw: impl FnOnce(&mut LocalPaintScope<'_>) -> R,
    ) -> R {
        self.assert_current(owner);
        let mut scope = LocalPaintScope::new(painter);
        scope.translate(origin.x, origin.y);
        draw(&mut scope)
    }
}
/// Restores owner identity on scope exit, including unwinding.
pub struct PaintOwnerGuard {
    active: Rc<RefCell<Option<PaintOwnerKey>>>,
    previous: Option<PaintOwnerKey>,
}
impl Drop for PaintOwnerGuard {
    fn drop(&mut self) {
        self.active.replace(self.previous.take());
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum SavedState {
    Save,
    Layer,
}

/// Drawing in the authorized owner's local frame. This is a concrete capability,
/// not a native Painter implementation. Materials and paths share the same space.
///
/// ```compile_fail
/// use openapp_paint::{LocalPaintScope, Paint, Color};
/// use openapp_geo::space::{Committed, Rect};
/// fn wrong(p: &mut LocalPaintScope<'_>) {
///     p.fill_rect(Rect::<Committed>::new(0.0,0.0,1.0,1.0), &Paint::Solid(Color::rgb(0,0,0)));
/// }
/// ```
/// ```compile_fail
/// use openapp_paint::LocalPaintScope;
/// fn escape(p: &mut LocalPaintScope<'_>) { p.skia_scope(); }
/// ```
/// ```compile_fail
/// use openapp_paint::{LocalPaintScope, Paint};
/// use openapp_geo::space::{Committed, Local, Rect};
/// fn wrong_material(p: &mut LocalPaintScope<'_>, paint: &Paint<Committed>) {
///     p.fill_rect(Rect::<Local>::new(0.0,0.0,1.0,1.0), paint);
/// }
/// ```
/// Low-level Paragraph implementations may not acquire this scope's backend.
/// ```compile_fail
/// use openapp_paint::{LocalPaintScope, Paragraph};
/// use openapp_geo::space::{Local, Point};
/// fn escape(scope: &mut LocalPaintScope<'_>, paragraph: &dyn Paragraph) {
///     scope.draw_paragraph(paragraph, Point::<Local>::ZERO);
/// }
/// ```
/// ```compile_fail
/// use std::sync::Arc;
/// use openapp_paint::{LocalPaintScope, Paragraph};
/// use openapp_geo::space::{Local, Point};
/// fn cached_escape(scope: &mut LocalPaintScope<'_>, paragraph: Arc<dyn Paragraph>) {
///     scope.draw_paragraph_cached(paragraph, Point::<Local>::ZERO);
/// }
/// ```
pub struct LocalPaintScope<'a> {
    painter: &'a mut dyn Painter,
    states: Vec<SavedState>,
}
impl<'a> LocalPaintScope<'a> {
    fn new(painter: &'a mut dyn Painter) -> Self {
        painter.save();
        Self {
            painter,
            states: Vec::new(),
        }
    }
    /// A nested drawing bracket restores all state even when its closure panics.
    pub fn with_save<R>(&mut self, draw: impl FnOnce(&mut LocalPaintScope<'_>) -> R) -> R {
        let mut nested = LocalPaintScope::new(self.painter);
        draw(&mut nested)
    }
    /// Push a callback-owned save frame; it cannot pop the authority's frame.
    pub fn save(&mut self) {
        self.painter.save();
        self.states.push(SavedState::Save);
    }
    /// Restore the most recent save. An unmatched restore is refused before it
    /// can escape the owner clip or translate.
    ///
    /// # Panics
    ///
    /// If the innermost open state is not a `save` (an unmatched `restore`).
    pub fn restore(&mut self) {
        assert!(
            self.states.last() == Some(&SavedState::Save),
            "local paint restore without matching save"
        );
        self.states.pop();
        self.painter.restore();
    }
    /// Draw or update `push_layer` in the authorized local frame.
    pub fn push_layer(&mut self, opacity: f32) {
        self.painter.push_layer(opacity);
        self.states.push(SavedState::Layer);
    }
    /// Draw or update `pop_layer` in the authorized local frame.
    ///
    /// # Panics
    ///
    /// If the innermost open state is not a layer (an unmatched `pop_layer`).
    pub fn pop_layer(&mut self) {
        assert!(
            self.states.last() == Some(&SavedState::Layer),
            "local paint pop_layer without matching layer"
        );
        self.states.pop();
        self.painter.pop_layer();
    }
    /// Draw or update `translate` in the authorized local frame.
    pub fn translate(&mut self, x: f32, y: f32) {
        self.painter.translate(x, y);
    }
    /// Draw or update `scale` in the authorized local frame.
    pub fn scale(&mut self, x: f32, y: f32) {
        self.painter.scale(x, y);
    }
    /// Draw or update `rotate` in the authorized local frame.
    pub fn rotate(&mut self, radians: f32) {
        self.painter.rotate(radians);
    }
    /// Draw or update `concat` in the authorized local frame.
    pub fn concat(&mut self, transform: Affine) {
        self.painter.concat(transform);
    }
    /// Draw or update `clip_rect` in the authorized local frame.
    pub fn clip_rect(&mut self, rect: Rect<Local>) {
        self.painter.clip_rect(lower_rect(rect));
    }
    /// Attach a URL to local content using the same current transform and clip.
    pub fn annotate_link(&mut self, rect: Rect<Local>, url: &str) {
        self.painter.annotate_link(lower_rect(rect), url);
    }
    /// Attach a native same-document destination using this local frame.
    pub fn annotate_destination_link(
        &mut self,
        rect: Rect<Local>,
        destination: crate::PdfDestination,
    ) {
        self.painter
            .annotate_destination_link(lower_rect(rect), destination);
    }
    /// Mark a destination using this local frame.
    pub fn annotate_destination(
        &mut self,
        point: Point<Local>,
        destination: crate::PdfDestination,
    ) {
        self.painter
            .annotate_destination(lower_point(point), destination);
    }
    /// Draw or update `clip_rrect` in the authorized local frame.
    pub fn clip_rrect(&mut self, rect: Rect<Local>, radius: f32) {
        self.painter.clip_rrect(lower_rect(rect), radius);
    }
    /// Draw or update `fill_rect` in the authorized local frame.
    pub fn fill_rect(&mut self, rect: Rect<Local>, paint: &Paint<Local>) {
        self.painter
            .fill_rect(lower_rect(rect), &lower_paint(paint));
    }
    /// Draw or update `fill_rrect` in the authorized local frame.
    pub fn fill_rrect(&mut self, rect: Rect<Local>, radius: f32, paint: &Paint<Local>) {
        self.painter
            .fill_rrect(lower_rect(rect), radius, &lower_paint(paint));
    }
    /// Draw or update `stroke_rect` in the authorized local frame.
    pub fn stroke_rect(&mut self, rect: Rect<Local>, paint: &Paint<Local>, stroke: &Stroke) {
        self.painter
            .stroke_rect(lower_rect(rect), &lower_paint(paint), stroke);
    }
    /// Draw or update `stroke_rrect` in the authorized local frame.
    pub fn stroke_rrect(
        &mut self,
        rect: Rect<Local>,
        radius: f32,
        paint: &Paint<Local>,
        stroke: &Stroke,
    ) {
        self.painter
            .stroke_rrect(lower_rect(rect), radius, &lower_paint(paint), stroke);
    }
    /// Draw or update `fill_path` in the authorized local frame.
    pub fn fill_path(&mut self, path: &Path<Local>, paint: &Paint<Local>) {
        self.painter
            .fill_path(&lower_path(path), &lower_paint(paint));
    }
    /// Draw or update `stroke_path` in the authorized local frame.
    pub fn stroke_path(&mut self, path: &Path<Local>, paint: &Paint<Local>, stroke: &Stroke) {
        self.painter
            .stroke_path(&lower_path(path), &lower_paint(paint), stroke);
    }
    /// Draw or update `fill_circle` in the authorized local frame.
    pub fn fill_circle(&mut self, center: Point<Local>, radius: f32, paint: &Paint<Local>) {
        self.painter
            .fill_circle(lower_point(center), radius, &lower_paint(paint));
    }
    /// Draw or update `draw_paragraph` in the authorized local frame.
    // Arbitrary paragraph programs run only in isolated RecordedParagraph
    // construction; cached replay likewise takes the data resource by value.
    pub fn draw_paragraph(&mut self, paragraph: &RecordedParagraph, origin: Point<Local>) {
        self.painter
            .draw_recorded_paragraph(paragraph, lower_point(origin));
    }
    /// Draw or update `draw_paragraph_cached` in the authorized local frame.
    pub fn draw_paragraph_cached(&mut self, paragraph: RecordedParagraph, origin: Point<Local>) {
        self.painter
            .draw_recorded_paragraph_cached(paragraph, lower_point(origin));
    }
    /// Draw or update `draw_image` in the authorized local frame.
    pub fn draw_image(&mut self, image: &Image, dst: Rect<Local>) {
        self.painter.draw_image(image, lower_rect(dst));
    }
    /// Draw or update `draw_image_cached` in the authorized local frame.
    pub fn draw_image_cached(
        &mut self,
        key: ImageHash,
        decoder: &dyn Fn() -> Result<Image, ImageDecodeError>,
        dst: Rect<Local>,
    ) {
        self.painter
            .draw_image_cached(key, decoder, lower_rect(dst));
    }
    /// Draw or update `draw_shadow` in the authorized local frame.
    pub fn draw_shadow(&mut self, path: &Path<Local>, shadow: &Shadow) {
        self.painter.draw_shadow(&lower_path(path), shadow);
    }

    /// Shader uniforms are application data in this same installed local frame.
    pub fn fill_rect_effect(&mut self, rect: Rect<Local>, params: &EffectParams) {
        self.painter.fill_rect_effect(lower_rect(rect), params);
    }
    /// Draw or update `glyph_count_since_frame_start` in the authorized local frame.
    pub fn glyph_count_since_frame_start(&self) -> u32 {
        self.painter.glyph_count_since_frame_start()
    }
    /// Draw or update `fill_pixel_count_since_frame_start` in the authorized local frame.
    pub fn fill_pixel_count_since_frame_start(&self) -> u64 {
        self.painter.fill_pixel_count_since_frame_start()
    }
    /// Draw or update `fill_local_rect` in the authorized local frame.
    pub fn fill_local_rect(&mut self, rect: Rect<Local>, color: Color) {
        self.fill_rect(rect, &Paint::Solid(color));
    }
}
impl Drop for LocalPaintScope<'_> {
    fn drop(&mut self) {
        while let Some(state) = self.states.pop() {
            match state {
                SavedState::Save => self.painter.restore(),
                SavedState::Layer => self.painter.pop_layer(),
            }
        }
        self.painter.restore();
    }
}
// Final primitive lowering only. These private helpers never return geometry
// to a caller. Local geometry and shader/path coordinates enter the SAME CTM.
fn lower_point(point: Point<Local>) -> Point<Committed> {
    Point::new(point.x, point.y)
}
pub(crate) fn lower_rect(rect: Rect<Local>) -> Rect<Committed> {
    Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}
pub(crate) fn lower_paint(paint: &Paint<Local>) -> Paint {
    match paint {
        Paint::Solid(color) => Paint::Solid(*color),
        Paint::LinearGradient(g) => Paint::LinearGradient(LinearGradient {
            start: lower_point(g.start),
            end: lower_point(g.end),
            stops: g.stops.clone(),
        }),
        Paint::RadialGradient(g) => Paint::RadialGradient(RadialGradient {
            center: lower_point(g.center),
            radius: g.radius,
            stops: g.stops.clone(),
        }),
        Paint::Image(image) => Paint::Image(image.clone()),
        Paint::Pattern(pattern) => Paint::Pattern(pattern.in_space()),
    }
}
pub(crate) fn lower_path(path: &Path<Local>) -> Path {
    #[cfg(not(feature = "skia"))]
    let _ = path;
    Path {
        #[cfg(feature = "skia")]
        skia: path.skia.clone(),
        _marker: core::marker::PhantomData,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::Size;
    struct Probe {
        frames: Vec<Affine>,
        map: Affine,
        calls: Vec<&'static str>,
        points: Vec<(f32, f32)>,
        gradients: Vec<((f32, f32), (f32, f32))>,
        paths: usize,
    }
    impl Default for Probe {
        fn default() -> Self {
            Self {
                frames: Vec::new(),
                map: Affine::IDENTITY,
                calls: Vec::new(),
                points: Vec::new(),
                gradients: Vec::new(),
                paths: 0,
            }
        }
    }
    impl crate::painter::sealed::Painter for Probe {}
    impl Painter for Probe {
        fn save(&mut self) {
            self.frames.push(self.map);
            self.calls.push("save");
        }
        fn restore(&mut self) {
            self.map = self.frames.pop().expect("native save");
            self.calls.push("restore");
        }
        fn translate(&mut self, x: f32, y: f32) {
            self.map = self.map.compose(Affine::translate(x, y));
        }
        fn scale(&mut self, x: f32, y: f32) {
            self.map = self.map.compose(Affine::scale(x, y));
        }
        fn rotate(&mut self, r: f32) {
            self.concat(Affine::rotate(r));
        }
        fn concat(&mut self, m: Affine) {
            self.map = self.map.compose(m);
        }
        fn clip_rect(&mut self, _: Rect<Committed>) {
            self.calls.push("clip");
        }
        fn clip_rrect(&mut self, _: Rect<Committed>, _: f32) {
            self.calls.push("clip_round");
        }
        fn fill_rect(&mut self, r: Rect<Committed>, p: &Paint) {
            self.calls.push("fill");
            let p0 = self.map.transform_point(r.origin);
            self.points.push((p0.x, p0.y));
            if let Paint::LinearGradient(g) = p {
                let a = self.map.transform_point(g.start);
                let b = self.map.transform_point(g.end);
                self.gradients.push(((a.x, a.y), (b.x, b.y)));
            }
        }
        fn fill_rrect(&mut self, r: Rect<Committed>, _: f32, p: &Paint) {
            self.fill_rect(r, p);
            self.calls.push("fill_round");
        }
        fn stroke_rect(&mut self, _: Rect<Committed>, _: &Paint, _: &Stroke) {
            self.calls.push("stroke");
        }
        fn stroke_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint, _: &Stroke) {
            self.calls.push("stroke_round");
        }
        fn fill_path(&mut self, p: &Path, _: &Paint) {
            self.calls.push("path");
            self.paths += 1;
            #[cfg(feature = "skia")]
            assert_eq!(p.bounds(), Some(Rect::new(2.0, 3.0, 5.0, 7.0)));
        }
        fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {
            self.calls.push("stroke_path");
        }
        fn fill_circle(&mut self, _: Point<Committed>, _: f32, _: &Paint) {
            self.calls.push("circle");
        }
        fn draw_paragraph(&mut self, _: &dyn Paragraph, _: Point<Committed>) {
            self.calls.push("paragraph");
        }
        fn draw_paragraph_cached(&mut self, _: Arc<dyn Paragraph>, _: Point<Committed>) {
            self.calls.push("paragraph_cached");
        }
        fn draw_recorded_paragraph(&mut self, _: &RecordedParagraph, _: Point<Committed>) {
            self.calls.push("paragraph");
        }
        fn draw_recorded_paragraph_cached(&mut self, _: RecordedParagraph, _: Point<Committed>) {
            self.calls.push("paragraph_cached");
        }
        fn draw_image(&mut self, _: &Image, _: Rect<Committed>) {
            self.calls.push("image");
        }
        fn draw_image_cached(
            &mut self,
            _: ImageHash,
            _: &dyn Fn() -> Result<Image, ImageDecodeError>,
            _: Rect<Committed>,
        ) {
            self.calls.push("image_cached");
        }
        fn push_layer(&mut self, _: f32) {
            self.frames.push(self.map);
            self.calls.push("layer");
        }
        fn pop_layer(&mut self) {
            self.map = self.frames.pop().expect("native layer");
            self.calls.push("pop_layer");
        }
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {
            self.calls.push("shadow");
        }

        fn fill_rect_effect(&mut self, _: Rect<Committed>, _: &EffectParams) {
            self.calls.push("effect");
        }
    }
    struct Text;
    impl crate::__private::ParagraphSeal for Text {}
    impl Paragraph for Text {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: 5.0,
                height: 7.0,
            }
        }
        fn record(&self, _: &mut crate::ParagraphRecorder) {}
    }
    #[test]
    fn local_scope_lowers_geometry_materials_paths_and_cached_operations_together() {
        let authority = PaintAuthority::default();
        let key = PaintOwnerKey::unique();
        let _owner = authority.enter(Some(key.clone()));
        let outer = Affine::scale(2.0, 3.0).compose(Affine::translate(-4.0, -5.0));
        let mut p = Probe {
            map: outer,
            ..Probe::default()
        };
        authority.with_local(&mut p, &key, Point::new(10.0, 20.0), |p| {
            let rect = Rect::<Local>::new(2.0, 3.0, 5.0, 7.0);
            let color = Color::rgb(1, 2, 3);
            let gradient = Paint::LinearGradient(LinearGradient {
                start: rect.origin,
                end: Point::new(7.0, 10.0),
                stops: vec![(0.0, color), (1.0, Color::rgb(4, 5, 6))],
            });
            p.fill_rect(rect, &gradient);
            let radial = Paint::RadialGradient(RadialGradient {
                center: rect.origin,
                radius: 4.0,
                stops: vec![(0.0, color)],
            });
            p.fill_rrect(rect, 2.0, &radial);
            p.stroke_rect(rect, &gradient, &Stroke::default());
            p.stroke_rrect(rect, 2.0, &gradient, &Stroke::default());
            let path = crate::PathBuilder::<Local>::new().rect(rect).build();
            p.fill_path(&path, &gradient);
            p.stroke_path(&path, &radial, &Stroke::default());
            p.draw_shadow(&path, &Shadow::NONE);
            p.fill_circle(rect.origin, 2.0, &gradient);
            p.clip_rect(rect);
            p.clip_rrect(rect, 2.0);
            let text = Text.recorded();
            p.draw_paragraph(&text, rect.origin);
            p.draw_paragraph_cached(text, rect.origin);
            p.draw_image(&Image::default(), rect);
            p.draw_image_cached(
                ImageHash([0; 32]),
                &|| panic!("cache override must receive decoder"),
                rect,
            );
            p.fill_rect_effect(rect, &EffectParams::new("", vec![], color));
        });
        let a = outer.transform_point(Point::<Committed>::new(12.0, 23.0));
        let b = outer.transform_point(Point::<Committed>::new(17.0, 30.0));
        assert_eq!(p.points[0], (a.x, a.y));
        assert_eq!(p.gradients, vec![((a.x, a.y), (b.x, b.y))]);
        for op in [
            "fill_round",
            "stroke",
            "stroke_round",
            "path",
            "stroke_path",
            "shadow",
            "circle",
            "clip",
            "clip_round",
            "paragraph",
            "paragraph_cached",
            "image",
            "image_cached",
            "effect",
        ] {
            assert!(p.calls.contains(&op), "missing {op}");
        }
        assert_eq!(p.paths, 1);
        assert_eq!(p.map, outer);
        assert!(p.frames.is_empty());
    }
    #[test]
    fn owner_mismatch_same_numeric_node_and_no_owner_refuse_before_canvas_mutation() {
        let authority = PaintAuthority::default();
        let key = PaintOwnerKey::in_domain(Rc::new(()), 7);
        let wrong = PaintOwnerKey::in_domain(Rc::new(()), 7);
        let mut p = Probe::default();
        let attempt = |p: &mut Probe, k: &PaintOwnerKey| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                authority.with_local(p, k, Point::new(0.0, 0.0), |_| {})
            }))
        };
        assert!(attempt(&mut p, &key).is_err());
        {
            let _owner = authority.enter(Some(key.clone()));
            assert!(attempt(&mut p, &wrong).is_err());
        }
        assert!(authority.current().is_none());
        assert!(p.calls.is_empty());
    }
    #[test]
    fn local_restore_cannot_escape_owner_and_unwind_restores_nested_layers() {
        let authority = PaintAuthority::default();
        let key = PaintOwnerKey::unique();
        let _owner = authority.enter(Some(key.clone()));
        let mut p = Probe::default();
        let original = p.map;
        authority.with_local(&mut p, &key, Point::new(10.0, 20.0), |scope| {
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.restore())).is_err()
            );
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.with_save(
                    |nested| {
                        nested.translate(99.0, 99.0);
                        nested.push_layer(0.5);
                        nested.save();
                        panic!("user callback");
                    }
                )))
                .is_err()
            );
            scope.fill_rect(
                Rect::new(2.0, 3.0, 1.0, 1.0),
                &Paint::Solid(Color::rgb(0, 0, 0)),
            );
            scope.push_layer(0.5);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.restore())).is_err()
            );
            scope.pop_layer();
        });
        assert_eq!(p.points, vec![(12.0, 23.0)]);
        assert_eq!(p.map, original);
        assert!(p.frames.is_empty());
        assert_eq!(p.calls.iter().filter(|c| **c == "layer").count(), 2);
        assert_eq!(p.calls.iter().filter(|c| **c == "pop_layer").count(), 2);
    }
}
