//! SCRATCH PROBE (word-wrap toggle investigation) — is the checked-row
//! click → signal flip → checkmark republish chain intact through the
//! production runtime? Not intended to land; delete after diagnosis.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::MenuItem;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Popup, Runtime, Widget};

struct InertRoot;
impl openapp_widget::Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for InertRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 640.0,
            height: 480.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

#[test]
fn checked_row_click_toggles_signal_and_republishes_checkmark() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let word_wrap = Signal::new(true);
            let items = vec![{
        let __u48_label = "Word Wrap";
        let __u48_shortcut = None;
        let __u48_callback = {
                let word_wrap = word_wrap.clone();
                move || word_wrap.set(!word_wrap.peek())
            };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_checked_toggle_republish.rs:49", __u48_sink)
    }
            .checked(word_wrap.clone())];

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9201).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let popup: Popup = Popup::new(openapp_widgets::Menu::new(items))
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true);
            let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            let mut painter = MockPainter::new();
            rt.tick(
                &[],
                Size {
                    width: 640.0,
                    height: 480.0,
                },
                &mut painter as &mut dyn Painter,
            );

            // The row publishes checked=Some(true) pre-click.
            let menu_id = {
                let arena = rt.arena();
                let popup_id = rt.popup_stack_topmost_id().unwrap().widget_id();
                let p = arena.get(popup_id).unwrap();
                let mut kids = Vec::new();
                Widget::children(p, &mut kids);
                *kids.first().unwrap()
            };
            // Card `w6-05b1` RE-POINT (not a weakening): the row is the Menu's
            // first accessibility ITEM.
            let row_node = |rt: &Runtime| {
                rt.arena()
                    .get(menu_id)
                    .unwrap()
                    .accessibility_items()
                    .expect("a Menu publishes its rows as items")
                    .items
                    .into_iter()
                    .find(|item| item.position == 0)
                    .expect("row publishes")
                    .node
            };
            let pre = row_node(&rt);
            assert_eq!(pre.state.checked, Some(openapp_widget::AxToggle::On), "pre-click checkmark on");

            // Real click (press + release) at the row centre.
            let centre = Point::new (  100.0,  12.0 );
            let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseDown {
                pos: centre,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }.build());
            let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseUp {
                pos: centre,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }.build());

            assert!(
                !word_wrap.peek(),
                "clicking the checked Action row must fire on_select and \
                 toggle the signal"
            );

            // The same row (menu stays open — no activation_dismiss bound
            // in this fixture) republishes checked=Some(false).
            rt.tick(
                &[],
                Size {
                    width: 640.0,
                    height: 480.0,
                },
                &mut painter as &mut dyn Painter,
            );
            let post = row_node(&rt);
            assert_eq!(
                post.state.checked,
                Some(openapp_widget::AxToggle::Off),
                "post-click the row's AX node must reflect the toggled \
                 checkmark"
            );
        });
    });
}
