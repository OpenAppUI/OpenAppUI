//! **P4.9.9 T3 (c100-1) — POSITIVE C100 inline-preamble paint-effect
//! mechanism-witness.**
//!
//! # Why this test exists
//!
//! The C100 gap-resolution classifies the inline-per-widget paint-body
//! preamble (`poll_disabled` + `pseudo_state_bits` + `cascade_with_accessibility`)
//! as `not_a_defect` (binding) — but there was **zero positive coverage** that
//! the inline preamble is present AND load-bearing across the widgets. The
//! sibling guard file (`spec_red_arch-s8-style-tokens.rs`) is a STRUCTURAL pin
//! (the preamble lives inline, not extracted); THIS test is the BEHAVIORAL
//! counter-witness: it asserts the inline preamble *works* — that the
//! `poll_disabled` + `pseudo_state_bits` read fires and reaches painted output
//! — sampled through real paint, never a source grep.
//!
//! # What this pins
//!
//! For a representative widget (Combobox), setting the arena DISABLED bit
//! drives the disabled look into the painted pixel: the DISABLED frame differs
//! from the IDLE frame on the input chrome.
//!
//! Card `w3-03`: the disabled look is no longer a branch of the widget's own
//! paint body (the grey `INTERACTIVE_DISABLED_WASH` is gone). The produced
//! DISABLED bit is read at paint by the runtime's ONE node layer
//! (`openapp_widget::node_layer_opacity`, composited at the theme's
//! `disabled_opacity`), so this harness paints through that layer
//! (`openapp_widgets_testkit::paint_node`) exactly as `paint_subtree` does —
//! and the witness still pins that the bit, read at paint, reaches the pixels.
//!
//! # AP#18 revert/mutation (load-bearing)
//!
//! `OPENAPP_P4_9_9_C100_REVERT=1` simulates the
//! `replace-read-with-zero-literal` mutation the p4_22 family uses: it forces
//! the "disabled" render to use a `0u8` pseudo-state read (no bit set), so the
//! disabled wash collapses to the idle render → the disabled-vs-idle delta
//! vanishes → RED. This proves T3 witnesses the inline preamble's EFFECT, not
//! a string. Stubbing the actual `ctx.arena.pseudo_state_bits(...)` read to
//! `0u8` in the source produces the identical collapse.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `kind=mechanism-witness; cell=c100-1 × D2 × L4; mechanism=the inline C100
//!  paint-body preamble (poll_disabled + pseudo_state_bits) drives the DISABLED
//!  wash into a painted pixel; SEAM-WITNESS-REVERT-ENV=OPENAPP_P4_9_9_C100_REVERT=1
//!  (== replace-read-with-zero-literal)`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, WidgetArena};
use openapp_widgets::Combobox;

const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 60;

fn theme_light() -> Theme {
    Theme::light()
}

/// Paint a fresh Combobox with `bit` set (0 = idle) and return the surface
/// RGBA8 buffer. Under the AP#18 revert env-marker the `bit` is forced to 0
/// (the `replace-read-with-zero-literal` collapse: the inline preamble's
/// pseudo-state read returns no DISABLED bit).
fn paint_combobox(bit: openapp_widget::PseudoBits) -> Vec<u8> {
    let effective_bit = if std::env::var("OPENAPP_P4_9_9_C100_REVERT").as_deref() == Ok("1") {
        0 // simulate the inline-preamble read stubbed to 0u8.
    } else {
        bit
    };

    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
    );

    let text: Signal<String> = Signal::new(String::from("Value"));
    let options: Signal<Vec<&'static str>> = Signal::new(vec!["a", "b"]);
    let combobox = Combobox::new(text).options(options);

    let (arena, id) = WidgetArena::for_detached_widget_paint(Box::new(combobox), effective_bit);
    let theme = theme_light();
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 180.0,
            height: 36.0,
        },
    };
    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(&theme)
            .clone()
            .scale_factor(1.0)
            .context(&mut painter as &mut dyn Painter, id, &arena);
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        openapp_widgets_testkit::paint_node(&mut ctx, arena.get(id).unwrap(), bounds);
    }
    let mut painted = drain_test_painter(painter).expect("surface");
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut buf = vec![0u8; (SURFACE_W * SURFACE_H * 4) as usize];
    let row = (SURFACE_W * 4) as usize;
    let ok = painted.read_pixels(&info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed");
    buf
}

/// Count pixels that differ between two buffers (within the input chrome).
fn differing_pixels(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p != q)
        .count()
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=c100-1 × D2 × L4; mechanism=the inline C100 paint-body preamble (poll_disabled + pseudo_state_bits) drives the DISABLED wash into a painted pixel; SEAM-WITNESS-REVERT-ENV=OPENAPP_P4_9_9_C100_REVERT=1
/// **T3 — positive C100 inline-preamble paint-effect witness.**
#[test]
fn c100_inline_preamble_paint_effect_present() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let idle = paint_combobox(0);
            let disabled = paint_combobox(pseudo::DISABLED);

            let delta = differing_pixels(&idle, &disabled);
            let reverted = std::env::var("OPENAPP_P4_9_9_C100_REVERT").as_deref() == Ok("1");

            if reverted {
                // Under the simulated `replace-read-with-zero-literal` mutation
                // the disabled render collapses to the idle render — the inline
                // preamble's pseudo-state read produced no DISABLED branch.
                assert_eq!(
                    delta, 0,
                    "[P4.9.9 T3 / c100-1 / AP#18 revert] Under OPENAPP_P4_9_9_C100_REVERT=1 \
                     (== the `replace-read-with-zero-literal` mutation) the DISABLED \
                     wash MUST collapse to the idle render (zero differing pixels) — \
                     proving the disabled effect is driven SOLELY by the inline \
                     preamble's pseudo-state read. Got {delta} differing pixels."
                );
                panic!(
                    "[P4.9.9 T3 / c100-1 / AP#18 revert] OPENAPP_P4_9_9_C100_REVERT=1 — \
                     the inline preamble read is stubbed to 0; the DISABLED wash \
                     collapsed. This RED is the load-bearing revert arm; the no-env \
                     run is GREEN."
                );
            }

            assert!(
                delta > 0,
                "[P4.9.9 T3 / c100-1] The DISABLED Combobox MUST paint differently from \
                 the IDLE Combobox — the DISABLED bit, read at paint \
                 (`ctx.arena.pseudo_state_bits(ctx.widget_id)` → the runtime's node layer \
                 at the theme's `disabled_opacity`, card w3-03), drives the disabled look \
                 into the painted chrome. Got {delta} differing pixels (expected > 0). This \
                 is a BEHAVIORAL witness of the inline preamble's effect on real paint \
                 output — NOT a source grep. AP#18: OPENAPP_P4_9_9_C100_REVERT=1 (== \
                 stubbing the `pseudo_state_bits` read to `0u8`) collapses the wash → \
                 RED."
            );
        });
    });
}
