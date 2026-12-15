//! **C1 (runtime-effect fill) — a recording backend captures the effect op
//! verbatim (headless assertion surface).**
//!
//! The card requires that mock/stub backends RECORD the `fill_rect_effect` call
//! so headless tests can assert a runtime EFFECT — not a plain fill — was
//! issued. This drives the canonical `test_support::MockPainter` through
//! `&mut dyn Painter` and asserts its additive `effect_calls` side-channel
//! captured the rect + the full `EffectParams` (SkSL source, uniforms,
//! fallback) UNALTERED.
//!
//! **Band-aid immunity.** If `MockPainter::fill_rect_effect` were removed, the
//! trait's fallback-fill DEFAULT would run instead — recording a plain
//! `PaintCall::FillRect` and leaving `effect_calls` EMPTY — so `effect_calls`
//! being non-empty with the exact SkSL + uniforms proves the override captured
//! the op's identity, which a `FillRect` proxy could never express.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, EffectParams, Painter};

const SKSL: &str = "uniform float t; half4 main(float2 c) { return half4(t); }";

#[test]
fn mock_records_effect_call_verbatim() {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 12.0),
        size: Size {
            width: 40.0,
            height: 30.0,
        },
    };
    let params = EffectParams::new(SKSL, vec![0.75], Color::rgba(0x11, 0x22, 0x33, 0xFF));

    let mut mock = MockPainter::new();
    {
        let p: &mut dyn Painter = &mut mock;
        p.fill_rect_effect(rect, &params);
    }

    // Exactly one recorded effect op, captured verbatim.
    assert_eq!(
        mock.effect_calls().len(),
        1,
        "the effect op must be recorded once"
    );
    let rec = &mock.effect_calls()[0];
    assert_eq!(rec.rect, rect, "recorded rect must match the call");
    assert_eq!(rec.params.sksl, SKSL, "recorded SkSL source must match");
    assert_eq!(
        rec.params.uniforms,
        vec![0.75],
        "recorded uniforms must match"
    );
    assert_eq!(
        rec.params.fallback,
        Color::rgba(0x11, 0x22, 0x33, 0xFF),
        "recorded fallback color must match"
    );
    // The whole EffectParams round-trips by value equality.
    assert_eq!(rec.params, params);
}

#[test]
fn effect_op_appears_in_ordered_call_stream() {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 10.0,
            height: 10.0,
        },
    };
    let params = EffectParams::new(SKSL, vec![1.0], Color::rgba(0, 0, 0, 0xFF));

    let mut mock = MockPainter::new();
    let before = mock.call_count();
    {
        let p: &mut dyn Painter = &mut mock;
        p.fill_rect_effect(rect, &params);
    }
    // The op leaves a marker in the ordered `calls` stream (so order + count
    // reflect it) without perturbing existing PaintCall assertions.
    assert_eq!(
        mock.call_count(),
        before + 1,
        "the effect op must leave one marker in the ordered call stream"
    );
}
