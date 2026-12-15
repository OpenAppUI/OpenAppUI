//! **`MenuButton` styling witnesses (GAPS G15) — `menu_button.rs`
//! `style` / `hover_style` / `open_style`.**
//!
//! The trigger paints the built-in surface-pill chrome by default, but a
//! styling builder opts it out of that chrome and paints from the resolved
//! [`Style`] slots instead (the G8 `Button`/`ToggleButton` pseudo-state
//! precedent, ARCH §8.4) — so an in-chrome trigger can match a colored host
//! band. Each test drives a REAL paint path (bare `paint_into_mock` for the
//! style-independent base / disabled arms; the live `Runtime` arena →
//! hit-test / popup stack for the hover + open pseudo-state arms) and asserts
//! band-aid-immune recorded paint ops (the trigger `FillRrect`'s solid color,
//! the presence/absence of the `theme.surface` pill, the disabled
//! group-opacity `PushLayer`).
//!
//! # What it pins
//!
//! 1. **Styled base:** `.style(bg=RED)` fills the trigger RED — NOT the
//!    `ctx.app_theme().surface` pill (AP#18: revert `paint_styled_chrome` → the
//!    surface fill re-REDs).
//! 2. **Chrome opt-out:** a styled trigger no longer fills the `theme.surface`
//!    pill (replaced by its resolved `Style` background) — the G8 styled-paint
//!    contract.
//! 3. **Default unchanged:** an un-styled trigger still fills `theme.surface`
//!    (the pre-G15 control — no regression).
//! 4. **Disabled dims:** `.style(..).disabled(true)` brackets the whole
//!    trigger in a 0.5-opacity `PushLayer` (the seeded `disabled_style`).
//! 5. **Hover overlay:** hovering a `.hover_style(bg=GREEN)` trigger fills it
//!    GREEN (the arena `HOVER` bit drives the overlay).
//! 6. **Open overlay:** while the dropdown is up, an `.selected_style(bg=BLUE)`
//!    trigger fills BLUE (the open-state slot — the latched analog).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_g15_menu_button_style
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_style::{Style, Styleable};
use openapp_widget::Runtime;
use openapp_widgets::{menu_button, MenuButton};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;

/// Distinctive, theme-collision-free witness colors.
const RED: Color = Color::rgba(0xE0, 0x00, 0x00, 0xFF);
const GREEN: Color = Color::rgba(0x00, 0xE0, 0x00, 0xFF);
const BLUE: Color = Color::rgba(0x00, 0x00, 0xE0, 0xFF);

/// Prime the process-global accessibility-prefs signal (the sibling
/// `behav_menu_button_widget` idiom) so any paint body reading it has a live
/// handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A one-action File def (label = the trigger label).
fn fixture_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![MenuItem::item(
            "New",
            None,
            "u48.fixture.crates.openapp-widgets.tests.behav_13.behav_g15_menu_button_style.rs:81",
            openapp_signals::Event::new(),
        )],
    )
}

/// Paint a bare widget into a fresh mock at a trigger-shaped box.
fn trigger_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 120.0,
            height: TRIGGER_HEIGHT,
        },
    }
}

/// The solid colors of every `FillRrect` recorded, in order.
fn fill_colors(mock: &MockPainter) -> Vec<Color> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { paint, .. } => paint_solid_color(paint),
            _ => None,
        })
        .collect()
}

/// The app theme's `surface` role (the built-in pill chrome's fill) —
/// `Theme::light()`, the app theme `PaintCtx::new` installs.
fn surface_color() -> Color {
    openapp_style::Theme::light().surface
}

/// The distinctive-flat base style: RED fill, white text, 4px corners.
fn flat_base() -> Style {
    Style::default()
        .with_background(RED)
        .with_color(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF))
        .with_corner_radius(4.0)
}

// ── 1 + 2 — styled base fills the custom background, drops the surface pill ──

#[test]
fn styled_trigger_fills_custom_background_not_surface() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb = menu_button(fixture_def()).style(flat_base());
                let mock = paint_into_mock(&mb, trigger_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&RED),
                    "G15 — a `.style(background=RED)` trigger must fill its \
                     custom background. Recorded fills: {fills:?} (AP#18: \
                     reverting `paint_styled_chrome` to the surface fill \
                     re-REDs)."
                );
                assert!(
                    !fills.contains(&surface_color()),
                    "G15 — a styled trigger opts OUT of the built-in \
                     surface-pill chrome: the `ctx.app_theme().surface` fill must be \
                     GONE (replaced by the resolved `Style` background). \
                     Recorded fills: {fills:?}."
                );
            });
        });
    });
}

// ── 3 — the default (un-styled) trigger is unchanged (control) ──────────────

#[test]
fn default_trigger_keeps_surface_pill() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb = menu_button(fixture_def());
                let mock = paint_into_mock(&mb, trigger_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&surface_color()),
                    "G15 no-regression — an un-styled trigger must still fill \
                     the `theme.surface` pill (the built-in chrome, \
                     byte-identical to pre-G15). Recorded fills: {fills:?}."
                );
                assert!(
                    !fills.contains(&RED),
                    "harness — the default trigger must not paint the witness \
                     color (nothing set it)."
                );
            });
        });
    });
}

// ── 4 — a disabled styled trigger dims the whole trigger ────────────────────

#[test]
fn disabled_styled_trigger_brackets_the_disabled_opacity_layer() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb = menu_button(fixture_def()).style(flat_base()).disabled(true);
                let mock = paint_into_mock(&mb, trigger_bounds());
                // Card `w3-03`: the dim is the theme's disabled token.
                let dim = openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light());
                let pushed = mock.calls.iter().any(|c| {
                    matches!(c, PaintCall::PushLayer { opacity } if (*opacity - dim).abs() < 1e-3)
                });
                assert!(
                    pushed,
                    "G15 — a `.style(..).disabled(true)` trigger must bracket its \
                     paint in ONE group layer at the theme's disabled dim ({dim}; \
                     applied last per ARCH §8.4), so the whole trigger dims as one \
                     unit. Calls: {:?}",
                    mock.calls
                );
            });
        });
    });
}

// ── Runtime harness for the hover + open pseudo-state arms ──────────────────

fn mount(rt_seed: u64, mb: MenuButton) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY: build the tree under the
    // runtime's ambient build scope (ADR §3.1), then insert (the
    // 9dc5a2448 witness-conversion idiom).
    let root = runtime.scope_run(|| openapp_widgets::column().child(mb));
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

/// The trigger centroid (root laid out at the origin; the trigger hugs "File").
fn trigger_center() -> Point {
    openapp_geo::space::Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

// ── 5 — hovering applies the hover overlay ──────────────────────────────────

#[test]
fn hover_overlay_fills_the_hover_background() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let base = flat_base();
                let hover = Style::default().with_background(GREEN);
                let mb = menu_button(fixture_def()).style(base).hover_style(hover);
                let mut rt = mount(0x61_05, mb);

                // Before hover: the trigger fills the RED base, never GREEN.
                let cold = fill_colors(&paint_frame(&mut rt));
                assert!(
                    !cold.contains(&GREEN),
                    "harness — no hover overlay before the pointer arrives. \
                     Fills: {cold:?}"
                );

                // Move the pointer onto the trigger (sets the arena HOVER bit +
                // marks the trigger paint-dirty), then repaint.
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: trigger_center(),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let hot = fill_colors(&paint_frame(&mut rt));
                assert!(
                    hot.contains(&GREEN),
                    "G15 — hovering a `.hover_style(background=GREEN)` trigger \
                     must fill it GREEN (the arena `HOVER` bit drives the \
                     overlay in `paint_styled_chrome`). Fills after hover: \
                     {hot:?} (AP#18: dropping the hover slot from the overlay \
                     chain re-REDs)."
                );
            });
        });
    });
}

// ── 6 — the open dropdown applies the open overlay ──────────────────────────

#[test]
fn open_overlay_fills_the_open_background_while_menu_up() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let base = flat_base();
                let open = Style::default().with_background(BLUE);
                let mb = menu_button(fixture_def()).style(base).selected_style(open);
                let mut rt = mount(0x61_06, mb);

                // Closed: RED base, never BLUE.
                let closed = fill_colors(&paint_frame(&mut rt));
                assert!(
                    !closed.contains(&BLUE),
                    "harness — no open overlay while the menu is closed. \
                     Fills: {closed:?}"
                );

                // Open the menu (primary click on the trigger) + settle.
                let p = trigger_center();
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "harness — the click must open the dropdown."
                );

                let up = fill_colors(&paint_frame(&mut rt));
                assert!(
                    up.contains(&BLUE),
                    "G15 — while the dropdown is up, an `.selected_style(\
                     background=BLUE)` trigger must fill BLUE (the open-state \
                     slot, the latched analog, layered by `paint_styled_chrome` \
                     on `is_open`). Fills while open: {up:?} (AP#18: dropping \
                     the open overlay re-REDs)."
                );
            });
        });
    });
}
