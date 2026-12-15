use openapp_geo::Size;
use openapp_platform::{AxGesture, AxTarget, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::Runtime;
use std::{cell::RefCell, rc::Rc};

#[test]
fn combobox_input_modalities_share_enabled_commit_policy() {
    openapp_test_worker::on_main(|| {
        for enabled in [true, false] {
            for modality in ["accessibility", "pointer", "keyboard"] {
                let mut runtime = Runtime::new(WindowId::MAIN);
                let (combo, text, selected) = runtime.scope_run(|| {
                    let text = Signal::new(String::new());
                    let combo = openapp_widgets::combobox(text.clone())
                        .options(Signal::new(vec!["Alice".to_string()]))
                        .option_label(|s: &String| s.clone())
                        .row_enabled(move |_| enabled);
                    let selected = Rc::new(RefCell::new(Vec::new()));
                    (combo, text, selected)
                });
                let calls = selected.clone();
                let _subscription = combo
                    .selected()
                    .subscribe(move |s| calls.borrow_mut().push(s.clone()));
                if modality != "keyboard" {
                    let body = runtime.scope_run(|| combo.fresh_body_for_test());
                    body.set_open_for_test(true);
                    let (id, _) = runtime.insert_dyn_scoped(Box::new(body));
                    runtime.set_root(id);
                    let size = Size {
                        width: 200.0,
                        height: 100.0,
                    };
                    let mut painter = openapp_paint::test_support::MockPainter::new();
                    runtime.tick(&[], size, &mut painter);
                    if modality == "accessibility" {
                        let _ = runtime.ax_enqueue_action(
                            AxTarget::Item {
                                owner: id,
                                key: openapp_widget::ax_key(&0usize),
                            },
                            AxGesture::Press,
                        );
                        runtime.tick(&[], size, &mut painter);
                    } else {
                        use openapp_platform::{input_recipe, Modifiers, MouseButton};
                        let pos = openapp_geo::space::Point::new(10.0, 10.0);
                        runtime.tick(
                            &[
                                input_recipe::MouseMove {
                                    pos,
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                                input_recipe::MouseDown {
                                    pos,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                    click_count: 1,
                                }
                                .build(),
                                input_recipe::MouseUp {
                                    pos,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                            ],
                            size,
                            &mut painter,
                        );
                    }
                } else {
                    combo.set_highlighted_index_for_test(Some(0));
                    combo.__dispatch_enter_for_test();
                }
                SignalRuntime::flush();
                assert_eq!(text.peek(), if enabled { "Alice" } else { "" });
                assert_eq!(selected.borrow().len(), usize::from(enabled));
            }
        }
    });
}
