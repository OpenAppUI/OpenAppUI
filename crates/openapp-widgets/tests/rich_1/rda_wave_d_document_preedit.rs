//! RDA-9a: the IME cursor range's active END owns document caret geometry.
use openapp_geo::{Rect, Size};
use openapp_platform::{headless::HeadlessHarness, UiEvent, WindowId};
use openapp_text::{GapBuffer, RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widget::{Styled as _, Widget, WidgetApp};
use openapp_widgets::{code_area, rich_doc_area_shared};

pub(super) fn mounted(widget: impl Widget + 'static) -> HeadlessHarness<WidgetApp> {
    mounted_in_window(widget, WindowId::MAIN)
}

fn mounted_in_window(
    widget: impl Widget + 'static,
    window: WindowId,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_as_once(window, move || WidgetApp::root(widget));
    let mut harness = crate::common::MountSpec::new(Size {
        width: 420.0,
        height: 200.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..3 {
        let _ = harness.tick();
    }
    let runtime = harness.app_mut().runtime_mut(window).expect("runtime");
    let root = runtime.root().expect("editor root");
    runtime.set_focus(Some(root));
    let _ = harness.tick();
    harness
}

fn record_window_protocol(
    harness: &mut HeadlessHarness<WidgetApp>,
) -> std::rc::Rc<openapp_widgets_testkit::RecordingWindowSink> {
    let sink = std::rc::Rc::new(openapp_widgets_testkit::RecordingWindowSink::default());
    let window = harness.window_id();
    harness
        .app_mut()
        .runtime_mut(window)
        .unwrap()
        .bind_window_sink(sink.clone());
    sink
}

fn assert_one_native_reset(sink: &openapp_widgets_testkit::RecordingWindowSink) {
    assert_eq!(sink.events().iter().filter(|event| matches!(event, openapp_widgets_testkit::WindowSinkEvent::ImeReset)).count(), 1,
        "external cancellation asks the receiving native window to discard marked text exactly once");
}

fn composition_caret(harness: &mut HeadlessHarness<WidgetApp>, cursor: (usize, usize)) -> Rect {
    let _ = harness.dispatch_event(&UiEvent::ImeComposition {
        preedit: "abcd".into(),
        cursor: Some(cursor),
    });
    let _ = harness.tick();
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("runtime")
        .focused_caret_window_rect_for_test()
        .expect("live prepared composition caret")
}

pub(super) fn dump_evidence(harness: &mut HeadlessHarness<WidgetApp>, label: &str) {
    if let Some(directory) = std::env::var_os("OPENAPP_RDA_D_EVIDENCE_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).expect("evidence directory");
        let path =
            openapp_widgets_testkit::dump::dump_with_traces(harness, &directory.join(label), None)
                .expect("evidence dump")
                .directory
                .join("frame.png");
        assert!(std::fs::read(path).expect("actual headless frame").len() > 100);
    }
}

#[test]
fn rda_preedit_caret_uses_cursor_end_like_code_area() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("", RichStyle::plain());
        let shared = SharedRichDocModel::new(model);
        let mut harness = mounted(rich_doc_area_shared(shared.clone()).font_size(16.0));
        let range = composition_caret(&mut harness, (1, 3));
        dump_evidence(&mut harness, "rda-range-1-3");
        let collapsed_at_end = composition_caret(&mut harness, (3, 3));
        dump_evidence(&mut harness, "rda-collapsed-3-3");
        assert_eq!(range, collapsed_at_end,
        "RDA-9a: a composition's active cursor END must determine caret geometry; changing only its start cannot move the caret");
        let moved_end = composition_caret(&mut harness, (4, 4));
        assert_ne!(
            collapsed_at_end, moved_end,
            "a changed active end must move the prepared caret"
        );
        assert_eq!(
            shared.borrow_untracked().full_text(),
            "",
            "preedit is off-model"
        );
    });
}

#[test]
fn code_area_preedit_caret_uses_cursor_end() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::new());
        let handle = editor.handle();
        let mut harness = mounted(editor);
        let range = composition_caret(&mut harness, (1, 3));
        dump_evidence(&mut harness, "code-area-range-1-3");
        let collapsed_at_end = composition_caret(&mut harness, (3, 3));
        dump_evidence(&mut harness, "code-area-collapsed-3-3");
        assert_eq!(
            range, collapsed_at_end,
            "CodeArea's cursor-end contract must remain intact"
        );
        let moved_end = composition_caret(&mut harness, (4, 4));
        assert_ne!(
            collapsed_at_end, moved_end,
            "a changed active end must move the prepared caret"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "",
            "preedit is off-model"
        );
    });
}

#[test]
fn both_document_widgets_declare_the_shared_preedit_owner() {
    for (name, source) in [
        ("RichDocArea", include_str!("../../src/rich_doc_area.rs")),
        ("CodeArea", include_str!("../../src/code_area.rs")),
    ] {
        let parsed = syn::parse_file(source).expect("owning widget source parses");
        let field = parsed
            .items
            .iter()
            .find_map(|item| {
                let syn::Item::Struct(item) = item else {
                    return None;
                };
                if item.ident != name {
                    return None;
                }
                item.fields
                    .iter()
                    .find(|field| field.ident.as_ref().is_some_and(|ident| ident == "preedit"))
            })
            .expect("actual named widget preedit field");
        let syn::Type::Path(ty) = &field.ty else {
            panic!("{name}: shared preedit field must be a typed owner");
        };
        assert_eq!(
            ty.path.segments.last().expect("field type").ident,
            "DocumentPreedit",
            "{name}: composition state must be the actual shared DocumentPreedit owner"
        );
    }
}

fn ax_composition_end_contract(widget: impl Widget + 'static, label: &str) {
    let mut harness = mounted(widget);
    let _ = composition_caret(&mut harness, (0, 3));
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let editor = arena.get(runtime.root().unwrap()).unwrap();
    let content = editor.accessibility_text().expect("live editor text");
    let text: String = content.runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(
        text, "abcd",
        "RDA-9b: AX runs must expose live provisional text"
    );
    assert_eq!(
        editor.accessibility().unwrap().value.as_deref(),
        Some(text.as_str()),
        "AX value follows the same composition projection"
    );
    let (anchor, focus) = content.selection.unwrap();
    assert_eq!(
        (anchor.run, anchor.character),
        (focus.run, focus.character),
        "composition collapses AX selection"
    );
    assert_eq!(
        focus.character, 3,
        "composition AX caret follows the active END"
    );
    drop(arena);
    dump_evidence(&mut harness, label);
}

#[test]
fn rda9b_rich_doc_ax_exposes_provisional_text_at_active_end() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("", RichStyle::plain());
        ax_composition_end_contract(
            rich_doc_area_shared(SharedRichDocModel::new(model)),
            "9b-rda-composition",
        );
    });
}

#[test]
fn rda9b_code_area_ax_exposes_provisional_text_at_active_end() {
    crate::common::on_main(|| {
        ax_composition_end_contract(code_area(GapBuffer::new()), "9b-code-area-composition");
    });
}

#[test]
fn rda9c_external_rich_doc_edit_ends_runtime_composition_and_supersedes_commit() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("", RichStyle::plain());
        let model = SharedRichDocModel::new(model);
        let mut harness = mounted(rich_doc_area_shared(model.clone()));
        let sink = record_window_protocol(&mut harness);
        let _ = composition_caret(&mut harness, (3, 3));
        let _ = sink.take_events();
        let _ = model
            .borrow_mut()
            .insert_text(openapp_text::DocCaret::start(), "external");
        let _ = harness.tick();
        assert_eq!(
            harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            openapp_platform::ImeState::Idle,
            "RDA-9c: clearing widget preedit must end the runtime/native composition"
        );
        let _ = harness.dispatch_event(&UiEvent::ImeCommit {
            text: "stale".into(),
        });
        let _ = harness.tick();
        assert_eq!(
            model.borrow_untracked().full_text(),
            "external",
            "superseded composition cannot reinsert stale text"
        );
        assert_one_native_reset(&sink);
        dump_evidence(&mut harness, "9c-rda-after-external-edit");
    });
}

#[test]
fn rda9c_code_area_handle_reset_ends_runtime_composition_and_supersedes_commit() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::new());
        let handle = editor.handle();
        let mut harness = mounted(editor);
        let sink = record_window_protocol(&mut harness);
        let _ = composition_caret(&mut harness, (3, 3));
        let _ = sink.take_events();
        handle.set_text("external");
        let _ = harness.tick();
        assert_eq!(
            harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            openapp_platform::ImeState::Idle,
            "RDA-9c: CodeArea reset must end the runtime/native composition"
        );
        let _ = harness.dispatch_event(&UiEvent::ImeCommit {
            text: "stale".into(),
        });
        let _ = harness.tick();
        assert_eq!(
            handle.text().with(str::to_owned),
            "external",
            "superseded composition cannot reinsert stale text"
        );
        assert_one_native_reset(&sink);
        dump_evidence(&mut harness, "9c-code-area-after-external-edit");
    });
}

fn stale_commit_then_fresh_composition(
    harness: &mut HeadlessHarness<WidgetApp>,
    text: impl Fn() -> String,
) {
    // The next native event can arrive before a frame drains queued work.
    let _ = harness.dispatch_event(&UiEvent::ImeCommit {
        text: "stale".into(),
    });
    let _ = harness.tick();
    assert_eq!(text(), "external", "RDA-9c: cancellation must precede a trailing native commit even without an intervening frame");
    let _ = harness.dispatch_event(&UiEvent::ImeComposition {
        preedit: "fresh".into(),
        cursor: None,
    });
    let _ = harness.tick();
    let _ = harness.dispatch_event(&UiEvent::ImeCommit {
        text: "fresh".into(),
    });
    let _ = harness.tick();
    assert_eq!(
        text(),
        "freshexternal",
        "a genuinely new composition must still commit once after cancellation"
    );
    assert_eq!(
        harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
        openapp_platform::ImeState::Idle
    );
}

#[test]
fn rda9c_rich_doc_supersedes_commit_before_frame_and_accepts_new_composition() {
    crate::common::on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let mut harness = mounted(rich_doc_area_shared(model.clone()));
        let _ = composition_caret(&mut harness, (3, 3));
        let _ = model
            .borrow_mut()
            .insert_text(openapp_text::DocCaret::start(), "external");
        stale_commit_then_fresh_composition(&mut harness, || model.borrow_untracked().full_text());
    });
}

#[test]
fn rda9c_code_area_supersedes_commit_before_frame_and_accepts_new_composition() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::new());
        let handle = editor.handle();
        let mut harness = mounted(editor);
        let _ = composition_caret(&mut harness, (3, 3));
        handle.set_text("external");
        stale_commit_then_fresh_composition(&mut harness, || handle.text().with(str::to_owned));
    });
}

#[test]
fn rda9b_object_description_does_not_turn_published_bytes_into_model_offsets() {
    crate::common::on_main(|| {
        let area = super::rda_wave_d_ax_projection::object_area();
        area.handle().set_caret(openapp_text::DocCaret {
            block: 0,
            pos: openapp_text::BytePos(4),
        });
        let mut harness = mounted(area);
        let _ = harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "xy".into(),
            cursor: Some((0, 1)),
        });
        let _ = harness.tick();
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let editor = arena.get(runtime.root().unwrap()).unwrap();
        let content = editor.accessibility_text().unwrap();
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            "Afirst descriptionxyB",
            "preedit follows the object in the actual model projection"
        );
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.character_lengths.len())
                .sum::<usize>(),
            5,
            "description remains one addressable object character after composition splicing"
        );
        let (_, focus) = content.selection.unwrap();
        assert_eq!(
            (focus.run, focus.character),
            (0, 3),
            "composition active end counts model characters, including the object once"
        );
    });
}

#[test]
fn rda9b_combining_preedit_merges_the_prefix_character_in_shared_ax_packing() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::new());
        let handle = editor.handle();
        handle.set_text("aB");
        handle.set_caret(1);
        let mut harness = mounted(editor);
        let _ = harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "\u{301}".into(),
            cursor: Some((0, 2)),
        });
        let _ = harness.tick();
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let editor = arena.get(runtime.root().unwrap()).unwrap();
        let content = editor.accessibility_text().unwrap();
        assert_eq!(content.runs.len(), 1);
        assert_eq!(content.runs[0].text, "a\u{301}B");
        assert_eq!(
            content.runs[0].character_lengths,
            vec![3, 1],
            "pack the composed text, so the combining mark joins the existing base"
        );
        let (_, focus) = content.selection.unwrap();
        assert_eq!(
            focus.character, 1,
            "prefix and preedit cannot be counted independently across a merging grapheme"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "aB",
            "composition stays off-model"
        );
    });
}

fn oversized_preedit_ax_contract(widget: impl Widget + 'static) {
    let mut harness = mounted(widget);
    let prefix = format!("e{}", "\u{301}".repeat(140));
    let preedit = format!("{prefix}Z");
    let _ = harness.dispatch_event(&UiEvent::ImeComposition {
        preedit: preedit.clone(),
        cursor: Some((0, prefix.len())),
    });
    let _ = harness.tick();
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let editor = arena.get(runtime.root().unwrap()).unwrap();
    let content = editor.accessibility_text().unwrap();
    assert_eq!(
        content
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>(),
        preedit,
        "provisional AX text includes the oversized cluster"
    );
    assert_eq!(
        content
            .runs
            .iter()
            .flat_map(|run| run.character_lengths.iter().copied())
            .collect::<Vec<_>>(),
        vec![255, 26, 1],
        "provisional characters use legal shared byte packing"
    );
    let (anchor, focus) = content.selection.unwrap();
    assert_eq!((anchor.run, anchor.character), (focus.run, focus.character));
    assert_eq!(
        (focus.run, focus.character),
        (0, 2),
        "active end follows the two published chunks before Z"
    );
}

#[test]
fn rda9b_rich_doc_oversized_preedit_uses_published_character_packing() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("", RichStyle::plain());
        oversized_preedit_ax_contract(rich_doc_area_shared(SharedRichDocModel::new(model)));
    });
}

#[test]
fn rda9b_code_area_oversized_preedit_uses_published_character_packing() {
    crate::common::on_main(|| {
        oversized_preedit_ax_contract(code_area(GapBuffer::new()));
    });
}

#[test]
fn rda9c_cancellation_stays_with_its_window_when_widget_ids_collide() {
    crate::common::on_main(|| {
        let first = code_area(GapBuffer::new());
        let first_handle = first.handle();
        let mut first = mounted(first);
        let other_window = WindowId::from_raw(std::num::NonZeroU64::new(30001).unwrap());
        let second = code_area(GapBuffer::new());
        let second_handle = second.handle();
        let mut second = mounted_in_window(second, other_window);
        let second_sink = record_window_protocol(&mut second);
        assert_ne!(
            first.app().runtime(WindowId::MAIN).unwrap().root(),
            second.app().runtime(other_window).unwrap().root(),
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        for harness in [&mut first, &mut second] {
            let _ = harness.dispatch_event(&UiEvent::ImeComposition {
                preedit: "kept".into(),
                cursor: None,
            });
            let _ = harness.tick();
        }
        let _ = second_sink.take_events();
        first_handle.set_text("external");
        let _ = second.tick();
        assert!(
            matches!(
                second.app().runtime(other_window).unwrap().ime_state(),
                openapp_platform::ImeState::Composing { .. }
            ),
            "another window cannot drain or cancel this editor's composition"
        );
        let _ = first.tick();
        assert_eq!(
            first.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            openapp_platform::ImeState::Idle
        );
        assert!(matches!(
            second.app().runtime(other_window).unwrap().ime_state(),
            openapp_platform::ImeState::Composing { .. }
        ));
        assert!(
            second_sink
                .events()
                .iter()
                .all(|event| !matches!(event, openapp_widgets_testkit::WindowSinkEvent::ImeReset)),
            "the cancellation reset belongs only to its receiving window"
        );
        let _ = second.dispatch_event(&UiEvent::ImeCommit {
            text: "kept".into(),
        });
        let _ = second.tick();
        assert_eq!(second_handle.text().with(str::to_owned), "kept");
        assert_eq!(first_handle.text().with(str::to_owned), "external");
    });
}

#[test]
fn rda9c_removed_editor_cancellation_cannot_end_the_replacement_composition() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::new());
        let old_handle = editor.handle();
        let mut harness = mounted(editor);
        let _ = composition_caret(&mut harness, (3, 3));
        old_handle.set_text("external");
        let replacement = code_area(GapBuffer::new());
        let replacement_handle = replacement.handle();
        {
            let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let old = runtime.root().unwrap();
            let (new, _) = runtime.insert_dyn_scoped(Box::new(replacement));
            runtime.set_root(new);
            runtime.remove_widget(old);
            runtime.set_focus(Some(new));
        }
        let _ = harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "new".into(),
            cursor: None,
        });
        let _ = harness.tick();
        old_handle.set_text("retained old handle");
        let _ = harness.tick();
        assert!(
            matches!(
                harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                openapp_platform::ImeState::Composing { .. }
            ),
            "queued or retained work for the old mount cannot cancel its replacement"
        );
        let _ = harness.dispatch_event(&UiEvent::ImeCommit { text: "new".into() });
        let _ = harness.tick();
        assert_eq!(replacement_handle.text().with(str::to_owned), "new");
        assert_eq!(old_handle.text().with(str::to_owned), "retained old handle");
    });
}

#[test]
fn rda9c_fresh_composition_before_foreign_notification_survives_its_later_delivery() {
    crate::common::on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let mut harness = mounted(rich_doc_area_shared(model.clone()));
        let sink = record_window_protocol(&mut harness);
        let _ = composition_caret(&mut harness, (3, 3));
        let _ = sink.take_events();
        let _ = model
            .borrow_mut()
            .insert_text(openapp_text::DocCaret::start(), "external");
        let _ = harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "new".into(),
            cursor: None,
        });
        let _ = harness.tick();
        assert!(
            matches!(
                harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                openapp_platform::ImeState::Composing { .. }
            ),
            "the deferred notification describes an older edit, not the new valid composition"
        );
        let _ = harness.dispatch_event(&UiEvent::ImeCommit { text: "new".into() });
        let _ = harness.tick();
        assert_eq!(model.borrow_untracked().full_text(), "newexternal");
        assert_one_native_reset(&sink);
    });
}

#[test]
fn rda9c_legacy_live_cell_without_body_preedit_still_accepts_its_native_commit() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("head", RichStyle::plain());
        model.push_table(1, 1);
        model.push_paragraph("tail", RichStyle::plain());
        let model = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut harness = mounted(area);
        let point = {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let grids = arena
                .get(runtime.root().unwrap())
                .unwrap()
                .accessibility_grids();
            let [x, y, width, height] = grids[0].1.rows[0].cells.items[0]
                .rect
                .expect("real laid-out empty cell");
            openapp_geo::Point::new(x + width * 0.5, y + height * 0.5)
        };
        let mut down = openapp_platform::input_recipe::MouseDown::new(point);
        down.click_count = 2;
        let _ = harness.dispatch_event(&down.build());
        let _ =
            harness.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        for _ in 0..2 {
            let _ = harness.tick();
        }
        assert_eq!(
            handle.active_cell(),
            Some((
                handle.block_id_for_test(1),
                openapp_model::CellAddr { row: 0, col: 0 }
            ))
        );
        {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let text = arena
                .get(runtime.root().unwrap())
                .unwrap()
                .accessibility_text()
                .unwrap();
            assert_eq!(
                text.runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
                "",
                "precondition: the empty cell is the live TEXT target, not body or CELL mode"
            );
        }
        let _ = harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ok".into(),
            cursor: None,
        });
        let _ = harness.tick();
        assert!(matches!(harness.app().runtime(WindowId::MAIN).unwrap().ime_state(), openapp_platform::ImeState::Composing { .. }),
        "absence of the legacy body preedit holder cannot cancel a valid live-cell native composition");
        let _ = harness.dispatch_event(&UiEvent::ImeCommit { text: "ok".into() });
        let _ = harness.tick();
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "ok"
        );
    });
}

fn at_selection_settles_the_published_composition(
    widget: impl Widget + 'static,
    text: impl Fn() -> String,
    label: &str,
) {
    let mut harness = mounted(widget);
    let sink = record_window_protocol(&mut harness);
    let _ = harness.dispatch_event(&UiEvent::ImeComposition {
        preedit: "xy".into(),
        cursor: Some((0, 2)),
    });
    let _ = harness.tick();
    assert_eq!(
        text(),
        "AB",
        "precondition: document preedit is still provisional and off-model"
    );
    {
        let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        assert!(matches!(
            runtime.ime_state(),
            openapp_platform::ImeState::Composing { .. }
        ));
        let root = runtime.root().unwrap();
        let content = runtime
            .arena()
            .get(root)
            .unwrap()
            .accessibility_text()
            .unwrap();
        assert_eq!(
            content.runs.len(),
            1,
            "precondition: the requested positions are in one stable published run"
        );
        assert_eq!(content.runs[0].text, "xyAB");
        assert_eq!(content.runs[0].character_lengths, [1, 1, 1, 1]);
        assert_eq!(
            content.selection.unwrap().1.character,
            2,
            "precondition: the composition's active END is published"
        );
        crate::common::queue_ax_selection(
            runtime,
            root,
            openapp_a11y::AxTextPosition::new(0, 3),
            openapp_a11y::AxTextPosition::new(0, 4),
        );
    }
    for _ in 0..2 {
        let _ = harness.tick();
    }
    assert_eq!(harness.app().runtime(WindowId::MAIN).unwrap().ime_state(), openapp_platform::ImeState::Idle,
        "AT selection is an edit boundary: settle the current published composition before moving its target");
    assert_eq!(text(), "xyAB", "the existing implicit-commit convention inserts provisional text before the selection action");
    assert_one_native_reset(&sink);
    {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let content = runtime
            .arena()
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap();
        let (anchor, focus) = content.selection.unwrap();
        assert_eq!(
            (anchor.run, anchor.character, focus.run, focus.character),
            (0, 3, 0, 4),
            "the AT selected B in the stream it actually read"
        );
    }
    let _ = harness.dispatch_event(&UiEvent::ImeCommit { text: "xy".into() });
    let _ = harness.tick();
    assert_eq!(text(), "xyAB", "the superseded platform commit cannot insert the composition twice or replace the AT selection");
    assert_one_native_reset(&sink);
    let _ = harness
        .dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Q".into() }.build());
    let _ = harness.tick();
    assert_eq!(
        text(),
        "xyAQ",
        "the next ordinary edit replaces exactly the B selected through the real AT funnel"
    );
    dump_evidence(&mut harness, label);
}

#[test]
fn rda9_rich_doc_at_selection_settles_the_published_preedit_before_retargeting() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("AB", RichStyle::plain());
        let model = SharedRichDocModel::new(model);
        let read = model.clone();
        at_selection_settles_the_published_composition(
            rich_doc_area_shared(model),
            move || read.borrow_untracked().full_text(),
            "9-rich-doc-at-selection-composition-boundary",
        );
    });
}

#[test]
fn rda9_code_area_at_selection_settles_the_published_preedit_before_retargeting() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::from("AB"));
        let handle = editor.handle();
        at_selection_settles_the_published_composition(
            editor,
            move || handle.text().with(str::to_owned),
            "9-code-area-at-selection-composition-boundary",
        );
    });
}

fn at_reprojection_case(
    widget: impl Widget + 'static,
    preedit: &str,
    expected: [&str; 3],
    display: &str,
    select: impl FnOnce(
        &openapp_a11y::AxTextContent,
    ) -> (openapp_a11y::AxTextPosition, openapp_a11y::AxTextPosition),
    text: impl Fn() -> String,
    label: &str,
) -> (
    openapp_a11y::AxTextPosition,
    openapp_a11y::AxTextPosition,
    openapp_a11y::AxTextContent,
) {
    let mut harness = mounted(widget);
    let baseline = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        runtime
            .arena()
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .expect("native committed baseline")
    };
    let sink = record_window_protocol(&mut harness);
    let _ = harness.dispatch_event(&UiEvent::ImeComposition {
        preedit: preedit.into(),
        cursor: None,
    });
    let _ = harness.tick();
    assert_eq!(
        text(),
        expected[0],
        "precondition: the real document preedit remains off-model"
    );
    let before_focus = {
        let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let root = runtime.root().unwrap();
        let content = runtime
            .arena()
            .get(root)
            .unwrap()
            .accessibility_text()
            .unwrap();
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            display
        );
        let (anchor, focus) = select(&content);
        assert!(anchor.character <= content.runs[anchor.run].character_lengths.len());
        assert!(focus.character <= content.runs[focus.run].character_lengths.len());
        crate::common::queue_ax_selection(runtime, root, anchor, focus);
        focus
    };
    for _ in 0..2 {
        let _ = harness.tick();
    }
    assert_eq!(
        harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
        openapp_platform::ImeState::Idle
    );
    assert_eq!(
        text(),
        expected[1],
        "settlement uses the existing committed model path"
    );
    assert_one_native_reset(&sink);
    let after_focus = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let content = runtime
            .arena()
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap();
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            display,
            "the display stream is equivalent even when its run boundaries change"
        );
        content.selection.unwrap().1
    };
    let _ = harness.dispatch_event(&UiEvent::ImeCommit {
        text: preedit.into(),
    });
    let _ = harness.tick();
    assert_eq!(
        text(),
        expected[1],
        "the trailing native commit is superseded without replacing the AT target"
    );
    assert_one_native_reset(&sink);
    let _ = harness
        .dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Q".into() }.build());
    let _ = harness.tick();
    assert_eq!(
        text(),
        expected[2],
        "the next edit replaces exactly the target selected in the provisional published stream"
    );
    dump_evidence(&mut harness, label);
    (before_focus, after_focus, baseline)
}

fn oversized_at_case(widget: impl Widget + 'static, text: impl Fn() -> String, label: &str) {
    let prefix = format!("e{}", "\u{301}".repeat(140));
    let committed = format!("{prefix}AB");
    let replaced = format!("{prefix}AQ");
    at_reprojection_case(
        widget,
        &prefix,
        ["AB", &committed, &replaced],
        &committed,
        |content| {
            assert_eq!(content.runs.len(), 1);
            assert_eq!(
                content.runs[0].character_lengths,
                [255, 26, 1, 1],
                "precondition: actual oversized AX pieces precede A and B"
            );
            (
                openapp_a11y::AxTextPosition::new(0, 3),
                openapp_a11y::AxTextPosition::new(0, 4),
            )
        },
        text,
        label,
    );
}

#[test]
fn rda9_rich_doc_at_settlement_preserves_oversized_published_piece_positions() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("AB", RichStyle::plain());
        let model = SharedRichDocModel::new(model);
        let read = model.clone();
        oversized_at_case(
            rich_doc_area_shared(model),
            move || read.borrow_untracked().full_text(),
            "9-rich-doc-at-oversized-projection",
        );
    });
}

#[test]
fn rda9_code_area_at_settlement_preserves_oversized_published_piece_positions() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::from("AB"));
        let handle = editor.handle();
        oversized_at_case(
            editor,
            move || handle.text().with(str::to_owned),
            "9-code-area-at-oversized-projection",
        );
    });
}

#[test]
fn rda9_rich_doc_at_settlement_preserves_inline_object_display_bytes() {
    crate::common::on_main(|| {
        let area = super::rda_wave_d_ax_projection::object_area();
        let model = area.model_rc_for_test();
        area.handle().set_caret(openapp_text::DocCaret::start());
        at_reprojection_case(
            area,
            "xy",
            ["A\u{fffc}B", "xyA\u{fffc}B", "xyA\u{fffc}Q"],
            "xyAfirst descriptionB",
            |content| {
                assert_eq!(content.runs.len(), 1);
                assert_eq!(
                    content.runs[0].character_lengths,
                    [1, 1, 1, 17, 1],
                    "the display label is seventeen bytes but exactly one published character"
                );
                (
                    openapp_a11y::AxTextPosition::new(0, 4),
                    openapp_a11y::AxTextPosition::new(0, 5),
                )
            },
            move || model.borrow_untracked().full_text(),
            "9-rich-doc-at-object-display-projection",
        );
    });
}

#[test]
fn rda9_rich_doc_at_settlement_remaps_a_target_after_real_soft_wrap_changes() {
    crate::common::on_main(|| {
        let body = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron TARGET suffix";
        let prefix = "MMMMMMMM ".repeat(20);
        let committed = format!("{prefix}{body}");
        let replaced = format!("{prefix}{}", body.replace("TARGET", "Q"));
        let mut model = RichDocModel::new();
        model.push_paragraph(body, RichStyle::plain());
        let model = SharedRichDocModel::new(model);
        let read = model.clone();
        let (before, after, baseline) = at_reprojection_case(
            rich_doc_area_shared(model),
            &prefix,
            [body, &committed, &replaced],
            &committed,
            |content| {
                assert!(
                    content.runs.len() > 1,
                    "precondition: the actual original paragraph has wrapped rows"
                );
                let (run, target) = content
                    .runs
                    .iter()
                    .enumerate()
                    .find(|(_, run)| run.text.contains("TARGET"))
                    .expect("unique target lies wholly in an actual published run");
                assert!(
                    run > 0,
                    "precondition: target follows the provisional insertion's run"
                );
                assert!(target.character_lengths.iter().all(|&length| length == 1));
                let character = target.text.find("TARGET").unwrap();
                (
                    openapp_a11y::AxTextPosition::new(run, character),
                    openapp_a11y::AxTextPosition::new(run, character + 6),
                )
            },
            move || read.borrow_untracked().full_text(),
            "9-rich-doc-at-changed-wrap-projection",
        );
        let baseline_target = baseline
            .runs
            .iter()
            .position(|run| run.text.contains("TARGET"))
            .expect("the original target lies wholly in a native baseline run");
        assert_ne!(baseline_target,before.run,"non-vacuity: the provisional prefix actually moves TARGET into a different native row/run");
        assert_eq!(before,after,"settlement retains the same native shaping and selected endpoint already published for provisional input");
    });
}

#[test]
fn rda9_code_area_at_settlement_remaps_a_target_after_real_bidi_run_changes() {
    crate::common::on_main(|| {
        let editor = code_area(GapBuffer::from("AB حفظ C"));
        let handle = editor.handle();
        let (before, after, _) = at_reprojection_case(
            editor,
            "ن",
            ["AB حفظ C", "نAB حفظ C", "نAQ حفظ C"],
            "نAB حفظ C",
            |content| {
                assert_eq!(content.runs[0].text, "نAB ");
                assert_eq!(content.runs[0].character_lengths, [2, 1, 1, 1]);
                (
                    openapp_a11y::AxTextPosition::new(0, 2),
                    openapp_a11y::AxTextPosition::new(0, 3),
                )
            },
            move || handle.text().with(str::to_owned),
            "9-code-area-at-changed-bidi-projection",
        );
        assert_ne!(
            before.run, after.run,
            "non-vacuity: settlement actually changes the target's bidi run"
        );
    });
}

#[test]
fn rda9_rich_doc_at_settlement_retains_the_upstream_bidi_run_end() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("Save حفظ", RichStyle::plain());
        let model = SharedRichDocModel::new(model);
        let read = model.clone();
        let (_, after, _) = at_reprojection_case(
            rich_doc_area_shared(model),
            "xy",
            ["Save حفظ", "xySave حفظ", "xySave Qحفظ"],
            "xySave حفظ",
            |content| {
                assert_eq!(content.runs[0].text, "xySave ");
                assert_eq!(content.runs[1].text, "حفظ");
                let at = openapp_a11y::AxTextPosition::new(0, 7);
                (at, at)
            },
            move || read.borrow_untracked().full_text(),
            "9-rich-doc-at-upstream-projection",
        );
        assert_eq!(
            (after.run, after.character),
            (0, 7),
            "the same upstream place survives settlement"
        );
    });
}
