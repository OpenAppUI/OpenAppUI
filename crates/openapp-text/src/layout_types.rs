//! Pure layout value types + finiteness helpers, shared by BOTH shaper
//! backends (the real Skia `layout` module and the `not(feature = "skia")`
//! compile-parity stub — wasm compile-parity sweep).
//!
//! Everything here is plain data / pure compute with NO Skia edge, so it
//! compiles feature-free. The `layout` module (whichever backend is
//! active) re-exports these under its own path, keeping
//! `crate::layout::ParagraphOptions` etc. stable for the crate-root
//! re-exports and intra-crate consumers.

use openapp_geo::{Rect, Size};

/// Retained overflow behavior for otherwise unbreakable text. Native shaping
/// keeps original grapheme clusters and source indices in both modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverflowWrap {
    /// Preserve ordinary word boundaries, allowing an unbreakable word to overflow.
    #[default]
    Normal,
    /// Permit native grapheme fallback at the available width. This opt-in also
    /// permits the smallest native cluster when deriving minimum content width.
    Anywhere,
}
openapp_geo::reflexive_eq!(OverflowWrap);

/// Paragraph-level layout knobs threaded onto a single shape
/// pass via [`crate::TextLayoutEngine::layout_with_paragraph_options`].
///
/// These are PARAGRAPH-layout params (visible-line cap, last-line ellipsis,
/// inter-line line-height multiplier), NOT per-run [`crate::TextStyle`]
/// fields — so they ride this separate value rather than being bolted onto
/// the shared [`crate::TextStyle`] (which `TextArea` / `squiggle` depend on
/// staying bit-equivalent). The `Default` (all-`None`/`false`) is the
/// plain path: `build_skia_paragraph` makes no extra Skia call, so the
/// painted bytes + intrinsic size equal a layout without options.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ParagraphOptions {
    /// Opt-in native grapheme fallback; Normal preserves historical word overflow.
    pub overflow_wrap: OverflowWrap,
    /// Clamp the laid-out paragraph to at most `n` visible lines
    /// (`ParagraphStyle::set_max_lines`). `None` = no cap (the wrap is
    /// unbounded). The clamp materially shortens a long string's painted
    /// `fHeight`.
    pub max_lines: Option<usize>,
    /// `true` ⇒ append "…" to the truncated last line
    /// (`TruncationMode::Ellipsis` ⇒ `ParagraphStyle::set_ellipsis("…")`);
    /// `false` (the default) clips at the line box. Only meaningful in
    /// combination with a `max_lines` cap.
    pub ellipsis: bool,
    /// Inter-line spacing multiplier (the CSS `line-height` analogue /
    /// `TextStyle::set_height` + `set_height_override(true)`). `None` =
    /// inherit the font's natural metrics. Doubling it makes a multi-line
    /// paragraph materially taller.
    ///
    /// **Finiteness SSOT (phase6.4-airtight bug #18):** a non-finite OR
    /// non-positive value (`NaN` / `±Inf` / `0.0` / negative) is REJECTED to
    /// "no override" before it can reach Skia's `set_height` — see
    /// [`finite_positive_line_height`]. The builder
    /// (`openapp_widgets::Text::line_height`) and the engine guard
    /// (`build_skia_paragraph`) both route through that helper, so a
    /// poisoned multiplier can never produce a non-finite shaped height nor
    /// collide with the `0.0` cache discriminant.
    pub line_height: Option<f32>,
    /// **tab-stops v1** — horizontal tab-stop interval in logical px. When
    /// `Some(tw)` (finite, positive) and the text contains a `\t`, each tab
    /// advances the pen to the next multiple of `tw` from the line's start
    /// (`next_stop(x) = (⌊x/tw⌋ + 1) · tw` — a tab sitting exactly ON a stop
    /// advances a FULL `tw`, never 0). `None` (the default) renders each tab
    /// as one space, preserving source indices and avoiding a font-dependent
    /// missing-glyph box. Explicit stops retain their own gaps.
    ///
    /// **v2 wrap-aware contract:** stops are measured from each VISUAL
    /// row's own left origin. At `f32::INFINITY` width (the code-editor
    /// case, `LineShapeCache`'s tier) — or any finite width where no
    /// tab-bearing content soft-wraps — this is BYTE-IDENTICAL to the v1
    /// unwrapped-pen walk (the initial build IS that walk, and the no-wrap
    /// short-circuit returns it untouched). When a finite width DOES wrap a
    /// tabbed paragraph, a fixed-point iteration re-derives each tab gap
    /// from the row the gap actually landed on (see the "tab-stops
    /// wrap-aware iteration" section in the Skia backend): capped at
    /// `TAB_WRAP_MAX_REBUILDS` rebuilds and deterministic — on hitting
    /// the cap the LAST iteration's layout is ACCEPTED as-is (never loops,
    /// never panics). Recorded subset bound: the iteration engages only for
    /// resolved-LTR paragraphs (matching v1's LTR pen accumulation); an RTL
    /// paragraph keeps the v1 unwrapped-pen result.
    ///
    /// **Finiteness SSOT (mirroring `line_height`):** a non-finite OR
    /// non-positive value (`NaN` / `±Inf` / `0.0` / negative) is REJECTED to
    /// "no tab stops" before it can drive placeholder gap arithmetic — see
    /// [`finite_positive_tab_width`]. The engine gate and the cache-key
    /// discriminant encoder ([`tab_width_discriminant`]) both route through
    /// that helper, so a poisoned stop width can never produce non-finite
    /// gap geometry nor collide with a genuine discriminant.
    pub tab_width: Option<f32>,
    /// Signed first-visual-line delta from logical inline-start. Positive
    /// indents that line; negative makes it hang beyond following lines.
    /// Later visual lines retain the ordinary width. Default0 preserves the
    /// historical native build. Nonfinite values and signed zero normalize0
    /// at the shaping/cache boundary; the original authoring owner is retained.
    pub first_line: f32,
}

impl ParagraphOptions {
    /// Set the retained native overflow wrap policy.
    #[must_use]
    pub fn with_overflow_wrap(mut self, value: crate::OverflowWrap) -> Self {
        self.overflow_wrap = value;
        self
    }

    /// This value with [`Self::max_lines`] set to `max_lines`.
    #[must_use]
    pub fn with_max_lines(mut self, max_lines: Option<usize>) -> Self {
        self.max_lines = max_lines;
        self
    }

    /// This value with [`Self::ellipsis`] set to `ellipsis`.
    #[must_use]
    pub fn with_ellipsis(mut self, ellipsis: bool) -> Self {
        self.ellipsis = ellipsis;
        self
    }

    /// This value with [`Self::line_height`] set to `line_height`.
    #[must_use]
    pub fn with_line_height(mut self, line_height: Option<f32>) -> Self {
        self.line_height = line_height;
        self
    }

    /// This value with [`Self::tab_width`] set to `tab_width`.
    #[must_use]
    pub fn with_tab_width(mut self, tab_width: Option<f32>) -> Self {
        self.tab_width = tab_width;
        self
    }

    /// This value with [`Self::first_line`] set to `first_line`.
    #[must_use]
    pub fn with_first_line(mut self, first_line: f32) -> Self {
        self.first_line = first_line;
        self
    }
}

/// One shaping/cache normalization for the signed first-line input.
/// Canonical zero shares the exact old build/key for0, -0 and rejected values.
#[inline]
pub(crate) fn normalized_first_line(value: f32) -> f32 {
    if value.is_finite() && value != 0.0 {
        value
    } else {
        0.0
    }
}

/// **Finiteness SSOT (phase6.4-airtight bug #18).** Reject a non-finite OR
/// non-positive `line_height` multiplier to `None` ("no override" / the
/// font's natural metrics); pass a finite-positive multiplier through
/// unchanged.
///
/// This is the single source of truth the line-height fix routes through: the
/// engine guard (`build_skia_paragraph` before `set_height`), the engine's
/// `PaintCacheKey` discriminant encoder ([`line_height_discriminant`]), and
/// the widget builder (`openapp_widgets::Text::line_height`) all consult it.
/// Rejecting the value at the source dissolves BOTH defects the bug named:
///   * `set_height(NaN / +Inf / 0 / neg)` produced a non-finite / absurd
///     painted height — never reached, since the value is `None`;
///   * `NaN` and `0.0` collided to the SAME cache discriminant (`((m.max(0.0))
///     * 100.0).round() as u32` maps both → 0) — impossible, since `NaN` never
///     reaches the encoder.
///
/// Pure compute (no Skia / FFI / threads / FS), so it is miri-checkable —
/// `crates/openapp-text/tests/harden/harden_p64_line_height_discriminant_pure.rs`.
///
/// `#[doc(hidden)] pub` (the `ReplaceAllTransactionState` precedent): reachable
/// cross-crate for the widget cache-key SSOT + the behavioral/miri witnesses,
/// but off the documented public surface.
#[doc(hidden)]
#[inline]
pub fn finite_positive_line_height(line_height: Option<f32>) -> Option<f32> {
    line_height.filter(|m| m.is_finite() && *m > 0.0)
}

/// **Finiteness SSOT (phase6.4-airtight bug #18).** Encode a `line_height`
/// multiplier to its `PaintCacheKey` discriminant (`Some(mult.to_bits())` for a
/// finite-positive multiplier, `None` for the no-override / rejected path).
///
/// Routes the input through [`finite_positive_line_height`] FIRST, so a
/// `NaN` / `0.0` / negative / non-finite multiplier encodes to the `None`
/// no-override discriminant — never a `0` discriminant a naive `((m.max(0.0))
/// * 100.0).round()` would produce (which collided with a genuine `0.0`
/// override AND with itself across `NaN`/`0.0`). A finite-positive multiplier
/// encodes to a distinct non-`None` discriminant, so a re-spaced paragraph
/// does not ghost-collide with the default at the same `(text, width)`.
///
/// **Full-precision fold (B0).** Unlike the absolute-pixel key fields
/// (`font_size_centipx` / `max_width_centipx` / `tab_width_centi`, which
/// quantize to centi-pixels), `line_height` is a *multiplier* amplified by the
/// font size, so a sub-centi difference in the multiplier (e.g. `2.8907588`
/// vs `2.8946357`) produces a MATERIALLY different shaped height (320 vs 328
/// px at a 14 px font). A `× 100` round-to-centi therefore ghost-collided two
/// materially different re-spacings onto the SAME LRU slot. Folding the full
/// `f32` bit pattern (`to_bits`) makes the discriminant total and injective
/// over the finite-positive domain — distinct multipliers ALWAYS get distinct
/// keys. `to_bits` is `NaN`-safe here because `finite_positive_line_height`
/// has already stripped every `NaN` / `±Inf` / non-positive input to `None`
/// (so no two distinct-but-`==` bit patterns, nor a `-0.0`, ever reach it).
///
/// Both the engine-side encoder and the widget-side cache fingerprint consume
/// this so the two caches stay coherent. Pure compute (miri-checkable).
///
/// `#[doc(hidden)] pub` per the same rationale as
/// [`finite_positive_line_height`].
#[doc(hidden)]
#[inline]
pub fn line_height_discriminant(line_height: Option<f32>) -> Option<u32> {
    finite_positive_line_height(line_height).map(f32::to_bits)
}

/// **Finiteness SSOT (tab-stops v1, mirroring
/// [`finite_positive_line_height`]).** Reject a non-finite OR non-positive
/// `tab_width` (`NaN` / `±Inf` / `0.0` / negative) to `None` ("no tab
/// stops" — the byte-identical raw-U+0009 path); pass a finite-positive
/// stop width through unchanged.
///
/// This is the single source of truth the tab-stop feature routes through:
/// the engine gates ([`crate::TextLayoutEngine::layout_with_paragraph_options`] /
/// [`crate::TextLayoutEngine::layout_styled_items_with_options`] before any gap
/// arithmetic) and the `PaintCacheKey` discriminant encoder
/// ([`tab_width_discriminant`]) all consult it. Rejecting at the source
/// prevents BOTH failure classes the `line_height` precedent (phase6.4
/// bug #18) named:
///   * `next_stop(x)` over a `NaN` / `0.0` / `-1.0` interval would produce
///     non-finite or non-terminating gap geometry (a `0.0` interval divides
///     by zero; a negative one walks the pen BACKWARD) — never reached,
///     since the value is `None`;
///   * `NaN` and `0.0` would collide to the SAME cache discriminant (the
///     naive `((w.max(0.0)) * 100.0).round() as u32` maps both → 0),
///     cross-serving the LRU — impossible, since `NaN` never reaches the
///     encoder.
///
/// Pure compute (no Skia / FFI / threads / FS), so it is miri-checkable.
///
/// `#[doc(hidden)] pub` (the `ReplaceAllTransactionState` precedent):
/// reachable cross-crate for a widget-side cache-fingerprint SSOT + the
/// behavioral witnesses, but off the documented public surface.
#[doc(hidden)]
#[inline]
pub fn finite_positive_tab_width(tab_width: Option<f32>) -> Option<f32> {
    tab_width.filter(|w| w.is_finite() && *w > 0.0)
}

/// **Finiteness SSOT (tab-stops v1).** Encode a `tab_width` to its
/// `PaintCacheKey` discriminant (`Some(width × 100 rounded)` for a
/// finite-positive stop width, `None` for the no-tab-stops / rejected
/// path) — the exact [`line_height_discriminant`] shape.
///
/// Routes the input through [`finite_positive_tab_width`] FIRST, so a
/// `NaN` / `0.0` / negative / non-finite stop width encodes to the `None`
/// no-tab-stops discriminant — never the `0` a naive
/// `((w.max(0.0)) * 100.0).round()` would produce (which would collide
/// `NaN`↔`0.0` with each other and with itself). A finite-positive width
/// encodes to a distinct non-`None` discriminant, so a stop-aligned
/// paragraph does not ghost-collide with the default (or a differently
/// sized stop grid) at the same `(text, width)`.
///
/// Both the engine-side key stamping and any widget-side cache fingerprint
/// consume this so the two caches stay coherent. Pure compute
/// (miri-checkable).
///
/// `#[doc(hidden)] pub` per the same rationale as
/// [`finite_positive_tab_width`].
#[doc(hidden)]
#[inline]
pub fn tab_width_discriminant(tab_width: Option<f32>) -> Option<u32> {
    finite_positive_tab_width(tab_width).map(|w| (w * 100.0).round() as u32)
}

/// One item in a styled (N-run) layout flow: either a
/// styled text span (a `RichStyle` run) or an inline-block placeholder.
///
/// `layout_styled` builds a `Text`-only sequence from a styled model's runs;
/// the widget layout pass interleaves `Placeholder` items where an embedded
/// block sits between text spans. Under the `NoBlockRenderer` default `B`
/// the block type is uninhabited, so `Placeholder` is never emitted for plain
/// styled widgets.
///
/// `#[doc(hidden)] pub` per the same rationale as
/// [`crate::TextLayoutEngine::layout_styled`]: reachable cross-crate (the
/// widget layout pass + the behavioral witness construct it) but off the
/// documented surface and foreign-type-clean.
#[doc(hidden)]
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StyledLayoutItem {
    /// A styled text span. Its resolved run style is folded over the widget
    /// base style; unset fields inherit (per-field — a
    /// [`crate::RichStyle`]-sourced item never sets family/size/background/
    /// shift, preserving the original "family + size INHERIT, never per-run"
    /// rule for the shipped vocabulary while the seam admits vocabularies
    /// that DO override them).
    #[non_exhaustive]
    Text {
        /// The run's text.
        text: String,
        /// The run's resolved style, folded over the base at shape time.
        style: crate::resolved_style::ResolvedRunStyle,
    },
    /// An inline-block placeholder reserving `size.width × size.height` of
    /// line-box space (the block's intrinsic [`Size`] from
    /// `BlockRenderer::layout`). The framework paints the block into
    /// the rect [`crate::LaidOutParagraph::placeholder_rects`] reports for it.
    #[non_exhaustive]
    Placeholder {
        /// The block's intrinsic size.
        size: Size,
        /// Vertical alignment of the reserved box relative to the surrounding
        /// text line (plumbed to Skia's `PlaceholderStyle`). Defaults to
        /// [`PlaceholderVerticalAlign::Baseline`] (the box bottom on the
        /// baseline) for every block/tab placeholder.
        align: PlaceholderVerticalAlign,
        /// Distance, in logical px, from the box BOTTOM up to the
        /// object's own internal baseline — used ONLY under
        /// [`PlaceholderVerticalAlign::Baseline`] to shift the box DOWN so the
        /// payload's baseline rests on the text baseline (an inline equation).
        /// `None` (every existing block/tab placeholder) keeps the historical
        /// box-bottom-on-baseline placement. Sanitised at the Skia build site
        /// (non-finite → `None`, finite → clamped to `0.0..=height`); the other
        /// alignment modes ignore it.
        baseline_offset: Option<f32>,
    },
}

/// Constructors: each item is `#[non_exhaustive]`, so a caller outside this
/// crate builds it here and a new field is not a break.
impl StyledLayoutItem {
    /// A [`StyledLayoutItem::Text`] span of `text` in the resolved `style`.
    pub fn text(text: impl Into<String>, style: crate::resolved_style::ResolvedRunStyle) -> Self {
        Self::Text {
            text: text.into(),
            style,
        }
    }

    /// A [`StyledLayoutItem::Placeholder`] reserving `size`, on the baseline
    /// with its bottom edge (chain [`Self::with_align`] and
    /// [`Self::with_baseline_offset`]).
    pub fn placeholder(size: Size) -> Self {
        Self::Placeholder {
            size,
            align: PlaceholderVerticalAlign::Baseline,
            baseline_offset: None,
        }
    }

    /// The vertical alignment of a [`StyledLayoutItem::Placeholder`]; on a
    /// text item it is a bug, caught by a debug assertion.
    #[must_use]
    pub fn with_align(mut self, align: PlaceholderVerticalAlign) -> Self {
        match &mut self {
            Self::Placeholder { align: a, .. } => *a = align,
            other => debug_assert!(false, "with_align on {other:?}"),
        }
        self
    }

    /// The distance from a [`StyledLayoutItem::Placeholder`]'s bottom up to
    /// its own baseline (`None`: its bottom rests on the text baseline); on a
    /// text item it is a bug, caught by a debug assertion.
    #[must_use]
    pub fn with_baseline_offset(mut self, baseline_offset: impl Into<Option<f32>>) -> Self {
        match &mut self {
            Self::Placeholder {
                baseline_offset: b, ..
            } => *b = baseline_offset.into(),
            other => debug_assert!(false, "with_baseline_offset on {other:?}"),
        }
        self
    }
}

/// Vertical alignment of an inline placeholder box relative
/// to the surrounding text line — the framework mirror of Skia's
/// `PlaceholderAlignment` (the subset the inline-object seam plumbs).
///
/// [`Baseline`](Self::Baseline) is the [`Default`] (the box bottom sits on
/// the alphabetic baseline), so a placeholder that sets no alignment keeps
/// that placement. The other modes let
/// the app center or top/bottom-anchor a block (e.g. a tall equation) against
/// the line box.
///
/// `#[doc(hidden)] pub` per the same rationale as [`StyledLayoutItem`]:
/// reachable cross-crate for the widget layout pass + the behavioral witnesses,
/// but off the documented public surface.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PlaceholderVerticalAlign {
    /// The box bottom rests on the text's alphabetic baseline (the default).
    #[default]
    Baseline,
    /// The box is centered vertically on the line box's middle.
    Middle,
    /// The box top aligns with the line box top.
    Top,
    /// The box bottom aligns with the line box bottom.
    Bottom,
}

/// Per-line metrics, reported by walking a `LaidOutParagraph`'s
/// lines.
///
/// Carries the minimum the four method-form helpers (`hit_test`,
/// `caret_rect`, `selection_rects`, `line_range`) need: `byte_range` +
/// `bounds`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LineInfo {
    /// Byte range in the source text that this visual line spans.
    pub byte_range: core::ops::Range<usize>,
    /// Local-coordinate bounds of the line (origin + size).
    pub bounds: Rect,
}

/// UTF-8 byte offset → UTF-16 code-unit offset (Skia-textlayout's
/// `get_rects_for_range` index space — 2026-07-18 unit fix).
///
/// Skia's rect-range + glyph-position FFI counts UTF-16 CODE UNITS, not
/// UTF-8 bytes: identical for ASCII (the historical mask), silently wrong
/// for any multibyte scalar (`•` = 3 bytes / 1 unit — a byte range fed
/// straight through measured THREE bullets for one;
/// `behav_paragraph_byte_utf16_units`). A non-boundary byte counts the
/// units of every char fully before it (floor), matching the boundary
/// snaps the callers already apply. Clamps past-the-end offsets.
///
/// Pure `str` math (no backend types), so it lives HERE in the ungated
/// shared module rather than the Skia `paragraph` half — the crate-root
/// re-export must resolve under `not(skia)` too.
///
/// `#[doc(hidden)] pub`: exposed cross-crate ONLY for the
/// `fuzz_E_caret_unit_roundtrip` byte↔UTF-16 round-trip property
/// harness. Off the documented public surface — matches the
/// `line_box_for_byte` witness-exposure idiom.
#[doc(hidden)]
pub fn utf16_units_for_byte(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    let mut units = 0usize;
    let mut scanned = 0usize;
    for (i, ch) in text.char_indices() {
        scanned += 1;
        if i >= byte {
            record_scan(scanned);
            return units;
        }
        units += ch.len_utf16();
    }
    record_scan(scanned);
    units
}

/// UTF-16 code-unit offset → UTF-8 byte offset (the inverse of
/// [`utf16_units_for_byte`], for `get_glyph_position_at_coordinate`'s
/// return). A mid-scalar unit (the low surrogate of a supplementary-plane
/// char) floors to the char's START boundary, so the result is always a
/// valid char boundary. Clamps past-the-end offsets to `text.len()`.
///
/// `#[doc(hidden)] pub`: exposed cross-crate ONLY for the
/// `fuzz_E_caret_unit_roundtrip` byte↔UTF-16 round-trip property
/// harness. Off the documented public surface.
#[doc(hidden)]
pub fn byte_for_utf16_units(text: &str, units: usize) -> usize {
    let mut acc = 0usize;
    let mut scanned = 0usize;
    for (i, ch) in text.char_indices() {
        scanned += 1;
        if acc >= units {
            record_scan(scanned);
            return i;
        }
        // FLOOR (A4-20): a `units` that lands STRICTLY INSIDE this scalar
        // (the low-surrogate half of a supplementary-plane char) resolves
        // to the scalar's START boundary `i`, matching this function's
        // rustdoc contract and keeping the result a valid char boundary.
        // The pre-A4-20 loop only tested `acc >= units` AFTER folding the
        // whole scalar, so a mid-surrogate `units` overshot to the NEXT
        // boundary (ceil) — e.g. `byte_for_utf16_units("😀a", 1)` returned
        // `4` (start of `a`) instead of the documented `0` (start of `😀`).
        // Boundary-aligned `units` (the only kind the callers feed) is
        // unaffected: floor and ceil agree at every scalar boundary.
        if acc + ch.len_utf16() > units {
            record_scan(scanned);
            return i;
        }
        acc += ch.len_utf16();
    }
    record_scan(scanned);
    text.len()
}

/// Test-support hook: record that a UTF-16⇄byte conversion primitive
/// scanned `chars` source scalars. A no-op (fully elided) in production
/// builds; under `test`/`__test-support` it feeds the [`scan_probe`]
/// counter that the amortization witness reads. The local `scanned`
/// tallies in the conversion fns above are dead in production (this is a
/// no-op) and are optimized away.
#[inline(always)]
fn record_scan(_chars: usize) {
    #[cfg(any(test, feature = "__test-support"))]
    scan_probe::bump(_chars as u64);
}

/// Test-support scan counter for the UTF-16⇄byte conversion primitives.
///
/// Pins the amortization invariant: the paragraph line accessors must amortize
/// the per-line UTF-16↔byte conversion (build the map ONCE), not re-scan
/// the whole source text per line per call. A witness resets the counter,
/// drives many `caret_rect` / `line_range` calls on a large paragraph,
/// and asserts the total scanned-scalar count stays bounded by a small
/// multiple of the text length — independent of the call count.
#[cfg(any(test, feature = "__test-support"))]
pub mod scan_probe {
    use core::cell::Cell;

    thread_local! {
        static SCANNED: Cell<u64> = const { Cell::new(0) };
    }

    #[inline]
    pub(crate) fn bump(n: u64) {
        SCANNED.with(|c| c.set(c.get().saturating_add(n)));
    }

    /// Total scalars scanned by the conversion primitives (and the
    /// `super::Utf16ByteMap` builder) since the last [`reset`].
    pub fn scanned() -> u64 {
        SCANNED.with(Cell::get)
    }

    /// Reset the scan counter to zero.
    pub fn reset() {
        SCANNED.with(|c| c.set(0));
    }
}

/// One checkpoint per non-ASCII scalar in a [`Utf16ByteMap`]: the scalar's
/// start/end in BOTH index spaces. ASCII scalars need no checkpoint
/// (1 byte = 1 unit), so pure-ASCII text stores none.
// Only the Skia `paragraph` backend consumes the map; the `not(skia)`
// compile-parity stub never builds it.
#[cfg(feature = "skia")]
#[derive(Clone, Copy)]
struct Utf16Checkpoint {
    start_byte: usize,
    start_unit: usize,
    end_byte: usize,
    end_unit: usize,
}

/// Compact, bidirectional UTF-8-byte ⇄ UTF-16-code-unit index map for one
/// paragraph's source text.
///
/// The paragraph line accessors (`caret_rect`, `line_range`,
/// `line_box_for_byte`) convert Skia's UTF-16 `LineMetrics` indices to
/// bytes (and back) for EVERY line on EVERY call. Routing each conversion
/// through [`byte_for_utf16_units`] / [`utf16_units_for_byte`] re-scanned
/// the whole source text per line → O(lines × bytes) per caret blink on a
/// large single paragraph (a pasted log). This map is built ONCE per
/// paragraph (cached in `LaidOutParagraph`) and answers each conversion in
/// O(log k), where `k` = the number of NON-ASCII scalars — `0` for a
/// pure-ASCII paste, giving identity conversions with zero stored
/// checkpoints.
///
/// FLOOR semantics match [`byte_for_utf16_units`] / [`utf16_units_for_byte`]
/// exactly (a mid-scalar index resolves to the scalar's START), so routing
/// the accessors through the map is byte-identical to the direct calls for
/// every boundary-aligned input the callers feed.
#[cfg(feature = "skia")]
pub(crate) struct Utf16ByteMap {
    total_bytes: usize,
    total_units: usize,
    /// One entry per non-ASCII scalar, in ascending index order.
    checkpoints: Vec<Utf16Checkpoint>,
}

#[cfg(feature = "skia")]
impl Utf16ByteMap {
    /// Build the map from `text` in a single O(bytes) scan.
    pub(crate) fn build(text: &str) -> Self {
        let mut checkpoints = Vec::new();
        let mut unit = 0usize;
        let mut scanned = 0usize;
        for (i, ch) in text.char_indices() {
            scanned += 1;
            let ulen = ch.len_utf16();
            let blen = ch.len_utf8();
            if blen != 1 || ulen != 1 {
                checkpoints.push(Utf16Checkpoint {
                    start_byte: i,
                    start_unit: unit,
                    end_byte: i + blen,
                    end_unit: unit + ulen,
                });
            }
            unit += ulen;
        }
        record_scan(scanned);
        Self {
            total_bytes: text.len(),
            total_units: unit,
            checkpoints,
        }
    }

    /// UTF-8 byte offset → UTF-16 unit offset (FLOOR), identical to
    /// [`utf16_units_for_byte`] on the same text.
    pub(crate) fn units_for_byte(&self, byte: usize) -> usize {
        let byte = byte.min(self.total_bytes);
        // The last non-ASCII scalar that STARTS at or before `byte`.
        let idx = self.checkpoints.partition_point(|c| c.start_byte <= byte);
        if idx == 0 {
            // Pure-ASCII prefix before the first non-ASCII scalar (or none
            // at all): 1 byte = 1 unit.
            return byte;
        }
        let cp = self.checkpoints[idx - 1];
        if byte < cp.end_byte {
            // `byte` lands inside this non-ASCII scalar → FLOOR to its start.
            cp.start_unit
        } else {
            // In the ASCII run after this scalar: 1 byte = 1 unit onward.
            cp.end_unit + (byte - cp.end_byte)
        }
    }

    /// UTF-16 unit offset → UTF-8 byte offset (FLOOR), identical to
    /// [`byte_for_utf16_units`] on the same text.
    pub(crate) fn byte_for_units(&self, units: usize) -> usize {
        if units >= self.total_units {
            return self.total_bytes;
        }
        let idx = self.checkpoints.partition_point(|c| c.start_unit <= units);
        if idx == 0 {
            return units; // pure-ASCII prefix
        }
        let cp = self.checkpoints[idx - 1];
        if units < cp.end_unit {
            // `units` lands inside this scalar's surrogate span → FLOOR.
            cp.start_byte
        } else {
            cp.end_byte + (units - cp.end_unit)
        }
    }
}

/// **One character's painted box and writing direction**,
/// answered by `LaidOutParagraph::char_box` from the SAME geometry the paint,
/// the caret and the hit test read (Skia's text boxes before the synthetic
/// frontier, the synthetic glyph table past it).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CharBox {
    /// The glyph's ink box, paragraph-local (`Tight` width / height) —
    /// typed `Local` like every paragraph rect.
    pub rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    /// The character was shaped right-to-left: its resolved UAX #9 level is
    /// odd under the paragraph's base — neutrals included, exactly as they
    /// were painted. Its LEADING edge is `rect`'s right edge.
    pub rtl: bool,
}
