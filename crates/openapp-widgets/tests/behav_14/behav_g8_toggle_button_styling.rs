//! **G8 (UI-parity) — `ToggleButton` gains the `Button` styling surface:
//! `.style()` / `.hover_style()` / `.active_style()` PLUS a distinct
//! `.selected_style()` slot.**
//!
//! Before G8, `ToggleButton` mirrored only `Button`'s layout — it had NO style
//! builders, so a branded toolbar toggle (white-on-transparent over a colored
//! band, with a darkening overlay when latched) was impossible app-side and the
//! toggle always fell back to the per-variant theme palette. G8 ports the trio
//! and adds a latched slot, because a latched toggle is a PERSISTENT engaged
//! visual, NOT the same state as a button being momentarily pressed.
//!
//! # Band-aid immunity
//!
//! The observable is the REAL recorded background fill color of the toggle's
//! rounded-rect (`MockPainter` `PaintCall::FillRrect` with `Paint::Solid`),
//! captured from a genuine `Runtime::paint` pass — not a return value, trace,
//! or `NextWake` proxy. The `state: Signal<bool>` (latched) and the stored
//! `Style` slots are the real mechanism.
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the user-style branch in `ToggleButton::paint` (so it always
//!   reads the variant palette) re-REDs `custom_base_recolors_toggle` — the
//!   fill falls back to the Primary palette blue.
//! - Reverting the `latched_style` overlay (routing the latch through
//!   `active_style` instead) re-REDs `latched_style_distinct_from_active` —
//!   a latched-not-pressed toggle would paint the ACTIVE color, not the LATCHED
//!   color.
//! - Reverting `latched_style()`'s `theme_default_styles = false` flip re-REDs
//!   `latched_only_opts_into_user_styling`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Style, Styleable};
use openapp_widget::Runtime;
use openapp_widgets::ToggleButton;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A viewport comfortably containing a labeled toggle + padding.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

// Distinct pure colors — none coincide with the theme palette anchors, so a
// captured fill matching one proves the corresponding style slot drove the paint
// (not a coincidental palette constant).
const BASE: Color = Color::rgb(0x11, 0x22, 0x33);
const LATCHED: Color = Color::rgb(0xAA, 0xBB, 0xCC);
const ACTIVE: Color = Color::rgb(0x44, 0x55, 0x66);

/// A `Style` whose only set field is a solid `background`. Every other field is
/// `None`, so the cascade/overlay preserves the rest.
fn bg(color: Color) -> Style {
    Style::default().with_background(color)
}

/// Build a `ToggleButton` (constructed ON the singleton worker — its state
/// `Signal<bool>` is main-thread-pinned) via `build`, mount it as the runtime
/// root, lay out, run a genuine `Runtime::paint` into a capturing `MockPainter`,
/// and return the FIRST `FillRrect` carrying a `Paint::Solid` — the toggle's own
/// background rounded-rect.
fn paint_toggle_fill<F>(rt_seed: u64, build: F) -> Color
where
    F: FnOnce() -> ToggleButton + Send + 'static,
{
    on_main(move || {
        let toggle = build();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
        let (root, _h) = runtime.arena_mut().insert(Box::new(toggle));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let fill = first_solid_rrect_fill(&painter);

        // Settle the reactive graph so the next `#[test]` on the shared worker
        // starts clean (the behav_p57 isolation discipline).
        drop(runtime);
        SignalRuntime::flush();
        fill
    })
}

/// First `FillRrect` carrying a `Paint::Solid` color. Panics loudly if the
/// toggle never painted a solid rounded-rect background, so a paint regression
/// surfaces as a hard failure, never a vacuous pass.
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
        "expected at least one FillRrect{{ paint: Paint::Solid(..) }} from the \
         toggle's Runtime::paint pass; recorded calls = {:?}",
        painter.calls
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (1) `.style(base)` recolors the toggle's background (opt into user styling).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn custom_base_recolors_toggle() {
    let fill = paint_toggle_fill(0xC801_u64, || {
        // OFF, with a custom base style — the toggle paints BASE, not the
        // Primary theme palette.
        ToggleButton::new("B", Signal::new(false)).style(bg(BASE))
    });
    assert_eq!(
        fill, BASE,
        "G8 (1): a ToggleButton with `.style(bg(BASE))` and state OFF must paint \
         its background BASE {BASE:?}. Got {fill:?}. If it is a theme blue, the \
         user-style branch in ToggleButton::paint is missing / reverted (AP#18)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (2) `.selected_style()` applies a DISTINCT background when latched (ON) vs
//     the base (OFF).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn latched_style_paints_when_on_not_when_off() {
    // OFF → base.
    let off = paint_toggle_fill(0xC802_u64, || {
        ToggleButton::new("B", Signal::new(false))
            .style(bg(BASE))
            .selected_style(bg(LATCHED))
    });
    assert_eq!(
        off, BASE,
        "G8 (2): state OFF must paint the BASE {BASE:?} (the latched overlay is \
         inert while off). Got {off:?}."
    );

    // ON → latched overlay wins.
    let on = paint_toggle_fill(0xC803_u64, || {
        ToggleButton::new("B", Signal::new(true))
            .style(bg(BASE))
            .selected_style(bg(LATCHED))
    });
    assert_eq!(
        on, LATCHED,
        "G8 (2): state ON must paint the LATCHED {LATCHED:?} overlay background. \
         Got {on:?}. If it is still BASE, the latched overlay never applied \
         (AP#18: the `is_on` latched arm was reverted)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (3) THE CRUX — latched is a DISTINCT state from `:active` (pressed). With
//     both `active_style` and `latched_style` set to different colors, a
//     latched-but-not-pressed toggle paints the LATCHED color, NOT the active
//     one. If latched were merely aliased onto `active_style`, this would paint
//     ACTIVE and fail.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn latched_style_distinct_from_active() {
    let fill = paint_toggle_fill(0xC804_u64, || {
        ToggleButton::new("B", Signal::new(true))
            // latched ON, but NOT being pressed
            .style(bg(BASE))
            .active_style(bg(ACTIVE))
            .selected_style(bg(LATCHED))
    });
    assert_ne!(
        LATCHED, ACTIVE,
        "test-setup invariant: the latched + active colors must differ"
    );
    assert_eq!(
        fill, LATCHED,
        "G8 (3): a latched (ON) toggle that is NOT being pressed must paint the \
         LATCHED {LATCHED:?} overlay, DISTINCT from the `:active` {ACTIVE:?} \
         overlay. Got {fill:?}. A latched toggle is not the same visual state as \
         a pressed button — if this paints ACTIVE, the latch was routed through \
         `active_style` instead of its own slot (AP#18)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (4) Setting ONLY `.selected_style()` still opts the toggle into user styling
//     (flips `theme_default_styles`), so the latched overlay is honored even
//     without an explicit `.style()`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn latched_only_opts_into_user_styling() {
    let on = paint_toggle_fill(0xC805_u64, || {
        ToggleButton::new("B", Signal::new(true)).selected_style(bg(LATCHED))
    });
    assert_eq!(
        on, LATCHED,
        "G8 (4): setting ONLY `.selected_style(..)` must flip the toggle into \
         user-style mode so the latched overlay is honored. Got {on:?}. If it is \
         a theme blue, `.selected_style()` failed to set `theme_default_styles = \
         false` (AP#18)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (5) REGRESSION GUARD (green now, must stay green): a DEFAULT ToggleButton (no
//     user style) keeps the pre-G8 theme-default path — it does NOT paint any of
//     the G8 custom colors. Proves the additive surface did not disturb the
//     shipped behavior.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn default_toggle_unchanged_no_user_style() {
    let off = paint_toggle_fill(0xC806_u64, || ToggleButton::new("B", Signal::new(false)));
    let on = paint_toggle_fill(0xC807_u64, || ToggleButton::new("B", Signal::new(true)));
    for (label, fill) in [("off", off), ("on", on)] {
        assert_ne!(
            fill, BASE,
            "G8 (5): a default (no user-style) ToggleButton [{label}] must keep \
             the theme-default palette, never a G8 custom color ({BASE:?})."
        );
        assert_ne!(
            fill, LATCHED,
            "G8 (5): a default (no user-style) ToggleButton [{label}] must keep \
             the theme-default palette, never a G8 custom color ({LATCHED:?})."
        );
    }
    // NB: the theme-default latch renders via the variant `:active` overlay,
    // which is OPACITY-only for the Primary palette (background unchanged), so
    // the OFF and ON *fill colors* coincide — the latch difference is carried by
    // `computed.opacity` (a `push_layer` dim), not the captured fill. We do not
    // assert `off != on` here for that reason; the point of this guard is that
    // the default path never leaks a G8 custom color.
}
