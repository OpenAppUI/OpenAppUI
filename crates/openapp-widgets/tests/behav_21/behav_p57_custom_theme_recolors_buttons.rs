//! Phase 5.7 (Color Wiring) — BEHAVIORAL RED-on-main witness: a custom
//! `Theme` role recolors the controls.
//!
//! ┌──────────────────────────────────────────────────────────────────┐
//! │  INTENTIONAL RED — DO NOT delete, DO NOT #[ignore], DO NOT weaken. │
//! └──────────────────────────────────────────────────────────────────┘
//!
//! **EXPECTED TO FAIL until phase5.7 p57-05 (Button/ToggleButton read
//! the resolved theme; substrate p57-01/02/04).**
//!
//! # Why this is RED on `main`
//!
//! `Theme` exposes a rich palette (`primary`, `error`, …) but the
//! brand/accent half NEVER reaches the controls. Two production gaps:
//!
//! 1. `ComputedStyle::from_theme()`
//!    (`crates/openapp-style/src/computed.rs:170`) is intentionally
//!    SHALLOW — it copies six scalars (background / surface / color /
//!    error / font_family / font_size) and DROPS `primary`,
//!    `secondary`, `on_primary`, and every per-widget sub-theme. The
//!    runtime stores only that derived `ComputedStyle`: the
//!    `subscribe_theme` effect does
//!    `*theme_cell.borrow_mut() = ComputedStyle::from_theme(&latest)`
//!    (`crates/openapp-widget/src/runtime.rs:3001`) — the full `Theme`
//!    is converted-and-discarded the instant it arrives.
//! 2. `Button::paint` selects its palette from hardcoded static ctors
//!    via a luminance guess on the background:
//!    `is_dark_cascade(ctx.theme)`
//!    (`crates/openapp-widgets/src/pseudo_state_paint.rs:94`) then
//!    `match (variant, is_dark) => ButtonTheme::primary_light()` …
//!    (`crates/openapp-widgets/src/button.rs:1282-1296`). The default
//!    Primary button always paints
//!    `ButtonTheme::primary_light().base.background`
//!    (`crates/openapp-style/src/theme.rs:275` =
//!    `Paint::Solid(palette::PRIMARY_FILL_LIGHT)`), regardless of
//!    `Theme.primary`. Destructive always paints
//!    a static light red (`theme.rs:389`), regardless of
//!    `Theme.error`.
//!
//! So injecting a custom `Theme { primary: GREEN, error: GREEN, .. }`
//! through the EXISTING seam (`Runtime::subscribe_theme(Signal<Theme>)`
//! + a headless `Runtime::paint` pass) recolors NOTHING: the buttons
//! paint SYSTEM_BLUE / DESTRUCTIVE_RED. The two RED assertions below
//! (custom primary → Primary fill; custom error → Destructive fill)
//! therefore FAIL at the captured fill-color comparison — NOT at a
//! compile/setup error. That is the right-reason RED.
//!
//! # How it greens (greenability — load-bearing)
//!
//! p57-04 makes the `subscribe_theme` ingestion edge RE-RESOLVE the
//! incoming theme's roles (derive every variant palette from
//! roles+overrides) and write a fully-resolved `Theme` into a new
//! parallel `Rc<RefCell<Theme>>` cell; `Runtime::paint` attaches it as
//! `PaintCtx.app_theme: Option<&Theme>`. p57-05 converts `Button` to
//! read `ctx.app_theme().buttons.<variant>`. Because the resolve runs
//! at the INGESTION edge (D3/D4), the raw `primary` / `error` mutation
//! on the injected `Theme` flows through to the derived Primary /
//! Destructive palette — so the captured fill becomes the custom color
//! and these assertions flip GREEN. A construction-only resolve would
//! leave a raw-mutated role's palette stale (un-greenable) — this
//! witness injects through the SAME runtime seam the fix populates.
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the ingestion-edge resolve (or the `Button` read of
//! `ctx.app_theme().buttons.*`) MUST re-RED these two assertions: the
//! buttons fall back to the static SYSTEM_BLUE / DESTRUCTIVE_RED ctors
//! and the captured fill no longer matches the injected role.
//!
//! # Band-aid immunity
//!
//! The observable is the REAL recorded background fill color of the
//! button's rounded-rect (`MockPainter` `PaintCall::FillRrect` with
//! `Paint::Solid`), captured from a genuine `Runtime::paint` pass — not
//! a return value, trace, or `NextWake` proxy.
//!
//! # Registry
//!
//! `docs/build/phase5.7-ColorWiring/INDEX.md` (RED-test registry).
//! Greens at: **p57-05** (substrate p57-01 / p57-02 / p57-04).
//!
//! Exemplars mirrored for the painter-capture harness:
//! - `crates/openapp-widgets/tests/seam_p4_21_d9_2_badge_default_color_follows_theme.rs`
//! - `crates/openapp-widgets/tests/probe_p413_cov_layout_divider_custom_color_threads_to_paint.rs`
//! Runtime `subscribe_theme` + paint driver mirrored from
//! `crates/openapp-widget/tests/seam_14/seam_p3_2_theme_signal_propagates_to_paint.rs`
//! and `crates/openapp-widgets/tests/misc_20/button_state_machine.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{palette, Theme};
use openapp_widget::Runtime;
use openapp_widgets::{Button, ButtonVariant};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / `Button` onto one singleton worker. Verbatim shape from the
// exemplars.

use openapp_widgets_testkit::on_main;

// A 200×60 viewport — comfortably contains a labeled button + padding,
// matching the `button_state_machine` golden frame.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// Pure-green, distinct from BOTH system blues AND both destructive reds
/// on every channel — so a captured fill matching this proves the
/// injected role flowed (not a coincidental palette constant).
const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00);

/// Build a `Button` of `variant` with `label`, mount it as the `Runtime`
/// root, install `theme` via the EXISTING
/// `Runtime::subscribe_theme(Signal<Theme>)` seam, lay out, run a real
/// `Runtime::paint` pass into a `MockPainter`, and return the FIRST
/// recorded `FillRrect` with a `Paint::Solid` fill — the button's own
/// background rounded-rect.
///
/// The button is CONSTRUCTED inside the singleton worker (a `Button`
/// owns a `RefCell<Option<CachedLabel>>` with a non-`Send`
/// `Arc<dyn Paragraph>`, so it cannot cross the thread boundary — only
/// the `Send` ingredients `theme` / `variant` / `label` are moved in,
/// exactly as `button_state_machine.rs` builds its button inside the
/// worker).
///
/// The window backdrop clear in `Runtime::paint` uses `clear_active_clip`
/// (recorded by `MockPainter` as `PaintCall::Other`), NOT `fill_rrect`,
/// so the first `FillRrect`-with-`Solid` is unambiguously the button
/// background. We assert loudly if no such call appears so the witness
/// never silently passes on a missing paint.
///
/// # Cross-test isolation (load-bearing)
///
/// `subscribe_theme` registers an `effect` (in the runtime's per-window
/// `SignalScope`) that captures `theme_signal` as a tracked dependency.
/// The three `#[test]`s in this binary all run on the shared singleton
/// worker thread against one process-global `SignalRuntime`, so the
/// signal-graph state MUST be clean between them — otherwise a later
/// test trips `Signal::get on a signal whose owning scope was already
/// dropped`. Two disciplines keep them independent:
///
/// 1. The `Signal<Theme>` is created in the AMBIENT (process-global,
///    never-dropped) scope — NOT a nested `SignalScope::new()`. Even if a
///    teardown re-runs the effect, its `signal.get()` reads a signal whose
///    owning scope is still alive, so it cannot hit the dropped-scope
///    debug-assert.
/// 2. After capturing the fill we `drop(runtime)` (its
///    `theme_subscription` `EffectHandle` + per-window scope dispose the
///    effect) then `SignalRuntime::flush()` to settle that teardown — so
///    the next test starts at `effect_count() == 0`.
///
/// The window backdrop clear in `Runtime::paint` uses `clear_active_clip`
/// (recorded by `MockPainter` as `PaintCall::Other`), NOT `fill_rrect`,
/// so the first `FillRrect`-with-`Solid` is unambiguously the button
/// background. We assert loudly if no such call appears so the witness
/// never silently passes on a missing paint.
fn paint_button_under_theme(variant: ButtonVariant, label: &'static str, theme: Theme) -> Color {
    on_main(move || {
        let button = Button::new(label).variant(variant);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57).unwrap()));

        // Mount the button as the window root.
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(button));
        runtime.set_root(root_id);

        // Inject the custom theme through the production seam: a
        // `Signal<Theme>` (ambient scope — see the isolation note above)
        // feeding `Runtime::subscribe_theme`. The effect's initial fire
        // writes the derived theme into the runtime's theme cell; flush
        // settles the reactive graph.
        let theme_signal: Signal<Theme> = Signal::new(theme);
        runtime.subscribe_theme(theme_signal);
        SignalRuntime::flush();
        assert!(
            runtime.has_theme_subscription(),
            "setup invariant: subscribe_theme installed the effect"
        );

        // Lay out so the root button gets a real, non-zero rect, then run
        // a genuine paint pass into the capturing mock painter.
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let fill = first_solid_rrect_fill(&painter);

        // Tear down the theme subscription effect + settle the graph so
        // the next `#[test]` on this worker starts clean (isolation note).
        drop(runtime);
        SignalRuntime::flush();

        fill
    })
}

/// First `FillRrect` carrying a `Paint::Solid` color. Panics loudly if
/// the button never painted a solid rounded-rect background (so a paint
/// regression surfaces as a hard failure, never a vacuous pass).
fn first_solid_rrect_fill(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect{{ paint: Paint::Solid(..) }} from \
         the button's Runtime::paint pass; recorded calls = {:?}",
        painter.calls
    );
}

// ─────────────────────────────────────────────────────────────────────
// RED #1 — custom `Theme.primary` recolors a default Button(Primary).
// ─────────────────────────────────────────────────────────────────────

/// RED on `main`: a `Button` with the default `ButtonVariant::Primary`,
/// painted under a `Theme::light()` whose `primary` role has been
/// mutated to pure green, must paint its background fill GREEN. Pre-fix
/// the Primary palette is the static `ButtonTheme::primary_light()`
/// (SYSTEM_BLUE), unaffected by the injected role → captured fill is
/// SYSTEM_BLUE → this `assert_eq!` FAILS at the color comparison.
///
/// Greens at p57-05 (Button reads `ctx.app_theme().buttons.primary`,
/// fed by the p57-04 ingestion-edge resolve of the injected role).
#[test]
fn behav_p57_custom_primary_recolors_default_button_red() {
    // `Theme` is `#[non_exhaustive]`, but its `pub` role fields are
    // freely mutable on an OWNED value constructed in this crate.
    let mut theme = Theme::light();
    theme.primary = GREEN;

    // Default variant is Primary (`ButtonVariant`'s `#[default]`); we
    // pass it explicitly for clarity.
    let fill = paint_button_under_theme(ButtonVariant::Primary, "Primary", theme);

    // Anchor: the injected GREEN role is genuinely distinct from the
    // pre-fix Primary fill, so this is not a trivially-satisfiable
    // comparison.
    assert_ne!(
        GREEN,
        palette::PRIMARY_FILL_LIGHT,
        "test-setup invariant: the injected primary color must differ \
         from the pre-fix static Primary fill"
    );

    assert_eq!(
        fill,
        GREEN,
        "Phase 5.7 RED (p57-05): a default Button(Primary) painted under \
         a Theme::light() with `primary` set to {GREEN:?} must fill its \
         background with that custom primary. Got {fill:?}. On `main` the \
         paint body selects the static ButtonTheme::primary_light() \
         (= palette::PRIMARY_FILL_LIGHT {:?}) via \
         is_dark_cascade(ctx.theme) and NEVER reads Theme.primary — \
         from_theme drops the role and the button is blue regardless. \
         Greens when p57-04 re-resolves the injected role at the \
         subscribe_theme ingestion edge and p57-05 reads \
         ctx.app_theme().buttons.primary. AP#18: reverting that wiring \
         re-REDs this.",
        palette::PRIMARY_FILL_LIGHT
    );
}

// ─────────────────────────────────────────────────────────────────────
// RED #2 — custom `Theme.error` recolors a Button(Destructive).
// ─────────────────────────────────────────────────────────────────────

/// RED on `main`: a `Button::variant(ButtonVariant::Destructive)`
/// painted under a `Theme::light()` whose `error` role is pure green
/// must paint its background fill GREEN. Pre-fix the Destructive palette
/// is the static `ButtonTheme::destructive_light()`
/// (`palette::DESTRUCTIVE_FILL_LIGHT`), unaffected by the injected role.
///
/// Greens at p57-05 (Destructive derives from `Theme.error` via the
/// p57-04 ingestion-edge resolve; Button reads
/// `ctx.app_theme().buttons.destructive`).
#[test]
fn behav_p57_custom_error_recolors_destructive_button_red() {
    let mut theme = Theme::light();
    theme.error = GREEN;

    let fill = paint_button_under_theme(ButtonVariant::Destructive, "Delete", theme);

    assert_ne!(
        GREEN,
        Theme::light().error,
        "test-setup invariant: the injected error color must differ from \
         the stock Destructive fill"
    );

    assert_eq!(
        fill, GREEN,
        "Phase 5.7 RED (p57-05): a Button(Destructive) painted under a \
         Theme::light() with `error` set to {GREEN:?} must fill its \
         background with that custom error color. Got {fill:?}. On `main` \
         the paint body selected a static light red and NEVER read \
         Theme.error. Greens when the injected role flows through the \
         p57-04 ingestion-edge resolve and p57-05 reads the resolved \
         theme. AP#18: reverting that wiring re-REDs this."
    );
}

// ─────────────────────────────────────────────────────────────────────
// Default resolver regression guard: the accepted AA primary replaces the
// original system-blue fill, while ingestion must still preserve the exact
// built-in palette. A resolver-only change must not drift that value.
// ─────────────────────────────────────────────────────────────────────

/// The default Primary renders the accepted #0069DB fill exactly.
#[test]
fn behav_p57_default_light_primary_preserves_aa_fill() {
    let theme = Theme::light();

    let fill = paint_button_under_theme(ButtonVariant::Primary, "Primary", theme);

    assert_eq!(
        fill,
        palette::PRIMARY_FILL_LIGHT,
        "Default Button(Primary) under Theme::light() must preserve the \
         accepted AA fill palette::PRIMARY_FILL_LIGHT {:?}; got {fill:?}",
        palette::PRIMARY_FILL_LIGHT
    );
}
