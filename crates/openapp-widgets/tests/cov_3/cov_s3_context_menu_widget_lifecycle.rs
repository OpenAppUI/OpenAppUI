//! Context policy lifecycle through the real mounted presenter.
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{ContextMenuPolicy, Key, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::{text, Menu, WidgetContextMenu};
use openapp_widgets_testkit::{on_main, MountSpec};
use std::cell::RefCell;
use std::rc::Rc;
type Positions = Rc<RefCell<Vec<Point>>>;
struct Restore(openapp_test_worker::reset_registry::Registry);
impl Drop for Restore {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
    }
}
fn mount(n: usize) -> (Restore, HeadlessHarness<WidgetApp>, Positions) {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )
    .unwrap();
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .unwrap();
    openapp_platform_services::set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
    let positions = Rc::new(RefCell::new(Vec::new()));
    let capture = positions.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            text("Context target").context_menu(move |request, defaults| {
                capture.borrow_mut().push(request.position);
                Some(Menu::new(
                    (0..n)
                        .map(|i| defaults.item(format!("Item {i}"), format!("test.item-{i}")))
                        .collect(),
                ))
            }),
        )
    });
    let mut h = MountSpec::new(Size {
        width: 640.0,
        height: 480.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..3 {
        h.tick();
    }
    (Restore(registry), h, positions)
}
fn depth(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth()
}
fn open(h: &mut HeadlessHarness<WidgetApp>, at: Point) {
    h.right_click_at(at);
    h.tick();
    h.tick();
}
#[test]
fn from_actions_popup_pins_dismiss_contract_for_various_counts() {
    on_main(|| {
        for n in [1usize, 2, 5, 10] {
            let (_restore, mut h, _) = mount(n);
            open(&mut h, Point::new(100.0, 60.0));
            assert_eq!(depth(&h), 1);
            for i in 0..n {
                assert!(h
                    .find(Query::label(&format!("Item {i}")))
                    .unique_ax()
                    .is_some());
            }
            h.press_key(Key::Escape);
            h.tick();
            h.tick();
            assert_eq!(depth(&h), 0, "Escape dismisses the actual presenter");
            open(&mut h, Point::new(100.0, 60.0));
            h.click_at(Point::new(620.0, 460.0));
            h.tick();
            h.tick();
            assert_eq!(depth(&h), 0, "outside click dismisses the actual presenter");
        }
    });
}
#[test]
fn from_entries_popup_pins_dismiss_contract_and_content() {
    on_main(|| {
        let (_restore, mut h, _) = mount(4);
        open(&mut h, Point::new(100.0, 60.0));
        for i in 0..4 {
            assert!(h
                .find(Query::label(&format!("Item {i}")))
                .unique_ax()
                .is_some());
        }
        h.press_key(Key::Escape);
        h.tick();
        h.tick();
        assert_eq!(depth(&h), 0);
    });
}
#[test]
fn from_entries_empty_produces_empty_menu_body() {
    on_main(|| {
        let (_restore, mut h, positions) = mount(0);
        open(&mut h, Point::new(100.0, 60.0));
        assert_eq!(
            positions.borrow().len(),
            1,
            "the policy evaluates the empty menu"
        );
        assert_eq!(depth(&h), 0, "the shared presenter suppresses empty menus");
    });
}
#[test]
fn anchored_at_round_trips_arbitrary_points() {
    on_main(|| {
        let (_restore, mut h, positions) = mount(2);
        // The real host samples window presses.
        for at in [
            Point::new(12.5, 99.0),
            Point::new(100.0, 200.0),
            Point::new(400.0, 300.0),
        ] {
            open(&mut h, at);
            assert_eq!(positions.borrow().last(), Some(&at));
            h.press_key(Key::Escape);
            h.tick();
            h.tick();
        }
    });
}
#[test]
fn default_anchor_before_anchored_at() {
    on_main(|| {
        let (_restore, mut h, positions) = mount(1);
        assert!(positions.borrow().is_empty());
        let at = Point::new(3.0, 4.0);
        open(&mut h, at);
        assert_eq!(&*positions.borrow(), &[at]);
        assert_eq!(depth(&h), 1);
    });
}
#[test]
fn into_popup_moves_out_the_same_menu_body() {
    on_main(|| {
        // The real policy result mounts with all rows intact.
        let (_restore, mut h, _) = mount(3);
        open(&mut h, Point::new(100.0, 60.0));
        for i in 0..3 {
            assert!(h
                .find(Query::label(&format!("Item {i}")))
                .unique_ax()
                .is_some());
        }
    });
}
#[test]
fn open_at_is_inert_under_legacy_ctx_no_panic() {
    on_main(|| {
        // A policy with no rows is inert on a real runtime.
        let (_restore, mut h, positions) = mount(0);
        open(&mut h, Point::new(10.0, 20.0));
        open(&mut h, Point::new(30.0, 40.0));
        assert_eq!(depth(&h), 0);
        assert_eq!(positions.borrow().len(), 2);
    });
}
#[test]
fn open_at_does_not_consume_or_mutate_widget() {
    on_main(|| {
        let (_restore, mut h, positions) = mount(4);
        for _ in 0..5 {
            open(&mut h, Point::new(100.0, 60.0));
            assert_eq!(depth(&h), 1);
            assert!(h.find(Query::label("Item 3")).unique_ax().is_some());
            h.press_key(Key::Escape);
            h.tick();
            h.tick();
        }
        assert_eq!(
            positions.borrow().len(),
            5,
            "each open evaluates the same policy again"
        );
    });
}
