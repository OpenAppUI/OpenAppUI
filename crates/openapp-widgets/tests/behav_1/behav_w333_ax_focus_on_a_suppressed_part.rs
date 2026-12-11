//! **Focus on a suppressed part is reported on the control that publishes**
//! (card `w3-33`).
//!
//! A control made of parts publishes ONE accessibility node for the whole
//! control and suppresses the internal part that actually holds keyboard
//! focus: `NumberField` publishes a `SpinButton` over its embedded
//! `TextField`, and `Combobox` publishes a `ComboBox` over its trigger's
//! `TextField`. Measured before the fix: with focus on the suppressed field the
//! runtime reported NO focused node (the window-root sentinel), so a screen
//! reader focused nothing — and the Combobox's field, still published, was
//! announced as an unnamed "text field".
//!
//! The rule: the node AT is told has focus is the focused widget's own node,
//! else its nearest ancestor that publishes one. Per naming style (none,
//! `.accessibility_label("Fruit")`, `labeled("Fruit", ..)`), Tab focus:
//!
//! 1. the published focus is the control's node (its role: `SpinButton` /
//!    `ComboBox`);
//! 2. it announces "Fruit" when named;
//! 3. its bounds are the CONTROL's box (the published node's rect), which
//!    contains the focused field.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::event::Key;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{column, combobox, labeled, number_field};

use crate::common::on_main;

fn fruits() -> openapp_widgets::Combobox<String> {
    combobox::<String>(Signal::new("Bravo".to_string()))
        .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
        .option_label(|s: &String| s.clone())
}

struct Case {
    name: &'static str,
    control: &'static str,
    role: AxRole,
    named: bool,
    build: fn() -> Box<dyn Widget>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "NumberField",
            control: "NumberField",
            role: AxRole::SpinButton,
            named: false,
            build: || Box::new(column().child(number_field(Signal::new(Some(5.0_f64))))),
        },
        Case {
            name: "NumberField .accessibility_label",
            control: "NumberField",
            role: AxRole::SpinButton,
            named: true,
            build: || {
                Box::new(
                    column().child(
                        number_field(Signal::new(Some(5.0_f64))).accessibility_label("Fruit"),
                    ),
                )
            },
        },
        Case {
            name: "NumberField labeled(..)",
            control: "NumberField",
            role: AxRole::SpinButton,
            named: true,
            build: || {
                Box::new(column().child(labeled("Fruit", number_field(Signal::new(Some(5.0_f64))))))
            },
        },
        Case {
            name: "Combobox",
            control: "Combobox",
            role: AxRole::ComboBox,
            named: false,
            build: || Box::new(column().child(fruits())),
        },
        Case {
            name: "Combobox .accessibility_label",
            control: "Combobox",
            role: AxRole::ComboBox,
            named: true,
            build: || Box::new(column().child(fruits().accessibility_label("Fruit"))),
        },
        Case {
            name: "Combobox labeled(..)",
            control: "Combobox",
            role: AxRole::ComboBox,
            named: true,
            build: || Box::new(column().child(labeled("Fruit", fruits()))),
        },
    ]
}

#[test]
fn focus_on_a_suppressed_part_is_reported_on_the_control() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        for case in cases() {
            let build = case.build;
            let app =
                WidgetApp::new(move || WidgetApp::root(build())).theme(Signal::new(Theme::light()));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 400.0,
                    height: 200.0,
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
            let _ = h.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let Some(focused) = h.focused_widget() else {
                out.push(format!("{}: Tab focused nothing (precondition)", case.name));
                continue;
            };
            let focused_rect = h.widget_bounds(focused);
            let (control, ax_focus) = {
                let rt = h
                    .app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime");
                let control = rt
                    .find(openapp_platform::query::Query::type_name(case.control))
                    .first()
                    .copied();
                // The activation snapshot — the whole tree an AT is given on
                // connect, focus included. (The incremental publish reads the
                // same rule, over the nodes it has published.)
                (control, rt.publish_full_ax_tree().into_accesskit().focus)
            };
            let Some(control) = control else {
                out.push(format!("{}: the control was not found", case.name));
                continue;
            };
            if ax_focus != accesskit::NodeId(control.raw().get()) {
                out.push(format!(
                    "{}: AT is told {ax_focus:?} has focus, not the control's node {:?} \
                     (keyboard focus is on {focused:?})",
                    case.name,
                    accesskit::NodeId(control.raw().get())
                ));
                continue;
            }
            let hit = h
                .ax_hits()
                .into_iter()
                .find(|hit| hit.widget_id() == Some(control));
            let Some(hit) = hit else {
                out.push(format!("{}: the control publishes no node", case.name));
                continue;
            };
            if hit.node.role != case.role {
                out.push(format!(
                    "{}: the focused node's role is {:?}, not {:?}",
                    case.name, hit.node.role, case.role
                ));
            }
            if case.named && hit.announced_label.as_deref() != Some("Fruit") {
                out.push(format!(
                    "{}: the focused node announces {:?}, not \"Fruit\"",
                    case.name, hit.announced_label
                ));
            }
            let box_rect = h.widget_bounds(control);
            let contains = match (box_rect, focused_rect) {
                (Some(b), Some(f)) => {
                    f.origin.x >= b.origin.x - 0.01
                        && f.origin.y >= b.origin.y - 0.01
                        && f.origin.x + f.size.width <= b.origin.x + b.size.width + 0.01
                        && f.origin.y + f.size.height <= b.origin.y + b.size.height + 0.01
                }
                _ => false,
            };
            let same = match (hit.bounds, box_rect) {
                (Some(a), Some(b)) => {
                    (a.origin.x - b.origin.x).abs()
                        + (a.origin.y - b.origin.y).abs()
                        + (a.size.width - b.size.width).abs()
                        + (a.size.height - b.size.height).abs()
                        <= 1.0
                }
                _ => false,
            };
            if !(contains && same) {
                out.push(format!(
                    "{}: the focused node's bounds {:?} are not the control's box {box_rect:?} \
                     holding the focused field {focused_rect:?}",
                    case.name, hit.bounds
                ));
            }
        }
        assert!(out.is_empty(), "{}", out.join("\n"));
    });
}
