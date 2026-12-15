//! `rich_text_area_bound(Signal<String>)` — two-way reactive PLAINTEXT
//! binding witness.
//!
//! Covers the `signal → area` direction (the `signal → area` reactive effect
//! this constructor installs) AND the `edit → signal` direction (the second
//! effect subscribed to the observation plaintext), plus the feedback-loop
//! guards, the repaint-threading contract, and a MULTI-LINE round-trip (the
//! area behavioral contrast with the single-line field: `Enter` inserts `\n`,
//! and newlines cross the binding intact).
//!
//! ## Why these are real regression witnesses (AP#18)
//!
//! - Neuter the `signal → area` effect in `rich_text_area_bound`
//!   (`crates/openapp-widgets/src/rich_text_area.rs` — the `sync` `root_effect`
//!   that calls `set_text` + bumps `version`) and `signal_write_updates_area`
//!   / `..._through_app_tick` / `external_write_bumps_version` /
//!   `multiline_round_trip` go RED: after `value.set(...)` + flush,
//!   `handle.text()` stays at the seeded value and `version_for_test()` never
//!   advances.
//! - Neuter the `edit → signal` effect (the second `root_effect` subscribed to
//!   `handle.text_signal()` that writes `value`) and `area_edit_updates_signal`
//!   goes RED: a real edit through `append_for_test` (the production
//!   `bump_version_and_publish` commit convergence point) no longer reaches the
//!   signal.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, rich_text_area_bound};

#[test]
fn bound_area_seeds_from_signal() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = rich_text_area_bound(value.clone());
        let handle = builder.handle();
        let _area = builder.build(); // owns the binding effects; keep alive

        assert_eq!(
            handle.text(),
            "Ada",
            "the bound rich area must display the signal's initial value"
        );
    });
}

#[test]
fn signal_write_updates_area() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = rich_text_area_bound(value.clone());
        let handle = builder.handle();
        let _area = builder.build(); // owns the binding effects; keep alive

        // signal → area: an external write must flow into the area's model.
        value.set("Grace".to_string());
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "Grace",
            "an external `value.set` must update the bound rich area (signal → area)"
        );

        // A second write must also land (the effect stays subscribed).
        value.set("Katherine".to_string());
        SignalRuntime::flush();
        assert_eq!(handle.text(), "Katherine");
    });
}

#[test]
fn signal_write_updates_area_through_app_tick() {
    on_main(|| {
        // `openapp_widget::WidgetApp::new` does not auto-install default
        // factories, so an area mounted in an arena needs the text-model
        // registry.
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("Ada".to_string());
        let builder = rich_text_area_bound(value.clone());
        let handle = builder.handle();
        let area = builder.build();
        let root = || WidgetApp::root(column().child(area));
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 200.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The real app tick (which calls `SignalRuntime::flush()`), NOT an
        // explicit flush, must drive the binding effect.
        value.set("Grace".to_string());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            handle.text(),
            "Grace",
            "signal → area must work through the real app tick, not just explicit flush"
        );
    });
}

#[test]
fn area_edit_updates_signal() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let area = rich_text_area_bound(value.clone()).build(); // owns the binding effects

        // Drive a real edit through the production commit convergence point
        // (`append_for_test` → `bump_version_and_publish` → publishes the
        // observation plaintext Signal), which the `edit → signal` effect
        // `rich_text_area_bound` installs mirrors into the bound signal.
        assert!(area.append_for_test("!"));
        SignalRuntime::flush();
        assert_eq!(
            value.peek(),
            "Ada!",
            "editing the bound rich area must update the signal (edit → signal)"
        );
    });
}

#[test]
fn redundant_signal_write_is_idempotent() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = rich_text_area_bound(value.clone());
        let handle = builder.handle();
        let _area = builder.build();

        // Writing the SAME text the area already shows is a no-op — the
        // `handle.text() != v` guard prevents a spurious re-`set_text` (the
        // guard that keeps the edit → signal → area cycle from looping).
        value.set("Ada".to_string());
        SignalRuntime::flush();
        assert_eq!(handle.text(), "Ada");
    });
}

/// Multi-line round-trip (the area contrast with the single-line field). A
/// value carrying `\n` seeds intact; an external multi-line `value.set` flows
/// into the area intact (signal → area); and a real multi-line edit flows back
/// to the signal intact (edit → signal). Newlines must cross the binding in
/// BOTH directions.
#[test]
fn multiline_round_trip() {
    on_main(|| {
        let value = Signal::new("Line 1\nLine 2".to_string());
        let builder = rich_text_area_bound(value.clone());
        let handle = builder.handle();
        let area = builder.build();

        // Seeds the multi-line value intact (through the widget's model).
        assert_eq!(
            handle.text(),
            "Line 1\nLine 2",
            "the bound area must seed multi-line text (newlines) intact"
        );

        // signal → area: an external multi-line write flows into the model
        // intact (newlines preserved).
        value.set("A\nB\nC".to_string());
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "A\nB\nC",
            "an external multi-line `value.set` must flow into the area intact (signal → area)"
        );

        // edit → signal: a real edit appending a newline + text flows back
        // intact through the production commit point.
        assert!(area.append_for_test("\nD"));
        SignalRuntime::flush();
        assert_eq!(
            value.peek(),
            "A\nB\nC\nD",
            "a multi-line edit must round-trip newlines back to the signal (edit → signal)"
        );
    });
}

/// Repaint-threading witness (hard-problem #2). An external `value.set` must
/// advance the paint-subscribed `version` Signal — otherwise the area's content
/// changes but no re-layout/repaint is scheduled. A pixel dump CANNOT catch
/// this (the headless harness full-clears every tick, so a missing repaint
/// subscription is structurally invisible in pixels); this pins the explicit
/// `version` bump inside the `signal → area` effect.
#[test]
fn external_write_bumps_version() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = rich_text_area_bound(value.clone());
        let handle = builder.handle();
        let area = builder.build();

        let before = area.version_for_test();
        value.set("Grace".to_string());
        SignalRuntime::flush();
        let after = area.version_for_test();

        assert!(
            after > before,
            "an external `value.set` must bump the paint-subscribed `version` \
             Signal (before={before}, after={after}) so the area repaints"
        );
        assert_eq!(handle.text(), "Grace");
    });
}
