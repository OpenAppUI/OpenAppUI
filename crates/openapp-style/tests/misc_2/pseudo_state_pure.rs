//! Phase-1 Test #2 (PLAN §8.2 line 954) pure-function half — additive
//! pseudo-state cascade.
//!
//! Per the P1.2 card §"Pitfall checklist" item 6 and INDEX §"Cross-card
//! seams" entry for `Style` test #2: P1.2 ships the **pure cascade-merge
//! function** with this unit test; the integration test that drives
//! `is_hovered` / `is_pressed` / `is_focused` signals through a real
//! Button widget lives in P1.10.
//!
//! ARCH §8.4:1471–1481 specifies the canonical order:
//!
//! ```text
//! base → hover → focus → active → disabled
//! ```
//!
//! `disabled` applied last so a disabled widget overrides interactive
//! states. The *pure-function* test exercises the cascade-overlay
//! semantics ("later state wins on per-field conflict"); the
//! *integration* half (P1.10) exercises the visual-additivity-through-
//! Button-paint semantics.

use openapp_style::{apply_pseudo_states, ComputedStyle, PseudoStates, Style};

#[test]
fn additive_overlay_pure_function() {
    // Base: opacity 1.0 (default in root_default).
    let base = ComputedStyle::root_default();
    assert_eq!(base.opacity, 1.0);

    let hover_style = Style::default().with_opacity(0.7);
    let active_style = Style::default().with_opacity(0.5);

    // States: hover + active (no focus, no disabled).
    let states = PseudoStates::new().with_hover(true).with_active(true);

    let out = apply_pseudo_states(
        &base,
        Some(&hover_style),
        None,
        Some(&active_style),
        None,
        None,
        states,
    );

    // Per ARCH §8.4 cascade order base → hover → focus → active →
    // disabled, the last applied (`active`) wins on per-field
    // conflict. With BOTH hover (0.7) and active (0.5) active, the
    // result is 0.5 (NOT 0.7 — that would mean cascade ordering is
    // wrong; NOT 1.0 — that would mean overlays didn't apply).
    assert_eq!(out.opacity, 0.5);
}

#[test]
fn hover_only_overlays_when_hover_state_set() {
    let base = ComputedStyle::root_default();
    let hover_style = Style::default().with_opacity(0.7);
    let states = PseudoStates::new().with_hover(true);
    let out = apply_pseudo_states(&base, Some(&hover_style), None, None, None, None, states);
    assert_eq!(out.opacity, 0.7);
}

#[test]
fn focus_overlays_after_hover_in_canonical_order() {
    // hover sets opacity 0.7; focus sets opacity 0.4. With both
    // active, focus is applied AFTER hover → focus wins.
    let base = ComputedStyle::root_default();
    let hover_style = Style::default().with_opacity(0.7);
    let focus_style = Style::default().with_opacity(0.4);
    let states = PseudoStates::new().with_hover(true).with_focus(true);
    let out = apply_pseudo_states(
        &base,
        Some(&hover_style),
        Some(&focus_style),
        None,
        None,
        None,
        states,
    );
    assert_eq!(out.opacity, 0.4);
}

#[test]
fn disabled_applied_last_overrides_all_interactive_states() {
    // Per ARCH §8.4:1481 "disabled is applied last so a disabled
    // widget overrides all interactive states."
    let base = ComputedStyle::root_default();
    let hover = Style::default().with_opacity(0.9);
    let focus = Style::default().with_opacity(0.8);
    let active = Style::default().with_opacity(0.7);
    let disabled = Style::default().with_opacity(0.3);
    let states = PseudoStates::new()
        .with_hover(true)
        .with_focus(true)
        .with_focus_visible(true)
        .with_active(true)
        .with_disabled(true);
    let out = apply_pseudo_states(
        &base,
        Some(&hover),
        Some(&focus),
        Some(&active),
        None,
        Some(&disabled),
        states,
    );
    assert_eq!(out.opacity, 0.3);
}

#[test]
fn fields_left_none_in_overlay_fall_through_from_base() {
    // The hover overlay sets `opacity` only; other fields fall through
    // from base. corner_radius (paint-only field set in base) MUST be
    // preserved when the overlay omits it — this is the test's name
    // and intent.
    //
    // P3.7.21 (F1) — pre-fix this test asserted `out.corner_radius
    // == 0.0` (reluctantly pinning the buggy cascade-as-overlay-merge
    // RESET behavior; the original author left a comment hinting at
    // the intent mismatch: *"corner_radius is reset, but with `None`
    // overlay it stays at the base value... wait — no. cascade()
    // resets reset-fields when local is None. So this should drop to
    // 0.0. Let's assert the documented behavior."*). Post-F1 the
    // pseudo-state overlay merger uses override-or-preserve semantics
    // for ALL fields, and the assertion expresses the test's name
    // (fall-through-from-base) accurately. See
    // `cascade.rs::merge_overlay` and the P3.7.21 F1 fix for the
    // underlying production fix.
    let mut base = ComputedStyle::root_default();
    base.corner_radius = 12.0;
    let hover_style = Style::default().with_opacity(0.5);
    let out = apply_pseudo_states(
        &base,
        Some(&hover_style),
        None,
        None,
        None,
        None,
        PseudoStates::new().with_hover(true),
    );
    assert_eq!(out.opacity, 0.5);
    // P3.7.21 (F1) — overlay `None` fields preserve base; this is the
    // override-or-preserve semantic the test's name pins.
    assert_eq!(out.corner_radius, 12.0);
}

#[test]
fn no_active_states_returns_unchanged_clone_of_base() {
    let mut base = ComputedStyle::root_default();
    base.opacity = 0.5;
    base.corner_radius = 7.0;
    let hover_style = Style::default().with_opacity(0.0);
    let out = apply_pseudo_states(
        &base,
        Some(&hover_style),
        None,
        None,
        None,
        None,
        PseudoStates::default(),
    );
    assert_eq!(out.opacity, 0.5);
    assert_eq!(out.corner_radius, 7.0);
}
