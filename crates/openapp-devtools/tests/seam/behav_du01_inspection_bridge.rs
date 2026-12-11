//! du-01 — the DevTools **inspection bridge** (`openapp_widget::devtools_bridge`).
//!
//! OBSERVABLE (the genuine downstream effects the bridge must produce, never
//! the bridge's own counters): an inspected `WidgetApp` under `HeadlessHarness`
//! with `install_devtools_with` reacts to bridge REQUESTS and publishes bridge
//! SNAPSHOTS that match the harness's own view of the SAME frame.
//!
//!  (a) `request(SystemTheme(dark))` repaints the inspected window's backdrop
//!      to the dark theme's `background` token (the `subscribe_theme` cascade →
//!      `clear_color`), and `SystemTheme(light)` back — a real pixel flip.
//!  (b) `request(AccessibilityPrefs{reduce_motion:true})` makes a switch toggled
//!      afterwards SNAP (its thumb-slide spring does not animate) — the genuine
//!      reduce-motion downstream effect on the live spring.
//!  (c) `request(PowerPaused{true})` freezes the inspected window so no new frame
//!      is published while a caret-blink timer is live; `paused:false` resumes.
//!  (d) `request(FrameReports{enabled:true})` + a click publishes a `FrameRecord`
//!      whose `report` names the dispatched event, counts >=1 signal write, has a
//!      positive `duration`, and equals `h.last_frame()` field-for-field on the
//!      probe facts (one shared drain — lockstep with the harness).
//!  (e) `request(AxSnapshot{enabled})` lists the "Increment" button with bounds
//!      equal to `h.widget_bounds`; `request(AxPerform{Press})` then a tick
//!      increments the bound counter `Signal` and re-renders the count label.
//!  (f) `request(TabOrder{enabled})` publishes a `tab_order()` equal to
//!      `h.tab_order()` and a `focused_widget()` that tracks `h.click(field)`.
//!  (g) With no demand enabled, `frame_records()` stays empty across 50 ticks
//!      (the idle / cost contract).
//!
//! AP#18: reverting the du-01 production commit (the `WidgetApp` per-frame
//! drain/apply/publish wiring + the runtime gate-lifts) — keeping this witness —
//! turns every arm RED at its genuine assertion (theme does not flip, the switch
//! animates, frames keep publishing while paused, `frame_records()` is empty,
//! the counter stays 0, `tab_order()` is empty).
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::time::Duration;

use openapp_devtools::{install_devtools_with, DevToolsConfig};
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{AxGesture, WindowId};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{button, column, container, text_field, Switch};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 260.0,
    height: 220.0,
};

/// A distinctive static container fill (so the framedump shows the tree); the
/// theme arm samples the WINDOW BACKDROP corner, not this widget.
const PANEL_FILL: Color = Color::rgb(0x30, 0x60, 0xC0);

/// The reactive handles a built inspected app exposes to the witness.
struct Fixture {
    count: Signal<u32>,
    #[allow(dead_code)] // constructed to mirror the live fixture shape; not read by this probe
    sw_value: Signal<bool>,
}

/// Build the inspected `WidgetApp`: a container (static fill), a reactive count
/// `text`, an "Increment" `button` that writes `count`, a `switch` bound to
/// `sw_value`, and a `text_field` (focusable, caret blinks). Returns the app +
/// the reactive handles.
fn build() -> (WidgetApp, Fixture) {
    let count: Signal<u32> = Signal::new(0);
    let sw_value: Signal<bool> = Signal::new(false);

    let count_body = count.clone();
    let sw_body = sw_value.clone();
    let count_for_click = count.clone();
    let app = WidgetApp::new_once(move || {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
        WidgetApp::root(
            column()
                .child(
                    container()
                        .background(Paint::Solid(PANEL_FILL))
                        .width(openapp_style::Dimension::Px(120.0))
                        .height(openapp_style::Dimension::Px(28.0)),
                )
                .child(openapp_widgets::text!("Count: {}", count_body.get()))
                .child({
                    let increment = button("Increment");
                    let count = count_for_click.clone();
                    increment
                        .clicked()
                        .listen(move |_| count.update(|c| *c += 1));
                    increment
                })
                .child(Switch::new(sw_body.clone()))
                .child(field),
        )
    });
    (app, Fixture { count, sw_value })
}
fn switch_animating(h: &HeadlessHarness<WidgetApp>) -> bool {
    let id = h
        .app()
        .runtime(h.window_id())
        .and_then(|runtime| {
            runtime
                .find(openapp_platform::query::Query::type_name("Switch"))
                .first()
                .copied()
        })
        .expect("a Switch is mounted");
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let sw = (arena.get(id).unwrap() as &dyn std::any::Any)
        .downcast_ref::<Switch>()
        .expect("the Switch downcasts");
    sw.slide_animating_for_test()
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn within(a: u8, b: u8, tol: u8) -> bool {
    (a as i32 - b as i32).abs() <= tol as i32
}

/// The backdrop corner pixel (bottom-right, clear-color territory — no widget
/// paints there under the top-left column).
fn corner(h: &mut HeadlessHarness<WidgetApp>) -> [u8; 4] {
    h.pixel_at_logical(WIN.width - 4.0, WIN.height - 4.0)
}

// ── (a) SystemTheme → window backdrop pixel flips through subscribe_theme ──
#[test]
fn du01_system_theme_request_flips_window_backdrop() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, _fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let dark = rgb(Theme::dark().background);
        let light = rgb(Theme::light().background);
        assert_ne!(dark, light, "precondition: dark/light backgrounds differ");

        // Drive dark through the bridge → subscribe_theme cascade → clear_color.
        devtools_bridge::request(InspectRequest::SystemTheme(Some(Box::new(Theme::dark()))));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(
            &mut // UI evidence: dump the inspected window under the dark request.
        h,
            "devtools/du-01/theme_dark_260x220",
        )
        .expect("scenario dump");
        let px = corner(&mut h);
        assert!(
            within(px[0], dark[0], 8) && within(px[1], dark[1], 8) && within(px[2], dark[2], 8),
            "du-01 (a): request(SystemTheme(dark)) MUST repaint the backdrop to the \
             dark background token {dark:?} through the subscribe_theme cascade. Got {:?}. \
             AP#18: reverting the bridge apply leaves it unchanged → RED.",
            &px[..3]
        );

        devtools_bridge::request(InspectRequest::SystemTheme(Some(Box::new(Theme::light()))));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(&mut h, "devtools/du-01/theme_light_260x220")
            .expect("scenario dump");
        let px = corner(&mut h);
        assert!(
            within(px[0], light[0], 8) && within(px[1], light[1], 8) && within(px[2], light[2], 8),
            "du-01 (a): request(SystemTheme(light)) MUST repaint the backdrop back to the \
             light background token {light:?}. Got {:?}.",
            &px[..3]
        );
    });
}

// ── (b) AccessibilityPrefs{reduce_motion} → the switch spring SNAPS ────────
#[test]
fn du01_reduce_motion_request_snaps_the_switch_spring() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, _fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Ask the LIVE window for reduce-motion, then apply it (top-of-frame drain).
        // `AccessibilityPreferences` is `#[non_exhaustive]` (no cross-crate struct
        // literal); build via `default()` + the pub field.
        let mut prefs = AccessibilityPreferences::default();
        prefs.reduce_motion = true;
        devtools_bridge::request(InspectRequest::AccessibilityPrefs(Some(prefs)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Toggle the switch through the real pointer path AFTER reduce-motion is
        // live. reduce_motion is honored inside the spring's `animate_to`, so the
        // thumb SNAPS to ON — no animation.
        let sw_id = h
            .app()
            .runtime(h.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Switch"))
                    .first()
                    .copied()
            })
            .expect("Switch mounted");
        h.click(sw_id);
        assert!(
            !switch_animating(&h),
            "du-01 (b): with request(AccessibilityPrefs{{reduce_motion:true}}) applied, a \
             toggled switch MUST snap (spring not animating). AP#18: reverting the bridge \
             prefs apply leaves reduce_motion off → the spring animates → RED."
        );
    });
}

// ── (c) PowerPaused freezes frame publication while a blink timer is live ──
#[test]
fn du01_power_pause_stops_frame_publication() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, _fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Turn on frame reports and focus the field so a caret-blink timer is live.
        devtools_bridge::request(InspectRequest::FrameReports {
            window: WindowId::MAIN,
            enabled: true,
        });
        let field_id = h
            .app()
            .runtime(h.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("TextField mounted");
        h.click(field_id);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Pause power, then apply it with one forced tick.
        devtools_bridge::request(InspectRequest::PowerPaused {
            window: WindowId::MAIN,
            paused: true,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let baseline = devtools_bridge::frame_records().len();

        // Live-gated advances across ~2 blink intervals: the frozen blink asks
        // for no redraw, so no frame is painted → no record published.
        for _ in 0..14 {
            let _ = h.advance_live(Duration::from_millis(100));
        }
        assert_eq!(
            devtools_bridge::frame_records().len(),
            baseline,
            "du-01 (c): while request(PowerPaused{{true}}) holds, a frozen caret-blink must \
             leave frame_records() unchanged across live advances. AP#18: reverting the bridge \
             power apply keeps the blink running → new records → RED."
        );

        // Resume: the blink toggles again, driving real painted frames.
        devtools_bridge::request(InspectRequest::PowerPaused {
            window: WindowId::MAIN,
            paused: false,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let resumed_baseline = devtools_bridge::frame_records().len();
        let mut grew = false;
        for _ in 0..14 {
            let _ = h.advance_live(Duration::from_millis(100));
            if devtools_bridge::frame_records().len() > resumed_baseline {
                grew = true;
                break;
            }
        }
        assert!(
            grew,
            "du-01 (c): after request(PowerPaused{{false}}) the caret blink must resume and \
             publish new frame records."
        );
    });
}

// ── (d) FrameReports → a FrameRecord in lockstep with h.last_frame() ───────
#[test]
fn du01_frame_reports_publish_in_lockstep_with_harness() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        devtools_bridge::request(InspectRequest::FrameReports {
            window: WindowId::MAIN,
            enabled: true,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let button_id = h
            .app()
            .runtime(h.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Button"))
                    .first()
                    .copied()
            })
            .expect("Button mounted");
        let _ = h.click(button_id);
        assert_eq!(
            fx.count.peek(),
            1,
            "precondition: the click incremented the counter"
        );

        let records = devtools_bridge::frame_records();
        let newest = records
            .last()
            .expect("du-01 (d): a frame record was published on the click");
        assert!(
            newest.duration > Duration::ZERO,
            "du-01 (d): the record's measured frame duration must be positive; got {:?}",
            newest.duration
        );
        assert!(
            newest
                .report
                .events
                .iter()
                .any(|e| e.kind == "mouse_up" || e.kind == "mouse_down"),
            "du-01 (d): the record's report.events must name the click's event kind; got {:?}",
            newest.report.events
        );
        assert!(
            newest.report.signal_writes >= 1,
            "du-01 (d): the click wrote the counter signal, so signal_writes >= 1; got {}",
            newest.report.signal_writes
        );

        // Lockstep: the harness saw the SAME frame (its take_frame_report returns
        // the bridge's stashed report), so the probe facts match field-for-field.
        let harness = h
            .last_frame()
            .expect("du-01 (d): the harness reported the same frame");
        assert_eq!(
            newest.report.events, harness.events,
            "du-01 (d): bridge vs harness events must match (one shared drain)"
        );
        assert_eq!(
            newest.report.signal_writes, harness.signal_writes,
            "signal_writes lockstep"
        );
        assert_eq!(
            newest.report.effects_run, harness.effects_run,
            "effects_run lockstep"
        );
        assert_eq!(
            newest.report.layout_solved, harness.layout_solved,
            "layout_solved lockstep"
        );
        assert_eq!(
            newest.report.damage.len(),
            harness.damage.len(),
            "damage lockstep"
        );
        assert_eq!(
            newest.report.ax_builds, harness.ax_builds,
            "ax_builds lockstep"
        );
    });
}

// ── (e) AxSnapshot lists the button; AxPerform(Press) drives the counter ───
#[test]
fn du01_ax_snapshot_and_ax_perform_press() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        devtools_bridge::request(InspectRequest::AxSnapshot {
            window: WindowId::MAIN,
            enabled: true,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let snapshot = devtools_bridge::ax_snapshot();
        let hit = snapshot
            .iter()
            .find(|hit| hit.announced_label.as_deref() == Some("Increment"))
            .cloned()
            .expect("du-01 (e): the AX snapshot must list the Increment button");
        let button_id = hit.widget_id().expect("the button is a real widget node");
        assert_eq!(
            hit.bounds,
            h.widget_bounds(button_id),
            "du-01 (e): the snapshot bounds must equal the harness widget bounds"
        );

        // Drive the inbound AccessKit Press through the bridge.
        assert_eq!(fx.count.peek(), 0, "precondition: counter starts at 0");
        devtools_bridge::request(InspectRequest::AxPerform {
            window: WindowId::MAIN,
            target: hit.target,
            action: AxGesture::Press,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            fx.count.peek(),
            1,
            "du-01 (e): request(AxPerform{{Press}}) MUST route through the inbound AccessKit path \
             and increment the counter. AP#18: reverting the bridge ax apply leaves it 0 → RED."
        );
    });
}

// ── (f) TabOrder + focused_widget track the harness ────────────────────────
#[test]
fn du01_tab_order_and_focus_track_harness() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, _fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        devtools_bridge::request(InspectRequest::TabOrder {
            window: WindowId::MAIN,
            enabled: true,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            devtools_bridge::tab_order(),
            h.tab_order(),
            "du-01 (f): the bridge tab_order() must equal the harness tab order"
        );
        assert!(
            !devtools_bridge::tab_order().is_empty(),
            "du-01 (f): the focusable field/button/switch give a non-empty tab order"
        );

        let field_id = h
            .app()
            .runtime(h.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("TextField mounted");
        h.click(field_id);
        // Refresh the published focus snapshot after the click's frame.
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            devtools_bridge::focused_widget(),
            Some(field_id),
            "du-01 (f): focused_widget() must track the clicked field. Got {:?}",
            devtools_bridge::focused_widget()
        );
    });
}

// ── (g) idle contract — no demand, no records ──────────────────────────────
#[test]
fn du01_idle_publishes_no_frame_records() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        install_default_text_model_registry_factory();
        let (app, _fx) = build();
        let mut h = HeadlessHarness::new(app, WIN);
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 50;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            devtools_bridge::frame_records().is_empty(),
            "du-01 (g): with no FrameReports demand enabled, frame_records() must stay empty \
             across 50 ticks (the idle/cost contract). Got {} records.",
            devtools_bridge::frame_records().len()
        );
    });
}
