//! [`RepaintChainPaneWidget`](super::repaint_chain::RepaintChainPaneWidget)
//! row-render helper — the `ctx.painter`-driving chain-row / footer /
//! preceding-writes drawing, kept apart from `repaint_chain.rs`.
//!
//! [`render_chain_rows`] is the tail of the pane's `Renderable::paint`,
//! relocated verbatim: it draws the per-ancestor chain rows (with the
//! causality-hop role label + highlight), the overflow footer, and the
//! "Preceding writes (`signal::set` before cascade root)" band, returning the
//! painted-row labels for the structural readback. A pure MOVE — the same
//! text, the same fills, the same geometry — so the production-shape
//! RepaintChain witnesses and goldens stay GREEN through the move. The
//! chain-resolution (correlation reconstruction) + the source-presence tokens
//! stay in `repaint_chain.rs`.

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::Color;
use openapp_paint::Paint;
use openapp_text::LaidOutParagraph;
use openapp_widget::PaintCtx;

use openapp_trace::SpanId;

use super::repaint_chain::{
    PaintedChainRow, ReconstructEdge, ReconstructedRow, CASCADE_TERMINAL_KINDS,
    DERIVED_RECOMPUTE_KIND, FONT_SIZE, HEADER_HEIGHT, MAX_VISIBLE_ROWS, PADDING, ROW_HEIGHT,
    SUBHEADER_FONT_SIZE, SUBHEADER_HEIGHT,
};
use crate::inner::panes::SignalWriteRow;

/// Compute the sub-header strip's `Rect` (the "(auto)" /
/// "Pinned: span#..." row) for a given pane `bounds`. Click hits inside this
/// rect un-pin the chain (set the pinned Signal to `None`); see the pane's
/// `Widget::handle`.
#[inline]
pub(super) fn compute_subheader_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + PADDING,
            bounds.origin.y + PADDING + HEADER_HEIGHT,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * PADDING).max(0.0),
            height: SUBHEADER_HEIGHT,
        },
    }
}

/// Compute the y-coordinate origin of the rows region for a given
/// pane `bounds`. Single source of truth shared with `Widget::handle`'s
/// row-click hit-test and the paint pass.
#[inline]
pub(super) fn compute_rows_origin_y<S>(bounds: openapp_geo::space::Rect<S>) -> f32 {
    bounds.origin.y + PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT
}

/// Hit-test a click `y` against the row strip; returns
/// `Some(row_idx)` if `y` falls inside the i-th row's strip (rows are
/// `ROW_HEIGHT` tall starting at `compute_rows_origin_y(bounds)`).
///
/// The caller MUST also bound-check `x` against the pane horizontally — this
/// helper checks only y because the rows fill the pane width. `chain_len` caps
/// the returned index: clicks below the last visible row resolve to `None`.
#[inline]
pub(super) fn row_at_y<S>(
    bounds: openapp_geo::space::Rect<S>,
    y: f32,
    chain_len: usize,
) -> Option<usize> {
    let origin = compute_rows_origin_y(bounds);
    if y < origin {
        return None;
    }
    if ROW_HEIGHT <= 0.0 {
        return None;
    }
    let raw_idx = ((y - origin) / ROW_HEIGHT) as usize;
    if raw_idx >= chain_len.min(MAX_VISIBLE_ROWS) {
        return None;
    }
    Some(raw_idx)
}

/// Draw the pane label header + the "Pinned: span#... | (auto)" sub-header —
/// the head of the RepaintChain pane's `Renderable::paint`.
/// `pinned` is the current pin (read reactively in the pane).
pub(super) fn paint_chain_header(
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
    text_color: Color,
    pinned: Option<SpanId>,
) {
    // ─── Pane label header ──────────────────────────────────────
    // du-10 — draw the pane label through the shared `pane_kit::header` band
    // (SURFACE_ELEVATED band + AA title); the "(auto)/Pinned" sub-header sits in
    // its own row directly below the band.
    let header_text = "RepaintChain — paint span ancestry to root signal write";
    let header_band = Rect {
        origin: Point::new(bounds.origin.x + 4.0, bounds.origin.y + 4.0),
        size: Size {
            width: (bounds.size.width - 8.0).max(0.0),
            height: crate::inner::pane_kit::HEADER_HEIGHT,
        },
    };
    crate::inner::pane_kit::header(ctx, header_band, header_text, None);

    // ─── Sub-header — "Pinned: span#... | (auto)" ────────────────
    let subheader_text = match pinned {
        Some(s) => format!(
            "Pinned: span#{} — call .unpin() to resume auto-show",
            s.as_u64()
        ),
        None => "(auto) — showing most-recent widget::paint span".to_string(),
    };
    let subheader = LaidOutParagraph::from_simple_string(
        &subheader_text,
        SUBHEADER_FONT_SIZE,
        text_color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &subheader,
        Point::new(
            bounds.origin.x + PADDING,
            bounds.origin.y + PADDING + HEADER_HEIGHT,
        ),
    );
}

/// Draw the chain rows, overflow footer, and preceding-writes band for the
/// RepaintChain pane — the body of its `Renderable::paint` tail.
///
/// Returns the painted-row labels (one per drawn chain row, in render order)
/// so the pane records them for [`RepaintChainPaneWidget::painted_chain_rows`]
/// (the AC-3 readback that distinguishes the `derived::recompute` middle hop
/// by its label). `rows_origin_y` / `row_max_y` are the row band's vertical
/// extent (computed in the pane's paint pass).
///
/// [`RepaintChainPaneWidget::painted_chain_rows`]: super::repaint_chain::RepaintChainPaneWidget::painted_chain_rows
pub(super) fn render_chain_rows(
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
    text_color: Color,
    chain: &[ReconstructedRow],
    preceding_writes: &[SignalWriteRow],
    rows_origin_y: f32,
    row_max_y: f32,
) -> Vec<PaintedChainRow> {
    let chain_len = chain.len();
    let visible_len = chain_len.min(MAX_VISIBLE_ROWS);

    let mut painted_rows: Vec<PaintedChainRow> = Vec::new();
    let mut y = rows_origin_y;
    let depth_indent = 2.0; // logical pixels per depth level

    for (depth, row) in chain.iter().take(visible_len).enumerate() {
        if y > row_max_y {
            break;
        }
        // P4.7.4 — distinguish each causality hop in the rendered label:
        //   - the terminal cascade root (event::dispatch/effect::run),
        //   - the derived::recompute memo-recompute MIDDLE hop (PLAN #40),
        //   - the dirtying signal::set (Edge A),
        //   - the clicked widget::paint.
        let role = if row.is_cascade_root {
            // The terminal cascade root is one of the `event::dispatch` /
            // `effect::run` kinds (Edge B) — the span that STARTED this
            // repaint.
            debug_assert!(
                CASCADE_TERMINAL_KINDS.contains(&row.name.as_str()),
                "cascade-root row must be an event::dispatch/effect::run kind"
            );
            " <- cascade root (started this repaint)"
        } else if row.name == DERIVED_RECOMPUTE_KIND {
            // The §15.5 / PLAN §8.5 #40 middle hop — labeled distinctly so the
            // user sees the memo recompute, not a generic span row.
            " (memo recompute)"
        } else {
            match row.via {
                ReconstructEdge::Paint => " (clicked paint)",
                ReconstructEdge::DirtyAttribution => " <- dirty-attribution edge",
                ReconstructEdge::WithinStepParent => "",
            }
        };
        let row_text = format!("[{depth}] span#{} ({}){role}", row.id.as_u64(), row.name);
        // Highlight the cascade root + the derived::recompute hop so the
        // causality stands out (low-alpha fill on the row strip).
        if row.is_cascade_root
            || row.name == DERIVED_RECOMPUTE_KIND
            || row.via == ReconstructEdge::DirtyAttribution
        {
            let highlight_rect = Rect {
                origin: Point::new(bounds.origin.x + PADDING - 2.0, y - 1.0),
                size: Size {
                    width: bounds.size.width - 2.0 * PADDING + 4.0,
                    height: ROW_HEIGHT,
                },
            };
            ctx.painter
                .fill_rect(highlight_rect, &Paint::Solid(text_color.with_alpha(0x2A)));
        }
        // du-10 (V2) — elide the row to the card so a long ancestry label no
        // longer runs off the right edge (the golden showed the chain rows
        // overflowing). `painted_chain_rows` records the FULL label (the AC-3
        // readback keys on the untruncated text); only the drawn glyphs elide.
        let row_x = bounds.origin.x + PADDING + (depth as f32) * depth_indent;
        let avail = (bounds.origin.x + bounds.size.width - PADDING - row_x).max(0.0);
        let shown = crate::inner::pane_kit::elide_to_width(&row_text, FONT_SIZE, avail);
        let para = LaidOutParagraph::from_simple_string(
            &shown,
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(&para, Point::new(row_x, y));
        painted_rows.push(PaintedChainRow { label: row_text });
        y += ROW_HEIGHT;
    }

    // Overflow footer — "(N more ancestors not shown)".
    if chain_len > MAX_VISIBLE_ROWS && y <= row_max_y {
        let more = chain_len - MAX_VISIBLE_ROWS;
        let footer_text = format!("(... {more} more ancestors not shown)");
        let para = LaidOutParagraph::from_simple_string(
            &footer_text,
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter
            .draw_paragraph(&para, Point::new(bounds.origin.x + PADDING, y));
        y += ROW_HEIGHT;
    }

    // ─── Preceding `signal::set` writes section (AC-2 / C7) ──────
    // The §15.5 "list of `signal::set` events emitted before the cascade
    // root" — a DISTINCT labeled block BELOW the chain rows (not the
    // per-ancestor inline tag). The AC-2 pixel witness samples the real fill
    // painted in this band.
    if !preceding_writes.is_empty() && y <= row_max_y {
        // Section header.
        let header_label = "Preceding writes (signal::set before cascade root):";
        let para = LaidOutParagraph::from_simple_string(
            header_label,
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter
            .draw_paragraph(&para, Point::new(bounds.origin.x + PADDING, y));
        y += ROW_HEIGHT;

        for write in preceding_writes.iter().take(MAX_VISIBLE_ROWS) {
            if y > row_max_y {
                break;
            }
            // A low-alpha fill behind each write row so the section is a
            // distinct painted band (the AC-2 pixel witness samples a
            // non-background fill here).
            let row_rect = Rect {
                origin: Point::new(bounds.origin.x + PADDING - 2.0, y - 1.0),
                size: Size {
                    width: bounds.size.width - 2.0 * PADDING + 4.0,
                    height: ROW_HEIGHT,
                },
            };
            ctx.painter
                .fill_rect(row_rect, &Paint::Solid(text_color.with_alpha(0x22)));
            // NOTE: the rendered text intentionally OMITS the raw
            // `wall_time_ns` (kept in `SignalWriteRow` for the data layer +
            // witnesses) — the §15.5 RepaintChain golden is DETERMINISTIC
            // (span#/signal# IDs + structural rows, no wall-clock; p4_9_1
            // classifies `repaint_chain` STRICT). The signal id + was/now
            // value carry the user-facing meaning.
            let value_str = match (&write.prev, &write.new) {
                (Some(p), Some(n)) => format!(" ({p} -> {n})"),
                _ => String::new(),
            };
            let write_text = format!("  signal#{}{value_str}", write.signal_id);
            let para = LaidOutParagraph::from_simple_string(
                &write_text,
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&para, Point::new(bounds.origin.x + PADDING + 4.0, y));
            y += ROW_HEIGHT;
        }
    }

    painted_rows
}

/// Measure the same capped chain rows and preceding-write band rendered below,
/// from the `(chain, preceding writes)` lengths of the pane's chain read (the
/// pane owns the pin and the read). This helper owns the row sizing
/// used by the renderer.
pub(super) fn measure_chain_lens(
    (chain_len, preceding_writes_len): (usize, usize),
    constraints: BoxConstraints,
) -> Size {
    // Count the painted row-lines, mirroring `render_chain_rows` + the
    // empty-pane hint branch in `paint()`, honoring the MAX_VISIBLE_ROWS cap
    // so the height can never grow unbounded.
    let row_lines: usize = if chain_len == 0 {
        // Empty pane → `paint()` draws exactly one hint line.
        1
    } else {
        let visible = chain_len.min(MAX_VISIBLE_ROWS);
        let footer = usize::from(chain_len > MAX_VISIBLE_ROWS);
        let writes = if preceding_writes_len == 0 {
            0
        } else {
            // section-header line + capped write rows
            1 + preceding_writes_len.min(MAX_VISIBLE_ROWS)
        };
        visible + footer + writes
    };

    let content_height =
        PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT + (row_lines as f32) * ROW_HEIGHT + PADDING;

    // WIDTH is clamped to the viewport (content width == viewport width:
    // vertical-only scroll). HEIGHT is the UNCLAMPED natural content height
    // — it MUST be allowed to exceed `constraints.max.height` so an
    // enclosing scroll_area can detect overflow and scroll. Running it
    // through `constraints.constrain` would clamp it back down to the
    // viewport and the pane would never scroll (the exact bug this change
    // fixes). `content_height` is a positive finite value by construction
    // (>= PADDING + HEADER + SUBHEADER + ROW_HEIGHT + PADDING), so no
    // NaN/negative sanitization is needed.
    Size {
        // Vertical-only scroll: content width == viewport width.
        width: constraints.max.width.max(constraints.min.width),
        height: content_height,
    }
}
