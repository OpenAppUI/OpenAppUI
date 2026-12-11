//! **Slider focus-ring halo erase pixel witness — a focus LOSS must
//! re-clear the focus ring that inks OUTSIDE the committed bounds, under
//! engaged partial repaint.**
//!
//! # The bug this pins (fix-campaign card "Slider focus-ring halo needs
//! paint_overflow")
//!
//! `Slider::paint` draws the keyboard-focus ring as a rounded-rect stroke
//! tracing the thumb's bounding box at a `pad = 2.0` outset (`slider.rs`,
//! the `if focused { .. }` block): `ring_rect` spans
//! `[thumb_center.x - thumb_r - pad, ..]` with `thumb_r = THUMB_DIAMETER*0.5
//! = 8.0`, stroked with `Stroke::default()` (width 1.0 → +0.5 outside). At
//! `frac = 0` (value at `min`) the thumb center sits at
//! `bounds.origin.x + TRACK_PAD` (`Slider::horizontal_track`,
//! `start = bounds.origin.x + TRACK_PAD`), so the ring's left arc inks to
//! `bounds.origin.x - pad - 0.5 = bounds.origin.x - 2.5` — 2.5 logical px
//! LEFT of the committed left edge.
//!
//! But `impl Widget for Slider` declares NO `paint_overflow` override → the
//! default `0.0` (`widget.rs`). The focus loss flips the FOCUS pseudo-bit
//! via `mark_paint_dirty(old_id)` of the RAW bounds
//! (`runtime.rs::apply_focus_transition_pseudo_state`), and under engaged
//! partial repaint `compute_damage_set` inflates a dirty widget's
//! contributed rect by `paint_overflow()` — which is `0.0` here — so the
//! damage clip covers only the RAW bounds. The ~2.5px ring band OUTSIDE
//! `bounds.origin.x` is EXCLUDED from the clip: it is never re-cleared, and
//! a STALE ring fragment survives on blur.
//!
//! Sibling widgets that paint outside their bounds get this right:
//! `SegmentedControl::paint_overflow` returns `1.0` for its centered
//! `:focus` stroke; `GroupBox` returns `TITLE_FONT_SIZE*0.5 + 1.0` for its
//! ascent-strip title. The fix is the analogous one-method override:
//! `fn paint_overflow(&self) -> f32 { FOCUS_RING_PAD + 0.5 }` (= 2.5), with
//! the `pad = 2.0` hoisted into a named `FOCUS_RING_PAD` const shared by
//! `paint()` and `paint_overflow()` so the two cannot drift.
//!
//! # The witness
//!
//! Mount two focusable `Slider`s (both at `min`, `frac = 0`) inside a padded
//! `container` so there IS a strip of solid-background pixels to the LEFT of
//! the first slider's committed left edge. Settle idle under the ENGAGED
//! partial-repaint path. Tab → the FIRST slider focuses: its ring must ink a
//! probe pixel just LEFT of its committed left edge (focus-GAIN arm — also
//! catches an undersized overflow, since a gain repaint that does not cover
//! the band leaves the probe blank). Tab again → focus moves to the SECOND
//! slider, BLURRING the first: the probe must RESTORE to background (the
//! erase arm).
//!
//! Pre-fix: `paint_overflow()` is `0.0`, the blur damage covers only the raw
//! bounds, the outside-bounds ring band is never re-cleared, and the stale
//! ring fragment survives → the erase-arm `assert_eq!` fails (the RED).

#![forbid(unsafe_code)]

use openapp::Styled;

use openapp::{column, container, Insets, Key, Signal, Slider, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

use openapp_test_worker::on_main;

/// Outer container padding — insets the first slider from the window
/// left/top so there IS a strip of solid-background pixels to the LEFT of
/// its committed left edge (where the focus ring inks ~2.5px out at
/// `frac = 0`), at positive, in-window coordinates.
const PAD: f32 = 40.0;

/// `THUMB_DIAMETER * 0.5` from `slider.rs` — the thumb radius.
const THUMB_R: f32 = 8.0;

/// The ring's `pad` outset from `slider.rs` — the ring rect is the thumb box
/// grown by this on each side.
const FOCUS_RING_PAD: f32 = 2.0;

/// Scan the thin strip just LEFT of the first slider's committed left edge
/// (`slider_x`) at the thumb's cross-axis center (`thumb_cy`) for a pixel
/// whose ink differs from `background`, returning its (x, y). The ring's
/// left arc inks the band `[slider_x - FOCUS_RING_PAD - 0.5, slider_x)`; we
/// scan a small grid around the thumb center for robustness against
/// sub-pixel stroke placement.
fn find_ring_pixel_left_of_edge(
    harness: &mut HeadlessHarness<WidgetApp>,
    slider_x: f32,
    thumb_cy: f32,
    background: [u8; 4],
) -> Option<(f32, f32)> {
    // The ring's leftmost ink is ~2.5px outside `slider_x`; scan the
    // outside-bounds band [slider_x - 3, slider_x). Vertically the left arc
    // is centered on `thumb_cy`, so scan a few rows around it.
    let mut y = thumb_cy - 3.0;
    while y <= thumb_cy + 3.0 {
        let mut x = slider_x - 3.0;
        while x < slider_x {
            if harness.pixel_at_logical(x, y) != background {
                return Some((x, y));
            }
            x += 0.5;
        }
        y += 1.0;
    }
    None
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-witness; mechanism=a Tab-driven focus LOSS must re-clear the Slider focus ring that inks ~2.5px LEFT of the committed left edge (frac=0 thumb at bounds.origin.x + TRACK_PAD, ring outset thumb_r + pad + 0.5-stroke) under engaged partial repaint — the slider declares paint_overflow = FOCUS_RING_PAD + 0.5 so compute_damage_set inflates the focus-change damage to cover the outside-bounds ring band; default 0.0 leaves a stale ring fragment on blur
#[test]
fn slider_focus_ring_erases_the_halo_left_of_the_bounds_on_blur() {
    on_main(|| {
        // Two sliders both pinned at `min` (frac = 0) so the thumb sits at
        // the LEFT end of the track and the ring inks LEFT of the committed
        // left edge. Both focusable → the tab ring has two entries so a
        // second Tab can MOVE focus off the first (blurring it).
        let a: Signal<f32> = Signal::new(0.0);
        let b: Signal<f32> = Signal::new(0.0);
        let body = || {
            WidgetApp::root(
                column().child(
                    container().padding(Insets::uniform(PAD)).body(
                        column()
                            .child(Slider::new(a).range(0.0, 1.0))
                            .child(Slider::new(b).range(0.0, 1.0)),
                    ),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // The inner column's first child (slider A) committed top-left is
        // (PAD, PAD) — a single-child padded full-window container, then a
        // column laid top-down. The thumb cross-center is ~half the slider
        // height below the top; the slider's cross extent is
        // `THUMB_DIAMETER.max(line_h)`, so `thumb_cy` is within a few px of
        // `PAD + THUMB_R`. The `find_ring_pixel_left_of_edge` grid scans a
        // ±3px vertical band around this estimate for robustness.
        let slider_x = PAD;
        let thumb_cy = PAD + THUMB_R;

        // Background sampled well LEFT of the slider and clear of any ring
        // ink (deep in the container padding).
        let background = harness.pixel_at_logical(slider_x - 20.0, thumb_cy);

        // ── Focus-GAIN arm ── Tab focuses the FIRST slider; its ring must
        // ink the outside-bounds band. This ALSO catches an undersized
        // `paint_overflow`: a focus-gain repaint whose damage does not cover
        // the ring band leaves the probe blank.
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: openapp::Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let ring = find_ring_pixel_left_of_edge(&mut harness, slider_x, thumb_cy, background);
        let (px, py) = ring.unwrap_or_else(|| {
            panic!(
                "fixture guard / focus-GAIN: focusing the first slider (Tab) must \
                 ink SOME pixel in the ring band just LEFT of its committed edge \
                 (x in [{}, {slider_x}), y ~ {thumb_cy}), got a uniform strip equal \
                 to background {background:?} — the slider did not focus, the ring \
                 did not paint outside the bounds, or `paint_overflow` is undersized \
                 so the focus-gain damage never reached the band.",
                slider_x - 3.0,
            )
        });

        // ── Focus-LOSS (blur) arm ── Tab again moves focus to the SECOND
        // slider, blurring the first. Under a CORRECT `paint_overflow` the
        // focus-change damage inflates to cover the outside-bounds ring band
        // and the stale ring fragment is re-cleared back to background.
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: openapp::Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let after_blur = harness.pixel_at_logical(px, py);
        assert_eq!(
            after_blur, background,
            "blurring the first slider must ERASE the focus-ring pixel ({px},{py}) \
             back to the background {background:?}; got {after_blur:?}. If unequal, a \
             STALE ring fragment survives: the slider declares no `paint_overflow`, so \
             `compute_damage_set` clips the focus-loss damage to the RAW bounds and \
             never re-clears the ~2.5px ring band LEFT of the committed left edge \
             (the ring's `pad = {FOCUS_RING_PAD}` outset + the 0.5 stroke half-width)."
        );
    });
}
