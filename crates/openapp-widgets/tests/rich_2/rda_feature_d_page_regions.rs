//! F1a2 original native witnesses: only checked region/model/widget APIs.
//! This source is prepared before any region layout or painter implementation.
#[path = "../../../../tests/common/table_progress.rs"]
mod table_progress;

use openapp_geo::{
    space::{Local, Rect, Window},
    Size,
};
use openapp_paint::{test_support::NativeFillProbe, Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{
    BytePos, DocCaret, PageRegionBinding, PageRegionRole, PageRegionSettings,
    RegionParagraphContent, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;
use std::{any::Any, cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
enum Marker {
    Body,
    Header,
    Footer,
}
impl Marker {
    fn index(self) -> usize {
        match self {
            Self::Body => 0,
            Self::Header => 1,
            Self::Footer => 2,
        }
    }
    fn color(self) -> Color {
        match self {
            Self::Body => Color::rgb(20, 160, 90),
            Self::Header => Color::rgb(220, 30, 60),
            Self::Footer => Color::rgb(30, 80, 220),
        }
    }
    fn size(self) -> Size {
        Size {
            width: 70.0,
            height: match self {
                Self::Header => 120.0,
                _ => 18.0,
            },
        }
    }
}
#[derive(Clone, Default)]
struct Renderer {
    probe: NativeFillProbe,
    calls: Rc<[Cell<usize>; 3]>,
}
impl openapp_text::DocObjectRenderer for Renderer {
    fn measure(&self, payload: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        payload
            .downcast_ref::<Marker>()
            .expect("fixture payload")
            .size()
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        let marker = *payload.downcast_ref::<Marker>().expect("fixture payload");
        self.calls[marker.index()].set(self.calls[marker.index()].get() + 1);
        ctx.painter.fill_rect(bounds, &Paint::Solid(marker.color()));
    }
}
impl Renderer {
    fn actual_rects(&self, marker: Marker) -> Vec<Rect<Window>> {
        let records = self.probe.records();
        let fills: Vec<_> = records
            .iter()
            .filter(|fill| fill.color == marker.color())
            .collect();
        assert_eq!(
            fills.len(),
            self.calls[marker.index()].get(),
            "fixture callbacks must reach the actual backend"
        );
        fills
            .into_iter()
            .filter_map(|fill| fill.clipped_rect())
            .collect()
    }
    fn distinct_vertical_origins(&self, marker: Marker) -> usize {
        let mut origins: Vec<_> = self
            .actual_rects(marker)
            .iter()
            .map(|rect| rect.origin.y)
            .collect();
        origins.sort_by(f32::total_cmp);
        origins.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        origins.len()
    }
}
fn source(role: Option<PageRegionRole>) -> SharedRichDocModel {
    let mut model = RichDocModel::new();
    model.insert_object(DocCaret::start(), Rc::new(Marker::Body));
    model.push_page_break();
    model.push_paragraph("second actual page", RichStyle::plain());
    if let Some(role) = role {
        let mut text = StyledString::new();
        text.insert_object(
            BytePos(0),
            Rc::new(match role {
                PageRegionRole::Header => Marker::Header,
                PageRegionRole::Footer => Marker::Footer,
            }),
        );
        let region = model
            .create_region(vec![RegionParagraphContent::default().with_text(text)])
            .unwrap();
        model
            .set_page_region(role, Some(PageRegionBinding::new(region)))
            .unwrap();
    }
    SharedRichDocModel::new(model)
}
fn mounted(role: Option<PageRegionRole>, capture: &str) -> (HeadlessHarness<WidgetApp>, Renderer) {
    let renderer = Renderer::default();
    let area = rich_doc_area_shared(source(role))
        .font_size(16.0)
        .paged(true)
        .object_renderer(renderer.clone());
    let handle = area.handle();
    let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
        width: 760.0,
        height: 1800.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    harness.observe_native_fills(renderer.probe.clone());
    for _ in 0..3 {
        harness.tick();
    }
    assert_eq!(
        handle.page_count(),
        Some(2),
        "fixture must produce two real body pages"
    );
    openapp_widgets_testkit::dump(&mut harness, capture).expect("retain actual native frame");
    (harness, renderer)
}
#[test]
fn body_marker_reaches_actual_paged_backend() {
    let (mut harness, renderer) = mounted(None, "f1a2-original-body-control");
    let rect = renderer
        .actual_rects(Marker::Body)
        .into_iter()
        .next()
        .expect("native body marker");
    let pixel = harness.pixel_at(
        (rect.origin.x + rect.size.width / 2.0) as u32,
        (rect.origin.y + rect.size.height / 2.0) as u32,
    );
    let color = Marker::Body.color();
    assert!(
        pixel
            .into_iter()
            .zip([color.r(), color.g(), color.b(), color.a()])
            .all(|(actual, expected)| actual.abs_diff(expected) <= 6),
        "native marker must reach device pixels"
    );
}
#[test]
fn shared_header_paints_on_each_generated_page() {
    let (_harness, renderer) = mounted(Some(PageRegionRole::Header), "f1a2-original-header");
    assert_eq!(
        renderer.distinct_vertical_origins(Marker::Header),
        2,
        "F1a2: shared header must paint on both generated pages"
    );
}
#[test]
fn shared_footer_paints_on_each_generated_page() {
    let (_harness, renderer) = mounted(Some(PageRegionRole::Footer), "f1a2-original-footer");
    assert_eq!(
        renderer.distinct_vertical_origins(Marker::Footer),
        2,
        "F1a2: shared footer must paint on both generated pages"
    );
}
#[test]
fn tall_header_moves_actual_body_ink_down() {
    let (before_harness, before_renderer) = mounted(None, "f1a2-original-reserve-before");
    let before = before_renderer.actual_rects(Marker::Body)[0].origin.y;
    drop(before_harness);
    let (_after_harness, after_renderer) =
        mounted(Some(PageRegionRole::Header), "f1a2-original-reserve-after");
    let after = after_renderer.actual_rects(Marker::Body)[0].origin.y;
    assert!(
        after > before,
        "F1a2: tall header must move actual body ink down; before={before}, after={after}"
    );
}

// Prepared API witnesses; append only after exact F1a2 test/producer admission.
use openapp_paint::Paragraph as _;
#[derive(Clone)]
struct RegionMetrics {
    height: Rc<Cell<f32>>,
    key: Rc<Cell<u64>>,
    measures: Rc<Cell<usize>>,
}
impl RegionMetrics {
    fn new(height: f32) -> Self {
        Self {
            height: Rc::new(Cell::new(height)),
            key: Rc::new(Cell::new(0)),
            measures: Rc::new(Cell::new(0)),
        }
    }
}
impl openapp_text::DocObjectRenderer for RegionMetrics {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), self.key.get())
    }
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 25.0,
            height: self.height.get(),
        }
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
fn geometry_source(columns: u32) -> (RichDocModel, openapp_text::RegionId) {
    geometry_source_with_leading_break(columns, false)
}
fn geometry_source_with_leading_break(
    columns: u32,
    leading: bool,
) -> (RichDocModel, openapp_text::RegionId) {
    let mut model = RichDocModel::new();
    if leading {
        model.push_page_break();
    }
    model.insert_text(DocCaret::start(), "native body");
    assert!(model.set_page_setup(
        (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(600.0)
            .with_page_height(700.0)
            .with_margin_top(72.0)
            .with_margin_bottom(72.0)
            .with_margin_left(72.0)
            .with_margin_right(72.0)
            .with_column_count(columns)
            .with_column_gap(18.0)
    ));
    let mut text = StyledString::new();
    text.insert_object(BytePos(0), Rc::new(17_u64));
    let region = model
        .create_region(vec![RegionParagraphContent::default().with_text(text)])
        .unwrap();
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        model
            .set_page_region(role, Some(PageRegionBinding::new(region)))
            .unwrap();
    }
    (model, region)
}
fn sync_geometry(
    index: &mut openapp_text::DocLayoutIndex,
    model: &RichDocModel,
    renderer: &RegionMetrics,
) {
    index.relayout_with_renderers(
        model,
        &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        model.page_setup().column_width(),
        None,
        Some(renderer),
    );
}
fn region_receipt(
    page: &openapp_text::PageAssignment,
    role: PageRegionRole,
) -> (
    openapp_text::RegionId,
    Rect<Local>,
    &[openapp_text::BlockLayout],
) {
    page.region_layout(role)
        .expect("native selected region occurrence")
}
#[test]
fn native_small_regions_fit_margins_and_share_one_original_source_in_all_columns() {
    let (model, region) = geometry_source(2);
    let setup = model.page_setup();
    let renderer = RegionMetrics::new(18.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let mut pages = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            setup.clone(),
            None,
            Some(&renderer),
        )
        .unwrap();
    assert_eq!(pages.preparation_error(), None);
    let page = &pages.pages()[0];
    assert_eq!(page.body_rect(), setup.content_rect());
    for column in 0..2 {
        assert_eq!(page.column_rect(column), setup.column_rect(column));
    }
    let (header, hr, he) = region_receipt(page, PageRegionRole::Header);
    let (footer, fr, fe) = region_receipt(page, PageRegionRole::Footer);
    assert_eq!((header, footer), (region, region));
    assert_eq!(hr.origin.y, 36.0);
    assert_eq!(fr.origin.y + fr.size.height, setup.page_height - 36.0);
    assert_eq!(hr.size.width, setup.content_width());
    assert_eq!(fr.size.width, hr.size.width);
    assert!(
        std::ptr::eq(he.as_ptr(), fe.as_ptr()),
        "both page roles borrow one actual native source shape"
    );
    assert_eq!(he[0].id, model.region(region).unwrap().paragraphs()[0].id());
    assert_eq!(
        renderer.measures.get(),
        1,
        "one common inline-object measure across both selected roles"
    );
}
#[test]
fn native_tall_regions_reserve_actual_height_without_rewriting_authored_margins() {
    let (model, _) = geometry_source(2);
    let setup = model.page_setup();
    let renderer = RegionMetrics::new(120.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let mut pages = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            setup.clone(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let page = &pages.pages()[0];
    let (_, header, _) = region_receipt(page, PageRegionRole::Header);
    let (_, footer, _) = region_receipt(page, PageRegionRole::Footer);
    let body = page.body_rect();
    assert!(body.origin.y > setup.margin_top);
    assert_eq!(body.origin.y, header.origin.y + header.size.height + 12.0);
    assert_eq!(body.origin.y + body.size.height, footer.origin.y - 12.0);
    for column in 0..2 {
        let rect = page.column_rect(column).unwrap();
        assert_eq!(rect.origin.y, body.origin.y);
        assert_eq!(rect.size.height, body.size.height);
        assert_eq!(rect.size.width, setup.column_width());
    }
    assert_eq!(
        model.page_setup(),
        setup,
        "derived reserve must not mutate authored native page setup"
    );
}
#[test]
fn native_empty_and_hard_break_pages_have_the_same_shared_region_occurrences() {
    let (mut model, region) = geometry_source_with_leading_break(1, true);
    model.push_page_break();
    model.push_page_break();
    model.push_paragraph("last page", RichStyle::plain());
    let renderer = RegionMetrics::new(18.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let mut pages = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    assert_eq!(
        pages.pages().len(),
        3,
        "including the native intervening empty page"
    );
    let original = region_receipt(&pages.pages()[0], PageRegionRole::Header)
        .2
        .as_ptr();
    for page in pages.pages() {
        for role in [PageRegionRole::Header, PageRegionRole::Footer] {
            let (id, _, entries) = region_receipt(page, role);
            assert_eq!(id, region);
            assert_eq!(
                entries.as_ptr(),
                original,
                "occurrences never mint duplicate editable paragraphs"
            );
        }
    }
    assert_eq!(renderer.measures.get(), 1);
}
#[test]
fn native_region_only_edit_reuses_body_shape_and_refreshes_page_geometry() {
    let (mut model, region) = geometry_source(1);
    let renderer = RegionMetrics::new(18.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let body = Rc::clone(index.entries()[0].shaped().unwrap());
    let mut pages = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let generation = pages.prepared_generation();
    let old = region_receipt(&pages.pages()[0], PageRegionRole::Header).2[0].id;
    let text = StyledString::with_text("native replacement\nsecond hard line", RichStyle::plain());
    model
        .replace_region_content(
            region,
            vec![RegionParagraphContent::default().with_text(text)],
        )
        .unwrap();
    sync_geometry(&mut index, &model, &renderer);
    assert!(Rc::ptr_eq(&body, index.entries()[0].shaped().unwrap()));
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    assert!(pages.prepared_generation() > generation);
    let entries = region_receipt(&pages.pages()[0], PageRegionRole::Header).2;
    assert_ne!(entries[0].id, old);
    assert!(entries[0].shaped().unwrap().line_count() >= 2);
}
#[test]
fn native_current_region_provider_key_reflows_without_source_edits_and_matches_fresh_layout() {
    let (model, _) = geometry_source(1);
    let revision = model.version();
    let renderer = RegionMetrics::new(18.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let mut warm = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut warm,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let old = warm.pages()[0].body_rect();
    let generation = warm.prepared_generation();
    renderer.height.set(120.0);
    renderer.key.set(1);
    sync_geometry(&mut index, &model, &renderer);
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut warm,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    assert_eq!(model.version(), revision);
    assert!(warm.pages()[0].body_rect().origin.y > old.origin.y);
    assert!(warm.prepared_generation() > generation);
    let mut fresh_index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut fresh_index, &model, &renderer);
    let mut fresh = openapp_text::DocPageLayout::new();
    fresh_index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut fresh,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    assert_eq!(warm.pages()[0].body_rect(), fresh.pages()[0].body_rect());
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        assert_eq!(
            region_receipt(&warm.pages()[0], role).1,
            region_receipt(&fresh.pages()[0], role).1
        );
    }
}
#[test]
fn native_nonfinite_region_measure_remains_typed_on_raw_measure_cache_hits() {
    let (mut model, region) = geometry_source(1);
    let renderer = RegionMetrics::new(f32::NAN);
    let mut index = openapp_text::DocLayoutIndex::new();
    let mut pages = openapp_text::DocPageLayout::new();
    for gap in [12.0, 13.0] {
        model
            .set_page_region(
                PageRegionRole::Header,
                Some(
                    PageRegionBinding::new(region).with_settings(
                        PageRegionSettings::default()
                            .with_edge_distance(36.0)
                            .with_body_gap(gap),
                    ),
                ),
            )
            .unwrap();
        sync_geometry(&mut index, &model, &renderer);
        let error = index
            .prepare_pages(
                &model,
                &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                model.page_setup(),
                None,
                Some(&renderer),
            )
            .unwrap_err();
        assert_eq!(
            error,
            openapp_text::DocPreparationError::Layout(
                openapp_text::PageRegionLayoutError::NonFiniteRegionMeasurement { page: 0, region }
            )
        );
        assert_eq!(pages.preparation_error(), Some(&error));
        assert!(pages.pages().is_empty());
    }
    assert_eq!(
        renderer.measures.get(),
        1,
        "the second invalid receipt must inspect retained raw native cache metrics"
    );
}
#[test]
fn native_finite_no_body_error_preserves_source_and_recovers_through_real_undo() {
    let (mut model, region) = geometry_source(1);
    let renderer = RegionMetrics::new(18.0);
    let mut history = openapp_text::DocHistory::new();
    let mut index = openapp_text::DocLayoutIndex::new();
    let mut pages = openapp_text::DocPageLayout::new();
    sync_geometry(&mut index, &model, &renderer);
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let before = pages.pages()[0].body_rect();
    let generation = pages.prepared_generation();
    history.snapshot(
        &model,
        DocCaret::start(),
        openapp_text::SnapshotSource::Structural,
    );
    let binding = PageRegionBinding::new(region).with_settings(
        PageRegionSettings::default()
            .with_edge_distance(690.0)
            .with_body_gap(12.0),
    );
    model
        .set_page_region(PageRegionRole::Header, Some(binding))
        .unwrap();
    let accepted = model.version();
    sync_geometry(&mut index, &model, &renderer);
    let error = index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap_err();
    assert_eq!(
        error,
        openapp_text::DocPreparationError::Layout(
            openapp_text::PageRegionLayoutError::NoUsableBody { page: 0 }
        )
    );
    assert!(pages.pages().is_empty());
    assert_eq!(pages.preparation_error(), Some(&error));
    assert_eq!(model.version(), accepted);
    assert_eq!(model.page_region(PageRegionRole::Header), Some(binding));
    assert!(pages.prepared_generation() > generation);
    assert!(history.undo(&mut model, DocCaret::start()).is_some());
    sync_geometry(&mut index, &model, &renderer);
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    assert_eq!(pages.preparation_error(), None);
    assert_eq!(pages.pages()[0].body_rect(), before);
    assert_eq!(model.region(region).unwrap().id(), region);
}
#[test]
fn unmounted_native_paged_status_prepares_current_region_error() {
    let (mut model, region) = geometry_source(1);
    model
        .set_page_region(
            PageRegionRole::Header,
            Some(
                PageRegionBinding::new(region).with_settings(
                    PageRegionSettings::default()
                        .with_edge_distance(690.0)
                        .with_body_gap(12.0),
                ),
            ),
        )
        .unwrap();
    let shared = SharedRichDocModel::new(model);
    let revision = shared.revision();
    let area = rich_doc_area_shared(shared.clone())
        .paged(true)
        .object_renderer(RegionMetrics::new(18.0));
    assert_eq!(
        area.handle().page_layout_status(),
        Some(Err(openapp_text::DocPreparationError::Layout(
            openapp_text::PageRegionLayoutError::NoUsableBody { page: 0 }
        )))
    );
    assert_eq!(shared.revision(), revision);
    let continuous = rich_doc_area_shared(shared).paged(false);
    assert_eq!(
        continuous.handle().page_layout_status(),
        None,
        "only explicit continuous mode has no page status"
    );
}
#[test]
fn native_current_error_clears_page_queries_and_published_geometry_and_undo_recovers() {
    openapp_widgets_testkit::on_main(|| {
        let (model, region) = geometry_source(1);
        let shared = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(RegionMetrics::new(18.0));
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 900.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        let block = shared.borrow_untracked().block(0).id();
        let state = handle.edit_state();
        let source = shared.borrow_untracked().full_text();
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert!(handle.page_rect(0).is_some());
        assert!(!handle.block_rects(block).is_empty());
        assert!(handle.page_content_version(0).is_some());
        openapp_widgets_testkit::dump(&mut h, "f1a2-current-error-before").unwrap();
        handle
            .transaction(shared.revision(), |draft, _| {
                draft.set_page_region(
                    PageRegionRole::Header,
                    Some(
                        PageRegionBinding::new(region).with_settings(
                            PageRegionSettings::default()
                                .with_edge_distance(690.0)
                                .with_body_gap(12.0),
                        ),
                    ),
                )?;
                Ok::<_, openapp_text::RegionError>(())
            })
            .unwrap();
        let revision = shared.revision();
        assert_eq!(
            handle.page_layout_status(),
            Some(Err(openapp_text::DocPreparationError::Layout(
                openapp_text::PageRegionLayoutError::NoUsableBody { page: 0 }
            )))
        );
        assert_eq!(handle.page_rect(0), None);
        assert_eq!(handle.page_content_version(0), None);
        assert!(handle.block_rects(block).is_empty());
        assert_eq!(handle.caret_rect_signal().get(), None);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), source);
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f1a2-current-error-invalid").unwrap();
        assert!(handle.undo());
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert_eq!(handle.edit_state(), state);
        assert!(handle.page_rect(0).is_some());
        assert!(!handle.block_rects(block).is_empty());
        assert!(handle.page_content_version(0).is_some());
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f1a2-current-error-undo").unwrap();
    });
}
#[test]
fn native_page_receipts_keep_region_shapes_after_source_and_index_release() {
    let (model, region) = geometry_source(2);
    let renderer = RegionMetrics::new(120.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let mut pages = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let body = pages.pages()[0].body_rect();
    let entries = region_receipt(&pages.pages()[0], PageRegionRole::Header).2;
    let paragraph = Rc::downgrade(entries[0].shaped().unwrap());
    let id = entries[0].id;
    drop(index);
    drop(model);
    drop(renderer);
    assert!(
        paragraph.upgrade().is_some(),
        "immutable actual page owns native shape resources"
    );
    let (owner, _, entries) = region_receipt(&pages.pages()[0], PageRegionRole::Header);
    assert_eq!(owner, region);
    assert_eq!(entries[0].id, id);
    assert_eq!(pages.pages()[0].body_rect(), body);
    assert_eq!(entries[0].shaped().unwrap().placeholder_rects().len(), 1);
    drop(pages);
    assert!(
        paragraph.upgrade().is_none(),
        "no retained source/cache/plan cycle"
    );
}
#[test]
fn native_region_gc_tracks_the_union_of_actual_bound_sources() {
    let (mut model, region) = geometry_source(1);
    let renderer = RegionMetrics::new(18.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    assert_eq!(renderer.measures.get(), 1);
    let body = Rc::clone(index.entries()[0].shaped().unwrap());
    model.set_page_region(PageRegionRole::Header, None).unwrap();
    sync_geometry(&mut index, &model, &renderer);
    assert_eq!(
        renderer.measures.get(),
        1,
        "footer keeps the one region-only object live"
    );
    model.set_page_region(PageRegionRole::Footer, None).unwrap();
    sync_geometry(&mut index, &model, &renderer);
    model
        .set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
    sync_geometry(&mut index, &model, &renderer);
    assert_eq!(
        renderer.measures.get(),
        2,
        "unbound source slots are actually collected"
    );
    assert!(
        Rc::ptr_eq(&body, index.entries()[0].shaped().unwrap()),
        "region GC never invalidates unchanged native body shape"
    );
}
#[test]
fn native_region_and_body_share_actual_rtl_signed_insets_markers_and_paragraph_typography() {
    let text = "שלום native paragraph אבג ".repeat(12);
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), &text);
    let props = openapp_text::ParagraphProps::default()
        .with_font_size(Some(24.0))
        .with_line_spacing(2.0)
        .with_list(openapp_text::ListStyle::Numbered)
        .with_indents(
            openapp_text::ParagraphIndents::default()
                .with_left(-9.0)
                .with_right(13.0)
                .with_first_line(-7.0),
        );
    model.set_paragraph_props(0, props);
    let region = model
        .create_region(vec![RegionParagraphContent::default()
            .with_text(StyledString::with_text(text, RichStyle::plain()))
            .with_props(props)])
        .unwrap();
    model
        .set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
    // Large enough paper accepts the actual multiline double-spaced header.
    let mut setup = model.page_setup();
    setup.page_height = 3000.0;
    assert!(model.set_page_setup(setup.clone()));
    let mut index = openapp_text::DocLayoutIndex::new();
    index.set_window_direction(openapp_geo::LayoutDirection::Rtl);
    let base = openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    index.relayout(&model, &base, setup.column_width());
    let mut pages = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(&model, &base, &mut pages, setup.clone(), None, None)
        .unwrap();
    let body = &index.entries()[0];
    let region = &region_receipt(&pages.pages()[0], PageRegionRole::Header).2[0];
    assert_eq!(body.indent, region.indent);
    assert_eq!(body.height, region.height);
    assert_eq!(
        body.marker.as_ref().unwrap().0,
        region.marker.as_ref().unwrap().0
    );
    let a = body.shaped().unwrap();
    let b = region.shaped().unwrap();
    assert_eq!(a.line_count(), b.line_count());
    for line in 0..a.line_count() {
        assert_eq!(a.line_box(line), b.line_box(line));
    }
    for byte in [0, a.text_byte_len()] {
        assert_eq!(
            a.caret_rect_at(BytePos(byte), openapp_text::Affinity::Downstream),
            b.caret_rect_at(BytePos(byte), openapp_text::Affinity::Downstream)
        );
    }
}
fn install_geometry_font(families: &[&str]) {
    let bytes = families
        .iter()
        .find_map(|name| openapp_paint::test_support::fixtures::host_font_bytes(name))
        .unwrap();
    let font = openapp_text::Font::from_bytes(&bytes).unwrap();
    let mut collection = openapp_text::FontCollection::new();
    collection.register_font(&font, "DRegionNative");
    assert!(openapp_text::install_font_collection(&collection));
}
#[test]
fn native_region_font_install_changes_the_real_shape_without_native_source_mutation() {
    let mut model = RichDocModel::new();
    let text = "iiiiiiiiiiiiiiiiiiii";
    let region = model
        .create_region(vec![RegionParagraphContent::default()
            .with_text(StyledString::with_text(text, RichStyle::plain()))])
        .unwrap();
    model
        .set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
    let revision = model.version();
    let base = openapp_text::TextStyle::plain(24.0, Color::rgb(0, 0, 0))
        .with_font_family("DRegionNative".into());
    let mut index = openapp_text::DocLayoutIndex::new();
    let mut pages = openapp_text::DocPageLayout::new();
    install_geometry_font(&["Times New Roman", "Georgia", "Times"]);
    index.relayout(&model, &base, model.page_setup().column_width());
    index
        .prepare_pages(&model, &base, &mut pages, model.page_setup(), None, None)
        .unwrap();
    let old = Rc::clone(
        region_receipt(&pages.pages()[0], PageRegionRole::Header).2[0]
            .shaped()
            .unwrap(),
    );
    let width = old.intrinsic_size().width;
    let generation = pages.prepared_generation();
    install_geometry_font(&["Courier New", "Menlo", "Courier"]);
    index.relayout(&model, &base, model.page_setup().column_width());
    index
        .prepare_pages(&model, &base, &mut pages, model.page_setup(), None, None)
        .unwrap();
    let current = region_receipt(&pages.pages()[0], PageRegionRole::Header).2[0]
        .shaped()
        .unwrap();
    assert!(!Rc::ptr_eq(&old, current));
    assert!((current.intrinsic_size().width - width).abs() > width.abs() * 0.05);
    assert_eq!(model.version(), revision);
    assert!(pages.prepared_generation() > generation);
    let fresh = openapp_text::TextLayoutEngine::new().layout(
        text,
        &base,
        model.page_setup().content_width(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        (current.intrinsic_size().width - fresh.intrinsic_size().width).abs() < 0.001,
        "actual newly installed native face defines the region shape"
    );
}
#[test]
fn native_region_reserve_recarves_original_table_rows_and_repeated_prefixes() {
    let (mut model, _) = geometry_source(2);
    let mut setup = model.page_setup();
    setup.page_height = 350.0;
    setup.margin_top = 40.0;
    setup.margin_bottom = 40.0;
    assert!(model.set_page_setup(setup.clone()));
    let table = model.push_table(18, 1);
    assert!(model.set_table_header_rows(1, 1));
    for row in 0..18 {
        assert!(model.set_table_cell(
            1,
            openapp_model::CellAddr::new(row, 0),
            openapp_text::StyledParagraphCell::with_text_and_breaks(
                format!("original {row}\nsecond native line"),
                RichStyle::plain(),
                openapp_text::DocStoredParagraphBreaks::Preserve
            )
        ));
    }
    let renderer = RegionMetrics::new(50.0);
    let mut index = openapp_text::DocLayoutIndex::new();
    sync_geometry(&mut index, &model, &renderer);
    let mut warm = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut warm,
            setup.clone(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let check = |index: &openapp_text::DocLayoutIndex, pages: &openapp_text::DocPageLayout| {
        let entry = index
            .entries()
            .iter()
            .find(|entry| entry.id == table)
            .expect("original native table");
        table_progress::assert_table_coverage(
            entry,
            pages
                .pages()
                .iter()
                .flat_map(|page| &page.slices)
                .filter(|slice| slice.block == table),
            "current region reserve table coverage",
        );
        let mut repeats = 0;
        for page in pages.pages() {
            for slice in page.slices.iter().filter(|slice| slice.block == table) {
                let rows = slice
                    .table_rows
                    .as_ref()
                    .expect("native table fragment carries original rows");
                if let Some(prefix) = &slice.repeated_table_rows {
                    assert_eq!(*prefix, 0..1);
                    assert!(rows.start >= 1);
                    repeats += 1;
                }
                assert!(
                    slice.height <= page.body_rect().size.height + 0.01,
                    "real ordinary rows and prefix fit prepared body reserve"
                );
            }
        }
        assert!(
            repeats > 0,
            "non-vacuity: actual repeated original header source"
        );
    };
    check(&index, &warm);
    let before = warm.pages()[0].body_rect();
    renderer.height.set(65.0);
    renderer.key.set(1);
    sync_geometry(&mut index, &model, &renderer);
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut warm,
            setup.clone(),
            None,
            Some(&renderer),
        )
        .unwrap();
    check(&index, &warm);
    assert!(warm.pages()[0].body_rect().size.height < before.size.height);
    let mut fresh = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut fresh,
            setup.clone(),
            None,
            Some(&renderer),
        )
        .unwrap();
    let plan = |pages: &openapp_text::DocPageLayout| {
        pages
            .pages()
            .iter()
            .map(|page| {
                page.slices
                    .iter()
                    .map(|s| {
                        (
                            s.block,
                            s.table_rows.clone(),
                            s.repeated_table_rows.clone(),
                            s.table_pieces.clone(),
                            s.column,
                            s.height.to_bits(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        plan(&warm),
        plan(&fresh),
        "current native region reserve cannot reuse old row/header continuation geometry"
    );
}
#[test]
fn native_shared_header_paint_scales_once_with_the_actual_page_zoom() {
    openapp_widgets_testkit::on_main(|| {
        let renderer = Renderer::default();
        let shared = source(Some(PageRegionRole::Header));
        let area = rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let state = handle.edit_state();
        let revision = shared.revision();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 900.0,
            height: 2200.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.observe_native_fills(renderer.probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        for zoom in [0.75, 1.25] {
            handle.set_page_zoom(zoom);
            h.tick_until_idle();
            let visible = *renderer
                .actual_rects(Marker::Header)
                .last()
                .expect("actual visible native header ink after zoom");
            let rect = renderer
                .probe
                .records()
                .iter()
                .rev()
                .find(|fill| fill.color == Marker::Header.color())
                .expect("same callback reached actual native draw CTM")
                .rect;
            eprintln!("F1A2_NATIVE_ZOOM_DIAGNOSTIC zoom={zoom} draw={rect:?} clipped={visible:?} fills={:?}",
                renderer.probe.records().iter().filter(|fill|fill.color==Marker::Header.color()).collect::<Vec<_>>());
            handle.with_page_layout(|pages| {
                for (page, assignment) in pages.pages().iter().enumerate() {
                    let (_, band, entries) = region_receipt(assignment, PageRegionRole::Header);
                    eprintln!(
                        "F1A2_NATIVE_REGION_DIAGNOSTIC page={page} band={band:?} entries={:?}",
                        entries
                            .iter()
                            .map(|entry| (
                                entry.y,
                                entry.height,
                                entry.shaped().unwrap().placeholder_rects()
                            ))
                            .collect::<Vec<_>>()
                    );
                }
            });
            openapp_widgets_testkit::dump(&mut h, &format!("f1a2-header-zoom-diagnostic-{zoom}"))
                .unwrap();
            assert!((rect.size.width - 70.0 * zoom).abs() < 0.01);
            assert!((rect.size.height - 120.0 * zoom).abs() < 0.01);
            let (page, native) = handle
                .with_page_layout(|pages| {
                    let page = pages.pages().len() - 1;
                    let (_, band, entries) =
                        region_receipt(&pages.pages()[page], PageRegionRole::Header);
                    let entry = &entries[0];
                    let placeholder = entry.shaped().unwrap().placeholder_rects()[0];
                    (
                        page,
                        Rect::<Local>::new(
                            band.origin.x + entry.indent + placeholder.origin.x,
                            band.origin.y + entry.y + placeholder.origin.y,
                            placeholder.size.width,
                            placeholder.size.height,
                        ),
                    )
                })
                .unwrap();
            let card = handle.page_rect(page).unwrap();
            assert!((rect.origin.x - (card.origin.x + native.origin.x * zoom)).abs() < 0.01);
            assert!((rect.origin.y - (card.origin.y + native.origin.y * zoom)).abs() < 0.01);
            assert_eq!(h.snapshot().scale_factor(), 1.0);
            let rgba = h.pixel_at(
                (visible.origin.x + visible.size.width / 2.0) as u32,
                (visible.origin.y + visible.size.height / 2.0) as u32,
            );
            let color = Marker::Header.color();
            assert_eq!(
                rgba,
                [color.r(), color.g(), color.b(), color.a()],
                "actual zoomed header remains exact opaque native ink after paragraph clipping"
            );
            assert_eq!(handle.page_layout_status(), Some(Ok(())));
            assert_eq!(handle.edit_state(), state);
            assert_eq!(shared.revision(), revision);
            assert_eq!(handle.page_count(), Some(2));
            openapp_widgets_testkit::dump(&mut h, &format!("f1a2-header-zoom-{zoom}")).unwrap();
        }
    });
}
