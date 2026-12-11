//! ===========================================================================
//! **An icon's construction-time intent holds in every host.**
//! ===========================================================================
//!
//! Card `icon-intent`. `Icon::original(svg)` is artwork: no host ever
//! flattens it — standalone, inside a Button, under a parent `.color(..)`,
//! under a `with_theme` scope. `Icon::template(svg)` is a glyph: it takes the
//! ink of every one of those hosts. `.tint(c)` is a pre-tinted asset: it
//! ignores them all. Only the icon widget's OWN `.color(..)` outranks the
//! intent (pinned in `behav_style_axes_lcd_icon_ink`).
//!
//! RED before the card: does not compile (`Icon::template` / `Icon::original`
//! do not exist); an untinted multi-colour SVG needed `.keep_authored()` —
//! forgetting it flattened the artwork with no warning.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::{Color, Icon as IconResource};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable, Theme, ThemeSpec};
use openapp_widget::{Styled, Widget, WidgetApp};
use openapp_widgets::{button, column, container, icon, spacer_of, with_theme};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 120.0,
};

/// A parent `.color(..)`.
const X: Color = Color::rgb(0x12, 0xB4, 0x5A);
/// A `with_theme` scope's `on_background`.
const Z: Color = Color::rgb(0x2A, 0x3C, 0xE1);
/// A pre-tint.
const R: Color = Color::rgb(0xE8, 0x7A, 0x10);

const AUTHORED_LEFT: Color = Color::rgb(0xD0, 0x20, 0x20);
const AUTHORED_RIGHT: Color = Color::rgb(0x20, 0x40, 0xD0);

/// Artwork: two authored halves.
const TWO_COLOR_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <rect x="0" y="0" width="12" height="24" fill="#D02020"/>
  <rect x="12" y="0" width="12" height="24" fill="#2040D0"/>
</svg>"##;

/// A glyph: one `currentColor` shape.
const GLYPH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <rect x="0" y="0" width="24" height="24" fill="currentColor"/>
</svg>"##;

fn artwork() -> IconResource {
    IconResource::original(TWO_COLOR_SVG).expect("parse artwork")
}

fn glyph() -> IconResource {
    IconResource::template(GLYPH_SVG).expect("parse glyph")
}

fn scoped_theme() -> ThemeSpec {
    let mut t = Theme::light();
    t.on_background = Z;
    ThemeSpec::from_roles(t, false)
}

/// Builds a host widget around an icon resource.
type IconHost = fn(IconResource) -> Box<dyn Widget>;

/// The four hosts, each wrapping the icon resource `res`.
fn hosts() -> [(&'static str, IconHost); 4] {
    [
        ("standalone", |res| Box::new(icon(res))),
        ("parent .color(X)", |res| {
            Box::new(container().color(X).body(icon(res)))
        }),
        ("with_theme(on_background = Z)", |res| {
            Box::new(with_theme(scoped_theme(), icon(res)))
        }),
        // Icon-only, so the only ink in the button is the glyph; the button's
        // own label ink (its resting style) is X.
        ("icon-only Button, label ink X", |res| {
            Box::new(button("").icon(res).style(Style::default().with_color(X)))
        }),
    ]
}

fn mount(
    make: fn(IconResource) -> Box<dyn Widget>,
    res: fn() -> IconResource,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column().child(spacer_of(16.0)).child(
                container()
                    .padding(openapp_geo::Insets::uniform(16.0))
                    .body(make(res())),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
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

fn count(h: &mut HeadlessHarness<WidgetApp>, c: Color) -> usize {
    h.framebuffer_rgba()
        .chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(c.r()) <= 2 && p[1].abs_diff(c.g()) <= 2 && p[2].abs_diff(c.b()) <= 2
        })
        .count()
}

/// Even the smallest host (a button's glyph box) paints this many pixels of
/// each half.
const MIN_INK: usize = 40;

#[test]
fn original_artwork_is_never_flattened_by_its_host() {
    on_main(|| {
        for (host, make) in hosts() {
            let mut h = mount(make, artwork);
            let (l, r) = (count(&mut h, AUTHORED_LEFT), count(&mut h, AUTHORED_RIGHT));
            assert!(
                l >= MIN_INK && r >= MIN_INK,
                "Original artwork, {host}: authored halves painted {l} / {r} pixels — flattened"
            );
            for (name, ink) in [("X", X), ("Z", Z)] {
                // A button's label ink X exists only as the glyph's host ink
                // here (empty label), so any X pixel is a flattened half.
                let n = count(&mut h, ink);
                assert!(
                    n == 0,
                    "Original artwork, {host}: {n} pixels of host ink {name}"
                );
            }
        }
    });
}

#[test]
fn template_glyph_takes_the_ink_of_every_host() {
    on_main(|| {
        let expected = [None, Some(X), Some(Z), Some(X)];
        for ((host, make), want) in hosts().into_iter().zip(expected) {
            let Some(want) = want else {
                continue; // standalone: the window's own foreground, pinned elsewhere
            };
            let mut h = mount(make, glyph);
            let n = count(&mut h, want);
            assert!(
                n >= MIN_INK,
                "Template glyph, {host}: {n} pixels of the host ink"
            );
        }
    });
}

#[test]
fn tinted_asset_ignores_every_host() {
    on_main(|| {
        for (host, make) in hosts() {
            let mut h = mount(make, || glyph().tint(R));
            let n = count(&mut h, R);
            assert!(n >= MIN_INK, "Tinted asset, {host}: {n} pixels of its tint");
            for (name, ink) in [("X", X), ("Z", Z)] {
                let n = count(&mut h, ink);
                assert!(
                    n == 0,
                    "Tinted asset, {host}: {n} pixels of host ink {name}"
                );
            }
        }
    });
}
