//! ===========================================================================
//! **A role-valued ink resolves against the theme that PAINTS it.**
//! ===========================================================================
//!
//! role-valued-colors half 2 — the card's PAYOFF, pinned in pixels.
//!
//! The type-level half (`ThemeColor::resolve`) is pinned in `openapp-style`'s
//! own unit tests, and the invalidation half in
//! `behav_theme_swap_repaints`. Neither says that the two ends are connected:
//! that a role declared on a real widget survives the cascade UNRESOLVED and
//! is resolved, at paint, against the theme of the node that paints it. That
//! is the whole reason the cascade carries `ThemeColor` instead of a `Color`,
//! and until this module it was the one claim of the card nothing tested.
//!
//! # What a literal can and cannot do
//!
//! Every arm pairs the role against the LITERAL an app would otherwise have
//! written — the value a declaration-time theme read produces, which is
//! exactly what the crate-private `Text::muted` hook did until this card
//! deleted it (its callers now declare `ColorRole::OnBackgroundMuted`). The literal
//! is not a strawman: it is the current best answer, and the point is that it
//! is frozen at the moment it was written:
//!
//! * inside a `with_theme` scope it keeps the OUTER theme's colour;
//! * across a live app-theme swap it does not move;
//! * and — the one that matters most — the accessibility adaptation runs on
//!   the THEME (`Theme::adapted_for_accessibility`), so it reaches a role for
//!   free and can never reach a literal.
//!
//! Each arm therefore asserts BOTH directions: the role paints the reading
//! theme's colour AND none of the other one. A single-sided assertion would
//! pass on a framework that painted everything in the expected colour.
//!
//! `LcdDisplay` is the probe because its lit segments are large blocks of the
//! EXACT ink — no antialiasing to average away, so "none of the other colour"
//! is a real assertion rather than a tolerance.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Insets, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, ColorRole, Theme, ThemeSpec};
use openapp_widget::{Styled, Widget, WidgetApp};
use openapp_widgets::{column, container, lcd_display, spacer_of, with_theme};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 120.0,
};

/// Two `on_background` inks, pairwise far apart and matching no palette
/// constant, so a pixel of one is never a rounding of the other.
const OUTER: Color = Color::rgb(0x12, 0xB4, 0x5A);
const INNER: Color = Color::rgb(0xC3, 0x21, 0x7E);
/// A mid-gray the contrast adaptation demonstrably moves.
const MID_GRAY: Color = Color::rgb(0x80, 0x80, 0x80);

/// A readout lights at least this many pixels of its lit ink ("8" lights all
/// seven bars).
const MIN_INK: usize = 100;

/// `Theme::light()` with `on_background` moved to `ink`.
fn theme_with_ink(ink: Color) -> Theme {
    let mut t = Theme::light();
    t.on_background = ink;
    t
}

fn mount(
    theme: Signal<Theme>,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(16.0))
                .child(container().padding(Insets::uniform(16.0)).body(build())),
        )
    })
    .theme(theme);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Framebuffer pixels within ±2 per channel of `c` (a lit segment is an exact
/// fill; ±2 absorbs the premultiply round-trip, not blending).
fn count(h: &mut HeadlessHarness<WidgetApp>, c: Color) -> usize {
    h.framebuffer_rgba()
        .chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(c.r()) <= 2 && p[1].abs_diff(c.g()) <= 2 && p[2].abs_diff(c.b()) <= 2
        })
        .count()
}

fn assert_ink(h: &mut HeadlessHarness<WidgetApp>, c: Color, what: &str) {
    let n = count(h, c);
    assert!(
        n >= MIN_INK,
        "{what}: expected at least {MIN_INK} pixels of {c:?}, found {n}"
    );
}

fn assert_no_ink(h: &mut HeadlessHarness<WidgetApp>, c: Color, what: &str) {
    let n = count(h, c);
    assert_eq!(n, 0, "{what}: expected no pixel of {c:?}, found {n}");
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. A `with_theme` scope — resolved where it PAINTS, not where it was written
// ─────────────────────────────────────────────────────────────────────────────

/// A role declared on a widget inside a `with_theme` scope paints the SCOPE's
/// colour, although the app theme says something else.
#[test]
fn a_role_inside_a_theme_scope_paints_the_scopes_colour() {
    on_main(|| {
        let inner = ThemeSpec::from(theme_with_ink(INNER));
        let mut h = mount(Signal::new(theme_with_ink(OUTER)), move || {
            Box::new(with_theme(
                inner,
                lcd_display("8").color(ColorRole::OnBackground),
            ))
        });
        assert_ink(&mut h, INNER, "a role inside a `with_theme` scope");
        assert_no_ink(
            &mut h,
            OUTER,
            "a role inside a `with_theme` scope must NOT keep the app theme's \
             colour — a role that resolved where it was DECLARED would paint \
             this, and the cascade would be carrying a resolved value",
        );
    });
}

/// **The control.** The same declaration written as the literal a
/// declaration-time theme read produces keeps the OUTER colour inside the very
/// same scope.
///
/// This is what makes the arm above an assertion rather than a coincidence: it
/// proves the scope does not simply repaint everything inside it in its own
/// ink, and it is the concrete cost of a literal.
#[test]
fn a_literal_inside_the_same_scope_stays_frozen_at_the_outer_colour() {
    on_main(|| {
        let inner = ThemeSpec::from(theme_with_ink(INNER));
        let mut h = mount(Signal::new(theme_with_ink(OUTER)), move || {
            Box::new(with_theme(inner, lcd_display("8").color(OUTER)))
        });
        assert_ink(
            &mut h,
            OUTER,
            "a literal inside a `with_theme` scope keeps what it was given",
        );
        assert_no_ink(
            &mut h,
            INNER,
            "a literal must NOT follow the scope — if it did, the arm above \
             would prove nothing about roles",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. A live app-theme swap
// ─────────────────────────────────────────────────────────────────────────────

/// A role follows the app theme when it changes under a running window; the
/// literal beside it does not move.
#[test]
fn a_role_follows_a_live_app_theme_swap_and_a_literal_does_not() {
    on_main(|| {
        let theme = Signal::new(theme_with_ink(OUTER));
        let mut h = mount(theme.clone(), || {
            Box::new(
                column()
                    .child(lcd_display("8").color(ColorRole::OnBackground))
                    .child(lcd_display("8").color(OUTER)),
            )
        });
        assert_ink(&mut h, OUTER, "before the swap both readouts are OUTER");

        theme.set(theme_with_ink(INNER));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_ink(
            &mut h,
            INNER,
            "after the swap the ROLE-valued readout paints the new theme's ink",
        );
        assert_ink(
            &mut h,
            OUTER,
            "and the literal-valued readout beside it still paints what it was \
             given — a swap must not rewrite a value the app stated outright",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. The accessibility adaptation — the reason a role beats a literal
// ─────────────────────────────────────────────────────────────────────────────

/// Increase-contrast moves the theme's `on_background`. A role is resolved
/// against the ADAPTED theme and moves with it; the literal of the same
/// pre-adaptation colour cannot, because nothing in the pipeline knows it was
/// ever meant to be that role.
#[test]
fn a_role_is_reached_by_the_accessibility_adaptation_and_a_literal_is_not() {
    let theme = theme_with_ink(MID_GRAY);
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    let adapted = theme.adapted_for_accessibility(&prefs).on_background;
    assert_ne!(
        (adapted.r(), adapted.g(), adapted.b()),
        (MID_GRAY.r(), MID_GRAY.g(), MID_GRAY.b()),
        "precondition: increase-contrast must move a mid-gray `on_background`, \
         or this arm compares a colour with itself"
    );

    on_main(move || {
        let mut h = mount(Signal::new(theme), || {
            Box::new(
                column()
                    .child(lcd_display("8").color(ColorRole::OnBackground))
                    .child(lcd_display("8").color(MID_GRAY)),
            )
        });
        h.env().set_accessibility_prefs(prefs);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_ink(
            &mut h,
            adapted,
            "the ROLE-valued readout paints the accessibility-ADAPTED colour",
        );
        assert_ink(
            &mut h,
            MID_GRAY,
            "the literal-valued readout beside it paints the unadapted colour \
             it was given — the adaptation runs on the THEME, so it reaches a \
             role for free and can never reach a literal. This is the headline \
             of the card: an app that hard-codes `#808080` has opted its user \
             out of increase-contrast without knowing it",
        );
    });
}
