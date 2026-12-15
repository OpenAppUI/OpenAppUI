//! Synthetic geometry for the paragraph TAIL that Skia's `get_rects_for_range`
//! drops (the multi-script wrap-truncation bug).
//!
//! # Why this exists
//!
//! On skia-safe 0.97 + the macOS default `FontMgr`, a paragraph that mixes
//! several CJK / emoji font runs across multiple lines hits a Skia
//! `get_rects_for_range` / line-metric **rect-enumeration cascade**: once a
//! certain font-run transition occurs, Skia stops emitting glyph rects (and
//! caps `get_line_metrics()` / `height()`) for **every** byte after it — even
//! subsequent plain-Latin lines. The glyphs still SHAPE (`.notdef` count is 0,
//! and `Paragraph::paint` renders them via its own path), but every
//! coordinate-mapping query (`get_rects_for_range`, `get_line_metrics`) is
//! BLIND for the dropped tail.
//!
//! Concretely, for the multi-script editor seed at the 409px editor well, Skia
//! lays out only ~6 visual rows covering bytes 0..188 (English, Chinese, and
//! the first rows of Japanese) and then drops the rest of the Japanese line,
//! the whole Korean line, and the whole Emoji line. A click over where the user
//! SEES the Emoji line hit-tests into the last Japanese wrap row (byte ~187),
//! so the caret paints on the Emoji line but backspace/typing edits Japanese —
//! the click→edit divergence the user reported.
//!
//! No Skia-level knob fixes it: `enable_font_fallback`,
//! `set_default_font_manager_and_family_names` with an explicit CJK/emoji
//! chain, and shaping through a covering face were all verified to leave the
//! cascade in place (the truncation is in Skia's rect enumeration, not in font
//! coverage).
//!
//! # What this does
//!
//! At layout time — where the [`TextLayoutEngine`](crate::TextLayoutEngine)'s
//! `FontCollection` is available — we detect the shaping frontier (the last
//! byte Skia gave a real glyph box for), then RE-SHAPE the dropped tail one
//! logical line at a time (each fragment shapes fine in isolation — the cascade
//! is cross-run within ONE paragraph, not a coverage gap) and STACK the
//! re-shaped rows into synthetic visual bands below the last real band. The
//! result is a flat, foreign-type-free per-byte geometry table
//! ([`SyntheticGeometry`]) the paragraph's query helpers consult for any byte
//! past the frontier, so `glyph_boxes_for_test` / `caret_rect` /
//! `line_box_for_byte` / `hit_test` / `line_range` / `line_count` all bind the
//! dropped lines to distinct, monotonic vertical bands.
//!
//! The table holds only primitives (`f32` / `usize`), so it lives on the
//! foreign-type-clean public [`LaidOutParagraph`](crate::LaidOutParagraph)
//! without leaking `skia_safe::*`.

extern crate alloc;
use alloc::vec::Vec;

/// One re-shaped glyph box in the synthetic tail, in paragraph-local
/// coordinates (the synthetic band's y-offset already folded in).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SynthGlyph {
    /// Byte offset of the glyph's leading char boundary in the FULL source text.
    pub(crate) byte: usize,
    /// Left edge (paragraph-local x).
    pub(crate) left: f32,
    /// Top edge (paragraph-local y, band offset folded in).
    pub(crate) top: f32,
    /// Right edge.
    pub(crate) right: f32,
    /// Bottom edge.
    pub(crate) bottom: f32,
    /// The glyph's character is right-to-left (an odd UAX #9
    /// level under the paragraph's base). Its LEADING edge is then `right`
    /// and its trailing edge `left`.
    pub(crate) rtl: bool,
}

impl SynthGlyph {
    /// The caret x BEFORE this character (its leading edge by its direction).
    #[inline]
    pub(crate) fn leading_x(&self) -> f32 {
        if self.rtl {
            self.right
        } else {
            self.left
        }
    }

    /// The caret x AFTER this character (its trailing edge by its direction).
    #[inline]
    pub(crate) fn trailing_x(&self) -> f32 {
        if self.rtl {
            self.left
        } else {
            self.right
        }
    }
}

/// A synthetic visual band (one re-shaped row) covering a byte span of the
/// dropped tail.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SynthBand {
    /// First byte (inclusive, char boundary) of the band's content.
    pub(crate) byte_start: usize,
    /// One past the last byte (exclusive, char boundary) of the band; for a
    /// `\n`-terminated logical line this INCLUDES the terminating `\n` (abutment
    /// contract, mirroring [`LaidOutParagraph::line_range`]).
    pub(crate) byte_end: usize,
    /// Band top (paragraph-local y).
    pub(crate) top: f32,
    /// Band advance (row-to-row height).
    pub(crate) height: f32,
    /// Band's left edge (for a below-height / left-of-line hit clamp).
    pub(crate) left: f32,
    /// Band's right content edge (for a right-of-line hit clamp).
    pub(crate) right: f32,
    /// `true` when `byte_end` includes a terminating `\n` (so the caret's
    /// content-end sits at `byte_end - 1`, just before the newline).
    pub(crate) newline_terminated: bool,
}

/// Per-byte synthetic geometry for the paragraph tail Skia dropped.
///
/// Empty (`bands.is_empty()`) for the overwhelming common case — a paragraph
/// whose whole extent Skia laid out reliably (all Latin, short mixed text, any
/// paragraph without the multi-CJK/emoji cascade). Query helpers first ask
/// [`Self::covers`]; when it is `false` they take their normal Skia path
/// unchanged, so the byte-for-byte behavior of every non-truncated paragraph is
/// untouched.
#[derive(Clone, Debug, Default)]
pub(crate) struct SyntheticGeometry {
    /// The frontier: the first FULL-text byte the synthetic tail owns. Every
    /// byte `>= frontier` is served from this table; every byte `< frontier`
    /// keeps its Skia geometry. `usize::MAX` (via `Default`) when there is no
    /// tail — [`Self::covers`] is then always `false`.
    frontier: usize,
    /// The synthetic bands, top-to-bottom (monotonic non-decreasing `top`).
    bands: Vec<SynthBand>,
    /// The re-shaped glyph boxes across all bands, in ascending byte order.
    glyphs: Vec<SynthGlyph>,
    /// The paragraph's real (Skia) visual-row count — the synthetic bands are
    /// numbered from here up, so [`Self::total_line_count`] can be reported.
    real_line_count: usize,
    /// The synthetic tail's bottom-most y (for the below-height hit clamp).
    tail_bottom: f32,
}

impl SyntheticGeometry {
    // Keep the same native recovery geometry while removing only a synthetic
    // line separator from its original-source byte attribution.
    pub(crate) fn remove_context_boundary(&mut self, start: usize) {
        let remap = |byte: usize| {
            if byte <= start {
                byte
            } else {
                byte.saturating_sub(3).max(start)
            }
        };
        if self.frontier != usize::MAX {
            self.frontier = remap(self.frontier);
        }
        for band in &mut self.bands {
            band.byte_start = remap(band.byte_start);
            band.byte_end = remap(band.byte_end);
        }
        for glyph in &mut self.glyphs {
            glyph.byte = remap(glyph.byte);
        }
    }

    /// An empty table — no tail was dropped. `covers` is always `false`.
    pub(crate) fn none() -> Self {
        Self {
            frontier: usize::MAX,
            bands: Vec::new(),
            glyphs: Vec::new(),
            real_line_count: 0,
            tail_bottom: 0.0,
        }
    }

    /// Construct from the resolved parts (called by the builder in
    /// `layout.rs`, which owns the Skia font collection).
    pub(crate) fn new(
        frontier: usize,
        bands: Vec<SynthBand>,
        glyphs: Vec<SynthGlyph>,
        real_line_count: usize,
    ) -> Self {
        let tail_bottom = bands
            .iter()
            .map(|b| b.top + b.height)
            .fold(f32::NEG_INFINITY, f32::max);
        Self {
            frontier,
            bands,
            glyphs,
            real_line_count,
            tail_bottom: if tail_bottom.is_finite() {
                tail_bottom
            } else {
                0.0
            },
        }
    }

    /// Whether byte `b` is served by the synthetic tail (`b >= frontier` and a
    /// tail exists).
    #[inline]
    pub(crate) fn covers(&self, b: usize) -> bool {
        !self.bands.is_empty() && b >= self.frontier
    }

    /// Whether any tail exists at all.
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.bands.is_empty()
    }

    /// The frontier byte (first byte the tail owns). `usize::MAX` when empty.
    #[inline]
    pub(crate) fn frontier(&self) -> usize {
        self.frontier
    }

    /// The tail's bottom-most y — the paragraph's true height is
    /// `max(skia_height, tail_bottom)`.
    #[inline]
    pub(crate) fn tail_bottom(&self) -> f32 {
        self.tail_bottom
    }

    /// The tail's top-most band `top` (the y where the synthetic tail begins),
    /// or `f32::MAX` when there is no tail (so a `y >= tail_top_or_max()` gate is
    /// never satisfied).
    #[inline]
    pub(crate) fn tail_top_or_max(&self) -> f32 {
        self.bands.first().map(|b| b.top).unwrap_or(f32::MAX)
    }

    /// Total visual-row count = real Skia rows + synthetic bands.
    #[inline]
    pub(crate) fn total_line_count(&self) -> usize {
        self.real_line_count + self.bands.len()
    }

    /// The synthetic band at overall visual-row index `line_index` (which must
    /// be `>= real_line_count`), or `None` if out of range.
    pub(crate) fn band_for_line(&self, line_index: usize) -> Option<&SynthBand> {
        line_index
            .checked_sub(self.real_line_count)
            .and_then(|i| self.bands.get(i))
    }

    /// The glyph boxes overlapping the byte range `[start, end)` — the
    /// synthetic analogue of Skia's `get_rects_for_range`.
    ///
    /// Consumed only by the __test-support paragraph accessor (`paragraph.rs`), so
    /// it carries the same gate: a plain build (the Windows default world, where
    /// no macOS-only dev-dep table pulls `__test-support` in) has no caller.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn boxes_for_range(&self, start: usize, end: usize) -> Vec<(f32, f32, f32, f32)> {
        self.glyphs
            .iter()
            .filter(|g| g.byte >= start && g.byte < end)
            .map(|g| (g.left, g.top, g.right, g.bottom))
            .collect()
    }

    /// The ink box `(left, top, right, bottom)` and direction
    /// of the glyph(s) starting inside `[start, end)` (one character), or
    /// `None` when no glyph starts there (a hard break, a cluster interior).
    pub(crate) fn char_box(&self, start: usize, end: usize) -> Option<(f32, f32, f32, f32, bool)> {
        let mut acc: Option<(f32, f32, f32, f32, bool)> = None;
        for g in self
            .glyphs
            .iter()
            .filter(|g| g.byte >= start && g.byte < end)
        {
            acc = Some(match acc {
                None => (g.left, g.top, g.right, g.bottom, g.rtl),
                Some((l, t, r, b, rtl)) => (
                    l.min(g.left),
                    t.min(g.top),
                    r.max(g.right),
                    b.max(g.bottom),
                    rtl || g.rtl,
                ),
            });
        }
        acc
    }

    /// The synthetic band whose content byte span contains `b`, or the nearest
    /// one (the last band for a byte past the final band's end).
    pub(crate) fn band_containing(&self, b: usize) -> Option<&SynthBand> {
        for band in &self.bands {
            if b >= band.byte_start && b < band.byte_end {
                return Some(band);
            }
        }
        // A byte at/after the last band's end (e.g. the doc-end caret) binds to
        // the last band.
        self.bands.last().filter(|last| b >= last.byte_start)
    }

    /// The leading-edge caret box `(x, top, height)` for byte `b` in the tail:
    /// the left edge of the glyph starting at `b`, or the trailing edge of the
    /// previous glyph on the band, or the band's left edge.
    /// Selection boxes for the covered sub-range `range` (callers clamp to
    /// `>= frontier`), one `(left, top, right, bottom)` per synthetic band
    /// the range crosses.
    ///
    /// Added for `LaidOutParagraph::selection_rects`: it previously had NO
    /// synthetic path at all, so any selection/decoration band over the
    /// re-shaped tail came from Skia's blind rect enumeration — visibly
    /// shifted bands (live-smoke "double-click selected `ntent`" on an
    /// em-dash line whose whole single-line shape was synthetic-covered).
    pub(crate) fn range_rects(&self, range: core::ops::Range<usize>) -> Vec<(f32, f32, f32, f32)> {
        let mut out = Vec::new();
        for band in &self.bands {
            let s = range.start.max(band.byte_start).max(self.frontier);
            let e = range.end.min(band.byte_end);
            if s >= e {
                continue;
            }
            // Leading edge at `s`, trailing edge at `e`, from the same
            // glyph table `caret_box` reads.
            let mut left = f32::INFINITY;
            let mut right = f32::NEG_INFINITY;
            for g in self.glyphs.iter().filter(|g| g.byte >= s && g.byte < e) {
                left = left.min(g.left);
                right = right.max(g.right);
            }
            if left > right {
                // No glyph STARTS inside the sub-range (e.g. a range interior
                // to one wide cluster): fall back to caret edges.
                match (self.caret_box(s), self.caret_box(e)) {
                    (Some((l, ..)), Some((r, ..))) => {
                        left = l;
                        right = r;
                    }
                    _ => continue,
                }
            }
            out.push((left, band.top, right.max(left), band.top + band.height));
        }
        out
    }

    pub(crate) fn caret_box(&self, b: usize) -> Option<(f32, f32, f32)> {
        // Exact glyph starting at `b`: its leading edge, by its direction
        // (card `w5-141`: the right edge of a right-to-left character).
        if let Some(g) = self.glyphs.iter().find(|g| g.byte == b) {
            return Some((g.leading_x(), g.top, (g.bottom - g.top).max(0.0)));
        }
        // Otherwise the byte sits at/after a band's content (e.g. end-of-line or
        // a `\n`): use the band and the last glyph before `b` on that band.
        let band = self.band_containing(b)?;
        // Trailing edge of the last glyph strictly before `b` within the band,
        // by that glyph's direction (card `w5-141`: after a right-to-left
        // character the caret stands at its LEFT edge).
        let prev = self
            .glyphs
            .iter()
            .filter(|g| g.byte < b && g.byte >= band.byte_start && g.byte < band.byte_end)
            .max_by_key(|g| g.byte);
        if let Some(g) = prev {
            return Some((g.trailing_x(), g.top, (g.bottom - g.top).max(0.0)));
        }
        // Empty band content (rare): caret at the band's left edge.
        Some((band.left, band.top, band.height))
    }

    /// The trailing-edge caret box `(x, top, height)` of the
    /// last glyph that starts before `b` (the Upstream caret at `b`), by that
    /// glyph's direction, on its own band. `None` when no glyph precedes `b`.
    pub(crate) fn trailing_box_before(&self, b: usize) -> Option<(f32, f32, f32)> {
        let g = self
            .glyphs
            .iter()
            .filter(|g| g.byte < b)
            .max_by_key(|g| g.byte)?;
        Some((g.trailing_x(), g.top, (g.bottom - g.top).max(0.0)))
    }

    /// Hit-test a paragraph-local point `(x, y)` that falls within (or below)
    /// the synthetic tail's vertical extent → a byte offset. Returns `None`
    /// when `y` is above the tail (the caller should use its Skia path).
    pub(crate) fn hit_test(&self, x: f32, y: f32, text_len: usize) -> Option<usize> {
        if self.bands.is_empty() {
            return None;
        }
        let first_top = self.bands[0].top;
        if y < first_top {
            return None; // above the tail — Skia owns it
        }
        // Below the whole tail: clamp to the document end.
        if y > self.tail_bottom {
            return Some(text_len);
        }
        // Pick the band whose vertical extent contains `y`, else the nearest.
        let band = self
            .bands
            .iter()
            .find(|b| y >= b.top && y <= b.top + b.height)
            .or_else(|| {
                self.bands.iter().min_by(|a, b| {
                    let da = (y - (a.top + a.height * 0.5)).abs();
                    let db = (y - (b.top + b.height * 0.5)).abs();
                    da.partial_cmp(&db).unwrap_or(core::cmp::Ordering::Equal)
                })
            })?;
        let on_band = |g: &&SynthGlyph| g.byte >= band.byte_start && g.byte < band.byte_end;
        // Beside the band's content: the OUTER side of the glyph at that edge,
        // by its direction (card `w5-141`). Left of a left-to-right glyph is
        // its leading side — the band start, as before; left of a
        // right-to-left glyph is its TRAILING side — the byte after it (a
        // right-to-left line's end). Mirrored on the right.
        if x <= band.left {
            let edge = self
                .glyphs
                .iter()
                .filter(on_band)
                .min_by(|a, b| a.left.total_cmp(&b.left));
            return Some(match edge {
                Some(g) if g.rtl => self.byte_after(g, band, text_len),
                _ => band.byte_start,
            });
        }
        // (A left-to-right edge answers the band end, never past the
        // terminating `\n`; `byte_end` already caps to nl+1, so step back off
        // the `\n`.)
        if x >= band.right {
            let edge = self
                .glyphs
                .iter()
                .filter(on_band)
                .max_by(|a, b| a.right.total_cmp(&b.right));
            return Some(match edge {
                Some(g) if g.rtl => g.byte,
                _ => self.content_end_of_band(band, text_len),
            });
        }
        // Within the band: nearest glyph by x-center; the click on the glyph's
        // LEADING half (by its direction) answers its byte, on its TRAILING
        // half the next character's byte (card `w5-141`: in a right-to-left
        // glyph the leading half is the right one).
        let mut best: Option<(&SynthGlyph, f32)> = None;
        for g in self
            .glyphs
            .iter()
            .filter(|g| g.byte >= band.byte_start && g.byte < band.byte_end)
        {
            let center = (g.left + g.right) * 0.5;
            let d = (x - center).abs();
            if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((g, d));
            }
        }
        if let Some((g, _)) = best {
            let right_half = x > (g.left + g.right) * 0.5;
            if right_half != g.rtl {
                // The trailing half → the byte AFTER this glyph.
                return Some(self.byte_after(g, band, text_len));
            }
            return Some(g.byte);
        }
        Some(band.byte_start)
    }

    /// The byte after glyph `g` on `band`: the next glyph's byte (the next
    /// char boundary with a glyph), else the band's content end.
    fn byte_after(&self, g: &SynthGlyph, band: &SynthBand, text_len: usize) -> usize {
        self.glyphs
            .iter()
            .filter(|o| o.byte > g.byte && o.byte < band.byte_end)
            .min_by_key(|o| o.byte)
            .map(|o| o.byte)
            .unwrap_or_else(|| self.content_end_of_band(band, text_len))
    }

    /// The band's content END (the caret position at the end of the band's
    /// text), stepping back off a terminating `\n` so a right-edge click on the
    /// band never crosses the hard newline into the next logical line.
    fn content_end_of_band(&self, band: &SynthBand, text_len: usize) -> usize {
        let end = band.byte_end.min(text_len);
        // A `\n`-terminated band's `byte_end` is `nl + 1`; the caret's content
        // end sits just before the `\n` so a right-edge click never crosses the
        // hard newline into the next logical line. A soft-wrap continuation band
        // or the final (unterminated) band keeps `byte_end`.
        if band.newline_terminated && end > band.byte_start {
            return end - 1;
        }
        end
    }
}
