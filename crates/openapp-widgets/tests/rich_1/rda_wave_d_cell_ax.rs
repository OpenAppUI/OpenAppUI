//! RDA-8 native cell mapping: an AX endpoint retains its published visual side.
use openapp_a11y::AxTextPosition;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widget::WidgetApp;

pub(super) fn mounted_bidi_cell() -> (HeadlessHarness<WidgetApp>, SharedRichDocModel) {
    let mut model = RichDocModel::new();
    model.push_paragraph("head", RichStyle::plain());
    model.push_table(1, 1);
    model.push_paragraph("tail", RichStyle::plain());
    assert!(model.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        openapp_text::StyledParagraphCell::with_text("Save حفظ", RichStyle::plain())
    ));
    let model = SharedRichDocModel::new(model);
    let area = openapp_widgets::rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let mut harness = super::rda_wave_d_document_preedit::mounted(area);
    let point = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let grids = arena
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_grids();
        let [x, y, width, height] = grids[0].1.rows[0].cells.items[0]
            .rect
            .expect("real laid-out cell");
        openapp_geo::Point::new(x + width * 0.5, y + height * 0.5)
    };
    let mut down = openapp_platform::input_recipe::MouseDown::new(point);
    down.click_count = 2;
    let _ = harness.dispatch_event(&down.build());
    let _ = harness.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
    for _ in 0..2 {
        let _ = harness.tick();
    }
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    let content = content(&harness);
    assert_eq!(
        content.runs.len(),
        2,
        "precondition: the live cell publishes both bidi runs"
    );
    assert_eq!(content.runs[0].text, "Save ");
    assert_eq!(content.runs[1].text, "حفظ");
    assert_eq!(content.runs[0].character_lengths, [1, 1, 1, 1, 1]);
    assert!(
        content.runs[1].continues_line,
        "precondition: both placements address the same logical byte at a direction boundary"
    );
    (harness, model)
}

fn content(harness: &HeadlessHarness<WidgetApp>) -> openapp_a11y::AxTextContent {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    arena
        .get(runtime.root().unwrap())
        .unwrap()
        .accessibility_text()
        .expect("live cell text")
}

fn round_trip(anchor: AxTextPosition, focus: AxTextPosition, label: &str) {
    let (mut harness, model) = mounted_bidi_cell();
    {
        let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let root = runtime.root().unwrap();
        crate::common::queue_ax_selection(runtime, root, anchor, focus);
    }
    for _ in 0..2 {
        let _ = harness.tick();
    }
    let after = content(&harness);
    let (actual_anchor, actual_focus) = after.selection.expect("actual addressed cell selection");
    assert_eq!(
        (actual_anchor.run, actual_anchor.character),
        (anchor.run, anchor.character),
        "the cell's fixed endpoint must retain its published visual side"
    );
    assert_eq!(
        (actual_focus.run, actual_focus.character),
        (focus.run, focus.character),
        "the cell's moving endpoint must retain its published visual side"
    );
    let model = model.borrow_untracked();
    assert_eq!(model.paragraph(0).text().as_str(), "head");
    assert_eq!(
        model
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "Save حفظ"
    );
    drop(model);
    super::rda_wave_d_document_preedit::dump_evidence(&mut harness, label);
}

#[test]
fn rda8_cell_upstream_collapsed_at_selection_round_trips_the_same_run_end() {
    crate::common::on_main(|| {
        let upstream = AxTextPosition::new(0, 5);
        round_trip(upstream, upstream, "8-cell-upstream-caret");
    });
}

#[test]
fn rda8_cell_reversed_at_selection_preserves_the_upstream_anchor() {
    crate::common::on_main(|| {
        round_trip(
            AxTextPosition::new(0, 5),
            AxTextPosition::new(0, 0),
            "8-cell-reversed-upstream-anchor",
        );
    });
}

#[test]
fn rda8_cell_downstream_collapsed_at_selection_remains_at_the_next_run_start() {
    crate::common::on_main(|| {
        let downstream = AxTextPosition::new(1, 0);
        round_trip(downstream, downstream, "8-cell-downstream-caret");
    });
}

#[test]
fn rda9a_live_cell_native_caret_uses_the_shared_composition_cursor_end() {
    crate::common::on_main(|| {
        let (mut harness, model) = mounted_bidi_cell();
        {
            let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let root = runtime.root().unwrap();
            let at = AxTextPosition::new(0, 0);
            crate::common::queue_ax_selection(runtime, root, at, at);
        }
        for _ in 0..3 {
            let _ = harness.tick();
        }
        let before = model.borrow_untracked().version();
        let caret = |harness: &mut HeadlessHarness<WidgetApp>, cursor| {
            let _ = harness.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                preedit: "abcd".into(),
                cursor: Some(cursor),
            });
            let _ = harness.tick();
            let text = content(harness);
            assert_eq!(
                text.runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
                "abcdSave حفظ",
                "precondition: this is the live cell's shared provisional text surface"
            );
            let (anchor, focus) = text.selection.unwrap();
            assert_eq!(
                (anchor.run, anchor.character, focus.run, focus.character),
                (0, cursor.1, 0, cursor.1),
                "precondition: the actual cell AX composition publishes its active END"
            );
            harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .focused_caret_window_rect_for_test()
                .expect("live prepared native cell composition caret")
        };
        let range = caret(&mut harness, (1, 3));
        let collapsed = caret(&mut harness, (3, 3));
        assert_eq!(
            range, collapsed,
            "changing only the composition cursor START cannot move the one native cell caret"
        );
        let moved = caret(&mut harness, (4, 4));
        assert_ne!(
            collapsed, moved,
            "changing the composition cursor END must move the actual native cell caret"
        );
        assert_eq!(
            model.borrow_untracked().version(),
            before,
            "composition geometry remains off-model"
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "Save حفظ"
        );
        super::rda_wave_d_document_preedit::dump_evidence(
            &mut harness,
            "9a-live-cell-native-cursor-end",
        );
    });
}
