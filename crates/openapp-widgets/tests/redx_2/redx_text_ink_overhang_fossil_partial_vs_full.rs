//! **RED witness — FINDING 3 (damage-quantization wave follow-on): `Text`
//! paints ink OUTSIDE its committed bounds but declares
//! `paint_overflow() == 0`, so a content change under engaged partial
//! repaint can neither ERASE nor REPAINT the out-of-bounds ink — a stale
//! "fossil" of the previous content survives indefinitely.**
//!
//! Discovered by the disk-treemap hover oracle after it was tightened to
//! full-window / zero-budget: the footer path-text's leading `/` leaves a
//! sub-pixel AA fragment ONE device column LEFT of the widget's integer
//! left edge; later footer texts (damaged only over the widget's bounds)
//! can never touch that column, so the fragment fossilizes (Δ5, 1 px,
//! `(299, 710)` in the wild).
//!
//! ════════════════════════════════════════════════════════════════════
//! Mechanism, made deterministic via `text_box_trim`
//! ════════════════════════════════════════════════════════════════════
//!
//! Sub-pixel AA spill is real but font-fragile to pin, so this witness
//! drives the SAME defect through the widget's LARGEST out-of-bounds ink
//! path: **optical text-box trim**. A `.text_box_trim()` label reports a
//! box trimmed to the cap-height→alphabetic-baseline band; descender ink
//! then hangs BELOW the committed bounds BY DESIGN (`Text::paint` shifts
//! `paint_origin.y` up by the top inset so caps sit flush with the
//! shortened box top — which puts everything below the baseline outside
//! the box bottom). That ink is honest painting outside `bounds` —
//! exactly what [`openapp_widget::Widget::paint_overflow`]'s contract
//! says a widget must DECLARE. `Text` does not declare it:
//!
//!   * Frame 1 (initial FULL frame, no damage clip): `"Ay"` paints; the
//!     `y` descender inks the window-background rows BELOW the trimmed
//!     box (the label is the column's last child — nothing overpaints).
//!   * The content signal changes to `"Ax"` (no descender). The dirtied
//!     `Text` contributes `union(old bounds, new bounds)` inflated by
//!     `paint_overflow() == 0` — the descender rows are OUTSIDE that
//!     damage, so the painter's clip excludes them: the old `y`
//!     descender is neither cleared nor repaintable. FOSSIL.
//!   * A fresh full repaint of the SAME end state has no descender ink.
//!
//! GREEN once `Text::paint_overflow()` declares the honest outset (the
//! cached paragraph's trim insets when `text_box_trim` is on, plus a
//! 1 px base for the sub-pixel AA / negative-LSB class the wild finding
//! showed): the change damage then covers the descender band, the
//! cleared rows repaint to the background, and the fossil is erased.
//!
//! Non-vacuity guards (must PASS at HEAD): frame 1's `"Ay"` ink reaches
//! MEANINGFULLY below the full arm's `"Ax"` ink floor (the trim really
//! hangs the descender outside the box), and both arms render the final
//! `"Ax"` ink.
//!
//! macOS-gated real-Skia readback (v0.1 is macOS; CI is macos-14).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::Styled;
use openapp_widgets::{column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

const WINDOW: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// Ink color for the label: dark, far from the light window background,
/// so descender rows and fossil rows read loudly.
const INK: Color = Color::rgb(0x10, 0x10, 0x14);

const FONT_SIZE: f32 = 28.0;

/// Per-channel delta above which two pixels count as REALLY different.
/// 1 absorbs the AA-recompositing rounding at damage seams; the fossil
/// descender ink differs from the background by Δ > 100.
const HARD_DELTA: u8 = 1;

/// A pixel this much darker than the background counts as ink.
const INK_THRESHOLD: u8 = 0x80;

fn px(fb: &[u8], x: usize, y: usize) -> [u8; 4] {
    let o = y * (WINDOW.width as usize) * 4 + x * 4;
    [fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]
}

/// Mount the fixture: a bare `.text_box_trim()` label as the column's
/// only child — nothing paints after it, so its below-the-box descender
/// ink stays visible over the window background.
fn mount(initial: &str) -> (HeadlessHarness<WidgetApp>, Signal<String>) {
    let content = Signal::new(initial.to_string());
    let content_for_view = content.clone();
    let root = move || {
        WidgetApp::root(
            column().child(
                text(content_for_view.clone())
                    .font_size(FONT_SIZE)
                    .color(INK)
                    .text_box_trim(),
            ),
        )
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(root);
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, content)
}

/// The lowest y holding ink (any channel below [`INK_THRESHOLD`]), or
/// `None` when the frame has no ink at all.
fn lowest_ink_row(fb: &[u8]) -> Option<usize> {
    (0..(WINDOW.height as usize))
        .rev()
        .find(|&y| (0..(WINDOW.width as usize)).any(|x| px(fb, x, y)[0] < INK_THRESHOLD))
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=text-out-of-bounds-ink-not-in-change-damage-fossilizes
/// FINDING 3: after the label's content loses its descender, a partial
/// repaint must converge to a fresh full repaint of the same state — the
/// old descender ink below the trimmed box must be ERASED.
#[test]
fn text_trim_descender_fossil_partial_matches_full() {
    on_main(|| {
        // ── PARTIAL arm: mount "Ay", then change to "Ax" live. ──
        let (mut ha, content) = mount("Ay");
        let f1 = ha.framebuffer_rgba();

        content.set("Ax".to_string());
        {
            let __w606_frame_count: u64 = 3;
            let _ = ha.now();
            for _ in 0..__w606_frame_count {
                let _ = ha.tick();
            }
        };
        let fa = ha.framebuffer_rgba();

        // ── FULL arm: fresh mount of the end state. ──
        let (mut hb, _content_b) = mount("Ax");
        let fb = hb.framebuffer_rgba();

        // ── Non-vacuity (must PASS at HEAD) ──
        // The full arm renders "Ax" ink at all…
        let ax_floor = lowest_ink_row(&fb).expect("non-vacuity: full arm renders no ink");
        // …and frame 1's "Ay" descender reaches MEANINGFULLY below that
        // floor: the trimmed box ends at the baseline, so the y-tail rows
        // are out-of-bounds ink — the very pixels the change damage must
        // cover to erase.
        let ay_floor =
            lowest_ink_row(&f1).expect("non-vacuity: partial arm frame 1 renders no ink");
        assert!(
            ay_floor >= ax_floor + 3,
            "non-vacuity: expected the trimmed 'Ay' descender to reach ≥3 rows below \
             the 'Ax' ink floor (ay_floor {ay_floor} vs ax_floor {ax_floor}) — the \
             fixture no longer paints out-of-bounds ink"
        );

        // ── THE invariant (RED at HEAD, GREEN with the declared overflow):
        // partial == full everywhere; the descender band holds the loudest
        // fossil, but ANY divergence is a damage hole.
        let mut hard = 0usize;
        let mut worst: Option<(usize, usize, u8)> = None;
        for y in 0..(WINDOW.height as usize) {
            for x in 0..(WINDOW.width as usize) {
                let a = px(&fa, x, y);
                let b = px(&fb, x, y);
                let d = a
                    .iter()
                    .zip(b.iter())
                    .map(|(u, v)| u.abs_diff(*v))
                    .max()
                    .unwrap_or(0);
                if d > HARD_DELTA {
                    hard += 1;
                    if worst.map(|w| d > w.2).unwrap_or(true) {
                        worst = Some((x, y, d));
                    }
                }
            }
        }
        assert_eq!(
            hard, 0,
            "partial repaint after the content change diverges from a fresh \
             full repaint of the same state ({hard} px, worst {worst:?}) — \
             the old descender ink below the trimmed box was painted in the \
             initial full frame but the content-change damage (bounds + \
             paint_overflow()) excludes it, so it can neither be erased nor \
             repainted (Text must DECLARE its out-of-bounds ink outset)"
        );
    });
}
