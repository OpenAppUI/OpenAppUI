//! WIDGETS.md §34 L1376 — NumberField out-of-range clamp shake.
//!
//! "Out-of-range values clamp on commit with a brief shake animation."
//! These witnesses drive the REAL commit path (the same `commit()` the
//! `KeyDown(Enter)` arm of `Widget::handle` invokes) and observe
//! the shake through the widget's `Animated<f32>` progress track:
//!
//! - a commit whose clamp actually MOVES the bound value launches the
//!   shake (the track exists and reports in-flight),
//! - a commit whose value is already in range launches NOTHING (no
//!   track is ever minted — the no-op-commit contract),
//! - a disabled field never shakes (the disabled gate precedes the
//!   clamp),
//! - a re-clamp re-launches the SAME track (no second mint — the
//!   lazily-minted-once contract).
//!
//! All assertions read post-dispatch runtime state via the
//! `shake_state_for_test` observer — never source strings (the c69
//! source-presence spec_red is the separate catalog witness).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_signals::Signal;
use openapp_widgets::number_field;

use common::on_main;

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-shake-launches-on-clamp-moved-commit
#[test]
fn out_of_range_commit_launches_shake() {
    on_main(|| {
        // Bound value 50.0 with [0, 10] bounds: commit clamps 50 → 10,
        // the clamp MOVES the value, the shake must launch.
        let value: Signal<Option<f32>> = Signal::new(Some(50.0));
        let field = number_field(value.clone()).min(0.0).max(10.0).step(1.0);

        assert!(
            field.shake_state_for_test().is_none(),
            "no shake track may exist before any clamp-moved commit"
        );

        field.commit_for_test();

        assert_eq!(
            value.peek().unwrap(),
            10.0,
            "commit must clamp 50.0 to max 10.0"
        );
        let (animating, _offset) = field
            .shake_state_for_test()
            .expect("clamp-moved commit must mint + launch the shake track");
        assert!(
            animating,
            "the shake must be IN FLIGHT immediately after the clamp-moved commit"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-in-range-commit-does-not-shake
#[test]
fn in_range_commit_does_not_shake() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(5.0));
        let field = number_field(value.clone()).min(0.0).max(10.0).step(1.0);

        field.commit_for_test();

        assert_eq!(
            value.peek().unwrap(),
            5.0,
            "in-range commit must not move the value"
        );
        assert!(
            field.shake_state_for_test().is_none(),
            "an in-range commit must NOT launch a shake (no track minted)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-disabled-field-never-shakes
#[test]
fn disabled_field_does_not_shake_on_commit() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(50.0));
        let field = number_field(value.clone())
            .min(0.0)
            .max(10.0)
            .step(1.0)
            .disabled(true);

        field.commit_for_test();

        assert_eq!(
            value.peek().unwrap(),
            50.0,
            "a disabled field's commit is a no-op (no clamp)"
        );
        assert!(
            field.shake_state_for_test().is_none(),
            "a disabled field must never shake"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-shake-track-relaunches-not-reminted
#[test]
fn second_clamp_relaunches_shake() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(50.0));
        let field = number_field(value.clone()).min(0.0).max(10.0).step(1.0);

        field.commit_for_test();
        assert!(field.shake_state_for_test().is_some());

        // Push the bound value out of range again (the caller-write
        // path) and re-commit: the SAME track re-launches.
        value.set(Some(-3.0));
        field.commit_for_test();

        assert_eq!(
            value.peek().unwrap(),
            0.0,
            "second commit must clamp -3.0 to min 0.0"
        );
        let (animating, _offset) = field
            .shake_state_for_test()
            .expect("the shake track persists across commits");
        assert!(animating, "the second clamp must re-launch the shake");
    });
}

/// A refused spelling is shown by the field itself: the same shake a clamped
/// value gets. The message stays on `input_error_signal` for the app to show.
#[test]
fn rejected_spelling_launches_shake() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(12.0));
        let field = number_field(value.clone()).min(0.0).max(100.0).step(1.0);
        let error = field.input_error_signal();

        field.set_text_for_test("7".to_string());
        field.commit_text_for_test();
        assert!(
            field.shake_state_for_test().is_none() && error.peek().is_none(),
            "an accepted in-range spelling does not shake"
        );

        field.set_text_for_test("abc".to_string());
        field.commit_text_for_test();
        assert!(error.peek().is_some(), "the refusal is reported");
        assert_eq!(value.peek(), Some(7.0), "the bound value is untouched");
        let (animating, _offset) = field
            .shake_state_for_test()
            .expect("a refused spelling must launch the shake");
        assert!(animating, "the shake is in flight right after the refusal");
    });
}
