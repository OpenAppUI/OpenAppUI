//! **The inspector never records itself** (card `w5-78`; RED first, d6626b62f).
//!
//! Production topology: ONE `WidgetApp`, the inspected application on `MAIN`
//! and the DevTools window opened through the production dispatcher (its own
//! id — the identity `on_trace` drops by). A trace record's origin is the
//! window whose work emitted it, stamped at emission; the inspector's own work
//! therefore never enters the inspected ring.
//!
//! Legs, each read off the live ring (no fixture ring):
//! 1. the inspected app idle, the inspector idle for N frames → 0 records;
//! 2. a keyboard workspace switch in the inspector (a real key dispatch) → 0;
//! 3. a hover over the inspector → 0;
//! 4. a real write in the inspected app (a click on its toggle) → records, and
//!    EVERY one carries `origin = MAIN` — none unattributed (origin 0) while a
//!    window runtime is live.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_devtools::{current_subscriber_handle, DevToolsConfig};
use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::{self, ProductionDispatcherGuard};
use openapp_platform::{App as _, Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;

use crate::common::on_main;

const WIN: Size = Size {
    width: 1000.0,
    height: 650.0,
};

struct Topology {
    h: HeadlessHarness<WidgetApp>,
    toggled: Signal<bool>,
    inspector: WindowId,
    _dispatcher: ProductionDispatcherGuard,
}

fn topology() -> Topology {
    if let Some(id) = openapp_devtools::devtools_opened_window_id() {
        window::notify_window_close_observers_for_test_support(id);
    }
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owner");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after teardown")
    };
    let dispatcher = window::install_production_dispatcher_for_test_support();
    openapp_text::install_default_text_model_registry_factory();
    let toggled = Signal::new(false);
    let value = toggled.clone();
    // One real App owns both runtimes, subject first.
    let mut app = WidgetApp::new_once(move || {
        WidgetApp::root(openapp_widgets::toggle_button("Inspected", value))
    })
    .with_per_window_body(|_| {
        openapp_widget::build_arena::paint_build(openapp_devtools::build_devtools_root_widget)
    });
    let inspected = app.primary_window();
    let handle = openapp_devtools::install_devtools_with(DevToolsConfig::default());
    openapp_devtools::open_devtools_window(handle, inspected)
        .expect("production dispatcher opens inspector beside live subject");
    let inspector = openapp_devtools::devtools_opened_window_id().unwrap();
    let (_, config) = window::drain_deferred_queue_for_test_support()
        .into_iter()
        .find(|(id, _)| *id == inspector)
        .unwrap();
    app.window_created(
        inspector,
        &config,
        &window::empty_window_handle_for_test_support(inspector),
    );
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    h.provision_window(inspector);
    for _ in 0..3 {
        let _ = h.tick();
        draw_inspector(&mut h, inspector);
    }
    let root = *h
        .app()
        .runtime(inspector)
        .unwrap()
        .find(openapp_platform::query::Query::type_name("DevToolsRoot"))
        .first()
        .unwrap();
    h.app_mut()
        .runtime_mut(inspector)
        .unwrap()
        .set_focus(Some(root));
    Topology {
        h,
        toggled,
        inspector,
        _dispatcher: dispatcher,
    }
}

/// A frame of the inspected window, drawn as the platform draws a second window.
fn draw_inspector(h: &mut HeadlessHarness<WidgetApp>, inspector: WindowId) {
    let _ = h.now();
    h.app_mut().draw(inspector, &mut MockPainter::new(), WIN);
    let _ = h.app_mut().about_to_wait();
}

fn draw_main(h: &mut HeadlessHarness<WidgetApp>) {
    h.app_mut()
        .draw(WindowId::MAIN, &mut MockPainter::new(), WIN);
}

fn ring() -> Vec<(String, u64)> {
    let sub = current_subscriber_handle().expect("DevTools subscriber");
    let sub = sub.lock().expect("subscriber mutex");
    sub.records()
        .map(|r| (r.name.clone(), r.origin_window.raw()))
        .collect()
}

fn clear_ring() {
    current_subscriber_handle()
        .expect("DevTools subscriber")
        .lock()
        .expect("subscriber mutex")
        .clear();
}

fn switch_workspace(h: &mut HeadlessHarness<WidgetApp>, inspector: WindowId, digit: &str) {
    let modifiers = Modifiers::NONE
        .with_cmd(true)
        .with_alt(true)
        .with_accelerator(true);
    let key = Key::Character(digit.into());
    let _ = h.dispatch_event_to(
        inspector,
        &openapp_platform::input_recipe::KeyDown {
            key: key.clone(),
            modifiers,
            repeat: false,
        }
        .build(),
    );
    let _ = h.dispatch_event_to(
        inspector,
        &openapp_platform::input_recipe::KeyUp { key, modifiers }.build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            draw_inspector(h, inspector);
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=production-topology-ring-witness; mechanism=trace origin stamped at emission through the drivers' per-window door + the app's per-window iteration; on_trace drops the inspector by identity
#[test]
fn the_inspector_never_records_itself() {
    on_main(|| {
        let Topology {
            mut h,
            toggled,
            inspector,
            ..
        } = topology();
        draw_main(&mut h);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        let mut leg = |name: &str,
                       h: &mut HeadlessHarness<WidgetApp>,
                       act: &dyn Fn(&mut HeadlessHarness<WidgetApp>)| {
            clear_ring();
            act(h);
            let got = ring();
            if !got.is_empty() {
                failures.push(format!(
                    "{name}: the inspected ring gained {} records: {got:?}",
                    got.len()
                ));
            }
        };
        leg("idle, 5 frames", &mut h, &|h| {
            for _ in 0..5 {
                draw_inspector(h, inspector);
            }
        });
        leg("keyboard workspace switch", &mut h, &|h| {
            switch_workspace(h, inspector, "2")
        });
        leg("hover over the inspector", &mut h, &|h| {
            let _ = h.dispatch_event_to(
                inspector,
                &openapp_platform::input_recipe::MouseMove::new(Point::new(400.0, 300.0)).build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    draw_inspector(h, inspector);
                }
            };
        });

        // A real write in the inspected app: a click on its toggle.
        let toggle = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let id = rt.find(openapp_platform::query::Query::type_name("ToggleButton"))[0];
            rt.bounds_for_test_support()
                .get(id)
                .expect("toggle laid out")
        };
        let at = Point::new(
            toggle.origin.x + toggle.size.width / 2.0,
            toggle.origin.y + toggle.size.height / 2.0,
        );
        clear_ring();
        let press = |down: bool| {
            if down {
                openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            } else {
                openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            }
        };
        let _ = h.dispatch_event_to(WindowId::MAIN, &press(true));
        let _ = h.dispatch_event_to(WindowId::MAIN, &press(false));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        draw_main(&mut h);
        assert!(
            toggled.peek(),
            "premise: the click toggled the inspected app's signal"
        );
        let got = ring();
        if got.is_empty() {
            failures
                .push("a write in the inspected app: the ring holds none of its records".into());
        }
        let foreign: Vec<_> = got
            .iter()
            .filter(|(_, o)| *o != WindowId::MAIN.raw().get())
            .collect();
        if !foreign.is_empty() {
            failures.push(format!(
                "a write in the inspected app: {} of {} records do not carry origin MAIN: {foreign:?}",
                foreign.len(),
                got.len()
            ));
        }
        assert!(failures.is_empty(), "[w5-78]\n{}", failures.join("\n"));
    });
}
