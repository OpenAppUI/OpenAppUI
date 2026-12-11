//! Outside-only F1b original candidate, after checked F1a rendering.
//! No future Region address, session or insertion API imports.
use openapp_geo::{
    space::{Local, Rect},
    Point, Size,
};
use openapp_paint::{test_support::NativeFillProbe, Color, Paint};
use openapp_text::{
    BytePos, DocCaret, PageRegionBinding, PageRegionRole, RegionParagraphContent, RichDocModel,
    RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Styled as _, WidgetApp};
use std::{any::Any, rc::Rc};
#[derive(Clone)]
struct Marker;
impl openapp_text::DocObjectRenderer for Marker {
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 36.0,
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
            .fill_rect(bounds, &Paint::Solid(Color::rgb(220, 30, 60)));
    }
}
fn source(both_roles: bool) -> (SharedRichDocModel, openapp_text::RegionId) {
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
    let mut text = StyledString::with_text(" header seed", RichStyle::plain());
    text.insert_object(BytePos(0), Rc::new(()));
    let region = model
        .create_region(vec![RegionParagraphContent::default()
            .with_text(text)
            .with_props(Default::default())])
        .unwrap();
    model
        .set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
    if both_roles {
        model
            .set_page_region(
                PageRegionRole::Footer,
                Some(PageRegionBinding::new(region).with_settings(Default::default())),
            )
            .unwrap();
    }
    (SharedRichDocModel::new(model), region)
}
fn edit_later_occurrence(both_roles: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (shared, region) = source(both_roles);
        let body = shared.borrow_untracked().full_text();
        let original = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker);
        let handle = area.handle();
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
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert_eq!(handle.page_count(), Some(2));
        let mut rects = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .collect::<Vec<_>>();
        rects.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
        rects.dedup_by(|a, b| (a.origin.y - b.origin.y).abs() < 0.01);
        assert_eq!(
            rects.len(),
            if both_roles { 4 } else { 2 },
            "actual native shared-source occurrence precondition"
        );
        let rect = *rects.last().unwrap();
        assert!(rect.origin.y > 700.0, "must click the actual later page");
        let point = Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        let rgba = h.pixel_at(point.x as u32, point.y as u32);
        let color = Color::rgb(220, 30, 60);
        assert!(
            rgba.into_iter()
                .zip([color.r(), color.g(), color.b(), color.a()])
                .all(|(a, b)| a.abs_diff(b) <= 6),
            "actual native region ink at the real click point"
        );
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        let native_bands = handle
            .with_page_layout(|pages| {
                pages
                    .pages()
                    .iter()
                    .enumerate()
                    .flat_map(|(page, assignment)| {
                        [PageRegionRole::Header, PageRegionRole::Footer]
                            .into_iter()
                            .filter_map(move |role| {
                                assignment
                                    .region_layout(role)
                                    .map(|(_, rect, _)| (page, rect))
                            })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap();
        let bands = native_bands
            .into_iter()
            .map(|(page, rect)| {
                let card = handle.page_rect(page).unwrap();
                Rect::<Local>::new(
                    card.origin.x + rect.origin.x,
                    card.origin.y + rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                )
            })
            .collect::<Vec<_>>();
        let pixels_in = |pixels: &[u8], rect: Rect<Local>| {
            let left = rect.origin.x.ceil().max(0.0) as usize;
            let right = (rect.origin.x + rect.size.width).floor().min(760.0) as usize;
            let top = rect.origin.y.ceil().max(0.0) as usize;
            let bottom = (rect.origin.y + rect.size.height).floor().min(1600.0) as usize;
            (top..bottom)
                .flat_map(|y| {
                    pixels[(y * 760 + left) * 4..(y * 760 + right) * 4]
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>()
        };
        let name = if both_roles {
            "shared-footer"
        } else {
            "header"
        };
        openapp_widgets_testkit::dump(&mut h, &format!("f1b-original-{name}-before")).unwrap();
        eprintln!("F1B_NATIVE_LATER_REGION_INK_PASSED {name}");
        h.click_at(point);
        h.tick_until_idle();
        let state = handle.edit_state();
        let caret = handle.caret_rect_signal().peek();
        let before_ink = h.framebuffer_rgba().to_vec();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, &format!("f1b-original-{name}-after")).unwrap();
        let actual = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        assert!(actual.contains('Z'),"typing on actual later header/footer ink must edit its one native shared region source");
        assert_eq!(
            shared.borrow_untracked().full_text(),
            body,
            "region input must preserve the original native body story"
        );
        assert_eq!(
            shared.borrow_untracked().region(region).unwrap().id(),
            region
        );
        let after_ink = h.framebuffer_rgba().to_vec();
        for band in &bands {
            assert_ne!(pixels_in(&before_ink,*band),pixels_in(&after_ink,*band),
            "every actual shared-source page/role occurrence must repaint its native source edit");
        }

        assert!(handle.undo());
        h.tick_until_idle();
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
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(
            handle.caret_rect_signal().peek(),
            caret,
            "Undo restores actual later occurrence caret geometry"
        );
        openapp_widgets_testkit::dump(&mut h, &format!("f1b-original-{name}-undo")).unwrap();
    });
}
#[test]
fn typing_on_a_later_page_header_edits_its_shared_source_and_undo_restores_view() {
    edit_later_occurrence(false);
}
#[test]
fn typing_on_shared_footer_copy_updates_one_source_and_undo_keeps_the_later_role() {
    edit_later_occurrence(true);
}
#[test]
fn existing_native_body_text_input_stays_in_the_body_with_region_content_bound() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(false);
        let body = shared.borrow_untracked().full_text();
        let original = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let block = shared.borrow_untracked().block(0).id();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 1600.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        let rect = handle.block_rects(block)[0].rect;
        h.click_at(Point::new(
            rect.origin.x + 2.0,
            rect.origin.y + rect.size.height / 2.0,
        ));
        h.tick_until_idle();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "B".into() }.build());
        h.tick_until_idle();
        assert!(
            shared.borrow_untracked().full_text().contains('B'),
            "real existing body TextInput path must be live"
        );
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
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), body);
        openapp_widgets_testkit::dump(&mut h, "f1b-original-body-input-control").unwrap();
    });
}

// Outside-only append candidate beside existing three native originals.
// Uses only checked source/model/header/widget/testkit/AccessKit APIs.
#[test]
fn one_shared_region_source_has_one_native_editable_range_without_polluting_body_text() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, _region) = source(true);
        let area = openapp_widgets::rich_doc_area_shared(shared)
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker);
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
        let mut ink = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .map(|rect| rect.origin.y)
            .collect::<Vec<_>>();
        ink.sort_by(f32::total_cmp);
        ink.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        assert_eq!(
            ink.len(),
            4,
            "real native shared header/footer ink on both actual pages"
        );
        let update = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let editors = update
            .nodes
            .iter()
            .filter(|(_, node)| {
                matches!(
                    node.role(),
                    accesskit::Role::TextInput | accesskit::Role::MultilineTextInput
                )
            })
            .collect::<Vec<_>>();
        let body = editors
            .iter()
            .find(|(_, node)| {
                node.value()
                    .is_some_and(|text| text.contains("first body seed"))
            })
            .expect("native body text field is genuinely published");
        assert!(
            !body.1.value().unwrap().contains("header seed"),
            "body value remains its canonical original source"
        );
        let regions = editors
            .iter()
            .filter(|(_, node)| {
                node.value()
                    .is_some_and(|text| text.contains("header seed"))
            })
            .collect::<Vec<_>>();
        openapp_widgets_testkit::dump(&mut h, "f1b-original-source-owned-ax").unwrap();
        eprintln!(
            "F1B_REAL_SHARED_REGION_INK_AND_BODY_AX_PASSED; editable fields={:?}",
            editors
                .iter()
                .map(|(id, node)| (*id, node.role(), node.value()))
                .collect::<Vec<_>>()
        );
        assert_eq!(regions.len(),1,"one DISTINCT original shared RegionId needs one native editable range, not zero or four page copies");
        let body_id = body.0;
        let region_id = regions[0].0;
        let body_value = body.1.value().unwrap().to_owned();
        let region_value = regions[0].1.value().unwrap().to_owned();
        let tree_id = update.tree_id;
        let consumer = accesskit_consumer::Tree::new(update, true);
        let body = consumer
            .state()
            .node_by_tree_local_id(body_id, tree_id)
            .unwrap();
        let region = consumer
            .state()
            .node_by_tree_local_id(region_id, tree_id)
            .unwrap();
        assert!(body.supports_text_ranges());
        assert!(region.supports_text_ranges());
        assert_eq!(
            body.document_range().text(),
            body_value,
            "native consumer body range must exclude regional descendants"
        );
        assert_eq!(
            region.document_range().text(),
            region_value,
            "value/runs/native range use one regional source projection"
        );
    });
}

// Mounted source routes: original cases above remain byte-for-byte intact.
fn mounted_region_keyboard_case(deny: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (shared, region) = source(true);
        let body = shared.borrow_untracked().full_text();
        let original = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let denied = openapp_signals::Signal::new(false);
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker)
            .read_only(denied.clone());
        let handle = area.handle();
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
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        assert!(rect.origin.y > 700.0);
        h.click_at(Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        ));
        h.tick_until_idle();
        assert!(
            matches!(shared.borrow_untracked().resolve_address(handle.edit_state().selection.caret),
            Some(openapp_text::ResolvedDocAddress::Region { region: owner, .. }) if owner == region)
        );
        let hint = handle.edit_state().region_occurrence.unwrap();
        assert_eq!(hint.page, 1);
        assert_eq!(hint.running_role(), Some(PageRegionRole::Footer));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::ArrowLeft,
                modifiers: openapp_platform::Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert!(selected.selection.anchor.is_some());
        let revision = shared.revision();
        denied.set(deny);
        h.tick_until_idle();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Ω".into() }.build());
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(handle.edit_state().region_occurrence, Some(hint));
        if deny {
            assert_eq!(shared.revision(), revision);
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
            assert_eq!(handle.edit_state(), selected);
            denied.set(false);
            h.tick_until_idle();
            assert!(!handle.undo());
        } else {
            let expected = format!(
                "{}Ω",
                original.strip_suffix('d').expect("native seed ends in d")
            );
            assert_eq!(
                shared
                    .borrow_untracked()
                    .region(region)
                    .unwrap()
                    .paragraphs()[0]
                    .text()
                    .as_str(),
                expected
            );
            assert!(handle.undo());
            h.tick_until_idle();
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
            assert_eq!(handle.edit_state(), selected);
            assert_eq!(shared.borrow_untracked().full_text(), body);
            assert!(
                !handle.undo(),
                "one native source replacement creates exactly one Undo step"
            );
        }
    });
}
#[test]
fn mounted_region_keyboard_selection_replacement_undo_keeps_later_footer_source() {
    mounted_region_keyboard_case(false);
}
#[test]
fn mounted_region_keyboard_read_only_refuses_text_without_history_or_body_fallback() {
    mounted_region_keyboard_case(true);
}

fn mounted_region_ime_case(retire: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (shared, region) = source(true);
        let body = shared.borrow_untracked().full_text();
        let original = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker);
        let handle = area.handle();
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
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        assert!(rect.origin.y > 700.0);
        h.click_at(Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        ));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        let revision = shared.revision();
        let caret = handle.caret_rect_signal().peek().unwrap();
        assert_eq!(selected.region_occurrence.unwrap().page, 1);
        assert_eq!(
            selected.region_occurrence.unwrap().running_role(),
            Some(PageRegionRole::Footer)
        );
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "éx".into(),
            cursor: Some((3, 3)),
        });
        h.tick_until_idle();
        assert!(
            matches!(
                h.app().runtime(h.window_id()).unwrap().ime_state(),
                openapp_widget::ImeState::Composing { .. }
            ),
            "the actual mounted source must enter the native runtime composition state"
        );
        assert_eq!(
            shared.revision(),
            revision,
            "preedit is temporary, with no native model or history edit"
        );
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
        assert_ne!(
            handle.caret_rect_signal().peek().unwrap(),
            caret,
            "the real caret reads the same regional provisional native shape"
        );
        let update = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let editors = update
            .nodes
            .iter()
            .filter(|(_, n)| {
                matches!(
                    n.role(),
                    accesskit::Role::TextInput | accesskit::Role::MultilineTextInput
                )
            })
            .collect::<Vec<_>>();
        let body_ax = editors
            .iter()
            .find(|(_, n)| n.value().is_some_and(|v| v.contains("first body seed")))
            .unwrap();
        assert!(!body_ax.1.value().unwrap().contains("éx"));
        let source_ax = editors
            .iter()
            .filter(|(_, n)| n.value().is_some_and(|v| v.contains("header seed")))
            .collect::<Vec<_>>();
        assert_eq!(source_ax.len(), 1);
        assert!(source_ax[0].1.value().unwrap().ends_with("éx"));
        openapp_widgets_testkit::dump(
            &mut h,
            if retire {
                "f1b-mounted-ime-retirement-preedit"
            } else {
                "f1b-mounted-ime-source-preedit"
            },
        )
        .unwrap();
        if retire {
            assert!(shared.borrow_mut().remove_region(region));
            h.tick_until_idle();
            assert!(!matches!(
                h.app().runtime(h.window_id()).unwrap().ime_state(),
                openapp_widget::ImeState::Composing { .. }
            ));
            assert_eq!(shared.borrow_untracked().full_text(), body);
            assert!(shared.borrow_untracked().region(region).is_none());
            assert!(handle.edit_state().region_occurrence.is_none());
            assert!(!matches!(
                handle.edit_state().selection.caret,
                openapp_text::DocAddress::Region { .. }
            ));
            let update = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            assert!(!update
                .nodes
                .iter()
                .any(|(_, n)| n.value().is_some_and(|v| v.contains("éx"))));
            assert!(
                handle.undo(),
                "the app's source retirement is one step of the document history"
            );
            assert!(
                shared.borrow_untracked().region(region).is_some(),
                "Undo restores the retired region"
            );
        } else {
            h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "éx".into() });
            h.tick_until_idle();
            assert!(!matches!(
                h.app().runtime(h.window_id()).unwrap().ime_state(),
                openapp_widget::ImeState::Composing { .. }
            ));
            assert_eq!(
                shared
                    .borrow_untracked()
                    .region(region)
                    .unwrap()
                    .paragraphs()[0]
                    .text()
                    .as_str(),
                format!("{original}éx")
            );
            assert_eq!(shared.borrow_untracked().full_text(), body);
            assert_eq!(
                handle.edit_state().region_occurrence,
                selected.region_occurrence
            );
            assert!(handle.undo());
            h.tick_until_idle();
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
            assert_eq!(handle.edit_state(), selected);
            assert!(!handle.undo());
        }
        openapp_widgets_testkit::dump(
            &mut h,
            if retire {
                "f1b-mounted-ime-retired"
            } else {
                "f1b-mounted-ime-undo"
            },
        )
        .unwrap();
    });
}
#[test]
fn mounted_region_native_ime_paints_source_caret_and_ax_then_commits_one_undo() {
    mounted_region_ime_case(false);
}
#[test]
fn mounted_region_retirement_ends_actual_native_ime_before_body_fallback() {
    mounted_region_ime_case(true);
}

#[test]
fn mounted_region_reference_uses_current_copy_and_quiet_read_only_navigation() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(true);
        let target = {
            let mut model = shared.borrow_mut();
            let at = model
                .address_of(openapp_text::ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: BytePos(3),
                    affinity: openapp_text::Affinity::Downstream,
                })
                .unwrap();
            model.create_bookmark("header reference", at).unwrap()
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker)
            .read_only(true);
        let handle = area.handle();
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
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        h.click_at(Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        ));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.tick_until_idle();
        let hint = handle.edit_state().region_occurrence.unwrap();
        assert_eq!(hint.page, 1);
        assert_eq!(hint.running_role(), Some(PageRegionRole::Footer));
        let revision = shared.revision();
        let body = shared.borrow_untracked().full_text();
        let address = shared.borrow_untracked().reference_target(target).unwrap();
        handle.go_to_reference(target).unwrap();
        h.tick_until_idle();
        assert_eq!(handle.edit_state().selection.caret, address);
        assert_eq!(handle.edit_state().region_occurrence, Some(hint));
        assert!(handle.caret_rect_signal().peek().unwrap().origin.y > 700.0);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        handle.set_caret(DocCaret::start());
        handle.go_to_reference(target).unwrap();
        h.tick_until_idle();
        let hint = handle.edit_state().region_occurrence.unwrap();
        assert_eq!(hint.page, 0);
        assert_eq!(hint.running_role(), Some(PageRegionRole::Header));
        assert_eq!(handle.edit_state().selection.caret, address);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
    });
}

#[derive(Clone)]
struct RegionalObjectRecorder {
    calls: Rc<std::cell::Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for RegionalObjectRecorder {
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 36.0 + self.calls.get() as f32 * 8.0,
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
            .fill_rect(bounds, &Paint::Solid(Color::rgb(220, 30, 60)));
    }
    fn handle(
        &self,
        _: &dyn Any,
        _: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
        _bounds: Rect<openapp_geo::space::Committed>,
    ) -> openapp_text::DocEmbedEvent {
        if !matches!(event, openapp_platform::UiEvent::MouseDown { .. }) {
            return openapp_text::DocEmbedEvent::Ignored;
        }
        self.calls.set(self.calls.get() + 1);
        openapp_text::DocEmbedEvent::Changed
    }
}
fn mounted_region_object_case(changed: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (shared, region) = source(true);
        let body = shared.borrow_untracked().full_text();
        let (address, id, payload) = {
            let model = shared.borrow_untracked();
            let paragraph = &model.region(region).unwrap().paragraphs()[0];
            let (id, byte, payload) = paragraph.text().objects().next().unwrap();
            let at = model
                .address_of(openapp_text::ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: byte,
                    affinity: openapp_text::Affinity::Downstream,
                })
                .unwrap();
            (at, id, payload)
        };
        let calls = Rc::new(std::cell::Cell::new(0));
        let recorder = RegionalObjectRecorder {
            calls: Rc::clone(&calls),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(recorder);
        let handle = area.handle();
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
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        assert!((rect.size.width - 36.0).abs() < 0.1);
        let point = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        let before = shared.revision();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: if changed { 2 } else { 1 },
            }
            .build(),
        );
        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        h.tick_until_idle();
        let hint = handle.edit_state().region_occurrence.unwrap();
        assert_eq!(hint.page, 1);
        assert_eq!(hint.running_role(), Some(PageRegionRole::Footer));
        if changed {
            assert_eq!(
                calls.get(),
                1,
                "actual later native object press forwards the original renderer exactly once"
            );
            assert!(shared.revision() > before);
            let model = shared.borrow_untracked();
            let (found, original_payload) = model.object_at_address(address).unwrap();
            assert_eq!(found, id);
            assert!(Rc::ptr_eq(&payload, &original_payload));
            assert_eq!(
                model.region(region).unwrap().paragraphs()[0]
                    .text()
                    .object_version(id),
                Some(1)
            );
            assert!(
                probe
                    .records()
                    .iter()
                    .any(|fill| fill.color == Color::rgb(220, 30, 60)
                        && fill
                            .clipped_rect()
                            .is_some_and(|rect| (rect.size.width - 44.0).abs() < 0.1)),
                "actual native reserved object box remeasured after Changed"
            );
        } else {
            assert_eq!(calls.get(), 0);
            assert_eq!(shared.revision(), before);
            let selected = handle.edit_state();
            assert_eq!(selected.selection.anchor, Some(address));
            assert!(
                matches!(shared.borrow_untracked().resolve_address(selected.selection.caret),
                Some(openapp_text::ResolvedDocAddress::Region{region:owner,pos:BytePos(3),..})if owner==region)
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
            );
            h.tick_until_idle();
            assert!(shared
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .objects()
                .next()
                .is_none());
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), selected);
            let (found, original_payload) = shared
                .borrow_untracked()
                .object_at_address(address)
                .unwrap();
            assert_eq!(found, id);
            assert!(Rc::ptr_eq(&payload, &original_payload));
            assert!(!handle.undo());
        }
        assert_eq!(shared.borrow_untracked().full_text(), body);
        openapp_widgets_testkit::dump(
            &mut h,
            if changed {
                "f1b-mounted-object-changed"
            } else {
                "f1b-mounted-object-selection-undo"
            },
        )
        .unwrap();
    });
}
#[test]
fn mounted_region_object_press_selects_one_original_character_and_undo_restores_payload() {
    mounted_region_object_case(false);
}
#[test]
fn mounted_region_object_double_press_forwards_changed_to_original_source() {
    mounted_region_object_case(true);
}

#[test]
fn mounted_region_context_menu_reads_original_source_selection_without_body_target() {
    use openapp_widgets::WidgetContextMenu as _;
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(true);
        let revision = shared.revision();
        let body = shared.borrow_untracked().full_text();
        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = Rc::clone(&seen);
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .read_only(true)
            .object_renderer(Marker);
        let handle = area.handle();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(area.context_menu(move |request, defaults| {
                observed.borrow_mut().push((
                    request.has_selection,
                    request.content_empty,
                    request.read_only,
                    matches!(&request.target, openapp_widgets::MenuTarget::Host),
                    defaults.labels().collect::<Vec<_>>(),
                ));
                None
            }))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 1600.0,
        })
        .unpainted()
        .install(app);
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let point = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        h.click_at(point);
        h.tick_until_idle();
        let state = handle.edit_state();
        assert!(state.selection.anchor.is_some());
        assert!(
            matches!(state.selection.caret,openapp_text::DocAddress::Region{region:source,..}if source==region)
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Right,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.tick_until_idle();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 1);
        let (selected, empty, read_only, host, labels) = &seen[0];
        assert!(
            *selected && !*empty && *read_only && *host,
            "same native source facts, with no invented BODY block target"
        );
        assert!(labels.iter().any(|label| label == "Copy"));
        assert!(!labels.iter().any(|label| label == "Cut"));
        assert_eq!(handle.edit_state(), state);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
    });
}

#[test]
fn mounted_region_ax_selection_survives_current_layout_error_but_native_ime_refuses() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(true);
        let body = shared.borrow_untracked().full_text();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 1600.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        let text = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .clone();
        shared
            .borrow_mut()
            .replace_region_content(
                region,
                vec![RegionParagraphContent::default()
                    .with_text(text)
                    .with_props(
                        openapp_text::ParagraphProps::default().with_font_size(Some(10000.0)),
                    )],
            )
            .unwrap();
        h.tick_until_idle();
        assert!(
            matches!(handle.page_layout_status(), Some(Err(_))),
            "real finite native header leaves no usable body"
        );
        let update = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let(parent,node)=update.nodes.iter().find(|(_,node)|matches!(node.role(),accesskit::Role::TextInput|accesskit::Role::MultilineTextInput)
            &&node.value().is_some_and(|value|value.contains("header seed")))
            .expect("the original source retains its logical AX text under the current preparation failure");
        assert!(node.bounds().is_none());
        assert!(node.supports_action(accesskit::Action::SetTextSelection));
        let run = *node
            .children()
            .iter()
            .find(|id| {
                update
                    .nodes
                    .iter()
                    .any(|(key, node)| key == *id && node.role() == accesskit::Role::TextRun)
            })
            .unwrap();
        let revision = shared.revision();
        let request = accesskit::ActionRequest {
            action: accesskit::Action::SetTextSelection,
            target_tree: accesskit::TreeId::ROOT,
            target_node: *parent,
            data: Some(accesskit::ActionData::SetTextSelection(
                accesskit::TextSelection {
                    anchor: accesskit::TextPosition {
                        node: run,
                        character_index: 0,
                    },
                    focus: accesskit::TextPosition {
                        node: run,
                        character_index: 1,
                    },
                },
            )),
        };
        let window = h.window_id();
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut().runtime_mut(window).unwrap(),
            request,
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert!(
            matches!(selected.selection.caret,openapp_text::DocAddress::Region{region:owner,..}if owner==region)
        );
        assert!(selected.selection.anchor.is_some());
        assert!(selected.region_occurrence.is_none());
        assert_eq!(handle.caret_rect_signal().peek(), None);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "refused".into(),
            cursor: None,
        });
        h.tick_until_idle();
        assert!(
            !matches!(
                h.app().runtime(window).unwrap().ime_state(),
                openapp_widget::ImeState::Composing { .. }
            ),
            "the native IME owner cannot start a composition without this same current source view"
        );
        assert_eq!(handle.edit_state(), selected);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
    });
}

#[test]
fn mounted_region_oversized_text_keeps_keyboard_undo_available_without_body_fallback() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(true);
        let body = shared.borrow_untracked().full_text();
        let original = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .clone();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker);
        let handle = area.handle();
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
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        h.click_at(Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        ));
        h.tick_until_idle();
        let selected = handle.edit_state();
        let original_caret = handle.caret_rect_signal().peek();
        assert_eq!(selected.region_occurrence.unwrap().page, 1);
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "native line\n".repeat(200),
            }
            .build(),
        );
        h.tick_until_idle();
        assert!(matches!(handle.page_layout_status(), Some(Err(_))));
        assert_eq!(handle.caret_rect_signal().peek(), None);
        assert!(
            matches!(handle.edit_state().selection.caret,openapp_text::DocAddress::Region{region:owner,..}if owner==region)
        );
        assert_eq!(shared.borrow_untracked().full_text(), body);
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Character("z".into()),
                modifiers: openapp_platform::Modifiers::ACCELERATOR,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        assert_eq!(handle.edit_state(), selected);
        assert_eq!(
            shared
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()
                .len(),
            1
        );
        let model = shared.borrow_untracked();
        let restored = model.region(region).unwrap().paragraphs()[0].text();
        assert_eq!(restored.as_str(), original.as_str());
        assert_eq!(
            restored.objects().map(|(id, _, _)| id).collect::<Vec<_>>(),
            original.objects().map(|(id, _, _)| id).collect::<Vec<_>>()
        );
        assert_eq!(model.full_text(), body);
        assert_eq!(handle.caret_rect_signal().peek(),original_caret,"Undo restores the original native caret state, including selected-object caret suppression");
    });
}

#[test]
fn mounted_empty_header_has_real_caret_native_ime_and_one_source_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "native body");
        model.push_page_break();
        model.push_paragraph("second native body page", RichStyle::plain());
        let region = model.create_region(vec![]).unwrap();
        model
            .set_page_region(
                PageRegionRole::Header,
                Some(PageRegionBinding::new(region).with_settings(Default::default())),
            )
            .unwrap();
        let shared = SharedRichDocModel::new(model);
        let body = shared.borrow_untracked().full_text();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 900.0,
            height: 2300.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        let native = handle
            .with_page_layout(|pages| {
                pages.pages()[1]
                    .region_layout(PageRegionRole::Header)
                    .unwrap()
                    .1
            })
            .unwrap();
        let paper = handle.page_rect(1).unwrap();
        h.click_at(Point::new(
            paper.origin.x + native.origin.x + 1.0,
            paper.origin.y + native.origin.y + 1.0,
        ));
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert!(
            matches!(selected.selection.caret,openapp_text::DocAddress::Region{region:owner,pos:BytePos(0),..}if owner==region)
        );
        assert_eq!(selected.region_occurrence.unwrap().page, 1);
        let caret = handle.caret_rect_signal().peek().unwrap();
        assert!(caret.size.height > 0.0);
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "é".into(),
            cursor: Some((2, 2)),
        });
        h.tick_until_idle();
        assert!(matches!(
            h.app().runtime(h.window_id()).unwrap().ime_state(),
            openapp_widget::ImeState::Composing { .. }
        ));
        assert_eq!(
            shared
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            ""
        );
        assert_ne!(handle.caret_rect_signal().peek().unwrap(), caret);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "é".into() });
        h.tick_until_idle();
        assert_eq!(
            shared
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            "é"
        );
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            shared
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            ""
        );
        assert_eq!(handle.edit_state(), selected);
        assert_eq!(handle.caret_rect_signal().peek(), Some(caret));
        assert!(!handle.undo());
        openapp_widgets_testkit::dump(&mut h, "f1b-mounted-empty-source-ime-undo").unwrap();
    });
}

struct RegionChrome {
    claim: Rc<std::cell::Cell<bool>>,
    trace: Rc<std::cell::RefCell<Vec<&'static str>>>,
}
impl openapp_widgets::DocChromeLayer for RegionChrome {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Overlay
    }
    fn rect(&self, anchor: &openapp_widgets::ChromeAnchor) -> Option<Rect<Local>> {
        match anchor {
            openapp_widgets::ChromeAnchor::Page(page) => Some(page.card_rect),
            _ => None,
        }
    }
    fn paint(
        &self,
        _: &mut openapp_paint::LocalPaintScope<'_>,
        _: &openapp_widgets::ChromeAnchor,
        _: Rect<Local>,
    ) {
    }
    fn begin(
        &self,
        request: &openapp_widgets::DocDragRequest,
        anchor: &openapp_widgets::ChromeAnchor,
        _: Rect<Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Page(page) = anchor else {
            panic!("page-only chrome receipt")
        };
        assert_eq!(request.page_pos.unwrap().0, page.page_index);
        self.trace.borrow_mut().push("begin");
        self.claim.get()
    }
    fn cursor(
        &self,
        _: &openapp_widgets::DocDragRequest,
        _: &openapp_widgets::ChromeAnchor,
        _: Rect<Local>,
    ) -> Option<openapp_platform::CursorIcon> {
        self.claim
            .get()
            .then_some(openapp_platform::CursorIcon::Crosshair)
    }
    fn step(&self, _: openapp_geo::space::Point<Local>) {
        self.trace.borrow_mut().push("step");
    }
    fn finish(&self, _: openapp_geo::space::Point<Local>) {
        self.trace.borrow_mut().push("finish");
    }
}
#[test]
fn mounted_page_chrome_keeps_priority_and_one_gesture_over_actual_later_region_ink() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(true);
        let revision = shared.revision();
        let body = shared.borrow_untracked().full_text();
        let claim = Rc::new(std::cell::Cell::new(false));
        let trace = Rc::new(std::cell::RefCell::new(Vec::new()));
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(Marker)
            .chrome_layer(RegionChrome {
                claim: claim.clone(),
                trace: trace.clone(),
            });
        let handle = area.handle();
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
        let rect = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let point = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        assert!(point.y > 700.0, "actual later physical source occurrence");
        trace.borrow_mut().clear();
        h.click_at(point);
        h.tick_until_idle();
        assert_eq!(
            trace
                .borrow()
                .iter()
                .filter(|phase| **phase == "begin")
                .count(),
            1,
            "declined chrome is consulted once before regional admission"
        );
        let state = handle.edit_state();
        let caret = handle.caret_rect_signal().peek();
        assert!(
            matches!(state.selection.caret,openapp_text::DocAddress::Region{region:source,..}if source==region)
        );
        claim.set(true);
        trace.borrow_mut().clear();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: point,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            h.app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .last_resolved_cursor(),
            openapp_platform::CursorIcon::Crosshair
        );
        assert!(
            trace.borrow().is_empty(),
            "pure cursor cannot begin the chrome gesture"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let moved = Point::new(point.x + 3.0, point.y + 2.0);
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: moved,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: moved,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            &*trace.borrow(),
            &["begin", "step", "finish"],
            "one existing chrome gesture owns the complete pointer sequence"
        );
        assert_eq!(
            handle.edit_state(),
            state,
            "claimed page chrome preserves original source selection and occurrence"
        );
        assert_eq!(handle.caret_rect_signal().peek(), caret);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert!(
            !handle.undo(),
            "pure chrome gesture creates no document history"
        );
    });
}

// The same two originals also exercise MAX's producer/consumer boundary.
struct RegionPreeditMarker {
    measures: Rc<std::cell::Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for RegionPreeditMarker {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), u64::MAX)
    }
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 36.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        openapp_text::DocObjectRenderer::paint(&Marker, payload, ctx, bounds);
    }
}
fn accepted_region_native(
    h: &openapp_platform::headless::HeadlessHarness<WidgetApp>,
    handle: &openapp_widgets::RichDocAreaHandle,
) -> Rc<openapp_text::LaidOutParagraph> {
    let rt = h.app().runtime(h.window_id()).unwrap();
    let arena = rt.arena();
    let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn std::any::Any)
        .downcast_ref::<openapp_widgets::RichDocArea>()
        .unwrap();
    area.preedit_paragraph_for_test()
        .expect("actual retained current native composition paragraph")
}

fn mounted_region_current_preedit_wrap_case(overflow: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (shared, region) = source(false);
        let original = shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .to_owned();
        let measures = Rc::new(std::cell::Cell::new(0));
        let body = shared.borrow_untracked().full_text();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .page_zoom(1.0)
            .object_renderer(RegionPreeditMarker {
                measures: measures.clone(),
            });
        let handle = area.handle();
        let scroll = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: if overflow { 1000.0 } else { 1600.0 },
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        let marker = probe
            .records()
            .iter()
            .filter(|fill| fill.color == Color::rgb(220, 30, 60))
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        h.click_at(Point::new(
            marker.origin.x + marker.size.width * 0.5,
            marker.origin.y + marker.size.height * 0.5,
        ));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.tick_until_idle();
        let selected = handle.edit_state();
        assert_eq!(selected.region_occurrence.unwrap().page, 1);
        let revision = shared.revision();
        let before = h.framebuffer_rgba().to_vec();
        let (first_band, last_band, body_rect) = handle
            .with_page_layout(|pages| {
                assert_eq!(pages.pages().len(), 2);
                (
                    pages.pages()[0]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .1,
                    pages.pages()[1]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .1,
                    pages.pages()[1].body_rect(),
                )
            })
            .unwrap();
        let first_card = handle.page_rect(0).unwrap();
        let last_card = handle.page_rect(1).unwrap();
        let anchors = Rc::new(std::cell::RefCell::new(Vec::<openapp_geo::Rect>::new()));
        let observed = anchors.clone();
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .bind_window_sink(Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer(Rc::new(
                    move |event| {
                        if let openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(rect) = event
                        {
                            observed.borrow_mut().push(rect);
                        }
                        true
                    },
                )),
            ));
        let offset_before = scroll.offset_signal().peek();
        let text = "native composing wrap ".repeat(if overflow { 250 } else { 8 });
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: text.clone(),
            cursor: Some((text.len(), text.len())),
        });
        h.tick_until_idle();
        let accepted = accepted_region_native(&h, &handle);
        let measured_at_accept = measures.get();
        assert!(matches!(
            h.app().runtime(h.window_id()).unwrap().ime_state(),
            openapp_widget::ImeState::Composing { .. }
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
        assert_eq!(handle.page_count(), Some(2));
        assert_eq!(
            handle.with_page_layout(|pages| pages.pages()[1].body_rect()),
            Some(body_rect),
            "temporary source text retains the one committed physical plan"
        );
        let caret = handle.caret_rect_signal().peek();
        let after = h.framebuffer_rgba().to_vec();
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        let actual =
            caret.expect("accepted original occurrence retains its actual current native caret");
        // Observe the retained native paragraph, without calling the caret producer.
        // Derive original source insertion + native IME cursor, actual paragraph
        // offset and accepted paper transform independently of the handle/runtime.
        let shaped = accepted_region_native(&h, &handle);
        assert!(
            Rc::ptr_eq(&accepted, &shaped),
            "pure native geometry consumers retain the same accepted MAX Rc"
        );
        let (paragraph, insertion) = match shared
            .borrow_untracked()
            .resolve_address(selected.selection.caret)
            .unwrap()
        {
            openapp_text::ResolvedDocAddress::Region { paragraph, pos, .. } => (paragraph, pos.0),
            _ => panic!("original regional selection"),
        };
        let byte = insertion.checked_add(text.len()).unwrap();
        assert!(byte <= shaped.text_byte_len());
        let native = shaped.caret_rect_at(BytePos(byte), openapp_text::Affinity::Downstream);
        let (top, height) = shaped
            .line_box_for_byte_at(BytePos(byte), openapp_text::Affinity::Downstream)
            .expect("real native line box at the original insertion plus preedit cursor");
        let (indentation, paragraph_y) = handle
            .with_page_layout(|pages| {
                let (_, _, entries) = pages.pages()[1]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                (entries[paragraph].indent, entries[paragraph].y)
            })
            .unwrap();
        let offset = scroll.offset_signal().peek();
        let expected_x =
            last_card.origin.x - offset.x + last_band.origin.x + indentation + native.origin.x;
        let expected_y = last_card.origin.y - offset.y + last_band.origin.y + paragraph_y + top;
        for (a, b) in [
            (actual.origin.x, expected_x),
            (actual.origin.y, expected_y),
            (actual.size.height, height),
        ] {
            assert!((a-b).abs()<0.05,"unclipped handle caret must match independently projected actual native paragraph: {actual:?}; native {native:?}; expected ({expected_x},{expected_y},{height})");
        }
        let lifted = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .focused_caret_window_rect_for_test()
            .expect("the SAME registered CaretView reaches the existing runtime lift");
        let anchor = *anchors
            .borrow()
            .last()
            .expect("actual RecordingWindowSink received native ImeCursorArea");
        for (a, b) in [
            (anchor.origin.x, lifted.origin.x),
            (anchor.origin.y, lifted.origin.y),
            (anchor.size.width, lifted.size.width),
            (anchor.size.height, lifted.size.height),
        ] {
            assert!((a-b).abs()<0.05,"actual window sink reads the SAME existing owner/runtime lift: {anchor:?} versus {lifted:?}");
        }
        // The runtime may apply an ancestor viewport's ordinary zero-area
        // admission. It still starts from the actual caret, never None fallback.
        if lifted.size.width > 0.0 && lifted.size.height > 0.0 {
            for (a, b) in [
                (lifted.origin.x, actual.origin.x),
                (lifted.origin.y, actual.origin.y),
                (lifted.size.width, actual.size.width),
                (lifted.size.height, actual.size.height),
            ] {
                assert!(
                    (a - b).abs() < 0.05,
                    "root fixture's actual current native caret reaches the unshifted runtime lift"
                );
            }
            assert!(
                anchor.origin.x > last_card.origin.x + 40.0,
                "a positive native anchor never falls back to widget-local origin"
            );
        }
        let x0 = (last_card.origin.x + last_band.origin.x).ceil() as usize;
        let x1 = (last_card.origin.x + last_band.origin.x + last_band.size.width).floor() as usize;
        let y0 =
            (last_card.origin.y + last_band.origin.y + last_band.size.height + 2.0).ceil() as usize;
        let y1 = (last_card.origin.y + body_rect.origin.y - 2.0).floor() as usize;
        assert!(y1 > y0 + 8);
        let mut changed = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                if caret.is_some_and(|caret| (x as f32 - caret.origin.x).abs() < 4.0) {
                    continue;
                }
                let index = (y * 760 + x) * 4;
                if before[index..index + 4] != after[index..index + 4] {
                    changed += 1;
                }
            }
        }
        openapp_widgets_testkit::dump(
            &mut h,
            if overflow {
                "f1b-mounted-preedit-paper-overflow"
            } else {
                "f1b-mounted-preedit-current-wrap"
            },
        )
        .unwrap();
        assert!(changed>60,"actual native provisional glyphs below the committed source height must paint through the current shape clip");
        let fx0 = (first_card.origin.x + first_band.origin.x).ceil() as usize;
        let fx1 =
            (first_card.origin.x + first_band.origin.x + first_band.size.width).floor() as usize;
        let fy0 = (first_card.origin.y + first_band.origin.y).ceil() as usize;
        let fy1 =
            (first_card.origin.y + first_band.origin.y + first_band.size.height).floor() as usize;
        for y in fy0..fy1 {
            assert_eq!(
                &before[(y * 760 + fx0) * 4..(y * 760 + fx1) * 4],
                &after[(y * 760 + fx0) * 4..(y * 760 + fx1) * 4],
                "the other original physical copy never previews active uncommitted source text"
            );
        }
        let ax = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(ax
            .nodes
            .iter()
            .any(|(_, node)| node.value().is_some_and(|value| value.ends_with(&text))));
        let header = ax
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Header"))
            .unwrap()
            .0;
        fn collect<'a>(
            ax: &'a accesskit::TreeUpdate,
            id: accesskit::NodeId,
            out: &mut Vec<&'a accesskit::Node>,
        ) {
            let node = &ax.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
            if node.role() == accesskit::Role::TextRun {
                out.push(node);
            } else {
                for child in node.children() {
                    collect(ax, *child, out);
                }
            }
        }
        let mut published = Vec::new();
        collect(&ax, header, &mut published);
        assert_eq!(published.len(),shaped.line_count(),"actual Region AX must publish current native visual rows, not committed rows with a text splice");
        let mut composed = original.clone();
        composed.insert_str(insertion, &text);
        assert_eq!(composed.len(), shaped.text_byte_len());
        for (row, run) in published.iter().enumerate() {
            let range = shaped.line_range(row);
            let (top, height) = shaped.line_box(row);
            let source = &composed[range.clone()];
            let chars = source
                .char_indices()
                .map(|(byte, ch)| range.start + byte..range.start + byte + ch.len_utf8())
                .collect::<Vec<_>>();
            assert_eq!(
                run.character_lengths().len(),
                chars.len(),
                "one original native source character packing per current AX row"
            );
            let positions = run
                .character_positions()
                .expect("actual current native AX character positions");
            let widths = run
                .character_widths()
                .expect("actual current native AX character widths");
            assert_eq!(positions.len(), chars.len());
            assert_eq!(widths.len(), chars.len());
            let boxes = chars
                .iter()
                .map(|range| shaped.char_box(range.clone()))
                .collect::<Vec<_>>();
            let left = boxes
                .iter()
                .flatten()
                .map(|b| b.rect.origin.x)
                .reduce(f32::min)
                .unwrap_or_else(|| shaped.caret_rect(BytePos(range.start)).origin.x);
            let right = boxes
                .iter()
                .flatten()
                .map(|b| b.rect.origin.x + b.rect.size.width)
                .reduce(f32::max)
                .unwrap_or(left);
            let rect = run
                .bounds()
                .expect("actual native row has projected geometry");
            let x = last_card.origin.x - offset.x + last_band.origin.x + indentation + left;
            let y = last_card.origin.y - offset.y + last_band.origin.y + paragraph_y + top;
            for (a, b) in [
                (rect.x0, x as f64),
                (rect.y0, y as f64),
                (rect.height(), height.max(1.0) as f64),
                (rect.width(), (right - left).max(1.0) as f64),
            ] {
                assert!((a-b).abs()<0.1,"actual AX current native row geometry must match independently projected retained paragraph, row {row}: {rect:?}");
            }
            for (i, bx) in boxes.iter().enumerate() {
                let (position, width) = bx.as_ref().map_or((right - left, 0.0), |b| {
                    (b.rect.origin.x - left, b.rect.size.width)
                });
                assert!((positions[i]-position).abs()<0.1&&(widths[i]-width).abs()<0.1,"actual AX character geometry must come from the SAME accepted native paragraph, row {row} character {i}");
            }
        }
        assert_eq!(measures.get(),measured_at_accept,"MAX pure caret/paper/AX/capture consumers never resync or remeasure the accepted native owner");
        assert!(
            Rc::ptr_eq(&accepted, &accepted_region_native(&h, &handle)),
            "all current consumers retain one accepted native Rc even under MAX"
        );

        if overflow {
            assert!(
                actual.origin.y > last_card.origin.y + last_card.size.height,
                "true current caret remains beyond its original fixed paper"
            );
            assert_eq!(
                scroll.offset_signal().peek(),
                offset_before,
                "unrevealable tail stays quiet; no forced nearest-page clamp or viewport jump"
            );
            assert!(
                anchor.size.height < 100.0,
                "actual runtime lift admission, not (0,0,1,widget-height) fallback"
            );
            if anchor.size.width > 0.0 && anchor.size.height > 0.0 {
                assert!(
                    anchor.origin.y > 1000.0,
                    "positive native anchor retains the true off-viewport current position"
                );
            }
            h.dispatch_event(&openapp_platform::UiEvent::ImeCommit {
                text: String::new(),
            });
            h.tick_until_idle();
            assert_eq!(shared.revision(), revision);
            assert_eq!(handle.edit_state(), selected);
            assert!(!handle.undo());
        } else {
            assert!(
                caret.unwrap().origin.y
                    > last_card.origin.y + last_band.origin.y + last_band.size.height
            );
            h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: text.clone() });
            h.tick_until_idle();
            assert_eq!(
                shared
                    .borrow_untracked()
                    .region(region)
                    .unwrap()
                    .paragraphs()[0]
                    .text()
                    .as_str(),
                format!("{original}{text}")
            );
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), selected);
            assert!(!handle.undo());
        }
        assert!(!matches!(
            h.app().runtime(h.window_id()).unwrap().ime_state(),
            openapp_widget::ImeState::Composing { .. }
        ));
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
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(
            handle.with_page_layout(|pages| pages.pages()[1].body_rect()),
            Some(body_rect)
        );
    });
}
#[test]
fn mounted_region_wrapped_native_preedit_paints_current_shape_then_commits_one_undo() {
    mounted_region_current_preedit_wrap_case(false);
}
#[test]
fn mounted_region_overflow_preedit_keeps_real_native_ime_anchor_and_fixed_paper() {
    mounted_region_current_preedit_wrap_case(true);
}

struct MultiParagraphMarker {
    measures: Rc<std::cell::Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for MultiParagraphMarker {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), u64::MAX)
    }
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 36.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        let color = if payload.downcast_ref::<u32>() == Some(&2) {
            Color::rgb(25, 50, 210)
        } else {
            Color::rgb(220, 30, 60)
        };
        ctx.painter.fill_rect(bounds, &Paint::Solid(color));
    }
}
#[test]
fn mounted_multi_paragraph_composition_projects_following_native_ink_ax_and_original_objects_once()
{
    openapp_widgets_testkit::on_main(|| {
        let (shared, region) = source(false);
        let mut first = StyledString::with_text(" first composing paragraph", RichStyle::plain());
        first.insert_object(BytePos(0), Rc::new(1_u32));
        let mut following =
            StyledString::with_text(" following original paragraph", RichStyle::plain());
        following.insert_object(BytePos(0), Rc::new(2_u32));
        shared
            .borrow_mut()
            .replace_region_content(
                region,
                vec![
                    RegionParagraphContent::default().with_text(first),
                    RegionParagraphContent::default().with_text(following),
                ],
            )
            .unwrap();
        let original = {
            let model = shared.borrow_untracked();
            model
                .region(region)
                .unwrap()
                .paragraphs()
                .iter()
                .map(|p| {
                    (
                        p.id(),
                        p.text().as_str().to_owned(),
                        p.text().objects().map(|(id, _, _)| id).collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let body = shared.borrow_untracked().full_text();
        let revision = shared.revision();
        let measures = Rc::new(std::cell::Cell::new(0));
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .page_zoom(1.0)
            .paged(true)
            .object_renderer(MultiParagraphMarker {
                measures: measures.clone(),
            });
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
        assert_eq!(h.snapshot().scale_factor(), 1.0);
        assert_eq!(handle.page_count(), Some(2));
        let red = Color::rgb(220, 30, 60);
        let blue = Color::rgb(25, 50, 210);
        let last_red = probe
            .records()
            .iter()
            .filter(|fill| fill.color == red)
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let first_blue = probe
            .records()
            .iter()
            .filter(|fill| fill.color == blue)
            .filter_map(|fill| fill.clipped_rect())
            .min_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        let last_blue = probe
            .records()
            .iter()
            .filter(|fill| fill.color == blue)
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        assert!(last_blue.origin.y > 700.0);
        let (native_height, following_y, following_shape, band, body_band) = handle
            .with_page_layout(|pages| {
                let (source, band, entries) = pages.pages()[1]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                assert_eq!(source, region);
                assert_eq!(entries.len(), 2);
                assert_eq!(
                    entries.iter().map(|e| e.id).collect::<Vec<_>>(),
                    original.iter().map(|p| p.0).collect::<Vec<_>>()
                );
                (
                    entries[0].height,
                    entries[1].y,
                    entries[1].shaped().unwrap().clone(),
                    band,
                    pages.pages()[1].body_rect(),
                )
            })
            .unwrap();
        let card = handle.page_rect(1).unwrap();
        h.click_at(Point::new(
            last_red.origin.x + last_red.size.width * 0.5,
            last_red.origin.y + last_red.size.height * 0.5,
        ));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::End).build(),
        );
        h.tick_until_idle();
        assert!(
            matches!(handle.edit_state().selection.caret,openapp_text::DocAddress::Region{block,..}if block==original[0].0)
        );
        let text = " current original region wrap".repeat(12);
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: text.clone(),
            cursor: Some((text.len(), text.len())),
        });
        h.tick_until_idle();
        let accepted = accepted_region_native(&h, &handle);
        let measured = measures.get();
        let delta = accepted.height() - native_height;
        assert!(delta > 20.0);
        h.faults().force_full_clear_next();
        h.tick();
        let actual = probe
            .records()
            .iter()
            .filter(|fill| fill.color == blue)
            .filter_map(|fill| fill.clipped_rect())
            .max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
            .unwrap();
        openapp_widgets_testkit::dump(&mut h, "f1b-mounted-multiple-paragraph-current-native")
            .unwrap();
        assert!((actual.origin.y-(last_blue.origin.y+delta)).abs()<0.1&&(actual.origin.x-last_blue.origin.x).abs()<0.1,
        "native multi-paragraph Region composition must shift following original paragraph ink by accepted native height delta");
        assert_eq!(
            h.pixel_at(
                (actual.origin.x + actual.size.width * 0.5) as u32,
                (actual.origin.y + actual.size.height * 0.5) as u32
            ),
            [blue.r(), blue.g(), blue.b(), blue.a()]
        );
        assert_eq!(
            h.pixel_at(
                (first_blue.origin.x + first_blue.size.width * 0.5) as u32,
                (first_blue.origin.y + first_blue.size.height * 0.5) as u32
            ),
            [blue.r(), blue.g(), blue.b(), blue.a()],
            "the other physical source copy keeps its original following paragraph"
        );
        let ax = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let row = ax
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::TextRun
                    && node
                        .value()
                        .is_some_and(|value| value.contains("following original paragraph"))
            })
            .unwrap();
        let expected_y = card.origin.y - scroll.offset_signal().peek().y
            + band.origin.y
            + following_y
            + delta
            + following_shape.line_box(0).0;
        assert!(
            (row.1
                .bounds()
                .expect("following original current native AX row")
                .y0
                - expected_y as f64)
                .abs()
                < 0.1,
            "following original AX row consumes the SAME current Region projection as native paint"
        );
        let pointer = Point::new(
            actual.origin.x + actual.size.width * 0.5,
            actual.origin.y + actual.size.height * 0.5,
        );
        {
            let runtime = h.app().runtime(h.window_id()).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            // Root area occupies the whole fixture viewport. Invoke the actual
            // pure cursor reader without asking the runtime for another prepare.
            assert!(openapp_widget::Widget::cursor_icon(
                area,
                openapp_geo::space::Point::<Local>::new(pointer.x, pointer.y)
            )
            .is_some());
        }
        assert_eq!(handle.page_count(), Some(2));
        assert_eq!(
            handle.with_page_layout(|p| p.pages()[1].body_rect()),
            Some(body_band)
        );
        assert_eq!(measures.get(),measured,"MAX paint/AX/pure cursor/current page queries consume the accepted owner without remeasure");
        assert!(Rc::ptr_eq(&accepted, &accepted_region_native(&h, &handle)));
        // Real dispatch may run the scroll-extent producer during pointer
        // reconciliation. It is not a pure reader. Preserve the actual hover route
        // and then force a new preparation with a changed viewport, like Body/Cell.
        h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(pointer).build());
        h.tick();
        h.tick_until_idle();
        assert!(matches!(
            h.app().runtime(h.window_id()).unwrap().ime_state(),
            openapp_widget::ImeState::Composing { .. }
        ));
        let before_next = accepted_region_native(&h, &handle);
        let before_measure = measures.get();
        h.resize(Size {
            width: 760.0,
            height: 1601.0,
        });
        h.tick_until_idle();
        let fresh = accepted_region_native(&h, &handle);
        assert!(
            measures.get() > before_measure,
            "the next actual Region producer must measure fresh under MAX"
        );
        assert!(
            !Rc::ptr_eq(&before_next, &fresh),
            "the next actual MAX producer cannot reuse its prior native paragraph"
        );
        assert_eq!(fresh.text_byte_len(), accepted.text_byte_len());
        assert!((fresh.height() - accepted.height()).abs() < 0.1);
        let after_prepare = measures.get();
        let _ = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert_eq!(
            measures.get(),
            after_prepare,
            "the new producer's pure AX consumer does not measure again"
        );
        assert!(Rc::ptr_eq(&fresh, &accepted_region_native(&h, &handle)));
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text });
        h.tick_until_idle();
        assert!(handle.undo());
        h.tick_until_idle();
        let restored = {
            let model = shared.borrow_untracked();
            model
                .region(region)
                .unwrap()
                .paragraphs()
                .iter()
                .map(|p| {
                    (
                        p.id(),
                        p.text().as_str().to_owned(),
                        p.text().objects().map(|(id, _, _)| id).collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(restored, original);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert!(!handle.undo());
    });
}

#[derive(Clone)]
struct OtherRegionMutatingCaption {
    model: SharedRichDocModel,
    footer: openapp_text::RegionId,
    armed: Rc<std::cell::Cell<bool>>,
    mutations: Rc<std::cell::Cell<usize>>,
    measured: Rc<std::cell::Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for OtherRegionMutatingCaption {
    fn measure(&self, payload: &dyn Any, context: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measured.set(self.measured.get() + 1);
        openapp_text::DocObjectRenderer::measure(&Marker, payload, context)
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        openapp_text::DocObjectRenderer::paint(&Marker, payload, ctx, bounds)
    }
    fn describe(&self, payload: &dyn Any) -> String {
        assert!(payload.is::<()>());
        if self.armed.replace(false) {
            self.model
                .borrow_mut()
                .replace_region_content(
                    self.footer,
                    vec![RegionParagraphContent::default()
                        .with_text(StyledString::with_text("footer new", RichStyle::plain()))],
                )
                .unwrap();
            self.mutations.set(self.mutations.get() + 1);
        }
        "caption".into()
    }
}
#[test]
fn native_compound_ax_freezes_other_region_before_first_region_caption_mutates_it() {
    openapp_widgets_testkit::on_main(|| {
        let (shared, header) = source(false);
        let footer = {
            let mut model = shared.borrow_mut();
            let footer = model
                .create_region(vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("footer old", RichStyle::plain()))])
                .unwrap();
            model
                .set_page_region(
                    PageRegionRole::Footer,
                    Some(PageRegionBinding::new(footer).with_settings(Default::default())),
                )
                .unwrap();
            footer
        };
        let body = shared.borrow_untracked().full_text();
        let header_version = shared.borrow_untracked().region(header).unwrap().version();
        let renderer = OtherRegionMutatingCaption {
            model: shared.clone(),
            footer,
            armed: Rc::new(std::cell::Cell::new(false)),
            mutations: Rc::new(std::cell::Cell::new(0)),
            measured: Rc::new(std::cell::Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(renderer.clone());
        let handle = area.handle();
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
        assert!(renderer.measured.get() > 0);
        assert!(
            probe
                .records()
                .iter()
                .any(|fill| fill.color == Color::rgb(220, 30, 60)),
            "actual original header object reaches native backend before metadata mutation"
        );
        let baseline = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(baseline
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Header")
                && node.value() == Some("caption header seed")));
        assert!(baseline
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Footer") && node.value() == Some("footer old")));
        assert_eq!(renderer.mutations.get(), 0);
        let revision = shared.revision();
        renderer.armed.set(true);
        let frozen = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert_eq!(
            renderer.mutations.get(),
            1,
            "real first Region caption callback mutates the other live source exactly once"
        );
        assert_ne!(shared.revision(), revision);
        assert_eq!(
            shared
                .borrow_untracked()
                .region(footer)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            "footer new"
        );
        let (id, _) = frozen
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Footer"))
            .expect("same compound native footer source");
        let id = *id;
        let tree_id = frozen.tree_id;
        let tree = accesskit_consumer::Tree::new(frozen, true);
        assert_eq!(tree.state().node_by_tree_local_id(id,tree_id).unwrap().document_range().text(),"footer old",
        "ALL regional source bytes must be captured before the first description callback; no old header/new footer mixture");
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(
            shared.borrow_untracked().region(header).unwrap().version(),
            header_version
        );
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f1b-native-other-region-metadata-mutation").unwrap();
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
                .any(|(_, node)| node.label() == Some("Footer")
                    && node.value() == Some("footer new")),
            "next native publication captures the actual new original source"
        );
        assert_eq!(renderer.mutations.get(), 1);
        assert_eq!(handle.page_count(), Some(2));
    });
}
