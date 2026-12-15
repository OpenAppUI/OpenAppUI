//! **theme-roles finding — `force_system_theme_for_test` installs the FULL
//! theme.**
//!
//! The __test-support hook used to keep only `theme.is_dark()` (it registers an
//! appearance reader returning that bool), so `Theme::system()` answered the
//! stock light / dark theme and a BRANDED theme passed in was silently
//! dropped — `RuntimeProbe::mount(theme)` inherited the same trap. It now
//! returns the forced theme verbatim while the guard lives, and the stock
//! fallback once the guard drops.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;

fn branded(mut t: Theme) -> Theme {
    t.primary = Color::rgb(0x12, 0x34, 0x56);
    t.error = Color::rgb(0xF0, 0x40, 0x60);
    t
}

#[test]
fn a_forced_branded_theme_reaches_theme_system_verbatim() {
    for base in [Theme::light(), Theme::dark()] {
        let want = branded(base.clone());
        {
            let _guard = force_system_theme_for_test(want.clone());
            let got = Theme::system();
            assert_eq!(
                got, want,
                "Theme::system() must return the forced theme verbatim"
            );
            assert_eq!(got.is_dark(), base.is_dark());
        }
        assert_eq!(
            Theme::system(),
            Theme::light(),
            "dropping the guard restores the headless fallback"
        );
    }
}
