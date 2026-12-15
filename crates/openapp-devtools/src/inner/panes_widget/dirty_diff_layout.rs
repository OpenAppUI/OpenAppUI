//! [`DirtyDiffPaneWidget`](super::dirty_diff::DirtyDiffPaneWidget) layout +
//! paint helper — the pivot-grouping, cell-placement, chip-strip geometry,
//! and the `ctx.painter`-driving paint pass, kept apart from `dirty_diff.rs`.
//!
//! [`layout_dirty_diff_rows`] groups the attributions by the active pivot
//! (`ByWidget` / `BySignal`), then places each datum into a two-column row
//! and returns the drawable list ([`PlacedText`]). [`paint_dirty_diff`] is the
//! body of the pane's `Renderable::paint`, relocated verbatim. This is a pure
//! MOVE: the same BTreeMap grouping, the same per-row geometry, the same chip
//! strip, the same cell rects — relocated so the C13-panes-LOC-measured
//! `dirty_diff.rs` stays within budget while the pane renders byte-identically.
//! The right-column `signal_column_x` single-source-of-truth (the C14 token)
//! stays in `dirty_diff.rs`.

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_text::LaidOutParagraph;
use openapp_widget::PaintCtx;

use super::dirty_diff::{
    signal_column_x, CellKind, DirtyDiffCell, DirtyDiffPaneWidget, DirtyDiffPivot,
};

/// Header strip height (room for the pane label).
const HEADER_HEIGHT: f32 = 22.0;

/// Toggle row height (room for the pivot chip strip below the header).
const TOGGLE_HEIGHT: f32 = 24.0;

/// Per-row line height in logical pixels.
const ROW_HEIGHT: f32 = 18.0;

/// Row text font size.
const FONT_SIZE: f32 = 12.0;

/// Toggle-chip font size.
const TOGGLE_FONT_SIZE: f32 = 12.0;

/// Inner padding.
pub(super) const PADDING: f32 = 8.0;

/// Maximum rows rendered per paint (defensive — the canonical 600×400
/// DevTools window can show ~16 rows at the 18px row pitch).
pub(super) const MAX_ROWS: usize = 200;

/// **Vertical-scroll content height** — the pane's NATURAL content height for a
/// given attribution-row count, matching EXACTLY how [`paint_dirty_diff`] lays
/// the pane out vertically (single source of truth, shared with
/// [`super::dirty_diff::DirtyDiffPaneWidget`]'s `Renderable::layout`).
///
/// `paint_dirty_diff` stacks, from `bounds.origin.y` down:
///   `PADDING` (top inset) + `HEADER_HEIGHT` (pane label) + `TOGGLE_HEIGHT`
///   (pivot chip strip — `rows_origin_y = bounds.origin.y + PADDING +
///   HEADER_HEIGHT + TOGGLE_HEIGHT`) + `row_count * ROW_HEIGHT` (one row per
///   attribution; see `layout_dirty_diff_rows`, which advances `y` by
///   `ROW_HEIGHT` once per (widget, signal) pair) + `PADDING` (bottom inset).
///
/// `row_count` is clamped to at least 1 (so an EMPTY pane — which paints the
/// one-line "(no attributions captured yet)" hint at `rows_origin_y` — still
/// reports a sensible non-zero minimum of header + one row, never 0/NaN) and at
/// most [`MAX_ROWS`] (the same defensive cap `paint_dirty_diff` honors, so the
/// reported height can never grow unbounded with ring size).
#[inline]
#[must_use]
pub(super) fn content_height(attribution_row_count: usize) -> f32 {
    let rows = attribution_row_count.clamp(1, MAX_ROWS);
    PADDING + HEADER_HEIGHT + TOGGLE_HEIGHT + (rows as f32) * ROW_HEIGHT + PADDING
}

/// Total width of the pivot-toggle chip strip. Single source of
/// truth shared by [`compute_chip_strip_rect`] + [`paint_dirty_diff`].
const TOGGLE_TOTAL_WIDTH: f32 = 240.0;

/// Compute the pivot-toggle chip strip's `Rect` for a given
/// `bounds` rect of the `DirtyDiffPaneWidget`.
///
/// Shared by [`chip_at_position`] AND `Widget::handle` so the click
/// hit-test consumes the same geometry the paint pass draws. The chip strip
/// starts at (`bounds.origin.x + PADDING`,
/// `bounds.origin.y + PADDING + HEADER_HEIGHT`), is [`TOGGLE_TOTAL_WIDTH`]
/// wide and `TOGGLE_HEIGHT - 4.0` tall.
#[inline]
fn compute_chip_strip_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + PADDING,
            bounds.origin.y + PADDING + HEADER_HEIGHT,
        ),
        size: Size {
            width: TOGGLE_TOTAL_WIDTH,
            height: TOGGLE_HEIGHT - 4.0,
        },
    }
}

/// Hit-test a `(x, y)` against the pivot-toggle chip strip;
/// returns `Some(DirtyDiffPivot)` for the chip that contains the point.
///
/// The strip is divided into two equal-width chips. Tab 0 is "By widget" /
/// [`DirtyDiffPivot::ByWidget`]; tab 1 is "By signal" /
/// [`DirtyDiffPivot::BySignal`]. The split is half-open at the right edge so
/// adjacent chips do not double-claim a pixel. Returns `None` if the click is
/// outside the strip's bounding box on either axis.
#[inline]
pub(super) fn chip_at_position<S>(
    bounds: openapp_geo::space::Rect<S>,
    x: f32,
    y: f32,
) -> Option<DirtyDiffPivot> {
    let strip = compute_chip_strip_rect(bounds);
    if y < strip.origin.y || y >= strip.origin.y + strip.size.height {
        return None;
    }
    if x < strip.origin.x || x >= strip.origin.x + strip.size.width {
        return None;
    }
    let chip_width = strip.size.width / 2.0;
    if chip_width <= 0.0 {
        return None;
    }
    let raw_idx = ((x - strip.origin.x) / chip_width) as usize;
    match raw_idx {
        0 => Some(DirtyDiffPivot::ByWidget),
        1 => Some(DirtyDiffPivot::BySignal),
        _ => None, // floating-point round-up safety net at right edge
    }
}

/// One placed text run the paint pass draws, plus the `DirtyDiffCell` it
/// should record (if any) for the right-column structure readback.
pub(super) struct PlacedText {
    /// The text to draw.
    pub(super) text: String,
    /// Where to draw it (window-local logical px).
    pub(super) point: Point<Committed>,
    /// The attribution cell to record for `painted_cells` — `Some` for a
    /// widget/signal datum cell, `None` for a continuation row's blank slot.
    pub(super) cell: Option<DirtyDiffCell>,
}

/// Static geometry the row layout needs (computed in the pane's paint pass,
/// where the column-x single-source-of-truth lives, then passed in).
pub(super) struct RowGeometry {
    /// Left-column x-origin (`bounds.origin.x + PADDING`).
    pub(super) left_col_x: f32,
    /// Right-column x-origin (`signal_column_x(bounds)`).
    pub(super) right_col_x: f32,
    /// Right edge of the padded body (`bounds.right - PADDING`).
    pub(super) body_right_x: f32,
    /// Y-origin of the first data row.
    pub(super) rows_origin_y: f32,
    /// Last y at which a full row still fits.
    pub(super) row_max_y: f32,
    /// Per-row pitch / cell height.
    pub(super) row_height: f32,
    /// Defensive cap on rendered rows.
    pub(super) max_rows: usize,
}

/// Group `attrs` by the active pivot and place each datum into a
/// two-column row, returning the drawable list (a pure MOVE of the inline
/// `paint()` pivot branches — byte-identical grouping + geometry).
///
/// `ByWidget` (default): the widget is the LEFT column; each triggering
/// signal is a RIGHT-column cell on its own row sharing the widget's row
/// baseline (continuation rows leave the widget cell blank). `BySignal`
/// inverts which datum is left vs right. Both pivots use a `BTreeMap` for
/// stable ordering across renders (group-key sort is deterministic; matters
/// for golden stability).
pub(super) fn layout_dirty_diff_rows(
    active_pivot: DirtyDiffPivot,
    attrs: &[crate::inner::panes::DirtyAttribution],
    geom: &RowGeometry,
) -> Vec<PlacedText> {
    use std::collections::BTreeMap;

    let RowGeometry {
        left_col_x,
        right_col_x,
        body_right_x,
        rows_origin_y,
        row_max_y,
        row_height,
        max_rows,
    } = *geom;

    let mut out: Vec<PlacedText> = Vec::new();
    let mut y = rows_origin_y;
    let mut rendered = 0usize;

    match active_pivot {
        DirtyDiffPivot::ByWidget => {
            // Key: (span_id_u64, span_name). Value: Vec<signal_id>. The widget
            // is the LEFT column; each triggering signal is a RIGHT-column
            // cell on its own row sharing the widget's row baseline.
            let mut groups: BTreeMap<(u64, String), Vec<u64>> = BTreeMap::new();
            for a in attrs {
                let key = (a.id.as_u64(), a.name.clone());
                groups.entry(key).or_default().push(a.triggering_signal_id);
            }
            for ((span_u64, span_name), signals) in groups.iter() {
                for (i, sig) in signals.iter().enumerate() {
                    if y > row_max_y || rendered >= max_rows {
                        break;
                    }
                    // LEFT column (widget) — the span text. Painted on the
                    // FIRST row of the group; continuation rows leave the
                    // widget cell blank so a widget with N signals reads as one
                    // widget spanning N rows.
                    if i == 0 {
                        let widget_text = format!("span#{span_u64} ({span_name})");
                        out.push(PlacedText {
                            text: widget_text,
                            point: Point::new(left_col_x, y),
                            cell: Some(DirtyDiffCell {
                                kind: CellKind::Widget,
                                datum_id: *span_u64,
                                row: rendered,
                                rect: Rect {
                                    origin: Point::new(left_col_x, y),
                                    size: Size {
                                        width: right_col_x - left_col_x,
                                        height: row_height,
                                    },
                                },
                            }),
                        });
                    }
                    // RIGHT column (signal) — the triggering signal at the
                    // distinct `right_col_x`, on the SAME row `y`.
                    let signal_text = format!("signal#{sig}");
                    out.push(PlacedText {
                        text: signal_text,
                        point: Point::new(right_col_x, y),
                        cell: Some(DirtyDiffCell {
                            kind: CellKind::Signal,
                            datum_id: *sig,
                            row: rendered,
                            rect: Rect {
                                origin: Point::new(right_col_x, y),
                                size: Size {
                                    width: body_right_x - right_col_x,
                                    height: row_height,
                                },
                            },
                        }),
                    });
                    y += row_height;
                    rendered += 1;
                }
            }
        }
        DirtyDiffPivot::BySignal => {
            // Inverted pivot: the SIGNAL is the LEFT column; each widget it
            // dirtied is a RIGHT-column cell on its own row. Shares the same
            // `left_col_x`/`right_col_x` geometry. Key: signal_id. Value:
            // Vec<(span_u64, span_name)>.
            let mut groups: BTreeMap<u64, Vec<(u64, String)>> = BTreeMap::new();
            for a in attrs {
                groups
                    .entry(a.triggering_signal_id)
                    .or_default()
                    .push((a.id.as_u64(), a.name.clone()));
            }
            for (sig_id, widgets) in groups.iter() {
                for (i, (span_u64, span_name)) in widgets.iter().enumerate() {
                    if y > row_max_y || rendered >= max_rows {
                        break;
                    }
                    // LEFT column (signal) — painted on the first row of the
                    // group; continuation rows leave it blank.
                    if i == 0 {
                        let signal_text = format!("signal#{sig_id}");
                        out.push(PlacedText {
                            text: signal_text,
                            point: Point::new(left_col_x, y),
                            cell: Some(DirtyDiffCell {
                                kind: CellKind::Signal,
                                datum_id: *sig_id,
                                row: rendered,
                                rect: Rect {
                                    origin: Point::new(left_col_x, y),
                                    size: Size {
                                        width: right_col_x - left_col_x,
                                        height: row_height,
                                    },
                                },
                            }),
                        });
                    }
                    // RIGHT column (widget) — the dirtied span at the distinct
                    // `right_col_x`, on the SAME row `y`.
                    let widget_text = format!("span#{span_u64} ({span_name})");
                    out.push(PlacedText {
                        text: widget_text,
                        point: Point::new(right_col_x, y),
                        cell: Some(DirtyDiffCell {
                            kind: CellKind::Widget,
                            datum_id: *span_u64,
                            row: rendered,
                            rect: Rect {
                                origin: Point::new(right_col_x, y),
                                size: Size {
                                    width: body_right_x - right_col_x,
                                    height: row_height,
                                },
                            },
                        }),
                    });
                    y += row_height;
                    rendered += 1;
                }
            }
        }
    }

    out
}

/// Paint the DirtyDiff pane — the body of its `Renderable::paint`, extracted
/// here so `dirty_diff.rs` stays a thin Widget shell. Records the
/// per-frame painted cells onto `pane`, so the
/// right-column structure witness observes the painted cells.
pub(super) fn paint_dirty_diff(
    pane: &DirtyDiffPaneWidget,
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
) {
    // P4.31 — record the last-painted bounds so `Widget::handle` can
    // resolve a chip click to a pivot.

    // P4.7.5 — reset the per-frame painted-cell readback so it reflects ONLY
    // this frame's attribution cells. The structure witness reads
    // `painted_cells_snapshot()` after this frame's paint.
    pane.painted_cells_mut().clear();

    // D9 BINDING — theme-driven background + text colors. AP#15 Part B:
    // coherent fallback — transparent `root_default` bg pairs the dark-grey
    // fallback with LIGHT text so the degraded path clears WCAG AA.
    let (bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
    let _ = &bg;
    crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);

    // Active pivot — read via `Signal::get` so the widget-side subscription
    // edge registers (reactive shape).
    let active_pivot = pane.pivot_get();

    // ─── Pane label header ──────────────────────────────────────
    // du-10 — draw the pane label through the shared `pane_kit::header` band
    // (SURFACE_ELEVATED band + AA title, elided to the card via V2). The pivot
    // chip strip sits in its own row directly below the band (its geometry
    // single-source-of-truth `compute_chip_strip_rect` is unchanged).
    let header_text = match active_pivot {
        DirtyDiffPivot::ByWidget => "DirtyDiff — paint/layout spans grouped by widget".to_string(),
        DirtyDiffPivot::BySignal => "DirtyDiff — paint/layout spans grouped by signal".to_string(),
    };
    let header_band = Rect {
        origin: Point::new(bounds.origin.x + 4.0, bounds.origin.y + 4.0),
        size: Size {
            width: (bounds.size.width - 8.0).max(0.0),
            height: crate::inner::pane_kit::HEADER_HEIGHT,
        },
    };
    crate::inner::pane_kit::header(ctx, header_band, &header_text, None);

    // ─── Pivot-toggle strip (visually matches SegmentedControl) ──
    // P4.31 — geometry computed via `compute_chip_strip_rect` so the paint
    // pass + click hit-test (`chip_at_position`) share a single source of
    // truth.
    let chip_strip_rect = compute_chip_strip_rect(bounds);
    let toggle_origin_x = chip_strip_rect.origin.x;
    let toggle_origin_y = chip_strip_rect.origin.y;
    let chip_width = chip_strip_rect.size.width / 2.0;
    // (each chip paints its own rounded background below — no strip wash)

    for (i, (label, mode)) in [
        ("By widget", DirtyDiffPivot::ByWidget),
        ("By signal", DirtyDiffPivot::BySignal),
    ]
    .iter()
    .enumerate()
    {
        let chip_rect = Rect {
            origin: Point::new(toggle_origin_x + (i as f32) * chip_width, toggle_origin_y),
            size: Size {
                width: chip_width,
                height: TOGGLE_HEIGHT - 4.0,
            },
        };
        crate::inner::chrome_fallback::paint_chip(ctx, chip_rect, *mode == active_pivot);
        let label_para = LaidOutParagraph::from_simple_string(
            label,
            TOGGLE_FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(
            &label_para,
            Point::new(chip_rect.origin.x + 12.0, chip_rect.origin.y + 3.0),
        );
    }

    // ─── Data rows ──────────────────────────────────────────────
    let rows_origin_y = toggle_origin_y + TOGGLE_HEIGHT;
    let row_max_y = bounds.origin.y + bounds.size.height - ROW_HEIGHT;

    // D-02 — the per-revision attributions the size door also reads
    // (materialized with no subscriber lock held).
    let attrs = pane.attributions();

    if attrs.is_empty() {
        let hint = LaidOutParagraph::from_simple_string(
            "(no dirty-diff attributions captured yet — try interacting with the inspected app)",
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter
            .draw_paragraph(&hint, Point::new(bounds.origin.x + PADDING, rows_origin_y));
        return;
    }

    // P4.7.5 — two-column attribution layout. The triggering `signal::set`
    // paints in a SEPARATE RIGHT COLUMN (a distinct x-origin =
    // `signal_column_x(bounds)`), on the SAME row as its widget cell. The
    // right column is strictly greater than the left for any positive pane
    // width. `signal_column_x` is the single source of truth for the
    // right-column geometry (kept in `dirty_diff.rs` so the C14 right-column
    // guard greens there).
    let geom = RowGeometry {
        left_col_x: bounds.origin.x + PADDING,
        right_col_x: signal_column_x(bounds),
        body_right_x: bounds.origin.x + bounds.size.width - PADDING,
        rows_origin_y,
        row_max_y,
        row_height: ROW_HEIGHT,
        max_rows: MAX_ROWS,
    };
    for placed in layout_dirty_diff_rows(active_pivot, &attrs, &geom) {
        // du-10 (V2) — elide each cell to its column so a long widget/signal
        // label no longer runs past the card (the golden showed the right
        // column overflowing). Left-column cells stop at the signal column; the
        // right column stops at the padded body edge.
        let col_right = if placed.point.x + 1.0 >= geom.right_col_x {
            geom.body_right_x
        } else {
            geom.right_col_x - 8.0
        };
        let avail = (col_right - placed.point.x).max(0.0);
        let shown = crate::inner::pane_kit::elide_to_width(&placed.text, FONT_SIZE, avail);
        let para = LaidOutParagraph::from_simple_string(
            &shown,
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(&para, placed.point);
        if let Some(cell) = placed.cell {
            pane.painted_cells_mut().push(cell);
        }
    }
}
