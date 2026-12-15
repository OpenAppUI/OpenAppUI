//! An input dialog can keep its default action while focusing its query on each open.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, query::Query, Key};
use openapp_signals::Signal;
use openapp_widget::{Accessible, WidgetApp};
use openapp_widgets::{button, column, modal_dialog, text_field_bound};

#[test]
fn explicit_modal_input_focus_wins_over_default_and_returns_on_reopen() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let open = Signal::new(false);
        let value = Signal::new(String::new());
        let count = Signal::new(0usize);
        let visible = open.clone();
        let text = value.clone();
        let hits = count.clone();
        let app = WidgetApp::new(move || {
            let field = text_field_bound(text.clone()).accessibility_label("Query");
            let target = field.handle().widget_id_signal();
            let field = field.build();
            let show = visible.clone();
            let hit = hits.clone();
            WidgetApp::root(
                column()
                    .child(command("Open", move || show.set(true)))
                    .child(
                        modal_dialog(visible.clone(), field)
                            .title("Input dialog")
                            .default_action(command("Apply", move || hit.update(|n| *n += 1)))
                            .initial_focus(move |_| target.peek()),
                    ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.,
            height: 600.,
        })
        .unpainted()
        .install(app);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        h.click_hit(
            &h.find(Query::role(AxRole::Button, Some("Open")))
                .unique_ax()
                .unwrap(),
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        h.type_str("hello");
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        assert_eq!(value.peek(), "hello");
        h.click_hit(
            &h.find(Query::role(AxRole::Button, Some("Apply")))
                .unique_ax()
                .unwrap(),
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        assert_eq!(count.peek(), 1);
        h.press_key(Key::Escape);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        assert!(!open.peek());
        open.set(true);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        h.type_str(" again");
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        assert_eq!(value.peek(), "hello again");
    });
}
#[test]
fn unavailable_explicit_modal_target_falls_back_to_default_button() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let open = Signal::new(false);
        let count = Signal::new(0usize);
        let visible = open.clone();
        let hits = count.clone();
        let app = WidgetApp::new(move || {
            let hit = hits.clone();
            WidgetApp::root(
                modal_dialog(visible.clone(), column())
                    .title("Fallback")
                    .initial_focus(|_| None)
                    .default_action(command("Apply", move || hit.update(|n| *n += 1))),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.,
            height: 600.,
        })
        .unpainted()
        .install(app);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        open.set(true);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        h.press_key(Key::Enter);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                h.advance(std::time::Duration::from_millis(16));
                for _ in 0..40 {
                    if h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .has_active_animations()
                    {
                        h.advance(std::time::Duration::from_millis(16));
                    } else {
                        h.tick_until_idle();
                        return;
                    }
                }
                panic!("finite modal transition did not settle");
            })()
        };
        assert_eq!(count.peek(), 1);
    });
}

fn command(label: &str, callback: impl Fn() + 'static) -> openapp_widgets::Button {
    let b = button(label);
    b.clicked().listen(move |_| callback());
    b
}
