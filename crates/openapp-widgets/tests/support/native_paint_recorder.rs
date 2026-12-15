//! Native-window observations at Runtime::paint's actual painter boundary.
//! Records drawing submissions, not post-clip raster coverage.
use openapp_geo::{
    space::{Committed, Point, Rect, Window},
    Affine,
};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{
    Color, Image, Paint, Painter, Paragraph, Path, RecordedParagraph, Shadow, Stroke,
};

#[derive(Clone)]
struct ClipOp {
    rect: Rect<Committed>,
    radius: Option<f32>,
    matrix: Affine,
}
/// Actual owned paragraph resource plus its complete receiving state.
pub(crate) struct ParagraphRaster {
    resource: RecordedParagraph,
    origin: Point<Committed>,
    matrix: Affine,
    clips: Vec<ClipOp>,
}
impl ParagraphRaster {
    pub(crate) fn pixels(&self, size: openapp_geo::Size, clipped: bool) -> Vec<u8> {
        let dimensions = (size.width as i32, size.height as i32);
        let surface = skia_safe::surfaces::raster_n32_premul(dimensions).unwrap();
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        painter.clear_active_clip(Color::rgba(0, 0, 0, 0));
        if clipped {
            for clip in &self.clips {
                painter.concat(clip.matrix);
                if let Some(radius) = clip.radius {
                    painter.clip_rrect(clip.rect, radius);
                } else {
                    painter.clip_rect(clip.rect);
                }
                painter.concat(
                    clip.matrix
                        .invert()
                        .expect("actual glyph clip matrix is invertible"),
                );
            }
        }
        painter.concat(self.matrix);
        painter.draw_recorded_paragraph(&self.resource, self.origin);
        let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
        let info = skia_safe::ImageInfo::new(
            dimensions,
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut bytes = vec![0; dimensions.0 as usize * dimensions.1 as usize * 4];
        assert!(surface.read_pixels(&info, &mut bytes, dimensions.0 as usize * 4, (0, 0)));
        bytes
    }
}

pub(crate) struct NativePaintRecorder {
    logical: MockPainter,
    owners: Option<std::collections::HashSet<openapp_geo::WidgetId>>,
    pub(crate) rectangles: Vec<Rect<Window>>,
    pub(crate) paragraph_rectangles: Vec<Rect<Window>>,
    pub(crate) paragraph_ink_rectangles: Vec<Rect<Window>>,
    pub(crate) paragraph_owners: Vec<Option<openapp_geo::WidgetId>>,
    pub(crate) image_rectangles: Vec<Rect<Window>>,
    ctm: Affine,
    stack: Vec<(Affine, Option<Rect<Window>>, Vec<ClipOp>)>,
    clip_ops: Vec<ClipOp>,
    pub(crate) paragraph_rasters: Vec<ParagraphRaster>,
    clip: Option<Rect<Window>>,
    pub(crate) paragraph_clips: Vec<Option<Rect<Window>>>,
    pub(crate) paragraphs: Vec<Point<Window>>,
    pub(crate) fills: Vec<(Rect<Window>, Option<Color>)>,
}
impl NativePaintRecorder {
    // Runtime starts at the native window canvas; transforms below are real
    // Painter operations, not an inferred widget offset or mapping snapshot.
    pub(crate) fn new() -> Self {
        Self {
            logical: MockPainter::new(),
            ctm: Affine::IDENTITY,
            owners: None,
            rectangles: Vec::new(),
            paragraph_rectangles: Vec::new(),
            paragraph_ink_rectangles: Vec::new(),
            paragraph_owners: Vec::new(),
            image_rectangles: Vec::new(),
            stack: Vec::new(),
            clip_ops: Vec::new(),
            paragraph_rasters: Vec::new(),
            clip: None,
            paragraph_clips: Vec::new(),
            paragraphs: Vec::new(),
            fills: Vec::new(),
        }
    }
    /// Record ink from actual paint recipients while retaining every state operation.
    pub(crate) fn for_widgets(owners: std::collections::HashSet<openapp_geo::WidgetId>) -> Self {
        Self {
            owners: Some(owners),
            ..Self::new()
        }
    }
    pub(crate) fn logical(&self) -> &MockPainter {
        &self.logical
    }
    /// Explicit detached body's paragraph observations in its identity canvas.
    /// The ordinary MockPainter retains submission coordinates; this observer
    /// replays actual transform operations before presenting their positions.
    pub(crate) fn fixture_mock(
        geometry: &openapp_widgets_testkit::FixtureGeometry,
        widget: &dyn openapp_widget::Widget,
    ) -> MockPainter {
        let mut recorder = Self::new();
        let theme = openapp_style::Theme::light();
        // Fixture id: inert input identity in an isolated fixture arena, never a live runtime lookup.
        let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        let arena = openapp_widget::WidgetArena::for_detached_paint(id, 0);
        {
            let mut ctx =
                openapp_widgets_testkit::themed_paint_ctx(&mut recorder, &theme, 1.0, id, &arena);
            geometry.paint_body(&mut ctx, widget);
        }
        let positions = recorder.paragraphs;
        let mut logical = recorder.logical;
        let mut count = 0;
        for call in &mut logical.calls {
            if let openapp_paint::test_support::mock::PaintCall::DrawParagraph { origin, .. } = call
            {
                let p = positions[count];
                *origin = Point::new(p.x, p.y);
                count += 1;
            }
        }
        assert_eq!(
            count,
            positions.len(),
            "each actual paragraph has exactly one mock submission"
        );
        assert_eq!(logical.paragraph_records.len(), positions.len());
        for (record, p) in logical.paragraph_records.iter_mut().zip(positions) {
            record.origin = Point::new(p.x, p.y);
        }
        logical
    }

    fn accepts_ink(&self) -> bool {
        self.owners.as_ref().is_none_or(|owners| {
            openapp_signals::SignalRuntime::current_widget_tracking()
                .is_some_and(|(id, _)| owners.contains(&id))
        })
    }
    fn native_point(&self, point: Point<Committed>) -> Point<Window> {
        let [a, b, c, d, e, f] = self.ctm.as_array();
        Point::new(a * point.x + c * point.y + e, b * point.x + d * point.y + f)
    }
    fn native_rect(&self, rect: Rect<Committed>) -> Rect<Window> {
        let points = [
            rect.origin,
            Point::new(rect.origin.x + rect.size.width, rect.origin.y),
            Point::new(rect.origin.x, rect.origin.y + rect.size.height),
            Point::new(
                rect.origin.x + rect.size.width,
                rect.origin.y + rect.size.height,
            ),
        ]
        .map(|p| self.native_point(p));
        let left = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        Rect::new(left, top, right - left, bottom - top)
    }
    fn record_paragraph_ink(&mut self, origin: Point<Committed>) {
        let record = self
            .logical
            .paragraph_records
            .last()
            .expect("actual paragraph submission");
        let ink = record.ink_bounds;
        self.paragraph_ink_rectangles
            .push(self.native_rect(Rect::new(
                origin.x + ink.origin.x,
                origin.y + ink.origin.y,
                ink.size.width,
                ink.size.height,
            )));
        self.paragraph_owners
            .push(openapp_signals::SignalRuntime::current_widget_tracking().map(|(id, _)| id));
        self.paragraph_clips.push(self.clip);
    }
    fn record_fill(&mut self, rect: Rect<Committed>, paint: &Paint) {
        self.rectangles.push(self.native_rect(rect));
        self.fills.push((
            self.native_rect(rect),
            match paint {
                Paint::Solid(color) => Some(*color),
                _ => None,
            },
        ));
    }
}
impl openapp_paint::PainterSealForTest for NativePaintRecorder {}
impl Painter for NativePaintRecorder {
    fn save(&mut self) {
        self.stack
            .push((self.ctm, self.clip, self.clip_ops.clone()));
        self.logical.save();
    }
    fn restore(&mut self) {
        (self.ctm, self.clip, self.clip_ops) =
            self.stack.pop().expect("balanced native painter state");
        self.logical.restore();
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.ctm = self.ctm.compose(Affine::translate(x, y));
        self.logical.translate(x, y);
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.ctm = self.ctm.compose(Affine::scale(x, y));
        self.logical.scale(x, y);
    }
    fn rotate(&mut self, r: f32) {
        self.ctm = self.ctm.compose(Affine::rotate(r));
        self.logical.rotate(r);
    }
    fn concat(&mut self, m: Affine) {
        self.ctm = self.ctm.compose(m);
        self.logical.concat(m);
    }
    fn clip_rect(&mut self, r: Rect<Committed>) {
        self.clip_ops.push(ClipOp {
            rect: r,
            radius: None,
            matrix: self.ctm,
        });
        let native = self.native_rect(r);
        self.clip = Some(
            self.clip
                .map_or(native, |old| old.intersection(native).unwrap_or_default()),
        );
        self.logical.clip_rect(r);
    }
    fn clip_rrect(&mut self, r: Rect<Committed>, v: f32) {
        self.clip_ops.push(ClipOp {
            rect: r,
            radius: Some(v),
            matrix: self.ctm,
        });
        let native = self.native_rect(r);
        self.clip = Some(
            self.clip
                .map_or(native, |old| old.intersection(native).unwrap_or_default()),
        );
        self.logical.clip_rrect(r, v);
    }
    fn fill_rect(&mut self, r: Rect<Committed>, p: &Paint) {
        if !self.accepts_ink() {
            return;
        }
        self.record_fill(r, p);
        self.logical.fill_rect(r, p);
    }
    fn fill_rrect(&mut self, r: Rect<Committed>, v: f32, p: &Paint) {
        if !self.accepts_ink() {
            return;
        }
        self.record_fill(r, p);
        self.logical.fill_rrect(r, v, p);
    }
    fn stroke_rect(&mut self, r: Rect<Committed>, p: &Paint, s: &Stroke) {
        if !self.accepts_ink() {
            return;
        }
        self.rectangles.push(self.native_rect(r));
        self.logical.stroke_rect(r, p, s);
    }
    fn stroke_rrect(&mut self, r: Rect<Committed>, v: f32, p: &Paint, s: &Stroke) {
        if !self.accepts_ink() {
            return;
        }
        self.rectangles.push(self.native_rect(r));
        self.logical.stroke_rrect(r, v, p, s);
    }
    fn fill_path(&mut self, p: &Path, v: &Paint) {
        if !self.accepts_ink() {
            return;
        }
        self.logical.fill_path(p, v);
    }
    fn stroke_path(&mut self, p: &Path, v: &Paint, s: &Stroke) {
        if !self.accepts_ink() {
            return;
        }
        self.logical.stroke_path(p, v, s);
    }
    fn fill_circle(&mut self, p: Point<Committed>, r: f32, v: &Paint) {
        if !self.accepts_ink() {
            return;
        }
        self.logical.fill_circle(p, r, v);
    }
    fn draw_paragraph(&mut self, p: &dyn Paragraph, o: Point<Committed>) {
        if !self.accepts_ink() {
            return;
        }
        self.paragraphs.push(self.native_point(o));
        self.logical.draw_paragraph(p, o);
        let size = self
            .logical
            .paragraph_records
            .last()
            .expect("paragraph observation")
            .intrinsic_size;
        self.paragraph_rectangles.push(self.native_rect(Rect::new(
            o.x,
            o.y,
            size.width,
            size.height,
        )));
        self.record_paragraph_ink(o);
        self.paragraph_rasters.push(ParagraphRaster {
            resource: p.recorded(),
            origin: o,
            matrix: self.ctm,
            clips: self.clip_ops.clone(),
        });
    }
    fn draw_recorded_paragraph(&mut self, p: &RecordedParagraph, o: Point<Committed>) {
        if !self.accepts_ink() {
            return;
        }
        self.paragraphs.push(self.native_point(o));
        self.logical.draw_recorded_paragraph(p, o);
        let size = self
            .logical
            .paragraph_records
            .last()
            .expect("paragraph observation")
            .intrinsic_size;
        self.paragraph_rectangles.push(self.native_rect(Rect::new(
            o.x,
            o.y,
            size.width,
            size.height,
        )));
        self.record_paragraph_ink(o);
        self.paragraph_rasters.push(ParagraphRaster {
            resource: p.clone(),
            origin: o,
            matrix: self.ctm,
            clips: self.clip_ops.clone(),
        });
    }
    fn draw_image(&mut self, i: &Image, r: Rect<Committed>) {
        if !self.accepts_ink() {
            return;
        }
        self.image_rectangles.push(self.native_rect(r));
        self.rectangles.push(self.native_rect(r));
        self.logical.draw_image(i, r);
    }
    fn push_layer(&mut self, a: f32) {
        self.stack
            .push((self.ctm, self.clip, self.clip_ops.clone()));
        self.logical.push_layer(a);
    }
    fn pop_layer(&mut self) {
        (self.ctm, self.clip, self.clip_ops) =
            self.stack.pop().expect("balanced native layer state");
        self.logical.pop_layer();
    }
    fn draw_shadow(&mut self, p: &Path, s: &Shadow) {
        if !self.accepts_ink() {
            return;
        }
        self.logical.draw_shadow(p, s);
    }

    fn fill_rect_effect(&mut self, r: Rect<Committed>, p: &openapp_paint::EffectParams) {
        if !self.accepts_ink() {
            return;
        }
        self.rectangles.push(self.native_rect(r));
        self.logical.fill_rect_effect(r, p);
    }
}

#[test]
fn native_capture_composes_affine_and_restores_saved_and_layer_state() {
    let mut p = NativePaintRecorder::new();
    let origin = Point::new(1.0, 2.0);
    p.save();
    p.translate(10.0, 20.0);
    p.concat(Affine::from_array([2.0, 1.0, 0.0, 3.0, 4.0, 5.0]));
    assert_eq!(p.native_point(origin), Point::<Window>::new(16.0, 32.0));
    let fill = Rect::new(1.0, 2.0, 3.0, 4.0);
    p.fill_rect(fill, &Paint::Solid(Color::rgb(1, 2, 3)));
    assert_eq!(p.fills[0].0, Rect::<Window>::new(16.0, 32.0, 6.0, 15.0));
    p.draw_image(&Image::new_empty(), fill);
    assert_eq!(
        p.image_rectangles,
        vec![Rect::<Window>::new(16.0, 32.0, 6.0, 15.0)]
    );
    p.push_layer(0.5);
    p.translate(9.0, 8.0);
    assert_ne!(p.native_point(origin), Point::<Window>::new(16.0, 32.0));
    p.pop_layer();
    assert_eq!(p.native_point(origin), Point::<Window>::new(16.0, 32.0));
    p.restore();
    assert_eq!(p.native_point(origin), Point::<Window>::new(1.0, 2.0));
    assert!(p.stack.is_empty());
}

#[test]
fn native_paragraph_channel_keeps_cached_and_recorded_draws_exactly_once() {
    openapp_widgets_testkit::on_main(|| {
        // The cached Painter API requires Arc even for thread-confined native paragraphs.
        #[allow(clippy::arc_with_non_send_sync)]
        let paragraph = std::sync::Arc::new(openapp_text::LaidOutParagraph::from_simple_string(
            "probe",
            14.0,
            Color::rgb(1, 2, 3),
            openapp_geo::LayoutDirection::Ltr,
        ));
        let recorded = paragraph.recorded();
        let mut painter = NativePaintRecorder::new();
        painter.save();
        painter.translate(30.0, 40.0);
        painter.scale(2.0, 3.0);
        painter.draw_paragraph_cached(paragraph, Point::new(2.0, 4.0));
        painter.restore();
        painter.draw_recorded_paragraph_cached(recorded, Point::new(5.0, 6.0));
        assert_eq!(
            painter.paragraphs,
            vec![
                Point::<Window>::new(34.0, 52.0),
                Point::<Window>::new(5.0, 6.0)
            ]
        );
    });
}

#[test]
fn tracked_body_capture_excludes_responsive_trigger_and_preserves_ancestor_state() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_signals::{FieldTag, SignalRuntime};
        let id = |value| openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(value).unwrap());
        let body = id(9002);
        let trigger = id(9001);
        let frozen = Color::rgb(7, 19, 31);
        let render = |trigger_ink| {
            let mut painter =
                NativePaintRecorder::for_widgets(std::collections::HashSet::from([body]));
            {
                let _owner = SignalRuntime::push_widget_tracking(trigger, FieldTag::PaintOnly);
                painter.save();
                painter.translate(40.0, 60.0);
                painter.fill_rect(Rect::new(0.0, 0.0, 40.0, 20.0), &Paint::Solid(trigger_ink));
            }
            {
                let _owner = SignalRuntime::push_widget_tracking(body, FieldTag::PaintOnly);
                painter.fill_rect(Rect::new(2.0, 3.0, 10.0, 12.0), &Paint::Solid(frozen));
            }
            painter.restore();
            assert_eq!(
                painter.logical().rect_fill_calls().count(),
                1,
                "logical style observations must exclude the trigger too"
            );
            painter.fills
        };
        let a = render(Color::rgb(1, 2, 3));
        let b = render(Color::rgb(100, 110, 120));
        assert_eq!(
            a, b,
            "a responsive trigger cannot make its frozen body appear token-sensitive"
        );
        assert_eq!(
            a,
            vec![(Rect::<Window>::new(42.0, 63.0, 10.0, 12.0), Some(frozen))]
        );
    });
}

#[test]
fn native_clip_observation_follows_transform_and_restores_scope() {
    let mut painter = NativePaintRecorder::new();
    painter.clip_rect(Rect::new(0.0, 0.0, 100.0, 100.0));
    painter.save();
    painter.translate(10.0, 20.0);
    painter.scale(2.0, 3.0);
    painter.clip_rrect(Rect::new(1.0, 2.0, 10.0, 12.0), 2.0);
    assert_eq!(
        painter.clip,
        Some(Rect::<Window>::new(12.0, 26.0, 20.0, 36.0))
    );
    painter.push_layer(0.5);
    painter.clip_rect(Rect::new(2.0, 3.0, 2.0, 2.0));
    assert_eq!(
        painter.clip,
        Some(Rect::<Window>::new(14.0, 29.0, 4.0, 6.0))
    );
    painter.pop_layer();
    assert_eq!(
        painter.clip,
        Some(Rect::<Window>::new(12.0, 26.0, 20.0, 36.0))
    );
    painter.restore();
    assert_eq!(
        painter.clip,
        Some(Rect::<Window>::new(0.0, 0.0, 100.0, 100.0))
    );
}

#[test]
fn glyph_raster_observation_detects_curved_loss_and_restores_the_receiving_clip() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::test_font::install_test_font();
        let paragraph = openapp_text::LaidOutParagraph::from_simple_string(
            "He",
            14.0,
            Color::rgb(40, 80, 120),
            openapp_geo::LayoutDirection::Ltr,
        );
        let mut painter = NativePaintRecorder::new();
        painter.clip_rect(Rect::new(0.0, 0.0, 120.0, 120.0));
        painter.save();
        painter.clip_rrect(Rect::new(0.0, 0.0, 100.0, 100.0), 40.0);
        painter.draw_paragraph(&paragraph, Point::new(0.0, 0.0));
        painter.restore();
        painter.draw_paragraph(&paragraph, Point::new(50.0, 50.0));
        let size = openapp_geo::Size {
            width: 120.0,
            height: 120.0,
        };
        let unclipped = painter.paragraph_rasters[0].pixels(size, false);
        assert!(
            unclipped.chunks_exact(4).any(|p| p[3] > 0),
            "missing glyph artwork cannot pass"
        );
        assert_ne!(
            unclipped,
            painter.paragraph_rasters[0].pixels(size, true),
            "a rectangular envelope cannot hide rounded-corner glyph loss"
        );
        assert_eq!(
            painter.paragraph_rasters[1].pixels(size, false),
            painter.paragraph_rasters[1].pixels(size, true),
            "restore must remove the rounded clip"
        );
    });
}

#[test]
fn explicit_fixture_observation_applies_and_replaces_its_local_origin_once() {
    openapp_widgets_testkit::on_main(|| {
        struct Glyph {
            bounds: openapp_widget::GeometryBounds,
            paragraph: openapp_text::LaidOutParagraph,
        }
        impl openapp_widget::Renderable for Glyph {
            fn paint(&self, ctx: &mut openapp_widget::PaintCtx<'_>, _: Rect<Committed>) {
                let recorded = self.paragraph.recorded();
                ctx.with_local(&self.bounds, |p| {
                    p.draw_paragraph(&recorded, Point::new(3.0, 4.0))
                });
            }
        }
        impl openapp_widget::Widget for Glyph {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
                Some(openapp_widget::GeometryMount::bounds(&self.bounds))
            }
        }
        let mut glyph = Glyph {
            bounds: openapp_widget::GeometryBounds::default(),
            paragraph: openapp_text::LaidOutParagraph::from_simple_string(
                "A",
                14.0,
                Color::rgb(1, 2, 3),
                openapp_geo::LayoutDirection::Ltr,
            ),
        };
        let mut fixture = openapp_widgets_testkit::FixtureGeometry::default();
        fixture.prepare(&mut glyph, Rect::new(10.0, 20.0, 100.0, 40.0));
        let first = NativePaintRecorder::fixture_mock(&fixture, &glyph);
        assert_eq!(first.paragraph_records[0].origin, Point::new(13.0, 24.0));
        fixture.publish(&glyph, Rect::new(50.0, 60.0, 100.0, 40.0));
        let second = NativePaintRecorder::fixture_mock(&fixture, &glyph);
        assert_eq!(second.paragraph_records[0].origin, Point::new(53.0, 64.0));
        assert_eq!(first.paragraph_records.len(), 1);
        assert_eq!(second.paragraph_records.len(), 1);
    });
}
