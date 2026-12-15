//! Native available-API originals for provisional region/body separation.
use openapp_geo::{
    space::{Local, Rect},
    Point, Size,
};
use openapp_paint::{test_support::NativeFillProbe, Color, Paint};
use openapp_text::{
    Affinity, BytePos, DocCaret, DocLayoutIndex, DocPageLayout, DocSelection, DocTextEdit,
    PageRegionBinding, PageRegionRole, RegionParagraphContent, ResolvedDocAddress, RichDocModel,
    RichStyle, SharedRichDocModel, StyledString, TextStyle,
};
use openapp_widget::{Styled as _, WidgetApp};
use std::{any::Any, rc::Rc};
const GREEN: Color = Color::rgb(20, 170, 75);
const RED: Color = Color::rgb(220, 30, 60);
const BLUE: Color = Color::rgb(25, 50, 210);
#[derive(Clone, Copy)]
struct ReserveMarker;
impl openapp_text::DocObjectRenderer for ReserveMarker {
    fn describe(&self, payload: &dyn Any) -> String {
        match payload.downcast_ref::<u32>() {
            Some(3) => "body reserve marker",
            Some(2) => "following reserve marker",
            _ => "region reserve marker",
        }
        .to_owned()
    }

    fn measure(&self, payload: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 36.0,
            height: if payload.downcast_ref::<u32>() == Some(&3) {
                500.0
            } else {
                18.0
            },
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        let color = match payload.downcast_ref::<u32>() {
            Some(3) => GREEN,
            Some(2) => BLUE,
            _ => RED,
        };
        ctx.painter.fill_rect(bounds, &Paint::Solid(color));
    }
}
fn fixture(role: PageRegionRole, multiple: bool) -> (SharedRichDocModel, openapp_text::RegionId) {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "first body seed");
    model.push_page_break();
    model.push_paragraph("second body seed", RichStyle::plain());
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
    let mut text = StyledString::with_text(" composing source", RichStyle::plain());
    text.insert_object(BytePos(0), Rc::new(1_u32));
    let mut content = vec![RegionParagraphContent::default().with_text(text)];
    if multiple {
        let mut text = StyledString::with_text(" following source", RichStyle::plain());
        text.insert_object(BytePos(0), Rc::new(2_u32));
        content.push(RegionParagraphContent::default().with_text(text));
    }
    let region = model.create_region(content).unwrap();
    model
        .set_page_region(
            role,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
    let addresses = model
        .blocks()
        .enumerate()
        .filter_map(|(block, source)| {
            source.as_paragraph().and_then(|_| {
                model.address_of(ResolvedDocAddress::Document {
                    caret: DocCaret {
                        block,
                        pos: BytePos(0),
                    },
                    affinity: Affinity::Downstream,
                })
            })
        })
        .collect::<Vec<_>>();
    for address in addresses {
        model
            .insert_object_selection(DocSelection::new(address), Rc::new(3_u32))
            .unwrap();
    }
    (SharedRichDocModel::new(model), region)
}
fn reserve_case(role: PageRegionRole, multiple: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (shared, region) = fixture(role, multiple);
        let body = shared.borrow_untracked().full_text();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .page_zoom(1.0)
            .paged(true)
            .object_renderer(ReserveMarker);
        let handle = area.handle();
        let scroll = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 1600.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_count(), Some(2));
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        let green = probe
            .records()
            .iter()
            .filter(|record| record.color == GREEN)
            .filter_map(|record| record.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let red = probe
            .records()
            .iter()
            .filter(|record| record.color == RED)
            .filter_map(|record| record.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        assert!(
            green.origin.y > 700.0 && red.origin.y > 700.0,
            "both original body and role objects are on the actual second page"
        );
        let midpoint = Point::new(
            green.origin.x + green.size.width * 0.5,
            green.origin.y + green.size.height * 0.5,
        );
        assert_eq!(
            h.pixel_at(midpoint.x as u32, midpoint.y as u32),
            [GREEN.r(), GREEN.g(), GREEN.b(), GREEN.a()],
            "real native body ink baseline"
        );
        let card = handle.page_rect(1).unwrap();
        let original_body = handle
            .with_page_layout(|pages| pages.pages()[1].body_rect())
            .unwrap();
        h.click_at(Point::new(
            red.origin.x + red.size.width * 0.5,
            red.origin.y + red.size.height * 0.5,
        ));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert!(selected.selection.anchor.is_none());
        assert!(
            matches!(selected.selection.caret,openapp_text::DocAddress::Region{region:source,..}if source==region)
        );
        let text = " current provisional reserve".repeat(18);
        // Independent committed native preparation is the reserve oracle. It uses
        // the same original model identities, source edit and canonical page carve.
        let mut fresh = shared.borrow_untracked().clone();
        fresh
            .edit_text(selected.selection, DocTextEdit::Insert(&text))
            .unwrap();
        let mut index = DocLayoutIndex::new();
        let setup = fresh.page_setup();
        index.relayout_with_renderers(
            &fresh,
            &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            setup.column_width(),
            None,
            Some(&ReserveMarker),
        );
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&index, setup.clone()).unwrap();
        assert_eq!(pages.pages().len(), 2);
        let expected_body = pages.pages()[1].body_rect();
        let (_, expected_region, _) = pages.pages()[1].region_layout(role).unwrap();
        let expected_native_height = pages.pages()[1].region_layout(role).unwrap().2[0].height;
        assert_ne!(
            expected_body, original_body,
            "native committed source must actually change the body reserve for this original"
        );
        let revision = shared.revision();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: text.clone(),
            cursor: Some((text.len(), text.len())),
        });
        h.tick_until_idle();
        {
            let runtime = h.app().runtime(h.window_id()).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            let native = area
                .preedit_paragraph_for_test()
                .expect("actual accepted original region native composition");
            assert!(
                (native.height() - expected_native_height).abs() < 0.1,
                "fresh native reserve oracle uses the same effective paragraph metrics"
            );
        }
        let first = probe.records().len();
        h.faults().force_full_clear_next();
        h.tick();
        let records = probe.records();
        let actual = records[first..]
            .iter()
            .filter(|record| record.color == GREEN)
            .filter_map(|record| record.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let actual_red = records[first..]
            .iter()
            .filter(|record| record.color == RED)
            .filter_map(|record| record.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let offset = scroll.offset_signal().peek().y;
        let tag = if multiple {
            "multiple-header"
        } else if role == PageRegionRole::Header {
            "header"
        } else {
            "footer"
        };
        openapp_widgets_testkit::dump(&mut h, &format!("f1b-original-provisional-reserve-{tag}"))
            .unwrap();
        let source = Rect::<Local>::new(
            green.origin.x,
            green.origin.y + expected_body.origin.y - original_body.origin.y,
            green.size.width,
            green.size.height,
        );
        let available = Rect::<Local>::new(
            card.origin.x + expected_body.origin.x,
            card.origin.y + expected_body.origin.y - offset,
            expected_body.size.width,
            expected_body.size.height,
        );
        let expected = source
            .intersection(available)
            .expect("original body object still has positive visible native area");
        assert!((actual.origin.y-expected.origin.y).abs()<0.1&&(actual.size.height-expected.size.height).abs()<0.1,
        "provisional region reserve must move/clip real body ink through the same canonical page geometry: actual={actual:?}, expected={expected:?}");
        assert!(
            (actual_red.origin.y - (card.origin.y + expected_region.origin.y - offset)).abs() < 0.1,
            "provisional footer grows upward from its paper edge while header origin stays fixed"
        );
        let ax = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree();
        let primary = ax
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::MultilineTextInput
                    && node
                        .value()
                        .is_some_and(|value| value.contains("second body seed"))
            })
            .expect("original body remains a distinct logical AX source");
        fn collect<'a>(
            ax: &'a accesskit::TreeUpdate,
            id: accesskit::NodeId,
            out: &mut Vec<&'a accesskit::Node>,
        ) {
            let node = &ax
                .nodes
                .iter()
                .find(|(key, _)| *key == id)
                .expect("published original body child")
                .1;
            if node.role() == accesskit::Role::TextRun {
                out.push(node);
            } else {
                for child in node.children() {
                    collect(ax, *child, out);
                }
            }
        }
        let mut body_runs = Vec::new();
        collect(&ax, primary.0, &mut body_runs);
        let markers = body_runs
            .iter()
            .filter(|node| {
                node.value()
                    .is_some_and(|value| value.contains("body reserve marker"))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            markers.len(),
            2,
            "both original body objects remain in source order"
        );
        let body_ax = markers[1]
            .bounds()
            .expect("visible second-page native body object retains real AX geometry");
        assert!((body_ax.y0-expected.origin.y as f64).abs()<0.5&&(body_ax.y1-(expected.origin.y+expected.size.height)as f64).abs()<0.5,
        "body AX object and native paint consume the same projected reserve/clip: actual={body_ax:?}, expected={expected:?}");
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(
            handle.with_page_layout(|pages| pages.pages()[1].body_rect()),
            Some(original_body),
            "composition changes view geometry without rewriting the committed page plan"
        );
    });
}
#[test]
fn provisional_header_reserve_moves_native_body_like_fresh_committed_layout() {
    reserve_case(PageRegionRole::Header, false);
}
#[test]
fn provisional_footer_reserve_clips_native_body_and_keeps_its_paper_edge() {
    reserve_case(PageRegionRole::Footer, false);
}
#[test]
fn provisional_multi_paragraph_header_reserve_keeps_native_body_below_all_region_ink() {
    reserve_case(PageRegionRole::Header, true);
}
