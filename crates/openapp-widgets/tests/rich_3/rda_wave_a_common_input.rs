//! S4 existing native input channels, prepared before their shared story route.
use super::rda_wave_a_story_session::{cell_text, mounted_cell_with_seed};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers, UiEvent, WindowId};
use openapp_text::RichStyle;
use openapp_widgets::RichDocArea;

fn accelerator() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}

#[test]
fn shift_arrow_selects_cell_bytes_through_the_common_key_route() {
    let (mut h, model, handle, root) =
        mounted_cell_with_seed(Some(("abcd", RichStyle::plain())), "");
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::End,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::ArrowLeft,
            modifiers: Modifiers::SHIFT,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
    let selected = {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .unwrap();
        area.cell_text_selection_for_test()
    };
    assert_eq!(
        selected,
        Some((4, 3)),
        "Shift+Left keeps byte four as its fixed anchor and moves the active end to byte three"
    );
    {
        let h = &mut h;
        let text: &str = "X";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    assert_eq!(cell_text(&model), "abcX");
    assert!(handle.active_cell().is_some());
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}

#[test]
fn keyboard_copy_exports_the_selected_cell_story() {
    with_mock_backend(|| {
        let (mut h, model, handle, _) =
            mounted_cell_with_seed(Some(("cell text", RichStyle::plain())), "");
        Clipboard::set_text("sentinel").unwrap();
        handle.select_all();
        h.tick_until_idle();
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("c".into()),
                modifiers: accelerator(),
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            Clipboard::get_text().as_deref(),
            Some("cell text"),
            "the native copy shortcut addresses the cell selection"
        );
        assert_eq!(cell_text(&model), "cell text");
    });
}

#[test]
fn handle_copy_uses_the_same_cell_selection_contract() {
    with_mock_backend(|| {
        let (mut h, _model, handle, _) =
            mounted_cell_with_seed(Some(("cell text", RichStyle::plain())), "");
        Clipboard::set_text("sentinel").unwrap();
        handle.select_all();
        h.tick_until_idle();
        assert!(
            handle.copy(),
            "the shared clipboard carrier accepts an active cell text selection"
        );
        assert_eq!(Clipboard::get_text().as_deref(), Some("cell text"));
    });
}

#[test]
fn cell_cut_and_multiline_paste_keep_one_native_history() {
    with_mock_backend(|| {
        let (mut h, model, handle, _) =
            mounted_cell_with_seed(Some(("before", RichStyle::plain())), "");
        handle.select_all();
        h.tick_until_idle();
        assert!(handle.cut(), "Cut addresses the live text story");
        h.tick_until_idle();
        assert_eq!(cell_text(&model), "");
        assert_eq!(Clipboard::get_text().as_deref(), Some("before"));
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(cell_text(&model), "before");
        handle.select_all();
        Clipboard::set_text("left\nright").unwrap();
        assert!(handle.paste());
        h.tick_until_idle();
        assert_eq!(cell_text(&model), "left\nright");
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(cell_text(&model), "before");
        assert!(handle.active_cell().is_some());
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "unrelated body"
        );
    });
}

#[test]
fn live_cell_preedit_is_off_model_and_shared_with_the_native_text_surface() {
    let (mut h, model, handle, root) = mounted_cell_with_seed(Some(("ab", RichStyle::plain())), "");
    let before = model.borrow_untracked().version();
    h.dispatch_event(&UiEvent::ImeComposition {
        preedit: "éx".into(),
        cursor: Some((0, 2)),
    });
    h.tick_until_idle();
    assert_eq!(cell_text(&model), "ab", "composition remains provisional");
    assert_eq!(model.borrow_untracked().version(), before);
    let content = {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        arena
            .get(root)
            .unwrap()
            .accessibility_text()
            .expect("native live-cell text surface")
    };
    let text: String = content.runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(
        text, "abéx",
        "cell preedit uses the same provisional text projection as body preedit"
    );
    let (anchor, focus) = content.selection.unwrap();
    assert_eq!(
        (anchor.run, anchor.character, focus.run, focus.character),
        (0, 3, 0, 3),
        "the active composition END seats the native caret"
    );
    h.dispatch_event(&UiEvent::ImeCommit { text: "Q".into() });
    h.tick_until_idle();
    assert_eq!(cell_text(&model), "abQ");
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(cell_text(&model), "ab");
    assert!(handle.active_cell().is_some());
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}

#[test]
fn leaving_a_composing_cell_supersedes_the_native_commit() {
    for exit in 0..3 {
        let (mut h, model, handle, root) =
            mounted_cell_with_seed(Some(("ab", RichStyle::plain())), "");
        let sink = std::rc::Rc::new(openapp_widgets_testkit::RecordingWindowSink::default());
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .bind_window_sink(sink.clone());
        let version = model.borrow_untracked().version();
        let parked = handle.caret();
        let history_len = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap()
                .undo_len_for_test()
        };
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "marked".into(),
            cursor: Some((0, 6)),
        });
        h.tick_until_idle();
        assert!(matches!(
            h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            openapp_platform::ImeState::Composing { .. }
        ));
        {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let content = arena.get(root).unwrap().accessibility_text().unwrap();
            assert_eq!(
                content
                    .runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
                "abmarked"
            );
        }
        assert_eq!(model.borrow_untracked().version(), version);
        sink.take_events();
        match exit {
            0 => {
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            }
            1 => {
                assert!(handle.commit_cell_edit());
            }
            _ => {
                h.click_at(openapp_geo::Point::new(2.0, 12.0));
            }
        }
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, &format!("rda-cell-exit-{exit}")).unwrap();
        {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            assert!(
                area.editing_cell_for_test().peek().is_none(),
                "the tested exit actually leaves cell TEXT mode"
            );
            assert_eq!(
                area.cell_text_selection_for_test(),
                None,
                "every exit clears the TEXT anchor"
            );
            assert_eq!(
                area.undo_len_for_test(),
                history_len + usize::from(exit == 2),
                "exit {exit}: pointer commit records one edit; cancellation records none"
            );
        }
        let expected = if exit == 2 { "abmarked" } else { "ab" };
        assert_eq!(
            cell_text(&model),
            expected,
            "exit {exit}: native click commits before the shared teardown"
        );
        let settled_version = model.borrow_untracked().version();
        assert_eq!(
            settled_version > version,
            exit == 2,
            "only the committed pointer edit changes the model"
        );
        assert_eq!(
            handle.caret(),
            parked,
            "all exits restore the same parked body insertion point"
        );
        assert_eq!(
            handle.selection(),
            None,
            "all exits collapse the one TEXT selection"
        );
        // Escape intentionally retains the orthogonal CELL interaction target;
        // pointer/Handle dismissal leaves it. The TEXT session is equal above.
        assert_eq!(
            handle.active_cell(),
            (exit == 0).then_some((
                handle.block_id_for_test(1),
                openapp_model::CellAddr::new(0, 0)
            ))
        );
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            openapp_platform::ImeState::Idle
        );
        h.dispatch_event(&UiEvent::ImeCommit {
            text: "stale".into(),
        });
        h.tick_until_idle();
        assert_eq!(
            cell_text(&model),
            expected,
            "a superseded native commit must not duplicate or redirect text"
        );
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "unrelated body"
        );
        assert_eq!(model.borrow_untracked().version(), settled_version);
        assert_eq!(
            sink.events()
                .iter()
                .filter(|event| matches!(event, openapp_widgets_testkit::WindowSinkEvent::ImeReset))
                .count(),
            1
        );
        if exit == 2 {
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".into()),
                    modifiers: accelerator(),
                    repeat: false,
                }
                .build(),
            );
            h.tick_until_idle();
            openapp_widgets_testkit::dump(&mut h, "rda-cell-exit-pointer-undo").unwrap();
            assert_eq!(
                cell_text(&model),
                "ab",
                "one native Undo reverses the committed composition"
            );
            assert_eq!(
                handle.active_cell(),
                Some((
                    handle.block_id_for_test(1),
                    openapp_model::CellAddr::new(0, 0)
                )),
                "Undo restores its original cell session"
            );
            assert!(handle.redo());
            h.tick_until_idle();
            openapp_widgets_testkit::dump(&mut h, "rda-cell-exit-pointer-redo").unwrap();
            assert_eq!(cell_text(&model), "abmarked");
            assert_eq!(
                handle.active_cell(),
                None,
                "Redo restores the body session captured by Undo"
            );
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                model.borrow_untracked().paragraph(0).text().as_str(),
                "unrelated body"
            );
        }
    }
}

// Explicit RDA-1 word motion requirement, prepared before the production route.
// Drive both native modifier maps on every host and retain the shared Undo.
struct WordPlatformReset;
impl Drop for WordPlatformReset {
    fn drop(&mut self) {
        openapp_widgets::caret_nav_platform_for_test(None);
    }
}

fn native_word_navigation(platform: openapp_geo::Platform, cell: bool) {
    use openapp_geo::{Point, Size};
    use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
    use openapp_widget::{Styled as _, WidgetApp};
    for text in ["alpha beta", "alpha e\u{301}lan"] {
        let (mut h, model, handle, root) = if cell {
            mounted_cell_with_seed(Some((text, RichStyle::plain())), "")
        } else {
            let mut doc = RichDocModel::new();
            doc.insert_text(DocCaret::start(), text);
            let model = SharedRichDocModel::new(doc);
            let area = openapp_widgets::rich_doc_area_shared(model.clone()).font_size(16.0);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 640.0,
                height: 360.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.tick_until_idle();
            h.click_at(Point::new(12.0, 12.0));
            h.tick_until_idle();
            let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
            (h, model, handle, root)
        };
        openapp_widgets::caret_nav_platform_for_test(Some(platform));
        let _reset = WordPlatformReset;
        let word = if platform.accelerator_is_command() {
            Modifiers::ALT
        } else {
            Modifiers::ACCELERATOR | Modifiers::CTRL
        };
        let key =
            |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>, key, modifiers| {
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick_until_idle();
            };
        let selection = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let (a, b) = arena
                .get(root)
                .unwrap()
                .accessibility_text()
                .expect("actual native text publication")
                .selection
                .unwrap();
            assert_eq!((a.run, b.run), (0, 0));
            (a.character, b.character)
        };
        let current = || {
            if cell {
                cell_text(&model)
            } else {
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .as_str()
                    .to_owned()
            }
        };
        key(&mut h, Key::End, Modifiers::NONE);
        assert_eq!(
            selection(&h),
            (10, 10),
            "the real End key seats the active story end"
        );
        key(&mut h, Key::Home, Modifiers::SHIFT);
        assert_eq!(
            selection(&h),
            (10, 0),
            "Shift+Home retains the paragraph-end anchor"
        );
        key(&mut h, Key::Home, Modifiers::NONE);
        assert_eq!(
            selection(&h),
            (0, 0),
            "Home collapses at the current paragraph start"
        );
        key(&mut h, Key::End, Modifiers::SHIFT);
        assert_eq!(
            selection(&h),
            (0, 10),
            "Shift+End selects the same native paragraph"
        );
        key(&mut h, Key::End, Modifiers::NONE);
        let active = handle.active_cell();
        let version = model.borrow_untracked().version();
        key(&mut h, Key::ArrowLeft, word);
        openapp_widgets_testkit::dump(
            &mut h,
            &format!(
                "rda-word-{platform:?}-{}-{}",
                if cell { "cell" } else { "body" },
                if text.is_ascii() {
                    "ascii"
                } else {
                    "combining"
                }
            ),
        )
        .unwrap();
        assert_eq!(
            selection(&h),
            (6, 6),
            "{platform:?}: native word-left lands at the second word, not the paragraph edge"
        );
        key(&mut h, Key::ArrowRight, word);
        assert_eq!(
            selection(&h),
            (10, 10),
            "native word-right traverses the same Unicode word"
        );
        key(&mut h, Key::ArrowLeft, word | Modifiers::SHIFT);
        assert_eq!(
            selection(&h),
            (10, 6),
            "Shift+word preserves the active story anchor"
        );
        assert_eq!(
            model.borrow_untracked().version(),
            version,
            "navigation never edits the model"
        );
        {
            let h = &mut h;
            let text: &str = "X";
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
            );
            h.tick();
        };
        assert_eq!(
            current(),
            "alpha X",
            "typing replaces exactly the selected whole word"
        );
        assert_eq!(handle.active_cell(), active);
        if cell {
            assert_eq!(
                model.borrow_untracked().paragraph(0).text().as_str(),
                "unrelated body"
            );
        }
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(current(), text);
        assert_eq!(
            selection(&h),
            (10, 6),
            "one native Undo restores the word selection"
        );
        assert_eq!(handle.active_cell(), active);
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(current(), "alpha X");
    }
}

#[test]
fn macos_body_word_navigation_uses_option_and_native_history() {
    native_word_navigation(openapp_geo::Platform::MacOs, false);
}
#[test]
fn macos_cell_word_navigation_uses_option_and_native_history() {
    native_word_navigation(openapp_geo::Platform::MacOs, true);
}
#[test]
fn windows_body_word_navigation_uses_control_and_native_history() {
    native_word_navigation(openapp_geo::Platform::Windows, false);
}
#[test]
fn windows_cell_word_navigation_uses_control_and_native_history() {
    native_word_navigation(openapp_geo::Platform::Windows, true);
}
