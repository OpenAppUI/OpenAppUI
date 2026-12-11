//! `LaidOutParagraph` — `openapp-text`'s first real public type and the
//! canonical [`Paragraph`] impl.
//!
//! `openapp-paint` owns the `Paragraph` rendering CONTRACT and
//! `openapp-text` owns the concrete shaper IMPL.
//!
//! The module carries multi-line measurement helpers (`hit_test`,
//! `caret_rect`, `selection_rects`, `line_range`, `line_count`) layered on
//! top of the Skia-textlayout-backed state, plus a minimum single-line
//! constructor kept as a convenience.
//!
//! The inner shaped state is crate-private (not `pub`) — foreign
//! types stay off the public surface.
//!
//! # Query surface
//!
//! - [`LaidOutParagraph::hit_test`] / [`Self::caret_rect`] /
//!   [`Self::selection_rects`] / [`Self::line_range`] /
//!   [`Self::line_count`] — the query-API surface of a laid-out
//!   paragraph.
//! - A `pub(crate)` constructor `__p2_3_from_skia_parts` used by
//!   [`crate::TextLayoutEngine::layout`] to build a paragraph from a
//!   freshly-shaped Skia `Paragraph` plus the source text (the source
//!   text is retained so `caret_rect(text.len())` can synthesize the
//!   after-last-character caret rect when Skia returns no rect for
//!   the empty `[len..len+1)` range).
//!
//! # Simple-string constructor
//!
//! The Text widget needs a way to render simple text without the layout
//! engine, so this type carries two entry points:
//!
//! - [`LaidOutParagraph::from_simple_string`] — single-line, single-style,
//!   default-system-font shaping.
//! - [`LaidOutParagraph::intrinsic_size`] — reports the laid-out
//!   paragraph's `(max_intrinsic_width, height)` (the trait method on
//!   [`Paragraph`]).
//!
//! Foreign-type discipline holds: neither signature mentions a
//! `skia_safe::*` type. The bodies construct Skia textlayout objects
//! internally; only [`openapp_paint::Color`] / `f32` / [`openapp_geo::Size`]
//! cross the public boundary. The richer constructor driven by
//! `TextLayoutEngine` is the multi-line path; the simple-string
//! constructor remains a convenience.

extern crate alloc;

use crate::caret::{Affinity, BytePos};
use alloc::vec::Vec;
use openapp_geo::space::{Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::Size;
type Point = SpacePoint<Local>;
type Rect = SpaceRect<Local>;
use openapp_paint::Paragraph;

use openapp_paint::Color;

/// Two caret stops closer than this stand at one x: a
/// run's edge meeting its neighbour's, where the hit picks by character.
const SAME_STOP: f32 = 0.01;

/// Output of the text-shaping pipeline, consumed by
/// [`openapp_paint::Painter::draw_paragraph`].
///
/// A single-line, single-style shaper (`from_simple_string`) sits beside
/// multi-line shaping via
/// `TextLayoutEngine::layout` + four measurement helpers
/// (`hit_test`, `caret_rect`, `selection_rects`, `line_range`).
///
/// Backed by Skia-textlayout, which shapes and measures the text
/// (skia-textlayout is a hard dependency — there is no skia-less build).
/// A paragraph built via [`LaidOutParagraph::new_empty`] holds no shaped
/// state: [`openapp_paint::Painter::draw_paragraph`] paints no ink and the query helpers
/// return safe defaults (`hit_test` → `None`, `line_count` → 0, etc.).
#[derive(Default)]
pub struct LaidOutParagraph {
    object_contexts: Vec<std::rc::Rc<crate::ObjectPaintCtx>>,
    unresolved_codepoints: Vec<char>,
    /// The paragraph-wide numbers read back from the shape, kept so that
    /// asking for them never shapes a released paragraph again: `None`
    /// inside for a paragraph without shaped state.
    extent: core::cell::OnceCell<Option<ShapedExtent>>,
    /// Each native line's `(top, advance)`, kept for the same reason.
    line_boxes: core::cell::OnceCell<alloc::boxed::Box<[(f32, f32)]>>,
    // These geometry queries share the immutable shaping lifetime. Retain only
    // fixed-size values, never a canvas/font handle or a global text cache.
    ink_bounds_cache: core::cell::OnceCell<Rect>,
    trim_insets_cache: core::cell::OnceCell<(f32, f32)>,
    decoration_lines: core::cell::OnceCell<alloc::vec::Vec<openapp_paint::ParagraphDecorationLine>>,
    /// The Skia-backed shaped state with its recorded drawing: the native
    /// paragraph, the glyph ink captured from it, and the recordings made
    /// of it. Read through [`Self::native`]. A paragraph given a reshape
    /// recipe ([`Self::with_reshape`]) may release this state and shape
    /// again on the next read; everything else in this struct is kept.
    shape: shape_slot::ShapeSlot,
    /// One original-source map and the actual native drawing bounds.
    source_projection: Option<crate::source_projection::NativeProjection>,
    // Exact original source measure request, before native min-content/rounding.
    request_wrap_width: Option<f32>,
    glyph_paint: openapp_paint::GlyphPaint,

    /// Source text retained for the query helpers.
    ///
    /// `caret_rect(text.len())` (after-last-character caret) needs the
    /// byte length of the source text; `line_range` clamps to it;
    /// `selection_rects` validates against it.
    /// [`Self::from_simple_string`] also populates it so the same query
    /// helpers work on simple-string paragraphs.
    pub(crate) text: alloc::string::String,

    /// **Paint-cache wiring.** Cached `PaintCacheKey` derived
    /// from the rendering inputs at construction time. The
    /// [`Paragraph::cache_key`] override returns
    /// `Some(cache_key.clone())` so the per-Painter
    /// [`openapp_paint::SkiaPainter`] LRU can amortize laid-out-paragraph
    /// cost across frames. `None` when the paragraph was constructed
    /// via [`Self::new_empty`] (no rendering inputs to key on) or via
    /// the paint-cache-bypass `__p2_3_from_skia_parts` path used by
    /// internal-only callers that don't thread the
    /// rendering inputs through.
    ///
    /// Stored once at construction; the query helpers
    /// (`hit_test`, `caret_rect`, etc.) do not invalidate it because
    /// they don't mutate the rendering inputs.
    pub(crate) cache_key: Option<openapp_paint::PaintCacheKey>,

    /// **Multi-script wrap-truncation recovery.** Paint-path-derived geometry
    /// for a paragraph whose byte→rect enumeration Skia dropped (see
    /// [`crate::synthetic_geometry`]). Empty
    /// ([`SyntheticGeometry::none`](crate::synthetic_geometry::SyntheticGeometry::none))
    /// for every non-truncated paragraph — the overwhelming common case — so the
    /// query helpers take their normal Skia path unchanged, byte-identical. When
    /// truncation is detected, the whole paragraph's geometry is rebuilt from the
    /// reliable `Paragraph::visit` (paint) runs, and the query helpers
    /// (`glyph_boxes_for_test`, `caret_rect`, `line_box_for_byte`, `hit_test`,
    /// `line_range`, `line_count`) consult THIS table instead of Skia's blind
    /// rects — binding every line (incl. the dropped Korean/Emoji/wrap-tail) to a
    /// distinct, monotonic, paint-accurate vertical band. Holds only primitives
    /// (no `skia_safe::*`), so it rides the foreign-type-clean public type.
    pub(crate) synthetic: crate::synthetic_geometry::SyntheticGeometry,

    /// **Perf cache.** Lazily-built, cached UTF-8-byte ⇄
    /// UTF-16-code-unit index map for [`Self::text`]. The line accessors
    /// (`caret_rect` / `line_range` / `line_box_for_byte`) convert Skia's
    /// UTF-16 `LineMetrics` indices to bytes for EVERY line on EVERY call;
    /// routing each conversion through the free
    /// [`crate::layout_types::utf16_units_for_byte`] /
    /// `byte_for_utf16_units` re-scanned the whole source text per line
    /// → O(lines × bytes) per caret blink on a large single paragraph.
    /// The map is built ONCE per paragraph on first conversion (the `text`
    /// field is immutable after construction) and answers each conversion
    /// in O(log k) (`k` = non-ASCII scalar count; `0` for a pure-ASCII
    /// paste). `!Send + !Sync` render model, so a `OnceCell` is sound.
    utf16_map: core::cell::OnceCell<crate::layout_types::Utf16ByteMap>,

    /// **Perf cache (line-start prefix table).** Lazily-built, cached
    /// sorted byte offsets of every VISUAL line start `k >= 1` (the first
    /// line's start, byte 0, is excluded — it never triggers the leading-edge
    /// affinity synthesis). Built ONCE per paragraph from Skia's
    /// `get_line_metrics()` (the `text` and the shaped state are immutable
    /// after construction) with each `LineMetrics::start_index` converted
    /// UTF-16-unit → byte via [`Self::byte_for_units`] and snapped to a char
    /// boundary — exactly the normalization the line accessors apply.
    ///
    /// `caret_rect`'s leading-edge affinity fix must answer "is this byte the
    /// start of a wrapped visual line?" for every caret query; the pre-fix code
    /// did `get_line_metrics().iter().any(..)` — an O(lines) scan (plus a fresh
    /// O(lines) `get_line_metrics()` Vec build) on EVERY caret blink / arrow /
    /// click of a big single paragraph. Binary-searching this table answers the
    /// same question in O(log lines). Entries are monotonically non-decreasing
    /// (lines are emitted in visual order), so `binary_search` is sound.
    line_starts: core::cell::OnceCell<alloc::boxed::Box<[usize]>>,
    /// **The visual rows, built once** from Skia's per-character
    /// rects (asked in UTF-16 units) and line metrics; see [`Row`] and
    /// [`Self::rows`]. Every row query reads this one partition.
    rows: core::cell::OnceCell<alloc::boxed::Box<[Row]>>,

    /// **Perf cache (end-of-document caret rect).** The trailing caret
    /// (`byte_offset == text.len()`) is a per-paragraph CONSTANT — `text` and
    /// the shaped state are immutable after construction — so it is computed
    /// ONCE and reused for every subsequent EOF caret query.
    ///
    /// The computation itself is the pre-cache one, byte-for-byte: the last
    /// grapheme's `get_rects_for_range` RIGHT edge (which, unlike
    /// `LineMetrics::width`, INCLUDES the advance of trailing whitespace, so the
    /// EOF caret sits past a line's trailing spaces), with the '\n'-terminated
    /// empty-trailing-line left-edge special case. That range query walks EVERY
    /// visual line (Skia iterates `fLines` to intersect the range), so doing it
    /// per query made an EOF caret blink / arrow / click O(lines) on a big
    /// single paragraph; caching amortizes it to O(1) without changing the
    /// resolved geometry.
    trailing_caret: core::cell::OnceCell<Rect>,
    /// Where the caret of an EMPTY paragraph stands (its line's
    /// start as the engine aligned it), set by the engine when it lays out an
    /// empty text: Skia reports no line geometry for an empty paragraph, so
    /// its caret cannot read the base direction or the alignment back.
    empty_caret_x: core::cell::Cell<Option<f32>>,
    /// The paragraph's resolved base direction, the one
    /// Skia SHAPED with (`true` = right-to-left). Read by
    /// [`Self::is_rtl_base`]; stamped by every entry that resolves one.
    rtl_base: core::cell::Cell<bool>,
}

/// What a shaped paragraph reports about itself as a whole.
#[derive(Clone, Copy, Debug)]
struct ShapedExtent {
    height: f32,
    max_intrinsic_width: f32,
    /// Native line count: zero for an empty text, which still has a line box.
    lines: usize,
    alphabetic_baseline: f32,
}

/// **One visual row of a laid-out paragraph**.
///
/// `range` is the row's byte range; the rows PARTITION the owned original
/// interval (row 0 starts at its original source-window start; each row starts where the one before ended, the last ends at the
/// text's end). A row a hard newline opens starts right after it (its leading
/// spaces are its own) and holds its terminating newline as its last byte; a
/// native mapped row includes its actual leading whitespace/tab source; an
/// unmapped recovery row starts at its first ink. An empty line owns its newline.
/// `top` /
/// `height` are the row's band (its line box, [`row_extent`]), `left` /
/// `width` its line metrics' horizontal extent.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) range: core::ops::Range<usize>,
    pub(crate) top: f32,
    pub(crate) height: f32,
    pub(crate) left: f32,
    pub(crate) width: f32,
    /// The horizontal reach `(left, right)` of the row's character boxes
    /// (a trailing space's advance included), `None` for a row with none (an
    /// empty line).
    pub(crate) ink: Option<(f32, f32)>,
}

/// What the walk over a paragraph's characters gathers for
/// [`LaidOutParagraph::build_rows`], per row.
struct RowMarks {
    /// The first character with ink.
    first_ink: alloc::vec::Vec<Option<usize>>,
    /// The first character with a box. Native source ownership includes a
    /// leading tab/space even when the row later contains visible text, so
    /// ink cannot define its source start. Read for mapped paragraphs only,
    /// and only their walk fills it.
    first_source: alloc::vec::Vec<Option<usize>>,
    /// The last character with ink.
    last_ink: alloc::vec::Vec<Option<usize>>,
    /// Geometry queries made.
    queries: usize,
}

/// The row whose band holds the vertical centre of `text_box`, else the
/// nearest band.
fn row_of_box(text_box: &skia_safe::textlayout::TextBox, rows: &[Row]) -> usize {
    let y = (text_box.rect.top + text_box.rect.bottom) * 0.5;
    rows.iter()
        .position(|r| y >= r.top && y <= r.top + r.height)
        .unwrap_or_else(|| {
            (0..rows.len())
                .min_by(|&a, &b| {
                    let d = |r: &Row| (y - (r.top + r.height * 0.5)).abs();
                    d(&rows[a])
                        .partial_cmp(&d(&rows[b]))
                        .unwrap_or(core::cmp::Ordering::Equal)
                })
                .unwrap_or(0)
        })
}

fn unresolved_source_codepoints(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    source: &str,
) -> Vec<char> {
    let native = paragraph.unresolved_codepoints();
    if native.is_empty() {
        return Vec::new();
    }
    let source: std::collections::HashSet<_> = source.chars().collect();
    let mut result: Vec<_> = native
        .into_iter()
        .filter_map(|code| char::from_u32(code as u32))
        .filter(|ch| {
            !ch.is_control() && *ch != '\u{200f}' && *ch != '\u{fffc}' && source.contains(ch)
        })
        .collect();
    result.sort_unstable();
    result.dedup();
    result
}

/// Capture the glyph ink of a freshly shaped paragraph and own both.
fn shaped_slot(
    mut paragraph: skia_safe::textlayout::Paragraph,
    text: &str,
) -> shape_slot::ShapeSlot {
    // One read of the line metrics serves the ink capture, the line boxes
    // and the cap-band trim.
    let (painted_baselines, line_boxes) = line_placement(&paragraph);
    let glyph_ink = capture_shaped_glyph_ink(&mut paragraph, text, &painted_baselines);
    shape_slot::ShapeSlot::new(paragraph, glyph_ink, painted_baselines, line_boxes)
}

impl LaidOutParagraph {
    /// The shaped state, shaping again first if it was released; `None` for
    /// a paragraph that never had one ([`Self::new_empty`]). The handle keeps
    /// the shape alive for as long as the caller reads from it.
    pub(crate) fn native(&self) -> Option<std::rc::Rc<shape_slot::Shape>> {
        self.shape.get()
    }

    /// The shape's paragraph-wide numbers, read once and kept.
    fn extent(&self) -> Option<ShapedExtent> {
        *self.extent.get_or_init(|| {
            self.native().map(|paragraph| ShapedExtent {
                height: paragraph.height(),
                max_intrinsic_width: paragraph.max_intrinsic_width(),
                lines: paragraph.line_number(),
                alphabetic_baseline: paragraph.alphabetic_baseline(),
            })
        })
    }

    /// Each native line's `(top, advance)`, read once and kept.
    fn native_line_boxes(&self) -> &[(f32, f32)] {
        self.line_boxes.get_or_init(|| {
            self.native()
                .map(|shape| shape.line_boxes.as_slice().into())
                .unwrap_or_default()
        })
    }

    /// Whether this paragraph has shaped state (false only for
    /// [`Self::new_empty`]). Does not shape a released paragraph again.
    pub(crate) fn has_shape(&self) -> bool {
        self.extent().is_some()
    }

    /// Let this paragraph release its shaped state when the thread's
    /// releasable paragraphs pass their budget
    /// ([`crate::set_shaped_paragraph_budget`]). `reshape` must repeat the
    /// shaping call that produced this paragraph, with the same inputs: its
    /// shaped state replaces the released one, and everything this paragraph
    /// already answered is kept as it is.
    pub(crate) fn with_reshape(mut self, reshape: shape_slot::Reshape) -> Self {
        // Whole-document walks (stacking, pagination) ask every paragraph
        // for these; filled while the shape is certainly here.
        self.extent();
        self.native_line_boxes();
        self.shape.make_releasable(reshape, self.text.len());
        self
    }

    /// The native paragraph for a walk that needs it mutably.
    #[cfg(test)]
    pub(crate) fn native_mut(&mut self) -> Option<&mut skia_safe::textlayout::Paragraph> {
        self.shape.get_mut()
    }

    /// Whether the shaped state is held right now (false after a release).
    #[cfg(test)]
    pub(crate) fn is_shaped(&self) -> bool {
        self.shape.is_shaped()
    }

    /// Take the native paragraph out, for a test oracle.
    #[cfg(test)]
    pub(crate) fn into_native(self) -> Option<skia_safe::textlayout::Paragraph> {
        self.shape.into_native()
    }

    pub(crate) fn with_object_contexts(mut self, contexts: Vec<crate::ObjectPaintCtx>) -> Self {
        self.object_contexts = contexts.into_iter().map(std::rc::Rc::new).collect();
        self
    }
    /// Accepted immutable style of an authored object placeholder, in original
    /// placeholder order. Synthetic tabs are not authored object occurrences.
    pub fn object_paint_context(
        &self,
        ordinal: usize,
    ) -> Option<std::rc::Rc<crate::ObjectPaintCtx>> {
        self.object_contexts.get(ordinal).cloned()
    }

    /// Whether an explicit line cap omitted some shaped source content.
    #[must_use]
    pub fn exceeds_line_limit(&self) -> bool {
        self.native()
            .is_some_and(|paragraph| paragraph.did_exceed_max_lines())
    }

    pub(crate) fn with_glyph_paint(mut self, paint: openapp_paint::GlyphPaint) -> Self {
        if self.glyph_paint != paint {
            self.ink_bounds_cache.take();
        }
        self.glyph_paint = paint;
        self
    }

    /// Original source characters for which native shaping found no font glyph.
    /// Captured during construction, with the exact fonts used for painting.
    pub fn unresolved_codepoints(&self) -> &[char] {
        &self.unresolved_codepoints
    }
    /// Actual native font families retained by this shaped paragraph, including
    /// platform fallback. This reads the prepared runs without shaping again.
    pub fn font_families(&self) -> Vec<String> {
        let mut families: Vec<_> = self
            .native()
            .iter()
            .flat_map(|p| p.get_fonts())
            .map(|info| info.font.typeface().family_name())
            .collect();
        families.sort_unstable();
        families.dedup();
        families
    }

    fn has_native_tabs(&self) -> bool {
        self.source_projection
            .as_ref()
            .is_some_and(|p| p.source.has_tab_gaps())
    }

    fn next_query_boundary(&self, byte: usize) -> usize {
        if byte >= self.text.len() {
            return self.text.len();
        }
        if self.source_projection.is_some() {
            crate::grapheme::next_boundary(&self.text, byte)
        } else {
            byte + self.text[byte..].chars().next().map_or(0, char::len_utf8)
        }
    }
    fn previous_query_boundary(&self, byte: usize) -> usize {
        if self.source_projection.is_some() {
            crate::grapheme::prev_boundary(&self.text, byte)
        } else {
            previous_byte_boundary(&self.text, byte)
        }
    }
    fn source_caret_boundary(&self, byte: usize) -> usize {
        if self.source_projection.is_some() && byte < self.text.len() {
            crate::grapheme::prev_boundary(
                &self.text,
                crate::grapheme::next_boundary(&self.text, byte),
            )
        } else {
            byte
        }
    }
    fn metric_row_edge(&self, line: &skia_safe::textlayout::LineMetrics, trailing: bool) -> f32 {
        (line.left + if trailing { line.width } else { 0.0 }) as f32
    }

    /// Attach original-source identities and captured native bounds before
    /// any query/recording cache is initialized. Layout stays native.
    pub(crate) fn with_native_projection(
        mut self,
        projection: crate::source_projection::NativeProjection,
    ) -> Result<Self, crate::source_projection::ProjectionError> {
        use crate::source_projection::{NativeUnits, ProjectionError, SourceByte};
        if self.ink_bounds_cache.get().is_some()
            || self.trim_insets_cache.get().is_some()
            || self.decoration_lines.get().is_some()
            || self.utf16_map.get().is_some()
            || self.line_starts.get().is_some()
            || self.rows.get().is_some()
            || self.shape.has_recording()
            || self.trailing_caret.get().is_some()
        {
            return Err(ProjectionError::CachesAlreadyInitialized);
        }
        let native_shape = self.native().ok_or(ProjectionError::NativeRowMissing)?;
        let native: &skia_safe::textlayout::Paragraph = &native_shape;
        let begin = projection
            .source
            .units_for_source(&self.text, SourceByte(0))?;
        let end = NativeUnits(projection.source.native_units_len());
        crate::native_projection_geometry::range_rects(native, Some(&projection), begin..end)?;
        crate::native_projection_geometry::original_slot_rects(native, Some(&projection))?;
        if ![
            projection.ink.origin.x,
            projection.ink.origin.y,
            projection.ink.size.width,
            projection.ink.size.height,
        ]
        .iter()
        .all(|value| value.is_finite())
        {
            return Err(ProjectionError::NonFinitePlacement);
        }
        self.source_projection = Some(projection);
        Ok(self)
    }
    /// Retain the complete original native paragraph context at a new width.
    /// Only the construction-only mandatory line boundary is removed from the
    /// source map. Actual line indices remain native; the page/cell progress
    /// receipt selects the suffix without reshaping a context-free string.
    pub(crate) fn with_context_boundary(
        mut self,
        original: &str,
        start: usize,
        objects: &[usize],
    ) -> Result<Self, crate::source_projection::ProjectionError> {
        use crate::source_projection::{NativeProjection, ProjectionBuilder, ProjectionError};
        if start == 0 {
            return Ok(self);
        }
        if self.text.get(..start) != original.get(..start)
            || self.text.get(start..start + 3) != Some("\u{2028}")
            || self.text.get(start + 3..) != original.get(start..)
        {
            return Err(ProjectionError::SourceMismatch);
        }
        let mut projection = if let Some(projection) = self.source_projection.take() {
            projection
        } else {
            let mut builder = ProjectionBuilder::new(&self.text)?;
            let mut cursor = 0;
            for &byte in objects {
                builder.push_text(&self.text[cursor..byte])?;
                builder.push_authored_object()?;
                cursor = byte + 3;
            }
            builder.push_text(&self.text[cursor..])?;
            NativeProjection {
                source: builder.finish()?,
                ink: openapp_paint::Paragraph::ink_bounds(&self),
                leaders: Vec::new(),
                content_horizontal: self.content_horizontal_bounds(),
            }
        };
        projection.source.remove_context_boundary(start)?;
        // The construction-only source remap invalidates derived geometry too.
        // Capturing original ink above may have primed these immutable caches.
        // Published/recorded state still obeys with_native_projection's guards.
        self.extent.take();
        self.line_boxes.take();
        self.ink_bounds_cache.take();
        self.trim_insets_cache.take();
        self.decoration_lines.take();
        self.rows.take();
        self.line_starts.take();
        self.utf16_map.take();
        self.trailing_caret.take();
        self.shape.clear_recordings();
        self.synthetic.remove_context_boundary(start);
        self.text = original.to_owned();
        self.with_native_projection(projection)
    }
    /// Original current-source start of this width-qualified native window.
    /// The native paragraph retains its full shaping context before this byte.
    #[doc(hidden)]
    pub fn source_window_start(&self) -> usize {
        self.source_projection
            .as_ref()
            .map_or(0, |projection| projection.source.window_start())
    }
    /// First retained native line for the width-qualified original-source window.
    /// Consumers use this with the existing native line geometry, not line zero.
    #[doc(hidden)]
    pub fn source_window_first_line(&self) -> usize {
        crate::doc_page_layout::native_caret_line(
            self,
            self.source_window_start(),
            crate::Affinity::Downstream,
        )
        .unwrap_or(0)
    }

    fn projected_range_rects(
        &self,
        native: &skia_safe::textlayout::Paragraph,
        range: core::ops::Range<usize>,
        height: skia_safe::textlayout::RectHeightStyle,
        width: skia_safe::textlayout::RectWidthStyle,
    ) -> Vec<skia_safe::textlayout::TextBox> {
        use crate::source_projection::NativeUnits;
        debug_assert_eq!(height, skia_safe::textlayout::RectHeightStyle::Tight);
        debug_assert_eq!(width, skia_safe::textlayout::RectWidthStyle::Tight);
        crate::native_projection_geometry::range_rects(
            native,
            self.source_projection.as_ref(),
            NativeUnits(range.start)..NativeUnits(range.end),
        )
        .expect("validated paragraph native range placement")
    }
    /// Native occupied horizontal bounds, including ink, whitespace selection
    /// bands, embedded-object allocations, and an empty line's caret origin.
    /// This is a clipping query; it does not change layout or intrinsic widths.
    #[doc(hidden)]
    pub fn content_horizontal_bounds(&self) -> (f32, f32) {
        if let Some(projection) = &self.source_projection {
            return projection.content_horizontal;
        }
        let ink = openapp_paint::Paragraph::ink_bounds(self);
        // Horizontal projections use a shared artificial vertical band so
        // zero-height caret/ink bounds preserve their horizontal origin.
        let mut bounds = Rect::new(ink.origin.x, 0.0, ink.size.width, 0.0);
        let mut include = |rect: Rect| {
            bounds = bounds.union(Rect::new(rect.origin.x, 0.0, rect.size.width, 0.0));
        };
        for rect in self.selection_rects(0..self.text.len()) {
            include(rect);
        }
        for rect in self.authored_placeholder_rects().into_iter().flatten() {
            include(rect);
        }
        if self.text.is_empty() {
            include(self.caret_rect(BytePos(0)));
        }
        (
            bounds.origin.x,
            (f64::from(bounds.origin.x) + f64::from(bounds.size.width))
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
        )
    }

    /// Immutable drawing data reused for this paragraph's complete shaping lifetime.
    /// A new text/style/layout creates a new paragraph and therefore a new recording.
    pub fn recorded(&self) -> openapp_paint::RecordedParagraph {
        self.shape
            .recorded(|| openapp_paint::RecordedParagraph::record(self))
    }

    /// Stamp what this shaped text IS ([`openapp_paint::TextKind`]) on its
    /// cache key: a label and content of the same string are
    /// distinct cache entries. The shaping itself is unchanged.
    #[must_use]
    pub fn with_text_kind(mut self, kind: openapp_paint::TextKind) -> Self {
        self.cache_key = self.cache_key.map(|key| key.with_text_kind(kind));
        self
    }

    /// Construct an empty laid-out paragraph for tests and stub callers.
    ///
    /// The empty paragraph's [`Paragraph::intrinsic_size`] returns
    /// `Size::default()` (zero) and [`openapp_paint::Painter::draw_paragraph`] paints no ink.
    pub fn new_empty() -> Self {
        Self::default()
    }

    /// Build a single-line, single-style laid-out paragraph from a plain
    /// UTF-8 string.
    ///
    /// **Single-line convenience — multi-line text goes through the
    /// [`crate::TextLayoutEngine::layout`] constructor.** Read-only
    /// Text widgets may use this constructor.
    ///
    /// Limitations:
    /// - No line wrapping (overflow is clipped by the surrounding `Rect`).
    /// - System default font (Skia's `FontMgr::new()` default typeface).
    /// - No multi-script font fallback (the layout engine provides it).
    /// - BiDi base direction: the text's first strong character (UAX-9); a
    ///   text with NO strong character ("1 – 2", "12:30 – 13:45", a lone
    ///   symbol) takes `fallback` (this crate knows no window, so
    ///   the caller says — a widget passes its window's direction,
    ///   `Direction::from(ctx.direction)`). Stamped on the Skia
    ///   `ParagraphStyle`, as the engine path does; a right-to-left
    ///   paragraph's cache key carries its direction. A right-to-left paragraph is laid out a second time at its
    ///   own width: Skia positions no glyph of a right-to-left line inside an
    ///   infinite width. A left-to-right paragraph is built exactly as before.
    /// - `\n` characters are passed to Skia's textlayout literally; the
    ///   single-line `layout(f32::INFINITY)` call below means embedded
    ///   newlines do NOT introduce visible line breaks.
    ///
    /// The returned paragraph is sized via Skia's textlayout
    /// `paragraph.layout(width)` with `width = f32::INFINITY` so the
    /// shaper produces one logical line. [`Paragraph::record`] freezes the
    /// shaped glyph drawing data through the construction-only recorder.
    ///
    /// `font_size` is in logical pixels; `color` is the foreground
    /// (text) color. The signature carries no foreign types — every
    /// argument is an `openapp-paint` / primitive type, and the return
    /// value is `Self`.
    pub fn from_simple_string(
        text: &str,
        font_size: f32,
        color: Color,
        fallback: crate::LayoutDirection,
    ) -> Self {
        let fallback = crate::Direction::from(fallback);
        use skia_safe::textlayout::{ParagraphBuilder, TextStyle};

        // Perf — cache the default `FontCollection`. `FontMgr::new()`
        // enumerates the system fonts (~15 ms/call); doing it per text layout
        // dominated frame time (release ≈ debug, because it is Skia C++ + OS
        // font loading, not Rust). The default font chain is immutable for the
        // process lifetime and the render model is single-threaded
        // (!Send + !Sync), so a thread-local shared collection is sound; a
        // clone is a cheap Skia refcount bump (~2 µs vs ~15 ms).

        // G117: consult the app-wide installed collection first so the read-only
        // Text / field paths shape against the same faces as the engine tiers;
        // nothing installed → the historical thread-local default (byte-identical).
        let font_collection = crate::fonts::default_collection();

        // P4.13: honor the documented v0.1 single-line contract
        // (rustdoc :139-141). `paragraph.layout(f32::INFINITY)` suppresses
        // SOFT wrap but NOT HARD `'\n'`/`'\r'` breaks, so feeding raw
        // newline-bearing text to the shaper would yield >1 visible line,
        // contradicting the contract. Neutralize embedded hard breaks by
        // shaping a copy with `'\n'`/`'\r'` replaced by spaces. `self.text`
        // and `cache_key` below stay keyed on the ORIGINAL `text` so the
        // public text accessor and the PaintCacheKey fingerprint (which the
        // widget-side fingerprint agrees with) are unchanged. The engine
        // path (`TextLayoutEngine::layout`) is untouched and continues to
        // honor hard breaks.
        let single_line = text.replace(crate::is_hard_break, " ");
        let (para_style, rtl) = fast_path_paragraph_style(&single_line, fallback);
        let mut text_style = TextStyle::new();
        text_style.set_font_size(font_size);
        crate::layout::apply_line_box(&mut text_style, None); // R15
                                                              // Color::rgba is 8-bit channels packed 0xRRGGBBAA. Skia's
                                                              // `Color::from_argb` takes (a, r, g, b).
        let sk_color = skia_safe::Color::from_argb(color.a(), color.r(), color.g(), color.b());
        text_style.set_color(sk_color);

        let fonts = font_collection.clone();
        let mut builder = ParagraphBuilder::new(&para_style, font_collection);
        builder.push_style(&text_style);
        crate::fonts::add_text_with_fallback(&mut builder, &text_style, &single_line, &fonts);
        crate::record_shape_work(&single_line);
        let mut paragraph = builder.build();
        // Single line — infinite width so the shaper does no wrapping (a
        // right-to-left line is then relaid at its own width; see
        // `settle_right_to_left`). Phase 2 supplies real wrapping behind
        // `TextLayoutEngine::layout(text, style, width)`.
        paragraph.layout(f32::INFINITY);
        settle_right_to_left(&mut paragraph, rtl);

        // P1.9.3: stamp a `PaintCacheKey` so the per-Painter LRU
        // (`SkiaPainter::draw_paragraph_cached` consults this via
        // `Paragraph::cache_key`) can amortize cost across frames.
        // The `from_simple_string` path uses the system-default
        // font-family ("" sentinel — empty string preserves the
        // pre-cache behavior of inheriting the platform default) and
        // the no-typography fast path. The widget-side fingerprint
        // in `Text::with_cached_paragraph` agrees with this key
        // composition so a single paint chain hits both caches.
        let style = crate::TextStyle::plain(font_size, color);
        let cache_key = Some(
            crate::ShapingKey::new(&style, &crate::ParagraphOptions::default(), fallback.into())
                .paint_cache_key(text, f32::INFINITY),
        );
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, text),
            shape: shaped_slot(paragraph, text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text: alloc::string::ToString::to_string(text),
            cache_key,
            synthetic: crate::synthetic_geometry::SyntheticGeometry::none(),
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(rtl),
        }
    }

    /// Like [`Self::from_simple_string`], but shapes the text at the given
    /// [`FontWeight`](crate::FontWeight) (system-default face, upright).
    ///
    /// The house chrome idiom for control labels (e.g. the find bar's
    /// Replace / Replace-all capsules render Medium, matching native macOS
    /// button text). The stamped [`PaintCacheKey`](openapp_paint::PaintCacheKey) carries the weight via
    /// [`PaintCacheKey::with_typography`](openapp_paint::PaintCacheKey::with_typography), so two paragraphs differing only
    /// by weight do not collide in the per-`Painter` LRU.
    pub fn from_simple_string_weighted(
        text: &str,
        font_size: f32,
        color: Color,
        weight: crate::FontWeight,
        fallback: crate::LayoutDirection,
    ) -> Self {
        let fallback = crate::Direction::from(fallback);
        use skia_safe::font_style::{Slant, Weight, Width};
        use skia_safe::textlayout::{ParagraphBuilder, TextStyle};

        // Same thread-local default-collection cache as
        // `from_simple_string` (see the perf note there).

        // G117: app-wide install consulted first (byte-identical when none).
        let font_collection = crate::fonts::default_collection();

        // Single-line contract — same hard-break neutralization as
        // `from_simple_string` (rustdoc there).
        let single_line = text.replace(crate::is_hard_break, " ");
        let (para_style, rtl) = fast_path_paragraph_style(&single_line, fallback);
        let mut text_style = TextStyle::new();
        text_style.set_font_size(font_size);
        crate::layout::apply_line_box(&mut text_style, None); // R15
        let sk_color = skia_safe::Color::from_argb(color.a(), color.r(), color.g(), color.b());
        text_style.set_color(sk_color);
        // Map `openapp-style::FontWeight` → Skia `Weight`: both are the CSS
        // 100..=900 scale, so the canonical `FontWeight::centiweight()` is
        // the Skia weight — the same mapping `layout.rs` uses for the engine
        // path, no duplicate table.
        let sk_weight = Weight::from(i32::from(weight.centiweight()));
        text_style.set_font_style(skia_safe::FontStyle::new(
            sk_weight,
            Width::NORMAL,
            Slant::Upright,
        ));

        let fonts = font_collection.clone();
        let mut builder = ParagraphBuilder::new(&para_style, font_collection);
        builder.push_style(&text_style);
        crate::fonts::add_text_with_fallback(&mut builder, &text_style, &single_line, &fonts);
        crate::record_shape_work(&single_line);
        let mut paragraph = builder.build();
        paragraph.layout(f32::INFINITY);
        settle_right_to_left(&mut paragraph, rtl);

        let mut style = crate::TextStyle::plain(font_size, color);
        style.weight = weight;
        let cache_key = Some(
            crate::ShapingKey::new(&style, &crate::ParagraphOptions::default(), fallback.into())
                .paint_cache_key(text, f32::INFINITY),
        );
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, text),
            shape: shaped_slot(paragraph, text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text: alloc::string::ToString::to_string(text),
            cache_key,
            synthetic: crate::synthetic_geometry::SyntheticGeometry::none(),
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(rtl),
        }
    }

    /// Like [`Self::from_simple_string`], but shapes the text in the named font
    /// `family` (e.g. the `FontPicker`'s per-face row preview — each family name
    /// drawn in the face it names). An empty `family` behaves exactly like
    /// `from_simple_string` (system-default face). The stamped [`PaintCacheKey`](openapp_paint::PaintCacheKey)
    /// carries `family`, so two paragraphs differing only by face do not collide
    /// in the per-`Painter` LRU — and the face is assertable in tests.
    pub fn from_simple_string_in_family(
        text: &str,
        font_size: f32,
        color: Color,
        family: &str,
        fallback: crate::LayoutDirection,
    ) -> Self {
        let fallback = crate::Direction::from(fallback);
        use skia_safe::textlayout::{ParagraphBuilder, TextStyle};

        // G117: prefer the app-wide installed collection (so a named family
        // resolves to a bundled / aliased face); nothing installed → the shared
        // system-default collection (byte-identical to pre-G117).
        let font_collection = crate::fonts::default_collection();

        let single_line = text.replace(crate::is_hard_break, " ");
        let (para_style, rtl) = fast_path_paragraph_style(&single_line, fallback);
        let mut text_style = TextStyle::new();
        text_style.set_font_size(font_size);
        crate::layout::apply_line_box(&mut text_style, None); // R15
                                                              // Shape in the named face when one is given (empty = platform default,
                                                              // identical to `from_simple_string`).
        if !family.is_empty() {
            text_style.set_font_families(&[crate::fonts::resolve_platform_alias(
                family,
                &font_collection,
            )
            .as_ref()]);
        }
        let sk_color = skia_safe::Color::from_argb(color.a(), color.r(), color.g(), color.b());
        text_style.set_color(sk_color);

        let fonts = font_collection.clone();
        let mut builder = ParagraphBuilder::new(&para_style, font_collection);
        builder.push_style(&text_style);
        crate::fonts::add_text_with_fallback(&mut builder, &text_style, &single_line, &fonts);
        crate::record_shape_work(&single_line);
        let mut paragraph = builder.build();
        paragraph.layout(f32::INFINITY);
        settle_right_to_left(&mut paragraph, rtl);

        let mut style = crate::TextStyle::plain(font_size, color);
        style.font_family = family.to_owned();
        let cache_key = Some(
            crate::ShapingKey::new(&style, &crate::ParagraphOptions::default(), fallback.into())
                .paint_cache_key(text, f32::INFINITY),
        );
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, text),
            shape: shaped_slot(paragraph, text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text: alloc::string::ToString::to_string(text),
            cache_key,
            synthetic: crate::synthetic_geometry::SyntheticGeometry::none(),
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(rtl),
        }
    }

    /// **Crate-private** constructor used by
    /// [`crate::TextLayoutEngine::layout`] to wrap a freshly-shaped
    /// Skia paragraph plus the source text.
    ///
    /// `pub(crate)` per foreign-type discipline — the
    /// `skia_safe::textlayout::Paragraph` parameter cannot leak past
    /// the crate boundary.
    ///
    /// This constructor leaves the paint-cache key
    /// empty (`None`); typography-aware paths reach through
    /// [`Self::__p2_3_from_skia_parts_with_cache_key`] which threads
    /// the rendering inputs through the cache key.
    pub(crate) fn __p2_3_from_skia_parts(
        mut paragraph: skia_safe::textlayout::Paragraph,
        text: alloc::string::String,
    ) -> Self {
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, &text),
            shape: shaped_slot(paragraph, &text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text,
            cache_key: None,
            synthetic: crate::synthetic_geometry::SyntheticGeometry::none(),
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(false),
        }
    }

    /// Constructor with an explicit
    /// [`openapp_paint::PaintCacheKey`]. Used by
    /// [`crate::TextLayoutEngine::layout`] to thread the
    /// (text, font_family, font_size, color, max_width, font_weight,
    /// font_style) tuple through to the per-Painter LRU.
    ///
    /// `pub(crate)` per foreign-type discipline.
    pub(crate) fn __p2_3_from_skia_parts_with_cache_key(
        mut paragraph: skia_safe::textlayout::Paragraph,
        text: alloc::string::String,
        cache_key: openapp_paint::PaintCacheKey,
    ) -> Self {
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, &text),
            shape: shaped_slot(paragraph, &text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text,
            cache_key: Some(cache_key),
            synthetic: crate::synthetic_geometry::SyntheticGeometry::none(),
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(false),
        }
    }

    /// Uncached constructor WITH a
    /// [`SyntheticGeometry`](crate::synthetic_geometry::SyntheticGeometry)
    /// table — the styled path's exit
    /// ([`crate::TextLayoutEngine::layout_styled_items`], which threads no
    /// paint-cache key). Styled paragraphs suffer the same rect-enumeration
    /// cascade as single-style ones; without this table every byte-range
    /// query on a text-only styled paragraph containing a multibyte scalar
    /// answered from Skia's broken raw rects (observed: caret/hit-test/
    /// selection all shifted one char rightward after an `é` at ∞ width).
    ///
    /// `pub(crate)` per foreign-type discipline.
    pub(crate) fn __p2_3_from_skia_parts_uncached_with_synthetic(
        mut paragraph: skia_safe::textlayout::Paragraph,
        text: alloc::string::String,
        synthetic: crate::synthetic_geometry::SyntheticGeometry,
    ) -> Self {
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, &text),
            shape: shaped_slot(paragraph, &text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text,
            cache_key: None,
            synthetic,
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(false),
        }
    }

    /// **Multi-script wrap-truncation recovery.** Constructor with an
    /// explicit [`openapp_paint::PaintCacheKey`] AND a
    /// [`SyntheticGeometry`](crate::synthetic_geometry::SyntheticGeometry) table
    /// for any paragraph tail Skia's rect enumeration dropped. Called by
    /// [`crate::TextLayoutEngine::layout_with_paragraph_options`] — the sole
    /// production shape path — after it detects + re-shapes the dropped tail.
    ///
    /// `pub(crate)` per foreign-type discipline.
    pub(crate) fn __p2_3_from_skia_parts_with_synthetic(
        mut paragraph: skia_safe::textlayout::Paragraph,
        text: alloc::string::String,
        cache_key: openapp_paint::PaintCacheKey,
        synthetic: crate::synthetic_geometry::SyntheticGeometry,
    ) -> Self {
        Self {
            object_contexts: Vec::new(),
            extent: core::cell::OnceCell::new(),
            line_boxes: core::cell::OnceCell::new(),
            ink_bounds_cache: core::cell::OnceCell::new(),
            trim_insets_cache: core::cell::OnceCell::new(),
            decoration_lines: core::cell::OnceCell::new(),
            unresolved_codepoints: unresolved_source_codepoints(&mut paragraph, &text),
            shape: shaped_slot(paragraph, &text),
            source_projection: None,
            request_wrap_width: None,
            glyph_paint: Default::default(),
            text,
            cache_key: Some(cache_key),
            synthetic,
            utf16_map: core::cell::OnceCell::new(),
            line_starts: core::cell::OnceCell::new(),
            rows: core::cell::OnceCell::new(),
            trailing_caret: core::cell::OnceCell::new(),
            empty_caret_x: core::cell::Cell::new(None),
            rtl_base: core::cell::Cell::new(false),
        }
    }

    /// Hit-test: byte offset at the given local point, or `None` if
    /// the point lies outside the paragraph's bounds.
    ///
    /// "Outside" means the point is above the first line, below the
    /// last line, to the left of any line's start, or to the right of
    /// any line's end. Inside-the-bounds points always resolve to a
    /// valid byte offset (clamped to the nearest grapheme boundary by
    /// Skia's shaper).
    ///
    /// Native tab-stop owners preserve horizontal edge clamping within each
    /// visual row, including a click beyond the final caret. Other owners
    /// reject a point outside the row's horizontal extent.
    ///
    /// For the always-clamping caller convention (as a document editor's
    /// block hit test expects), use the free function
    /// [`crate::hit_test_paragraph`].
    ///
    /// Backed by Skia-textlayout's `get_glyph_position_at_coordinate`
    /// plus a bounds check; an empty paragraph (no shaped state) returns
    /// `None`.
    /// The point is paragraph-local, not a committed widget/event position.
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Point};
    /// fn wrong_origin(paragraph: &openapp_text::LaidOutParagraph) {
    ///     paragraph.hit_test(Point::<Committed>::new(3.0, 4.0));
    /// }
    /// ```
    pub fn hit_test(&self, local: Point) -> Option<usize> {
        self.hit_test_placed(local).map(|(b, _)| b)
    }

    /// [`Self::hit_test`] with the PLACE the point resolved to: the offset
    /// AND its affinity — on a row, the caret stop
    /// nearest the point among every offset's places (its Downstream place
    /// and, where it is a different place on the same row, its Upstream
    /// one). A click on a glyph at a direction change therefore answers the
    /// offset whose caret stands at the clicked edge. The synthetic table
    /// answers by glyph half, Downstream.
    pub(crate) fn hit_test_placed(&self, local: Point) -> Option<(usize, Affinity)> {
        {
            let native_shape = self.native()?;
            let paragraph: &skia_safe::textlayout::Paragraph = &native_shape;
            // Bounds check: the point must lie within the paragraph's
            // overall vertical extent AND within at least one line's
            // horizontal extent.
            let height = paragraph.height();
            // Multi-script wrap-truncation recovery: when a truncated paragraph's
            // geometry was rebuilt from the PAINT path, the synthetic table owns
            // the WHOLE paragraph (its bands start at the top row). A click
            // resolves against those paint-accurate bands, so a click on the
            // Emoji/Korean line maps to a byte IN that line — not up into the last
            // Japanese wrap row Skia's blind rects would place it on. The
            // below-tail clamp (a click past the last band) returns the document
            // end from `SyntheticGeometry::hit_test`.
            if !self.synthetic.is_empty() && local.y >= self.synthetic.tail_top_or_max() {
                if let Some(b) = self.synthetic.hit_test(local.x, local.y, self.text.len()) {
                    return Some((b, Affinity::Downstream));
                }
            }
            if local.y < 0.0 || local.y > height {
                return None;
            }
            // w5-152: the row whose band holds the point, then the caret
            // position on that row nearest the point.
            // An empty paragraph has no offset to answer.
            if self.text.is_empty() {
                return None;
            }
            let rows = self.rows();
            let row = rows
                .iter()
                .find(|r| local.y >= r.top && local.y <= r.top + r.height)?;
            // A row without ink (an empty line) answers its start along all of it.
            let Some((ink_left, ink_right)) = row.ink else {
                return Some((row.range.start, Affinity::Downstream));
            };
            let left = row.left.min(ink_left);
            let right = (row.left + row.width).max(ink_right);
            // Tab owners historically clamp horizontal clicks to the native
            // row's end stops. In particular an EOF caret remains hittable
            // from its trailing side. Ordinary owners retain bounded hits.
            if !self.has_native_tabs() && (local.x < left || local.x > right) {
                return None;
            }
            Some(self.nearest_placed_on_row(row, local.x))
        }
    }

    /// The caret stop on `row` nearest `x`, placed: the row's char
    /// boundaries from its start to its content
    /// end — its terminating newline excluded; a soft-wrapped row's end is the
    /// next row's start, so it is excluded too. Each boundary enters at its
    /// Downstream place and, where its Upstream place is a DIFFERENT place on
    /// THIS row (a direction change), at that one too — a plain row has no
    /// second candidate. Stops at one x (within [`SAME_STOP`]) go to the one
    /// whose own character the point is on; otherwise a tie keeps the earlier
    /// candidate (Downstream first).
    pub(crate) fn nearest_placed_on_row(&self, row: &Row, x: f32) -> (usize, Affinity) {
        let text = &self.text;
        let hard = text[row.range.clone()].ends_with('\n');
        let last_row = row.range.end == text.len();
        let content_end = if hard {
            row.range.end - 1
        } else {
            row.range.end
        };
        let upto = if hard || last_row {
            content_end
        } else {
            content_end.saturating_sub(1).max(row.range.start)
        };
        let (row_top, row_bottom) = (row.top, row.top + row.height);
        // Two stops can stand at one x: where a run meets its neighbour, the
        // trailing edge of one character is the edge of a character of the
        // other run (`"|ظ` — 5 Upstream and 11 Upstream; `ح|"` — 5 and 11
        // Downstream). The point picks the stop whose OWN character — the one
        // its caret is an edge of — it is on: Downstream the character at `b`
        // (at the text's end the last one: the end caret is its trailing
        // edge, C3), Upstream the character before `b`.
        let owns_x = |b: usize, affinity: Affinity| -> bool {
            let (start, end) = match affinity {
                Affinity::Downstream if b < text.len() => (b, self.next_query_boundary(b)),
                _ => (self.previous_query_boundary(b), b),
            };
            self.char_box(start..end)
                .is_some_and(|c| c.rect.origin.x <= x && x <= c.rect.origin.x + c.rect.size.width)
        };
        let mut best: Option<(f32, usize, Affinity)> = None;
        let mut consider = |d: f32, b: usize, affinity: Affinity| {
            let better = match best {
                None => true,
                Some((bd, _, _)) if d < bd - SAME_STOP => true,
                Some((bd, bb, ba)) if d <= bd + SAME_STOP => !owns_x(bb, ba) && owns_x(b, affinity),
                Some(_) => false,
            };
            if better {
                best = Some((d, b, affinity));
            }
        };
        let mut boundary = Some(row.range.start);
        let stops = core::iter::from_fn(|| {
            let byte = boundary?;
            if byte > upto {
                return None;
            }
            boundary = (byte < text.len()).then(|| self.next_query_boundary(byte));
            Some(byte)
        });
        for b in stops {
            let down = self.caret_rect(BytePos(b));
            let down_mid = down.origin.y + down.size.height * 0.5;
            if !self.has_native_tabs() || (down_mid >= row_top && down_mid <= row_bottom) {
                consider((down.origin.x - x).abs(), b, Affinity::Downstream);
            }
            // The Upstream place, where it is its own (the
            // `upstream_is_its_own_place` rule, its rect computed once).
            let Some(up) = self.upstream_caret_rect(b) else {
                continue;
            };
            let own = (up.origin.x - down.origin.x).abs() > 0.5
                || (up.origin.y - down.origin.y).abs() > 0.5;
            let mid = up.origin.y + up.size.height * 0.5;
            if own && mid >= row_top && mid <= row_bottom {
                consider((up.origin.x - x).abs(), b, Affinity::Upstream);
            }
        }
        best.map_or(
            (row.range.start, Affinity::Downstream),
            |(_, b, affinity)| (b, affinity),
        )
    }

    /// Original source measure request retained at construction. Native layout
    /// may round or widen its own budget; that is not source attribution.
    pub(crate) fn with_wrap_request(mut self, width: f32) -> Self {
        self.request_wrap_width = Some(width);
        self
    }
    pub(crate) fn prepared_wrap_width(&self) -> f32 {
        self.request_wrap_width
            .unwrap_or_else(|| self.native().map_or(0.0, |paragraph| paragraph.max_width()))
    }

    /// Byte length of the text this paragraph was shaped from. The
    /// [`Self::caret_rect`] contract is `byte_offset <= text_byte_len()`; a
    /// caller measuring a caret against a paragraph it did not freshly shape
    /// (e.g. a cached paragraph read between a model mutation / IME composition
    /// update and the next paint) must clamp the byte offset to this so it never
    /// trips the `caret_rect` bounds `debug_assert`.
    pub fn text_byte_len(&self) -> usize {
        self.text.len()
    }

    /// Total laid-out height of the paragraph (all wrapped lines, logical
    /// px). `0.0` for [`Self::new_empty`]. The block-tier stacker
    /// ([`crate::DocLayoutIndex`]) sums this; an empty-but-shaped
    /// paragraph reports one line box's height (Skia keeps a line for
    /// the caret), so empty document paragraphs still occupy a row.
    pub fn height(&self) -> f32 {
        self.extent().map_or(0.0, |extent| extent.height)
    }

    /// Cached UTF-8 byte → UTF-16 unit conversion for [`Self::text`].
    /// Byte-identical to
    /// [`crate::layout_types::utf16_units_for_byte`] on the same text, but
    /// builds a per-paragraph [`crate::layout_types::Utf16ByteMap`] ONCE
    /// (the `text` field is immutable after construction) so a caller that
    /// converts every line's index on every `caret_rect` / `line_range`
    /// call stops re-scanning the whole source text per line.
    #[inline]
    fn units_for_byte(&self, byte: usize) -> usize {
        if let Some(projection) = &self.source_projection {
            let mut byte = byte.min(self.text.len());
            byte = crate::grapheme::floor_char_boundary(&self.text, byte);
            return projection
                .source
                .units_for_source(&self.text, crate::source_projection::SourceByte(byte))
                .expect("validated paragraph source projection")
                .0;
        }
        self.utf16_map
            .get_or_init(|| crate::layout_types::Utf16ByteMap::build(&self.text))
            .units_for_byte(byte)
    }

    /// Cached UTF-16 unit → UTF-8 byte conversion for [`Self::text`].
    /// Byte-identical to
    /// [`crate::layout_types::byte_for_utf16_units`] on the same text.
    #[inline]
    fn byte_for_units(&self, units: usize) -> usize {
        if let Some(projection) = &self.source_projection {
            use crate::source_projection::{NativeUnits, SourcePosition};
            return match projection
                .source
                .source_for_native_units(
                    &self.text,
                    NativeUnits(units.min(projection.source.native_units_len())),
                )
                .expect("validated paragraph native projection")
            {
                SourcePosition::Original(byte) => byte.0,
            };
        }
        self.utf16_map
            .get_or_init(|| crate::layout_types::Utf16ByteMap::build(&self.text))
            .byte_for_units(units)
    }

    /// **The paragraph's visual rows**, built once: the one
    /// partition every row query reads ([`Self::line_range`],
    /// [`Self::line_box`], [`Self::line_box_for_byte`], [`Self::hit_test`]).
    /// Empty for an unshaped paragraph.
    pub(crate) fn rows(&self) -> &[Row] {
        self.rows.get_or_init(|| self.build_rows())
    }

    /// The row whose band holds `y`, else the nearest band (`None` without
    /// rows).
    pub(crate) fn row_at_y(&self, y: f32) -> Option<usize> {
        let rows = self.rows();
        rows.iter()
            .position(|r| y >= r.top && y <= r.top + r.height)
            .or_else(|| {
                (0..rows.len()).min_by(|&a, &b| {
                    let d = |r: &Row| (y - (r.top + r.height * 0.5)).abs();
                    d(&rows[a])
                        .partial_cmp(&d(&rows[b]))
                        .unwrap_or(core::cmp::Ordering::Equal)
                })
            })
    }

    /// The row holding byte `b` (the last row for `b == text.len()`).
    pub(crate) fn row_of_byte(&self, b: usize) -> Option<usize> {
        let rows = self.rows();
        rows.iter()
            .position(|r| r.range.contains(&b))
            .or_else(|| rows.len().checked_sub(1))
    }

    /// Each row's band from Skia's line metrics; each character's row from
    /// its rect (asked in UTF-16 units — the probe of 2026-10-01 found every
    /// character's rect on the row paint draws it on); the byte ranges from
    /// the rows' first characters with ink.
    fn build_rows(&self) -> alloc::boxed::Box<[Row]> {
        self.build_rows_walking(true).0
    }

    /// [`Self::build_rows`] and the number of geometry queries it made.
    ///
    /// `by_row` reads the characters' geometry a row at a time
    /// ([`Self::mark_rows_by_span`]); without it every character is asked
    /// on its own. Both give the same rows. A mapped paragraph always asks
    /// per character, its rows coming from the native row of each.
    fn build_rows_walking(&self, by_row: bool) -> (alloc::boxed::Box<[Row]>, usize) {
        let native_shape = self.native();
        let Some(paragraph) = native_shape.as_deref() else {
            return (alloc::boxed::Box::new([]), 0);
        };
        let text = &self.text;
        let metrics = paragraph.get_line_metrics();
        if metrics.is_empty() {
            // G77: an empty-but-shaped paragraph is one row.
            let row = Row {
                range: 0..text.len(),
                top: 0.0,
                height: paragraph.height().max(0.0),
                left: if self.source_projection.is_some() {
                    self.empty_caret_x.get().unwrap_or(0.0)
                } else {
                    0.0
                },
                width: 0.0,
                ink: None,
            };
            return (alloc::boxed::Box::new([row]), 0);
        }
        let mut rows: alloc::vec::Vec<Row> = metrics
            .iter()
            .map(|lm| Row {
                range: 0..0,
                // R15 (origin/main c54dad1020): a row's band is its line box,
                // `[baseline + descent - height, baseline + descent]`.
                top: row_extent(lm).0,
                height: (row_extent(lm).1 - row_extent(lm).0).max(0.0),
                left: lm.left as f32,
                width: lm.width as f32,
                ink: None,
            })
            .collect();
        // The first / last character with ink on each row.
        let n = rows.len();
        let mut marks = RowMarks {
            first_ink: alloc::vec![None; n],
            first_source: alloc::vec![None; n],
            last_ink: alloc::vec![None; n],
            queries: 0,
        };
        if by_row && self.source_projection.is_none() {
            self.mark_rows_by_span(paragraph, &mut rows, &mut marks);
        } else {
            let mut start = 0;
            while start < text.len() {
                let end = self.next_query_boundary(start);
                self.mark_character(paragraph, start..end, &mut rows, &mut marks);
                start = end;
            }
        }
        let RowMarks {
            first_ink,
            mut first_source,
            last_ink,
            queries,
        } = marks;
        if let Some(projection) = &self.source_projection {
            // Zero-width tabs still own an original source byte. Their native
            // slots carry an explicit row even when no positive-width range
            // rectangle was available in the source walk above.
            let slots = paragraph
                .placeholder_slots()
                .expect("validated original native slots");
            for (ordinal, source, _, _) in projection.source.slots() {
                if let Some(placed) = slots[ordinal.0].geometry {
                    let first = &mut first_source[placed.row];
                    *first = Some(first.map_or(source.0, |byte| byte.min(source.0)));
                }
            }
        }
        // Mapped rows use actual native source ownership, including leading
        // tabs. The unmapped recovery path retains its ink/newline partition.
        let mut starts: alloc::vec::Vec<usize> = alloc::vec![0; n];
        if n > 0 {
            starts[0] = 0;
        }
        for i in 1..n {
            let start = if self.source_projection.is_some() {
                first_source[i].unwrap_or_else(|| {
                    // Skia's extra empty row starts at the break cluster.
                    // Source ownership instead starts after the preceding
                    // native row's complete hard break (including CRLF).
                    let previous = &metrics[i - 1];
                    self.byte_for_units(if previous.hard_break {
                        previous.end_including_newline
                    } else {
                        metrics[i].start_index
                    })
                })
            } else {
                match first_ink[i] {
                    Some(fi) => {
                        let before = (0..i).rev().find_map(|j| last_ink[j]).unwrap_or(0);
                        match text[..fi]
                            .char_indices()
                            .rfind(|(_, ch)| crate::is_hard_break(*ch))
                        {
                            Some((byte, ch)) if byte >= before => byte + ch.len_utf8(),
                            _ => fi,
                        }
                    }
                    None => text[starts[i - 1]..]
                        .char_indices()
                        .find(|(_, ch)| crate::is_hard_break(*ch))
                        .map_or(text.len(), |(byte, ch)| {
                            starts[i - 1] + byte + ch.len_utf8()
                        }),
                }
            };
            starts[i] = start.max(starts[i - 1]);
        }
        for i in 0..n {
            let end = if i + 1 < n { starts[i + 1] } else { text.len() };
            rows[i].range = starts[i]..end.max(starts[i]);
        }
        (rows.into_boxed_slice(), queries)
    }

    /// One character's part in the row partition: the row its first box
    /// with a width stands on, the row's first and last inked character, and
    /// the row's horizontal reach.
    fn mark_character(
        &self,
        paragraph: &skia_safe::textlayout::Paragraph,
        range: core::ops::Range<usize>,
        rows: &mut [Row],
        marks: &mut RowMarks,
    ) {
        use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
        let text = &self.text;
        let (b, e) = (range.start, range.end);
        let cluster = &text[b..e];
        // A source grapheme ending in LF has no painted glyph (CRLF is one
        // grapheme). No hidden prefix participates in this source walk.
        if cluster.ends_with('\n') {
            return;
        }
        marks.queries += 1;
        let rects = self.projected_range_rects(
            paragraph,
            self.units_for_byte(b)..self.units_for_byte(e),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        let Some(first) = rects.iter().find(|r| r.rect.right > r.rect.left) else {
            return;
        };
        let row = if let Some(projection) = &self.source_projection {
            let byte = projection
                .source
                .native_byte_for_source(text, crate::source_projection::SourceByte(b))
                .expect("validated original character boundary");
            paragraph
                .get_line_number_at(byte.0)
                .expect("validated original native row")
        } else {
            row_of_box(first, rows)
        };
        marks.first_source[row].get_or_insert(b);
        // A space has a box (its advance) but no ink: it extends the row's
        // reach without deciding where the row starts.
        if !cluster.chars().all(char::is_whitespace) {
            marks.first_ink[row].get_or_insert(b);
            marks.last_ink[row] = Some(b);
        }
        for r in rects.iter().filter(|r| r.rect.right > r.rect.left) {
            let ink = rows[row].ink.get_or_insert((r.rect.left, r.rect.right));
            ink.0 = ink.0.min(r.rect.left);
            ink.1 = ink.1.max(r.rect.right);
        }
    }

    /// [`Self::mark_character`] for every character of an unmapped
    /// paragraph, asking for a whole row's geometry at once.
    ///
    /// Asking per character costs one query a character, and each query
    /// walks every line of the paragraph. Here the text between two hard
    /// newlines is cut where the line metrics say the rows start, and each
    /// piece is one query ([`Self::mark_span`]). The metrics only suggest
    /// the cuts: a piece is taken whole only when its boxes all stand on one
    /// row, so a wrong suggestion costs queries, never a wrong row.
    fn mark_rows_by_span(
        &self,
        paragraph: &skia_safe::textlayout::Paragraph,
        rows: &mut [Row],
        marks: &mut RowMarks,
    ) {
        let cuts = self.line_starts();
        let mut cut = 0;
        let mut start = 0;
        for piece in self.text.split_inclusive('\n') {
            let next = start + piece.len();
            // The newline itself has no painted glyph.
            let end = next - usize::from(piece.ends_with('\n'));
            let mut from = start;
            while cut < cuts.len() && cuts[cut] < end {
                if cuts[cut] > from {
                    self.mark_span(paragraph, from..cuts[cut], rows, marks);
                    from = cuts[cut];
                }
                cut += 1;
            }
            self.mark_span(paragraph, from..end, rows, marks);
            start = next;
        }
    }

    /// [`Self::mark_character`] for every character of `range` (no newline
    /// inside, unmapped paragraph), in one query when they share a row.
    ///
    /// The range's boxes are those of its characters, joined per line. When
    /// every box with a width stands on one row, and so do the range's first
    /// and last inked character asked on their own, the range is that row's:
    /// the two characters are its ends and the boxes its reach. Anything
    /// else (boxes on two rows, no box with a width) halves the range, down
    /// to single characters, which [`Self::mark_character`] answers.
    fn mark_span(
        &self,
        paragraph: &skia_safe::textlayout::Paragraph,
        range: core::ops::Range<usize>,
        rows: &mut [Row],
        marks: &mut RowMarks,
    ) {
        use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
        let text = &self.text;
        let (a, e) = (range.start, range.end);
        if a >= e {
            return;
        }
        // A few characters cost less asked one by one than as a range with
        // its two end characters.
        if text[a..e].chars().nth(3).is_none() {
            let mut start = a;
            while start < e {
                let end = self.next_query_boundary(start);
                self.mark_character(paragraph, start..end, rows, marks);
                start = end;
            }
            return;
        }
        marks.queries += 1;
        let rects = self.projected_range_rects(
            paragraph,
            self.units_for_byte(a)..self.units_for_byte(e),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        let mut wide = rects.iter().filter(|r| r.rect.right > r.rect.left);
        let row = wide.next().map(|first| row_of_box(first, rows));
        let row = row.filter(|&row| wide.all(|r| row_of_box(r, rows) == row));
        // The row of one character asked on its own, `None` without a box
        // that has a width.
        let mut own_row = |(at, ch): (usize, char)| -> Option<(usize, usize)> {
            marks.queries += 1;
            let rects = self.projected_range_rects(
                paragraph,
                self.units_for_byte(a + at)..self.units_for_byte(a + at + ch.len_utf8()),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            let first = rects.iter().find(|r| r.rect.right > r.rect.left)?;
            Some((a + at, row_of_box(first, rows)))
        };
        let ends = row.and_then(|row| {
            let inked = || {
                text[a..e]
                    .char_indices()
                    .filter(|(_, ch)| !ch.is_whitespace())
            };
            let first = inked().find_map(&mut own_row);
            let last = inked().rev().find_map(&mut own_row);
            let agrees = |end: Option<(usize, usize)>| end.is_none_or(|(_, own)| own == row);
            (agrees(first) && agrees(last)).then_some((row, first, last))
        });
        let Some((row, first, last)) = ends else {
            let mut middle = a + (e - a) / 2;
            while !text.is_char_boundary(middle) {
                middle -= 1;
            }
            if middle <= a {
                middle = self.next_query_boundary(a);
            }
            self.mark_span(paragraph, a..middle, rows, marks);
            self.mark_span(paragraph, middle..e, rows, marks);
            return;
        };
        if let Some((first, _)) = first {
            marks.first_ink[row].get_or_insert(first);
        }
        if let Some((last, _)) = last {
            marks.last_ink[row] = Some(last);
        }
        for r in rects.iter().filter(|r| r.rect.right > r.rect.left) {
            let ink = rows[row].ink.get_or_insert((r.rect.left, r.rect.right));
            ink.0 = ink.0.min(r.rect.left);
            ink.1 = ink.1.max(r.rect.right);
        }
    }

    /// Cached sorted byte offsets of every VISUAL line start `k >= 1`.
    ///
    /// Built ONCE from Skia's `get_line_metrics()` (an O(lines) Vec build +
    /// scan) and reused for every subsequent caret query, so the
    /// leading-edge line-start test costs O(log lines) per call instead of a
    /// fresh O(lines) metric scan. Each `LineMetrics::start_index` is converted
    /// UTF-16-unit → byte and snapped to a char boundary, the same
    /// normalization [`Self::line_range`] / the affinity fix apply. Line 0
    /// (byte 0) is excluded: it is never a leading-edge-affinity line start.
    fn line_starts(&self) -> &[usize] {
        self.line_starts.get_or_init(|| {
            let native_shape = self.native();
            let Some(paragraph) = native_shape.as_deref() else {
                return alloc::boxed::Box::new([]);
            };
            let text_len = self.text.len();
            let mut starts: alloc::vec::Vec<usize> = alloc::vec::Vec::new();
            for lm in paragraph.get_line_metrics() {
                if lm.line_number == 0 {
                    continue;
                }
                // UNIT FIX (mirrors the affinity fix): LineMetrics indices are
                // UTF-16 units — convert to bytes (a char boundary by
                // construction; the snap is inert belt-and-braces).
                let raw = self.byte_for_units(lm.start_index).min(text_len);
                let snapped = if self.text.is_char_boundary(raw) {
                    raw
                } else {
                    previous_byte_boundary(&self.text, raw)
                };
                starts.push(snapped);
            }
            starts.into_boxed_slice()
        })
    }

    /// Is `byte` the start of a VISUAL line `k >= 1`? — the leading-edge
    /// affinity predicate, answered by binary-searching the cached
    /// [`Self::line_starts`] prefix table in O(log lines). Replaces the
    /// pre-fix `get_line_metrics().iter().any(..)` O(lines) scan run on every
    /// caret query. Each probe bumps the __test-support line-visit counter so the
    /// O(log lines) cost is pinned without wall-clock timing.
    fn is_visual_line_start(&self, byte: usize) -> bool {
        let starts = self.line_starts();
        // Hand-rolled binary search so each probe is counted (an AP#18 revert to
        // a linear scan bumps the counter to O(lines) and re-REDs the counter
        // arm). `starts` is non-decreasing, so this finds a match iff present.
        let mut lo = 0usize;
        let mut hi = starts.len();
        while lo < hi {
            note_caret_line_visit();
            let mid = lo + (hi - lo) / 2;
            match starts[mid].cmp(&byte) {
                core::cmp::Ordering::Equal => return true,
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
            }
        }
        false
    }

    /// The end-of-document caret rect (`byte_offset == text.len()`), served from
    /// the O(1) [`Self::trailing_caret`] cache.
    ///
    /// The value is computed ONCE, and the computation is the pre-cache one
    /// verbatim so the resolved geometry is unchanged:
    ///
    /// * `'\n'`-terminated document — Skia grows an EMPTY trailing visual line;
    ///   the caret belongs on it at its LEFT edge (`lm.left`), matching
    ///   `hit_test_paragraph`'s line-metric mapping so a click on the empty
    ///   trailing line round-trips to `text_len`.
    /// * otherwise — the RIGHT edge of the last grapheme's
    ///   `get_rects_for_range` box. That right edge INCLUDES the advance of any
    ///   trailing whitespace on the last line (`LineMetrics::width` does NOT —
    ///   it stops at the last non-whitespace glyph), so the caret sits past the
    ///   line's trailing spaces, preserving the paint↔hit-test round-trip.
    ///
    /// The range query walks every visual line, so it is done once and cached;
    /// callers reaching this on an empty or synthetic-covered paragraph are
    /// filtered out earlier in [`Self::caret_rect`], so this is only invoked for
    /// `text_len > 0` with real Skia geometry.
    fn trailing_caret_rect(&self) -> Rect {
        *self.trailing_caret.get_or_init(|| {
            use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
            let native_shape = self.native();
            let Some(paragraph) = native_shape.as_deref() else {
                return Rect::default();
            };
            let text_len = self.text.len();

            // '\n'-terminated: synthesise from the LAST line metric — its `left`
            // x (the empty trailing line starts at the line's left edge) +
            // baseline±ascent/descent — matching `hit_test_paragraph`'s
            // line-metric mapping. Skia's box for the final '\n' sits at the END
            // of the line the newline TERMINATES, a full line UP from where a
            // click on the empty trailing line maps.
            if self.text.as_bytes().last() == Some(&b'\n') {
                if let Some(lm) = paragraph.get_line_metrics().last() {
                    let (top, bottom) = row_extent(lm);
                    let x = self.metric_row_edge(lm, false);
                    return Rect::new(x, top, 0.0, (bottom - top).max(0.0));
                }
                // No line metrics (non-skia / degenerate build): fall through to
                // the grapheme-box synthesis, which itself falls back to
                // `Rect::default()`.
            }

            // The TRAILING edge of the last grapheme's box by its direction
            // (card `w5-141`: the LEFT edge after a right-to-left character) —
            // it INCLUDES trailing whitespace advance (unlike
            // `LineMetrics::width`).
            let last_start = self.previous_query_boundary(text_len);
            let boxes = self.projected_range_rects(
                paragraph,
                self.units_for_byte(last_start)..self.units_for_byte(text_len),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            if let Some(tb) = boxes.last() {
                let r = tb.rect;
                return Rect::new(box_trailing_x(tb), r.top, 0.0, (r.bottom - r.top).max(0.0));
            }

            // DEAD-DEFENSIVE: on skia-safe 0.97 + a real FontMgr,
            // `get_rects_for_range` over the last grapheme always returns a box.
            // Keep the method total against a future Skia build that does not.
            if let Some(lm) = paragraph.get_line_metrics().last() {
                let (top, bottom) = row_extent(lm);
                let x = self.metric_row_edge(lm, true);
                return Rect::new(x, top, 0.0, (bottom - top).max(0.0));
            }
            Rect::default()
        })
    }

    /// **Test-support only.** Read and reset the number of line-start
    /// table entries the caret line-start lookups probed since the last call.
    ///
    /// The perf witness resets (one call), issues a `caret_rect` at a mid-text
    /// visual-line-start byte, then reads this: the binary-searched prefix table
    /// probes O(log lines), where the pre-fix linear scan probed O(lines). This
    /// pins the fix deterministically, independent of wall-clock timing.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn take_caret_lines_visited() -> usize {
        CARET_LINES_VISITED.with(|c| c.replace(0))
    }

    /// Record the base direction this paragraph was
    /// shaped with (the engine entries resolve it before they build).
    pub(crate) fn set_rtl_base(&self, rtl: bool) {
        self.rtl_base.set(rtl);
    }

    /// **The base direction this paragraph was shaped
    /// with** (`true` = right-to-left): the base its characters' UAX #9 levels
    /// resolve under, so `bidi_runs(text, is_rtl_base())` carves exactly the
    /// direction runs the paint shows. `false` for a paragraph no entry
    /// resolved (empty / unshaped).
    pub fn is_rtl_base(&self) -> bool {
        self.rtl_base.get()
    }

    /// Record where an EMPTY paragraph's caret stands: the start
    /// of its line for `rtl` base and `align` at a layout `width` (0 at an
    /// infinite width, where no line has a far edge).
    pub(crate) fn set_empty_line_start(
        &self,
        rtl: bool,
        align: crate::style::TextAlign,
        width: f32,
    ) {
        if let Some(native) = self.native()
            && let Some(line) = native.get_line_metrics_at(0)
        {
            self.empty_caret_x.set(Some(line.left as f32));
            return;
        }
        let w = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        // The start edge is the right one in a right-to-left paragraph; a
        // single empty line justifies to its start.
        let start = if rtl { w } else { 0.0 };
        let x = openapp_style::__private::TextAlignTable {
            start,
            center: w / 2.0,
            end: if rtl { 0.0 } else { w },
            justify: start,
        }
        .pick(align);
        self.empty_caret_x.set(Some(x));
    }

    /// **Test-support only.** Read and reset the number of times a
    /// right-to-left paragraph laid out at infinite width — by the stock-label
    /// fast path ([`Self::from_simple_string`] and its weighted / family twins)
    /// or by an engine entry — was laid out a SECOND time at its own width since
    /// the last call.
    ///
    /// The work witness pins WHAT is done, not how long it takes: such a
    /// paragraph is laid out once at infinite width (to measure it) and once at
    /// its own width (Skia positions no glyph of a right-to-left line inside an
    /// infinite width); a left-to-right paragraph, or one at a finite width, is
    /// laid out once.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn take_right_to_left_relayouts_for_test() -> usize {
        RIGHT_TO_LEFT_RELAYOUTS.with(|c| c.replace(0))
    }

    /// Caret rect for the given byte offset, in local coordinates.
    ///
    /// `byte_offset` SHOULD be a valid grapheme boundary AND
    /// `0 <= byte_offset <= text.len()`. The "after-last-character"
    /// position (`byte_offset == text.len()`) returns the rect just
    /// past the last glyph (at the end of the last line). Out-of-
    /// bounds offsets debug-assert and return `Rect::default()` in
    /// release — this is a contract violation, not a recoverable
    /// error.
    ///
    /// The returned rect is caret-shaped: a thin vertical bar from
    /// the line's top to its bottom at the glyph's leading edge, with
    /// zero width. Consumers fill it as a 1- or 2-px caret as they
    /// wish.
    ///
    /// Backed by Skia-textlayout's `get_rects_for_range(offset..offset+1, ...)`
    /// plus an after-last-character synthesis (Skia returns an empty
    /// rect set for `len..len+1`, so we synthesise from the last
    /// grapheme's trailing edge or — for empty paragraphs — from
    /// `(0, 0, 0, paragraph.height)`).
    /// Caret metrics retain the paragraph-local coordinate space.
    /// ```compile_fail
    /// use openapp_geo::space::{Window, Rect};
    /// fn wrong_space(paragraph: &openapp_text::LaidOutParagraph) -> Rect<Window> {
    ///     paragraph.caret_rect(openapp_text::BytePos(0))
    /// }
    /// ```
    pub fn caret_rect(&self, byte_offset: BytePos) -> Rect {
        // Phase 3.1 D2: the public surface is `BytePos`; the body
        // unwraps to the inner `usize` for Skia FFI byte-range
        // arithmetic. The `text.len()` comparison is on plain
        // `String` (not `TextModel::len`) so it stays `usize`.
        let byte_offset = byte_offset.0;
        // Bounds check: contract is `byte_offset <= text.len()`.
        let text_len = self.text.len();
        if byte_offset > text_len {
            debug_assert!(
                false,
                "LaidOutParagraph::caret_rect: byte_offset {} > text.len() {}",
                byte_offset, text_len
            );
            return Rect::default();
        }
        // Defensive totality (Card E): snap a MID-CODEPOINT offset DOWN to
        // its char boundary so `caret_rect` is a TOTAL function of any byte
        // in `[0, text_len]`. Callers SHOULD pass grapheme/char boundaries
        // (contract above), but a mid-scalar offset must not resolve a bogus
        // UTF-16 unit index: `utf16_units_for_byte` floors to the START char
        // even when the byte sits INSIDE that multibyte scalar, over-shooting
        // past it — the naive box then comes back empty and the recovery path
        // paints the caret at the glyph's TRAILING edge (or a scanned
        // neighbour) instead of its leading edge. Snapping first makes a
        // mid-codepoint offset resolve IDENTICALLY to its char boundary.
        // `previous_byte_boundary`'s precondition (`0 < idx <= len`) holds:
        // byte 0 is always a boundary, so a mid-codepoint offset is `> 0`.
        let byte_offset = if self.text.is_char_boundary(byte_offset) {
            byte_offset
        } else {
            previous_byte_boundary(&self.text, byte_offset)
        };

        let byte_offset = self.source_caret_boundary(byte_offset);

        // R15: the glyph box below is the font's full ascent..descent, which a
        // 1.2 em line box no longer contains; frame the caret to its row.
        let glyph_box = (|| -> Rect {
            use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
            let native_shape = self.native();
            let Some(paragraph) = native_shape.as_deref() else {
                return Rect::default();
            };

            // Empty paragraph: zero-width caret with line height derived from
            // the paragraph's overall height (one line of `font_size`-derived
            // height), at the START of its (empty) line — where the engine
            // aligned it (`empty_caret_x`; 0 when no engine set it). w5-105a:
            // an empty editor's caret starts where its paragraph starts.
            if text_len == 0 {
                let height = paragraph.height();
                return Rect::new(self.empty_caret_x.get().unwrap_or(0.0), 0.0, 0.0, height);
            }

            // Multi-script wrap-truncation recovery: a byte in the dropped tail
            // (including the doc-end caret when the last line was dropped) has no
            // Skia geometry — read its re-shaped synthetic caret box, which sits
            // on the byte's own distinct synthetic band.
            if self.synthetic.covers(byte_offset) {
                if let Some((x, top, height)) = self.synthetic.caret_box(byte_offset) {
                    return Rect::new(x, top, 0.0, height.max(0.0));
                }
            }

            // After-last-character (end-of-document) caret. The geometry is a
            // per-paragraph CONSTANT (text + layout are immutable), so it is
            // computed once and served from the O(1) `trailing_caret` cache
            // rather than re-derived per call — see `trailing_caret_rect` for
            // the exact box (the last line's LEFT edge for a '\n'-terminated
            // document, else the last grapheme's `get_rects_for_range` RIGHT
            // edge, which INCLUDES any trailing-whitespace advance that
            // `LineMetrics::width` omits).
            //
            // The pre-fix path re-ran that range query on EVERY caret query,
            // and `get_rects_for_range` walks every visual line to intersect
            // the requested unit range, so on a pasted-log single paragraph
            // each caret blink / arrow / click re-scanned all lines — O(lines).
            // Caching the constant collapses it to O(1) (A4-17).
            if byte_offset == text_len {
                return self.trailing_caret_rect();
            }

            // Affinity fix — leading edge of a visual line that begins a NEW
            // logical line after a soft-wrapped predecessor.
            //
            // When `byte_offset` is the FIRST byte of such a visual row (e.g. the
            // SEED's Japanese `日` at byte 129, which starts the Japanese logical
            // line right after the Chinese line wrapped), Skia's per-code-unit
            // box `get_rects_for_range(offset..offset+1)` resolves with UPSTREAM
            // affinity: it returns a box at the TRAILING edge of the PREVIOUS
            // visual row (observed `(378.94, 34.98)` — the Chinese row's right
            // end) instead of the leading edge of the byte's OWN row
            // (`(0.0, 55.0)`). The caret then paints a full line UP from where a
            // click on that row maps (`hit_test_paragraph` correctly returns byte
            // 129 for a click at the Japanese row's left), breaking
            // paint<->click coherence.
            //
            // Skia's MULTI-unit range box for the same leading glyph
            // (`offset..next_boundary`) DOES surface the correct row box — as the
            // entry with the smallest `left` (the row's leading edge). So when
            // `byte_offset` is a visual-line start (line k>=1) and the naive
            // per-unit box lands above (smaller top than) that leading-edge box,
            // synthesise the caret at the leading edge instead. The guard keeps
            // the single-line / non-wrapped common path on the naive fast route.
            if byte_offset > 0 {
                // Is `byte_offset` a visual-line start (line k>=1)? Binary-search
                // the cached, snapped [`Self::line_starts`] prefix table in
                // O(log lines) (A4-17) instead of the pre-fix
                // `get_line_metrics().iter().any(..)` O(lines) scan (which also
                // rebuilt the whole `get_line_metrics()` Vec) on every caret
                // query. The table applies the SAME char-boundary snap the old
                // scan did: Skia's raw `start_index` for a wrapped continuation
                // row can be mid-scalar (e.g. line 3 reports raw start 131
                // interior to `日` whose true boundary is 129), so a raw match
                // would miss the leading byte — the table stores the snapped
                // starts, so the lookup agrees with `line_range`.
                if self.is_visual_line_start(byte_offset) {
                    // Leading glyph occupies `byte_offset..next`.
                    let next = self.next_query_boundary(byte_offset);
                    let lead_boxes = self.projected_range_rects(
                        paragraph,
                        self.units_for_byte(byte_offset)..self.units_for_byte(next),
                        RectHeightStyle::Tight,
                        RectWidthStyle::Tight,
                    );
                    // The row's leading edge = the box on the row's LEADING
                    // side: the smallest left in a left-to-right run, the
                    // largest right in a right-to-left one (card `w5-141`).
                    if let Some(tb) = leading_box(&lead_boxes) {
                        let r = tb.rect;
                        return Rect::new(
                            box_leading_x(tb),
                            r.top,
                            0.0,
                            (r.bottom - r.top).max(0.0),
                        );
                    }
                }
            }

            // Normal case: forward to Skia — ONE code unit after the
            // byte's UTF-16 unit index (the FFI counts units, not bytes).
            let unit = self.units_for_byte(byte_offset);
            let end = if self.source_projection.is_some() {
                self.units_for_byte(self.next_query_boundary(byte_offset))
            } else {
                unit + 1
            };
            let boxes = self.projected_range_rects(
                paragraph,
                unit..end,
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            if let Some(tb) = boxes.first() {
                let r = tb.rect;
                // The leading edge by the box's direction (card `w5-141`).
                return Rect::new(box_leading_x(tb), r.top, 0.0, (r.bottom - r.top).max(0.0));
            }
            // No box from Skia for the SINGLE code-unit range `[byte, byte+1)`.
            // This is NOT rare for wrapped CJK: Skia declines to emit a tight box
            // for some interior bytes of a soft-wrapped run (observed for the SEED
            // at width 409/450 — the Japanese `本` at byte 132, and bytes 181/184
            // of the last Japanese wrap row: `get_rects_for_range(byte..byte+1)`
            // came back EMPTY). The pre-fix `Rect::default()` here collapsed the
            // caret to `(x=0, y=0)` — the top-left corner, a FULL page up from the
            // glyph's real row. Because the widget paint site takes the caret X
            // from this rect, that byte's caret jumped to the left margin AND (via
            // the y=0) confused the SSOT: the user's "caret is on a different line
            // than the glyph" bug.
            //
            // Recover the true caret geometry from the GRAPHEME box (a wider range
            // Skia DOES emit) and, failing that, by scanning to the nearest
            // boundary that yields a box. Never return the degenerate `(0, 0)`.
            if let Some(r) = self.recover_caret_box(paragraph, byte_offset) {
                return r;
            }
            // Truly unshaped byte (no fallback font covered the scalar — e.g.
            // Korean/Emoji on a host without a CJK/emoji face): no glyph exists to
            // frame. Keep the total-function contract with `Rect::default()`.
            Rect::default()
        })();
        self.native_tab_caret_band(byte_offset, glyph_box)
    }

    /// **The caret rect at `byte_offset` standing at `affinity`**.
    /// [`Affinity::Downstream`] is [`Self::caret_rect`] (the
    /// leading edge of the character at the offset, C1; at the end the
    /// trailing edge of the last character, C3). [`Affinity::Upstream`] is the
    /// trailing edge of the character BEFORE the offset, by its direction, on
    /// that character's row — at a soft wrap the end of the row above, at a
    /// direction boundary the end of the run before. Where the offset has no
    /// such second place (its start, its end, after a newline) the two are
    /// one: Upstream answers the Downstream rect.
    pub fn caret_rect_at(&self, byte_offset: BytePos, affinity: Affinity) -> Rect {
        match affinity {
            Affinity::Downstream => self.caret_rect(byte_offset),
            Affinity::Upstream => self
                .upstream_caret_rect(byte_offset.0)
                .unwrap_or_else(|| self.caret_rect(byte_offset)),
        }
    }

    /// The affinity `affinity` NORMALISED at `byte_offset`:
    /// [`Affinity::Upstream`] only where it names a different place than
    /// [`Affinity::Downstream`] (a direction boundary, a soft wrap); else
    /// `Downstream`. An editor stores what this answers.
    pub fn placed_affinity(&self, byte_offset: BytePos, affinity: Affinity) -> Affinity {
        match affinity {
            Affinity::Upstream if self.upstream_is_its_own_place(byte_offset.0) => {
                Affinity::Upstream
            }
            _ => Affinity::Downstream,
        }
    }

    /// The visual line box of the caret at `byte_offset` standing at
    /// `affinity`: an Upstream caret at a soft wrap stands
    /// on the row ABOVE, so its line box is that row's. See
    /// [`Self::line_box_for_byte`].
    #[doc(hidden)]
    pub fn line_box_for_byte_at(
        &self,
        byte_offset: BytePos,
        affinity: Affinity,
    ) -> Option<(f32, f32)> {
        let b = byte_offset.0.min(self.text.len());
        if affinity == Affinity::Upstream && self.upstream_is_its_own_place(b) {
            return self.line_box_for_byte(BytePos(self.previous_query_boundary(b)));
        }
        self.line_box_for_byte(byte_offset)
    }

    /// Whether `b`'s Upstream place differs from its Downstream place by more
    /// than half a pixel on either axis.
    fn upstream_is_its_own_place(&self, b: usize) -> bool {
        let Some(up) = self.upstream_caret_rect(b) else {
            return false;
        };
        let down = self.caret_rect(BytePos(b));
        (up.origin.x - down.origin.x).abs() > 0.5 || (up.origin.y - down.origin.y).abs() > 0.5
    }

    /// The trailing edge of the character before `b` on its own row, or
    /// `None` where `b` has no second place: `b == 0`, `b == len` (the end
    /// caret IS that edge, C3), right after a newline, an unshaped paragraph.
    fn upstream_caret_rect(&self, b: usize) -> Option<Rect> {
        use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
        let text_len = self.text.len();
        if b == 0 || b >= text_len {
            return None;
        }
        let b = if self.text.is_char_boundary(b) {
            b
        } else {
            previous_byte_boundary(&self.text, b)
        };
        let b = self.source_caret_boundary(b);
        if b == 0 {
            return None;
        }
        let prev = self.previous_query_boundary(b);
        if self.text[prev..b].ends_with('\n') {
            return None;
        }
        if self.synthetic.covers(prev) {
            let (x, top, height) = self.synthetic.trailing_box_before(b)?;
            return Some(self.native_tab_caret_band(prev, Rect::new(x, top, 0.0, height.max(0.0))));
        }
        let native_shape = self.native()?;
        let paragraph: &skia_safe::textlayout::Paragraph = &native_shape;
        let boxes = self.projected_range_rects(
            paragraph,
            self.units_for_byte(prev)..self.units_for_byte(b),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        let tb = boxes.last()?;
        let r = tb.rect;
        Some(self.native_tab_caret_band(
            prev,
            Rect::new(box_trailing_x(tb), r.top, 0.0, (r.bottom - r.top).max(0.0)),
        ))
    }

    /// Recover a caret box for a byte whose single-code-unit
    /// `get_rects_for_range([byte, byte+1))` came back EMPTY, WITHOUT collapsing
    /// to the degenerate `(0, 0)` corner.
    ///
    /// Strategy (coordinate-mapping only — never byte-range containment):
    /// 1. The GRAPHEME range `[byte, next_boundary)` — Skia emits a box for the
    ///    wider range even when it declines the single unit. Its LEADING edge is
    ///    the box with the smallest `left` (mirrors [`Self::caret_rect`]'s
    ///    line-start affinity fix): that box's `(left, top, bottom)` is the
    ///    caret's true position on the glyph's real row.
    /// 2. If the grapheme range is also empty, scan FORWARD then BACKWARD to the
    ///    nearest char boundary whose single-unit box is non-empty, and place the
    ///    caret at that neighbour's leading (forward) / trailing (backward) edge —
    ///    still on the correct row.
    ///
    /// Returns `None` only when NO byte in the paragraph yields a box (fully
    /// unshaped text), leaving the caller to keep `Rect::default()`.
    fn recover_caret_box(
        &self,
        paragraph: &skia_safe::textlayout::Paragraph,
        byte_offset: usize,
    ) -> Option<Rect> {
        use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
        let text_len = self.text.len();
        // Smallest-left box of a range (leading edge = the byte's own row).
        let leading_of = |start: usize, end: usize| -> Option<Rect> {
            if start >= end || start >= text_len {
                return None;
            }
            let boxes = self.projected_range_rects(
                paragraph,
                self.units_for_byte(start)..self.units_for_byte(end.min(text_len)),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            leading_box(&boxes).map(|tb| {
                let r = tb.rect;
                Rect::new(box_leading_x(tb), r.top, 0.0, (r.bottom - r.top).max(0.0))
            })
        };
        // 1. The grapheme range starting AT this byte.
        let next = self.next_query_boundary(byte_offset);
        if let Some(r) = leading_of(byte_offset, next) {
            return Some(r);
        }
        // 2a. Scan FORWARD to the next boundary with a box; caret = its leading
        //     edge (the position just before that glyph, still the right row).
        let mut fwd = next;
        while fwd < text_len {
            let end = self.next_query_boundary(fwd);
            if let Some(r) = leading_of(fwd, end) {
                return Some(r);
            }
            fwd = end;
        }
        // 2b. Scan BACKWARD to the previous boundary with a box; caret = its
        //     TRAILING edge (the position just after that glyph).
        let mut back = self.previous_query_boundary(byte_offset.min(text_len));
        loop {
            let end = self.next_query_boundary(back);
            let boxes = self.projected_range_rects(
                paragraph,
                self.units_for_byte(back)..self.units_for_byte(end.min(text_len)),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            if let Some(tb) = boxes.last() {
                let r = tb.rect;
                return Some(Rect::new(
                    box_trailing_x(tb),
                    r.top,
                    0.0,
                    (r.bottom - r.top).max(0.0),
                ));
            }
            if back == 0 {
                break;
            }
            back = self.previous_query_boundary(back);
        }
        None
    }

    /// The band `(top, bottom)` of the row whose band holds `y`, else the
    /// nearest row's — read from the row partition ([`Self::row_at_y`]).
    ///
    /// A row's band is its line box, which is kept as a number per line, so
    /// this does not build the row partition (one geometry query per
    /// character) just to place a caret.
    fn row_containing_y(&self, y: f32) -> Option<(f32, f32)> {
        let boxes = self.native_line_boxes();
        if boxes.is_empty() {
            // An empty-but-shaped paragraph is one row without a line box.
            let row = &self.rows()[self.row_at_y(y)?];
            return Some((row.top, row.top + row.height));
        }
        let (top, height) = boxes
            .iter()
            .copied()
            .find(|&(top, height)| y >= top && y <= top + height)
            .or_else(|| {
                boxes.iter().copied().min_by(|a, b| {
                    let d = |(top, height): &(f32, f32)| (y - (top + height * 0.5)).abs();
                    d(a).partial_cmp(&d(b))
                        .unwrap_or(core::cmp::Ordering::Equal)
                })
            })?;
        Some((top, top + height))
    }

    /// [`Self::row_containing_y`] answered from the row partition: what the
    /// line-box answer must equal (tests only).
    #[cfg(test)]
    fn row_containing_y_from_rows(&self, y: f32) -> Option<(f32, f32)> {
        let row = &self.rows()[self.row_at_y(y)?];
        Some((row.top, row.top + row.height))
    }

    /// Clamp a caret rect from Skia's tight glyph box to its own row (owner
    /// ruling R15). The tight box spans the FONT's ascent..descent, which a
    /// normalised 1.2 em line box can be shorter than (Noto Sans is 1.36 em), so
    /// the raw box overhangs into the neighbouring rows. Half-leading centres
    /// the glyphs in the line box, so the box's vertical centre always lies in
    /// its own row: the row is picked by that centre and the rect is cut to its
    /// band. The degenerate `Rect::default()` (an unshaped byte) passes through.
    fn clamp_to_row(&self, r: Rect) -> Rect {
        if r == Rect::default() {
            return r;
        }
        let centre = r.origin.y + r.size.height * 0.5;
        match self.row_containing_y(centre) {
            Some((top, bottom)) => {
                let y0 = r.origin.y.max(top);
                let y1 = (r.origin.y + r.size.height).min(bottom).max(y0);
                Rect::new(r.origin.x, y0, r.size.width, y1 - y0)
            }
            None => r,
        }
    }

    /// The visual LINE BOX (`top`, `height`) of the visual line that contains
    /// `byte_offset`, in paragraph-local coordinates.
    ///
    /// `top` is the line's top edge (`baseline - ascent`) and `height` is the
    /// line's ADVANCE (`descent + ascent`, i.e. the row-to-row spacing) — a
    /// value that is CONSTANT across every glyph on the line, unlike
    /// [`Self::caret_rect`]'s per-glyph tight box (whose height varies with the
    /// specific character under the caret). A caret painted from this box frames
    /// its own line snugly instead of hanging into the neighbouring line's band.
    ///
    /// Returns `None` for an empty / unshaped paragraph, or when no line covers
    /// the byte (caller should fall back to a font-size-derived height). The
    /// after-last-character offset (`byte_offset == text.len()`) resolves to the
    /// LAST line's box (matching [`Self::caret_rect`]'s trailing-caret line).
    ///
    /// `#[doc(hidden)] pub`: reachable cross-crate (the widget caret paint sites
    /// + the shared damage-sliver SSOT read it) but off the documented
    /// public surface.
    #[doc(hidden)]
    pub fn line_box_for_byte(&self, byte_offset: BytePos) -> Option<(f32, f32)> {
        let byte_offset = byte_offset.0.min(self.text.len());
        self.native()?;
        // Multi-script wrap-truncation recovery: in a truncated paragraph the
        // synthetic table owns every byte and binds it to a distinct, paint-
        // accurate visual band (the row it actually renders on).
        if self.synthetic.covers(byte_offset) {
            if let Some(band) = self.synthetic.band_containing(byte_offset) {
                return Some((band.top, band.height));
            }
        }
        // w5-152: the band of the row that holds the byte — one band per row,
        // whatever font a character on it uses.
        if self.rows.get().is_none() {
            // Typing at the end of a paragraph needs only its last row,
            // which spares the row partition (one geometry query per
            // character) on every keystroke there.
            if let Some(band) = self.last_row_band_at_end(byte_offset) {
                return Some(band);
            }
        }
        let row = self.row_of_byte(byte_offset)?;
        self.rows().get(row).map(|r| (r.top, r.height))
    }

    /// The band of the last row, for a caret past the last character:
    /// [`Self::row_of_byte`] puts that position on the last row, and a row's
    /// band is its line box. `None` anywhere else, and for a paragraph
    /// without line boxes; the row partition answers those.
    ///
    /// A position inside the text is not answered here even though one
    /// character's geometry names a row: the partition's byte ranges run
    /// from each row's first inked character, and for some wraps (a flag
    /// sequence broken across rows) that differs from the row the character
    /// itself is drawn on.
    fn last_row_band_at_end(&self, byte: usize) -> Option<(f32, f32)> {
        if byte < self.text.len() {
            return None;
        }
        self.native_line_boxes().last().copied()
    }

    /// **Test-support only.** Raw glyph boxes for the byte range `[start, end)`
    /// from Skia's coordinate mapping (`get_rects_for_range`), as
    /// `(left, top, right, bottom)` tuples in paragraph-local coordinates.
    ///
    /// This is the RELIABLE byte→coordinate primitive (unlike `LineMetrics`
    /// byte ranges). The caret-row witnesses
    /// (`tests/behav_caret_row_from_true_glyph.rs`) use it to compute an
    /// INDEPENDENT ground-truth visual-row top — the box the glyph actually
    /// renders in — to cross-check `line_box_for_byte` / `caret_rect` without
    /// trusting either method under test.
    ///
    /// `#[doc(hidden)] pub`: reachable cross-crate for the witness, off the
    /// documented surface. Not for production callers — the production
    /// row/caret geometry flows through `line_box_for_byte` / `caret_rect`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn glyph_boxes_for_test(&self, start: usize, end: usize) -> Vec<(f32, f32, f32, f32)> {
        use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
        let native_shape = self.native();
        let Some(paragraph) = native_shape.as_deref() else {
            return Vec::new();
        };
        let text_len = self.text.len();
        let start = start.min(text_len);
        let end = end.min(text_len).max(start);
        // Multi-script wrap-truncation recovery: when a truncated paragraph's
        // geometry was rebuilt from the PAINT path (`visit`), the synthetic table
        // is the SINGLE source of truth — Skia's `get_rects_for_range` disagrees
        // with paint on the wrap of the affected paragraph, so returning both
        // would give this oracle two conflicting boxes per byte. Serve the
        // synthetic boxes exclusively.
        if self.synthetic.covers(start)
            || (!self.synthetic.is_empty() && end > self.synthetic.frontier())
        {
            return self.synthetic.boxes_for_range(start, end);
        }
        self.projected_range_rects(
            paragraph,
            self.units_for_byte(start)..self.units_for_byte(end),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        )
        .into_iter()
        .map(|tb| (tb.rect.left, tb.rect.top, tb.rect.right, tb.rect.bottom))
        .collect()
    }

    /// **The glyph INK of the clusters in `range`** — each glyph's outline box
    /// (not its advance), paragraph-local, with the cluster's byte range and
    /// the line it was laid out on; the same walk and painted baselines as
    /// [`openapp_paint::Paragraph::ink_bounds`]. For keeping a mark (a
    /// link's focus ring) off the glyphs it surrounds and the ones beside it.
    ///
    /// Empty when the outlines are not knowable — no Skia layout, a
    /// projected source window, or the multi-script wrap-truncation tail —
    /// so a caller falls back to the advance boxes ([`Self::selection_rects`]).
    /// Uses immutable paint-glyph bounds captured when shaping completes.
    pub fn cluster_ink(
        &self,
        range: core::ops::Range<usize>,
    ) -> Vec<(core::ops::Range<usize>, usize, Rect)> {
        let Some(native_shape) = self.native() else {
            return Vec::new();
        };
        if range.is_empty() || self.source_projection.is_some() || !self.synthetic.is_empty() {
            return Vec::new();
        }
        native_shape
            .glyph_ink
            .iter()
            .filter(|(cluster, _, rect)| {
                cluster.start < range.end && cluster.end > range.start && rect.is_finite()
            })
            .map(|(cluster, line, rect)| {
                (
                    cluster.clone(),
                    *line,
                    Rect::new(
                        rect.left,
                        rect.top,
                        rect.width().max(0.0),
                        rect.height().max(0.0),
                    ),
                )
            })
            .collect()
    }

    /// Selection rectangles for a byte range, broken across visual
    /// lines. The returned `Vec<Rect>` has one entry per visual line
    /// the range intersects; multi-line selections produce multiple
    /// rects (a document editor renders them stacked; consumers fill each rect
    /// with the selection color).
    ///
    /// Edge cases:
    ///
    /// - Empty range (`start >= end`): returns an empty `Vec` (NOT a
    ///   zero-width caret rect — use [`Self::caret_rect`] for that).
    /// - Range spanning the full paragraph: returns one rect per
    ///   visual line (line count ≥ 1).
    /// - Out-of-bounds range: clamps to `text.len()` in release;
    ///   debug-asserts the violation.
    ///
    /// **Method form vs free-function form:** this method is the
    /// canonical implementation; the free function
    /// [`crate::selection_rects()`] is a one-line forwarder for
    /// module-level entry-point ergonomics.
    /// Selection metric rectangles remain paragraph-local until placement.
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Rect};
    /// fn wrong_space(paragraph: &openapp_text::LaidOutParagraph) -> Vec<Rect<Committed>> {
    ///     paragraph.selection_rects(0..1)
    /// }
    /// ```
    pub fn selection_rects(&self, range: core::ops::Range<usize>) -> Vec<Rect> {
        if range.start >= range.end {
            return Vec::new();
        }
        let text_len = self.text.len();
        debug_assert!(
            range.end <= text_len,
            "LaidOutParagraph::selection_rects: range {}..{} extends past text.len() {}",
            range.start,
            range.end,
            text_len
        );
        let start = range.start.min(text_len);
        let end = range.end.min(text_len);
        if start >= end {
            return Vec::new();
        }

        {
            use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};
            let native_shape = self.native();
            let Some(paragraph) = native_shape.as_deref() else {
                return Vec::new();
            };
            // Split at the synthetic frontier, EXACTLY like `caret_rect` /
            // `hit_test`: Skia owns [..frontier), the re-shaped synthetic
            // table owns [frontier..). Skia's rect enumeration is blind past
            // the frontier (the wrap-truncation cascade — see
            // `synthetic_geometry.rs` module docs), and what it does return
            // there is visibly WRONG geometry, not just missing: the
            // live-smoke em-dash line (whole line synthetic at ∞ width)
            // painted its selection band shifted +2 columns. This was the
            // ONLY coordinate-mapping query without a synthetic path.
            let frontier = self.synthetic.frontier();
            let mut rects = Vec::new();
            let skia_end = end.min(frontier);
            if start < skia_end {
                let boxes = self.projected_range_rects(
                    paragraph,
                    self.units_for_byte(start)..self.units_for_byte(skia_end),
                    RectHeightStyle::Tight,
                    RectWidthStyle::Tight,
                );
                // Each band is cut to its own row (R15, see `clamp_to_row`), so
                // the bands of consecutive lines abut instead of overlapping.
                rects.extend(boxes.into_iter().map(|tb| {
                    let r = tb.rect;
                    self.clamp_to_row(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
                }));
            }
            if end > frontier {
                let synth_start = start.max(frontier);
                rects.extend(
                    self.synthetic
                        .range_rects(synth_start..end)
                        .into_iter()
                        .map(|(l, t, r, b)| {
                            self.clamp_to_row(Rect::new(l, t, (r - l).max(0.0), (b - t).max(0.0)))
                        }),
                );
            }
            if self.has_native_tabs() {
                self.native_tab_selection_bands(start..end, rects)
            } else {
                rects
            }
        }
    }

    /// **The painted box and writing direction of ONE
    /// character** (a grapheme cluster, or a `<= 255`-byte slice of one) at
    /// `range`, paragraph-local. The box is the glyph's ink (`Tight`), from the
    /// same geometry the paint, the caret and the hit test read: Skia's text
    /// boxes before the synthetic frontier, the synthetic glyph table past it.
    /// The direction is the one it was SHAPED with — Skia's `TextBox::direct`
    /// (the resolved bidi run, neutrals included) or the synthetic glyph's
    /// level parity — so an accessibility run carved by it is a painted run.
    ///
    /// `None` for an empty range, an unshaped paragraph, or a character with no
    /// ink box of its own (a hard `\n`).
    pub fn char_box(&self, range: core::ops::Range<usize>) -> Option<crate::CharBox> {
        use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle, TextDirection as SkDir};
        let text_len = self.text.len();
        let (start, end) = (range.start.min(text_len), range.end.min(text_len));
        if start >= end {
            return None;
        }
        let native_shape = self.native()?;
        let paragraph: &skia_safe::textlayout::Paragraph = &native_shape;
        if self.synthetic.covers(start) {
            let (l, t, r, b, rtl) = self.synthetic.char_box(start, end)?;
            return Some(crate::CharBox {
                rect: Rect::new(l, t, (r - l).max(0.0), (b - t).max(0.0)),
                rtl,
            });
        }
        let boxes = self.projected_range_rects(
            paragraph,
            self.units_for_byte(start)..self.units_for_byte(end.min(self.synthetic.frontier())),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        // One character never wraps; a cluster Skia reports in several boxes
        // (a ligature component, a mark) lies on its first box's row.
        let first = boxes.first()?;
        let row = (first.rect.top, first.rect.bottom);
        let mut l = f32::INFINITY;
        let mut r = f32::NEG_INFINITY;
        let mut rtl = false;
        for tb in boxes.iter().filter(|tb| (tb.rect.top - row.0).abs() < 0.5) {
            l = l.min(tb.rect.left);
            r = r.max(tb.rect.right);
            rtl |= tb.direct == SkDir::RTL;
        }
        Some(crate::CharBox {
            rect: Rect::new(l, row.0, (r - l).max(0.0), (row.1 - row.0).max(0.0)),
            rtl,
        })
    }

    /// The reserved rects of the inline-block
    /// placeholders, in document order — one [`Rect`] per
    /// [`crate::TextLayoutEngine::layout_styled_items`]
    /// `StyledLayoutItem::Placeholder`, after layout flowed the surrounding
    /// text around it.
    ///
    /// Backed by Skia-textlayout's `get_rects_for_placeholders()`; each
    /// `TextBox` rect is converted to an paragraph-local [`openapp_geo::space::Rect`] (origin + size,
    /// foreign-type-clean — no `skia_safe::*` leaks). The framework paints each
    /// block into its rect via `BlockRenderer::paint` and hit-tests it via
    /// `BlockRenderer::hit_test`.
    ///
    /// Returns an empty `Vec` for a paragraph with no placeholders — including
    /// every single-style / plain-styled paragraph (under the `NoBlockRenderer`
    /// default `B`, a placeholder is never emitted) and any empty
    /// paragraph.
    ///
    /// `#[doc(hidden)] pub`: reachable cross-crate (widget paint passes and
    /// behavioral tests outside this crate read it) but off the documented
    /// public surface.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a paragraph without its validated placeholder projection.
    #[doc(hidden)]
    pub fn placeholder_rects(&self) -> Vec<Rect> {
        let native_shape = self.native();
        let Some(native) = native_shape.as_deref() else {
            return Vec::new();
        };
        crate::native_projection_geometry::original_slot_rects(
            native,
            self.source_projection.as_ref(),
        )
        .expect("validated paragraph placeholder projection")
        .into_iter()
        .filter_map(|item| {
            item.rect
                .map(|r| Rect::new(r.left, r.top, r.width(), r.height()))
        })
        .collect()
    }

    /// Authored object rectangles indexed by their ORIGINAL authored ordinal.
    /// Internal tab gaps are excluded. A missing native
    /// rectangle keeps its ordinal as None, so later ObjectIds cannot shift.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a paragraph without its validated placeholder projection.
    #[doc(hidden)]
    pub fn authored_placeholder_rects(&self) -> Vec<Option<Rect>> {
        use crate::source_projection::SlotRole;
        let native_shape = self.native();
        let Some(native) = native_shape.as_deref() else {
            return Vec::new();
        };
        let projected = crate::native_projection_geometry::original_slot_rects(
            native,
            self.source_projection.as_ref(),
        )
        .expect("validated paragraph authored placeholder projection");
        let count = self
            .source_projection
            .as_ref()
            .map_or_else(|| projected.len(), |p| p.source.authored_slot_count());
        let mut rects = alloc::vec![None;count];
        for item in projected {
            if let SlotRole::Authored(ordinal) = item.role
                && let Some(r) = item.rect
            {
                rects[ordinal.0] = Some(Rect::new(r.left, r.top, r.width(), r.height()));
            }
        }
        rects
    }

    /// Visual-line index → byte range. `line_index` MUST be `<
    /// line_count`; out-of-bounds debug-asserts and returns `0..0` in
    /// release (contract violation).
    ///
    /// Returned range is `[line_start, line_end)` — `line_end` is
    /// one past the last byte of the line. A terminating newline (when
    /// Skia reports it as part of the line) is included in the line it
    /// terminates.
    ///
    /// Both endpoints are ALWAYS valid UTF-8 char boundaries, and a
    /// visual row NEVER crosses a hard `\n` into the next logical line:
    /// Skia's raw `LineMetrics::start_index` / `end_index` for a
    /// soft-wrapped continuation row can land mid-scalar or (for the last
    /// wrapped row of a `\n`-terminated logical line) overshoot past that
    /// `\n` into the next logical line's first scalar; this method caps the
    /// end at the terminating `\n` (inclusive) and snaps both endpoints to
    /// char boundaries so callers can slice the source text safely.
    pub fn line_range(&self, line_index: usize) -> core::ops::Range<usize> {
        {
            if !self.has_shape() {
                debug_assert!(
                    line_index == 0,
                    "LaidOutParagraph::line_range: line_index {} on empty paragraph (only 0 allowed)",
                    line_index
                );
                return 0..0;
            }
            // Multi-script wrap-truncation recovery: a line index past the real
            // Skia rows names a SYNTHETIC band — return its byte span. The band
            // spans are contiguous and abut both each other and the last real
            // line (the frontier abuts the last real line's snapped end below).
            if !self.synthetic.is_empty() {
                if let Some(band) = self.synthetic.band_for_line(line_index) {
                    return band.byte_start..band.byte_end;
                }
            }
            // w5-152: the rows' partition.
            match self.rows().get(line_index) {
                Some(row) => row.range.clone(),
                None => {
                    debug_assert!(
                        false,
                        "LaidOutParagraph::line_range: line_index {} >= line_count {}",
                        line_index,
                        self.rows().len()
                    );
                    0..0
                }
            }
        }
    }

    /// Visual-line index → line box `(top, height)`, in **paragraph-local**
    /// coordinates (the paragraph's own origin is `(0, 0)`; the caller adds the
    /// block's document offset).
    ///
    /// `top` is the visual line's top edge (`baseline - ascent`) and `height` is
    /// its ADVANCE (`ascent + descent`, i.e. the row-to-row spacing) — the same
    /// `(top, advance)` pair [`Self::line_box_for_byte`] reports, so the two agree
    /// byte-for-byte: `line_box(i)` equals
    /// `line_box_for_byte(line_range(i).start)` for every in-range line. P2
    /// pagination consumes this per-line geometry to split a paragraph at line
    /// granularity (the largest line prefix whose cumulative bottom fits the
    /// remaining column height) — the block-tier splitter walks lines
    /// `0..line_count()` and sums these boxes.
    ///
    /// **Synthetic-geometry parity.** Like [`Self::line_range`] /
    /// [`Self::line_box_for_byte`] / [`Self::caret_rect`] / [`Self::hit_test`],
    /// this consults the `SyntheticGeometry`
    /// wrap-truncation table FIRST when it is non-empty: a line index naming a
    /// re-shaped tail band reports that band's paint-accurate box. Skipping the
    /// synthetic path would make pagination disagree with the painted caret on
    /// multi-script (CJK / emoji) documents whose tail Skia's rect enumeration
    /// dropped — the split would land on a different visual row than the user
    /// sees. The band's `(top, height)` is exactly what `line_box_for_byte`
    /// serves for any byte the band covers, so parity holds across the accessor.
    ///
    /// Bounds discipline mirrors [`Self::line_range`]: `line_index` MUST be
    /// `< line_count()`; an out-of-range index debug-asserts and returns the
    /// graceful `(0.0, 0.0)` fallback in release (a contract violation, not a
    /// recoverable error). An UNSHAPED paragraph (`line_count() == 0`, built
    /// via [`Self::new_empty`]) has no lines, so ANY index takes the fallback
    /// path without panicking. An empty-but-SHAPED paragraph counts one line
    /// (G77): `line_box(0)` frames it as `(0.0, height())`.
    pub fn line_box(&self, line_index: usize) -> (f32, f32) {
        let Some(extent) = self.extent() else {
            // Unshaped / empty paragraph (`line_count() == 0`): no line exists to
            // frame at any index. Return the graceful fallback without asserting —
            // the total-function contract for the no-shaped-state paragraph.
            return (0.0, 0.0);
        };
        // Multi-script wrap-truncation recovery: consult the synthetic band table
        // FIRST (exactly like `line_range` / `line_box_for_byte`) so a line index
        // naming a re-shaped tail row reports that band's paint-accurate box
        // rather than a Skia line metric that does not exist for it.
        if !self.synthetic.is_empty() {
            if let Some(band) = self.synthetic.band_for_line(line_index) {
                return (band.top, band.height);
            }
        }
        let metrics = self.native_line_boxes();
        // G77: an empty-but-shaped paragraph has NO Skia LineMetrics but
        // counts one line (`line_count() == 1`, mirroring the `height()`
        // empty-but-shaped clause) — frame that line as the full paragraph
        // height at y 0, exactly the box `caret_rect`'s empty synthesis uses.
        if line_index == 0 && metrics.is_empty() {
            return (0.0, extent.height.max(0.0));
        }
        let Some(&line_box) = metrics.get(line_index) else {
            debug_assert!(
                false,
                "LaidOutParagraph::line_box: line_index {} >= line_count {}",
                line_index,
                self.line_count()
            );
            return (0.0, 0.0);
        };
        // Same `(top, advance)` derivation as `line_box_for_byte`'s `box_of`, so
        // the two accessors report identical boxes for the same visual line.
        line_box
    }

    /// Number of visual lines in the laid-out paragraph.
    ///
    /// Includes soft-wrapped lines (a single hard-newline-terminated
    /// line can wrap into multiple visual lines). A SHAPED paragraph
    /// always reports ≥ 1: an empty-but-shaped paragraph occupies one
    /// line box (G77 — the line-accessor mirror of the [`Self::height`]
    /// empty-but-shaped clause; Skia keeps the caret line's height but
    /// reports `line_number() == 0`, and the paged carve sizes fragments
    /// off LINE BOXES, so echoing that 0 re-collapsed empty rows one
    /// tier below the K1 height fix). Only the unshaped
    /// [`Self::new_empty`] placeholder reports 0.
    pub fn line_count(&self) -> usize {
        {
            let Some(extent) = self.extent() else {
                return 0;
            };
            // Multi-script wrap-truncation recovery: the real Skia rows PLUS the
            // synthetic bands re-shaped for the dropped tail.
            if !self.synthetic.is_empty() {
                return self.synthetic.total_line_count();
            }
            // G77: Skia lays out zero LineMetrics for an empty add_text but
            // still charges one line box of height — surface that line.
            extent.lines.max(1)
        }
    }

    /// Count the number of `.notdef` (missing-glyph) glyphs in the
    /// shaped output.
    ///
    /// Glyph id 0 is `.notdef` per the OpenType spec (true for every
    /// typeface). The shaper produces glyph id 0 when no font in the
    /// resolved fallback chain covers a given codepoint. This method
    /// walks Skia's per-line glyph stream and counts occurrences of
    /// glyph id 0.
    ///
    /// Returns `0` for empty paragraphs ([`Self::new_empty`]) and for
    /// non-`skia` builds (which produce no shaped output).
    ///
    /// # Production wiring
    ///
    /// This is the canonical per-paragraph diagnostic surface for
    /// font-fallback coverage. The multi-script font-fallback tests
    /// consume it directly. Cross-paragraph aggregations walk per-paint:
    ///
    /// ```ignore
    /// let mut count = 0usize;
    /// for paragraph in paint_pass {
    ///     count += paragraph.notdef_glyph_count();
    /// }
    /// ```
    ///
    /// **There is no global `notdef_glyph` trace event**; the trace-event
    /// taxonomy has no entry for missing glyphs.
    ///
    /// # Detection method
    ///
    /// Skia 0.93's `Paragraph::visit` API exposes glyph iteration via
    /// a visitor callback; `VisitorInfo::glyphs()` returns the glyph
    /// stream as `&[u16]`. We count glyph-id-0 (`.notdef`) occurrences.
    ///
    /// **Why `&mut self`:** Skia 0.93's `Paragraph::visit` takes
    /// `&mut self` (FFI requires `native_mut()`), and no `&self`
    /// glyph-iteration API exists in skia-safe 0.93, so this method takes
    /// `&mut self` rather than `&self`. Aggregation loops
    /// (`for paragraph in paint_pass { count += ... }`) work
    /// identically with `iter_mut()` instead of `iter()`.
    pub fn notdef_glyph_count(&mut self) -> usize {
        {
            let Some(paragraph) = self.shape.get_mut() else {
                return 0;
            };
            // Walk the visit callback. `VisitorInfo` is `Option<&...>` —
            // `None` indicates a line break in the visitor protocol.
            let mut count = 0usize;
            paragraph.visit(|_line_index, info| {
                if let Some(info) = info {
                    for glyph_id in info.glyphs() {
                        if *glyph_id == 0 {
                            count += 1;
                        }
                    }
                }
            });
            count
        }
    }
}

// byte↔UTF-16-unit conversion: pure `str` math shared with the stub
// backend — lives in `layout_types` (the ungated module). A4-17: the
// Skia-textlayout FFI edges above no longer call the free
// `byte_for_utf16_units` / `utf16_units_for_byte` per line; they route
// through the cached [`LaidOutParagraph::units_for_byte`] /
// [`LaidOutParagraph::byte_for_units`] (a per-paragraph
// [`crate::layout_types::Utf16ByteMap`], built once) so a long
// single-paragraph TextArea stops re-scanning the whole text per line on
// every `caret_rect` / `line_range` call.

/// The caret x BEFORE the character a Skia box frames:
/// its leading edge by the box's direction (the right edge of a right-to-left
/// box). Every caret branch reads a box through this and
/// [`box_trailing_x`], never `rect.left` / `rect.right` alone.
fn box_leading_x(tb: &skia_safe::textlayout::TextBox) -> f32 {
    if tb.direct == skia_safe::textlayout::TextDirection::RTL {
        tb.rect.right
    } else {
        tb.rect.left
    }
}

/// The caret x AFTER the character a Skia box frames: its trailing edge by the
/// box's direction.
fn box_trailing_x(tb: &skia_safe::textlayout::TextBox) -> f32 {
    if tb.direct == skia_safe::textlayout::TextDirection::RTL {
        tb.rect.left
    } else {
        tb.rect.right
    }
}

/// Of the boxes Skia returns for one character's range (a wrap can return its
/// upstream box on the previous row too), the one on the character's own row:
/// the box whose leading edge is outermost on the leading side — the smallest
/// left in a left-to-right run, the largest right in a right-to-left one.
fn leading_box(
    boxes: &[skia_safe::textlayout::TextBox],
) -> Option<&skia_safe::textlayout::TextBox> {
    let rtl = boxes
        .iter()
        .any(|b| b.direct == skia_safe::textlayout::TextDirection::RTL);
    if rtl {
        boxes
            .iter()
            .max_by(|a, b| a.rect.right.total_cmp(&b.rect.right))
    } else {
        boxes
            .iter()
            .min_by(|a, b| a.rect.left.total_cmp(&b.rect.left))
    }
}

/// Walk back from `idx` to the previous UTF-8 boundary in `s`.
///
/// `idx` must satisfy `idx <= s.len()` and `idx > 0`. Returns the
/// largest `j < idx` such that `s.is_char_boundary(j)`.
///
/// Used by [`LaidOutParagraph::caret_rect`] to find the start of the
/// last UTF-8 scalar (a coarse "grapheme" approximation, not true grapheme
/// clustering).
fn previous_byte_boundary(s: &str, idx: usize) -> usize {
    let mut j = idx.saturating_sub(1);
    j = crate::grapheme::floor_char_boundary(s, j);
    j
}

// ── A4-17 line-visit counter ──────────────────────────────────────────────
//
// A deterministic, wall-clock-free witness that the caret line-start lookup is
// O(log lines), not O(lines): every entry probed by [`LaidOutParagraph::
// is_visual_line_start`] bumps this thread-local. A binary search bumps it
// O(log lines) times; the pre-fix linear scan bumped it once per line. The
// perf witness reads it via [`LaidOutParagraph::take_caret_lines_visited`].
// Compiled to a true no-op outside test/__test-support so production caret
// queries carry zero counter overhead.
#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    static CARET_LINES_VISITED: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "__test-support"))]
#[inline]
fn note_caret_line_visit() {
    CARET_LINES_VISITED.with(|c| c.set(c.get().saturating_add(1)));
}

#[cfg(not(any(test, feature = "__test-support")))]
#[inline(always)]
fn note_caret_line_visit() {}

/// **The fast path's base direction.** The stock-label fast path
/// takes the paragraph's base direction from the text it shapes (UAX-9 first
/// strong, [`crate::bidi::first_strong`]); a text with NO strong character takes
/// the caller's `fallback` (this crate knows no window, so the caller
/// says). Returns the style plus whether the base is right-to-left. The fast
/// path always lays out at infinite width, so a right-to-left base takes
/// [`prepare_for_settle`]. A left-to-right base returns `ParagraphStyle::new()`
/// untouched, so a Latin label is built exactly as before.
fn fast_path_paragraph_style(
    shaped: &str,
    fallback: crate::Direction,
) -> (skia_safe::textlayout::ParagraphStyle, bool) {
    let mut style = skia_safe::textlayout::ParagraphStyle::new();
    style.set_replace_tab_characters(true);
    // U+00AD is a break opportunity that shows a hyphen only where the line breaks.
    style.set_render_soft_hyphens(true);
    let rtl = crate::bidi::strong(shaped).unwrap_or(fallback) == crate::Direction::Rtl;
    if rtl {
        style.set_text_direction(skia_safe::textlayout::TextDirection::RTL);
    }
    prepare_for_settle(&mut style, settles_at_infinite_width(rtl, f32::INFINITY));
    (style, rtl)
}

// ── w5-105a — THE rule for a right-to-left paragraph at infinite width ────
//
// Skia positions no glyph of a right-to-left line inside an infinite width:
// every glyph rect comes back empty and the paragraph paints no ink. A caller
// lays a single line out at infinite width to MEASURE it — the stock-label
// fast path always, the engine whenever its caller asks for `f32::INFINITY`.
// So such a paragraph is laid out a second time at EXACTLY its intrinsic width.
// Skia's width rounding is turned off for it first: with rounding on, a line
// laid out at exactly its intrinsic width wraps (measured: 824 of 840 labels),
// and a rounded-up width moves the ink off the box's left edge by up to a
// pixel (measured: 0.99 px). With rounding off: no wrap, the ink spans exactly
// `0 ..= width`, the height is unchanged, the intrinsic width within 0.005 px.
// Finite widths and left-to-right paragraphs are untouched. The fast path and
// every engine entry that returns a paragraph use these three functions; the
// engine's measuring probes do not (they return a width, not a paragraph).

/// Whether a paragraph whose base is `rtl` and whose layout width is `width`
/// takes the second layout.
pub(crate) fn settles_at_infinite_width(rtl: bool, width: f32) -> bool {
    rtl && !width.is_finite()
}

/// Before the paragraph is built: a settling paragraph turns Skia's width
/// rounding off (see above). A non-settling style is left untouched.
pub(crate) fn prepare_for_settle(style: &mut skia_safe::textlayout::ParagraphStyle, settle: bool) {
    if settle {
        style.set_apply_rounding_hack(false);
    }
}

/// After the paragraph is laid out at its (infinite) width: a settling
/// paragraph is laid out again at exactly its intrinsic width.
pub(crate) fn settle_right_to_left(paragraph: &mut skia_safe::textlayout::Paragraph, settle: bool) {
    settle_right_to_left_with_indent(paragraph, settle, 0.0);
}
pub(crate) fn settle_right_to_left_with_indent(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    settle: bool,
    indent: f32,
) {
    if settle {
        let width = paragraph.max_intrinsic_width();
        paragraph.layout_with_first_line_indent(width, indent);
        note_right_to_left_relayout();
    }
}

// ── w5-105a right-to-left relayout counter ───────────────────────────────
//
// Every second layout [`settle_right_to_left`] performs bumps this
// thread-local; the work witness reads it via
// [`LaidOutParagraph::take_right_to_left_relayouts_for_test`]. A true no-op
// outside test/__test-support.
#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    static RIGHT_TO_LEFT_RELAYOUTS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "__test-support"))]
#[inline]
fn note_right_to_left_relayout() {
    RIGHT_TO_LEFT_RELAYOUTS.with(|c| c.set(c.get().saturating_add(1)));
}

#[cfg(not(any(test, feature = "__test-support")))]
#[inline(always)]
fn note_right_to_left_relayout() {}

impl LaidOutParagraph {
    fn decoration_line(
        line: &skia_safe::textlayout::LineMetrics,
    ) -> openapp_paint::ParagraphDecorationLine {
        let styles = line.get_style_metrics(line.start_index..line.end_index.saturating_add(1));
        let font = styles.first().map(|(_, s)| s.font_metrics);
        let thickness = (line.ascent as f32 / 16.).max(0.5);
        let mut decoration = openapp_paint::ParagraphDecorationLine::default();
        decoration.left = line.left as f32;
        decoration.width = line.width as f32;
        decoration.baseline = line.baseline as f32;
        decoration.underline_position = font
            .and_then(|f| f.underline_position())
            .unwrap_or((line.descent as f32 * 0.35).max(1.));
        decoration.underline_thickness = font
            .and_then(|f| f.underline_thickness())
            .filter(|n| *n > 0.)
            .unwrap_or(thickness);
        decoration.strike_position = font
            .and_then(|f| f.strikeout_position())
            .unwrap_or(-line.ascent as f32 * 0.35);
        decoration.strike_thickness = font
            .and_then(|f| f.strikeout_thickness())
            .filter(|n| *n > 0.)
            .unwrap_or(thickness);
        decoration
    }
}

impl openapp_paint::__private::ParagraphSeal for LaidOutParagraph {}
impl Paragraph for LaidOutParagraph {
    fn decoration_lines(&self) -> &[openapp_paint::ParagraphDecorationLine] {
        self.decoration_lines.get_or_init(|| {
            let native_shape = self.native();
            let Some(paragraph) = native_shape.as_deref() else {
                return alloc::vec::Vec::new();
            };
            paragraph
                .get_line_metrics()
                .into_iter()
                .take(128)
                .map(|line| Self::decoration_line(&line))
                .collect()
        })
    }

    fn decoration_lines_for_viewport(
        &self,
        top: f32,
        bottom: f32,
    ) -> alloc::vec::Vec<openapp_paint::ParagraphDecorationLine> {
        if !top.is_finite() || !bottom.is_finite() || bottom < top {
            return alloc::vec::Vec::new();
        }
        let native_shape = self.native();
        let Some(paragraph) = native_shape.as_deref() else {
            return alloc::vec::Vec::new();
        };
        let count = paragraph.line_number();
        let mut low = 0;
        let mut high = count;
        while low < high {
            let mid = low + (high - low) / 2;
            let Some(line) = paragraph.get_line_metrics_at(mid) else {
                return alloc::vec::Vec::new();
            };
            if line.baseline + line.descent < f64::from(top) {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let first = low.saturating_sub(1);
        let mut visible = alloc::vec::Vec::new();
        for index in first..count {
            let Some(line) = paragraph.get_line_metrics_at(index) else {
                break;
            };
            let below = line.baseline - line.ascent > f64::from(bottom);
            visible.push(Self::decoration_line(&line));
            if below {
                break;
            }
        }
        visible
    }

    fn first_baseline(&self) -> Option<f32> {
        let extent = self.extent()?;
        // LineMetrics includes line-stack rounding compensation. Construction
        // clients place text against the native first alphabetic baseline.
        // One metrics record exists per line: the count answers "any line"
        // without building them.
        (extent.lines > 0).then_some(extent.alphabetic_baseline)
    }
    fn recorded(&self) -> openapp_paint::RecordedParagraph {
        LaidOutParagraph::recorded(self)
    }
    /// Report the laid-out paragraph's intrinsic size.
    ///
    /// Returns `(max_intrinsic_width, height)` from Skia's textlayout —
    /// the natural width the shaper produced (no wrapping was applied)
    /// and the resulting line height. Used by the `Text` widget in its
    /// `Renderable::layout` body to report a non-zero size before paint.
    ///
    /// Returns `Size { width: 0.0, height: 0.0 }` for empty paragraphs
    /// (i.e., those built via [`Self::new_empty`]).
    fn intrinsic_size(&self) -> Size {
        match self.extent() {
            Some(extent) => {
                // Multi-script wrap-truncation recovery: the true paragraph
                // height is Skia's laid-out height OR the bottom of the
                // re-shaped synthetic tail, whichever is greater — so the widget
                // reserves a tall-enough editor well for the dropped lines and
                // the below-content hit clamp is against the real bottom.
                let height = if self.synthetic.is_empty() {
                    extent.height
                } else {
                    extent.height.max(self.synthetic.tail_bottom())
                };
                Size {
                    width: extent.max_intrinsic_width,
                    height,
                }
            }
            None => Size {
                width: 0.0,
                height: 0.0,
            },
        }
    }

    /// Freeze the known shaped paragraph into immutable local glyph commands.
    /// Construction has no receiving frame, and replay never invokes this
    /// callback again.
    fn record(&self, recorder: &mut openapp_paint::ParagraphRecorder) {
        if let Some(paragraph) = self.native().as_deref() {
            if self.source_window_start() > 0 {
                openapp_paint::__private::record_native_text_lines(
                    recorder,
                    paragraph,
                    Point::ZERO,
                    self.source_window_first_line()..self.line_count(),
                );
            } else {
                openapp_paint::__private::record_native_text(recorder, paragraph, Point::ZERO);
            }
        }
        if let Some(projection) = &self.source_projection {
            for leader in &projection.leaders {
                recorder.stroke_path(&leader.path, &leader.paint, &leader.stroke);
            }
        }
    }

    /// **Outcome-trace override.** Approximate glyph count for
    /// this laid-out paragraph, derived from the source text's char
    /// count. Used by [`openapp_paint::Painter::draw_paragraph`] to
    /// maintain the painter's cumulative `glyph_count` accumulator,
    /// which the widget runtime samples around `widget.paint()` to
    /// attribute per-widget glyph emission to the `widget::paint`
    /// outcome-trace event.
    ///
    /// `chars().count()` over-estimates ligature-collapsing scripts
    /// (e.g. Devanagari) and under-estimates emoji-modifier sequences,
    /// but the outcome-trace ship-gate's threshold is `> 0` (catches
    /// the silent-paragraph-render-failure regression class), so the
    /// approximation is fit for purpose.
    ///
    /// Empty paragraphs (constructed via [`Self::new_empty`]) report
    /// `0` glyphs.
    fn glyph_count(&self) -> u32 {
        u32::try_from(self.text.chars().count()).unwrap_or(u32::MAX)
    }

    /// **Paint-cache wiring.** Returns the cached
    /// [`openapp_paint::PaintCacheKey`] stamped at construction time,
    /// or `None` for cache-bypass paragraphs (empty paragraphs and
    /// internal callers that don't thread the rendering
    /// inputs through `__p2_3_from_skia_parts_with_cache_key`).
    ///
    /// The per-Painter LRU
    /// (`openapp_paint::SkiaPainter::draw_paragraph_cached`) consults
    /// this on every paint — on hit, the cached `Arc<dyn Paragraph>`
    /// is reused; on miss, the supplied paragraph paints AND is
    /// inserted under this key for next-frame reuse.
    fn cache_key(&self) -> Option<openapp_paint::PaintCacheKey> {
        self.cache_key.clone()
    }

    /// **Optical text-box trim insets** (`text-box-edge: cap alphabetic`).
    ///
    /// Trims the box to the first line's cap-height top and the last line's
    /// alphabetic baseline, so vertically centering a leading glyph aligns it
    /// to the text's cap-band optical center — not the leading-inflated
    /// line-box center. Returns `(top_trim, bottom_trim)`, both `>= 0` and
    /// finite:
    ///
    /// * `top_trim = first_line.ascent − cap_height` — the ascent ABOVE the
    ///   caps (font ascender gap + any line-height leading, which Skia stacks
    ///   on top).
    /// * `bottom_trim = last_line.descent` — the whole descent; the alphabetic
    ///   baseline is the bottom edge, so descenders (g/y/p) overflow BELOW the
    ///   trimmed box by design (matching CSS `text-box-trim`).
    ///
    /// For any single-font paragraph the trimmed height (`full − top − bottom`)
    /// equals the cap height, whose center is exactly the cap-band center —
    /// see the `text_box_trim_*` witnesses. Degenerate inputs (no shaped
    /// paragraph, no line metrics, or a font that reports no cap height) return
    /// `(0.0, 0.0)` — no trim — so the box is never collapsed.
    ///
    /// Cap height is read via the `&self`-friendly per-run
    /// `LineMetrics::get_style_metrics` (`FontMetrics::cap_height`) rather than
    /// the `&mut Paragraph::visit` walk, so this composes with the paint
    /// cache's shared `Arc<dyn Paragraph>` (the trait method is `&self`).
    fn text_box_trim_insets(&self) -> (f32, f32) {
        *self.trim_insets_cache.get_or_init(|| {
            let native_shape = self.native();
            let Some(paragraph) = native_shape.as_deref() else {
                return (0.0, 0.0);
            };
            let lms = paragraph.get_line_metrics();
            let (Some(first), Some(last)) = (lms.first(), lms.last()) else {
                return (0.0, 0.0);
            };
            // Cap height for the first line's runs (max over runs — Skia's line
            // `ascent` is itself the per-run max, so the cap band we align to is
            // the tallest run's). `get_style_metrics` is `&self` on the owned
            // `LineMetrics`, so no `&mut` / `visit` is needed.
            // Skia's style map is keyed by UTF-8, not UTF-16; this map contains
            // ONLY this line's runs, so query all of it, including runs after
            // non-ASCII/tabs.
            let cap = first
                .get_style_metrics(0..usize::MAX)
                .iter()
                .map(|(_, m)| m.font_metrics.cap_height)
                .fold(0.0f32, f32::max);
            // A font with no (or non-finite) cap metric cannot be optically
            // trimmed — report no trim rather than gutting the box to the ascent.
            if !(cap.is_finite() && cap > 0.0) {
                return (0.0, 0.0);
            }
            let _ = last;
            // The band is where the caps are PAINTED — see `painted_baselines`.
            // Deriving it from the REPORTED baseline instead hands every centred
            // label an error of up to half a logical px, a whole device px at 2×.
            let painted = &paragraph.painted_baselines;
            let (Some(first_baseline), Some(last_baseline)) =
                (painted.first().copied(), painted.last().copied())
            else {
                return (0.0, 0.0);
            };
            // The caller trims the box the paragraph REPORTS, so the bottom inset
            // is measured against that same height.
            let height = self.intrinsic_size().height;
            let top = (first_baseline - cap).max(0.0);
            let bottom = (height - last_baseline).max(0.0);
            // Finiteness SSOT (parity with the engine's line-height reject): a
            // non-finite metric never escapes as a non-finite inset.
            let top = if top.is_finite() { top } else { 0.0 };
            let bottom = if bottom.is_finite() { bottom } else { 0.0 };
            (top, bottom)
        })
    }

    /// **The ink box** — the union of the laid-out glyphs' outline bounds.
    ///
    /// Walks the paragraph's glyph clusters through the `&self` queries (so it
    /// composes with the paint cache's shared `Arc<dyn Paragraph>`, like the
    /// trim above): each cluster's resolved font (`get_font_at`, fallback
    /// fonts included) yields its glyphs' outline paths (`Font::get_path`, tight
    /// bounds), placed at the cluster's pen position on its line's PAINTED
    /// baseline.
    ///
    /// The painted baseline is not `LineMetrics::baseline`: Skia's textlayout
    /// paints a line's glyphs on its baseline ROUNDED to a whole logical px
    /// from the line's top (`floor(baseline + 0.5)`, its `correctedBaseline`)
    /// while it REPORTS the fractional one — up to half a logical px apart. The
    /// ink box follows what is painted. (A run's own `baseline_shift` is not
    /// reachable through the `&self` queries; such a run is measured on its
    /// line's baseline.)
    ///
    /// Empty or ink-less text → the zero rect at the origin. A paragraph with
    /// no Skia layout, or with the multi-script wrap-truncation tail (whose
    /// glyphs Skia dropped), or with any non-finite metric → the advance box.
    ///
    /// Unions the immutable paint-glyph bounds captured at preparation.
    fn ink_bounds(&self) -> Rect {
        if let Some(projection) = &self.source_projection {
            return projection.ink;
        }
        *self.ink_bounds_cache.get_or_init(|| {
            if self.glyph_paint != openapp_paint::GlyphPaint::FILL {
                if let Some(native) = self.native() {
                    if let Ok(bounds) = native.ink_bounds() {
                        return Rect::new(bounds.left, bounds.top, bounds.width(), bounds.height());
                    }
                }
            }
            let advance = || {
                let size = self.intrinsic_size();
                let extent = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
                Rect {
                    origin: Point::ZERO,
                    size: Size {
                        width: extent(size.width),
                        height: extent(size.height),
                    },
                }
            };
            let Some(native_shape) = self.native() else {
                return advance();
            };
            if !self.synthetic.is_empty() {
                return advance();
            }
            let mut ink: Option<skia_safe::Rect> = None;
            for (_, _, placed) in &native_shape.glyph_ink {
                match ink.as_mut() {
                    Some(acc) => acc.join(*placed),
                    None => ink = Some(*placed),
                }
            }
            match ink {
                None => Rect::default(),
                Some(r) if r.is_finite() => Rect {
                    origin: Point::new(r.left, r.top),
                    size: Size {
                        width: r.width().max(0.0),
                        height: r.height().max(0.0),
                    },
                },
                Some(_) => advance(),
            }
        })
    }
}

/// Every glyph's OUTLINE box in the clusters starting inside `range`, with the
/// cluster's byte range and line, placed on the line's PAINTED baseline — the
/// one walk [`Paragraph::ink_bounds`] and [`LaidOutParagraph::cluster_ink`]
/// share (see `ink_bounds` for the baseline rule).
// Keep immutable paint-path geometry before the native paragraph is published.
// Mapping characters back to nominal glyph IDs loses contextual shaping and
// ligatures; both tight ink bounds and cluster consumers must use painted IDs.
fn capture_shaped_glyph_ink(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    text: &str,
    baselines: &[f32],
) -> Vec<(core::ops::Range<usize>, usize, skia_safe::Rect)> {
    let ink = capture_shaped_glyph_ink_in_one_pass(paragraph, text, baselines);
    // Every paragraph a unit test lays out is checked against the original
    // per-character walk.
    #[cfg(test)]
    assert_eq!(
        ink,
        capture_shaped_glyph_ink_reference(paragraph, text),
        "one-pass glyph ink differs from the per-character walk for {text:?}"
    );
    ink
}

fn capture_shaped_glyph_ink_in_one_pass(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    text: &str,
    baselines: &[f32],
) -> Vec<(core::ops::Range<usize>, usize, skia_safe::Rect)> {
    /// One visited glyph record: its cluster starts (sorted, with the
    /// trailing entry) and its inked glyphs.
    struct Record {
        line: usize,
        starts: Vec<u32>,
        bounds: Vec<u32>,
        inked: Vec<(u32, skia_safe::Rect)>,
    }
    let mut records: Vec<Record> = Vec::new();
    paragraph.visit(|line, info| {
        let Some(info) = info else { return };
        let Some(&baseline) = baselines.get(line) else {
            return;
        };
        let origin = info.origin();
        let all = info.utf8_starts();
        let starts = &all[..info.glyphs().len().min(all.len())];
        let mut bounds = all.to_vec();
        bounds.sort_unstable();
        bounds.dedup();
        let font = info.font();
        let face = GlyphOutlineFace::of(font);
        // Most glyphs have ink, so room for all of them is taken at once.
        let mut inked = Vec::with_capacity(starts.len());
        with_glyph_outlines(font, face, |outlines| {
            inked.extend(
                info.glyphs()
                    .iter()
                    .zip(info.positions())
                    .zip(starts)
                    .filter_map(|((glyph, position), start)| {
                        let outline = outlines.bounds(*glyph)?;
                        Some((
                            *start,
                            outline.with_offset((origin.x + position.x, baseline + position.y)),
                        ))
                    }),
            );
        });
        records.push(Record {
            line,
            starts: starts.to_vec(),
            bounds,
            inked,
        });
    });
    // A glyph's cluster is `[start, end)` with `end` the next larger cluster
    // start of its run: the runs' cluster indexes are exactly what the
    // paragraph's cluster table is built from, and a record's trailing entry
    // supplies the bound of its last cluster. Two cases are asked of the
    // paragraph instead (one query each, per distinct start):
    //   * the highest cluster of a right-to-left record — its bound lies
    //     before the record;
    //   * every glyph of a record that shares a cluster start with another
    //     record. Real runs partition the text, so a shared start means a
    //     marker run (an ellipsis, a discretionary hyphen) sits on a real
    //     cluster; such a glyph is attributed to the text's own cluster there.
    //
    // Two records can only share a start where their spans of starts meet,
    // and ordinary text has none that do, so the per-start table is built
    // only when some spans meet.
    let mut spans: Vec<(u32, u32)> = records
        .iter()
        .filter_map(|record| Some((*record.starts.iter().min()?, *record.starts.iter().max()?)))
        .collect();
    spans.sort_unstable();
    let spans_meet = spans.windows(2).any(|pair| pair[1].0 <= pair[0].1);
    let mut owner: alloc::collections::BTreeMap<u32, Option<usize>> = Default::default();
    if spans_meet {
        for (index, record) in records.iter().enumerate() {
            for start in &record.starts {
                owner
                    .entry(*start)
                    .and_modify(|seen| {
                        if *seen != Some(index) {
                            *seen = None;
                        }
                    })
                    .or_insert(Some(index));
            }
        }
    }
    let mut asked = alloc::collections::BTreeMap::new();
    let mut result = Vec::new();
    for record in &records {
        let shared = spans_meet && record.starts.iter().any(|start| owner[start].is_none());
        for (start, rect) in &record.inked {
            let byte = *start as usize;
            // Clusters are keyed by character start inside the text.
            if byte >= text.len() || !text.is_char_boundary(byte) {
                continue;
            }
            let next = record.bounds.partition_point(|bound| bound <= start);
            let range = match record.bounds.get(next).filter(|_| !shared) {
                Some(end) => byte..*end as usize,
                None => {
                    let Some(range) = asked
                        .entry(byte)
                        .or_insert_with(|| {
                            paragraph
                                .get_glyph_cluster_at(byte)
                                .map(|cluster| cluster.text_range)
                        })
                        .clone()
                    else {
                        continue;
                    };
                    range
                }
            };
            result.push((range, record.line, *rect));
        }
    }
    result
}

/// Everything about a font that decides a glyph's outline: the typeface
/// (ids are never reused within a process) and the font's own scaling and
/// rasterisation settings.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphOutlineFace {
    typeface: u32,
    size: u32,
    scale_x: u32,
    skew_x: u32,
    flags: u16,
}

impl GlyphOutlineFace {
    fn of(font: &skia_safe::Font) -> Self {
        let flags = u16::from(font.is_embolden())
            | u16::from(font.is_subpixel()) << 1
            | u16::from(font.is_linear_metrics()) << 2
            | u16::from(font.is_baseline_snap()) << 3
            | u16::from(font.is_force_auto_hinting()) << 4
            | u16::from(font.is_embedded_bitmaps()) << 5
            | (font.hinting() as u16 & 0xf) << 6
            | (font.edging() as u16 & 0xf) << 10;
        Self {
            typeface: font.typeface().unique_id(),
            size: font.size().to_bits(),
            scale_x: font.scale_x().to_bits(),
            skew_x: font.skew_x().to_bits(),
            flags,
        }
    }
}

/// The tight bounds of glyph outlines in font space, for one face (`None`:
/// no outline or an empty one — whitespace, bitmap-only glyphs). Extracting
/// and measuring a path dominates glyph-ink capture, and a document repeats
/// the same few hundred glyphs, so each result is remembered.
struct GlyphOutlines<'a> {
    font: &'a skia_safe::Font,
    /// Indexed by glyph id; `None` is a glyph not asked about yet.
    known: &'a mut Vec<Option<Option<skia_safe::Rect>>>,
    slots: &'a mut usize,
}

impl GlyphOutlines<'_> {
    fn bounds(&mut self, glyph: skia_safe::GlyphId) -> Option<skia_safe::Rect> {
        let index = usize::from(glyph);
        if index >= self.known.len() {
            *self.slots += index + 1 - self.known.len();
            self.known.resize(index + 1, None);
        }
        *self.known[index].get_or_insert_with(|| {
            self.font
                .get_path(glyph)
                .map(|path| path.compute_tight_bounds())
                .filter(|rect| !rect.is_empty())
        })
    }
}

/// Read glyph outline bounds of `font` through the thread's memory of them.
/// A run finds its face's table once and then indexes it by glyph id.
fn with_glyph_outlines<R>(
    font: &skia_safe::Font,
    face: GlyphOutlineFace,
    read: impl FnOnce(&mut GlyphOutlines<'_>) -> R,
) -> R {
    /// A slot is 20 bytes, so the tables stay under about three megabytes
    /// (a glyph id is 16 bits, so one run adds at most 65,536 slots past
    /// the cap); full tables simply start over.
    const SLOTS: usize = 131_072;
    #[derive(Default)]
    struct Faces {
        known: std::collections::HashMap<GlyphOutlineFace, Vec<Option<Option<skia_safe::Rect>>>>,
        slots: usize,
    }
    std::thread_local! {
        static FACES: core::cell::RefCell<Faces> = core::cell::RefCell::default();
    }
    FACES.with(|faces| {
        let mut faces = faces.borrow_mut();
        if faces.slots >= SLOTS {
            *faces = Faces::default();
        }
        let Faces { known, slots } = &mut *faces;
        read(&mut GlyphOutlines {
            font,
            known: known.entry(face).or_default(),
            slots,
        })
    })
}

/// The original walk: one cluster query per character. Kept as the oracle
/// for [`capture_shaped_glyph_ink`].
#[cfg(test)]
fn capture_shaped_glyph_ink_reference(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    text: &str,
) -> Vec<(core::ops::Range<usize>, usize, skia_safe::Rect)> {
    let baselines = painted_baselines(paragraph);
    let mut clusters = alloc::collections::BTreeMap::new();
    for (byte, _) in text.char_indices() {
        if let Some(cluster) = paragraph.get_glyph_cluster_at(byte) {
            clusters.insert(byte, cluster.text_range);
        }
    }
    let mut result = Vec::new();
    paragraph.visit(|line, info| {
        let Some(info) = info else { return };
        let Some(&baseline) = baselines.get(line) else {
            return;
        };
        let origin = info.origin();
        for ((glyph, position), byte) in info
            .glyphs()
            .iter()
            .zip(info.positions())
            .zip(info.utf8_starts())
        {
            let Some(cluster) = clusters.get(&(*byte as usize)) else {
                continue;
            };
            if let Some(outline) = info
                .font()
                .get_path(*glyph)
                .map(|path| path.compute_tight_bounds())
                .filter(|rect| !rect.is_empty())
            {
                result.push((
                    cluster.clone(),
                    line,
                    outline.with_offset((origin.x + position.x, baseline + position.y)),
                ));
            }
        }
    });
    result
}

/// A line's row `(top, bottom)` in paragraph coordinates: `bottom` is
/// `baseline + descent` and `top` is `bottom - height`, i.e. the running sum of
/// the line heights above it (the line top [`painted_baselines`] uses).
///
/// NOT `baseline - ascent`: Skia rounds a line's height to a whole px and puts
/// the rounding on the top of the box, so under a line-height override (R15's
/// 1.2 em box: 26.4 px -> 26 at 22 px) the reported ascent overshoots the row by
/// up to half a px and `baseline - ascent` lands above it (-0.4 at 22 px, +0.4
/// at 15.5 px), making consecutive rows overlap.
pub(crate) fn row_extent(lm: &skia_safe::textlayout::LineMetrics) -> (f32, f32) {
    let bottom = (lm.baseline + lm.descent) as f32;
    (bottom - lm.height as f32, bottom)
}

/// **Where each line's glyphs are actually PAINTED**, in paragraph
/// coordinates: the line's top (the running sum of the line heights above it)
/// plus its own ascent ROUNDED to a whole logical px.
///
/// Skia's textlayout snaps a line to a whole-pixel baseline before it paints
/// (its `correctedBaseline`) but keeps REPORTING the fractional metrics, and
/// `LineMetrics::baseline` is not even the quantity it rounds: it also carries
/// the line's leading, so it parts company with the ascent as soon as a line
/// box is taller than its runs — any `line_height`, and some sizes without one.
/// A box derived from the reported value therefore sits up to a whole logical
/// px away from the ink, and a label centred on that box inherits the error.
///
/// The ONE rule for both measurements that have to agree with the pixels:
/// [`Paragraph::ink_bounds`] places glyph outlines on these baselines, and
/// [`Paragraph::text_box_trim_insets`] measures the cap band from them.
///
/// Production reads these from [`line_placement`], which computes the same
/// values; this is its oracle.
#[cfg(test)]
fn painted_baselines(paragraph: &skia_safe::textlayout::Paragraph) -> alloc::vec::Vec<f32> {
    let mut top = 0.0f32;
    paragraph
        .get_line_metrics()
        .iter()
        .map(|m| {
            let line_top = top;
            top += m.height as f32;
            line_top + (m.ascent as f32 + 0.5).floor()
        })
        .collect()
}

/// Each line's painted baseline (the rule is on `painted_baselines`) and its row
/// `(top, advance)` ([`row_extent`]), from one read of the line metrics.
fn line_placement(
    paragraph: &skia_safe::textlayout::Paragraph,
) -> (alloc::vec::Vec<f32>, alloc::vec::Vec<(f32, f32)>) {
    let mut top = 0.0f32;
    paragraph
        .get_line_metrics()
        .iter()
        .map(|line| {
            let line_top = top;
            top += line.height as f32;
            let (row_top, row_bottom) = row_extent(line);
            (
                line_top + (line.ascent as f32 + 0.5).floor(),
                (row_top, (row_bottom - row_top).max(0.0)),
            )
        })
        .unzip()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_reversed_cluster_ink_ranges_have_no_glyphs() {
        let paragraph = LaidOutParagraph::from_simple_string(
            "é",
            24.0,
            Color::rgb(0, 0, 0),
            crate::LayoutDirection::Ltr,
        );
        assert!(!paragraph.cluster_ink(0..2).is_empty());
        for range in [0..0, 1..1, 2..2, core::ops::Range { start: 2, end: 1 }] {
            assert!(paragraph.cluster_ink(range).is_empty());
        }
    }

    /// The row band a caret is cut to comes from the kept line boxes, and
    /// equals what the row partition would answer, across scripts,
    /// directions, wrapping and truncation.
    #[test]
    fn the_caret_row_band_from_line_boxes_matches_the_row_partition() {
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        let corpus = [
            "The quick brown fox jumps over the lazy dog, office waffle fjord.",
            "שלום עולם, זהו טקסט בעברית עם מספרים 123 ופיסוק.",
            "mixed English עברית and العربية in one line 42",
            "emoji 😀👍🏽👨‍👩‍👧 and flags 🇩🇪🇯🇵 inline",
            "日本語のテキストと한국어 텍스트 mixed with Latin",
            "line one\nline two is longer\n\nline four",
            "",
            " ",
        ];
        let mut multi_row = 0;
        for text in corpus {
            for direction in [crate::LayoutDirection::Ltr, crate::LayoutDirection::Rtl] {
                for width in [f32::INFINITY, 240.0, 61.5] {
                    for (max_lines, ellipsis) in [(None, false), (Some(2), true)] {
                        let options = crate::ParagraphOptions {
                            max_lines,
                            ellipsis,
                            ..Default::default()
                        };
                        let p = engine.layout_with_paragraph_options(
                            text,
                            &TextStyle::plain(15.5, Color::rgb(0, 0, 0)),
                            width,
                            options,
                            direction,
                        );
                        let height = p.height();
                        let mut y = -10.0;
                        while y < height + 10.0 {
                            assert_eq!(
                                p.row_containing_y(y),
                                p.row_containing_y_from_rows(y),
                                "{text:?} width {width} y {y}"
                            );
                            y += 1.7;
                        }
                        multi_row += usize::from(p.rows().len() > 1);
                    }
                }
            }
        }
        assert!(multi_row > 20, "only {multi_row} wrapped paragraphs");
    }

    /// The row partition read a row at a time is the one read a character
    /// at a time: the same byte ranges and bands across scripts, directions,
    /// wraps inside a flag pair, tabs, invisible characters and every kind
    /// of line break, and it asks far less of the shape.
    ///
    /// A row's horizontal reach is the same too wherever each character has
    /// a box of its own. A character that shares its box with a neighbour (a
    /// flag's two halves, a letter and its combining mark) has none when
    /// asked alone, so the per-character reach stops short of it; the reach
    /// read by row covers it and is never narrower.
    #[test]
    fn rows_read_a_row_at_a_time_equal_rows_read_a_character_at_a_time() {
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(15.5, Color::rgb(0, 0, 0));
        let long = "The quick brown fox jumps over the lazy dog, office waffle fjord. ".repeat(12);
        // Each text, and whether every character in it has its own box.
        let corpus = [
            (long.as_str(), true),
            ("שלום עולם, זהו טקסט בעברית עם מספרים 123 ופיסוק.", true),
            ("mixed English עברית and more English words to wrap 42", true),
            ("日本語のテキストと한국어 텍스트 mixed with Latin and more 日本語", true),
            ("line one\nline two is longer\n\nline four", true),
            ("carriage\r\nreturns and\u{2028}separators\u{2029}and a\u{b}tab", true),
            ("tabs\tbetween\twords\t\tand   runs   of   spaces   at the wrap      ", true),
            ("   leading spaces and trailing   ", true),
            ("\n\n", true),
            ("", true),
            (" ", true),
            ("mixed English עברית and العربية in one line 42 then more", false),
            ("emoji 😀👍🏽👨‍👩‍👧 and flags 🇩🇪🇯🇵🇫🇷🇮🇹🇪🇸🇬🇧🇺🇸🇨🇦 inline 🇩🇪🇯🇵", false),
            ("zero\u{200b}width\u{200b}\u{200b}breaks a\u{301}nd joiners\u{200d}\u{2060}\u{feff}here", false),
        ];
        let (mut compared, mut multi_row, mut wider) = (0, 0, 0);
        for (text, own_boxes) in corpus {
            for direction in [crate::LayoutDirection::Ltr, crate::LayoutDirection::Rtl] {
                for width in [f32::INFINITY, 480.0, 240.0, 133.0, 61.5, 37.0, 21.0, 9.0] {
                    for (max_lines, ellipsis) in [(None, false), (Some(2), true)] {
                        let options = crate::ParagraphOptions {
                            max_lines,
                            ellipsis,
                            ..Default::default()
                        };
                        let p = engine
                            .layout_with_paragraph_options(text, &style, width, options, direction);
                        let (by_row, _) = p.build_rows_walking(true);
                        let (by_character, _) = p.build_rows_walking(false);
                        let place = |rows: &[Row]| -> Vec<_> {
                            rows.iter()
                                .map(|r| (r.range.clone(), r.top, r.height, r.left, r.width))
                                .collect()
                        };
                        let at = format!("{text:?} {direction:?} width {width} {max_lines:?}");
                        assert_eq!(place(&by_row), place(&by_character), "{at}");
                        for (row, character) in by_row.iter().zip(by_character.iter()) {
                            if own_boxes {
                                assert_eq!(row.ink, character.ink, "{at}");
                            } else if let Some((left, right)) = character.ink {
                                let reach = row.ink.expect("a reach by row too");
                                assert!(reach.0 <= left && reach.1 >= right, "{at}");
                            }
                            wider += usize::from(row.ink != character.ink);
                        }
                        compared += 1;
                        multi_row += usize::from(by_row.len() > 1);
                    }
                }
            }
        }
        assert!(
            multi_row > compared / 2,
            "only {multi_row} of {compared} wrapped"
        );
        assert!(wider > 0, "no text here has characters sharing a box");
        // A long wrapped paragraph: a few queries a row, not one a character.
        let p = engine.layout(&long, &style, 480.0, crate::LayoutDirection::Ltr);
        let (rows, by_row) = p.build_rows_walking(true);
        let (_, by_character) = p.build_rows_walking(false);
        assert!(rows.len() > 8, "{} rows", rows.len());
        assert!(
            by_row <= rows.len() * 4,
            "{by_row} queries for {} rows",
            rows.len()
        );
        assert!(
            by_row * 10 < by_character,
            "{by_row} by row, {by_character} by character"
        );
    }

    /// A caret past the last character gets the last row's band without
    /// the row partition, and the partition agrees.
    #[test]
    fn the_end_carets_row_band_matches_the_row_partition() {
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        let corpus = [
            "The quick brown fox jumps over the lazy dog, office waffle fjord.",
            "שלום עולם, זהו טקסט בעברית עם מספרים 123 ופיסוק.",
            "emoji 😀👍🏽👨‍👩‍👧 and flags 🇩🇪🇯🇵 inline",
            "tabs\tand  double  spaces   and trailing   ",
            "line one\nline two is longer\n\nline four",
            "ends with a break\n",
            "",
            " ",
        ];
        let mut answered = 0;
        for text in corpus {
            for direction in [crate::LayoutDirection::Ltr, crate::LayoutDirection::Rtl] {
                for width in [f32::INFINITY, 240.0, 61.5] {
                    for (max_lines, ellipsis) in [(None, false), (Some(1), true), (Some(2), true)] {
                        let options = crate::ParagraphOptions {
                            max_lines,
                            ellipsis,
                            ..Default::default()
                        };
                        let p = engine.layout_with_paragraph_options(
                            text,
                            &TextStyle::plain(15.5, Color::rgb(0, 0, 0)),
                            width,
                            options,
                            direction,
                        );
                        let end = text.len();
                        let fresh = p.line_box_for_byte(BytePos(end));
                        answered += usize::from(p.rows.get().is_none() && fresh.is_some());
                        // Building the partition must not change the answer.
                        let _ = p.rows();
                        assert_eq!(fresh, p.line_box_for_byte(BytePos(end)), "{text:?} {width}");
                    }
                }
            }
        }
        assert!(
            answered > 50,
            "only {answered} answered without the partition"
        );
    }

    #[test]
    fn placing_a_caret_does_not_build_the_row_partition() {
        use crate::{TextLayoutEngine, TextStyle};
        let p = TextLayoutEngine::new().layout_with_paragraph_options(
            "The quick brown fox jumps over the lazy dog, office waffle fjord.",
            &TextStyle::plain(15.5, Color::rgb(0, 0, 0)),
            120.0,
            crate::ParagraphOptions::default(),
            crate::LayoutDirection::Ltr,
        );
        let caret = p.caret_rect(BytePos(30));
        assert!(caret.size.height > 0.0);
        assert!(p.line_box_for_byte(BytePos(p.text.len())).is_some());
        assert!(
            p.rows.get().is_none(),
            "one row band needs no row partition"
        );
    }

    /// The line placement a shape keeps is the two walks it replaced, and a
    /// run's glyph outlines read through the remembered table are the ones
    /// read from the font.
    #[test]
    fn a_shape_keeps_the_line_placement_and_outlines_read_from_skia() {
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        for text in [
            "one line",
            "several words that wrap onto more than one line at this width",
            "first\nsecond\n\nfourth",
            "",
        ] {
            for size in [15.5, 17.0, 22.0] {
                let mut p = engine.layout_with_paragraph_options(
                    text,
                    &TextStyle::plain(size, Color::rgb(0, 0, 0)),
                    120.0,
                    crate::ParagraphOptions::default(),
                    crate::LayoutDirection::Ltr,
                );
                let (kept_baselines, kept_boxes) = {
                    let shape = p.native().expect("shaped");
                    (shape.painted_baselines.clone(), shape.line_boxes.clone())
                };
                let para = p.native_mut().expect("shaped");
                assert_eq!(kept_baselines, painted_baselines(para), "{text:?}");
                let boxes: Vec<_> = para
                    .get_line_metrics()
                    .iter()
                    .map(|line| {
                        let (top, bottom) = row_extent(line);
                        (top, (bottom - top).max(0.0))
                    })
                    .collect();
                assert_eq!(kept_boxes, boxes, "{text:?}");
            }
        }
        let font = skia_safe::Font::default();
        let face = GlyphOutlineFace::of(&font);
        let glyphs: Vec<skia_safe::GlyphId> = (0..400).chain([65_535, 3, 3]).collect();
        for _ in 0..2 {
            let read: Vec<_> = with_glyph_outlines(&font, face, |o| {
                glyphs.iter().map(|g| o.bounds(*g)).collect()
            });
            let direct: Vec<_> = glyphs
                .iter()
                .map(|g| {
                    font.get_path(*g)
                        .map(|path| path.compute_tight_bounds())
                        .filter(|rect| !rect.is_empty())
                })
                .collect();
            assert_eq!(read, direct);
        }
    }

    /// The one-pass glyph ink equals the per-character walk (asserted inside
    /// `capture_shaped_glyph_ink` under `cfg(test)`) across scripts,
    /// directions, wrapping, ligatures, combining marks, fallback fonts and
    /// truncation — and actually yields ink.
    #[test]
    fn one_pass_glyph_ink_matches_the_per_character_walk() {
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        let corpus = [
            "The quick brown fox jumps over the lazy dog, office waffle fjord.",
            "e\u{301}a\u{308}o\u{302}\u{323} cafe\u{301} nai\u{308}ve",
            "שלום עולם, זהו טקסט בעברית עם מספרים 123 ופיסוק.",
            "مرحبا بالعالم هذا نص عربي طويل للاختبار",
            "mixed English עברית and العربية in one line 42",
            "emoji 😀👍🏽👨‍👩‍👧 and flags 🇩🇪🇯🇵 inline",
            "日本語のテキストと한국어 텍스트 mixed with Latin",
            "tabs\tand  double  spaces   and trailing   ",
            "line one\nline two is longer\n\nline four",
            "co\u{ad}operate inter\u{ad}nation\u{ad}al\u{ad}isation un\u{ad}break\u{ad}able",
            "",
            " ",
        ];
        let mut with_ink = 0;
        for text in corpus {
            for direction in [crate::LayoutDirection::Ltr, crate::LayoutDirection::Rtl] {
                let simple = LaidOutParagraph::from_simple_string(
                    text,
                    17.0,
                    Color::rgb(0, 0, 0),
                    direction,
                );
                with_ink += usize::from(!simple.native().unwrap().glyph_ink.is_empty());
                for width in [f32::INFINITY, 240.0, 61.5] {
                    for (max_lines, ellipsis) in [(None, false), (Some(1), true), (Some(2), true)] {
                        let options = crate::ParagraphOptions {
                            max_lines,
                            ellipsis,
                            ..Default::default()
                        };
                        let p = engine.layout_with_paragraph_options(
                            text,
                            &TextStyle::plain(15.5, Color::rgb(0, 0, 0)),
                            width,
                            options,
                            direction,
                        );
                        with_ink += usize::from(!p.native().unwrap().glyph_ink.is_empty());
                    }
                }
            }
        }
        assert!(
            with_ink > 150,
            "the corpus must produce glyph ink: {with_ink}"
        );
    }

    #[test]
    fn from_simple_string_populates_skia_paragraph() {
        let p = LaidOutParagraph::from_simple_string(
            "ABC",
            14.0,
            Color::rgb(0, 0, 0),
            crate::LayoutDirection::Ltr,
        );
        assert!(
            p.native().is_some(),
            "from_simple_string must populate skia_paragraph"
        );
    }

    /// **`text_box_trim_insets` — the trimmed box centers on the cap band.**
    ///
    /// Band-aid-immune: the ground-truth cap band is derived INDEPENDENTLY from
    /// Skia's line + per-run style metrics, then we assert the reported insets
    /// (a) hug the cap-band top, (b) yield a trimmed height equal to the cap
    /// height, and (c) — the load-bearing property, invariant to the exact
    /// formula — place the trimmed box's CENTER exactly on the cap-band center.
    /// Exercised across line-height multipliers so the (top-stacked, asymmetric)
    /// leading is absorbed at every setting. Reverting the override to
    /// the trait default `(0.0, 0.0)` fails (a) and (c) at every non-1.0 lh and
    /// even at the natural box (cap-top ≈ 0.7px ≠ 0).
    #[test]
    fn text_box_trim_insets_center_the_box_on_the_cap_band() {
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        let mut asserted = false;
        for &lh in &[None, Some(1.0f32), Some(1.4), Some(2.0)] {
            let style = TextStyle::plain(13.5, Color::rgb(0, 0, 0));
            let opts = (crate::ParagraphOptions::default()).with_line_height(lh);
            let p = engine.layout_with_paragraph_options(
                "Feed Ag",
                &style,
                f32::INFINITY,
                opts,
                crate::LayoutDirection::Ltr,
            );
            let native_shape = p.native();
            let Some(para) = native_shape.as_deref() else {
                continue;
            };
            let lms = para.get_line_metrics();
            let Some(lm) = lms.first() else {
                continue;
            };
            let cap = lm
                .get_style_metrics(lm.start_index..lm.end_index)
                .iter()
                .map(|(_, m)| m.font_metrics.cap_height)
                .fold(0.0f32, f32::max);
            // A host without system fonts shapes cap == 0 → the method reports
            // no trim (documented degenerate path); skip such hosts. (`cap` is
            // a `fold(0.0, max)`, so it is never NaN — `<= 0.0` is total here.)
            if cap <= 0.0 {
                continue;
            }
            asserted = true;
            // w3-06 RE-POINT (not a weakening): the band is measured from the
            // baseline Skia PAINTS on, `floor(ascent + 0.5)` from the line's
            // top, not from the fractional metric it reports — the raster
            // witness `text_box_trim_insets_follow_the_painted_cap_band` is the
            // ground truth for that rule, and the box the caller trims is the
            // one the paragraph reports, so the height is its own.
            let full_h = p.intrinsic_size().height;
            let baseline = (lm.ascent as f32 + 0.5).floor();
            // Cap band in line-local coords (line top = 0): [baseline-cap, baseline].
            let cap_top = baseline - cap;
            let cap_center = cap_top + cap / 2.0;

            let (top, bottom) = p.text_box_trim_insets();
            assert!(
                top.is_finite() && bottom.is_finite() && top >= 0.0 && bottom >= 0.0,
                "lh={lh:?}: insets must be finite & non-negative, got ({top}, {bottom})",
            );
            // (a) trimmed box top hugs the cap-band top.
            assert!(
                (top - cap_top).abs() < 0.05,
                "lh={lh:?}: top_trim {top} must equal cap-top {cap_top}",
            );
            // (b) trimmed height == cap height (the cap→alphabetic box).
            let trimmed_h = full_h - top - bottom;
            assert!(
                (trimmed_h - cap).abs() < 0.05,
                "lh={lh:?}: trimmed height {trimmed_h} must equal cap height {cap}",
            );
            // (c) THE property: trimmed-box center coincides with cap-band
            // center — a Center-aligned leading glyph lands on the caps.
            let trimmed_center = top + trimmed_h / 2.0;
            assert!(
                (trimmed_center - cap_center).abs() < 0.05,
                "lh={lh:?}: trimmed-box center {trimmed_center} must equal \
                 cap-band center {cap_center} (the optical-align contract)",
            );
        }
        assert!(
            asserted,
            "no line-height case produced a shaped cap band — the witness \
             asserted nothing (font-less host?)",
        );
    }

    #[test]
    fn intrinsic_size_is_non_zero_for_non_empty_string() {
        let p = LaidOutParagraph::from_simple_string(
            "ABC",
            14.0,
            Color::rgb(0, 0, 0),
            crate::LayoutDirection::Ltr,
        );
        let s = p.intrinsic_size();
        // The shaper may produce zero width on font-fallback failures;
        // the height should still be positive because it derives from
        // the configured font size. We assert "at least one dimension is
        // positive" to accept hosts where the default font collection
        // shapes to zero glyph advance (e.g. CI without system fonts).
        assert!(
            s.width > 0.0 || s.height > 0.0,
            "intrinsic_size for non-empty string must be non-zero in at \
             least one dimension; got width={} height={}",
            s.width,
            s.height
        );
    }

    #[test]
    fn intrinsic_size_for_empty_paragraph_is_zero() {
        let p = LaidOutParagraph::new_empty();
        let s = p.intrinsic_size();
        assert_eq!(s.width, 0.0);
        assert_eq!(s.height, 0.0);
    }

    /// **`ink_bounds` — the glyph outlines, not the advance box and not the
    /// cap band.** A lining digit's ink spans the cap band (top at the cap
    /// height, bottom on the baseline) and sits INSIDE its advance box; a
    /// "1" is narrower than an "8"; nothing ink-less has an ink box.
    #[test]
    fn ink_bounds_measure_the_outlines() {
        crate::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        use crate::{TextLayoutEngine, TextStyle};
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(22.0, Color::rgb(0, 0, 0));
        let lay = |t: &str| {
            engine.layout_with_paragraph_options(
                t,
                &style,
                f32::INFINITY,
                Default::default(),
                crate::LayoutDirection::Ltr,
            )
        };

        // Ink-less input: the zero rect at the origin, finite.
        for t in ["", "   "] {
            assert_eq!(lay(t).ink_bounds(), Rect::default(), "{t:?} has no ink");
        }

        let eight = lay("8");
        let native_shape = eight.native();
        let Some(para) = native_shape.as_deref() else {
            return; // no Skia layout on this host: the advance-box default applies
        };
        let lm = para.get_line_metrics();
        let Some(line) = lm.first() else { return };
        let cap = line
            .get_style_metrics(0..usize::MAX)
            .iter()
            .map(|(_, m)| m.font_metrics.cap_height)
            .fold(0.0f32, f32::max);
        if cap <= 0.0 {
            return; // a host without system fonts (documented degenerate path)
        }
        // The PAINTED baseline (`painted_baselines`: line top + rounded
        // ascent), not `LineMetrics::baseline`, which R15's rounded 1.2 em
        // line box parts from the ascent (21.34 vs 22 painted at 22 px).
        let baseline = painted_baselines(para)[0];
        let ink = eight.ink_bounds();
        let advance = eight.intrinsic_size();
        assert!(
            ink.size.width > 0.0 && ink.size.height > 0.0,
            "an 8 has ink: {ink:?}"
        );
        // Bottom on the baseline, top at the cap height (a lining figure),
        // within the outline overshoot of a round glyph.
        let bottom = ink.origin.y + ink.size.height;
        assert!(
            (bottom - baseline).abs() < 0.8,
            "8 ink bottom {bottom} vs baseline {baseline}"
        );
        assert!(
            (ink.origin.y - (baseline - cap)).abs() < 0.8,
            "8 ink top {} vs cap top {}",
            ink.origin.y,
            baseline - cap
        );
        // Inside the advance box, and strictly narrower than it (side bearings).
        assert!(ink.origin.x > 0.0 && ink.origin.x + ink.size.width < advance.width);
        assert!(
            ink.size.height < advance.height,
            "the ink is not the line box"
        );
        // A "1" is narrower than an "8".
        assert!(lay("1").ink_bounds().size.width < ink.size.width);
        // A second glyph extends the box to the right by about one advance.
        let two = lay("88").ink_bounds();
        assert!((two.origin.x - ink.origin.x).abs() < 0.01);
        assert!(two.size.width > ink.size.width + advance.width * 0.5);
    }

    /// **`ink_bounds` predicts the painted pixels.** Each paragraph is
    /// painted (the same `Paragraph::paint` call `LaidOutParagraph::paint`
    /// makes) at a whole-pixel origin, at 1× and 2×, and its rendered ink box —
    /// measured sub-pixel from coverage normalised along the perpendicular
    /// scanline — matches the box
    /// `ink_bounds` reports, within what the rasterizer does to an outline
    /// (hinting / smoothing move an edge by up to half a device px here). The
    /// fractional `LineMetrics::baseline` is up to half a logical px off — a
    /// full device px at 2× — so this RED-s an ink box placed on it.
    #[test]
    fn ink_bounds_predict_the_rendered_ink() {
        use crate::{TextLayoutEngine, TextStyle};
        const RASTER_TOLERANCE: f32 = 0.6;
        // A faint pixel can be fully covered vertically but only partly
        // covered horizontally (the 13px Noto "1" has a subpixel-wide stem).
        // Divide an edge pixel by the peak coverage on its perpendicular
        // scanline before interpreting its darkness as an edge fraction.
        // The oracle reads only the raster, never the predicted ink box.
        let coverage_edges = |px: &[u8], side: usize| {
            let cov = |x: usize, y: usize| 1.0 - f32::from(px[(y * side + x) * 4 + 1]) / 255.0;
            let rows: alloc::vec::Vec<f32> = (0..side)
                .map(|y| (0..side).map(|x| cov(x, y)).fold(0.0, f32::max))
                .collect();
            let cols: alloc::vec::Vec<f32> = (0..side)
                .map(|x| (0..side).map(|y| cov(x, y)).fold(0.0, f32::max))
                .collect();
            let span = |vertical: bool, profile: &[f32], perpendicular: &[f32]| {
                let first = profile.iter().position(|v| *v > 0.04).unwrap();
                let last = profile.iter().rposition(|v| *v > 0.04).unwrap();
                let fraction = |at: usize| {
                    let (across, value) = (0..side)
                        .map(|across| {
                            let value = if vertical {
                                cov(across, at)
                            } else {
                                cov(at, across)
                            };
                            (across, value)
                        })
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .unwrap();
                    value / perpendicular[across]
                };
                (
                    first as f32 + 1.0 - fraction(first),
                    last as f32 + fraction(last),
                )
            };
            let (top, bottom) = span(true, &rows, &cols);
            let (left, right) = span(false, &cols, &rows);
            [top, bottom, left, right]
        };

        // Independent oracle controls: actual AA rectangles with a known
        // long edge and a subpixel-wide perpendicular extent. Raw darkness
        // underestimates an integer long edge by 0.75px at 1x. Exercise both
        // axes, fractional origins and device scales without a text metric.
        for vertical in [false, true] {
            for scale in [1.0f32, 2.0] {
                for across in [0.0f32, 0.25, 0.75] {
                    for along in [0.0f32, 0.25, 0.75] {
                        let rect = if vertical {
                            skia_safe::Rect::from_xywh(4.0 + across, 5.0 + along, 0.25, 9.0)
                        } else {
                            skia_safe::Rect::from_xywh(4.0 + along, 5.0 + across, 9.0, 0.25)
                        };
                        let side = 64usize;
                        let info = skia_safe::ImageInfo::new_n32_premul((64, 64), None);
                        let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
                        surface.canvas().clear(skia_safe::Color::WHITE);
                        surface.canvas().scale((scale, scale));
                        let mut paint = skia_safe::Paint::default();
                        paint
                            .set_color(skia_safe::Color::BLACK)
                            .set_anti_alias(true);
                        surface.canvas().draw_rect(rect, &paint);
                        let mut px = alloc::vec![0u8; side * side * 4];
                        assert!(surface.read_pixels(&info, &mut px, side * 4, (0, 0)));
                        let [top, bottom, left, right] = coverage_edges(&px, side);
                        let (got, want) = if vertical {
                            ([top, bottom], [rect.top * scale, rect.bottom * scale])
                        } else {
                            ([left, right], [rect.left * scale, rect.right * scale])
                        };
                        for (got, want) in got.into_iter().zip(want) {
                            assert!(
                                (got - want).abs() < 0.02,
                                "raster oracle: {rect:?} at {scale}x, edge {got} vs {want}"
                            );
                        }
                    }
                }
            }
        }

        let engine = TextLayoutEngine::new();
        // Line heights included: a taller line box parts `LineMetrics::baseline`
        // from the ascent Skia actually rounds, which is exactly where a box
        // built on the reported baseline drifts a whole logical px.
        for size in [11.0f32, 13.0, 15.5, 22.0] {
            let style = TextStyle::plain(size, Color::rgb(0, 0, 0));
            for (t, line_height) in [
                ("1", None),
                ("5", None),
                ("8", None),
                ("12", None),
                ("99+", None),
                ("NEW", None),
                ("8", Some(1.5f32)),
                ("99+", Some(1.5)),
                ("NEW", Some(2.0)),
            ] {
                let opts = (crate::ParagraphOptions::default()).with_line_height(line_height);
                let p = engine.layout_with_paragraph_options(
                    t,
                    &style,
                    f32::INFINITY,
                    opts,
                    crate::LayoutDirection::Ltr,
                );
                let native_shape = p.native();
                let Some(sk) = native_shape.as_deref() else {
                    return; // no Skia layout on this host
                };
                let ink = p.ink_bounds();
                if ink == Rect::default() {
                    return; // a host without system fonts shapes nothing
                }
                for scale in [1.0f32, 2.0] {
                    let side = 160usize;
                    let info =
                        skia_safe::ImageInfo::new_n32_premul((side as i32, side as i32), None);
                    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
                    surface.canvas().clear(skia_safe::Color::WHITE);
                    surface.canvas().scale((scale, scale));
                    let origin = (4.0f32, 5.0f32);
                    sk.paint(surface.canvas(), origin);
                    let mut px = alloc::vec![0u8; side * side * 4];
                    assert!(surface.read_pixels(&info, &mut px, side * 4, (0, 0)));
                    let [top, bottom, left, right] = coverage_edges(&px, side);
                    let want = |v: f32, o: f32| (o + v) * scale;
                    let checks = [
                        ("top", top, want(ink.origin.y, origin.1)),
                        (
                            "bottom",
                            bottom,
                            want(ink.origin.y + ink.size.height, origin.1),
                        ),
                        ("left", left, want(ink.origin.x, origin.0)),
                        (
                            "right",
                            right,
                            want(ink.origin.x + ink.size.width, origin.0),
                        ),
                    ];
                    for (edge, got, want) in checks {
                        assert!(
                            (got - want).abs() <= RASTER_TOLERANCE,
                            "{size}px lh={line_height:?} {t:?} at {scale}x: rendered ink \
                                 {edge} {got:.2} vs ink_bounds {want:.2} (device px)"
                        );
                    }
                }
            }
        }
    }

    /// **`text_box_trim_insets` reports the band the caps are PAINTED in.**
    ///
    /// The band is derived from the line's `ascent`, which is measured to the
    /// baseline Skia REPORTS; it paints on that baseline rounded to a whole
    /// logical px (`floor(baseline + 0.5)`, the same skew `ink_bounds` had to
    /// correct for). So the reported band can sit up to half a logical px — a
    /// whole device px at 2× — away from the ink, and a label centred on it
    /// inherits exactly that error.
    ///
    /// Capital-only strings: flat tops, no descender, so the painted ink IS the
    /// cap band and the raster is the oracle. Band-aid-immune — the ground
    /// truth is the rendered pixels, not a second copy of the formula.
    #[test]
    fn text_box_trim_insets_follow_the_painted_cap_band() {
        use crate::{TextLayoutEngine, TextStyle};
        const RASTER_TOLERANCE: f32 = 0.6;
        let engine = TextLayoutEngine::new();
        for size in [11.0f32, 13.0, 15.5, 22.0] {
            let style = TextStyle::plain(size, Color::rgb(0, 0, 0));
            for line_height in [None, Some(1.5f32)] {
                let opts = (crate::ParagraphOptions::default()).with_line_height(line_height);
                for t in ["HX", "EF", "TIL"] {
                    let p = engine.layout_with_paragraph_options(
                        t,
                        &style,
                        f32::INFINITY,
                        opts,
                        crate::LayoutDirection::Ltr,
                    );
                    let native_shape = p.native();
                    let Some(sk) = native_shape.as_deref() else {
                        return; // no Skia layout on this host
                    };
                    let (top, bottom) = p.text_box_trim_insets();
                    if top == 0.0 && bottom == 0.0 {
                        return; // a host whose font reports no cap metric
                    }
                    let height = p.intrinsic_size().height;
                    for scale in [1.0f32, 2.0] {
                        let side = 160usize;
                        let info =
                            skia_safe::ImageInfo::new_n32_premul((side as i32, side as i32), None);
                        let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
                        surface.canvas().clear(skia_safe::Color::WHITE);
                        surface.canvas().scale((scale, scale));
                        let origin = (4.0f32, 5.0f32);
                        sk.paint(surface.canvas(), origin);
                        let mut px = alloc::vec![0u8; side * side * 4];
                        assert!(surface.read_pixels(&info, &mut px, side * 4, (0, 0)));
                        let cov = |x: usize, y: usize| {
                            1.0 - f32::from(px[(y * side + x) * 4 + 1]) / 255.0
                        };
                        let rows: alloc::vec::Vec<f32> = (0..side)
                            .map(|y| (0..side).map(|x| cov(x, y)).fold(0.0, f32::max))
                            .collect();
                        let Some(first) = rows.iter().position(|v| *v > 0.04) else {
                            return; // nothing shaped on this host
                        };
                        let last = rows.iter().rposition(|v| *v > 0.04).unwrap();
                        let painted_top = first as f32 + 1.0 - rows[first];
                        let painted_bottom = last as f32 + rows[last];
                        let want_top = (origin.1 + top) * scale;
                        let want_bottom = (origin.1 + height - bottom) * scale;
                        for (edge, got, want) in [
                            ("cap top", painted_top, want_top),
                            ("baseline", painted_bottom, want_bottom),
                        ] {
                            assert!(
                                (got - want).abs() <= RASTER_TOLERANCE,
                                "{size}px lh={line_height:?} {t:?} at {scale}x: the painted \
                                 {edge} is {got:.2}, the trimmed box says {want:.2} (device px)"
                            );
                        }
                    }
                }
            }
        }
    }
    /// **The placement helper, through the REAL shaper: a centred label's caps
    /// land on the middle of its box.**
    ///
    /// The Skia arm of `openapp_paint::ParagraphPlacement` (the stub and
    /// measured arms live next to the blanket impl). Paint the paragraph at the
    /// origin the helper returns and measure the rendered ink: for a
    /// capital-only string the ink IS the cap band, so its centre must sit on
    /// the area's centre — within the half-logical-px the baseline snap cannot
    /// avoid. Centring the ADVANCE box instead lands visibly high, which is the
    /// whole reason the helper names its boxes.
    #[test]
    fn origin_in_centres_the_painted_cap_band() {
        use crate::{TextLayoutEngine, TextStyle};
        use openapp_geo::Alignment;
        use openapp_paint::{ParagraphPlacement, TextBox};
        let engine = TextLayoutEngine::new();
        for size in [11.0f32, 13.0, 15.5, 22.0] {
            let style = TextStyle::plain(size, Color::rgb(0, 0, 0));
            for t in ["HX", "EF"] {
                let p = engine.layout_with_paragraph_options(
                    t,
                    &style,
                    f32::INFINITY,
                    Default::default(),
                    crate::LayoutDirection::Ltr,
                );
                let native_shape = p.native();
                let Some(sk) = native_shape.as_deref() else {
                    return; // no Skia layout on this host
                };
                if p.text_box_trim_insets() == (0.0, 0.0) {
                    return; // a host whose font reports no cap metric
                }
                let area = Rect {
                    origin: Point::new(6.0, 7.0),
                    size: Size {
                        width: 90.0,
                        height: 34.0,
                    },
                };
                let area_centre = area.origin.y + area.size.height * 0.5;
                for scale in [1.0f32, 2.0] {
                    let painted_centre = |text_box| {
                        let o = p.origin_in(area, text_box, Alignment::Center);
                        let side = 160usize;
                        let info =
                            skia_safe::ImageInfo::new_n32_premul((side as i32, side as i32), None);
                        let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
                        surface.canvas().clear(skia_safe::Color::WHITE);
                        surface.canvas().scale((scale, scale));
                        sk.paint(surface.canvas(), (o.x, o.y));
                        let mut px = alloc::vec![0u8; side * side * 4];
                        assert!(surface.read_pixels(&info, &mut px, side * 4, (0, 0)));
                        let cov = |x: usize, y: usize| {
                            1.0 - f32::from(px[(y * side + x) * 4 + 1]) / 255.0
                        };
                        let rows: alloc::vec::Vec<f32> = (0..side)
                            .map(|y| (0..side).map(|x| cov(x, y)).fold(0.0, f32::max))
                            .collect();
                        let first = rows.iter().position(|v| *v > 0.04).expect("ink");
                        let last = rows.iter().rposition(|v| *v > 0.04).unwrap();
                        let top = first as f32 + 1.0 - rows[first];
                        let bottom = last as f32 + rows[last];
                        (top + bottom) * 0.5
                    };
                    // The rounding the snap cannot avoid, plus the sub-pixel
                    // edge estimate's own slack.
                    let tolerance = 0.5 * scale + 0.15;
                    let cap = painted_centre(TextBox::CapBand);
                    let want = area_centre * scale;
                    assert!(
                        (cap - want).abs() <= tolerance,
                        "{size}px {t:?} at {scale}x: the cap band's painted centre is {cap:.2}, \
                         the area's centre is {want:.2} (device px)"
                    );
                    // …and the box you name is the box that moves: centring the
                    // ADVANCE box instead puts the caps half the trim asymmetry
                    // away from the cap-band answer, `(top − bottom) / 2`. R15's
                    // half-leading line box re-centres the glyph block, so the
                    // sign is the face's, the shift is the rule (11px "HX" at
                    // 1×: 25.04 against 24.04).
                    let advance = painted_centre(TextBox::Advance);
                    let (trim_top, trim_bottom) = p.text_box_trim_insets();
                    let moved = (trim_top - trim_bottom) * 0.5 * scale;
                    assert!(
                        (advance - (cap + moved)).abs() <= tolerance,
                        "{size}px {t:?} at {scale}x: centring the advance box must move the \
                         caps by half the trim asymmetry ({moved:.2}) from the cap-band answer \
                         ({cap:.2}); they painted at {advance:.2}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod local_metric_api_types {
    use super::LaidOutParagraph;
    use openapp_geo::space::{Local, Point, Rect};
    #[test]
    fn paragraph_metric_inputs_and_outputs_are_local_in_this_backend() {
        let _: fn(&LaidOutParagraph, Point<Local>) -> Option<usize> = LaidOutParagraph::hit_test;
        let _: fn(&LaidOutParagraph, crate::BytePos) -> Rect<Local> = LaidOutParagraph::caret_rect;
        let _: fn(&LaidOutParagraph, core::ops::Range<usize>) -> Vec<Rect<Local>> =
            LaidOutParagraph::selection_rects;
        let _: fn(&LaidOutParagraph) -> Vec<Rect<Local>> = LaidOutParagraph::placeholder_rects;
    }
}

#[cfg(test)]
mod recorded_drawing_controls {
    use super::*;
    use openapp_geo::space::{Committed, Point};
    use openapp_paint::Painter as _;
    use openapp_paint::RecordedParagraph;
    fn image(
        paragraph: &LaidOutParagraph,
        mode: u8,
        origin: Point<Committed>,
        scale: f32,
    ) -> Vec<u8> {
        let surface = skia_safe::surfaces::raster_n32_premul((320, 128)).unwrap();
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        painter.scale(scale, scale);
        match mode {
            0 => painter.draw_paragraph(paragraph, origin),
            1 => painter.draw_recorded_paragraph(&paragraph.recorded(), origin),
            _ => painter.draw_recorded_paragraph_cached(paragraph.recorded(), origin),
        }
        assert_eq!(
            painter.glyph_count_since_frame_start(),
            paragraph.glyph_count()
        );
        let size = paragraph.intrinsic_size();
        assert_eq!(
            painter.fill_pixel_count_since_frame_start(),
            (size.width.abs().ceil() as u64) * (size.height.abs().ceil() as u64)
        );
        let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
        let mut rgba = vec![0; 320 * 128 * 4];
        let info = skia_safe::ImageInfo::new(
            (320, 128),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        assert!(surface.read_pixels(&info, &mut rgba, 320 * 4, (0, 0)));
        rgba
    }
    #[test]
    fn recorded_paragraph_matches_direct_pixels_for_shape_style_origin_scale_and_cached_replay() {
        for (text, size, color) in [
            ("Affi gy", 17.0, Color::rgb(20, 30, 40)),
            ("مرحبا", 22.0, Color::rgb(190, 30, 60)),
            ("漢字", 19.0, Color::rgb(0, 130, 40)),
        ] {
            let paragraph = LaidOutParagraph::from_simple_string(
                text,
                size,
                color,
                crate::LayoutDirection::Ltr,
            );
            let before = RecordedParagraph::recording_count_for_test();
            let recording = paragraph.recorded();
            for _ in 0..12 {
                assert!(recording.shares_recording_for_test(&paragraph.recorded()));
                assert!(recording.shares_recording_for_test(
                    &(<LaidOutParagraph as Paragraph>::recorded(&paragraph))
                ));
            }
            assert_eq!(
                RecordedParagraph::recording_count_for_test(),
                before + 1,
                "one recording per immutable canonical shape"
            );
            for scale in [1.0, 2.0] {
                for origin in [Point::new(5.0, 8.0), Point::new(12.25, 6.5)] {
                    let direct = image(&paragraph, 0, origin, scale);
                    assert!(
                        direct.chunks_exact(4).any(|p| p[3] > 0),
                        "real shaped glyph ink"
                    );
                    assert_eq!(
                        image(&paragraph, 1, origin, scale),
                        direct,
                        "uncached resource parity: {text}, {origin:?}, {scale}"
                    );
                    assert_eq!(
                        image(&paragraph, 2, origin, scale),
                        direct,
                        "cached resource parity: {text}, {origin:?}, {scale}"
                    );
                }
            }
            assert_eq!(
                RecordedParagraph::recording_count_for_test(),
                before + 1,
                "replays add no recording work"
            );
            let changed = LaidOutParagraph::from_simple_string(
                &format!("{text}!"),
                size + 3.0,
                Color::rgb(50, 60, 210),
                crate::LayoutDirection::Ltr,
            );
            let replacement = changed.recorded();
            assert!(!recording.shares_recording_for_test(&replacement));
            assert_eq!(
                RecordedParagraph::recording_count_for_test(),
                before + 2,
                "shape/style replacement has one fresh resource"
            );
            let origin = Point::new(5.0, 8.0);
            assert_ne!(
                image(&changed, 1, origin, 1.0),
                image(&paragraph, 1, origin, 1.0),
                "replacement is visible"
            );
            assert_eq!(
                image(&changed, 1, origin, 1.0),
                image(&changed, 0, origin, 1.0)
            );
        }
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_right_to_left_relayouts_for_test() {
    let _ = LaidOutParagraph::take_right_to_left_relayouts_for_test();
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_text::paragraph::caret_line_visits",
        Affinity::OwnerThread,
        &["openapp_text::paragraph::CARET_LINES_VISITED"],
        reset_caret_line_visits_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_text::paragraph::rtl_relayouts",
        Affinity::OwnerThread,
        &["openapp_text::paragraph::RIGHT_TO_LEFT_RELAYOUTS"],
        reset_right_to_left_relayouts_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_rtl_count_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        RIGHT_TO_LEFT_RELAYOUTS.with(|c| c.set(23));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_text::paragraph::rtl_relayouts"])
            .unwrap();
        assert_eq!(LaidOutParagraph::take_right_to_left_relayouts_for_test(), 0);
    });
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_caret_line_visits_for_test() {
    CARET_LINES_VISITED.with(|c| c.set(0));
}
#[test]
#[cfg(test)]
fn w606_registered_caret_line_slot_restores_actual_values() {
    CARET_LINES_VISITED.with(|c| c.set(17));
    let mut r = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut r, crate::__test_resets()).unwrap();
    r.reset_selected(&["openapp_text::paragraph::caret_line_visits"])
        .unwrap();
    assert_eq!(LaidOutParagraph::take_caret_lines_visited(), 0);
}

#[cfg(test)]
mod immutable_geometry_memo_tests {
    use super::*;
    #[test]
    fn geometry_queries_keep_exact_values_and_new_layouts_have_fresh_memos() {
        crate::test_font::install_test_font();
        let engine = crate::TextLayoutEngine::new();
        for text in [
            "",
            "   ",
            "8",
            "88",
            "gyp",
            "مرحبا שלום",
            "日本語\nภาษาไทย",
            "a long wrapped paragraph of numbers 12345",
        ] {
            for width in [60.0, 240.0] {
                for size in [12.0, 22.0] {
                    for glyph_paint in [
                        openapp_paint::GlyphPaint::FILL,
                        openapp_paint::GlyphPaint::stroke({
                            let mut sync_fixture = openapp_paint::Stroke::default();
                            sync_fixture.width = 3.0;
                            sync_fixture
                        })
                        .unwrap(),
                        openapp_paint::GlyphPaint::fill_and_stroke({
                            let mut sync_fixture = openapp_paint::Stroke::default();
                            sync_fixture.width = 3.0;
                            sync_fixture
                        })
                        .unwrap(),
                    ] {
                        let mut style = crate::TextStyle::plain(size, Color::rgb(0, 0, 0));
                        style.glyph_paint = glyph_paint;
                        let mut paragraph = engine.layout_with_paragraph_options(
                            text,
                            &style,
                            width,
                            Default::default(),
                            openapp_geo::LayoutDirection::Ltr,
                        );
                        assert!(paragraph.ink_bounds_cache.get().is_none());
                        assert!(paragraph.trim_insets_cache.get().is_none());
                        let bounds = paragraph.ink_bounds();
                        let trim = paragraph.text_box_trim_insets();
                        for _ in 0..32 {
                            assert_eq!(paragraph.ink_bounds(), bounds);
                            assert_eq!(paragraph.text_box_trim_insets(), trim);
                        }
                        // Force cold queries again: the warm results must equal the
                        // original glyph/line measurements, including blank fallback.
                        assert_eq!(paragraph.ink_bounds_cache.take(), Some(bounds));
                        assert_eq!(paragraph.trim_insets_cache.take(), Some(trim));
                        assert_eq!(paragraph.ink_bounds(), bounds);
                        assert_eq!(paragraph.text_box_trim_insets(), trim);
                    }
                }
            }
        }
        let style = crate::TextStyle::plain(22.0, Color::rgb(0, 0, 0));
        let short = engine.layout("8", &style, 240.0, openapp_geo::LayoutDirection::Ltr);
        let wide = engine.layout("8888", &style, 240.0, openapp_geo::LayoutDirection::Ltr);
        assert!(wide.ink_bounds().size.width > short.ink_bounds().size.width * 2.0);
    }
}
#[path = "paragraph/native_lines.rs"]
mod native_lines;
pub(crate) mod shape_slot;
pub use shape_slot::{set_shaped_paragraph_budget, shaped_paragraph_usage, ShapedParagraphUsage};
mod tab_geometry;

#[cfg(test)]
#[test]
fn cowriter_soft_breaks_retain_every_empty_line_source_range() {
    let engine = crate::TextLayoutEngine::new();
    let base = crate::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0));
    for (source, expected) in [
        ("one\u{2028}\u{2028}three", vec![0..6, 6..9, 9..14]),
        ("\u{2028}one", vec![0..3, 3..6]),
        ("one\u{2028}", vec![0..6, 6..6]),
        ("\u{2028}\u{2028}", vec![0..3, 3..6, 6..6]),
        ("one\n\nthree", vec![0..4, 4..5, 5..10]),
    ] {
        let shaped = engine.layout(source, &base, 500.0, crate::LayoutDirection::Ltr);
        assert_eq!(
            (0..shaped.line_count())
                .map(|i| shaped.line_range(i))
                .collect::<Vec<_>>(),
            expected,
            "source={source:?}"
        );
        for first_line in [-24.0, 24.0] {
            let shaped = engine.layout_with_paragraph_options(
                source,
                &base,
                500.0,
                (crate::ParagraphOptions::default()).with_first_line(first_line),
                crate::LayoutDirection::Ltr,
            );
            assert_eq!(
                (0..shaped.line_count())
                    .map(|i| shaped.line_range(i))
                    .collect::<Vec<_>>(),
                expected,
                "mapped source={source:?}, first_line={first_line}"
            );
        }
        let items = [crate::StyledLayoutItem::Text {
            text: source.into(),
            style: Default::default(),
        }];
        let shaped = engine.layout_styled_items(&items, &base, 500.0, crate::LayoutDirection::Ltr);
        assert_eq!(
            (0..shaped.line_count())
                .map(|i| shaped.line_range(i))
                .collect::<Vec<_>>(),
            expected,
            "styled source={source:?}"
        );
    }
}
