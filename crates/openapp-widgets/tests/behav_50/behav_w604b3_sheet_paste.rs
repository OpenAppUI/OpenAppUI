//! Grid clipboard work joins the same paste policy and transaction boundary.
#![forbid(unsafe_code)]
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, GridChange, ModelChannels, SparseGridModel};
use openapp_platform::{clipboard::with_mock_backend, Clipboard};
use openapp_widgets::SheetView;
use openapp_widgets_testkit::on_main;
use std::{cell::Cell as Counter, rc::Rc};
fn value(view: &SheetView, row: u32, col: u32) -> String {
    match view.model().cell(CellAddr::new(row, col)) {
        Some(CellContent::Value(CellValue::Text(value))) => value,
        other => panic!("real text cell at {row},{col}: {other:?}"),
    }
}
#[test]
fn quoted_tsv_round_trips_tabs_newlines_quotes_and_empty_cells() {
    on_main(|| {
        with_mock_backend(|| {
            let seed = ["tab\tinside", "line\nbreak", "say \"hi\"", ""];
            let model = SparseGridModel::new();
            for (col, text) in seed.iter().enumerate() {
                model.set_cell(
                    CellAddr::new(0, col as u32),
                    CellContent::Value(CellValue::Text((*text).into())),
                );
            }
            let view = SheetView::new(model);
            let mut selection = Selection2D::default();
            selection.click(CellAddr { row: 0, col: 0 });
            selection.extend_to(CellAddr { row: 0, col: 3 });
            view.set_selection_for_test(selection);
            view.copy_selection_to_clipboard().expect("real copy");
            view.paste_at(CellAddr::new(8, 2));
            for (col, text) in seed.iter().enumerate() {
                assert_eq!(
                    value(&view, 8, 2 + col as u32),
                    *text,
                    "one copied cell stays one pasted cell"
                );
            }
            assert_eq!(
                view.model().occupied_cell_count(),
                8,
                "four source and four destination cells, never split quote payloads"
            );
        })
    });
}
#[test]
fn one_grid_paste_notifies_once_after_all_values_are_present() {
    on_main(|| {
        with_mock_backend(|| {
            let view = SheetView::new(SparseGridModel::new());
            let calls = Rc::new(Counter::new(0usize));
            let count = calls.clone();
            let _subscription = view
                .model()
                .subscribe(move |_change: &GridChange| count.set(count.get() + 1));
            Clipboard::set_text("a\tb\nc\td").unwrap();
            view.paste_at(CellAddr::new(5, 7));
            assert_eq!(value(&view, 5, 7), "a");
            assert_eq!(value(&view, 5, 8), "b");
            assert_eq!(value(&view, 6, 7), "c");
            assert_eq!(value(&view, 6, 8), "d");
            assert_eq!(
                calls.get(),
                1,
                "one paste is one real notification burst, rather than one per cell"
            );
        })
    });
}
#[test]
fn sheet_paste_has_the_card_specified_typed_outcome() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sheet_view.rs");
    let parsed = syn::parse_file(&std::fs::read_to_string(file).unwrap()).unwrap();
    let outputs: Vec<_> = parsed
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Impl(item) => Some(&item.items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            syn::ImplItem::Fn(item) if item.sig.ident == "paste_at" => {
                Some(match &item.sig.output {
                    syn::ReturnType::Type(_, output) => match output.as_ref() {
                        syn::Type::Path(path) => {
                            path.path.segments.last().unwrap().ident.to_string()
                        }
                        _ => "non-path output".into(),
                    },
                    syn::ReturnType::Default => "implicit unit".into(),
                })
            }
            _ => None,
        })
        .collect();
    assert_eq!(outputs.len(), 1, "exact real paste door");
    assert!(
        outputs[0].contains("PasteOutcome"),
        "paste_at has no typed Applied/Rejected/Partial outcome: {}",
        outputs[0]
    );
}

#[test]
fn ledger_policy_rejects_computed_columns_and_replaces_typed_values_inside_one_bracket() {
    on_main(|| {
        with_mock_backend(|| {
            use openapp_widgets::{PasteDecision, PasteOutcome, RejectedCell};
            let model = SparseGridModel::new();
            model.set_cell(
                CellAddr::new(3, 2),
                CellContent::Value(CellValue::Text("computed".into())),
            );
            let notices = Rc::new(Counter::new(0usize));
            let policy_notices = notices.clone();
            let view = SheetView::new(model).paste_policy(move |cell: CellAddr, text: &str| {
                assert_eq!(
                    policy_notices.get(),
                    0,
                    "policy runs before the bracket's one publication"
                );
                if cell.col == 2 {
                    PasteDecision::Reject("computed column".into())
                } else if cell.col == 1 {
                    PasteDecision::Replace(CellContent::Value(CellValue::Int(
                        text.parse().unwrap(),
                    )))
                } else {
                    PasteDecision::Accept
                }
            });
            let count = notices.clone();
            let _subscription = view
                .model()
                .subscribe(move |_change: &GridChange| count.set(count.get() + 1));
            Clipboard::set_text("42\tblocked\tname").unwrap();
            assert_eq!(
                view.paste_at(CellAddr::new(3, 1)),
                PasteOutcome::Partial {
                    applied: 2,
                    rejected: vec![RejectedCell::new(CellAddr::new(3, 2), "computed column")]
                }
            );
            assert_eq!(
                view.model().cell(CellAddr::new(3, 1)),
                Some(CellContent::Value(CellValue::Int(42)))
            );
            assert_eq!(value(&view, 3, 2), "computed");
            assert_eq!(value(&view, 3, 3), "name");
            assert_eq!(notices.get(), 1);
        })
    });
}
#[test]
fn malformed_quotes_and_all_rejected_pastes_write_nothing_and_publish_nothing() {
    on_main(|| {
        with_mock_backend(|| {
            use openapp_widgets::{CellPasteRefused, PasteDecision, PasteOutcome};
            let view = SheetView::new(SparseGridModel::new())
                .paste_policy(|_: CellAddr, _: &str| PasteDecision::Reject("locked".into()));
            let calls = Rc::new(Counter::new(0usize));
            let count = calls.clone();
            let _subscription = view
                .model()
                .subscribe(move |_: &GridChange| count.set(count.get() + 1));
            Clipboard::set_text("\"unterminated").unwrap();
            assert!(matches!(
                view.paste_at(CellAddr::new(0, 0)),
                PasteOutcome::Rejected(CellPasteRefused::InvalidTsv(_))
            ));
            Clipboard::set_text("a\tb").unwrap();
            match view.paste_at(CellAddr::new(0, 0)) {
                PasteOutcome::Rejected(CellPasteRefused::Cells(rejected)) => {
                    assert_eq!(rejected.len(), 2);
                    assert_eq!(rejected[1].cell, CellAddr::new(0, 1));
                }
                other => panic!("typed total rejection: {other:?}"),
            }
            assert_eq!(view.model().occupied_cell_count(), 0);
            assert_eq!(calls.get(), 0);
        })
    });
}
#[test]
fn address_edge_reports_partial_without_wrapping_into_another_cell() {
    on_main(|| {
        with_mock_backend(|| {
            use openapp_widgets::PasteOutcome;
            let view = SheetView::new(SparseGridModel::new());
            Clipboard::set_text("last\tout").unwrap();
            match view.paste_at(CellAddr::new(u32::MAX, u32::MAX)) {
                PasteOutcome::Partial { applied, rejected } => {
                    assert_eq!(applied, 1);
                    assert_eq!(rejected.len(), 1);
                    assert_eq!(rejected[0].cell, CellAddr::new(u32::MAX, u32::MAX));
                }
                other => panic!("explicit edge outcome: {other:?}"),
            }
            assert_eq!(value(&view, u32::MAX, u32::MAX), "last");
            assert_eq!(view.model().occupied_cell_count(), 1);
        })
    });
}

#[test]
fn number_display_normalization_does_not_add_a_document_undo() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::query::Query;
        use openapp_platform::{Key, Modifiers};
        use openapp_widget::Sizable;
        use openapp_widgets::Accessible;
        openapp_text::install_default_text_model_registry_factory();
        let value = openapp_signals::Signal::new(Some(1234_i32));
        let number = openapp_widgets::number_field(value.clone())
            .locale("en-US".parse().unwrap())
            .accessibility_label("Number")
            .width(320.0);
        let app = openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(openapp_widgets::column().child(number))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 480.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rect = h
            .find(Query::label("Number"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        h.click_at(openapp_geo::Point::new(
            rect.origin.x + 35.0,
            rect.origin.y + rect.size.height * 0.5,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let text = |h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>| {
            let rt = h.app().runtime(h.app().primary_window()).unwrap();
            let arena = rt.arena();
            rt.descendants(rt.root().unwrap())
                .into_iter()
                .find_map(|id| {
                    let w = arena.get(id)?;
                    (w as &dyn std::any::Any)
                        .downcast_ref::<openapp_widgets::NumberField<i32>>()
                        .map(|field| field.text_signal_for_test().peek())
                })
                .expect("real embedded text field")
        };
        assert_eq!(text(&h), "1234", "focus removes grouping for editing");
        h.raw_key(Key::End, true, Modifiers::NONE, None);
        h.type_str("9");
        h.tick();
        assert_eq!(text(&h), "12349", "a genuine user edit");
        let cmd = Modifiers::NONE
            .with_cmd(cfg!(target_os = "macos"))
            .with_ctrl(!cfg!(target_os = "macos"))
            .with_accelerator(true);
        h.raw_key(Key::Character("z".into()), true, cmd, None);
        h.tick();
        assert_eq!(text(&h), "1234", "one undo removes only the user's typing");
        h.raw_key(Key::Character("z".into()), true, cmd, None);
        h.tick();
        assert_eq!(
            text(&h),
            "1234",
            "display-only focus normalization adds no second undo"
        );
        assert_eq!(value.peek().unwrap(), 1234);
        h.raw_key(Key::Character("a".into()), true, cmd, None);
        // One bulk text input is one user edit; default per-key history is retained.
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "007".into() }.build());
        h.tick();
        assert_eq!(text(&h), "007");
        h.raw_key(Key::Enter, true, Modifiers::NONE, None);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(text(&h), "7", "commit normalizes the user's spelling");
        h.raw_key(Key::Character("z".into()), true, cmd, None);
        h.tick();
        assert_eq!(
            text(&h),
            "1234",
            "normalization folds into the actual edit, preserving its byte ranges"
        );
        h.raw_key(Key::Character("z".into()), true, cmd.with_shift(true), None);
        h.tick();
        assert_eq!(
            text(&h),
            "7",
            "redo replays typing and its display projection together"
        );
    });
}

#[test]
fn shared_clipboard_keeps_bound_value_synchronous_and_uses_final_builder_policy() {
    openapp_widgets_testkit::on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            use openapp_platform::{Clipboard, Key, Modifiers};
            use openapp_widgets::Accessible;
            openapp_text::install_default_text_model_registry_factory();
            let value = openapp_signals::Signal::new("alpha".to_owned());
            let disabled = openapp_signals::Signal::new(false);
            let builder =
                openapp_widgets::text_field_bound(value.clone()).accessibility_label("Bound");
            let handle = builder.handle();
            let widget = builder.build();
            let root_disabled = disabled.clone();
            let app = openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(
                    openapp_widgets::column()
                        .disabled(root_disabled)
                        .child(widget),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 480.0,
                height: 240.0,
            })
            .unpainted()
            .install(app);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert!(h.ax_focus("Bound"));
            h.tick();
            handle.select_all();
            Clipboard::set_text("beta").unwrap();
            let cmd = Modifiers::NONE
                .with_cmd(cfg!(target_os = "macos"))
                .with_ctrl(!cfg!(target_os = "macos"))
                .with_accelerator(true);
            h.raw_key(Key::Character("v".into()), true, cmd, None);
            assert_eq!(
                value.peek(),
                "beta",
                "keyboard paste writes the bound value before dispatch returns"
            );
            h.tick();
            handle.select_all();
            handle.cut();
            assert_eq!(value.peek(), "", "handle cut shares publication");
            assert_eq!(Clipboard::get_text().as_deref(), Some("beta"));
            Clipboard::set_text("gamma").unwrap();
            handle.paste();
            assert_eq!(value.peek(), "gamma", "handle paste shares publication");
            disabled.set(true);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            Clipboard::set_text("blocked").unwrap();
            handle.select_all();
            handle.paste();
            assert_eq!(
                value.peek(),
                "gamma",
                "inherited disabled policy also gates retained clipboard handles"
            );
            let builder = openapp_widgets::text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("view".to_owned()),
            ));
            let readonly = builder.handle();
            let _widget = builder.read_only(true).build();
            readonly.paste();
            assert_eq!(
                readonly.text(),
                "view",
                "a pre-build handle consumes the finalized read-only policy"
            );
        })
    });
}

#[test]
fn copied_cell_count_excludes_disjoint_framing_and_unmaterialized_axes() {
    on_main(|| {
        with_mock_backend(|| {
            let mut selected = Selection2D::default();
            selected.click(CellAddr { row: 0, col: 0 });
            selected.add_disjoint(CellAddr { row: 2, col: 0 });
            let selection = openapp_signals::Signal::new(selected);
            let view = SheetView::new(SparseGridModel::new()).selection(selection.clone());
            assert_eq!(
                view.copy_selection_to_clipboard().unwrap(),
                2,
                "copy answers the number of cells copied"
            );
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("\n\n"),
                "legacy separator framing is preserved"
            );
            selection.update(|selected| selected.select_all());
            assert_eq!(view.copy_selection_to_clipboard().unwrap(), 0);
        })
    });
}
