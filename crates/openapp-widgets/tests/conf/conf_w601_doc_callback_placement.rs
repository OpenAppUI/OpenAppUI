//! Real document callback placement under offset, scroll, zoom and export.
#![cfg(all(feature = "skia", feature = "__test-support"))]
use openapp_geo::{
    space::{Committed, Local, Point, Rect},
    Insets, Size, WidgetId,
};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_text::{
    BlockId, BytePos, DocCaret, DocObjectRenderer, ObjectMeasureCtx, PageSetup, RichDocModel,
    RichStyle, TypedDocEmbedRenderer,
};
use openapp_widget::{
    LocalPaintCtx, PaintCtx, Renderable, Sizable, Styled, Widget, WidgetApp, WidgetArena,
};
use openapp_widgets::Accessible as _;
use std::{any::Any, cell::Cell, rc::Rc};
const EMBED: Color = Color::rgb(213, 19, 137);
const OBJECT: Color = Color::rgb(23, 193, 117);
struct Payload;
#[derive(Clone)]
struct Renderer {
    embed: Rc<Cell<usize>>,
    object: Rc<Cell<usize>>,
}
impl Renderer {
    fn paint_local(&self, ctx: &mut LocalPaintCtx<'_, '_>, bounds: Rect<Local>, color: Color) {
        assert_eq!(
            bounds.origin,
            Point::<Local>::ZERO,
            "renderer receives its own reserved frame"
        );
        assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
        assert_eq!(
            ctx.theme.font_size, 23.0,
            "adapter must preserve the caller cascade"
        );
        ctx.painter.fill_rect(bounds, &Paint::Solid(color));
    }
}
impl TypedDocEmbedRenderer<Payload> for Renderer {
    fn measure(&self, _: &Payload, _: f32) -> f32 {
        36.0
    }
    fn paint(&self, _: &Payload, ctx: &mut LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
        self.embed.set(self.embed.get() + 1);
        self.paint_local(ctx, bounds, EMBED);
    }
}
impl DocObjectRenderer for Renderer {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 28.0,
            height: 18.0,
        }
    }
    fn paint(&self, _: &dyn Any, ctx: &mut LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
        self.object.set(self.object.get() + 1);
        self.paint_local(ctx, bounds, OBJECT);
    }
}
fn model() -> (openapp_text::SharedRichDocModel, BlockId) {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(260.0)
            .with_page_height(380.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(1)
            .with_column_gap(24.0)
    ));
    let embed = m.push_embed(Rc::new(Payload));
    m.push_paragraph("object ", RichStyle::plain());
    m.insert_object(
        DocCaret {
            block: 1,
            pos: BytePos(7),
        },
        Rc::new(()),
    );
    for _ in 0..24 {
        m.push_paragraph("continuation for a real scroll extent", RichStyle::plain());
    }
    (openapp_text::SharedRichDocModel::new(m), embed)
}
fn pixel(h: &mut HeadlessHarness<WidgetApp>, x: f32, y: f32, color: Color) {
    let rgba = h.pixel_at(x.floor() as u32, y.floor() as u32);
    for (got, want) in rgba
        .iter()
        .zip([color.r(), color.g(), color.b(), color.a()])
    {
        assert!(
            got.abs_diff(want) <= 2,
            "pixel at ({x},{y}) was {rgba:?}, expected {color:?}"
        );
    }
}
fn has_ink(h: &mut HeadlessHarness<WidgetApp>, region: openapp_geo::Rect, color: Color) -> bool {
    let (w, height) = h.physical_size();
    let data = h.framebuffer_rgba();
    for y in (region.origin.y.max(0.0) as u32)
        ..((region.origin.y + region.size.height).max(0.0) as u32).min(height)
    {
        for x in (region.origin.x.max(0.0) as u32)
            ..((region.origin.x + region.size.width).max(0.0) as u32).min(w)
        {
            let i = ((y * w + x) * 4) as usize;
            if data[i..i + 4]
                .iter()
                .zip([color.r(), color.g(), color.b(), color.a()])
                .all(|(a, b)| a.abs_diff(b) <= 2)
            {
                return true;
            }
        }
    }
    false
}
#[test]
fn document_callbacks_follow_offset_scroll_and_zoom_without_raw_context() {
    crate::common::on_main(|| {
        for (paged, zoom) in [(false, 1.0), (true, 1.0), (true, 1.5)] {
            let (model, block) = model();
            let renderer = Renderer {
                embed: Rc::new(Cell::new(0)),
                object: Rc::new(Cell::new(0)),
            };
            let seen = renderer.clone();
            let controller = openapp_widgets::ScrollController::new();
            let area = openapp_widgets::rich_doc_area_shared(model)
                .font_size(23.0)
                .paged(paged)
                .page_zoom(zoom)
                .embed_renderer_for::<Payload>(renderer.clone())
                .object_renderer(renderer)
                .scroll(controller.clone())
                .width(360.0)
                .height(300.0)
                .accessibility_label("closed-document");
            let handle = area.handle();
            let mut h = {
                let __w606_mount_app = WidgetApp::new_once(move || {
                    WidgetApp::root(
                        openapp_widgets::container()
                            .padding(Insets::uniform(24.0))
                            .body(area),
                    )
                });
                let __w606_mount_size = Size {
                    width: 420.0,
                    height: 380.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            for scroll in [0.0, 12.0] {
                controller.scroll_to(openapp_geo::space::Point::new(0.0, scroll));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let id = h
                    .find(openapp_platform::query::Query::label("closed-document"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let owner = h.widget_bounds(id).unwrap();
                assert!(owner.origin.x > 0.0 && owner.origin.y > 0.0);
                let fragment = handle
                    .block_rects(block)
                    .into_iter()
                    .next()
                    .expect("placed embed fragment")
                    .rect;
                let offset = controller.offset_signal().peek();
                // Explicit content→native fixture crossing: queried current content
                // placement minus actual scroll, plus the real harness owner box.
                let x = owner.origin.x + fragment.origin.x - offset.x + fragment.size.width * 0.5;
                let y = owner.origin.y + fragment.origin.y - offset.y + fragment.size.height * 0.5;
                pixel(&mut h, x, y, EMBED);
                assert!(
                    has_ink(&mut h, owner, OBJECT),
                    "inline object must also draw in {paged}/{zoom}/{scroll}"
                );
                assert!(seen.embed.get() > 0 && seen.object.get() > 0);
            }
        }
    });
}
struct ExportRoot {
    inner: openapp_widgets::Container,
    handle: openapp_widgets::RichDocAreaHandle,
    destination: openapp_widget::DetachedPaintFixture,
    exported: Rc<Cell<usize>>,
}
impl Renderable for ExportRoot {
    fn paint(&self, c: &mut PaintCtx<'_>, b: Rect<Committed>) {
        self.inner.paint(c, b);
        assert!(self.handle.paint_page(c, 0, &self.destination));
        self.exported.set(self.exported.get() + 1);
    }
}
impl Widget for ExportRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.inner.style_properties()
    }
    fn register_children(&mut self, a: &mut WidgetArena) {
        self.inner.register_children(a)
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.inner.children(out)
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.inner.geometry()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.inner.layout_style()
    }
    fn layout_style_resolved(
        &self,
        c: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.inner.layout_style_resolved(c)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
}
#[test]
fn page_export_callbacks_use_destination_fixture_under_existing_scale() {
    crate::common::on_main(|| {
        let (model, block) = model();
        let renderer = Renderer {
            embed: Rc::new(Cell::new(0)),
            object: Rc::new(Cell::new(0)),
        };
        let query = Rc::new(std::cell::RefCell::new(None));
        let published = query.clone();
        let exported = Rc::new(Cell::new(0));
        let seen = exported.clone();
        let destination = Rect::<Committed>::new(470.0, 53.0, 130.0, 190.0);
        let app = WidgetApp::new_once(move || {
            let area = openapp_widgets::rich_doc_area_shared(model)
                .font_size(23.0)
                .paged(true)
                .page_zoom(1.5)
                .embed_renderer_for::<Payload>(renderer.clone())
                .object_renderer(renderer)
                .width(360.0)
                .height(300.0)
                .accessibility_label("export-source-document");
            let handle = area.handle();
            *published.borrow_mut() = Some(handle.clone());
            let fixture = openapp_widget::DetachedPaintFixture::new(
                openapp_widget::GeometryBinding::detached(
                    Signal::new(Some(destination)).read_only(),
                    Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
                ),
            );
            WidgetApp::root(ExportRoot {
                inner: openapp_widgets::container()
                    .font_size(23.0)
                    .padding(Insets::uniform(24.0))
                    .body(area),
                handle,
                destination: fixture,
                exported,
            })
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 680.0,
                height: 420.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(seen.get() > 0);
        let source_id = h
            .find(openapp_platform::query::Query::label(
                "export-source-document",
            ))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let source = h.widget_bounds(source_id).expect("mounted source editor");
        assert_eq!(source,openapp_geo::Rect::new(24.0,24.0,360.0,300.0),
            "export wrapper must forward actual Container layout/padding, not stretch its source over the thumbnail");
        assert!(
            source.origin.x + source.size.width < destination.origin.x,
            "the later source-editor paint must not cover the independent export destination"
        );
        let query = query.borrow();
        let query = query
            .as_ref()
            .expect("document built in the receiving app session");
        let fragment = query.block_rects(block)[0].rect;
        let page = query.page_rect(0).unwrap();
        let x = destination.origin.x
            + (fragment.origin.x - page.origin.x + fragment.size.width * 0.5) / 1.5 * 0.5;
        let y = destination.origin.y
            + (fragment.origin.y - page.origin.y + fragment.size.height * 0.5) / 1.5 * 0.5;
        pixel(&mut h, x, y, EMBED);
        assert!(
            has_ink(
                &mut h,
                openapp_geo::Rect::new(470.0, 53.0, 130.0, 190.0),
                OBJECT
            ),
            "content-only export must replay inline objects under destination authority"
        );
    });
}
