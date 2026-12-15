//! `text_field_bound(Signal<String>)` — two-way reactive binding witness.
//!
//! Covers the NEW `signal → field` direction (the reactive `effect` this
//! constructor installs) plus the feedback-loop guards. The `field → signal`
//! direction is exercised end-to-end through the real app + a real `TextInput`
//! event in `examples/settings-panel/tests/misc/frame_dump.rs`.
//!
//! ## Why this is a real regression witness (AP#18)
//!
//! Neuter the `signal → field` effect in `text_field_bound`
//! (`crates/openapp-widgets/src/text_field.rs`) — e.g. drop the `effect(...)`
//! wiring — and `signal_write_updates_bound_field` goes RED: after
//! `value.set("Grace")` + `SignalRuntime::flush()`, `handle.text()` stays at
//! the seeded `"Ada"` instead of following the signal.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text_field_bound};

#[test]
fn bound_field_seeds_from_signal() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = text_field_bound(value.clone());
        let handle = builder.handle();
        let _field = builder.build(); // owns the binding effect; keep alive

        assert_eq!(
            handle.text(),
            "Ada",
            "the bound field must display the signal's initial value"
        );
    });
}

#[test]
fn signal_write_updates_bound_field() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = text_field_bound(value.clone());
        let handle = builder.handle();
        let _field = builder.build(); // owns the binding effect; keep alive

        // signal → field: an external write must flow into the field's model.
        value.set("Grace".to_string());
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "Grace",
            "an external `value.set` must update the bound field (signal → field)"
        );

        // A second write must also land (the effect stays subscribed).
        value.set("Katherine".to_string());
        SignalRuntime::flush();
        assert_eq!(handle.text(), "Katherine");
    });
}

#[test]
fn signal_write_updates_bound_field_through_app_tick() {
    on_main(|| {
        // `openapp_widget::WidgetApp::new` (unlike the umbrella
        // `openapp::WidgetApp::new`) does not auto-install default factories,
        // so a field mounted in an arena needs the text-model registry.
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("Ada".to_string());
        let builder = text_field_bound(value.clone());
        let handle = builder.handle();
        let field = builder.build();
        let root = || WidgetApp::root(column().child(field));
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 100.0,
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
            "signal → field must work through the real app tick, not just explicit flush"
        );
    });
}

#[test]
fn field_edit_updates_signal() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let field = text_field_bound(value.clone()).build(); // owns the binding effect

        // Drive a real edit through the production TextInput convergence point
        // (`bump_version_and_publish` → fires the widget's `on_change`), which
        // `text_field_bound` wires to write the bound signal.
        assert!(field.append_for_test("!"));
        assert_eq!(
            value.peek(),
            "Ada!",
            "editing the bound field must update the signal (field → signal)"
        );
    });
}

#[test]
fn redundant_signal_write_is_idempotent() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = text_field_bound(value.clone());
        let handle = builder.handle();
        let _field = builder.build();

        // Writing the SAME text the field already shows is a no-op — the
        // `handle.text() != v` guard prevents a spurious re-`set_text` (the
        // guard that keeps the edit → signal → field cycle from looping).
        value.set("Ada".to_string());
        SignalRuntime::flush();
        assert_eq!(handle.text(), "Ada");
    });
}
