//! Observer through the existing public page replay, shared by pre/post snapshot refs.
#![forbid(unsafe_code)]
use openapp_geo::{
    space::{Committed, Local, Rect},
    LayoutDirection, Size,
};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_style::Theme;
use openapp_text::{
    BytePos, DocCaret, DocEmbedRenderer, DocObjectRenderer, ListStyle, ObjectMeasureCtx, PageSetup,
    RichDocModel, RichStyle, StyledParagraphCell,
};
use openapp_widget::{GeometryMount, PaintCtx, Renderable, Styled as _, Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::{any::Any, cell::Cell, rc::Rc};
const WIDTH: f32 = 360.0;
const DST: Rect<Committed> = Rect::new(410.0, 30.0, 300.0, 190.0);
struct Embed;
impl DocEmbedRenderer for Embed {
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        26.0
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(21, 167, 73)));
    }
}
struct Object;
impl DocObjectRenderer for Object {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 25.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
}
struct Canvas {
    area: RichDocArea,
    handle: RichDocAreaHandle,
    replayed: Rc<Cell<bool>>,
}
impl Renderable for Canvas {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let background = openapp_style::defaults::rich_doc_area(ctx.app_theme()).background;
        ctx.painter.fill_rect(bounds, &Paint::Solid(background));
        ctx.paint_explicit_allocation(
            &self.area,
            Rect::new(bounds.origin.x, bounds.origin.y, WIDTH, bounds.size.height),
        );
        ctx.painter.fill_rect(DST, &Paint::Solid(background));
        let destination =
            openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
                openapp_signals::Signal::new(Some(DST)).read_only(),
                openapp_signals::Signal::new(LayoutDirection::Ltr).read_only(),
            ));
        self.replayed
            .set(self.handle.paint_page(ctx, 0, &destination));
        ctx.painter.fill_rect(
            Rect::new(725.0, 220.0, 8.0, 8.0),
            &Paint::Solid(Color::rgb(3, 202, 240)),
        );
    }
}
impl Widget for Canvas {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn geometry(&self) -> Option<GeometryMount> {
        let child = self.area.geometry()?;
        Some(GeometryMount::bind_with(move |bounds| {
            child.bind(bounds.map_bounds(|bounds| {
                openapp_signals::derived(move || {
                    bounds.get().map(|mut rect| {
                        rect.size.width = WIDTH;
                        rect
                    })
                })
            }))
        }))
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, mut bounds: Rect<Committed>) {
        bounds.size.width = WIDTH;
        ctx.prepare_detached(&self.area, bounds);
    }
    fn style_properties(&self) -> Option<&openapp_style::StyleProps> {
        None
    }
}
fn preview(frame: &[u8]) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 30..220 {
        let offset = (y * 760 + 410) * 4;
        pixels.extend_from_slice(&frame[offset..offset + 300 * 4]);
    }
    pixels
}
#[test]
fn actual_page_replay_reference_capture() {
    let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") else {
        return;
    };
    openapp_widgets_testkit::on_main(move || {
        for dark in [false, true] {
            for rtl in [false, true] {
                for zoom in [1.0, 1.25, 2.0] {
                    let mut model = RichDocModel::new();
                    assert!(model.set_page_setup(
                        (PageSetup::default())
                            .with_column_rule(None)
                            .with_columns(Default::default())
                            .with_page_width(300.0)
                            .with_page_height(190.0)
                            .with_margin_top(20.0)
                            .with_margin_right(20.0)
                            .with_margin_bottom(20.0)
                            .with_margin_left(20.0)
                            .with_column_count(2)
                            .with_column_gap(10.0)
                    ));
                    model.push_paragraph("reference title", RichStyle::plain());
                    model.push_paragraph("bullet body", RichStyle::plain());
                    model.toggle_list(
                        DocCaret {
                            block: 1,
                            pos: BytePos(0),
                        },
                        DocCaret {
                            block: 1,
                            pos: BytePos(0),
                        },
                        ListStyle::Bullet,
                    );
                    model.push_rule();
                    model.push_embed(Rc::new(7u64));
                    model.push_paragraph("inline slot", RichStyle::plain());
                    let _ = model.insert_object(
                        DocCaret {
                            block: 4,
                            pos: BytePos(0),
                        },
                        Rc::new(17u64),
                    );
                    model.push_table(2, 2);
                    assert!(model.set_table_cell(
                        5,
                        openapp_model::CellAddr::new(0, 0),
                        StyledParagraphCell::with_text("cell alpha", RichStyle::plain())
                    ));
                    model.push_paragraph(&"continued word ".repeat(130), RichStyle::plain());
                    let model = openapp_text::SharedRichDocModel::new(model);
                    let area = rich_doc_area_shared(model.clone())
                        .paged(true)
                        .page_zoom(zoom)
                        .page_inset(23.0)
                        .page_gap(37.0)
                        .font_size(16.0)
                        .spellcheck(false)
                        .embed_renderer(Embed)
                        .object_renderer(Object);
                    let handle = area.handle();
                    let replayed = Rc::new(Cell::new(false));
                    let canvas = Canvas {
                        area,
                        handle: handle.clone(),
                        replayed: replayed.clone(),
                    };
                    let app = WidgetApp::new_once(move || WidgetApp::root(canvas)).theme(
                        openapp_signals::Signal::new(if dark {
                            Theme::dark()
                        } else {
                            Theme::light()
                        }),
                    );
                    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                        width: 760.0,
                        height: 430.0,
                    })
                    .unpainted()
                    .install(app);
                    h.app_mut().set_layout_direction(
                        WindowId::MAIN,
                        if rtl {
                            LayoutDirection::Rtl
                        } else {
                            LayoutDirection::Ltr
                        },
                    );
                    for _ in 0..4 {
                        h.tick();
                    }
                    assert!(replayed.get());
                    assert!(handle.page_count().unwrap() >= 2);
                    let stem = format!(
                        "snapshot-replay-{}-{}-{zoom}",
                        if dark { "dark" } else { "light" },
                        if rtl { "rtl" } else { "ltr" }
                    );
                    openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &std::path::PathBuf::from(&output).join(format!("{stem}-before")),
                        None,
                    )
                    .unwrap();
                    let before = h.framebuffer_rgba().to_vec();
                    let preview_before = preview(&before);
                    assert!(
                        preview_before
                            .chunks_exact(4)
                            .filter(|pixel| *pixel == [21, 167, 73, 255])
                            .count()
                            > 20,
                        "actual export contains its embedded renderer ink"
                    );
                    assert!(
                        preview_before
                            .chunks_exact(4)
                            .filter(|pixel| *pixel == [170, 31, 223, 255])
                            .count()
                            > 20,
                        "actual export contains its inline object ink"
                    );
                    model.borrow_mut().insert_text(
                        DocCaret {
                            block: 0,
                            pos: BytePos(0),
                        },
                        "X",
                    );
                    for _ in 0..3 {
                        h.tick();
                    }
                    assert!(
                        before.as_slice() != h.framebuffer_rgba(),
                        "actual glyph edit changes the native frame"
                    );
                    assert!(replayed.get());
                    assert!(
                        preview_before != preview(&h.framebuffer_rgba()),
                        "the actual export destination changes on the glyph edit, independently of editor pixels"
                    );
                    openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &std::path::PathBuf::from(&output).join(format!("{stem}-after")),
                        None,
                    )
                    .unwrap();
                }
            }
        }
    });
}
