//! Mounted path exercise: theme radius changes must reach every field-chrome
//! operation, including state washes and outlines. The fixture forces each state
//! through the arena sidecar; it does not call widget paint helpers directly.
#![forbid(unsafe_code)]

use crate::surface_recorder::Recorder;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::PaintCall;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Style, Styleable, Theme};
use openapp_widget::{pseudo, Runtime, Widget};
use openapp_widgets::{
    combobox, date_picker, number_field, time_picker, toolbar, CalendarDate, Time,
};
use openapp_widgets_testkit::{on_main, test_box};

#[derive(Clone, Copy, Debug)]
enum Family {
    Combobox,
    NumberField,
    DatePicker,
    TimePicker,
    ToolbarOverflow,
}

fn target(family: Family, rect: Rect) -> bool {
    match family {
        Family::ToolbarOverflow => rect.size.width == 32.0 && rect.size.height == 22.0,
        _ => rect.size.width > 100.0,
    }
}

fn probe(family: Family, explicit_radius: Option<f32>) {
    on_main(move || {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let disabled = Signal::new(false);
        let widget = runtime.scope_run(|| -> Box<dyn Widget> {
            match family {
                Family::Combobox => {
                    let widget =
                        combobox::<String>(Signal::new(String::new())).disabled(disabled.clone());
                    Box::new(match explicit_radius {
                        Some(radius) => widget.style(Style::default().with_corner_radius(radius)),
                        None => widget,
                    })
                }
                Family::NumberField => {
                    Box::new(number_field(Signal::new(Some(1.0_f64))).disabled(disabled.clone()))
                }
                Family::DatePicker => Box::new(
                    date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13))))
                        .disabled(disabled.clone()),
                ),
                Family::TimePicker => Box::new(
                    time_picker(Signal::new(Time::from_hms(12, 30, 0))).disabled(disabled.clone()),
                ),
                // Deliberately overfill the toolbar so its own overflow surface paints.
                Family::ToolbarOverflow => Box::new(
                    toolbar()
                        .child(test_box(240.0, 28.0))
                        .child(test_box(240.0, 28.0))
                        .child(test_box(240.0, 28.0)),
                ),
            }
        });
        let (root, _) = runtime.insert_dyn_scoped(widget);
        runtime.set_root(root);
        let mut theme = Theme::light();
        let theme_signal = Signal::new(theme.clone());
        runtime.subscribe_theme(theme_signal.clone());
        let mut failures = Vec::new();
        let mut baseline_rect = None;
        SignalRuntime::flush();
        runtime.layout(Size {
            width: 400.0,
            height: 100.0,
        });
        // The toolbar's overflow trigger owns its pointer/focus state; keep
        // the same wash and radius assertions by exercising that
        // arena-resident node.
        let interaction_root = if matches!(family, Family::ToolbarOverflow) {
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena
                .get(root)
                .expect("toolbar root")
                .children(&mut children);
            let chips: Vec<_> = children
                .into_iter()
                .filter(|id| {
                    arena.get(*id).expect("resident child").type_name() == "ToolbarOverflowChip"
                })
                .collect();
            assert_eq!(chips.len(), 1, "exactly one overflow trigger");
            chips[0]
        } else {
            root
        };
        for (state, bits) in [
            ("rest", 0),
            ("hover", pseudo::HOVER),
            ("focus", pseudo::FOCUS),
            ("pressed", pseudo::PRESSED),
            ("disabled", pseudo::DISABLED),
        ] {
            for radius in [4.0, 9.0, 0.0, 6.0, -1.0, f32::NAN, f32::INFINITY] {
                theme.radius.md = radius;
                theme_signal.set(theme.clone());
                disabled.set(state == "disabled");
                // This raw Runtime subject dispatches without hidden paint ticks.
                runtime.blur();
                runtime.dispatch_event(&openapp_platform::UiEvent::MouseLeave);
                SignalRuntime::flush();
                runtime.apply_pending_signal_dirty();
                runtime.layout(Size {
                    width: 400.0,
                    height: 100.0,
                });
                let bounds = runtime
                    .bounds_for_test_support()
                    .get(root)
                    .expect("control bounds");
                let pointer_bounds = if matches!(family, Family::ToolbarOverflow) {
                    (runtime.arena().get(root).unwrap() as &dyn std::any::Any)
                        .downcast_ref::<openapp_widgets::Toolbar>()
                        .expect("declared Toolbar fixture")
                        .overflow_chip_rect_for_test()
                        .expect("actual overflow pill")
                } else {
                    bounds
                };
                let point = openapp_geo::Point::new(
                    pointer_bounds.origin.x + pointer_bounds.size.width * 0.5,
                    pointer_bounds.origin.y + pointer_bounds.size.height * 0.5,
                );
                if bits & pseudo::HOVER != 0 {
                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: point,
                            modifiers: openapp_platform::Modifiers::default(),
                        }
                        .build(),
                    );
                }
                if bits & pseudo::FOCUS != 0 {
                    let owner = std::iter::once(interaction_root)
                        .chain(runtime.descendants(interaction_root))
                        .find(|id| runtime.arena().get(*id).is_some_and(|w| w.is_focusable()));
                    if let Some(owner) = owner {
                        runtime.set_focus(Some(owner));
                    }
                }
                if bits & pseudo::PRESSED != 0 {
                    // Exercise the field's real held-pointer recipient.
                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: point,
                            button: openapp_platform::MouseButton::Left,
                            modifiers: openapp_platform::Modifiers::default(),
                            click_count: 1,
                        }
                        .build(),
                    );
                }
                SignalRuntime::flush();
                let mut painter = Recorder::default();
                runtime.paint(&mut painter);
                if bits & pseudo::PRESSED != 0 {
                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: point,
                            button: openapp_platform::MouseButton::Left,
                            modifiers: openapp_platform::Modifiers::default(),
                        }
                        .build(),
                    );
                    runtime.dismiss_topmost_popup(openapp_widget::PopupDismissReason::Escape);
                }

                let fills: Vec<_> = painter
                    .mock
                    .calls
                    .iter()
                    .filter_map(|call| match call {
                        PaintCall::FillRrect { rect, radius, .. }
                            if target(family, *rect)
                                && baseline_rect.is_none_or(|owner| owner == *rect) =>
                        {
                            Some((*rect, *radius))
                        }
                        _ => None,
                    })
                    .collect();
                assert!(
                    !fills.is_empty(),
                    "{family:?}/{state}: target surface was not exercised; {:?}",
                    painter.mock.calls
                );
                let rect = fills[0].0;
                if let Some(previous) = baseline_rect {
                    assert_eq!(
                        rect, previous,
                        "decorative radius must not move the control"
                    );
                } else {
                    baseline_rect = Some(rect);
                }
                let expected = explicit_radius.unwrap_or(openapp_geo::finitize_length(radius));
                for (_, actual) in &fills {
                    if *actual != expected {
                        failures.push(format!(
                            "{state}/theme={radius}: fill expected {expected}, got {actual}"
                        ));
                    }
                }
                // focus-outline — the focus RING is a concentric stroke OUTSIDE
                // the control: its radius must follow the consumed radius too
                // (`Outline::ring_rect`, pill stays pill). Checked on its own;
                // it is not the frame outline the rest of this probe reads.
                let ring = openapp_style::defaults::focus_outline(&theme);
                let (ring_rect, ring_radius) = ring.ring_rect(
                    rect,
                    explicit_radius.unwrap_or(openapp_geo::finitize_length(radius)),
                );
                let is_ring = |width: f32, path: Rect| {
                    width == ring.stroke_width()
                        && (path.origin.x - ring_rect.origin.x).abs() <= 1.0
                        && (path.size.width - ring_rect.size.width).abs() <= 2.0
                };
                for (path, actual, _, stroke) in &painter.strokes {
                    if is_ring(stroke.width, *path) && *actual != ring_radius {
                        failures.push(format!(
                            "{state}/theme={radius}: focus ring radius expected {ring_radius} \
                             (concentric), got {actual}"
                        ));
                    }
                }
                let strokes: Vec<_> = painter
                    .strokes
                    .iter()
                    .filter(|(path, _, _, stroke)| !is_ring(stroke.width, *path))
                    .filter(|(path, _, _, stroke)| {
                        // Inside-border centerlines use the fill's outer silhouette.
                        let expected_path = openapp_geo::ContentInsets::new(
                            openapp_geo::Insets::uniform(stroke.width * 0.5),
                        )
                        .content_rect(rect);
                        *path == expected_path
                            || (matches!(family, Family::Combobox) && target(family, *path))
                    })
                    .map(|(_, radius, _, stroke)| (*radius, stroke.width))
                    .collect();
                // The overflow pill has no default frame border; its real
                // trigger owns the separately checked concentric focus ring.
                // Other fields always draw their frame outline.
                let requires_outline = if matches!(family, Family::ToolbarOverflow) {
                    false
                } else {
                    explicit_radius.is_none()
                };
                if requires_outline && strokes.is_empty() {
                    failures.push(format!(
                        "{state}/theme={radius}: no rounded outline consumed the radius"
                    ));
                }
                for (actual, width) in strokes {
                    // Family 3: the Combobox's border is the one trigger
                    // chrome's band (it stroked a centred snapped rrect before),
                    // so it follows the fill exactly like its siblings.
                    let expected = (rect.normalized_corner_radius(expected) - width * 0.5).max(0.0);
                    if actual != expected {
                        failures.push(format!(
                            "{state}/theme={radius}: outline expected {expected}, got {actual}"
                        ));
                    }
                }
                // The default hover/pressed path must emit an extra wash, rather
                // than this test accidentally validating only the resting fill.
                // (Family 3: NumberField's field box is the text family's — no
                // pointer rungs, so a stamped HOVER / PRESSED adds no wash; the
                // Combobox joined the text family in card `w3-33`.)
                if explicit_radius.is_none()
                    && matches!(family, Family::ToolbarOverflow)
                    && matches!(state, "hover" | "pressed")
                {
                    assert!(
                        fills.len() >= 2,
                        "{family:?}/{state}: interaction wash not exercised"
                    );
                }
            }
        }
        drop(runtime);
        SignalRuntime::flush();
        assert!(
            failures.is_empty(),
            "{family:?} radius consumption:\n{}",
            failures.join("\n")
        );
    });
}

#[test]
fn combobox_default_radius_tracks_live_theme_in_all_states() {
    probe(Family::Combobox, None);
}
#[test]
fn number_field_radius_tracks_live_theme_in_all_states() {
    probe(Family::NumberField, None);
}
#[test]
fn date_picker_radius_tracks_live_theme_in_all_states() {
    probe(Family::DatePicker, None);
}
#[test]
fn time_picker_radius_tracks_live_theme_in_all_states() {
    probe(Family::TimePicker, None);
}
#[test]
fn toolbar_overflow_radius_tracks_live_theme_in_all_states() {
    probe(Family::ToolbarOverflow, None);
}
#[test]
fn combobox_explicit_radius_wins_over_live_theme() {
    probe(Family::Combobox, Some(7.0));
}
#[test]
fn combobox_explicit_square_wins_over_live_theme() {
    probe(Family::Combobox, Some(0.0));
}
