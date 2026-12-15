//! ===========================================================================
//! **`LcdDisplay` and `Icon` take their ink through `Styled::color`.**
//! ===========================================================================
//!
//! Card `lcd-icon-styled` (docs/build/style-axes/): both widgets used to carry
//! a widget-private, non-reactive color builder (`LcdDisplay::color(Color)`,
//! `Icon::tint(Color)`) — an informal fourth style path beside the three axes.
//! Both now `impl Styled`; `color` means ink, as everywhere else.
//!
//! What is pinned, through the REAL pipeline (`WidgetApp` → `HeadlessHarness`
//! → framebuffer pixels; the mock lane only for the LCD's per-segment alpha):
//!
//! * `.color(Signal<Color>)` is reactive on both widgets (a `set` repaints);
//! * with no `.color`, both follow the CASCADE — a parent `.color(X)` and a
//!   `with_theme` scope's `on_background`;
//! * the LCD's dim segments derive from whichever lit ink won, cascade included;
//! * the icon colour ladder (`openapp_paint::Icon` "Colour ladder"), both
//!   directions: an INHERITED colour never beats a `Tinted` or `Original`
//!   resource (multi-colour artwork is not flattened by its parent), while the
//!   icon's OWN `.color(..)` beats both;
//! * neither widget paints a box, so the box properties are rejected loudly.
//!
//! RED before the card: the reactive-builder tests did not compile (the old
//! builders took a plain `Color`, `Icon` had no `color`), and an untinted
//! standalone icon painted its authored colours (black for every `OpenIcon`
//! glyph — `stroke="currentColor"` resolves to black) whatever the theme.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Icon as IconResource, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_widget::{Runtime, Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{column, container, icon, lcd_display, spacer_of, text, with_theme};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 120.0,
};

/// Sentinel inks — no theme role, no palette constant, pairwise far apart.
const X: Color = Color::rgb(0x12, 0xB4, 0x5A);
const Y: Color = Color::rgb(0xC3, 0x21, 0x7E);
const Z: Color = Color::rgb(0x2A, 0x3C, 0xE1);
/// A resource-level `.tint(..)`.
const R: Color = Color::rgb(0xE8, 0x7A, 0x10);

/// Authored colours of the multi-colour fixture.
const AUTHORED_LEFT: Color = Color::rgb(0xD0, 0x20, 0x20);
const AUTHORED_RIGHT: Color = Color::rgb(0x20, 0x40, 0xD0);

/// A monochrome glyph authored in black — the shape of every `OpenIcon`.
const GLYPH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <rect x="0" y="0" width="24" height="24" fill="#000000"/>
</svg>"##;

/// A deliberately multi-colour picture: two authored halves.
const TWO_COLOR_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <rect x="0" y="0" width="12" height="24" fill="#D02020"/>
  <rect x="12" y="0" width="12" height="24" fill="#2040D0"/>
</svg>"##;

fn glyph() -> IconResource {
    IconResource::template(GLYPH_SVG).expect("parse glyph fixture")
}

fn two_color() -> IconResource {
    IconResource::original(TWO_COLOR_SVG).expect("parse two-colour fixture")
}

/// `Theme::light()` with `on_background` moved to `ink` — the cascade's root
/// foreground for a `with_theme` scope.
fn theme_with_ink(ink: Color) -> Theme {
    let mut t = Theme::light();
    t.on_background = ink;
    t
}

/// Mount `build()` (inset from the window origin) under `Theme::light()`.
fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    mount_with(Theme::light(), build)
}

fn mount_with(
    theme: Theme,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            column().child(spacer_of(16.0)).child(
                container()
                    .padding(openapp_geo::Insets::uniform(16.0))
                    .body(build()),
            ),
        )
    })
    .theme(Signal::new(theme));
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

/// Framebuffer pixels within ±2 per channel of `c` (the glyph interior is an
/// exact mask colour; ±2 absorbs premultiply round-trips, not blending).
fn count(h: &mut HeadlessHarness<WidgetApp>, c: Color) -> usize {
    h.framebuffer_rgba()
        .chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(c.r()) <= 2 && p[1].abs_diff(c.g()) <= 2 && p[2].abs_diff(c.b()) <= 2
        })
        .count()
}

/// A readout lights at least this many pixels in its lit ink ("8" lights all
/// seven bars; each bar is 4 px thick and ≥ 12 px long).
const MIN_INK: usize = 100;

fn assert_ink(h: &mut HeadlessHarness<WidgetApp>, c: Color, what: &str) {
    let n = count(h, c);
    assert!(
        n >= MIN_INK,
        "{what}: expected ≥ {MIN_INK} pixels of {c:?}, found {n}"
    );
}

fn assert_no_ink(h: &mut HeadlessHarness<WidgetApp>, c: Color, what: &str) {
    let n = count(h, c);
    assert!(n == 0, "{what}: expected no pixel of {c:?}, found {n}");
}

// ─────────────────────────────────────────────────────────────────────────────
// LcdDisplay
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn lcd_lit_ink_is_the_reactive_styled_color() {
    on_main(|| {
        let ink = Signal::new(X);
        let bound = ink.clone();
        let mut h = mount(move || Box::new(lcd_display("8").color(bound)));
        assert_ink(&mut h, X, "LcdDisplay .color(Signal = X)");
        ink.set(Y);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_ink(&mut h, Y, "LcdDisplay after Signal::set(Y)");
        assert_no_ink(&mut h, X, "LcdDisplay after Signal::set(Y) — stale X ink");
    });
}

#[test]
fn lcd_lit_ink_inherits_a_parent_color() {
    on_main(|| {
        let mut h = mount(|| Box::new(container().color(X).body(lcd_display("8"))));
        assert_ink(&mut h, X, "LcdDisplay under container().color(X)");
    });
}

#[test]
fn lcd_lit_ink_follows_a_with_theme_scope() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(with_theme(
                ThemeSpec::from_roles(theme_with_ink(Z), false),
                lcd_display("8"),
            ))
        });
        assert_ink(&mut h, Z, "LcdDisplay inside with_theme(on_background = Z)");
    });
}

/// Mock lane: the per-segment paint carries the alpha split the pixels blend
/// away. `"1"` lights b,c (2 bars) and leaves 5 dim.
#[test]
fn lcd_dim_segments_derive_from_the_cascade_sourced_lit_ink() {
    let fills = on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.subscribe_theme(Signal::new(Theme::light()));
        let root = rt.scope_run(|| container().color(X).body(lcd_display("1")));
        let (root, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(root);
        let mut p = MockPainter::default();
        rt.tick(&[], WIN, &mut p);
        p.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRrect {
                    paint: Paint::Solid(c),
                    ..
                } => Some(*c),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    let same_rgb = |c: &Color| (c.r(), c.g(), c.b()) == (X.r(), X.g(), X.b());
    let lit = fills
        .iter()
        .filter(|c| same_rgb(c) && c.a() == 0xFF)
        .count();
    let dim = fills
        .iter()
        .filter(|c| same_rgb(c) && c.a() > 0 && c.a() < 0x60)
        .count();
    assert_eq!(
        (lit, dim),
        (2, 5),
        "\"1\" under a parent .color(X): 2 lit bars in X and 5 dim bars in a \
         low alpha of the SAME inherited X — segment fills: {fills:?}"
    );
}

#[test]
#[should_panic(expected = "does not support `background`")]
fn lcd_rejects_box_properties() {
    let _ = lcd_display("1").background(Paint::Solid(X));
}

// ─────────────────────────────────────────────────────────────────────────────
// Icon — the colour ladder, both directions
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn untinted_icon_ink_inherits_a_parent_color() {
    on_main(|| {
        let mut h = mount(|| Box::new(container().color(X).body(icon(glyph()).width(24.0))));
        assert_ink(&mut h, X, "untinted Icon under container().color(X)");
    });
}

#[test]
fn untinted_icon_ink_follows_a_with_theme_scope() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(with_theme(
                ThemeSpec::from_roles(theme_with_ink(Z), false),
                icon(glyph()).width(24.0),
            ))
        });
        assert_ink(
            &mut h,
            Z,
            "untinted Icon inside with_theme(on_background = Z)",
        );
    });
}

#[test]
fn icon_color_is_reactive() {
    on_main(|| {
        let ink = Signal::new(X);
        let bound = ink.clone();
        let mut h = mount(move || Box::new(icon(glyph()).width(24.0).color(bound)));
        assert_ink(&mut h, X, "Icon .color(Signal = X)");
        ink.set(Y);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_ink(&mut h, Y, "Icon after Signal::set(Y)");
        assert_no_ink(&mut h, X, "Icon after Signal::set(Y) — stale X ink");
    });
}

/// Rung 3 beats rung 4: an inherited colour never flattens a declared
/// multi-colour resource.
#[test]
fn parent_color_does_not_flatten_an_original_icon() {
    on_main(|| {
        let mut h = mount(|| Box::new(container().color(X).body(icon(two_color()).width(24.0))));
        assert_ink(
            &mut h,
            AUTHORED_LEFT,
            "Original Icon under .color(X), left half",
        );
        assert_ink(
            &mut h,
            AUTHORED_RIGHT,
            "Original Icon under .color(X), right half",
        );
        assert_no_ink(&mut h, X, "Original Icon under .color(X) — flattened to X");
    });
}

/// Rung 1 beats rung 3: the icon's OWN colour masks even a declared
/// multi-colour resource (an explicit builder is never a silent no-op).
#[test]
fn own_color_masks_even_an_original_icon() {
    on_main(|| {
        let mut h = mount(|| Box::new(icon(two_color()).width(24.0).color(X)));
        assert_ink(&mut h, X, "Original Icon with its own .color(X)");
        assert_no_ink(&mut h, AUTHORED_LEFT, "own .color(X) left authored ink");
        assert_no_ink(&mut h, AUTHORED_RIGHT, "own .color(X) left authored ink");
    });
}

/// Rung 1 beats rung 2.
#[test]
fn own_color_beats_a_resource_tint() {
    on_main(|| {
        let mut h = mount(|| Box::new(icon(glyph().tint(R)).width(24.0).color(X)));
        assert_ink(&mut h, X, "resource .tint(R) + own .color(X)");
        assert_no_ink(&mut h, R, "resource .tint(R) + own .color(X) — tint won");
    });
}

/// Rung 2 beats rung 4.
#[test]
fn resource_tint_beats_the_inherited_ink() {
    on_main(|| {
        let mut h =
            mount(|| Box::new(container().color(X).body(icon(glyph().tint(R)).width(24.0))));
        assert_ink(&mut h, R, "resource .tint(R) under a parent .color(X)");
        assert_no_ink(
            &mut h,
            X,
            "resource .tint(R) under a parent .color(X) — inherited won",
        );
    });
}

#[test]
#[should_panic(expected = "does not support `background`")]
fn icon_rejects_box_properties() {
    let _ = icon(glyph()).background(Paint::Solid(X));
}

// ─────────────────────────────────────────────────────────────────────────────
// One accessibility story for ink — the rule `Text` follows
// ─────────────────────────────────────────────────────────────────────────────

/// With no local colour the ink is the cascade's colour, whose roles were
/// adapted ONCE at theme ingestion; a local `.color(X)` paints as given. `Text`,
/// `LcdDisplay` and `Icon` follow the same rule under increase-contrast.
#[test]
fn ink_follows_the_text_rule_under_increase_contrast() {
    let gray = Color::rgb(0x80, 0x80, 0x80);
    let theme = theme_with_ink(gray);
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    let adapted = theme.adapted_for_accessibility(&prefs).on_background;
    assert_ne!(
        (adapted.r(), adapted.g(), adapted.b()),
        (gray.r(), gray.g(), gray.b()),
        "precondition: increase-contrast moves a mid-gray on_background"
    );
    type Build = fn(Option<Color>) -> Box<dyn Widget>;
    let cases: [(&str, Build); 3] = [
        ("Text", |ink| {
            let t = text("IIII").font_size(48.0);
            Box::new(match ink {
                Some(c) => t.color(c),
                None => t,
            })
        }),
        ("LcdDisplay", |ink| {
            let l = lcd_display("8");
            Box::new(match ink {
                Some(c) => l.color(c),
                None => l,
            })
        }),
        ("Icon", |ink| {
            let i = icon(glyph()).width(24.0);
            Box::new(match ink {
                Some(c) => i.color(c),
                None => i,
            })
        }),
    ];
    on_main(move || {
        for (name, build) in cases {
            for local in [None, Some(X)] {
                let mut h = mount_with(theme.clone(), move || build(local));
                h.env().set_accessibility_prefs(prefs);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                match local {
                    None => {
                        assert_ink(&mut h, adapted, &format!("{name}: cascade ink, adapted"));
                        // Unadapted ink would fill as many pixels as the adapted
                        // one; a few anti-aliased edge pixels pass through gray.
                        let (a, g) = (count(&mut h, adapted), count(&mut h, gray));
                        assert!(
                            g * 20 < a,
                            "{name}: {g} pixels of the UNADAPTED role ink vs {a} adapted"
                        );
                    }
                    Some(x) => assert_ink(&mut h, x, &format!("{name}: local .color as given")),
                }
            }
        }
    });
}
