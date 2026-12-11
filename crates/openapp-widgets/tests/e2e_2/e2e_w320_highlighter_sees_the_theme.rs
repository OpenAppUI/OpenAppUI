//! **The syntax highlighter sees the painting theme** (card `w3-20`).
//!
//! A CodeArea's per-line tokenizer is handed the painting node's RESOLVED
//! theme — a `with_theme` scope, dark mode, a live theme swap and increase
//! contrast included — so an app derives every token ink from a ROLE
//! (`defaults::accent_ink`: the accent role read as text on the editor's
//! `surface`, by the 4.5:1 bar) and no highlighter constant survives a theme.
//!
//! Each case mounts a CodeArea whose highlighter inks `fn` / `"hi"` / `42` as
//! the Primary / Error / Info accent inks of the theme it is HANDED, and checks
//! two things under the real runtime:
//!
//! * the theme the highlighter was handed resolves to exactly the case's
//!   expected inks (the plumbing), and
//! * every one of those three inks reaches the PIXELS (a 32 px font, so glyph
//!   stems carry fully-covered pixels of the exact ink; the gutter is off, and
//!   no other editor chrome paints an accent ink).
//!
//! Discriminators: the light and dark inks differ for every token (checked);
//! a highlighter handed a stale theme fails every non-light case.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{defaults, AccessibilityPreferences, ColorRole, GroundRole, Theme, ThemeSpec};
use openapp_text::{EditHistory, HighlightSpan, ResolvedRunStyle};
use openapp_widget::{Styled as _, Widget, WidgetApp};
use openapp_widgets::{code_area, column, with_theme};

use crate::common::on_main;

const LINE: &str = "fn main() { let s = \"hi\"; 42 }";

const WIN: Size = Size {
    width: 900.0,
    height: 200.0,
};

/// The three token inks of `theme`: Primary, Error, Info read as text on the
/// editor's `surface`.
fn inks(theme: &Theme) -> [Color; 3] {
    [ColorRole::Primary, ColorRole::Error, ColorRole::Info]
        .map(|role| defaults::accent_ink(theme, role, GroundRole::Surface))
}

fn tokens(line: &str, theme: &Theme) -> Vec<HighlightSpan> {
    let [kw, string, number] = inks(theme);
    let at = |tok: &str| line.find(tok).map(|i| i..i + tok.len());
    [("fn", kw), ("\"hi\"", string), ("42", number)]
        .into_iter()
        .filter_map(|(tok, ink)| {
            Some(HighlightSpan::new(
                at(tok)?,
                ResolvedRunStyle::default().with_color(Some(ink)),
            ))
        })
        .collect()
}

/// A CodeArea whose highlighter records the inks of every theme it is handed.
fn area(seen: Rc<RefCell<Vec<[Color; 3]>>>) -> Box<dyn Widget> {
    Box::new(
        code_area(EditHistory::new(openapp_text::GapBuffer::from(
            LINE.to_string(),
        )))
        .gutter(false)
        .font_size(32.0)
        .highlighter(move |line: &str, _: usize, theme: &Theme| {
            seen.borrow_mut().push(inks(theme));
            tokens(line, theme)
        }),
    )
}

fn count(rgba: &[u8], c: Color) -> usize {
    rgba.chunks_exact(4)
        .filter(|p| p[0] == c.r() && p[1] == c.g() && p[2] == c.b())
        .count()
}

fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// The offender lines for one case: the last handed theme's inks against
/// `want`, and each wanted ink's pixels.
fn verdict(
    name: &str,
    h: &mut HeadlessHarness<WidgetApp>,
    seen: &Rc<RefCell<Vec<[Color; 3]>>>,
    want: [Color; 3],
) -> Vec<String> {
    let mut out = Vec::new();
    match seen.borrow().last() {
        None => out.push(format!("{name}: the highlighter was never called")),
        Some(got) if *got != want => out.push(format!(
            "{name}: the highlighter was handed a theme whose token inks are {:?}, \
             not the painting theme's {:?}",
            got.map(hex),
            want.map(hex)
        )),
        Some(_) => {}
    }
    let rgba = h.framebuffer_rgba();
    for (token, ink) in ["fn", "\"hi\"", "42"].into_iter().zip(want) {
        if count(&rgba, ink) < 4 {
            out.push(format!(
                "{name}: token {token} — its ink {} never reached the pixels",
                hex(ink)
            ));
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

/// A brand whose accent roles no stock theme carries.
fn brand() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgb(0x00, 0x6E, 0x5A);
    t.error = Color::rgb(0x9C, 0x3A, 0x00);
    t.info = Color::rgb(0x4B, 0x2C, 0x9E);
    t
}

#[test]
fn every_token_ink_is_the_painting_themes_accent_ink() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let (light, dark) = (inks(&Theme::light()), inks(&Theme::dark()));
        for i in 0..3 {
            assert_ne!(
                light[i], dark[i],
                "precondition: token {i} must differ light vs dark"
            );
        }
        let mut out = Vec::new();

        // Stock themes, each as the window theme.
        for (name, theme) in [
            ("light", Theme::light()),
            ("dark", Theme::dark()),
            ("devtools_graphite", Theme::devtools_graphite()),
        ] {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let s = Rc::clone(&seen);
            let mut h = mount(Signal::new(theme.clone()), move || area(s));
            out.extend(verdict(name, &mut h, &seen, inks(&theme)));
        }

        // A live swap: light, then the window theme becomes dark.
        {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let s = Rc::clone(&seen);
            let sig = Signal::new(Theme::light());
            let mut h = mount(sig.clone(), move || area(s));
            sig.set(Theme::dark());
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            out.extend(verdict("light → dark swap", &mut h, &seen, dark));
        }

        // Increase contrast through the runtime's accessibility ingestion.
        {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let s = Rc::clone(&seen);
            let mut h = mount(Signal::new(Theme::light()), move || area(s));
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
            let want = inks(&Theme::light().adapted_for_accessibility(&prefs));
            out.extend(verdict("light + increase contrast", &mut h, &seen, want));
        }

        // A `with_theme` scope inside a light window.
        {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let s = Rc::clone(&seen);
            let mut h = mount(Signal::new(Theme::light()), move || {
                Box::new(with_theme(ThemeSpec::from_roles(brand(), false), area(s)))
            });
            let want = inks(&ThemeSpec::from_roles(brand(), false).resolve());
            out.extend(verdict("with_theme(brand) scope", &mut h, &seen, want));
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "a syntax token did not follow the painting theme:\n  {}",
        offenders.join("\n  ")
    );
}
