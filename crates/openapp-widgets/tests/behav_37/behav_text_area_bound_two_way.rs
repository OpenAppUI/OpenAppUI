//! `text_area_bound(Signal<String>)` — two-way reactive binding witness.
//!
//! Sibling of `behav_text_field_bound_two_way.rs`, adapted for the multi-line
//! [`TextArea`]. Covers the NEW `signal → area` direction (the reactive
//! `root_effect` this constructor installs) plus the feedback-loop guards, plus
//! the multi-line round-trip (`\n`-bearing text + an edit that appends past a
//! line break). The `area → signal` direction is exercised through the real
//! production commit convergence point (`append_for_test` → `publish_observation`
//! → the widget's `on_change`).
//!
//! ## Why these are real regression witnesses (AP#18)
//!
//! Neuter the `signal → area` effect in `text_area_bound`
//! (`crates/openapp-widgets/src/text_area.rs`) — e.g. drop the `root_effect(...)`
//! wiring — and `signal_write_updates_bound_area` goes RED: after
//! `value.set("Grace")` + `SignalRuntime::flush()`, `handle.text()` stays at the
//! seeded `"Ada"` instead of following the signal.
//!
//! Drop the `.on_change(..)` edit→signal wiring and `area_edit_updates_signal`
//! goes RED: `append_for_test("!")` mutates the model but never writes `value`.
//!
//! The `signal_write_repaints_via_caret_snapshot` witness pins hard-problem #2
//! (repaint threading): unlike TextField (which owns a `version` Signal the paint
//! subscribes to), TextArea's paint subscribes `observation.caret_snapshot`, which
//! `TextAreaHandle::set_text` → `publish_observation` already re-publishes. If the
//! bound effect's `set_text` stopped reaching that publish (or the effect were
//! removed), the paint-subscribed signal would not advance on an external write —
//! structurally invisible to a pixel dump (the headless harness full-clears every
//! tick), so this witness subscribes the signal directly.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text_area_bound};

#[test]
fn bound_area_seeds_from_signal() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = text_area_bound(value.clone());
        let handle = builder.handle();
        let _area = builder.build(); // owns the binding effect; keep alive

        assert_eq!(
            handle.text(),
            "Ada",
            "the bound area must display the signal's initial value"
        );
    });
}

#[test]
fn signal_write_updates_bound_area() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = text_area_bound(value.clone());
        let handle = builder.handle();
        let _area = builder.build(); // owns the binding effect; keep alive

        // signal → area: an external write must flow into the area's model.
        value.set("Grace".to_string());
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "Grace",
            "an external `value.set` must update the bound area (signal → area)"
        );

        // A second write must also land (the effect stays subscribed).
        value.set("Katherine".to_string());
        SignalRuntime::flush();
        assert_eq!(handle.text(), "Katherine");
    });
}

#[test]
fn signal_write_updates_bound_area_multiline() {
    on_main(|| {
        let value = Signal::new("first".to_string());
        let builder = text_area_bound(value.clone());
        let handle = builder.handle();
        let _area = builder.build();

        // The binding must round-trip text containing '\n' (multi-line).
        value.set("line one\nline two\nline three".to_string());
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "line one\nline two\nline three",
            "an external multi-line `value.set` must update the bound area verbatim"
        );
    });
}

#[test]
fn signal_write_updates_bound_area_through_app_tick() {
    on_main(|| {
        // `openapp_widget::WidgetApp::new` (unlike the umbrella
        // `openapp::WidgetApp::new`) does not auto-install default factories,
        // so an area mounted in an arena needs the text-model registry.
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("Ada".to_string());
        let builder = text_area_bound(value.clone());
        let handle = builder.handle();
        let area = builder.build();
        let root = || WidgetApp::root(column().child(area));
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
            "signal → area must work through the real app tick, not just explicit flush"
        );
    });
}

#[test]
fn area_edit_updates_signal() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let area = text_area_bound(value.clone()).build(); // owns the binding effect

        // Drive a real edit through the production commit convergence point
        // (`append_for_test` → `publish_observation` → fires the widget's
        // `on_change`), which `text_area_bound` wires to write the bound signal.
        assert!(area.append_for_test("!"));
        assert_eq!(
            value.peek(),
            "Ada!",
            "editing the bound area must update the signal (area → signal)"
        );
    });
}

#[test]
fn area_multiline_edit_updates_signal() {
    on_main(|| {
        let value = Signal::new("line one\nline two".to_string());
        let builder = text_area_bound(value.clone());
        let area = builder.build();

        // An edit on a lower line (append at the document end, which is on the
        // second line) must write back verbatim through the bound signal.
        assert!(area.append_for_test("!"));
        assert_eq!(
            value.peek(),
            "line one\nline two!",
            "a multi-line edit must update the signal preserving the earlier line break"
        );
    });
}

#[test]
fn signal_write_repaints_via_caret_snapshot() {
    on_main(|| {
        // Repaint-threading pin (hard-problem #2). TextArea's paint no longer
        // subscribes a re-published `caret_snapshot` mirror: that trigger was
        // REMOVED (docs/selection-text-inventory.md — TextArea's "obsolete use of
        // caret snapshots as a repaint trigger"). The paint + preparation now
        // subscribe `observation.render_version` (an adapter for
        // `TextModel::version()` that `publish_observation` bumps via
        // `set_if_changed` after model mutations); `caret_signal()` is the caret
        // BINDING and does NOT advance on an external text write. There is no
        // public `render_version` accessor (the dead-code-in-public-API rule
        // forbids adding one just for a test), so the contract — an external
        // `value.set` must REPAINT the bound area — is witnessed on the harness
        // (the sanctioned paint-count probe): a steady-state tick is idle
        // (`paint_ops == 0`); the tick after the write must repaint (`paint_ops >
        // 0`), because the bound effect's `set_text` → `publish_observation` bumps
        // the paint-subscribed `render_version`. RED if the signal→area effect
        // stops reaching `publish_observation` (then `render_version` never bumps
        // and the post-write tick stays idle) — structurally invisible to a pixel
        // dump, which is why this drives the runtime rather than a framebuffer.
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("Ada".to_string());
        let area = text_area_bound(value.clone()).build(); // owns the binding effect
        let root = || WidgetApp::root(column().child(area));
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

        // Settle the initial content so a steady-state tick idle-skips its paint.
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let _ = harness.tick();
        let idle = harness
            .last_frame()
            .expect("a frame report after tick")
            .paint_ops;
        assert_eq!(
            idle, 0,
            "[precondition] with nothing dirty the area's paint must idle-skip \
             (paint_ops == 0); got {idle}. A non-idle steady state would make the \
             post-write repaint assertion vacuous."
        );

        // External write → the bound `root_effect` runs on THIS tick's flush →
        // `handle.set_text` → `publish_observation` bumps `render_version` (the
        // paint-subscribed anchor) → the area repaints on the same tick.
        value.set("Grace".to_string());
        let _ = harness.tick();
        let after = harness
            .last_frame()
            .expect("a frame report after tick")
            .paint_ops;
        assert!(
            after > 0,
            "an external `value.set` must REPAINT the bound area: the paint-\
             subscribed `render_version` bumps through `publish_observation`, so \
             the tick after the write paints; got paint_ops {after}. Zero means \
             the signal→area effect never reached `publish_observation` (the \
             repaint-threading regression this pins)."
        );
    });
}

#[test]
fn redundant_signal_write_is_idempotent() {
    on_main(|| {
        let value = Signal::new("Ada".to_string());
        let builder = text_area_bound(value.clone());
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
