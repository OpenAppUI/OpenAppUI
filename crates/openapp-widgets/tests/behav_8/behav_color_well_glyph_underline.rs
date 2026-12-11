//! **`ColorWell` glyph/icon + color-underline presentation witnesses
//! (`color_picker.rs`).**
//!
//! The Docs-toolbar gap: `ColorWell` could ONLY paint a literal swatch
//! rectangle (a `fill_rrect` of the current color + a border stroke) — the
//! Google-Docs text-color affordance (an "A" glyph over a thin bar filled
//! with the live color) and the highlight affordance (a pen icon over the
//! same bar) were unrepresentable. This file pins the presentation variant:
//!
//! 1. **Glyph mode paints glyph + live-color underline, flat:** `.glyph("A")`
//!    records a `DrawParagraph` (the glyph ink) AND a `FillRect` whose solid
//!    paint is EXACTLY the bound signal's color (the underline bar), and NO
//!    `FillRrect` at all (the swatch fill/border chrome is GONE — flat).
//! 2. **Reactivity:** `color.set(new)` → the next paint's underline `FillRect`
//!    carries the new color (the subscribing `color.get()` read).
//! 3. **Interaction parity:** in glyph mode a primary click inside the trigger
//!    still opens the ColorPicker-hosting `Popup` through the LIVE runtime popup
//!    stack (`popup_stack_depth` + downcast — the G9 oracle, untouched).
//! 4. **a11y parity:** glyph mode still publishes `AxRole::ColorWell` with the
//!    `#RRGGBB` hex value.
//! 5. **Default swatch regression pin:** an un-configured well still paints
//!    the swatch `FillRrect` and NO underline `FillRect` / glyph paragraph
//!    (byte-parity with the shipped G9 look).
//! 6. **Icon mode:** `.icon(resource)` paints the underline bar in the live
//!    color with NO swatch chrome (the icon blit itself records as an
//!    untyped call at this mock granularity; the bar + chrome-absence are the
//!    typed oracles).
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(behav_color_well_glyph_underline)'
//! ```

#![forbid(unsafe_code)]

use std::any::Any;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{color_well, ColorPicker, ColorWell};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// A window comfortably hosting the compact trigger AND the ~160×184 panel.
const SURFACE: Size = Size {
    width: 220.0,
    height: 260.0,
};

/// A distinctive bound color (also the a11y hex fixture: `#204080`).
const BOUND: Color = Color::rgba(0x20, 0x40, 0x80, 0xFF);
/// The post-`set` color for the reactivity arm.
const NEXT: Color = Color::rgba(0xE0, 0x10, 0x10, 0xFF);

/// A trigger-shaped paint box (the compact swatch intrinsic).
fn trigger_box() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 40.0,
            height: 24.0,
        },
    }
}

/// Every solid `FillRect` color recorded (the underline-bar channel).
fn rect_fill_colors(mock: &MockPainter) -> Vec<Color> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

/// Whether ANY `FillRrect` was recorded (the swatch fill — the chrome the
/// glyph/icon modes must NOT paint).
fn any_rrect(mock: &MockPainter) -> bool {
    mock.calls
        .iter()
        .any(|c| matches!(c, PaintCall::FillRrect { .. }))
}

/// Whether a non-empty paragraph (the glyph ink) was recorded.
fn any_glyph_paragraph(mock: &MockPainter) -> bool {
    mock.calls.iter().any(|c| {
        matches!(c, PaintCall::DrawParagraph { intrinsic_size, .. }
            if intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0)
    })
}

/// A minimal valid SVG for the icon-mode arm (the `Icon::template` fixture
/// idiom from `behav_g14d_icon_native_accessible_name`).
const PEN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="2" y="2" width="12" height="12" fill="#333333"/></svg>"##;

// ─────────────────────────────────────────────────────────────────────────
// (1) Glyph mode: glyph ink + live-color underline bar, NO swatch chrome.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn glyph_mode_paints_glyph_and_live_color_underline_bar() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let well = color_well(Signal::new(Some(BOUND))).glyph("A");
            let mock = paint_into_mock(&well, trigger_box());
            assert!(
                any_glyph_paragraph(&mock),
                "glyph-underline — `.glyph(\"A\")` must draw the glyph \
                 paragraph (the \"A\" ink). Calls: {:?}",
                mock.calls
            );
            assert!(
                rect_fill_colors(&mock).contains(&BOUND),
                "glyph-underline — the underline bar must be a `FillRect` \
                 filled with EXACTLY the bound signal's color. Recorded \
                 FillRect colors: {:?} (AP#18: reverting the underline arm \
                 re-REDs).",
                rect_fill_colors(&mock)
            );
            assert!(
                !any_rrect(&mock),
                "glyph-underline — glyph mode is FLAT: the swatch \
                 `FillRrect` chrome must be GONE. Calls: {:?}",
                mock.calls
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) Reactivity: a signal write moves the underline color on the next paint.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn underline_bar_tracks_the_bound_color_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Some(BOUND));
            let well = color_well(color.clone()).glyph("A");
            let first = paint_into_mock(&well, trigger_box());
            assert!(
                rect_fill_colors(&first).contains(&BOUND),
                "harness — the first paint bars the initial color."
            );

            color.set(Some(NEXT));
            let second = paint_into_mock(&well, trigger_box());
            let bars = rect_fill_colors(&second);
            assert!(
                bars.contains(&NEXT) && !bars.contains(&BOUND),
                "glyph-underline — after `color.set(..)` the underline must \
                 repaint in the NEW color (the subscribing `color.get()` \
                 read). Recorded FillRect colors: {bars:?}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3) Interaction parity: glyph mode still opens the picker popup on click.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn glyph_mode_click_still_opens_color_picker_popup() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let well = color_well(Signal::new(Some(BOUND))).glyph("A");
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xC2_03).unwrap()));
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(well));
            runtime.set_root(id);
            runtime.layout(SURFACE);
            let mut mock = MockPainter::new();
            runtime.paint(&mut mock as &mut dyn Painter);

            // The cached trigger rect (populated by the paint above).
            let center = {
                let arena_ref = runtime.arena();
                let w = (arena_ref.get(id).expect("root present") as &dyn Any)
                    .downcast_ref::<ColorWell>()
                    .expect("root is a ColorWell");
                let r = w
                    .trigger_bounds_for_test()
                    .expect("trigger_bounds populated after paint");
                openapp_geo::space::Point::new(
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                )
            };

            assert_eq!(runtime.popup_stack_depth(), 0, "harness — closed at rest");
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            // Receive the declarative host open before inspecting the overlay.
            runtime.flush_signals();
            runtime.layout(SURFACE);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "glyph-underline — a primary click on a glyph-mode well must \
                 still mount the picker popup (the G9 open path, untouched by \
                 the presentation variant)."
            );
            let is_picker = {
                let topmost = runtime
                    .popup_stack_topmost_id()
                    .expect("popup mounted")
                    .widget_id();
                // G114 — the popup content is now a composite column (the "No
                // color" row + the HSV panel, plus an optional preset strip), so
                // the hosted `ColorPicker` is a DESCENDANT of the mounted popup,
                // not its first child.
                runtime.descendants(topmost).into_iter().any(|kid| {
                    runtime
                        .arena()
                        .get(kid)
                        .is_some_and(|w| (w as &dyn Any).is::<ColorPicker>())
                })
            };
            assert!(
                is_picker,
                "glyph-underline — the mounted popup must host the ColorPicker \
                 panel (the G9 downcast oracle)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (4) a11y parity: glyph mode keeps AxRole::ColorWell + the hex value.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn glyph_mode_keeps_color_well_role_and_hex_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let well = color_well(Signal::new(Some(BOUND))).glyph("A");
            let node = Widget::accessibility(&well)
                .expect("a glyph-mode ColorWell must still publish an AccessibilityNode");
            assert_eq!(
                node.role,
                openapp_a11y::AxRole::ColorWell,
                "glyph-underline — the presentation variant must not change \
                 the published role."
            );
            assert_eq!(
                node.value.as_deref(),
                Some("#204080"),
                "glyph-underline — the hex value read-out must survive the \
                 presentation variant."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (5) Default swatch regression pin: no `.glyph()` → the shipped G9 look.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn default_presentation_still_paints_the_swatch() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let well = color_well(Signal::new(Some(BOUND)));
            let mock = paint_into_mock(&well, trigger_box());
            let swatch_filled = mock.calls.iter().any(|c| {
                matches!(c, PaintCall::FillRrect { paint: Paint::Solid(color), .. }
                    if *color == BOUND)
            });
            assert!(
                swatch_filled,
                "no-regression — an un-configured well still paints the \
                 bound-color swatch `FillRrect` (the shipped G9 look). \
                 Calls: {:?}",
                mock.calls
            );
            assert!(
                rect_fill_colors(&mock).is_empty() && !any_glyph_paragraph(&mock),
                "no-regression — the default swatch paints NO underline bar \
                 and NO glyph paragraph. Calls: {:?}",
                mock.calls
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (6) Icon mode: live-color underline bar, no swatch chrome.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn icon_mode_paints_live_color_underline_without_swatch_chrome() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let pen = openapp_paint::Icon::template(PEN_SVG).expect("fixture svg parses");
            let well = color_well(Signal::new(Some(BOUND))).icon(pen);
            let mock = paint_into_mock(&well, trigger_box());
            assert!(
                rect_fill_colors(&mock).contains(&BOUND),
                "icon-underline — the underline bar must be a `FillRect` in \
                 the bound color. Recorded FillRect colors: {:?}",
                rect_fill_colors(&mock)
            );
            assert!(
                !any_rrect(&mock),
                "icon-underline — icon mode is FLAT: no swatch `FillRrect` \
                 chrome. Calls: {:?}",
                mock.calls
            );
        });
    });
}
