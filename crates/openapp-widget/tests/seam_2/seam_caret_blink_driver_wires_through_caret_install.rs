//! Focus-gated-blink RETIREMENT seam — `Caret::new` no longer registers a
//! blink driver in the animation registry.
//!
//! ## History
//!
//! P3.5 SA62 J4 originally wired a per-caret blink driver as an
//! `AnimationTickable` that `Caret::new` registered against the current
//! animation scope. That made the driver's `is_active()` unconditionally true
//! for the lifetime of every Caret, so `about_to_wait`'s animation fold returned
//! a perpetual 60 Hz wake for any app containing a text field (the W1/W2
//! framework-safety bug).
//!
//! The focus-gated-blink rewrite RETIRED that apparatus: `Caret::new` no longer
//! registers any tickable in the animation registry. The blink is now a
//! focus-gated 500 ms INTERVAL the runtime arms on focus-gain.
//!
//! ## What this seam now pins (anti-regression)
//!
//! Constructing a `Caret` inside the per-window animation scope must NOT grow
//! the animation registry — the retirement invariant. If a future change
//! re-registers the blink as an `AnimationTickable`, the perpetual-wake bug
//! returns; this seam catches it. The behavioral blink coverage lives in
//! `behav_caret_blink_2hz_when_focused.rs` (focus-gated, fires off
//! `advance_intervals`) and the production-mount witness
//! `behav_caret_blink_registers_through_production_insert_dyn.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_platform::WindowId;
use openapp_text::{Caret, TextModelId};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;

use openapp_test_worker::on_main;

#[test]
fn caret_new_does_not_register_in_animation_registry() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let len_before = runtime.animation_registry_len_for_test();

        // Construct a Caret inside the runtime's animation scope. Post-retirement
        // `Caret::new` installs NO blink apparatus at all — it does not touch the
        // animation registry; the blink is a focus-gated runtime interval.
        let _caret = runtime.scope_run(|| {
            Caret::new(TextModelId::from_token(
                openapp_widget::TextModelToken::new(1),
            ))
        });

        let len_after = runtime.animation_registry_len_for_test();
        assert_eq!(
            len_after, len_before,
            "RETIREMENT INVARIANT: Caret::new must NOT grow the animation \
             registry (the blink is a focus-gated timer, not an \
             AnimationTickable). registry len before={} after={} — a non-zero \
             delta means the perpetual-60Hz-wake blink driver came back.",
            len_before, len_after
        );
    });
}

#[test]
fn caret_drop_leaves_animation_registry_unchanged() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let len_before = runtime.animation_registry_len_for_test();
        {
            let _caret = runtime.scope_run(|| {
                Caret::new(TextModelId::from_token(
                    openapp_widget::TextModelToken::new(1),
                ))
            });
            let len_during = runtime.animation_registry_len_for_test();
            assert_eq!(
                len_during, len_before,
                "registry must stay at baseline while a Caret is live \
                 (blink is not an AnimationTickable)"
            );
        }
        // Caret dropped — still baseline.
        let len_after = runtime.animation_registry_len_for_test();
        assert_eq!(
            len_after, len_before,
            "registry must remain at baseline after Caret drop: before={} after={}",
            len_before, len_after
        );
    });
}
