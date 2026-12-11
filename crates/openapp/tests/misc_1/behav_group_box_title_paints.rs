//! **GroupBox title-ascent erase pixel witness — a `title.set(..)` must
//! re-clear the ASCENT STRIP that inks ABOVE the committed top edge, under
//! engaged partial repaint.**
//!
//! # The bug this pins (fix-campaign card "GroupBox title ascent needs
//! paint_overflow")
//!
//! `GroupBox::paint` draws the inset title paragraph at
//! `bounds.origin.y - half_font` (`half_font = TITLE_FONT_SIZE * 0.5 = 7.0`,
//! `group_box.rs`), so the title glyph ascent inks ~7px ABOVE the committed
//! top edge — the macOS inset-title style straddling the frame. But the
//! COMMITTED bounds are NOT raised: `taffy_style_contribution` folds
//! `TITLE_BAND_HEIGHT` into the child padding only, it does not grow the box
//! upward. And `impl Widget for GroupBox` declares NO `paint_overflow`
//! override → the default `0.0`.
//!
//! The title is read at paint time via `self.title.get()` (the P3.6
//! auto-track read), so a `title.set(..)` correctly marks the GroupBox
//! paint-dirty and it re-runs. But under engaged partial repaint
//! `compute_damage_set` inflates the dirty widget's contributed rect by
//! `paint_overflow()` (`runtime.rs::inflate_by_overflow`) — which is `0.0`
//! here — so the damage clip covers only the RAW bounds. The 7px ascent
//! strip ABOVE `bounds.origin.y` is OUTSIDE the clip: it is never re-cleared.
//! Shrinking the title (e.g. to empty) leaves a STALE title sliver painted
//! in that strip.
//!
//! Sibling widgets that paint outside their bounds get this right:
//! `Dialog::paint_overflow` returns `SHADOW_INSET + 2.0` for its drop-shadow
//! halo. The fix is the analogous one-method override:
//! `fn paint_overflow(&self) -> f32 { TITLE_FONT_SIZE * 0.5 + 1.0 }`.
//!
//! # The witness
//!
//! Mount a `group_box(title)` INSET from the window top (inside a padded
//! `container`) so there is a strip of pixels ABOVE the box's committed top
//! edge. The title is a Signal-backed tall-glyph string ("IIII"). Settle
//! idle under the ENGAGED partial-repaint path, and find an inked title
//! pixel in the ascent strip (scanning a few candidates for robustness).
//! Then `title.set(String::new())` on an otherwise-idle frame, pump, and
//! assert the probe RESTORES to the background — the erase arm. Then set the
//! title back and assert it RE-INKS.
//!
//! Pre-fix: `paint_overflow()` is `0.0`, the title-shrink damage covers only
//! the raw bounds, the ascent strip is never re-cleared, and the stale title
//! sliver survives -> the erase-arm `assert_eq!` fails (the RED).

#![forbid(unsafe_code)]

use openapp::Styled;

use openapp::{column, container, group_box, Insets, Signal, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

use openapp_test_worker::on_main;

/// Outer container padding — insets the GroupBox from the window top by this
/// many logical px so the ascent strip (which inks 7px ABOVE the box top,
/// i.e. at y in [PAD-7, PAD)) sits at a positive, in-window coordinate that
/// is ABOVE the committed box bounds (and therefore outside the raw damage
/// clip on a title change).
const PAD: f32 = 40.0;

/// `TITLE_INSET_X` from `group_box.rs` — the title's left inset inside the
/// box; the ascent glyphs start at `group_x + TITLE_INSET_X`.
const TITLE_INSET_X: f32 = 8.0;

/// Half the title font (`TITLE_FONT_SIZE * 0.5 = 7.0`) — the title baseline
/// origin sits this far ABOVE the committed box top.
const HALF_FONT: f32 = 7.0;

/// Scan the ascent strip ABOVE the committed box top for a pixel whose ink
/// differs from `background`, returning its (x, y). The strip spans the
/// vertical band [group_y - HALF_FONT, group_y) (the glyph ascent that inks
/// above the top edge) and a short horizontal run just right of the title
/// inset. Robust to sub-pixel glyph placement by scanning a small grid.
fn find_inked_in_ascent_strip(
    harness: &mut HeadlessHarness<WidgetApp>,
    group_x: f32,
    group_y: f32,
    background: [u8; 4],
) -> Option<(f32, f32)> {
    let x0 = group_x + TITLE_INSET_X;
    let mut y = group_y - HALF_FONT;
    // Scan the [group_y - 7, group_y) strip; the tall 'I' glyph ascent inks
    // into this above-top band.
    while y < group_y {
        let mut x = x0;
        while x < x0 + 40.0 {
            if harness.pixel_at_logical(x, y) != background {
                return Some((x, y));
            }
            x += 1.0;
        }
        y += 1.0;
    }
    None
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-witness; mechanism=title.set(empty) must re-clear the GroupBox title ASCENT strip that inks 7px ABOVE the committed top edge under engaged partial repaint (the box declares paint_overflow = TITLE_FONT_SIZE*0.5+1.0 so compute_damage_set inflates the title-change damage to cover the above-top strip; default 0.0 leaves a stale title sliver)
#[test]
fn title_set_erases_the_ascent_strip_above_the_box_top() {
    on_main(|| {
        // Tall-glyph title so the ascent inks robustly into the above-top
        // strip; Signal-backed so `set(..)` drives the paint-time `.get()`.
        let title: Signal<String> = Signal::new("IIII".to_string());

        // GroupBox inset from the window top by PAD via an outer padded
        // container, so there IS a strip of pixels above its committed top.
        let body = || {
            WidgetApp::root(
                column().child(
                    container()
                        .padding(Insets::uniform(PAD))
                        .body(group_box(title.clone())),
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

        // The GroupBox's committed top-left is (PAD, PAD) (single child of a
        // PAD-padded full-window container). The ascent strip is above PAD.
        let group_x = PAD;
        let group_y = PAD;

        // Background sampled well ABOVE the box top and clear of the title
        // ink (in the container padding, above the ascent strip).
        let background = harness.pixel_at_logical(group_x + 4.0, group_y - HALF_FONT - 6.0);

        // The title MUST have inked the ascent strip — otherwise the whole
        // comparison is vacuous (blank-vs-blank).
        let inked = find_inked_in_ascent_strip(&mut harness, group_x, group_y, background);
        let (px, py) = inked.unwrap_or_else(|| {
            panic!(
                "fixture guard: the title 'IIII' must ink SOME pixel in the ascent \
                 strip [group_y-{HALF_FONT}, group_y) starting at x={}, got a uniform \
                 strip equal to background {background:?} — the probe strip is misplaced \
                 or the title did not paint above the top edge.",
                group_x + TITLE_INSET_X,
            )
        });

        // ERASE arm — shrink the title to empty on an otherwise-idle frame.
        // The paint-time `.get()` marks the box dirty; under a CORRECT
        // paint_overflow the title-change damage inflates to cover the ascent
        // strip and the stale glyph is re-cleared back to background.
        title.set(String::new());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            title.peek().is_empty(),
            "fixture guard: the title clear landed on the signal"
        );

        let after_clear = harness.pixel_at_logical(px, py);
        assert_eq!(
            after_clear, background,
            "clearing the title must ERASE the ascent-strip pixel ({px},{py}) back to \
             the background {background:?}; got {after_clear:?}. If unequal, a STALE \
             title sliver survives: the box declares no paint_overflow, so \
             compute_damage_set clips the title-change damage to the RAW bounds and \
             never re-clears the 7px ascent strip ABOVE the committed top edge."
        );

        // RE-INK arm — restore the title; the ascent strip must re-paint the
        // glyph ink (repaint is title-edge-driven, not a one-shot erase).
        title.set("IIII".to_string());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(title.peek(), "IIII", "fixture guard: restore set landed");

        let after_restore = harness.pixel_at_logical(px, py);
        assert_ne!(
            after_restore, background,
            "restoring the title must RE-INK the ascent-strip pixel ({px},{py}) — the \
             GroupBox must repaint (and re-damage) the above-top title band on EVERY \
             title edge, not once."
        );
    });
}
