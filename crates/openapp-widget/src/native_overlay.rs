//! Native diagnostic drawing after the runtime has restored the window canvas.
use crate::{hit_test::WidgetBounds, WidgetArena};
use openapp_geo::{
    space::{Committed, Point, Rect, Window},
    WidgetId,
};
use openapp_paint::{Color, Paint, Painter, RecordedParagraph};
use openapp_platform::WindowId;
use openapp_style::{ComputedStyle, Theme};
use std::{cell::RefCell, collections::HashMap};

/// A native overlay frame. Only the runtime's restored-canvas stage constructs
/// mounted contexts. There is no raw backend, mutable widget arena, arbitrary
/// coordinate conversion, transform operation or widget-paint callback here.
///
/// ```compile_fail
/// use openapp_widget::NativeOverlayCtx;
/// use openapp_geo::space::{Committed, Rect};
/// use openapp_paint::Color;
/// fn wrong(ctx: &mut NativeOverlayCtx<'_>) {
///     ctx.fill_rect(Rect::<Committed>::new(0.0,0.0,1.0,1.0), Color::rgb(0,0,0));
/// }
/// ```
/// ```compile_fail
/// use openapp_widget::NativeOverlayCtx;
/// fn escape(ctx: &mut NativeOverlayCtx<'_>) { ctx.painter.translate(1.0, 2.0); }
/// ```
/// Native programs cannot smuggle a low-level Paragraph backend callback.
/// ```compile_fail
/// use openapp_widget::NativeOverlayCtx;
/// use openapp_paint::Paragraph;
/// use openapp_geo::space::{Window, Point};
/// fn escape(ctx: &mut NativeOverlayCtx<'_>, paragraph: &dyn Paragraph) {
///     ctx.draw_paragraph(paragraph, Point::<Window>::ZERO);
/// }
/// ```
pub struct NativeOverlayCtx<'a> {
    painter: &'a mut dyn Painter,
    theme: &'a ComputedStyle,
    app_theme: &'a Theme,
    window: WindowId,
    direction: openapp_geo::LayoutDirection,
    viewport: Rect<Window>,
    damage: Option<Rect<Window>>,
    source: NativeBounds<'a>,
    // Pass-local memo of one immutable published frame, including negative
    // lookups. The callback borrow fixes viewport/window/publication lifetime;
    // this map is dropped at callback return, never carried into another frame.
    // No allocation for disabled overlays or callbacks that only draw damage.
    cache: RefCell<Option<HashMap<WidgetId, Option<Rect<Window>>>>>,
}
enum NativeBounds<'a> {
    Mounted {
        arena: &'a WidgetArena,
        bounds: &'a WidgetBounds,
    },
    #[cfg(any(test, feature = "__test-support"))]
    Fixture(&'a [(WidgetId, Rect<Window>)]),
}
impl<'a> NativeOverlayCtx<'a> {
    pub(crate) fn restored(
        painter: &'a mut dyn Painter,
        theme: &'a ComputedStyle,
        app_theme: &'a Theme,
        receiver: (WindowId, openapp_geo::LayoutDirection),
        viewport: Rect<Window>,
        damage: Option<Rect<Window>>,
        scene: (&'a WidgetArena, &'a WidgetBounds),
    ) -> Self {
        let (arena, bounds) = scene;
        let (window, direction) = receiver;
        Self {
            painter,
            theme,
            app_theme,
            window,
            direction,
            viewport,
            damage,
            source: NativeBounds::Mounted { arena, bounds },
            cache: RefCell::new(None),
        }
    }
    /// Cascaded style for this native overlay pass; read-only.
    pub fn theme(&self) -> &'a ComputedStyle {
        self.theme
    }
    /// Application theme resolved for the receiving window; read-only.
    pub fn app_theme(&self) -> &'a Theme {
        self.app_theme
    }
    /// Actual receiving window, never a fallback main-window id.
    pub fn window_id(&self) -> WindowId {
        self.window
    }
    /// Resolved direction of the receiving window at this native stage.
    pub fn direction(&self) -> openapp_geo::LayoutDirection {
        self.direction
    }
    /// Native drawable viewport supplied by the runtime, independent of root transforms.
    pub fn viewport(&self) -> Rect<Window> {
        self.viewport
    }
    /// This frame's native damage bounding rectangle, when damage is available.
    pub fn damage_rect(&self) -> Option<Rect<Window>> {
        self.damage
    }
    /// Draw a solid native rectangle. The private lowering consumes it at the
    /// actual restored backend boundary; no converted rectangle escapes.
    pub fn fill_rect(&mut self, rect: Rect<Window>, color: Color) {
        self.painter.fill_rect(
            Rect::<Committed>::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ),
            &Paint::Solid(color),
        );
    }
    /// Draw a solid rounded rectangle in the receiving native window.
    pub fn fill_rrect(&mut self, rect: Rect<Window>, radius: f32, color: Color) {
        self.painter.fill_rrect(
            Rect::<Committed>::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ),
            radius,
            &Paint::Solid(color),
        );
    }
    /// Draw a paragraph at a native origin. Paragraph metrics remain Local.
    pub fn draw_paragraph(&mut self, paragraph: &RecordedParagraph, origin: Point<Window>) {
        self.painter
            .draw_recorded_paragraph(paragraph, Point::<Committed>::new(origin.x, origin.y));
    }
    /// Current visible native bounds of one mounted widget. Retired, foreign,
    /// excluded or singular owners have no bounds. Each id projects once in
    /// this callback; hit, bounds and focus overlays share the cached answer.
    pub fn widget_bounds(&self, id: WidgetId) -> Option<Rect<Window>> {
        if let Some(value) = self
            .cache
            .borrow()
            .as_ref()
            .and_then(|cache| cache.get(&id))
            .copied()
        {
            return value;
        }
        let value = match &self.source {
            NativeBounds::Mounted { arena, bounds } => self.project_widget(arena, bounds, id),
            #[cfg(any(test, feature = "__test-support"))]
            NativeBounds::Fixture(records) => records
                .iter()
                .find(|record| record.0 == id)
                .map(|record| record.1),
        };
        self.cache
            .borrow_mut()
            .get_or_insert_with(HashMap::new)
            .insert(id, value);
        value
    }
    fn project_widget(
        &self,
        arena: &WidgetArena,
        bounds: &WidgetBounds,
        id: WidgetId,
    ) -> Option<Rect<Window>> {
        let frame = crate::Frame::for_geometry(arena, bounds, id)?;
        if frame.window() != self.window {
            return None;
        }
        // Project and clip once in native coordinates. The cached Frame owns
        // the mapping and ancestor clip descent; no inverse AABB is needed.
        frame.visible_window_rect(self.viewport, bounds.get(id)?)
    }
    /// Snapshot mapped bounds in stable widget-id order. Unavailable owners
    /// are omitted; this shares the per-id projection cache with other queries.
    pub fn iter_widget_bounds(&self) -> Vec<(WidgetId, Rect<Window>)> {
        let ids: Vec<_> = match &self.source {
            NativeBounds::Mounted { bounds, .. } => bounds.iter_pairs().map(|(id, _)| id).collect(),
            #[cfg(any(test, feature = "__test-support"))]
            NativeBounds::Fixture(records) => records.iter().map(|record| record.0).collect(),
        };
        let mut result: Vec<_> = ids
            .into_iter()
            .filter_map(|id| self.widget_bounds(id).map(|rect| (id, rect)))
            .collect();
        result.sort_by_key(|(id, _)| id.raw());
        result
    }
    /// Read a mounted widget's diagnostic type name without exposing its arena.
    pub fn widget_type_name(&self, id: WidgetId) -> Option<&'static str> {
        match &self.source {
            NativeBounds::Mounted { arena, .. } => arena.get(id).map(|widget| widget.type_name()),
            #[cfg(any(test, feature = "__test-support"))]
            NativeBounds::Fixture(_) => None,
        }
    }
    /// Test-only: number of distinct actual native-bound queries in this frame.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn mapped_widget_count_for_test(&self) -> usize {
        self.cache.borrow().as_ref().map_or(0, HashMap::len)
    }
}

/// Explicit test-only native frame. Its supplied rectangles already belong to
/// the declared window; this cannot fabricate a mounted Frame or a live owner.
#[cfg(any(test, feature = "__test-support"))]
pub struct NativeOverlayFixture {
    window: WindowId,
    direction: openapp_geo::LayoutDirection,
    viewport: Rect<Window>,
    damage: Option<Rect<Window>>,
    bounds: Vec<(WidgetId, Rect<Window>)>,
}
#[cfg(any(test, feature = "__test-support"))]
impl NativeOverlayFixture {
    /// Declare the native receiving window and drawable viewport for a fixture.
    pub fn new(window: WindowId, viewport: Rect<Window>) -> Self {
        Self {
            window,
            direction: openapp_geo::LayoutDirection::Ltr,
            viewport,
            damage: None,
            bounds: Vec::new(),
        }
    }
    /// Declare the fixture receiving window's resolved direction.
    pub fn direction(mut self, direction: openapp_geo::LayoutDirection) -> Self {
        self.direction = direction;
        self
    }
    /// Declare the fixture's actual native damage, rather than a widget rectangle.
    pub fn damage_rect(mut self, damage: Option<Rect<Window>>) -> Self {
        self.damage = damage;
        self
    }
    /// Declare native diagnostic widget rectangles for this detached fixture.
    pub fn widget_bounds(mut self, bounds: Vec<(WidgetId, Rect<Window>)>) -> Self {
        self.bounds = bounds;
        self
    }
    /// Run an overlay program at this explicit native backend frame. The
    /// program receives no backend extraction or widget-paint capability.
    pub fn paint<R>(
        &self,
        painter: &mut dyn Painter,
        theme: &ComputedStyle,
        app_theme: &Theme,
        draw: impl FnOnce(&mut NativeOverlayCtx<'_>) -> R,
    ) -> R {
        let mut ctx = NativeOverlayCtx {
            painter,
            theme,
            app_theme,
            window: self.window,
            direction: self.direction,
            viewport: self.viewport,
            damage: self.damage,
            source: NativeBounds::Fixture(&self.bounds),
            cache: RefCell::new(None),
        };
        draw(&mut ctx)
    }
}

#[cfg(all(test, feature = "skia"))]
mod fixture_controls {
    use super::*;
    #[test]
    fn explicit_native_damage_has_native_pixels_and_empty_program_has_zero_backend_mutations() {
        crate::runtime::tests_support::on_main(|| {
            let window = WindowId::from_raw(std::num::NonZeroU64::new(601_989).unwrap());
            let viewport = Rect::new(0.0, 0.0, 80.0, 80.0);
            let fixture = NativeOverlayFixture::new(window, viewport)
                .direction(openapp_geo::LayoutDirection::Rtl)
                .damage_rect(Some(Rect::new(5.0, 6.0, 8.0, 9.0)));
            let theme = Theme::light();
            let style = ComputedStyle::from_theme(&theme);
            let mut mock = openapp_paint::test_support::MockPainter::new();
            fixture.paint(&mut mock, &style, &theme, |ctx| {
                assert_eq!(ctx.mapped_widget_count_for_test(), 0);
                assert_eq!(ctx.direction(), openapp_geo::LayoutDirection::Rtl);
            });
            assert_eq!(mock.call_count(), 0);
            let surface = skia_safe::surfaces::raster_n32_premul((80, 80)).unwrap();
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            fixture.paint(&mut painter, &style, &theme, |ctx| {
                ctx.fill_rect(ctx.damage_rect().unwrap(), Color::rgb(0, 0, 255))
            });
            let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let mut bytes = vec![0; 80 * 80 * 4];
            let info = skia_safe::ImageInfo::new(
                (80, 80),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            assert!(surface.read_pixels(&info, &mut bytes, 320, (0, 0)));
            assert_eq!(
                &bytes[(7 * 80 + 6) * 4..(7 * 80 + 6) * 4 + 4],
                [0, 0, 255, 255]
            );
            assert_ne!(
                &bytes[(20 * 80 + 20) * 4..(20 * 80 + 20) * 4 + 4],
                [0, 0, 255, 255]
            );
        });
    }
}

#[cfg(all(test, feature = "skia"))]
mod recorded_native_controls {
    use super::*;
    use openapp_paint::{Paragraph, RecordedParagraph};
    use std::{cell::Cell, rc::Rc};
    struct Escape(Rc<Cell<usize>>);
    impl openapp_paint::__private::ParagraphSeal for Escape {}
    impl Paragraph for Escape {
        fn intrinsic_size(&self) -> openapp_geo::Size {
            openapp_geo::Size {
                width: 20.0,
                height: 20.0,
            }
        }
        fn record(&self, p: &mut openapp_paint::ParagraphRecorder) {
            self.0.set(self.0.get() + 1);
            p.with_save(|local| local.translate(70.0, 80.0));
            p.fill_rect(
                Rect::new(2.0, 3.0, 4.0, 5.0),
                &Paint::Solid(Color::rgb(0, 255, 0)),
            );
        }
    }
    #[test]
    fn recorded_native_text_never_runs_backend_callback_on_active_overlay_canvas() {
        crate::runtime::tests_support::on_main(|| {
            let calls = Rc::new(Cell::new(0));
            let source = Escape(calls.clone());
            let text = RecordedParagraph::record(&source);
            assert_eq!(calls.get(), 1);
            let fixture = NativeOverlayFixture::new(
                WindowId::from_raw(std::num::NonZeroU64::new(601_986).unwrap()),
                Rect::new(0.0, 0.0, 64.0, 64.0),
            );
            let surface = skia_safe::surfaces::raster_n32_premul((64, 64)).unwrap();
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            painter.clip_rect(Rect::new(0.0, 0.0, 30.0, 30.0));
            let theme = Theme::light();
            let style = ComputedStyle::from_theme(&theme);
            fixture.paint(&mut painter, &style, &theme, |ctx| {
                ctx.draw_paragraph(&text, Point::new(20.0, 20.0));
                ctx.draw_paragraph(&text, Point::new(50.0, 20.0));
                ctx.fill_rect(Rect::new(2.0, 2.0, 3.0, 3.0), Color::rgb(0, 0, 255));
            });
            assert_eq!(
                calls.get(),
                1,
                "neither replay receives an active backend callback"
            );
            let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let mut bytes = vec![0; 64 * 64 * 4];
            let info = skia_safe::ImageInfo::new(
                (64, 64),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            assert!(surface.read_pixels(&info, &mut bytes, 256, (0, 0)));
            let pixel = |x: usize, y: usize| &bytes[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
            assert_eq!(
                pixel(23, 24),
                [0, 255, 0, 255],
                "recorded text uses the native requested origin"
            );
            assert_eq!(
                pixel(3, 3),
                [0, 0, 255, 255],
                "following native draw keeps the restored stage"
            );
            assert_ne!(
                pixel(53, 24),
                [0, 255, 0, 255],
                "replay cannot pop the active native clip"
            );
        });
    }
}
