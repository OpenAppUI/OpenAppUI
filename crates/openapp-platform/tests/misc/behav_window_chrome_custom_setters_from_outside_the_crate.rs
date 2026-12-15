//! **`WindowChrome::Custom` is buildable from OUTSIDE `openapp-platform`
//! through `custom(..)` + its two setters.**
//!
//! The `Custom` variant is `#[non_exhaustive]`, so an app cannot write the
//! variant literal: it calls [`WindowChrome::custom`] and chains
//! `with_draggable_regions` / `with_window_controls`. This witness builds the
//! chrome from this external test crate and reads both fields back through a
//! `..` pattern (the only read an outside crate has). The probe values differ
//! from what `custom(..)` starts with (empty regions, controls shown), so a
//! setter that drops its argument fails here. The built chrome then passes the
//! window-creation pre-flight.

use openapp_platform::window::validate_chrome;
use openapp_platform::{Rect, WindowChrome, WindowConfig};

fn custom_fields(chrome: &WindowChrome) -> (f32, Vec<Rect>, bool) {
    match chrome {
        WindowChrome::Custom {
            title_bar_height,
            draggable_regions,
            show_window_controls,
            ..
        } => (
            *title_bar_height,
            draggable_regions.clone(),
            *show_window_controls,
        ),
        other => panic!("WindowChrome::custom built {other:?}, not Custom"),
    }
}

#[test]
fn window_chrome_custom_setters_build_regions_and_controls_from_outside_the_crate() {
    let regions = vec![
        Rect::new(0.0, 0.0, 120.0, 28.0),
        Rect::new(300.0, 0.0, 80.0, 28.0),
    ];

    let (height, start_regions, start_controls) = custom_fields(&WindowChrome::custom(28.0));
    assert_eq!(height, 28.0);
    assert!(
        start_regions.is_empty(),
        "custom(..) starts draggable everywhere"
    );
    assert!(
        start_controls,
        "custom(..) starts with the OS window controls shown"
    );

    let built = WindowChrome::custom(28.0)
        .with_draggable_regions(regions.clone())
        .with_window_controls(false);
    let (height, built_regions, built_controls) = custom_fields(&built);
    assert_eq!(height, 28.0, "the setters keep the title-bar height");
    assert_eq!(
        built_regions, regions,
        "WindowChrome::with_draggable_regions did not set draggable_regions"
    );
    assert!(
        !built_controls,
        "WindowChrome::with_window_controls did not set show_window_controls"
    );

    let verdict = validate_chrome(&WindowConfig::default().chrome(built));
    assert!(
        verdict.is_ok(),
        "the built chrome opens a window: {verdict:?}"
    );
}
