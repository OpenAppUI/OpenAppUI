//! Immutable typed paragraph commands; construction never receives a live frame.
use crate::local_paint::{lower_paint, lower_path, lower_rect};
use crate::{Paint, PaintCacheKey, Painter, Paragraph, Stroke};
use openapp_geo::{
    space::{Committed, Local, Point, Rect},
    Affine, Size,
};
use std::rc::Rc;

/// Construction-only local drawing context supplied by [`RecordedParagraph::record`].
/// Commands are owned data. This context has no public constructor, live window,
/// destination pixels or native canvas; replay never runs its construction callback.
///
/// ```compile_fail
/// fn escape(r: &mut openapp_paint::ParagraphRecorder) { r.skia_scope(); }
/// ```
/// ```compile_fail
/// fn pop_owner(r: &mut openapp_paint::ParagraphRecorder) { r.restore(); }
/// ```
/// ```compile_fail
/// let r = openapp_paint::ParagraphRecorder::new();
/// ```
pub struct ParagraphRecorder {
    commands: Vec<Command>,
    composed_glyphs: u32,
}
#[derive(Clone)]
enum Command {
    Save,
    Restore,
    Translate(f32, f32),
    Concat(Affine),
    ClipRect(Rect<Local>),
    ClipRRect(Rect<Local>, f32),
    FillRect(Rect<Local>, Paint<Local>),
    FillRRect(Rect<Local>, f32, Paint<Local>),
    StrokeRect(Rect<Local>, Paint<Local>, Stroke),
    StrokeRRect(Rect<Local>, f32, Paint<Local>, Stroke),
    StrokePath(crate::Path<Local>, Paint<Local>, Stroke),
    FillPath(crate::Path<Local>, Paint<Local>),
    FillCircle(Point<Local>, f32, Paint<Local>),
    #[cfg(feature = "skia")]
    NativeText(skia_safe::Picture),
}
impl ParagraphRecorder {
    fn new() -> Self {
        Self {
            commands: Vec::new(),
            composed_glyphs: 0,
        }
    }
    /// Record a balanced nested local state bracket, including unwind.
    pub fn with_save<R>(&mut self, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.commands.push(Command::Save);
        struct Restore<'a>(&'a mut ParagraphRecorder);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.commands.push(Command::Restore);
            }
        }
        let restore = Restore(self);
        draw(restore.0)
    }
    /// Translate subsequent commands inside the recording's local frame.
    pub fn translate(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Translate(x, y));
    }
    /// Compose a local affine map; no receiving-window state is readable.
    pub fn concat(&mut self, transform: Affine) {
        self.commands.push(Command::Concat(transform));
    }
    /// Scale subsequent local commands.
    pub fn scale(&mut self, x: f32, y: f32) {
        self.concat(Affine::scale(x, y));
    }
    /// Rotate subsequent local commands in radians.
    pub fn rotate(&mut self, radians: f32) {
        self.concat(Affine::rotate(radians));
    }
    /// Intersect the local rectangular clip.
    pub fn clip_rect(&mut self, rect: Rect<Local>) {
        self.commands.push(Command::ClipRect(rect));
    }
    /// Intersect the local rounded clip through the receiving coverage recipe.
    pub fn clip_rrect(&mut self, rect: Rect<Local>, radius: f32) {
        self.commands.push(Command::ClipRRect(rect, radius));
    }
    /// Record a local rectangular fill, owning its material.
    pub fn fill_rect(&mut self, rect: Rect<Local>, paint: &Paint<Local>) {
        self.commands.push(Command::FillRect(rect, paint.clone()));
    }
    /// Record rounded fill geometry, never construction-time device coverage.
    pub fn fill_rrect(&mut self, rect: Rect<Local>, radius: f32, paint: &Paint<Local>) {
        self.commands
            .push(Command::FillRRect(rect, radius, paint.clone()));
    }
    /// Record a local rectangular stroke with owned material and recipe.
    pub fn stroke_rect(&mut self, rect: Rect<Local>, paint: &Paint<Local>, stroke: &Stroke) {
        self.commands
            .push(Command::StrokeRect(rect, paint.clone(), *stroke));
    }
    /// Record rounded stroke geometry for the receiving window's kernel.
    pub fn stroke_rrect(
        &mut self,
        rect: Rect<Local>,
        radius: f32,
        paint: &Paint<Local>,
        stroke: &Stroke,
    ) {
        self.commands
            .push(Command::StrokeRRect(rect, radius, paint.clone(), *stroke));
    }
    /// Record an owned local vector stroke, including patterned tab leaders.
    pub fn stroke_path(
        &mut self,
        path: &crate::Path<Local>,
        paint: &Paint<Local>,
        stroke: &Stroke,
    ) {
        self.commands
            .push(Command::StrokePath(path.clone(), paint.clone(), *stroke));
    }
    /// Append an immutable shaped recording at its exact local origin.
    /// The child commands are frozen into this group without entering a painter
    /// or taking another raster-origin decision. Fonts and native glyph data
    /// remain owned resources; neither a shaper nor a replay callback is retained.
    pub fn draw_paragraph(&mut self, paragraph: &RecordedParagraph, origin: Point<Local>) {
        self.commands.push(Command::Save);
        self.commands.push(Command::Translate(origin.x, origin.y));
        self.commands
            .extend(paragraph.inner.commands.iter().cloned());
        self.commands.push(Command::Restore);
        self.composed_glyphs = self.composed_glyphs.saturating_add(paragraph.glyph_count());
    }
    /// Record an owned local vector fill using the canonical path/material recipe.
    /// This does not rasterize the path or inspect a receiving surface.
    pub fn fill_path(&mut self, path: &crate::Path<Local>, paint: &Paint<Local>) {
        self.commands
            .push(Command::FillPath(path.clone(), paint.clone()));
    }
    /// Record an owned local dot or circle using the canonical coverage recipe.
    /// Compositions reject nonfinite geometry or negative radii before publication.
    pub fn fill_circle(&mut self, center: Point<Local>, radius: f32, paint: &Paint<Local>) {
        self.commands
            .push(Command::FillCircle(center, radius, paint.clone()));
    }
    /// Freeze known shaped text into owned glyph drawing data on an isolated
    /// recording canvas. No paragraph reference or native callback is retained.
    /// This qualified backend input cannot access or read a receiving frame.
    // openapp-text records through `crate::__private::record_native_text`;
    // there is no special case.
    #[cfg(feature = "skia")]
    pub(crate) fn native_text(
        &mut self,
        paragraph: &skia_safe::textlayout::Paragraph,
        origin: Point<Local>,
    ) {
        self.native_text_program(paragraph, origin, None);
    }
    /// Freeze assigned native visual lines, preserving original coordinates,
    /// glyphs, decorations and fonts. This never performs paragraph layout.
    /// Crate-private like [`Self::native_text`] (A6); openapp-text records
    /// through `crate::__private::record_native_text_lines`.
    #[cfg(feature = "skia")]
    pub(crate) fn native_text_lines(
        &mut self,
        paragraph: &skia_safe::textlayout::Paragraph,
        origin: Point<Local>,
        lines: std::ops::Range<usize>,
    ) {
        self.native_text_program(paragraph, origin, Some(lines));
    }
    /// Freeze glyph drawing made straight on a recording canvas, measured
    /// like shaped text. Tests of what a text draw reaches use it: shaping
    /// belongs to openapp-text.
    #[cfg(all(test, feature = "skia"))]
    pub(crate) fn native_drawing_for_test(&mut self, draw: impl FnOnce(&skia_safe::Canvas)) {
        self.commands
            .push(Command::NativeText(record_measured(draw)));
    }
    #[cfg(feature = "skia")]
    fn native_text_program(
        &mut self,
        paragraph: &skia_safe::textlayout::Paragraph,
        origin: Point<Local>,
        lines: Option<std::ops::Range<usize>>,
    ) {
        assert!(
            origin.x.is_finite() && origin.y.is_finite(),
            "paragraph-record: non-finite text origin"
        );
        self.commands
            .push(Command::NativeText(record_measured(|canvas| {
                if let Some(lines) = lines {
                    paragraph.paint_lines(canvas, (origin.x, origin.y), lines);
                } else {
                    paragraph.paint(canvas, (origin.x, origin.y));
                }
            })));
    }
}

/// The extent a text recording is opened with: larger than any drawing.
#[cfg(feature = "skia")]
const UNBOUNDED: f32 = 16_777_216.0;

/// Record `draw` without a stated extent: the recording measures what was
/// drawn, and that measure becomes its bounds. A stated extent would cap the
/// measure, and text can reach past the extent its layout reports.
#[cfg(feature = "skia")]
fn record_measured(draw: impl FnOnce(&skia_safe::Canvas)) -> skia_safe::Picture {
    let mut recorder = skia_safe::PictureRecorder::new();
    draw(recorder.begin_recording(
        skia_safe::Rect::new(-UNBOUNDED, -UNBOUNDED, UNBOUNDED, UNBOUNDED),
        true,
    ));
    recorder
        .finish_recording_as_picture(None)
        .expect("text recording finishes once")
}

/// Immutable local drawing commands. Replaying executes no [`Paragraph::record`]
/// callback and retains no shaper reference, drawing closure or active canvas.
#[derive(Clone)]
pub struct RecordedParagraph {
    inner: Rc<Recorded>,
}
struct Recorded {
    size: Size,
    ink: Rect<Local>,
    glyphs: u32,
    trim: (f32, f32),
    key: Option<PaintCacheKey>,
    commands: Vec<Command>,
}
impl RecordedParagraph {
    /// Evaluate the construction callback once and freeze its typed commands.
    pub fn record<P: Paragraph + ?Sized>(paragraph: &P) -> Self {
        let size = paragraph.intrinsic_size();
        let ink = paragraph.ink_bounds();
        let glyphs = paragraph.glyph_count();
        let trim = paragraph.text_box_trim_insets();
        let key = paragraph.cache_key();
        let mut recorder = ParagraphRecorder::new();
        paragraph.record(&mut recorder);
        #[cfg(any(test, feature = "__test-support"))]
        RECORDINGS.with(|count| count.set(count.get() + 1));
        Self {
            inner: Rc::new(Recorded {
                size,
                ink,
                glyphs,
                trim,
                key,
                commands: recorder.commands,
            }),
        }
    }
    /// Construct one immutable text/vector group from already recorded text and
    /// local primitives. `draw` runs once, without a live canvas or window; replay
    /// never calls it. Only the outer group takes the painter's paragraph-origin
    /// decision, retaining every internal fractional origin on screen and PDF.
    ///
    /// `size`, `ink` and cap-band `trim` describe the complete composition, not a
    /// receiving viewport. Invalid/nonfinite geometry returns `None`. The group
    /// has no guessed shaping cache key; retain/clone this immutable resource to
    /// reuse it. Glyph accounting is the sum of appended recorded text.
    pub fn compose(
        size: Size,
        ink: Rect<Local>,
        trim: (f32, f32),
        draw: impl FnOnce(&mut ParagraphRecorder),
    ) -> Option<Self> {
        if !valid_rect(ink)
            || !size.width.is_finite()
            || !size.height.is_finite()
            || size.width < 0.0
            || size.height < 0.0
            || ![trim.0, trim.1].iter().all(|v| v.is_finite() && *v >= 0.0)
        {
            return None;
        }
        let mut recorder = ParagraphRecorder::new();
        draw(&mut recorder);
        if !recorder.commands.iter().all(Command::valid_geometry) {
            return None;
        }
        #[cfg(any(test, feature = "__test-support"))]
        RECORDINGS.with(|count| count.set(count.get() + 1));
        Some(Self {
            inner: Rc::new(Recorded {
                size,
                ink,
                glyphs: recorder.composed_glyphs,
                trim,
                key: None,
                commands: recorder.commands,
            }),
        })
    }
    /// Original logical advance; never a transformed or window-space box.
    pub fn intrinsic_size(&self) -> Size {
        self.inner.size
    }
    /// Original local ink bounds, including negative bearings.
    pub fn ink_bounds(&self) -> Rect<Local> {
        self.inner.ink
    }
    /// Original glyph count for ordinary frame accounting.
    pub fn glyph_count(&self) -> u32 {
        self.inner.glyphs
    }
    /// Original cap-band trim metrics.
    pub fn text_box_trim_insets(&self) -> (f32, f32) {
        self.inner.trim
    }
    /// Original shaping identity without retaining a shaping callback.
    pub fn cache_key(&self) -> Option<PaintCacheKey> {
        self.inner.key.clone()
    }
    #[cfg(feature = "skia")]
    pub(crate) fn replay_glyph_count(&self) -> u32 {
        self.inner.glyphs
    }
    #[cfg(feature = "skia")]
    pub(crate) fn replay_fill_pixel_count(&self) -> u64 {
        // Typed primitives account for their own work during replay.
        (self.inner.size.width.abs().ceil() as u64)
            .saturating_mul(self.inner.size.height.abs().ceil() as u64)
    }
    pub(crate) fn replay<P: Painter + ?Sized>(&self, painter: &mut P, origin: Point<Committed>) {
        #[cfg(feature = "skia")]
        self.replay_commands(painter, origin, |_, _| {});
        #[cfg(not(feature = "skia"))]
        self.replay_commands(painter, origin);
    }
    #[cfg(feature = "skia")]
    pub(crate) fn replay_skia<T: crate::skia::painter::SkiaTarget>(
        &self,
        painter: &mut T,
        origin: Point<Committed>,
    ) {
        self.replay_commands(painter, origin, |target, picture| {
            // The recording measured its drawing: it reaches no further.
            let measured = picture.cull_rect();
            if measured.is_empty() {
                return;
            }
            crate::skia::painter::note_text_ink(target, measured);
            let parts = target.draw_parts();
            if let Some(canvas) = parts.canvas {
                parts.rounded_coverage.submit(canvas, |canvas| {
                    canvas.draw_picture(picture, None, None);
                });
            }
        });
    }
    fn replay_commands<P: Painter + ?Sized>(
        &self,
        painter: &mut P,
        origin: Point<Committed>,
        #[cfg(feature = "skia")] native: fn(&mut P, &skia_safe::Picture),
    ) {
        painter.save();
        let mut restore = RestorePainter { painter, depth: 1 };
        restore.painter.translate(origin.x, origin.y);
        for command in &self.inner.commands {
            match command {
                Command::Save => {
                    restore.painter.save();
                    restore.depth += 1;
                }
                Command::Restore => {
                    assert!(restore.depth > 1, "paragraph-record: unbalanced commands");
                    restore.painter.restore();
                    restore.depth -= 1;
                }
                Command::Translate(x, y) => restore.painter.translate(*x, *y),
                Command::Concat(map) => restore.painter.concat(*map),
                Command::ClipRect(rect) => restore.painter.clip_rect(lower_rect(*rect)),
                Command::ClipRRect(rect, radius) => {
                    restore.painter.clip_rrect(lower_rect(*rect), *radius)
                }
                Command::FillRect(rect, paint) => restore
                    .painter
                    .fill_rect(lower_rect(*rect), &lower_paint(paint)),
                Command::FillRRect(rect, radius, paint) => {
                    restore
                        .painter
                        .fill_rrect(lower_rect(*rect), *radius, &lower_paint(paint))
                }
                Command::StrokeRect(rect, paint, stroke) => {
                    restore
                        .painter
                        .stroke_rect(lower_rect(*rect), &lower_paint(paint), stroke)
                }
                Command::StrokeRRect(rect, radius, paint, stroke) => restore.painter.stroke_rrect(
                    lower_rect(*rect),
                    *radius,
                    &lower_paint(paint),
                    stroke,
                ),
                Command::StrokePath(path, paint, stroke) => {
                    restore
                        .painter
                        .stroke_path(&lower_path(path), &lower_paint(paint), stroke)
                }
                Command::FillPath(path, paint) => restore
                    .painter
                    .fill_path(&lower_path(path), &lower_paint(paint)),
                Command::FillCircle(center, radius, paint) => restore.painter.fill_circle(
                    Point::<Committed>::new(center.x, center.y),
                    *radius,
                    &lower_paint(paint),
                ),
                #[cfg(feature = "skia")]
                Command::NativeText(picture) => native(restore.painter, picture),
            }
        }
    }
    /// Test-only recording work counter, independent of frame counters.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn recording_count_for_test() -> usize {
        RECORDINGS.with(std::cell::Cell::get)
    }
    /// Test-only identity check for canonical shape reuse.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn shares_recording_for_test(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}
fn valid_rect(r: Rect<Local>) -> bool {
    [
        r.origin.x,
        r.origin.y,
        r.size.width,
        r.size.height,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    ]
    .iter()
    .all(|v| v.is_finite())
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}
fn valid_path(path: &crate::Path<Local>) -> bool {
    #[cfg(feature = "skia")]
    {
        path.skia.as_ref().is_none_or(skia_safe::Path::is_finite)
    }
    #[cfg(not(feature = "skia"))]
    {
        let _ = path;
        true
    }
}
impl Command {
    fn valid_geometry(&self) -> bool {
        match self {
            Self::Save | Self::Restore => true,
            Self::Translate(x, y) => x.is_finite() && y.is_finite(),
            Self::Concat(a) => a.as_array().iter().all(|v| v.is_finite()),
            Self::ClipRect(r) | Self::FillRect(r, _) => valid_rect(*r),
            Self::ClipRRect(r, radius) | Self::FillRRect(r, radius, _) => {
                valid_rect(*r) && radius.is_finite() && *radius >= 0.0
            }
            Self::StrokeRect(r, _, stroke) => {
                valid_rect(*r) && stroke.width.is_finite() && stroke.width >= 0.0
            }
            Self::StrokeRRect(r, radius, _, stroke) => {
                valid_rect(*r)
                    && radius.is_finite()
                    && *radius >= 0.0
                    && stroke.width.is_finite()
                    && stroke.width >= 0.0
            }
            Self::StrokePath(path, _, stroke) => {
                valid_path(path) && stroke.width.is_finite() && stroke.width >= 0.0
            }
            Self::FillPath(path, _) => valid_path(path),
            Self::FillCircle(p, r, _) => {
                p.x.is_finite() && p.y.is_finite() && r.is_finite() && *r >= 0.0
            }
            #[cfg(feature = "skia")]
            Self::NativeText(_) => true,
        }
    }
}
struct RestorePainter<'a, P: Painter + ?Sized> {
    painter: &'a mut P,
    depth: usize,
}
impl<P: Painter + ?Sized> Drop for RestorePainter<'_, P> {
    fn drop(&mut self) {
        for _ in 0..self.depth {
            self.painter.restore();
        }
    }
}
#[cfg(any(test, feature = "__test-support"))]
thread_local! {static RECORDINGS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

#[cfg(all(test, feature = "skia"))]
mod tests {
    use super::*;
    use crate::{Color, Paint, PaintAuthority, PaintOwnerKey};
    use std::cell::Cell;
    struct Escaping {
        calls: Rc<Cell<usize>>,
    }
    impl crate::__private::ParagraphSeal for Escaping {}
    impl Paragraph for Escaping {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: 20.0,
                height: 20.0,
            }
        }
        fn glyph_count(&self) -> u32 {
            7
        }
        fn record(&self, painter: &mut crate::ParagraphRecorder) {
            self.calls.set(self.calls.get() + 1);
            // These operations formerly ran on the active restricted canvas.
            painter.with_save(|local| local.translate(70.0, 80.0));
            painter.fill_rect(
                Rect::new(2.0, 3.0, 4.0, 5.0),
                &Paint::Solid(Color::rgb(0, 255, 0)),
            );
        }
    }
    fn bytes(painter: crate::SkiaPainter<'static>) -> Vec<u8> {
        let mut surface = crate::test_support::drain_test_painter(painter).unwrap();
        let mut rgba = vec![0; 96 * 96 * 4];
        let info = skia_safe::ImageInfo::new(
            (96, 96),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        assert!(surface.read_pixels(&info, &mut rgba, 96 * 4, (0, 0)));
        rgba
    }
    #[test]
    fn malicious_backend_callback_is_recorded_once_and_cannot_pop_local_scope_or_change_its_matrix()
    {
        let calls = Rc::new(Cell::new(0));
        let source = Escaping {
            calls: calls.clone(),
        };
        let resource = RecordedParagraph::record(&source);
        assert_eq!(calls.get(), 1);
        let baseline_surface = skia_safe::surfaces::raster_n32_premul((96, 96)).unwrap();
        let mut baseline = crate::test_support::build_test_painter(baseline_surface);
        baseline.draw_paragraph(
            &Escaping {
                calls: Rc::new(Cell::new(0)),
            },
            Point::ZERO,
        );
        let baseline_glyphs = baseline.glyph_count_since_frame_start();
        let baseline_pixels = baseline.fill_pixel_count_since_frame_start();
        assert_eq!(baseline_glyphs, 7);
        assert_eq!(
            baseline_pixels, 420,
            "inner primitive plus outer paragraph advance"
        );
        let surface = skia_safe::surfaces::raster_n32_premul((96, 96)).unwrap();
        let mut painter = crate::test_support::build_test_painter(surface);
        assert_eq!(
            painter.glyph_count_since_frame_start(),
            0,
            "construction counters belong only to isolated recording"
        );
        painter.clip_rect(Rect::new(0.0, 0.0, 64.0, 64.0));
        painter.translate(20.0, 10.0);
        let authority = PaintAuthority::default();
        let key = PaintOwnerKey::unique();
        let _owner = authority.enter(Some(key.clone()));
        authority.with_local(&mut painter, &key, Point::new(10.0, 10.0), |scope| {
            scope.draw_paragraph(&resource, Point::new(0.0, 0.0));
            scope.draw_paragraph_cached(resource.clone(), Point::new(0.0, 10.0));
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.with_save(
                    |nested| {
                        nested.translate(50.0, 0.0);
                        nested.draw_paragraph(&resource, Point::ZERO);
                        panic!("callback unwind");
                    }
                )))
                .is_err()
            );
            scope.fill_rect(
                Rect::new(8.0, 3.0, 4.0, 5.0),
                &Paint::Solid(Color::rgb(255, 0, 0)),
            );
        });
        assert_eq!(
            calls.get(),
            1,
            "direct/cached/unwinding replay never executes Paragraph::record"
        );
        assert_eq!(
            painter.glyph_count_since_frame_start(),
            3 * baseline_glyphs,
            "each actual replay contributes glyphs once"
        );
        assert_eq!(
            painter.fill_pixel_count_since_frame_start(),
            3 * baseline_pixels + 20,
            "recording does not inflate actual frame accounting"
        );
        painter.fill_rect(
            Rect::new(2.0, 2.0, 3.0, 3.0),
            &Paint::Solid(Color::rgb(0, 0, 255)),
        );
        let rgba = bytes(painter);
        let pixel = |x: usize, y: usize| &rgba[(y * 96 + x) * 4..(y * 96 + x) * 4 + 4];
        assert_eq!(
            pixel(33, 24),
            [0, 255, 0, 255],
            "owner origin and outer map apply once"
        );
        assert_eq!(
            pixel(33, 34),
            [0, 255, 0, 255],
            "cached replay preserves origin"
        );
        assert_eq!(
            pixel(39, 24),
            [255, 0, 0, 255],
            "following local draw keeps its stage after unwind"
        );
        assert_eq!(
            pixel(23, 13),
            [0, 0, 255, 255],
            "scope exit restores outer matrix"
        );
        assert_ne!(
            pixel(83, 24),
            [0, 255, 0, 255],
            "recorded operations cannot escape the active ancestor clip"
        );
    }
}

#[cfg(test)]
mod g257_composition_controls {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn g257_public_composition_is_once_only_flat_and_reuses_immutable_resources() {
        let calls = Cell::new(0);
        let size = Size {
            width: 20.0,
            height: 10.0,
        };
        let ink = Rect::new(-2.0, -1.0, 24.0, 12.0);
        let child = RecordedParagraph::compose(size, ink, (1.0, 2.0), |r| {
            calls.set(calls.get() + 1);
            r.fill_rect(ink, &Paint::TRANSPARENT);
        })
        .unwrap();
        let group = RecordedParagraph::compose(size, ink, (1.0, 2.0), |r| {
            r.draw_paragraph(&child, Point::new(0.25, 0.75));
            r.with_save(|r| r.translate(1.0, 2.0));
        })
        .unwrap();
        let cloned = group.clone();
        drop(child);
        assert_eq!(calls.get(), 1);
        assert!(Rc::ptr_eq(&group.inner, &cloned.inner));
        assert_eq!(group.text_box_trim_insets(), (1.0, 2.0));
        assert_eq!(group.ink_bounds(), ink);
        assert!(group.cache_key().is_none());
        assert!(group
            .inner
            .commands
            .iter()
            .any(|c| matches!(c,Command::Translate(x,y)if *x==0.25&&*y==0.75)));
    }
    #[test]
    fn g257_invalid_metrics_and_local_commands_never_publish_a_resource() {
        let called = Cell::new(false);
        let size = Size {
            width: 20.0,
            height: 10.0,
        };
        let ink = Rect::new(0.0, 0.0, 20.0, 10.0);
        assert!(RecordedParagraph::compose(
            Size {
                width: f32::NAN,
                ..size
            },
            ink,
            (0.0, 0.0),
            |_| called.set(true)
        )
        .is_none());
        assert!(!called.get());
        assert!(RecordedParagraph::compose(size, ink, (0.0, 0.0), |r| r
            .translate(f32::INFINITY, 0.0))
        .is_none());
        assert!(
            RecordedParagraph::compose(size, ink, (0.0, 0.0), |r| r.fill_circle(
                Point::ZERO,
                -1.0,
                &Paint::TRANSPARENT
            ))
            .is_none()
        );
    }
}
