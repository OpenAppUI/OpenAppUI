//! Native owner, admission, history and viewport witnesses.
use super::*;

use openapp_text::{Affinity, ResolvedDocAddress, RunEdit, SharedRichDocModel};
use openapp_widget::{FindOptions, Findable, WidgetApp};
fn area<T>(
    h: &openapp_platform::headless::HeadlessHarness<WidgetApp>,
    id: openapp_geo::WidgetId,
    f: impl FnOnce(&RichDocArea) -> T,
) -> T {
    let runtime = h.app().runtime(h.window_id()).unwrap();
    let arena = runtime.arena();
    f((arena.get(id).unwrap() as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .unwrap())
}
#[test]
fn g242_transform_has_one_native_undo_and_noop_stale_readonly_borrow_guards() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "straße");
        let shared = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(shared.clone());
        let handle = editor.handle();
        handle.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: BytePos(7),
            },
        );
        let before = handle.edit_state();
        let revision = shared.revision();
        assert!(handle
            .transform_text(revision - 1, openapp_style::TextTransform::Uppercase)
            .is_err());
        let borrow = shared.borrow_mut();
        assert!(handle
            .transform_text(revision, openapp_style::TextTransform::Uppercase)
            .is_err());
        drop(borrow);
        assert!(
            handle
                .transform_text(shared.revision(), openapp_style::TextTransform::Uppercase)
                .unwrap()
                .changed
        );
        assert_eq!(shared.borrow_untracked().full_text(), "STRASSE");
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), "straße");
        assert_eq!(handle.edit_state(), before);
        assert!(
            !handle
                .transform_text(shared.revision(), openapp_style::TextTransform::None)
                .unwrap()
                .changed
        );
        assert!(handle.redo());
        assert_eq!(shared.borrow_untracked().full_text(), "STRASSE");
        assert!(!handle.redo());
        let locked = rich_doc_area_shared(shared.clone())
            .read_only(true)
            .handle();
        assert!(locked
            .transform_text(shared.revision(), openapp_style::TextTransform::Lowercase)
            .is_err());
    });
}
#[test]
fn g243_plain_paste_matches_native_pending_insert_and_consumes_only_on_publish() {
    openapp_widgets_testkit::on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            for paste in [false, true] {
                let shared = SharedRichDocModel::new(RichDocModel::new());
                let editor = rich_doc_area_shared(shared.clone());
                let handle = editor.handle();
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 500.0,
                    height: 300.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
                h.tick_until_idle();
                openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
                handle
                    .edit_characters(
                        shared.revision(),
                        RunEdit::absolute_flag(RunFormat::Underline, true),
                    )
                    .unwrap();
                if paste {
                    openapp_platform::Clipboard::set_text("Plain").unwrap();
                    assert!(handle.paste());
                } else {
                    handle.insert_text(shared.revision(), "Plain").unwrap();
                }
                assert_eq!(shared.borrow_untracked().full_text(), "Plain");
                assert!(
                    shared
                        .borrow_untracked()
                        .paragraph(0)
                        .text()
                        .style_at(BytePos(0))
                        .underline
                );
                assert!(handle.pending_format.borrow().is_none());
                assert!(handle.undo());
                assert_eq!(shared.borrow_untracked().full_text(), "");
                assert!(!handle.undo());
                assert!(handle.redo());
                h.tick_until_idle();
                openapp_widgets_testkit::dump(
                    &mut h,
                    if paste {
                        "g243-plain-paste"
                    } else {
                        "g243-native-insert"
                    },
                )
                .unwrap();
            }
        });
    });
}
#[test]
fn g247_g248_printed_lookup_and_page_reveal_remain_quiet_with_cell_focus() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), &"body line\n".repeat(100));
        let table = raw.push_table(1, 1);
        let t = raw.blocks().position(|b| b.id() == table).unwrap();
        assert!(raw.set_table_cell(
            t,
            CellAddr::new(0, 0),
            openapp_text::StyledParagraphCell::with_text("cell", RichStyle::plain()),
        ));
        assert!(raw.set_page_setup(
            PageSetup::default()
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0),
        ));
        raw.set_page_numbering(
            openapp_text::DocPageNumbering::default().with_initial(
                openapp_text::DocPageCounter::default()
                    .with_start(0)
                    .with_style(openapp_text::NumberStyle::LowerRoman),
            ),
        )
        .unwrap();
        let at = raw
            .address_of(ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(t, 0, 0, BytePos(2)),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let reference = raw
            .create_anchor(at, openapp_text::AnchorGravity::After)
            .unwrap();
        let shared = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(shared.clone()).paged(true);
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
        h.tick_until_idle();
        handle.go_to_reference(reference).unwrap();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        h.tick_until_idle();
        let state = handle.edit_state();
        let revision = shared.revision();
        let map = handle.printed_page_map().unwrap();
        assert!(map.entries().len() > 3);
        assert_eq!(map.entries()[1].0.value.label(), "i");
        assert_eq!(map.matching("i").len(), 1);
        handle.reveal_page_target(&map.entries()[0].1).unwrap();
        h.tick_until_idle();
        let offset = handle.controller.offset_signal().peek();
        assert!(
            offset.y < 100.0,
            "cell caret must not win over explicit physical page: {offset:?}"
        );
        assert_eq!(handle.edit_state(), state);
        assert_eq!(shared.revision(), revision);
        assert!(!handle.undo());
        handle.scroll_to_page(2);
        h.tick_until_idle();
        let moved = handle.controller.offset_signal().peek();
        assert!(moved.y > offset.y + 100.0);
        assert_eq!(handle.edit_state(), state);
        shared.borrow_mut().insert_text(DocCaret::start(), "new");
        assert!(handle.reveal_page_target(&map.entries()[0].1).is_err());
        openapp_widgets_testkit::dump(&mut h, "g247-g248-native-page-map-cell-focus").unwrap();
    });
}
#[test]
fn g249_reorder_preserves_original_cell_pending_grid_and_one_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        let table = raw.push_table(3, 2);
        let index = raw.blocks().position(|b| b.id() == table).unwrap();
        let ids: Vec<_> = (0..3)
            .map(|r| raw.block(index).as_table().unwrap().row_id(r).unwrap())
            .collect();
        let shared = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(shared.clone());
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
        h.tick_until_idle();
        let target = {
            let mut model = shared.borrow_mut();
            let at = model
                .address_of(ResolvedDocAddress::Cell {
                    caret: openapp_text::CellCaret::new(index, 0, 0, BytePos(0)),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            model
                .create_anchor(at, openapp_text::AnchorGravity::After)
                .unwrap()
        };
        handle.go_to_reference(target).unwrap();
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let state = handle.edit_state();
        let pending = handle.pending_format.borrow().clone();
        let order = [ids[2], ids[0], ids[1]];
        assert!(
            handle
                .reorder_table_rows(shared.revision(), table, &order)
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(
            shared
                .borrow_untracked()
                .block(index)
                .as_table()
                .unwrap()
                .row_index(ids[0]),
            Some(1)
        );
        assert!(handle.undo());
        assert_eq!(
            shared
                .borrow_untracked()
                .block(index)
                .as_table()
                .unwrap()
                .row_index(ids[0]),
            Some(0)
        );
        assert!(handle.redo());
    });
}
#[test]
fn g251_original_body_cell_region_find_replaces_each_source_once_in_one_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "needle body needle");
        let table = raw.push_table(1, 1);
        let index = raw.blocks().position(|b| b.id() == table).unwrap();
        assert!(raw.set_table_cell(
            index,
            CellAddr::new(0, 0),
            openapp_text::StyledParagraphCell::with_text("needle cell", RichStyle::plain()),
        ));
        let region =
            raw.create_region(vec![openapp_text::RegionParagraphContent::default()
                .with_text(StyledString::with_text("needle header", RichStyle::plain()))])
                .unwrap();
        raw.set_page_region(
            openapp_text::PageRegionRole::Header,
            Some(openapp_text::PageRegionBinding::new(region)),
        )
        .unwrap();
        let shared = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(shared.clone()).paged(true);
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
        h.tick_until_idle();
        let id = handle.widget_id().unwrap();
        let matches = area(&h, id, |a| a.find("needle", FindOptions::default()));
        assert_eq!(matches.len(), 4);
        assert!(matches
            .iter()
            .all(|m| m.data_ref::<DocFindMatch>().is_some()));
        // Highlight each native source through the actual geometry and paint
        // boundary. Clearing it must restore identical pixels without edits.
        let before = shared.borrow_untracked().proofing_text();
        let before_state = handle.edit_state();
        for matched in &matches {
            let plain = h.snapshot();
            area(&h, id, |a| a.highlight_match(matched.clone()));
            h.tick_until_idle();
            assert!(
                area(&h, id, |a| a.addressed_match_band().is_some()),
                "every source needs a prepared native match band"
            );
            let marked = h.snapshot();
            assert_ne!(
                plain.rgba(),
                marked.rgba(),
                "highlight must paint through the frozen preparation"
            );
            area(&h, id, |a| a.clear_find_highlights());
            h.tick_until_idle();
            assert_eq!(plain.rgba(), h.snapshot().rgba());
        }
        assert_eq!(handle.edit_state(), before_state);
        assert_eq!(shared.borrow_untracked().proofing_text(), before);
        let txn = area(&h, id, |a| a.begin_replace_all_transaction());
        let mut replaced = 0;
        for m in matches.iter().rev() {
            if area(&h, id, |a| a.replace(m.clone(), "X")) {
                replaced += 1;
            }
        }
        area(&h, id, |a| a.commit_replace_all_transaction(txn));
        assert_eq!(replaced, 4);
        assert!(!shared
            .borrow_untracked()
            .proofing_text()
            .text()
            .contains("needle"));
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().proofing_text(), before);
        assert!(!handle.undo());
        assert!(handle.redo());
        assert!(!area(&h, id, |a| a.replace(matches[0].clone(), "stale")));
        openapp_widgets_testkit::dump(&mut h, "g251-native-addressed-find").unwrap();
    });
}

#[test]
fn g251_physical_header_occurrences_and_generated_labels_use_native_geometry() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), &"body line\n".repeat(30));
        assert!(raw.set_page_setup(
            PageSetup::default()
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_top(35.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
        ));
        let region = raw
            .create_region(vec![openapp_text::RegionParagraphContent::default()
                .with_text(StyledString::with_text("header ", RichStyle::plain()))])
            .unwrap();
        let block = raw.region(region).unwrap().paragraphs()[0].id();
        let at = openapp_text::DocAddress::Region {
            region,
            block,
            pos: BytePos(7),
            affinity: Affinity::Downstream,
        };
        raw.insert_formatted_field_selection(
            openapp_text::DocSelection::new(at),
            openapp_text::DocFieldKind::PageNumber,
            Some(openapp_text::NumberStyle::LowerRoman),
        )
        .unwrap();
        raw.set_page_region(
            openapp_text::PageRegionRole::Header,
            Some(openapp_text::PageRegionBinding::new(region)),
        )
        .unwrap();
        let shared = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(shared.clone())
            .paged(true)
            .find_mode(DocFindMode::PhysicalOccurrences);
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
        let id = handle.widget_id().unwrap();
        let pages = handle.printed_page_map().unwrap().entries().len();
        assert!(pages > 1);
        let headers = area(&h, id, |a| a.find("header", FindOptions::default()));
        assert_eq!(headers.len(), pages);
        let labels = area(&h, id, |a| {
            a.find("^[ivx]+$", FindOptions::default().with_regex(true))
        });
        assert_eq!(labels.len(), pages);
        let before = shared.borrow_untracked().proofing_text();
        let state = handle.edit_state();
        for matched in &labels {
            let receipt = matched.data_ref::<DocFindMatch>().unwrap();
            assert!(receipt.is_generated());
            assert!(!area(&h, id, |a| a.replace(matched.clone(), "forbidden")));
        }
        let plain = h.snapshot();
        area(&h, id, |a| a.highlight_match(labels[0].clone()));
        h.tick_until_idle();
        assert!(area(&h, id, |a| a.addressed_match_band().is_some()));
        assert_ne!(plain.rgba(), h.snapshot().rgba());
        area(&h, id, |a| a.clear_find_highlights());
        h.tick_until_idle();
        assert_eq!(plain.rgba(), h.snapshot().rgba());
        assert_eq!(shared.borrow_untracked().proofing_text(), before);
        assert_eq!(handle.edit_state(), state);
        assert!(!handle.undo());
        openapp_widgets_testkit::dump(&mut h, "g251-generated-header-labels").unwrap();
    });
}

#[test]
fn g251_busy_native_preparation_never_advertises_stale_generated_labels() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let at = openapp_text::DocAddress::Document {
            block: raw.block(0).id(),
            pos: BytePos(4),
            affinity: Affinity::Downstream,
        };
        raw.insert_formatted_field_selection(
            openapp_text::DocSelection::new(at),
            openapp_text::DocFieldKind::PageNumber,
            None,
        )
        .unwrap();
        let shared = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(shared.clone()).paged(true);
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
        let id = handle.widget_id().unwrap();
        let initial = area(&h, id, |a| a.find("1", FindOptions::default()));
        assert_eq!(initial.len(), 1);
        assert!(initial[0]
            .data_ref::<DocFindMatch>()
            .unwrap()
            .is_generated());
        openapp_widgets_testkit::drive::focus(&mut h, id);
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick_until_idle();
        assert!(handle.preedit.is_active());
        // An external original-source write invalidates the prepared field
        // frame while the actual native composition still owns input.
        shared.borrow_mut().insert_text(DocCaret::start(), "new ");
        let before = shared.borrow_untracked().proofing_text();
        let state = handle.edit_state();
        let revision = shared.revision();
        assert_eq!(
            area(&h, id, |a| a.find("body", FindOptions::default())).len(),
            1
        );
        assert!(
            area(&h, id, |a| a.find("1", FindOptions::default())).is_empty(),
            "only current accepted generated labels may be enumerated"
        );
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().proofing_text(), before);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.preedit.is_active());
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "g251-busy-generated-source-refusal").unwrap();
    });
}
