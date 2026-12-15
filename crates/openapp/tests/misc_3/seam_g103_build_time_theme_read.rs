//! **G103(a) — the build-time theme read is the app's OWN handle (no missing
//! accessor).**
//!
//! The card's open question: an app building its widget tree cannot read the
//! `Theme` it installed (only paint / event ctx can), so is a new build-time
//! accessor on `WidgetApp` genuinely missing?
//!
//! The honest answer is **no**. An app installs a theme by first constructing
//! the value it owns — `ThemeSpec::…​.resolve()` for a static [`openapp::Theme`],
//! or a `Signal<Theme>` (e.g. `Theme::system_signal()`) for a reactive one — and
//! passes it to `WidgetApp::theme(impl Into<ReadSignal<Theme>>)`. The app
//! therefore ALREADY holds the handle: at build time it reads its own value
//! (or `theme_sig.get()`, a tracked reactive read — never a callback) and feeds
//! it to `openapp::defaults::*`. A new `WidgetApp` accessor would be a redundant
//! back-channel to a value the caller already has (and a footgun — it could only
//! exist after `.theme(..)`), so G103(a) adds NO API. What was genuinely missing
//! was the two token surfaces G103(b)/(c) re-export: the ramp types and the
//! `defaults` colour-role module.
//!
//! These witnesses pin the INVARIANT that closes the consumer's `#C9C9CE`
//! restatement gap, through the `openapp` umbrella ALONE:
//!
//! - an app-side read of the theme it installs carries the SAME tokens
//!   `ThemeSpec::resolve()` produced, and
//! - feeding that read theme to `openapp::defaults::border` / `neutral_fill`
//!   reproduces the framework's own control border / neutral fill — so the app
//!   never restates the literal.
//!
//! RED at base (before the G103 re-exports): `use openapp::defaults;` /
//! `openapp::{SpacingScale, ..}` do not resolve — a compile failure. GREEN once
//! the umbrella re-exports land (same commit). The source-scan gates
//! `sweep_r_g103_theme_ramp_reexport_gate` are the drift guards; these are the
//! runtime proof the re-exported surface is actually usable end-to-end.

#![forbid(unsafe_code)]

use openapp::{
    defaults, Color, GroundRole, Signal, SpacingScale, Theme, ThemeSpec, TypeScale, WashScale,
};

// ── on_main singleton-worker serializer (verbatim house idiom). ─────────────
// `Signal::new` mints on the main thread; every signal-touching body runs on the
// one dedicated worker so parallel test threads never mint concurrently.

use openapp_test_worker::on_main;

/// G103(a): the app-side build-time read of the `Signal<Theme>` it installs
/// carries the SAME tokens `ThemeSpec::resolve()` produced — so the app's own
/// handle IS the build-time accessor, and no `WidgetApp` accessor is missing.
///
/// Models the real reactive install path: the app builds a spec, resolves it,
/// mints the `Signal<Theme>` it will hand to `WidgetApp::theme(sig.clone())`, and
/// KEEPS `sig`. At build time it reads `sig.get()` and the read theme must equal
/// the resolved theme token-for-token (roles, mode, AND the ramps G103(b) names).
#[test]
fn g103a_build_time_read_of_installed_theme_signal_matches_resolve() {
    on_main(|| {
        // A custom ramp built umbrella-only (G103(b) — the ramp type must be
        // nameable and its fields public to construct the argument).
        let spacing = SpacingScale::baseline().with_md(10.0);
        let type_scale = TypeScale::baseline().with_body(15.0);

        // The app constructs the value it owns, then resolves ONCE.
        let spec = ThemeSpec::light()
            .with_primary(Color::rgb(0x11, 0x22, 0x33))
            .with_spacing(spacing)
            .with_type_scale(type_scale);
        let resolved: Theme = spec.resolve();

        // The handle the app installs via `WidgetApp::theme(theme_sig.clone())`
        // and KEEPS — this IS the build-time accessor.
        let theme_sig: Signal<Theme> = Signal::new(resolved.clone());

        // The build-time read: the app reads its OWN signal (tracked reactive
        // read, no callback, no WidgetApp round-trip).
        let read_back: Theme = theme_sig.get();

        // INVARIANT: the read-back theme is token-identical to what
        // `ThemeSpec::resolve()` produced — roles, mode, AND every ramp.
        assert_eq!(
            read_back.primary, resolved.primary,
            "role token must survive the install→read round-trip"
        );
        assert_eq!(
            read_back.is_dark(),
            resolved.is_dark(),
            "mode bit must survive"
        );
        assert_eq!(
            read_back.spacing.md, 10.0,
            "the custom SpacingScale (G103(b)) must be readable app-side"
        );
        assert_eq!(
            read_back.type_scale.body, 15.0,
            "the custom TypeScale (G103(b)) must be readable app-side"
        );
        // The whole ramp payloads round-trip (not just the one edited step).
        assert_eq!(read_back.spacing, resolved.spacing);
        assert_eq!(read_back.type_scale, resolved.type_scale);
        assert_eq!(read_back.radius, resolved.radius);
        assert_eq!(read_back.elevation, resolved.elevation);
    });
}

/// G103(a)+(c): the framework's OWN chrome colours are reproducible from a
/// build-time-read `&Theme` through `openapp::defaults` — so an umbrella-only app
/// matches the stock controls' hairline / neutral fill WITHOUT restating the
/// literal (the consumer's `ui::dialog_chrome` hard-codes `#C9C9CE`).
///
/// Pure (no signal): `ThemeSpec`, `resolve`, and `defaults::*` are all pure, so
/// this needs no main-thread serialization. Pins the colour-reproduction
/// invariant band-aid-free: it never names an RGB literal — it asserts the two
/// umbrella paths (a directly-resolved theme vs. the theme an app reads back)
/// agree, and that the light and dark modes genuinely differ (so `defaults`
/// really reads the theme, not a constant).
#[test]
fn g103c_umbrella_defaults_reproduce_framework_chrome_from_read_theme() {
    // The app's build-time read (here the resolved value it holds directly).
    let light: Theme = ThemeSpec::light().resolve();
    let dark: Theme = ThemeSpec::dark().resolve();

    // INVARIANT: the control border the app derives from its read theme equals
    // the border of a freshly-resolved theme of the same mode — one umbrella path,
    // no restated literal.
    let border_light: Color = defaults::border(&light);
    assert_eq!(
        border_light,
        defaults::border(&ThemeSpec::light().resolve()),
        "the framework border must be a pure function of the read theme"
    );
    let neutral_light: Color = defaults::neutral_fill(&light);
    assert_eq!(
        neutral_light,
        defaults::neutral_fill(&ThemeSpec::light().resolve())
    );
    // The neutral HOVER — card `w3-13`: it was `defaults::neutral_fill_hover`,
    // a derived solid step; it is now the stock state LAYER over the neutral
    // fill. An umbrella-only app reproduces it the same way the framework
    // does, which needs `GroundRole` (the ground the layer lands on) and the
    // `Theme::wash` token nameable through `openapp` alone.
    let neutral_hover_light: Color =
        defaults::wash(&light, GroundRole::Secondary, defaults::WashState::Hover).resolve(&light);
    let fresh = ThemeSpec::light().resolve();
    assert_eq!(
        neutral_hover_light,
        defaults::wash(&fresh, GroundRole::Secondary, defaults::WashState::Hover).resolve(&fresh)
    );
    // …and the token itself is an umbrella-only build-time knob.
    let retuned = ThemeSpec::light()
        .with_wash(WashScale::baseline().with_hover(50))
        .resolve();
    assert_eq!(
        defaults::wash(&retuned, GroundRole::Secondary, defaults::WashState::Hover)
            .resolve(&retuned)
            .a(),
        50,
        "the wash alpha is the theme's token, read through the umbrella"
    );

    // INVARIANT: `defaults` genuinely reads the theme — the dark-mode chrome
    // differs from the light-mode chrome (a constant would collapse them). Pins
    // "these functions ARE the colour role" without naming any RGB.
    assert_ne!(
        defaults::border(&dark),
        border_light,
        "defaults::border must vary with the theme's mode"
    );
    assert_ne!(
        defaults::neutral_fill(&dark),
        neutral_light,
        "defaults::neutral_fill must vary with the theme's mode"
    );
}
