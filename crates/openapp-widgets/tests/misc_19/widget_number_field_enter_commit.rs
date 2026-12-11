//! C2 / widgets-catalog-controls:C67 — NumberField commits on Enter.
//!
//! Per `docs/WIDGETS.md` §34 "State Model" (L1376): "On commit (Enter,
//! blur, stepper click, scroll), parses with locale ...; Out-of-range
//! values clamp on commit." The v0.1 widget wired the Scroll + MouseUp
//! (stepper) commit triggers but left the documented Enter (KeyDown)
//! trigger un-wired (`on_submit` was plumbed as a builder but
//! `Widget::handle` had no KeyDown arm, so pressing Enter never
//! invoked it).
//!
//! These witnesses drive a REAL `Widget::handle` call with a
//! synthetic `KeyDown(Enter)` `UiEvent` and assert the runtime effects:
//! `on_submit` fires with the committed value, `on_change` fires only
//! when the clamp-on-commit actually moved the bound value, the bound
//! `Signal<T>` reflects the clamped value, and a disabled field ignores
//! the Enter trigger entirely. All assertions read post-dispatch
//! runtime values (Signal `peek()`) — never source strings.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_platform::{Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{number_field, NumberField};

use common::on_main;

/// Drive a real `Widget::handle` call against the widget with a
/// freshly-constructed `EventCtx` — mirrors the production dispatch idiom
/// used by `spec_red_widgets_catalog_controls_5.rs::dispatch`.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-enter-fires-on-submit
#[test]
fn enter_keydown_fires_on_submit_with_committed_value() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(1.0));
        // `on_submit` spy: a `Signal<Option<f32>>` captured by move (the
        // `Send`-safe spy idiom this test family already uses for
        // `on_change` in `widget_number_field_scroll_step.rs`).
        let submitted: Signal<Option<f32>> = Signal::new(None);
        let submitted_writer = submitted.clone();
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(4.0).step(0.25);
        let _sub_field_submitted = field
            .submitted()
            .subscribe(move |v| submitted_writer.set(*v));

        let result = dispatch(&field, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            result,
            EventResult::Handled,
            "Enter KeyDown must be Handled by `Widget::handle` (WIDGETS.md §34 L1376)."
        );
        // `on_submit` fired with the post-clamp committed value (1.0 was
        // already in range, so it commits unchanged).
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        let got = submitted
            .peek()
            .expect("submitted() must fire on Enter KeyDown");
        assert!(
            (got - 1.0).abs() < 1e-5,
            "on_submit must receive the committed value 1.0; got {}",
            got
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-enter-clamps-on-commit
#[test]
fn enter_keydown_clamps_out_of_range_value_on_commit() {
    on_main(|| {
        // Start with an out-of-range bound value (9.0 > max 4.0). The
        // documented "clamp on commit" behavior must pull it back to max
        // (the bound Signal write — owner ruling #1, there is no `on_change`)
        // and fire on_submit with the clamped value.
        let value: Signal<Option<f32>> = Signal::new(Some(9.0));
        let bound = value.clone();
        let (changed, _watch) = common::watch_changes(&value);
        let submitted: Signal<Option<f32>> = Signal::new(None);
        let submitted_writer = submitted.clone();
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(4.0).step(0.25);
        let _sub_field_submitted = field
            .submitted()
            .subscribe(move |v| submitted_writer.set(*v));

        let result = dispatch(&field, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(result, EventResult::Handled);
        // Bound signal re-clamped to max on commit.
        assert!(
            (bound.peek().unwrap() - 4.0).abs() < 1e-5,
            "Enter commit must clamp out-of-range 9.0 to max 4.0; got {}",
            bound.peek().unwrap()
        );
        // The bound Signal was written because the clamp moved the value.
        let chg = *changed
            .borrow()
            .last()
            .expect("the bound Signal must be written when commit-clamp moves the value");
        let chg = chg.expect("a committed valid number is present");
        assert!((chg - 4.0).abs() < 1e-5, "written value {}", chg);
        // on_submit fires with the clamped value.
        let sub = submitted.peek().expect("on_submit must fire on Enter");
        assert!((sub - 4.0).abs() < 1e-5, "on_submit value {}", sub);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-enter-in-range-no-on-change
#[test]
fn enter_keydown_in_range_value_does_not_fire_on_change() {
    on_main(|| {
        // 2.5 is already in [0, 4]; committing must NOT register a
        // spurious value change (mirrors the scroll/stepper no-op-on-no-
        // change contract), but on_submit (the apply hook) still fires.
        let value: Signal<Option<f32>> = Signal::new(Some(2.5));
        let (changed, _watch) = common::count_changes(&value);
        let submitted: Signal<bool> = Signal::new(false);
        let submitted_writer = submitted.clone();
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(4.0).step(0.25);
        let _sub_field_submitted = field
            .submitted()
            .subscribe(move |_| submitted_writer.set(true));

        let result = dispatch(&field, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(result, EventResult::Handled);
        assert_eq!(
            changed.get(),
            0,
            "in-range Enter commit must NOT write the bound Signal (no value change)"
        );
        assert!(
            submitted.peek(),
            "Enter commit must always fire on_submit (the apply hook)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-enter-at-max-boundary-no-change
#[test]
fn enter_keydown_at_max_boundary_does_not_fire_on_change() {
    on_main(|| {
        // Value sits EXACTLY at max (4.0). The commit re-clamp is a no-op
        // (4.0.clamp(0,4) == 4.0), so on_change must NOT fire (the same-value
        // gate), but on_submit (the unconditional apply hook) still fires.
        let value: Signal<Option<f32>> = Signal::new(Some(4.0));
        let (changed, _watch) = common::count_changes(&value);
        let submitted: Signal<bool> = Signal::new(false);
        let submitted_writer = submitted.clone();
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(4.0).step(0.25);
        let _sub_field_submitted = field
            .submitted()
            .subscribe(move |_| submitted_writer.set(true));

        let result = dispatch(&field, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(result, EventResult::Handled);
        assert_eq!(
            changed.get(),
            0,
            "a commit at the exact max boundary must NOT write the bound Signal (no value change)"
        );
        assert!(
            submitted.peek(),
            "a boundary commit must still fire on_submit (the apply hook)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-disabled-blocks-enter
#[test]
fn disabled_field_ignores_enter_keydown() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(9.0));
        let bound = value.clone();
        let submitted: Signal<bool> = Signal::new(false);
        let submitted_writer = submitted.clone();
        let field: NumberField<f32> = number_field(value.clone())
            .min(0.0)
            .max(4.0)
            .step(0.25)
            .disabled(true);
        let _sub_field_submitted = field
            .submitted()
            .subscribe(move |_| submitted_writer.set(true));

        let result = dispatch(&field, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // Disabled fields ignore all input (the existing top-of-`handle`
        // guard) — Enter must NOT commit, clamp, or fire on_submit.
        assert_eq!(
            result,
            EventResult::Ignored,
            "disabled NumberField must Ignore the Enter KeyDown"
        );
        assert!(
            (bound.peek().unwrap() - 9.0).abs() < 1e-5,
            "disabled field must not clamp on Enter; got {}",
            bound.peek().unwrap()
        );
        assert!(
            !submitted.peek(),
            "disabled field must not fire on_submit on Enter"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-non-enter-key-ignored
#[test]
fn non_enter_keydown_is_ignored() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(1.0));
        let submitted: Signal<bool> = Signal::new(false);
        let submitted_writer = submitted.clone();
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(4.0).step(0.25);
        let _sub_field_submitted = field
            .submitted()
            .subscribe(move |_| submitted_writer.set(true));

        // A non-Enter key (Escape) is not a commit trigger.
        let result = dispatch(&field, &{
            let __w606_input_0 = Key::Escape;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            result,
            EventResult::Ignored,
            "non-Enter KeyDown must remain Ignored (only Enter commits)"
        );
        assert!(!submitted.peek(), "non-Enter key must not fire on_submit");
    });
}
