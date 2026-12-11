//! **The window's direction follows the locale** (card `w5-89`, found in w5-85).
//!
//! A window with no direction override (`LayoutDirection::Auto`, the default)
//! resolves its base direction from the locale service — the ONE producer of the
//! reading direction (`LocaleService::layout_direction_signal`, derived from the active
//! locale). An explicit window override still wins, both ways.
//!
//! Since w5-85 the active locale is the NEGOTIATED one: an app that declares no
//! catalogs negotiates its development language only, so on an Arabic system its
//! interface is English and stays left-to-right; an app that opts into the
//! bundled catalogs (`.translations(&[BUNDLED_WIDGET_CATALOGS])`) turns Arabic —
//! and right-to-left.
//!
//! RED before the fix: `resolve_direction(Auto)` answered the geo default `Ltr`
//! for every locale (app.rs "the conservative fallback at this card").
//!
//! Driven through the umbrella `WidgetApp` and the headless system-locale seam
//! (`HeadlessEnv::set_system_locales`, the intake the OS bridge feeds).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::{button, column, row, toolbar, WidgetApp, BUNDLED_WIDGET_CATALOGS};
use openapp_geo::{LayoutDirection, Locale, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// An app that opted into the bundled catalogs (Arabic among them), or one
/// that declared none. Its body: a row of two buttons (`Alpha` first) above a
/// toolbar of two (`One` first).
fn app(declared: bool) -> HeadlessHarness<WidgetApp> {
    app_opened(declared, None)
}

/// The same app with its window opened from `config` (api-deref-removal: a
/// window's direction is set at open, `WindowConfig::layout_direction`).
fn app_opened(
    declared: bool,
    config: Option<openapp_platform::WindowConfig>,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            column()
                .child(row().child(button("Alpha")).child(button("Beta")))
                .child(toolbar().child(button("One")).child(button("Two"))),
        )
    });
    let app = if declared {
        app.translations(&[BUNDLED_WIDGET_CATALOGS])
    } else {
        app
    };
    let spec = openapp_widgets_testkit::MountSpec::new(WIN).unpainted();
    let spec = match config {
        Some(config) => spec.window_config(config),
        None => spec,
    };
    let mut h = spec.install(app);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn direction(h: &HeadlessHarness<WidgetApp>, window: WindowId) -> LayoutDirection {
    h.app()
        .inner()
        .runtime(window)
        .unwrap_or_else(|| panic!("{window:?} has a runtime"))
        .direction()
}

fn bounds(h: &HeadlessHarness<WidgetApp>, label: &str) -> Rect {
    let id = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .and_then(|n| n.widget_id())
        .unwrap_or_else(|| panic!("`{label}` is mounted"));
    h.widget_bounds(id)
        .unwrap_or_else(|| panic!("`{label}` has committed bounds"))
}

/// What the MAIN window shows: its runtime's direction, whether the row's
/// first child sits right of its second, and the toolbar's likewise.
fn observed(h: &HeadlessHarness<WidgetApp>) -> (LayoutDirection, bool, bool) {
    let row_mirrored = bounds(h, "Alpha").origin.x > bounds(h, "Beta").origin.x;
    let toolbar_mirrored = bounds(h, "One").origin.x > bounds(h, "Two").origin.x;
    (direction(h, WindowId::MAIN), row_mirrored, toolbar_mirrored)
}

fn expect(failures: &mut Vec<String>, what: &str, got: (LayoutDirection, bool, bool), rtl: bool) {
    let want = (
        if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
        rtl,
        rtl,
    );
    if got != want {
        failures.push(format!(
            "{what}: (direction, row mirrored, toolbar mirrored) = {got:?}, want {want:?}"
        ));
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=an Auto window takes its direction from the locale service: an app shipping Arabic on an Arabic system is right-to-left (a Row from the right, the Toolbar mirrored), on an English one left-to-right
#[test]
fn an_arabic_system_turns_an_arabic_app_right_to_left() {
    on_main(|| {
        let mut h = app(true);
        let mut failures = Vec::new();
        h.env()
            .set_system_locales(vec![locale("ar-EG"), locale("en-US")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "OS [ar-EG, en-US], the bundled catalogs",
            observed(&h),
            true,
        );
        h.env().set_system_locales(vec![locale("en-GB")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "OS [en-GB], the bundled catalogs",
            observed(&h),
            false,
        );
        assert!(failures.is_empty(), "[w5-89]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=the direction follows the NEGOTIATED locale: an app that declared no catalogs speaks its development language on an Arabic system, and an English interface is not mirrored
#[test]
fn an_undeclared_app_stays_left_to_right_on_an_arabic_system() {
    on_main(|| {
        let mut h = app(false);
        h.env()
            .set_system_locales(vec![locale("ar-EG"), locale("en-US")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        expect(
            &mut failures,
            "OS [ar-EG, en-US], no catalogs declared",
            observed(&h),
            false,
        );
        assert!(failures.is_empty(), "[w5-89]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=a live locale switch re-resolves an Auto window's direction and the LIVE redraw gate paints it (never a forced tick)
#[test]
fn a_live_locale_switch_repaints_the_window_mirrored() {
    on_main(|| {
        let mut h = app(true);
        h.env().set_system_locales(vec![locale("en-US")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Let the window come to rest through the live gate.
        for _ in 0..4 {
            let _ = h.advance_live(std::time::Duration::from_millis(16));
        }
        // Keep the QUEUED producer timing through a named test-only writer: the
        // OS intake flushes immediately, before this fixture drives the live
        // gate.
        openapp_i18n::set_strings_locale_for_test(locale("ar-EG"));
        let frame = h.advance_live(std::time::Duration::from_millis(16));
        let mut failures = Vec::new();
        if !frame.painted {
            failures
                .push("the live gate painted nothing after the locale turned Arabic".to_owned());
        }
        expect(
            &mut failures,
            "after a live switch to ar-EG",
            observed(&h),
            true,
        );
        assert!(failures.is_empty(), "[w5-89 live]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=an explicit window override wins over the locale, both ways
#[test]
fn an_explicit_window_direction_wins_over_the_locale() {
    on_main(|| {
        let mut failures = Vec::new();
        // The direction is set at open.
        let mut h = app_opened(
            true,
            Some(openapp_platform::WindowConfig::default().layout_direction(LayoutDirection::Ltr)),
        );
        h.env().set_system_locales(vec![locale("ar-EG")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "an Ltr window on an Arabic system",
            observed(&h),
            false,
        );
        let main = openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN);
        assert_eq!(
            main.layout_direction(),
            LayoutDirection::Ltr,
            "the handle reads back the intent the window opened with"
        );
        let mut h = app_opened(
            true,
            Some(openapp_platform::WindowConfig::default().layout_direction(LayoutDirection::Rtl)),
        );
        h.env().set_system_locales(vec![locale("en-US")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "an Rtl window on an English system",
            observed(&h),
            true,
        );
        assert!(
            failures.is_empty(),
            "[w5-89 override]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=every Auto window follows the locale; an overridden window does not
#[test]
fn every_auto_window_follows_and_an_overridden_one_does_not() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(row().child(button("Alpha"))))
            .with_per_window_body(|_id| Box::new(row().child(button("Second"))))
            .translations(&[BUNDLED_WIDGET_CATALOGS]);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let open = |h: &mut HeadlessHarness<WidgetApp>, direction: LayoutDirection| {
            let id = h.open_secondary_window();
            let handle = openapp_platform::window::empty_window_handle_for_test_support(id);
            let config = openapp_platform::WindowConfig::default().layout_direction(direction);
            openapp_platform::App::window_created(h.app_mut(), id, &config, &handle);
            assert_eq!(
                handle.layout_direction(),
                direction,
                "the handle reads back the intent the window opened with"
            );
            id
        };
        let auto = open(&mut h, LayoutDirection::Auto);
        let pinned = open(&mut h, LayoutDirection::Ltr);
        let draw = |h: &mut HeadlessHarness<WidgetApp>, window: WindowId| {
            let mut painter = openapp_paint::test_support::MockPainter::new();
            openapp_platform::App::draw(h.app_mut(), window, &mut painter, WIN);
        };
        // Both secondary windows at rest (their first frames painted) under
        // the English locale.
        for window in [auto, pinned] {
            draw(&mut h, window);
            draw(&mut h, window);
        }
        h.env().set_system_locales(vec![locale("ar-EG")]);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures: Vec<String> = Vec::new();
        // The live loop redraws a window its app says needs it (the harness
        // paints MAIN only): the Auto window must ask, the pinned one must not.
        for (window, want) in [(auto, true), (pinned, false)] {
            let asks = openapp_platform::App::window_needs_redraw(h.app(), window);
            if asks != want {
                failures.push(format!("{window:?}: needs a redraw = {asks}, want {want}"));
            }
            draw(&mut h, window);
        }
        let got = [
            (
                WindowId::MAIN,
                direction(&h, WindowId::MAIN),
                LayoutDirection::Rtl,
            ),
            (auto, direction(&h, auto), LayoutDirection::Rtl),
            (pinned, direction(&h, pinned), LayoutDirection::Ltr),
        ];
        failures.extend(
            got.iter()
                .filter(|(_, got, want)| got != want)
                .map(|(w, got, want)| format!("{w:?}: direction {got:?}, want {want:?}")),
        );
        assert!(
            failures.is_empty(),
            "[w5-89 windows] on an Arabic system\n{}",
            failures.join("\n")
        );
    });
}
