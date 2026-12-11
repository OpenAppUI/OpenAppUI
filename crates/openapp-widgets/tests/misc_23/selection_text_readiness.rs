//! Canonical text selection, read-only observations, and binding lifecycle contracts.
use openapp_signals::{derived, SignalRuntime, SignalScope};
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, CaretPos, CursorPos};
use openapp_widgets_testkit::on_main;
use openapp_widgets_testkit::EditorProbeExt as _;

#[test]
fn derived_primary_selection_follows_canonical_caret_mutations() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut registry = TextModelRegistryImpl::new();
            let id =
                registry.register(Box::new(openapp_text::GapBuffer::from("abcdef".to_owned())));
            let caret = Caret::new(id);
            let source = caret.clone();
            let selected = derived(move || source.selection());
            assert_eq!(selected.get(), None);
            caret.set_selection(CaretPos(1)..CaretPos(4));
            SignalRuntime::settle_derived();
            assert_eq!(caret.selection(), Some(1..4));
            assert_eq!(
                selected.get(),
                Some(1..4),
                "derived reader must subscribe to canonical selection"
            );
            caret.set_position(CaretPos(2));
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), None);
        });
    });
}

#[test]
fn canonical_cursor_write_cannot_leave_primary_position_observations_stale() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut registry = TextModelRegistryImpl::new();
            let id =
                registry.register(Box::new(openapp_text::GapBuffer::from("abcdef".to_owned())));
            let caret = Caret::new(id);
            // Mutate through the semantic canonical state API.
            caret.set_selection(CaretPos(1)..CaretPos(4));
            SignalRuntime::settle_derived();
            assert_eq!(caret.selection(), Some(1..4));
            assert_eq!(caret.position_signal().get(), CaretPos(4));
            assert_eq!(caret.position_usv_signal().get(), 4);
        });
    });
}

macro_rules! mounted_selection_mirror_gate {
    ($name:ident, $builder:path) => {
        #[test]
        fn $name() {
            on_main(|| {
                openapp_text::install_default_text_model_registry_factory();
                let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
                let (widget, handle) = runtime.scope_run(|| {
                    let value = openapp_signals::Signal::new("abcdef".to_owned());
                    let builder = $builder(value);
                    let handle = builder.handle();
                    (builder.build(), handle)
                });
                let (root, _) = runtime.arena_mut().insert_dyn(Box::new(widget));
                runtime.set_root(root);
                let caret = handle
                    .caret()
                    .expect("mounted editor registers canonical Caret");
                let selection = handle.selection_signal();
                assert_eq!(selection.get(), None);
                caret.set_selection(CaretPos(1)..CaretPos(4));
                SignalRuntime::settle_derived();
                assert_eq!(caret.selection(), Some(1..4));
                assert_eq!(
                    selection.get(),
                    Some(1..4),
                    "observation must not require a widget publish_selection call"
                );
                caret.set_position(CaretPos(2));
                SignalRuntime::settle_derived();
                assert_eq!(selection.get(), None);
            });
        }
    };
}
mounted_selection_mirror_gate!(
    text_field_selection_observation_follows_caret,
    openapp_widgets::text_field_bound
);
mounted_selection_mirror_gate!(
    text_area_selection_observation_follows_caret,
    openapp_widgets::text_area_bound
);
mounted_selection_mirror_gate!(
    rich_text_field_selection_observation_follows_caret,
    openapp_widgets::rich_text_field_bound
);
mounted_selection_mirror_gate!(
    rich_text_area_selection_observation_follows_caret,
    openapp_widgets::rich_text_area_bound
);

#[test]
fn code_area_selection_derived_control_tracks_both_endpoints() {
    on_main(|| {
        let runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        runtime.scope_run(|| {
            let widget =
                openapp_widgets::code_area(openapp_text::GapBuffer::from("abcdef".to_owned()));
            let handle = widget.handle();
            let reader = handle.clone();
            let selected = derived(move || reader.selection());
            assert_eq!(selected.get(), None);
            handle.select(1..4);
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), Some(1..4));
            handle.set_caret(2);
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), None);
        });
    });
}

#[test]
fn rich_doc_area_read_only_selection_control_tracks_both_endpoints() {
    on_main(|| {
        let runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        runtime.scope_run(|| {
            let mut model = openapp_text::RichDocModel::new();
            model.push_paragraph("abcdef", openapp_text::RichStyle::plain());
            let widget =
                openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model));
            let handle = widget.handle();
            let selected = handle.selection_signal();
            let anchor = openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(1),
            };
            let focus = openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(4),
            };
            handle.select(anchor..focus);
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), Some(anchor..focus));
            handle.set_caret(anchor);
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), None);
        });
    });
}

#[test]
fn caret_state_is_coherent_noop_aware_and_multicursor_callbacks_run_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut registry = TextModelRegistryImpl::new();
            let caret = Caret::new(
                registry.register(Box::new(openapp_text::GapBuffer::from("aé🙂z".to_owned()))),
            );
            let position: openapp_signals::ReadSignal<CaretPos> = caret.position_signal();
            let selection = caret.selection_signal();
            let reader = caret.clone();
            let snapshots = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let observed = snapshots.clone();
            let _effect = openapp_signals::guarded_effect(move || {
                observed
                    .borrow_mut()
                    .push((reader.cursors_value(), reader.primary_index_value()));
            });
            SignalRuntime::flush();
            snapshots.borrow_mut().clear();
            caret.set_selection(CaretPos(1)..CaretPos(3));
            caret.add_cursor(0, false);
            SignalRuntime::flush();
            let (cursors, primary) = snapshots.borrow().last().unwrap().clone();
            assert_eq!(cursors[primary], CursorPos::range(1, 3));
            assert_eq!(position.get(), CaretPos(3));
            assert_eq!(selection.get(), Some(1..3)); // USVs, not UTF-8 bytes
            snapshots.borrow_mut().clear();
            caret.set_selection(CaretPos(1)..CaretPos(3));
            SignalRuntime::flush();
            assert!(
                snapshots.borrow().is_empty(),
                "same canonical state must not re-notify"
            );
            let calls = std::cell::Cell::new(0);
            caret.for_each_cursor(|_, cursor| {
                calls.set(calls.get() + 1);
                cursor
            });
            assert_eq!(calls.get(), 2, "primary callback must not be invoked twice");
            SignalRuntime::flush();
            assert!(snapshots.borrow().is_empty());
        });
    });
}

#[test]
fn editor_selection_binding_replacement_detaches_old_caret_dependency() {
    on_main(|| {
        let runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        runtime.scope_run(|| {
            let mut registry = TextModelRegistryImpl::new();
            let old = Caret::new(
                registry.register(Box::new(openapp_text::GapBuffer::from("abcdef".to_owned()))),
            );
            let replacement = Caret::new(
                registry.register(Box::new(openapp_text::GapBuffer::from("abcdef".to_owned()))),
            );
            let builder =
                openapp_widgets::text_field(openapp_text::GapBuffer::from("abcdef".to_owned()));
            let handle = builder.handle();
            let widget = builder.build();
            widget.probe().install_caret(old.clone());
            let selected: openapp_signals::ReadSignal<Option<std::ops::Range<usize>>> =
                handle.selection_signal();
            old.set_selection(CaretPos(0)..CaretPos(2));
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), Some(0..2));
            replacement.set_selection(CaretPos(3)..CaretPos(5));
            widget.probe().install_caret(replacement.clone());
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), Some(3..5));
            old.set_position(CaretPos(0));
            SignalRuntime::settle_derived();
            assert_eq!(
                selected.get(),
                Some(3..5),
                "old binding must no longer publish selection"
            );
            replacement.set_position(CaretPos(4));
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), None);
        });
    });
}

#[test]
fn equal_endpoints_publish_no_selection_but_preserve_shift_anchor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut registry = TextModelRegistryImpl::new();
            let caret = Caret::new(
                registry.register(Box::new(openapp_text::GapBuffer::from("abcdef".to_owned()))),
            );
            let selected = caret.selection_signal();
            caret.set_selection(CaretPos(2)..CaretPos(2));
            SignalRuntime::settle_derived();
            assert_eq!(caret.selection(), None);
            assert_eq!(selected.get(), None);
            assert_eq!(caret.cursors_value()[0].anchor, Some(2));
            caret.extend_selection(CaretPos(4));
            SignalRuntime::settle_derived();
            assert_eq!(selected.get(), Some(2..4));
        });
    });
}

#[test]
fn rich_doc_registered_position_derives_from_programmatic_document_caret() {
    on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let (widget, handle) = runtime.scope_run(|| {
            let mut model = openapp_text::RichDocModel::new();
            model.push_paragraph("aé", openapp_text::RichStyle::plain());
            model.push_paragraph("word", openapp_text::RichStyle::plain());
            let widget =
                openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model));
            let handle = widget.handle();
            (widget, handle)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root);
        let position = runtime.arena().caret_position_signal(root).unwrap();
        handle.set_caret(openapp_text::DocCaret {
            block: 1,
            pos: openapp_text::BytePos(2),
        });
        SignalRuntime::settle_derived();
        // Lane-A closer: the registered observation is the caret's PLACEMENT
        // in USV.
        assert_eq!(
            position.get().usv,
            5,
            "2 USVs (\"aé\") + paragraph join + 2 USVs"
        );
        handle.set_caret(openapp_text::DocCaret {
            block: 0,
            pos: openapp_text::BytePos(1),
        });
        SignalRuntime::settle_derived();
        assert_eq!(position.get().usv, 1);
    });
}

#[test]
fn ime_reads_current_unicode_caret_before_projection_settlement() {
    on_main(|| {
        use openapp_geo::{Point, Size};
        use openapp_platform::{UiEvent, WindowId};
        use openapp_widget::WidgetApp;

        openapp_text::install_default_text_model_registry_factory();
        for compose_first in [false, true] {
            let builder = openapp_widgets::text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("aé🙂z".to_owned()),
            ));
            let handle = builder.handle();
            let field = builder.build();
            let app = WidgetApp::new_once(|| WidgetApp::root(field));
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 400.0,
                    height: 100.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let id = handle.widget_id().unwrap();
            let bounds = harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(widget, _)| *widget == id)
                .unwrap()
                .1;
            let _ = harness.click_at(Point::new(
                bounds.origin.x + 3.0,
                bounds.origin.y + bounds.size.height / 2.0,
            ));
            let caret = handle.caret().unwrap();
            caret.set_position(CaretPos(0));
            harness.tick();
            let cached = caret.position_usv_signal();
            assert_eq!(cached.peek(), 0);
            caret.set_position(CaretPos(2));
            assert_eq!(caret.position_value(), CaretPos(2));
            assert_eq!(
                cached.peek(),
                0,
                "the command must not rely on a settled projection"
            );
            if compose_first {
                let _ = harness.dispatch_event(&UiEvent::ImeComposition {
                    preedit: "X".to_owned(),
                    cursor: Some((1, 1)),
                });
            }
            let _ = harness.dispatch_event(&UiEvent::ImeCommit {
                text: "X".to_owned(),
            });
            harness.tick();
            assert_eq!(
                handle.text(),
                "aéX🙂z",
                "IME must convert the current USV position to bytes; compose_first={compose_first}"
            );
        }
    });
}
