//! §3.4 Painter trait — layer stack BALANCE + opacity compositing over
//! random push/pop sequences (STAGE-2 robustness).
//!
//! ## What this asserts
//!
//! ARCH §3.4 / §7.4 (`src/painter.rs:215-220`): `push_layer(opacity)`
//! pushes a transparent compositing layer (a `save_layer_alpha_f` under
//! Skia), paired with `pop_layer` (a `restore`). This file pins:
//!
//! 1. **Balance** — N pushes raise the canvas save depth by N; N pops
//!    return it to baseline, over random interleavings. Read through
//!    `__p1_10_1_save_count_for_test` (usize, no foreign leak).
//! 2. **Opacity actually composites** — `push_layer(a)` around an opaque
//!    fill yields a partially-transparent result with alpha proportional
//!    to `a` (not ignored, not clamped to opaque). Behavioral / pixel.
//!
//! Distinct from the save/restore balance file: that uses `save`/
//! `restore` and `enter_save`; this targets the LAYER pair specifically,
//! including the opacity-compositing semantics that a save/restore pair
//! does NOT have.
//!
//! All tests GREEN by design.

#![forbid(unsafe_code)]

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, SkiaPainter};
use proptest::prelude::*;
use skia_safe::{surfaces, ImageInfo};

fn make_painter() -> SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((32, 32), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface");
    build_test_painter(surface)
}

fn depth(p: &mut SkiaPainter<'static>) -> usize {
    p.__p1_10_1_save_count_for_test()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A random sequence of N `push_layer`/`pop_layer` pairs (each pair
    /// possibly nesting more pairs) keeps the save depth balanced and
    /// returns it to baseline. Mutating `pop_layer` to a no-op, or
    /// `push_layer` to skip the save_layer, breaks this.
    #[test]
    fn prop_balanced_layer_pairs_return_to_baseline(
        // A vec of nesting depths: each entry is how many layers to push
        // before popping them all. e.g. [2, 1, 3] = push2 pop2 push1 pop1
        // push3 pop3.
        groups in prop::collection::vec(1usize..5, 0..6),
        opacity in 0.0f32..1.0,
    ) {
        let mut p = make_painter();
        let baseline = depth(&mut p);
        for n in &groups {
            for i in 1..=*n {
                p.push_layer(opacity);
                prop_assert_eq!(
                    depth(&mut p), baseline + i,
                    "push_layer #{} must push exactly one level", i
                );
            }
            for i in (0..*n).rev() {
                p.pop_layer();
                prop_assert_eq!(
                    depth(&mut p), baseline + i,
                    "pop_layer must pop exactly one level"
                );
            }
            prop_assert_eq!(depth(&mut p), baseline, "group balanced");
        }
        prop_assert_eq!(depth(&mut p), baseline, "whole program balanced");
    }

    /// Layers interleave correctly with plain `save`/`restore`: pushing a
    /// layer, then a save, then popping the save and the layer returns to
    /// baseline. (Both map to a Skia save-shaped op, so they must compose
    /// on one unified stack.)
    #[test]
    fn prop_layers_and_saves_share_one_stack(
        program in prop::collection::vec(any::<bool>(), 0..10),
        opacity in 0.0f32..1.0,
    ) {
        let mut p = make_painter();
        let baseline = depth(&mut p);
        // Push: true => layer, false => save. Record the order to unwind.
        for &is_layer in &program {
            if is_layer { p.push_layer(opacity); } else { p.save(); }
        }
        prop_assert_eq!(
            depth(&mut p), baseline + program.len(),
            "every push (layer or save) adds one level"
        );
        // Unwind in LIFO order with the matching pop.
        for &is_layer in program.iter().rev() {
            if is_layer { p.pop_layer(); } else { p.restore(); }
        }
        prop_assert_eq!(
            depth(&mut p), baseline,
            "LIFO unwinding of mixed layer/save stack returns to baseline"
        );
    }
}

/// Read alpha at the surface center after painting an opaque red fill
/// inside a layer of the given opacity. Returns the N32 alpha byte.
fn center_alpha_under_layer(opacity: f32) -> u8 {
    let mut p = make_painter();
    p.push_layer(opacity);
    p.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 32.0, 32.0),
        &Paint::Solid(Color::rgba(0xFF, 0x00, 0x00, 0xFF)),
    );
    p.pop_layer();
    let mut surface = drain_test_painter(p).expect("surface back");
    let snap = surface.image_snapshot();
    // Read the single center pixel as RGBA8 (channel order normalized by
    // Skia) so the alpha byte is unambiguous.
    let info = ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut buf = [0u8; 4];
    let ok = snap.read_pixels(
        &info,
        &mut buf,
        4,
        (16, 16),
        skia_safe::image::CachingHint::Disallow,
    );
    assert!(ok, "center readback should succeed");
    buf[3]
}

/// `push_layer(opacity)` genuinely composites with the given alpha: a
/// fully-opaque fill inside an opacity-0.5 layer yields ~50% alpha, and
/// a 1.0 layer yields full opacity. Proves push_layer is not a no-op and
/// not ignoring its argument (mutating the alpha arg would be caught).
#[test]
fn prop_layer_opacity_composites_proportionally() {
    let a_full = center_alpha_under_layer(1.0);
    let a_half = center_alpha_under_layer(0.5);
    let a_quarter = center_alpha_under_layer(0.25);

    assert!(
        a_full >= 0xFE,
        "opacity 1.0 must keep the fill opaque, got {a_full:#x}"
    );
    assert!(
        (0x60..=0xA0).contains(&a_half),
        "opacity 0.5 over an opaque fill must yield ~50% alpha, got {a_half:#x}"
    );
    // Strict ordering: more opacity => more alpha.
    assert!(
        a_quarter < a_half && a_half < a_full,
        "alpha must increase with layer opacity: 0.25->{a_quarter:#x} 0.5->{a_half:#x} 1.0->{a_full:#x}"
    );
}

/// Opacity 0.0 layer makes its contents fully transparent — the fill is
/// invisible. Edge of the proportionality property.
#[test]
fn prop_zero_opacity_layer_hides_contents() {
    let a = center_alpha_under_layer(0.0);
    assert_eq!(
        a, 0,
        "opacity 0.0 layer must render its contents fully transparent, got {a:#x}"
    );
}
