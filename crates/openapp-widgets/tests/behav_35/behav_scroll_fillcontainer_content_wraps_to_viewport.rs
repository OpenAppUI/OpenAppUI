//! **scroll-text-wrap — a wrapping `Text` inside a vertical `scroll_area`
//! WRAPS to the viewport, even through a `FillContainer` wrapper.**
//!
//! AP#15 behavioral witness for the feed-reader reading-pane bug: a wrapping
//! paragraph placed inside a DEFAULT (vertical, `horizontal == false`)
//! `scroll_area` must reflow to the viewport width, not run off on one line and
//! clip. A pre-existing witness
//! (`behav_scroll_optin_default_column_fills_viewport_width`) already proves the
//! DIRECT shape `scroll_area(column(text))`; THIS one proves it survives a
//! `FillContainer` wrapper — the taffy contribution of `Container` /
//! `Dynamic` / `ReactiveBranch` — between the `scroll_area` and the text, which
//! is what feed-reader actually used (`scroll_area(dynamic(sel, |_| column))`).
//!
//! # Root cause the fix closes
//!
//! A `FillContainer` is a flex **Row** with `size: Auto`. Solved DETACHED as
//! the scroll content root, its single child sits on the Row's MAIN (X) axis,
//! measured at MAX-CONTENT (unbounded) → the Auto container grows to the child's
//! one-line width (≈1111px for the fixture) and the `Definite(vp_w)` AVAILABLE
//! budget is ignored — no parent hands it a definite cross size the way normal
//! flow would. The fix pins the `horizontal == false` content-root node's
//! `size.width`/`max_size.width` to `vp_w` (`shadow.rs` content-root solve, the
//! FillContainer twin of the G13 Card B no-hook-leaf re-stamp), so the Row's
//! main axis is bounded, `flex_shrink 1` resolves the over-long child down to
//! `vp_w`, and Taffy re-measures the shrunk `Text` → it wraps.
//!
//! # Arms (band-aid-immune)
//!
//! For each of four content-root shapes under the SAME 200px vertical
//! `scroll_area`:
//!  - **WIDTH BOUNDED** — `content.width ≤ viewport.width + 1` (no phantom
//!    horizontal range; `max_x ≡ 0`). RED at HEAD for the wrapper shapes:
//!    `content.width ≈ 1111 ≫ 200`.
//!  - **HEIGHT GROWN** — `content.height > 3 × single_line_height` (the
//!    paragraph WRAPPED into many lines). This is the anti-clip arm: a "fix"
//!    that merely CLAMPS the width but clips the one-line text leaves the height
//!    at ~1 line and FAILS here, so the pair cannot be band-aided by width
//!    clamping alone. `single_line_height` is measured live from a one-word
//!    `scroll_area(text("Word"))`, so the threshold is font/DPI-independent.
//!
//! Shape A (bare `column`) is the KNOWN-GOOD control (already blessed
//! elsewhere) — it guards against a broken harness making every shape look
//! fixed. Shapes B/C/D are the previously-broken `FillContainer` wrappers.
//!
//! A frame-dump of Shape B is written for the house "framedump-verify UI" rule.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-scrollwrap \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_fillcontainer_content_wraps_to_viewport
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{dynamic, Runtime, Widget};
use openapp_widgets::{column, container, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// A long sentence WITH break opportunities (spaces). Its full one-line natural
/// width (≈1111px) far exceeds the 200px viewport, but it WRAPS to the viewport
/// width when the content root receives a definite width budget. Identical to
/// the pre-existing default-column witness's fixture (the discriminator between
/// one-line and wrapped).
const LONG_WRAPPING_SENTENCE: &str = "The quick brown fox jumps over the lazy \
     dog while the industrious beavers construct an elaborate dam across the \
     rushing mountain stream near the ancient forest clearing at dawn";

/// Diagnostic frame-dump directory (`OPENAPP_DUMP_DIR` or the OS temp dir; Windows-port Wave 0, dev-09).
fn dump_dir() -> std::path::PathBuf {
    openapp_platform::headless::dump_dir("behav_scroll_fillcontainer_content_wraps_to_viewport")
}

/// Build `scroll_area(build_root())` (DEFAULT — NO `.horizontal(true)`), drive
/// one connected layout + paint pass at the 200px viewport, and return the
/// SOLVED `(content_width, content_height, viewport_width)` off the controller
/// plus the drained surface (for the frame-dump).
fn measure<W: Widget + 'static>(
    tag: u64,
    build_root: impl FnOnce() -> W,
) -> (f32, f32, f32, skia_safe::Surface) {
    let controller = ScrollController::new();
    let observer = controller.clone();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(tag).unwrap()));
    let area = runtime.scope_run(|| scroll_area(build_root()).with_controller(controller));

    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);

    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    runtime.layout(VIEWPORT);
    runtime.paint(&mut painter);
    let surface = openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");

    let content = observer.content_size_signal().get();
    let vp = observer.viewport_size_signal().get();
    (content.width, content.height, vp.width, surface)
}

/// Assert one shape's content wrapped: width bounded to the viewport AND height
/// grown past a single line (so a width-only clamp that clips cannot pass).
#[track_caller]
fn assert_wrapped(shape: &str, content_w: f32, content_h: f32, vp_w: f32, single_line_h: f32) {
    eprintln!(
        "[{shape}] content = {content_w:.1} x {content_h:.1}  viewport.width = {vp_w:.1}  \
         (single line = {single_line_h:.1})"
    );
    // WIDTH BOUNDED — no phantom horizontal scroll range.
    assert!(
        content_w <= vp_w + 1.0,
        "{shape}: a wrapping paragraph in a DEFAULT (vertical) scroll_area must \
         NOT overflow the viewport width — content.width ({content_w}) must be \
         ≤ viewport.width ({vp_w}) + 1. content.width ≫ viewport.width means the \
         FillContainer wrapper laid the text out on ONE line at unbounded width \
         (the reported clip). overflow = {}.",
        content_w - vp_w,
    );
    // HEIGHT GROWN — the paragraph actually WRAPPED (anti-clip arm).
    assert!(
        content_h > 3.0 * single_line_h,
        "{shape}: the paragraph must WRAP into multiple lines, not clip on one \
         line — content.height ({content_h}) must exceed 3× the single-line \
         height ({single_line_h} → threshold {}). A height at ~1 line means the \
         width was clamped but the text was CLIPPED, not reflowed.",
        3.0 * single_line_h,
    );
}

#[test]
fn wrapping_text_wraps_through_fillcontainer_wrappers_in_vertical_scroll() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Single-line baseline — a one-word content that never wraps. Its
            // solved height is one text line; the anti-clip arm asserts each
            // paragraph shape is > 3× taller than this.
            let (_bw, single_line_h, _bvp, _bs) = measure(0x5C01B00, || text("Word"));
            assert!(
                single_line_h > 0.0 && single_line_h < 60.0,
                "fixture/vacuity: a one-word single line should have a small \
                 positive height; got {single_line_h}"
            );

            // ── Shape A — CONTROL: bare column (already blessed elsewhere). ──
            let (aw, ah, avp, _as) =
                measure(0x5C01A01, || column().child(text(LONG_WRAPPING_SENTENCE)));
            assert_wrapped(
                "SHAPE A scroll_area(column(text))",
                aw,
                ah,
                avp,
                single_line_h,
            );

            // ── Shape B — feed-reader: dynamic(|_| column(text)). ──
            let (bw, bh, bvp, mut bs) = measure(0x5C01B01, || {
                dynamic(openapp_signals::derived(|| 0u8), (), |_, _| {
                    column().child(text(LONG_WRAPPING_SENTENCE))
                })
            });
            assert_wrapped(
                "SHAPE B scroll_area(dynamic(column(text)))",
                bw,
                bh,
                bvp,
                single_line_h,
            );
            // House "framedump-verify UI" rule — visual proof of the wrap.
            {
                let __w606_input_0 = &mut bs;
                let __w606_input_1 = "scroll_wrap_shape_b_dynamic_column";
                let surface: &mut skia_safe::Surface = __w606_input_0;
                let name: &str = __w606_input_1;
                let _ = openapp_paint::test_support::golden::write_surface_png(
                    surface,
                    &dump_dir().join(format!("{name}.png")),
                );
            };

            // ── Shape C — dynamic wrapping the Text leaf DIRECTLY. ──
            let (cw, ch, cvp, _cs) = measure(0x5C01C01, || {
                dynamic(openapp_signals::derived(|| 0u8), (), |_, _| {
                    text(LONG_WRAPPING_SENTENCE)
                })
            });
            assert_wrapped(
                "SHAPE C scroll_area(dynamic(text))",
                cw,
                ch,
                cvp,
                single_line_h,
            );

            // ── Shape D — Container (also a FillContainer) wrapping a column. ──
            let (dw, dh, dvp, _ds) = measure(0x5C01D01, || {
                container().body(column().child(text(LONG_WRAPPING_SENTENCE)))
            });
            assert_wrapped(
                "SHAPE D scroll_area(container(column(text)))",
                dw,
                dh,
                dvp,
                single_line_h,
            );
        });
    });
}
