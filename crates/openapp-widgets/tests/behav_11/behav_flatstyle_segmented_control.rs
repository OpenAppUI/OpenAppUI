//! **Flat-toolbar styling witnesses — `SegmentedControl` adopts the shared
//! [`Styleable`] surface + the `selected` slot that retired `indicator_style`
//! (`segmented_control/mod.rs`).**
//!
//! The Docs-toolbar gap: `SegmentedControl` painted a hardcoded palette
//! container (`NEUTRAL_FILL_LIGHT/DARK`) keyed on the SCOPED theme's
//! mode bit with NO per-widget opt-out — so inside a `with_theme` dark scope
//! the alignment control became a heavy black bar with no escape hatch, even
//! though the scope machinery's §Q3 explicit-wins precedence exists (pinned by
//! `behav_theme_scope_explicit_style_wins`). This file pins the C3 adoption
//! (the `MenuButton` G15 / `Combobox` precedent) + the active-pill slot:
//!
//! 1. **Styled base:** `.style(bg=RED)` fills the container RED — NOT the
//!    palette bg (AP#18: reverting the styled-chrome gate re-REDs).
//! 2. **Default unchanged:** a slot-untouched control still paints the palette
//!    container + palette indicator pill (byte-identical fast path).
//! 3. **Hover overlay:** hovering a `.hover_style(bg=GREEN)` control fills it
//!    GREEN (the arena `HOVER` bit drives the resolved overlay — the control
//!    is hover-responsive, matching its built-in `chrome_overlay`).
//! 4. **the `selected` slot is its own rung:** `.selected_style(bg=PILL)` alone
//!    recolors the active pill (palette indicator GONE) while the container
//!    keeps its default palette chrome — the pill slot never flips the
//!    container gate.
//! 5. **§Q3 in anger:** inside a `with_theme(dark)` scope, a default sibling
//!    paints `NEUTRAL_FILL_DARK` (the heavy bar) while a
//!    `.style(bg=EXPLICIT)` control paints EXPLICIT — the per-widget override
//!    WINS inside the scope (the exact complaint scenario).
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(behav_flatstyle_segmented_control)'
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::{Color, Painter};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{palette, Style, Styleable, Theme, ThemeSpec};
use openapp_widget::Runtime;
use openapp_widgets::{column, segmented_control, with_theme, SegmentedControl};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE: Size = Size {
    width: 360.0,
    height: 240.0,
};

/// Distinctive, theme-collision-free witness colors.
const RED: Color = Color::rgba(0xE0, 0x00, 0x00, 0xFF);
const GREEN: Color = Color::rgba(0x00, 0xE0, 0x00, 0xFF);
const PILL: Color = Color::rgba(0x00, 0x40, 0xE0, 0xFF);
const EXPLICIT: Color = Color::rgba(0x77, 0x22, 0xEE, 0xFF);

/// Prime the process-global accessibility-prefs signal (the
/// `behav_g15_menu_button_style` idiom).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A control-shaped paint box (2 segments × the Medium 80×28 intrinsic).
fn control_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 160.0,
            height: 28.0,
        },
    }
}

/// The solid colors of every `FillRrect` recorded, in order (container bg,
/// overlays, and the indicator pill all paint through `fill_rrect`).
fn fill_colors(mock: &MockPainter) -> Vec<Color> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { paint, .. } => paint_solid_color(paint),
            _ => None,
        })
        .collect()
}

/// The distinctive-flat base style: RED fill, white ink, 4px corners.
fn flat_base() -> Style {
    Style::default()
        .with_background(RED)
        .with_color(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF))
        .with_corner_radius(4.0)
}

/// A minimal two-segment control over a fresh selection signal.
fn fixture() -> SegmentedControl<u8> {
    segmented_control(Signal::new(1u8))
        .segment(1, "Left")
        .segment(2, "Right")
}

// ── 1 — styled base fills the custom background, drops the palette bg ───────

#[test]
fn flat_styled_control_fills_custom_background_not_palette() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let sc = fixture().style(flat_base());
                let mock = paint_into_mock(&sc, control_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&RED),
                    "flat-style — a `.style(background=RED)` segmented control \
                     must fill its custom container background. Recorded \
                     fills: {fills:?} (AP#18: reverting the styled-chrome gate \
                     re-REDs)."
                );
                assert!(
                    !fills.contains(&palette::NEUTRAL_FILL_LIGHT)
                        && !fills.contains(&palette::NEUTRAL_FILL_DARK),
                    "flat-style — a styled control opts OUT of the hardcoded \
                     palette container (the `StyleSlots::any_explicit` gate — \
                     the G8/G15 styled-paint contract). Recorded fills: \
                     {fills:?}."
                );
            });
        });
    });
}

// ── 2 — the default (un-styled) control is unchanged (control arm) ──────────

#[test]
fn default_control_keeps_palette_chrome() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let sc = fixture();
                let mock = paint_into_mock(&sc, control_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&palette::NEUTRAL_FILL_LIGHT),
                    "no-regression — an un-styled control must still fill the \
                     palette container (the built-in fast path, \
                     byte-identical). Recorded fills: {fills:?}."
                );
                assert!(
                    fills.contains(&openapp_style::defaults::raised_surface(&Theme::light())),
                    "no-regression — the default active pill must still fill \
                     the raised surface. Recorded fills: {fills:?}."
                );
                assert!(
                    !fills.contains(&RED) && !fills.contains(&PILL),
                    "harness — the default control must not paint any witness \
                     color (nothing set them)."
                );
            });
        });
    });
}

// ── Runtime harness for the hover pseudo-state arm ───────────────────────────

fn mount(rt_seed: u64, sc: SegmentedControl<u8>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
    let root = runtime.scope_run(|| column().child(sc));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime
}

/// Tick one frame into a fresh mock and return the recorded ops.
fn paint_frame(rt: &mut Runtime) -> MockPainter {
    let mut painter = MockPainter::new();
    rt.tick(&[], SURFACE, &mut painter);
    painter
}

// ── 3 — hovering applies the hover overlay ──────────────────────────────────

#[test]
fn hovered_control_applies_hover_style_overlay() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let hover = Style::default().with_background(GREEN);
                let sc = fixture().style(flat_base()).hover_style(hover);
                let mut rt = mount(0x5C_51, sc);

                let cold = fill_colors(&paint_frame(&mut rt));
                assert!(
                    !cold.contains(&GREEN),
                    "harness — no hover overlay before the pointer arrives. \
                     Fills: {cold:?}"
                );

                // The control lays out at the column origin, 160×28.
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(40.0, 14.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let hot = fill_colors(&paint_frame(&mut rt));
                assert!(
                    hot.contains(&GREEN),
                    "flat-style — hovering a `.hover_style(background=GREEN)` \
                     control must fill it GREEN (the arena `HOVER` bit drives \
                     the resolved overlay, matching the built-in \
                     `chrome_overlay` responsiveness). Fills after hover: \
                     {hot:?} (AP#18: dropping the hover pseudo-state from the \
                     resolve re-REDs)."
                );
            });
        });
    });
}

// ── 4 — the `selected` slot recolors the pill, and ONLY the pill ───────────
// styleable-adoption family 1: this arm used to drive the removed
// `.indicator_style(..)` PART. The pill is the control's persistent ON state,
// so it is now the `selected` SLOT — `.selected_style(..)`. What the arm pins
// is unchanged: the declaration REPLACES the palette pill (it does not layer
// under it) and leaves the TRACK on its stock chrome.

#[test]
fn selected_style_drives_active_pill_independently() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let sc = fixture().selected_style(
                    Style::default()
                        .with_background(PILL)
                        .with_corner_radius(9.0),
                );
                let mock = paint_into_mock(&sc, control_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&PILL),
                    "selected-slot — `.selected_style(background=PILL)` must \
                     fill the active pill PILL. Recorded fills: {fills:?} \
                     (AP#18: reverting the pill-resolve arm re-REDs)."
                );
                assert!(
                    !fills.contains(&openapp_style::defaults::raised_surface(&Theme::light())),
                    "selected-slot — the raised-surface pill must be REPLACED, \
                     not layered under. Recorded fills: {fills:?}."
                );
                assert!(
                    fills.contains(&palette::NEUTRAL_FILL_LIGHT),
                    "selected-slot — the pill is its OWN rung: the TRACK must \
                     keep its stock chrome, because `.selected_style(..)` \
                     declares the SELECTED reading only. Recorded fills: \
                     {fills:?}."
                );
            });
        });
    });
}

// ── 5 — §Q3 in anger: explicit style wins INSIDE a dark theme scope ─────────

#[test]
fn explicit_style_wins_inside_dark_theme_scope() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut runtime =
                    Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5C_D4).unwrap()));
                let tree = runtime.scope_run(|| {
                    with_theme(
                        ThemeSpec::from(Theme::dark()),
                        column()
                            .child(fixture().style(Style::default().with_background(EXPLICIT)))
                            .child(fixture()),
                    )
                });
                let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
                runtime.set_root(root);
                runtime.layout(SURFACE);
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);
                let fills = fill_colors(&painter);

                assert!(
                    fills.contains(&palette::NEUTRAL_FILL_DARK),
                    "harness — the DEFAULT sibling inside the dark scope must \
                     paint the dark palette container (the heavy bar — proving \
                     the scope engaged). Recorded fills: {fills:?}."
                );
                assert!(
                    fills.contains(&EXPLICIT),
                    "§Q3 — the `.style(background=EXPLICIT)` control inside the \
                     SAME dark scope must paint EXPLICIT: the per-widget \
                     override WINS inside a theme scope (SPEC §Q3 — the \
                     toolbar-heaviness complaint scenario). Recorded fills: \
                     {fills:?}."
                );
            });
        });
    });
}
