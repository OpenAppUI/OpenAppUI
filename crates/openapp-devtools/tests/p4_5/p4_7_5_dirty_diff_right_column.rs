//! **P4.7.5 — Dirty Diff right-column attribution geometry (AP#15 RED witness).**
//!
//! CRATES.md Crate 0c Test Strategy #5 (L329) and PLAN §8.5 #54 (L1586)
//! mandate: "Dirty Diff pane lists X's `widget::paint` span with the
//! triggering `signal::set` event **in the right column**." ARCH §15.5
//! (L6079) describes the Dirty Diff pane. The load-bearing phrase is "in
//! the right column" — a spatial column relationship: the triggering
//! signal cell must paint to the RIGHT of (a distinct x-origin from) the
//! widget's `widget::paint` cell, on the SAME row — NOT as an indented
//! child row BELOW the widget header at the same x-origin.
//!
//! # Why this is the acceptance proof (NOT a mechanism witness)
//!
//! This is the **pixel-witness BINDING** acceptance proof above the C14
//! source-presence guard floor (`spec_red_arch-s15-devtools-panes.rs:322`).
//! It does NOT assert "the span fired" or "attributions() is non-empty"
//! (those are mechanism witnesses — the F10 anti-pattern the existing
//! `p4_16_dirty_diff_attribution.rs` / `p4_26d_dirty_diff_data_correctness.rs`
//! tests embody, feeding synthesized records into a bare collector). It
//! drives a **production-shape frame** (`HeadlessHarness::new` →
//! `openapp_widget::WidgetApp::draw` → `Runtime::tick`, NEVER `open_secondary_window`)
//! through the **real producer** (a `Signal::set` whose `signal::set`
//! Event lands in the live shared ring under a real `widget::paint`
//! span), then reads back the **painted framebuffer** and asserts the
//! signal text paints in a right column at a distinct x-origin.
//!
//! # The real-attribution drive (production-shape)
//!
//! `DirtyDiff::attributions` (`panes.rs:580`) walks the parent chain UP
//! from each `widget::paint` / `layout::commit` (ADR §(g)) SpanEnter and
//! attributes it to any `signal::set` Event whose `parent` span is in that chain
//! (`panes.rs:609-621`); it SKIPS parent-`None` signal writes
//! (`panes.rs:593`). When a widget calls `Signal::set` inside its own
//! `paint()` body, the `signal::set` Event's parent IS that widget's
//! `widget::paint` span (the `event!` macro captures `__current_parent()`
//! = the innermost open span, `trace/src/span.rs:117`; `paint_subtree`
//! opens the `widget::paint` span BEFORE invoking the widget body,
//! `runtime.rs:7193`). The attribution walk then matches at hop 0 →
//! `attributions()` returns ≥1 entry. This is the production trace shape
//! of "a signal wrote during a widget's paint, which is why that widget
//! re-painted" — the exact relationship the Dirty Diff pane visualizes.
//!
//! # Why it is RED at HEAD (the documented spec-gap)
//!
//! At HEAD `DirtyDiffPaneWidget::paint` (`dirty_diff.rs:284`) renders the
//! `ByWidget` pivot as a group header drawn at `x = bounds.origin.x +
//! PADDING` (`dirty_diff.rs:417-420`) followed by INDENTED child rows
//! `"    triggered by signal#N"` drawn at the SAME `x = bounds.origin.x +
//! PADDING` (`dirty_diff.rs:430-435`) — the indent is leading spaces in
//! the text, NOT a distinct x-origin. There is no right column: ALL data
//! text is left-aligned near the left edge. This witness asserts the data
//! rows carry painted text in the RIGHT portion of the pane (x past the
//! horizontal midline) — FALSE at HEAD (all text hugs the left), so the
//! test is RED for the documented "no right-column geometry" spec-reason.
//! It goes GREEN exactly when the implementation paints the triggering
//! signal cell at a distinct, strictly-greater x-origin (the right
//! column).
//!
//! SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=DirtyDiffPaneWidget_paints_triggering_signal_in_a_right_column_distinct_x_origin_on_the_same_data_row_via_production_shape_HeadlessHarness_drive_from_a_real_Signal_set_in_the_live_ring_NOT_an_indented_child_row_below_the_widget

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_devtools::panes::DirtyDiff;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, DirtyDiffPaneWidget,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, WidgetApp};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The pane background under the default headless theme (transparent
/// `root_default` → the chrome fallback `#333336`, see
/// `inner/chrome_fallback.rs:45` / `DEVTOOLS_FALLBACK_BG`). Bars/text
/// paint OVER this in a light color. Mirrors the flame-witness
/// `PANE_FALLBACK_BG` constant.
const PANE_FALLBACK_BG: [u8; 4] = [0x33, 0x33, 0x36, 0xFF];

/// Per-channel tolerance for "is this pixel the pane background?"
/// (Skia premul/RGBA8888 readback yields ±1/channel + antialiasing).
/// Matches the P4.2.0c `tolerance = 8..16` precedent the flame witness
/// also uses.
const BG_TOLERANCE: u8 = 12;

/// Logical-y below which the data rows begin: PADDING (8) + HEADER_HEIGHT
/// (22) + TOGGLE_HEIGHT (24) = 54 (`dirty_diff.rs:118,121,142` +
/// `rows_origin_y` at `dirty_diff.rs:367`). The pane label header and the
/// pivot-toggle chip strip live ABOVE this line; scoping the scan to
/// y ≥ this value isolates the attribution DATA rows from the header
/// chrome (so the left-aligned header text and the toggle chips — both
/// well left of the midline anyway — cannot be mistaken for column data).
const DATA_ROWS_TOP_LOGICAL: f32 = 8.0 + 22.0 + 24.0;

/// True iff `actual` differs from `expected` by more than `tol` on any
/// single channel — the tolerance-band background test.
fn pixel_distinct(actual: [u8; 4], expected: [u8; 4], tol: u8) -> bool {
    actual[0].abs_diff(expected[0]) > tol
        || actual[1].abs_diff(expected[1]) > tol
        || actual[2].abs_diff(expected[2]) > tol
        || actual[3].abs_diff(expected[3]) > tol
}

/// A production-shape inspected root that, on every `paint`, writes a
/// real signal via [`Signal::set`] BEFORE delegating its paint to the
/// embedded [`DirtyDiffPaneWidget`]. Because `paint_subtree` opens this
/// widget's `widget::paint` span before calling this body
/// (`runtime.rs:7193`), the `signal::set` Event the `Signal::set` emits
/// is parented to THIS widget's `widget::paint` span — so
/// `DirtyDiff::attributions` attributes the paint span to that signal
/// (the walk matches at hop 0). The delegated pane paint then reads the
/// live ring (the SpanEnter + signal::set Event are already in it this
/// frame) and renders the attribution data rows.
///
/// This is the real producer: a signal wrote during a widget's paint,
/// which is exactly the "widget re-painted because a signal fired"
/// relationship the Dirty Diff pane visualizes.
struct DirtyDiffWitnessRoot {
    dirty: Signal<u32>,
    pane: DirtyDiffPaneWidget,
    counter: Cell<u32>,
}

impl DirtyDiffWitnessRoot {
    fn new() -> Self {
        Self {
            dirty: Signal::new(0),
            pane: DirtyDiffPaneWidget::new(),
            counter: Cell::new(0),
        }
    }
}

impl Renderable for DirtyDiffWitnessRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Real producer: emit a real `signal::set` Event under THIS
        // widget's open `widget::paint` span. `Signal::set` always emits
        // the `signal::set` trace Event (`signals/src/signal.rs:268`)
        // before the cell write, parented to the current span.
        let n = self.counter.get().wrapping_add(1);
        self.counter.set(n);
        self.dirty.set(n);
        // Delegate the paint to the real DirtyDiffPaneWidget across the
        // full bounds — same ctx, same frame. The pane reads the live
        // ring (now carrying this frame's `widget::paint` SpanEnter +
        // the `signal::set` Event) and renders the attribution.
        self.pane.paint(ctx, bounds);
    }
}

impl openapp_widget::Widget for DirtyDiffWitnessRoot {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.pane.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.pane.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.pane.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Scan the data-row region of the painted pane for non-background text
/// pixels, partitioned LEFT vs RIGHT of the pane's horizontal midline.
/// Returns `(left_text_pixels, right_text_pixels)`.
///
/// At HEAD all attribution text is drawn at `x = bounds.origin.x +
/// PADDING` (left); the right half of every data row is pure background
/// → `right == 0`. A right-column render paints the signal cell at a
/// strictly greater x-origin (≈ 55% of the width) → `right > 0`.
fn data_row_text_pixels_left_right(harness: &mut HeadlessHarness<WidgetApp>) -> (u32, u32) {
    let size = harness.size();
    let (pw, ph) = harness.physical_size();
    let sf = (pw as f32) / size.width.max(1.0);
    let row_bytes = (pw as usize) * 4;
    let rgba = harness.framebuffer_rgba();

    let y0 = ((DATA_ROWS_TOP_LOGICAL * sf).round() as u32).min(ph);
    // Stay a few logical px inside the bottom edge.
    let y1 = (((size.height - 4.0) * sf).round() as u32).min(ph);
    // Horizontal midline of the pane (the pane is the full surface).
    let mid_x = (pw / 2).max(1);

    let mut left = 0u32;
    let mut right = 0u32;
    for y in y0..y1 {
        for x in 0..pw {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if pixel_distinct(px, PANE_FALLBACK_BG, BG_TOLERANCE) {
                if x < mid_x {
                    left += 1;
                } else {
                    right += 1;
                }
            }
        }
    }
    (left, right)
}

// SEAM-WITNESS-REVERT-ENV: (mutation arm — revert `signal_column_x(bounds)` to `bounds.origin.x + PADDING` to fire this RED)
#[test]
fn p4_7_5_dirty_diff_signal_in_right_column_geometry() {
    on_main(|| {
        // Install the shared subscriber via the production path (sets BOTH
        // the trace slot AND SHARED_SUBSCRIBER, so the pane's
        // `with_current_subscriber` read sees the SAME ring the driven
        // frame wrote — the install_devtools-vs-install_subscriber pitfall
        // the flame witness documents).
        let _ = install_devtools_with(DevToolsConfig::default());

        let app = openapp_devtools::in_instrument_palette(openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(DirtyDiffWitnessRoot::new())
        }));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Drive production-shape frames: each tick opens a `frame` span,
        // paints the root (emitting the root's `widget::paint` span + the
        // real `signal::set` Event under it), then the delegated pane
        // paint reads the live ring. Two ticks (warmup + the
        // attribution-bearing repaint) so the ring is populated.
        let _ = harness.tick();
        let _ = harness.tick();

        // Producer precondition (NOT the acceptance assertion): the real
        // drive landed ≥1 attribution in the live ring. This proves the
        // pane is rendering DATA rows (not the empty-hint path) — so the
        // geometry assertion below is meaningful, not vacuous.
        let attr_count =
            with_current_subscriber(|sub| DirtyDiff.attributions(sub).len()).unwrap_or(0);
        assert!(
            attr_count >= 1,
            "production-shape drive must land >=1 DirtyDiff attribution in the live ring \
             (a real signal::set under a widget::paint span); got {attr_count}. Without a \
             real attribution the pane renders the empty-hint path and the geometry witness \
             would be vacuous."
        );

        // THE ACCEPTANCE PROOF (rendered pixels): the attribution data
        // rows must carry painted text in the RIGHT column — pixels past
        // the pane's horizontal midline, on the data rows (below the
        // header + toggle chrome). At HEAD every data row's text is drawn
        // at `bounds.origin.x + PADDING` (`dirty_diff.rs:417-435`), so the
        // right half of every data row is pure background → `right == 0`
        // → RED. A right-column render paints the triggering signal cell
        // at a strictly greater x-origin (the spec's "in the right
        // column") → `right > 0` → GREEN.
        let (left, right) = data_row_text_pixels_left_right(&mut harness);

        assert!(
            left > 0,
            "sanity: the pane must render data-row text in the LEFT (widget) column \
             (got left={left} non-background px below y={DATA_ROWS_TOP_LOGICAL}). If this \
             is 0 the pane rendered no data rows — the drive failed to populate the ring."
        );

        assert!(
            right > 0,
            "P4.7.5 RED: CRATES.md Crate 0c #5 / PLAN §8.5 #54 mandate the triggering \
             `signal::set` paint in a RIGHT COLUMN at a distinct x-origin. At HEAD \
             `DirtyDiffPaneWidget::paint` draws the signal text at `bounds.origin.x + \
             PADDING` on an INDENTED row BELOW the widget header (dirty_diff.rs:430-435) — \
             the right half of every data row is pure background (right={right} \
             non-background px past the pane midline; left={left}). There is no \
             right-column geometry. Paint the triggering signal cell at a strictly greater \
             x-origin (the right column) to green this witness."
        );
    });
}
