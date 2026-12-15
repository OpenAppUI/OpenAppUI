//! **P4-theme-fix4 Sub-B — 3-way builder matrix ship-gate (BINDING).**
//!
//! Verifies the three theme-installation patterns coexist correctly:
//!
//! - `WidgetApp::new(body)`                              — default
//!   (auto-`follow_system_theme()` via the `p4-theme-fix3` Sub-A
//!   default-flip seam).
//! - `WidgetApp::new(body).no_theme()`                   — explicit
//!   opt-out (preserves `ComputedStyle::root_default`).
//! - `WidgetApp::new(body).theme(custom_signal)`         — explicit
//!   custom signal.
//!
//! Each path is tested under two theme contexts (dark / light) — 6
//! cells total. Pins the contract that the three paths behave
//! INDEPENDENTLY — no surprising cross-talk between `.no_theme()` and
//! the system-signal observer; no leakage between the default and
//! explicit `.theme()`.
//!
//! # Contrast bands
//!
//! - `WcagAa` (≥4.5:1) — the post-fix default for `WidgetApp::new(body)`
//!   (any chain or no chain that auto-installs `follow_system_theme()`).
//! - `RootDefault` — BLACK on `Paint::TRANSPARENT` per `root_default()`.
//!   The `.no_theme()` opt-out's signature.
//! - `Custom` — whatever the test's explicit custom `Signal<Theme>`
//!   mandates. The test installs a `Theme::dark()` signal manually so
//!   the cascade-resolved color matches dark-mode regardless of host
//!   appearance.
//!
//! # AP#18 mutation targets
//!
//! - Stash the default-flip arm → cell `(Default, Dark)` fails (no
//!   theme installs → root_default).
//! - Stash the `!self.theme_explicitly_disabled` conjunct → cell
//!   `(NoTheme, Dark)` flips to WcagAa band (default-flip overrides
//!   the explicit opt-out).
//! - Stash the custom `.theme(signal)` chain's signal-write →
//!   `(Custom, Dark)` measures root_default contrast (the signal
//!   never reaches the runtime cascade).

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;

use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────

use openapp_test_worker::on_main;

// ── Stub widget — paints nothing. ───────────────────────────────────

struct StubWidget;

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

// ── Matrix shape ────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
enum BuilderPath {
    /// `WidgetApp::new(body)` — no chain. The `p4-theme-fix3` Sub-A
    /// default-flip seam auto-installs `Theme::system_signal()`.
    Default,
    /// `WidgetApp::new(body).no_theme()` — explicit opt-out;
    /// preserves `root_default()` cascade.
    NoTheme,
    /// `WidgetApp::new(body).theme(custom_signal)` — explicit custom
    /// signal. The test always installs a `Theme::dark()` signal here.
    Custom,
}

#[derive(Debug, Clone, Copy)]
enum ThemeContext {
    /// Forced dark via `force_system_theme_for_test(Theme::dark())`.
    Dark,
    /// Forced light via `force_system_theme_for_test(Theme::light())`.
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContrastBand {
    /// ≥4.5:1 contrast — the cascade resolved a theme-derived color.
    /// Asserted for `BuilderPath::Default` under both ThemeContexts
    /// (light or dark via default-flip seam).
    WcagAa,
    /// BLACK on `Paint::TRANSPARENT` — `root_default()` cascade.
    /// Asserted for `BuilderPath::NoTheme` regardless of ThemeContext.
    RootDefault,
    /// Always dark-theme cascade — the test's custom signal carries
    /// `Theme::dark()` regardless of host appearance.
    Custom,
}

/// Construct a `WidgetApp` for the given builder path, drive
/// `App::window_created`, and return the cascaded `ComputedStyle`
/// fields we measure against.
fn build_app_for_path(
    path: BuilderPath,
) -> (openapp_paint::Color, openapp_paint::Color, bool, bool) {
    let body = || WidgetApp::root(StubWidget);
    let mut app = match path {
        BuilderPath::Default => WidgetApp::new(body),
        BuilderPath::NoTheme => WidgetApp::new(body).no_theme(),
        BuilderPath::Custom => {
            // Custom signal carrying Theme::dark() — should override
            // host appearance entirely.
            let signal = Signal::new(Theme::dark());
            WidgetApp::new(body).theme(signal)
        }
    };

    let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("p4-theme-fix4-three-way");
    app.window_created(WindowId::MAIN, &cfg, &main_handle);

    let runtime = app
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime allocated post-window_created");
    let theme = runtime.theme_for_test();
    let app_theme = runtime.app_theme_for_test();
    let bg = match theme.fill(&app_theme) {
        Paint::Solid(c) => c,
        other => {
            panic!("P4-theme-fix4 Sub-B: theme.background MUST be Paint::Solid; got {other:?}")
        }
    };
    let bg_is_transparent = bg.a() == 0;
    let has_subscription = runtime.has_theme_subscription();
    (
        theme.ink(&app_theme),
        bg,
        bg_is_transparent,
        has_subscription,
    )
}

/// Compute the observed contrast band for a `(path, ctx)` cell.
fn measure_cell(
    path: BuilderPath,
    ctx: ThemeContext,
) -> (
    ContrastBand,
    openapp_paint::Color,
    openapp_paint::Color,
    bool,
) {
    let (text_color, bg_color, bg_is_transparent, has_subscription) = on_main(move || {
        let _guard = match ctx {
            ThemeContext::Dark => force_system_theme_for_test(Theme::dark()),
            ThemeContext::Light => force_system_theme_for_test(Theme::light()),
        };
        build_app_for_path(path)
    });

    let band = if bg_is_transparent && text_color == palette::NEUTRAL_TEXT_BLACK {
        ContrastBand::RootDefault
    } else if matches!(path, BuilderPath::Custom) {
        ContrastBand::Custom
    } else if (text_color).contrast_against(bg_color) >= 4.5 {
        ContrastBand::WcagAa
    } else {
        ContrastBand::RootDefault
    };
    (band, text_color, bg_color, has_subscription)
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=3 builder paths × 2 theme contexts = 6 cells; each cell has a deterministic contrast-band expectation pinning that the paths behave independently
/// **AC #6 — three-way builder matrix.** All 6 cells (3 paths × 2 contexts) carry their expected band.
#[test]
fn three_way_builder_matrix() {
    let cases: &[(BuilderPath, ThemeContext, ContrastBand)] = &[
        (
            BuilderPath::Default,
            ThemeContext::Dark,
            ContrastBand::WcagAa,
        ),
        (
            BuilderPath::Default,
            ThemeContext::Light,
            ContrastBand::WcagAa,
        ),
        (
            BuilderPath::NoTheme,
            ThemeContext::Dark,
            ContrastBand::RootDefault,
        ),
        (
            BuilderPath::NoTheme,
            ThemeContext::Light,
            ContrastBand::RootDefault,
        ),
        (
            BuilderPath::Custom,
            ThemeContext::Dark,
            ContrastBand::Custom,
        ),
        (
            BuilderPath::Custom,
            ThemeContext::Light,
            ContrastBand::Custom,
        ),
    ];

    let mut failures: Vec<String> = Vec::new();
    eprintln!("---- P4-theme-fix4 Sub-B 6-cell matrix table ----");
    for &(path, ctx, expected_band) in cases {
        let (actual_band, text_color, bg_color, has_sub) = measure_cell(path, ctx);
        let status = if actual_band == expected_band {
            "PASS"
        } else {
            "FAIL"
        };
        eprintln!(
            "  {status} ({path:?}, {ctx:?}) expected={expected_band:?} actual={actual_band:?} \
             text={text_color:?} bg={bg_color:?} has_sub={has_sub}"
        );
        if actual_band != expected_band {
            failures.push(format!(
                "({path:?}, {ctx:?}) expected band={expected_band:?}, got {actual_band:?} \
                 (text={text_color:?}, bg={bg_color:?}, has_subscription={has_sub})"
            ));
        }
    }
    eprintln!("---- end ----");

    assert!(
        failures.is_empty(),
        "[P4-theme-fix4 Sub-B 3-way builder matrix] {} of 6 cells regressed:\n{}\n\
         AP#18 mutation targets per cell:\n\
         - (Default, *) → stash default-flip arm in `App::window_created` → cell flips to RootDefault\n\
         - (NoTheme, *) → stash `!self.theme_explicitly_disabled` conjunct → cell flips to WcagAa\n\
         - (Custom, *)  → stash custom-signal write in `WidgetApp::theme` → cell flips to RootDefault",
        failures.len(),
        failures.join("\n")
    );
}
