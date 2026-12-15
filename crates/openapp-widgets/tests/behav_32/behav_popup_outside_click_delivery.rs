//! **Outside-click delivery policy + caret-on-dismiss behavioral witnesses.**
//!
//! Pins the three landed behaviors around what happens when an open popup is
//! dismissed by a click / Esc:
//!
//!  1. **`OutsideClickDelivery::ToInputs` delivers into a field** — a click PAST
//!     an open `Dropdown` into an adjacent `TextField` dismisses the list AND
//!     focuses the field (caret paint-gate on) in ONE click. AP#18: revert
//!     `Dropdown::build_dropdown_popup`'s `.deliver_outside_click_to_inputs()`
//!     (→ default `Eat`) and the 1st click no longer focuses the field.
//!
//!  2. **Dismiss restores the caret paint-gate** — after an Esc dismiss the
//!     runtime restores focus to the field that was focused before the popup
//!     opened AND flips its `pseudo::FOCUS` bit (the P3.5.7 caret paint-gate),
//!     so the caret paints again — no "typing works but the caret is gone".
//!     AP#18: revert `Runtime::dismiss_topmost_popup`'s
//!     `apply_focus_transition_pseudo_state(before_restore, after_restore)` and
//!     the restored field keeps focus routing but the FOCUS bit stays unset.
//!
//!  3. **An eaten dismiss is eaten WHOLE** — a click-away onto a BUTTON behind
//!     the popup closes it and does NOT activate the button (the paired MouseUp
//!     is swallowed, not just the MouseDown). AP#18: revert the
//!     `swallow_dismiss_mouse_up` arm/consume and the button fires on the
//!     dismissing click.
//!
//! Plus a guard that the DEFAULT policy is `Eat` (so popups do not
//! silently start delivering).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point, WindowId};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{OutsideClickDelivery, Sizable, WidgetApp};
use openapp_widgets::{button, column, container, dropdown, text_field, TextFieldHandle};

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// The real caret paint-gate (P3.5.7): the caret paints only when the field's
/// arena `pseudo::FOCUS` bit is set. Reads the production bit directly.
fn field_focus_bit(h: &HeadlessHarness<WidgetApp>, id: openapp_widget::WidgetId) -> bool {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    (rt.arena().pseudo_state_bits(id) & openapp_widget::pseudo::FOCUS) != 0
}

/// Field (top) + dropdown (below), `gap(0)`. The popup drops downward, so the
/// field stays uncovered — a click on it is a genuine outside-click.
fn field_and_dropdown() -> (
    WidgetApp,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let fb = text_field(model);
    let handle = fb.handle();
    let field = fb.build();

    let selected = Signal::<u8>::new(0);
    let dd = dropdown(selected).option(0u8, "Alpha").option(1u8, "Bravo");

    let field_well = openapp_widget::build_arena::paint_build(|| {
        container().width(200.0).height(40.0).body(field)
    });
    let dd_well =
        openapp_widget::build_arena::paint_build(|| container().width(200.0).height(40.0).body(dd));
    let root = move || WidgetApp::root(column().gap(0.0).child(field_well).child(dd_well));
    (WidgetApp::new_once(root), handle)
}

/// Field (anchor, top) / button (middle) / dropdown (bottom), `gap(0)`. The
/// button's `on_click` bumps `fired`. Popup drops below the dropdown, leaving
/// the button uncovered.
fn field_button_dropdown() -> (
    WidgetApp,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    Rc<Cell<u32>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::from("hi"));
    let fb = text_field(model);
    let handle = fb.handle();
    let field = fb.build();

    let fired = Rc::new(Cell::new(0u32));
    let fired_btn = Rc::clone(&fired);
    let btn = button("Go").width(200.0).height(40.0);
    // Owner ruling #1: the click is a one-shot; this helper RETURNS, so the
    // subscription is persisted into the owning scope rather than bound to a
    // local that would drop (and unsubscribe) on return.
    btn.clicked()
        .listen(move |_| fired_btn.set(fired_btn.get() + 1));

    let selected = Signal::<u8>::new(0);
    let dd = dropdown(selected).option(0u8, "Alpha").option(1u8, "Bravo");

    let field_well = openapp_widget::build_arena::paint_build(|| {
        container().width(200.0).height(40.0).body(field)
    });
    let btn_well = openapp_widget::build_arena::paint_build(|| {
        container().width(200.0).height(40.0).body(btn)
    });
    let dd_well =
        openapp_widget::build_arena::paint_build(|| container().width(200.0).height(40.0).body(dd));
    let root = move || {
        WidgetApp::root(
            column()
                .gap(0.0)
                .child(field_well)
                .child(btn_well)
                .child(dd_well),
        )
    };
    (WidgetApp::new_once(root), handle, fired)
}

// ─────────────────────────────────────────────────────────────────────────
// 1. ToInputs delivery — dropdown -> field in ONE click.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dropdown_dismiss_delivers_click_into_field_in_one_click() {
    common::on_main(|| {
        let (app, handle) = openapp_widget::build_arena::paint_build(field_and_dropdown);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field id");
        let fb = h.widget_bounds(field_id).expect("field bounds");
        let dd_click = Point::new(
            fb.origin.x + fb.size.width / 2.0,
            fb.origin.y + fb.size.height + 20.0,
        );

        h.click_at(dd_click);
        h.tick();
        assert_eq!(h.open_popup_count(), 1, "the dropdown opened its popup");

        // ONE click into the field: ToInputs delivers.
        h.click(field_id);
        h.tick();
        assert_eq!(h.open_popup_count(), 0, "the click dismissed the popup");
        assert_eq!(
            h.focused_widget(),
            Some(field_id),
            "ToInputs: the dismissing click FOCUSES the field in one click \
             (revert `.deliver_outside_click_to_inputs()` on the Dropdown popup → RED)"
        );
        assert!(
            field_focus_bit(&h, field_id),
            "the delivered click sets the field's caret paint-gate (`pseudo::FOCUS`)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 2. Fix B — an Esc dismiss restores the prior field's caret paint-gate.
//    Esc (not a click) isolates the dismiss-restore path from delivery.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn esc_dismiss_restores_caret_paint_gate_to_prior_field() {
    common::on_main(|| {
        let (app, handle) = openapp_widget::build_arena::paint_build(field_and_dropdown);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field id");
        let fb = h.widget_bounds(field_id).expect("field bounds");
        let dd_click = Point::new(
            fb.origin.x + fb.size.width / 2.0,
            fb.origin.y + fb.size.height + 20.0,
        );

        // Focus the field first — it becomes the popup's prior_focus.
        h.click(field_id);
        h.tick();
        assert!(
            field_focus_bit(&h, field_id),
            "field focused before opening the list"
        );

        h.click_at(dd_click);
        h.tick();
        assert_eq!(h.open_popup_count(), 1, "the dropdown opened");

        // Esc dismiss — restores prior focus to the field WITHOUT a click.
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();

        assert_eq!(h.open_popup_count(), 0, "Esc dismissed the popup");
        assert_eq!(
            h.focused_widget(),
            Some(field_id),
            "the prior field regains focus on dismiss"
        );
        assert!(
            field_focus_bit(&h, field_id),
            "the restored field's caret paint-gate (`pseudo::FOCUS`) is set — the caret \
             paints again (revert `dismiss_topmost_popup`'s \
             `apply_focus_transition_pseudo_state` on the restore → RED: focus routing \
             returns but the bit stays unset)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 3. Leg-3 — a click-away onto a button is eaten WHOLE (no activation).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dismiss_click_onto_button_is_fully_eaten_no_activation() {
    common::on_main(|| {
        let (app, handle, fired) = openapp_widget::build_arena::paint_build(field_button_dropdown);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field id");
        let fb = h.widget_bounds(field_id).expect("field bounds");
        let cx = fb.origin.x + fb.size.width / 2.0;
        // field 0..40, button 40..80, dropdown 80..120 (gap 0).
        let btn = Point::new(cx, fb.origin.y + fb.size.height + 20.0);
        let dd = Point::new(cx, fb.origin.y + fb.size.height + 60.0);

        h.click_at(dd);
        h.tick();
        assert_eq!(h.open_popup_count(), 1, "the dropdown opened");

        // Full click (down + up) on the button while the popup is open.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = btn;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = btn;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        assert_eq!(h.open_popup_count(), 0, "the click dismissed the popup");
        assert_eq!(
            fired.get(),
            0,
            "leg-3: the dismissing click is eaten WHOLE — the button does NOT fire \
             (revert the `swallow_dismiss_mouse_up` arm/consume → the MouseUp fires it → RED)"
        );

        // Control: a normal click (popup gone) DOES fire the button — proves the
        // counter works and the swallow was specific to the dismissing click.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = btn;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = btn;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            fired.get(),
            1,
            "a normal click (no popup) still fires the button"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 4. Default policy is Eat — popups do not silently start delivering.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn popup_default_outside_click_delivery_is_eat() {
    common::on_main(|| {
        let p = openapp_widget::Popup::new(container());
        assert_eq!(
            p.outside_click_delivery,
            OutsideClickDelivery::Eat,
            "a freshly-built Popup EATS its outside-click by default (NSPopover/NSMenu); \
             delivery is an explicit opt-in"
        );
    });
}
