//! ══════════════════════════════════════════════════════════════════════════
//! FT-10 (GR6 addendum, owner ruling 2026-07-28) — BEHAVIORAL proof of the
//! SheetView HEADER LABELS + GRIDLINES v1.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The owner overruled p7-7-51's "header labels are v0.2" deferral: a sheet must
//! READ as a spreadsheet, so v1 ships BOTH visible header labels AND
//! cell-boundary gridlines. This is the band-aid-immune companion to the
//! p7-7-50/51 witnesses — it drives the REAL `SheetView` paint through a
//! `MockPainter` and asserts REAL captured observables:
//!
//!   • GRIDLINES — thin `FillRect` hairlines whose boundary coordinates land
//!     EXACTLY on the visible track boundaries derived from the SAME
//!     `AxisMetrics`/`GridWindow` geometry the cells paint with, verified at the
//!     origin AND at a scrolled offset, across the frozen seam (exactly one line
//!     — no double, no gap), and after a real divider-drag column resize.
//!   • LABELS — the column-header band paints spreadsheet column letters
//!     (`A`,`B`,`C`, … and the bijective base-26 rollover `AA`/`AB`) and the
//!     row-header band paints 1-based row numbers (`1`,`2`, … and `101` when
//!     scrolled to row 100), each CENTERED over its track, honoring the frozen
//!     split (pinned labels stay put). The exact painted STRING is proven by
//!     matching the captured paragraph's `cache_key` (which fingerprints the
//!     `(text, size, color)` inputs) against a reference paragraph built from a
//!     known string — a size/position capture could not tell `A` from `B`.
//!
//! ── AP#18 revert-replay (recorded) ──────────────────────────────────────────
//! - Delete the gridline strokes (`paint_quadrant`'s right/bottom hairlines +
//!   the header-band separators + the leading frame) → NO thin `FillRect`s at
//!   the track boundaries → every gridline arm re-REDs.
//! - Delete the header-label `draw_paragraph`s (the two `paint_*_header_segment`
//!   label draws) → NO paragraph record matches the reference `A`/`1`/`AB`/`101`
//!   cache_key → every label arm re-REDs.
//! These two mechanisms are independent: reverting one leaves the other GREEN.

#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_grid::engine::Frozen;
use openapp_model::SparseGridModel;
use openapp_paint::test_support::mock::ParagraphRecord;
use openapp_paint::{PaintCacheKey, Paragraph};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::SignalScope;
use openapp_style::ComputedStyle;
use openapp_text::LaidOutParagraph;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter};
use openapp_widgets_testkit::{prepare_widget_geometry, refresh_widget_geometry};

// ── Constants — MUST mirror sheet_view.rs (the witness pins the exact geometry).
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const HEADER_LABEL_FONT_SIZE: f32 = 11.0;
const GRIDLINE_THICKNESS: f32 = 1.0;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// A `SheetView` sized viewport for the paint (matches the sibling witness).
fn bounds(w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

// ── Gridline collectors (the theme foreground hairline is emitted as a thin
//    FillRect; classify by aspect + the cell extent it spans). ────────────────

/// Body cell VERTICAL gridlines: `width ≈ GRIDLINE_THICKNESS`, `height ≈ CELL_H`
/// (so header-strip separators of `height == col_header_h` and the full-height
/// leading frame are excluded). Returns each line's boundary x = right edge.
fn body_vline_boundaries(m: &MockPainter) -> Vec<f32> {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| approx(r.size.width, GRIDLINE_THICKNESS) && approx(r.size.height, cell_h()))
        .map(|r| r.origin.x + r.size.width)
        .collect()
}

/// Body cell HORIZONTAL gridlines: `height ≈ GRIDLINE_THICKNESS`, `width ≈
/// CELL_W`. Returns each line's boundary y = bottom edge.
fn body_hline_boundaries(m: &MockPainter) -> Vec<f32> {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| approx(r.size.height, GRIDLINE_THICKNESS) && approx(r.size.width, CELL_W))
        .map(|r| r.origin.y + r.size.height)
        .collect()
}

/// `v` lands on the grid `origin + k*step` for some integer `k`.
fn on_grid(v: f32, origin: f32, step: f32) -> bool {
    let k = ((v - origin) / step).round();
    approx(origin + k * step, v)
}

// ── Label oracle: the exact cache_key a header label for `text` carries, given
//    the production label font size + the root-default theme foreground the mock
//    paints under. Two paragraphs from the same (text,size,color) compare equal.
fn label_key(text: &str) -> Option<PaintCacheKey> {
    let color = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
    LaidOutParagraph::from_simple_string(
        text,
        HEADER_LABEL_FONT_SIZE,
        color,
        openapp_geo::LayoutDirection::Ltr,
    )
    .cache_key()
}

/// Column-header label records — `origin.y` inside the top strip `[0, col_header_h)`.
fn col_header_labels(view: &SheetView, m: &MockPainter) -> Vec<ParagraphRecord> {
    let col_header_h = view.header_bands_for_test().1;

    m.paragraph_records()
        .iter()
        .filter(|r| r.origin.y >= 0.0 && r.origin.y < col_header_h)
        .cloned()
        .collect()
}

/// Row-header label records — `origin.x` inside the left strip `[0, row_header_w)`
/// and below the column-header band.
fn row_header_labels(view: &SheetView, m: &MockPainter) -> Vec<ParagraphRecord> {
    let row_header_w = view.header_bands_for_test().0;
    let col_header_h = view.header_bands_for_test().1;

    m.paragraph_records()
        .iter()
        .filter(|r| r.origin.x >= 0.0 && r.origin.x < row_header_w && r.origin.y >= col_header_h)
        .cloned()
        .collect()
}

/// Find a header-label record whose exact string matches `text` (cache_key).
fn find_label<'a>(labels: &'a [ParagraphRecord], text: &str) -> Option<&'a ParagraphRecord> {
    let key = label_key(text);
    assert!(
        key.is_some(),
        "reference label `{text}` must stamp a cache_key"
    );
    labels.iter().find(|r| r.cache_key == key)
}

// ── event dispatch helpers (for the resize-drag arm) ─────────────────────────
fn dispatch<W: Widget + ?Sized>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

// ════════════════════════════════════════════════════════════════════════════
// FEATURE B — GRIDLINES
// ════════════════════════════════════════════════════════════════════════════

// Gridlines land EXACTLY on the visible track boundaries at the origin.
#[test]
fn gridlines_on_track_boundaries_at_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
    let row_header_w = view.header_bands_for_test().0;
    let col_header_h = view.header_bands_for_test().1;

            view.controller().offset_for_test_set(openapp_geo::space::Point::new (  0.0,  0.0 ));  // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));

            let vxs = body_vline_boundaries(&m);
            let hys = body_hline_boundaries(&m);
            assert!(vxs.len() >= 3, "expected several vertical gridlines, got {vxs:?}");
            assert!(hys.len() >= 3, "expected several horizontal gridlines, got {hys:?}");
            // Every vertical line sits on a column boundary (row_header_w + k*CELL_W).
            for x in &vxs {
                assert!(
                    on_grid(*x, row_header_w, CELL_W),
                    "vertical gridline x={x} is not on a column boundary (base {row_header_w}, step {CELL_W})"
                );
            }
            // Every horizontal line sits on a row boundary (col_header_h + k*`cell_h()`).
            for y in &hys {
                assert!(
                    on_grid(*y, col_header_h, cell_h()),
                    "horizontal gridline y={y} is not on a row boundary (base {col_header_h}, step {})",
                    cell_h()
                );
            }
            // Concretely: the first three column boundaries are present.
            for c in 1..=3u32 {
                let want = row_header_w + c as f32 * CELL_W;
                assert!(
                    vxs.iter().any(|x| approx(*x, want)),
                    "missing vertical gridline at column-{c} boundary x={want}; got {vxs:?}"
                );
            }
        });
    });
}

// Under a scroll offset the lines still land on the track boundaries (no drift).
#[test]
fn gridlines_track_boundaries_under_scroll() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let row_header_w = view.header_bands_for_test().0;
            let col_header_h = view.header_bands_for_test().1;

            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(200.0, 40.0)); // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));

            let vxs = body_vline_boundaries(&m);
            let hys = body_hline_boundaries(&m);
            assert!(
                !vxs.is_empty() && !hys.is_empty(),
                "gridlines present under scroll"
            );
            // Column boundaries are now row_header_w - offset.x + k*CELL_W.
            for x in &vxs {
                assert!(
                    on_grid(*x, row_header_w - 200.0, CELL_W),
                    "scrolled vertical gridline x={x} drifted off the column boundary grid"
                );
            }
            for y in &hys {
                assert!(
                    on_grid(*y, col_header_h - 40.0, cell_h()),
                    "scrolled horizontal gridline y={y} drifted off the row boundary grid"
                );
            }
        });
    });
}

// Frozen pane: the frozen-column seam is a SINGLE line — no double-stroke, no gap.
#[test]
fn frozen_seam_single_line_no_double_no_gap() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new()).frozen(Frozen::new(0, 1));
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let row_header_w = view.header_bands_for_test().0;

            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(200.0, 0.0)); // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));

            // The seam sits at content_origin.x + one pinned column = 44 + 80.
            // The vertical seam is emitted as per-row hairline segments (one per
            // visible frozen-col cell) plus the column-header separator — that
            // stack of same-x segments IS the continuous seam line. The
            // "no double-stroke" property is that NO TWO segments overlap at the
            // same y; "no gap" is that at least the visible rows are covered.
            let seam = row_header_w + CELL_W;
            let mut seam_ys: Vec<f32> = m
                .calls
                .iter()
                .filter_map(|c| c.rect())
                .filter(|r| {
                    approx(r.size.width, GRIDLINE_THICKNESS)
                        && approx(r.origin.x + r.size.width, seam)
                })
                .map(|r| r.origin.y)
                .collect();
            assert!(
                seam_ys.len() >= 5,
                "the frozen seam at x={seam} must be covered (≥ the visible rows); got {} segments",
                seam_ys.len()
            );
            seam_ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for w in seam_ys.windows(2) {
                assert!(
                    (w[1] - w[0]).abs() > 0.5,
                    "double-stroke at the frozen seam: two hairlines overlap at y≈{} \
                     (the frozen band AND the body band both drew the seam)",
                    w[0]
                );
            }
            // The pinned frozen column stays put under the 200px scroll; the body
            // lines start PAST the seam (first body boundary ≈ 164, not 124).
            let body = body_vline_boundaries(&m);
            assert!(
                body.iter().all(|x| *x > seam + 1.0 || approx(*x, seam)),
                "no body gridline should fall between the seam and the first body \
                 boundary (a stray or double line): {body:?}"
            );
            // And the body lines are on the body grid (base = seam - offset + CELL_W).
            for x in body.iter().filter(|x| **x > seam + 1.0) {
                assert!(
                    on_grid(*x, row_header_w + CELL_W - 200.0, CELL_W),
                    "frozen body gridline x={x} drifted off the body column grid"
                );
            }
        });
    });
}

// A real divider-drag column resize moves the gridlines to the new widths.
#[test]
fn gridlines_track_column_resize() {
    const C: u32 = 2;
    const DELTA: f32 = 40.0;
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let b = bounds(600.0, 300.0);
            let _geometry = prepare_widget_geometry(&mut view, b);
            let row_header_w = view.header_bands_for_test().0;
            let col_header_h = view.header_bands_for_test().1;

            // Prepare geometry and paint, then drive the divider drag on
            // column C's trailing edge.
            refresh_widget_geometry(&view, b);
            let _ = paint_into_mock(&view, b);
            let press_x = row_header_w + ((C + 1) as f32) * CELL_W;
            let press_y = col_header_h * 0.5;
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = press_x;
                    let __w606_input_1 = press_y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x + DELTA;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x + DELTA;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            refresh_widget_geometry(&view, b);

            let m = paint_into_mock(&view, b);
            let vxs = body_vline_boundaries(&m);
            // Col C's trailing boundary shifted by +DELTA; every boundary past it
            // shifts too. Pre-resize col-2 boundary = 44+240 = 284 → now 324;
            // col-3 boundary 364 → 404.
            let want_c = row_header_w + (C + 1) as f32 * CELL_W + DELTA; // 324
            let want_next = want_c + CELL_W; // 404
            assert!(
                vxs.iter().any(|x| approx(*x, want_c)),
                "after a +{DELTA} resize of column {C}, its trailing gridline must move to \
                 x={want_c}; got {vxs:?}"
            );
            assert!(
                vxs.iter().any(|x| approx(*x, want_next)),
                "the column after the resized one must track to x={want_next}; got {vxs:?}"
            );
            // And the OLD (un-resized) boundary is gone.
            let old_c = row_header_w + (C + 1) as f32 * CELL_W; // 284
            assert!(
                !vxs.iter().any(|x| approx(*x, old_c)),
                "the pre-resize boundary x={old_c} must NOT survive the resize; got {vxs:?}"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// FEATURE A — HEADER LABELS
// ════════════════════════════════════════════════════════════════════════════

// The column-header band paints A, B, C … centered over each column.
#[test]
fn column_header_letters_centered_at_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let row_header_w = view.header_bands_for_test().0;

            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(0.0, 0.0)); // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));
            let labels = col_header_labels(&view, &m);

            for (c, text) in [(0u32, "A"), (1, "B"), (2, "C")] {
                let rec = find_label(&labels, text).unwrap_or_else(|| {
                    panic!("column-header band must paint `{text}` for column {c}; got {labels:?}")
                });
                // Centered over its column: label center == column center.
                let center = rec.origin.x + rec.intrinsic_size.width * 0.5;
                let col_center = row_header_w + c as f32 * CELL_W + CELL_W * 0.5;
                assert!(
                    approx(center, col_center),
                    "`{text}` must be centered over column {c} (center {col_center}); got {center}"
                );
            }
        });
    });
}

// The row-header band paints 1, 2, 3 … (1-based) centered in each row.
#[test]
fn row_header_numbers_at_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let col_header_h = view.header_bands_for_test().1;

            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(0.0, 0.0)); // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));
            let labels = row_header_labels(&view, &m);

            for (r, text) in [(0usize, "1"), (1, "2"), (2, "3")] {
                let rec = find_label(&labels, text).unwrap_or_else(|| {
                    panic!("row-header band must paint `{text}` for row {r}; got {labels:?}")
                });
                // In the right row band vertically.
                let row_top = col_header_h + r as f32 * cell_h();
                assert!(
                    rec.origin.y >= row_top - 0.5 && rec.origin.y < row_top + cell_h(),
                    "`{text}` must sit in row {r}'s band [{row_top}, {}); got y={}",
                    row_top + cell_h(),
                    rec.origin.y
                );
            }
        });
    });
}

// Bijective base-26 rollover: scrolled so columns 26/27 show, the band reads
// AA/AB (double letters), NOT single letters.
#[test]
fn column_letters_roll_over_to_double_when_scrolled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            // offset.x = 26*CELL_W puts column 26 ("AA") at the body's left edge.
            view.controller().offset_for_test_set(openapp_geo::space::Point::new (  26.0 * CELL_W,  0.0 ));  // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));
            let labels = col_header_labels(&view, &m);

            for text in ["AA", "AB"] {
                let rec = find_label(&labels, text).unwrap_or_else(|| {
                    panic!("scrolled column-header band must paint the rollover `{text}`; got {labels:?}")
                });
                assert_eq!(
                    rec.glyph_count, 2,
                    "`{text}` is a two-letter rollover label (glyph_count 2)"
                );
            }
            // The single-letter "A" (column 0) is scrolled out — it must NOT appear.
            assert!(
                find_label(&labels, "A").is_none(),
                "column 0 (`A`) is not in the scrolled window — no `A` label may appear: {labels:?}"
            );
        });
    });
}

// Scrolled row numbers match the VISIBLE window: scroll to row 100 → band shows
// 101-ish, not 1.
#[test]
fn row_numbers_match_scrolled_window() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(
                    // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
                    0.0,
                    100.0 * cell_h(),
                ));
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));
            let labels = row_header_labels(&view, &m);

            let rec = find_label(&labels, "101").unwrap_or_else(|| {
                panic!("scrolled to row 100, the row-header band must show `101`; got {labels:?}")
            });
            assert_eq!(rec.glyph_count, 3, "`101` is three glyphs");
            assert!(
                find_label(&labels, "1").is_none(),
                "row 0 (`1`) is scrolled out — no `1` label may appear: {labels:?}"
            );
        });
    });
}

// Frozen panes: a header label over a pinned column stays pinned under scroll.
#[test]
fn frozen_header_label_is_pinned() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new()).frozen(Frozen::new(0, 1));
            let _geometry = prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let row_header_w = view.header_bands_for_test().0;

            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(200.0, 0.0)); // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
            refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));
            let labels = col_header_labels(&view, &m);

            let rec = find_label(&labels, "A").unwrap_or_else(|| {
                panic!("the pinned frozen column's `A` header must still paint; got {labels:?}")
            });
            // Pinned: `A` sits at column-0 center (44 + 40 = 84), unmoved by the
            // 200px scroll (without pinning it would be at 84 - 200 = -116).
            let center = rec.origin.x + rec.intrinsic_size.width * 0.5;
            assert!(
                approx(center, row_header_w + CELL_W * 0.5),
                "the frozen `A` header must be PINNED at column-0 center {}; got {center}",
                row_header_w + CELL_W * 0.5
            );
        });
    });
}
