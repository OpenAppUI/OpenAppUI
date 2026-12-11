//! A splash window has a size from the call that makes it: `show()` on a
//! splash without one opened a zero-size window.

use crate::public_baseline::declarations;

#[test]
fn the_splash_constructor_takes_the_window_size() {
    let ctor = declarations("openapp::splash_screen");
    assert!(
        ctor.iter()
            .any(|line| line.contains(": fn(") && line.contains("size: openapp::Size")),
        "splash_screen does not take the window size: {ctor:?}"
    );
    let optional = declarations("openapp::SplashScreen::size");
    assert!(
        optional.is_empty(),
        "the size is still an optional builder that defaults to 0x0: {optional:?}"
    );
}

/// A size that cannot be a window is refused at the call that names it.
#[test]
fn a_degenerate_splash_size_is_refused_at_the_call() {
    use openapp_geo::Size;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut accepted = Vec::new();
    for (width, height) in [
        (0.0, 0.0),
        (640.0, 0.0),
        (-1.0, 480.0),
        (f32::NAN, 480.0),
        (640.0, f32::INFINITY),
    ] {
        let refused = catch_unwind(AssertUnwindSafe(|| {
            drop(openapp_widgets::splash_screen(
                openapp_widgets::spacer(),
                Size { width, height },
            ));
        }))
        .is_err();
        if !refused {
            accepted.push(format!("{width}x{height}"));
        }
    }
    assert!(
        accepted.is_empty(),
        "degenerate splash sizes were accepted: {accepted:?}"
    );
}
