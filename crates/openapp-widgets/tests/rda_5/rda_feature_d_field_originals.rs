//! Native field originals declared before the field glyph/preparation producer.
//! Existing mounted view/AX/slot queries only; no future field-plan query API.
use openapp_geo::{
    space::{Local, Rect},
    Point, Size,
};
use openapp_paint::{test_support::NativeFillProbe, Color, Paint};
use openapp_text::{
    Affinity, BytePos, DocAddress, DocCaret, DocFieldKind, DocSelection, DocTextEdit,
    PageRegionBinding, PageRegionRole, RegionParagraphContent, ResolvedDocAddress, RichDocModel,
    RichStyle, StyledString,
};
use openapp_widget::{Renderable, Sizable as _, Styled as _, Widget, WidgetApp};
use std::{any::Any, cell::Cell, rc::Rc};
fn green() -> Color {
    Color::rgb(15, 140, 50)
}
fn blue() -> Color {
    Color::rgb(25, 50, 210)
}
#[derive(Clone)]
struct BodyMarker;
#[derive(Clone)]
struct Renderer {
    field_calls: Rc<Cell<usize>>,
    body_calls: Rc<Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for Renderer {
    fn measure(&self, payload: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        if payload.is::<BodyMarker>() {
            self.body_calls.set(self.body_calls.get() + 1);
        } else {
            self.field_calls.set(self.field_calls.get() + 1);
        }
        Size {
            width: 20.0,
            height: 20.0,
        }
    }
    fn describe(&self, payload: &dyn Any) -> String {
        if payload.is::<BodyMarker>() {
            "body marker".into()
        } else {
            self.field_calls.set(self.field_calls.get() + 1);
            "opaque field".into()
        }
    }
    fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
        if !payload.is::<BodyMarker>() {
            self.field_calls.set(self.field_calls.get() + 1);
        }
        None
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        let color = if payload.is::<BodyMarker>() {
            blue()
        } else {
            self.field_calls.set(self.field_calls.get() + 1);
            Color::rgb(220, 20, 180)
        };
        ctx.painter.fill_rect(bounds, &Paint::Solid(color));
    }
}
fn append_page(model: &mut RichDocModel) {
    model.push_page_break();
    let block = model.block_count();
    model.push_paragraph("", RichStyle::plain());
    model.insert_object(
        DocCaret {
            block,
            pos: BytePos(0),
        },
        Rc::new(BodyMarker),
    );
}
fn seed(count: usize) -> (RichDocModel, openapp_text::RegionId, DocAddress, DocAddress) {
    let mut model = RichDocModel::new();
    model.insert_object(DocCaret::start(), Rc::new(BodyMarker));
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
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    for _ in 1..count {
        append_page(&mut model);
    }
    let style = RichStyle::plain()
        .with_color(Some(green()))
        .with_font_size(Some(36.0));
    let region = model
        .create_region(vec![
            RegionParagraphContent::default().with_text(StyledString::with_text("Page ", style))
        ])
        .unwrap();
    model
        .set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
    let number = model
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(5),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let (after, _) = model
        .insert_field_selection(DocSelection::new(number), DocFieldKind::PageNumber)
        .unwrap();
    let slash = model.edit_text(after, DocTextEdit::Insert("/")).unwrap();
    let total = slash.caret;
    model
        .insert_field_selection(slash, DocFieldKind::TotalPages)
        .unwrap();
    assert_eq!(
        model.field_at_address(number),
        Some(DocFieldKind::PageNumber)
    );
    assert_eq!(
        model.field_at_address(total),
        Some(DocFieldKind::TotalPages)
    );
    (model, region, number, total)
}
fn native_plan(pages: &openapp_text::DocPageLayout) -> String {
    let plan = pages
        .pages()
        .iter()
        .map(|page| {
            let source = page
                .region_layout(PageRegionRole::Header)
                .map(|(id, band, entries)| {
                    (
                        id,
                        band,
                        entries
                            .iter()
                            .map(|entry| {
                                (
                                    entry.id,
                                    entry.y,
                                    entry.height,
                                    entry.shaped().unwrap().placeholder_rects(),
                                )
                            })
                            .collect::<Vec<_>>(),
                    )
                });
            (
                page.body_rect(),
                page.placed_slices()
                    .map(|(slice, top)| {
                        (
                            slice.block,
                            slice.first_line,
                            slice.line_count,
                            slice.column,
                            top,
                            slice.height,
                        )
                    })
                    .collect::<Vec<_>>(),
                source,
            )
        })
        .collect::<Vec<_>>();
    format!("{plan:?}")
}
struct Changes;
impl accesskit_consumer::TreeChangeHandler for Changes {
    fn node_added(&mut self, _: &accesskit_consumer::Node<'_>) {}
    fn node_updated(&mut self, _: &accesskit_consumer::Node<'_>, _: &accesskit_consumer::Node<'_>) {
    }
    fn node_removed(&mut self, _: &accesskit_consumer::Node<'_>) {}
    fn focus_moved(
        &mut self,
        _: Option<&accesskit_consumer::Node<'_>>,
        _: Option<&accesskit_consumer::Node<'_>>,
    ) {
    }
}
// Same live native source, independent detached page destination. The public
// paint_page path freezes a one-page range internally; its local page zero
// must keep the original physical page's numeric field value.
struct FieldPageReplay {
    inner: openapp_widgets::Container,
    handle: openapp_widgets::RichDocAreaHandle,
    page: openapp_signals::Signal<usize>,
    destination: openapp_widget::DetachedPaintFixture,
    painted: Rc<Cell<bool>>,
}
impl Renderable for FieldPageReplay {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: Rect<openapp_geo::space::Committed>,
    ) {
        self.inner.paint(ctx, bounds);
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
impl Widget for FieldPageReplay {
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
        self.inner.style_properties()
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.inner.register_children(arena)
    }
}
fn assert_field_replay(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    live: Rect<Local>,
    native: Rect<Local>,
    caret_x: Option<f32>,
) {
    let frame = h.snapshot();
    let frame_width = frame.width() as usize;
    let rgba = frame.rgba();
    let mask = |x: f32, y: f32| {
        let mut result = Vec::new();
        for dy in 0..live.size.height.ceil() as u32 {
            for dx in 0..live.size.width.ceil() as u32 {
                let original_x = live.origin.x.floor() + dx as f32;
                let chrome = dx < 2
                    || dx + 2 >= live.size.width.ceil() as u32
                    || dy < 2
                    || dy + 2 >= live.size.height.ceil() as u32
                    || caret_x.is_some_and(|caret| (original_x - caret).abs() < 3.0);
                let px = x.floor() as u32 + dx;
                let py = y.floor() as u32 + dy;
                assert!(
                    px < frame.width() && py < frame.height(),
                    "actual native field replay sample lies inside the physical frame"
                );
                let offset = (py as usize * frame_width + px as usize) * 4;
                let pixel = &rgba[offset..offset + 4];
                result.push(!chrome && pixel[0] == 15 && pixel[1] == 140 && pixel[2] == 50);
            }
        }
        result
    };
    let source = mask(live.origin.x, live.origin.y);
    let replay = mask(780.0 + native.origin.x, native.origin.y);
    assert!(
        source.iter().filter(|&&ink| ink).count() > 8,
        "actual native numeric glyph has opaque green ink"
    );
    assert_eq!(source,replay,"detached one-page replay must retain the actual original physical page's field glyph, not renumber its local page zero");
}

fn digit_boundary(before: usize) {
    openapp_widgets_testkit::on_main(move || {
        let (model, region, number, total) = seed(before);
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let scroll = area.controller().clone();
        let replay_page = openapp_signals::Signal::new(before - 1);
        let replay_target = replay_page.clone();
        let replayed = Rc::new(Cell::new(false));
        let replay_result = replayed.clone();
        let replay_handle = handle.clone();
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
            WidgetApp::root(FieldPageReplay {
                inner: openapp_widgets::container().body(area.width(760.0).height(620.0)),
                handle: replay_handle,
                page: replay_target,
                destination,
                painted: replay_result,
            })
        }))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_count(), Some(before));
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        handle.scroll_to_page(before - 1);
        h.tick_until_idle();
        assert!(scroll.offset_signal().peek().y > 0.0);
        assert!(
            probe.records().iter().any(|fill| fill.color == blue()),
            "ordinary body object reaches actual native backend"
        );
        assert!(renderer.body_calls.get() > 0);
        let slots = handle
            .with_page_layout(|pages| {
                let (source, band, entries) = pages.pages()[before - 1]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                assert_eq!(source, region);
                let entry = &entries[0];
                entry
                    .shaped()
                    .unwrap()
                    .placeholder_rects()
                    .into_iter()
                    .map(|rect| {
                        Rect::<Local>::new(
                            band.origin.x + entry.indent + rect.origin.x,
                            band.origin.y + entry.y + rect.origin.y,
                            rect.size.width,
                            rect.size.height,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap();
        assert_eq!(slots.len(), 2);
        assert!(slots
            .iter()
            .all(|slot| slot.size.width > 0.0 && slot.size.height > 0.0));
        let card = handle.page_rect(before - 1).unwrap();
        let offset = scroll.offset_signal().peek();
        let rect = Rect::<Local>::new(
            card.origin.x - offset.x + slots[0].origin.x,
            card.origin.y - offset.y + slots[0].origin.y,
            slots[0].size.width,
            slots[0].size.height,
        );
        let point = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        h.click_at(point);
        h.tick_until_idle();
        assert!(
            matches!(handle.edit_state().selection.caret,DocAddress::Region{region:source,..}if source==region)
        );
        assert_eq!(
            handle.edit_state().region_occurrence.unwrap().page,
            before - 1
        );
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        let mut actual_green = 0;
        for y in (rect.origin.y.ceil() as u32 + 2)
            ..((rect.origin.y + rect.size.height).floor() as u32).saturating_sub(2)
        {
            for x in (rect.origin.x.ceil() as u32 + 2)
                ..((rect.origin.x + rect.size.width).floor() as u32).saturating_sub(2)
            {
                let rgba = h.pixel_at(x, y);
                if rgba
                    .into_iter()
                    .zip([green().r(), green().g(), green().b(), green().a()])
                    .all(|(a, b)| a.abs_diff(b) <= 6)
                {
                    actual_green += 1;
                }
            }
        }
        openapp_widgets_testkit::dump(&mut h, &format!("f6b-original-{before}-field-glyph-before"))
            .unwrap();
        assert!(
            actual_green > 2,
            "native page-field digits must paint inside their actual original reserved slot"
        );
        assert!(
            replayed.get(),
            "actual public detached page replay executed"
        );
        for slot in &slots {
            let live = Rect::<Local>::new(
                card.origin.x - offset.x + slot.origin.x,
                card.origin.y - offset.y + slot.origin.y,
                slot.size.width,
                slot.size.height,
            );
            assert_field_replay(
                &mut h,
                live,
                *slot,
                handle
                    .caret_rect_signal()
                    .peek()
                    .map(|caret| caret.origin.x),
            );
        }
        assert_eq!(
            renderer.field_calls.get(),
            0,
            "semantic fields must bypass ordinary object renderer measurement and paint"
        );
        let full = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let tree_id = full.tree_id;
        let source = full
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::MultilineTextInput
                    && node.value().is_some_and(|value| value.starts_with("Page "))
            })
            .map(|(id, _)| *id)
            .unwrap();
        let mut tree = accesskit_consumer::Tree::new(full, true);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(source, tree_id)
                .unwrap()
                .document_range()
                .text(),
            format!("Page {before}/{before}")
        );
        let source_version = shared.borrow_untracked().region(region).unwrap().version();
        {
            let mut model = shared.borrow_mut();
            model.push_page_break();
            let block = model.block_count();
            model.push_paragraph("", RichStyle::plain());
            model.insert_object(
                DocCaret {
                    block,
                    pos: BytePos(0),
                },
                Rc::new(BodyMarker),
            );
        }
        assert_eq!(handle.page_count(), Some(before + 1));
        assert_eq!(
            shared.borrow_untracked().region(region).unwrap().version(),
            source_version
        );
        let update = {
            let rt = h
                .app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap();
            rt.drain_pending_signal_dirty();
            rt.publish_ax().into_accesskit()
        };
        tree.update_and_process_changes(update, &mut Changes);
        assert_eq!(tree.state().node_by_tree_local_id(source,tree_id).unwrap().document_range().text(),format!("Page {before}/{}",before+1),
        "total pages republishes through actual incremental AX despite unchanged native header source version");
        let grown = handle
            .with_page_layout(|pages| {
                let (_, _, entries) = pages.pages()[before]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                entries[0].shaped().unwrap().placeholder_rects()
            })
            .unwrap();
        assert_eq!(grown.len(), 2);
        assert!(
            grown[0].size.width > slots[0].size.width + 1.0
                && grown[1].size.width > slots[1].size.width + 1.0,
            "both native page and total reservations grow across the actual decimal digit boundary"
        );
        assert_eq!(
            shared.borrow_untracked().field_at_address(number),
            Some(DocFieldKind::PageNumber)
        );
        assert_eq!(
            shared.borrow_untracked().field_at_address(total),
            Some(DocFieldKind::TotalPages)
        );
        handle.scroll_to_page(before);
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, &format!("f6b-original-{before}-field-glyph-after"))
            .unwrap();
        // A changed input context starts canonical slots. The previous wider
        // page/total labels must not become remembered document geometry.
        {
            let mut model = shared.borrow_mut();
            let last = model.block_count() - 1;
            let previous = last - 2;
            let start = DocCaret {
                block: previous,
                pos: model.paragraph(previous).len(),
            };
            let end = DocCaret {
                block: last,
                pos: model.paragraph(last).len(),
            };
            model.delete_range(start, end);
        }
        assert_eq!(handle.page_count(), Some(before));
        let shrunk = handle
            .with_page_layout(|pages| {
                let (_, _, entries) = pages.pages()[before - 1]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                entries[0].shaped().unwrap().placeholder_rects()
            })
            .unwrap();
        assert_eq!(shrunk.iter().map(|rect|rect.size).collect::<Vec<_>>(),slots.iter().map(|rect|rect.size).collect::<Vec<_>>(),
        "new smaller actual context resets canonical reservations after the digit boundary shrinks");
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, &format!("f6b-original-{before}-field-glyph-shrunk"))
            .unwrap();
    });
}
#[test]
fn actual_native_fields_resolve_and_grow_across_9_to_10_pages() {
    digit_boundary(9);
}
#[test]
fn actual_native_fields_resolve_and_grow_across_99_to_100_pages() {
    digit_boundary(99);
}

#[test]
fn actual_total_page_field_header_wrap_feedback_terminates_and_matches_a_fresh_view() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::Paragraph as _;
        let engine = openapp_text::TextLayoutEngine::new();
        let style = openapp_text::TextStyle::plain(36.0, green());
        let nine = engine
            .layout(
                "Page 9",
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        let ten = engine
            .layout(
                "Page 10",
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        assert!(
            nine.is_finite() && nine > 0.0 && ten > nine + 1.0,
            "actual native glyph metric precondition"
        );
        let width = (nine + ten) * 0.5;
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "x");
        assert!(model.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(width + 144.0)
                .with_page_height(200.0)
                .with_margin_top(30.0)
                .with_margin_bottom(30.0)
                .with_margin_left(72.0)
                .with_margin_right(72.0)
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        let region = model
            .create_region(vec![{
                let mut sync_fixture = RegionParagraphContent::default();
                sync_fixture.text = StyledString::with_text("Page ", {
                    let mut sync_fixture = RichStyle::plain();
                    sync_fixture.color = Some(green());
                    sync_fixture.font_size = Some(36.0);
                    sync_fixture
                });
                sync_fixture
            }])
            .unwrap();
        model
            .set_page_region(
                PageRegionRole::Header,
                Some({
                    let mut sync_fixture = PageRegionBinding::new(region);
                    sync_fixture.settings = Default::default();
                    sync_fixture
                }),
            )
            .unwrap();
        let at = model
            .address_of(ResolvedDocAddress::Region {
                region,
                paragraph: 0,
                pos: BytePos(5),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        model
            .insert_field_selection(DocSelection::new(at), DocFieldKind::TotalPages)
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 620.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        // Native body source, font and carve determine the threshold; no guessed
        // line height, mocked page count or field resolver supplies this search.
        for _ in 0..200 {
            let pages = handle.page_count().unwrap();
            if pages >= 9 {
                break;
            }
            shared.borrow_mut().push_paragraph("x", RichStyle::plain());
        }
        assert_eq!(
            handle.page_count(),
            Some(9),
            "actual preparation status: {:?}",
            handle.page_layout_status()
        );
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f6b-original-total-feedback-nine").unwrap();
        assert_eq!(renderer.field_calls.get(),0,"native total-page feedback must not measure or paint through the ordinary object renderer");
        let before = handle
            .with_page_layout(|pages| pages.pages()[0].body_rect())
            .unwrap();
        let version = shared.borrow_untracked().region(region).unwrap().version();
        let mut count = 9;
        for _ in 0..100 {
            shared.borrow_mut().push_paragraph("x", RichStyle::plain());
            count = handle.page_count().unwrap();
            if count > 9 {
                break;
            }
        }
        assert!(count>10,"two-digit native field wraps the header and feeds back into more than the initial tenth page");
        assert_eq!(
            shared.borrow_untracked().region(region).unwrap().version(),
            version
        );
        let after = handle
            .with_page_layout(|pages| pages.pages()[0].body_rect())
            .unwrap();
        assert!(
            after.size.height < before.size.height - 20.0,
            "the SAME native header line wrap changes the actual body reserve"
        );
        let stable = handle.with_page_layout(native_plan).unwrap();
        for _ in 0..4 {
            assert_eq!(handle.page_count(), Some(count));
            assert_eq!(handle.with_page_layout(native_plan).unwrap(), stable);
        }
        h.tick_until_idle();
        let update = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| node.value() == Some(format!("Page {count}").as_str())),
            "actual accepted total is published from the converged plan"
        );
        openapp_widgets_testkit::dump(&mut h, "f6b-original-total-feedback-converged").unwrap();
        let frozen = shared.borrow_untracked().clone();
        drop(h);
        let fresh_area =
            openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(frozen))
                .font_size(16.0)
                .paged(true)
                .object_renderer(renderer.clone());
        let fresh = fresh_area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 620.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(fresh_area)));
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(fresh.page_count(), Some(count));
        assert_eq!(fresh.with_page_layout(native_plan).unwrap(),stable,
        "fresh canonical field slots and warm grown slots accept the same native page/source plan");
        assert_eq!(renderer.field_calls.get(), 0);
        openapp_widgets_testkit::dump(&mut h, "f6b-original-total-feedback-fresh").unwrap();
    });
}

fn source_version(model: &RichDocModel, address: DocAddress) -> u64 {
    match model.resolve_address(address).unwrap() {
        ResolvedDocAddress::Region {
            region, paragraph, ..
        } => model.region(region).unwrap().paragraphs()[paragraph].version(),
        ResolvedDocAddress::Document { caret, .. } => model.block(caret.block).version(),
        ResolvedDocAddress::Cell { caret, .. } => model.block(caret.block).version(),
        ResolvedDocAddress::Atomic { .. } => panic!("native field is text"),
    }
}
fn field_incremental(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
) -> accesskit::TreeUpdate {
    let rt = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap();
    rt.drain_pending_signal_dirty();
    rt.publish_ax().into_accesskit()
}
fn native_field_reason_case(story: u8) {
    openapp_widgets_testkit::on_main(move || {
        let mut model = RichDocModel::new();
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
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        let target_region = model
            .create_region(vec![RegionParagraphContent::default()])
            .unwrap();
        let target = model
            .address_of(ResolvedDocAddress::Region {
                region: target_region,
                paragraph: 0,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let reference = model
            .create_anchor(target, openapp_text::AnchorGravity::After)
            .unwrap();
        let field = match story {
            0 => {
                model.insert_text(DocCaret::start(), "Reference ");
                model
                    .address_of(ResolvedDocAddress::Document {
                        caret: DocCaret {
                            block: 0,
                            pos: BytePos("Reference ".len()),
                        },
                        affinity: Affinity::Downstream,
                    })
                    .unwrap()
            }
            1 => {
                model.insert_text(DocCaret::start(), "body");
                model.insert_table_block(
                    DocCaret {
                        block: 0,
                        pos: BytePos(4),
                    },
                    1,
                    1,
                );
                assert!(model.set_table_cell(
                    1,
                    openapp_model::CellAddr::new(0, 0),
                    openapp_text::StyledParagraphCell::with_text("Reference ", RichStyle::plain())
                ));
                model
                    .address_of(ResolvedDocAddress::Cell {
                        caret: openapp_text::CellCaret::new(1, 0, 0, BytePos("Reference ".len())),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap()
            }
            _ => {
                model.insert_text(DocCaret::start(), "body");
                let region = model
                    .create_region(vec![RegionParagraphContent::default()
                        .with_text(StyledString::with_text("Reference ", RichStyle::plain()))])
                    .unwrap();
                model
                    .set_page_region(
                        PageRegionRole::Header,
                        Some(PageRegionBinding::new(region).with_settings(Default::default())),
                    )
                    .unwrap();
                model
                    .address_of(ResolvedDocAddress::Region {
                        region,
                        paragraph: 0,
                        pos: BytePos("Reference ".len()),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap()
            }
        };
        model
            .insert_field_selection(
                DocSelection::new(field),
                DocFieldKind::PageReference(reference),
            )
            .unwrap();
        assert_eq!(
            model.field_reference_target(field),
            Some(Ok(target)),
            "the original target is attached but genuinely unplaced"
        );
        let jump = model
            .create_anchor(field, openapp_text::AnchorGravity::Before)
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .read_only(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 900.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert!(handle.go_to_reference(jump).is_ok());
        h.tick_until_idle();
        assert_eq!(
            handle.edit_state().selection.caret,
            field,
            "actual native reference navigation chooses the original source"
        );
        let full = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let tree_id = full.tree_id;
        openapp_widgets_testkit::dump(&mut h, &format!("f6b-original-reason-{story}-unplaced"))
            .unwrap();
        let (id, node) = full
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::TextRun && node.value() == Some("?"))
            .expect("unresolved native field must publish one original selectable TextRun");
        assert_eq!(node.character_lengths(), &[1]);
        assert!(node.description().unwrap().contains("physical placement"));
        let id = *id;
        let mut tree = accesskit_consumer::Tree::new(full, true);
        let check = |tree: &accesskit_consumer::Tree, value: &str, reason: Option<&str>| {
            let node = tree
                .state()
                .node_by_tree_local_id(id, tree_id)
                .expect("same original field run survives native source publication");
            assert_eq!(node.value().as_deref(), Some(value));
            match reason {
                Some(reason) => assert!(node.description().unwrap().contains(reason)),
                None => assert!(
                    !node.has_description(),
                    "resolving the field clears its old platform description"
                ),
            }
        };
        check(&tree, "?", Some("physical placement"));
        let version = source_version(&shared.borrow_untracked(), field);
        let huge = {
            let mut model = shared.borrow_mut();
            let huge = model
                .create_region(vec![RegionParagraphContent::default().with_text(
                    StyledString::with_text("oversized footer\n".repeat(100), RichStyle::plain()),
                )])
                .unwrap();
            model
                .set_page_region(
                    PageRegionRole::Footer,
                    Some(PageRegionBinding::new(huge).with_settings(Default::default())),
                )
                .unwrap();
            huge
        };
        assert!(handle.page_layout_status().unwrap().is_err());
        assert_eq!(source_version(&shared.borrow_untracked(), field), version);
        tree.update_and_process_changes(field_incremental(&mut h), &mut Changes);
        check(&tree, "?", Some("unavailable in this view"));
        shared
            .borrow_mut()
            .set_page_region(PageRegionRole::Footer, None)
            .unwrap();
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        tree.update_and_process_changes(field_incremental(&mut h), &mut Changes);
        check(&tree, "?", Some("physical placement"));
        shared
            .borrow_mut()
            .set_page_region(
                PageRegionRole::Footer,
                Some(PageRegionBinding::new(target_region).with_settings(Default::default())),
            )
            .unwrap();
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        tree.update_and_process_changes(field_incremental(&mut h), &mut Changes);
        check(&tree, "1", None);
        shared
            .borrow_mut()
            .set_page_region(PageRegionRole::Footer, None)
            .unwrap();
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        tree.update_and_process_changes(field_incremental(&mut h), &mut Changes);
        check(&tree, "?", Some("physical placement"));
        assert!(shared.borrow_mut().remove_region(target_region));
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert_eq!(
            shared.borrow_untracked().field_reference_target(field),
            Some(Err(openapp_text::ReferenceError::DetachedTarget))
        );
        tree.update_and_process_changes(field_incremental(&mut h), &mut Changes);
        check(&tree, "?", Some("detached"));
        assert_eq!(source_version(&shared.borrow_untracked(), field), version);
        assert_eq!(renderer.field_calls.get(), 0);
        assert!(
            shared.borrow_untracked().region(huge).is_some(),
            "unused template is retained natively without being a current plan"
        );
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, &format!("f6b-original-reason-{story}-detached"))
            .unwrap();
        // The app's source writes are steps of the document history: Undo restores the removed target region.
        assert!(handle.undo());
        assert!(
            shared.borrow_untracked().region(target_region).is_some(),
            "Undo steps back through the app's region removal"
        );
    });
}
#[test]
fn actual_body_field_platform_reason_updates_on_same_question_mark_and_source_version() {
    native_field_reason_case(0);
}
#[test]
fn actual_cell_field_platform_reason_updates_on_same_question_mark_and_source_version() {
    native_field_reason_case(1);
}
#[test]
fn actual_region_field_platform_reason_updates_on_same_question_mark_and_source_version() {
    native_field_reason_case(2);
}

#[test]
fn page_reference_to_repeated_region_uses_first_actual_occurrence_and_not_clicked_copy() {
    openapp_widgets_testkit::on_main(|| {
        let (mut model, region, _, _) = seed(9);
        // Replace only this source's original content using the ordinary story edit.
        let first = model
            .address_of(ResolvedDocAddress::Region {
                region,
                paragraph: 0,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let end = model
            .address_of(ResolvedDocAddress::Region {
                region,
                paragraph: 0,
                pos: model.region(region).unwrap().paragraphs()[0].len(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let after = model
            .edit_text(
                DocSelection::new(end).with_anchor(Some(first)),
                DocTextEdit::Insert("Reference "),
            )
            .unwrap();
        let target = model
            .create_anchor(first, openapp_text::AnchorGravity::After)
            .unwrap();
        let field = after.caret;
        model
            .insert_field_selection(after, DocFieldKind::PageReference(target))
            .unwrap();
        model
            .set_page_region_override(
                openapp_text::PageRegionVariant::First,
                PageRegionRole::Header,
                openapp_text::PageRegionOverride::Blank,
            )
            .unwrap();
        let jump = model
            .create_anchor(field, openapp_text::AnchorGravity::Before)
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let scroll = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 620.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        for _ in 0..3 {
            h.tick();
        }
        handle
            .with_page_layout(|pages| {
                assert_eq!(pages.pages().len(), 9);
                assert!(pages.pages()[0]
                    .region_layout(PageRegionRole::Header)
                    .is_none());
                assert_eq!(
                    pages.pages()[1]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .0,
                    region
                );
            })
            .unwrap();
        assert!(handle.go_to_reference(jump).is_ok());
        handle.scroll_to_page(8);
        h.tick_until_idle();
        let native = handle
            .with_page_layout(|pages| {
                let (_, band, entries) = pages.pages()[8]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                let entry = &entries[0];
                let rect = entry.shaped().unwrap().placeholder_rects()[0];
                Rect::<Local>::new(
                    band.origin.x + entry.indent + rect.origin.x,
                    band.origin.y + entry.y + rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                )
            })
            .unwrap();
        let card = handle.page_rect(8).unwrap();
        let offset = scroll.offset_signal().peek();
        h.click_at(Point::new(
            card.origin.x - offset.x + native.origin.x + native.size.width * 0.5,
            card.origin.y - offset.y + native.origin.y + native.size.height * 0.5,
        ));
        h.tick_until_idle();
        assert_eq!(handle.edit_state().region_occurrence.unwrap().page, 8);
        let full = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let tree_id = full.tree_id;
        openapp_widgets_testkit::dump(&mut h, "f6b-original-reference-first-physical-second-page")
            .unwrap();
        let source = full
            .nodes
            .iter()
            .find(|(_, node)| node.value() == Some("Reference 2"))
            .map(|(id, _)| *id)
            .expect(
                "reference field resolves first ACTUAL source occurrence, never clicked later copy",
            );
        let mut tree = accesskit_consumer::Tree::new(full, true);
        let version = shared.borrow_untracked().region(region).unwrap().version();
        shared
            .borrow_mut()
            .set_page_region_override(
                openapp_text::PageRegionVariant::First,
                PageRegionRole::Header,
                openapp_text::PageRegionOverride::Inherit,
            )
            .unwrap();
        assert_eq!(handle.page_count(), Some(9));
        assert_eq!(
            shared.borrow_untracked().region(region).unwrap().version(),
            version
        );
        tree.update_and_process_changes(field_incremental(&mut h), &mut Changes);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(source, tree_id)
                .unwrap()
                .document_range()
                .text(),
            "Reference 1"
        );
        assert_eq!(handle.edit_state().region_occurrence.unwrap().page, 8);
        assert_eq!(renderer.field_calls.get(), 0);
    });
}

#[test]
fn native_field_in_bidi_heading_keeps_one_character_at_mapping_and_original_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "אב  Latin tail");
        let at = model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos("אב ".len()),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (_, original_id) = model
            .insert_field_selection(DocSelection::new(at), DocFieldKind::PageNumber)
            .unwrap();
        let (_, original_payload) = model.object_at_address(at).unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(20.0)
            .paged(true)
            .object_renderer(renderer.clone());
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
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        h.tick_until_idle();
        handle.set_heading_level(Some(openapp_text::HeadingLevel::H2));
        h.tick_until_idle();
        let full = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let (run_id, run) = full
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::TextRun && node.value() == Some("1"))
            .expect(
                "native semantic field must be one isolated actual TextRun inside its bidi heading",
            );
        let run_id = *run_id;
        assert_eq!(run.character_lengths(), &[1]);
        assert_eq!(run.character_positions().unwrap().len(), 1);
        assert_eq!(run.character_widths().unwrap().len(), 1);
        assert!(run.bounds().is_some());
        assert!(run.description().is_none());
        assert!(
            run.previous_on_line().is_some() && run.next_on_line().is_some(),
            "atomic field retains both existing on-line links"
        );
        let heading = full
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Heading)
            .unwrap();
        assert_eq!(heading.1.level(), Some(2));
        assert!(heading.1.children().contains(&run_id));
        let heading_id = heading.0;
        assert!(full
            .nodes
            .iter()
            .any(|(_, n)| n.role() == accesskit::Role::TextRun
                && n.text_direction() == Some(accesskit::TextDirection::RightToLeft)));
        assert!(full
            .nodes
            .iter()
            .any(|(_, n)| n.role() == accesskit::Role::TextRun
                && n.text_direction() == Some(accesskit::TextDirection::LeftToRight)));
        let tree_id = full.tree_id;
        let tree = accesskit_consumer::Tree::new(full, true);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(heading_id, tree_id)
                .unwrap()
                .document_range()
                .text(),
            "אב 1 Latin tail"
        );
        let owner = accesskit::NodeId(handle.widget_id().unwrap().raw().get());
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::SetTextSelection,
                target_tree: accesskit::TreeId::ROOT,
                target_node: owner,
                data: Some(accesskit::ActionData::SetTextSelection(
                    accesskit::TextSelection {
                        anchor: accesskit::TextPosition {
                            node: run_id,
                            character_index: 0,
                        },
                        focus: accesskit::TextPosition {
                            node: run_id,
                            character_index: 1,
                        },
                    },
                )),
            },
        );
        h.tick_until_idle();
        let selected = handle.edit_state().selection;
        let end = "אב ".len() + "\u{fffc}".len();
        assert!(matches!(selected.caret,DocAddress::Document{pos,..}if pos.0==end));
        assert!(matches!(selected.anchor,Some(DocAddress::Document{pos,..})if pos.0=="אב ".len()));
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("1"),
            "plain selected text reads the same accepted field glyph value"
        );
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "X".into() }.build());
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "אב X Latin tail");
        assert!(handle.undo());
        h.tick_until_idle();
        let (id, payload) = shared.borrow_untracked().object_at_address(at).unwrap();
        assert_eq!(id, original_id);
        assert!(Rc::ptr_eq(&payload, &original_payload));
        assert_eq!(handle.edit_state().selection, selected);
        assert_eq!(renderer.field_calls.get(),0,
        "native field painting/measurement/description/baseline must never call the opaque renderer");
    });
}

#[test]
fn actual_scripted_native_field_matches_same_line_scripted_literal_metrics_and_ink() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        let prefix = "script field: ";
        model.insert_text(DocCaret::start(), prefix);
        let at = model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(prefix.len()),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (after, original) = model
            .insert_field_selection(DocSelection::new(at), DocFieldKind::PageNumber)
            .unwrap();
        let end = model.edit_text(after, DocTextEdit::Insert(" 1")).unwrap();
        let selected = DocSelection::new(end.caret).with_anchor(Some(at));
        assert_eq!(
            model.edit_runs(selected, openapp_text::RunEdit::Color(Some(green()))),
            Some(true)
        );
        assert_eq!(
            model.edit_runs(
                selected,
                openapp_text::RunEdit::absolute_flag(openapp_text::RunFormat::Superscript, true)
            ),
            Some(true)
        );
        let payload = model.object_at_address(at).unwrap().1;
        let shared = openapp_text::SharedRichDocModel::new(model);
        let revision = shared.revision();
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(36.0)
            .paged(true)
            .object_renderer(renderer.clone());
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
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        assert_eq!(
            handle.page_layout_status(),
            Some(Ok(())),
            "scripted field native preparation status"
        );
        let ax = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let field = ax
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::TextRun && n.value() == Some("1"))
            .expect("native scripted field must publish its actual isolated glyph run")
            .1
            .clone();
        let literal = &ax
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::TextRun
                    && n.value()
                        .is_some_and(|s| s.starts_with(' ') && s.ends_with('1'))
            })
            .expect("independent same-line literal scripted digit native row")
            .1;
        assert_eq!(field.character_lengths(), &[1]);
        assert_eq!(literal.character_lengths(), &[1, 1]);
        let field_rect = field.bounds().unwrap();
        let literal_rect = literal.bounds().unwrap();
        let field_x = field_rect.x0 + field.character_positions().unwrap()[0] as f64;
        let field_width = field.character_widths().unwrap()[0] as f64;
        let literal_x = literal_rect.x0 + literal.character_positions().unwrap()[1] as f64;
        let literal_width = literal.character_widths().unwrap()[1] as f64;
        let frame = h.snapshot();
        let pixels = frame.rgba();
        let width = frame.width() as usize;
        let ink = |left: f64, advance: f64| {
            let mut top = usize::MAX;
            let mut bottom = 0;
            let mut count = 0;
            for y in 0..frame.height() as usize {
                for x in 0..width {
                    if (x as f64) < left - 1.0 || (x as f64) > left + advance + 1.0 {
                        continue;
                    }
                    let rgba = &pixels[(y * width + x) * 4..(y * width + x + 1) * 4];
                    if rgba
                        .iter()
                        .copied()
                        .zip([green().r(), green().g(), green().b(), green().a()])
                        .all(|(a, b)| a.abs_diff(b) <= 6)
                    {
                        top = top.min(y);
                        bottom = bottom.max(y);
                        count += 1;
                    }
                }
            }
            (top, bottom, count)
        };
        let actual = ink(field_x, field_width);
        let expected = ink(literal_x, literal_width);
        openapp_widgets_testkit::dump(&mut h, "f6b-original-scripted-field-and-literal-native")
            .unwrap();
        assert!(
            actual.2 > 2 && expected.2 > 2,
            "native scripted field must paint actual source-colored digit ink"
        );
        assert!((field_width-literal_width).abs()<0.2&&actual.0.abs_diff(expected.0)<=1&&actual.1.abs_diff(expected.1)<=1,
        "native semantic field must share the same script size and baseline fold as the original literal digit");
        assert_eq!(renderer.field_calls.get(), 0);
        assert_eq!(shared.revision(), revision);
        let model = shared.borrow_untracked();
        let (id, after_payload) = model.object_at_address(at).unwrap();
        assert_eq!(id, original);
        assert!(Rc::ptr_eq(&payload, &after_payload));
        assert!(model
            .run_format(selected)
            .unwrap()
            .styles()
            .iter()
            .all(|style| style.superscript));
        assert_eq!(handle.page_count(), Some(1));
    });
}

#[derive(Clone)]
struct FieldPreeditRenderer {
    inner: Renderer,
    measures: Rc<Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for FieldPreeditRenderer {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), u64::MAX)
    }
    fn measure(&self, payload: &dyn Any, context: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        openapp_text::DocObjectRenderer::measure(&self.inner, payload, context)
    }
    fn describe(&self, payload: &dyn Any) -> String {
        openapp_text::DocObjectRenderer::describe(&self.inner, payload)
    }
    fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
        openapp_text::DocObjectRenderer::baseline_offset(&self.inner, payload)
    }
    fn paint(
        &self,
        payload: &dyn Any,
        context: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        openapp_text::DocObjectRenderer::paint(&self.inner, payload, context, bounds)
    }
}
fn retained_field_composition(
    h: &openapp_platform::headless::HeadlessHarness<WidgetApp>,
    handle: &openapp_widgets::RichDocAreaHandle,
) -> Rc<openapp_text::LaidOutParagraph> {
    let runtime = h.app().runtime(h.window_id()).unwrap();
    let arena = runtime.arena();
    let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
        .downcast_ref::<openapp_widgets::RichDocArea>()
        .unwrap();
    area.preedit_paragraph_for_test()
        .expect("actual single retained native field composition paragraph")
}
fn original_field_ink(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    slot: Rect<Local>,
    caret: Option<f32>,
) -> Vec<bool> {
    let frame = h.snapshot();
    let rgba = frame.rgba();
    let width = frame.width() as usize;
    let mut mask = Vec::new();
    for dy in 0..slot.size.height.ceil() as u32 {
        for dx in 0..slot.size.width.ceil() as u32 {
            let x = slot.origin.x.floor() as u32 + dx;
            let y = slot.origin.y.floor() as u32 + dy;
            assert!(
                x < frame.width() && y < frame.height(),
                "native field composition slot is visible in the actual physical frame"
            );
            let edge = dx < 2
                || dx + 2 >= slot.size.width.ceil() as u32
                || dy < 2
                || dy + 2 >= slot.size.height.ceil() as u32
                || caret.is_some_and(|caret| (x as f32 - caret).abs() < 3.0);
            let offset = (y as usize * width + x as usize) * 4;
            let pixel = &rgba[offset..offset + 4];
            mask.push(
                !edge
                    && pixel
                        .iter()
                        .copied()
                        .zip([green().r(), green().g(), green().b(), green().a()])
                        .all(|(a, b)| a.abs_diff(b) <= 6),
            );
        }
    }
    mask
}

#[test]
fn actual_region_field_composition_keeps_accepted_digits_slots_and_physical_plan_under_max() {
    openapp_widgets_testkit::on_main(|| {
        let (model, region, number, total) = seed(10);
        let original = model.region(region).unwrap().paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let body = model.full_text();
        let originals = model.region(region).unwrap().paragraphs()[0]
            .text()
            .objects()
            .map(|(id, _, payload)| (id, payload))
            .collect::<Vec<_>>();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = FieldPreeditRenderer {
            inner: Renderer {
                field_calls: Rc::new(Cell::new(0)),
                body_calls: Rc::new(Cell::new(0)),
            },
            measures: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .page_zoom(1.0)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let scroll = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 620.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_count(), Some(10));
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        handle.scroll_to_page(9);
        h.tick_until_idle();
        let (slots, body_rects) = handle
            .with_page_layout(|pages| {
                let (source, band, entries) = pages.pages()[9]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                assert_eq!(source, region);
                let entry = &entries[0];
                let slots = entry
                    .shaped()
                    .unwrap()
                    .placeholder_rects()
                    .into_iter()
                    .map(|rect| {
                        Rect::<Local>::new(
                            band.origin.x + entry.indent + rect.origin.x,
                            band.origin.y + entry.y + rect.origin.y,
                            rect.size.width,
                            rect.size.height,
                        )
                    })
                    .collect::<Vec<_>>();
                (
                    slots,
                    pages
                        .pages()
                        .iter()
                        .map(|page| page.body_rect())
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap();
        assert_eq!(slots.len(), 2);
        assert!(slots
            .iter()
            .all(|slot| slot.size.width > 0.0 && slot.size.height > 0.0));
        let card = handle.page_rect(9).unwrap();
        let offset = scroll.offset_signal().peek();
        let visible = slots
            .iter()
            .map(|slot| {
                Rect::<Local>::new(
                    card.origin.x - offset.x + slot.origin.x,
                    card.origin.y - offset.y + slot.origin.y,
                    slot.size.width,
                    slot.size.height,
                )
            })
            .collect::<Vec<_>>();
        let point = Point::new(
            visible[0].origin.x + visible[0].size.width * 0.5,
            visible[0].origin.y + visible[0].size.height * 0.5,
        );
        h.click_at(point);
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert_eq!(selected.region_occurrence.unwrap().page, 9);
        assert!(
            matches!(selected.selection.caret,DocAddress::Region{region:source,pos,..}if source==region&&pos.0==original.len())
        );
        let caret = handle
            .caret_rect_signal()
            .peek()
            .map(|caret| caret.origin.x);
        let baseline = visible
            .iter()
            .map(|slot| original_field_ink(&mut h, *slot, caret))
            .collect::<Vec<_>>();
        assert!(
            baseline
                .iter()
                .all(|mask| mask.iter().filter(|&&ink| ink).count() > 8),
            "actual accepted original page/total digits are visible before composition"
        );
        assert!(
            renderer.measures.get() > 0,
            "the real ordinary MAX body renderer is live"
        );
        let revision = shared.revision();
        let text = " é note ".to_owned();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: text.clone(),
            cursor: Some((text.len(), text.len())),
        });
        h.tick_until_idle();
        let accepted = retained_field_composition(&h, &handle);
        let measured = renderer.measures.get();
        assert!(matches!(
            h.app().runtime(h.window_id()).unwrap().ime_state(),
            openapp_widget::ImeState::Composing { .. }
        ));
        assert_eq!(accepted.text_byte_len(), original.len() + text.len());
        let current = accepted.placeholder_rects();
        assert_eq!(current.len(), 2);
        assert_eq!(current.iter().map(|slot|slot.size).collect::<Vec<_>>(),slots.iter().map(|slot|slot.size).collect::<Vec<_>>(),
        "native field composition must consume the SAME accepted original field slot metrics without re-resolving pages");
        h.faults().force_full_clear_next();
        h.tick();
        openapp_widgets_testkit::dump(&mut h, "f6b-native-field-composition-fixed-plan").unwrap();
        for (slot, expected) in visible.iter().zip(&baseline) {
            assert_eq!(&original_field_ink(&mut h,*slot,caret),expected,
            "actual native page/total digit ink must retain its accepted source glyph and baseline during composition");
        }
        let ax = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(
            ax.nodes.iter().any(|(_, node)| matches!(
                node.role(),
                accesskit::Role::TextInput | accesskit::Role::MultilineTextInput
            ) && node.value()
                == Some(format!("Page 10/10{text}").as_str())),
            "actual composed Region value shares accepted field labels and current native text"
        );
        let field_runs = ax
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == accesskit::Role::TextRun && node.value() == Some("10")
            })
            .collect::<Vec<_>>();
        assert_eq!(
            field_runs.len(),
            2,
            "both actual page/total fields remain isolated in the shared current AX stream"
        );
        for (_, node) in field_runs {
            assert_eq!(node.character_lengths(), &[2]);
            assert_eq!(node.character_positions().unwrap().len(), 1);
            assert_eq!(node.character_widths().unwrap().len(), 1);
            assert!(node.bounds().is_some() && node.description().is_none());
        }
        {
            let runtime = h.app().runtime(h.window_id()).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            assert!(openapp_widget::Widget::cursor_icon(
                area,
                openapp_geo::space::Point::<Local>::new(point.x, point.y)
            )
            .is_some());
        }
        assert_eq!(handle.page_count(), Some(10));
        assert_eq!(
            handle.with_page_layout(|pages| pages
                .pages()
                .iter()
                .map(|page| page.body_rect())
                .collect::<Vec<_>>()),
            Some(body_rects.clone())
        );
        assert_eq!(renderer.measures.get(),measured,"MAX field paint/AX/hover/page consumers must not remeasure or replace the accepted source context");
        assert!(Rc::ptr_eq(
            &accepted,
            &retained_field_composition(&h, &handle)
        ));
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(
            shared
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            original
        );
        assert_eq!(
            renderer.inner.field_calls.get(),
            0,
            "current field source must bypass every opaque measure/paint/describe/baseline hook"
        );
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text });
        h.tick_until_idle();
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), selected);
        assert!(!handle.undo());
        let model = shared.borrow_untracked();
        assert_eq!(
            model.region(region).unwrap().paragraphs()[0]
                .text()
                .as_str(),
            original
        );
        for ((id, _, payload), (original_id, original_payload)) in
            model.region(region).unwrap().paragraphs()[0]
                .text()
                .objects()
                .zip(&originals)
        {
            assert_eq!(id, *original_id);
            assert!(Rc::ptr_eq(&payload, original_payload));
        }
        assert_eq!(
            model.field_at_address(number),
            Some(DocFieldKind::PageNumber)
        );
        assert_eq!(
            model.field_at_address(total),
            Some(DocFieldKind::TotalPages)
        );
        assert_eq!(renderer.inner.field_calls.get(), 0);
    });
}

#[test]
fn actual_native_field_uses_question_without_physical_context_and_retains_source_across_views() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        let prefix = "view field: ";
        model.insert_text(DocCaret::start(), prefix);
        let at = model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(prefix.len()),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (after, original) = model
            .insert_field_selection(DocSelection::new(at), DocFieldKind::PageNumber)
            .unwrap();
        let end = model.edit_text(after, DocTextEdit::Insert(" ? 1")).unwrap();
        assert_eq!(
            model.edit_runs(
                DocSelection::new(end.caret).with_anchor(Some(at)),
                openapp_text::RunEdit::Color(Some(green()))
            ),
            Some(true)
        );
        let ordinary = model.block_count();
        model.push_paragraph("", RichStyle::plain());
        model.insert_object(
            DocCaret {
                block: ordinary,
                pos: BytePos(0),
            },
            Rc::new(BodyMarker),
        );
        let payload = model.object_at_address(at).unwrap().1;
        let shared = openapp_text::SharedRichDocModel::new(model);
        let revision = shared.revision();
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        for (view, paged) in [false, true, false].into_iter().enumerate() {
            let label = if paged { "1" } else { "?" };
            let area = openapp_widgets::rich_doc_area_shared(shared.clone())
                .font_size(36.0)
                .paged(paged)
                .object_renderer(renderer.clone());
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 1000.0,
                height: 1000.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(handle.page_count(), paged.then_some(1));
            assert_eq!(handle.page_layout_status(), paged.then_some(Ok(())));
            assert_eq!(h.snapshot().scale_factor(), 1.0);
            let ax = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            let (run_id, field) = ax
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::TextRun && n.value() == Some(label))
                .expect("native field publishes its actual isolated current-view glyph");
            let run_id = *run_id;
            assert_eq!(field.character_lengths(), &[1]);
            assert_eq!(field.character_positions().unwrap().len(), 1);
            assert_eq!(field.character_widths().unwrap().len(), 1);
            assert_eq!(
                field.description(),
                if paged {
                    None
                } else {
                    Some("Page information unavailable in this view")
                }
            );
            let literal = &ax
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::TextRun && n.value() == Some(" ? 1\n"))
                .expect("independent same-line literal question and digit")
                .1;
            assert_eq!(literal.character_lengths(), &[1, 1, 1, 1, 1]);
            let field_bounds = field.bounds().unwrap();
            let literal_bounds = literal.bounds().unwrap();
            let literal_char = if paged { 3 } else { 1 };
            let field_x = field_bounds.x0 + field.character_positions().unwrap()[0] as f64;
            let literal_x =
                literal_bounds.x0 + literal.character_positions().unwrap()[literal_char] as f64;
            let field_width = field.character_widths().unwrap()[0] as f64;
            let literal_width = literal.character_widths().unwrap()[literal_char] as f64;
            let frame = h.snapshot();
            let pixels = frame.rgba();
            let width = frame.width() as usize;
            let ink = |left: f64, advance: f64| {
                let mut result = std::collections::BTreeSet::new();
                for y in 0..frame.height() as usize {
                    for x in 0..width {
                        if (x as f64) < left - 1.0 || (x as f64) > left + advance + 1.0 {
                            continue;
                        }
                        let rgba = &pixels[(y * width + x) * 4..(y * width + x + 1) * 4];
                        if rgba
                            .iter()
                            .copied()
                            .zip([green().r(), green().g(), green().b(), green().a()])
                            .all(|(a, b)| a.abs_diff(b) <= 6)
                        {
                            result.insert((x as i32 - left.floor() as i32, y as i32));
                        }
                    }
                }
                result
            };
            let actual = ink(field_x, field_width);
            let expected = ink(literal_x, literal_width);
            assert!(
                actual.len() > 8 && expected.len() > 8,
                "actual native field and independent literal have visible source-colored ink"
            );
            assert!(
                (field_width - literal_width).abs() < 0.2,
                "same native field/literal glyph advance"
            );
            let best = (-1..=1)
                .map(|dx| {
                    let matched = actual
                        .iter()
                        .filter(|&&(x, y)| expected.contains(&(x + dx, y)))
                        .count();
                    matched as f64 / (actual.len() + expected.len() - matched) as f64
                })
                .fold(0.0_f64, f64::max);
            assert!(
                best > 0.6,
                "actual native field ink must match the literal current-view glyph, overlap={best}"
            );
            openapp_widgets_testkit::dump(&mut h, &format!("f6b-native-field-view-context-{view}"))
                .unwrap();
            let owner = accesskit::NodeId(handle.widget_id().unwrap().raw().get());
            openapp_widgets_testkit::queue_ax_request(
                h.app_mut()
                    .runtime_mut(openapp_platform::WindowId::MAIN)
                    .unwrap(),
                accesskit::ActionRequest {
                    action: accesskit::Action::SetTextSelection,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: owner,
                    data: Some(accesskit::ActionData::SetTextSelection(
                        accesskit::TextSelection {
                            anchor: accesskit::TextPosition {
                                node: run_id,
                                character_index: 0,
                            },
                            focus: accesskit::TextPosition {
                                node: run_id,
                                character_index: 1,
                            },
                        },
                    )),
                },
            );
            h.tick_until_idle();
            let selection = handle.edit_state().selection;
            assert!(
                matches!(selection.anchor,Some(DocAddress::Document{pos,..})if pos.0==prefix.len())
            );
            assert!(
                matches!(selection.caret,DocAddress::Document{pos,..}if pos.0==prefix.len()+"\u{fffc}".len())
            );
            assert_eq!(
                handle.selected_text().map(|t| t.to_string()).as_deref(),
                Some(label),
                "selected text uses the same accepted physical-context value"
            );
            assert_eq!(shared.revision(), revision);
            assert_eq!(renderer.field_calls.get(), 0);
            assert!(
                renderer.body_calls.get() > 0,
                "ordinary native object measurement remains live"
            );
            let model = shared.borrow_untracked();
            let (id, current) = model.object_at_address(at).unwrap();
            assert_eq!(id, original);
            assert!(Rc::ptr_eq(&payload, &current));
            assert_eq!(model.field_at_address(at), Some(DocFieldKind::PageNumber));
        }
    });
}

#[test]
fn actual_composition_replaces_selected_field_without_rejecting_current_native_paragraph() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        let prefix = "before ";
        model.insert_text(DocCaret::start(), prefix);
        let at = model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(prefix.len()),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (after, original) = model
            .insert_field_selection(DocSelection::new(at), DocFieldKind::PageNumber)
            .unwrap();
        assert_eq!(
            model.edit_runs(
                DocSelection::new(after.caret).with_anchor(Some(at)),
                openapp_text::RunEdit::Color(Some(green()))
            ),
            Some(true)
        );
        model
            .edit_text(after, DocTextEdit::Insert(" tail"))
            .unwrap();
        let original_text = model.paragraph(0).text().as_str().to_owned();
        let payload = model.object_at_address(at).unwrap().1;
        let ordinary = model.block_count();
        model.push_paragraph("", RichStyle::plain());
        model.insert_object(
            DocCaret {
                block: ordinary,
                pos: BytePos(0),
            },
            Rc::new(BodyMarker),
        );
        let shared = openapp_text::SharedRichDocModel::new(model);
        let revision = shared.revision();
        let renderer = FieldPreeditRenderer {
            inner: Renderer {
                field_calls: Rc::new(Cell::new(0)),
                body_calls: Rc::new(Cell::new(0)),
            },
            measures: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(36.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 1000.0,
            height: 1000.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_count(), Some(1));
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        h.tick_until_idle();
        let ax = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let (run_id, field) = ax
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::TextRun && node.value() == Some("1"))
            .expect("actual accepted field exists before native selection/composition");
        let run_id = *run_id;
        assert_eq!(field.character_lengths(), &[1]);
        let bounds = field.bounds().unwrap();
        let left = bounds.x0 + field.character_positions().unwrap()[0] as f64;
        let advance = field.character_widths().unwrap()[0] as f64;
        let frame = h.snapshot();
        let pixels = frame.rgba();
        let width = frame.width() as usize;
        let mut green_pixels = 0;
        for y in 0..frame.height() as usize {
            for x in 0..width {
                if (x as f64) < left - 1.0 || (x as f64) > left + advance + 1.0 {
                    continue;
                }
                if pixels[(y * width + x) * 4..(y * width + x + 1) * 4]
                    .iter()
                    .copied()
                    .zip([green().r(), green().g(), green().b(), green().a()])
                    .all(|(a, b)| a.abs_diff(b) <= 6)
                {
                    green_pixels += 1;
                }
            }
        }
        assert!(
            green_pixels > 8,
            "actual original semantic field native ink is live before replacement"
        );
        let owner = accesskit::NodeId(handle.widget_id().unwrap().raw().get());
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::SetTextSelection,
                target_tree: accesskit::TreeId::ROOT,
                target_node: owner,
                data: Some(accesskit::ActionData::SetTextSelection(
                    accesskit::TextSelection {
                        anchor: accesskit::TextPosition {
                            node: run_id,
                            character_index: 0,
                        },
                        focus: accesskit::TextPosition {
                            node: run_id,
                            character_index: 1,
                        },
                    },
                )),
            },
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert!(
            matches!(selected.selection.anchor,Some(DocAddress::Document{pos,..})if pos.0==prefix.len())
        );
        assert!(
            matches!(selected.selection.caret,DocAddress::Document{pos,..}if pos.0==prefix.len()+"\u{fffc}".len())
        );
        let text = "é replacement".to_owned();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: text.clone(),
            cursor: Some((text.len(), text.len())),
        });
        h.tick_until_idle();
        let accepted = retained_field_composition(&h, &handle);
        let measured = renderer.measures.get();
        assert_eq!(
            accepted.text_byte_len(),
            original_text.len() - "\u{fffc}".len() + text.len()
        );
        assert!(
            accepted.placeholder_rects().is_empty(),
            "the selected original field is absent from actual provisional source bytes"
        );
        assert!(matches!(
            h.app().runtime(h.window_id()).unwrap().ime_state(),
            openapp_widget::ImeState::Composing { .. }
        ));
        let current = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(
            current.nodes.iter().any(|(_, node)| node
                .value()
                .is_some_and(|value| value.starts_with("before é replacement tail"))),
            "actual native AX publishes composition that replaces the selected field"
        );
        assert!(
            !current
                .nodes
                .iter()
                .any(|(_, node)| node.role() == accesskit::Role::TextRun
                    && node.value() == Some("1")),
            "removed field cannot survive in the current shared text stream"
        );
        h.faults().force_full_clear_next();
        h.tick();
        openapp_widgets_testkit::dump(&mut h, "f6b-native-composition-replaces-field").unwrap();
        assert_eq!(handle.page_count(), Some(1));
        assert!(Rc::ptr_eq(
            &accepted,
            &retained_field_composition(&h, &handle)
        ));
        assert_eq!(
            renderer.measures.get(),
            measured,
            "pure current consumers retain the SAME accepted paragraph at actual MAX"
        );
        assert_eq!(shared.revision(), revision);
        assert_eq!(
            shared.borrow_untracked().paragraph(0).text().as_str(),
            original_text
        );
        assert_eq!(renderer.inner.field_calls.get(), 0);
        assert!(renderer.inner.body_calls.get() > 0);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text });
        h.tick_until_idle();
        assert_eq!(
            shared.borrow_untracked().paragraph(0).text().as_str(),
            "before é replacement tail"
        );
        assert!(shared.borrow_untracked().object_at_address(at).is_none());
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), selected);
        assert_eq!(
            shared.borrow_untracked().paragraph(0).text().as_str(),
            original_text
        );
        assert!(!handle.undo());
        let (id, current) = shared.borrow_untracked().object_at_address(at).unwrap();
        assert_eq!(id, original);
        assert!(Rc::ptr_eq(&payload, &current));
        assert_eq!(renderer.inner.field_calls.get(), 0);
    });
}

#[test]
fn actual_field_incremental_ax_follows_active_header_occurrence_without_source_mutation() {
    openapp_widgets_testkit::on_main(|| {
        let (model, region, number, _) = seed(2);
        let shared = openapp_text::SharedRichDocModel::new(model);
        let renderer = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
        let scroll = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 620.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_count(), Some(2));
        let revision = shared.revision();
        let source_version = shared.borrow_untracked().region(region).unwrap().version();
        let original = shared.borrow_untracked().object_at_address(number).unwrap();
        let plan = handle.with_page_layout(native_plan).unwrap();
        let full = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let tree_id = full.tree_id;
        let source = full
            .nodes
            .iter()
            .find(|(_, node)| node.value() == Some("Page 1/2"))
            .expect("actual first native header value")
            .0;
        let run = full
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::TextRun && node.value() == Some("1"))
            .expect("actual isolated initial page-number TextRun")
            .0;
        let mut tree = accesskit_consumer::Tree::new(full, true);
        struct Capture(Rc<std::cell::RefCell<Vec<accesskit::TreeUpdate>>>);
        impl openapp_widget::AdapterBackendSeal for Capture {}
        impl openapp_widget::adapter_handle::AdapterBackend for Capture {
            fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
                self.0.borrow_mut().push(update.into_accesskit());
            }
        }
        let updates = Rc::new(std::cell::RefCell::new(Vec::new()));
        let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .set_adapter_handle(openapp_widget::adapter_handle::AdapterHandle::new(
                Box::new(Capture(updates.clone())),
                router,
            ));
        for page in [1, 0] {
            handle.scroll_to_page(page);
            h.tick_until_idle();
            let slot = handle
                .with_page_layout(|pages| {
                    let (owner, band, entries) = pages.pages()[page]
                        .region_layout(PageRegionRole::Header)
                        .unwrap();
                    assert_eq!(owner, region);
                    let entry = &entries[0];
                    let rect = entry.shaped().unwrap().placeholder_rects()[0];
                    Rect::<Local>::new(
                        band.origin.x + entry.indent + rect.origin.x,
                        band.origin.y + entry.y + rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    )
                })
                .unwrap();
            assert!(slot.size.width > 0.0 && slot.size.height > 0.0);
            let card = handle.page_rect(page).unwrap();
            let offset = scroll.offset_signal().peek();
            let visible = Rect::<Local>::new(
                card.origin.x - offset.x + slot.origin.x,
                card.origin.y - offset.y + slot.origin.y,
                slot.size.width,
                slot.size.height,
            );
            h.click_at(Point::new(
                visible.origin.x + visible.size.width * 0.5,
                visible.origin.y + visible.size.height * 0.5,
            ));
            h.tick_until_idle();
            assert_eq!(handle.edit_state().region_occurrence.unwrap().page, page);
            assert!(
                matches!(handle.edit_state().selection.caret,DocAddress::Region{region:owner,..}if owner==region)
            );
            let delivered = std::mem::take(&mut *updates.borrow_mut());
            assert!(
                !delivered.is_empty(),
                "the actual click frame delivers native incremental accessibility updates"
            );
            for update in delivered {
                tree.update_and_process_changes(update, &mut Changes);
            }
            assert_eq!(tree.state().node_by_tree_local_id(source,tree_id).unwrap().document_range().text(),format!("Page {}/2",page+1),
            "actual incremental Region source value follows the active physical occurrence while source version stays fixed");
            let field = tree.state().node_by_tree_local_id(run, tree_id).unwrap();
            assert_eq!(field.value(), Some((page + 1).to_string()));
            assert_eq!(field.data().character_lengths(), &[1]);
            assert!(field.bounding_box().is_some());
            let mask = original_field_ink(
                &mut h,
                visible,
                handle
                    .caret_rect_signal()
                    .peek()
                    .map(|caret| caret.origin.x),
            );
            assert!(
                mask.iter().filter(|&&ink| ink).count() > 8,
                "actual active occurrence's accepted native numeric glyph remains visible"
            );
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f6b-native-field-active-occurrence-{page}"),
            )
            .unwrap();
            assert_eq!(shared.revision(), revision);
            assert_eq!(
                shared.borrow_untracked().region(region).unwrap().version(),
                source_version
            );
            assert_eq!(handle.with_page_layout(native_plan).unwrap(), plan);
            let current = shared.borrow_untracked().object_at_address(number).unwrap();
            assert_eq!(current.0, original.0);
            assert!(Rc::ptr_eq(&current.1, &original.1));
            assert_eq!(renderer.field_calls.get(), 0);
            assert!(renderer.body_calls.get() > 0);
        }
    });
}

#[derive(Clone)]
struct CellMutatingFieldCaption {
    model: openapp_text::SharedRichDocModel,
    renderer: Renderer,
    armed: Rc<Cell<bool>>,
    mutations: Rc<Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for CellMutatingFieldCaption {
    fn measure(&self, payload: &dyn Any, context: &openapp_text::ObjectMeasureCtx) -> Size {
        openapp_text::DocObjectRenderer::measure(&self.renderer, payload, context)
    }
    fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
        openapp_text::DocObjectRenderer::baseline_offset(&self.renderer, payload)
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        openapp_text::DocObjectRenderer::paint(&self.renderer, payload, ctx, bounds)
    }
    fn describe(&self, payload: &dyn Any) -> String {
        if payload.is::<BodyMarker>() && self.armed.replace(false) {
            assert!(self.model.borrow_mut().set_table_cell(
                1,
                openapp_model::CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text("cell replaced", RichStyle::plain())
            ));
            self.mutations.set(self.mutations.get() + 1);
        }
        openapp_text::DocObjectRenderer::describe(&self.renderer, payload)
    }
}
#[test]
fn native_field_grid_inputs_freeze_before_body_caption_for_full_and_incremental_consumers() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::Accessible as _;
        for incremental in [false, true] {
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
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            model.insert_object(DocCaret::start(), Rc::new(BodyMarker));
            model.insert_table_block(
                DocCaret {
                    block: 0,
                    pos: BytePos(3),
                },
                1,
                1,
            );
            let style = RichStyle::plain()
                .with_font_size(Some(36.0))
                .with_color(Some(green()));
            assert!(model.set_table_cell(
                1,
                openapp_model::CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text("Page ", style)
            ));
            let field = model
                .address_of(ResolvedDocAddress::Cell {
                    caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(5)),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            model
                .insert_field_selection(DocSelection::new(field), DocFieldKind::PageNumber)
                .unwrap();
            let table = model.block(1).id();
            let row = model.block(1).as_table().unwrap().row_id(0);
            let column = model.block(1).as_table().unwrap().col_id(0);
            let body_version = model.paragraph(0).version();
            let shared = openapp_text::SharedRichDocModel::new(model);
            let renderer = CellMutatingFieldCaption {
                model: shared.clone(),
                renderer: Renderer {
                    field_calls: Rc::new(Cell::new(0)),
                    body_calls: Rc::new(Cell::new(0)),
                },
                armed: Rc::new(Cell::new(false)),
                mutations: Rc::new(Cell::new(0)),
            };
            let area = openapp_widgets::rich_doc_area_shared(shared.clone())
                .font_size(16.0)
                .paged(true)
                .object_renderer(renderer.clone())
                .accessibility_label("field grid publisher");
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 760.0,
                height: 900.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)))
            .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
            let probe = NativeFillProbe::default();
            h.observe_native_fills(probe.clone());
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(handle.page_layout_status(), Some(Ok(())));
            assert_eq!(handle.page_count(), Some(1));
            assert!(
                probe.records().iter().any(|fill| fill.color == blue()),
                "real original body object paints before callback mutation"
            );
            assert!(
                h.snapshot()
                    .rgba()
                    .chunks_exact(4)
                    .filter(|pixel| *pixel == [15, 140, 50, 255])
                    .count()
                    > 8,
                "actual original styled cell text reaches native backend"
            );
            let baseline = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            assert!(baseline.nodes.iter().any(|(_,node)|node.role()==accesskit::Role::Cell&&node.label()==Some("Page 1")),"base native field/grid wiring must be green before arming the adversarial callback");
            let cell_id = baseline
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == accesskit::Role::Cell && node.label() == Some("Page 1")
                })
                .unwrap()
                .0;
            let publisher = baseline
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some("field grid publisher"))
                .unwrap()
                .0;
            let owner =
                openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(publisher.0).unwrap());
            assert_eq!(renderer.renderer.field_calls.get(), 0);
            assert_eq!(renderer.mutations.get(), 0);
            let tree_id = baseline.tree_id;
            let mut consumer = accesskit_consumer::Tree::new(baseline, true);
            let version = shared.revision();
            renderer.armed.set(true);
            let frozen = if incremental {
                let runtime = h
                    .app_mut()
                    .runtime_mut(openapp_platform::WindowId::MAIN)
                    .unwrap();
                runtime.ax_state_for_test().ax_dirty_set_mut().insert(owner);
                runtime.publish_ax().into_accesskit()
            } else {
                h.app()
                    .runtime(h.window_id())
                    .unwrap()
                    .publish_full_ax_tree()
                    .into_accesskit()
            };
            assert_eq!(renderer.mutations.get(),1,"body description mutates the other actual original cell exactly once without a source borrow panic");
            assert_ne!(shared.revision(), version);
            assert_eq!(
                shared
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text(),
                "cell replaced"
            );
            if incremental {
                consumer.update_and_process_changes(frozen, &mut Changes);
            } else {
                consumer = accesskit_consumer::Tree::new(frozen, true);
            }
            let original = consumer
                .state()
                .node_by_tree_local_id(cell_id, tree_id)
                .expect("same actual original keyed cell in the native consumer");
            assert_eq!(original.label().as_deref(),Some("Page 1"),"same full/incremental aggregate must retain the pre-callback field source/value, never the newer replacement cell");
            assert_eq!(
                shared.borrow_untracked().paragraph(0).version(),
                body_version
            );
            assert_eq!(shared.borrow_untracked().block(1).id(), table);
            assert_eq!(
                shared
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .row_id(0),
                row
            );
            assert_eq!(
                shared
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .col_id(0),
                column
            );
            h.tick_until_idle();
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f6b-native-field-grid-caption-mutation-{incremental}"),
            )
            .unwrap();
            let fresh = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            assert!(
                fresh
                    .nodes
                    .iter()
                    .any(|(_, node)| node.role() == accesskit::Role::Cell
                        && node.label() == Some("cell replaced")),
                "next actual publication captures the replacement source"
            );
            assert_eq!(renderer.renderer.field_calls.get(), 0);
            assert_eq!(renderer.mutations.get(), 1);
        }
    });
}

mod current_source_identity;
