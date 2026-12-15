//! WF-3 airtight — behavioral coverage for the `ThemeSpec` builder setters
//! the existing `behav_p57_theme_spec_*` witness does NOT exercise.
//!
//! The card-authored behavioral witness covers `with_primary` +
//! `with_button_override`. Per the WF-3 `--show-missing-lines` triage,
//! `theme_spec.rs` lines 158-216 (the `with_secondary` / `with_error` /
//! `with_on_primary` / `with_dark` / `with_text_field_override` /
//! `with_dialog_override` setters) and the `ButtonOverrides::get/set` Primary
//! arms were still uncovered. These tests drive each setter and assert the
//! RESOLVED `Theme` reflects it — a real observable (a resolved palette `Color`
//! / role `Color` / `is_dark()` bool / overridden sub-theme field), never a
//! `bool`/return proxy (AP#15).
//!
//! # Observables
//!
//! - `with_error(c)`  → `resolve().buttons.destructive.base.background ==
//!   Paint::Solid(c)` (Destructive fill derives from `roles.error`, D2).
//! - `with_on_primary(c)` → `resolve().buttons.primary.base.color == Some(c)`
//!   AND `...destructive.base.color == Some(c)` (the on-accent text for both
//!   accent variants, D2).
//! - `with_secondary(c)` → `resolve().secondary == c` (the ROLE field; per D2
//!   it deliberately does NOT recolor the baked-neutral Secondary button).
//! - `with_dark(true)`  → `resolve().is_dark() == true` (the authoritative D8a
//!   mode bit).
//!
//! CARD B1: a `Theme` is TOKENS ONLY — the per-variant `with_button_override`
//! and the `with_text_field_override` / `with_dialog_override` setters are GONE
//! (a widget's appearance is resolved on read from tokens by
//! `openapp_style::defaults`; recolor one instance via a `Styleable` slot / part
//! override, or a whole variant via a token role). The tests that exercised
//! those removed setters are deleted; the role-setter tests are re-pinned to
//! read the resolved appearance through the DEFAULT PACKS
//! (`defaults::button_slots`).
//!
//! # AP#18 revert-replay
//!
//! Each assertion drives the genuine builder→resolve→defaults path. Reverting a
//! setter to a no-op (e.g. `with_error` not writing `roles.error`) re-REDs the
//! matching assertion. A no-vacuous-pass `assert_ne!` against the default it
//! replaced fences every observable.

use openapp_paint::{Color, Paint};
use openapp_style::{defaults, ButtonVariantKind, Theme, ThemeSpec};

/// A pure, off-default color for each role poke.
const MAGENTA: Color = Color::rgb(0xFF, 0x00, 0xFF);
const CYAN: Color = Color::rgb(0x00, 0xFF, 0xFF);

/// Extract the solid base fill `Color` of a resolved theme's default button pack
/// for `variant` (CARD B1 — `defaults::button_slots`). `Paint` does not derive
/// `PartialEq`, so we unwrap the `Solid` color.
fn base_fill(t: &Theme, variant: ButtonVariantKind) -> Color {
    let base = defaults::button_slots(t, variant)
        .base
        .expect("button_slots base is Some");
    match base.background.as_ref().map(|b| b.resolve(t)) {
        Some(Paint::Solid(c)) => c,
        other => panic!("expected a Solid base.background, got {other:?}"),
    }
}

/// The on-accent text color of a resolved theme's default button pack.
fn base_color(t: &Theme, variant: ButtonVariantKind) -> Option<Color> {
    defaults::button_slots(t, variant)
        .base
        .and_then(|s| s.color)
        .map(|c| c.resolve(t))
}

/// `with_error(c)` recolors ONLY the resolved Destructive button fill (the
/// `roles.error → Destructive` derivation, D2). Primary stays its default.
#[test]
fn with_error_role_recolors_resolved_destructive_fill() {
    let resolved = ThemeSpec::light().with_error(MAGENTA).resolve();
    assert_eq!(
        base_fill(&resolved, ButtonVariantKind::Destructive),
        MAGENTA,
        "with_error must flow to the derived Destructive button fill (D2)."
    );
    // No-vacuous-pass: MAGENTA differs from the default Destructive fill.
    assert_ne!(
        MAGENTA,
        base_fill(&Theme::light(), ButtonVariantKind::Destructive),
        "no-vacuous-pass: the error override must differ from the default \
         Destructive fill."
    );
    // Locality: Primary (driven by roles.primary) is untouched.
    assert_eq!(
        base_fill(&resolved, ButtonVariantKind::Primary),
        base_fill(&Theme::light(), ButtonVariantKind::Primary),
        "with_error must NOT touch the Primary fill (override locality)."
    );
}

/// `with_on_primary(c)` recolors the Primary on-accent TEXT only; the
/// Destructive label is inked by its OWN pair (`with_on_error`, theme-roles —
/// it used to borrow `on_primary`).
#[test]
fn with_on_primary_role_recolors_both_accent_variants_text() {
    let resolved = ThemeSpec::light().with_on_primary(CYAN).resolve();
    assert_eq!(
        base_color(&resolved, ButtonVariantKind::Primary),
        Some(CYAN),
        "with_on_primary must flow to the Primary on-accent text (D2)."
    );
    assert_eq!(
        base_color(&resolved, ButtonVariantKind::Destructive),
        base_color(&Theme::light(), ButtonVariantKind::Destructive),
        "with_on_primary must NOT reach the Destructive label (it reads on_error)."
    );
    let resolved = ThemeSpec::light().with_on_error(CYAN).resolve();
    assert_eq!(
        base_color(&resolved, ButtonVariantKind::Destructive),
        Some(CYAN),
        "with_on_error must flow to the Destructive on-accent text."
    );
    // No-vacuous-pass: CYAN differs from the default on-accent text.
    assert_ne!(
        Some(CYAN),
        base_color(&Theme::light(), ButtonVariantKind::Primary),
        "no-vacuous-pass: the on_primary override must differ from the \
         default on-accent text."
    );
}

/// `with_secondary(c)` sets the `secondary` ROLE on the resolved Theme, and —
/// theme-roles: the role IS the neutral control fill — the Secondary BUTTON's
/// resting fill follows it (it used to be a baked neutral the role never
/// reached). Pins both halves.
#[test]
fn with_secondary_sets_role_and_the_secondary_button_fill() {
    let resolved = ThemeSpec::light().with_secondary(MAGENTA).resolve();
    // (1) the role field reflects the setter.
    assert_eq!(
        resolved.secondary, MAGENTA,
        "with_secondary must set the resolved Theme's `secondary` role."
    );
    assert_ne!(
        MAGENTA,
        Theme::light().secondary,
        "no-vacuous-pass: the secondary role override must differ from default."
    );
    // (2) the Secondary BUTTON's resting fill is the role.
    assert_eq!(
        base_fill(&resolved, ButtonVariantKind::Secondary),
        MAGENTA,
        "with_secondary must recolor the Secondary button fill (theme-roles)."
    );
}

/// `with_dark(true)` sets the authoritative resolved-mode bit (D8a). Starting
/// from `ThemeSpec::light()` (is_dark=false), the resolved Theme reports
/// `is_dark() == true` after the toggle.
#[test]
fn with_dark_sets_authoritative_resolved_mode() {
    let resolved_dark = ThemeSpec::light().with_dark(true).resolve();
    assert!(
        resolved_dark.is_dark(),
        "with_dark(true) must make resolve().is_dark() == true (D8a mode bit)."
    );
    // Complement: a light spec with no toggle stays light (no-vacuous-pass).
    let resolved_light = ThemeSpec::light().resolve();
    assert!(
        !resolved_light.is_dark(),
        "ThemeSpec::light().resolve() must be light — proves with_dark is the \
         load-bearing toggle, not a constant true."
    );
}

// CARD B1: `with_text_field_override` / `with_dialog_override` /
// `with_button_override` are REMOVED (a `Theme` is tokens only; per-instance
// recolor is a `Styleable` slot / part override, whole-variant recolor is a
// token role). The tests that exercised those setters are deleted with this
// rationale — the capability no longer exists as such.

/// `ThemeSpec::dark()` resolves to a dark Theme whose Destructive default pack
/// fill follows a `with_error` poke — exercises the dark-mode constructor
/// (`from_roles(Theme::dark(), true)`) + the role-derivation path together.
#[test]
fn dark_spec_with_error_resolves_dark_destructive() {
    let resolved = ThemeSpec::dark().with_error(MAGENTA).resolve();
    assert!(resolved.is_dark(), "ThemeSpec::dark() must resolve dark.");
    assert_eq!(
        base_fill(&resolved, ButtonVariantKind::Destructive),
        MAGENTA,
        "with_error must flow to the dark Destructive fill too."
    );
    // Primary on the dark family stays its dark default (role-derivation path).
    assert_eq!(
        base_fill(&resolved, ButtonVariantKind::Primary),
        base_fill(&Theme::dark(), ButtonVariantKind::Primary),
        "dark Primary stays its derived default (override locality)."
    );
}
