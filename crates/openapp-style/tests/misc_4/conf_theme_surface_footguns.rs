//! Two style-surface footguns, read from the umbrella's API baseline
//! (`api/openapp.txt`):
//! - the theme's light/dark mode is metadata fixed when the theme is built or
//!   resolved, so it is readable through `Theme::is_dark()` only — a writable
//!   public field let any owner flip it while every role stayed put;
//! - a colour declaration accepts a read-only signal (a `derived` output, a
//!   widget's `*_signal()` getter) the way the font-size and background
//!   declarations already do.

use std::path::PathBuf;

fn api() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn the_theme_mode_has_no_public_field() {
    let api = api();
    let field: Vec<&str> = api
        .lines()
        .filter(|l| l.starts_with("openapp::Theme::is_dark: field"))
        .collect();
    assert!(
        field.is_empty(),
        "the mode bit must not be a writable pub field: {field:#?}"
    );
    assert!(
        api.lines()
            .any(|l| l == "openapp::Theme::is_dark: fn(&self) -> bool"),
        "the mode stays readable through Theme::is_dark()"
    );
}

#[test]
fn a_colour_declaration_accepts_a_read_signal() {
    let api = api();
    for payload in ["openapp::Color", "openapp::ThemeColor"] {
        let want = format!(
            "openapp::ReadSignal: impl openapp::IntoThemeColor for openapp::ReadSignal<{payload}>"
        );
        assert!(api.lines().any(|l| l == want), "missing `{want}`");
    }
}

/// The read-signal declaration follows its source: a `derived` colour handed
/// to a colour declaration reads the source's current value.
#[test]
fn a_derived_colour_declaration_follows_its_source() {
    use openapp_paint::Color;
    use openapp_signals::{derived, Signal};
    use openapp_style::{IntoThemeColor, ThemeColor};
    openapp_test_worker::on_main(|| {
        let source = Signal::new(Color::rgb(10, 20, 30));
        let read = source.clone();
        let declared = derived(move || read.get()).into_theme_color();
        assert_eq!(declared.get(), ThemeColor::Literal(Color::rgb(10, 20, 30)));
        source.set(Color::rgb(40, 50, 60));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(declared.get(), ThemeColor::Literal(Color::rgb(40, 50, 60)));
    });
}
