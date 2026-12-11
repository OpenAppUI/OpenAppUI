//! Line-oriented layout — the engine tier for code-editor-grade surfaces.
//!
//! The paragraph engine's unit of layout is *the whole model*: one
//! `TextModel` shapes into one [`LaidOutParagraph`], re-shaped whenever
//! content or width changes. That is right for fields and comment boxes
//! (`TextField` / `TextArea` / `RichTextArea`) and wrong for an editor over a
//! 100k-line buffer, where every keystroke would re-shape everything.
//!
//! This module holds the inverse invariant: **the unit of layout is the
//! line.** Lines are shaped independently and unwrapped (shaping at infinite
//! width is the editor's wrap-off), cached by content, and only ever shaped
//! on demand — so a viewport showing ~60 lines touches ~60 cache entries no
//! matter how large the buffer is.
//!
//! Three pieces:
//! - [`LineIndex`] — byte offsets of line starts over a text snapshot, the
//!   `line ↔ byte` mapping every other piece keys on, and a producer of
//!   [`LineInfo`].
//! - [`LineShapeCache`] — per-line shaping through the existing
//!   [`TextLayoutEngine`], memoized on line content (single uniform
//!   [`TextStyle`] per cache; a style change flushes).
//! - [`visible_lines`] — the culling arithmetic mapping a scroll offset +
//!   viewport height to the line range worth shaping/painting at all.
//!
//! Bounds worth knowing:
//! - `LineIndex` supports incremental [`LineIndex::splice`] for known edits
//!   (re-scans only the affected line span; the tail line-start shift is an
//!   O(lines-after-edit) `Vec` mem-move — see its honest complexity note);
//!   `from_text` remains the O(text) full-rebuild path for unknown mutations.
//! - Per-run styling rides the styled-shaping seam:
//!   [`LineShapeCache::shape_highlighted`] shapes a line under app-supplied
//!   [`HighlightSpan`]s (syntax highlighting), memoized on content + spans.
//!   The plain [`LineShapeCache::shape`] remains the uniform-style fast path.
//! - Hard tabs: real tab stops come from `ParagraphOptions::tab_width`
//!   (plain path) /
//!   [`TextLayoutEngine::layout_styled_items_with_options`] (styled path,
//!   the seam a stop-aware `shape_highlighted` consumer threads options
//!   through). This cache's own `shape`/`shape_highlighted` still shape
//!   default options (raw-U+0009 advance) — a tab-stop-aware editor tier
//!   passes options explicitly; stops are measured in unwrapped x-space
//!   (exact at this cache's infinite-width tier).

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use openapp_geo::Rect;

use crate::layout::{LineInfo, StyledLayoutItem, TextLayoutEngine};
use crate::paragraph::LaidOutParagraph;
use crate::resolved_style::ResolvedRunStyle;
use crate::style::TextStyle;

/// Byte offsets of line starts over one text snapshot.
///
/// A "line" is a maximal `\n`-free run; the trailing `\n` (and a `\r` before
/// it) belongs to the line for *addressing* (`line_of_byte`) but is excluded
/// from [`Self::line_range`] so shaped content never contains the
/// terminator. Empty text is one empty line (a text surface always has
/// somewhere to put the caret).
///
/// `Eq` is derived (not just `PartialEq`): every field is an integer
/// (`Vec<usize>` / `usize` / `Vec<u8>`), so `==` is already **total** — no
/// float, no `NaN` in reach. That is what lets the type carry the
/// [`ReflexiveEq`](openapp_geo::ReflexiveEq) marker in `memo_eq_impls.rs` and
/// so be a plain `openapp_signals::derived` output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineIndex {
    /// Byte offset of each line's first byte. `starts[0] == 0` always.
    starts: Vec<usize>,
    /// Total snapshot length, the exclusive end of the last line.
    text_len: usize,
    /// Whether each line ends in `\r\n` (true) vs `\n`/EOF — consulted by
    /// `line_range` to strip the `\r`. Stored as the count of terminator
    /// bytes (0 for the final unterminated line, 1 for `\n`, 2 for `\r\n`).
    term_lens: Vec<u8>,
}

impl LineIndex {
    /// Index `text`. O(len) — called once per model version, not per line.
    pub fn from_text(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        let mut term_lens = Vec::new();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                term_lens.push(if i > 0 && bytes[i - 1] == b'\r' { 2 } else { 1 });
                starts.push(i + 1);
            }
        }
        term_lens.push(0); // final line is unterminated
        Self {
            starts,
            text_len: text.len(),
            term_lens,
        }
    }

    /// Number of lines. At least 1, even for empty text.
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Byte offset of line `i`'s first byte.
    ///
    /// # Panics
    /// If `i >= line_count()`.
    pub fn line_start(&self, i: usize) -> usize {
        self.starts[i]
    }

    /// The CONTENT range of line `i` — terminator (`\n` / `\r\n`) excluded,
    /// so slicing the snapshot with it yields exactly what gets shaped.
    ///
    /// # Panics
    /// If `i >= line_count()`.
    pub fn line_range(&self, i: usize) -> core::ops::Range<usize> {
        let start = self.starts[i];
        let end = self
            .starts
            .get(i + 1)
            .map(|next| next - self.term_lens[i] as usize)
            .unwrap_or(self.text_len);
        start..end
    }

    /// The line containing byte `pos`. A position ON a terminator addresses
    /// the line it terminates; `pos >= text_len` addresses the last line
    /// (caret-at-EOF).
    pub fn line_of_byte(&self, pos: usize) -> usize {
        // partition_point: count of starts <= pos, minus one.
        self.starts.partition_point(|&s| s <= pos).saturating_sub(1)
    }

    /// Incrementally update the index after an edit: the byte range
    /// `edited` — in the PRE-edit text this index still describes — was
    /// replaced by `inserted`, yielding `full_text` (the POST-edit text).
    /// Returns the number of lines re-scanned (the incremental-reindex
    /// observable; a non-incremental rebuild would "re-scan" `line_count`).
    ///
    /// Only the line span the edit touches is re-scanned; every line start
    /// after the edit is shifted by the byte delta. The result is
    /// bit-for-bit equal to [`from_text`](Self::from_text) over `full_text`
    /// (property-tested under randomized multibyte edit sequences —
    /// `splice_equivalent_to_rebuild_under_random_edits`).
    ///
    /// # Precondition
    /// `self` indexes the pre-edit text, and
    /// `full_text == pre[..edited.start] + inserted + pre[edited.end..]`.
    /// The CodeArea widget upholds this by splicing `Doc.text` with the same
    /// `(edited, inserted)` immediately before calling this — the coherent
    /// (text, index) snapshot is rebuilt/spliced together, never piecewise.
    /// `edited` must be char-boundary-aligned (as `String::replace_range`
    /// requires of the paired text splice).
    ///
    /// # Complexity — the HONEST bound
    /// **O(bytes re-scanned + line-starts after the edit).** The re-scan is
    /// linear in the affected line span's new length (one line for an
    /// in-line keystroke). The tail shift is a `Vec<usize>` mem-move that
    /// touches every line start past the edit, so an edit at the TOP of an
    /// N-line buffer still pays O(N) for the shift — this is NOT O(edit) in
    /// the worst case. A gap-buffered / rope-of-line-starts index would make
    /// the shift O(1); that is the recorded follow-on. Even so this is a
    /// decisive win over `from_text`, which re-scans AND re-hashes the whole
    /// buffer every keystroke: the common case (typing near the viewport)
    /// shifts only the starts below the caret, and no bytes above it are
    /// re-touched.
    pub fn splice(
        &mut self,
        edited: core::ops::Range<usize>,
        inserted: &str,
        full_text: &str,
    ) -> usize {
        let delta: isize = inserted.len() as isize - (edited.end - edited.start) as isize;
        let first_line = self.line_of_byte(edited.start);
        let last_line = self.line_of_byte(edited.end);
        let region_start = self.starts[first_line];
        // `last_is_final`: the edit's end sits on the final line, so the
        // re-scan region runs to EOF (its last line is unterminated).
        // Otherwise the region ends at the first PRESERVED line start after
        // the edit — the old start of line `last_line + 1`, shifted.
        let last_is_final = last_line + 1 >= self.starts.len();
        let new_region_end = if last_is_final {
            full_text.len()
        } else {
            self.starts[last_line + 1].wrapping_add_signed(delta)
        };

        let (region_starts, region_terms) = scan_region(
            full_text.as_bytes(),
            region_start,
            new_region_end,
            last_is_final,
        );
        let rescanned = region_starts.len();

        // Shift the preserved tail's line starts by the byte delta (the
        // O(lines-after-edit) mem-move the complexity note is honest about).
        for s in &mut self.starts[last_line + 1..] {
            *s = s.wrapping_add_signed(delta);
        }
        // Replace the affected span's starts + terminators with the re-scan.
        self.starts.splice(first_line..=last_line, region_starts);
        self.term_lens.splice(first_line..=last_line, region_terms);
        self.text_len = full_text.len();
        rescanned
    }

    /// Materialize [`LineInfo`] for line `i` under a uniform `line_height`
    /// grid — `bounds` in surface-local coordinates (x 0, full `width`).
    /// The first in-tree producer of the `LineInfo` shape.
    ///
    /// # Panics
    /// If `i >= line_count()`.
    pub fn line_info(&self, i: usize, line_height: f32, width: f32) -> LineInfo {
        LineInfo {
            byte_range: self.line_range(i),
            bounds: Rect::new(0.0, i as f32 * line_height, width, line_height),
        }
    }
}

/// Scan `bytes[start..end)` into `(line_starts, terminator_lens)`, the
/// shape [`LineIndex::splice`] splices in place. Mirrors
/// [`LineIndex::from_text`]'s per-byte logic exactly (including the `\r\n`
/// terminator detection keyed on the ACTUAL preceding byte, so the two
/// stay equivalent).
///
/// `reaches_eof` distinguishes the two region shapes:
/// - `true`: the region runs to the text's end, so its last line is
///   unterminated — a terminator length of 0 is emitted for it (matching
///   `from_text`'s trailing `push(0)`).
/// - `false`: the region ends exactly at a preserved line start, so the
///   trailing start that the region's final `\n` produces belongs to the
///   preserved tail — it is dropped, leaving one `(start, term)` pair per
///   line fully inside the region.
fn scan_region(bytes: &[u8], start: usize, end: usize, reaches_eof: bool) -> (Vec<usize>, Vec<u8>) {
    let mut starts = vec![start];
    let mut terms: Vec<u8> = Vec::new();
    let mut i = start;
    while i < end {
        if bytes[i] == b'\n' {
            terms.push(if i > 0 && bytes[i - 1] == b'\r' { 2 } else { 1 });
            starts.push(i + 1);
        }
        i += 1;
    }
    if reaches_eof {
        // The final line of the document is unterminated.
        terms.push(0);
    } else {
        // The region's last `\n` pushed a start == `end` (a preserved
        // line start); it is not a re-scanned line. A non-EOF region
        // always ends just past a `\n`, so `starts.len() >= 2` here.
        starts.pop();
    }
    (starts, terms)
}

/// Per-line shaping memo over the existing [`TextLayoutEngine`].
///
/// Entries key on line CONTENT (not line number), so an edit to line 341
/// leaves every other line's shape a cache hit — including after the index
/// renumbers them — and N identical lines (blank lines!) share one entry.
/// Shaping is at `f32::INFINITY` width: unwrapped, the editor-tier wrap-off.
///
/// One base [`TextStyle`] per cache generation: passing a different style
/// flushes. Per-run styling (syntax highlighting) enters through
/// [`Self::shape_highlighted`], whose entries key on content + spans and
/// share this map (a highlighted and a plain shaping of the same line are
/// distinct entries — the highlighted key carries a domain tag).
pub struct LineShapeCache {
    engine: TextLayoutEngine,
    map: HashMap<u64, Held>,
    /// Bytes of line text across the entries: what a shaping costs to hold
    /// grows with the length of its line.
    text_bytes: usize,
    /// Counts [`Self::release_unused`] calls; an entry remembers the count
    /// at its last use.
    pass: u64,
    /// The style the current entries were shaped under.
    style: Option<TextStyle>,
    /// Crude bound: at `capacity` entries the map is flushed wholesale.
    /// (An LRU is a follow-on; content-keying makes wholesale flush cheap to
    /// recover from — the next frame re-shapes only the visible lines.)
    capacity: usize,
    /// Tab-stop width forwarded to the engine
    /// ([`crate::ParagraphOptions::tab_width`]) — a CACHE-GENERATION input
    /// exactly like `style`: entries shaped under one tab width answer
    /// geometry for that width only, so changing it flushes wholesale
    /// (two widths sharing content keys would serve stale gap advances).
    /// `None` (default) = Skia's default tab advance, byte-identical to
    /// the pre-tab-stop cache.
    tab_width: Option<f32>,
}

/// One memoized shaping.
struct Held {
    shaped: Rc<LaidOutParagraph>,
    /// Length of the line it was shaped from.
    text_bytes: usize,
    /// The cache's `pass` when it was last shaped or returned.
    used: u64,
}

impl LineShapeCache {
    /// A cache over a fresh engine (system font collection), bounded to
    /// `capacity` entries.
    pub fn new(capacity: usize) -> Self {
        Self {
            engine: TextLayoutEngine::new(),
            map: HashMap::new(),
            text_bytes: 0,
            pass: 0,
            style: None,
            capacity: capacity.max(1),
            tab_width: None,
        }
    }

    /// Set the tab-stop width (logical px per stop; `None` = Skia default
    /// advance). A CHANGE flushes the cache — see the field rustdoc. The
    /// value is routed through the engine's finiteness SSOT at layout
    /// time, so a non-finite width degrades to `None` there.
    pub fn set_tab_width(&mut self, tab_width: Option<f32>) {
        if self.tab_width != tab_width {
            self.flush();
            self.tab_width = tab_width;
        }
    }

    fn flush(&mut self) {
        self.map.clear();
        self.text_bytes = 0;
    }

    /// The entry under `key`, marked as used in the current pass.
    fn recall(&mut self, key: u64) -> Option<Rc<LaidOutParagraph>> {
        let held = self.map.get_mut(&key)?;
        held.used = self.pass;
        Some(Rc::clone(&held.shaped))
    }

    fn keep(&mut self, key: u64, line: &str, shaped: &Rc<LaidOutParagraph>) {
        let held = Held {
            shaped: Rc::clone(shaped),
            text_bytes: line.len(),
            used: self.pass,
        };
        self.text_bytes += held.text_bytes;
        if let Some(replaced) = self.map.insert(key, held) {
            self.text_bytes -= replaced.text_bytes;
        }
    }

    /// End one pass over the lines in use (a painted frame): when more than
    /// `entries` shapings or more than `text_bytes` of line text are held,
    /// every entry not shaped or returned since the previous call is
    /// dropped.
    ///
    /// What the pass used always stays, however large, so a window showing
    /// more than the limits never re-shapes its own lines. Below the limits
    /// nothing is dropped, so lines scrolled away stay hits. Without this
    /// call the cache is bounded only by its capacity; an editor shapes a
    /// new line on every keystroke and should call it once per frame.
    pub fn release_unused(&mut self, entries: usize, text_bytes: usize) {
        if self.map.len() > entries || self.text_bytes > text_bytes {
            let pass = self.pass;
            self.map.retain(|_, held| held.used == pass);
            self.text_bytes = self.map.values().map(|held| held.text_bytes).sum();
        }
        self.pass += 1;
    }

    /// Shape one line (unwrapped) under `style`, memoized on content.
    ///
    /// `fallback` is the direction a line with no strong character
    /// takes — the window the editor lays its lines out in; it is part of the
    /// memo key.
    pub fn shape(
        &mut self,
        line: &str,
        style: &TextStyle,
        fallback: crate::LayoutDirection,
    ) -> Rc<LaidOutParagraph> {
        let fallback = crate::Direction::from(fallback);
        if self.style.as_ref() != Some(style) {
            self.flush();
            self.style = Some(style.clone());
        }
        if self.map.len() >= self.capacity {
            self.flush();
        }
        let mut h = DefaultHasher::new();
        line.hash(&mut h);
        (fallback == crate::Direction::Rtl).hash(&mut h);
        let key = h.finish();
        if let Some(hit) = self.recall(key) {
            return hit;
        }
        let shaped = Rc::new(
            self.engine
                .layout_with_paragraph_options(
                    line,
                    style,
                    f32::INFINITY,
                    crate::ParagraphOptions {
                        tab_width: self.tab_width,
                        ..Default::default()
                    },
                    fallback.into(),
                )
                .with_text_kind(openapp_paint::TextKind::Content),
        );
        self.keep(key, line, &shaped);
        shaped
    }

    /// Shape one line (unwrapped) with per-run [`HighlightSpan`]s folded
    /// over the base `style` — the syntax-highlighting entry, riding the
    /// styled-shaping seam ([`TextLayoutEngine::layout_styled_items`]).
    ///
    /// Memoized on content **and** spans: the caller re-derives spans every
    /// call (a tokenizer is cheap; Skia shaping is not) and a changed span
    /// set is simply a different key — there is no invalidation protocol to
    /// get wrong. Empty `spans` delegates to [`Self::shape`], sharing its
    /// entry.
    ///
    /// Spans are line-local byte ranges over `line` and are UNTRUSTED
    /// (they come from app tokenizers): ends are clamped to the line,
    /// boundaries are snapped DOWN to `char` boundaries, inverted/empty
    /// spans are dropped, overlaps are clipped to the earlier span's end,
    /// and gaps shape under the base style. The shaped text is therefore
    /// always exactly `line`, in order, whatever the spans claim.
    ///
    /// A span whose style changes font metrics (bold/italic/family/size)
    /// changes GLYPH ADVANCES — every geometry consumer (hit-test, caret
    /// rect) must shape through the same spans as paint or columns drift.
    pub fn shape_highlighted(
        &mut self,
        line: &str,
        spans: &[HighlightSpan],
        style: &TextStyle,
        fallback: crate::LayoutDirection,
    ) -> Rc<LaidOutParagraph> {
        let fallback = crate::Direction::from(fallback);
        if spans.is_empty() {
            return self.shape(line, style, fallback.into());
        }
        if self.style.as_ref() != Some(style) {
            self.flush();
            self.style = Some(style.clone());
        }
        if self.map.len() >= self.capacity {
            self.flush();
        }
        let mut h = DefaultHasher::new();
        line.hash(&mut h);
        // Domain tag: a highlighted shaping of a line never collides with
        // the plain shaping of the same line.
        1u8.hash(&mut h);
        (fallback == crate::Direction::Rtl).hash(&mut h);
        for s in spans {
            s.range.start.hash(&mut h);
            s.range.end.hash(&mut h);
            hash_resolved_style(&mut h, &s.style);
        }
        let key = h.finish();
        if let Some(hit) = self.recall(key) {
            return hit;
        }
        let items = spans_to_items(line, spans);
        let shaped = Rc::new(
            self.engine
                .layout_styled_items_with_options(
                    &items,
                    style,
                    f32::INFINITY,
                    crate::ParagraphOptions {
                        tab_width: self.tab_width,
                        ..Default::default()
                    },
                    fallback.into(),
                )
                .with_text_kind(openapp_paint::TextKind::Content),
        );
        self.keep(key, line, &shaped);
        shaped
    }

    /// Number of memoized lines (test/telemetry hook).
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Drop every entry (e.g. on font-collection change).
    pub fn clear(&mut self) {
        self.flush();
        self.style = None;
    }
}

/// One syntax-highlight run: a line-local byte `range` shaped under
/// `style` (folded over the surface's base style at shape time — `None`
/// fields inherit, per [`ResolvedRunStyle`]'s semantics).
///
/// Produced per line by an app tokenizer and consumed by
/// [`LineShapeCache::shape_highlighted`]; see there for the reconciliation
/// rules applied to untrusted ranges.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct HighlightSpan {
    /// Line-local byte range the style applies to.
    pub range: core::ops::Range<usize>,
    /// The run style, folded over the base at shape time.
    pub style: ResolvedRunStyle,
}

impl HighlightSpan {
    /// A span applying `style` over the line-local byte `range`.
    pub fn new(range: core::ops::Range<usize>, style: ResolvedRunStyle) -> Self {
        Self { range, style }
    }
}

/// Hash a [`ResolvedRunStyle`] for the shape-cache key. Manual because the
/// struct holds `f32`s (`to_bits` — bit-identical styles are the same key,
/// which is exactly the memo contract; NaN styles would just never hit).
fn hash_resolved_style<H: Hasher>(h: &mut H, s: &ResolvedRunStyle) {
    s.explicit_off.hash(h);
    s.family.hash(h);
    s.size.map(f32::to_bits).hash(h);
    s.bold.hash(h);
    s.italic.hash(h);
    s.underline.hash(h);
    s.strikethrough.hash(h);
    s.color.hash(h);
    s.background.hash(h);
    s.shading.hash(h);
    s.baseline_shift.map(f32::to_bits).hash(h);
    s.script.hash(h);
    s.link.hash(h);
    s.languages.hash(h);
    match s.kerning {
        None => 0u8.hash(h),
        Some(crate::KerningPolicy::NativeDefault) => 1u8.hash(h),
        Some(crate::KerningPolicy::Disabled) => 2u8.hash(h),
        Some(crate::KerningPolicy::MinimumSize(size)) => {
            3u8.hash(h);
            size.to_bits().hash(h);
        }
    }
}

/// Snap `i` down to the nearest `char` boundary of `text` (clamping past
/// the end first). Snapping DOWN on both ends means a mid-codepoint span
/// grows leftward rather than splitting a scalar — never a slice panic.
use crate::grapheme::floor_char_boundary as snap_char_floor;

/// Reconcile untrusted line-local spans into the contiguous, in-order,
/// non-overlapping [`StyledLayoutItem`] cover `layout_styled_items`
/// consumes — the same clamp/sort/frontier sweep `layout_styled` documents
/// for untrusted `runs_in` (gaps fill with the default — all-inherit —
/// run style, overlaps clip to the emitted frontier, the retained text is
/// exactly `line` in byte order).
fn spans_to_items(line: &str, spans: &[HighlightSpan]) -> Vec<StyledLayoutItem> {
    let mut runs: Vec<(usize, usize, &ResolvedRunStyle)> = spans
        .iter()
        .filter_map(|s| {
            let a = snap_char_floor(line, s.range.start);
            let b = snap_char_floor(line, s.range.end);
            (b > a).then_some((a, b, &s.style))
        })
        .collect();
    runs.sort_by_key(|&(s, _, _)| s);

    let default = ResolvedRunStyle::default();
    let mut items = Vec::with_capacity(runs.len() * 2 + 1);
    let mut frontier = 0usize;
    for (s, e, st) in runs {
        let s = s.max(frontier);
        if e <= s {
            continue;
        }
        if s > frontier {
            items.push(StyledLayoutItem::Text {
                text: line[frontier..s].to_string(),
                style: default.clone(),
            });
        }
        items.push(StyledLayoutItem::Text {
            text: line[s..e].to_string(),
            style: st.clone(),
        });
        frontier = e;
    }
    if frontier < line.len() || items.is_empty() {
        items.push(StyledLayoutItem::Text {
            text: line[frontier..].to_string(),
            style: default,
        });
    }
    items
}

/// The culling arithmetic: which lines intersect a viewport of
/// `viewport_h` at vertical offset `scroll_y`, on a uniform `line_height`
/// grid of `line_count` lines. One line of overscan is included at the
/// bottom edge so a partially-visible line paints.
pub fn visible_lines(
    scroll_y: f32,
    viewport_h: f32,
    line_height: f32,
    line_count: usize,
) -> core::ops::Range<usize> {
    if line_count == 0 || line_height <= 0.0 || viewport_h <= 0.0 {
        return 0..0;
    }
    let first = (scroll_y.max(0.0) / line_height).floor() as usize;
    let first = first.min(line_count.saturating_sub(1));
    let visible = (viewport_h / line_height).ceil() as usize + 1;
    let end = first.saturating_add(visible).min(line_count);
    first..end
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_paint::{Color, Paragraph};

    // ── LineIndex ──────────────────────────────────────────────────────

    #[test]
    fn empty_text_is_one_empty_line() {
        let idx = LineIndex::from_text("");
        assert_eq!(idx.line_count(), 1);
        assert_eq!(idx.line_range(0), 0..0);
        assert_eq!(idx.line_of_byte(0), 0);
    }

    #[test]
    fn lines_and_ranges_exclude_terminators() {
        let idx = LineIndex::from_text("ab\ncd\n\nx");
        assert_eq!(idx.line_count(), 4);
        assert_eq!(idx.line_range(0), 0..2); // "ab"
        assert_eq!(idx.line_range(1), 3..5); // "cd"
        assert_eq!(idx.line_range(2), 6..6); // ""
        assert_eq!(idx.line_range(3), 7..8); // "x"
    }

    #[test]
    fn trailing_newline_yields_final_empty_line() {
        let idx = LineIndex::from_text("ab\n");
        assert_eq!(idx.line_count(), 2);
        assert_eq!(idx.line_range(1), 3..3);
    }

    #[test]
    fn crlf_terminator_is_stripped_from_content() {
        let idx = LineIndex::from_text("ab\r\ncd");
        assert_eq!(idx.line_count(), 2);
        assert_eq!(idx.line_range(0), 0..2); // "ab", not "ab\r"
        assert_eq!(idx.line_range(1), 4..6);
    }

    #[test]
    fn line_of_byte_maps_terminators_and_eof_to_owning_line() {
        let idx = LineIndex::from_text("ab\ncd");
        assert_eq!(idx.line_of_byte(0), 0);
        assert_eq!(idx.line_of_byte(2), 0); // on the '\n'
        assert_eq!(idx.line_of_byte(3), 1);
        assert_eq!(idx.line_of_byte(5), 1); // caret at EOF
        assert_eq!(idx.line_of_byte(999), 1); // clamped
    }

    #[test]
    fn line_info_produces_grid_bounds() {
        let idx = LineIndex::from_text("ab\ncd");
        let info = idx.line_info(1, 18.0, 640.0);
        assert_eq!(info.byte_range, 3..5);
        assert_eq!(info.bounds.origin.y, 18.0);
        assert_eq!(info.bounds.size.height, 18.0);
        assert_eq!(info.bounds.size.width, 640.0);
    }

    // ── LineIndex::splice ──────────────────────────────────────────────

    /// Directed splice cases, each asserted equal to a full rebuild.
    #[test]
    fn splice_matches_rebuild_on_directed_cases() {
        // (pre, edited-range, inserted) tuples exercising the tricky shapes.
        let cases: &[(&str, core::ops::Range<usize>, &str)] = &[
            // In-line insert (no newline touched) — the keystroke common case.
            ("ab\ncd\nef", 4..4, "X"),
            // In-line delete.
            ("ab\ncd\nef", 3..4, ""),
            // Insert a newline — splits one line into two.
            ("ab\ncd\nef", 4..4, "\n"),
            // Delete a newline — joins two lines.
            ("ab\ncd\nef", 2..3, ""),
            // Insert multi-line text.
            ("ab\ncd", 1..1, "X\nY\nZ"),
            // Edit spanning several lines (replace a block).
            ("l0\nl1\nl2\nl3\nl4", 2..12, "MID"),
            // Edit ending on the final (unterminated) line.
            ("ab\ncd\nef", 6..8, "Z"),
            // Insert at EOF.
            ("ab\ncd", 5..5, "\nnew"),
            // Insert a trailing newline (yields a final empty line).
            ("ab\ncd", 5..5, "\n"),
            // CRLF: delete the \r of a \r\n (leaves a lone \n terminator).
            ("ab\r\ncd", 2..3, ""),
            // Insert between \r and \n.
            ("ab\r\ncd", 3..3, "X"),
            // Empty-line neighborhood.
            ("a\n\n\nb", 2..2, "x"),
            // Whole-buffer replace.
            ("ab\ncd\nef", 0..8, "single"),
            // Delete to empty.
            ("ab\ncd", 0..5, ""),
        ];
        for (pre, range, ins) in cases {
            let mut idx = LineIndex::from_text(pre);
            let mut post = pre.to_string();
            post.replace_range(range.clone(), ins);
            let n = idx.splice(range.clone(), ins, &post);
            assert_eq!(
                idx,
                LineIndex::from_text(&post),
                "splice({range:?}, {ins:?}) over {pre:?} diverged from rebuild"
            );
            assert!(n >= 1, "at least one line is always re-scanned");
        }
    }

    /// Property test: a fixed-seed randomized sequence of char-boundary
    /// edits (multibyte content: emoji, em-dashes, CR, LF, CRLF, empty
    /// lines) — `splice` must equal `from_text` after EVERY step.
    #[test]
    fn splice_equivalent_to_rebuild_under_random_edits() {
        // xorshift64 — deterministic, no `Date::now`, no external rng.
        let mut state: u64 = 0x0BAD_C0DE_1234_5678;
        let next = |s: &mut u64| -> u64 {
            *s ^= *s << 13;
            *s ^= *s >> 7;
            *s ^= *s << 17;
            *s
        };
        // Insert fragments: single chars, multibyte scalars, and the full
        // menagerie of line terminators including a lone CR.
        let frags = [
            "",
            "a",
            "b",
            "\n",
            "\r\n",
            "\r",
            "é",
            "\u{2014}",
            "🎉",
            "x\ny",
            "\n\n",
            "  ",
            "🎉\n—",
        ];
        let mut text = String::from("first line\nsecond\n\u{2014}é🎉\r\nlast unterminated");
        let mut index = LineIndex::from_text(&text);

        for step in 0..4000 {
            let len = text.len();
            // Char-boundary start in 0..=len.
            let mut a = (next(&mut state) as usize) % (len + 1);
            a = crate::grapheme::floor_char_boundary(&text, a);
            // Char-boundary end in a..=len (snap down toward `a`).
            let span = (next(&mut state) as usize) % (len - a + 1);
            let mut b = a + span;
            b = crate::grapheme::floor_char_boundary(&text, b);
            let ins = frags[(next(&mut state) as usize) % frags.len()];

            let mut post = text.clone();
            post.replace_range(a..b, ins);
            index.splice(a..b, ins, &post);
            text = post;

            assert_eq!(
                index,
                LineIndex::from_text(&text),
                "step {step}: splice({a}..{b}, {ins:?}) diverged from rebuild; \
                 text now {text:?}"
            );
        }
    }

    // ── visible_lines ──────────────────────────────────────────────────

    #[test]
    fn cull_math_windows_the_grid() {
        // 1000 lines at 20px; viewport 200px at offset 400 → lines 20..31
        // (10 visible + 1 overscan).
        assert_eq!(visible_lines(400.0, 200.0, 20.0, 1000), 20..31);
        // Top of the buffer.
        assert_eq!(visible_lines(0.0, 200.0, 20.0, 1000), 0..11);
        // Past the end clamps.
        assert_eq!(visible_lines(1e9, 200.0, 20.0, 1000), 999..1000);
        // Degenerate inputs are empty, not panicking.
        assert_eq!(visible_lines(0.0, 200.0, 20.0, 0), 0..0);
        assert_eq!(visible_lines(0.0, 0.0, 20.0, 10), 0..0);
    }

    // ── LineShapeCache ─────────────────────────────────────────────────

    fn style() -> TextStyle {
        TextStyle::plain(13.0, Color::from_rgba_u32(0x1F23_28FF))
    }

    #[test]
    fn identical_content_is_a_pointer_equal_hit() {
        let mut cache = LineShapeCache::new(64);
        let a = cache.shape("let x = 1;", &style(), crate::LayoutDirection::Ltr);
        let b = cache.shape("let x = 1;", &style(), crate::LayoutDirection::Ltr);
        assert!(Rc::ptr_eq(&a, &b), "same content must hit the memo");
        assert_eq!(cache.len(), 1);
        let c = cache.shape("let y = 2;", &style(), crate::LayoutDirection::Ltr);
        assert!(!Rc::ptr_eq(&a, &c));
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn style_change_flushes_the_generation() {
        let mut cache = LineShapeCache::new(64);
        let a = cache.shape("fn main() {}", &style(), crate::LayoutDirection::Ltr);
        let bigger = TextStyle {
            font_size: 21.0,
            ..style()
        };
        let b = cache.shape("fn main() {}", &bigger, crate::LayoutDirection::Ltr);
        assert!(
            !Rc::ptr_eq(&a, &b),
            "a style change must not serve stale shapes"
        );
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn capacity_bound_flushes_wholesale() {
        let mut cache = LineShapeCache::new(2);
        cache.shape("a", &style(), crate::LayoutDirection::Ltr);
        cache.shape("b", &style(), crate::LayoutDirection::Ltr);
        assert_eq!(cache.len(), 2);
        cache.shape("c", &style(), crate::LayoutDirection::Ltr); // hits the cap → flush, then insert
        assert_eq!(cache.len(), 1);
    }

    /// Typing shapes a new line on every keystroke. Once over its limits a
    /// cache that is told where each frame ends holds what the frame used
    /// and nothing else, and the lines shown every frame stay the very same
    /// shapings.
    #[test]
    fn release_unused_keeps_what_the_frame_used_and_drops_the_rest() {
        let ltr = crate::LayoutDirection::Ltr;
        let mut cache = LineShapeCache::new(8192);
        let shown = ["fn main() {", "    body();", "}"];
        let first: Vec<_> = shown
            .iter()
            .map(|line| cache.shape(line, &style(), ltr))
            .collect();
        let mut typed = String::new();
        let mut most = 0;
        for i in 0..200 {
            typed.push(char::from(b'a' + (i % 26) as u8));
            cache.shape(&typed, &style(), ltr);
            for (line, was) in shown.iter().zip(&first) {
                assert!(
                    Rc::ptr_eq(&cache.shape(line, &style(), ltr), was),
                    "a line shown every frame was shaped again"
                );
            }
            cache.release_unused(8, usize::MAX);
            most = most.max(cache.len());
        }
        assert!(most <= 9, "{most} entries held against a limit of 8");
        assert!(cache.len() > shown.len());
    }

    /// Long lines count by their length: a few of them reach the text limit
    /// long before the entry limit.
    #[test]
    fn release_unused_counts_line_length() {
        let ltr = crate::LayoutDirection::Ltr;
        let mut cache = LineShapeCache::new(8192);
        for i in 0..6 {
            cache.shape(&format!("{i}{}", "x".repeat(400)), &style(), ltr);
            cache.release_unused(1000, 1000);
        }
        assert!(cache.len() <= 3, "{} long lines held", cache.len());
    }

    /// A frame that uses more than the limits keeps all of it: dropping
    /// lines in use would shape them again on every frame.
    #[test]
    fn release_unused_never_drops_lines_in_use() {
        let ltr = crate::LayoutDirection::Ltr;
        let mut cache = LineShapeCache::new(8192);
        let lines: Vec<String> = (0..40).map(|i| format!("line {i}")).collect();
        let first: Vec<_> = lines
            .iter()
            .map(|l| cache.shape(l, &style(), ltr))
            .collect();
        for _ in 0..3 {
            cache.release_unused(8, 16);
            for (line, was) in lines.iter().zip(&first) {
                assert!(Rc::ptr_eq(&cache.shape(line, &style(), ltr), was));
            }
        }
    }

    // ── shape_highlighted ──────────────────────────────────────────────

    fn bold_span(range: core::ops::Range<usize>) -> HighlightSpan {
        HighlightSpan {
            range,
            style: ResolvedRunStyle {
                bold: true,
                ..ResolvedRunStyle::default()
            },
        }
    }

    #[test]
    fn highlighted_memoizes_on_content_and_spans() {
        let mut cache = LineShapeCache::new(64);
        let spans = [bold_span(0..3)];
        let a =
            cache.shape_highlighted("let x = 1;", &spans, &style(), crate::LayoutDirection::Ltr);
        let b =
            cache.shape_highlighted("let x = 1;", &spans, &style(), crate::LayoutDirection::Ltr);
        assert!(Rc::ptr_eq(&a, &b), "same content + same spans must hit");
        assert_eq!(cache.len(), 1);
        // Different spans over the SAME content is a different entry.
        let c = cache.shape_highlighted(
            "let x = 1;",
            &[bold_span(4..5)],
            &style(),
            crate::LayoutDirection::Ltr,
        );
        assert!(!Rc::ptr_eq(&a, &c), "changed spans must re-shape");
        assert_eq!(cache.len(), 2);
        // A style-field change inside a span is a different entry too.
        let red = HighlightSpan {
            range: 0..3,
            style: ResolvedRunStyle {
                color: Some(Color::rgb(0xD1, 0x24, 0x2F)),
                ..ResolvedRunStyle::default()
            },
        };
        let d =
            cache.shape_highlighted("let x = 1;", &[red], &style(), crate::LayoutDirection::Ltr);
        assert!(!Rc::ptr_eq(&a, &d), "changed span style must re-shape");
    }

    #[test]
    fn highlighted_empty_spans_shares_the_plain_entry() {
        let mut cache = LineShapeCache::new(64);
        let plain = cache.shape("fn main() {}", &style(), crate::LayoutDirection::Ltr);
        let hl =
            cache.shape_highlighted("fn main() {}", &[], &style(), crate::LayoutDirection::Ltr);
        assert!(Rc::ptr_eq(&plain, &hl), "no spans = the plain path");
        assert_eq!(cache.len(), 1);
        // And the tagged domain never collides the other way: a spanned
        // shaping of the same line is its own entry.
        let spanned = cache.shape_highlighted(
            "fn main() {}",
            &[bold_span(0..2)],
            &style(),
            crate::LayoutDirection::Ltr,
        );
        assert!(!Rc::ptr_eq(&plain, &spanned));
        assert_eq!(cache.len(), 2);
    }

    // Requires native font-weight metrics to distinguish the shaping paths.
    #[cfg(feature = "skia")]
    #[test]
    fn highlighted_bold_span_widens_the_line() {
        // A metric-changing style must actually reach Skia: the bold
        // shaping is measurably wider than the plain one. (This is the
        // property that forces geometry consumers through the same spans.)
        let mut cache = LineShapeCache::new(64);
        let line = "pub fn widen(input: &str) -> usize";
        let plain = cache.shape(line, &style(), crate::LayoutDirection::Ltr);
        let bold = cache.shape_highlighted(
            line,
            &[bold_span(0..line.len())],
            &style(),
            crate::LayoutDirection::Ltr,
        );
        assert!(
            bold.intrinsic_size().width > plain.intrinsic_size().width + 0.5,
            "whole-line bold must widen the shaped line (plain {} vs bold {})",
            plain.intrinsic_size().width,
            bold.intrinsic_size().width
        );
    }

    #[test]
    // The malformed-spans fixture DELIBERATELY includes an inverted range
    // (`5..3`) — that's the adversarial input under test, not a typo.
    #[allow(clippy::reversed_empty_ranges)]
    fn highlighted_malformed_spans_preserve_text_geometry() {
        // Untrusted tokenizer output: overlapping, inverted, out-of-range,
        // and mid-codepoint spans. The shaped text must still be exactly
        // the line — proven by geometry: caret_rect at every char boundary
        // matches a default-styled spans shaping of the same line, and
        // nothing panics. ("é" = 2 bytes at 7..9, so byte 8 is mid-char;
        // snap direction is pinned separately by
        // `highlighted_mid_codepoint_start_snaps_down`.)
        let line = "let caf\u{e9} = 1;";
        let malformed = [
            HighlightSpan {
                range: 5..3,
                style: ResolvedRunStyle::default(),
            }, // inverted
            HighlightSpan {
                range: 2..6,
                style: ResolvedRunStyle::default(),
            },
            HighlightSpan {
                range: 4..8,
                style: ResolvedRunStyle::default(),
            }, // mid-char END + overlap
            HighlightSpan {
                range: 8..12,
                style: ResolvedRunStyle::default(),
            }, // mid-char START
            HighlightSpan {
                range: 9..11,
                style: ResolvedRunStyle::default(),
            }, // overlap
            HighlightSpan {
                range: 40..99,
                style: ResolvedRunStyle::default(),
            }, // OOB
        ];
        let mut cache = LineShapeCache::new(64);
        let shaped =
            cache.shape_highlighted(line, &malformed, &style(), crate::LayoutDirection::Ltr);
        let reference = cache.shape(line, &style(), crate::LayoutDirection::Ltr);
        assert!(
            (shaped.intrinsic_size().width - reference.intrinsic_size().width).abs() < 0.5,
            "default-styled malformed spans must shape the identical text"
        );
        for (i, _) in line.char_indices() {
            let a = shaped.caret_rect(crate::BytePos(i)).origin.x;
            let b = reference.caret_rect(crate::BytePos(i)).origin.x;
            assert!((a - b).abs() < 0.5, "caret drift at byte {i}: {a} vs {b}");
        }
    }

    // The snap-direction oracle requires nondegenerate native glyph metrics.
    #[cfg(feature = "skia")]
    #[test]
    fn highlighted_mid_codepoint_start_snaps_down_into_the_scalar() {
        // A span STARTING mid-é (byte 8; é = bytes 7..9) must snap DOWN to 7
        // — growing leftward over the whole scalar — never up to 9. The
        // malformed-spans test above can't see snap DIRECTION (its spans are
        // default-styled, so either direction shapes identical geometry);
        // here the span carries a metric-changing size override, so
        // snap-down shapes the é at 26px and a snap-up regression would
        // shape it at base size. Pin by comparing against explicit 7.. and
        // 9.. shapings.
        let line = "let caf\u{e9} = 1;";
        let big = |range: core::ops::Range<usize>| HighlightSpan {
            range,
            style: ResolvedRunStyle {
                size: Some(26.0),
                ..ResolvedRunStyle::default()
            },
        };
        let mut cache = LineShapeCache::new(64);
        let mid = cache.shape_highlighted(
            line,
            &[big(8..line.len())],
            &style(),
            crate::LayoutDirection::Ltr,
        );
        let down = cache.shape_highlighted(
            line,
            &[big(7..line.len())],
            &style(),
            crate::LayoutDirection::Ltr,
        );
        let up = cache.shape_highlighted(
            line,
            &[big(9..line.len())],
            &style(),
            crate::LayoutDirection::Ltr,
        );
        let after_e = |p: &Rc<LaidOutParagraph>| p.caret_rect(crate::BytePos(9)).origin.x;
        assert!(
            (after_e(&mid) - after_e(&down)).abs() < 0.5,
            "a mid-codepoint start must snap DOWN (é shaped at the span size)"
        );
        assert!(
            (after_e(&mid) - after_e(&up)).abs() > 1.0,
            "gate self-check: the 7.. and 9.. shapings must measurably differ \
             or snap direction is unobservable here"
        );
    }

    #[test]
    fn highlighted_whitespace_gaps_shape_full_line() {
        // Typical tokenizer output: spans cover tokens, gaps are the
        // whitespace between them — the gap-fill path. Width must match
        // the plain shaping (color-only spans don't change metrics).
        let line = "use core::ops::Range;";
        let spans = [
            HighlightSpan {
                range: 0..3,
                style: ResolvedRunStyle {
                    color: Some(Color::rgb(0x8E, 0x44, 0xAD)),
                    ..ResolvedRunStyle::default()
                },
            },
            HighlightSpan {
                range: 4..8,
                style: ResolvedRunStyle {
                    color: Some(Color::rgb(0x2E, 0x86, 0xC1)),
                    ..ResolvedRunStyle::default()
                },
            },
        ];
        let mut cache = LineShapeCache::new(64);
        let shaped = cache.shape_highlighted(line, &spans, &style(), crate::LayoutDirection::Ltr);
        let reference = cache.shape(line, &style(), crate::LayoutDirection::Ltr);
        assert!(
            (shaped.intrinsic_size().width - reference.intrinsic_size().width).abs() < 0.5,
            "color-only spans must not change line metrics"
        );
    }
}
