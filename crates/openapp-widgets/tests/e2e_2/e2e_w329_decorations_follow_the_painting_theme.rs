//! **A decoration follows the painting theme** (card `w3-29`).
//!
//! Since w3-29 a `DecorationKind` colour is a `ThemeColor`, resolved at PAINT
//! against the theme of the node that paints it: a `with_theme` scope, dark
//! mode, a live theme swap and increase contrast included. A STROKE (squiggle,
//! underline, strikethrough) is a thin non-text graphic, floored to 3:1 on the
//! editor ground by `defaults::graphic_on` — literal strokes included (the rule
//! is what a stroke IS, not where its colour came from). A BAND is a ground of
//! its own and paints as resolved.
//!
//! Each case mounts a CodeArea (32 px, no gutter) over one line carrying four
//! decorations, and checks that each one's expected colour reaches the
//! pixels:
//!
//! * `TODO`: a `Role(Error)` squiggle → `graphic_on(theme, Error, ground)`,
//!   byte-identical to the spell-check squiggle (`defaults::error_graphic`).
//! * `bad`: a `RoleAlpha(Warning, 0x66)` band → Warning·0x66 over the ground.
//! * `old_fn`: a `Role(Primary)` strikethrough → `graphic_on(theme, Primary, ground)`.
//! * `pale`: a LITERAL pale-yellow strikethrough → floored on a light ground,
//!   and the literal itself absent there.
//!
//! Discriminators (checked): `error` and `warning` are mode-independent stock
//! fills, so the dark leg's discriminator is the Primary strikethrough, whose
//! light and dark colours differ. A painter that resolves against a stale or
//! window theme fails the dark, swap, contrast and scope legs.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{defaults, AccessibilityPreferences, ColorRole, Theme, ThemeColor, ThemeSpec};
use openapp_text::{Decoration, DecorationKind, EditHistory, UnderlineStyle};
use openapp_widget::{Styled as _, Widget, WidgetApp};
use openapp_widgets::{code_area, column, with_theme};

use crate::common::on_main;

const LINE: &str = "let bad = TODO; old_fn(pale);";

const WIN: Size = Size {
    width: 900.0,
    height: 200.0,
};

/// A pale-yellow literal: below 3:1 on a light ground, so the floor must move
/// it — and a hue no glyph's antialiasing produces (glyph edges are neutral),
/// so neither the floored colour nor the literal itself can be matched by
/// accident.
const PALE: Color = Color::rgb(0xFF, 0xEE, 0x88);

fn at(token: &str) -> std::ops::Range<usize> {
    let i = LINE.find(token).expect("token in LINE");
    i..i + token.len()
}

fn decorations() -> Vec<Decoration> {
    vec![
        Decoration::new(
            at("TODO"),
            DecorationKind::underline(ThemeColor::Role(ColorRole::Error), UnderlineStyle::Squiggle),
        ),
        Decoration::new(
            at("bad"),
            DecorationKind::Background(ThemeColor::RoleAlpha(ColorRole::Warning, 0x66)),
        ),
        Decoration::new(
            at("old_fn"),
            DecorationKind::Strikethrough(ThemeColor::Role(ColorRole::Primary)),
        ),
        Decoration::new(at("pale"), DecorationKind::Strikethrough(PALE.into())),
    ]
}

fn area() -> Box<dyn Widget> {
    Box::new(
        code_area(EditHistory::new(openapp_text::GapBuffer::from(
            LINE.to_string(),
        )))
        .gutter(false)
        .font_size(32.0)
        .decorations(Signal::new(decorations())),
    )
}

/// `top` laid source-over on the opaque `ground`.
fn over(ground: Color, top: Color) -> Color {
    let a = u16::from(top.a());
    let mix = |t: u8, g: u8| ((u16::from(t) * a + u16::from(g) * (255 - a) + 127) / 255) as u8;
    Color::rgb(
        mix(top.r(), ground.r()),
        mix(top.g(), ground.g()),
        mix(top.b(), ground.b()),
    )
}

/// The four expected colours in `theme` (the PAINTING theme): squiggle, band,
/// Primary strike, literal strike.
fn expected(theme: &Theme) -> [Color; 4] {
    let ground = defaults::code_area(theme).background;
    [
        defaults::graphic_on(theme, ColorRole::Error, ground),
        over(ground, theme.warning.with_alpha(0x66)),
        defaults::graphic_on(theme, ColorRole::Primary, ground),
        defaults::graphic_on(theme, PALE, ground),
    ]
}

fn near(rgba: &[u8], c: Color, tol: i16) -> usize {
    rgba.chunks_exact(4)
        .filter(|p| {
            (i16::from(p[0]) - i16::from(c.r())).abs() <= tol
                && (i16::from(p[1]) - i16::from(c.g())).abs() <= tol
                && (i16::from(p[2]) - i16::from(c.b())).abs() <= tol
        })
        .count()
}

fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// The offender lines for one case.
fn verdict(name: &str, h: &mut HeadlessHarness<WidgetApp>, want: [Color; 4]) -> Vec<String> {
    let rgba = h.framebuffer_rgba();
    let mut out = Vec::new();
    for ((what, colour), min) in [
        "TODO squiggle (Error)",
        "bad band (Warning·0x66)",
        "old_fn strike (Primary)",
        "pale strike (literal, floored)",
    ]
    .into_iter()
    .zip(want)
    .zip([4, 20, 4, 4])
    {
        let n = near(&rgba, colour, 2);
        if n < min {
            out.push(format!(
                "{name}: {what} — {} reached {n} px (want ≥ {min})",
                hex(colour)
            ));
        }
    }
    // A floored literal never paints as itself (card w3-29 Q2): where the
    // floor moved it, the literal's own colour is absent.
    let floored = want[3];
    if floored != PALE {
        let n = near(&rgba, PALE, 2);
        if n > 0 {
            out.push(format!("{name}: the literal strike {} painted unfloored ({n} px) — a stroke is floored whatever its colour came from", hex(PALE)));
        }
    }
    out
}

fn mount(
    theme: Signal<Theme>,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(build()))).theme(theme);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// A brand whose error / warning / primary no stock theme carries.
fn brand() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgb(0x00, 0x6E, 0x5A);
    t.error = Color::rgb(0x9C, 0x3A, 0x00);
    t.warning = Color::rgb(0x8A, 0x5A, 0x00);
    t
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=e2e; mechanism=card w3-29 R2 — a CodeArea's decorations resolve at paint against the PAINTING theme (light / dark / live swap / increase contrast / with_theme brand scope in a light window): the Role(Error) squiggle is the spell-check squiggle's colour, the RoleAlpha(Warning) band is Warning·0x66 over the ground, the Role(Primary) strike and a LITERAL strike are floored to 3:1 on the ground
#[test]
fn every_decoration_follows_the_painting_theme() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let (light, dark) = (Theme::light(), Theme::dark());
        // Why the dark leg strokes with Primary (coordinator condition 2):
        // the stock `error` and `warning` fills are MODE-INDEPENDENT, so on
        // their own they cannot tell a dark resolve from a light one.
        assert!(
            light.error == dark.error && light.warning == dark.warning,
            "precondition: stock error / warning are the same fill in light and dark — \
             the reason the dark leg's discriminator is the Primary strikethrough; \
             if this changed, re-check the discriminators below"
        );
        let (el, ed) = (expected(&light), expected(&dark));
        assert_ne!(
            el[2], ed[2],
            "precondition: the Primary strike differs light vs dark (the dark leg's discriminator)"
        );
        assert_ne!(
            el[3], PALE,
            "precondition: the literal near-white strike is floored on the light ground"
        );
        for theme in [&light, &dark, &brand()] {
            let ground = defaults::code_area(theme).background;
            assert_eq!(
                defaults::graphic_on(theme, ColorRole::Error, ground),
                defaults::error_graphic(theme, ground),
                "a Role(Error) squiggle is the spell-check squiggle's colour, byte for byte"
            );
        }
        let mut out = Vec::new();

        for (name, theme) in [("light", light.clone()), ("dark", dark.clone())] {
            let mut h = mount(Signal::new(theme.clone()), area);
            out.extend(verdict(name, &mut h, expected(&theme)));
        }

        // A live swap: light, then the window theme becomes dark.
        {
            let sig = Signal::new(Theme::light());
            let mut h = mount(sig.clone(), area);
            sig.set(Theme::dark());
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            out.extend(verdict("light → dark swap", &mut h, ed));
        }

        // Increase contrast through the runtime's accessibility ingestion.
        {
            let mut h = mount(Signal::new(Theme::light()), area);
            let mut prefs = AccessibilityPreferences::default();
            prefs.increase_contrast = true;
            h.env().set_accessibility_prefs(prefs);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let want = expected(&Theme::light().adapted_for_accessibility(&prefs));
            out.extend(verdict("light + increase contrast", &mut h, want));
        }

        // A `with_theme` scope inside a light window.
        {
            let mut h = mount(Signal::new(Theme::light()), || {
                Box::new(with_theme(ThemeSpec::from_roles(brand(), false), area()))
            });
            let want = expected(&ThemeSpec::from_roles(brand(), false).resolve());
            out.extend(verdict("with_theme(brand) scope", &mut h, want));
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "[w3-29 R2] a decoration did not follow the painting theme:\n  {}",
        offenders.join("\n  ")
    );
}
