//! **Bundled test fonts.**
//!
//! Every text path in the workspace resolves families through the host font
//! manager (`FontMgr::new()`: CoreText on macOS, DirectWrite on Windows,
//! fontconfig on Linux), so text metrics — and with them layout positions,
//! caret geometry and pixel goldens — differed per OS. Under
//! `any(test, feature = "__test-support")` this module installs three bundled
//! families (Noto, SIL OFL 1.1, see `test_fonts/`), each with its real styles:
//!
//! | Family                     | Faces                            | Stands in for |
//! |----------------------------|----------------------------------|---------------|
//! | [`TEST_FONT_FAMILY`]       | Noto Sans Regular/Bold/Italic/Bold Italic  | UI / sans-serif names |
//! | [`TEST_FONT_SERIF_FAMILY`] | Noto Serif Regular/Bold/Italic/Bold Italic | serif names (Georgia, Times) |
//! | [`TEST_FONT_MONO_FAMILY`]  | Noto Sans Mono Regular/Bold      | monospace names (Menlo, Consolas) |
//!
//! and aliases the platform family names onto them ([`bundled_family_for`]), so
//! metrics and shaping are font-file-determined on every host, bold and italic
//! runs shape real Bold / Italic faces, and "a different family" really is a
//! different face. Glyph rasterisation still differs (hinting / AA), which is
//! why text-bearing goldens compare with a per-pixel tolerance band.
//!
//! Wiring: the DEFAULT in every test build.
//! Every thread that reaches its first layout with nothing installed gets the
//! bundled collection. Unstyled text is Noto Sans too: Skia's paragraph
//! `TextStyle` asks for `sans-serif` when no family is set, and that name is
//! aliased onto [`TEST_FONT_FAMILY`]. Text metrics, layout positions and
//! caret geometry are then font-file-determined on macOS, Windows and Linux
//! alike. Glyphs the bundled faces lack (CJK, emoji) still fall back to the
//! host's fonts. A test may still call [`install_test_font`] explicitly (the
//! goldens and the widgets testkit do); installing the same collection twice
//! is harmless.
//!
//! What stays per-host is RASTERISATION: Skia hands a typeface loaded through
//! the system font manager to that platform's scaler (CoreText, DirectWrite,
//! FreeType), so glyph edges differ by a few levels even for the same font
//! file. Pixel goldens keep their tolerance band for that.
//!
//! `OPENAPP_TEST_FONT=system` opts one test process out: nothing is installed
//! implicitly and [`install_test_font`] is a no-op, so the process sees the
//! host font manager — the escape hatch for a test that must observe it.
//! Tests of the install seam itself start from
//! `crate::reset_installed_font_collection_for_test` instead, because the
//! implicit install bumps the install generation they observe.

/// The family the bundled Noto Sans faces are registered under (UI / sans).
pub const TEST_FONT_FAMILY: &str = "OpenAppTest";

/// The family the bundled Noto Serif faces are registered under.
pub const TEST_FONT_SERIF_FAMILY: &str = "OpenAppTestSerif";

/// The family the bundled Noto Sans Mono faces are registered under.
pub const TEST_FONT_MONO_FAMILY: &str = "OpenAppTestMono";

/// Family names that resolve to a bundled family in test builds — the CSS
/// generics the themes use plus the platform UI, serif and monospace families a
/// test may name explicitly ([`bundled_family_for`] says which). A family a
/// test names that is NOT in this list still resolves through the host manager.
pub const ALIASED_FAMILIES: &[&str] = &[
    "system-ui",
    "-apple-system",
    ".AppleSystemUIFont",
    "SF Pro Text",
    "SF Pro Display",
    "SF Pro",
    "Helvetica",
    "Helvetica Neue",
    "Arial",
    "Segoe UI",
    "Cantarell",
    "Noto Sans",
    "Ubuntu",
    "DejaVu Sans",
    "Liberation Sans",
    "sans-serif",
    "serif",
    "Times",
    "Times New Roman",
    "Georgia",
    "monospace",
    "monospace-ui",
    "Menlo",
    "SF Mono",
    "Consolas",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "Liberation Mono",
    "Ubuntu Mono",
    "Source Code Pro",
    "FreeMono",
    "Courier New",
    "Courier",
];

/// The bundled family an [`ALIASED_FAMILIES`] name resolves to: serif names to
/// [`TEST_FONT_SERIF_FAMILY`], monospace names to [`TEST_FONT_MONO_FAMILY`],
/// every other (UI / sans-serif) name to [`TEST_FONT_FAMILY`].
pub fn bundled_family_for(name: &str) -> &'static str {
    match name {
        "serif" | "Times" | "Times New Roman" | "Georgia" => TEST_FONT_SERIF_FAMILY,
        "monospace" | "monospace-ui" | "Menlo" | "SF Mono" | "Consolas" | "Courier New"
        | "Courier" | "DejaVu Sans Mono" | "Noto Sans Mono" | "Liberation Mono" | "Ubuntu Mono"
        | "Source Code Pro" | "FreeMono" => TEST_FONT_MONO_FAMILY,
        _ => TEST_FONT_FAMILY,
    }
}

/// Every bundled face and the family it registers under.
const FACES: &[(&[u8], &str)] = &[
    (
        include_bytes!("../test_fonts/NotoSans-Regular.ttf"),
        TEST_FONT_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSans-Bold.ttf"),
        TEST_FONT_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSans-Italic.ttf"),
        TEST_FONT_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSans-BoldItalic.ttf"),
        TEST_FONT_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSerif-Regular.ttf"),
        TEST_FONT_SERIF_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSerif-Bold.ttf"),
        TEST_FONT_SERIF_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSerif-Italic.ttf"),
        TEST_FONT_SERIF_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSerif-BoldItalic.ttf"),
        TEST_FONT_SERIF_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSansMono-Regular.ttf"),
        TEST_FONT_MONO_FAMILY,
    ),
    (
        include_bytes!("../test_fonts/NotoSansMono-Bold.ttf"),
        TEST_FONT_MONO_FAMILY,
    ),
];

/// The bundled collection: every face under its family and every
/// [`ALIASED_FAMILIES`] entry aliased to its [`bundled_family_for`] family.
/// Unstyled text reaches the sans family through the `sans-serif` alias; it
/// carries no fallback chain, so glyphs the bundled faces lack go to the
/// host's own fallback.
pub fn test_font_collection() -> crate::FontCollection {
    let mut fc = crate::FontCollection::new();
    for (bytes, family) in FACES {
        fc.register_font(
            &crate::Font::from_bytes(bytes).expect("fixture font decodes"),
            family,
        );
    }
    for family in ALIASED_FAMILIES {
        fc.set_family_alias(family, bundled_family_for(family));
    }
    fc
}

/// Install the bundled collection app-wide on this thread (call before the
/// first layout). Returns `false` — and installs nothing — when
/// `OPENAPP_TEST_FONT=system` opts the process out, or when Skia rejects the
/// bytes (never; the file is compiled in).
pub fn install_test_font() -> bool {
    if opted_out() {
        return false;
    }
    crate::install_font_collection(&test_font_collection())
}

/// How `OPENAPP_TEST_FONT` selects the font manager for a test process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestFontMode {
    /// Unset, `bundled`, or unrecognised: the bundled collection is installed
    /// on every thread that reaches a layout with nothing installed.
    Bundled,
    /// `system`: nothing is installed implicitly and [`install_test_font`] is
    /// a no-op — the host manager everywhere.
    System,
}

impl TestFontMode {
    /// Parse the value of `OPENAPP_TEST_FONT` (`None` = unset). Only the exact
    /// value `system` opts out; anything else keeps the bundled default.
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("system") => Self::System,
            _ => Self::Bundled,
        }
    }

    /// The mode the current process runs under.
    pub fn current() -> Self {
        Self::parse(openapp_env::var("OPENAPP_TEST_FONT").ok().as_deref())
    }
}

/// `true` when `OPENAPP_TEST_FONT=system` asks for the real host manager.
pub fn opted_out() -> bool {
    TestFontMode::current() == TestFontMode::System
}

#[cfg(test)]
mod tests {
    use super::{
        bundled_family_for, test_font_collection, TestFontMode, TEST_FONT_FAMILY,
        TEST_FONT_MONO_FAMILY, TEST_FONT_SERIF_FAMILY,
    };

    #[test]
    fn every_bundled_family_holds_its_real_styles() {
        let fc = test_font_collection();
        let styles = |family: &str| -> Vec<(i32, bool)> {
            let mut v: Vec<(i32, bool)> = fc.bundled[family]
                .iter()
                .map(|tf| {
                    let s = tf.font_style();
                    (
                        *s.weight(),
                        s.slant() != skia_safe::font_style::Slant::Upright,
                    )
                })
                .collect();
            v.sort();
            v
        };
        let four = vec![(400, false), (400, true), (700, false), (700, true)];
        assert_eq!(styles(TEST_FONT_FAMILY), four, "Noto Sans R/I/B/BI");
        assert_eq!(styles(TEST_FONT_SERIF_FAMILY), four, "Noto Serif R/I/B/BI");
        assert_eq!(
            styles(TEST_FONT_MONO_FAMILY),
            vec![(400, false), (700, false)],
            "Noto Sans Mono R/B"
        );
    }

    #[test]
    fn serif_and_monospace_names_alias_to_their_own_family() {
        for serif in ["serif", "Georgia", "Times", "Times New Roman"] {
            assert_eq!(bundled_family_for(serif), TEST_FONT_SERIF_FAMILY, "{serif}");
        }
        for mono in [
            "monospace",
            "monospace-ui",
            "Menlo",
            "SF Mono",
            "Consolas",
            "Courier",
            "DejaVu Sans Mono",
            "Noto Sans Mono",
            "Liberation Mono",
            "Ubuntu Mono",
            "Source Code Pro",
            "FreeMono",
        ] {
            assert_eq!(bundled_family_for(mono), TEST_FONT_MONO_FAMILY, "{mono}");
        }
        for sans in [
            "system-ui",
            "Helvetica",
            "Segoe UI",
            "sans-serif",
            "SF Pro Text",
            "Cantarell",
            "Noto Sans",
            "Ubuntu",
            "DejaVu Sans",
            "Liberation Sans",
        ] {
            assert_eq!(bundled_family_for(sans), TEST_FONT_FAMILY, "{sans}");
        }
        let fc = test_font_collection();
        assert_eq!(fc.family_alias("Georgia"), Some(TEST_FONT_SERIF_FAMILY));
        assert_eq!(fc.family_alias("Menlo"), Some(TEST_FONT_MONO_FAMILY));
    }

    #[test]
    fn mode_defaults_to_bundled_and_only_system_opts_out() {
        assert_eq!(TestFontMode::parse(None), TestFontMode::Bundled);
        assert_eq!(TestFontMode::parse(Some("bundled")), TestFontMode::Bundled);
        assert_eq!(TestFontMode::parse(Some("system")), TestFontMode::System);
        // Only the exact escape hatch opts out: a near-miss must NOT silently
        // switch the process to the host font manager.
        for other in ["", "System", "SYSTEM", "1", "noto", "opt-in"] {
            assert_eq!(
                TestFontMode::parse(Some(other)),
                TestFontMode::Bundled,
                "{other:?}"
            );
        }
    }
}
