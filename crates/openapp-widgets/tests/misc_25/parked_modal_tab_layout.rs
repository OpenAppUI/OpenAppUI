//! A published scroll root in a hidden modal tab retains its owner across reopening.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{dynamic, Sizable, Styled, WidgetApp};
use openapp_widgets::{button, column, container, modal_dialog, scroll_area, tab_panel};

#[test]
fn reopening_a_modal_preserves_parked_scroll_owners_and_updated_dynamic_controls() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let open = Signal::new(true);
        let active = Signal::new(0_i32);
        let kind = Signal::new(true);
        let hits = Signal::new(0usize);
        let visible = open.clone();
        let tabs = active.clone();
        let mode = kind.clone();
        let counter = hits.clone();
        let app = WidgetApp::new(move || {
            let show = visible.clone();
            let close = visible.clone();
            let read = mode.clone();
            let pressed = counter.clone();
            let content = dynamic(read, (), move |old, _| {
                let pressed = pressed.clone();
                let mut body = column().child(command(
                    if *old { "Old item" } else { "New item" },
                    move || pressed.update(|n| *n += 1),
                ));
                if *old {
                    body = body.child(container().height(420.0));
                }
                body
            });
            WidgetApp::root(
                column()
                    .child(command("Reopen", move || show.set(true)))
                    .child(
                        modal_dialog(
                            visible.clone(),
                            tab_panel(tabs.clone())
                                .width(440.0)
                                .height(300.0)
                                .tab(
                                    0,
                                    "Settings",
                                    scroll_area(column().child(button("Settings item")))
                                        .height(240.0),
                                )
                                .tab(
                                    1,
                                    "Visual",
                                    scroll_area(container().padding(6.0).body(content))
                                        .height(240.0),
                                ),
                        )
                        .title("Parked tabs")
                        .set_actions(vec![command("Close", move || close.set(false))]),
                    ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.0,
            height: 600.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = AxRole::Tab;
            let __w606_input_2 = "Visual";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let role: AxRole = __w606_input_1;
            let name: &str = __w606_input_2;

            let hit = h
                .find(openapp_platform::query::Query::role(role, Some(name)))
                .unique_ax()
                .unwrap_or_else(|| panic!("Missing {name}"));
            h.click_hit(&hit);
            h.tick_until_idle();
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = AxRole::Button;
            let __w606_input_2 = "Old item";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let role: AxRole = __w606_input_1;
            let name: &str = __w606_input_2;

            let hit = h
                .find(openapp_platform::query::Query::role(role, Some(name)))
                .unique_ax()
                .unwrap_or_else(|| panic!("Missing {name}"));
            h.click_hit(&hit);
            h.tick_until_idle();
        };
        assert_eq!(hits.peek(), 1);
        for i in 0..8 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = AxRole::Button;
                let __w606_input_2 = "Close";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let role: AxRole = __w606_input_1;
                let name: &str = __w606_input_2;

                let hit = h
                    .find(openapp_platform::query::Query::role(role, Some(name)))
                    .unique_ax()
                    .unwrap_or_else(|| panic!("Missing {name}"));
                h.click_hit(&hit);
                h.tick_until_idle();
            };
            active.set(0);
            kind.set(i % 2 != 0);
            h.tick_until_idle();
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = AxRole::Button;
                let __w606_input_2 = "Reopen";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let role: AxRole = __w606_input_1;
                let name: &str = __w606_input_2;

                let hit = h
                    .find(openapp_platform::query::Query::role(role, Some(name)))
                    .unique_ax()
                    .unwrap_or_else(|| panic!("Missing {name}"));
                h.click_hit(&hit);
                h.tick_until_idle();
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = AxRole::Tab;
                let __w606_input_2 = "Visual";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let role: AxRole = __w606_input_1;
                let name: &str = __w606_input_2;

                let hit = h
                    .find(openapp_platform::query::Query::role(role, Some(name)))
                    .unique_ax()
                    .unwrap_or_else(|| panic!("Missing {name}"));
                h.click_hit(&hit);
                h.tick_until_idle();
            };
            let name = if i % 2 == 0 { "New item" } else { "Old item" };
            let absent = if i % 2 == 0 { "Old item" } else { "New item" };
            assert!(h
                .find(openapp_platform::query::Query::role(
                    AxRole::Button,
                    Some(absent)
                ))
                .unique_ax()
                .is_none());
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = AxRole::Button;
                let __w606_input_2 = name;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let role: AxRole = __w606_input_1;
                let name: &str = __w606_input_2;

                let hit = h
                    .find(openapp_platform::query::Query::role(role, Some(name)))
                    .unique_ax()
                    .unwrap_or_else(|| panic!("Missing {name}"));
                h.click_hit(&hit);
                h.tick_until_idle();
            };
            assert_eq!(hits.peek(), i + 2);
        }
    });
}

fn command(label: &str, callback: impl Fn() + 'static) -> openapp_widgets::Button {
    let b = button(label);
    b.clicked().listen(move |_| callback());
    b
}
