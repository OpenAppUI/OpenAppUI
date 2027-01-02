//! Text subsystem: text models, carets and selection, IME composition,
//! paragraph shaping and layout, rich text and rich documents.
//!
//! - **Models.** [`TextModel`] is the editable-text contract; [`GapBuffer`] is
//!   the plain model, [`StyledString`] the styled one ([`StyledTextModel`]),
//!   and [`EditHistory`] the opt-in undo wrapper. [`RichDocModel`] is the
//!   block-structured document model behind `RichDocArea`.
//! - **Layout.** [`TextLayoutEngine`] shapes a [`TextStyle`] (or styled runs)
//!   into a [`LaidOutParagraph`], which answers hit tests, caret rectangles,
//!   selection rectangles and line queries. [`LineShapeCache`] shapes line by
//!   line for code-editor-sized buffers.
//! - **Fonts.** [`FontCollection`] carries the app's font policy: bundled
//!   faces, family aliases, codepoint-range fallback chains and the locale
//!   that orders the Han chain. The shaper reads all of it once the collection
//!   is handed to an engine ([`TextLayoutEngine::with_font_collection`]) or
//!   installed app-wide ([`install_font_collection`]).
//!
//! Every shaped paragraph implements the [`openapp_paint::Paragraph`]
//! rendering contract, so painters draw it without knowing how it was shaped.

#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// P2.2: TextModel trait + reference impl + undo wrapper.
pub mod edit_history;

pub mod error;
/// The one coalescing + capacity undo policy shared by
/// `EditHistory`, `StyledString` and `DocHistory` (crate-internal SSOT).
pub(crate) mod undo_policy;

// CodeArea scaffold follow-on: the gap-buffer TextModel backend — the
// first non-contiguous impl of the ARCH §9.1 trait surface (owned
// version/composition state, chunked grapheme walks, Cow-honest slices).
pub mod gap_buffer;

pub mod grapheme;
pub mod model;

// p6-01 (Phase 6): the `StyledTextModel` rich-text trait root — a
// non-breaking ADDITIVE supertrait over `TextModel` (ARCH §9.10, D1:
// concrete `BytePos`, no associated `Pos`). Hosts `BoundaryInsertionStyle`
// + the `DynStyledTextModel` (`Box<dyn Any>`) escape hatch.
pub mod styled_model;

// p6-02 (Phase 6): the framework-default concrete styled model (D2b/D9) —
// `RichStyle` (the default run-style payload) + `StyledString` (the
// run-list-over-`String` model `impl StyledTextModel<Style = RichStyle>` +
// `impl TextModel`, with run-merge / grapheme-alignment invariants and
// style-aware snapshot undo). The default target for `RichTextField` /
// `RichTextArea`, the HTML normalizer, and the bold/italic shortcuts.
pub mod rich_style;

mod run_style_fields;
pub use run_style_fields::{RunStyleField, RunStyleFields};
pub mod styled_string;

// p6-06 (Phase 6): the portable HTML-paste normalizer (DECISIONS D2a/D10) —
// `normalize_html(&str) -> StyledString`, a hand-rolled single-pass cruft
// scanner (NO HTML-parser dependency) that strips Office / browser cruft
// (`<!--StartFragment-->` envelopes, `<o:p>`/`<o:*>` Office tags, HTML +
// conditional comments, `<style>`/`<script>` blocks, `mso-*` + presentational
// CSS) and maps surviving inline tags + the D9 CSS subset to `RichStyle` runs.
// Homed HERE (not `openapp-platform`) so the graph stays acyclic — D2a; the
// rich-text paste branch in `openapp-widgets` calls this on the raw bytes
// `Clipboard::get_html()` yields. TOTAL / panic-free (attacker-influenced
// input).
mod html_tags;
pub mod normalize_html;

// Card V5 / peer G113 engine half: the ONE clipboard-transfer codec for every
// text model — the EXPORT counterpart to `normalize_html`'s import. Homed here
// (platform-free) so the widget tier calls `TextTransfer::from_*` for the
// payload STRINGS and performs the `Clipboard` transport itself.
pub mod transfer;

// p6-07 (Phase 6): the spell-check provider surface (ARCH §9.12, DECISIONS
// D3/D4/D5/D6). Declared UNCONDITIONALLY — the feature-free surface
// (`SpellCheckProvider` / `WordVerdict` / `SpellCheckStore` / `NoOpSpellChecker`,
// D5) compiles on every platform with the `spellcheck` feature OFF (it names no
// `objc2` symbol), so the public API never forks; only the macOS
// `NSSpellCheckerProvider` (D3) + the optional `objc2` / `openapp-async` worker
// edges are gated by `#[cfg(all(target_os = "macos", feature = "spellcheck"))]`
// inside the module. No new crate (D4 — `openapp-spellcheck` reconciled away).
pub mod spellcheck;

// p6-08 (Phase 6): the spell-check RUNTIME / worker (ARCH §9.12 §13.3, DECISIONS
// D3/D5). The feature-FREE surface (`MisspelledSpan` / `SquiggleSignal` /
// `scan_misspellings` / `SquiggleSink` / `apply_pending` / the one-time install
// trace) compiles on every platform with the `spellcheck` feature OFF so the
// downstream widget wiring carries no `#[cfg]` clutter; only the
// `openapp_async`-driven `spawn_spellcheck_pass` worker spawn is feature-gated.
pub mod spellcheck_worker;

// Shared paragraph invalidation, scheduling and versioned spell results.
pub mod spell_session;

// P2.5: Caret pipeline + multi-cursor primitive + TextModelId arena.
pub mod caret;

// P2.7: `Findable` trait + `FindOptions` (ARCH §9.9). Trait shape
// only — concrete `impl Findable for TextField` / `TextArea` lands in
// P2.10 alongside the `FindBar` widget that consumes it. P2.7's
// `TextField::find_options(...)` builder method consumes the
// `FindOptions` struct only; no impl block here.
pub mod findable;

// P2.3 / P2.4 / P1.6.5 modules — the shaping/geometry half. The default-on
// `skia` feature selects the REAL skia-textlayout backend; a
// `--no-default-features` build (wasm compile-parity sweep; the
// the retired openapp-layout `layout-ctx` precedent) path-swaps each module for a
// same-named compile-parity STUB (total, panic-free, degenerate geometry)
// so downstream consumers — `openapp-widgets` above all — compile
// unmodified. The pure value types + finiteness helpers both backends
// share live in `layout_types` (ungated).
// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
#[cfg(feature = "skia")]
mod font_collection;

mod ellipsis;
#[cfg(not(feature = "skia"))]
#[path = "font_collection_stub.rs"]
mod font_collection;
mod layout_types;
pub use layout_types::OverflowWrap;
mod paragraph_tabs;
pub use paragraph_tabs::{ParagraphTabEdit, ParagraphTabs, TabAlignment, TabLeader, TabStop};
mod memo_eq_impls;
#[cfg(feature = "skia")]
mod native_emission;
#[cfg(feature = "skia")]
mod native_projection_geometry;
#[cfg(feature = "skia")]
mod source_projection;

// phase6.3 p63-09: host font-family enumeration (FontPicker font source).
#[cfg(feature = "skia")]
mod font_enum;

#[cfg(not(feature = "skia"))]
#[path = "font_enum_stub.rs"]
mod font_enum;

// G117: app-wide FontCollection install consulted by every TextLayoutEngine::new().
#[cfg(feature = "skia")]
mod fonts;

#[cfg(feature = "skia")]
mod font_install;
#[cfg(not(feature = "skia"))]
#[path = "font_install_stub.rs"]
mod font_install;
#[cfg(feature = "skia")]
mod hit_test;
#[cfg(not(feature = "skia"))]
#[path = "hit_test_stub.rs"]
mod hit_test;
#[cfg(feature = "skia")]
mod layout;
#[cfg(not(feature = "skia"))]
#[path = "layout_stub.rs"]
mod layout;
#[cfg(feature = "skia")]
mod paragraph;
#[cfg(not(feature = "skia"))]
#[path = "paragraph_stub.rs"]
mod paragraph;

// Phase 8 / IE2 inline-object engine value types (InlineObject / measure cache
// / ObjectParagraph). Pure over the crate vocabulary + openapp-geo — compiles
// against EITHER backend (it wraps the cfg-switched `LaidOutParagraph`), so no
// stub twin; only the shaping engine method (`layout_styled_with_objects`) is
// stubbed.
mod inline_object;

// Pure LaidOutParagraph-method consumer — compiles against EITHER backend.
mod selection_rects;

mod style;

// The ONE model<->display offset map (case fold / password mask) — tt-3.
mod display_map;

// Synthetic geometry for the multi-script paragraph TAIL Skia's rect
// enumeration drops (the wrap-truncation cascade). Consumed by `paragraph`'s
// query helpers + built by `layout` — Skia-backend-internal, no stub twin.
#[cfg(feature = "skia")]
mod synthetic_geometry;

// p5i18n-18 (C6/B1): UAX-9 first-strong paragraph base-direction inference.
// Homed here (R4 — Layer 4, where the `build_skia_paragraph` consumer lives);
// `openapp-i18n` re-exports it as `openapp_i18n::bidi::paragraph_direction`.
pub mod bidi;

// CodeArea SCAFFOLD (two-tier text-surface architecture, CoWriterOA dogfood):
// line-oriented layout (LineIndex / LineShapeCache / visible_lines — the
// code-editor tier's engine, per-LINE shaping vs the field tier's per-model
// shaping) + the public range-decoration vocabulary (Decoration — the
// spell-check squiggle concept generalized; spellcheck stays untouched and
// becomes a client in a follow-on).
pub mod decoration;

// Shapes via `TextLayoutEngine` / `LaidOutParagraph` — compiles against
// EITHER backend (real Skia or the `not(skia)` compile-parity stub).
pub mod line_layout;

/// Block-tier document model — the RichDocArea (document-editor) tier:
/// styled paragraphs with stable [`rich_doc::BlockId`]s and per-block
/// version counters. See the module docs for the tier table.
pub mod rich_doc;

/// Block-tier layout: per-block shape cache + y-offset stack over a
/// [`rich_doc::RichDocModel`] ([`LineShapeCache`]'s mirror one tier up).
pub mod doc_layout;

/// Block-tier undo/redo: snapshot stacks with deterministic typing
/// coalescence over a [`rich_doc::RichDocModel`].
pub mod doc_history;

/// Pagination P2 — the page/column carving engine over a
/// [`doc_layout::DocLayoutIndex`]: document → pages → columns, with paragraphs
/// split at line boundaries. See the module docs for the units decision (pt ==
/// logical px, 1:1) and the output contract.
pub mod doc_page_layout;

pub use decoration::{Decoration, DecorationKind, UnderlineStyle};
pub use doc_history::{
    DocEditState, DocGridSelection, DocHistory, DocHistoryCheckpoint, DocHistorySnapshot,
    SnapshotSource,
};
mod doc_transaction;
pub use doc_layout::{
    BlockLayout, BlockLayoutKind, DocEmbedEvent, DocEmbedRenderer, DocFieldLabels,
    DocFieldOccurrence, DocFieldUnresolvedReason, DocFieldValue, DocLayoutIndex, DocObjectRenderer,
    DocPreeditFieldObjects, DocPreparationError, DocPrintedPage, DocRelativePageValue,
    EmbedRendererRegistry, FieldPreparationError, FirstLineSlot, ParagraphBoundary,
    PreparedCellBorderSegment, PreparedCellSpan, PreparedDocDestination, PreparedDocField,
    PreparedDocFieldInputs, PreparedDocFields, PreparedParagraphTransition, TableCellLayout,
    TableCellParaLayout, TableRowLayout, TypedDocEmbedRenderer, BREAK_BLOCK_HEIGHT,
    EMBED_FALLBACK_HEIGHT, INLINE_OBJECT_AX_LABEL, LIST_INDENT, RULE_BLOCK_HEIGHT,
    TABLE_CELL_PADDING, TABLE_ROW_MIN_HEIGHT,
};
pub use doc_page_layout::{
    BlockSlice, DocNoteFragment, DocNoteLabel, DocNoteLayoutError, DocNoteLineWindow,
    DocPageLayout, DocPreparationToken, PageAssignment, PageRegionLayoutError,
};
pub use doc_transaction::{DocTransactionError, DocTransactionOutcome};
pub use line_layout::{visible_lines, HighlightSpan, LineIndex, LineShapeCache};
#[doc(hidden)]
pub use rich_doc::DocMoves;
pub use rich_doc::{
    AnchorError, AnchorGravity, AnchorId, AnchorState, BlockId, BookmarkError, CellCaret,
    CellParagraph, CharacterStyleBinding, CharacterStyleId, ColId, DocAddress, DocAmbientDefaults,
    DocBlock, DocBlockInsert, DocBlockInsertError, DocBlockKind, DocBlockPlacement,
    DocBoundarySide, DocBreak, DocBreakKind, DocCaret, DocCellBorder, DocCellBorders,
    DocCellInsets, DocCellProps, DocCellSide, DocCellStyleField, DocCellStyleFields,
    DocCellVerticalAlign, DocCharacterFamilyRelations, DocCharacterScope, DocCharacterStyle,
    DocCharacterStyleRef, DocCharacterStyleRelations, DocClipSlice, DocDefaultsOrigin, DocEmbed,
    DocEmbedPlacement, DocEmbedSizing, DocEndnotePlacement, DocFieldInteraction, DocFieldKind,
    DocFieldNumberFormat, DocFormat, DocFormatError, DocFormatScope, DocFormatValue, DocLinkTarget,
    DocListCounterPolicy, DocListDefinition, DocListLevel, DocNoteError, DocNoteId, DocNoteKind,
    DocNoteLayout, DocNoteNumbering, DocNotePolicy, DocNoteRestart, DocNoteSource, DocObjectError,
    DocOutline, DocOutlineEntry, DocPageCounter, DocPageNumberRestart, DocPageNumbering,
    DocPageReferenceDisplay, DocPageReferenceOptions, DocParagraph, DocParagraphBatch,
    DocParagraphDefaults, DocParagraphDefaultsBinding, DocParagraphEdit,
    DocParagraphFamilyRelations, DocParagraphStyle, DocParagraphStyleRef,
    DocParagraphStyleRelations, DocParagraphTabChange, DocParagraphTextError, DocPaste,
    DocReferenceProvenance, DocRegion, DocRegionSource, DocRootStoryBinding, DocRootStoryChoice,
    DocRootStoryPlan, DocRule, DocRunFormat, DocSectionBlankRegions, DocSectionBreak,
    DocSectionCounterStart, DocSectionError, DocSectionFirstRegionPage, DocSectionId,
    DocSectionNumbering, DocSectionProperties, DocSectionRegionChoice, DocSectionSource,
    DocSectionStoryBinding, DocSectionStoryPlan, DocSectionStorySource, DocSelection,
    DocStoredAnchor, DocStoredParagraphBreaks, DocStoredReference, DocStoredReferenceTarget,
    DocStoredSection, DocStoryOccurrence, DocStoryPlanError, DocStoryRetirement,
    DocStyleCombination, DocStyleError, DocStyleFamilyPlan, DocStyleFamilyResult, DocTable,
    DocTableBorderDefaults, DocTableBorderSegment, DocTableBoundary, DocTableDefaults,
    DocTableEdgeBorders, DocTableGeometry, DocTableSpacing, DocTableStyle, DocTableStyleLook,
    DocTableStyleRegion, DocTableStyleRule, DocTableStyleText, DocTargetGraph, DocTargetGraphError,
    DocTargetMapping, DocTextEdit, DocTextMove, FieldInsertError, FormatState, HeadingLevel,
    ListInstanceId, ListMarkerAlignment, ListMarkerGeometry, ListStyle, NumberStyle,
    PageBodyBoundary, PageColumn, PageColumnRule, PageColumns, PageRegionActivation,
    PageRegionBinding, PageRegionOverride, PageRegionRole, PageRegionSettings, PageRegionVariant,
    PageSetup, ParagraphFormatting, ParagraphIndents, ParagraphPagination, ParagraphProps,
    ParagraphSpacing, ParagraphStyleBinding, ParagraphStyleField, ParagraphStyleFields,
    ParagraphStyleId, PreparedDocClip, ReferenceError, RegionError, RegionId, RegionOccurrenceHint,
    RegionParagraphContent, ResolvedDocAddress, RichDocModel, RowId, RunEdit, RunFormat, SpanValue,
    StyledParagraphCell, TableSizing, TableStyleBinding, TableStyleId, MAX_COLUMN_COUNT,
    MAX_LIST_LEVEL, TABLE_COL_MIN_WIDTH,
};
pub use shared_rich_doc::{
    DocCommittedView, DocPreview, DocPreviewError, DocReview, DocReviewAppend, DocReviewDecision,
    DocReviewId, DocReviewStatus,
};

// Styled-shaping seam (two-tier text-surface architecture): apps bring
// their OWN run-style vocabulary to `layout_styled` by implementing
// `ShapedRunStyle`; `RichStyle` is the shipped default impl. Unlocks
// per-run family/size/background/baseline-shift (syntax highlighting,
// word-processor run styles) without touching `RichStyle`'s D9 semantics.
pub mod resolved_style;

pub use resolved_style::{ResolvedRunStyle, ScriptPosition, ShapedRunStyle};

// P2.2 re-exports (TextModel + UndoableTextModel + RangedTextAx +
// EditHistory + grapheme helpers + TextError).
pub use edit_history::EditHistory;

pub use error::TextError;

// Gap-buffer TextModel backend (CodeArea scaffold follow-on). Wrap in
// `EditHistory<GapBuffer>` for undo — the wrapper is fully generic.
pub use gap_buffer::GapBuffer;

pub use grapheme::{next_boundary, prev_boundary};
pub use model::{RangedTextAx, TextModel, UndoableTextModel};

mod publication;
mod shared_model;
pub use publication::{TextObservations, TextPublication, TextRevision, TextView};
pub(crate) use shared_model::offset_through_splice;
#[doc(hidden)]
pub use shared_model::{caret_through_splice, CaretSplice};
pub use shared_model::{SharedTextEdit, SharedTextModel, TextChange, TextChangeKind};

// p6-01 (Phase 6) re-export — the `StyledTextModel` rich-text trait root +
// `BoundaryInsertionStyle` + the `DynStyledTextModel` escape hatch (ARCH
// §9.10, D1). Additive over the v0.1 `TextModel` surface above.
pub use styled_model::{BoundaryInsertionStyle, DynStyledTextModel, StyledTextModel};

// p6-02 (Phase 6) re-export — the framework-default `RichStyle` payload +
// `StyledString` model (D2b/D9). Downstream crates (p6-04 layout, p6-05
// widgets, p6-06 normalizer) name `openapp_text::{RichStyle, StyledString}`.
mod authored_typography;

pub use authored_typography::{AuthoredLanguages, KerningPolicy, RunLanguageRole};
pub use rich_style::RichStyle;
pub use styled_string::{
    ObjectId, StyledSource, StyledSourceError, StyledString, OBJECT_REPLACEMENT,
};

// p6-06 (Phase 6) re-export — the portable HTML-paste normalizer (DECISIONS
// D2a/D10). Downstream `openapp-widgets` names `openapp_text::normalize_html`
// in the rich-text paste branch (prefer `Clipboard::get_html()` ->
// `from_utf8_lossy` -> `normalize_html` -> styled splice, falling back to the
// plain `get_text()` path).
pub use normalize_html::normalize_html;

// Card V5 re-export — the clipboard-transfer codec (`TextTransfer` value type +
// the `text/html` EXPORT functions). The widget tier builds a `TextTransfer`
// from its model and writes the `plain` / `html` strings through the platform
// clipboard; it never hand-builds html.
pub use transfer::{doc_clip_slice_to_html, styled_string_to_html, TextTransfer};

// p6-07 (Phase 6) re-export — the spell-check provider surface (ARCH §9.12,
// DECISIONS D3/D4/D5/D6). The feature-free surface (`SpellCheckProvider` /
// `WordVerdict` / `SpellCheckStore` / `NoOpSpellChecker`) is always present so
// downstream `dyn SpellCheckProvider` wiring (p6-08 worker, p6-09 menu) never
// feature-forks; only the real macOS backend is gated.
pub use spellcheck::{NoOpSpellChecker, SpellCheckProvider, SpellCheckStore, WordVerdict};

pub use openapp_platform_services::spellcheck::*;

// p6-08 (Phase 6) re-export — the spell-check runtime/worker surface. The
// feature-free types (`MisspelledSpan` / `SquiggleSignal` / `SquiggleSink` +
// `scan_misspellings` / `apply_pending` + the one-time install trace) are always
// present so the widget wiring never feature-forks; only `spawn_spellcheck_pass`
// (which names the `openapp_async` worker substrate) is gated.
pub use spell_session::{
    SpellSession, SpellSessionPass, SpellSessionResult, SpellTextChange, SpellingLanguageSpan,
    SpellingText,
};

#[cfg(feature = "spellcheck")]
pub use spellcheck_worker::spawn_spellcheck_pass;
pub use spellcheck_worker::{
    apply_pending, provider_install_trace_count, scan_misspellings, trace_provider_install,
    MisspelledSpan, SquiggleSignal, SquiggleSink,
};

// P2.5 re-exports — Caret + CursorPos + TextModelId per ARCH §9.3.
// `pack_text_model` is the Layer-4 → Layer-6 erasure shim used by
// widget `Widget::register_text_model` overrides per SA20 #1 / #2.
//
// P3.1.1 adds `CaretPos` + `BytePos` (the Phase 3.1 D1/D2 type-safe
// units newtypes; carriers for the caret-units bifurcation closure).
pub use caret::{
    install_default_text_model_registry_factory, pack_text_model, Affinity, BytePos, Caret,
    CaretPlacement, CaretPos, CursorPos, TextModelId,
};

// CodeArea scaffold — the UAX-29 word walks join the boundary-helper
// surface beside `next_boundary`/`prev_boundary` (word motion / ⌥⌫ /
// double-click word-select for any text surface).
pub use caret::{next_word_boundary, prev_word_boundary, word_range_at, word_range_for_click};

// P2.7 + P2.10 re-exports — `Findable` trait + `FindOptions` +
// `ReplaceAllTransaction` per ARCH §9.9 (post-P2.10 atomic foldback;
// the two SA19 §10 transaction methods + opaque
// `ReplaceAllTransaction` handle land in P2.10).
pub use findable::{
    FindMatch, FindOptions, FindParticipation, FindScope, Findable, ReplaceAllTransaction,
};

// P2.3 / P2.4 / P1.6.5 re-exports — resolve against EITHER backend (the
// path-swapped stub modules provide the same public names under
// `--no-default-features`).
pub use font_collection::FontCollection;

/// Validated font face accepted by FontCollection::register_font; paint owns decoding.
pub use openapp_paint::{Font, GlyphPaint};

// phase6.3 p63-09: host font-family enumeration (FontPicker font source).
pub use font_enum::available_font_families;

// G117: install an app-wide FontCollection consulted by every
// TextLayoutEngine::new() (the mechanism behind the umbrella
// `WidgetApp::with_font_collection`). See `font_install`.
pub use font_install::install_font_collection;

// G117 / D8: the install generation the widget-side measure memo reads to drop
// entries cached under a superseded font collection after a late install.
pub use font_install::font_install_generation;

// G117 __test-support: drive + inspect the install seam from witnesses (the
// memo-coherence invariant + clean-state reset). Skia-only (the stub install
// path carries no state to reset/inspect).
#[cfg(all(feature = "skia", any(test, feature = "__test-support")))]
pub use font_install::layout_started_for_test;

// Windows-port Wave 1 (dev-05): the bundled test font (see src/test_font.rs).
#[cfg(all(feature = "skia", any(test, feature = "__test-support")))]
pub mod test_font;

pub use hit_test::{hit_test_paragraph, hit_test_paragraph_placed};
pub use layout::{LineInfo, ParagraphOptions, TextLayoutEngine};

// phase6.4-airtight bug #18 — finiteness-SSOT line-height helpers. `#[doc(hidden)]`
// in `layout` (off the v0.1 public surface); re-exported so the widget cache-key
// fingerprint consumes the SAME reject/encode logic the engine guard uses, and
// the pure-compute / miri witness can drive them.
#[doc(hidden)]
pub use layout::{finite_positive_line_height, line_height_discriminant};
/// The line box every text run gets when no explicit line height is set, as a
/// multiple of the run's font size (owner ruling R15, NORMALISE: apps look the
/// same on every OS). A font's NATURAL line height is its own ascent + descent
/// (SF about 1.19 em, Noto Sans 1.36, Segoe UI 1.33, DejaVu Sans 1.16), so
/// deriving control heights from it made every text-bearing control a
/// different height per OS. 1.2 keeps macOS within a fraction of a pixel of
/// its natural layout. Backend-neutral (the skia-off build exports it too).
pub const NORMALISED_LINE_HEIGHT: f32 = 1.2;

// tab-stops v1 — finiteness-SSOT tab-width helpers, the exact
// `line_height` precedent above: `#[doc(hidden)]` in `layout` (off the
// v0.1 public surface); re-exported so a widget-side cache fingerprint
// consumes the SAME reject/encode logic the engine gate uses, and the
// behavioral witnesses can drive them.
#[doc(hidden)]
pub use layout::{finite_positive_tab_width, tab_width_discriminant};

// p6-04 (Phase 6) hidden re-export — the styled-layout item type the
// placeholder-capable `TextLayoutEngine::layout_styled_items` consumes. The
// p6-05 `RichTextField`/`RichTextArea` widgets (which interleave inline-block
// placeholders) + the p6-04 behavioral witness name it; `#[doc(hidden)]` keeps
// it off the documented v0.1 surface (like `TextLayoutEngine::layout_styled`).
#[doc(hidden)]
pub use layout::StyledLayoutItem;

// Phase 8 / IE2 (Phase 8) hidden re-exports — the inline-object engine surface
// the S3/S4 RichDocArea widget consumes: the placeholder vertical-alignment
// vocabulary, the per-object layout input, the version-keyed measure cache, and
// the shaped-paragraph wrapper with the typed object→rect accessor. All
// `#[doc(hidden)]` (off the documented v0.1 surface) like `layout_styled`.
/// The style context for [`DocObjectRenderer::measure`] — on the
/// documented public surface, since an app renderer names it in its `measure`
/// signature.
pub use inline_object::{ObjectMeasureCtx, ObjectPaintCtx};

#[doc(hidden)]
pub use inline_object::{InlineObject, ObjectMeasureCache, ObjectParagraph};
#[doc(hidden)]
pub use layout::PlaceholderVerticalAlign;

// Re-export typography enums hosted in `openapp-style` per Q33 / SA10
// (breaks the openapp-style ↔ openapp-text dep cycle). The order of
// the brace list is load-bearing for P2.3 AC #25 (verifier grep
// scans for `FontWeight ... FontStyle ... TextAlign` permutation).
#[rustfmt::skip]
pub use openapp_style::{FontWeight, FontStyle, TextAlign};

pub use paragraph::{
    set_shaped_paragraph_budget, shaped_paragraph_usage, LaidOutParagraph, ShapedParagraphUsage,
};

// `#[doc(hidden)]` witness-exposure: the byte↔UTF-16-unit conversion
// primitives, reachable ONLY for the Card E `fuzz_E_caret_unit_roundtrip`
// round-trip property harness. Off the documented v0.1 public surface.
// From `layout_types` (pure `str` math, backend-shared) so the export
// resolves under `not(skia)` too.
#[doc(hidden)]
pub use layout_types::{byte_for_utf16_units, utf16_units_for_byte};

// Card `w5-141c` — a character's painted box + writing direction (`LaidOutParagraph::char_box`).
pub use layout_types::CharBox;

// A4-17 witness-exposure: the UTF-16⇄byte conversion scan counter. Present
// only under `__test-support`; the amortization witness resets it, drives many
// `caret_rect`/`line_range` calls on a large paragraph, and asserts the total
// scanned-scalar count stays bounded by text length (not call count × lines).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use layout_types::scan_probe;

pub use display_map::{DisplayFold, DisplayMap};
pub use selection_rects::selection_rects;
pub use style::{TextDecoration, TextStyle, TextTransformExt};
mod shaping_key;
pub use shaping_key::ShapingKey;

/// Test-support observation of actual native paragraph construction work.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub mod shape_work {
    std::thread_local! {
        static BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        static WATCH: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
        static MATCHING: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    #[cfg(feature = "skia")]
    pub(crate) fn record(text: &str) {
        BUILDS.with(|count| count.set(count.get() + 1));
        if WATCH.with(|watch| watch.borrow().as_deref() == Some(text)) {
            MATCHING.with(|count| count.set(count.get() + 1));
        }
    }
    /// Observe native builds of this exact text without altering any cache.
    pub fn watch_text(text: &str) {
        WATCH.with(|watch| *watch.borrow_mut() = Some(text.to_owned()));
        MATCHING.with(|count| count.set(0));
    }
    /// Actual native builds of the watched text since watch_text/reset.
    pub fn watched_paragraphs_built() -> u64 {
        MATCHING.with(std::cell::Cell::get)
    }
    /// Number of native paragraphs built on this thread since reset.
    pub fn paragraphs_built() -> u64 {
        BUILDS.with(std::cell::Cell::get)
    }
    /// Start an observation interval; does not reset any cache or shape input.
    pub fn reset() {
        BUILDS.with(|count| count.set(0));
        MATCHING.with(|count| count.set(0));
        WATCH.with(|watch| watch.borrow_mut().take());
    }
}
#[cfg(feature = "skia")]
#[inline(always)]
pub(crate) fn record_shape_work(text: &str) {
    #[cfg(any(test, feature = "__test-support"))]
    shape_work::record(text);
    #[cfg(not(any(test, feature = "__test-support")))]
    let _ = text;
}

// p5i18n-18 (C6/B1): the resolved BiDi `Direction` + the UAX-9 first-strong
// `paragraph_direction` scanner. Re-exported via `openapp-i18n` (R4).
pub use bidi::{bidi_runs, first_strong, paragraph_direction};

// A36: the resolved two-variant direction is this crate's internal shape;
// every public face takes and returns `openapp_geo::LayoutDirection`.
pub(crate) use bidi::Direction;

pub(crate) use openapp_geo::LayoutDirection;

mod shared_rich_doc;
pub use shared_rich_doc::{DocSourceToken, SharedRichDocEdit, SharedRichDocModel};

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        #[cfg(feature = "skia")]
        font_install::register_resets(registry)?;
        #[cfg(feature = "skia")]
        paragraph::register_resets(registry)?;
        rich_doc::register_resets(registry)?;
        Ok(())
    })
}

/// Workspace-only native view interoperation; applications use typed preview commands.
#[doc(hidden)]
pub mod __private {
    use std::ops::Range;

    /// Data-only view of an accepted table fragment, shared by the native and
    /// the widget receipts (`openapp-widgets` implements it for its paged
    /// slices). Workspace plumbing: no application implements or names it.
    pub trait TableFragmentView {
        /// Original body row membership.
        fn original_rows(&self) -> Option<&Range<usize>>;
        /// Original header prefix repeated at this physical occurrence.
        fn repeated_rows(&self) -> Option<&Range<usize>>;
        /// Source-disjoint original cell windows in this physical fragment.
        fn cell_pieces(&self) -> Option<&[crate::doc_page_layout::TableRowPiece]>;
    }

    /// Install weak native view restoration hooks on the existing preview owner.
    /// This production inter-crate bridge is not an application observer API.
    pub fn install_doc_preview_hooks(
        preview: &mut crate::DocPreview,
        valid: std::rc::Rc<dyn Fn() -> bool>,
        restored: Box<dyn Fn()>,
    ) {
        preview.set_cancel_hooks(valid, restored);
    }
    /// Keep the native Drop navigation guard beside that same preview owner.
    /// Applications do not register cancellation callbacks through the umbrella.
    pub fn install_doc_preview_cancel_guard(
        preview: &mut crate::DocPreview,
        valid: std::rc::Rc<dyn Fn() -> bool>,
    ) {
        preview.set_cancel_guard(valid);
    }
}

#[cfg(test)]
mod cowriter_cluster_checks;

#[cfg(test)]
mod cowriter_table_source_checks;
// api-h1-census (public-API policy P6): the auto traits of the value types an
// app stores across threads are pinned here, in the defining crate, so a field
// that drops `Send` / `Sync` (an `Rc`, a `Cell`) fails this crate's build
// instead of silently breaking a downstream app.
const _: () = {
    const fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<TextStyle>();
};

pub use rich_doc::proofing::DocSearchSegment;

mod text_case;
pub use text_case::{DocCaseEdit, DocCasePolicy};

mod composition_range;

/// The hard line separators recognized by the text engine: LF, CR, Unicode
/// LINE SEPARATOR (U+2028), and PARAGRAPH SEPARATOR (U+2029). Single-line
/// consumers use this same predicate when replacing separators with spaces.
pub fn is_hard_break(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Map a unit-agnostic offset through a splice, saturating on overflow.
/// Positions in the removed closed interval collapse according to gravity;
/// positions strictly after it retain their distance from its end.
pub fn position_through_splice(
    offset: usize,
    at: usize,
    removed: usize,
    inserted: usize,
    gravity: AnchorGravity,
) -> usize {
    if offset < at {
        offset
    } else if offset > at.saturating_add(removed) {
        offset.saturating_sub(removed).saturating_add(inserted)
    } else {
        at.saturating_add(if gravity == AnchorGravity::After {
            inserted
        } else {
            0
        })
    }
}

mod line_projection;
pub use line_projection::{LineProjection, LineProjectionError};

pub mod diff;
pub use diff::{
    compare_lines, DiffComparison, DiffError, DiffHunk, DiffOptions, DiffRow, DiffWhitespace,
};

mod document;
pub use document::{TextDocument, TextSavepoint};
