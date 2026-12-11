//! Existing cached committed body AX derivation, extracted unchanged.
use super::*;
use openapp_widget::AxTextRunDirection as _;
impl RichDocArea {
    pub(super) fn body_ax_text_committed(&self) -> Option<openapp_a11y::AxTextContent> {
        // A11Y-2 REDIRECT: while a table cell edit is live the widget's AX text
        // surface IS the cell edit buffer — publish the cell run (with its own
        // AT selection + geometry), not the document. Reverts to the document
        // surface the moment the edit exits (`editing_cell` → `None`).
        if self.cell_edit_active() {
            return self.cell_edit_ax_text();
        }
        // Object-bearing text is uncached already. Capture its original
        // source through the SAME owned publisher before application captions;
        // a caption can mutate a different cell/Region without a live borrow.
        let has_objects = {
            let model = self.model.borrow_untracked();
            model.blocks().any(|source| {
                source
                    .as_paragraph()
                    .is_some_and(|paragraph| paragraph.text().objects().next().is_some())
            })
        };
        if has_objects {
            return self.current_body_ax_text(&super::preedit_cache::PreeditPublication::Committed);
        }
        let m = self.model.borrow_untracked();
        let count = m.block_count();
        let bounds = self.layout_bounds.get();
        if let Some(b) = bounds {
            self.sync_layout(b.size.width);
        }
        let index = self.index.borrow();
        let scroll_y = self.scroll_offset_y();
        // **Card B1.** The AX run geometry rides the SAME presentation transform
        // paint uses: page-aware in paged mode (each block's bounds sit on its
        // OWN card / column, not the continuous axis — VoiceOver-cursor parity
        // with the painted glyphs), the linear widget-local map in continuous
        // mode. Built once, requiring a laid-out `bounds`; the geometry arms
        // below only run when `visible` is `Some`, so a pre-paint call (no
        // bounds → no transform) skips them and publishes text-only runs. A
        // widget-local fallback covers the (unreached) pre-paint arms.
        let tx_local = DocViewTransform::widget_local(scroll_y);
        let tx = bounds.map(|b| self.view_tx(b));
        let visible = tx
            .as_ref()
            .zip(bounds)
            .map(|(t, b)| t.visible_blocks(&index, b.size.height));
        let local_origin = |entry: &BlockLayout| {
            tx.as_ref()
                .map(|t| t.entry_local_origin(entry))
                .unwrap_or_else(|| tx_local.entry_local_origin(entry))
        };
        // Zoom chip: raw TEXT-space lengths (heights, caret-rect x advances)
        // cross into the seam's post-zoom AX geometry through the factor
        // (`1.0` continuous / pre-paint), keeping AX bounds == painted glyphs.
        let ax_zoom = tx.as_ref().map(|t| t.zoom()).unwrap_or(1.0);
        // Per-block TEXT-derivation cache (perf: without it every publish
        // re-segmented the WHOLE document — see the `ax_text_cache` field
        // doc). Validated in place: a hit clones its fields out, a miss
        // derives fresh and (re-)inserts. Stale ids of REMOVED blocks are
        // pruned only when the map has outgrown the document (the cheap
        // len test; a same-count replace leaves one dead entry for at most
        // one publish — RAM-only, never observable).
        let mut ax_cache = self.ax_text_cache.borrow_mut();
        if ax_cache.len() > count {
            let live: std::collections::HashSet<BlockId> = m.blocks().map(|b| b.id()).collect();
            ax_cache.retain(|id, _| live.contains(id));
        }
        // Card `w5-141c` — a block publishes one run per DIRECTION run of its
        // paragraph (the shared carving, `text_ax::line_run_spans`, under the
        // base the layout index shapes it with: its first strong character,
        // else the window's), chained into one line by the publish engine.
        // `block_runs[i]` = (first run index, the runs' block-local byte
        // ranges) — the DocCaret → (run, character) map below.
        let window_rtl = index.window_direction() == openapp_geo::LayoutDirection::Rtl;
        let mut runs = Vec::with_capacity(count);
        let mut block_runs: Vec<(usize, Vec<crate::text_ax::AxRunSpan>)> =
            Vec::with_capacity(count);
        for i in 0..count {
            let block = m.block(i);
            let block_id = block.id();
            let block_version = block.version();
            let joined = i + 1 < count;
            // Object-bearing paragraphs are NEVER cached: their published
            // text splices renderer-supplied alt descriptions
            // (`object_alt_text`), which can change with a renderer
            // install/swap the block version cannot see — derive fresh.
            let has_objects = block
                .as_paragraph()
                .is_some_and(|p| p.text().objects().next().is_some());
            // Card `w5-165`: the block's painted rows (its shaped paragraph's
            // soft-wrap starts) split its runs, so they key the cache too — a
            // re-wrap moves them without a block version bump. A paragraph
            // shaped off other bytes (stale) splits nowhere.
            let mut rows: Vec<usize> = match (
                block.as_paragraph(),
                index.entries().get(i).and_then(|e| e.shaped()),
            ) {
                (Some(p), Some(shaped)) if shaped.text_byte_len() == p.text().as_str().len() => {
                    crate::text_ax::row_starts(shaped, p.text().as_str())
                }
                _ => Vec::new(),
            };
            if let Some(DocViewTransform::Paged(geometry)) = tx.as_ref() {
                rows.clear();
                if let Some(entry) = index.entries().get(i) {
                    for slice in geometry.fragments_of(i) {
                        if let Some(actual) = slice.entry(entry).shaped() {
                            rows.extend(
                                (slice.first_line..slice.first_line + slice.line_count)
                                    .map(|line| actual.line_range(line).start)
                                    .filter(|byte| *byte > 0),
                            );
                        }
                    }
                    rows.sort_unstable();
                    rows.dedup();
                }
            }
            let cached = if has_objects {
                None
            } else {
                ax_cache.get(&block_id).filter(|c| {
                    c.version == block_version
                        && c.joined == joined
                        && c.window_rtl == window_rtl
                        && c.rows == rows
                })
            };
            // `model_text` keeps the fresh arm's model text (+ join `\n`) for
            // the geometry arms below; a cache hit publishes the model text
            // itself (a cache-eligible block splices no object), so each run's
            // own `ax_text` IS its model slice.
            let (pieces, model_text): (Vec<AxRunPiece>, Option<String>) = match cached {
                Some(c) => (c.pieces.clone(), None),
                None => {
                    let text = Self::ax_model_text(&m, i);
                    let base_rtl = openapp_text::bidi::resolve_direction(
                        openapp_geo::LayoutDirection::Auto,
                        &text,
                        if window_rtl {
                            openapp_geo::LayoutDirection::Rtl
                        } else {
                            openapp_geo::LayoutDirection::Ltr
                        },
                    ) == openapp_geo::LayoutDirection::Rtl;
                    // Phase 8 / IE4 (a11y): each inline object's `U+FFFC` char
                    // reads as its renderer-supplied DESCRIPTION, kept EXACTLY
                    // ONE addressable character (its geometry stays the
                    // placeholder rect). `word_starts` and the per-grapheme
                    // geometry index the MODEL boundaries (the object is one
                    // model grapheme), so the substitution only rewrites a run's
                    // `text` + `character_lengths` — the character COUNT is
                    // unchanged, keeping outbound positions and inbound AT
                    // selection consistent.
                    let object_desc: Vec<(usize, String)> = block
                        .as_paragraph()
                        .map(|p| {
                            p.text()
                                .objects()
                                .map(|(_, b, payload)| {
                                    (
                                        b.0,
                                        object_alt_text(
                                            self.object_renderer.borrow().as_deref(),
                                            &payload,
                                        ),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let pieces: Vec<AxRunPiece> =
                        crate::text_ax::line_run_spans_rows(&text, base_rtl, &rows, 0)
                            .into_iter()
                            .map(|(s, e, rtl, continues_line)| {
                                let t = &text[s..e];
                                let boundaries = crate::text_ax::character_starts(t);
                                let local_objects: Vec<(usize, String)> = object_desc
                                    .iter()
                                    .filter(|(b, _)| *b >= s && *b < e)
                                    .map(|(b, d)| (b - s, d.clone()))
                                    .collect();
                                let (ax_text, character_lengths) = if local_objects.is_empty() {
                                    (
                                        t.to_string(),
                                        crate::text_ax::character_lengths(t, &boundaries),
                                    )
                                } else {
                                    build_ax_text_with_objects(t, &boundaries, &local_objects)
                                };
                                AxRunPiece {
                                    range: (s, e),
                                    rtl,
                                    continues_line,
                                    ax_text,
                                    character_lengths,
                                    word_starts: crate::text_ax::run_word_starts_in(
                                        &text,
                                        (s, e),
                                        &boundaries,
                                    ),
                                }
                            })
                            .collect();
                    if !has_objects {
                        ax_cache.insert(
                            block_id,
                            AxRunCache {
                                version: block_version,
                                joined,
                                window_rtl,
                                rows: rows.clone(),
                                pieces: pieces.clone(),
                                geometry: None,
                            },
                        );
                    }
                    (pieces, Some(text))
                }
            };
            // A run's MODEL text + accesskit character starts: from the fresh
            // arm's text, else (cache hit) its own published text.
            let run_model = |p: &AxRunPiece| -> (String, Vec<usize>) {
                let t = match &model_text {
                    Some(text) => text[p.range.0..p.range.1].to_string(),
                    None => p.ax_text.clone(),
                };
                let starts = crate::text_ax::character_starts(&t);
                (t, starts)
            };
            // The geometry legs per run: `(bounds, positions, widths)`.
            let legs: Vec<Option<AxPublishedLegs>> = match (&visible, index.entries().get(i)) {
                (Some(vis), Some(entry)) if vis.contains(&i) && entry.shaped().is_none() => {
                    // An atomic block (rule/embed) has no shaped text, but its
                    // run (the join newline) still occupies the row's VERTICAL
                    // band — publish it so consumer range queries
                    // (AXBoundsForRange spans the whole document) never hit a
                    // geometry hole mid-viewport. The width is the zero-width
                    // newline's own extent floored to a non-degenerate sliver;
                    // it must NOT track the row height, which would ship a
                    // phantom square whose width contradicts the all-zero
                    // per-grapheme widths.
                    let o = local_origin(entry);
                    pieces
                        .iter()
                        .map(|p| {
                            Some((
                                [
                                    o.x - entry.indent * ax_zoom,
                                    o.y,
                                    1.0,
                                    entry.height * ax_zoom,
                                ],
                                vec![0.0; p.character_lengths.len()],
                                vec![0.0; p.character_lengths.len()],
                            ))
                        })
                        .collect()
                }
                (Some(vis), Some(entry))
                    if vis.contains(&i) && matches!(tx, Some(DocViewTransform::Paged(_))) =>
                {
                    let view = tx.as_ref().expect("paged view");
                    let DocViewTransform::Paged(geometry) = view else {
                        unreachable!()
                    };
                    let shapes: Vec<_> = pieces
                        .iter()
                        .map(|piece| {
                            geometry.fragments_of(i).find_map(|slice| {
                                let shape = slice.entry(entry).shaped()?;
                                slice
                                    .owns_caret(
                                        shape,
                                        BytePos(piece.range.0),
                                        openapp_text::Affinity::Downstream,
                                    )
                                    .then(|| Rc::clone(shape))
                            })
                        })
                        .collect();
                    let width = index.layout_width();
                    let font = self.text_style().font_size.to_bits();
                    let cached = ax_cache
                        .get(&block_id)
                        .and_then(|cached| cached.geometry.as_ref())
                        .filter(|cached| {
                            cached.zoom == ax_zoom
                                && cached.layout_width == width
                                && cached.base_font_bits == font
                                && cached.paged_shapes.as_ref().is_some_and(|old| {
                                    old.len() == shapes.len()
                                        && old.iter().zip(&shapes).all(|(a, b)| match (a, b) {
                                            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                                            (None, None) => true,
                                            _ => false,
                                        })
                                })
                        })
                        .map(|cached| cached.legs.clone());
                    let legs = cached.unwrap_or_else(|| {
                        let legs: Vec<_> = pieces
                            .iter()
                            .zip(&shapes)
                            .map(|(piece, shape)| {
                                let shape = shape.as_ref()?;
                                let (text, starts) = run_model(piece);
                                for _ in &starts {
                                    note_ax_caret_rect_call();
                                }
                                let native = crate::text_ax::run_geometry_clipped(
                                    shape,
                                    piece.range,
                                    &text,
                                    &starts,
                                    piece.rtl,
                                    0.0,
                                    0.0,
                                );
                                let (Some([x, y, width, height]), Some(positions), Some(widths)) = (
                                    native.bounds,
                                    native.character_positions,
                                    native.character_widths,
                                ) else {
                                    return None;
                                };
                                Some(AxRunLegs {
                                    x,
                                    y,
                                    width,
                                    height,
                                    positions,
                                    widths,
                                })
                            })
                            .collect();
                        if let Some(cached) = ax_cache.get_mut(&block_id) {
                            cached.geometry = Some(AxRunGeometry {
                                shape_key: None,
                                paged_shapes: Some(shapes.clone()),
                                zoom: ax_zoom,
                                layout_width: width,
                                base_font_bits: font,
                                legs: legs.clone(),
                            });
                        }
                        legs
                    });
                    pieces
                        .iter()
                        .zip(&shapes)
                        .zip(legs)
                        .map(|((piece, shape), leg)| {
                            let shape = shape.as_ref()?;
                            let leg = leg?;
                            let rect = super::current_body_ax::current_body_rect(
                                view,
                                entry,
                                i,
                                shape,
                                piece.range.0,
                                Rect::new(leg.x, leg.y, leg.width, leg.height),
                                false,
                            )?;
                            Some((
                                [
                                    rect.origin.x,
                                    rect.origin.y,
                                    rect.size.width.max(1.0),
                                    rect.size.height,
                                ],
                                leg.positions.into_iter().map(|x| x * ax_zoom).collect(),
                                leg.widths
                                    .into_iter()
                                    .map(|x| (x * ax_zoom).max(0.0))
                                    .collect(),
                            ))
                        })
                        .collect()
                }
                (Some(vis), Some(entry)) if vis.contains(&i) => {
                    let shaped = entry
                        .shaped()
                        .expect("the arm above takes an unshaped block");
                    // The RUN-LOCAL legs (x offset / width / positions / widths)
                    // are scroll-independent and derive purely from the
                    // version-keyed shape at `(zoom, layout_width)` — reuse them
                    // from the cache when valid (the per-character glyph-box
                    // query is the single most expensive publish leg); only the
                    // `bounds` origin below tracks the viewport every publish.
                    let layout_width = index.layout_width();
                    let cached_legs = ax_cache
                        .get(&block_id)
                        .and_then(|c| c.geometry.as_ref())
                        .filter(|g| {
                            g.paged_shapes.is_none()
                                && g.zoom == ax_zoom
                                && g.layout_width == layout_width
                                && g.shape_key == shaped.cache_key()
                                && g.base_font_bits == self.text_style().font_size.to_bits()
                        })
                        .map(|g| g.legs.clone());
                    let rel = match cached_legs {
                        Some(legs) => legs,
                        None => {
                            let rel: Vec<Option<AxRunLegs>> = pieces
                                .iter()
                                .map(|p| {
                                    let (t, starts) = run_model(p);
                                    for _ in &starts {
                                        note_ax_caret_rect_call();
                                    }
                                    // Card `w5-141c`: the painted glyph boxes in
                                    // the run's direction, on the run's painted
                                    // row (card `w5-165`: a run lies on one row).
                                    let g = crate::text_ax::run_geometry_clipped(
                                        shaped, p.range, &t, &starts, p.rtl, 0.0, 0.0,
                                    );
                                    match (g.bounds, g.character_positions, g.character_widths) {
                                        (Some([x, y, w, h]), Some(pos), Some(wid)) => {
                                            Some(AxRunLegs {
                                                x: x * ax_zoom,
                                                y: y * ax_zoom,
                                                height: h * ax_zoom,
                                                width: (w * ax_zoom).max(1.0),
                                                positions: pos
                                                    .iter()
                                                    .map(|v| v * ax_zoom)
                                                    .collect(),
                                                widths: wid
                                                    .iter()
                                                    .map(|v| (v * ax_zoom).max(0.0))
                                                    .collect(),
                                            })
                                        }
                                        _ => None,
                                    }
                                })
                                .collect();
                            if let Some(c) = ax_cache.get_mut(&block_id) {
                                c.geometry = Some(AxRunGeometry {
                                    shape_key: shaped.cache_key(),
                                    paged_shapes: None,
                                    base_font_bits: self.text_style().font_size.to_bits(),
                                    zoom: ax_zoom,
                                    layout_width,
                                    legs: rel.clone(),
                                });
                            }
                            rel
                        }
                    };
                    let o = local_origin(entry);
                    rel.into_iter()
                        .map(|l| {
                            l.map(|l| {
                                (
                                    [o.x + l.x, o.y + l.y, l.width, l.height],
                                    l.positions,
                                    l.widths,
                                )
                            })
                        })
                        .collect()
                }
                _ => vec![None; pieces.len()],
            };
            block_runs.push((
                runs.len(),
                pieces
                    .iter()
                    .map(|piece| crate::text_ax::AxRunSpan {
                        range: piece.range,
                        rtl: piece.rtl,
                        continues_line: piece.continues_line,
                    })
                    .collect(),
            ));
            for (k, (piece, leg)) in pieces.into_iter().zip(legs).enumerate() {
                let (bounds_leg, positions_leg, widths_leg) = match leg {
                    Some((b, p, w)) => (Some(b), Some(p), Some(w)),
                    None => (None, None, None),
                };
                // Card P4 (GAPS G76) — the incremental-publish re-attach gate.
                // Fold EVERYTHING that determines this run's emitted accesskit
                // node into an O(1) version so the publisher can keep an
                // unchanged run's node instead of rebuilding one per document
                // block every keystroke:
                //   * TEXT (`text` / `character_lengths` / `word_starts`, the
                //     run's range and direction) is a pure function of
                //     `(block_version, joined, window direction)` — the cache is
                //     keyed on exactly that — plus the run's index in its block.
                //   * GEOMETRY: an off-screen run (`bounds_leg == None`) emits a
                //     text-only node, so it folds nothing more and stays stable
                //     across scroll/zoom. A visible run folds its `bounds` plus
                //     the `(ax_zoom, layout_width)` its run-local
                //     positions/widths derive from (both can move WITHOUT a
                //     block-version bump — a page-setup or zoom change
                //     re-shapes/re-scales in place).
                // Object-bearing blocks splice renderer-supplied alt text the
                // block version cannot see (see `has_objects` above) → `None` =
                // always rebuild, the honest non-opted-in behavior.
                let run_version = if has_objects {
                    None
                } else {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    block_version.hash(&mut hasher);
                    joined.hash(&mut hasher);
                    window_rtl.hash(&mut hasher);
                    k.hash(&mut hasher);
                    // Card `w5-165`: the run's row split (its range and line
                    // link) moves with a re-wrap, no block version bump.
                    piece.range.hash(&mut hasher);
                    piece.continues_line.hash(&mut hasher);
                    match &bounds_leg {
                        Some(b) => {
                            1u8.hash(&mut hasher);
                            for v in b {
                                v.to_bits().hash(&mut hasher);
                            }
                            // w5-188 — the SHAPED base (the reading scale in it).
                            self.text_style().font_size.to_bits().hash(&mut hasher);
                            ax_zoom.to_bits().hash(&mut hasher);
                            index.layout_width().to_bits().hash(&mut hasher);
                            if let Some(DocViewTransform::Paged(geometry)) = tx.as_ref() {
                                if let Some(entry) = index.entries().get(i) {
                                    if let Some(shape) =
                                        geometry.fragments_of(i).find_map(|slice| {
                                            slice.entry(entry).shaped().filter(|shape| {
                                                slice.owns_caret(
                                                    shape,
                                                    BytePos(piece.range.0),
                                                    openapp_text::Affinity::Downstream,
                                                )
                                            })
                                        })
                                    {
                                        shape.cache_key().hash(&mut hasher);
                                    }
                                }
                            }
                        }
                        None => 0u8.hash(&mut hasher),
                    }
                    Some(hasher.finish())
                };
                runs.push(
                    openapp_a11y::AxTextRun::new(piece.ax_text, piece.character_lengths)
                        .with_layout_direction(if piece.rtl {
                            openapp_geo::LayoutDirection::Rtl
                        } else {
                            openapp_geo::LayoutDirection::Ltr
                        })
                        .with_continues_line(piece.continues_line)
                        .with_word_starts(piece.word_starts)
                        .with_bounds(bounds_leg)
                        .with_character_positions(positions_leg)
                        .with_character_widths(widths_leg)
                        .with_version(run_version),
                );
            }
        }
        // DocCaret → (run, character): the block's run that holds the byte (a
        // byte at a run boundary inside the paragraph opens the next run; a
        // caret at paragraph end points AT the join terminator — the break
        // counts as that run's final character, the line-of-terminator
        // convention). The shared packer counts the published <=255-byte
        // addressable characters, including chunks within an oversized grapheme.
        // w5-141b2 — the run through the ONE AX caret rule
        // (`text_ax::ax_caret_position`); a caret the clamp moved stands downstream.
        let position = |placed: Placed<DocCaret>| -> openapp_a11y::AxTextPosition {
            let c = m.clamp(placed.at);
            let affinity = if c == placed.at {
                placed.affinity
            } else {
                openapp_text::Affinity::Downstream
            };
            let text = Self::ax_model_text(&m, c.block);
            let (first, spans) = &block_runs[c.block];
            let mut position = crate::text_ax::ax_caret_position(&text, spans, c.pos.0, affinity);
            position.run += *first;
            position
        };
        let caret = self.session.body_caret();
        let anchor = self
            .session
            .body_anchor()
            .map_or(Placed::down(caret.at), Placed::down);
        let mut selection = Some((position(anchor), position(caret)));
        let c = m.clamp(caret.at);
        if self.preedit.is_active()
            && let Some(paragraph) = m.block(c.block).as_paragraph()
        {
            let target = position(Placed::down(c));
            let (first, spans) = &block_runs[c.block];
            let (start, end) = spans[target.run - *first].range;
            let text = Self::ax_model_text(&m, c.block);
            let local = c.pos.0.saturating_sub(start).min(end - start);
            let objects: Vec<(usize, String)> = paragraph
                .text()
                .objects()
                .filter(|(_, at, _)| at.0 >= start && at.0 < end)
                .map(|(_, at, payload)| {
                    (
                        at.0 - start,
                        object_alt_text(self.object_renderer.borrow().as_deref(), &payload),
                    )
                })
                .collect();
            if let Some(character) = self.preedit.splice_ax_run(
                &mut runs[target.run],
                &text[start..end],
                local,
                |composed, boundaries, inserted| {
                    let shifted: Vec<_> = objects
                        .into_iter()
                        .map(|(at, description)| {
                            (if at >= local { at + inserted } else { at }, description)
                        })
                        .collect();
                    if shifted.is_empty() {
                        (
                            composed.to_string(),
                            crate::text_ax::character_lengths(composed, boundaries),
                        )
                    } else {
                        build_ax_text_with_objects(composed, boundaries, &shifted)
                    }
                },
            ) {
                let pos = openapp_a11y::AxTextPosition::new(target.run, character);
                selection = Some((pos, pos));
            }
        }
        *self.ax_published_runs.borrow_mut() =
            block_runs.into_iter().map(|(_, ranges)| ranges).collect();
        Some(openapp_a11y::AxTextContent::new(runs).with_selection(selection))
    }
}
