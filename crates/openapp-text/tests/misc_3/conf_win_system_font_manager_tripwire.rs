//! Windows-port Wave 1 (build-06): the DirectWrite tripwire, headless.
//!
//! The Windows Skia build lights DirectWrite as the system font manager
//! (settled from the skia-bindings source, `docs/build/WINDOWS_BUILD.md`);
//! if that ever regresses every label on Windows is tofu. This pins, on the
//! HOST manager (explicitly not the bundled test font): a platform UI family
//! resolves, the legacy default typeface exists, and a Latin string shapes
//! with no `.notdef` glyphs. On macOS the same arms are green coverage seams.

use skia_safe::{Font, FontMgr, FontStyle};

#[cfg(target_os = "macos")]
const PLATFORM_UI_FAMILY: &str = "Helvetica";
#[cfg(windows)]
const PLATFORM_UI_FAMILY: &str = "Segoe UI";
// LNX-FONTS (ldev-04 / lplat-07): pins fontconfig's DejaVu Sans; the CI image installs fonts-dejavu-core
#[cfg(not(any(target_os = "macos", windows)))]
const PLATFORM_UI_FAMILY: &str = "DejaVu Sans";

#[test]
fn host_font_manager_resolves_the_platform_ui_family() {
    let mgr = FontMgr::new();
    assert!(
        mgr.count_families() > 0,
        "host FontMgr enumerates no families"
    );
    let mut set = mgr.match_family(PLATFORM_UI_FAMILY);
    assert!(
        set.count() > 0,
        "host FontMgr resolves no styles for `{PLATFORM_UI_FAMILY}` (DirectWrite/CoreText missing?)"
    );
}

#[test]
fn host_default_typeface_shapes_latin_without_notdef() {
    let mgr = FontMgr::new();
    let tf = mgr
        .legacy_make_typeface(None, FontStyle::default())
        .expect("host FontMgr has a default typeface");
    let font = Font::new(tf, 13.0);
    let glyphs = font.str_to_glyphs_vec("Hello, World!");
    assert_eq!(glyphs.len(), "Hello, World!".chars().count());
    let tofu = glyphs.iter().filter(|&&g| g == 0).count();
    assert_eq!(
        tofu, 0,
        "{tofu} .notdef glyph(s) in a plain Latin string: {glyphs:?}"
    );
    let (width, _) = font.measure_str("Hello, World!", None);
    assert!(
        width > 30.0,
        "measured width {width} is implausible for 13px text"
    );
}
