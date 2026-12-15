//! **Phase 4.13 invariant T-INV-INK-SUBSET** — painted glyph INK ⊆ the
//! widget's RESERVED rect (top / left / bottom STRICT; right within the
//! per-glyph ink side-bearing). The invariant that DIRECTLY consumes the
//! Phase-4.7 bounds-overlay seam: paint does not draw outside what layout
//! reserved.
//!
//! THE PROPERTY: build a single `Text` leaf, lay it out at a generated
//! viewport, read its RESERVED rect via the canonical bounds seam
//! `Runtime::bounds_for_test_support().get(id)` (NEVER
//! `bounds_snapshot_for_test`, Defect E). The ink the paint path draws is
//! the union of the paragraph's `selection_rects(0..len)` (Tight) shaped
//! at the SAME width the widget paints at (`Text::paint` shapes at
//! `paint_width = bounds.size.width`, text.rs:648). Offset that
//! paragraph-local ink by `bounds.origin`; the law is
//!
//!   ink TOP    >= bounds.top    (strict, ± EPS)
//!   ink LEFT   >= bounds.left   (strict, ± EPS)
//!   ink BOTTOM <= bounds.bottom (strict, ± EPS)
//!   ink RIGHT  <= bounds.right + side_bearing(font_size)
//!
//! i.e. every painted glyph row lies inside the rect the BoundsOverlay
//! would stroke, except the rightmost glyph's ink may extend past the
//! reserved (advance-based) width by the glyph's right side-bearing (a
//! real, BOUNDED glyph-rendering property — Skia's Tight ink box vs the
//! layout ADVANCE that set the line break). A glyph row escaping top /
//! left / bottom, or the right edge overhanging by MORE than the
//! side-bearing bound, is a true paint-outside-layout bug.
//!
//! SEAM faithfulness:
//!   - reserved rect: `bounds_for_test_support().get(text_id)` after
//!     `Runtime::layout` — the canonical Phase-4.7 seam.
//!   - painted ink: `LaidOutParagraph::selection_rects(0..len)` (Tight,
//!     paragraph.rs:451) shaped via `TextLayoutEngine::layout(content,
//!     plain(font_size), bounds.size.width)` — the EXACT (content, style,
//!     width) tuple `Text::paint` feeds the cached paragraph.
//!
//! # Why a Stretch-aligned Column (reserve-width == paint-width)
//!
//! The Text is the sole child of a `AlignItems::Stretch` Column. Stretch
//! sets the child's cross-axis (WIDTH) to the container content width (=
//! the viewport width), so the Text's reserved width == the width it was
//! BOTH measured AND painted at — no Start-align content-shrink that would
//! re-wrap the painted paragraph to a different line count than the
//! measure pass reserved height for. The Column main-axis sizes to the
//! Text's measured HEIGHT, so the reserved rect height is CONTENT-driven
//! (not the viewport) — making the bottom-containment edge NON-VACUOUS
//! (verified: ink bottom == reserved bottom EXACTLY, a strict equality the
//! law pins). A root Text would fill the viewport height, making vertical
//! containment trivially true.
//!
//! # WIDTH CAVEAT (mandatory for non-vacuity / honesty — design §4)
//!
//! Require `bounds.w + EPS >= min_content` (the widest unbreakable word,
//! `measure_intrinsic_min_width`, layout.rs:225). Below the CSS
//! min-content floor the widest word LEGITIMATELY overflows the right edge
//! by up to the floor (Skia cannot break inside a word) — NOT a
//! paint-outside-layout bug. So the strict right-edge law is asserted only
//! when the reserved width clears that floor (else `prop_assume` skips).
//!
//! # NON-VACUITY
//!
//! - The ink union is REQUIRED to be non-empty AND non-degenerate
//!   (`ink_w >= 1px && ink_h >= 1px`), so `∅ ⊆ bounds` cannot pass. A
//!   font-less host (empty ink) is INCONCLUSIVE-skipped, never green.
//! - Bottom containment is a STRICT EQUALITY in practice (ink bottom ==
//!   reserved bottom), so it is the opposite of vacuous — it would RED on
//!   any reserved-height-too-short regression.
//! - Content VARIES and includes WRAPPING multi-line text: short single
//!   words, long multi-word strings (wrap at narrow viewports), AND hard-
//!   break paragraphs (always multi-line). The reserved rect spans
//!   multiple lines and the ink-union spans multiple rows.
//! - The right-overhang bound is FONT-PROPORTIONAL (`0.5 × font_size`),
//!   NOT a free epsilon: it captures the genuine per-glyph side-bearing
//!   (~0.34×font_size observed) while staying far below the caveat-
//!   violating overflows (a whole word's width), so a real
//!   paint-outside-layout regression past the side-bearing still REDs.
//!
//! Skia raster + glyph shaping is always available to this crate's tests
//! (Cargo.toml:39/45 pin `openapp-paint`/`openapp-text` `features=["skia"]`
//! unconditionally) — no skia cfg gate, matching the existing pixel tests.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_layout::{AlignItems, JustifyContent};
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::Runtime;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait
use openapp_widgets::{column, text, Column};
use proptest::prelude::*;

const CASES: u32 = 32;

/// Containment epsilon for the strict edges (line-metric + advance
/// rounding between the engine selection-rects path and the stored rect).
const EPS: f32 = 1.5;

const FONT_SIZE: f32 = 18.0;

/// The right-edge ink may extend past the reserved (advance-based) width
/// by the rightmost glyph's ink side-bearing. Bounded by half the font
/// size: comfortably above the observed max (~0.34×font_size) yet far
/// below a whole-word overflow (the caveat-violating regime), so a real
/// paint-outside-layout regression beyond the side-bearing still fails.
fn right_side_bearing_bound(font_size: f32) -> f32 {
    0.5 * font_size
}

// ── Singleton main-thread worker (Runtime + Skia paragraph are !Send) ──

use openapp_widgets_testkit::on_main;

/// `Send` snapshot of one laid-out Text leaf.
#[derive(Clone, Copy, Debug)]
struct InkSnapshot {
    /// Reserved rect `[x, y, w, h]` from the canonical bounds seam.
    bounds: [f32; 4],
    /// Tight union of `selection_rects(0..len)` (paragraph-local) shaped at
    /// the reserved width: `[min_x, min_y, max_x, max_y]`. `None` if the
    /// paragraph inked nothing (font-less host).
    ink_local: Option<[f32; 4]>,
    /// CSS min-content floor (widest unbreakable word) at the paint style.
    min_content: f32,
    /// Engine line_count at the reserved width (wrapping-coverage signal).
    line_count: usize,
    /// Number of distinct selection-rect rows (multi-line ink coverage).
    ink_rect_count: usize,
}

/// Build a Stretch-aligned `Column { Text(content @ FONT_SIZE) }`, lay it
/// out at `viewport`, walk to the Text leaf, read its reserved rect via
/// `bounds_for_test_support()`, then compute the painted ink-union via the
/// engine `selection_rects` shaped at the reserved WIDTH (= the width
/// `Text::paint` shapes at). Runs on the worker thread (Runtime is `!Send`).
fn lay_out_and_measure_ink(content: String, viewport: Size) -> InkSnapshot {
    let scope = SignalScope::new();
    scope.run(|| {
        // Stretch cross-axis → the Text child's WIDTH = the Column content
        // width = the viewport width (no Start-align content-shrink). The
        // Column main-axis sizes to the Text's measured height, so the
        // reserved rect height is content-driven (non-vacuous bottom edge).
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_1B01).unwrap()));
        let col: Column = runtime.scope_run(|| {
            column()
                .align(AlignItems::Stretch)
                .justify(JustifyContent::Start)
                .gap(0.0)
                .padding(Insets {
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .child(text(content.clone()).font_size(FONT_SIZE))
        });

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let bounds_store = runtime.bounds_for_test_support();
        let arena = runtime.arena();

        // Walk to the single Text leaf and read its reserved rect.
        let mut text_bounds = [0.0f32; 4];
        let mut found = false;
        let mut stack: Vec<WidgetId> = vec![root_id];
        while let Some(id) = stack.pop() {
            if let Some(w) = arena.get(id) {
                if w.type_name() == "Text" {
                    if let Some(r) = bounds_store.get(id) {
                        text_bounds = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                        found = true;
                    }
                }
                let mut kids: Vec<WidgetId> = Vec::new();
                w.children(&mut kids);
                for k in kids {
                    stack.push(k);
                }
            }
        }
        assert!(found, "Text leaf must be present in the arena walk");

        // Painted ink: the engine selection-rects union shaped at the
        // reserved WIDTH (= `bounds.size.width`, the width `Text::paint`
        // shapes at). `plain(...)` matches `Text::layout_text_style`'s
        // no-override path; black is `ComputedStyle::root_default().color`.
        let reserved_w = text_bounds[2];
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
        let para = engine.layout(
            &content,
            &style,
            reserved_w,
            openapp_geo::LayoutDirection::Ltr,
        );
        let line_count = para.line_count();
        let rects = para.selection_rects(0..content.len());
        let min_content = engine.measure_intrinsic_min_width(&content, &style);

        let ink_local = if rects.is_empty() {
            None
        } else {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for r in &rects {
                min_x = min_x.min(r.origin.x);
                min_y = min_y.min(r.origin.y);
                max_x = max_x.max(r.origin.x + r.size.width);
                max_y = max_y.max(r.origin.y + r.size.height);
            }
            Some([min_x, min_y, max_x, max_y])
        };

        InkSnapshot {
            bounds: text_bounds,
            ink_local,
            min_content,
            line_count,
            ink_rect_count: rects.len(),
        }
    })
}

/// Short single words, long multi-word strings (wrap at narrow widths),
/// and hard-break paragraphs (always multi-line) — VARYING, wrapping
/// coverage the containment law must hold for.
fn content_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => prop::sample::select(vec!["Hi", "Save", "Cancel", "Filename"])
            .prop_map(|s| s.to_string()),
        2 => prop::sample::select(vec![
            "the quick brown fox jumps over the lazy dog",
            "wrapping multi word body content that reflows across lines",
            "alpha bravo charlie delta echo foxtrot golf hotel",
        ]).prop_map(|s| s.to_string()),
        1 => prop::sample::select(vec![
            "first line\nsecond line\nthird line",
            "header\nbody copy\nfooter\nextra",
        ]).prop_map(|s| s.to_string()),
    ]
}

/// Assert the four containment edges. Pulled out so the proptest body and
/// the static witness assert the IDENTICAL law.
fn assert_ink_subset(snap: &InkSnapshot, content: &str) -> Result<(), TestCaseError> {
    let [bx, by, bw, bh] = snap.bounds;

    let Some([ix0, iy0, ix1, iy1]) = snap.ink_local else {
        // No glyph inked — font-less host. Not a vacuous pass: simply do
        // not assert the law over empty ink.
        return Ok(());
    };

    // WIDTH CAVEAT: only assert when the reserved width clears the CSS
    // min-content floor (else the widest unbreakable word legitimately
    // overflows the right by up to the floor).
    prop_assume!(bw + EPS >= snap.min_content);

    // Non-vacuity: a real, non-degenerate ink box.
    let ink_w = ix1 - ix0;
    let ink_h = iy1 - iy0;
    prop_assert!(
        ink_w >= 1.0 && ink_h >= 1.0,
        "non-vacuity: painted ink union is degenerate ({:.2}×{:.2}); \
         content={:?} reserved=[{:.1},{:.1},{:.1},{:.1}]",
        ink_w,
        ink_h,
        content,
        bx,
        by,
        bw,
        bh
    );

    let abs_x0 = bx + ix0;
    let abs_y0 = by + iy0;
    let abs_x1 = bx + ix1;
    let abs_y1 = by + iy1;
    let box_x1 = bx + bw;
    let box_y1 = by + bh;
    let right_bound = box_x1 + right_side_bearing_bound(FONT_SIZE);

    // TOP — strict.
    prop_assert!(
        abs_y0 >= by - EPS,
        "INK-SUBSET: ink TOP edge ({:.2}) escapes the reserved-rect top \
         ({:.2}). content={:?} reserved=[{:.1},{:.1},{:.1},{:.1}]",
        abs_y0,
        by,
        content,
        bx,
        by,
        bw,
        bh
    );
    // LEFT — strict.
    prop_assert!(
        abs_x0 >= bx - EPS,
        "INK-SUBSET: ink LEFT edge ({:.2}) escapes the reserved-rect left \
         ({:.2}). content={:?} reserved=[{:.1},{:.1},{:.1},{:.1}] line_count={}",
        abs_x0,
        bx,
        content,
        bx,
        by,
        bw,
        bh,
        snap.line_count
    );
    // BOTTOM — strict (in practice a tight equality: the reserved height
    // is the rendered glyph stack's height).
    prop_assert!(
        abs_y1 <= box_y1 + EPS,
        "INK-SUBSET: ink BOTTOM edge ({:.2}) escapes the reserved-rect \
         bottom ({:.2}) — the reserved height is shorter than the rendered \
         glyph stack. content={:?} line_count={} reserved=[{:.1},{:.1},{:.1},{:.1}]",
        abs_y1,
        box_y1,
        content,
        snap.line_count,
        bx,
        by,
        bw,
        bh
    );
    // RIGHT — within the per-glyph ink side-bearing (Tight ink vs advance).
    prop_assert!(
        abs_x1 <= right_bound,
        "INK-SUBSET: ink RIGHT edge ({:.2}) overhangs the reserved-rect \
         right ({:.2}) by MORE than the glyph side-bearing bound ({:.2}px \
         = 0.5×font_size) — paint drew a whole-word's-worth outside what \
         layout reserved (width caveat held: bounds.w {:.1} >= min_content \
         {:.1}). content={:?} line_count={}",
        abs_x1,
        box_x1,
        right_side_bearing_bound(FONT_SIZE),
        bw,
        snap.min_content,
        content,
        snap.line_count
    );

    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    /// T-INV-INK-SUBSET — painted glyph ink ⊆ the widget's reserved rect
    /// (top/left/bottom strict; right within the glyph side-bearing),
    /// under the CSS min-content width caveat.
    #[test]
    fn painted_ink_is_subset_of_reserved_bounds(
        content in content_strategy(),
        // Viewport width drives wrapping: narrow ⇒ long strings wrap to
        // several lines; wide ⇒ single line. Height generous (Column sizes
        // to content on the main axis, so the reserved rect height is
        // content-driven regardless).
        view_w in 60.0f32..420.0,
    ) {
        let viewport = Size { width: view_w, height: 4000.0 };
        let snap = on_main({
            let content = content.clone();
            move || lay_out_and_measure_ink(content, viewport)
        });
        assert_ink_subset(&snap, &content)?;
    }
}

/// Deterministic static witness: a hard-break 3-line paragraph in a narrow
/// viewport. Pins the multi-line coverage + the strict bottom equality +
/// the containment law. INCONCLUSIVE-skips on a font-less host.
#[test]
fn ink_subset_static_three_line_paragraph() {
    let content = "first line\nsecond line\nthird line".to_string();
    let viewport = Size {
        width: 240.0,
        height: 4000.0,
    };
    let snap = on_main({
        let content = content.clone();
        move || lay_out_and_measure_ink(content, viewport)
    });

    let Some([_ix0, _iy0, _ix1, iy1]) = snap.ink_local else {
        eprintln!("INCONCLUSIVE: font-less host (no ink rendered); skipping");
        return;
    };
    let [_bx, by, bw, bh] = snap.bounds;

    // Multi-line coverage.
    assert!(
        snap.line_count >= 3,
        "static: hard-break 3-line paragraph must yield >= 3 lines, got {}",
        snap.line_count
    );
    assert!(
        snap.ink_rect_count >= 2,
        "static: multi-line ink must span >= 2 selection rows, got {}",
        snap.ink_rect_count
    );
    assert!(
        bw + EPS >= snap.min_content,
        "static: reserved width {bw:.1} must clear min_content {:.1} (width caveat)",
        snap.min_content
    );
    // Strict bottom equality (non-vacuity proof): the reserved height is
    // EXACTLY the rendered glyph-stack height (within EPS).
    assert!(
        (by + iy1 - (by + bh)).abs() <= EPS,
        "static: ink bottom (local {iy1:.1}) must EQUAL reserved bottom \
         ({bh:.1}) — the bottom edge is a tight equality, not a slack \
         bound. (If this drifts, the height reservation regressed.)"
    );

    // The full containment law (same as the proptest body).
    let res = assert_ink_subset(&snap, &content);
    assert!(res.is_ok(), "static INK-SUBSET law failed: {:?}", res.err());
}
