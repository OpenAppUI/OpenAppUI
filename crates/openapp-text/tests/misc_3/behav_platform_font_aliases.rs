//! Windows-port Wave 3 (plat-07): `FontCollection::platform_default(Platform)`
//! is the OS-correct chain plus the portable family aliases, constructible
//! for all three platforms on every host. `system-ui` / `monospace-ui` and the
//! other platform's concrete names resolve; the CJK Unified chain reorders
//! by the active locale's language; the default layout engine builds on it.
//!
//! Plans: `docs/build/windows-port/INDEX.md` (plat-07) and
//! `docs/build/linux-port/CARDS.md` (lplat-07). Codepoint-range chains are pure
//! policy; the production engine uses the family aliases, not those chains.

use openapp_geo::{Locale, Platform};
use openapp_text::FontCollection;
use std::str::FromStr;

#[test]
fn windows_aliases_resolve_portable_and_mac_names_to_segoe_and_consolas() {
    let fc = FontCollection::platform_default(Platform::Windows);
    for (from, to) in [
        ("system-ui", "Segoe UI"),
        ("monospace-ui", "Consolas"),
        ("Menlo", "Consolas"),
        ("SF Mono", "Consolas"),
        ("SF Pro Text", "Segoe UI"),
        ("Helvetica", "Segoe UI"),
        ("Apple Color Emoji", "Segoe UI Emoji"),
    ] {
        assert_eq!(fc.family_alias(from), Some(to), "{from}");
    }
    assert_eq!(
        fc.family_alias("Segoe UI"),
        None,
        "a native name is not aliased"
    );
}

#[test]
fn macos_aliases_resolve_portable_and_windows_names_to_sf_and_menlo() {
    let fc = FontCollection::platform_default(Platform::MacOs);
    for (from, to) in [
        ("system-ui", "SF Pro Text"),
        ("monospace-ui", "Menlo"),
        ("Segoe UI", "SF Pro Text"),
        ("Consolas", "Menlo"),
    ] {
        assert_eq!(fc.family_alias(from), Some(to), "{from}");
    }
}

#[test]
fn windows_chain_covers_the_scripts_and_reorders_cjk_by_locale() {
    let mut fc = FontCollection::platform_default(Platform::Windows);
    let en = Locale::EN_US;
    assert_eq!(fc.resolve_for_locale(0x41, &en)[0], "Segoe UI", "Latin");
    assert_eq!(fc.resolve_for_locale(0x05D0, &en)[0], "Segoe UI", "Hebrew");
    assert_eq!(
        fc.resolve_for_locale(0x0915, &en)[0],
        "Nirmala UI",
        "Devanagari"
    );
    assert_eq!(
        fc.resolve_for_locale(0x3042, &en)[0],
        "Yu Gothic UI",
        "Hiragana"
    );
    assert_eq!(
        fc.resolve_for_locale(0xAC00, &en)[0],
        "Malgun Gothic",
        "Hangul"
    );
    assert_eq!(
        fc.resolve_for_locale(0x1F600, &en)[0],
        "Segoe UI Emoji",
        "Emoji"
    );
    assert_eq!(
        fc.resolve_for_locale(0x4E00, &en)[0],
        "Microsoft YaHei UI",
        "Han default = zh"
    );

    let ja = Locale::from_str("ja-JP").unwrap();
    fc.set_locale(&ja);
    assert_eq!(
        fc.resolve_for_locale(0x4E00, &ja).to_vec(),
        vec!["Yu Gothic UI", "Microsoft YaHei UI", "Malgun Gothic"],
        "the Japanese locale moves Yu Gothic to the front of the Han chain"
    );
    let ko = Locale::from_str("ko-KR").unwrap();
    fc.set_locale(&ko);
    assert_eq!(fc.resolve_for_locale(0x4E00, &ko)[0], "Malgun Gothic");
    // Other chains are untouched by the CJK preference.
    assert_eq!(fc.resolve_for_locale(0x41, &ko)[0], "Segoe UI");
}

#[test]
fn macos_chain_reorders_han_for_japanese() {
    let mut fc = FontCollection::platform_default(Platform::MacOs);
    let ja = Locale::from_str("ja").unwrap();
    fc.set_locale(&ja);
    assert_eq!(
        fc.resolve_for_locale(0x4E00, &ja)[0],
        "Hiragino Kaku Gothic"
    );
}

#[test]
fn linux_aliases_use_linux_families_and_preserve_metric_aliases() {
    let fc = FontCollection::platform_default(Platform::Linux);
    for name in [
        "system-ui",
        "SF Pro",
        "SF Pro Text",
        "SF Pro Display",
        "Segoe UI",
    ] {
        assert_eq!(fc.family_alias(name), Some("Noto Sans"), "{name}");
    }
    for name in ["monospace", "monospace-ui", "Menlo", "SF Mono", "Consolas"] {
        assert_eq!(fc.family_alias(name), Some("DejaVu Sans Mono"), "{name}");
    }
    for name in ["Apple Color Emoji", "Segoe UI Emoji"] {
        assert_eq!(fc.family_alias(name), Some("Noto Color Emoji"), "{name}");
    }
    for name in ["Helvetica", "Arial", "Courier New"] {
        assert_eq!(fc.family_alias(name), None, "fontconfig owns {name}");
    }
}

#[test]
fn linux_chain_covers_scripts_and_reorders_cjk_by_locale() {
    let mut fc = FontCollection::platform_default(Platform::Linux);
    let en = Locale::EN_US;
    for codepoint in [0x41, 0x03B1, 0x0410] {
        assert_eq!(
            fc.resolve_for_locale(codepoint, &en),
            ["Noto Sans", "DejaVu Sans", "Liberation Sans"]
        );
    }
    for (codepoint, family) in [
        (0x05D0, "Noto Sans Hebrew"),
        (0x0627, "Noto Sans Arabic"),
        (0x0750, "Noto Sans Arabic"),
        (0x0915, "Noto Sans Devanagari"),
        (0x3042, "Noto Sans CJK JP"),
        (0x30A2, "Noto Sans CJK JP"),
        (0xAC00, "Noto Sans CJK KR"),
        (0x1F600, "Noto Color Emoji"),
    ] {
        assert_eq!(fc.resolve_for_locale(codepoint, &en)[0], family);
    }
    assert_eq!(fc.resolve_for_locale(0x4E00, &en)[0], "Noto Sans CJK SC");
    let ja = Locale::from_str("ja-JP").unwrap();
    fc.set_locale(&ja);
    assert_eq!(
        fc.resolve_for_locale(0x4E00, &ja),
        [
            "Noto Sans CJK JP",
            "Noto Sans CJK SC",
            "Noto Sans CJK KR",
            "Source Han Sans",
            "WenQuanYi Zen Hei",
            "Droid Sans Fallback",
        ]
    );
    let ko = Locale::from_str("ko-KR").unwrap();
    fc.set_locale(&ko);
    assert_eq!(fc.resolve_for_locale(0x4E00, &ko)[0], "Noto Sans CJK KR");
    assert_eq!(
        fc.resolve_for_locale(0x10FFFF, &en),
        ["sans-serif", "system-fallback"]
    );
}

/// Run the default production engine in a child process with the bundled test
/// font disabled, without mutating the test runner's environment.
#[cfg(all(feature = "skia", target_os = "linux"))]
#[test]
fn linux_default_engine_monospace_aliases_have_equal_advances_without_tofu() {
    const CHILD: &str = "OPENAPP_LINUX_MONOSPACE_WITNESS_CHILD";
    if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "behav_platform_font_aliases::linux_default_engine_monospace_aliases_have_equal_advances_without_tofu", "--nocapture"])
            .env(CHILD, "1")
            .env("OPENAPP_TEST_FONT", "system")
            .status()
            .expect("run host-font witness");
        assert!(status.success(), "production monospace witness failed");
        return;
    }
    assert_eq!(std::env::var("OPENAPP_TEST_FONT").unwrap(), "system");
    let engine = openapp_text::TextLayoutEngine::new();
    for family in ["monospace-ui", "Menlo", "SF Mono", "Consolas"] {
        let style = openapp_text::TextStyle::plain(13.0, openapp_paint::Color::rgb(0, 0, 0))
            .with_font_family(family.into());
        let widths: Vec<f32> = ["iiiiiiii", "MMMMMMMM"]
            .into_iter()
            .map(|text| {
                let mut p = engine.layout(
                    text,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                );
                assert_eq!(p.notdef_glyph_count(), 0, "{family}");
                let width = p
                    .glyph_boxes_for_test(0, text.len())
                    .iter()
                    .map(|b| b.2)
                    .fold(0.0_f32, f32::max);
                assert!(width > 0.0, "{family} must shape visible glyphs");
                width
            })
            .collect();
        assert!(
            (widths[0] - widths[1]).abs() < 0.001,
            "{family}: {widths:?}"
        );
    }
}

#[cfg(all(feature = "skia", target_os = "linux"))]
#[test]
fn linux_enumerated_font_families_are_individually_resolvable() {
    let mgr = skia_safe::FontMgr::new();
    let families = openapp_text::available_font_families();
    assert!(
        !families.is_empty(),
        "fontconfig must enumerate installed fonts"
    );
    assert!(
        families.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted, unique names"
    );
    for family in families {
        assert!(
            mgr.match_family(&family).count() > 0,
            "{family:?} must resolve as a family name"
        );
    }
}

/// Production path: the DEFAULT engine (`TextLayoutEngine::new()`, which
/// builds on `platform_default`) lays out a `system-ui` paragraph with real
/// glyphs on this host — the alias reaches Skia. Under the `skia` feature
/// only; the stub engine has no glyphs to count.
#[cfg(feature = "skia")]
#[test]
fn default_engine_lays_out_system_ui_with_real_glyphs() {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};
    let sample = "Hamburgefonstiv";
    let style =
        TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("system-ui".to_string());
    let engine = TextLayoutEngine::new();
    let mut p = engine.layout(
        sample,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let boxes = p.glyph_boxes_for_test(0, sample.len());
    assert!(!boxes.is_empty(), "system-ui shaped into glyph boxes");
    assert_eq!(
        p.notdef_glyph_count(),
        0,
        "no .notdef under the platform alias"
    );
    // The alias is a real face: it shapes to the same advance as its target.
    let target = if cfg!(target_os = "macos") {
        "SF Pro Text"
    } else if cfg!(target_os = "linux") {
        let mgr = skia_safe::FontMgr::new();
        [
            "Cantarell",
            "Noto Sans",
            "Ubuntu",
            "DejaVu Sans",
            "Liberation Sans",
        ]
        .into_iter()
        .find(|family| mgr.match_family(family).count() > 0)
        .expect("Linux must have an installed UI family")
    } else {
        "Segoe UI"
    };
    let tstyle = TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family(target.to_string());
    let mut t = engine.layout(
        sample,
        &tstyle,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let adv = |p: &openapp_text::LaidOutParagraph, n: usize| {
        p.glyph_boxes_for_test(0, n)
            .iter()
            .map(|b| b.2)
            .fold(0.0_f32, f32::max)
    };
    assert_eq!(adv(&p, sample.len()), adv(&t, sample.len()));
    assert_eq!(t.notdef_glyph_count(), 0);
}

// W7-10 names both portable families, including the bare monospace spelling.
#[test]
fn bare_monospace_alias_uses_the_platform_mono_face() {
    for (platform, target) in [
        (Platform::MacOs, "Menlo"),
        (Platform::Windows, "Consolas"),
        (Platform::Linux, "DejaVu Sans Mono"),
    ] {
        let collection = FontCollection::platform_default(platform);
        assert_eq!(
            collection.family_alias("monospace"),
            Some(target),
            "w7-10: bare monospace must resolve through the one platform alias table"
        );
    }
}

#[cfg(feature = "skia")]
#[test]
fn portable_aliases_shape_identically_in_engine_and_fast_family_path() {
    use openapp_geo::LayoutDirection;
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{LaidOutParagraph, TextLayoutEngine, TextStyle};
    let sample = "iiii mmmm WWWW";
    let collection = FontCollection::platform_default(Platform::current());
    for alias in ["system-ui", "monospace-ui", "monospace"] {
        let target = collection
            .family_alias(alias)
            .expect("portable alias has a concrete target");
        let shape = |family: &str| {
            let style =
                TextStyle::plain(18.0, Color::rgb(0, 0, 0)).with_font_family(family.to_owned());
            TextLayoutEngine::new().layout(sample, &style, f32::INFINITY, LayoutDirection::Ltr)
        };
        let mut expected = shape(target);
        let mut engine = shape(alias);
        let mut fast = LaidOutParagraph::from_simple_string_in_family(
            sample,
            18.0,
            Color::rgb(0, 0, 0),
            alias,
            LayoutDirection::Ltr,
        );
        assert_eq!(
            expected.notdef_glyph_count(),
            0,
            "host target shapes real glyphs: {target}"
        );
        assert_eq!(
            engine.notdef_glyph_count(),
            0,
            "engine alias shapes real glyphs: {alias}"
        );
        assert_eq!(
            fast.notdef_glyph_count(),
            0,
            "fast alias shapes real glyphs: {alias}"
        );
        assert_eq!(
            engine.intrinsic_size(),
            expected.intrinsic_size(),
            "engine: {alias}"
        );
        assert_eq!(
            fast.intrinsic_size(),
            expected.intrinsic_size(),
            "fast family: {alias}"
        );
    }
}
