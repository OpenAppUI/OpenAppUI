//! **Phase 4.9 — P4.9.2 Group A: real-Skia per-state goldens (p46g-1) +
//! Group D: progress indeterminate-sweep / spinner-blade goldens
//! (p46prog-8).**
//!
//! Maps to `docs/build/phase4.9/p4-9-2-controls-goldens-pseudo-matrix-
//! subscription.md` §"Group A" + §"Group D". Mirrors the committed-PNG
//! golden harness of `sidebar_goldens.rs` (the `assert_golden_with(name,
//! &mut surface, GoldenMode::LocalChange { threshold })?` shape) and CITES
//! **P4.9.1's golden-verdict-enforcement pattern**: the verdict is ENFORCED
//! via `.expect(...)` (`?` semantics), NEVER discarded with `let _ =` —
//! a `let _ = assert_golden_with` here would reproduce the pg-1 false-green
//! that P4.9.1 closed and is FORBIDDEN by INDEX TEST DOCTRINE (3).
//!
//! # The gaps these close
//!
//! - **p46g-1** — the 7 controls assert paint via vector-capture
//!   `MockPainter` only; **0 used `assert_golden_with`/Skia**. Committed
//!   per-state real-Skia goldens never shipped. Group A captures them.
//! - **p46prog-8** — the progress color override is witnessed only as "a
//!   paint call used some color"; **no golden** for the indeterminate sweep
//!   frame or the spinner blades. Group D pins their appearance at a FIXED
//!   animation phase.
//!
//! # Goldens committed under `tests/goldens/p4_9_2/`
//!
//! The harness resolves `tests/goldens/{name}.png` from
//! `CARGO_MANIFEST_DIR`; passing `name = "p4_9_2/<stem>"` lands the PNG in
//! the `p4_9_2/` subdir. Captured via `OPENAPP_UPDATE_GOLDENS=1` ONLY after
//! confirming the render matches the Phase 4.6 §-spec (a golden captured
//! from a wrong render is the deepest golden anti-pattern); then re-run
//! WITHOUT the env to confirm the ENFORCED verdict.
//!
//! # AP#19 kind — ship-gate (every golden)
//!
//! # AP#18 load-bearing reverts (the named state-drop mutation per golden)
//!
//! - **Group A**: drop the state-dependent draw (delete the checkbox tick
//!   branch / pin the switch thumb x / clamp the slider fill to 0 / drop the
//!   radio selected-dot / drop the toggle `is_on` pressed overlay / drop the
//!   determinate fill) → the committed golden MISMATCHES (the enforced `?`
//!   propagates `GoldenError::Mismatch`).
//! - **Group D**: drop the `phase`→x-offset sweep mapping (fixed-origin
//!   sweep) and/or ignore the `.color()` override → the golden mismatches.
//!
//! # Determinism (D8)
//!
//! Every golden is captured at a FIXED input. The progress goldens (Group D)
//! pin the `Animated<f32>` phase deterministically via
//! `Runtime::advance_animations(Duration::from_millis(360))` (linear easing,
//! 1200ms period → phase = 0.30) inside a single runtime scope — NO
//! wall-clock dependence. No flake-tolerated golden exists.

#![forbid(unsafe_code)]

#[path = "../style_support/w405_golden_capture.rs"]
mod w405_golden_capture;

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;
use openapp_widgets::{
    checkbox, radio_group, switch, Button, Checkbox, ProgressBar, ProgressSpinner, RadioGroup,
    Slider, Switch, ToggleButton,
};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

/// Reset + re-prime the cached prefs signal into the never-disposed default
/// scope (the controls' paint bodies read
/// `AccessibilityPreferences::signal().get()`).
fn prime_prefs() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    let _ = openapp_style::AccessibilityPreferences::signal();
}

// ─── Surface + render harness ─────────────────────────────────────────

const SURFACE_W: i32 = 220;
const SURFACE_H: i32 = 40;
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

fn new_surface() -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation")
}

/// The golden canvas size.
const SIZE: (u32, u32) = (SURFACE_W as u32, SURFACE_H as u32);

/// Paint a control (built by `build`) over a white backdrop through the
/// shared theme, cascade, pseudo-state and geometry fixture.
fn paint_control<W: openapp_widget::Widget, F>(painter: &mut dyn Painter, build: F)
where
    F: FnOnce() -> W,
{
    painter.fill_rect(BOUNDS, &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
    let widget = build();
    openapp_widgets_testkit::paint_prepared_fixture(
        (
            &widget,
            BOUNDS,
            &openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()),
        ),
        painter,
    );
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — Checkbox (unchecked · checked · indeterminate · disabled)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×Checkbox; kind=ship-gate; mechanism=Checkbox::paint per-state raster (unchecked/checked/indeterminate/disabled) committed as real-Skia PNGs under p4_9_2/, verdict ENFORCED. AP#18: drop the checked-tick / indeterminate-dash / disabled-dim draw branch → GoldenError::Mismatch.
#[test]
fn checkbox_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut goldens = w405_golden_capture::GoldenBatch::default();
            let mut capture = |stem: &str, paint: &dyn Fn(&mut dyn Painter)| {
                goldens.check(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    paint,
                );
            };
            capture("checkbox_unchecked", &|p| {
                paint_control(p, || checkbox("Notify", Signal::new(false)))
            });
            capture("checkbox_checked", &|p| {
                paint_control(p, || checkbox("Notify", Signal::new(true)))
            });
            capture("checkbox_indeterminate", &|p| {
                paint_control(p, || {
                    checkbox(
                        "Notify",
                        Signal::new(openapp_widgets::TriState::Indeterminate),
                    )
                })
            });
            capture("checkbox_disabled", &|p| {
                paint_control(p, || checkbox("Notify", Signal::new(true)).disabled(true))
            });
            goldens.finish();
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — ToggleButton (off · on · toolbar-variant)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×ToggleButton; kind=ship-gate; mechanism=ToggleButton::paint per-state raster (off/on-latched/toolbar-variant) committed PNGs, verdict ENFORCED. AP#18: drop the `is_on`→pressed overlay (button.rs:914) → on golden equals off golden → Mismatch.
#[test]
fn toggle_button_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let __w606_input_0 = "toggle_off";
                let __w606_input_1 = || ToggleButton::new("Bold", Signal::new(false));
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "toggle_on";
                let __w606_input_1 = || ToggleButton::new("Bold", Signal::new(true));
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "toggle_toolbar_variant";
                let __w606_input_1 = || {
                    ToggleButton::new("Bold", Signal::new(true))
                        .variant(openapp_widgets::ButtonVariant::Toolbar)
                };
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — Switch (off · on · disabled)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×Switch; kind=ship-gate; mechanism=Switch::paint per-state raster (off/on/disabled) committed PNGs, verdict ENFORCED. AP#18: pin the thumb x to a fixed half (switch.rs:409) → off golden equals on golden → Mismatch.
#[test]
fn switch_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let __w606_input_0 = "switch_off";
                let __w606_input_1 = || switch(Signal::new(false));
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "switch_on";
                let __w606_input_1 = || switch(Signal::new(true));
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "switch_disabled";
                let __w606_input_1 = || switch(Signal::new(true)).disabled(true);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — Slider (min · mid · max)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×Slider; kind=ship-gate; mechanism=Slider::paint per-state raster (min/mid/max thumb+filled-track) committed PNGs, verdict ENFORCED. AP#18: clamp the filled width to 0 (slider.rs:590) → max golden equals min golden → Mismatch.
#[test]
fn slider_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            // Detached fixtures: bind + prepare the track geometry (b46801d00
            // moved it out of paint) so each golden captures the real track,
            // matching the committed pre-regression PNGs.
            {
                let __w606_input_0 = "slider_min";
                let __w606_input_1 = || Slider::new(Signal::new(0.0_f32)).range(0.0, 1.0);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "slider_mid";
                let __w606_input_1 = || Slider::new(Signal::new(0.5_f32)).range(0.0, 1.0);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "slider_max";
                let __w606_input_1 = || Slider::new(Signal::new(1.0_f32)).range(0.0, 1.0);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — RadioGroup (first-selected · second-selected)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×RadioGroup; kind=ship-gate; mechanism=RadioGroup::paint per-state raster (first-selected/second-selected inner dot) committed PNGs, verdict ENFORCED. AP#18: drop the selected inner-dot fill (radio.rs:513) → both goldens lose the filled dot → Mismatch.
#[test]
fn radio_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let __w606_input_0 = "radio_first_selected";
                let __w606_input_1 = || {
                    let rg: RadioGroup<u8> = radio_group(Signal::new(1_u8))
                        .option(1, "One")
                        .option(2, "Two")
                        .orientation(openapp_widgets::Orientation::Horizontal);
                    rg
                };
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            {
                let __w606_input_0 = "radio_second_selected";
                let __w606_input_1 = || {
                    let rg: RadioGroup<u8> = radio_group(Signal::new(2_u8))
                        .option(1, "One")
                        .option(2, "Two")
                        .orientation(openapp_widgets::Orientation::Horizontal);
                    rg
                };
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — ProgressBar determinate (0% · 50% · 100%)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×ProgressBar; kind=ship-gate; mechanism=ProgressBar::paint determinate raster (0%/50%/100% fill extent) committed PNGs, verdict ENFORCED. AP#18: clamp the fill width to 0 (progress.rs:447) → 50%/100% goldens equal the 0% golden → Mismatch.
#[test]
fn progress_determinate_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut goldens = w405_golden_capture::GoldenBatch::default();
            {
                let __w606_input_0 = "progress_0pct";
                let __w606_input_1 = || ProgressBar::new(Signal::new(0.0_f32)).bar_height(8.0);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                goldens.check(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                );
            };
            {
                let __w606_input_0 = "progress_50pct";
                let __w606_input_1 = || ProgressBar::new(Signal::new(0.5_f32)).bar_height(8.0);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                goldens.check(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                );
            };
            {
                let __w606_input_0 = "progress_100pct";
                let __w606_input_1 = || ProgressBar::new(Signal::new(1.0_f32)).bar_height(8.0);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                goldens.check(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                );
            };
            goldens.finish();
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group A — Button :loading (normal · loading spinner overlay)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.9.2-A×ButtonLoading; kind=ship-gate; mechanism=Button::paint normal-vs-:loading raster (the spinner overlay replaces the label, button.rs:1276) committed PNGs, verdict ENFORCED. AP#18: drop the is_loading spinner branch → loading golden equals normal golden → Mismatch.
#[test]
fn button_loading_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let __w606_input_0 = "button_normal";
                let __w606_input_1 = || Button::new("Save");
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
            // The :loading spinner is a ProgressSpinner whose blade ALPHA
            // depends on the lazy Animated rotation phase. With no animation
            // scope the phase reads 0.0 deterministically (the
            // `rotation_phase()` None→0.0 path), so this golden is stable.
            {
                let __w606_input_0 = "button_loading";
                let __w606_input_1 = || Button::new("Save").loading(true);
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                assert_painted_goldens(
                    &format!("p4_9_2/{stem}"),
                    SIZE,
                    GoldenMode::LocalChange,
                    |p| paint_control(p, build),
                )
                .unwrap_or_else(|e| {
                    panic!("P4.9.2 Group A/D golden `{stem}` ENFORCED verdict failed: {e}")
                });
            };
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Group D — progress indeterminate sweep + spinner blades (pinned phase)
// ════════════════════════════════════════════════════════════════════════

/// Capture+enforce a progress-appearance golden where the lazy
/// `Animated<f32>` phase is pinned to 0.30 by ticking the runtime
/// `advance_animations(360ms)` (linear, 1200ms period → 0.30) inside a
/// single runtime scope, then re-painting into the Skia surface. No
/// wall-clock dependence (D8 determinism).
fn progress_phase_golden<W, F>(stem: &str, build: F)
where
    W: openapp_widget::Widget,
    F: Fn() -> W + Send + 'static,
{
    let stem = stem.to_string();
    on_main(move || {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        set_reduce_motion_for_test(false);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x9240).unwrap()));

        // First paint INSIDE the runtime scope so the lazy phase registers
        // with `advance_animations`.
        let widget = runtime.scope_run(|| {
            let w = build();
            let mut throwaway = build_test_painter(new_surface());
            openapp_widgets_testkit::paint_prepared_fixture(
                (
                    &w,
                    BOUNDS,
                    &openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()),
                ),
                &mut throwaway,
            );
            let _ = drain_test_painter(throwaway);
            w
        });

        // Pin the phase to 0.30 (360ms of a 1200ms linear lap).
        let _ = runtime.advance_animations(Duration::from_millis(360));

        // Capture the pinned frame for the goldens, inside the scope.
        {
            let mut goldens = w405_golden_capture::GoldenBatch::default();
            goldens.check(
                &format!("p4_9_2/{stem}"),
                SIZE,
                GoldenMode::LocalChange,
                |p| {
                    runtime.scope_run(|| {
                        p.fill_rect(BOUNDS, &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
                        openapp_widgets_testkit::paint_prepared_fixture(
                            (
                                &widget,
                                BOUNDS,
                                &openapp_widgets_testkit::PaintFixture::new(
                                    &openapp_style::Theme::light(),
                                ),
                            ),
                            p,
                        );
                    })
                },
            );
            goldens.finish();
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-D×ProgressBarIndeterminate; kind=ship-gate; mechanism=ProgressBar::indeterminate() sweep segment rastered at PINNED phase 0.30 (advance_animations 360ms) — committed PNG, verdict ENFORCED. AP#18: drop the phase→seg_x mapping (fixed-origin sweep, progress.rs:422) → the golden mismatches.
#[test]
fn progress_indeterminate_sweep_golden() {
    progress_phase_golden("progress_indeterminate_sweep", || {
        ProgressBar::new(Signal::new(openapp_widgets::Progress::Indeterminate)).bar_height(8.0)
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-D×ProgressSpinnerBlades; kind=ship-gate; mechanism=ProgressSpinner blade ring rastered at PINNED rotation phase 0.30 (advance_animations 360ms) — the lit leading blade + comet-trail alpha — committed PNG, verdict ENFORCED. AP#18: drop the phase→blade-alpha mapping (progress.rs:698-702) → the golden mismatches.
#[test]
fn progress_spinner_blades_golden() {
    progress_phase_golden("progress_spinner_blades", || {
        ProgressSpinner::new().size(28.0)
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-D×ProgressColorOverride; kind=ship-gate; mechanism=ProgressBar determinate fill with a `.color()` override rastered — the override color reaches the swept fill (progress.rs:381 fill_color override) — committed PNG, verdict ENFORCED. AP#18: ignore the `.color()` override (paint the default accent) → the golden mismatches.
#[test]
fn progress_color_override_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let __w606_input_0 = "progress_color_override";
                let __w606_input_1 =
                    || {
                        ProgressBar::new(Signal::new(0.6_f32))
                            .fill_style(openapp_widget::SurfaceStyle::new().background(
                                openapp_paint::Paint::Solid(Color::rgb(0x2E, 0x7D, 0x32)),
                            ))
                            .bar_height(8.0)
                    };
                let stem: &str = __w606_input_0;
                let build = __w606_input_1;

                // A `.disabled(true)` cell's DISABLED bit is the one the runtime produces
                // for that input; `paint_prepared_fixture` seeds it (card w3-05).
                // LocalChange catches small state visuals (ticks, thumb positions and
                // inner dots) without diluting them into the untouched canvas. The shared
                // policy still tolerates channel rounding; every verdict is enforced.
                {
                    let mut goldens = w405_golden_capture::GoldenBatch::default();
                    goldens.check(
                        &format!("p4_9_2/{stem}"),
                        SIZE,
                        GoldenMode::LocalChange,
                        |p| paint_control(p, build),
                    );
                    goldens.finish();
                }
            };
        });
    });
}

// Pin the otherwise-unused type imports (the tests construct via free fns).
#[allow(dead_code)]
fn _import_pin(_: Option<Checkbox>, _: Option<Switch>) {}
