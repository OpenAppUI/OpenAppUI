// QUARANTINED pending P4.7.9a-0 (the framework `SplitView` widget itself).
// References `openapp_widgets::SplitView` — a type that DOES NOT EXIST at
// HEAD (`lib.rs:253` exports only `Sidebar`; `sidebar.rs` defines only
// `Sidebar`; a grep for `SplitView` across every `crates/*/src/*.rs`
// returns ZERO hits). Naming `SplitView` therefore CANNOT COMPILE against
// the current `openapp-widgets` crate, which would break the build.
// `#![cfg(any())]` compiles this whole file out until P4.7.9a-0 lands the
// framework `SplitView` in `crates/openapp-widgets/src/sidebar.rs` (per
// CRATES.md L1750 "Sidebar, SplitView" + LOCKED DECISION D1 / U3 option (i))
// and re-exports it from `openapp-widgets/src/lib.rs`. The maker un-gates
// this file (delete the `#![cfg(any())]` line) ATOMICALLY with that landing;
// the full intended assertion body below is then ready to run as-is.
//
// Missing symbol: `openapp_widgets::SplitView`  —  owning card: P4.7.9a-0.
//! P4.7.9a-0 — AP#15 RED pixel/structure witness for the framework
//! `SplitView(leading, trailing)` two-region layout.
//!
//! # The card this proves (P4.7.9a-0)
//!
//! LOCKED DECISION D1 / U3 option (i): the HYBRID DevTools inspector shell
//! (P4.7.9a) must mount the five core panes SIMULTANEOUSLY in a framework
//! `SplitView`, and **no framework `SplitView` exists today**. D1 splits
//! that net-new cross-crate layout-widget work into its OWN card —
//! **P4.7.9a-0** — sequenced BEFORE the P4.7.9a mount. P4.7.9a-0 builds the
//! `SplitView` TO SPEC in `crates/openapp-widgets/src/sidebar.rs` per
//! `docs/WIDGETS.md` §26 + `docs/CRATES.md` L259 ("framework widgets
//! (`SplitView`, …)") / L1750 ("`sidebar.rs  // Sidebar, SplitView`") and
//! re-exports it from `openapp-widgets/src/lib.rs` next to the `Sidebar`
//! re-export.
//!
//! `docs/WIDGETS.md` §26 (line 1124) freezes the v0.1-stable surface:
//! ```ignore
//! pub struct SplitView { /* ... */ }
//! impl SplitView {
//!     pub fn new(leading: impl Widget, trailing: impl Widget) -> Self;
//!     pub fn orientation(self, orientation: Orientation) -> Self; // Horizontal, Vertical
//!     pub fn split(self, fraction: Signal<f32>) -> Self;          // 0.0..=1.0
//!     pub fn min_leading(self, size: f32) -> Self;
//!     pub fn min_trailing(self, size: f32) -> Self;
//! }
//! ```
//! The load-bearing behavioral contract a layout widget MUST satisfy (and
//! the one §26's prose "Resizable panes separated by a drag handle" /
//! line 2337 "Resizable horizontal/vertical splits …" mandates): a
//! `SplitView(leading, trailing)` lays BOTH children into the frame, in
//! TWO DISTINCT, NON-OVERLAPPING regions, in ONE frame — NOT one child
//! filling the whole frame, NOT a single active child with the other blank,
//! NOT both children stacked into the same rect.
//!
//! # Why RED at HEAD (the documented spec-gap — U3 / F7 / C38)
//!
//! At HEAD there is NO `SplitView` symbol anywhere in production
//! (`openapp-widgets/src/lib.rs:253` re-exports only `Sidebar` from
//! `sidebar.rs`, which defines only `Sidebar`; the P4.7.9a card §2 / F7
//! records the grep proving `SplitView` is absent across every `.rs`).
//! Therefore this witness names a type that DOES NOT EXIST and the test
//! binary cannot compile against the HEAD crate — which is why the file is
//! `#![cfg(any())]`-quarantined exactly like the six other not-yet-shipped
//! Phase 4.7 witnesses (e.g.
//! `crates/openapp-devtools/tests/p4_7/p4_7_7_chrome_json_surface.rs`). The
//! quarantine is the build-time proof of the gap; the runtime assertion
//! below is what makes it a genuine AP#15 RED-for-the-right-reason once the
//! type lands and the maker un-gates the file.
//!
//! # Why this is a pixel witness, not a proxy (AP#15 BINDING)
//!
//! Per the Phase-4.4 pixel-witness BINDING, this drives a PRODUCTION-SHAPE
//! frame — `WidgetApp::new_once(Box<dyn Widget>)` → `HeadlessHarness::new(app,
//! size)` → `harness.tick_n(…)` → `App::draw` → `Runtime::tick` →
//! `paint_subtree` — exactly the seam `disclosure_group_painted_frame.rs`
//! uses, and NEVER `open_secondary_window`. The two children are
//! background-filled `Container`s painted in two distinct, unmistakable
//! solid colors (RED leading / BLUE trailing). The witness then reads RGBA
//! back off the Skia surface and asserts on the RENDERED STRUCTURE — the
//! actual painted rects — NOT a return value, NOT a layout-struct field,
//! NOT "the child's `paint` fired":
//!
//!   1. the leading region paints its RED color (non-background) AND does
//!      NOT contain the trailing BLUE — the leading child really occupies
//!      its own sub-rect;
//!   2. the trailing region paints its BLUE color (non-background) AND does
//!      NOT contain the leading RED — the trailing child really occupies a
//!      DIFFERENT sub-rect;
//!   3. the two color regions are non-overlapping and split near the
//!      configured fraction — i.e. they are two side-by-side rects in ONE
//!      frame, not one rect / one stacked pair / one active-one-blank.
//!
//! A `SplitView` that compiled but laid only the leading child (trailing
//! never positioned), or stacked both into the same rect, or painted only
//! one "active" region, would satisfy a source-presence floor yet FAIL
//! every assertion here — that is the green-but-broken gap the doctrine
//! guards against.
//!
//! # Greenability (Phase-4.8 lesson — traced END-TO-END)
//!
//! The planned P4.7.9a-0 wiring reaches every observable above:
//! `SplitView` is a layout widget; in its `Widget::layout` it splits its
//! own assigned rect into a leading sub-rect `[0, frac*W)` and a trailing
//! sub-rect `[frac*W, W)` (Horizontal) and lays each child into its
//! sub-rect; in `Renderable::paint` it paints each child translated into
//! its sub-rect; and it pushes both children through `Widget::children` so
//! `Runtime::paint_subtree` walks both. Each child here is a
//! `container().background(Paint::Solid(color))`, whose paint body fills
//! its WHOLE layout rect with `color` (the same `fill_rrect` the P3.5.3
//! container-background witness pins) — so once each child is laid into a
//! distinct sub-rect, that sub-rect fills with that child's color and the
//! pixel reads below go GREEN. No band-aid (a non-overlapping single-rect
//! fill, or an active-only paint) can satisfy BOTH the "leading is RED, not
//! BLUE" AND "trailing is BLUE, not RED" assertions simultaneously.
//!
//! # AP#18 revert-replay note
//!
//! If P4.7.9a-0 is reverted (the `SplitView` symbol removed / its
//! two-region layout deleted), re-applying the `#![cfg(any())]` quarantine
//! returns this file to its build-only-failure state, and the next
//! re-landing must re-un-gate it; the runtime assertions are the
//! replay-stable proof that the two-region layout exists.
//!
//! # DO NOT delete or `#[ignore]` this witness.
//! It is the registered RED artifact for P4.7.9a-0. Registry →
//! `docs/build/phase4.7/INDEX.md`.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widget::WidgetApp;
use openapp_widgets::Styled;
use openapp_widgets::{container, Orientation, Splitter};

/// Logical-pixel size of the test window. Wide enough that a 0.5 split
/// gives each region a comfortable band to sample, with a generous gutter
/// around the split seam so we never sample a boundary/handle pixel.
const WINDOW_SIZE: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// Light-theme window-clear color (the platform default; identical to the
/// `disclosure_group_painted_frame.rs` constant). Any region that the
/// SplitView never lays a child into reads as THIS color.
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// Leading child fill — saturated RED, unmistakably distinct from both the
/// window-clear and the trailing fill.
const LEADING_RGB: (u8, u8, u8) = (0xE0, 0x10, 0x10);
const LEADING_RGBA: [u8; 4] = [0xE0, 0x10, 0x10, 0xFF];

/// Trailing child fill — saturated BLUE, unmistakably distinct from both
/// the window-clear and the leading fill.
const TRAILING_RGB: (u8, u8, u8) = (0x10, 0x10, 0xE0);
const TRAILING_RGBA: [u8; 4] = [0x10, 0x10, 0xE0, 0xFF];

/// Build a production-shape `WidgetApp` whose root is a framework
/// `SplitView(leading, trailing)` with two background-filled `Container`
/// children, split 0.5 horizontally. Same constructor shape
/// (`WidgetApp::new_once(Box<dyn Widget>)`) every example + the disclosure
/// painted-frame witness uses.
fn build_split_app(fraction: f32) -> WidgetApp {
    let leading = container().background(Paint::Solid(Color::rgb(
        LEADING_RGB.0,
        LEADING_RGB.1,
        LEADING_RGB.2,
    )));
    let trailing = container().background(Paint::Solid(Color::rgb(
        TRAILING_RGB.0,
        TRAILING_RGB.1,
        TRAILING_RGB.2,
    )));
    let split = openapp_widget::build_arena::paint_build(|| {
        Splitter::new_boxed(vec![
            (leading).into_boxed_widget(),
            (trailing).into_boxed_widget(),
        ])
        .orientation(Orientation::Horizontal)
        .sizes(Signal::new(vec![fraction, 1.0 - (fraction)]))
    });
    let root = || WidgetApp::root(split);
    WidgetApp::new_once(root)
}

/// **P4.7.9a-0 — `SplitView` lays BOTH children into two distinct,
/// non-overlapping side-by-side rects in ONE frame.**
///
/// RED at HEAD: `SplitView` does not exist (build-only failure, gated out
/// above). When P4.7.9a-0 lands the framework `SplitView` in
/// `sidebar.rs`, this drives a production frame and asserts the rendered
/// two-region structure via real painted pixels.
#[test]
fn split_view_paints_two_distinct_non_overlapping_regions() {
    common::on_main(|| {
        // 0.5 split → leading occupies the left half [0, 200) (logical),
        // trailing the right half [200, 400) (logical). At scale_factor=1
        // physical == logical for the default headless harness.
        let app = openapp_widget::build_arena::paint_build(|| build_split_app(0.5));
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        // Drive a few frames so first-frame registration side-effects
        // settle and the painter has written the framebuffer (same drive
        // depth as the disclosure painted-frame witness).
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (phys_w, phys_h) = harness.physical_size();
        // Sample BANDS well inside each half, with a wide gutter around the
        // x = W/2 seam so we never read a boundary / drag-handle pixel.
        let mid_y_lo: u32 = phys_h / 4;
        let mid_y_hi: u32 = (phys_h * 3) / 4;
        // Leading band: x in [10%, 40%] of width (deep inside the left half).
        let lead_x_lo: u32 = phys_w / 10;
        let lead_x_hi: u32 = (phys_w * 4) / 10;
        // Trailing band: x in [60%, 90%] of width (deep inside the right half).
        let trail_x_lo: u32 = (phys_w * 6) / 10;
        let trail_x_hi: u32 = (phys_w * 9) / 10;

        // ── Observation 1: the LEADING region is painted RED, not clear. ──
        let leading_has_red = harness.count_non_background_pixels(
            lead_x_lo,
            mid_y_lo,
            lead_x_hi,
            mid_y_hi,
            WINDOW_CLEAR,
            24,
        );
        assert!(
            leading_has_red > 0,
            "WIDGETS.md §26: SplitView's LEADING child must be laid into the \
             left region and paint it. The leading band x=[{lead_x_lo},{lead_x_hi}) \
             y=[{mid_y_lo},{mid_y_hi}) contained ZERO non-background pixels \
             (window-clear={WINDOW_CLEAR:?}). If RED: SplitView::layout never \
             positioned the leading child, or paint skipped it — the two-region \
             layout is absent."
        );

        // ── Observation 2: the TRAILING region is painted BLUE, not clear. ─
        let trailing_has_blue = harness.count_non_background_pixels(
            trail_x_lo,
            mid_y_lo,
            trail_x_hi,
            mid_y_hi,
            WINDOW_CLEAR,
            24,
        );
        assert!(
            trailing_has_blue > 0,
            "WIDGETS.md §26: SplitView's TRAILING child must be laid into the \
             RIGHT region and paint it. The trailing band x=[{trail_x_lo},{trail_x_hi}) \
             y=[{mid_y_lo},{mid_y_hi}) contained ZERO non-background pixels \
             (window-clear={WINDOW_CLEAR:?}). If RED: SplitView positioned only the \
             leading child (single-region / active-only layout), so the trailing \
             half is blank window-clear — the two-region layout is absent."
        );

        // ── Observation 3: the two regions are DISTINCT (RED ≠ BLUE) and ──
        //    NON-OVERLAPPING. We pin the actual colors per side and prove
        //    that the leading band is RED-not-BLUE and the trailing band is
        //    BLUE-not-RED. A band-aid that stacked both children into the
        //    same rect, or painted one color across the whole frame, fails
        //    AT LEAST one of these.
        let leading_is_red = harness.count_non_background_pixels(
            lead_x_lo,
            mid_y_lo,
            lead_x_hi,
            mid_y_hi,
            LEADING_RGBA,
            24,
        );
        let leading_is_blue = harness.count_non_background_pixels(
            lead_x_lo,
            mid_y_lo,
            lead_x_hi,
            mid_y_hi,
            TRAILING_RGBA,
            24,
        );
        // "non-background relative to LEADING_RGBA" == 0 means the band is
        // (mostly) the leading color; relative to TRAILING_RGBA it is mostly
        // non-trailing — i.e. it is NOT blue.
        assert!(
            leading_is_red < leading_is_blue,
            "WIDGETS.md §26: the LEADING region must paint the LEADING child's \
             color (RED {LEADING_RGBA:?}), NOT the trailing child's color \
             (BLUE {TRAILING_RGBA:?}). In the leading band, pixels-differing-from-RED \
             ({leading_is_red}) was NOT < pixels-differing-from-BLUE ({leading_is_blue}), \
             which means the leading region is painted blue / both children landed in \
             the SAME rect (stacked, not split)."
        );

        let trailing_is_blue = harness.count_non_background_pixels(
            trail_x_lo,
            mid_y_lo,
            trail_x_hi,
            mid_y_hi,
            TRAILING_RGBA,
            24,
        );
        let trailing_is_red = harness.count_non_background_pixels(
            trail_x_lo,
            mid_y_lo,
            trail_x_hi,
            mid_y_hi,
            LEADING_RGBA,
            24,
        );
        assert!(
            trailing_is_blue < trailing_is_red,
            "WIDGETS.md §26: the TRAILING region must paint the TRAILING child's \
             color (BLUE {TRAILING_RGBA:?}), NOT the leading child's color \
             (RED {LEADING_RGBA:?}). In the trailing band, pixels-differing-from-BLUE \
             ({trailing_is_blue}) was NOT < pixels-differing-from-RED ({trailing_is_red}), \
             which means the trailing region is painted red / the leading child \
             overflowed the whole frame (no two-region split)."
        );
    });
}

/// **P4.7.9a-0 — the `split(fraction)` honors the requested proportion:**
/// a 0.25 split puts the leading/trailing color BOUNDARY left-of-center,
/// proving the regions are laid by the fraction (not a fixed 50/50 that
/// ignores `split`). This is the falsifiability guard against a SplitView
/// that "paints two halves" but ignores the configured fraction.
#[test]
fn split_view_split_fraction_moves_the_region_boundary() {
    common::on_main(|| {
        // 0.25 split → leading occupies the left quarter [0, 100) logical,
        // trailing the right three-quarters [100, 400) logical. Therefore
        // x ≈ 60% of width is in the TRAILING (BLUE) region, where a 50/50
        // split would still be LEADING (RED). Sampling there discriminates.
        let app = openapp_widget::build_arena::paint_build(|| build_split_app(0.25));
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (phys_w, phys_h) = harness.physical_size();
        let y_lo: u32 = phys_h / 4;
        let y_hi: u32 = (phys_h * 3) / 4;
        // A narrow column at x ≈ 60% of the width: trailing under 0.25,
        // would be leading under 0.5 — the discriminating sample.
        let probe_x_lo: u32 = (phys_w * 58) / 100;
        let probe_x_hi: u32 = (phys_w * 62) / 100;

        let probe_is_blue = harness.count_non_background_pixels(
            probe_x_lo,
            y_lo,
            probe_x_hi,
            y_hi,
            TRAILING_RGBA,
            24,
        );
        let probe_is_red = harness.count_non_background_pixels(
            probe_x_lo,
            y_lo,
            probe_x_hi,
            y_hi,
            LEADING_RGBA,
            24,
        );
        assert!(
            probe_is_blue < probe_is_red,
            "WIDGETS.md §26: SplitView::split(0.25) must move the leading/trailing \
             boundary to ~25% of the width, so x≈60% falls in the TRAILING (BLUE) \
             region. At x=[{probe_x_lo},{probe_x_hi}) the band was NOT blue \
             (pixels-differing-from-BLUE {probe_is_blue} not < pixels-differing-from-RED \
             {probe_is_red}). If RED: the SplitView ignored `split(fraction)` and laid a \
             fixed 50/50 (x≈60% would then read RED)."
        );
    });
}
