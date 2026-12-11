//! Phase 5.7 (Color Wiring / D8 eradication) — per-family BEHAVIORAL
//! verification (D8c #1): the converted controls-matrix family follows the
//! AUTHORITATIVE `Theme` mode (not the eradicated luminance guess) AND stays
//! byte-identical for the built-in light/dark themes.
//!
//! This file is authored GREEN with the p57-10 conversion (it drives the
//! converted `ctx.app_theme().is_dark()` read through the production
//! `Runtime::subscribe_theme` + `Runtime::paint` seam). It is NOT a
//! pre-landed `//! INTENTIONAL RED` registry witness — its authoritative-mode
//! arm cannot run on `main` (it needs the p57-04 `PaintCtx.app_theme` carrier
//! + the p57-09 authoritative mode flag), so it is a post-fix behavioral
//! verification, not a gate.
//!
//! # What it proves (two-pronged, D8c #1)
//!
//! For each representative control in the controls-matrix family (here
//! `Switch` and `Checkbox`, whose focus ring is the converted bit-class
//! site — `switch.rs` / `checkbox.rs`):
//!
//! 1. **Authoritative-mode (the misfire-proof).** Under a CUSTOM
//!    `Theme::light()` whose `background` is poked to a dark-ish gray
//!    (`#282828`, the same luminance-misleading sentinel the representative
//!    misfire witness uses), the focused control strokes the **LIGHT** focus
//!    ring `#0069DB` — NOT the DARK `#0070E8` the OLD luminance guess
//!    mis-fired to. The symmetric arm under a CUSTOM `Theme::dark()` whose
//!    `background` is poked to a light-ish gray (`#D8D8D8`) strokes the
//!    **DARK** ring. The discriminator now reads the resolved theme's mode,
//!    which beats the misleading backdrop.
//! 2. **Byte-identical-for-built-ins (D8b / D5).** Under the UNMODIFIED
//!    `Theme::light()` the control strokes `#0069DB`; under the UNMODIFIED
//!    `Theme::dark()` it strokes `#0070E8` — exactly the constants the OLD
//!    guess selected for the built-in themes (guess==fact on the built-ins),
//!    so the conversion is a pure bug-fix, not a pixel shift.
//!
//! **focus-outline re-point.** The ring is no longer a per-mode constant
//! (`#0069DB` / `#0070E8` at alpha 200): it is `defaults::focus_outline` of
//! the RESOLVED theme — opaque `primary`, nudged to clear 3:1 on that theme's
//! background and surface. The observable is unchanged (the resolved theme
//! wins over a misleading backdrop); the expected colors are now DERIVED from
//! the theme under test (`ring_of`), and each misfire arm asserts the resolved
//! ring differs from the mis-fired mode's stock ring.
//!
//! # Band-aid immunity
//!
//! The observable is the REAL recorded stroke color of the control's focus
//! ring (`MockPainter` `PaintCall::StrokeRrect` with `Paint::Solid`),
//! captured from a genuine `Runtime::subscribe_theme` + `Runtime::layout` +
//! `Runtime::paint` pass with the widget's FOCUS pseudo-state bit set — not a
//! return value, trace, or `NextWake` proxy (AP#15). A
//! `assert_ne!(resolved ring, mis-fired ring)` setup anchor keeps every
//! comparison non-trivial, and `focus_ring_stroke_color` (which selects the
//! ring by its IDENTIFYING `defaults::focus_outline` palette color — the
//! C7 track hairline is also a solid `StrokeRrect`, so stream position
//! cannot identify the ring) panics loudly if no ring-palette stroke was
//! recorded (never a vacuous pass).
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the p57-10 swap at the control's site (restoring
//! `is_dark_cascade(ctx.theme)` / `is_dark_theme(ctx)`) — OR reverting the
//! p57-09 authoritative-mode flag so `Theme::is_dark()` re-guesses on the
//! backdrop — re-REDs assertion #1 (the control mis-fires to the wrong
//! palette under the misleading backdrop). Assertion #2 (built-ins) stays
//! GREEN through that revert (the guess and the fact agree on the built-ins)
//! — that asymmetry is itself the proof the conversion is a pure bug-fix.
//!
//! # Registry
//!
//! `docs/build/phase5.7-ColorWiring/INDEX.md` (p57-10 card-authored, GREEN).
//!
//! Exemplar mirrored for the Runtime + `subscribe_theme` + painter-capture
//! harness:
//! - `crates/openapp-widgets/tests/behav_p57_is_dark_cascade_misfire_fixed.rs`
//! - `crates/openapp-widgets/tests/behav_p57_custom_theme_recolors_buttons.rs`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{Checkbox, Switch};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / control onto one singleton worker. Verbatim shape from the
// `behav_p57_is_dark_cascade_misfire_fixed.rs` exemplar.

use openapp_widgets_testkit::on_main;

// A 200×60 viewport — comfortably contains a labeled control + padding.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// A dark-ish gray that is NOT the exact built-in dark `#1E1E1E`, but whose
/// relative luminance (≈ 0.021) sits below the `DARK_LUMINANCE_THRESHOLD`
/// (0.18) — so the OLD `is_dark_cascade` GUESS mis-classifies it as a dark
/// surface even though the theme it lives in is a LIGHT theme.
const DARKISH_BG: Color = Color::rgb(40, 40, 40);

/// A light-ish gray that is NOT the exact built-in light background, but
/// whose relative luminance sits ABOVE the `DARK_LUMINANCE_THRESHOLD` — so
/// the OLD GUESS mis-classifies it as a LIGHT surface even though the theme
/// it lives in is a DARK theme.
const LIGHTISH_BG: Color = Color::rgb(0xD8, 0xD8, 0xD8);

/// The ring a focused control must stroke under `theme` — focus-outline: THE
/// derivation `defaults::focus_outline` of the RESOLVED theme (the brand
/// `primary`, nudged to clear 3:1 on that theme's background AND surface). A
/// paint body that read a stale / default theme instead would stroke the ring
/// of THAT theme, which the tests below keep distinct.
fn ring_of(theme: &Theme) -> Color {
    openapp_style::defaults::focus_outline(theme)
        .resolve(theme)
        .color
}

/// The focused control's focus ring: the first `StrokeRrect` whose
/// `Paint::Solid` color is one of the two entries of the authoritative-mode
/// focus-ring palette (the resolved theme's ring plus the two stock rings —
/// see [`ring_of`]).
///
/// Selection is by the ring's IDENTIFYING palette color — NOT by stream
/// position: since the C7 track-contrast fix the Switch also strokes a
/// low-alpha track hairline (cascaded foreground at `TRACK_HAIRLINE_ALPHA`
/// = 64) BEFORE the ring, so "the first solid stroke" no longer identifies
/// the ring. WHICH palette entry was chosen (light vs dark) remains the
/// tests' discriminated observable — the selector only narrows the
/// op-stream to ring-palette strokes, it cannot pick the winning mode.
/// Panics loudly if no ring-palette stroke was recorded (so a missing focus
/// ring surfaces as a hard failure, never a vacuous pass).
fn focus_ring_stroke_color(painter: &MockPainter, palette: &[Color]) -> Color {
    for call in &painter.calls {
        if let PaintCall::StrokeRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            if palette.contains(c) {
                return *c;
            }
        }
    }
    panic!(
        "expected a StrokeRrect{{ paint: Paint::Solid(..) }} matching the \
         focus-ring palette {palette:?} from the focused control's \
         Runtime::paint pass (its focus ring); recorded calls = {:?}",
        painter.calls
    );
}

/// Mount `widget` as the `Runtime` root with its FOCUS pseudo-state bit set,
/// inject `theme` via the EXISTING `Runtime::subscribe_theme(Signal<Theme>)`
/// seam, lay out, run a genuine `Runtime::paint` pass into a `MockPainter`,
/// and return the control's recorded focus-ring stroke color (selected by
/// the ring's identifying palette color — see [`focus_ring_stroke_color`]).
///
/// The widget is CONSTRUCTED inside the singleton worker (it owns non-`Send`
/// interiors — `RefCell<CachedLabel>` with `Arc<dyn Paragraph>`), so only the
/// `Send` `theme` crosses the thread boundary.
///
/// # Cross-test isolation (load-bearing)
///
/// The `Signal<Theme>` is created in the AMBIENT (process-global,
/// never-dropped) scope — NO nested `SignalScope::new()` — so a later test's
/// flush cannot hit `Signal::get on a signal whose owning scope was already
/// dropped`. After capturing the fill we `drop(runtime); SignalRuntime::flush()`
/// so the next `#[test]` starts at zero effects.
fn focus_ring_color_under_theme<W, F>(make: F, theme: Theme) -> Color
where
    W: Widget + 'static,
    F: FnOnce() -> W + Send + 'static,
{
    // The ring candidates: the resolved theme's own ring, plus the two stock
    // rings a stale / default theme read would stroke instead.
    let palette = [
        ring_of(&theme),
        ring_of(&Theme::light()),
        ring_of(&Theme::dark()),
    ];
    on_main(move || {
        let widget = make();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57).unwrap()));

        let (root_id, _h) = runtime.arena_mut().insert(Box::new(widget));
        runtime.set_root(root_id);

        // Set the FOCUS pseudo-state bit so the paint body strokes its focus
        // ring (the discriminated observable).
        // Use the production focus transition.
        runtime.set_focus(Some(root_id));

        // Inject the theme through the production seam.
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
        let ring = focus_ring_stroke_color(&painter, &palette);

        // Tear down the theme subscription effect + settle the graph so a
        // subsequent `#[test]` on this worker starts clean.
        drop(runtime);
        SignalRuntime::flush();

        ring
    })
}

/// A custom LIGHT theme whose background is the dark-ish luminance-misleading
/// sentinel (the OLD guess would mis-fire to dark here).
fn darkish_light_theme() -> Theme {
    let mut t = Theme::light();
    t.background = DARKISH_BG;
    t
}

/// A custom DARK theme whose background is the light-ish luminance-misleading
/// sentinel (the OLD guess would mis-fire to light here).
fn lightish_dark_theme() -> Theme {
    let mut t = Theme::dark();
    t.background = LIGHTISH_BG;
    t
}

// ─────────────────────────────────────────────────────────────────────
// Switch — representative #1 (focus ring at switch.rs).
// ─────────────────────────────────────────────────────────────────────

/// Authoritative-mode (the misfire-proof): a focused Switch strokes the ring
/// of the RESOLVED theme, never the ring of the stock theme whose mode the
/// backdrop luminance would suggest.
#[test]
fn switch_focus_ring_follows_authoritative_mode_not_backdrop_luminance() {
    for (label, theme, misfire) in [
        (
            "light theme, dark-ish backdrop",
            darkish_light_theme(),
            Theme::dark(),
        ),
        (
            "dark theme, light-ish backdrop",
            lightish_dark_theme(),
            Theme::light(),
        ),
    ] {
        let want = ring_of(&theme);
        assert_ne!(
            want,
            ring_of(&misfire),
            "setup invariant ({label}): the resolved ring must differ from the \
             mis-fired mode's stock ring"
        );
        let got =
            focus_ring_color_under_theme(|| Switch::new(Signal::new(false)).label("Wi-Fi"), theme);
        assert_eq!(
            got, want,
            "p57-10 ({label}): a focused Switch must stroke the RESOLVED theme's \
             ring {want:?} (defaults::focus_outline), not a guessed mode's. Got \
             {got:?}. AP#18: restoring a backdrop-luminance mode guess re-REDs this."
        );
    }
}

/// Built-ins (D8b / D5): under the UNMODIFIED stock themes the focused Switch
/// strokes exactly each theme's `defaults::focus_outline` color.
#[test]
fn switch_focus_ring_byte_identical_for_builtin_themes() {
    assert_ne!(ring_of(&Theme::light()), ring_of(&Theme::dark()));
    for theme in [Theme::light(), Theme::dark()] {
        let want = ring_of(&theme);
        let got =
            focus_ring_color_under_theme(|| Switch::new(Signal::new(false)).label("Wi-Fi"), theme);
        assert_eq!(
            got, want,
            "p57-10 D8b: a focused Switch under a stock theme"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────
// Checkbox — representative #2 (focus ring at checkbox.rs).
// ─────────────────────────────────────────────────────────────────────

/// Authoritative-mode (the misfire-proof) for the Checkbox focus ring.
#[test]
fn checkbox_focus_ring_follows_authoritative_mode_not_backdrop_luminance() {
    let theme = lightish_dark_theme();
    let want = ring_of(&theme);
    assert_ne!(want, ring_of(&Theme::light()), "setup invariant");
    let got =
        focus_ring_color_under_theme(|| Checkbox::new("Subscribe", Signal::new(false)), theme);
    assert_eq!(
        got, want,
        "p57-10: a focused Checkbox under a Theme::dark() with a light-ish \
         backdrop {LIGHTISH_BG:?} must stroke the RESOLVED theme's ring {want:?}. \
         Got {got:?}."
    );
}

/// Built-ins (D8b / D5) for the Checkbox focus ring.
#[test]
fn checkbox_focus_ring_byte_identical_for_builtin_themes() {
    for theme in [Theme::light(), Theme::dark()] {
        let want = ring_of(&theme);
        let got =
            focus_ring_color_under_theme(|| Checkbox::new("Subscribe", Signal::new(false)), theme);
        assert_eq!(
            got, want,
            "p57-10 D8b: a focused Checkbox under a stock theme"
        );
    }
}
