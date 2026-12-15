//! Phase 5.7 — p57-09 conformance verification: the AUTHORITATIVE `Theme` mode.
//!
//! Card: `docs/build/phase5.7-ColorWiring/p57-09-authoritative-theme-mode.md`.
//! Registry: `docs/build/phase5.7-ColorWiring/INDEX.md` (p57-09 row — this file
//! is a CARD-AUTHORED conformance verification, NOT a pre-landed RED gate, so it
//! carries NO `//! INTENTIONAL RED` banner; it lands GREEN with the wiring).
//!
//! What it pins (D8a): `Theme::is_dark()` returns a value that is a PURE FUNCTION
//! of WHICH constructor / resolver produced the theme — `Theme::light()` → false,
//! `Theme::dark()` → true, `Theme::system()` inherits, `ThemeSpec::resolve()`
//! copies its `is_dark` selector — and is DECOUPLED from the theme's `background`
//! color. The load-bearing observable is the `is_dark()` return value as a
//! function of the constructor: mutating `background` AFTER construction must NOT
//! change `is_dark()`. The OLD body (`self.background == Theme::dark().background`)
//! provably FAILS the brand-dark `#202022` cell below, so the test is not
//! satisfiable by the pre-card code — it is the executable proof the upgrade
//! changed real behavior (the anti-tautology anchor).
//!
//! AP#18 (revert-replay): reverting `Theme::is_dark()` to the background-compare
//! body re-REDs `authoritative_mode_is_decoupled_from_background`'s second cell —
//! the brand-dark `#202022` theme would compare unequal to the `#1E1E1E` pin and
//! report `false`, failing `assert!(dark.is_dark())`. Restoring the flag read
//! re-greens it. Equivalently, at the paint layer, reverting this card re-REDs the
//! downstream `behav_p57_is_dark_cascade_misfire_fixed.rs` (greened at p57-10),
//! whose AP#18 note already cites "restoring the background-re-guessing
//! `Theme::is_dark()`". GREEN ⇔ `is_dark()` reads the recorded mode, not the
//! background.
//!
//! Harness: plain `#[test]` fns — `Theme` construction is pure (no `Runtime`,
//! no painter, no signals), so NO singleton-worker harness is required. The only
//! platform touch is `Theme::system()`'s appearance reader, which in a cargo-test
//! worker falls back to `Theme::light()` per the documented `theme.rs` fallback,
//! so `system()` is deterministically light off the main thread in tests.

use openapp_paint::Color;
use openapp_style::{Theme, ThemeSpec};

// ── (1) Built-in mode pins (D8b — guess == fact for the built-ins) ──────────
//
// The built-in light/dark constructors record the matching mode bit. These
// overlap the in-crate `is_dark_discriminates_palettes` unit pin (kept GREEN
// byte-identically); this file is the D8a-specific home and adds the edge cases
// the in-crate pin lacks.

#[test]
fn built_in_light_reports_light() {
    assert!(
        !Theme::light().is_dark(),
        "Theme::light() carries the authoritative light mode (is_dark == false)"
    );
}

#[test]
fn built_in_dark_reports_dark() {
    assert!(
        Theme::dark().is_dark(),
        "Theme::dark() carries the authoritative dark mode (is_dark == true)"
    );
}

// ── (2) `system()` inherits the mode ────────────────────────────────────────
//
// In a cargo-test worker thread `Theme::system()` falls back to light (the
// documented NSApp-not-yet-initialized / off-main fallback), so the inherited
// mode is light. `system()` does not own a flag write — it returns
// `Self::dark()` / `Self::light()` and inherits whichever it returned.

#[test]
fn system_inherits_the_off_main_light_fallback() {
    assert!(
        !Theme::system().is_dark(),
        "system() falls back to light off the main thread per theme.rs's \
         NSApp-not-yet-initialized fallback, and inherits that light mode bit"
    );
}

// ── (3) `ThemeSpec::resolve()` carries the mode (D8a, threads p57-03's selector) ──
//
// `ThemeSpec` already holds an `is_dark` selector (set by `ThemeSpec::light/dark`
// / `with_dark`). The resolved `Theme` must carry THAT selector as its
// authoritative mode — so the resolved palettes' light/dark family and the mode
// bit agree by construction.

#[test]
fn theme_spec_dark_resolves_to_dark() {
    assert!(
        ThemeSpec::dark().resolve().is_dark(),
        "a dark ThemeSpec resolves to a Theme whose authoritative mode is dark"
    );
}

#[test]
fn theme_spec_light_resolves_to_light() {
    assert!(
        !ThemeSpec::light().resolve().is_dark(),
        "a light ThemeSpec resolves to a Theme whose authoritative mode is light"
    );
}

#[test]
fn theme_spec_with_dark_overrides_the_selector() {
    // `with_dark(true)` on a light-base spec flips the authoritative mode to
    // dark — the resolved `Theme.is_dark()` follows the SELECTOR (the same
    // selector that picks the baked neutral constants), not the base roles'
    // own mode. This pins that `resolve()` reads `self.is_dark`, not the
    // roles' background.
    assert!(
        ThemeSpec::light().with_dark(true).resolve().is_dark(),
        "ThemeSpec::light().with_dark(true) resolves to an authoritative-dark Theme"
    );
    assert!(
        !ThemeSpec::dark().with_dark(false).resolve().is_dark(),
        "ThemeSpec::dark().with_dark(false) resolves to an authoritative-light Theme"
    );
}

// ── (4) THE LOAD-BEARING EDGE CASE (the bug the OLD body had) ────────────────
//
// `is_dark()` is a function of the CONSTRUCTOR, decoupled from `background`.
// Mutating `background` after construction must NOT change `is_dark()`. The
// second cell (a DARK theme whose background is poked OFF the exact `#1E1E1E`
// pin) is the one the OLD background-compare body FAILS — the anti-tautology
// anchor.

#[test]
fn authoritative_mode_is_decoupled_from_background() {
    // No-vacuous-pass / setup invariants: both poked backgrounds must differ
    // from the exact built-in dark pin, so the edge cells genuinely exercise
    // the off-pin path (not an exact-match coincidence).
    assert_ne!(
        Color::rgb(40, 40, 40),
        Theme::dark().background,
        "the dark-ish #282828 poke must NOT equal the exact built-in dark background"
    );
    assert_ne!(
        Color::rgb(0x20, 0x20, 0x22),
        Theme::dark().background,
        "the brand-dark #202022 poke must NOT equal the exact built-in dark background"
    );

    // A LIGHT theme whose background is a dark-ish gray (#282828) — the exact
    // mis-fire shape `behav_p57_is_dark_cascade_misfire_fixed.rs` exercises at
    // the paint layer. The OLD `is_dark()` body
    // (`self.background == Theme::dark().background`) returns FALSE here only
    // because #282828 is not the exact #1E1E1E pin; the authoritative flag is a
    // function of the CONSTRUCTOR, so it is unmoved by the background poke.
    let mut light = Theme::light();
    light.background = Color::rgb(40, 40, 40); // #282828
    assert!(
        !light.is_dark(),
        "authoritative mode: a Theme::light() stays light even when its \
         background is poked to a dark-ish gray — is_dark() reads the recorded \
         mode, NOT the background (D8a)"
    );

    // The converse the OLD body got WRONG: a DARK theme whose background is NOT
    // the exact #1E1E1E pin must STILL report dark. The OLD background-compare
    // body returned FALSE here (the genuine mis-classification D8a eliminates),
    // so this assertion is the executable proof the upgrade changed real
    // behavior — un-satisfiable by the pre-card code.
    let mut dark = Theme::dark();
    dark.background = Color::rgb(0x20, 0x20, 0x22); // a brand-dark #202022
    assert!(
        dark.is_dark(),
        "authoritative mode: a Theme::dark() stays dark even when its \
         background is poked off the exact #1E1E1E pin — the OLD \
         background-compare body returned FALSE here (the mis-classification \
         D8a eliminates)"
    );
}
