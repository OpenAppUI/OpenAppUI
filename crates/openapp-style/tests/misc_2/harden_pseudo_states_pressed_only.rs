//! CARD B fix[9] (mutation gap) — the `:active` overlay applies when
//! ONLY `pressed` is set (`active: false`, `pressed: true`).
//!
//! ROOT GAP (worklist fix_items[9], cascade.rs:234,
//! `if states.active || states.pressed`): NO existing test exercises the
//! `pressed` operand. Two surviving mutants:
//!   - dropping `|| states.pressed`  (becomes `if states.active`)
//!   - flipping `||` → `&&`          (becomes `active && pressed`)
//! Both leave the suite green because every prior pseudo-state test sets
//! `active: true` (or all-false). This witness sets `active: false,
//! pressed: true` and asserts the `:active` overlay STILL applies —
//! killing both mutants.
//!
//! This is a behavioral pin, NOT a code fix (the production code is
//! already correct); it closes the mutation-coverage hole.

use openapp_style::{apply_pseudo_states, ComputedStyle, PseudoStates, Style};

/// `pressed`-only must apply the `:active` overlay (e.g. opacity 1.0 →
/// 0.5). Kills the drop-`|| states.pressed` mutant AND the `||`→`&&`
/// mutant.
#[test]
fn pressed_only_applies_active_overlay() {
    let base = ComputedStyle::root_default();
    assert_eq!(base.opacity, 1.0, "precondition: base opacity is 1.0");

    let active_style = Style::default().with_opacity(0.5);

    let out = apply_pseudo_states(
        &base,
        None,
        None,
        Some(&active_style),
        None,
        None,
        PseudoStates::new().with_pressed(true),
    );

    assert_eq!(
        out.opacity, 0.5,
        "pressed: true (active: false) MUST apply the :active overlay \
         (cascade.rs:234 `active || pressed`); got {} — a dropped \
         `|| states.pressed` or `||`→`&&` mutant survived",
        out.opacity,
    );
}

/// `active`-only also applies the overlay (the other half of the `||`).
/// Together with the pressed-only witness above, the `||`→`&&` mutant
/// (which requires BOTH) is killed in BOTH directions.
#[test]
fn active_only_applies_active_overlay() {
    let base = ComputedStyle::root_default();
    let active_style = Style::default().with_opacity(0.5);
    let out = apply_pseudo_states(
        &base,
        None,
        None,
        Some(&active_style),
        None,
        None,
        PseudoStates::new().with_active(true),
    );
    assert_eq!(
        out.opacity, 0.5,
        "active: true (pressed: false) MUST apply the :active overlay"
    );
}

/// Neither `active` nor `pressed` → the overlay does NOT apply (the
/// base value is preserved). Pins the `||` is not a constant-true (a
/// `|| true` / always-apply mutant fails here).
#[test]
fn neither_active_nor_pressed_leaves_base_unchanged() {
    let base = ComputedStyle::root_default();
    let active_style = Style::default().with_opacity(0.5);
    let out = apply_pseudo_states(
        &base,
        None,
        None,
        Some(&active_style),
        None,
        None,
        PseudoStates::new(),
    );
    assert_eq!(
        out.opacity, 1.0,
        "active: false AND pressed: false MUST NOT apply the :active overlay"
    );
}
