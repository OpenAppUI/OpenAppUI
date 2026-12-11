//! api-deref-removal step 4: a window's theme intent rides its config.
//!
//! Two windows of ONE app open with different intents through
//! `WindowConfig::theme` — one `Explicit(signal)`, one `Disabled` — read them
//! back on their handles (`WindowHandle::theme_intent`, the debug door) and
//! paint accordingly. A third window opened with no intent takes the app's
//! process default — a teal theme set with the app-level `.theme(..)` — the
//! control that the default still applies (a `Disabled` window paints the stock
//! light backdrop, so the default is made distinct from it). Frames are dumped.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp::{Color, Signal, Theme, ThemeIntent, WidgetApp, WindowConfig, WindowId};
use openapp_platform::headless_session::SessionHarness;
use openapp_platform::input_session::InputSession;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_test_worker::on_main;

fn id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

fn luma(p: [u8; 4]) -> u32 {
    (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000
}

fn dump(h: &mut SessionHarness<WidgetApp>, window: WindowId, name: &str) {
    let (w, hgt) = h.physical_size(window).expect("open window has a surface");
    let mut rgba = Vec::with_capacity((w * hgt * 4) as usize);
    for y in 0..hgt {
        for x in 0..w {
            rgba.extend_from_slice(&h.pixel_at(window, x, y).unwrap());
        }
    }
    let dir = openapp_widgets_testkit::dump::dump_dir("api-deref-removal/window-theme-on-config");
    openapp_paint::test_support::golden::write_png(&dir.join(format!("{name}.png")), w, hgt, &rgba)
        .unwrap();
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 4 × L6; kind=behavioural; mechanism=WindowConfig::theme is consumed at window_created into the per-window intent map; the handle reads the resolved intent back; each window paints its own intent
#[test]
fn two_windows_of_one_app_open_with_their_own_theme_intent() {
    on_main(|| {
        let dark = Signal::new(Theme::dark());
        let mut teal = Theme::light();
        teal.background = Color::rgb(0x2a, 0x9d, 0x8f);
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Explicit dark")))
            .with_per_window_body(|id| {
                Box::new(openapp::text(if id.raw().get() == 2 {
                    "Disabled"
                } else {
                    "App default (teal)"
                }))
            })
            .theme(Signal::new(teal.clone()));
        let mut h = SessionHarness::new(app);
        let session = InputSession::parse(
            "input-session 1\n+0 open 1 200 80 scale 1\n+0 open 2 200 80 scale 1\n+0 open 3 200 80 scale 1\n+0 update\n\
             +0 window 1 prepare-frame\n+0 window 1 frame\n+0 window 2 prepare-frame\n+0 window 2 frame\n\
             +0 window 3 prepare-frame\n+0 window 3 frame\n",
        )
        .unwrap();
        let signal = dark.read_only();
        h.replay(&session, |window| match window.raw().get() {
            1 => WindowConfig::default().theme(ThemeIntent::Explicit(signal.clone())),
            2 => WindowConfig::default().theme(ThemeIntent::Disabled),
            _ => WindowConfig::default(),
        })
        .unwrap();
        for (w, name) in [
            (WindowId::MAIN, "1-explicit-dark"),
            (id(2), "2-disabled"),
            (id(3), "3-app-default-teal"),
        ] {
            dump(&mut h, w, name);
        }

        let read = |w: WindowId| empty_window_handle_for_test_support(w).theme_intent();
        assert!(
            matches!(read(WindowId::MAIN), ThemeIntent::Explicit(ref s) if s.peek().background == Theme::dark().background),
            "window 1 opened Explicit(dark) and reads it back, got {:?}",
            read(WindowId::MAIN)
        );
        assert!(
            matches!(read(id(2)), ThemeIntent::Disabled),
            "window 2 opened Disabled, got {:?}",
            read(id(2))
        );
        assert!(
            matches!(read(id(3)), ThemeIntent::Explicit(ref s) if s.peek().background == teal.background),
            "control: window 3 had no intent, so the app default (the teal signal) applies, got {:?}",
            read(id(3))
        );

        let corner =
            |h: &mut SessionHarness<WidgetApp>, w: WindowId| h.pixel_at(w, 196, 76).unwrap();
        let (one, two, three) = (
            corner(&mut h, WindowId::MAIN),
            corner(&mut h, id(2)),
            corner(&mut h, id(3)),
        );
        assert!(
            luma(one) < 80,
            "the Explicit(dark) window paints the dark theme, got {one:?}"
        );
        assert_eq!(
            &three[..3],
            &[0x2a, 0x9d, 0x8f],
            "control: the no-intent window paints the app's teal default"
        );
        assert!(
            luma(two) > 200,
            "the Disabled window keeps the stock light backdrop, got {two:?}"
        );
        assert_ne!(
            two, three,
            "the Disabled window ignores the app's theme default"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 4 × L6; kind=behavioural; mechanism=the primary window's runtime is subscribed to the app default at build; opening it Disabled returns it to the unthemed root default
#[test]
fn the_primary_window_opened_disabled_drops_the_app_default_it_was_built_with() {
    on_main(|| {
        let mut teal = Theme::light();
        teal.background = Color::rgb(0x2a, 0x9d, 0x8f);
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Disabled primary")))
            .theme(Signal::new(teal));
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp::Size {
            width: 200.0,
            height: 80.0,
        })
        .window_config(WindowConfig::default().theme(ThemeIntent::Disabled))
        .install(app);
        let corner = h.pixel_at(196, 76);
        assert!(
            matches!(
                empty_window_handle_for_test_support(WindowId::MAIN).theme_intent(),
                ThemeIntent::Disabled
            ),
            "the primary window reads back Disabled"
        );
        assert_ne!(
            &corner[..3],
            &[0x2a, 0x9d, 0x8f],
            "the Disabled primary window no longer paints the app default"
        );
        assert!(
            luma(corner) > 200,
            "the Disabled primary window paints the stock light backdrop, got {corner:?}"
        );
    });
}
