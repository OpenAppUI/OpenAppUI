//! **CARD B4 — `Theme::adapted_for_accessibility(increase_contrast)` must drive
//! the two EDITOR reading surfaces (`code_area` / `rich_doc_area`) to the WCAG
//! forced-color poles, exactly as it already does for the window roles and the
//! text-field.** Pins the audit finding A2-06: the adapter re-seeds
//! `background`/`surface`/`on_*` and `text_field` but SKIPS the editor
//! sub-themes, so "Increase contrast" never reaches a `CodeArea` or
//! `RichDocArea` on screen — the two surfaces where the app's text actually
//! lives.
//!
//! The pinned invariant is the FORCED-COLOR POLE MEMBERSHIP of each editor's
//! resting reading background (surface pole) and glyph foreground (ink pole) —
//! a role relationship, never a literal RGB or derived geometry.
//!
//! Card `w3-04` made the editors read `surface` / `on_background` (they no
//! longer take the prefs — the adapted roles carry the poles). At the STOCK
//! tokens some of those roles already sit on a pole (light ink `#000000`), so
//! each leg starts from [`off_pole`] — the stock theme with its reading pair
//! moved off the poles, asserted off-pole BEFORE adaptation — which keeps
//! every leg load-bearing: only the adaptation can put the editor on a pole.
//!
//! Band-aid immunity: `text_field_editor_parity` is the teeth control — it
//! re-asserts the pole membership the adapter ALREADY delivers for the
//! text-field, in dark mode where the field defaults are off-pole both ways.
//! Deleting the editor re-seed greens nothing here; deleting the text-field
//! re-seed reddens the control. A fix that snapped the editor colors to some
//! near-pole value (a band-aid) still fails the exact-pole predicates.
//!
//! These witnesses pin a CONTRACT (pole membership under increase_contrast),
//! not the mechanism. They survive the Wave B token restructure (card B1)
//! unchanged: once the editor defaults are pure functions of the surface/ink
//! tokens, driving those tokens to the poles reaches the editors by
//! construction, and these assertions still hold.

use openapp_paint::Color;
use openapp_style::{defaults, AccessibilityPreferences, Theme};

/// Preferences with only `increase_contrast` on.
fn increase_contrast() -> AccessibilityPreferences {
    let mut p = AccessibilityPreferences::default();
    p.increase_contrast = true;
    p
}

fn is_black(c: Color) -> bool {
    c.r() == 0x00 && c.g() == 0x00 && c.b() == 0x00
}
fn is_white(c: Color) -> bool {
    c.r() == 0xFF && c.g() == 0xFF && c.b() == 0xFF
}

/// A pole predicate: "is this colour AT the pole this side expects?".
type PolePredicate = fn(Color) -> bool;

/// The (surface-pole, ink-pole) predicates for a mode: light → white
/// surface / black ink; dark → black surface / white ink.
fn poles(is_dark: bool) -> (PolePredicate, PolePredicate) {
    if is_dark {
        (is_black, is_white)
    } else {
        (is_white, is_black)
    }
}

// ── Teeth control: the adapter DOES drive the text-field to the poles ──────

#[test]
fn text_field_editor_parity() {
    // Dark mode: the text-field defaults are off-pole BOTH ways, so this
    // passing proves the adapter actually re-seeds surfaces (not that the
    // defaults coincide) — making the RED editor legs a real gap, not a bad
    // test. Delete the text_field re-seed in the adapter and this reddens.
    let adapted = Theme::dark().adapted_for_accessibility(&increase_contrast());
    let (surface_pole, ink_pole) = poles(true);
    // CARD B1: the text-field default pack reads the adapted `surface` /
    // `on_background` roles (which increase_contrast snapped to the poles).
    let base = defaults::text_field_slots(&adapted)
        .base
        .expect("text_field pack base");
    let bg = base
        .background
        .expect("text_field resting background")
        .resolve(&adapted);
    match bg {
        openapp_paint::Paint::Solid(c) => assert!(
            surface_pole(c),
            "text_field resting background must reach the dark surface pole; got {c:?}"
        ),
        other => panic!("text_field resting background is not a solid paint: {other:?}"),
    }
    // Resolved against the ADAPTED theme — which is the whole a11y argument
    // for a role: the adaptation runs on the theme, so a pack that names a
    // role reaches the pole for free, where a literal would sit out the
    // adaptation and fail this pin.
    let fg = base
        .color
        .expect("text_field resting foreground")
        .resolve(&adapted);
    assert!(
        ink_pole(fg),
        "text_field resting foreground must reach the white ink pole; got {fg:?}"
    );
}

/// The stock theme with its reading pair (`surface`, `on_background`) moved
/// OFF the forced-color poles, so a pole reached after adaptation can only
/// have come from the adaptation.
fn off_pole(mut t: Theme) -> Theme {
    if t.is_dark() {
        t.surface = Color::rgb(0x2C, 0x2C, 0x2E);
        t.on_background = Color::rgb(0xE0, 0xE0, 0xE0);
    } else {
        t.surface = Color::rgb(0xF4, 0xF4, 0xF6);
        t.on_background = Color::rgb(0x1F, 0x23, 0x28);
    }
    let (surface_pole, ink_pole) = poles(t.is_dark());
    let (ca, rda) = (defaults::code_area(&t), defaults::rich_doc_area(&t));
    assert!(
        !surface_pole(ca.background) && !ink_pole(ca.foreground),
        "setup: the unadapted code editor must start off the poles"
    );
    assert!(
        !surface_pole(rda.background) && !ink_pole(rda.foreground),
        "setup: the unadapted document editor must start off the poles"
    );
    t
}

// ── A2-06 — code_area must reach the poles (light AND dark) ────────────────

#[test]
fn code_area_reaches_poles_light() {
    let adapted = off_pole(Theme::light()).adapted_for_accessibility(&increase_contrast());
    let (surface_pole, ink_pole) = poles(false);
    let ca = defaults::code_area(&adapted);
    assert!(
        ink_pole(ca.foreground),
        "code_area.foreground must reach the black ink pole under increase_contrast \
         (A2-06); it comes back unchanged at {:?}",
        ca.foreground
    );
    assert!(
        surface_pole(ca.background),
        "code_area.background must reach the white surface pole; got {:?}",
        ca.background
    );
}

#[test]
fn code_area_reaches_poles_dark() {
    let adapted = off_pole(Theme::dark()).adapted_for_accessibility(&increase_contrast());
    let (surface_pole, ink_pole) = poles(true);
    let ca = defaults::code_area(&adapted);
    assert!(
        ink_pole(ca.foreground),
        "code_area.foreground must reach the white ink pole (dark increase_contrast, \
         A2-06); got {:?}",
        ca.foreground
    );
    assert!(
        surface_pole(ca.background),
        "code_area.background must reach the black surface pole (dark); got {:?}",
        ca.background
    );
}

// ── A2-06 — rich_doc_area must reach the poles (light AND dark) ────────────

#[test]
fn rich_doc_area_reaches_poles_light() {
    let adapted = off_pole(Theme::light()).adapted_for_accessibility(&increase_contrast());
    let (surface_pole, ink_pole) = poles(false);
    let rda = defaults::rich_doc_area(&adapted);
    assert!(
        ink_pole(rda.foreground),
        "rich_doc_area.foreground must reach the black ink pole under increase_contrast \
         (A2-06); it comes back unchanged at {:?}",
        rda.foreground
    );
    assert!(
        surface_pole(rda.background),
        "rich_doc_area.background must reach the white surface pole; got {:?}",
        rda.background
    );
}

#[test]
fn rich_doc_area_reaches_poles_dark() {
    let adapted = off_pole(Theme::dark()).adapted_for_accessibility(&increase_contrast());
    let (surface_pole, ink_pole) = poles(true);
    let rda = defaults::rich_doc_area(&adapted);
    assert!(
        ink_pole(rda.foreground),
        "rich_doc_area.foreground must reach the white ink pole (dark increase_contrast, \
         A2-06); got {:?}",
        rda.foreground
    );
    assert!(
        surface_pole(rda.background),
        "rich_doc_area.background must reach the black surface pole (dark); got {:?}",
        rda.background
    );
}

// ── Idempotence of the increase_contrast adapter, editor legs included ─────

#[test]
fn increase_contrast_is_idempotent_over_editors() {
    // "each adapter over both token sets" (card B4): the increase_contrast-only
    // adapter is a fixpoint on its own output, editor surfaces included — the
    // ingestion edge re-runs the transform on already-adapted themes and must
    // not drift the editor poles.
    let p = increase_contrast();
    for base in [Theme::light(), Theme::dark()] {
        let once = base.adapted_for_accessibility(&p);
        let twice = once.adapted_for_accessibility(&p);
        assert_eq!(
            defaults::code_area(&once),
            defaults::code_area(&twice),
            "code_area must be a fixpoint under re-adaptation"
        );
        assert_eq!(
            defaults::rich_doc_area(&once),
            defaults::rich_doc_area(&twice),
            "rich_doc_area must be a fixpoint under re-adaptation"
        );
    }
}
