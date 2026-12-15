#![cfg(feature = "ui-testing")]
use openapp::{prelude::*, testing::run};
use openapp_platform_services::app_data_dir;

fn app_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!(
        "openapp-workspace-contract-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

#[derive(Clone, PartialEq)]
struct Workspace {
    layout: LayoutSnapshot,
    selected: u64,
    column_width: u32,
}
fn codec() -> WorkspaceCodec<Workspace> {
    WorkspaceCodec::new(
        2,
        |value: &Workspace| {
            let mut bytes = value.selected.to_le_bytes().to_vec();
            bytes.extend(value.column_width.to_le_bytes());
            bytes.extend(value.layout.to_bytes());
            Ok(bytes)
        },
        |version, bytes| {
            if !(1..=2).contains(&version) || bytes.len() < 12 {
                return Err(WorkspaceError::new(
                    WorkspaceErrorKind::Decode,
                    "invalid workspace",
                ));
            }
            Ok(Workspace {
                selected: u64::from_le_bytes(bytes[..8].try_into().unwrap()),
                column_width: u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
                layout: LayoutSnapshot::from_bytes(&bytes[12..]).map_err(|e| {
                    WorkspaceError::new(WorkspaceErrorKind::Decode, format!("{e:?}"))
                })?,
            })
        },
    )
    .repair(|value| {
        if value.column_width == 0 {
            value.column_width = 120;
            vec!["reset invalid column width".into()]
        } else {
            vec![]
        }
    })
}
fn sample() -> Workspace {
    Workspace {
        layout: DockLayout::Tabbed {
            panels: vec![
                DockPanelId::named("editor"),
                DockPanelId::named("inspector"),
            ],
            active: Signal::new(1usize).into(),
        }
        .to_snapshot(),
        selected: 42,
        column_width: 240,
    }
}

#[test]
fn disk_roundtrip_across_owners_restores_values_with_independent_tab_bindings() {
    run(|| {
        let id = app_id();
        let owner = SignalScope::new();
        let workspace =
            owner.run(|| WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap());
        workspace.update_model(|value| {
            value.selected = 99;
            value.column_width = 333;
        });
        // No reactive settlement between this edit and the shutdown flush.
        workspace.flush().unwrap();
        drop(owner);
        assert!(workspace.flush().is_err());
        let fresh_owner = SignalScope::new();
        fresh_owner.run(|| {
            let restored = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            let value = restored.model_signal().peek();
            assert_eq!((value.selected, value.column_width), (99, 333));
            let DockLayout::Tabbed { active: first, .. } = DockLayout::restore(&value.layout)
            else {
                panic!()
            };
            let DockLayout::Tabbed { active: second, .. } = DockLayout::restore(&value.layout)
            else {
                panic!()
            };
            assert_eq!(first.peek(), 1);
            first.set(0);
            assert_eq!(second.peek(), 1);
            // Snapshot data is independent of both restored live handles.
            assert_eq!(
                restored.model_signal().peek().layout.to_bytes(),
                value.layout.to_bytes()
            );
        });
    });
}

#[test]
fn migration_repair_resave_is_idempotent_and_failed_encoding_preserves_disk() {
    run(|| {
        let id = app_id();
        let owner = SignalScope::new();
        owner.run(|| {
            let mut bytes = b"OAWS".to_vec();
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(77u64.to_le_bytes());
            bytes.extend(0u32.to_le_bytes());
            bytes.extend(sample().layout.to_bytes());
            Preferences::load(&id)
                .unwrap()
                .try_set_bytes("workspace", &bytes)
                .unwrap();
            let state = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            assert!(state.restoration().migrated);
            assert_eq!(state.restoration().repairs.len(), 1);
            assert_eq!(state.model_signal().peek().column_width, 120);
            state.flush().unwrap();
            let saved = Preferences::load(&id)
                .unwrap()
                .get_bytes("workspace")
                .unwrap();
            let restored = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            assert!(!restored.restoration().migrated);
            assert!(restored.restoration().repairs.is_empty());
            restored.flush().unwrap();
            assert_eq!(
                Preferences::load(&id)
                    .unwrap()
                    .get_bytes("workspace")
                    .unwrap(),
                saved
            );
            let failing = WorkspaceCodec::new(
                2,
                |_: &Workspace| {
                    Err(WorkspaceError::new(
                        WorkspaceErrorKind::Encode,
                        "encoding failed",
                    ))
                },
                |_, _| Ok(sample()),
            );
            let state = WorkspaceState::restore(&id, "workspace", sample(), failing).unwrap();
            assert!(state.flush().is_err());
            assert!(state.persistence().pending_signal().peek());
            assert_eq!(
                Preferences::load(&id)
                    .unwrap()
                    .get_bytes("workspace")
                    .unwrap(),
                saved
            );
        });
    });
}

#[test]
fn corruption_after_restore_cannot_be_overwritten_by_shutdown_flush() {
    run(|| {
        let id = app_id();
        let owner = SignalScope::new();
        owner.run(|| {
            let state = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            state.flush().unwrap();
            let path = app_data_dir(&id).unwrap().join("preferences.kv");
            let mut corrupt = std::fs::read(&path).unwrap();
            corrupt.extend([1, 2]);
            std::fs::write(&path, &corrupt).unwrap();
            state.update_model(|value| value.selected = 11);
            assert!(state.flush().is_err());
            assert!(WorkspaceState::restore(&id, "workspace", sample(), codec()).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), corrupt);
        });
    });
}

#[test]
fn tab_repair_keeps_displayed_identity_when_indices_change() {
    run(|| {
        let a = DockPanelId::named("a");
        let b = DockPanelId::named("b");
        let c = DockPanelId::named("c");
        // The layout engine displays the last tab for an out-of-range index.
        for index in [2, usize::MAX] {
            let snapshot = DockLayout::Tabbed {
                panels: vec![a, b, c],
                active: Signal::new(index).into(),
            }
            .to_snapshot();
            let (restored, report) = DockLayout::restore_repaired(&snapshot, &[b, c], &[]);
            let DockLayout::Tabbed { panels, active } = restored else {
                panic!()
            };
            assert_eq!(panels, vec![b, c]);
            assert_eq!(active.peek(), 1);
            assert_eq!(report.corrected_values, 1);
        }
    });
}

#[test]
fn derived_persistence_flushes_latest_without_delivering_effects() {
    run(|| {
        let owner = SignalScope::new();
        owner.run(|| {
            let source = Signal::new(1u32);
            let captured = source.clone();
            let projection = derived(move || captured.get() * 2);
            let projection = derived(move || projection.get() + 1);
            let observed = std::rc::Rc::new(std::cell::Cell::new(0));
            let seen = observed.clone();
            let input = source.clone();
            effect(move || seen.set(input.get()));
            let saved = std::rc::Rc::new(std::cell::Cell::new(0));
            let target = saved.clone();
            let persistence = persist_with(projection, move |value| {
                target.set(value);
                Ok(())
            });
            source.set(3);
            persistence.flush().unwrap();
            assert_eq!(saved.get(), 7, "flush prepares the entire derived chain");
            assert_eq!(
                observed.get(),
                1,
                "queued effects must not be delivered by persistence"
            );
            openapp_signals::SignalRuntime::flush();
            persistence.flush().unwrap();
            assert_eq!(saved.get(), 7);
            assert_eq!(observed.get(), 3);
        });
    });
}

#[test]
fn invalid_replacement_payload_is_preserved_even_with_a_supported_header() {
    run(|| {
        let id = app_id();
        let owner = SignalScope::new();
        owner.run(|| {
            let state = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            state.flush().unwrap();
            let mut replacement = b"OAWS".to_vec();
            replacement.extend(2u32.to_le_bytes());
            replacement.extend(b"broken");
            Preferences::load(&id)
                .unwrap()
                .try_set_bytes("workspace", &replacement)
                .unwrap();
            assert!(state.flush().is_err());
            assert_eq!(
                Preferences::load(&id)
                    .unwrap()
                    .get_bytes("workspace")
                    .unwrap(),
                replacement
            );
        });
    });
}

#[test]
fn removing_the_workspace_key_lets_the_next_save_through_and_keeps_other_preferences() {
    run(|| {
        let id = app_id();
        let owner = SignalScope::new();
        owner.run(|| {
            let state = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            state.flush().unwrap();
            let mut prefs = Preferences::load(&id).unwrap();
            prefs.try_set_bytes("theme", b"dark").unwrap();
            let mut replacement = b"OAWS".to_vec();
            replacement.extend(2u32.to_le_bytes());
            replacement.extend(b"broken");
            prefs.try_set_bytes("workspace", &replacement).unwrap();
            state.update_model(|value| value.selected = 11);
            assert!(
                state.flush().is_err(),
                "the damaged payload is not overwritten"
            );

            Preferences::load(&id)
                .unwrap()
                .try_remove("workspace")
                .unwrap();
            state
                .flush()
                .expect("the save goes through once the key is gone");
            let restored = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            assert_eq!(restored.model_signal().peek().selected, 11);
            assert_eq!(
                Preferences::load(&id).unwrap().get_bytes("theme"),
                Some(b"dark".to_vec())
            );
        });
    });
}

#[test]
fn derived_flush_failure_retries_latest_and_retired_owner_cannot_write() {
    run(|| {
        use std::{cell::Cell, rc::Rc};
        let owner = SignalScope::new();
        let source = Signal::new(1u32);
        let reject = Rc::new(Cell::new(true));
        let writes = Rc::new(Cell::new(0));
        let saved = Rc::new(Cell::new(0));
        let binding = owner.run(|| {
            let input = source.clone();
            let projection = derived(move || input.get() * 10);
            let reject = reject.clone();
            let writes = writes.clone();
            let saved = saved.clone();
            persist_with(projection, move |value| {
                writes.set(writes.get() + 1);
                if reject.get() {
                    return Err(PersistError::new(PersistErrorKind::Rejected, "retry"));
                }
                saved.set(value);
                Ok(())
            })
        });
        source.set(2);
        assert!(binding.flush().is_err());
        assert!(binding.pending_signal().peek());
        source.set(3);
        reject.set(false);
        binding.flush().unwrap();
        assert_eq!(saved.get(), 30);
        assert!(!binding.pending_signal().peek());
        drop(owner);
        source.set(4);
        assert!(binding.flush().is_err());
        assert_eq!(writes.get(), 2);
        assert_eq!(saved.get(), 30);
    });
}

/// A mounted dock bound through `DockArea::layout_snapshot` to a field of the
/// workspace model (what an app writes). The dock follows the application's own
/// edits of its model; sibling fields survive and the next save carries them.
/// The adapter's direct cases (tab writers, nested tabs, edit cancellation) are
/// unit tests in openapp-widgets `dock::persist::bound_snapshot`; a header drag
/// written back through the door is widgets e2e_2
/// `snapshot_bound_dock_writes_a_header_drag_into_the_application_model`.
#[test]
fn mounted_dock_follows_workspace_edits_and_saves_with_its_siblings() {
    run(|| {
        use openapp::testing::{role, Ui};
        let owner = SignalScope::new();
        owner.run(|| {
            let id = app_id();
            let workspace = std::rc::Rc::new(
                WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap(),
            );
            // The app binds controls through the owner's writer.
            let model = openapp::SignalBinding::with_writer(workspace.model_signal(), {
                let owner = std::rc::Rc::downgrade(&workspace);
                move |value| {
                    owner.upgrade().is_some_and(|w| {
                        w.set_model(value);
                        true
                    })
                }
            });
            let app = WidgetApp::new(move || {
                let snapshot = field!(model.clone(), layout);
                WidgetApp::root(
                    dock_area(DockLayout::restore(&snapshot.peek()))
                        .layout_snapshot(snapshot)
                        .panel(dock_panel(
                            DockPanelId::named("editor"),
                            button("Editor body"),
                        ))
                        .panel(dock_panel(
                            DockPanelId::named("inspector"),
                            button("Inspector body"),
                        ))
                        .width(600.0)
                        .height(300.0),
                )
            });
            let mut ui = Ui::new(
                app,
                Size {
                    width: 600.0,
                    height: 400.0,
                },
            );
            ui.expect(role(AxRole::Button).named("Inspector body"))
                .exists();
            ui.expect(role(AxRole::Button).named("Editor body"))
                .absent();
            let editor_first = DockLayout::Tabbed {
                panels: vec![
                    DockPanelId::named("editor"),
                    DockPanelId::named("inspector"),
                ],
                active: Signal::new(0usize).into(),
            }
            .to_snapshot();
            workspace.update_model(|value| {
                value.selected = 123;
                value.layout = editor_first.clone();
            });
            ui.settle();
            ui.expect(role(AxRole::Button).named("Editor body"))
                .exists();
            ui.expect(role(AxRole::Button).named("Inspector body"))
                .absent();
            let side_by_side = DockLayout::Split {
                axis: DockAxis::Horizontal,
                children: vec![
                    DockNode::new(DockLayout::leaf(DockPanelId::named("editor")), 1.0),
                    DockNode::new(DockLayout::leaf(DockPanelId::named("inspector")), 1.0),
                ],
            }
            .to_snapshot();
            workspace.update_model(|value| value.layout = side_by_side.clone());
            ui.settle();
            ui.expect(role(AxRole::Button).named("Editor body"))
                .exists();
            ui.expect(role(AxRole::Button).named("Inspector body"))
                .exists();
            assert_eq!(workspace.model_signal().peek().layout, side_by_side);
            workspace.flush().unwrap();
            let restored = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            let restored = restored.model_signal().peek();
            assert_eq!(restored.layout, side_by_side);
            assert_eq!(restored.selected, 123);
            assert_eq!(restored.column_width, 240);
        });
    });
}

/// The application owns the workspace: an edit made while the docked view is
/// mounted survives the view's teardown, and tearing the view down writes
/// nothing into the model.
#[test]
fn mounted_dock_edit_survives_view_teardown() {
    run(|| {
        use openapp::testing::{role, Ui};
        let owner = SignalScope::new();
        owner.run(|| {
            let id = app_id();
            let workspace = std::rc::Rc::new(
                WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap(),
            );
            // The app binds controls through the owner's writer.
            let model = openapp::SignalBinding::with_writer(workspace.model_signal(), {
                let owner = std::rc::Rc::downgrade(&workspace);
                move |value| {
                    owner.upgrade().is_some_and(|w| {
                        w.set_model(value);
                        true
                    })
                }
            });
            let app = WidgetApp::new(move || {
                let show_editor = button("Show editor");
                let writer = model.clone();
                show_editor.clicked().listen(move |_| {
                    writer.update_if_changed(|value| {
                        let DockLayout::Tabbed { panels, .. } = DockLayout::restore(&value.layout)
                        else {
                            panic!()
                        };
                        value.layout =
                            DockLayout::tabbed(panels, Signal::new(0usize)).to_snapshot();
                    });
                });
                let snapshot = field!(model.clone(), layout);
                WidgetApp::root(
                    column().child(show_editor).child(
                        dock_area(DockLayout::restore(&snapshot.peek()))
                            .layout_snapshot(snapshot)
                            .panel(dock_panel(DockPanelId::named("editor"), container()))
                            .panel(dock_panel(DockPanelId::named("inspector"), container()))
                            .width(600.0)
                            .height(300.0),
                    ),
                )
            });
            let mut ui = Ui::new(
                app,
                Size {
                    width: 600.0,
                    height: 400.0,
                },
            );
            ui.click(role(AxRole::Button).named("Show editor"));
            let edited = workspace.model_signal().peek();
            drop(ui);
            assert!(
                workspace.model_signal().peek() == edited,
                "tearing the view down writes nothing into the model"
            );
            workspace.flush().unwrap();
            let restored = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
            let DockLayout::Tabbed { active, .. } =
                DockLayout::restore(&restored.model_signal().peek().layout)
            else {
                panic!()
            };
            assert_eq!(active.peek(), 0);
        });
    });
}

/// A workspace change made inside the save debounce reaches disk when the
/// window closes, with no explicit flush: `persist_with` follows the same
/// close-time rule as `persist_signal`.
#[test]
fn a_change_inside_the_debounce_reaches_disk_when_the_window_closes() {
    run(|| {
        let id = app_id();
        let mut app = WidgetApp::new(|| WidgetApp::root(container()));
        let workspace = app
            .inner_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .expect("the main runtime")
            .scope_run(|| WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap());
        openapp_signals::SignalRuntime::flush();
        workspace.update_model(|value| value.selected = 7);
        // The binding re-arms its debounce; no timer runs before the close.
        openapp_signals::SignalRuntime::flush();
        assert!(workspace.persistence().pending_signal().peek());
        for window in openapp_platform::App::quit_window_ids(&app) {
            let _ = openapp_platform::App::on_window_close(&mut app, window);
        }
        assert!(
            !workspace.persistence().pending_signal().peek(),
            "the close-time write committed"
        );
        let restored = WorkspaceState::restore(&id, "workspace", sample(), codec()).unwrap();
        assert_eq!(
            restored.model_signal().peek().selected,
            7,
            "a workspace change made inside the debounce must reach disk when the window closes"
        );
    });
}
