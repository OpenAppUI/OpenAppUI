//! Phase 5.7 (Color Wiring / D8 eradication) — per-family BEHAVIORAL
//! verification (D8c #1) for the **text & containers** family: the
//! converted widgets follow the AUTHORITATIVE `Theme` mode (not the
//! eradicated luminance guess) AND stay byte-identical for the built-in
//! light/dark themes.
//!
//! This file is authored GREEN with the p57-11 conversion (it drives the
//! converted `ctx.app_theme().is_dark()` read through the production
//! `Runtime::subscribe_theme` + `Runtime::paint` seam). It is NOT a
//! pre-landed `//! INTENTIONAL RED` registry witness — its
//! authoritative-mode arm cannot run on `main` (it needs the p57-04
//! `PaintCtx.app_theme` carrier + the p57-09 authoritative mode flag),
//! so it is a post-fix behavioral verification, not a gate.
//!
//! # What it proves (one cell per conversion shape, D8c #1)
//!
//! This family has three distinct conversion shapes; the file covers a
//! representative of each:
//!
//! 1. **`let is_dark` chrome/ring shape** — `Breadcrumb` (also
//!    disclosure_group / combobox / command_palette / tree / toast site
//!    #9). Observable = the PRESSED widget's chrome-overlay wash color
//!    (`chrome_overlay(psr, is_dark)` → a mode-discriminated
//!    `FillRrect`-with-`Solid`: a white wash in dark mode, a black wash in
//!    light mode). (Breadcrumb's chrome overlay uses `fill_rrect` — a
//!    capturable solid fill — whereas its focus ring uses `stroke_rect`,
//!    which `MockPainter` records without a color; the chrome wash is the
//!    band-aid-immune color observable for this shape.)
//! 2. **TextField-style shape** — `TextArea` (also rich_text_area /
//!    rich_text_field). Observable = the default-style background
//!    `FillRrect` color (`TextFieldTheme::{light,dark}().base.background`
//!    = `NEUTRAL_SURFACE_{WHITE,DARK}`).
//! 3. **Toast Error-pill shape** (the special site #10 — the
//!    `background_color_for_theme(is_dark)` signature change). Observable
//!    = the `Toast::error` pill `FillRrect` color (the painting theme's
//!    `error` role — theme-roles removed the mode branch), painted through the production
//!    ordinary detached widget path (`WidgetApp::with_detached` → the
//!    runtime paints its mounted pill with `ctx.app_theme`).
//!
//! For each shape:
//!
//! - **Test 1 — authoritative-mode-followed (the misfire fix for THIS
//!   family).** Under a CUSTOM `Theme::light()` whose `background` is
//!   poked to a dark-ish gray (`#282828`, the luminance-misleading
//!   sentinel the representative misfire witness uses), the converted
//!   widget paints the **LIGHT** palette value — NOT the DARK value the
//!   OLD luminance guess mis-fired to. The discriminator now reads the
//!   resolved theme's mode, which beats the misleading backdrop.
//! - **Test 2 — byte-identical-for-built-ins (D8b / D5).** Under the
//!   UNMODIFIED built-in `Theme::dark()` the widget paints the **DARK**
//!   palette value — exactly the constant the OLD guess selected for the
//!   built-in dark theme (guess==fact on the built-ins), so the
//!   conversion is a pure bug-fix, not a pixel shift.
//!
//! # Band-aid immunity
//!
//! The observable is the REAL recorded paint fill/stroke color
//! (`MockPainter` `PaintCall::{StrokeRrect,FillRrect}` with
//! `Paint::Solid`), captured from a genuine `Runtime::subscribe_theme` +
//! `Runtime::layout` + `Runtime::paint` pass — not a return value, trace,
//! `NextWake`, or the `is_dark` bool itself (AP#15). Each capture helper
//! panics loudly if the discriminated call never appears (never a vacuous
//! pass), and an `assert_ne!(LIGHT, DARK)` setup anchor keeps every
//! comparison non-trivial.
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the p57-11 swap at a widget's site (restoring
//! `is_dark_cascade(ctx.theme)` / toolbar's `is_dark_theme(ctx)`) — OR
//! reverting the p57-04 ingestion-edge resolve — OR the p57-09
//! authoritative-mode flag (so `Theme::is_dark()` re-guesses on the
//! backdrop) — re-REDs each Test 1 (the widget mis-fires to the DARK
//! palette under the dark-ish LIGHT theme). Each Test 2 stays GREEN
//! through that revert (the guess and the fact agree on the built-in dark
//! theme) — that asymmetry is itself the proof the conversion is a pure
//! bug-fix.
//!
//! # Registry
//!
//! `docs/build/phase5.7-ColorWiring/INDEX.md` (p57-11 card-authored, GREEN).
//!
//! Exemplar mirrored for the Runtime + `subscribe_theme` + painter-capture
//! harness:
//! - `crates/openapp-widgets/tests/behav_p57_controls_matrix_follow_authoritative_mode.rs`
//! - `crates/openapp-widgets/tests/behav_p57_is_dark_cascade_misfire_fixed.rs`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::palette::{NEUTRAL_SURFACE_DARK, NEUTRAL_SURFACE_WHITE};
use openapp_style::Theme;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{
    pseudo, EventCtx, OverlayOrigin, PaintCtx, Renderable, Runtime, Widget, WidgetApp,
};
use openapp_widgets::{text_area, Breadcrumb, Toast, ToastQueue};
#[path = "../support/mounted_app.rs"]
mod mounted_app;
use mounted_app::MountedApp;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / widget onto one singleton worker. Verbatim shape from the
// `behav_p57_controls_matrix_follow_authoritative_mode.rs` exemplar.

use openapp_widgets_testkit::on_main;

// A 320×200 viewport — comfortably contains the labeled containers + a
// resting toast in the bottom-right slot.
const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// A dark-ish gray that is NOT the exact built-in dark `#1E1E1E`, but
/// whose relative luminance (≈ 0.021) sits below the
/// `DARK_LUMINANCE_THRESHOLD` (0.18) — so the OLD luminance GUESS
/// mis-classifies it as a dark surface even though the theme it lives in
/// is a LIGHT theme.
const DARKISH_BG: Color = Color::rgb(40, 40, 40);

/// The LIGHT-mode PRESSED chrome wash (`rgba(0,0,0, theme.wash.pressed)`,
/// the `Theme::wash` token's stock 40 — push toward black; neither theme below
/// retunes the token). Mirrors `pseudo_state_paint::chrome_overlay(pressed, _)`.
const LIGHT_PRESSED_WASH: Color = Color::rgba(0, 0, 0, 40);

/// The DARK-mode PRESSED chrome wash (`rgba(255,255,255, theme.wash.pressed)`
/// — push toward white). Mirrors `pseudo_state_paint::chrome_overlay(pressed, _)`.
const DARK_PRESSED_WASH: Color = Color::rgba(255, 255, 255, 40);

/// A custom LIGHT theme whose background is the dark-ish luminance-
/// misleading sentinel (the OLD guess would mis-fire to dark here).
fn darkish_light_theme() -> Theme {
    let mut t = Theme::light();
    t.background = DARKISH_BG;
    t
}

/// Find the FIRST `FillRrect` whose `Paint::Solid` color matches one of
/// `candidates`. Used for the TextField-style background + the Toast
/// Error-pill capture, where several rounded fills are recorded and we
/// want the one carrying the mode-discriminated palette color. Panics
/// loudly if none of the candidates was filled (never a vacuous pass).
fn first_solid_fill_rrect_in(painter: &MockPainter, candidates: &[Color]) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            if candidates.contains(c) {
                return *c;
            }
        }
    }
    panic!(
        "expected a FillRrect{{ paint: Paint::Solid(c) }} with c in {:?} from \
         the widget's Runtime::paint pass; recorded calls = {:?}",
        candidates, painter.calls
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Shape 1 — `let is_dark` chrome/ring: Breadcrumb chrome-overlay wash.
// ═══════════════════════════════════════════════════════════════════════

/// Mount a PRESSED `Breadcrumb` as the `Runtime` root, inject `theme` via
/// the production `Runtime::subscribe_theme` seam, paint, and return its
/// chrome-overlay wash color (the mode-discriminated
/// `chrome_overlay(pressed, is_dark)` `FillRrect`: white in dark mode,
/// black in light mode).
fn breadcrumb_pressed_wash_under_theme(theme: Theme) -> Color {
    on_main(move || {
        // PER-TEST `SignalScope` isolation (the stable `seam_p3_7_c2`
        // harness pattern): construct the theme signal, the widget + its
        // internal signals, AND the runtime INSIDE one fresh scope, capture
        // the observable, and let the scope drop everything together at the
        // end of this `on_main` job. This keeps the shared singleton-worker
        // signal runtime clean between tests without a cross-test global
        // flush (which trips `Signal::get on a signal whose owning scope was
        // already dropped` when one test's flush races another's
        // container-widget signals).
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let path: Signal<Vec<&'static str>> = Signal::new(vec!["Home", "Docs"]);
            let widget = Breadcrumb::new(path, |s: &&'static str| (*s).to_string());

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(root_id);

            let theme_signal: Signal<Theme> = Signal::new(theme);
            runtime.subscribe_theme(theme_signal);
            SignalRuntime::flush();
            assert!(
                runtime.has_theme_subscription(),
                "setup invariant: subscribe_theme installed the effect"
            );

            runtime.layout(VIEWPORT);
            // A held pointer produces ACTIVE and the stock pressed wash through
            // the actual accepting owner.
            let bounds = runtime
                .bounds_for_test_support()
                .get(root_id)
                .expect("breadcrumb bounds");
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::Point::new(bounds.origin.x + 10.0, bounds.origin.y + 10.0),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            assert_ne!(
                runtime.arena().pseudo_state_bits(root_id) & pseudo::ACTIVE,
                0,
                "a held pointer must activate the actual breadcrumb owner"
            );

            let mut painter = MockPainter::new();
            runtime.paint(&mut painter as &mut dyn Painter);
            first_solid_fill_rrect_in(&painter, &[LIGHT_PRESSED_WASH, DARK_PRESSED_WASH])
        })
    })
}

/// Test 1 (Shape 1): the misfire fix — a pressed Breadcrumb under a
/// dark-ish LIGHT theme washes the LIGHT (black) overlay, not the
/// mis-fired DARK (white) overlay.
#[test]
fn breadcrumb_chrome_wash_follows_authoritative_mode_not_backdrop_luminance() {
    assert_ne!(
        LIGHT_PRESSED_WASH, DARK_PRESSED_WASH,
        "setup invariant: the light/dark chrome washes must differ"
    );

    let wash = breadcrumb_pressed_wash_under_theme(darkish_light_theme());
    assert_eq!(
        wash, LIGHT_PRESSED_WASH,
        "p57-11: a pressed Breadcrumb under a Theme::light() with a dark-ish \
         backdrop {DARKISH_BG:?} must wash the LIGHT (black) overlay \
         {LIGHT_PRESSED_WASH:?} — the resolved theme's mode is LIGHT \
         regardless of backdrop luminance. Got {wash:?}. AP#18: restoring \
         is_dark_cascade / the background-re-guessing Theme::is_dark() re-REDs \
         this."
    );
}

/// Test 2 (Shape 1): byte-identical-for-built-ins — the converted read on
/// the UNMODIFIED Theme::dark() yields the DARK (white) wash the OLD guess
/// selected.
#[test]
fn breadcrumb_chrome_wash_byte_identical_for_builtin_dark() {
    let wash = breadcrumb_pressed_wash_under_theme(Theme::dark());
    assert_eq!(
        wash, DARK_PRESSED_WASH,
        "p57-11 D8b: a pressed Breadcrumb under the UNMODIFIED Theme::dark() \
         must wash the DARK (white) overlay {DARK_PRESSED_WASH:?} — \
         guess==fact on the built-ins, so the default pixels do not move. \
         Got {wash:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Shape 2 — TextField-style: TextArea default-style background.
// ═══════════════════════════════════════════════════════════════════════

/// Mount a default-style `TextArea` as the `Runtime` root, inject `theme`
/// via `Runtime::subscribe_theme`, paint, and return its background fill
/// color (the `TextFieldTheme::{light,dark}().base.background` swap — one
/// of `NEUTRAL_SURFACE_WHITE` / `NEUTRAL_SURFACE_DARK`).
fn text_area_background_under_theme(theme: Theme) -> Color {
    on_main(move || {
        // The TextArea + Caret need the default text-model registry
        // factory installed (idempotent) before construction.
        openapp_text::install_default_text_model_registry_factory();
        // PER-TEST `SignalScope` isolation (see the breadcrumb helper's
        // note): the TextArea owns internal signals (Caret + CachedLabel)
        // that must tear down with the per-test scope, not leak onto the
        // shared singleton-worker runtime.
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let widget = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(58).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(root_id);

            let theme_signal: Signal<Theme> = Signal::new(theme);
            runtime.subscribe_theme(theme_signal);
            SignalRuntime::flush();
            assert!(
                runtime.has_theme_subscription(),
                "setup invariant: subscribe_theme installed the effect"
            );

            runtime.layout(VIEWPORT);

            let mut painter = MockPainter::new();
            runtime.paint(&mut painter as &mut dyn Painter);
            first_solid_fill_rrect_in(&painter, &[NEUTRAL_SURFACE_WHITE, NEUTRAL_SURFACE_DARK])
        })
    })
}

/// Test 1 (Shape 2): the misfire fix — a default-style TextArea under a
/// dark-ish LIGHT theme paints the LIGHT surface, not the mis-fired DARK.
#[test]
fn text_area_background_follows_authoritative_mode_not_backdrop_luminance() {
    assert_ne!(
        NEUTRAL_SURFACE_WHITE, NEUTRAL_SURFACE_DARK,
        "setup invariant: the light/dark text-field surfaces must differ"
    );

    let bg = text_area_background_under_theme(darkish_light_theme());
    assert_eq!(
        bg, NEUTRAL_SURFACE_WHITE,
        "p57-11: a default-style TextArea under a Theme::light() with a \
         dark-ish backdrop {DARKISH_BG:?} must fill the LIGHT surface \
         {NEUTRAL_SURFACE_WHITE:?} (#FFFFFF) — the resolved theme's mode is \
         LIGHT regardless of backdrop luminance. Got {bg:?}. AP#18: restoring \
         is_dark_cascade re-REDs this."
    );
}

/// Test 2 (Shape 2): byte-identical-for-built-ins — the converted read on
/// the UNMODIFIED Theme::dark() yields the DARK surface the OLD guess
/// selected.
#[test]
fn text_area_background_byte_identical_for_builtin_dark() {
    let bg = text_area_background_under_theme(Theme::dark());
    assert_eq!(
        bg, NEUTRAL_SURFACE_DARK,
        "p57-11 D8b: a default-style TextArea under the UNMODIFIED \
         Theme::dark() must fill {NEUTRAL_SURFACE_DARK:?} (#2C2C2E) — \
         guess==fact on the built-ins. Got {bg:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Shape 3 — Toast Error pill (special site #10).
// ═══════════════════════════════════════════════════════════════════════

/// A minimal `Widget` root so the runtime has a tree to walk; the toast
/// is an ordinary detached widget above it. (`()` is not a `Widget`, so
/// we use a tiny zero-paint stub.)
struct StubRoot;

impl Renderable for StubRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Percent(1.0))
            .with_height(openapp_widget::Dimension::Percent(1.0))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }
}

/// Mount a `Toast::error` presenter over a stub root, inject `theme` via
/// `Runtime::subscribe_theme`, settle the slide-in, paint the ordinary
/// mounted pill with `ctx.app_theme`, and return its fill color (it must be the
/// theme's `error` role — the capture panics otherwise).
fn toast_error_pill_under_theme(theme: Theme) -> Color {
    let want = theme.error;
    on_main(move || {
        set_reduce_motion_for_test(false);

        // PER-TEST `SignalScope` isolation (see the breadcrumb helper's
        // note): the ToastQueue + slide-in animations own signals that must
        // tear down with the per-test scope.
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let app = {
                let detached_app = WidgetApp::new(|| WidgetApp::root(StubRoot));
                let receiving_window = detached_app.primary_window();
                detached_app.with_detached(receiving_window, OverlayOrigin::Window, || {
                    // The receiving factory owns the animation/signal scope.
                    let queue = ToastQueue::new();
                    queue.set_viewport_size(VIEWPORT);
                    queue.push_at(Toast::error("Failed"), Instant::now());
                    queue
                })
            };
            let mut runtime = MountedApp(app);

            let theme_signal: Signal<Theme> = Signal::new(theme);
            runtime.subscribe_theme(theme_signal);
            SignalRuntime::flush();
            assert!(
                runtime.has_theme_subscription(),
                "setup invariant: subscribe_theme installed the effect"
            );

            runtime.layout(VIEWPORT);
            let root_id = runtime.root().expect("fixture has its full-window host");
            assert_eq!(
                runtime
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .find(|(id, _)| *id == root_id)
                    .unwrap()
                    .1
                    .size,
                VIEWPORT
            );
            // Drive the slide-in to its resting position so the pill is on
            // screen for the paint pass (~250ms slide-in per WIDGETS.md
            // §36; was 200ms pre-§36-conformance).
            let _ = runtime.advance_animations(Duration::from_millis(250));

            let mut painter = MockPainter::new();
            runtime.paint(&mut painter as &mut dyn Painter);
            first_solid_fill_rrect_in(&painter, &[want])
        })
    })
}

/// Test 1 (Shape 3): the misfire fix — a Toast::error under a dark-ish
/// LIGHT theme paints THAT theme's `error` role, whatever the backdrop
/// luminance. The theme brands its `error` so a pill resolved from anything
/// but the painting theme (a mode guess, a stock constant) cannot match.
#[test]
fn toast_error_pill_follows_authoritative_mode_not_backdrop_luminance() {
    let mut theme = darkish_light_theme();
    theme.error = Color::rgb(0xF0, 0x40, 0x60);
    let want = theme.error;
    let pill = toast_error_pill_under_theme(theme);
    assert_eq!(
        pill, want,
        "p57-11: a Toast::error under a Theme::light() with a dark-ish \
         backdrop {DARKISH_BG:?} must fill the painting theme's `error` \
         {want:?}. Got {pill:?}."
    );
}

/// Test 2 (Shape 3): byte-identical-for-built-ins — the converted Error
/// pill on the UNMODIFIED Theme::dark() yields the DARK fill the OLD
/// guess selected.
#[test]
fn toast_error_pill_byte_identical_for_builtin_dark() {
    let pill = toast_error_pill_under_theme(Theme::dark());
    assert_eq!(
        pill,
        Theme::dark().error,
        "p57-11 D8b: a Toast::error under the UNMODIFIED Theme::dark() must \
         fill the stock dark `error` role. Got {pill:?}."
    );
}
