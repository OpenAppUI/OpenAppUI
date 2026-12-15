//! **Flat-toolbar styling witnesses — `Combobox`/`FontPicker` adopt the shared
//! [`Styleable`] surface (`combobox.rs` / `font_picker.rs`).**
//!
//! The Docs-style toolbar gap: `FontPicker` (a thin `Combobox<String>` wrapper)
//! had ZERO styling surface, and the wrapped `Combobox` painted a hardcoded
//! bordered input chrome (`ctx.app_theme().surface` fill + focus-ring/border stroke)
//! with no opt-out — so a font trigger could never render flat on a colored
//! host band. This file pins the `with_theme`-C3 adoption (the `MenuButton`
//! G15 precedent verbatim):
//!
//! 1. **Styled base:** `.style(bg=RED)` on a `Combobox` fills the input RED —
//!    NOT the `ctx.app_theme().surface` pill (AP#18: reverting the styled-chrome arm
//!    re-REDs).
//! 2. **Chrome opt-out:** the styled input no longer fills `theme.surface`
//!    (the `StyleSlots::any_explicit` gate — the G8/G15 styled-paint contract).
//! 3. **Default unchanged:** a slot-untouched `Combobox` still fills
//!    `theme.surface` (the built-in chrome fast path, byte-identical — no
//!    regression) and never paints the witness color.
//! 4. **Disabled dims:** `.style(..).disabled(true)` brackets the input in a
//!    `PushLayer` at the theme's disabled dim (the stock disabled slot,
//!    applied LAST per ARCH §8.4).
//! 5. **No pointer rungs (card `w3-33`):** the trigger IS an editable text
//!    field, so like the rest of the text family a combobox refuses a
//!    `hover_style` / `active_style` at the builder, and hovering a flat
//!    combobox leaves its fills exactly as at rest.
//! 6. **FontPicker delegation:** `.style(bg=RED)` on a `FontPicker` reaches the
//!    inner combobox's paint (the wrapper implements [`Styleable`] by
//!    delegating to the inner slots — one carrier, no copy).
//! 7. **Builder-order config preservation:** `.style(..).accessibility_label(..)`
//!    AND `.accessibility_label(..).style(..)` both keep the style slot (paints
//!    RED), the live-enumeration options snapshot, and the a11y role — pinning
//!    the old rebuilds-the-inner-combobox config-drop bug class dead (the
//!    historical offender, `on_change`, is deleted under owner ruling #1; the
//!    remaining consuming builders must never regress into it).
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(behav_flatstyle_combobox_fontpicker)'
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{Style, Styleable};
use openapp_widget::Runtime;
use openapp_widgets::{combobox, font_picker, Combobox};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The input control height (`combobox.rs` `INPUT_HEIGHT`).
const INPUT_HEIGHT: f32 = 28.0;

/// Distinctive, theme-collision-free witness colors.
const RED: Color = Color::rgba(0xE0, 0x00, 0x00, 0xFF);
const GREEN: Color = Color::rgba(0x00, 0xE0, 0x00, 0xFF);

/// Prime the process-global accessibility-prefs signal (the
/// `behav_g15_menu_button_style` idiom) so any paint body reading it has a
/// live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// An input-shaped paint box (the combobox layout clamp floor × control
/// height).
fn input_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 160.0,
            height: INPUT_HEIGHT,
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

/// The app theme's `surface` role (the built-in input chrome's fill) —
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

/// A minimal string combobox over a fresh text signal.
fn fixture_combobox() -> Combobox<String> {
    combobox::<String>(Signal::new(String::new()))
        .options(Signal::new(vec![String::from("Arial")]))
        .option_label(|s: &String| s.clone())
}

// ── 1 + 2 — styled base fills the custom background, drops the surface fill ──

#[test]
fn flat_styled_combobox_fills_custom_background_not_surface() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let cb = fixture_combobox().style(flat_base());
                let mock = paint_into_mock(&cb, input_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&RED),
                    "flat-style — a `.style(background=RED)` combobox must fill \
                     its custom background. Recorded fills: {fills:?} (AP#18: \
                     reverting the styled-chrome arm to the surface fill \
                     re-REDs)."
                );
                assert!(
                    !fills.contains(&surface_color()),
                    "flat-style — a styled combobox opts OUT of the built-in \
                     surface chrome: the `ctx.app_theme().surface` fill must be GONE \
                     (replaced by the resolved `Style` background). Recorded \
                     fills: {fills:?}."
                );
            });
        });
    });
}

// ── 3 — the default (un-styled) combobox is unchanged (control) ─────────────

#[test]
fn default_combobox_keeps_surface_chrome() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let cb = fixture_combobox();
                let mock = paint_into_mock(&cb, input_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&surface_color()),
                    "no-regression — an un-styled combobox must still fill the \
                     `theme.surface` input chrome (the built-in fast path, \
                     byte-identical). Recorded fills: {fills:?}."
                );
                assert!(
                    !fills.contains(&RED),
                    "harness — the default combobox must not paint the witness \
                     color (nothing set it)."
                );
            });
        });
    });
}

// ── 4 — a disabled styled combobox dims the whole input ─────────────────────

#[test]
fn disabled_styled_combobox_brackets_the_disabled_opacity_layer() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let cb = fixture_combobox().style(flat_base()).disabled(true);
                let mock = paint_into_mock(&cb, input_bounds());
                // Card `w3-03`: the dim is the theme's disabled token.
                let dim = openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light());
                let pushed = mock.calls.iter().any(|c| {
                    matches!(c, PaintCall::PushLayer { opacity } if (*opacity - dim).abs() < 1e-3)
                });
                assert!(
                    pushed,
                    "flat-style — a `.style(..).disabled(true)` combobox must \
                     bracket its paint in ONE group layer at the theme's disabled \
                     dim ({dim}; applied last per ARCH §8.4). Calls: {:?}",
                    mock.calls
                );
            });
        });
    });
}

// ── Runtime harness for the hover pseudo-state arm ───────────────────────────

fn mount_combobox(rt_seed: u64, cb: Combobox<String>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY: build the tree under the
    // runtime's ambient build scope (ADR §3.1), then insert.
    let root = runtime.scope_run(|| openapp_widgets::column().child(cb));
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

/// A point inside the laid-out input field (root at the origin; the combobox
/// layout floor is 120px wide × `INPUT_HEIGHT`).
fn input_center() -> Point {
    openapp_geo::space::Point::new(60.0, INPUT_HEIGHT / 2.0)
}

// ── 5 — the text family has no pointer rungs (card `w3-33`) ─────────────────

#[test]
fn a_combobox_refuses_pointer_rungs_and_hover_leaves_it_flat() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                use openapp_style::StyleTarget;
                let probe = fixture_combobox();
                assert!(
                    !probe.supports(StyleTarget::Hover) && !probe.supports(StyleTarget::Active),
                    "the trigger IS a text field: it refuses `hover_style` / `active_style` \
                     at the builder, like NumberField"
                );
                let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _ = fixture_combobox().hover_style(Style::default().with_background(GREEN));
                }));
                assert!(
                    refused.is_err(),
                    "a hover declaration is refused, never stored"
                );

                let mut rt = mount_combobox(0x0F_51, fixture_combobox().style(flat_base()));
                let _ = paint_frame(&mut rt);
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: input_center(),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                // The hovered leaf (the trigger's field) repaints, the box under
                // it with it: the box fill stays the flat RED base, no wash.
                let hot = fill_colors(&paint_frame(&mut rt));
                assert!(
                    hot.iter().all(|c| *c == RED),
                    "hovering a flat combobox leaves its box at the RED base (the text \
                     family's box has no pointer rung); fills after hover: {hot:?}"
                );
            });
        });
    });
}

// ── 6 — FontPicker delegates its Styleable slots to the inner combobox ──────

#[test]
fn styled_font_picker_delegates_flat_chrome_to_inner_combobox() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fp = font_picker(Signal::new(String::new())).style(flat_base());
                let mock = openapp_widgets_testkit::strip_fixture::MountedStrip::new(fp)
                    .paint(input_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&RED),
                    "flat-style — `.style(background=RED)` on a FontPicker must \
                     reach the INNER combobox's trigger paint (the wrapper \
                     delegates its `Styleable` slots — one carrier, no copy). \
                     Recorded fills: {fills:?}."
                );
                assert!(
                    !fills.contains(&surface_color()),
                    "flat-style — the styled FontPicker trigger opts out of the \
                     built-in surface chrome. Recorded fills: {fills:?}."
                );
            });
        });
    });
}

// ── 7 — builder-order config preservation (the config-drop bug class) ───────

/// `.style(..)` BEFORE another consuming builder: the historical hazard — the
/// old (now deleted) `on_change` REBUILT the inner combobox from scratch and
/// silently dropped any configuration its hand-copied builder chain forgot.
/// The style slot, the live-enumeration options snapshot, and the a11y role
/// must all survive the next consuming builder in the chain.
#[test]
fn style_then_builder_preserves_slot_and_options() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fp = font_picker(Signal::new(String::new()))
                    .style(flat_base())
                    .accessibility_label("Font family");
                assert_eq!(
                    fp.options_signal().peek(),
                    openapp_text::available_font_families(),
                    "config-preservation — `.style(..).accessibility_label(..)` \
                     must keep the live-enumeration options snapshot."
                );
                let node = openapp_widget::Widget::accessibility(&fp)
                    .expect("FontPicker must still publish an AccessibilityNode");
                assert_eq!(
                    node.role,
                    openapp_a11y::AxRole::ComboBox,
                    "config-preservation — the a11y role must survive the chain."
                );
                let mock = openapp_widgets_testkit::strip_fixture::MountedStrip::new(fp)
                    .paint(input_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&RED) && !fills.contains(&surface_color()),
                    "config-preservation — the style slot set BEFORE \
                     `.accessibility_label(..)` must survive it (paints RED, no \
                     surface chrome). Recorded fills: {fills:?}."
                );
            });
        });
    });
}

/// The other consuming builder BEFORE `.style(..)` — the reverse order must
/// be equivalent (builder order can never drop config).
#[test]
fn builder_then_style_preserves_slot_and_options() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fp = font_picker(Signal::new(String::new()))
                    .accessibility_label("Font family")
                    .style(flat_base());
                assert_eq!(
                    fp.options_signal().peek(),
                    openapp_text::available_font_families(),
                    "config-preservation — `.accessibility_label(..).style(..)` \
                     must keep the live-enumeration options snapshot."
                );
                let mock = openapp_widgets_testkit::strip_fixture::MountedStrip::new(fp)
                    .paint(input_bounds());
                let fills = fill_colors(&mock);
                assert!(
                    fills.contains(&RED) && !fills.contains(&surface_color()),
                    "config-preservation — the style slot set AFTER \
                     `.accessibility_label(..)` must stick (paints RED, no \
                     surface chrome). Recorded fills: {fills:?}."
                );
            });
        });
    });
}
