//! **`labeled(..)` names every control it wraps** (card `w5-08`).
//!
//! `labeled("Label", control)` wires a label-association edge from the control
//! to the label node, so AT announces the control by the visible label (the
//! web's `<label for=…>`). The edge used to be stored IN the widget, through a
//! hook pair only ten widgets override: for every other widget the arena
//! funnel forwarded into a default no-op, and `labeled(..)` wired NOTHING.
//! The edge now lives in the arena, for every widget.
//!
//! The observable: every focusable AX node a labeled roster control publishes
//! is announced by a name (its own, or the label's through the relation). An
//! unnamed focusable node under `labeled(..)` is the lost association.
//!
//! RED before w5-08: the unnamed controls whose widget ignored the edge
//! (Slider, RangeSlider, Dial, Switch, Dropdown, ColorWell, …).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::app::AxTarget;
use openapp_widget::WidgetApp;

use crate::common::on_main;
use crate::style_support::roster::roster;

const LABEL: &str = "Field label";

#[test]
fn labeled_names_every_control_it_wraps() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in roster() {
            let build = case.build;
            let app =
                WidgetApp::new(move || WidgetApp::root(openapp_widgets::labeled(LABEL, build())));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 640.0,
                    height: 520.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            for hit in h.ax_hits() {
                if !matches!(hit.target, AxTarget::Widget(_))
                    || !openapp_a11y::role_is_focusable(hit.node.role)
                {
                    continue;
                }
                if hit.announced_label.as_deref().is_none_or(str::is_empty) {
                    offenders.push(format!(
                        "{}: its {:?} node is unnamed under labeled(\"{LABEL}\", ..) — the \
                         label edge was lost",
                        case.name, hit.node.role
                    ));
                }
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} labeled control(s) publish an unnamed focusable node:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
