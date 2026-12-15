//! Phase 4.13 COVERAGE PROBE — Divider custom `color(c)` paints the line
//! in the configured color (not the 50% gray default).
//!
//! POSITIVE-PATH / CORRECTNESS focus. The `Divider::color` builder
//! (`crates/openapp-widgets/src/divider.rs:100`) threads into
//! `Divider::paint` (~:211 `ctx.painter.fill_rect(line,
//! &Paint::Solid(self.color))`). A grep across every test under
//! `crates/openapp-widgets/tests/` and `tests/` shows NO test ever
//! passes a custom `.color()` to a Divider:
//!
//! - `spacer_divider.rs` asserts the divider `FillRect` *geometry*
//!   (width/height/origin) but never inspects the recorded `Paint`.
//! - `seam_p3_7_c5_divider_paints_default_color_pixel_pin.rs` raster-
//!   samples the DEFAULT color only (no `.color()` call).
//! - `color_for_test()` exists on `Divider` but is unused by any test.
//!
//! This probe closes the custom-color cell: it drives `paint` with an
//! explicit non-default color and inspects the actual `Paint::Solid`
//! argument captured by the `MockPainter`.
//!
//! MEANINGFUL (band-aid-immune) ASSERTIONS:
//!
//! 1. A divider built with `.color(rgb 0xCC,0x00,0x00)` paints a
//!    `FillRect` whose `Paint::Solid` color equals exactly that color.
//! 2. That painted color is DISTINCT from `default_rule()`
//!    (the 50% gray default). If `color()` were a no-op (or `paint`
//!    ignored `self.color`), the line would paint the default gray and
//!    BOTH this distinctness check and the exact-match check above flip
//!    RED — neither assertion is vacuous.
//! 3. Cross-check the default path: a divider with NO `.color()` call
//!    paints `default_rule()`. This pins that the custom color
//!    above is genuinely a deviation from the default (not the default
//!    happening to equal our test color).
//!
//! GREEN if the builder color threads to paint as documented; a FAILURE
//! surfaces a NEW bug (kept honest — not fixed, not weakened, no
//! `#[ignore]`).
//!
//! **hairline-parts (re-pointed, contract unchanged).** The informal
//! `Divider::color` builder is gone: the color is the `color` field of the
//! `rule_style(HairlineStyle)` part, and the default is no longer the
//! `DIVIDER_DEFAULT` grey but THE derived rule color
//! `openapp_style::defaults::rule(theme)` of the stock light theme the bare
//! `PaintCtx` carries. Same three assertions, same shape.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::paint_solid_color;
use openapp_paint::{Color, Paint};
use openapp_style::Theme;
use openapp_widget::HairlineStyle;
use openapp_widgets::{divider_horizontal, divider_vertical};

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock, MockPainter, PaintCall};

const SURFACE: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 40.0,
    },
};

/// A deliberately non-default, unambiguous red. Distinct from the default
/// rule ink ([`default_rule`]) on every channel.
const CUSTOM: Color = Color::rgb(0xCC, 0x00, 0x00);

/// The stock Divider ink under the bare `PaintCtx`'s light theme.
fn default_rule() -> Color {
    openapp_style::defaults::rule(&Theme::light())
}

/// Extract the `Paint` of the single recorded `FillRect`. Divider's
/// `paint` emits exactly one `fill_rect`; fail loudly if the shape
/// changed so the probe never silently passes on a missing call.
fn sole_fill_paint(painter: &MockPainter) -> Paint {
    let mut found: Option<Paint> = None;
    for c in &painter.calls {
        if let PaintCall::FillRect { paint, .. } = c {
            assert!(
                found.is_none(),
                "Divider::paint emitted more than one FillRect; calls = {:?}",
                painter.calls
            );
            found = Some(paint.clone());
        }
    }
    found.unwrap_or_else(|| {
        panic!(
            "expected exactly one FillRect from Divider::paint; calls = {:?}",
            painter.calls
        )
    })
}

/// Horizontal divider with an explicit custom color paints that color —
/// not the 50% gray default.
#[test]
fn horizontal_custom_color_threads_to_fill_paint() {
    // Sanity: the test color must actually differ from the default, else
    // the distinctness check below would be trivially satisfiable.
    assert_ne!(
        CUSTOM,
        default_rule(),
        "test setup invariant: CUSTOM must differ from the default rule ink"
    );

    let painter = on_main(move || {
        let d = divider_horizontal().rule_style(HairlineStyle::new().color(CUSTOM));
        paint_into_mock(&d, SURFACE)
    });

    let paint = sole_fill_paint(&painter);
    let painted = paint_solid_color(&paint)
        .unwrap_or_else(|| panic!("Divider::paint must use Paint::Solid; got {paint:?}"));

    // (1) exact match to the configured color.
    assert_eq!(
        painted,
        CUSTOM,
        "Divider painted color {:#010x} != configured {:#010x}; the \
         .color() builder did not thread into Paint::Solid(self.color)",
        painted.to_rgba_u32(),
        CUSTOM.to_rgba_u32()
    );
    // (2) distinct from the default gray — a no-op .color() would land
    //     on the default and fail here.
    assert_ne!(
        painted,
        default_rule(),
        "Divider painted the default gray {:#010x} despite an explicit \
         .color({:#010x}); the custom color was ignored",
        default_rule().to_rgba_u32(),
        CUSTOM.to_rgba_u32()
    );
}

/// Vertical-orientation parity: the custom color threads identically
/// regardless of orientation.
#[test]
fn vertical_custom_color_threads_to_fill_paint() {
    const V_SURFACE: Rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 40.0,
            height: 200.0,
        },
    };
    let custom = Color::rgba(0x10, 0x80, 0xF0, 0xC0);
    assert_ne!(custom, default_rule());

    let painter = on_main(move || {
        let d = divider_vertical().rule_style(HairlineStyle::new().color(custom));
        paint_into_mock(&d, V_SURFACE)
    });

    let paint = sole_fill_paint(&painter);
    let painted =
        paint_solid_color(&paint).unwrap_or_else(|| panic!("expected Paint::Solid; got {paint:?}"));

    assert_eq!(
        painted,
        custom,
        "vertical Divider painted color {:#010x} != configured {:#010x}",
        painted.to_rgba_u32(),
        custom.to_rgba_u32()
    );
    assert_ne!(painted, default_rule());
}

/// Cross-check the DEFAULT path: with NO part `color` the divider
/// paints exactly the default rule ink (`defaults::rule`). This pins that the custom
/// color in the tests above is a genuine deviation from the default —
/// the distinctness checks there are anchored against this baseline.
#[test]
fn default_color_path_paints_the_default_rule_ink() {
    let painter = on_main(|| {
        let d = divider_horizontal();
        paint_into_mock(&d, SURFACE)
    });

    let paint = sole_fill_paint(&painter);
    let painted =
        paint_solid_color(&paint).unwrap_or_else(|| panic!("expected Paint::Solid; got {paint:?}"));

    assert_eq!(
        painted,
        default_rule(),
        "default Divider painted {:#010x} != defaults::rule(light) \
         {:#010x}",
        painted.to_rgba_u32(),
        default_rule().to_rgba_u32()
    );
    // And it must NOT match the custom color used above — confirms the
    // two paths are observably different.
    assert_ne!(painted, CUSTOM);
}
