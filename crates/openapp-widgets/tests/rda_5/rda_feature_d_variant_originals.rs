//! Physical native variant witnesses, declared before per-page carve support.
use openapp_geo::{
    space::{Local, Rect},
    Size,
};
use openapp_paint::{test_support::NativeFillProbe, Color, Paint};
use openapp_text::{
    BytePos, DocCaret, DocLayoutIndex, DocPageLayout, PageRegionBinding, PageRegionOverride,
    PageRegionRole, PageRegionVariant, RegionId, RegionParagraphContent, RichDocModel, RichStyle,
    StyledString,
};
use openapp_widget::{Sizable as _, Styled as _, WidgetApp};
use std::{any::Any, rc::Rc};
#[derive(Clone, Copy)]
enum Marker {
    Body,
    First,
    Odd,
    Bad,
}
impl Marker {
    fn color(self) -> Color {
        match self {
            Self::Body => Color::rgb(20, 50, 210),
            Self::First => Color::rgb(210, 30, 50),
            Self::Odd => Color::rgb(20, 150, 70),
            Self::Bad => Color::rgb(90, 20, 100),
        }
    }
    fn height(self) -> f32 {
        match self {
            Self::Body | Self::First => 20.0,
            Self::Odd => 130.0,
            Self::Bad => f32::NAN,
        }
    }
}
#[derive(Clone, Copy)]
struct Renderer;
impl openapp_text::DocObjectRenderer for Renderer {
    fn measure(&self, payload: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 36.0,
            height: payload.downcast_ref::<Marker>().unwrap().height(),
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(payload.downcast_ref::<Marker>().unwrap().color()),
        );
    }
}
fn region(model: &mut RichDocModel, marker: Marker) -> RegionId {
    let mut text = StyledString::new();
    text.insert_object(BytePos(0), Rc::new(marker));
    model
        .create_region(vec![RegionParagraphContent::default().with_text(text)])
        .unwrap()
}
fn binding(region: RegionId) -> PageRegionOverride {
    PageRegionOverride::Bound(PageRegionBinding::new(region).with_settings(Default::default()))
}
fn model(columns: u32, explicit_pages: bool) -> (RichDocModel, RegionId, RegionId) {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(
        (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(600.0)
            .with_page_height(500.0)
            .with_margin_top(72.0)
            .with_margin_bottom(72.0)
            .with_margin_left(72.0)
            .with_margin_right(72.0)
            .with_column_count(columns)
            .with_column_gap(18.0)
    ));
    if explicit_pages {
        model.insert_object(DocCaret::start(), Rc::new(Marker::Body));
        for _ in 1..4 {
            model.push_page_break();
            let block = model.block_count();
            model.push_paragraph("", RichStyle::plain());
            model.insert_object(
                DocCaret {
                    block,
                    pos: BytePos(0),
                },
                Rc::new(Marker::Body),
            );
        }
    } else {
        model.insert_text(DocCaret::start(), "native flowing body");
        for i in 0..120 {
            model.push_paragraph(
                &format!(
                    "native original paragraph {i} with enough words for actual line wrapping"
                ),
                RichStyle::plain(),
            );
        }
    }
    let first = region(&mut model, Marker::First);
    let odd = region(&mut model, Marker::Odd);
    model
        .set_page_region_override(
            PageRegionVariant::First,
            PageRegionRole::Header,
            binding(first),
        )
        .unwrap();
    model
        .set_page_region_override(PageRegionVariant::Odd, PageRegionRole::Header, binding(odd))
        .unwrap();
    model
        .set_page_region_override(
            PageRegionVariant::Even,
            PageRegionRole::Header,
            PageRegionOverride::Blank,
        )
        .unwrap();
    (model, first, odd)
}
fn prepare(
    index: &mut DocLayoutIndex,
    model: &RichDocModel,
    pages: &mut DocPageLayout,
) -> Result<bool, openapp_text::DocPreparationError> {
    index.prepare_pages(
        model,
        &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        pages,
        model.page_setup(),
        None,
        Some(&Renderer),
    )
}

fn assert_selected(model: &RichDocModel, pages: &DocPageLayout) {
    for (page, assignment) in pages.pages().iter().enumerate() {
        let expected = model
            .page_region_for_page(PageRegionRole::Header, page)
            .map(|binding| binding.region);
        assert_eq!(
            assignment
                .region_layout(PageRegionRole::Header)
                .map(|(region, _, _)| region),
            expected,
            "physical page must resolve its own selected variant"
        );
        for column in 0..model.page_setup().column_count {
            let rect = assignment.column_rect(column).unwrap();
            assert_eq!(rect.origin.y, assignment.body_rect().origin.y);
            assert_eq!(rect.size.height, assignment.body_rect().size.height);
        }
    }
}
#[test]
fn first_odd_even_blank_reserves_move_actual_native_body_ink_per_page() {
    openapp_widgets_testkit::on_main(|| {
        let (model, first, odd) = model(1, true);
        let shared = openapp_text::SharedRichDocModel::new(model);
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Renderer);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 2200.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert_eq!(handle.page_count(), Some(4));
        let body = handle
            .with_page_layout(|pages| {
                assert_selected(&shared.borrow_untracked(), pages);
                assert_eq!(
                    pages.pages()[0]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .0,
                    first
                );
                assert_eq!(
                    pages.pages()[2]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .0,
                    odd
                );
                pages
                    .pages()
                    .iter()
                    .map(|page| page.body_rect())
                    .collect::<Vec<_>>()
            })
            .unwrap();
        let mut ink = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Marker::Body.color())
            .filter_map(|fill| fill.clipped_rect())
            .collect::<Vec<_>>();
        ink.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
        ink.dedup_by(|a, b| (a.origin.y - b.origin.y).abs() < 0.01);
        assert_eq!(ink.len(), 4);
        let y = (0..4)
            .map(|page| ink[page].origin.y - handle.page_rect(page).unwrap().origin.y)
            .collect::<Vec<_>>();
        assert!(
            y[2] > y[1] + 40.0,
            "tall odd header must move actual native body ink only on that physical page"
        );
        assert!(((y[2] - y[1]) - (body[2].origin.y - body[1].origin.y)).abs() < 0.75);
        assert!((y[0] - y[1]).abs() < 0.75 && (y[3] - y[1]).abs() < 0.75);
        openapp_widgets_testkit::dump(&mut h, "f1c-original-physical-variant-body-ink").unwrap();
    });
}
#[test]
fn incremental_column_reflow_keeps_physical_variant_parity_equal_to_fresh() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, _, _) = model(2, false);
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        prepare(&mut index, &model, &mut pages).unwrap();
        assert!(pages.pages().len() >= 3);
        assert_selected(&model, &pages);
        model.set_paragraph_props(
            31,
            openapp_text::ParagraphProps::default().with_font_size(Some(31.0)),
        );
        prepare(&mut index, &model, &mut pages).unwrap();
        assert_selected(&model, &pages);
        let mut fresh_index = DocLayoutIndex::new();
        let mut fresh = DocPageLayout::new();
        prepare(&mut fresh_index, &model, &mut fresh).unwrap();
        assert_selected(&model, &fresh);
        assert_eq!(format!("{:?}",pages.pages()),format!("{:?}",fresh.pages()),
        "native warm/fresh source identity, column slices, bounds and variants must be exact after page parity changes");
    });
}
#[test]
fn unused_bad_even_source_is_harmless_until_its_actual_page_is_generated() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, _, _) = model(1, false);
        // One real body paragraph guarantees the bad EVEN source is still unused.
        model.delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: model.block_count() - 1,
                pos: model.paragraph(model.block_count() - 1).len(),
            },
        );
        let bad = region(&mut model, Marker::Bad);
        model
            .set_page_region_override(
                PageRegionVariant::Even,
                PageRegionRole::Header,
                binding(bad),
            )
            .unwrap();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        prepare(&mut index, &model, &mut pages).unwrap();
        assert_eq!(pages.pages().len(), 1);
        model.push_page_break();
        model.push_paragraph("actual second page", RichStyle::plain());
        let result = prepare(&mut index, &model, &mut pages);
        assert!(
            matches!(result,Err(openapp_text::DocPreparationError::Layout(openapp_text::PageRegionLayoutError::NonFiniteRegionMeasurement{page:1,region}))if region==bad),
            "only the actual selected later page may fail for its bad native variant source"
        );
        assert!(
            pages.pages().is_empty(),
            "failed current page plan must clear the previous successful page"
        );
    });
}

#[test]
fn trailing_hard_breaks_do_not_prepare_an_unused_invalid_variant_successor() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, _, _) = model(1, false);
        model.delete_range(
            DocCaret::start(),
            DocCaret {
                block: model.block_count() - 1,
                pos: model.paragraph(model.block_count() - 1).len(),
            },
        );
        let bad = region(&mut model, Marker::Bad);
        model
            .set_page_region_override(
                PageRegionVariant::Even,
                PageRegionRole::Header,
                binding(bad),
            )
            .unwrap();
        model.push_page_break();
        model.push_column_break();
        model.push_page_break();
        let version = model.version();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        prepare(&mut index, &model, &mut pages).unwrap();
        assert_eq!(pages.pages().len(), 1);
        assert_selected(&model, &pages);
        assert_eq!(model.version(), version);
        model.push_paragraph("real even successor", RichStyle::plain());
        assert!(
            matches!(prepare(&mut index,&model,&mut pages),Err(openapp_text::DocPreparationError::Layout(openapp_text::PageRegionLayoutError::NonFiniteRegionMeasurement{page:1,region}))if region==bad)
        );
        assert!(
            pages.pages().is_empty(),
            "real successor failure clears every formerly accepted page"
        );
    });
}
#[test]
fn original_split_table_progress_uses_each_physical_variant_column_capacity() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, _, _) = model(2, false);
        model.delete_range(
            DocCaret::start(),
            DocCaret {
                block: model.block_count() - 1,
                pos: model.paragraph(model.block_count() - 1).len(),
            },
        );
        let table_index = model.block_count();
        let table = model.push_table(1, 2);
        let content = |count| {
            openapp_text::StyledParagraphCell::default()
                .with_props(Default::default())
                .with_paras(
                    (0..count)
                        .map(|i| {
                            openapp_text::CellParagraph::default()
                                .with_text(StyledString::with_text(
                                    format!("original cell line {i}"),
                                    RichStyle::plain(),
                                ))
                                .unwrap()
                        })
                        .collect(),
                )
        };
        assert!(model.set_table_cell(
            table_index,
            openapp_model::CellAddr::new(0, 0),
            content(150)
        ));
        assert!(model.set_table_cell(
            table_index,
            openapp_model::CellAddr::new(0, 1),
            openapp_text::StyledParagraphCell::with_text(
                "short original neighbor",
                RichStyle::plain()
            )
        ));
        let row = model.block(table_index).as_table().unwrap().row_id(0);
        let col = model.block(table_index).as_table().unwrap().col_id(0);
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        prepare(&mut index, &model, &mut pages).unwrap();
        assert!(pages.pages().len() >= 3);
        assert_selected(&model, &pages);
        let check = |pages: &DocPageLayout| {
            for page in pages.pages() {
                for slice in page.slices.iter().filter(|slice| slice.block == table) {
                    assert!(
                        slice.height > 0.0
                            && slice.leading + slice.height + slice.trailing
                                <= page.column_rect(slice.column).unwrap().size.height + 0.51,
                        "native text continuation must fit its actual variant-owned destination"
                    );
                }
            }
            assert!(
                pages.pages().iter().any(|page| page
                    .slices
                    .iter()
                    .any(|slice| slice.block == table && slice.column == 1)),
                "one original row advances to actual second columns"
            );
        };
        check(&pages);
        assert!(model.set_table_cell(table_index, openapp_model::CellAddr::new(0, 0), content(80)));
        prepare(&mut index, &model, &mut pages).unwrap();
        assert_selected(&model, &pages);
        check(&pages);
        let mut fresh_index = DocLayoutIndex::new();
        let mut fresh = DocPageLayout::new();
        prepare(&mut fresh_index, &model, &mut fresh).unwrap();
        assert_eq!(
            format!("{:?}", pages.pages()),
            format!("{:?}", fresh.pages()),
            "actual source progress and physical variant restart must agree with fresh carve"
        );
        assert_eq!(model.block(table_index).id(), table);
        assert_eq!(model.block(table_index).as_table().unwrap().row_id(0), row);
        assert_eq!(model.block(table_index).as_table().unwrap().col_id(0), col);
    });
}

// Public detached replay uses the same selected physical-page receipt as the
// live editor. Build the container inside WidgetApp's real adoption session.
struct VariantPageReplay {
    inner: openapp_widgets::Container,
    handle: openapp_widgets::RichDocAreaHandle,
    page: openapp_signals::Signal<usize>,
    destination: openapp_widget::DetachedPaintFixture,
    painted: Rc<std::cell::Cell<bool>>,
}
impl openapp_widget::Renderable for VariantPageReplay {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: Rect<openapp_geo::space::Committed>,
    ) {
        openapp_widget::Renderable::paint(&self.inner, ctx, bounds);
        ctx.painter.fill_rect(
            Rect::new(780.0, 0.0, 600.0, 500.0),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
        self.painted.set(
            self.handle
                .paint_page(ctx, self.page.get(), &self.destination),
        );
    }
}
impl openapp_widget::Widget for VariantPageReplay {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        openapp_widget::Widget::children(&self.inner, out)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Widget::layout_style(&self.inner)
    }
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        openapp_widget::Widget::layout_style_resolved(&self.inner, cascade)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        openapp_widget::Widget::taffy_style_contribution(&self.inner)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        openapp_widget::Widget::style_properties(&self.inner)
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        openapp_widget::Widget::register_children(&mut self.inner, arena)
    }
}
struct VariantScene {
    h: openapp_platform::headless::HeadlessHarness<WidgetApp>,
    shared: openapp_text::SharedRichDocModel,
    handle: openapp_widgets::RichDocAreaHandle,
    probe: NativeFillProbe,
    scroll_y: Box<dyn Fn() -> f32>,
    page: openapp_signals::Signal<usize>,
    painted: Rc<std::cell::Cell<bool>>,
}
fn scene(model: RichDocModel, page: usize) -> VariantScene {
    let shared = openapp_text::SharedRichDocModel::new(model);
    let area = openapp_widgets::rich_doc_area_shared(shared.clone())
        .font_size(16.0)
        .page_zoom(1.0)
        .paged(true)
        .object_renderer(Renderer);
    let handle = area.handle();
    let scroll = area.controller().clone();
    let replay = handle.clone();
    let target = openapp_signals::Signal::new(page);
    let input = target.clone();
    let painted = Rc::new(std::cell::Cell::new(false));
    let result = painted.clone();
    let destination =
        openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
            openapp_signals::Signal::new(Some(Rect::<openapp_geo::space::Committed>::new(
                780.0, 0.0, 600.0, 500.0,
            )))
            .read_only(),
            openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
        ));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 1400.0,
        height: 620.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || {
        WidgetApp::root(VariantPageReplay {
            inner: openapp_widgets::container().body(area.width(760.0).height(620.0)),
            handle: replay,
            page: input,
            destination,
            painted: result,
        })
    }));
    let probe = NativeFillProbe::default();
    h.observe_native_fills(probe.clone());
    for _ in 0..3 {
        h.tick();
    }
    assert_eq!(handle.page_layout_status(), Some(Ok(())));
    handle.scroll_to_page(page);
    h.tick_until_idle();
    VariantScene {
        h,
        shared,
        handle,
        probe,
        scroll_y: Box::new(move || scroll.offset_signal().peek().y),
        page: target,
        painted,
    }
}
fn replay_markers(
    scene: &mut VariantScene,
    marker: Marker,
) -> (openapp_geo::Rect, openapp_geo::Rect) {
    let first = scene.probe.records().len();
    scene.h.faults().force_full_clear_next();
    scene.h.tick();
    assert!(
        scene.painted.get(),
        "public physical-page replay was accepted"
    );
    let records = scene.probe.records();
    let page = scene.page.peek();
    let card = scene.handle.page_rect(page).unwrap();
    let top = card.origin.y - (scene.scroll_y)();
    let live = records[first..]
        .iter()
        .filter(|record| record.color == marker.color())
        .filter_map(|record| record.clipped_rect())
        .filter(|rect| rect.origin.x < 760.0 && rect.origin.y >= top && rect.origin.y < top + 500.0)
        .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
        .expect("visible original live variant marker");
    let replay = records[first..]
        .iter()
        .filter(|record| record.color == marker.color())
        .filter_map(|record| record.clipped_rect())
        .find(|rect| rect.origin.x > 780.0)
        .expect("same original marker in detached native replay");
    assert!(
        (live.size.width - replay.size.width).abs() < 0.1
            && (live.size.height - replay.size.height).abs() < 0.1
    );
    // The live card has already been shifted by its one viewport controller.
    assert!((live.origin.y - card.origin.y + (scene.scroll_y)() - replay.origin.y).abs() < 0.1);
    let live_pixel = scene.h.pixel_at(
        (live.origin.x + live.size.width * 0.5) as u32,
        (live.origin.y + live.size.height * 0.5) as u32,
    );
    let replay_pixel = scene.h.pixel_at(
        (replay.origin.x + replay.size.width * 0.5) as u32,
        (replay.origin.y + replay.size.height * 0.5) as u32,
    );
    assert_eq!(live_pixel, replay_pixel);
    let color = marker.color();
    assert_eq!(live_pixel, [color.r(), color.g(), color.b(), color.a()]);
    assert!((live.origin.x - card.origin.x - (replay.origin.x - 780.0)).abs() < 0.1);
    (live, replay)
}
#[test]
fn actual_odd_occurrence_typing_undo_and_public_native_replay_keep_first_even_and_source_identity()
{
    openapp_widgets_testkit::on_main(|| {
        let (model, first, odd) = model(1, true);
        let mut scene = scene(model, 2);
        assert_eq!(scene.handle.page_count(), Some(4));
        let before = scene.shared.borrow_untracked().full_text();
        let first_text = scene
            .shared
            .borrow_untracked()
            .region(first)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let odd_text = scene
            .shared
            .borrow_untracked()
            .region(odd)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let body = scene
            .handle
            .with_page_layout(|pages| pages.pages()[2].body_rect())
            .unwrap();
        let (live, _) = replay_markers(&mut scene, Marker::Odd);
        scene.h.click_at(openapp_geo::Point::new(
            live.origin.x + live.size.width * 0.5,
            live.origin.y + live.size.height * 0.5,
        ));
        scene.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        scene.h.tick_until_idle();
        let selected = scene.handle.edit_state();
        assert!(
            matches!(selected.selection.caret,openapp_text::DocAddress::Region{region,..}if region==odd)
        );
        assert_eq!(selected.region_occurrence.unwrap().page, 2);
        let text = " odd native variant ".repeat(30);
        scene.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: text.clone() }.build(),
        );
        scene.h.tick_until_idle();
        assert_eq!(
            scene
                .shared
                .borrow_untracked()
                .region(odd)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            format!("{odd_text}{text}")
        );
        assert_eq!(
            scene
                .shared
                .borrow_untracked()
                .region(first)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            first_text
        );
        assert_eq!(scene.shared.borrow_untracked().full_text(), before);
        assert_eq!(scene.handle.page_count(), Some(4));
        scene
            .handle
            .with_page_layout(|pages| {
                assert_selected(&scene.shared.borrow_untracked(), pages);
                assert!(pages.pages()[2].body_rect().origin.y > body.origin.y);
                assert!(pages.pages()[1]
                    .region_layout(PageRegionRole::Header)
                    .is_none());
            })
            .unwrap();
        let _ = replay_markers(&mut scene, Marker::Odd);
        let _ = replay_markers(&mut scene, Marker::Body);
        openapp_widgets_testkit::dump(
            &mut scene.h,
            "f1c-native-odd-edit-live-and-original-page-replay",
        )
        .unwrap();
        assert!(scene.handle.undo());
        scene.h.tick_until_idle();
        assert_eq!(scene.handle.edit_state(), selected);
        assert_eq!(
            scene
                .shared
                .borrow_untracked()
                .region(odd)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            odd_text
        );
        assert_eq!(
            scene
                .handle
                .with_page_layout(|pages| pages.pages()[2].body_rect()),
            Some(body)
        );
        assert!(!scene.handle.undo());
        let _ = replay_markers(&mut scene, Marker::Odd);
        openapp_widgets_testkit::dump(&mut scene.h, "f1c-native-odd-edit-undo-replay").unwrap();
        scene.page.set(0);
        scene.handle.scroll_to_page(0);
        scene.h.tick_until_idle();
        let _ = replay_markers(&mut scene, Marker::First);
        scene.page.set(1);
        scene.handle.scroll_to_page(1);
        scene.h.tick_until_idle();
        let start = scene.probe.records().len();
        scene.h.faults().force_full_clear_next();
        scene.h.tick();
        assert!(scene.painted.get());
        assert!(
            scene.probe.records()[start..]
                .iter()
                .filter(|record| record
                    .clipped_rect()
                    .is_some_and(|rect| rect.origin.x > 780.0))
                .all(|record| record.color != Marker::First.color()
                    && record.color != Marker::Odd.color()),
            "explicit blank even page remains blank in its public native replay"
        );
        openapp_widgets_testkit::dump(&mut scene.h, "f1c-native-even-blank-original-page-replay")
            .unwrap();
    });
}
#[test]
fn actual_even_source_exhaustion_reports_its_own_page_and_native_undo_recovers_that_occurrence() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, first, _) = model(1, true);
        let even = region(&mut model, Marker::First);
        model
            .set_page_region_override(
                PageRegionVariant::Even,
                PageRegionRole::Header,
                binding(even),
            )
            .unwrap();
        let mut scene = scene(model, 1);
        let body = scene.shared.borrow_untracked().full_text();
        let original = scene
            .shared
            .borrow_untracked()
            .region(even)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let (live, _) = replay_markers(&mut scene, Marker::First);
        scene.h.click_at(openapp_geo::Point::new(
            live.origin.x + live.size.width * 0.5,
            live.origin.y + live.size.height * 0.5,
        ));
        scene.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        scene.h.tick_until_idle();
        let selected = scene.handle.edit_state();
        assert!(
            matches!(selected.selection.caret,openapp_text::DocAddress::Region{region,..}if region==even)
        );
        assert_eq!(selected.region_occurrence.unwrap().page, 1);
        scene.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "exhaust only the even native header ".repeat(300),
            }
            .build(),
        );
        scene.h.tick_until_idle();
        assert_eq!(
            scene.handle.page_layout_status(),
            Some(Err(openapp_text::DocPreparationError::Layout(
                openapp_text::PageRegionLayoutError::NoUsableBody { page: 1 }
            )))
        );
        assert_eq!(scene.handle.page_count(), Some(0));
        assert_eq!(scene.handle.caret_rect_signal().peek(), None);
        assert_eq!(scene.shared.borrow_untracked().full_text(), body);
        assert_eq!(
            scene
                .shared
                .borrow_untracked()
                .region(first)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            "\u{fffc}"
        );
        assert!(scene.handle.undo());
        scene.h.tick_until_idle();
        assert_eq!(scene.handle.page_layout_status(), Some(Ok(())));
        assert_eq!(scene.handle.page_count(), Some(4));
        assert_eq!(scene.handle.edit_state(), selected);
        assert_eq!(
            scene
                .shared
                .borrow_untracked()
                .region(even)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            original
        );
        scene
            .handle
            .with_page_layout(|pages| {
                assert_selected(&scene.shared.borrow_untracked(), pages);
                assert_eq!(
                    pages.pages()[1]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .0,
                    even
                );
            })
            .unwrap();
        let _ = replay_markers(&mut scene, Marker::First);
        assert!(!scene.handle.undo());
        openapp_widgets_testkit::dump(&mut scene.h, "f1c-native-even-exhaustion-undo-replay")
            .unwrap();
    });
}

#[test]
fn native_footer_variants_select_independent_roles_and_reuse_original_header_source() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, first, odd) = model(1, true);
        let default_footer = region(&mut model, Marker::First);
        model
            .set_page_region(
                PageRegionRole::Footer,
                Some(PageRegionBinding::new(default_footer).with_settings(Default::default())),
            )
            .unwrap();
        model
            .set_page_region_override(
                PageRegionVariant::First,
                PageRegionRole::Footer,
                PageRegionOverride::Blank,
            )
            .unwrap();
        model
            .set_page_region_override(
                PageRegionVariant::Even,
                PageRegionRole::Footer,
                binding(odd),
            )
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .page_zoom(1.0)
            .paged(true)
            .object_renderer(Renderer);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 2200.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert_eq!(handle.page_count(), Some(4));
        let expected = [
            (Some(first), None),
            (None, Some(odd)),
            (Some(odd), Some(default_footer)),
            (None, Some(odd)),
        ];
        for (page, (header, footer)) in expected.into_iter().enumerate() {
            let card = handle.page_rect(page).unwrap();
            handle.with_page_layout(|pages|{
            let assignment=&pages.pages()[page];
            for(role,source)in [(PageRegionRole::Header,header),(PageRegionRole::Footer,footer)]{
                let occurrence=assignment.region_layout(role);assert_eq!(occurrence.map(|(id,_,_)|id),source);
                if let Some((id,band,_))=occurrence{
                    let color=if id==odd{Marker::Odd.color()}else{Marker::First.color()};
                    let records=probe.records();let ink=records.iter().filter(|record|record.color==color).filter_map(|record|record.clipped_rect())
                        .find(|rect|rect.origin.y>=card.origin.y+band.origin.y&&rect.origin.y<card.origin.y+band.origin.y+band.size.height)
                        .expect("actual original native object occupies this physical role's selected band");
                    let pixel=h.pixel_at((ink.origin.x+ink.size.width*0.5)as u32,(ink.origin.y+ink.size.height*0.5)as u32);
                    assert_eq!(pixel,[color.r(),color.g(),color.b(),color.a()]);
                    if role==PageRegionRole::Footer{assert!(ink.origin.y>=card.origin.y+(assignment.body_rect().origin.y+assignment.body_rect().size.height));}
                    else{assert!((ink.origin.y+ink.size.height)<=card.origin.y+assignment.body_rect().origin.y);}
                }
            }
        }).unwrap();
        }
        assert_eq!(shared.borrow_untracked().page_region_sources().len(), 3);
        openapp_widgets_testkit::dump(&mut h, "f1c-native-independent-header-footer-variant-ink")
            .unwrap();
    });
}
