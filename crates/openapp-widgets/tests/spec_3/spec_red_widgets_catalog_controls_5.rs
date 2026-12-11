//! SPEC-RED tests for chunk `widgets-catalog-controls#5`.
//!
//! Each test pins a DOCUMENTED-but-missing Phase 0-4 architecture
//! behavior/signature. Every test COMPILES today and FAILS today;
//! each turns GREEN when the owning widget is implemented per
//! `docs/WIDGETS.md` (the per-widget catalog that ARCHITECTURE.md §6
//! delegates the widget surface to).
//!
//! Findings covered:
//!   - widgets-catalog-controls:C3  — Text::font_family argument type
//!     (INVERTED to pin the canonical `impl Into<String>` per ARCH §9.5 /
//!     CRATES.md Crate 9 / SA27; the original `&str` pin was wrong-direction)
//!   - widgets-catalog-controls:C67 — NumberField commits on Enter

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_platform::{Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{number_field, NumberField};

// ───────────────────────────────────────────────────────────────────────
// widgets-catalog-controls:C3 — Text::font_family argument-type pin.
//
// INVERTED from the original wrong-direction SPEC-RED. The audit's first
// pass pinned `font_family(self, family: &str)` per the stale WIDGETS.md
// §1 L77 line, but the cross-doc resolution (PHASE1_GAP_RESOLUTION.md C3 /
// fix_doc) established the CANONICAL argument accepts any `impl Into<String>`:
//   - ARCHITECTURE.md §9.5 (L3769) + §5.6/P1.8.1 (L778)
//   - CRATES.md Crate 9 (L1840)
//   - the SA27 atomic-fold (matches font_size/color)
//
// phase7.1 UPDATE: the SA27 deferral of REACTIVE Text typography is lifted
// (parallel to phase6.6-D1 which widened font_size / color / font_weight to
// `impl Into<MaybeSignal<T>>`). `Text::font_family` now takes
// `impl Into<MaybeSignal<String>>` — a strict SUPERSET of the old ergonomic:
// `&str` (`From<&str> for MaybeSignal<String>`), an owned `String`
// (`From<T>`), AND a bound `Signal<String>` (`From<Signal<T>>`) all still
// compile. The guard's INTENT is unchanged — catch a narrowing back to the
// stale WIDGETS.md §1 L77 bare-`&str` form — so it now accepts EITHER the
// pre-phase7.1 `impl Into<String>` form OR the widened reactive
// `impl Into<MaybeSignal<String>>` form.
// ───────────────────────────────────────────────────────────────────────

// SPEC: Text::font_family(self, family: impl Into<MaybeSignal<String>>) — ARCH §9.5, CRATES.md Crate 9, SA27→phase7.1
#[test]
fn text_font_family_signature_takes_impl_into_string_per_arch_spec() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/text.rs"))
        .expect("read crates/openapp-widgets/src/text.rs");

    // Canonical argument is any `impl Into<String>`; phase7.1 widens it to the
    // reactive superset `impl Into<MaybeSignal<String>>` (still accepts `&str`
    // / `String` / `Signal<String>`). Accept EITHER form; a narrowing back to
    // a bare `&str` (the stale WIDGETS.md §1 L77 form) fails BOTH → RED.
    let has_canonical_signature = src
        .contains("fn font_family(self, family: impl Into<MaybeSignal<String>>)")
        || src.contains("fn font_family(mut self, family: impl Into<MaybeSignal<String>>)")
        || src.contains("fn font_family(self, family: impl Into<String>)")
        || src.contains("fn font_family(mut self, family: impl Into<String>)");

    assert!(
        has_canonical_signature,
        "ARCH §9.5 + CRATES.md Crate 9 + the SA27 atomic-fold (phase7.1 lift) \
         specify `Text::font_family` accepting `impl Into<String>` — widened by \
         phase7.1 to the reactive superset `impl Into<MaybeSignal<String>>`, but \
         src/text.rs does not declare a `font_family` builder taking either form \
         (a narrowing back to the stale WIDGETS.md §1 L77 `&str` form would break \
         the spec)."
    );
}

// ───────────────────────────────────────────────────────────────────────
// widgets-catalog-controls:C67 — NumberField commit-on-Enter.
//
// SPEC-RED: NumberField commits (parse+clamp+write) on Enter — ARCH/WIDGETS §34 L1376
//
// docs/WIDGETS.md §34 "State Model" (L1376): "On commit (Enter, blur,
// stepper click, scroll), parses with locale ...; Out-of-range values
// clamp on commit." The built widget
// (crates/openapp-widgets/src/number/mod.rs) wires only the Scroll and
// MouseUp (stepper) arms in `Widget::handle`; the Enter (KeyDown)
// commit trigger is NOT handled (the `on_submit` builder is documented
// as "does not yet wire keyboard-Enter dispatch"). Status=partial: the
// commit data-flow exists for scroll/stepper but is INCOMPLETE for the
// documented Enter trigger.
//
// Behavioral pin: dispatch an Enter `KeyDown` through the real
// `Widget::handle` path and assert the widget treats it as a
// handled commit trigger. Today the `handle` match returns
// `EventResult::Ignored` for KeyDown, so this FAILS; it GREENS when the
// Enter-commit arm is wired per spec.
// ───────────────────────────────────────────────────────────────────────

/// Drive a real `Widget::handle` call against the widget with a
/// freshly-constructed `EventCtx` — mirrors the production dispatch
/// idiom used by `combobox_allow_freeform.rs::dispatch`.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// SPEC-RED: NumberField commits on Enter KeyDown — ARCH/WIDGETS §34 L1376
#[test]
fn number_field_handles_enter_as_commit_trigger() {
    common::on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(1.0));
        let field: NumberField<f32> = number_field(value).min(0.0).max(4.0).step(0.25);

        // WIDGETS.md §34 L1376 names Enter as a commit trigger. The
        // production event path is `Widget::handle`. A widget that
        // commits on Enter must treat the Enter KeyDown as Handled;
        // today `handle` has no KeyDown arm and returns Ignored.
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
            "WIDGETS.md §34 L1376 lists Enter as a NumberField commit trigger, so an \
             Enter KeyDown must be Handled by `Widget::handle`; it is currently Ignored \
             (no Enter-commit arm wired)."
        );
    });
}
