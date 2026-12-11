//! Selection migration readiness: state/dependency oracles, never paint output.
//! These acceptance tests cover shared selection and derived model projections.
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{ReadObserver, SignalRuntime, SignalScope};
use openapp_widget::{EventCtx, InterceptionStack, Runtime, Widget};
use openapp_widgets::SheetView;
use openapp_widgets_testkit::{
    on_main, prepare_widget_geometry, refresh_widget_geometry, MockPainter,
};
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 500.0,
        height: 300.0,
    },
};
fn model() -> SparseGridModel<CellContent> {
    let model = SparseGridModel::new();
    model.set_cell(
        CellAddr::new(0, 0),
        CellContent::Value(CellValue::Text("A1".into())),
    );
    model.set_cell(
        CellAddr::new(1, 0),
        CellContent::Value(CellValue::Text("A2".into())),
    );
    model
}
fn select(view: &SheetView, row: usize) {
    let mut selection = Selection2D::default();
    selection.click(CellAddr::new(row as u32, 0));
    view.set_selection_for_test(selection);
}
fn dispatch(scope: &SignalScope, view: &SheetView, event: UiEvent<openapp_geo::space::Committed>) {
    refresh_widget_geometry(view, BOUNDS);
    let mut stack = InterceptionStack::default();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut stack, &mut focus);
    view.handle(&mut ctx, &event);
    SignalRuntime::settle_derived();
}

fn observe(view: &SheetView) -> ReadObserver {
    let observer = ReadObserver::new();
    let revision = observer.revision();
    observer.track(|| view.selection_signal().get());
    observer.acknowledge(revision);
    observer
}

#[test]
fn programmatic_selection_updates_formula_bar_without_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let view = SheetView::new(model());
            let formula = view.formula_bar_buffer_signal();
            assert_eq!(formula.get(), "A1");
            let observer = observe(&view);
            select(&view, 1);
            SignalRuntime::settle_derived();
            assert!(observer.is_dirty());
            assert_eq!(formula.get(), "A2");
        });
    });
}

#[test]
fn keyboard_selection_updates_formula_bar_without_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(model());
            let _bounds = prepare_widget_geometry(&mut view, BOUNDS);
            let formula = view.formula_bar_buffer_signal();
            assert_eq!(formula.get(), "A1");
            dispatch(&scope, &view, {
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                view.selection_signal().get().active().row,
                1,
                "real keyboard navigation succeeded"
            );
            assert_eq!(formula.get(), "A2");
        });
    });
}

#[test]
fn pointer_selection_invalidates_observer_without_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(model());
            let _bounds = prepare_widget_geometry(&mut view, BOUNDS);
            let observer = observe(&view);
            dispatch(&scope, &view, {
                let __w606_input_0 = openapp_geo::space::Point::new(84.0, 52.0);
                let pos = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(view.selection_signal().get().active().row, 1);
            assert!(
                observer.is_dirty(),
                "a changed selection must notify its tracked reader"
            );
        });
    });
}

#[test]
fn fill_commit_invalidates_selection_observer_without_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(model()).with_fill_handle(true);
            select(&view, 0);
            let _bounds = prepare_widget_geometry(&mut view, BOUNDS);
            let observer = observe(&view);
            let (header_w, header_h) = view.header_bands_for_test();
            let pitch = openapp_widgets_testkit::stock_small_row();

            dispatch(&scope, &view, {
                let __w606_input_0 =
                    openapp_geo::space::Point::new(header_w + 80.0, header_h + pitch);
                let pos = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let target = openapp_geo::space::Point::new(header_w + 40.0, header_h + 2.5 * pitch);
            dispatch(
                &scope,
                &view,
                openapp_platform::input_recipe::MouseMove {
                    pos: target,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            dispatch(
                &scope,
                &view,
                openapp_platform::input_recipe::MouseUp {
                    pos: target,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                view.selection_signal().get().bounding().and_then(|b| b.r1),
                Some(2),
                "real fill expanded the selected range"
            );
            assert_eq!(
                view.model().cell(CellAddr::new(2, 0)),
                Some(CellContent::Value(CellValue::Text("A1".into())))
            );
            assert!(observer.is_dirty());
        });
    });
}

#[test]
fn shared_model_content_change_updates_formula_bar_without_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = model();
            let view = SheetView::new(model);
            let formula = view.formula_bar_buffer_signal();
            assert_eq!(formula.get(), "A1");
            view.model().set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text("updated".into())),
            );
            SignalRuntime::settle_derived();
            assert_eq!(formula.get(), "updated");
        });
    });
}

#[test]
fn mounted_editor_commit_moves_formula_bar_to_next_cell() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (view, formula) = runtime.scope_run(|| {
            let view = SheetView::new(model());
            let formula = view.formula_bar_buffer_signal();
            (view, formula)
        });
        let (host, _) = runtime.insert_dyn_scoped(Box::new(view));
        runtime.set_root(host);
        let tick = |runtime: &mut Runtime, events: &[UiEvent]| {
            runtime.tick(events, BOUNDS.size, &mut MockPainter::new())
        };
        tick(&mut runtime, &[]);
        assert_eq!(formula.get(), "A1");
        tick(
            &mut runtime,
            &[{
                let __w606_input_0 = openapp_geo::space::Point::new(84.0, 32.0);
                let pos = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            }],
        );
        tick(
            &mut runtime,
            &[openapp_platform::input_recipe::TextInput { text: "4".into() }.build()],
        );
        assert_eq!(
            runtime.grid_editor_mount_count(),
            1,
            "shipped editor mounted"
        );
        tick(
            &mut runtime,
            &[{
                let __w606_input_0 = Key::Enter;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            }],
        );
        assert_eq!(
            runtime
                .widget::<SheetView>(host)
                .unwrap()
                .selection_signal()
                .get()
                .active()
                .row,
            1
        );
        assert_eq!(runtime.grid_editor_mount_count(), 0);
        assert_eq!(formula.get(), "A2");
    });
}

#[test]
fn autoscroll_selection_invalidates_observer_without_further_pointer_input() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let view = runtime.scope_run(|| SheetView::new(model()));
        let (host, _) = runtime.insert_dyn_scoped(Box::new(view));
        runtime.set_root(host);
        runtime.layout(BOUNDS.size);
        runtime.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(84.0, 72.0);
            let pos = __w606_input_0;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(84.0, 350.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let (observer, before) = {
            let view = runtime.widget::<SheetView>(host).unwrap();
            (observe(&view), view.selection_signal().get().active().row)
        };
        let start = std::time::Instant::now();
        for step in 1..=6 {
            runtime.advance_intervals_at(start + std::time::Duration::from_millis(16 * step));
            SignalRuntime::flush();
        }
        assert!(
            runtime
                .widget::<SheetView>(host)
                .unwrap()
                .selection_signal()
                .get()
                .active()
                .row
                > before,
            "actual timer-driven autoscroll must advance selection before assessing notification"
        );
        assert!(
            observer.is_dirty(),
            "autoscroll changed selection without another pointer event"
        );
    });
}

#[test]
#[cfg(target_os = "macos")]
fn rich_doc_escape_to_cell_mode_invalidates_grid_selection_reader() {
    on_main(|| {
        use openapp_widget::WidgetApp;
        use openapp_widgets::RichDocArea;
        let mut model = openapp_text::RichDocModel::new();
        model.insert_table_block(openapp_text::DocCaret::start(), 3, 2);
        let model = openapp_text::SharedRichDocModel::new(model);
        let app = WidgetApp::new(move || {
            WidgetApp::root(openapp_widgets::rich_doc_area_shared(model.clone()))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 700.0,
                height: 500.0,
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
        let root = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .root()
            .unwrap();
        let rect = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .widget::<RichDocArea>(root)
            .unwrap()
            .table_cell_rect_for_test(1, 1, 0)
            .expect("actual table cell laid out");
        let owner = harness
            .widget_bounds(root)
            .expect("native editor allocation");
        let point = openapp_geo::space::Point::new(
            owner.origin.x + rect.origin.x + rect.size.width / 2.0,
            owner.origin.y + rect.origin.y + rect.size.height / 2.0,
        );
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = point;
                let pos = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
            );
            harness.tick()
        };
        let observer = ReadObserver::new();
        let revision = observer.revision();
        let text_selection = {
            let area = harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .widget::<RichDocArea>(root)
                .unwrap();
            assert_eq!(
                area.editing_cell_for_test().peek(),
                Some(CellAddr::new(1, 0))
            );
            observer.track(|| area.cell_selection_signal().get());
            area.cell_text_selection_signal()
        };
        let text_observer = ReadObserver::new();
        let served = text_observer.revision();
        text_observer.track(|| text_selection.get());
        text_observer.acknowledge(served);
        let tree = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let run = *tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::MultilineTextInput)
            .expect("RichDocArea AX owner")
            .1
            .children()
            .iter()
            .find(|id| id.0 >= (1_u64 << 62) && id.0 < (1_u64 << 63))
            .expect("live cell text run");
        struct NoopAtBackend;
        impl openapp_widget::AdapterBackendSeal for NoopAtBackend {}
        impl openapp_widget::adapter_handle::AdapterBackend for NoopAtBackend {
            fn update_if_active(&self, _: openapp_widget::AxTreeUpdate) {}
        }
        let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_adapter_handle(openapp_widget::adapter_handle::AdapterHandle::new(
                Box::new(NoopAtBackend),
                router.clone(),
            ));
        let request = || accesskit::ActionRequest {
            action: accesskit::Action::SetTextSelection,
            target_tree: accesskit::TreeId::ROOT,
            target_node: run,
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
        router.at_thread_send(request());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(text_selection.get(), Some((0, 1)));
        assert!(
            text_observer.is_dirty(),
            "cell-buffer AT selection is observable"
        );
        let served = text_observer.revision();
        text_observer.track(|| text_selection.get());
        text_observer.acknowledge(served);
        router.at_thread_send(request());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            !text_observer.is_dirty(),
            "identical AT selection is silent"
        );
        observer.acknowledge(revision);
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Key::Escape;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            harness.tick()
        };
        let area = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .widget::<RichDocArea>(root)
            .unwrap();
        assert!(area
            .cell_selection_for_test()
            .contains(CellAddr { row: 1, col: 0 }));
        assert!(
            observer.is_dirty(),
            "real TEXT-to-CELL transition must notify grid selection readers"
        );
    });
}

#[test]
fn shared_selection_updates_both_mounted_windows_and_formula_projections() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut selected = Selection2D::default();
            selected.click(CellAddr { row: 0, col: 0 });
            let selected = openapp_signals::Signal::new(selected);
            let mut first = Runtime::new(WindowId::MAIN);
            let mut second = Runtime::new(WindowId::from_raw(
                std::num::NonZeroU64::new(0x5102).unwrap(),
            ));
            let mut formulas = Vec::new();
            let mut roots = Vec::new();
            for runtime in [&mut first, &mut second] {
                let (view, formula) = runtime.scope_run(|| {
                    let view = SheetView::new(model()).selection(selected.clone());
                    let formula = view.formula_bar_buffer_signal();
                    (view, formula)
                });
                let (root, _) = runtime.insert_dyn_scoped(Box::new(view));
                runtime.set_root(root);
                runtime.layout(BOUNDS.size);
                runtime.set_focus(Some(root));
                assert_eq!(formula.get(), "A1");
                formulas.push(formula);
                roots.push(root);
            }
            first.dispatch_event(&{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            second.prepare_geometry();
            assert_eq!(selected.get().active().row, 1);
            assert_eq!(
                second
                    .widget::<SheetView>(roots[1])
                    .unwrap()
                    .selection_signal()
                    .get()
                    .active()
                    .row,
                1
            );
            assert_eq!(formulas[0].get(), "A2");
            assert_eq!(formulas[1].get(), "A2");
            drop(first);
            let mut next = selected.peek();
            next.click(CellAddr { row: 0, col: 0 });
            selected.set_if_changed(next);
            SignalRuntime::settle_derived();
            assert_eq!(
                formulas[1].get(),
                "A1",
                "closing a sharing window leaves live consumers subscribed"
            );
        });
    });
}

#[test]
fn unchanged_selection_and_boundary_navigation_do_not_invalidate_readers() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(model());
            select(&view, 0);
            let _bounds = prepare_widget_geometry(&mut view, BOUNDS);
            let observer = observe(&view);
            let selected = view.selection_signal();
            assert!(!view.set_selection_for_test(selected.peek()));
            dispatch(&scope, &view, {
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(selected.get().active().row, 0);
            assert!(
                !observer.is_dirty(),
                "equal writes and saturated navigation are silent"
            );
        });
    });
}

#[test]
fn dropping_formula_projections_retires_dependencies_without_growth() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let view = SheetView::new(model());
            // The lazy publisher belongs to the model, not each projection.
            // Establish that single allocation before checking repeated disposal.
            let warm = view.formula_bar_buffer_signal();
            assert_eq!(warm.get(), "A1");
            drop(warm);
            SignalRuntime::flush();
            let signals = SignalRuntime::signal_count();
            let derived = SignalRuntime::derived_count();
            for _ in 0..24 {
                let formula = view.formula_bar_buffer_signal();
                assert_eq!(formula.get(), "A1");
                drop(formula);
                SignalRuntime::flush();
                assert_eq!(SignalRuntime::derived_count(), derived);
                assert_eq!(
                    SignalRuntime::signal_count(),
                    signals,
                    "each projection retires while the model-owned publisher stays bounded"
                );
            }
            view.model().set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text("later".into())),
            );
            SignalRuntime::drain_orphan_signals();
            assert!(
                !SignalRuntime::has_pending(),
                "retired formula dependencies cannot retain runnable work"
            );
        });
    });
}
