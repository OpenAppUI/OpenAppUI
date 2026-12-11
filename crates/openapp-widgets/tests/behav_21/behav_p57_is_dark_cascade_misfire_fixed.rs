//! Phase 5.7 (Color Wiring / D8 eradication) — BEHAVIORAL RED-on-main
//! witness: the `is_dark_cascade` guess MIS-FIRES under a custom light
//! theme with a dark-ish background, and the eradication FIXES it.
//!
//! ┌──────────────────────────────────────────────────────────────────┐
//! │  INTENTIONAL RED — DO NOT delete, DO NOT #[ignore], DO NOT weaken. │
//! └──────────────────────────────────────────────────────────────────┘
//!
//! **EXPECTED TO FAIL until phase5.7 p57-10 (controls-matrix family
//! conversion; needs the p57-04 `PaintCtx.app_theme` substrate + p57-09
//! authoritative `Theme::is_dark()` mode bit).**
//!
//! # Why this is RED on `main`
//!
//! `is_dark_cascade` (the gap:
//! `crates/openapp-widgets/src/pseudo_state_paint.rs:94`) does NOT read
//! the real `Theme`'s mode — it *guesses* light-vs-dark from the
//! relative luminance of the cascaded `ComputedStyle.background`, because
//! the real `Theme` (which knows its own mode) never reaches paint
//! (`ComputedStyle::from_theme` keeps `background` but drops the mode).
//! That guess is a reconstruction of thrown-away information, and it
//! mis-fires whenever a *light* theme carries a dark-ish background.
//!
//! `Switch::paint` selects its focus-ring color through this guess
//! (`crates/openapp-widgets/src/switch.rs:457`):
//!
//! ```ignore
//! let is_dark = crate::pseudo_state_paint::is_dark_cascade(ctx.theme);
//! let ring = crate::pseudo_state_paint::focus_ring_color(is_dark);
//! ctx.painter.stroke_rrect(track_rect, track_radius, &Paint::Solid(ring), &openapp_paint::Stroke::default());
//! ```
//!
//! `focus_ring_color` (`pseudo_state_paint.rs:298`) returns:
//! - LIGHT → `Color::rgba(0x00, 0x69, 0xDB, 200)` (`#0069DB`),
//! - DARK  → `Color::rgba(0x00, 0x70, 0xE8, 200)` (`#0070E8`).
//!
//! This witness builds a custom **light** theme (`Theme::light()`) whose
//! `background` is set to a dark-ish gray `Color::rgb(40, 40, 40)`
//! (`#282828`) — NOT the exact built-in dark `#1E1E1E`, so this is the
//! genuine "guess wrong" edge case, not the fast-path. Its relative
//! luminance ≈ 0.021, well below the `DARK_LUMINANCE_THRESHOLD` (0.18),
//! so `is_dark_cascade` returns `true`. On `main` the focused `Switch`
//! therefore strokes the **DARK** ring `#0070E8`, even though the theme
//! is a LIGHT theme.
//!
//! The assertion below requires the captured ring fill to equal the
//! **LIGHT** ring `#0069DB` (the authoritative mode). On `main` it is
//! `#0070E8` instead → the `assert_eq!` FAILS at the captured stroke
//! color comparison, NOT at a compile/setup error. That is the
//! right-reason RED: the guess mis-fired to the dark palette.
//!
//! # How it greens (greenability — load-bearing)
//!
//! p57-09 makes the resolved `Theme` carry an EXPLICIT mode flag (set by
//! `Theme::light/dark/system` + threaded through `ThemeSpec::resolve`),
//! and promotes `Theme::is_dark()` to read that flag instead of
//! re-guessing the background. p57-04 threads the resolved `Theme` to
//! paint via `PaintCtx.app_theme: Option<&Theme>` (attached in
//! `Runtime::paint` exactly like `ctx.direction` at
//! `crates/openapp-widget/src/runtime.rs:6557`), fed by the
//! `subscribe_theme` ingestion-edge resolve. p57-10 converts `Switch`
//! (and the rest of the controls-matrix family) to discriminate via
//! `ctx.app_theme().is_dark()` instead of `is_dark_cascade(ctx.theme)`.
//! Because the injected theme is a LIGHT theme, the authoritative mode is
//! LIGHT, so `focus_ring_color(&openapp_style::Theme::light())` is selected → the captured ring
//! becomes `#0069DB` and this assertion flips GREEN. The witness injects
//! through the SAME runtime seam (`subscribe_theme` + `Runtime::paint`)
//! the fix populates, so the greenability path is the production path.
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the `Switch` conversion (restoring
//! `is_dark_cascade(ctx.theme)` in `switch.rs`) — or restoring the
//! background-re-guessing `Theme::is_dark()` — MUST re-RED this
//! assertion: the guess re-fires on the dark-ish background and the
//! captured ring falls back to the DARK `#0070E8`.
//!
//! # Band-aid immunity
//!
//! The observable is the REAL recorded stroke color of the `Switch`
//! focus ring (`MockPainter` `PaintCall::StrokeRrect` with `Paint::Solid`),
//! captured from a genuine `Runtime::paint` pass with the widget's FOCUS
//! pseudo-state bit set — not a return value, trace, or `NextWake` proxy.
//!
//! # Control choice (per the card brief)
//!
//! `Switch` was chosen over `Checkbox`: both call `is_dark_cascade` ONLY
//! for the focus ring (`switch.rs:457` / `checkbox.rs:503`). Since the C7
//! track-contrast fix the switch ALSO strokes an unconditional low-alpha
//! track hairline before the ring, so the ring is selected by its
//! IDENTIFYING `focus_ring_color` palette color, never by stream position.
//! The light/dark ring colors (`#0069DB` vs `#0070E8`) differ on the R and
//! G channels with full margin, giving a clean, capturable observable.
//! `Switch::new()` takes no required args, keeping the harness minimal.
//!
//! # Registry
//!
//! `docs/build/phase5.7-ColorWiring/INDEX.md` (RED-test registry).
//! Greens at: **p57-10** (substrate p57-04 + authoritative mode p57-09).
//!
//! Exemplar mirrored for the Runtime + `subscribe_theme` + painter-capture
//! harness:
//! - `crates/openapp-widgets/tests/behav_p57_custom_theme_recolors_buttons.rs`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::Runtime;
use openapp_widgets::Switch;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / `Switch` onto one singleton worker. Verbatim shape from the
// `behav_p57_custom_theme_recolors_buttons.rs` exemplar.

use openapp_widgets_testkit::on_main;

// A 200×60 viewport — comfortably contains a labeled switch + padding,
// mirroring the custom-theme button witness frame.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// A dark-ish gray that is NOT the exact built-in dark `#1E1E1E`, but
/// whose relative luminance (≈ 0.021) sits below the
/// `DARK_LUMINANCE_THRESHOLD` (0.18) — so `is_dark_cascade` mis-classifies
/// it as a dark surface even though the theme it lives in is a LIGHT theme.
const DARKISH_BG: Color = Color::rgb(40, 40, 40);

/// The ring a focused control must stroke under `theme` (focus-outline): THE
/// derivation `defaults::focus_outline` of the RESOLVED theme. The pre-D8
/// mis-fire stroked the stock DARK theme's ring instead.
fn ring_of(theme: &Theme) -> Color {
    openapp_style::defaults::focus_outline(theme)
        .resolve(theme)
        .color
}

/// Build a focused `Switch`, mount it as the `Runtime` root, install
/// `theme` via the EXISTING `Runtime::subscribe_theme(Signal<Theme>)`
/// seam, set the widget's FOCUS pseudo-state bit (so the focus ring
/// paints), lay out, run a real `Runtime::paint` pass into a
/// `MockPainter`, and return the switch's recorded focus-ring stroke color
/// (selected by the ring's identifying palette color — see
/// [`focus_ring_stroke_color`]).
///
/// The switch is CONSTRUCTED inside the singleton worker (it owns a
/// `RefCell<Option<CachedLabel>>` with a non-`Send` `Arc<dyn Paragraph>`,
/// so it cannot cross the thread boundary — only the `Send` `theme` is
/// moved in, exactly as the button exemplar builds its widget inside the
/// worker).
///
/// # Cross-test isolation (load-bearing)
///
/// `subscribe_theme` registers an `effect` that captures `theme_signal`
/// as a tracked dependency. The `#[test]`s in this binary all run on the
/// shared singleton worker against one process-global `SignalRuntime`, so
/// the signal-graph state must be clean between them. We create the
/// `Signal<Theme>` in the AMBIENT (process-global, never-dropped) scope,
/// and after capturing the fill we `drop(runtime)` then
/// `SignalRuntime::flush()` so the next test starts at zero effects.
fn focus_ring_color_under_theme(theme: Theme) -> Color {
    // Candidates: the resolved theme's ring and the two stock rings a stale /
    // guessed mode would stroke instead.
    let palette = [
        ring_of(&theme),
        ring_of(&Theme::light()),
        ring_of(&Theme::dark()),
    ];
    on_main(move || {
        let switch = Switch::new(Signal::new(false)).label("Wi-Fi");

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57).unwrap()));

        // Mount the switch as the window root.
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(switch));
        runtime.set_root(root_id);

        // Set the FOCUS pseudo-state bit so the paint body strokes its
        // focus ring (the discriminated observable). `Switch::paint`
        // reads `ctx.arena.pseudo_state_bits(ctx.widget_id)` via the
        // canonical helper; `paint_subtree` sets `ctx.widget_id` to this
        // widget per recursion frame, so the bit is honored.
        // Use the production focus transition.
        runtime.set_focus(Some(root_id));

        // Inject the custom theme through the production seam.
        let theme_signal: Signal<Theme> = Signal::new(theme);
        runtime.subscribe_theme(theme_signal);
        SignalRuntime::flush();
        assert!(
            runtime.has_theme_subscription(),
            "setup invariant: subscribe_theme installed the effect"
        );

        // Lay out so the root switch gets a real, non-zero rect, then run
        // a genuine paint pass into the capturing mock painter.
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

/// The focused switch's focus ring: the first `StrokeRrect` whose
/// `Paint::Solid` color is one of the two entries of the authoritative-mode
/// focus-ring palette (the resolved theme's ring plus the two stock rings —
/// see [`ring_of`]).
///
/// Selection is by the ring's IDENTIFYING palette color — NOT by stream
/// position: since the C7 track-contrast fix `Switch::paint` also strokes a
/// low-alpha track hairline (cascaded foreground at `TRACK_HAIRLINE_ALPHA`
/// = 64) BEFORE the ring, so "the first solid stroke" no longer identifies
/// the ring. WHICH palette entry was chosen (light vs dark) remains this
/// witness's discriminated observable — the selector only narrows the
/// op-stream to ring-palette strokes, it cannot pick the winning mode (a
/// re-introduced mis-fire still surfaces as the DARK entry). Panics loudly
/// if no ring-palette stroke was recorded (so a missing focus ring surfaces
/// as a hard failure, never a vacuous pass).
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
         focus-ring palette {palette:?} from the focused Switch's \
         Runtime::paint pass (its focus ring); recorded calls = {:?}",
        painter.calls
    );
}

// ─────────────────────────────────────────────────────────────────────
// RED — the is_dark_cascade guess mis-fires; eradication fixes it.
// ─────────────────────────────────────────────────────────────────────

/// RED on `main`: a focused `Switch` painted under a `Theme::light()`
/// whose `background` is the dark-ish gray `#282828` must stroke the
/// LIGHT focus ring `#0069DB` (the theme is a LIGHT theme). On `main` the
/// paint body picks the ring via `is_dark_cascade(ctx.theme)`, which
/// mis-classifies the dark-ish background as dark → strokes the DARK ring
/// `#0070E8` → this `assert_eq!` FAILS at the captured stroke comparison.
///
/// Greens at p57-10 (Switch reads `ctx.app_theme().is_dark()`, fed by the
/// p57-04 ingestion-edge resolve + the p57-09 authoritative mode bit).
#[test]
fn behav_p57_is_dark_cascade_misfire_focus_ring_reads_light_under_darkish_light_theme_red() {
    // `Theme` is `#[non_exhaustive]`, but its `pub` `background` field is
    // freely mutable on an OWNED value built by `Theme::light()`. Keep it
    // a LIGHT theme; only swap the background to a dark-ish gray.
    let mut theme = Theme::light();
    theme.background = DARKISH_BG;

    // Anchor: the dark-ish background is genuinely NOT the built-in dark
    // background, so this exercises the guess's mis-fire path (luminance
    // classification), not the exact-`#1E1E1E` fast path.
    assert_ne!(
        DARKISH_BG,
        Theme::dark().background,
        "test-setup invariant: the custom background must differ from the \
         built-in dark background, so is_dark_cascade reaches its luminance \
         classifier (the mis-fire path), not the exact-match fast path"
    );

    // Anchor: the resolved ring genuinely differs from the mis-fired (stock
    // DARK) ring, so this is not a trivially-satisfiable comparison.
    let want = ring_of(&theme);
    let misfire = ring_of(&Theme::dark());
    assert_ne!(
        want, misfire,
        "test-setup invariant: the resolved and mis-fired rings must differ"
    );

    let ring = focus_ring_color_under_theme(theme);

    assert_eq!(
        ring, want,
        "Phase 5.7 RED (p57-10): a focused Switch painted under a \
         Theme::light() whose background is the dark-ish gray {DARKISH_BG:?} \
         must stroke the RESOLVED theme's focus ring {want:?} \
         (defaults::focus_outline) — the theme is a LIGHT theme. Got \
         {ring:?}. On `main` the paint body picked the ring via \
         is_dark_cascade(ctx.theme), which GUESSED dark from the dark-ish \
         background's luminance and stroked the DARK ring {misfire:?} — the \
         mis-fire D8 eradicates. Greens when \
         p57-04 threads the resolved Theme to PaintCtx.app_theme, p57-09 \
         makes Theme::is_dark() authoritative, and p57-10 converts Switch to \
         ctx.app_theme().is_dark(). AP#18: restoring is_dark_cascade in \
         switch.rs (or the background-re-guessing Theme::is_dark()) re-REDs \
         this."
    );
}
