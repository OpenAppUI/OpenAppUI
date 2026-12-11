//! **The Dropdown trigger's style slots reach the paint** (the closed trigger
//! is the widget's PRIMARY surface, styled through `Styled` / `Styleable` over
//! `defaults::trigger_slots`).
//!
//! These witnesses pin, via a `MockPainter`:
//!
//! * **background** — `.background(..)` moves the trigger fill color.
//! * **corner_radius** — `.corner_radius(..)` moves the fill radius.
//! * **font_size** — `.font_size(..)` grows the drawn label paragraph.
//! * **identity** — a declaration the trigger does not paint (`.cursor(..)`)
//!   leaves the op stream byte-identical.
//! * **reactive** — a `Signal<Paint>` bound as the background flows into the
//!   next paint's fill (a live `get()`, not a build-time snapshot).
//!
//! AP#18: resolving the trigger over the pack alone (ignoring the slots)
//! collapses background/corner_radius/font_size/reactive to RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, PaintCall};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_widget::Styled;
use openapp_widgets::Dropdown;

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 160.0,
        height: 28.0,
    },
};

const RED: Color = Color::rgba(0xFF, 0x00, 0x00, 0xFF);
const GREEN: Color = Color::rgba(0x00, 0xC0, 0x00, 0xFF);

fn dropdown() -> Dropdown<u8> {
    Dropdown::new(Signal::new(0u8))
        .option(0u8, "Alpha")
        .option(1u8, "Beta")
}

/// The trigger fill = the first `FillRrect` (drawn before the border + label).
fn trigger_fill(mock: &MockPainter) -> (f32, Color) {
    mock.calls
        .iter()
        .find_map(|c| match c {
            PaintCall::FillRrect { radius, paint, .. } => {
                paint_solid_color(paint).map(|col| (*radius, col))
            }
            _ => None,
        })
        .expect("the trigger must paint a rounded fill")
}

/// The label paragraph's intrinsic height = the first `DrawParagraph`.
fn label_height(mock: &MockPainter) -> f32 {
    mock.calls
        .iter()
        .find_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.height),
            _ => None,
        })
        .expect("the trigger must draw a label paragraph")
}

#[test]
fn background_override_moves_the_trigger_fill() {
    on_main(|| {
        let base = paint_into_mock(&dropdown(), BOUNDS);
        let styled = paint_into_mock(&dropdown().background(Paint::Solid(RED)), BOUNDS);
        assert_ne!(trigger_fill(&base).1, trigger_fill(&styled).1);
        assert_eq!(trigger_fill(&styled).1, RED);
    });
}

#[test]
fn corner_radius_override_moves_the_fill_radius() {
    on_main(|| {
        let base = paint_into_mock(&dropdown(), BOUNDS);
        let styled = paint_into_mock(&dropdown().corner_radius(12.0), BOUNDS);
        assert_eq!(
            trigger_fill(&base).0,
            4.0,
            "the default trigger radius is 4px"
        );
        assert_eq!(
            trigger_fill(&styled).0,
            12.0,
            "corner_radius override must win"
        );
    });
}

/// The label size: a declared `.font_size(..)` must actually grow the drawn text.
#[test]
fn font_size_override_grows_the_label() {
    on_main(|| {
        let base = paint_into_mock(&dropdown(), BOUNDS);
        let styled = paint_into_mock(&dropdown().font_size(30.0), BOUNDS);
        assert!(
            label_height(&styled) > label_height(&base) + 1.0,
            "font_size override must grow the label paragraph (base {}, styled {})",
            label_height(&base),
            label_height(&styled),
        );
    });
}

#[test]
fn identity_override_equals_default() {
    on_main(|| {
        let base = paint_into_mock(&dropdown(), BOUNDS);
        let identity = paint_into_mock(
            &dropdown().cursor(openapp_platform::CursorIcon::Pointer),
            BOUNDS,
        );
        assert_eq!(
            format!("{:?}", base.calls),
            format!("{:?}", identity.calls),
            "a declaration the trigger does not paint must leave a byte-identical op stream",
        );
    });
}

#[test]
fn background_is_a_live_signal_read() {
    on_main(|| {
        let sig: Signal<Paint> = Signal::new(Paint::Solid(RED));
        let dd = dropdown().background(sig.clone());
        let before = trigger_fill(&paint_into_mock(&dd, BOUNDS)).1;
        sig.set(Paint::Solid(GREEN));
        let after = trigger_fill(&paint_into_mock(&dd, BOUNDS)).1;
        assert_ne!(
            before, after,
            "changing the bound background signal must repaint the fill"
        );
        assert_eq!(after, GREEN);
    });
}
