//! Shared accesskit text-run packing for the editable-text widgets.
//!
//! The a11y browse-mode text contract ([`Widget::accessibility_text`]) speaks
//! in accesskit `character_lengths` — a `Vec<u8>` per addressable character
//! that must sum to the run byte length with every prefix sum landing on a
//! UTF-8 char boundary. Our widgets sit on BYTES (a [`TextModel`]), so a run's
//! `character_lengths` and every byte↔character mapping (caret publish, AT
//! selection round-trip) must derive from ONE packing source or they desync.
//!
//! This module is that single source. [`character_starts`] chops a run into
//! addressable-character byte starts (grapheme clusters, splitting any cluster
//! longer than `u8::MAX` bytes so it stays representable); [`ax_run_spans`]
//! carves a text into its accessibility runs (one run per
//! DIRECTION run of each line, chained into one line by the publish engine;
//! and a soft-wrapping surface splits each line at its painted rows
//! too — [`ax_run_spans_rows`] — so a row is one consumer line);
//! [`run_geometry`] packs a run's pixel geometry off the painted glyph boxes in
//! the run's direction; [`line_text_content_geom`] assembles a whole
//! [`AxTextContent`] from a text plus caret/anchor bytes, and
//! [`byte_of_position`] inverts its mapping for an AT-driven selection.
//!
//! Every editable-text widget (`TextField` / `TextArea` / `RichTextField` /
//! `RichTextArea` / [`CodeArea`](crate::code_area::CodeArea) / `RichDocArea`)
//! carves through [`ax_run_spans`] and packs through [`run_geometry`].
//!
//! [`Widget::accessibility_text`]: openapp_widget::Widget::accessibility_text
//! [`TextModel`]: openapp_text::TextModel

use openapp_text::{next_boundary, BytePos, LaidOutParagraph};
use openapp_widget::{AxTextContent, AxTextPosition, AxTextRun, AxTextRunDirection as _};

/// The three pixel-geometry legs of one [`AxTextRun`] — the magnifier /
/// Voice-Control caret-tracking payload (`AXBoundsForRange` /
/// `AXInsertionPointLineNumber`). `bounds` is the run's WIDGET-LOCAL logical
/// rect `[x, y, w, h]`; `character_positions` / `character_widths` are per
/// accesskit-character, run-leading-edge relative (the attach path composes the
/// window transform + scale — proven at `scale = 2.0`). All three are
/// `None` for a degraded (off-screen / unshaped / stale-cache) run — the
/// accesskit contract permits geometry-less runs (text semantics stay exact).
pub(crate) struct RunGeometry {
    pub(crate) bounds: Option<[f32; 4]>,
    pub(crate) character_positions: Option<Vec<f32>>,
    pub(crate) character_widths: Option<Vec<f32>>,
}

impl RunGeometry {
    /// A geometry-less run (only the base text legs are published).
    pub(crate) const NONE: RunGeometry = RunGeometry {
        bounds: None,
        character_positions: None,
        character_widths: None,
    };
}

/// **The pixel geometry of ONE accessibility run** (one
/// direction run of one line), read off the shaped `para` the widget painted.
///
/// * `run_range` — the run's `(start, end)` bytes in the paragraph's text;
///   `boundaries` — its accesskit character starts (run-local, the SAME
///   [`character_starts`] packing its `character_lengths` use); `rtl` — its
///   direction.
/// * Each character's box is its painted glyph ([`LaidOutParagraph::char_box`]).
///   The run's `bounds` span the boxes; a LEFT-TO-RIGHT character's position is
///   `left − run_left`, a RIGHT-TO-LEFT one's `run_right − right` (accesskit
///   measures a right-to-left run from its right edge), its width `right −
///   left`. A character with no ink box of its own (a hard break) stands at the
///   run's trailing edge in its direction with width 0 (the accesskit
///   contract).
/// * `base_x` / `base_y` — the widget-local origin the paint drew the paragraph
///   at. `viewport_h` — `Some(h)` gates a run whose line box lies outside the
///   widget's `[0, h]` band (degrade, an off-screen line); `None` for a field.
/// * A run lies on ONE painted row by construction (a wrapping
///   surface carves its runs by row, [`ax_run_spans_rows`]). The row check
///   stays as the invariant's guard: a run whose characters do not share one
///   line box — a stale paragraph, re-wrapped since the carving read its rows
///   — degrades to [`RunGeometry::NONE`] (one `character_positions` array
///   cannot describe two rows). The check reads the LINE BOX of each
///   character's byte (`line_box_for_byte`), never a caret's per-glyph `y`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_geometry(
    para: &LaidOutParagraph,
    run_range: (usize, usize),
    boundaries: &[usize],
    rtl: bool,
    base_x: f32,
    base_y: f32,
    viewport_h: Option<f32>,
) -> RunGeometry {
    let (s, e) = run_range;
    if e > para.text_byte_len() {
        // The cached paragraph is shorter than this run addresses (a model
        // mutation since the last paint that shaped it): degrade until repaint.
        return RunGeometry::NONE;
    }
    let Some((line_top, line_h)) = para.line_box_for_byte(BytePos(s)) else {
        return RunGeometry::NONE;
    };
    let line_h = line_h.max(1.0);
    if let Some(h) = viewport_h {
        let local_top = base_y + line_top;
        if local_top + line_h <= 0.0 || local_top >= h {
            return RunGeometry::NONE;
        }
    }
    let boxes: Vec<Option<openapp_text::CharBox>> = boundaries
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            let next = boundaries.get(i + 1).copied().unwrap_or(e - s);
            para.char_box((s + b)..(s + next))
        })
        .collect();
    // One painted row (the carving's invariant, card `w5-165`): every inked
    // character's byte sits on the run's line box.
    for (i, bx) in boxes.iter().enumerate() {
        if bx.is_some() {
            let top = para
                .line_box_for_byte(BytePos(s + boundaries[i]))
                .map(|(t, _)| t);
            if top.is_none_or(|t| (t - line_top).abs() > 0.5) {
                return RunGeometry::NONE;
            }
        }
    }
    let inked = || boxes.iter().flatten();
    let (run_left, run_right) = match inked().next() {
        Some(_) => (
            inked()
                .map(|b| b.rect.origin.x)
                .fold(f32::INFINITY, f32::min),
            inked()
                .map(|b| b.rect.origin.x + b.rect.size.width)
                .fold(f32::NEG_INFINITY, f32::max),
        ),
        // Nothing inked (an empty run, a lone hard break): the run is the
        // caret's slot at its start.
        None => {
            let x = para.caret_rect(BytePos(s)).origin.x;
            (x, x)
        }
    };
    let run_w = (run_right - run_left).max(0.0);
    let mut positions = Vec::with_capacity(boxes.len());
    let mut widths = Vec::with_capacity(boxes.len());
    for bx in &boxes {
        match bx {
            Some(b) => {
                let (l, r) = (b.rect.origin.x, b.rect.origin.x + b.rect.size.width);
                positions.push(if rtl { run_right - r } else { l - run_left });
                widths.push((r - l).max(0.0));
            }
            None => {
                positions.push(run_w);
                widths.push(0.0);
            }
        }
    }
    RunGeometry {
        bounds: Some([base_x + run_left, base_y + line_top, run_w.max(1.0), line_h]),
        character_positions: Some(positions),
        character_widths: Some(widths),
    }
}

/// [`run_geometry`] for a paragraph that holds a line's CONTENT only (a code
/// line, a document block — shaped without its `'\n'` / `'\r\n'`): the run's
/// characters past the shaped text must be exactly that terminator, which then
/// stands at the run's trailing edge with width 0. Anything else past the
/// shaped text is a stale paragraph and degrades, as [`run_geometry`] does.
pub(crate) fn run_geometry_clipped(
    para: &LaidOutParagraph,
    run_range: (usize, usize),
    run_text: &str,
    boundaries: &[usize],
    rtl: bool,
    base_x: f32,
    base_y: f32,
) -> RunGeometry {
    let (s, e) = run_range;
    let shaped = para.text_byte_len();
    let content_end = e.min(shaped).max(s);
    if !run_text[(content_end - s)..]
        .chars()
        .all(|c| c == '\n' || c == '\r')
    {
        return RunGeometry::NONE;
    }
    let content_chars = boundaries.partition_point(|&b| s + b < content_end);
    let geo = run_geometry(
        para,
        (s, content_end),
        &boundaries[..content_chars],
        rtl,
        base_x,
        base_y,
        None,
    );
    match (geo.bounds, geo.character_positions, geo.character_widths) {
        (Some(bounds), Some(mut positions), Some(mut widths)) => {
            // The terminator, outside the shaped content: the trailing edge.
            let run_w = bounds[2];
            while positions.len() < boundaries.len() {
                positions.push(if content_chars == 0 { 0.0 } else { run_w });
                widths.push(0.0);
            }
            RunGeometry {
                bounds: Some(bounds),
                character_positions: Some(positions),
                character_widths: Some(widths),
            }
        }
        _ => RunGeometry::NONE,
    }
}

/// Byte offset of every accesskit CHARACTER (`character_lengths` entry) start
/// in `line`, in order, beginning with `0` and EXCLUDING the trailing
/// end-of-line offset. Entry `i` is the start of `character_lengths[i]`.
///
/// The addressable unit is the grapheme cluster, EXCEPT a cluster longer than
/// `u8::MAX` bytes (a Zalgo combining flood, a long ZWJ emoji) is chopped on
/// UTF-8 char boundaries into consecutive `<=255`-byte segments: accesskit's
/// `character_lengths` is a `Vec<u8>` that must sum to the run byte length with
/// every prefix sum on a char boundary, so an oversized cluster is
/// unrepresentable as one entry and MUST be split (a bare `(next - at) as u8`
/// truncates — `261` -> `5` — and corrupts every downstream text-range query).
///
/// This is the SINGLE packing source: the run builder derives
/// `character_lengths` from it, and every byte<->character mapping (outbound
/// caret publish, inbound AT selection, IME-preedit caret) indexes it, so all
/// four agree on the character unit even across a split cluster.
pub(crate) fn character_starts(line: &str) -> Vec<usize> {
    let mut starts = Vec::with_capacity(line.len() / 2 + 1);
    let mut at = 0usize;
    while at < line.len() {
        let next = next_boundary(line, at);
        let mut seg = at;
        while next - seg > u8::MAX as usize {
            starts.push(seg);
            let mut cut = seg + u8::MAX as usize;
            cut = openapp_text::grapheme::floor_char_boundary(line, cut);
            seg = cut;
        }
        starts.push(seg);
        at = next;
    }
    starts
}

/// UAX-29 word-segment starts of `line` as CHARACTER indices into `starts`
/// (the [`character_starts`] packing), sorted ascending — accesskit
/// `word_starts`. Uses the SAME `split_word_bound_indices` engine as the
/// editors' `⌥`-word motion so VoiceOver word-by-word navigation lands exactly
/// where the caret would. Each segment start falls on a grapheme boundary,
/// hence on a character boundary. accesskit packs these as `u8`, so a start
/// past character index `255` is unrepresentable and truncates the list there.
pub(crate) fn word_starts_for_line(line: &str, starts: &[usize]) -> Vec<u8> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut out = Vec::new();
    for (wb, _) in line.split_word_bound_indices() {
        let ci = starts.partition_point(|&o| o < wb);
        if ci > u8::MAX as usize {
            break;
        }
        out.push(ci as u8);
    }
    out
}

/// The `character_lengths` for `line` under the [`character_starts`] packing:
/// each entry is the byte gap to the next character start (`<=255` by
/// construction), the last runs to `line.len()`.
pub(crate) fn character_lengths(line: &str, starts: &[usize]) -> Vec<u8> {
    starts
        .iter()
        .enumerate()
        .map(|(i, &b)| (starts.get(i + 1).copied().unwrap_or(line.len()) - b) as u8)
        .collect()
}

/// `(start, end)` byte ranges of each line of `text`, each INCLUSIVE of its
/// trailing `'\n'`; a final `'\n'` produces a trailing empty line, so the count
/// is `'\n'-count + 1` (the editors' line model). This is the shared line
/// carving both the outbound run builder and the inbound position mapper index.
fn line_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    loop {
        match text[start..].find('\n') {
            Some(rel) => {
                let end = start + rel + 1;
                ranges.push((start, end));
                start = end;
            }
            None => {
                ranges.push((start, text.len()));
                break;
            }
        }
    }
    ranges
}

/// **One accessibility run**: a maximal LOGICAL span of ONE
/// line whose characters share ONE direction (resolved bidi level parity,
/// neutrals included — [`openapp_text::bidi_runs`] under the paragraph's base,
/// so an AX run is a painted run). `range` is in the whole text; a hard break
/// stays in its line's last run. `continues_line` marks a run after a direction
/// change inside its line (the publish engine chains it to the run before with
/// `previous_on_line`, so the AT still reads one line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AxRunSpan {
    pub(crate) range: (usize, usize),
    pub(crate) rtl: bool,
    pub(crate) continues_line: bool,
}

/// **THE carving**: every accessibility run of `text`, in
/// order, under the paragraph base `rtl_base` (the painted paragraph's
/// [`LaidOutParagraph::is_rtl_base`], see [`ax_base_rtl`]). Each line (the
/// editors' line model: a final `'\n'` yields a trailing empty line) splits
/// into its direction runs; an empty line is one empty run in the base
/// direction. The outbound run builder, the caret / selection mapping and the
/// inbound [`byte_of_position`] all index THIS list — one source, so they
/// cannot desync.
pub(crate) fn ax_run_spans(text: &str, rtl_base: bool) -> Vec<AxRunSpan> {
    ax_run_spans_with(text, |_| rtl_base)
}

/// [`ax_run_spans`] with a base PER LINE (`base_of_line(line_text)`), for a
/// surface whose lines are separately shaped paragraphs (a table cell's
/// paragraphs — each resolves its own base).
pub(crate) fn ax_run_spans_with(
    text: &str,
    base_of_line: impl FnMut(&str) -> bool,
) -> Vec<AxRunSpan> {
    ax_run_spans_rows(text, base_of_line, &[])
}

/// **THE carving of a soft-wrapping surface**: [`ax_run_spans_with`]
/// with each line split at its painted ROWS too. `row_starts` — the byte where
/// each soft-wrapped row begins ([`row_starts`] of the painted paragraph,
/// ascending; a start at a line's own first byte is ignored). The direction
/// runs are resolved over the WHOLE line (bidi resolves a paragraph, not a
/// row), then cut at every row start inside them; a row's first run starts a
/// consumer line (`continues_line == false`) and the runs inside a row chain —
/// so the consumer reads one line per painted row, and a paragraph runs on to
/// the hard break (it stays in the line's last row). Empty `row_starts` is
/// the plain carving (one consumer line per model line).
pub(crate) fn ax_run_spans_rows(
    text: &str,
    mut base_of_line: impl FnMut(&str) -> bool,
    row_starts: &[usize],
) -> Vec<AxRunSpan> {
    let mut spans = Vec::new();
    for (ls, le) in line_ranges(text) {
        let base = base_of_line(&text[ls..le]);
        let line_rows: Vec<usize> = row_starts
            .iter()
            .copied()
            .filter(|&b| b > ls && b < le)
            .collect();
        for (s, e, rtl, continues_line) in line_run_spans_rows(&text[ls..le], base, &line_rows, ls)
        {
            spans.push(AxRunSpan {
                range: (ls + s, ls + e),
                rtl,
                continues_line,
            });
        }
    }
    spans
}

/// The bytes where the painted paragraph's soft-wrapped rows begin — every
/// row's start past row 0 ([`LaidOutParagraph::line_range`], the rows'
/// partition: char-boundary starts that abut). A start at a hard break's next
/// byte is a line start the carving already splits at; [`ax_run_spans_rows`]
/// ignores it. Starts outside `text` (a stale paragraph) are dropped.
pub(crate) fn row_starts(para: &LaidOutParagraph, text: &str) -> Vec<usize> {
    (1..para.line_count())
        .map(|i| para.line_range(i).start)
        .filter(|&b| b > 0 && b < text.len() && text.is_char_boundary(b))
        .collect()
}

/// The direction runs of ONE line (its terminator, if any, joined to the last
/// run) as `(start, end, rtl, continues_line)` — an empty line is one empty run
/// in the base direction. The per-line core of [`ax_run_spans`], for a surface
/// that carves its lines itself (a document block).
pub(crate) fn line_run_spans(line: &str, rtl_base: bool) -> Vec<(usize, usize, bool, bool)> {
    line_run_spans_rows(line, rtl_base, &[], 0)
}

/// [`line_run_spans`] cut at the line's painted rows:
/// `row_starts` are the soft-wrapped rows' start bytes in the coordinates of
/// `line` offset by `origin` (a row start `b` cuts the line at `b − origin`).
/// A run piece that opens a row starts a consumer line; the pieces within a
/// row chain.
pub(crate) fn line_run_spans_rows(
    line: &str,
    rtl_base: bool,
    row_starts: &[usize],
    origin: usize,
) -> Vec<(usize, usize, bool, bool)> {
    let runs = openapp_text::bidi_runs(line, rtl_base);
    if runs.is_empty() {
        return vec![(0, line.len(), rtl_base, false)];
    }
    let cuts: Vec<usize> = row_starts
        .iter()
        .filter_map(|&b| b.checked_sub(origin))
        .filter(|&b| b > 0 && b < line.len())
        .collect();
    let mut out = Vec::with_capacity(runs.len() + cuts.len());
    for (r, rtl) in runs {
        let mut at = r.start;
        for &c in cuts.iter().filter(|&&c| c > r.start && c < r.end) {
            out.push((at, c, rtl));
            at = c;
        }
        out.push((at, r.end, rtl));
    }
    out.into_iter()
        .map(|(s, e, rtl)| (s, e, rtl, s > 0 && !cuts.contains(&s)))
        .collect()
}

/// The base direction a widget's accessibility runs are
/// carved under: the painted paragraph's (the base Skia shaped with), or —
/// before a first paint — the text's first strong character (a neutral text
/// is one run either way, so the fallback cannot move a character index).
pub(crate) fn ax_base_rtl(text: &str, para: Option<&LaidOutParagraph>) -> bool {
    match para {
        Some(p) => p.is_rtl_base(),
        None => openapp_text::first_strong(text) == Some(openapp_geo::LayoutDirection::Rtl),
    }
}

/// UAX-29 word starts of the run `(s, e)` of `text` as
/// CHARACTER indices into its `boundaries`, segmented over the run's WHOLE
/// line (the `'\n'`-delimited line holding `s`) — a run that opens after a
/// direction change inside a word has no word start at its character 0, and
/// a run's words land exactly where the editors' word motion lands.
pub(crate) fn run_word_starts_in(text: &str, run: (usize, usize), boundaries: &[usize]) -> Vec<u8> {
    use unicode_segmentation::UnicodeSegmentation;
    let (s, e) = run;
    let ls = text[..s].rfind('\n').map_or(0, |i| i + 1);
    let le = text[s..].find('\n').map_or(text.len(), |i| s + i + 1);
    let mut out = Vec::new();
    for (wb, _) in text[ls..le].split_word_bound_indices() {
        let at = ls + wb;
        if at < s || at >= e {
            continue;
        }
        let ci = boundaries.partition_point(|&o| o < at - s);
        if ci > u8::MAX as usize {
            break;
        }
        out.push(ci as u8);
    }
    out
}

/// Inverse of the outbound `(run, character)` mapping: the MODEL byte offset of
/// an accesskit [`AxTextPosition`] in `text`, indexing the SAME carving
/// ([`ax_run_spans`] under `rtl_base`) and packing the runs publish, so a
/// character index round-trips to its byte offset even across a direction
/// change or a split oversized cluster. A past-end run clamps to the text end;
/// a past-end character clamps to that run's end. Used by the widgets' inbound
/// `set_accessibility_text_selection` to adopt an AT-driven selection.
pub(crate) fn byte_of_position(text: &str, rtl_base: bool, pos: AxTextPosition) -> usize {
    byte_of_position_in(text, &ax_run_spans(text, rtl_base), pos)
}

/// [`byte_of_position`] through a GIVEN carving — the one a wrapping surface
/// last PUBLISHED (its carving depends on the wrap, so an AT
/// position minted before a re-wrap must map through the rows it was minted
/// on, never a recompute). A span past a text that shrank since is clamped to
/// the text (on char boundaries).
pub(crate) fn byte_of_position_in(text: &str, spans: &[AxRunSpan], pos: AxTextPosition) -> usize {
    let Some(span) = spans.get(pos.run) else {
        return text.len();
    };
    let floor = |b: usize| {
        let mut b = b.min(text.len());
        b = openapp_text::grapheme::floor_char_boundary(text, b);
        b
    };
    let (s, e) = (floor(span.range.0), floor(span.range.1));
    let e = e.max(s);
    let starts = character_starts(&text[s..e]);
    s + starts.get(pos.character).copied().unwrap_or(e - s)
}

/// The run text + `character_lengths` + `word_starts` of every accesskit run of
/// `text`, but NO pixel geometry — the focus-mode tier (selection / caret /
/// line reporting stay exact; a geometry-less run degrades per the accesskit
/// contract). A trailing `'\n'` yields a final empty run, matching the editors'
/// line model (so the buffer round-trips byte-for-byte through the consumer).
// Geometry-less convenience over [`line_text_content_geom`] — the widgets all
// attach geometry now, so this survives only for the packing/selection unit
// tests below (its focus-mode text/selection output is identical).
#[cfg(test)]
pub(crate) fn line_text_content(
    text: &str,
    anchor_byte: usize,
    caret_byte: usize,
) -> AxTextContent {
    line_text_content_geom(
        text,
        anchor_byte,
        (caret_byte, openapp_text::Affinity::Downstream),
        &ax_run_spans(text, false),
        |_, _, _| RunGeometry::NONE,
    )
}

/// **The browse-mode assembler** for the editable-text widgets: one
/// [`AxTextRun`] per span of the carving `spans` ([`ax_run_spans`],
/// or a wrapping surface's [`ax_run_spans_rows`]),
/// the run text INCLUDING a hard break (the
/// consumer's paragraph / global-index math reads it out of the run value),
/// per-grapheme `character_lengths` + `word_starts`, the run's direction and
/// line link, plus the pixel-geometry legs from a per-run `geometry` closure
/// `(span, run_text, boundaries)` — the SAME [`character_starts`] `boundaries`
/// the run's `character_lengths` derive from, so a caller packs
/// [`run_geometry`] without a second boundary walk.
///
/// `anchor_byte` / `caret` are MODEL byte offsets, mapped to `(run,
/// character)` through the same carving by [`ax_caret_position`]: the anchor
/// at the default place, the caret where its affinity puts it (the
/// affinity belongs to the active end).
pub(crate) fn line_text_content_geom(
    text: &str,
    anchor_byte: usize,
    caret: (usize, openapp_text::Affinity),
    spans: &[AxRunSpan],
    mut geometry: impl FnMut(&AxRunSpan, &str, &[usize]) -> RunGeometry,
) -> AxTextContent {
    let runs: Vec<AxTextRun> = spans
        .iter()
        .map(|span| {
            let (s, e) = span.range;
            let t = &text[s..e];
            let boundaries = character_starts(t);
            let character_lengths = character_lengths(t, &boundaries);
            let word_starts = run_word_starts_in(text, (s, e), &boundaries);
            let geo = geometry(span, t, &boundaries);
            AxTextRun::new(t.to_string(), character_lengths)
                .with_layout_direction(if span.rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                })
                .with_continues_line(span.continues_line)
                .with_word_starts(word_starts)
                .with_bounds(geo.bounds)
                .with_character_positions(geo.character_positions)
                .with_character_widths(geo.character_widths)
                // Card P4 (G76): this shared browse-mode helper does not opt into
                // the incremental re-attach gate — `None` preserves the
                // always-rebuild publish behavior.
                .with_version(None)
        })
        .collect();
    AxTextContent::new(runs).with_selection(Some((
        ax_caret_position(text, spans, anchor_byte, openapp_text::Affinity::Downstream),
        ax_caret_position(text, spans, caret.0, caret.1),
    )))
}

/// **THE AX caret position**: MODEL byte `byte` of `text`, standing
/// at `affinity`, as the `(run, character)` the AT draws its caret at — the
/// ONE rule every editable-text publisher uses (the four field / area editors
/// through [`line_text_content_geom`], CodeArea, RichDocArea's document and
/// its table cell edit). `byte` is clamped to `text.len()`. A byte inside a
/// run lands in it (a break counts as its run's final character). A byte AT a
/// run boundary (a direction change, a soft wrap) has two places: Downstream
/// opens the NEXT run (its index 0), Upstream ends the PREVIOUS run (its
/// character count) — never across a hard break, whose next run starts a new
/// line. The text's end is the last run's end.
pub(crate) fn ax_caret_position(
    text: &str,
    spans: &[AxRunSpan],
    byte: usize,
    affinity: openapp_text::Affinity,
) -> AxTextPosition {
    let byte = byte.min(text.len());
    let ranges: Vec<(usize, usize)> = spans.iter().map(|sp| sp.range).collect();
    let run = ax_caret_run(text, &ranges, byte, affinity);
    let Some(span) = spans.get(run) else {
        return AxTextPosition::new(0, 0);
    };
    let (s, e) = span.range;
    let character = character_starts(&text[s..e]).partition_point(|&o| o < byte.saturating_sub(s));
    AxTextPosition::new(run, character)
}

/// **The run the AX caret stands in** — [`ax_caret_position`]'s
/// run choice over byte `ranges` of `text` (the publishers whose character
/// packing is their own, RichDocArea's document and cell edit, call it
/// directly): the range holding `byte`, or — Upstream at a boundary two
/// ranges share, not after a hard break — the range it ends.
pub(crate) fn ax_caret_run(
    text: &str,
    ranges: &[(usize, usize)],
    byte: usize,
    affinity: openapp_text::Affinity,
) -> usize {
    let byte = byte.min(text.len());
    let run = ranges
        .iter()
        .position(|&(s, e)| byte >= s && byte < e)
        .unwrap_or(ranges.len().saturating_sub(1));
    let upstream_end = affinity == openapp_text::Affinity::Upstream
        && run > 0
        && ranges[run].0 == byte
        && ranges[run - 1].1 == byte
        && !text[..byte].ends_with('\n');
    if upstream_end {
        run - 1
    } else {
        run
    }
}

/// **An AT-driven position's affinity** (the inbound twin of
/// [`ax_caret_position`]): a position at the END of a run that the next run
/// continues without a hard break is Upstream (the AT put the caret at that
/// run's end, not at the next one's start); every other position Downstream.
pub(crate) fn ax_position_affinity(
    text: &str,
    spans: &[AxRunSpan],
    pos: AxTextPosition,
) -> openapp_text::Affinity {
    let Some(span) = spans.get(pos.run) else {
        return openapp_text::Affinity::Downstream;
    };
    let (s, e) = (span.range.0.min(text.len()), span.range.1.min(text.len()));
    let at_end = pos.character >= character_starts(&text[s..e.max(s)]).len();
    let continued = spans
        .get(pos.run + 1)
        .is_some_and(|next| next.range.0 == span.range.1);
    if at_end && continued && !text[..e].ends_with('\n') {
        openapp_text::Affinity::Upstream
    } else {
        openapp_text::Affinity::Downstream
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_cluster_splits_into_le_255_byte_segments() {
        // 'e' + 200×U+0301 (combining acute, 2 bytes each) = 1 + 400 = 401 bytes,
        // ONE grapheme cluster. It must split into <=255-byte character starts
        // whose gaps sum to 401 (a bare `as u8` cast would truncate 401 -> 145).
        let line = format!("e{}", "\u{0301}".repeat(200));
        assert_eq!(line.len(), 401);
        let starts = character_starts(&line);
        let lens = character_lengths(&line, &starts);
        assert!(
            starts.windows(2).all(|w| w[1] - w[0] <= u8::MAX as usize)
                && line.len() - starts.last().copied().unwrap_or(0) <= u8::MAX as usize,
            "every segment <= 255 bytes"
        );
        assert_eq!(
            lens.iter().map(|&l| l as usize).sum::<usize>(),
            401,
            "character_lengths sum to the byte length (no truncation)"
        );
        for &s in &starts {
            assert!(line.is_char_boundary(s), "every start on a char boundary");
        }
    }

    #[test]
    fn trailing_newline_yields_a_final_empty_run() {
        let c = line_text_content("a\n", 2, 2);
        assert_eq!(c.runs.len(), 2, "\"a\\n\" is two lines");
        assert_eq!(c.runs[0].text, "a\n");
        assert_eq!(c.runs[1].text, "");
        // Caret at end sits on the empty final line, character 0.
        let (_, focus) = c.selection.unwrap();
        assert_eq!(focus.run, 1);
        assert_eq!(focus.character, 0);
    }

    #[test]
    fn caret_on_terminator_belongs_to_its_own_line() {
        // "a\nb", caret at byte 1 (the '\n') → run 0, character 1.
        let c = line_text_content("a\nb", 1, 1);
        let (_, focus) = c.selection.unwrap();
        assert_eq!(focus.run, 0);
        assert_eq!(focus.character, 1);
    }

    #[test]
    fn byte_of_position_inverts_the_outbound_mapping_across_multibyte() {
        // Every byte offset in a multibyte multi-line buffer round-trips:
        // byte → (run, char) [outbound] → byte [inbound].
        let text = "aé中\n🚀b\n\nxy";
        for byte in 0..=text.len() {
            if !text.is_char_boundary(byte) {
                continue;
            }
            let content = line_text_content(text, byte, byte);
            let (_, pos) = content.selection.unwrap();
            assert_eq!(
                byte_of_position(text, false, pos),
                byte,
                "round-trip failed at byte {byte} (pos {pos:?})"
            );
        }
    }

    #[test]
    fn a_line_carves_into_its_direction_runs_and_round_trips() {
        // Card `w5-141c`: "Save حفظ" under a left-to-right base is two runs —
        // the space joins the Latin run (a neutral between L and R takes the
        // base) — chained into one line; under a right-to-left base the space
        // joins the Arabic run. A hard break stays in its line's last run.
        let text = "Save حفظ\nok";
        let spans = ax_run_spans(text, false);
        let got: Vec<(&str, bool, bool)> = spans
            .iter()
            .map(|sp| (&text[sp.range.0..sp.range.1], sp.rtl, sp.continues_line))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Save ", false, false),
                ("حفظ\n", true, true),
                ("ok", false, false)
            ]
        );
        let rtl: Vec<&str> = ax_run_spans("line two مختلط", true)
            .iter()
            .map(|sp| &"line two مختلط"[sp.range.0..sp.range.1])
            .collect();
        assert_eq!(rtl, vec!["line two", " مختلط"]);
        // Every byte maps out to (run, character) and back to itself.
        for (byte, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let content = line_text_content_geom(
                text,
                byte,
                (byte, openapp_text::Affinity::Downstream),
                &spans,
                |_, _, _| RunGeometry::NONE,
            );
            let (_, pos) = content.selection.unwrap();
            assert_eq!(
                byte_of_position(text, false, pos),
                byte,
                "byte {byte} via {pos:?}"
            );
        }
    }

    #[test]
    fn a_wrapped_line_carves_one_consumer_line_per_row() {
        // Card `w5-165`: "ab حفظ cd" painted as two rows, the second opening at
        // "cd". The direction runs resolve over the whole line ("ab " L, "حفظ"
        // R, " cd" L); the row start cuts " cd" — its space stays on row 0,
        // chained; "cd" opens row 1 (a new consumer line). A hard break stays
        // in its line's last row; a row start at a line start is ignored.
        let text = "ab حفظ cd\nok";
        let cd = text.find("cd").unwrap();
        let ok = text.find("ok").unwrap();
        let spans = ax_run_spans_rows(text, |_| false, &[cd, ok]);
        let got: Vec<(&str, bool, bool)> = spans
            .iter()
            .map(|sp| (&text[sp.range.0..sp.range.1], sp.rtl, sp.continues_line))
            .collect();
        assert_eq!(
            got,
            vec![
                ("ab ", false, false),
                ("حفظ", true, true),
                (" ", false, true),
                ("cd\n", false, false),
                ("ok", false, false)
            ]
        );
        // The soft-wrap byte reports the start of row 1; every byte round-trips
        // through the published carving.
        let content = line_text_content_geom(
            text,
            cd,
            (cd, openapp_text::Affinity::Downstream),
            &spans,
            |_, _, _| RunGeometry::NONE,
        );
        let (_, at_wrap) = content.selection.unwrap();
        assert_eq!((at_wrap.run, at_wrap.character), (3, 0));
        for (byte, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let content = line_text_content_geom(
                text,
                byte,
                (byte, openapp_text::Affinity::Downstream),
                &spans,
                |_, _, _| RunGeometry::NONE,
            );
            let (_, pos) = content.selection.unwrap();
            assert_eq!(
                byte_of_position_in(text, &spans, pos),
                byte,
                "byte {byte} via {pos:?}"
            );
        }
        // A recorded carving past a text that shrank since clamps to the text.
        assert_eq!(
            byte_of_position_in("ab", &spans, AxTextPosition::new(3, 1)),
            2
        );
    }

    #[test]
    fn the_ax_caret_stands_at_its_affinity_and_comes_back_with_it() {
        // Card `w5-141b2`: a byte at a run boundary has two AX places —
        // Downstream the next run's start, Upstream the previous run's end —
        // a byte inside a run, after a hard break, or at the text's end has
        // one. The inbound twin reads the place back to its affinity.
        use openapp_text::Affinity::{Downstream, Upstream};
        let text = "Save حفظ\nok";
        let spans = ax_run_spans(text, false);
        let ok = text.find("ok").unwrap();
        let cases = [
            // (byte, Downstream place, Upstream place)
            (2, (0, 2), (0, 2)),          // inside "Save "
            (5, (1, 0), (0, 5)),          // the direction change "Save |حفظ"
            (11, (1, 3), (1, 3)),         // the hard break, inside its run
            (ok, (2, 0), (2, 0)),         // after a hard break: no previous run's end
            (text.len(), (2, 2), (2, 2)), // the text's end
        ];
        for (byte, down, up) in cases {
            for (affinity, want) in [(Downstream, down), (Upstream, up)] {
                let pos = ax_caret_position(text, &spans, byte, affinity);
                assert_eq!((pos.run, pos.character), want, "byte {byte} {affinity:?}");
                let back = if down == up { Downstream } else { affinity };
                assert_eq!(
                    ax_position_affinity(text, &spans, pos),
                    back,
                    "byte {byte} {affinity:?} read back"
                );
                assert_eq!(
                    byte_of_position_in(text, &spans, pos),
                    byte,
                    "byte {byte} {affinity:?} round trip"
                );
            }
        }
        // A soft wrap is a boundary too: "ab حفظ |cd" wrapped at "cd" — its
        // Upstream place ends row 0's last run (" "), Downstream opens row 1.
        let text = "ab حفظ cd\nok";
        let cd = text.find("cd").unwrap();
        let spans = ax_run_spans_rows(text, |_| false, &[cd, text.find("ok").unwrap()]);
        let at = |affinity| {
            let pos = ax_caret_position(text, &spans, cd, affinity);
            (pos.run, pos.character)
        };
        assert_eq!((at(Downstream), at(Upstream)), ((3, 0), (2, 1)));
        assert_eq!(
            ax_position_affinity(text, &spans, AxTextPosition::new(2, 1)),
            Upstream
        );
    }

    #[test]
    fn byte_of_position_clamps_out_of_range_run_and_character() {
        let text = "ab\ncd";
        // Past-end run → text end.
        assert_eq!(
            byte_of_position(text, false, AxTextPosition::new(9, 0)),
            text.len()
        );
        // Past-end character on line 0 ("ab\n") → that line's end (byte 3).
        assert_eq!(byte_of_position(text, false, AxTextPosition::new(0, 99)), 3);
    }
}

/// Published accessibility carving shared by wrapped editor hosts.
#[derive(Default)]
pub(crate) struct SelectionMapping(std::cell::RefCell<Vec<AxRunSpan>>);

impl SelectionMapping {
    pub(crate) fn publish(&self, spans: Vec<AxRunSpan>) {
        *self.0.borrow_mut() = spans;
    }

    pub(crate) fn resolve<M: openapp_text::TextModel>(
        &self,
        model: &M,
        text: &str,
        paragraph: Option<&LaidOutParagraph>,
        anchor: AxTextPosition,
        focus: AxTextPosition,
    ) -> ResolvedSelection {
        resolve_selection(model, text, paragraph, &self.0.borrow(), anchor, focus)
    }
}

/// Model selection bytes, preserving the direction of a reversed selection.
pub(crate) fn selection_bytes<M: openapp_text::TextModel>(
    model: &M,
    caret: Option<&openapp_text::Caret>,
) -> (usize, usize) {
    let Some(caret) = caret else {
        return (0, 0);
    };
    let focus = caret.peek_position();
    let anchor = match caret.peek_selection() {
        Some(range) if range.start == focus.0 => range.end,
        Some(range) => range.start,
        None => focus.0,
    };
    (
        model.caret_pos_to_byte(openapp_text::CaretPos(anchor)).0,
        model.caret_pos_to_byte(focus).0,
    )
}

/// Apply a position minted by the published carving; unwrapped hosts supply
/// no stored spans. Password hosts suppress the operation before calling here.
pub(crate) fn resolve_selection<M: openapp_text::TextModel>(
    model: &M,
    text: &str,
    paragraph: Option<&LaidOutParagraph>,
    published: &[AxRunSpan],
    anchor: AxTextPosition,
    focus: AxTextPosition,
) -> ResolvedSelection {
    let fallback;
    let spans = if published.is_empty() {
        fallback = ax_run_spans(text, ax_base_rtl(text, paragraph));
        &fallback
    } else {
        published
    };
    let anchor_byte = byte_of_position_in(text, spans, anchor);
    let focus_byte = byte_of_position_in(text, spans, focus);
    let affinity = paragraph.map_or(openapp_text::Affinity::Downstream, |p| {
        p.placed_affinity(
            BytePos(focus_byte),
            ax_position_affinity(text, spans, focus),
        )
    });
    let anchor = model.byte_to_caret_pos(BytePos(anchor_byte));
    let focus = model.byte_to_caret_pos(BytePos(focus_byte));
    ResolvedSelection {
        anchor,
        focus,
        affinity,
    }
}

pub(crate) struct ResolvedSelection {
    anchor: openapp_text::CaretPos,
    focus: openapp_text::CaretPos,
    affinity: openapp_text::Affinity,
}
impl ResolvedSelection {
    /// Apply only after the model read guard has been released.
    pub(crate) fn apply(self, caret: Option<&openapp_text::Caret>) {
        let Some(caret) = caret else {
            return;
        };
        if self.anchor == self.focus {
            caret.set_placement(self.focus, self.affinity);
        } else {
            caret.set_selection(self.anchor..self.focus);
        }
    }
}

#[cfg(test)]
mod selection_mapping_tests {
    use super::*;
    #[test]
    fn published_rows_and_unicode_reverse_selection_round_trip() {
        openapp_test_worker::on_main(|| {
            let text = "aé日z";
            let model = openapp_text::GapBuffer::from(text);
            let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
            let caret = openapp_text::Caret::new(
                registry.register(Box::new(openapp_text::GapBuffer::from(text))),
            );
            let mapping = SelectionMapping::default();
            mapping.publish(vec![
                AxRunSpan {
                    range: (0, 3),
                    rtl: false,
                    continues_line: false,
                },
                AxRunSpan {
                    range: (3, 7),
                    rtl: false,
                    continues_line: false,
                },
            ]);
            mapping
                .resolve(
                    &model,
                    text,
                    None,
                    AxTextPosition::new(1, 1),
                    AxTextPosition::new(0, 1),
                )
                .apply(Some(&caret));
            assert_eq!(selection_bytes(&model, Some(&caret)), (6, 1));
            mapping
                .resolve(
                    &model,
                    text,
                    None,
                    AxTextPosition::new(1, 1),
                    AxTextPosition::new(1, 1),
                )
                .apply(Some(&caret));
            assert_eq!(selection_bytes(&model, Some(&caret)), (6, 6));
            assert_eq!(
                caret.peek_placement().affinity,
                openapp_text::Affinity::Downstream
            );
        });
    }
    #[test]
    fn unwrapped_mapping_and_absent_caret_are_total() {
        openapp_test_worker::on_main(|| {
            let text = "éאב";
            let model = openapp_text::GapBuffer::from(text);
            assert_eq!(selection_bytes(&model, None), (0, 0));
            resolve_selection(
                &model,
                text,
                None,
                &[],
                AxTextPosition::new(0, 0),
                AxTextPosition::new(9, 99),
            )
            .apply(None);
            let spans = ax_run_spans(text, false);
            assert!(spans.iter().any(|span| span.rtl));
            let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
            let caret = openapp_text::Caret::new(
                registry.register(Box::new(openapp_text::GapBuffer::from(text))),
            );
            resolve_selection(
                &model,
                text,
                None,
                &[],
                AxTextPosition::new(0, 0),
                AxTextPosition::new(9, 99),
            )
            .apply(Some(&caret));
            assert_eq!(selection_bytes(&model, Some(&caret)).0, 0);
            assert!(text.is_char_boundary(selection_bytes(&model, Some(&caret)).1));
        });
    }
}
