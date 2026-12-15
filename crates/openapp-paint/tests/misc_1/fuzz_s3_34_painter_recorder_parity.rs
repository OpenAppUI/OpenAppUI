//! §3.4 Painter trait — recorder/real PARITY over random op sequences
//! (STAGE-2 robustness, proptest).
//!
//! ## What this asserts
//!
//! The plan's "SkiaPainter-vs-recorder parity over random ops" target,
//! realized as three complementary parity properties:
//!
//! 1. **Determinism parity** — two independently-constructed
//!    `SkiaPainter`s driven by the SAME random op program produce
//!    BYTE-EQUAL pixels. This is the SA29-shape regression target
//!    generalized from the fixed `canonical_draw_sequence` (in
//!    `seam_painter_parity`) to *random* programs.
//! 2. **Structural acceptance parity** — the SAME random op program runs
//!    through BOTH a `MockPainter` (recorder) and a `SkiaPainter` (real)
//!    via `&mut dyn Painter` without panic, and the recorder's call
//!    count equals the number of recordable ops issued. Pins that every
//!    trait method dispatches uniformly through the object-safe surface.
//! 3. **skia_scope divergence parity** — the recorder (non-Skia) returns
//!    `None` from `skia_scope`; the real painter returns `Some`. Pins
//!    the documented default-vs-override divergence
//!    (`src/painter.rs:234-236`).
//!
//! All tests GREEN by design.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter, MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter, SkiaPainter};
use proptest::prelude::*;
use skia_safe::{surfaces, ImageInfo};

const W: u32 = 40;
const H: u32 = 40;

fn make_skia() -> SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((W as i32, H as i32), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface");
    build_test_painter(surface)
}

/// A recordable painter op. Every variant maps to a `&mut dyn Painter`
/// call so both the recorder and the real painter can execute it.
#[derive(Clone, Debug)]
enum Op {
    Save,
    Restore,
    Translate(f32, f32),
    Scale(f32, f32),
    Rotate(f32),
    ClipRect(Rect),
    ClipRrect(Rect, f32),
    FillRect(Rect, Color),
    FillRrect(Rect, f32, Color),
    StrokeRect(Rect, Color),
    StrokeRrect(Rect, f32, Color),
    FillCircle(Point, f32, Color),
    PushLayer(f32),
    PopLayer,
}

fn color() -> impl Strategy<Value = Color> {
    (0u8..=255, 0u8..=255, 0u8..=255, 0u8..=255).prop_map(|(r, g, b, a)| Color::rgba(r, g, b, a))
}

fn rect() -> impl Strategy<Value = Rect> {
    (
        0.0f32..(W as f32),
        0.0f32..(H as f32),
        1.0f32..(W as f32),
        1.0f32..(H as f32),
    )
        .prop_map(|(x, y, w, h)| openapp_geo::space::Rect::new(x, y, w, h))
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        Just(Op::Save),
        (-30.0f32..30.0, -30.0f32..30.0).prop_map(|(a, b)| Op::Translate(a, b)),
        (0.2f32..3.0, 0.2f32..3.0).prop_map(|(a, b)| Op::Scale(a, b)),
        (-3.0f32..3.0).prop_map(Op::Rotate),
        rect().prop_map(Op::ClipRect),
        (rect(), 0.0f32..10.0).prop_map(|(r, rad)| Op::ClipRrect(r, rad)),
        (rect(), color()).prop_map(|(r, c)| Op::FillRect(r, c)),
        (rect(), 0.0f32..10.0, color()).prop_map(|(r, rad, c)| Op::FillRrect(r, rad, c)),
        (rect(), color()).prop_map(|(r, c)| Op::StrokeRect(r, c)),
        (rect(), 0.0f32..10.0, color()).prop_map(|(r, rad, c)| Op::StrokeRrect(r, rad, c)),
        (
            (0.0f32..(W as f32), 0.0f32..(H as f32)).prop_map(|(x, y)| Point::new(x, y)),
            1.0f32..15.0,
            color()
        )
            .prop_map(|(p, rad, c)| Op::FillCircle(p, rad, c)),
        (0.0f32..1.0).prop_map(Op::PushLayer),
    ]
}

/// Run one op against any `&mut dyn Painter`. `save_depth` tracks the
/// caller's notion of outstanding save-shaped ops so we never emit an
/// unbalanced `Restore`/`PopLayer` against an empty stack (which would
/// underflow the real canvas).
fn run(p: &mut dyn Painter, op: &Op) {
    match op {
        Op::Save => p.save(),
        Op::Restore => p.restore(),
        Op::Translate(a, b) => p.translate(*a, *b),
        Op::Scale(a, b) => p.scale(*a, *b),
        Op::Rotate(r) => p.rotate(*r),
        Op::ClipRect(r) => p.clip_rect(*r),
        Op::ClipRrect(r, rad) => p.clip_rrect(*r, *rad),
        Op::FillRect(r, c) => p.fill_rect(*r, &Paint::Solid(*c)),
        Op::FillRrect(r, rad, c) => p.fill_rrect(*r, *rad, &Paint::Solid(*c)),
        Op::StrokeRect(r, c) => {
            p.stroke_rect(*r, &Paint::Solid(*c), &openapp_paint::Stroke::default())
        }
        Op::StrokeRrect(r, rad, c) => p.stroke_rrect(
            *r,
            *rad,
            &Paint::Solid(*c),
            &openapp_paint::Stroke::default(),
        ),
        Op::FillCircle(pt, rad, c) => p.fill_circle(*pt, *rad, &Paint::Solid(*c)),
        Op::PushLayer(a) => p.push_layer(*a),
        Op::PopLayer => p.pop_layer(),
    }
}

/// Wrap a raw op vec into a BALANCED program: emit each op, but only
/// emit a paired closer for the save-shaped opens, in LIFO order, at the
/// end. Returns the program with proper closers appended so the canvas
/// stack never underflows.
fn balanced(raw: &[Op]) -> Vec<Op> {
    let mut prog = Vec::new();
    let mut open: Vec<Op> = Vec::new(); // closers to emit, LIFO
    for op in raw {
        match op {
            Op::Save => {
                prog.push(Op::Save);
                open.push(Op::Restore);
            }
            Op::PushLayer(a) => {
                prog.push(Op::PushLayer(*a));
                open.push(Op::PopLayer);
            }
            // Never inject raw Restore/PopLayer from the strategy — they
            // are not generated. All other ops pass through.
            other => prog.push(other.clone()),
        }
    }
    while let Some(closer) = open.pop() {
        prog.push(closer);
    }
    prog
}

fn read_pixels(surface: &mut skia_safe::Surface) -> Vec<u32> {
    let snap = surface.image_snapshot();
    let info = ImageInfo::new_n32_premul((snap.width(), snap.height()), None);
    let mut buf = vec![0u8; (snap.width() * snap.height() * 4) as usize];
    let ok = snap.read_pixels(
        &info,
        &mut buf,
        (snap.width() * 4) as usize,
        (0, 0),
        skia_safe::image::CachingHint::Disallow,
    );
    assert!(ok, "readback should succeed");
    buf.chunks_exact(4)
        .map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// DETERMINISM PARITY: two independent SkiaPainters driven by the
    /// same balanced random program produce byte-equal pixels. A
    /// non-deterministic input acquired anywhere in the trait dispatch
    /// would surface as a pixel mismatch.
    #[test]
    fn fuzz_two_skia_painters_same_program_byte_equal(
        raw in prop::collection::vec(op_strategy(), 0..18)
    ) {
        let prog = balanced(&raw);

        let mut a = make_skia();
        for op in &prog { run(&mut a as &mut dyn Painter, op); }
        let mut sa = drain_test_painter(a).expect("surface a");
        let pa = read_pixels(&mut sa);

        let mut b = make_skia();
        for op in &prog { run(&mut b as &mut dyn Painter, op); }
        let mut sb = drain_test_painter(b).expect("surface b");
        let pb = read_pixels(&mut sb);

        prop_assert_eq!(pa.len(), pb.len(), "surface dims must agree");
        let mism = pa.iter().zip(pb.iter()).filter(|(x, y)| x != y).count();
        prop_assert_eq!(mism, 0, "two SkiaPainters on the same program must be byte-equal");
    }

    /// STRUCTURAL ACCEPTANCE PARITY: the SAME balanced program runs
    /// through a recorder (MockPainter) and a real (SkiaPainter) without
    /// panic, and the recorder logs exactly one call per op. Pins
    /// uniform object-safe dispatch across the whole trait surface.
    #[test]
    fn fuzz_recorder_and_real_accept_same_program(
        raw in prop::collection::vec(op_strategy(), 0..18)
    ) {
        let prog = balanced(&raw);

        // Recorder: MockPainter panics on enter_save (crate-private
        // SaveScope), but the program here only uses save()/restore()/
        // push_layer/pop_layer + draws — never enter_save — so it is
        // recordable. Every op pushes exactly one PaintCall.
        let mut mock = MockPainter::new();
        for op in &prog { run(&mut mock as &mut dyn Painter, op); }
        prop_assert_eq!(
            mock.call_count(), prog.len(),
            "recorder logs exactly one call per dispatched op"
        );

        // Real: same program, must not panic and yields a valid surface.
        let mut real = make_skia();
        for op in &prog { run(&mut real as &mut dyn Painter, op); }
        let surface = drain_test_painter(real);
        prop_assert!(surface.is_some(), "real painter survives the program");
    }
}

/// skia_scope DIVERGENCE PARITY: the recorder (non-Skia default) returns
/// `None`; the real Skia painter returns `Some`. Pins the documented
/// default-vs-override split at `src/painter.rs:234-236`.
#[test]
fn fuzz_owned_native_geometry_recorder_none_real_some() {
    let mut mock = MockPainter::new();
    assert!(
        (&mut mock as &mut dyn Painter)
            .native_geometry_for_test()
            .is_none(),
        "non-Skia recorder must return None from skia_scope (default impl)"
    );

    let mut real = make_skia();
    assert!(
        real.native_geometry_for_test().is_some(),
        "SkiaPainter must return Some from skia_scope (override)"
    );
}

/// Outcome-trace counter divergence: the recorder inherits the default
/// `glyph_count_since_frame_start` / `fill_pixel_count_since_frame_start`
/// (always 0); the real painter accumulates fill-pixels after a fill.
/// Pins `src/painter.rs:250-267` defaults vs the Skia override.
#[test]
fn fuzz_counter_divergence_recorder_zero_real_accumulates() {
    let mut mock = MockPainter::new();
    mock.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
        &Paint::Solid(Color::rgb(1, 2, 3)),
    );
    assert_eq!(
        mock.fill_pixel_count_since_frame_start(),
        0,
        "recorder inherits the default 0 fill-pixel counter"
    );
    assert_eq!(mock.glyph_count_since_frame_start(), 0);

    let mut real = make_skia();
    real.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
        &Paint::Solid(Color::rgb(1, 2, 3)),
    );
    assert!(
        real.fill_pixel_count_since_frame_start() > 0,
        "SkiaPainter accumulates fill-pixel count (override)"
    );
}

/// Recorder differentiates fill ops it cares about (FillRect/FillRrect/
/// StrokeRrect/DrawShadow) from the rest (Other). A program of mixed
/// fills records the right variant shapes — pins the recorder's
/// structural fidelity for the seam-test consumers.
#[test]
fn fuzz_recorder_differentiates_fill_variants() {
    let mut mock = MockPainter::new();
    let red = Paint::Solid(Color::rgb(0xFF, 0, 0));
    mock.fill_rect(openapp_geo::space::Rect::new(0.0, 0.0, 4.0, 4.0), &red);
    mock.fill_rrect(openapp_geo::space::Rect::new(0.0, 0.0, 4.0, 4.0), 2.0, &red);
    mock.stroke_rrect(
        openapp_geo::space::Rect::new(0.0, 0.0, 4.0, 4.0),
        2.0,
        &red,
        &openapp_paint::Stroke::default(),
    );
    mock.translate(1.0, 1.0); // -> Other

    let fill_rects = mock
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRect { .. }))
        .count();
    let fill_rrects = mock
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
        .count();
    let stroke_rrects = mock
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::StrokeRrect { .. }))
        .count();
    let others = mock
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::Other))
        .count();
    assert_eq!(
        (fill_rects, fill_rrects, stroke_rrects, others),
        (1, 1, 1, 1)
    );
}
