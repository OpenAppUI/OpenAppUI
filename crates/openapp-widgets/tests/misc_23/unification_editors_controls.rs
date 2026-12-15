//! Behavioral regressions for the editors/controls audit; no native shaping required.
use openapp_signals::{Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_text::{CaretPos, FindOptions, Findable, RichDocModel, SharedRichDocModel};
use openapp_widgets::FontPicker;

#[test]
fn obsolete_font_sources_cannot_overwrite_replacements() {
    on_main(|| {
        for replacement in 0..3 {
            let old = Signal::new(vec!["Old".to_owned()]);
            let new = Signal::new(vec!["Current".to_owned()]);
            let picker = FontPicker::new(Signal::new(String::new())).families(old.clone());
            let effects = SignalRuntime::effect_count();
            let picker = match replacement {
                0 => picker.families(vec!["Current".to_owned()]),
                1 => picker.families(new.clone()),
                _ => picker.families_lazy(|| vec!["Current".to_owned()]),
            };
            assert_eq!(
                SignalRuntime::effect_count(),
                effects - usize::from(replacement != 1)
            );
            let options = picker.options_signal();
            old.set(vec!["Obsolete".to_owned()]);
            SignalRuntime::flush();
            assert_eq!(options.peek(), vec!["Current".to_owned()]);
            if replacement == 1 {
                new.set(vec!["Updated".to_owned()]);
                SignalRuntime::flush();
                assert_eq!(options.peek(), vec!["Updated".to_owned()]);
            }
        }
    });
}

#[test]
fn document_storage_refuses_nested_writers_before_acceptance() {
    on_main(|| {
        let doc = SharedRichDocModel::new(RichDocModel::new());
        let peer = doc.external_handle();
        doc.edit_storage(|draft| {
            assert!(peer.try_borrow_mut().is_err());
            draft.insert_text(openapp_text::DocCaret::start(), "outer");
        });
        assert_eq!(doc.borrow_untracked().full_text(), "outer");
    });
}

#[test]
fn all_search_options_compose_on_unicode_text_at_nonzero_offsets() {
    on_main(|| {
        let text = openapp_widgets::text("前 Über über Überschall");
        for regex in [false, true] {
            for case_sensitive in [false, true] {
                for whole_word in [false, true] {
                    let opts = FindOptions::default()
                        .with_regex(regex)
                        .with_case_sensitive(case_sensitive)
                        .with_whole_word(whole_word);
                    let expected = if case_sensitive {
                        std::iter::once(10..15).collect::<Vec<_>>()
                    } else if whole_word {
                        vec![4..9, 10..15]
                    } else {
                        vec![4..9, 10..15, 16..21]
                    };
                    let ranges: Vec<_> = text
                        .find("über", opts)
                        .into_iter()
                        .map(|m| m.byte_range().unwrap())
                        .collect();
                    assert_eq!(ranges, expected, "{opts:?}");
                }
            }
        }
    });
}

#[test]
fn find_replace_then_runtime_undo_restores_text_and_multibyte_caret() {
    on_main(|| {
        use openapp_platform::{Key, Modifiers, WindowId};
        use openapp_widget::{Runtime, Widget, WidgetHandle};
        use openapp_widgets::*;
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! editor {
            ($builder:expr) => {{
                let mut rt = Runtime::new(WindowId::MAIN);
                let builder = rt.scope_run(|| $builder);
                let handle = builder.handle();
                let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id);
                let caret = handle.caret().expect("mount installs caret");
                caret.set_position(CaretPos(5));
                let text = handle.text_signal();
                {
                    let arena = rt.arena();
                    let editor = arena.get(id).unwrap().as_findable().unwrap();
                    let matches = editor.find("über", FindOptions::default());
                    assert!(editor.replace(matches[0].clone(), "été"));
                }
                assert_eq!(text.peek().with(str::to_owned), "前 été fin");
                rt.focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(id));
                rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character("z".to_owned()),
                        modifiers: Modifiers::ACCELERATOR
                            | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(text.peek().with(str::to_owned), "前 über fin");
                assert_eq!(caret.peek_position(), CaretPos(5));
            }};
        }
        editor!(text_field(openapp_text::EditHistory::new(
            openapp_text::GapBuffer::from("前 über fin".to_owned())
        )));
        editor!(text_area(openapp_text::EditHistory::new(
            openapp_text::GapBuffer::from("前 über fin".to_owned())
        )));
        editor!(rich_text_field(openapp_text::StyledString::with_text(
            "前 über fin",
            openapp_text::RichStyle::plain()
        )));
        editor!(rich_text_area(openapp_text::StyledString::with_text(
            "前 über fin",
            openapp_text::RichStyle::plain()
        )));
    });
}

#[test]
fn dropdown_keyboard_selection_skips_disabled_options_through_mounted_popup() {
    on_main(|| {
        use openapp_platform::{Key, Modifiers, WindowId};
        use openapp_widget::{Runtime, Widget, WidgetHandle};
        let selected = Signal::new(0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let dropdown = rt.scope_run(|| {
            openapp_widgets::Dropdown::new(selected.clone())
                .options(vec![
                    (0, "Zero".into()),
                    (1, "Disabled".into()),
                    (2, "Two".into()),
                ])
                .row_enabled(|value| *value != 1)
        });
        let id = rt.insert_dyn_scoped(Box::new(dropdown)).0;
        rt.set_root(id);
        let size = openapp_geo::Size {
            width: 220.0,
            height: 260.0,
        };
        rt.layout(size);
        rt.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
        let key = |key| {
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        };
        rt.dispatch_event(&key(Key::Space));
        rt.layout(size);
        assert_eq!(rt.popup_stack_depth(), 1);
        rt.dispatch_event(&key(Key::ArrowDown));
        rt.dispatch_event(&key(Key::Enter));
        rt.layout(size);
        assert_eq!(selected.peek(), 2);
        assert_eq!(rt.popup_stack_depth(), 0);
    });
}

#[test]
fn unwinding_storage_callback_discards_draft_and_releases_document() {
    on_main(|| {
        let doc = SharedRichDocModel::new(RichDocModel::new());
        let before = doc.revision();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            doc.edit_storage(|draft| {
                draft.insert_text(openapp_text::DocCaret::start(), "discard");
                panic!("discard opaque draft");
            });
        }));
        assert!(result.is_err());
        assert_eq!(doc.revision(), before);
        assert_eq!(doc.borrow_untracked().full_text(), "");
        doc.borrow_mut()
            .insert_text(openapp_text::DocCaret::start(), "later");
        assert_eq!(doc.borrow_untracked().full_text(), "later");
    });
}

#[test]
fn regex_and_literal_share_word_boundaries_case_folds_and_empty_match_policy() {
    on_main(|| {
        for regex in [false, true] {
            let opts = FindOptions::default()
                .with_regex(regex)
                .with_whole_word(true);
            for (text, query, expected) in [
                (
                    "前 xabcx abc",
                    "abc",
                    std::iter::once(10..13).collect::<Vec<_>>(),
                ),
                (
                    "前 café caf",
                    "caf",
                    std::iter::once(10..13).collect::<Vec<_>>(),
                ),
                (
                    "前 cafe\u{301} cafe",
                    "cafe",
                    std::iter::once(11..15).collect::<Vec<_>>(),
                ),
                ("前 Σ σ ς", "σ", vec![4..6, 7..9, 10..12]),
                ("前 STRAẞE Straße", "straße", vec![4..12, 13..20]),
            ] {
                let widget = openapp_widgets::text(text);
                let hits: Vec<_> = widget
                    .find(query, opts)
                    .into_iter()
                    .map(|m| m.byte_range().unwrap())
                    .collect();
                assert_eq!(hits, expected, "{text:?}, regex={regex}");
            }
        }
        let widget = openapp_widgets::text("前 a.c abc");
        assert_eq!(widget.find("a.c", FindOptions::default()).len(), 1);
        assert_eq!(
            widget
                .find("a.c", FindOptions::default().with_regex(true))
                .len(),
            2
        );
        for query in ["", "a(", "^", "$", "\\b", "(?:)"] {
            assert!(widget
                .find(query, FindOptions::default().with_regex(true))
                .is_empty());
        }
    });
}

#[test]
fn find_replacement_obeys_single_line_and_grapheme_limits_in_every_editor() {
    on_main(|| {
        use openapp_text::{EditHistory, GapBuffer, RichStyle, StyledString};
        use openapp_widgets::*;
        macro_rules! check {
            ($builder:expr, $replacement:expr, $expected:expr) => {{
                let editor = $builder.max_length(4).build();
                let hit = editor.find("x", FindOptions::default()).remove(0);
                assert!(editor.replace(hit, $replacement));
                assert!(
                    editor
                        .find($expected, FindOptions::default().with_case_sensitive(true))
                        .len()
                        == 1
                );
                assert!(editor.find("abcdef", FindOptions::default()).is_empty());
            }};
        }
        check!(
            text_field(EditHistory::new(GapBuffer::from("AxZ".to_owned()))),
            "a\r\nbcdef",
            "AabZ"
        );
        check!(
            rich_text_field(StyledString::with_text("AxZ", RichStyle::plain())),
            "a\r\nbcdef",
            "AabZ"
        );
        check!(
            text_area(EditHistory::new(GapBuffer::from("AxZ".to_owned()))),
            "a\nbcdef",
            "Aa\nZ"
        );
        check!(
            rich_text_area(StyledString::with_text("AxZ", RichStyle::plain())),
            "a\nbcdef",
            "Aa\nZ"
        );
        check!(
            text_field(EditHistory::new(GapBuffer::from("AxZ".to_owned()))),
            "👩‍💻e\u{301}more",
            "A👩‍💻e\u{301}Z"
        );
    });
}

#[test]
fn styled_replace_all_retains_one_snapshot_through_nested_transactions_and_redo() {
    use openapp_text::{BytePos, RichStyle, StyledString, TextModel, UndoableTextModel};
    let original = "a".repeat(1000);
    let mut model = StyledString::with_text(&original, RichStyle::plain());
    model.begin_transaction();
    for at in 0..1000 {
        if at == 100 {
            model.begin_transaction();
        }
        model
            .replace_recording_caret(BytePos(at)..BytePos(at + 1), "b", CaretPos(at))
            .unwrap();
        assert_eq!(
            model.undo_depth(),
            1,
            "intermediate document snapshots must not accumulate"
        );
        if at == 900 {
            model.commit_transaction();
        }
    }
    model.commit_transaction();
    assert_eq!(model.undo(), Some(CaretPos(0)));
    assert_eq!(model.text_slice(BytePos(0)..model.len()), original);
    assert_eq!(model.redo(), Some(CaretPos(1000)));
    assert_eq!(model.text_slice(BytePos(0)..model.len()), "b".repeat(1000));
}

#[test]
fn sheet_paste_requires_read_content_and_reports_adapter_refusal_without_mutation() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
            use openapp_widgets::{PasteOutcome, SheetView};
            use std::{cell::Cell, rc::Rc};
            let addr = CellAddr::new(0, 0);
            let model = Rc::new(SparseGridModel::new());
            model.set_cell(addr, CellContent::Value(CellValue::Text("KEEP".into())));
            let calls = Rc::new(Cell::new(0));
            let called = calls.clone();
            let sheet = SheetView::from_shared_model(model.clone()).paste_content(move |_, _| {
                called.set(called.get() + 1);
                None
            });
            assert!(matches!(sheet.paste_at(addr), PasteOutcome::Rejected(_)));
            assert_eq!(calls.get(), 0);
            openapp_platform::Clipboard::set_text("present").unwrap();
            assert!(matches!(sheet.paste_at(addr), PasteOutcome::Rejected(_)));
            assert_eq!(calls.get(), 1);
            assert_eq!(
                model.cell(addr),
                Some(CellContent::Value(CellValue::Text("KEEP".into())))
            );
        });
    });
}
