//! **hu-08 — screen-reader driver (`ax_press`, `ax_set_value`, `ax_focus`,
//! `ax_walk`, `assert_focusable_via_accessibility`).**
//!
//! AX was OBSERVABLE (`ax_hits`, `find_by_role`) but only DRIVABLE by a
//! synthesized pointer/keyboard. This witness pins the screen-reader driver to
//! its genuine downstream observables — the widget/model state a real
//! assistive-technology gesture would produce, routed through the SAME
//! production inbound-AccessKit path (`App::ax_perform` → the per-window action
//! router → `Runtime::tick` step-1a drain → the widget's own handler), never a
//! widget handler called directly:
//!
//! * **`ax_press("Increment")`** on a `button` wired to a `Signal<u32>`
//!   increments the SIGNAL exactly once — the spy is the bound model cell, not
//!   the router's own drained-count.
//! * **`ax_set_value("Volume", 0.75)`** on a `Slider` moves its bound
//!   `Signal<f32>` to the clamped value.
//! * **`ax_walk()`** over `column[button "A", field "Name", button "B"]`
//!   yields those labels in that reading order (depth-first document order).
//! * **`assert_focusable_via_accessibility`** checks enabled widget focus,
//!   fails naming "Ghost" when focus is declined, and deliberately passes
//!   the broken-activation probe. Actions require independent model assertions.
//!
//! Action checks read the model, callbacks, or published widget state.
//! Enqueue and delivery assertions diagnose routing; they do not establish
//! action success. The injected activation defect demonstrates that distinction.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support --test behav_43 \
//!   -E "test(behav_headless_screen_reader::)"
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{AccessibilityNode, AxRole, PaintCtx, Renderable, Widget};
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, column, text_field, Slider};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SIZE: Size = Size {
    width: 320.0,
    height: 240.0,
};

// ════════════════════════════════════════════════════════════════════════
// ax_press — activate a button through the inbound-AccessKit "press" path.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn ax_press_increments_the_bound_signal_exactly_once() {
    on_main(|| {
        // The SPY is a caller-owned model `Signal<u32>` the button's on_click
        // bumps — not the router's drained-count, not the click handler's own
        // return.
        let count: Signal<u32> = Signal::new(0);
        let count_for_btn = count.clone();
        let mut h = common::mount(SIZE, move || {
            let count = count_for_btn.clone();
            column().child({
                let __w = button("Increment");
                __w.clicked().listen(move |_| {
                    count.set(count.peek() + 1);
                });
                __w
            })
        });

        assert_eq!(count.peek(), 0, "seed: the bound signal starts at 0");

        // A screen-reader "press" — routed through the production inbound path,
        // NOT a widget handler called directly.
        let enqueued = h.ax_press("Increment");
        assert!(
            enqueued.is_ok(),
            "the Increment button resolves to a routable node"
        );
        assert_eq!(
            count.peek(),
            1,
            "ax_press must fire the button's on_click exactly once (0 -> 1)"
        );

        // A SECOND press advances it exactly once more — no double-fire, no
        // stuck queue.
        let _ = h.ax_press("Increment");
        assert_eq!(
            count.peek(),
            2,
            "a second ax_press advances the signal exactly once more (1 -> 2)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ax_set_value — move a slider's bound Signal<f32> through inbound SetValue.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn ax_set_value_moves_the_slider_signal() {
    on_main(|| {
        let value: Signal<f32> = Signal::new(0.0);
        let value_for_slider = value.clone();
        let mut h = common::mount(SIZE, move || {
            column().child(
                Slider::new(value_for_slider.clone())
                    .range(0.0, 1.0)
                    .accessibility_label("Volume"),
            )
        });

        assert_eq!(value.peek(), 0.0, "seed: the slider signal starts at 0.0");

        let enqueued = h.ax_set_value("Volume", 0.75);
        assert!(enqueued, "the Volume slider resolves to a routable node");
        assert_eq!(
            value.peek(),
            0.75,
            "ax_set_value must move the bound Signal<f32> to the clamped value"
        );

        // Over-range set clamps into [0, 1] — it does NOT escape the domain.
        let _ = h.ax_set_value("Volume", 9.0);
        assert_eq!(
            value.peek(),
            1.0,
            "ax_set_value(9.0) clamps to the slider's max (1.0)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ax_focus — an inbound Focus lands on the named control; a non-focusable
// target does not capture focus.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn ax_focus_moves_focus_to_the_named_control() {
    on_main(|| {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .accessibility_label("Name")
            .build();
        let mut h = common::mount(SIZE, move || {
            column().child(button("A")).child(field).child(button("B"))
        });
        let _ = h.tick();

        let a_id = h
            .find(openapp_platform::query::Query::label("A"))
            .unique_ax()
            .expect("button A publishes an AX node")
            .widget_id()
            .expect("button A is a real arena widget");
        let name_id = h
            .find(openapp_platform::query::Query::label("Name"))
            .unique_ax()
            .expect("the field publishes an AX node")
            .widget_id()
            .expect("the field is a real arena widget");

        // The spy is the runtime's real focus state, moved only through the
        // inbound Focus path.
        assert!(
            h.ax_focus("A"),
            "the inbound Focus request for A must be enqueued"
        );
        assert_eq!(
            h.focused_widget(),
            Some(a_id),
            "ax_focus(\"A\") must land focus on button A"
        );

        assert!(
            h.ax_focus("Name"),
            "the inbound Focus request for the field must be enqueued"
        );
        assert_eq!(
            h.focused_widget(),
            Some(name_id),
            "ax_focus(\"Name\") must move focus to the field"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ax_walk — reading order is the depth-first document order.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn ax_walk_yields_reading_order_labels() {
    on_main(|| {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .accessibility_label("Name")
            .build();
        let mut h = common::mount(SIZE, move || {
            column().child(button("A")).child(field).child(button("B"))
        });
        let _ = h.tick();

        // The named controls, in the order `ax_walk` reports them.
        let labels: Vec<String> = h
            .ax_walk()
            .into_iter()
            .filter_map(|hit| hit.announced_label)
            .collect();
        assert_eq!(
            labels,
            vec!["A".to_string(), "Name".to_string(), "B".to_string()],
            "ax_walk() over column[button A, field Name, button B] must yield \
             their labels in reading (document) order; got {labels:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// assert_focusable_via_accessibility — passes for a wired root, fails naming the
// planted unfocusable "Ghost".
// ════════════════════════════════════════════════════════════════════════

/// A button-SHAPED leaf that publishes a focusable `Button` role named
/// "Ghost" but declines focus (`is_focusable() == false`) — a role/behaviour
/// mismatch: it LOOKS operable to an AT walk yet a `Focus` action cannot land
/// on it.
struct Ghost;
impl Renderable for Ghost {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Ghost {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 24.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        false
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("Ghost".to_string())))
    }
}

#[test]
fn assert_focusable_passes_for_a_wired_root() {
    on_main(|| {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .accessibility_label("Name")
            .build();
        let mut h = common::mount(SIZE, move || {
            column().child(button("A")).child(field).child(button("B"))
        });
        // Every focusable control (both buttons + the field) is reachable by an
        // inbound Focus — no panic.
        common::assert_focusable_via_accessibility(&mut h);
    });
}

#[test]
fn assert_focusable_fails_naming_the_unfocusable_ghost() {
    on_main(|| {
        let mut h = common::mount(SIZE, move || {
            column().child(button("A")).child(Ghost).child(button("B"))
        });

        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            common::assert_focusable_via_accessibility(&mut h);
        }))
        .expect_err(
            "assert_focusable_via_accessibility must PANIC — the Ghost publishes a \
             focusable role but declines focus, so it is not focusable",
        );
        let msg = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(
            msg.contains("Ghost"),
            "the focus panic must NAME the failing control \"Ghost\"; \
             got: {msg:?}"
        );
    });
}

/// A focusable button with an injected activation defect. Both variants receive
/// the same inbound AX press; the broken variant deliberately ignores it.
struct ActivationProbe {
    activate: bool,
    delivered_releases: std::rc::Rc<std::cell::Cell<u32>>,
    count: Signal<u32>,
}

impl Renderable for ActivationProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ActivationProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 24.0,
        }))
    }
    // AX delivery counts the bound Click, not a synthesized pointer release; the
    // independent broken-model control stays.
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                self.delivered_releases
                    .set(self.delivered_releases.get() + 1);
                if self.activate {
                    self.count.set(self.count.peek() + 1);
                }
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("Activation probe".to_string())))
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        if matches!(
            event,
            openapp_platform::UiEvent::MouseUp {
                button: openapp_platform::MouseButton::Left,
                ..
            }
        ) {
            self.delivered_releases
                .set(self.delivered_releases.get() + 1);
            if self.activate {
                self.count.set(self.count.peek() + 1);
                return openapp_widget::EventResult::Handled;
            }
        }
        openapp_widget::EventResult::Ignored
    }
}

// SEAM-TEST-TAXONOMY: cell=hu-08 × L8; kind=mechanism-witness; mechanism=inbound AX Focus passes for both working and broken activation while AX Press plus the model oracle distinguishes them
#[test]
fn focus_check_does_not_verify_activation() {
    on_main(|| {
        // Sequential mounts: never keep two HeadlessHarnesses alive together.
        for activate in [true, false] {
            let count = Signal::new(0_u32);
            let delivered = std::rc::Rc::new(std::cell::Cell::new(0_u32));
            let widget = ActivationProbe {
                activate,
                delivered_releases: delivered.clone(),
                count: count.clone(),
            };
            let mut h = common::mount(SIZE, move || column().child(widget));
            let id = h
                .find(openapp_platform::query::Query::label("Activation probe"))
                .unique_ax()
                .expect("probe publishes a named AX node")
                .widget_id()
                .expect("probe is an arena widget");

            // This succeeds even when activation is broken: it proves focus only.
            common::assert_focusable_via_accessibility(&mut h);
            assert_eq!(h.focused_widget(), Some(id));
            assert_eq!(delivered.get(), 0, "the helper never attempted a press");
            assert_eq!(count.peek(), 0, "focus must not activate the control");

            // A successful enqueue is not proof of activation either. Require
            // delivery, then observe the application model independently.
            assert!(h.ax_press("Activation probe").is_ok());
            assert_eq!(delivered.get(), 1, "AX press reached the widget handler");
            assert_eq!(
                count.peek(),
                u32::from(activate),
                "only the working handler changes the application model"
            );
        }
    });
}

#[test]
fn ax_press_toggles_checkbox_and_switch_and_republishes_state() {
    on_main(|| {
        for switch in [false, true] {
            let value = Signal::new(false);
            let disabled = Signal::new(false);
            // State callbacks were replaced by observing the bound Signal.
            // Keep the guard alive; count_changes excludes its eager baseline.
            let (changes, _watch) = common::count_changes(&value);
            let v = value.clone();
            let d = disabled.clone();
            let mut h = common::mount(SIZE, move || {
                let control: Box<dyn Widget> = if switch {
                    Box::new(openapp_widgets::Switch::new(v).label("Toggle").disabled(d))
                } else {
                    Box::new(openapp_widgets::Checkbox::new("Toggle", v).disabled(d))
                };
                column().child(control)
            });
            for (expected, count) in [(true, 1), (false, 2)] {
                assert!(h.ax_press("Toggle").is_ok());
                assert_eq!(value.peek(), expected);
                assert_eq!(
                    changes.get(),
                    count,
                    "one state-change notification per press"
                );
                assert_eq!(
                    h.find(openapp_platform::query::Query::label("Toggle"))
                        .unique_ax()
                        .unwrap()
                        .node
                        .state
                        .checked,
                    Some(openapp_widget::AxToggle::from(expected))
                );
            }
            disabled.set(true);
            let _ = h.tick();
            assert!(
                h.find(openapp_platform::query::Query::label("Toggle"))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .disabled
            );
            let _ = h.ax_press("Toggle");
            assert!(!value.peek(), "disabled toggle must preserve the model");
            assert_eq!(
                changes.get(),
                2,
                "disabled toggle must not notify state observers"
            );
        }
    });
}

#[test]
fn disabled_button_and_slider_ignore_actions_then_recover() {
    on_main(|| {
        let disabled = Signal::new(true);
        let count = Signal::new(0);
        let value = Signal::new(0.25_f32);
        let d = disabled.clone();
        let c = count.clone();
        let v = value.clone();
        let mut h = common::mount(SIZE, move || {
            let run = button("Run").disabled(d.clone());
            run.clicked().listen(move |_| c.set(c.peek() + 1));
            column().child(run).child(
                Slider::new(v)
                    .range(0.0, 1.0)
                    .disabled(d)
                    .accessibility_label("Level"),
            )
        });
        for label in ["Run", "Level"] {
            assert!(
                h.find(openapp_platform::query::Query::label(label))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .disabled
            );
        }
        let _ = h.ax_press("Run");
        let _ = h.ax_set_value("Level", 0.75);
        assert_eq!(count.peek(), 0);
        assert_eq!(value.peek(), 0.25);
        disabled.set(false);
        let _ = h.tick();
        let _ = h.ax_press("Run");
        let _ = h.ax_set_value("Level", 0.75);
        assert_eq!(count.peek(), 1);
        assert_eq!(value.peek(), 0.75);
    });
}

#[test]
fn ax_press_resolves_radio_items_and_preserves_disabled_selection() {
    on_main(|| {
        let selected = Signal::new(10_i32);
        let disabled = Signal::new(false);
        let s = selected.clone();
        let d = disabled.clone();
        let mut h = common::mount(SIZE, move || {
            column().child(
                openapp_widgets::radio_group(s)
                    .option(10, "Small")
                    .option(20, "Large")
                    .disabled(d)
                    .accessibility_label("Size"),
            )
        });
        let hit = h
            .find(openapp_platform::query::Query::label("Large"))
            .unique_ax()
            .unwrap();
        assert!(matches!(
            hit.target,
            openapp_platform::AxTarget::Item { .. }
        ));
        assert!(h.ax_press("Large").is_ok());
        assert_eq!(
            selected.peek(),
            20,
            "item press selects its model value, not its index"
        );
        assert_eq!(
            h.find(openapp_platform::query::Query::label("Large"))
                .unique_ax()
                .unwrap()
                .node
                .state
                .checked,
            Some(openapp_widget::AxToggle::On),
            "the pressed radio item is the checked option (U6-2)"
        );
        disabled.set(true);
        let _ = h.tick();
        assert!(
            h.find(openapp_platform::query::Query::label("Small"))
                .unique_ax()
                .unwrap()
                .node
                .state
                .disabled
        );
        let _ = h.ax_press("Small");
        assert_eq!(
            selected.peek(),
            20,
            "disabled group rejects item activation"
        );
        disabled.set(false);
        let _ = h.tick();
        let _ = h.ax_press("Small");
        assert_eq!(selected.peek(), 10);
    });
}

#[test]
fn focus_walk_skips_disabled_fields_and_collection_items() {
    on_main(|| {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .disabled(true)
            .accessibility_label("Disabled field")
            .build();
        let mut h = common::mount(SIZE, move || {
            column().child(button("Anchor")).child(field).child(
                openapp_widgets::radio_group(Signal::new(0))
                    .option(0, "First")
                    .option(1, "Second"),
            )
        });
        common::assert_focusable_via_accessibility(&mut h);
        let anchor = h
            .find(openapp_platform::query::Query::label("Anchor"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        assert_eq!(h.focused_widget(), Some(anchor));
        let _ = h.ax_focus("Disabled field");
        assert_eq!(h.focused_widget(), Some(anchor));
    });
}
