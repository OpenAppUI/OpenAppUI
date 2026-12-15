//! The startup floor check: a running macOS below 14.0 gets one notice naming
//! the floor and the running version; 14.0 and later get none.
//!
//! `install_platform_defaults` runs the check once per process on macOS (the
//! source-presence half lives in the umbrella's `docs_macos_floor_is_declared`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_platform_services::platform_defaults::macos_floor_notice_for_test;

#[test]
fn below_the_floor_names_floor_and_running_version_at_or_above_says_nothing() {
    for (major, minor, patch) in [(13, 6, 9), (12, 0, 0), (11, 7, 10)] {
        let text = macos_floor_notice_for_test(major, minor, patch)
            .unwrap_or_else(|| panic!("macOS {major}.{minor}.{patch} is below the floor"));
        assert!(text.contains("macOS 14.0"), "names the floor: {text}");
        assert!(
            text.contains(&format!("{major}.{minor}.{patch}")),
            "names the running version: {text}"
        );
    }
    for (major, minor, patch) in [(14, 0, 0), (14, 6, 1), (15, 0, 0), (26, 2, 0)] {
        assert_eq!(
            macos_floor_notice_for_test(major, minor, patch),
            None,
            "macOS {major}.{minor}.{patch} meets the floor"
        );
    }
}
