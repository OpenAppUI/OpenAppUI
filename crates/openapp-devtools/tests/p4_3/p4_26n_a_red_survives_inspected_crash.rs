//! A real inspected-window click subscriber panics; the runtime flush contains it,
//! while the already-open inspector runtime remains usable and retains its id.
use openapp_geo::Point;
use openapp_paint::test_support::MockPainter;
use openapp_platform::{App as _, Modifiers, MouseButton, WindowId};
use openapp_widget::WidgetApp;

fn recovered_inspector() -> crate::common::lifecycle::Inspector {
    let mut inspector = crate::common::lifecycle::Inspector::new();
    let panicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = panicked.clone();
    inspector.app.set_body(WindowId::MAIN, move || {
        let button = openapp_widgets::button("Panic inside inspected callback");
        button.clicked().listen(move |_| {
            flag.set(true);
            panic!("synthetic inspected callback panic");
        });
        WidgetApp::root(button)
    });
    inspector.app.draw(
        WindowId::MAIN,
        &mut MockPainter::new(),
        crate::common::lifecycle::SIZE,
    );
    let opened = inspector.window;
    inspector.app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(5.0, 5.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    inspector.app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseUp {
            pos: Point::new(5.0, 5.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    // Event subscribers run in the owning runtime's guarded signal flush.
    inspector.app.draw(
        WindowId::MAIN,
        &mut MockPainter::new(),
        crate::common::lifecycle::SIZE,
    );
    assert!(
        panicked.get(),
        "the actual inspected callback must have run"
    );
    assert_eq!(
        openapp_devtools::devtools_opened_window_id(),
        Some(opened),
        "panic must not replace the inspector window"
    );
    inspector
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=fault-tolerance-witness; mechanism=production inspected button dispatch catches callback panic without destroying inspector runtime
#[test]
fn devtools_window_persists_after_inspected_app_panic_recovery() {
    crate::common::on_main(|| {
        let mut inspector = recovered_inspector();
        assert_eq!(
            openapp_devtools::devtools_opened_window_id(),
            Some(inspector.window)
        );
        assert!(
            inspector.paint(crate::common::lifecycle::SIZE) > 0,
            "inspector still paints after callback recovery"
        );
        inspector.with_root(|root| root.set_active_tab(2));
        assert_eq!(inspector.with_root(|root| root.active_tab()), 2);
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=fault-tolerance-witness; mechanism=all ten post-panic events and the final event field survive the real subscriber pipeline
#[test]
fn devtools_subscriber_continues_capturing_after_inspected_app_panic() {
    crate::common::on_main(|| {
        let _inspector = recovered_inspector();
        for index in 0..10u64 {
            openapp_trace::event!("p4_26n_a.post_panic_event", "post_panic_index" => index);
        }
        openapp_devtools::with_current_subscriber(|subscriber| {
            let rows: Vec<_> = subscriber
                .records()
                .filter(|r| r.name == "p4_26n_a.post_panic_event")
                .collect();
            assert_eq!(
                rows.len(),
                10,
                "all ten post-panic events must reach the subscriber"
            );
            assert!(rows[9]
                .fields
                .iter()
                .any(|(key, value)| key == "post_panic_index"
                    && matches!(value, openapp_trace::OwnedFieldValue::U64(9))));
        })
        .expect("live subscriber survives callback panic");
    });
}
