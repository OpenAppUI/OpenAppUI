//! [`CodeArea`] — a virtualized code editor that lays out, shapes and paints
//! one line at a time, so its cost follows the visible lines rather than the
//! buffer.
//!
//! # Lines, not paragraphs
//!
//! [`TextArea`](crate::text_area::TextArea) and `RichTextArea` shape their
//! whole model into one paragraph and reshape it when the content changes —
//! right for fields and comment boxes, too slow for an editor over a
//! 100,000-line buffer. `CodeArea` instead lays text out on a uniform
//! `line_height` grid, memoizes each line's shaping by content
//! ([`openapp_text::LineShapeCache`]), and only ever shapes or paints the
//! visible window ([`openapp_text::visible_lines`]).
//!
//! The model is a plain [`TextModel`] (flat, byte-addressed text):
//! `openapp_text::GapBuffer` and `EditHistory<openapp_text::GapBuffer>` work
//! out of the box. Language
//! features — syntax trees, a language server, folding — belong to the app.
//!
//! # What it does
//!
//! - Owns its viewport: the widget fills its constraints and scrolls
//!   internally (wheel, scrollbar, caret-follow, and dragging a selection past
//!   an edge); do not wrap it in a `ScrollArea`.
//! - Line-number gutter ([`CodeArea::gutter`]).
//! - Caret and selection: click to place, drag to select, double-click for a
//!   word, triple-click for a line, Shift-extended motion, typing, Backspace,
//!   Delete and Enter over the caret or the selection, and arrow / Home / End
//!   navigation by grapheme.
//! - Tab inserts [`CodeArea::tab_columns`] spaces (default 4); with a
//!   multi-line selection Tab indents and Shift+Tab outdents the selected
//!   lines by the same width. Hard tabs already in a buffer render at the
//!   same column stops.
//! - Clipboard through the platform shortcuts (Cmd on macOS, Ctrl elsewhere,
//!   with C, X, V and A); a paste normalizes `\r\n`.
//! - Undo and redo for any model that keeps an edit history; a model without
//!   one ignores them.
//! - Range decorations ([`Decoration`]): background, solid underline,
//!   squiggle and strikethrough. The bound decorations follow their text
//!   across edits ([`CodeArea::decorations`]).
//! - Syntax highlighting through [`CodeArea::highlighter`]: a per-line
//!   tokenizer producing [`HighlightSpan`]s. Caret, hit-testing and paint all
//!   use the same highlighted shaping, so a bold or italic token never drifts
//!   the caret.
//! - IME: the candidate window follows the caret and the composition renders
//!   inline, underlined, until it commits.
//! - Accessibility: a multi-line text field node whose value is the buffer
//!   (including an active composition), with per-line text runs and the live
//!   caret and selection.
//! - Read-only and disabled states, find-and-replace, and optional spell
//!   checking.
//!
//! # Known limits
//!
//! - Horizontal scrolling is bounded by the widest line shaped since the last
//!   content change; finding the true widest line would mean shaping every
//!   line.
//! - Moving a decorated range, and edits made through the handle, repaint
//!   the whole widget rather than a line band.

use core::ops::Range;
use openapp_widget::{EditorInkStyle, GutterStyle};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect, Visual};
use openapp_geo::{Size, WidgetId};

// `Paragraph as _`: trait-only import — brings `paint` / `intrinsic_size`
// into scope for `LaidOutParagraph` without a name.
use openapp_paint::{Color, Paint, Paragraph as _};

use openapp_geo::LayoutDirection;
use openapp_platform::{CursorIcon, EventResult, Key, UiEvent};
use openapp_signals::{MaybeSignal, Signal};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_text::{
    next_boundary, next_word_boundary, prev_boundary, prev_word_boundary, word_range_at, BytePos,
    Decoration, HighlightSpan, LaidOutParagraph, LineIndex, LineShapeCache, TextError, TextModel,
    TextStyle,
};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};

use crate::squiggle::paint_misspelled_squiggles;

// Palette: resolved from the theme cascade's `CodeAreaTheme` slot
// (openapp-style). Paint re-caches the
// resolved slot each frame; non-paint geometry sites (which have no ctx)
// read the cache — see [`CodeArea::theme_cache`].

// Padding defaults: the horizontal padding between gutter/text and
// their content (retired `PAD_X`, 8) is `defaults::code_area_padding_x`,
// stamped into `CodeArea::pad_x` from the covering cascade.

/// The grid multiplier for a cascade (the one rule, role `CodeEditor`).
fn grid_multiplier(style: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::line_height(style, openapp_style::defaults::LineBoxRole::CodeEditor)
        .unwrap_or(openapp_text::NORMALISED_LINE_HEIGHT)
}

/// Preferred hug ("max-content") HEIGHT in line boxes — the extent a
/// hug-sized ancestor reads via `measure_context` (the IntrinsicFill ×
/// measure compose). NEVER a minimum (the reconciler stamps an explicit zero
/// min floor), so it cannot displace siblings; it only replaces the silent
/// 0-area hug collapse with a compact, visibly-present editor (the desktop
/// size-hint idiom). An estimate shared by the editor family.
const HUG_PREFERRED_LINES: f32 = 4.0;
/// Preferred hug WIDTH in line boxes (≈ 24 em at the 1.5 line factor) — the
/// unbounded/max-content answer only; a definite width offer is echoed.
const HUG_PREFERRED_WIDTH_LINES: f32 = 16.0;
/// Bound on the per-line shape memo (whole-flush on overflow; content-keyed
/// entries make recovery one visible-window of re-shapes).
const SHAPE_CACHE_CAP: usize = 8192;
/// How many shaped lines, and how many bytes of line text, the memo holds
/// before a painted frame drops what it did not use. Every keystroke and
/// every line scrolled into view shapes a new line, and a shaped line holds
/// a few hundred bytes per character, so without this an editing session
/// grows by megabytes a minute. A frame that repaints only part of the
/// editor uses only those lines; after a drop the next whole repaint shapes
/// the visible window once.
const SHAPE_KEEP_LINES: usize = 256;
/// See [`SHAPE_KEEP_LINES`].
///
/// 8 KiB of line text is a few screens of code, and about 2.5 MiB shaped;
/// 200 keystrokes in one line pass it, so the versions of a line being
/// typed do not pile up behind the frame that shows the newest.
const SHAPE_KEEP_TEXT: usize = 8 * 1024;
/// Indent width in spaces when [`CodeArea::tab_columns`] is unset.
const DEFAULT_INDENT_COLUMNS: u8 = 4;

/// One coherent snapshot of the buffer: the text and the line index built
/// FROM that exact text. [`CodeArea::refresh_doc`] and [`CodeArea::edit`]
/// write it — always splicing/rebuilding text and index TOGETHER, so a read
/// path never sees stale ranges over fresh bytes.
struct Doc {
    text: String,
    index: LineIndex,
}

/// An app-supplied per-line syntax tokenizer:
/// `(line_text, line_index, theme) → spans`, handed the painting node's
/// resolved theme.
type Highlighter = Rc<dyn Fn(&str, usize, &openapp_style::Theme) -> Vec<HighlightSpan>>;

/// Line-oriented, virtualized plain-text editor widget: lays out and paints
/// only the on-screen line band of a potentially huge document, splices
/// per-line layout incrementally on edits, and carries the range-decoration
/// vocabulary (syntax highlight spans, underlines) from `openapp-text`.
/// Construct via [`code_area`] (owned model) or [`code_area_shared`] (an
/// shared model owner the app also holds); see the [module docs](self) for the
/// architecture (per-line layout + virtualization + damage seams).
///
/// # Tab and keyboard focus
///
/// Every multi-line editor follows one Tab contract on every platform: Tab
/// indents (it inserts four spaces at the caret, or indents every line of a
/// multi-line selection); Shift+Tab outdents the selected lines when they are
/// indented and otherwise moves keyboard focus backward; Ctrl+Tab moves focus
/// forward out of the editor and Ctrl+Shift+Tab backward (Control, not
/// Command, on macOS). A read-only or disabled area leaves Tab and Shift+Tab to
/// focus traversal.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct CodeArea<M: TextModel + 'static> {
    /// The handle's read projections (caret, selection, focus),
    /// minted once with the widget so every handle shares them.
    observation: Rc<CodeAreaObservation>,
    spell_rows: Rc<openapp_widget::PreparedGeometry<Vec<crate::editor::spell::SpellRow>>>,
    spell: Rc<crate::spell_runner::SpellRunner>,
    id_publication: openapp_widget::IdPublication,
    document_view: crate::editor::DocumentSlot,
    editor_repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    edit_gate: Rc<crate::editor::EditGate>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    model: openapp_text::SharedTextModel<M>,
    _model_changes: openapp_signals::EventSubscription,
    foreign_revision: openapp_signals::ReadSignal<u64>,
    /// Horizontal padding between gutter/text and their content — the stock
    /// pack over the cascade's spacing ramp, stamped by layout, measurement,
    /// geometry preparation and paint so the theme-less geometry helpers
    /// (hit-testing, scrollbars, the caret cache, accessibility) read the same
    /// value.
    pad_x: Cell<f32>,
    /// The line grid's multiplier over the font size, stamped
    /// from the covering cascade beside [`Self::pad_x`].
    line_multiplier: Rc<Cell<f32>>,
    /// Caret byte position (grapheme-boundary aligned).
    caret: Signal<Placed<usize>>,
    /// Selection anchor. `Some(a)` with `a != caret` ⇒ the selection is the
    /// normalized `a..caret` range; `None` or `a == caret` ⇒ bare caret.
    anchor: Signal<Option<usize>>,
    /// A mouse-drag selection is in flight (`MouseDown` in-bounds set it,
    /// `MouseUp` clears it; `MouseMove` extends while set — `MouseMove`
    /// carries no button state).
    selection_gesture: crate::editor::selection::SelectionModel<usize>,
    /// **The editor's scroll viewport**: `offset` is the 2D scroll
    /// offset in logical px (`y` 0 = top, `x` 0 = the left edge). The runtime
    /// drives the wheel for it (declared at mount, `EdgePolicy::Contain`);
    /// preparation commits the extents it clamps against.
    scroll: openapp_widget::ScrollController,
    /// The up-front handle ([`Self::with_handle`]) this editor attaches to
    /// when it mounts.
    handle: Option<CodeAreaHandle<M>>,
    line_projection: MaybeSignal<openapp_text::LineProjection>,
    /// **The caret rect the declared viewport follows** (the logical
    /// content frame, offset-free: x from the text start, y from the first
    /// line). Written by [`Self::publish_caret_band`] on each caret
    /// action; the declaration's `.follow` reads it tracked, and the engine
    /// reveals a CHANGED rect in the same commit and chains the enclosing
    /// viewports.
    caret_follow: Signal<Option<SpaceRect<openapp_geo::space::Content>>>,
    /// Where the last Up/Down/Page move landed and the x it aimed at, so a run
    /// of them keeps its column through shorter lines.
    vertical_goal: Cell<Option<(usize, f32)>>,
    // Pointer placement suppresses the next preparation reveal; never paint-read.
    pressed_caret: Cell<Option<usize>>,
    /// **This node's mount**, shared with [`CodeAreaHandle`]: the
    /// one-shot jumps (`scroll_to_line`, a find match) reveal through it.
    /// `None` detached.
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    /// Widest SHAPED line width seen since the last POSSIBLY-SHRINKING
    /// content change — the h-scroll clamp bound. Virtualization means the
    /// true max is unknowable without shaping everything; the widest line
    /// seen is the honest bound (a recorded trade-off; VSCode makes a
    /// similar one). Retention policy in
    /// [`Self::retain_or_reset_seen_max_w`]: pure in-line insertions keep
    /// the bound (they can only widen lines); removals, newline inserts, and
    /// unknown-shape mutations reset it to re-learn from visible lines.
    seen_max_w: Cell<f32>,
    measured_font: RefCell<Option<TextStyle>>,
    /// Shared with [`CodeAreaHandle`] (`scroll_to_line` needs the live grid
    /// pitch — a copied f32 goes stale if `.font_size()` is chained AFTER
    /// `.handle()`).
    font_size: crate::typography::ContentFontSize,
    show_gutter: bool,
    /// App-driven visual annotations (diagnostics, search hits, …).
    decorations: Option<openapp_signals::SignalBinding<Vec<Decoration>>>,
    /// The decorations as this editor's own last edit left them. An edit
    /// moves every decoration behind it, and its own damage covers what that
    /// changes on screen; [`Self::_decoration_watch`] repaints the whole
    /// editor only for a value that is not this one.
    own_decorations: Rc<RefCell<Option<Vec<Decoration>>>>,
    /// Repaints the editor when the application changes the decorations.
    _decoration_watch: Option<openapp_signals::EffectHandle>,
    /// App-supplied per-line tokenizer for syntax highlighting:
    /// `(line_text, line_index) → spans`, consulted by EVERY shape site
    /// (paint AND geometry — see [`Self::shape_line`]). `None` = the plain
    /// uniform-style fast path.
    highlighter: Option<Highlighter>,
    /// Coherent text and line index, cached at the owner's published revision.
    doc: RefCell<Doc>,
    indexed_version: Cell<Option<u64>>,
    /// Test-support probe: receives the painted-line count each frame (the
    /// virtualization ship-gate's observable). See [`Self::debug_painted_lines`].
    #[cfg(any(test, feature = "__test-support"))]
    painted_probe: Option<Signal<usize>>,
    /// Test-support probe: receives the number of lines re-indexed on each
    /// snapshot update — a splice publishes the re-scanned span (~1 per
    /// keystroke), a full rebuild publishes `line_count`. The per-edit-cost
    /// ship-gate's observable. See [`Self::debug_reindexed_lines`].
    #[cfg(any(test, feature = "__test-support"))]
    reindexed_probe: Option<Signal<usize>>,
    /// Memo for [`Self::gutter_width`], keyed on `(digit_count, font_size)`
    /// so paint/layout don't re-shape + re-hash the widest line-number every
    /// call (the shape cache already hits, but this skips the `String`
    /// allocation and hash too). Invalidated implicitly by a key mismatch.
    gutter_w_memo: RefCell<Option<(u32, TextStyle, f32)>>,
    /// Per-line shape memo (text) + a second one for gutter numbers.
    shapes: RefCell<LineShapeCache>,
    gutter_shapes: RefCell<LineShapeCache>,
    /// Read-only handle to the runtime's committed layout bounds.
    /// Shared with event, caret and accessibility consumers; paint never writes it.
    layout_bounds: openapp_widget::GeometryBounds,
    /// The caret bar's rect in WIDGET-LOCAL coordinates, written by paint
    /// each frame (None when unfocused / a selection is live / the caret
    /// line is scrolled out). Read by the registered [`CaretView`]'s
    /// `local_rect` resolver: the step-7 IME publisher runs POST-paint, so
    /// this cache is always fresh when consumed — and it spares the
    /// resolver a re-shape. `Rc`: the resolver closure is `'static`.
    last_caret_local: Signal<Option<SpaceRect<Local>>>,
    /// CaretView visibility signal (no blink machinery here — constant
    /// true; the paint-side selection gating is what hides the bar).
    caret_visible: Signal<bool>,
    /// The caret bar's width: the theme's `caret_width`, as
    /// the last `prepare_geometry` resolved it (`None` before the first) —
    /// the caret stamp reads it, so the painted bar, the blink sliver and the
    /// IME anchor are one width.
    caret_width: Cell<Option<f32>>,
    /// The selection's widget-LOCAL bounding band (full text width over the
    /// selection's line range), maintained by the post-dispatch damage tail
    /// ([`Self::post_dispatch_damage`]) and read by the registered
    /// [`CaretView`]'s `selection_rect` resolver — the runtime's
    /// `damage_selection` drain consumes it to erase/redraw highlight
    /// pixels. `None` = no live selection. Over-approximation is safe
    /// (damage bound); under-approximation would leave stale highlight ink.
    last_selection_local: Rc<Cell<Option<SpaceRect<Local>>>>,
    /// The FindBar's CURRENT match (single-highlight semantics per
    /// `Findable::highlight_match`); byte range into the buffer. Mutated
    /// only by the Findable calls, whose mounted repaint request
    /// carries the repaint (PairedOneState).
    find_highlight: RefCell<Option<core::ops::Range<usize>>>,
    /// Live IME composition: `(preedit text, cursor byte-range within
    /// it)`. Rendered INLINE on the caret line (the composed string is
    /// shaped in place of the real line text, underlined, with the bar at
    /// the composition cursor) without touching the model — `ImeCommit`
    /// performs the real insert. Mutated in the `ImeComposition` arm
    /// (which raises the caret-line damage band, PairedOneState) and
    /// cleared by [`CodeAreaControl::abort_composition`] before a
    /// programmatic mutator / paste. `Rc`-shared so the handle
    /// can settle an in-flight composition before a `set_text` / `replace`
    /// leaves the stale preedit dangling over freshly-written text.
    preedit: crate::editor::DocumentPreedit,
    /// The `CodeAreaTheme` slot resolved at the LAST paint (falls back to
    /// light before first paint). Non-paint sites (shaping for hit-tests,
    /// `text_style`'s glyph color) have no `PaintCtx` — they read this
    /// cache so paint and geometry share ONE `TextStyle` (one shape-cache
    /// key). Re-derived every frame from `ctx.app_theme()` (Cache).
    theme_cache: RefCell<openapp_style::CodeAreaTheme>,
    /// The editor-ink part ([`CodeArea::ink_style`]), folded into
    /// `theme_cache` at each geometry preparation.
    ink_style: EditorInkStyle,
    /// The gutter part ([`CodeArea::gutter_style`]), folded into
    /// `theme_cache` at each geometry preparation.
    gutter_style: GutterStyle,
    /// The painting node's RESOLVED app theme (scoped + accessibility-
    /// adapted) as the LAST `prepare_geometry` saw it — what
    /// the syntax highlighter is handed at the event-time shape sites (caret
    /// column memory, the pointer's line-x hit, the AX text) that have no
    /// paint or geometry context. Those sites read only GEOMETRY, and a span's
    /// colour never moves a glyph (pinned by
    /// `event_time_shaping_matches_paint_time_advances`); paint and geometry
    /// hand the highlighter their own `ctx.app_theme`.
    app_theme: RefCell<Rc<openapp_style::Theme>>,
    /// **The resolved code family**, stamped with the cascade
    /// ([`Self::stamp_pad_x`]): the live cascade under the painting theme's
    /// `code_font_family` as the stock slot (a declared `.font_family(..)`
    /// wins).
    family: RefCell<String>,
    /// **The ONE style storage.** The
    /// declared monospace `font_family` lives here (stock `monospace-ui` —
    /// Menlo on macOS, Consolas on Windows), and the `cursor` surfaces
    /// through [`Widget::style_properties`](openapp_widget::Widget::style_properties)
    /// to beat the built-in `IBeam`. A declared `font_size` lives here too; the
    /// content font cell ([`Self::font_size`], shared with [`CodeAreaHandle`]
    /// for `scroll_to_line`) mirrors that same reactive source
    /// ([`Self::content_font_size`]).
    slots: StyleSlots<StyleProps>,
    /// The focus ring's painted / armed reach: the editor rings
    /// its box like `TextArea`, so partial repaint must cover and erase the
    /// ring outside the bounds.
    effects: openapp_widget::SurfacePaintState,
    /// Read-only mode: user-input edit paths are rejected (typing, IME
    /// commit, undo/redo, Findable replace, indent); caret/selection/copy
    /// still work (the viewer contract). Programmatic `CodeAreaHandle`
    /// edits stay allowed — the app owns its own buffer.
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// Tab-stop width in COLUMNS (× the font's space advance); `None` =
    /// Skia's default tab advance for hard tabs and [`DEFAULT_INDENT_COLUMNS`]
    /// spaces for the Tab key, block indent and outdent ([`Self::indent_unit`]).
    tab_columns: Option<u8>,
    /// Space-advance memo for [`Self::resolved_tab_width`], keyed on the
    /// font size bits (family changes rebuild the widget). Re-derived
    /// through the shape cache when the key misses (Cache).
    tab_px_memo: RefCell<Option<(TextStyle, f32)>>,
    /// Declared sizing — default-empty, so an
    /// undeclared CodeArea keeps its fill-allocation layout.
    sizing: openapp_widget::LayoutStyle,
    /// **Findable opt-out** (parity with `TextField` / `TextArea` /
    /// `RichTextArea`). When `false` (via [`Self::exclude_from_find`]) the
    /// [`Widget::register_findable`] / [`Widget::as_findable`] overrides return
    /// `None` and [`Widget::find_participation`] reports `Excluded`. Default
    /// `true`.
    register_as_findable: bool,
}

use crate::editor::caret::Placed;
use crate::text_ax::character_lengths;

/// Build a [`CodeArea`] over any [`TextModel`] (e.g. `openapp_text::GapBuffer`,
/// or `EditHistory<openapp_text::GapBuffer>` for undo depth app-side).
pub fn code_area<M: TextModel + 'static>(model: M) -> CodeArea<M> {
    code_area_shared(openapp_text::SharedTextModel::new(model))
}

/// Build a view of shared storage. All managed model edits publish automatically, including edits from other views.
pub fn code_area_shared<M: TextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> CodeArea<M> {
    let model = model.bind_view();
    // api-h3 W: the context-menu attach reads this probe before mount.
    openapp_widget::__private::register_widget_probes::<CodeArea<M>>();
    let composition_model = model.clone();
    let preedit =
        crate::editor::DocumentPreedit::with_revision(move || composition_model.revision());
    let spell_model = model.clone();
    // The spelling text of a revision is asked for several times: when an
    // edit lands, when a pass starts and when it reports. Blanking the code
    // out of the whole buffer is done once per revision, and every asker
    // shares that one text.
    let spell_text: RefCell<Option<(u64, std::sync::Arc<openapp_text::SpellingText>)>> =
        RefCell::new(None);
    let kept_spell_text = Rc::new(move || {
        let revision = spell_model.revision();
        if let Some((of, text)) = &*spell_text.borrow()
            && *of == revision
        {
            return std::sync::Arc::clone(text);
        }
        let text = std::sync::Arc::new(openapp_text::SpellingText::plain(
            crate::editor::spell::code_text(&spell_model.borrow_untracked().full_text()),
        ));
        *spell_text.borrow_mut() = Some((revision, std::sync::Arc::clone(&text)));
        text
    });
    let spell = {
        let text = Rc::clone(&kept_spell_text);
        crate::spell_runner::SpellRunner::new(Rc::new(move || text().text().to_owned()))
    };
    spell.set_authored_source(kept_spell_text);
    let edit_spell = Rc::clone(&spell);
    let origin = model.origin();
    let composition = preedit.clone();
    let editor_repaint = Rc::new(RefCell::new(None));
    let external_repaint = Rc::clone(&editor_repaint);
    let caret: Signal<Placed<usize>> = Signal::new(Placed::down(0));
    let anchor: Signal<Option<usize>> = Signal::new(None);
    let (moved_caret, moved_anchor) = (caret.downgrade(), anchor.downgrade());
    let model_changes = model.changes().subscribe(move |change| {
        edit_spell.invalidate();
        if change.origin == origin {
            return;
        }
        composition.cancel_if_stale(&external_repaint);
        // Another view's edit: keep this caret and selection on their text.
        let (Some(caret), Some(anchor)) = (moved_caret.upgrade(), moved_anchor.upgrade()) else {
            return;
        };
        let was = (caret.peek().at, anchor.peek());
        let now = change.splices.iter().fold(was, |(caret, anchor), splice| {
            let (range, inserted) = &splice.bytes;
            openapp_text::caret_through_splice(caret, anchor, range, *inserted)
        });
        if now.0 != was.0 {
            caret.set(Placed::down(now.0));
        }
        if now.1 != was.1 {
            anchor.set(now.1);
        }
    });
    let observation = CodeAreaObservation::new(caret.clone(), anchor.clone());
    CodeArea {
        observation,
        id_publication: openapp_widget::IdPublication::new(),
        spell,
        spell_rows: Rc::new(openapp_widget::PreparedGeometry::default()),
        ax: openapp_widget::AxDecl::default(),
        line_multiplier: Rc::new(Cell::new(grid_multiplier(
            &openapp_style::ComputedStyle::root_default(),
        ))),
        pad_x: Cell::new(openapp_style::defaults::code_area_padding_x(
            &openapp_style::SpacingScale::baseline(),
        )),
        foreign_revision: model.foreign_revision_signal(),
        model,
        _model_changes: model_changes,
        caret,
        anchor,
        selection_gesture: crate::editor::selection::SelectionModel::default(),
        scroll: openapp_widget::ScrollController::new(),
        handle: None,
        line_projection: openapp_text::LineProjection::identity().into(),
        caret_follow: Signal::new(None),
        vertical_goal: Cell::new(None),
        pressed_caret: Cell::new(None),
        mounted: Rc::new(Cell::new(None)),
        seen_max_w: Cell::new(0.0),
        measured_font: RefCell::new(None),
        font_size: crate::typography::ContentFontSize::new(13.0),
        show_gutter: true,
        decorations: None,
        own_decorations: Rc::new(RefCell::new(None)),
        _decoration_watch: None,
        highlighter: None,
        doc: RefCell::new(Doc {
            text: String::new(),
            index: LineIndex::from_text(""),
        }),
        indexed_version: Cell::new(None),
        #[cfg(any(test, feature = "__test-support"))]
        painted_probe: None,
        #[cfg(any(test, feature = "__test-support"))]
        reindexed_probe: None,
        gutter_w_memo: RefCell::new(None),
        shapes: RefCell::new(LineShapeCache::new(SHAPE_CACHE_CAP)),
        gutter_shapes: RefCell::new(LineShapeCache::new(SHAPE_CACHE_CAP)),
        layout_bounds: openapp_widget::GeometryBounds::default(),
        last_caret_local: Signal::new(None),
        caret_visible: Signal::new(true),
        caret_width: Cell::new(None),
        last_selection_local: Rc::new(Cell::new(None)),
        find_highlight: RefCell::new(None),
        preedit,
        theme_cache: RefCell::new(openapp_style::defaults::code_area(
            &openapp_style::Theme::light(),
        )),
        ink_style: EditorInkStyle::new(),
        gutter_style: GutterStyle::new(),
        app_theme: RefCell::new(Rc::new(openapp_style::Theme::light())),
        family: RefCell::new(String::from(openapp_style::SYSTEM_MONOSPACE_FAMILY)),
        slots: StyleSlots::default(),
        effects: openapp_widget::SurfacePaintState::default(),
        document_view: Rc::new(RefCell::new(None)),
        editor_repaint,
        edit_gate: crate::editor::EditGate::new(),
        context_menu_binding: crate::context_menu::ContextMenuBinding::new(
            crate::editor::caret_edit::ContextMenuChoice::Default,
        ),
        tab_columns: None,
        tab_px_memo: RefCell::new(None),
        sizing: openapp_widget::LayoutStyle::default(),
        // A4-21 — a default CodeArea IS Findable.
        register_as_findable: true,
    }
}

/// Keep app-bound decorations pinned to their text across a splice the
/// SURFACE performed (`range` bytes replaced by `inserted` bytes): a range
/// entirely before the edit holds, one entirely after shifts, one inside
/// collapses, one that straddles absorbs ([`Decoration::remapped`]). This
/// is the parity mechanism: every edit the widget makes on the app's behalf
/// remaps, exactly as `openapp_text::decoration`'s doc requires ("decorations
/// live OUTSIDE the model, so the consuming SURFACE must remap on every edit
/// IT makes"). Compute-then-compare, then WRITE only when something moved —
/// an identity remap must not churn paint's decoration subscription.
///
/// Shared by the keyboard-edit path ([`CodeArea::edit`]) and the programmatic
/// [`CodeAreaHandle::replace`] so both stay bound to their text identically.
///
/// `own` receives what was written when the caller raises the edit's damage
/// itself, so the write does not also repaint the whole editor.
fn remap_bound_decorations(
    decos: &openapp_signals::SignalBinding<Vec<Decoration>>,
    range: &core::ops::Range<usize>,
    inserted: usize,
    own: Option<&RefCell<Option<Vec<Decoration>>>>,
) {
    let old = decos.peek();
    let remapped: Vec<Decoration> = old
        .iter()
        .filter_map(|d| d.remapped(range, inserted))
        .collect();
    if remapped != old {
        if let Some(own) = own {
            *own.borrow_mut() = Some(remapped.clone());
        }
        decos.set(remapped);
    }
}

/// CodeArea's caret face for the testkit's `EditorProbe`: its
/// caret is a byte offset Signal; it has no `Caret`, no field paragraph and
/// no installable caret.
#[cfg(any(test, feature = "__test-support"))]
impl<M: TextModel + 'static> crate::editor::probe::EditorProbeTarget for CodeArea<M> {
    fn probe_install_spell_store(&self, store: Rc<RefCell<dyn openapp_text::SpellCheckStore>>) {
        self.spell.install_store(store);
    }
    fn probe_spell_spans(&self) -> Vec<openapp_text::MisspelledSpan> {
        self.spell.spans()
    }
    fn probe_spell_pass(
        &self,
        provider: std::sync::Arc<dyn openapp_text::SpellCheckProvider + Send + Sync>,
        locale: &openapp_geo::Locale,
    ) {
        self.spell.scan_blocking(provider.as_ref(), locale);
    }
    fn probe_spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<SpaceRect<Local>> {
        self.edit_document().spell_damage(before, after)
    }
    fn probe_editor_name(&self) -> &'static str {
        "CodeArea"
    }

    fn probe_caret(&self) -> Option<openapp_text::Caret> {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "caret")
    }

    fn probe_doc_caret(&self) -> openapp_text::DocCaret {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "doc_caret")
    }

    fn probe_install_caret(&self, _caret: openapp_text::Caret) {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "install_caret")
    }

    fn probe_paragraph(&self) -> Option<std::sync::Arc<openapp_text::LaidOutParagraph>> {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "paragraph")
    }

    fn probe_caret_local_rect(&self) -> Option<SpaceRect<Local>> {
        self.edit_document().caret_local_rect()
    }

    fn probe_caret_height(&self) -> f32 {
        self.line_height()
    }

    fn probe_move_caret_down_with_layout(
        &self,
        _para: &openapp_text::LaidOutParagraph,
        _text: &str,
        _pos: usize,
    ) -> usize {
        crate::editor::probe::not_this_editors_op(
            self.probe_editor_name(),
            "move_caret_down_with_layout (not an area op)",
        )
    }
}

impl<M: TextModel + 'static> CodeArea<M> {
    /// Configure spelling on comments and strings; identifier tokens are skipped.
    pub fn spellcheck(self, config: impl Into<crate::SpellcheckConfig>) -> Self {
        crate::editor::spell::configure(self, config)
    }
    /// Install a dictionary provider on the shared spelling session.
    pub fn spell_provider<P: openapp_text::SpellCheckProvider + Send + Sync + 'static>(
        self,
        provider: P,
    ) -> Self {
        self.control_snapshot().install_spell_provider(provider);
        self
    }
    /// Supply application persistence for dictionary and session-ignore actions.
    pub fn spell_store<S: openapp_text::SpellCheckStore + 'static>(self, store: S) -> Self {
        let store: crate::correction_menu::SharedStore = Rc::new(RefCell::new(store));
        self.spell.install_store(store);
        self
    }

    /// **This editor's ONE edit document**: what its mount hands
    /// the runtime's caret view and what the test probe
    /// (`editor::probe::EditorProbeTarget`) reads. CodeArea pushes:
    /// its preparation stamps the caret bar into `last_caret_local` (the view
    /// retires it with the mount) and the selection band `damage_selection`
    /// drains into `last_selection_local` (Seam #4, maintained fresh by
    /// `post_dispatch_damage`). The position reader is the caret signal itself
    /// .
    pub(crate) fn edit_document(&self) -> Rc<dyn crate::editor::caret::EditDocument> {
        let cache = self.last_caret_local.clone();
        let sel_cache = Rc::clone(&self.last_selection_local);
        let position = self.caret.clone();
        let position_model = self.model.clone();
        // Lane-A closer: the runtime observes the caret's PLACEMENT in USV.
        // CodeArea's caret is a BYTE; it converts through its model (the
        // same conversion every arrow press already pays), never puts a byte
        // in the USV field. w5-141b2: with the affinity the caret stands at
        // .
        let placed_caret = self.caret.clone();
        let placed_model = self.model.clone();
        let placement = openapp_signals::derived(move || {
            let caret = placed_caret.get();
            openapp_widget::CaretPlacement::new(
                placed_model
                    .borrow_untracked()
                    .byte_to_caret_pos(BytePos(caret.at))
                    .0,
                caret.affinity,
            )
        });
        let rows = Rc::clone(&self.spell_rows);
        let damage_rows = Rc::clone(&rows);
        Rc::new(crate::editor::caret::PushDocument {
            spell_damage: Rc::new(move |before, after| {
                crate::editor::spell::row_damage(
                    &damage_rows.peek().unwrap_or_default(),
                    before,
                    after,
                )
            }),
            spelling: Rc::new(self.control_snapshot()),
            rows_at: Box::new(move |pos| crate::editor::spell::byte_at(&rows.peek()?, pos)),
            actions: Rc::new(self.control_snapshot()),
            visible: self.caret_visible.clone(),
            stamp: self.last_caret_local.clone(),
            caret_rect: Box::new(move || cache.peek()),
            selection_rect: Box::new(move || sel_cache.get()),
            position_source: placement,
            // Lane-A closer: the position READER answers USV, converted
            // through the model.
            position: Box::new(move || {
                position_model
                    .borrow_untracked()
                    .byte_to_caret_pos(BytePos(position.peek().at))
                    .0
            }),
        })
    }

    /// Stamp [`Self::pad_x`] from the covering cascade's spacing ramp, and the
    /// line grid's multiplier from its line height.
    fn stamp_pad_x(&self, style: &openapp_style::ComputedStyle) {
        self.pad_x
            .set(openapp_style::defaults::code_area_padding_x(&style.spacing));
        self.line_multiplier.set(grid_multiplier(style));
        // w5-188 — the code family from the same live cascade.
        let family = self.resolve_family(style);
        if *self.family.borrow() != family {
            *self.family.borrow_mut() = family;
        }
    }

    // CARD A9 — `.font_size(..)` / `.font_family(..)` are the `Styled` trait
    // builders over the one style storage (`impl Styleable for CodeArea`
    // below). The declared `font_size` is mirrored into the dedicated live
    // store the handle shares ([`Self::content_font_size`]). Same names +
    // widened `impl Into<..>` signatures — no inherent shadow, no capability
    // regression.

    /// Show/hide the line-number gutter (default shown).
    pub fn gutter(mut self, show: bool) -> Self {
        self.show_gutter = show;
        self
    }

    /// **The editor-ink part** — the caret, the selection band and the current
    /// find-match band, each a colour that may name a theme role. Unset fields
    /// keep the theme-derived inks (the caret in the text colour, the
    /// selection and find bands in the theme's selection and find inks). A
    /// field bound to a `Signal` re-prepares and repaints when it changes.
    pub fn ink_style(mut self, style: EditorInkStyle) -> Self {
        self.ink_style = style;
        self
    }

    /// **The gutter part** — the line-number band's fill (`background`) and
    /// the line numbers' ink (`color`). Unset fields keep the theme-derived
    /// look (the app background behind muted digits). A field bound to a
    /// `Signal` re-prepares and repaints when it changes.
    pub fn gutter_style(mut self, style: GutterStyle) -> Self {
        self.gutter_style = style;
        self
    }

    /// Opt this editor OUT of the Findable registry: the
    /// `Widget::register_findable` / [`Widget::as_findable`] overrides return
    /// `None` and [`Widget::find_participation`] reports `Excluded`, so a
    /// page-wide find (Cmd+F on macOS, Ctrl+F elsewhere) never reaches it.
    /// Mirrors `TextFieldBuilder::exclude_from_find`. Default (without this
    /// call) a `CodeArea` IS Findable.
    pub fn exclude_from_find(mut self) -> Self {
        self.register_as_findable = false;
        self
    }

    /// The live content font family: the one [`Self::family`] stamp (the
    /// live cascade, stock the painting theme's `code_font_family` —
    /// `monospace-ui`: Menlo on macOS, Consolas on Windows).
    fn font_family(&self) -> String {
        self.family.borrow().clone()
    }

    /// Resolve the code family over `cascade` (the node's live cascade): the
    /// declared slots over the painting theme's `code_font_family` as the
    /// stock slot.
    fn resolve_family(&self, cascade: &openapp_style::ComputedStyle) -> String {
        let stock = StyleSlots::default().with_base(
            openapp_style::Style::default()
                .with_font_family(self.app_theme.borrow().code_font_family.clone()),
        );
        openapp_style::resolve_style_slots_for_layout(
            cascade,
            &self.slots,
            &stock,
            openapp_style::AccessibilityPreferences::signal().peek(),
            openapp_style::PseudoStates::default(),
        )
        .font_family
    }

    /// The live content font size (logical px, before the reading scale).
    ///
    /// Its store is the handle-shared cell [`Self::font_size`] (a copied f32
    /// would go stale for a handle taken before `.font_size(..)`); the cell's
    /// source is the widget's DECLARED `font_size` — the base slot the
    /// `Styled` builder writes — mirrored into it as the same reactive handle
    /// (never a copied value) before every read.
    fn content_font_size(&self) -> f32 {
        if let Some(declared) = self.style_properties().and_then(|p| p.font_size.clone()) {
            self.font_size.set_source(declared);
        }
        self.font_size.get()
    }

    /// Read-only viewer mode: rejects user-input edits (typing, IME,
    /// undo/redo, find-replace, indent) while keeping navigation,
    /// selection, and copy. Programmatic handle edits remain allowed.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_read_only(read_only.into());
        self
    }

    /// Bind the local disabled source. Inherited disabled state shares the gate.
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_disabled(disabled.into());
        self
    }

    /// The editor's indent width in columns (minimum 1). It sets both:
    ///
    /// - the Tab key, block indent (Tab over a multi-line selection) and
    ///   outdent (Shift+Tab) insert or remove this many spaces per line
    ///   (unset: 4);
    /// - hard tabs (`\t` bytes already in the buffer) render at stops this
    ///   many columns wide (× the space advance of the editor font; unset:
    ///   the shaper's default tab advance).
    pub fn tab_columns(mut self, columns: u8) -> Self {
        self.tab_columns = Some(columns.max(1));
        self
    }

    /// Bind app-driven range decorations (diagnostics, search hits, …).
    ///
    /// Accepts a whole signal or a projected writable binding. Every edit remaps
    /// the ranges and writes them back through the owner, preserving sibling
    /// fields. Read-only derived values cannot receive these writes.
    pub fn decorations(
        mut self,
        decorations: impl Into<openapp_signals::SignalBinding<Vec<Decoration>>>,
    ) -> Self {
        let decorations = decorations.into();
        let watched = decorations.clone();
        let own = Rc::clone(&self.own_decorations);
        let repaint = Rc::clone(&self.editor_repaint);
        self._decoration_watch = Some(openapp_signals::guarded_root_effect(move || {
            let now = watched.get();
            if own.borrow_mut().take().as_ref() != Some(&now) {
                crate::editor::caret::repaint(&repaint);
            }
        }));
        self.decorations = Some(decorations);
        self
    }

    /// Bind a syntax highlighter: called per line as
    /// `(line_text, line_index, theme) → Vec<HighlightSpan>` (line-local byte
    /// ranges; malformed ranges are reconciled, never a panic — see
    /// [`LineShapeCache::shape_highlighted`]). `theme` is the painting node's
    /// RESOLVED theme — a `with_theme` scope, dark mode and increase contrast
    /// included — so token inks are derived from its roles
    /// (`openapp_style::defaults::accent_ink`), never constants.
    ///
    /// Contract: the tokenizer runs on every shape of a visible line (its
    /// RESULT is part of the shape-cache key, so there is no invalidation
    /// protocol — a changed token set simply shapes fresh). Keep it cheap
    /// and pure per line; cross-line state (block comments, string
    /// continuation) is the app's to precompute (e.g. keyed off the same
    /// buffer it feeds the widget). A theme change needs nothing: the
    /// returned colours are part of the shape-cache key, so the next frame
    /// reshapes under the new theme.
    pub fn highlighter(
        mut self,
        tokenize: impl Fn(&str, usize, &openapp_style::Theme) -> Vec<HighlightSpan> + 'static,
    ) -> Self {
        self.highlighter = Some(Rc::new(tokenize));
        self
    }

    /// Test-support: `probe` receives the number of lines painted each
    /// frame — the observable behind the virtualization ship-gate (a
    /// non-virtualizing regression paints `line_count`, not ~viewport/lh).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn debug_painted_lines(mut self, probe: Signal<usize>) -> Self {
        self.painted_probe = Some(probe);
        self
    }

    /// Test-support: `probe` receives the number of lines re-indexed on each
    /// snapshot update — the observable behind the per-edit-cost ship-gate.
    /// An incremental splice publishes the re-scanned span (≈1 for an in-line
    /// keystroke); a full rebuild (the O(buffer) fallback) publishes
    /// `line_count`. A regression to per-keystroke `from_text` shows up as
    /// this jumping to the whole buffer.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn debug_reindexed_lines(mut self, probe: Signal<usize>) -> Self {
        self.reindexed_probe = Some(probe);
        self
    }

    /// A [`CodeAreaHandle`] attached to this editor now — the programmatic
    /// seam (commands, LSP edits, tests). Call BEFORE moving the widget into
    /// the tree, after the builders that configure it. For a handle that must
    /// exist before the editor (or outlive a rebuild), use [`Self::with_handle`].
    ///
    /// This makes external mutation FIRST-CLASS: every handle mutator
    /// routes through the same version-bump the widget's own edits use, so
    /// the coherent snapshot refreshes on the next frame (no stale render,
    /// no panic — the wf_207f4ada critical's proper resolution).
    pub fn handle(&self) -> CodeAreaHandle<M> {
        CodeAreaHandle::attached(Rc::new(self.control_snapshot()), self.scroll.clone())
    }

    /// Attach `handle` to this editor when it mounts. The editor adopts the
    /// handle's scroll controller now, so [`CodeAreaHandle::controller`] is
    /// the same before mount, while mounted and across a rebuild that gives
    /// the new editor the same handle (see [`CodeAreaHandle`]).
    pub fn with_handle(mut self, handle: &CodeAreaHandle<M>) -> Self {
        self.scroll = handle.scroll.clone();
        self.handle = Some(handle.clone());
        self
    }

    /// The editor's shared state, as a handle drives it.
    pub(crate) fn control_snapshot(&self) -> CodeAreaControl<M> {
        // Mirror a declared font size into the shared cell first.
        let _ = self.content_font_size();
        CodeAreaControl {
            spell: Rc::clone(&self.spell),
            document_view: Rc::clone(&self.document_view),
            editor_repaint: Rc::clone(&self.editor_repaint),
            edit_gate: Rc::clone(&self.edit_gate),
            model: self.model.clone(),
            caret: self.caret.clone(),
            anchor: self.anchor.clone(),
            observation: Rc::clone(&self.observation),
            widget_id_cell: self.id_publication.read_only(),
            scroll: self.scroll.clone(),
            line_projection: self.line_projection.clone(),
            mounted: Rc::clone(&self.mounted),
            font_size: self.font_size.clone(),
            line_multiplier: Rc::clone(&self.line_multiplier),
            preedit: self.preedit.clone(),
            decorations: self.decorations.clone(),
        }
    }

    /// Place source lines among presentation-only rows. All geometry consumers
    /// use this projection; source text, clipboard and line numbers are unchanged.
    pub fn line_projection(
        mut self,
        projection: impl Into<MaybeSignal<openapp_text::LineProjection>>,
    ) -> Self {
        self.line_projection = projection.into();
        self
    }

    fn line_top(&self, line: usize) -> f32 {
        self.line_projection
            .get()
            .row_for_line(line, self.doc.borrow().index.line_count()) as f32
            * self.line_height()
    }
    fn visible_line_range(&self, offset: f32, height: f32) -> Range<usize> {
        self.line_projection.get().visible_lines(
            offset,
            height,
            self.line_height(),
            self.doc.borrow().index.line_count(),
        )
    }
    /// Grid pitch: the shaped size under the reading scale, times the multiplier.
    fn line_height(&self) -> f32 {
        crate::typography::scaled_content_size(self.content_font_size())
            * self.line_multiplier.get()
    }

    /// The theme the event-time shape sites hand the highlighter — see
    /// [`Self::app_theme`] (the field).
    fn stored_app_theme(&self) -> Rc<openapp_style::Theme> {
        Rc::clone(&self.app_theme.borrow())
    }

    fn text_style(&self) -> TextStyle {
        // w5-188 — content text: the reading scale applied once.
        let style = crate::typography::content_text_style(
            self.content_font_size(),
            self.theme_cache.borrow().foreground,
        )
        .with_font_family(self.font_family())
        // Code lines are LEFT-ANCHORED regardless of their content's
        // BiDi class — a source editor's line origin is structural, not
        // direction-relative. Under the default `LayoutDirection::Auto`, a
        // line whose FIRST STRONG character is RTL (`مرحبا بكم`, or even
        // `// مرحبا` — the leading `//` is neutral, so first-strong is the
        // Arabic run) resolves the PARAGRAPH base to RTL; with the
        // inherited `TextAlign::Start` that right-aligns the glyphs to the
        // paragraph's right edge, and code lines are shaped at
        // `f32::INFINITY` width (unwrapped) — so the run lands at x ≈ +∞
        // and paints BLANK (0 ink) off the right of the viewport. Pinning
        // the base direction to LTR keeps the line anchored at x = 0 (the
        // text origin); the embedded RTL runs still reorder right-to-left
        // WITHIN themselves (Skia's BiDi is per-run), so `مرحبا بكم` reads
        // correctly, just left-anchored. Every geometry consumer
        // (paint / hit-test / caret-x / a11y run geometry) shapes through
        // this one style, so they stay in lockstep.
        .with_direction(LayoutDirection::Ltr);
        let mut previous = self.measured_font.borrow_mut();
        if previous.as_ref().is_some_and(|old| old != &style) {
            self.seen_max_w.set(0.0);
        }
        *previous = Some(style.clone());
        style
    }

    fn gutter_text_style(&self) -> TextStyle {
        self.text_style()
            .with_color(self.theme_cache.borrow().gutter_foreground)
    }

    /// Refresh from the shared owner's revision. One edit uses the retained
    /// byte splice; multiple edits, replacement and history restore rebuild.
    /// Local typing updates the snapshot immediately and stamps this same key.
    fn refresh_doc(&self) {
        // `peek`, NOT `get` (seam #4): `version` is a pure cache key here.
        // A `get` from inside paint would subscribe paint to every edit —
        // whole-widget damage per keystroke, exactly what the line-band
        // hint exists to avoid. Context-free whole-widget changes request
        // repaint through the same mount-attributed handle instead.
        let v = self.model.revision();
        if self.indexed_version.get() == Some(v) {
            self.clamp_positions_to_doc();
            return;
        }
        let pending = self
            .indexed_version
            .get()
            .and_then(|revision| self.model.change_since(revision));

        // Tier 2: a declared external edit — splice instead of rebuilding.
        if let Some(openapp_text::TextChangeKind::Splice {
            range,
            inserted_len,
        }) = pending
        {
            if let Some(rescanned) = self.try_external_splice(range, inserted_len) {
                self.publish_reindexed(rescanned);
                self.clamp_positions_to_doc();
                self.indexed_version.set(Some(v));
                return;
            }
        }

        // Tier 3: full rebuild (O(buffer)).
        let text = {
            let m = self.model.borrow_untracked();
            let len = m.len();
            m.text_slice(BytePos(0)..len).into_owned()
        };
        let index = LineIndex::from_text(&text);
        self.publish_reindexed(index.line_count());
        *self.doc.borrow_mut() = Doc { text, index };
        self.clamp_positions_to_doc();
        self.indexed_version.set(Some(v));
        // Unknown content change → any line width may have changed;
        // re-learn the h-scroll bound from the lines that actually paint.
        self.seen_max_w.set(0.0);
    }

    /// Clamp caret and anchor onto the current snapshot (length + char
    /// boundary). O(1) — the boundary walk-back is at most 3 bytes.
    fn clamp_positions_to_doc(&self) {
        let doc = self.doc.borrow();
        let clamp = |mut p: usize| {
            p = p.min(doc.text.len());
            p = openapp_text::grapheme::floor_char_boundary(&doc.text, p);
            p
        };
        let c = self.caret.peek().at;
        if clamp(c) != c {
            self.caret.set(Placed::down(clamp(c)));
        }
        if let Some(a) = self.anchor.peek() {
            if clamp(a) != a {
                self.anchor.set(Some(clamp(a)));
            }
        }
    }

    /// Publish a reindexed-line count to the debug probe (guarded set — this
    /// can run inside paint, mirroring `painted_probe`'s discipline).
    fn publish_reindexed(&self, n: usize) {
        #[cfg(not(any(test, feature = "__test-support")))]
        let _ = n;
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(probe) = &self.reindexed_probe {
            if probe.peek() != n {
                probe.set(n);
            }
        }
    }

    /// Attempt the O(edit) snapshot splice for a declared external edit:
    /// the app replaced snapshot-range `range` with `inserted_len` bytes,
    /// and the model already holds the result. Returns the number of lines
    /// re-scanned, or `None` if the declaration doesn't line up with the
    /// snapshot + model (bounds, char boundaries, resulting length) — the
    /// caller then falls back to the full rebuild. TOTAL: every check uses
    /// non-panicking accessors (`get`, explicit bounds tests), so a wrong
    /// declaration degrades, never panics.
    ///
    /// An undetectably-wrong declaration (lengths and boundaries all match
    /// but the range was misreported) yields a snapshot that diverges from
    /// the model yet stays INTERNALLY coherent — stale-but-consistent
    /// rendering, the same failure mode as mutating the model with no
    /// notify; the next full rebuild converges. Reads never mix snapshot
    /// ranges with live-model bytes.
    fn try_external_splice(
        &self,
        range: core::ops::Range<usize>,
        inserted_len: usize,
    ) -> Option<usize> {
        let mut doc = self.doc.borrow_mut();
        let old_len = doc.text.len();
        if range.start > range.end || range.end > old_len {
            return None;
        }
        if !doc.text.is_char_boundary(range.start) || !doc.text.is_char_boundary(range.end) {
            return None;
        }
        let expected_len = old_len - (range.end - range.start) + inserted_len;
        let inserted: String = {
            let m = self.model.borrow_untracked();
            if m.len().0 != expected_len {
                return None;
            }
            // `full_text()` is Cow::Borrowed (O(1)) for String-backed models;
            // only the inserted span is copied out. `str::get` (not indexing)
            // rejects a mid-scalar declaration as None instead of panicking.
            let full = m.full_text();
            full.get(range.start..range.start + inserted_len)?
                .to_string()
        };
        let Doc { text, index } = &mut *doc;
        text.replace_range(range.clone(), &inserted);
        let rescanned = index.splice(range.clone(), &inserted, text);
        drop(doc);
        self.retain_or_reset_seen_max_w(&range, &inserted);
        Some(rescanned)
    }

    /// `seen_max_w` retention policy (h-scroll clamp bound), applied when the
    /// edit's shape is KNOWN: a pure in-line insertion (`range` empty, no
    /// `\n` inserted) can only widen lines — the learned bound stays a valid
    /// lower bound of the true max, and the widened line re-teaches it when
    /// it paints (it's in the caret's viewport). Any removal might have
    /// shortened/removed the widest line, and an inserted `\n` SPLITS a line
    /// (both can shrink the true max), so those reset to 0 and re-learn from
    /// the visible lines — exactly the pre-incremental behavior. Keeping the
    /// bound on typing is what stops every keystroke from briefly forgetting
    /// the buffer's width.
    fn retain_or_reset_seen_max_w(&self, range: &core::ops::Range<usize>, inserted: &str) {
        if !range.is_empty() || inserted.contains('\n') {
            self.seen_max_w.set(0.0);
        }
    }

    /// The metrics every geometry read of this frame shares — direction, type
    /// scale, padding, the document index and the color bundle — resolved
    /// from the node's cascade. Idempotent: the declared viewport's extent
    /// (committed before the preparation) and the preparation both run it.
    fn prepare_metrics(&self, ctx: &openapp_widget::GeometryCtx<'_>) {
        self.font_size.set_type_scale(&ctx.theme.type_scale);
        // The painting theme first: the cascade stamp resolves the code family
        // over its `code_font_family` (w5-188).
        if **self.app_theme.borrow() != *ctx.app_theme {
            *self.app_theme.borrow_mut() = Rc::new(ctx.app_theme.clone());
        }
        self.stamp_pad_x(ctx.theme);
        self.refresh_doc();
        // Resolve the CodeArea color bundle for this frame — BEFORE any
        // style/shaping (text_style reads the cache). A palette change flips
        // the shape-cache key via the glyph color: one re-shape per theme
        // flip, then steady-state hits. Card w3-04: every field is a role of
        // the painting node's theme (resolved on read by `defaults::code_area`);
        // increase-contrast reaches the editor through the adapted `surface` /
        // `on_background` roles themselves.
        let mut theme = openapp_style::defaults::code_area(ctx.app_theme);
        // The ink and gutter PARTS win over the theme-derived defaults,
        // folded here, once, so every paint and geometry read of the bundle
        // sees the resolved value. A bound `Signal` subscribes in this
        // preparation scope, so a retint re-prepares and repaints.
        theme.caret = self.ink_style.resolve_caret(theme.caret, ctx.app_theme);
        theme.selection = self
            .ink_style
            .resolve_selection(theme.selection, ctx.app_theme);
        theme.find_highlight = self
            .ink_style
            .resolve_find_highlight(theme.find_highlight, ctx.app_theme);
        theme.gutter_background = self
            .gutter_style
            .resolve_background(theme.gutter_background, ctx.app_theme);
        theme.gutter_foreground = self
            .gutter_style
            .resolve_color(theme.gutter_foreground, ctx.app_theme);
        if *self.theme_cache.borrow() != theme {
            *self.theme_cache.borrow_mut() = theme;
        }
    }

    /// The declared viewport's extents: the text view (the bounds
    /// minus gutter and padding) over the line extent and the widest shaped
    /// line. A line shaped wider re-commits in the same frame's converge pass
    /// (pinned: conf_5 `a_code_area_commits_a_*`).
    fn scroll_extents(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: SpaceRect<Committed>,
    ) -> (SpaceRect<Committed>, Size) {
        self.prepare_metrics(ctx);
        let count = self.doc.borrow().index.line_count();
        let text_view = self.text_viewport_w(bounds);
        let max_x = (self.seen_max_w.get() - text_view).max(0.0);
        // The text view sits after the gutter — mirrored in RTL (w5-14c: the
        // declared bar runs along the body's trailing edge).
        // Both the declared viewport and its containing allocation are already
        // Committed; resolve the leading inset without inventing a new owner.
        let leading = bounds.size.width - text_view;
        let body = SpaceRect::<Committed>::new(
            bounds.origin.x + ctx.direction.leading_offset(leading, leading),
            bounds.origin.y,
            text_view,
            bounds.size.height,
        );
        (
            body,
            Size {
                width: text_view + max_x,
                height: self.extent(count),
            },
        )
    }

    /// Width of the text viewport (bounds minus gutter and padding).
    fn text_viewport_w<S>(&self, bounds: SpaceRect<S>) -> f32 {
        let count = self.doc.borrow().index.line_count();
        (bounds.size.width - self.gutter_width(count) - self.pad_x.get() * 2.0).max(1.0)
    }

    fn text_rect(&self, bounds: SpaceRect<Local>, count: usize) -> SpaceRect<Visual> {
        let gutter = self.gutter_width(count);
        self.layout_bounds.visual(
            bounds,
            SpaceRect::new(
                bounds.origin.x + gutter,
                bounds.origin.y,
                (bounds.size.width - gutter).max(0.0),
                bounds.size.height,
            ),
        )
    }

    fn gutter_rect(&self, bounds: SpaceRect<Local>, count: usize) -> SpaceRect<Visual> {
        self.layout_bounds.visual(
            bounds,
            SpaceRect::new(
                bounds.origin.x,
                bounds.origin.y,
                self.gutter_width(count),
                bounds.size.height,
            ),
        )
    }

    /// Gutter band width for the current line count (measured, not
    /// guessed: shapes the widest line number). Memoized on
    /// `(digit_count, font_size)` — this is called several times per paint
    /// AND per mouse event, and without the memo each call allocated the
    /// "999…" string, hashed it, and cloned the style for the shape-cache
    /// probe. Digit count changes O(log₁₀ buffer) times, so the memo hits
    /// essentially always.
    fn gutter_width(&self, line_count: usize) -> f32 {
        if !self.show_gutter {
            return 0.0;
        }
        let digits = line_count.max(1).ilog10() + 1;
        let style = self.gutter_text_style();
        if let Some((d, s, w)) = self.gutter_w_memo.borrow().as_ref() {
            if *d == digits && *s == style {
                return *w;
            }
        }
        let widest = "9".repeat(digits as usize);
        let para = self.gutter_shapes.borrow_mut().shape(
            &widest,
            &self.gutter_text_style(),
            self.layout_bounds.direction().unwrap_or_default(),
        );
        let w = para.intrinsic_size().width + self.pad_x.get() * 2.0;
        *self.gutter_w_memo.borrow_mut() = Some((digits, style, w));
        w
    }

    /// Total content height under the uniform grid.
    fn extent(&self, line_count: usize) -> f32 {
        self.line_projection.get().row_count(line_count) as f32 * self.line_height()
    }

    fn extend_pointer_selection(&self, point: openapp_geo::space::Point<Committed>) {
        let current = (
            self.anchor.peek().unwrap_or(self.caret.peek().at),
            self.caret.peek().at,
        );
        let extended = self.selection_gesture.extend(
            point,
            current,
            || {
                let (line, x) = self.pos_to_line_x(point);
                self.caret_to_line_x(line, x);
                Some(self.caret.peek().at)
            },
            |byte, granularity| {
                let doc = self.doc.borrow();
                let range = match granularity {
                    crate::editor::selection::SelectGranularity::Word => {
                        crate::editor::selection::word_range_at(&doc.text, byte)
                    }
                    _ => crate::editor::selection::line_range_at(&doc.text, byte, false),
                };
                (range.start, range.end)
            },
        );
        if let Some((anchor, active)) = extended {
            self.anchor.set(Some(anchor));
            // w5-141b2 — a character-granular drag placed the caret through
            // the placed hit; keep that placement (word / line ends: default).
            let placed = self.caret.peek();
            self.caret.set(if placed.at == active {
                placed
            } else {
                Placed::down(active)
            });
        }
    }

    /// The normalized selection range, or `None` for a bare caret.
    fn selection_range(&self) -> Option<core::ops::Range<usize>> {
        let a = self.anchor.peek()?;
        let c = self.caret.peek().at;
        if a == c {
            return None;
        }
        Some(a.min(c)..a.max(c))
    }

    // The selection's text, or `None` for a bare caret (the ⌘C/⌘X source).
    // Reads the coherent doc, never the live model.
    //
    // TOTAL by construction (audit-v2 critical): a handle can park an
    // unclamped selection (`select(0..huge)` / mid-scalar offsets) that is
    // consumed by ⌘C/⌘X in the same event burst, BEFORE any paint has run
    // `refresh_doc`'s clamp. So: refresh first (version moved ⇒ clamp
    // runs), then slice defensively — `get` instead of raw indexing, so a
    // residual invalid range degrades to "no selection", never a panic.

    /// The range an editing keystroke replaces: the selection when there is
    /// one, else the collapsed caret.
    fn replace_target(&self) -> core::ops::Range<usize> {
        let at = self.caret.peek().at;
        self.selection_range().unwrap_or(at..at)
    }

    /// First..=last line touched by the selection (or the caret's line).
    fn selected_line_block(&self) -> (usize, usize) {
        let doc = self.doc.borrow();
        match self.selection_range() {
            Some(sel) => (
                doc.index.line_of_byte(sel.start),
                doc.index.line_of_byte(sel.end),
            ),
            None => {
                let l = doc.index.line_of_byte(self.caret.peek().at);
                (l, l)
            }
        }
    }

    /// Bracket `f`'s edits into ONE undo transaction when the model owns
    /// an edit history (any `EditHistory<_>`, `StyledString`, … — the
    /// `TextModel::try_begin_transaction` transaction door); history-less
    /// models run unbracketed (no undo to group).
    fn with_undo_transaction(&self, f: impl FnOnce(&Self)) {
        let opened = self.model.borrow_mut().try_begin_transaction();
        f(self);
        if opened {
            self.model.borrow_mut().try_commit_transaction();
        }
    }

    /// The spaces one indent step inserts or removes: [`Self::tab_columns`]
    /// wide, [`DEFAULT_INDENT_COLUMNS`] when unset.
    fn indent_unit(&self) -> String {
        " ".repeat(usize::from(
            self.tab_columns.unwrap_or(DEFAULT_INDENT_COLUMNS),
        ))
    }

    /// Block-indent: prefix [`Self::indent_unit`] to every line in the selected block
    /// (bottom-up so earlier line starts stay valid), then re-select the
    /// whole block so a follow-up Tab/⇧Tab keeps operating on it. The
    /// whole block is ONE undo transaction.
    fn indent_lines(&self, ctx: &mut EventCtx<'_>) {
        let (first, last) = self.selected_line_block();
        let unit = self.indent_unit();
        self.with_undo_transaction(|this| {
            for line in (first..=last).rev() {
                let start = this.doc.borrow().index.line_range(line).start;
                this.edit(ctx, start..start, &unit);
            }
        });
        let (block_start, block_end) = {
            let doc = self.doc.borrow();
            (
                doc.index.line_range(first).start,
                doc.index.line_range(last).end,
            )
        };
        self.anchor.set(Some(block_start));
        self.caret.set(Placed::down(block_end));
        self.publish_caret_band();
    }

    /// ⇧Tab outdent: strip up to one [`Self::indent_unit`]'s worth of leading spaces (or
    /// one leading hard tab) from every line in the block. Returns whether
    /// ANYTHING was removed — a bare-caret ⇧Tab on an unindented line
    /// stays `Ignored` so the reverse focus-traversal escape out of this
    /// `wants_tab` widget survives (the recorded Tab-opt-in convention).
    fn outdent_lines(&self, ctx: &mut EventCtx<'_>) -> bool {
        let (first, last) = self.selected_line_block();
        let width = self.indent_unit().len();
        let mut removed_any = false;
        self.with_undo_transaction(|this| {
            for line in (first..=last).rev() {
                let (start, strip) = {
                    let doc = this.doc.borrow();
                    let range = doc.index.line_range(line);
                    let text = &doc.text[range.clone()];
                    let strip = if text.starts_with('\t') {
                        1
                    } else {
                        text.bytes().take(width).take_while(|&b| b == b' ').count()
                    };
                    (range.start, strip)
                };
                if strip > 0 {
                    this.edit(ctx, start..start + strip, "");
                    removed_any = true;
                }
            }
        });
        if removed_any {
            let (block_start, block_end) = {
                let doc = self.doc.borrow();
                (
                    doc.index.line_range(first).start,
                    doc.index.line_range(last).end,
                )
            };
            if first != last {
                self.anchor.set(Some(block_start));
                self.caret.set(Placed::down(block_end));
            }
            self.publish_caret_band();
        }
        removed_any
    }

    /// Lines that fit the committed viewport (≥1) — the PageUp/PageDown
    /// stride.
    fn page_lines(&self) -> usize {
        let h = self
            .layout_bounds
            .get()
            .map(|b| b.size.height)
            .unwrap_or(0.0);
        ((h / self.line_height()).floor() as usize).max(1)
    }

    /// Findable seam — coherent plaintext snapshot.
    pub(crate) fn revision_for_findable(&self) -> u64 {
        self.model.borrow_untracked().version()
    }

    pub(crate) fn plaintext_for_findable(&self) -> String {
        self.refresh_doc();
        self.doc.borrow().text.clone()
    }

    /// Findable seam — set/clear the CURRENT match highlight and
    /// repaint (whole-widget: Findable calls have no dispatch context).
    pub(crate) fn set_find_highlight_for_findable(&self, range: Option<core::ops::Range<usize>>) {
        *self.find_highlight.borrow_mut() = range;
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    /// Findable seam — scroll the match's first line into view
    /// (vertical; the caret is NOT moved — find navigation must not
    /// disturb the edit position until the user acts).
    pub(crate) fn scroll_match_into_view_for_findable(&self, byte: usize) {
        self.refresh_doc();
        if self.layout_bounds.get().is_none() {
            return;
        }
        let lh = self.line_height();
        let line = {
            let doc = self.doc.borrow();
            doc.index.line_of_byte(byte.min(doc.text.len()))
        };
        let top = self.line_top(line);
        let bottom = top + lh;
        let offset = self.scroll.offset_signal().peek();
        let viewport = self.scroll.viewport_size_signal().peek();
        let view_bottom = offset.y + viewport.height;
        // w7-15c — through the engine: the match's line band, as wide as the
        // view at the current horizontal offset (so x stays put), revealed in
        // this viewport and every enclosing one.
        if top < offset.y || bottom > view_bottom {
            if let Some(node) = self.mounted.get() {
                node.reveal_content(SpaceRect::<openapp_geo::space::Content>::new(
                    offset.x,
                    top,
                    viewport.width,
                    lh,
                ));
            }
            self.scroll.note_scroll_activity();
        }
    }

    /// Findable seam — replace `range` with `with` through the
    /// caret-recording path (single ⌘Z undoes it; `CodeAreaHandle::replace`'s
    /// exact mechanics: splice queued, version published, mounted repaint requested).
    pub(crate) fn replace_for_findable(
        &self,
        range: core::ops::Range<usize>,
        with: &str,
    ) -> Result<(), ()> {
        if !self.edit_gate.permits_edit() {
            return Err(());
        }
        let result = {
            let mut m = self.model.borrow_mut();
            let len = m.len().0;
            let caret_before = m.byte_to_caret_pos(BytePos(self.caret.peek().at.min(len)));
            m.replace_recording_caret(BytePos(range.start)..BytePos(range.end), with, caret_before)
        };
        match result {
            Ok(new_pos) => {
                self.caret.set(Placed::down(new_pos.0));
                self.anchor.set(None);

                crate::editor::caret::repaint(&self.editor_repaint);
                Ok(())
            }
            Err(_) => Err(()),
        }
    }

    /// Open a Replace-All undo transaction through the object-safe
    /// [`TextModel::try_begin_transaction`] transaction door. Returns
    /// `true` when the bound model owns an undo history that accepted the
    /// bracket (`EditHistory<GapBuffer>` under the CodeArea ship-gate config,
    /// `EditHistory<openapp_text::GapBuffer>`, …); `false` for a history-less model. Supersedes
    /// the concrete `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()` seam, which opened
    /// no transaction for a non-`String` inner buffer, so a Replace-All over
    /// `EditHistory<GapBuffer>` recorded N undo steps instead of one.
    pub(crate) fn begin_undo_transaction_for_findable(&self) -> bool {
        self.edit_gate.permits_edit() && self.model.borrow_mut().try_begin_transaction()
    }

    /// Close the Replace-All transaction opened by
    /// [`Self::begin_undo_transaction_for_findable`], through the same funnel.
    pub(crate) fn commit_undo_transaction_for_findable(&self) {
        let _ = self.model.borrow_mut().try_commit_transaction();
    }

    /// Mutate the model: replace `range` with `with`, land the caret at the
    /// model-reported position, drop any selection, bump the version.
    ///
    /// Routes through `replace_recording_caret` (NOT bare `replace`): an
    /// `EditHistory` records the transaction's real pre-edit caret, so
    /// undo/redo restore position instead of the trait-default sentinel
    /// `CaretPos(0)` (audit-v3: every ⌘Z teleported caret + viewport to the
    /// buffer top). Non-history models ignore the extra argument.
    ///
    /// THE per-keystroke cost move: the widget knows this exact
    /// `(range, with)`, so on success it SPLICES the coherent snapshot —
    /// `Doc.text.replace_range` + [`LineIndex::splice`] together, preserving
    /// the snapshot invariant — instead of leaving a version-bump for
    /// `refresh_doc` to answer with an O(buffer) copy + `from_text`. The
    /// splice is only taken when the snapshot provably matches the pre-edit
    /// model (`TextModel::version` sync); otherwise the bump falls through
    /// to the full-rebuild path as before.
    fn edit(&self, ctx: &mut EventCtx<'_>, range: core::ops::Range<usize>, with: &str) {
        // Read-only viewer: every user-input mutation funnels here
        // (typing, backspace/delete, Enter, Tab/indent, paste, IME
        // commit) — one guard covers them all.
        if !self.edit_gate.permits_edit() {
            return;
        }
        let (result, in_sync) = {
            let mut m = self.model.borrow_mut();
            let in_sync = self.indexed_version.get() == Some(self.model.revision());
            let caret_before = m.byte_to_caret_pos(BytePos(self.caret.peek().at.min(m.len().0)));
            let r = m.replace_recording_caret(
                BytePos(range.start)..BytePos(range.end),
                with,
                caret_before,
            );
            (r, in_sync)
        };
        if let Ok(new_pos) = result {
            // Seam #4 — capture the edit's damage shape BEFORE the splice
            // mutates the snapshot: an edit whose removed range contains a
            // '\n' (line join) or that inserts one (line split) renumbers
            // and vertically shifts every following line — the band extends
            // to the widget bottom (the full-width band also covers the
            // renumbering gutter). An in-line edit dirties one line band.
            // Out-of-sync edits (snapshot didn't match the model) have no
            // trustworthy line geometry — `None` routes to the whole-widget
            // fallback below.
            let band = if in_sync {
                let doc = self.doc.borrow();
                let to_bottom = with.contains('\n')
                    || doc
                        .text
                        .get(range.clone())
                        .is_some_and(|t| t.contains('\n'));
                Some((doc.index.line_of_byte(range.start), to_bottom))
            } else {
                None
            };
            if in_sync {
                // Scoped: `publish_caret_band` (below) re-borrows `doc`.
                let rescanned = {
                    let mut doc = self.doc.borrow_mut();
                    let Doc { text, index } = &mut *doc;
                    text.replace_range(range.clone(), with);
                    index.splice(range.clone(), with, text)
                };
                self.publish_reindexed(rescanned);
                self.retain_or_reset_seen_max_w(&range, with);
            }
            // An out-of-sync snapshot is rebuilt at the next refresh.
            // Keep app decorations bound to their text: remap every range
            // across this edit (before=hold, after=shift, inside=collapse,
            // straddle=absorb). Without this, deleting bytes ABOVE a
            // decorated word visibly slides its highlight onto neighboring
            // text (live-smoke report). Undo/redo swap the whole buffer and
            // carry no edit range — remapping across those stays app-side.
            // The remap only WRITES when something moved. What it changes on
            // screen is inside this edit's own damage: a decoration behind
            // the edit moves with its text, and one the edit touched is on a
            // damaged line. So the write is marked as this editor's own and
            // does not repaint the whole editor.
            if let Some(decos) = &self.decorations {
                remap_bound_decorations(decos, &range, with.len(), Some(&self.own_decorations));
            }
            self.caret.set(Placed::down(new_pos.0));
            self.anchor.set(None);
            if in_sync {
                // The spliced snapshot IS the post-edit state: stamp it so
                // the ensuing refresh_doc calls (publish_caret_band,
                // paint) are O(1) no-ops instead of O(buffer) rebuilds.
                self.indexed_version.set(Some(self.model.revision()));
            }
            self.publish_caret_band();
            // Seam #4 — the damage tail. A known band → line-granular
            // `damage_rect` (the caret sliver rides the post-dispatch tail,
            // which sees the caret move above). Unknown shape → the honest
            // whole-widget subscription bump.
            match band {
                Some((line, to_bottom)) => self.damage_edit_band(ctx, line, to_bottom),
                None => {
                    if let Some(bounds) = self.layout_bounds.get() {
                        ctx.damage_rect(SpaceRect::<Local>::new(
                            0.0,
                            0.0,
                            bounds.size.width,
                            bounds.size.height,
                        ));
                    } else {
                        crate::editor::caret::repaint(&self.editor_repaint);
                    }
                }
            }
        }
    }

    /// Raise the seam-#4 line-band damage for an edit at `line`
    /// (widget-LOCAL, full width so the gutter and any h-scroll position are
    /// covered; `to_bottom` = a line split/join shifted everything below).
    /// One line of overscan each side: an oversized highlighted run (per-run
    /// `size` override) inks past its 19.5px grid row, and ±lh covers any
    /// sane token size without giving up granularity. Never painted (no
    /// geometry to damage against) → whole-widget fallback; band fully
    /// scrolled out → the pixels didn't change on screen, nothing to raise
    /// (scroll frames repaint fully via the subscribed scroll signals).
    fn damage_edit_band(&self, ctx: &mut EventCtx<'_>, line: usize, to_bottom: bool) {
        let Some(bounds) = self.layout_bounds.get() else {
            crate::editor::caret::repaint(&self.editor_repaint);
            return;
        };
        let lh = self.line_height();
        let y = self.line_top(line) - self.scroll.offset_signal().peek().y;
        let top = (y - lh).max(0.0);
        let bottom = if to_bottom {
            bounds.size.height
        } else {
            (y + 2.0 * lh).min(bounds.size.height)
        };
        if bottom > top {
            ctx.damage_rect(SpaceRect::<Local>::new(
                0.0,
                top,
                bounds.size.width,
                bottom - top,
            ));
        }
    }

    /// **Seam #4 — the post-dispatch damage tail**, called by the `handle`
    /// wrapper after every `Handled` event. ONE choke point instead of
    /// per-arm discipline: compare the caret/anchor against their
    /// pre-dispatch snapshot; on any movement, refresh the [`CaretView`]
    /// caches FIRST (the runtime's drains recompute nothing for a custom
    /// surface — they read the registered resolvers, which read these
    /// cells; a stale cell would union two copies of the OLD sliver and
    /// leave the moved caret unpainted), then raise `damage_caret` (also
    /// re-solidifies the blink) and, when the selection region changed,
    /// `damage_selection`.
    fn post_dispatch_damage(
        &self,
        ctx: &mut EventCtx<'_>,
        pre_caret: Placed<usize>,
        pre_anchor: Option<usize>,
    ) {
        crate::editor::caret::post_dispatch(
            ctx,
            pre_caret,
            pre_anchor,
            self.caret.peek(),
            self.anchor.peek(),
            || {
                self.refresh_caret_cache();
                self.refresh_selection_cache();
            },
        );
    }

    /// Recompute the widget-LOCAL caret bar rect into `last_caret_local`
    /// (the [`CaretView`] resolver's backing cell) from the CURRENT
    /// doc/caret/scroll — the same geometry paint's caret branch publishes.
    /// `None` when the caret line is scrolled off-screen.
    fn refresh_caret_cache(&self) {
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        let Some(caret_width) = self.caret_width.get() else {
            return; // not prepared yet: no theme width to stamp.
        };
        self.refresh_doc();
        let lh = self.line_height();
        let (line, cx) = self.visual_caret_x();
        let y = self.line_top(line) - self.scroll.offset_signal().peek().y;
        if y + lh < 0.0 || y > bounds.size.height {
            self.last_caret_local.set_if_changed(None);
            return;
        }
        let count = self.doc.borrow().index.line_count();
        let local = SpaceRect::<Local>::new(0.0, 0.0, bounds.size.width, bounds.size.height);
        let x = self.text_rect(local, count).origin.x + self.pad_x.get() + cx
            - self.scroll.offset_signal().peek().x;
        self.last_caret_local
            .set_if_changed(Some(SpaceRect::<Local>::new(x, y, caret_width, lh)));
    }

    /// Recompute the widget-LOCAL selection bounding band into
    /// `last_selection_local` (the `CaretView::selection_rect` resolver's
    /// backing cell): full text width over the selection's on-screen line
    /// range. Over-approximation is safe (it is a damage bound); precise
    /// per-line x-extents would save a few repainted pixels at the cost of
    /// shaping every selected line at dispatch time.
    fn refresh_selection_cache(&self) {
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        let Some(sel) = self.selection_range() else {
            self.last_selection_local.set(None);
            return;
        };
        let lh = self.line_height();
        let (first, last) = {
            let doc = self.doc.borrow();
            (
                doc.index.line_of_byte(sel.start),
                doc.index.line_of_byte(sel.end),
            )
        };
        let top = (self.line_top(first) - self.scroll.offset_signal().peek().y).max(0.0);
        let bottom = ((self.line_top(last) + lh) - self.scroll.offset_signal().peek().y)
            .min(bounds.size.height);
        if bottom <= top {
            self.last_selection_local.set(None);
            return;
        }
        self.last_selection_local.set(Some(SpaceRect::<Local>::new(
            0.0,
            top,
            bounds.size.width,
            bottom - top,
        )));
    }

    /// **The caret follow, through the engine.** Publishes the
    /// caret's rect (the logical content frame: its line band, and its x with
    /// a 4 px trailing margin so the bar isn't glued to the edge while typing)
    /// into [`Self::caret_follow`]; the declared viewport's `.follow` reveals
    /// a CHANGED rect at the next commit — both axes, clamped, the same frame
    /// — chains every enclosing viewport, and flashes the bar when it moved
    /// (ruling Q1). An unchanged rect reveals nothing, so a wheel between two
    /// caret moves is never fought. During an IME composition the tracked x
    /// is the COMPOSITION caret (`visual_caret_x`; no preedit == `caret_x`),
    /// so a preedit wider than the view keeps its composition point on
    /// screen.
    fn caret_band(&self) -> Option<SpaceRect<openapp_geo::space::Content>> {
        self.refresh_doc();
        self.layout_bounds.get()?;
        let lh = self.line_height();
        let line = self.doc.borrow().index.line_of_byte(self.caret.peek().at);
        let top = self.line_top(line);
        let (_, cx) = self.visual_caret_x();
        // Ruling (b) — the caret's x is learned into the declared extent
        // BEFORE the follow is published: the extent's widest-line memo
        // (`seen_max_w`) only learns the visible lines in the preparation,
        // which runs after the commit that reveals, so a caret past every
        // line seen so far (typing at a long line's end, a wide IME
        // composition) would be clamped short of it.
        let width = self.caret_width.get().unwrap_or(1.0);
        self.seen_max_w.set(self.seen_max_w.get().max(cx + width));
        Some(SpaceRect::new(cx, top, width, lh))
    }

    fn publish_caret_band(&self) {
        crate::editor::reveal::reveal_caret(
            self.mounted.get(),
            &self.caret_follow,
            self.caret_band(),
            true,
        );
    }

    /// Map an event position (recipient space) to `(line, line-local x)`.
    fn pos_to_line_x(&self, pos: SpacePoint<Committed>) -> (usize, f32) {
        let lh = self.line_height();
        let count = self.doc.borrow().index.line_count();
        let local = self.layout_bounds.to_local(pos);
        let row = ((local.y + self.scroll.offset_signal().peek().y).max(0.0) / lh).floor() as usize;
        let line = self.line_projection.get().nearest_line(row, count);
        // The text band in the same LOCAL space (`to_local` first, then the
        // direction's mirror inside the origin-zero box).
        let local_bounds = SpaceRect::<Local> {
            origin: SpacePoint::ZERO,
            size: self.layout_bounds.peek().unwrap_or_default().size,
        };
        let text = self.text_rect(local_bounds, count);
        let x = local.x - text.origin.x - self.pad_x.get() + self.scroll.offset_signal().peek().x;
        (line, x)
    }

    /// THE shape entry for buffer lines — every consumer (paint, hit-test,
    /// caret x) MUST come through here so highlighted and plain shapings
    /// never mix: a bold/italic token changes glyph advances, and a
    /// geometry answer from a plain shaping of a highlighted line drifts
    /// columns. (The gutter keeps its own plain cache.)
    /// Resolve [`Self::tab_columns`] to logical px: columns × the space
    /// advance of the current font (memoized on the font-size bits — a
    /// cache-generation input the shape cache flushes on, so the memo
    /// only saves the probe shaping, not correctness).
    fn resolved_tab_width(&self) -> Option<f32> {
        let columns = self.tab_columns?;
        let key = self.text_style();
        if let Some((k, px)) = self.tab_px_memo.borrow().as_ref() {
            if *k == key {
                return Some(*px);
            }
        }
        let space_advance = self
            .shapes
            .borrow_mut()
            .shape(
                " ",
                &self.text_style(),
                self.layout_bounds.direction().unwrap_or_default(),
            )
            .intrinsic_size()
            .width;
        let px = space_advance.max(1.0) * columns as f32;
        *self.tab_px_memo.borrow_mut() = Some((key, px));
        Some(px)
    }

    /// One display-line shaping path for preparation and rendering. Composition
    /// is view-only, but its paragraph width is still part of scroll geometry.
    #[allow(clippy::type_complexity)]
    fn shape_display_line(
        &self,
        line: usize,
        start: usize,
        text: &str,
        style: &TextStyle,
        compose: bool,
        theme: &openapp_style::Theme,
    ) -> (
        Rc<LaidOutParagraph>,
        Option<(usize, usize, Option<(usize, usize)>)>,
    ) {
        if compose {
            if let Some((pre, cursor)) = self.preedit.snapshot().as_ref() {
                let local = (self.caret.peek().at - start).min(text.len());
                let composed = format!("{}{}{}", &text[..local], pre, &text[local..]);
                let para = self.shapes.borrow_mut().shape(
                    &composed,
                    style,
                    self.layout_bounds.direction().unwrap_or_default(),
                );
                return (para, Some((local, pre.len(), *cursor)));
            }
        }
        (self.shape_line(line, text, style, theme), None)
    }

    fn shape_line(
        &self,
        line: usize,
        text: &str,
        style: &TextStyle,
        theme: &openapp_style::Theme,
    ) -> Rc<LaidOutParagraph> {
        // ONE choke point for tab width — every geometry consumer
        // (paint, hit-test, caret-x) shapes through here, so painted
        // stops and byte geometry cannot disagree. set_tab_width is a
        // cheap compare; a real change flushes the cache (correctly:
        // entries embed gap advances). NOTE the two-step: the receiver's
        // borrow_mut() is evaluated BEFORE the argument, and
        // resolved_tab_width borrows the same RefCell — a one-liner here
        // is a guaranteed double-borrow panic.
        let tab_width = self.resolved_tab_width();
        self.shapes.borrow_mut().set_tab_width(tab_width);
        match &self.highlighter {
            Some(tokenize) => {
                let spans = tokenize(text, line, theme);
                self.shapes.borrow_mut().shape_highlighted(
                    text,
                    &spans,
                    style,
                    self.layout_bounds.direction().unwrap_or_default(),
                )
            }
            None => self.shapes.borrow_mut().shape(
                text,
                style,
                self.layout_bounds.direction().unwrap_or_default(),
            ),
        }
    }

    /// Caret motion helper: place the caret on `line` at the x offset
    /// `target_x` (line-local px), snapped to a shaped-glyph boundary, and
    /// follow it (keys, a drag past the edge).
    fn caret_to_line_x(&self, line: usize, target_x: f32) {
        self.place_caret_on_line_x(line, target_x);
        self.publish_caret_band();
    }

    /// **A POINTER-placed caret** (a press): placed
    /// like [`Self::caret_to_line_x`] but the follow is DISARMED, not armed —
    /// the user put the caret where they can see it (NSTextView scrolls on a
    /// keyboard / edit caret move, not on a click), so nothing scrolls.
    /// Disarming (`None`) also makes the next key move's rect a
    /// change even if it returns to the last followed one.
    fn press_caret_to_line_x(&self, line: usize, target_x: f32) {
        self.place_caret_on_line_x(line, target_x);
        self.pressed_caret.set(Some(self.caret.peek().at));
        self.vertical_goal.set(None);
        self.caret_follow.set_if_changed(None);
    }

    fn place_caret_on_line_x(&self, line: usize, target_x: f32) {
        // Scope the doc borrow: `publish_caret_band` re-borrows it.
        let (range, local) = {
            let doc = self.doc.borrow();
            let line = line.min(doc.index.line_count() - 1);
            let range = doc.index.line_range(line);
            let text = &doc.text[range.clone()];
            let para = self.shape_line(line, text, &self.text_style(), &self.stored_app_theme());
            // w5-141b2 — the PLACED hit: the offset and the side of a
            // direction boundary the point stands on.
            let (local, affinity) = openapp_text::hit_test_paragraph_placed(
                &para,
                SpacePoint::<Local>::new(target_x.max(0.0), self.line_height() / 2.0),
            );
            (range, (local.min(text.len()), affinity))
        };
        let (local, affinity) = local;
        self.caret.set(Placed::new(range.start + local, affinity));
    }

    /// **`byte` standing at `affinity`, normalised** against its
    /// painted line: [`Affinity::Upstream`] only where it is a different
    /// place than downstream (a direction boundary — CodeArea's lines never
    /// wrap). The keyboard's placed writes (→, End) go through it.
    fn placed(&self, byte: usize, affinity: openapp_text::Affinity) -> Placed<usize> {
        if affinity == openapp_text::Affinity::Downstream {
            return Placed::down(byte);
        }
        let doc = self.doc.borrow();
        let byte = byte.min(doc.text.len());
        let line = doc.index.line_of_byte(byte);
        let range = doc.index.line_range(line);
        let text = &doc.text[range.clone()];
        let para = self.shape_line(line, text, &self.text_style(), &self.stored_app_theme());
        let local = (byte - range.start).min(text.len());
        Placed::new(byte, para.placed_affinity(BytePos(local), affinity))
    }

    /// Undo the last edit transaction through the model's own history —
    /// the `TextModel::try_undo` history door, so ANY history-bearing
    /// model works (`EditHistory<openapp_text::GapBuffer>`, `EditHistory<GapBuffer>`,
    /// `StyledString`, …), with no concrete downcast. A non-history model
    /// (bare `String`, bare `GapBuffer`, …) and an empty undo stack are
    /// both a quiet `false` (same merged contract the old downcast had).
    fn try_undo(&self) -> bool {
        if !self.edit_gate.permits_edit() {
            return false;
        }
        self.history_op(|m| m.try_undo())
    }

    /// Redo — see [`Self::try_undo`].
    fn try_redo(&self) -> bool {
        if !self.edit_gate.permits_edit() {
            return false;
        }
        self.history_op(|m| m.try_redo())
    }

    fn history_op(
        &self,
        op: impl FnOnce(&mut openapp_text::SharedTextEdit<'_, M>) -> Option<openapp_text::CaretPos>,
    ) -> bool {
        let restored = {
            let mut model = self.model.borrow_mut();
            op(&mut model)
        };
        match restored {
            Some(pos) => {
                let byte = self.model.borrow_untracked().caret_pos_to_byte(pos);
                self.caret.set(Placed::down(byte.0));
                self.anchor.set(None);
                // Seam #4 — a buffer swap has no known band: whole-widget.
                crate::editor::caret::repaint(&self.editor_repaint);
                self.publish_caret_band();
                true
            }
            None => false,
        }
    }

    /// The line of the caret and the x an Up/Down/Page move aims at: the x the
    /// previous such move aimed at while the caret still stands where it landed,
    /// else the caret's own.
    fn vertical_aim(&self) -> (usize, f32) {
        let (line, x) = self.caret_x();
        let at = self.caret.peek().at;
        let kept = self.vertical_goal.get().filter(|(landed, _)| *landed == at);
        (line, kept.map_or(x, |(_, goal)| goal))
    }

    /// Move the caret to `line`, aiming at `x`, and keep the aim for the next
    /// vertical move.
    fn vertical_move(&self, line: usize, x: f32) {
        self.caret_to_line_x(line, x);
        self.vertical_goal.set(Some((self.caret.peek().at, x)));
    }

    /// The caret's line-local x (px) on its current line.
    fn caret_x(&self) -> (usize, f32) {
        let doc = self.doc.borrow();
        let line = doc.index.line_of_byte(self.caret.peek().at);
        let range = doc.index.line_range(line);
        let text = &doc.text[range.clone()];
        let para = self.shape_line(line, text, &self.text_style(), &self.stored_app_theme());
        let placed = self.caret.peek();
        let local = (placed.at - range.start).min(text.len());
        // w5-141b2 — the caret where it stands.
        (
            line,
            para.caret_rect_at(BytePos(local), placed.affinity).origin.x,
        )
    }

    /// The VISUAL caret's `(line, line-local x)` — the point PAINT draws the
    /// bar at. With an active IME preedit the composed string is shaped in
    /// place of the line text and the bar sits at the IME cursor WITHIN it
    /// (see the paint body), so the caret can be a FULL preedit-width right of
    /// the real caret — the geometry [`Self::publish_caret_band`] must
    /// chase to keep the composition point on screen. With no preedit this is
    /// byte-identical to [`Self::caret_x`]. Mirrors paint's composed-string
    /// shaping exactly (plain `shape`, no highlighter — tokens must not shift
    /// under provisional text).
    fn visual_caret_x(&self) -> (usize, f32) {
        let Some((pre, cursor)) = self.preedit.snapshot() else {
            return self.caret_x();
        };
        let doc = self.doc.borrow();
        let line = doc.index.line_of_byte(self.caret.peek().at);
        let range = doc.index.line_range(line);
        let text = &doc.text[range.clone()];
        let local = (self.caret.peek().at - range.start).min(text.len());
        let composed = format!("{}{}{}", &text[..local], pre, &text[local..]);
        let para = self.shapes.borrow_mut().shape(
            &composed,
            &self.text_style(),
            self.layout_bounds.direction().unwrap_or_default(),
        );
        // The bar sits at `local + cursor.end` (clamped into the preedit) —
        // the same offset paint's caret branch computes.
        let vlocal = local + crate::editor::DocumentPreedit::caret_end(&pre, cursor);
        // Inside a composition: the default place, named (w5-141b2).
        (
            line,
            para.caret_rect_at(BytePos(vlocal), openapp_text::Affinity::Downstream)
                .origin
                .x,
        )
    }

    /// The model text with any active IME preedit spliced in at the caret —
    /// the buffer an AT should see during composition (#14). The splice is
    /// AX-read-only: the model itself never carries the provisional preedit
    /// (every geometry/edit path reads `self.doc`). No preedit → the bare
    /// model text.
    fn ax_visible_value(&self) -> String {
        let doc = self.doc.borrow();
        match self.preedit.snapshot() {
            Some((pre, _)) => {
                let caret = self.caret.peek().at.min(doc.text.len());
                let mut s = String::with_capacity(doc.text.len() + pre.len());
                s.push_str(&doc.text[..caret]);
                s.push_str(&pre);
                s.push_str(&doc.text[caret..]);
                s
            }
            None => doc.text.clone(),
        }
    }
}

/// CodeArea's read projections for its handle, the pull
/// editors' observation shape over CodeArea's byte-addressed caret: the caret
/// byte, the normalized selection (bytes), and keyboard focus DERIVED from the
/// node's runtime FOCUS bit (one focus producer, bound at mount;
/// `false` before it — no private mirror).
struct CodeAreaObservation {
    caret: openapp_signals::ReadSignal<usize>,
    selection: openapp_signals::ReadSignal<Option<core::ops::Range<usize>>>,
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    has_focus: openapp_signals::ReadSignal<bool>,
}

impl CodeAreaObservation {
    fn new(caret: Signal<Placed<usize>>, anchor: Signal<Option<usize>>) -> Rc<Self> {
        let node_states = openapp_widget::MountBound::new();
        let at = caret.clone();
        Rc::new(Self {
            caret: openapp_signals::derived(move || at.get().at),
            selection: openapp_signals::derived(move || {
                let a = anchor.get()?;
                let c = caret.get().at;
                (a != c).then(|| a.min(c)..a.max(c))
            }),
            has_focus: openapp_signals::derived({
                let states = node_states.clone();
                move || {
                    states
                        .get()
                        .is_some_and(|bits| bits & openapp_widget::pseudo::FOCUS != 0)
                }
            }),
            node_states,
        })
    }
}

/// The shared state a [`CodeAreaHandle`] drives once attached: the widget's
/// buffer, caret and view cells (all `Rc`/`Signal` handles).
///
/// Every mutator bumps the widget's version signal, so the widget's
/// coherent snapshot refreshes (and caret/anchor re-clamp) on the next
/// frame. Positions are byte offsets into the buffer.
pub(crate) struct CodeAreaControl<M: TextModel + 'static> {
    spell: Rc<crate::spell_runner::SpellRunner>,
    document_view: crate::editor::DocumentSlot,
    editor_repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    edit_gate: Rc<crate::editor::EditGate>,
    model: openapp_text::SharedTextModel<M>,

    caret: Signal<Placed<usize>>,
    anchor: Signal<Option<usize>>,
    /// Shared with the widget — the read projections.
    observation: Rc<CodeAreaObservation>,
    /// The widget's mount-bound identity publication, read-only.
    widget_id_cell: openapp_signals::ReadSignal<Option<openapp_geo::WidgetId>>,
    scroll: openapp_widget::ScrollController,
    line_projection: MaybeSignal<openapp_text::LineProjection>,
    /// Shared with the widget — its mount (`scroll_to_line` reveals
    /// through the engine).
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    /// Live (shared) — see the widget field's rustdoc.
    font_size: crate::typography::ContentFontSize,
    /// Shared with the widget — the line grid's multiplier.
    line_multiplier: Rc<Cell<f32>>,
    /// Shared with the widget — see the model publication.
    /// Shared with the widget — the live IME preedit cell (see
    /// [`CodeArea::preedit`]). Lets a handle mutator settle an in-flight
    /// composition before it writes the model, so the stale
    /// preedit can't linger over the freshly-written buffer.
    preedit: crate::editor::DocumentPreedit,
    /// Shared with the widget — the app-bound decorations `Signal` (see
    /// [`CodeArea::decorations`]). A programmatic [`Self::edit`] is an edit
    /// the surface makes, so it remaps these ranges across the splice for
    /// parity with the keyboard path (the highlight follows its text).
    decorations: Option<openapp_signals::SignalBinding<Vec<Decoration>>>,
}

impl<M: TextModel + 'static> Clone for CodeAreaControl<M> {
    fn clone(&self) -> Self {
        CodeAreaControl {
            spell: Rc::clone(&self.spell),
            document_view: Rc::clone(&self.document_view),
            editor_repaint: Rc::clone(&self.editor_repaint),
            edit_gate: Rc::clone(&self.edit_gate),
            model: self.model.clone(),
            caret: self.caret.clone(),
            anchor: self.anchor.clone(),
            observation: Rc::clone(&self.observation),
            widget_id_cell: self.widget_id_cell.clone(),
            scroll: self.scroll.clone(),
            line_projection: self.line_projection.clone(),
            mounted: Rc::clone(&self.mounted),
            font_size: self.font_size.clone(),
            line_multiplier: Rc::clone(&self.line_multiplier),
            preedit: self.preedit.clone(),
            decorations: self.decorations.clone(),
        }
    }
}

impl<M: TextModel + 'static> CodeAreaControl<M> {
    /// Write the spelling configuration owned by this editor.
    pub fn set_spellcheck(&self, enabled: bool) {
        self.spell.set_enabled(enabled);
    }
    /// Install a provider on this editor's canonical session.
    pub fn install_spell_provider<P: openapp_text::SpellCheckProvider + Send + Sync + 'static>(
        &self,
        provider: P,
    ) {
        self.spell.install_provider(std::sync::Arc::new(provider));
    }

    /// Copy the primary selection through the shared editor clipboard policy.
    pub fn copy(&self) -> bool {
        crate::editor::clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            crate::editor::clipboard::ClipboardCommand::Copy,
        )
    }
    /// Cut the primary selection through the shared editor clipboard policy.
    pub fn cut(&self) -> bool {
        crate::editor::clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            crate::editor::clipboard::ClipboardCommand::Cut,
        )
    }
    /// Paste at the primary selection through the shared editor clipboard policy.
    pub fn paste(&self) -> bool {
        crate::editor::clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            crate::editor::clipboard::ClipboardCommand::Paste,
        )
    }

    /// The buffer's full text.
    pub fn text(&self) -> openapp_text::TextView {
        self.model.text_view()
    }

    /// **__test-support:** whether an inline IME composition (preedit)
    /// is currently in flight. CodeArea is a IME opt-out — its
    /// composition lives in the widget-side [`CodeArea::preedit`] cell (the
    /// model is never marked), so this reads that shared cell directly (the
    /// real observable a `composition_range()` gives the model-backed
    /// editors). Used by the handle-mutator / paste abort witnesses.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ime_composing_for_test(&self) -> bool {
        self.preedit.is_active()
    }

    /// Settle an in-flight inline IME composition before a
    /// programmatic mutator (`set_text` / `replace`) or a paste. CodeArea is an
    /// IME opt-out — its composition lives in the widget-side [`CodeArea::preedit`]
    /// cell, and the model is never marked — so aborting means dropping that
    /// provisional preedit so it can't linger over the freshly-written buffer (a
    /// stale composed run rendered inline on the caret line, and spliced into the
    /// preedit-aware AccessKit value). Returns whether a preedit was cleared. The
    /// mounted repaint repaints the caret line and republishes the AX node.
    pub(crate) fn abort_composition(&self) -> bool {
        let had = self.preedit.cancel(&self.editor_repaint);
        if had {
            // Handle mutations have no dispatch context: whole-widget repaint
            // (the same carrier every other handle mutator uses).
            crate::editor::caret::repaint(&self.editor_repaint);
        }
        had
    }

    /// Replace the whole buffer; caret to the start, selection cleared.
    /// Recorded as one undoable transaction with the real pre-edit caret
    /// (see [`CodeArea`]'s `edit` rustdoc).
    pub fn set_text(&self, text: &str) {
        // Card HM (#6): abort an in-flight composition FIRST so the stale preedit
        // can't linger over the whole-buffer swap below.
        self.abort_composition();
        let result = {
            let mut m = self.model.borrow_mut();
            let len = m.len();
            let caret_before = m.byte_to_caret_pos(BytePos(self.caret.peek().at.min(len.0)));
            m.replace_recording_caret(BytePos(0)..len, text, caret_before)
        };
        if result.is_ok() {
            self.caret.set(Placed::down(0));
            self.anchor.set(None);
            // Seam #4 — handle mutations have no dispatch context: whole-widget.
            crate::editor::caret::repaint(&self.editor_repaint);
        }
    }

    /// Replace `range` (byte offsets) with `replacement`; caret lands at the
    /// model-reported position (returned, a byte offset), selection cleared.
    /// A range the model rejects (out of bounds / non-boundary) changes
    /// nothing and propagates the model's [`TextError`] — the editors' one
    /// write door.
    pub fn replace(&self, range: Range<usize>, replacement: &str) -> Result<usize, TextError> {
        // Card HM (#6): abort an in-flight composition FIRST so the stale preedit
        // can't linger over the spliced range below.
        self.abort_composition();
        let result = {
            let mut m = self.model.borrow_mut();
            let len = m.len().0;
            let caret_before = m.byte_to_caret_pos(BytePos(self.caret.peek().at.min(len)));
            m.replace_recording_caret(
                BytePos(range.start)..BytePos(range.end),
                replacement,
                caret_before,
            )
        };
        match result {
            Ok(new_pos) => {
                self.caret.set(Placed::down(new_pos.0));
                self.anchor.set(None);
                // Parity with the keyboard-edit path: a programmatic edit is
                // an edit the SURFACE makes, so remap bound decorations across
                // the splice (before=hold, after=shift, inside=collapse,
                // straddle=absorb) — otherwise an insertion before a decorated
                // span leaves the highlight behind, sliding it onto the wrong
                // text (CA4 decoration desync). Remap BEFORE `range` is moved
                // into the pending splice below.
                if let Some(decos) = &self.decorations {
                    remap_bound_decorations(decos, &range, replacement.len(), None);
                }
                // Seam #4 — handle mutations have no dispatch context: whole-widget.
                crate::editor::caret::repaint(&self.editor_repaint);
                Ok(new_pos.0)
            }
            Err(error) => Err(error),
        }
    }

    /// Length of the buffer in bytes.
    pub fn length(&self) -> usize {
        self.model.borrow_untracked().len().0
    }

    /// Canonical [`WidgetId`] once the widget is
    /// mounted; `None` before.
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.widget_id_cell.peek()
    }

    /// Reactive caret byte position (CodeArea is byte-addressed). Read-only.
    pub fn caret_signal(&self) -> openapp_signals::ReadSignal<usize> {
        self.observation.caret.clone()
    }

    /// Reactive normalized selection in bytes (`None` for a bare caret).
    /// Read-only.
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<Option<Range<usize>>> {
        self.observation.selection.clone()
    }

    /// Reactive focus flag: `true` while the node carries the runtime's FOCUS
    /// bit; `false` before mount. Read-only.
    pub fn has_focus_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.observation.has_focus.clone()
    }

    /// Reactive view of the buffer text: the shared model's lazy publication,
    /// the same one the pull editors' handles forward.
    pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView> {
        self.model.text_signal()
    }

    /// Reactive byte length of the buffer (the shared model's publication).
    pub fn length_signal(&self) -> openapp_signals::ReadSignal<usize> {
        self.model.length_signal()
    }

    /// Select the whole document, including the currently visible preedit.
    pub fn select_all(&self) {
        crate::editor::selection::select_all(self.clone());
    }

    /// Caret byte position.
    pub fn caret(&self) -> usize {
        self.caret.get().at
    }

    /// Place the caret (collapses any selection). Clamped to the buffer
    /// (boundary-snapped) at the next refresh.
    pub fn set_caret(&self, pos: usize) {
        // w5-141b2 — "nothing to do" compares the placement: a caret at
        // `pos` standing upstream is moved to the default place.
        if self.caret.peek() == Placed::down(pos) && self.anchor.peek().is_none() {
            return;
        }
        self.anchor.set(None);
        self.caret.set(Placed::down(pos));
        // Seam #4 — handle mutations have no dispatch context: whole-widget.
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    /// The normalized selection, or `None` for a bare caret.
    pub fn selection(&self) -> Option<core::ops::Range<usize>> {
        let a = self.anchor.get()?;
        let c = self.caret.get().at;
        if a == c {
            return None;
        }
        Some(a.min(c)..a.max(c))
    }

    /// Select `range` (anchor at `start`, caret at `end`).
    pub fn select(&self, range: Range<usize>) {
        if self.caret.peek() == Placed::down(range.end) && self.anchor.peek() == Some(range.start) {
            return;
        }
        self.anchor.set(Some(range.start));
        self.caret.set(Placed::down(range.end));
        // Seam #4 — handle mutations have no dispatch context: whole-widget.
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    /// Scroll so `line` is at the top of the viewport (clamped by the
    /// widget's self-healing scroll clamp at paint). Reads the LIVE grid
    /// pitch, so it stays correct whatever the builder-chain order.
    pub fn scroll_to_line(&self, line: usize) {
        let projection = self.line_projection.get();
        let count = if projection.is_identity() {
            line.saturating_add(1)
        } else {
            LineIndex::from_text(&self.model.borrow_untracked().full_text()).line_count()
        };
        self.scroll_to_visual_row(projection.row_for_line(line, count));
    }

    /// Reveal an aligned presentation row, including a gap, at the viewport top.
    /// Uses the same live pitch, enclosing reveal walk and clamping as line jumps.
    pub fn scroll_to_visual_row(&self, row: usize) {
        let offset = self.scroll.offset_signal().peek();
        let viewport = self.scroll.viewport_size_signal().peek();
        let top = row as f32
            * crate::typography::scaled_content_size(self.font_size.get())
            * self.line_multiplier.get();
        if let Some(node) = self.mounted.get() {
            node.reveal_content(SpaceRect::<openapp_geo::space::Content>::new(
                offset.x,
                top,
                viewport.width,
                viewport.height,
            ));
        }
        self.scroll.note_scroll_activity();
    }
}

/// Programmatic access to a [`CodeArea`]'s buffer and view state — the
/// command/LSP/test seam. Clones are the same handle.
///
/// Create one up front with [`CodeAreaHandle::new`] and give it to an editor
/// with [`CodeArea::with_handle`], or take one from a built editor with
/// [`CodeArea::handle`]. Positions are byte offsets into the buffer.
///
/// - **Before** an editor given this handle mounts, it is inert: mutators do
///   nothing, `copy`/`cut`/`paste` return `false`, `replace` refuses with
///   [`TextError::InvalidByteRange`], reads give an empty buffer (caret 0, no
///   selection, no focus). [`Self::controller`] is already the controller the
///   editor will scroll with.
/// - **On a rebuild**, the new editor given the same handle attaches when it
///   mounts: commands reach it, and signals taken before the first attach
///   ([`Self::caret_signal`], …) follow it.
/// - **After unmount**, the handle keeps the last editor's cells: writes
///   reach those cells only, never the live tree.
///
/// The `*_signal()` accessors are cheap and safe to call anywhere, a computed
/// closure included, and mint nothing per call: while a widget is attached
/// they return that widget's own signals (read immediately); before the first
/// attach they return one cached signal per accessor that follows the attach.
/// A signal taken while attached belongs to that widget: after a rebuild,
/// take it again.
pub struct CodeAreaHandle<M: TextModel + 'static> {
    slot: openapp_widget::__private::HandleSlot<CodeAreaControl<M>>,
    scroll: openapp_widget::ScrollController,
}
impl<M: TextModel + 'static> Clone for CodeAreaHandle<M> {
    fn clone(&self) -> Self {
        Self {
            slot: self.slot.clone(),
            scroll: self.scroll.clone(),
        }
    }
}
impl<M: TextModel + 'static> Default for CodeAreaHandle<M> {
    fn default() -> Self {
        Self::new()
    }
}
/// The text an unattached handle reports.
#[cfg_attr(debug_assertions, inline(never))]
fn empty_text_view() -> openapp_text::TextView {
    thread_local! {
        static EMPTY: openapp_text::SharedTextModel<openapp_text::GapBuffer> =
            openapp_text::SharedTextModel::new(openapp_text::GapBuffer::new());
    }
    EMPTY.with(|model| model.text_view())
}
impl<M: TextModel + 'static> CodeAreaHandle<M> {
    /// A handle with no editor yet: inert until an editor given it with
    /// [`CodeArea::with_handle`] mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            scroll: openapp_widget::ScrollController::new(),
        }
    }
    pub(crate) fn attached(
        control: Rc<CodeAreaControl<M>>,
        scroll: openapp_widget::ScrollController,
    ) -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::attached(control),
            scroll,
        }
    }
    fn control(&self) -> Option<Rc<CodeAreaControl<M>>> {
        self.slot.current()
    }
    /// Write the spelling configuration owned by this editor.
    pub fn set_spellcheck(&self, enabled: bool) {
        if let Some(c) = self.control() {
            c.set_spellcheck(enabled);
        }
    }
    /// Install a provider on this editor's canonical session.
    pub fn install_spell_provider<P: openapp_text::SpellCheckProvider + Send + Sync + 'static>(
        &self,
        provider: P,
    ) {
        if let Some(c) = self.control() {
            c.install_spell_provider(provider);
        }
    }
    /// Copy the primary selection through the shared editor clipboard policy.
    pub fn copy(&self) -> bool {
        self.control().is_some_and(|c| c.copy())
    }
    /// Cut the primary selection through the shared editor clipboard policy.
    pub fn cut(&self) -> bool {
        self.control().is_some_and(|c| c.cut())
    }
    /// Paste at the primary selection through the shared editor clipboard policy.
    pub fn paste(&self) -> bool {
        self.control().is_some_and(|c| c.paste())
    }
    /// The buffer's full text.
    pub fn text(&self) -> openapp_text::TextView {
        self.control().map_or_else(empty_text_view, |c| c.text())
    }
    /// **__test-support:** whether an inline IME composition (preedit) is in flight.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ime_composing_for_test(&self) -> bool {
        self.control().is_some_and(|c| c.ime_composing_for_test())
    }
    /// Replace the whole buffer; caret to the start, selection cleared.
    /// Recorded as one undoable transaction with the real pre-edit caret
    /// (see [`CodeArea`]'s `edit` rustdoc).
    pub fn set_text(&self, text: &str) {
        if let Some(c) = self.control() {
            c.set_text(text);
        }
    }
    /// Replace `range` (byte offsets) with `replacement`; caret lands at the
    /// model-reported position (returned, a byte offset), selection cleared.
    /// A range the model rejects (out of bounds / non-boundary) changes
    /// nothing and propagates the model's [`TextError`] — the editors' one
    /// write door. Unattached, every range is refused.
    pub fn replace(&self, range: Range<usize>, replacement: &str) -> Result<usize, TextError> {
        match self.control() {
            Some(c) => c.replace(range, replacement),
            None => Err(TextError::InvalidByteRange),
        }
    }
    /// Clear the buffer. Shorthand for `self.set_text("")`.
    pub fn clear(&self) {
        self.set_text("");
    }
    /// Length of the buffer in bytes.
    pub fn length(&self) -> usize {
        self.control().map_or(0, |c| c.length())
    }
    /// Canonical [`WidgetId`] once the widget is mounted; `None` before.
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.control().and_then(|c| c.widget_id())
    }
    /// Reactive caret byte position (CodeArea is byte-addressed). Read-only.
    pub fn caret_signal(&self) -> openapp_signals::ReadSignal<usize> {
        self.slot.signal("caret", |c| c.caret_signal(), || 0)
    }
    /// Reactive normalized selection in bytes (`None` for a bare caret).
    /// Read-only.
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<Option<Range<usize>>> {
        self.slot
            .signal("selection", |c| c.selection_signal(), || None)
    }
    /// Reactive focus flag: `true` while the node carries the runtime's FOCUS
    /// bit; `false` before mount. Read-only.
    pub fn has_focus_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.slot
            .signal("has-focus", |c| c.has_focus_signal(), || false)
    }
    /// Reactive view of the buffer text: the shared model's lazy publication,
    /// the same one the pull editors' handles forward.
    pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView> {
        self.slot
            .signal("text", |c| c.text_signal(), empty_text_view)
    }
    /// Reactive byte length of the buffer (the shared model's publication).
    pub fn length_signal(&self) -> openapp_signals::ReadSignal<usize> {
        self.slot.signal("length", |c| c.length_signal(), || 0)
    }
    /// Select the whole document, including the currently visible preedit.
    pub fn select_all(&self) {
        if let Some(c) = self.control() {
            c.select_all();
        }
    }
    /// Caret byte position.
    pub fn caret(&self) -> usize {
        self.control().map_or(0, |c| c.caret())
    }
    /// Place the caret (collapses any selection). Clamped to the buffer
    /// (boundary-snapped) at the next refresh.
    pub fn set_caret(&self, pos: usize) {
        if let Some(c) = self.control() {
            c.set_caret(pos);
        }
    }
    /// The normalized selection, or `None` for a bare caret.
    pub fn selection(&self) -> Option<core::ops::Range<usize>> {
        self.control().and_then(|c| c.selection())
    }
    /// Select `range` (anchor at `start`, caret at `end`).
    pub fn select(&self, range: Range<usize>) {
        if let Some(c) = self.control() {
            c.select(range);
        }
    }
    /// The editor viewport controller, for coordinated scrolling.
    pub fn controller(&self) -> openapp_widget::ScrollController {
        self.scroll.clone()
    }
    /// Scroll so `line` is at the top of the viewport (clamped by the
    /// widget's self-healing scroll clamp at paint). Reads the LIVE grid
    /// pitch, so it stays correct whatever the builder-chain order.
    pub fn scroll_to_line(&self, line: usize) {
        if let Some(c) = self.control() {
            c.scroll_to_line(line);
        }
    }
    /// Reveal an aligned presentation row, including a gap, at the viewport top.
    /// Uses the same live pitch, enclosing reveal walk and clamping as line jumps.
    pub fn scroll_to_visual_row(&self, row: usize) {
        if let Some(c) = self.control() {
            c.scroll_to_visual_row(row);
        }
    }
}

impl<M: TextModel + 'static> Renderable for CodeArea<M> {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: SpaceRect<Committed>) {
        self.font_size.set_type_scale(&ctx.theme.type_scale);
        self.stamp_pad_x(&ctx.theme);
        // Subscriptions (seam #4 — deliberately NARROW): whole-widget
        // repaints use the mounted handle; scrolling (both axes — a scroll moves
        // every pixel). Typing, caret moves, and
        // selection changes are NOT subscribed: paint `peek`s them and the
        // event tail raises targeted damage (`damage_rect` line bands /
        // `damage_caret` slivers / `damage_selection` regions) — the
        // runtime's intersection-based skip then repaints this widget over
        // exactly those rects with no dirty bit set.
        let _ = self.foreign_revision.get();
        let caret_now = self.caret.peek().at;
        let anchor_now = self.anchor.peek();
        let scroll_y = self.scroll.offset_signal().get().y;
        let scroll_x = self.scroll.offset_signal().get().x;
        // `peek`: the watch set up with the binding repaints for the
        // application's writes; an edit's own remap rides the edit's damage.
        let decorations = self
            .decorations
            .as_ref()
            .map(|d| d.peek())
            .unwrap_or_default();
        let selection = anchor_now
            .filter(|a| *a != caret_now)
            .map(|a| a.min(caret_now)..a.max(caret_now));

        // (Seam #4: the caret cache is NOT cleared here — a partial frame
        // that never touches the caret line must keep the prior, still-
        // correct rect for the CaretView resolver. The caret branch below
        // re-publishes when the bar paints; the post-loop reconciliation
        // clears it when the caret line scrolls off or the bar is hidden.)

        let lh = self.line_height();
        let doc = self.doc.borrow();
        let line_count = doc.index.line_count();
        let gutter_w = self.gutter_width(line_count);
        let text_rect = self.layout_bounds.to_committed_visual_rect(
            self.text_rect(self.layout_bounds.to_local_rect(bounds), line_count),
        );
        let text_x = text_rect.origin.x + self.pad_x.get();

        // Editor background (exactly `bounds`, outside the clip — TextArea's
        // idiom). The gutter band paints AFTER the text pass so h-scrolled
        // glyphs slide UNDER it, never over it.
        let th = self.theme_cache.borrow().clone();
        // Card w3-29 — every decoration colour resolves HERE, at paint, against
        // the PAINTING node's theme (a scope, dark mode, a live swap and
        // increase contrast included). A stroke is a thin non-text graphic:
        // floored to the graphic bar on the editor ground, whatever its colour
        // came from. A band is a ground of its own and paints as resolved.
        let decorations: Vec<(Decoration, Color)> = {
            let painting = ctx.app_theme();
            decorations
                .into_iter()
                .map(|deco| {
                    // The decoration resolves its own paint colour (api-h2 lane E2).
                    let colour = deco.kind.paint_colour(painting, th.background);
                    (deco, colour)
                })
                .collect()
        };
        ctx.painter.fill_rect(bounds, &Paint::Solid(th.background));
        // w3-19 — the text family's focus ring around the editor box (variant
        // D: on any focus, like `TextArea`), from THE text pack's focus slot,
        // through the one painter. Outside the content clip.
        {
            let focus = crate::pseudo_state_paint::text_family_focus(
                crate::pseudo_state_paint::read_pseudo_state(ctx),
                ctx.app_theme(),
            );
            self.effects
                .paint_outline(ctx, bounds, 0.0, focus.ring, focus.armed);
        }

        // (The h-scroll self-heal clamp runs AFTER the text loop: an edit
        // resets `seen_max_w`, and the loop below is what re-learns line
        // widths — clamping first would snap a legitimately-scrolled view
        // back to column 0 on every keystroke. One frame of overscroll
        // paints blank-right and converges.)

        // Everything with ink — glyphs, decorations, caret — is scrolled
        // content, cut to the declared clip (card w5-104: the TEXT rect,
        // `ScrollViewport::clip` in `mount`): unwrapped long lines otherwise
        // bleed rightward over siblings, overscan/fractional-scroll rows bleed
        // past top/bottom, and h-scrolled glyphs would bleed left across the
        // gutter.
        let (painted, gutter_style) = ctx.scrolled(&self.scroll, bounds, |ctx| {
            let focused = crate::pseudo_state_paint::read_pseudo_state(ctx).focused();
            let caret = self.caret.peek().at;
            let caret_line = doc.index.line_of_byte(caret);
            let style = self.text_style();
            let gutter_style = self.gutter_text_style();

            // THE tier-2 move: touch only the visible window, however large the
            // buffer. Everything above this line was O(1) in line_count except
            // the doc refresh on edit (a recorded scaffold bound).
            let visible = self.visible_line_range(scroll_y, bounds.size.height);
            // Seam #4 — narrow the paint walk to the band this frame repaints and
            // shows. The runtime clips every stroke to the damage multi-clip anyway
            // (over-painting outside it is discarded), so this narrowing is
            // pure CPU savings: lines outside the band are neither tokenized,
            // shaped (cache hits, but still hashed), nor issued to Skia. w5-73 —
            // the band comes through THE door, `PaintCtx::repaint_rect`, in the
            // SAME space as `bounds`: the raw window-space damage rect against
            // content-space bounds (a scrolled parent) culled every line.
            let repaint = ctx.repaint_rect(bounds);
            let painted = if repaint.size.height <= 0.0 {
                0..0
            } else {
                let top = (repaint.origin.y - bounds.origin.y + scroll_y).max(0.0);
                let bot = repaint.origin.y + repaint.size.height - bounds.origin.y + scroll_y;
                let first = (top / lh).floor().max(0.0) as usize;
                let last = (bot / lh).ceil().max(0.0) as usize;
                {
                    let range = self
                        .line_projection
                        .get()
                        .lines_in_rows(first..last, line_count);
                    visible.start.max(range.start)..visible.end.min(range.end)
                }
            };
            let painted = painted.start.min(painted.end)..painted.end;
            #[cfg(any(test, feature = "__test-support"))]
            if let Some(probe) = &self.painted_probe {
                if probe.peek() != painted.len() {
                    probe.set(painted.len());
                }
            }
            for line in painted.clone() {
                let y = bounds.origin.y + self.line_top(line) - scroll_y;
                let range = doc.index.line_range(line);
                let text = &doc.text[range.clone()];
                let (para, preedit_span) = self.shape_display_line(
                    line,
                    range.start,
                    text,
                    &style,
                    focused && selection.is_none() && line == caret_line,
                    ctx.app_theme(),
                );
                let baseline_pad = (lh - para.intrinsic_size().height).max(0.0) / 2.0;
                let origin = SpacePoint::<Committed>::new(text_x - scroll_x, y + baseline_pad);

                // Decorations UNDER the glyphs (backgrounds), then text, then
                // line decorations OVER it.
                for (deco, colour) in &decorations {
                    let Some(local) = deco.local_range(&range) else {
                        continue;
                    };
                    // Over-the-text kinds paint after the glyphs (below).
                    if deco.kind.is_background() {
                        for r in para.selection_rects(local.clone()) {
                            ctx.painter.fill_rect(
                                SpaceRect::<Committed>::new(
                                    origin.x + r.origin.x,
                                    y,
                                    r.size.width,
                                    lh,
                                ),
                                &Paint::Solid(*colour),
                            );
                        }
                    }
                }

                // Selection band: above background decorations, under glyphs.
                if let Some(sel) = &selection {
                    let start = sel.start.max(range.start);
                    let end = sel.end.min(range.end);
                    if start < end {
                        let local = start - range.start..end - range.start;
                        for r in para.selection_rects(local) {
                            crate::editor::paint_editing_layers(
                                ctx,
                                crate::editor::EditingLayer::Rect(
                                    SpaceRect::<Committed>::new(
                                        origin.x + r.origin.x,
                                        y,
                                        r.size.width,
                                        lh,
                                    ),
                                    th.selection,
                                ),
                            );
                        }
                    }
                }

                // FindBar current-match band: above the selection, under
                // glyphs (find navigation must stay visible over a live
                // selection).
                if let Some(find) = self.find_highlight.borrow().clone() {
                    let start = find.start.max(range.start);
                    let end = find.end.min(range.end);
                    if start < end {
                        let local = start - range.start..end - range.start;
                        for r in para.selection_rects(local) {
                            ctx.painter.fill_rect(
                                SpaceRect::<Committed>::new(
                                    origin.x + r.origin.x,
                                    y,
                                    r.size.width,
                                    lh,
                                ),
                                &Paint::Solid(th.find_highlight),
                            );
                        }
                    }
                }

                ctx.painter.draw_paragraph(para.as_ref(), origin);
                if preedit_span.is_none() {
                    let local: Vec<_> = self
                        .spell
                        .spans()
                        .iter()
                        .filter_map(|span| {
                            let start = span.start.max(range.start);
                            let end = span.end.min(range.end);
                            (start < end).then(|| start - range.start..end - range.start)
                        })
                        .collect();
                    crate::editor::paint_editing_layers(
                        ctx,
                        crate::editor::EditingLayer::Spelling(
                            &para,
                            origin,
                            &local,
                            openapp_style::defaults::error_graphic(ctx.app_theme(), th.background),
                        ),
                    );
                }

                // Preedit underline: the native "composition in progress"
                // affordance, spanning exactly the preedit run.
                if let Some((local, pre_len, _)) = preedit_span {
                    crate::editor::paint_editing_layers(
                        ctx,
                        crate::editor::EditingLayer::Preedit(
                            &para,
                            origin,
                            local..local + pre_len,
                            th.foreground,
                        ),
                    );
                }

                for (deco, colour) in &decorations {
                    let Some(local) = deco.local_range(&range) else {
                        continue;
                    };
                    // A background band painted under the text above. The
                    // decoration answers its own stroke (api-h2 lane E2): the
                    // squiggle IS the spell-check painter (its first
                    // non-spellcheck client); a solid underline / strikethrough
                    // is a 1px rule across each glyph box.
                    if deco.kind.is_background() {
                        continue;
                    }
                    if deco.kind.is_squiggle() {
                        paint_misspelled_squiggles(ctx, &para, origin, &[local], *colour);
                        continue;
                    }
                    for r in para.selection_rects(local.clone()) {
                        let Some(top) = deco.kind.rule_top(origin.y + r.origin.y, r.size.height)
                        else {
                            break;
                        };
                        ctx.painter.fill_rect(
                            SpaceRect::<Committed>::new(
                                origin.x + r.origin.x,
                                top,
                                r.size.width,
                                1.0,
                            ),
                            &Paint::Solid(*colour),
                        );
                    }
                }

                // Caret bar — focused AND no live selection (native text
                // convention: the selection band replaces the caret; live smoke
                // flagged the bar still showing at the selection edge).
                // w6-04a2b (G2) — the one caret rule.
                if line == caret_line
                    && crate::editor::caret::paints_caret(
                        focused,
                        self.caret_visible.peek(),
                        selection.is_some(),
                    )
                {
                    if let Some(local) = self.last_caret_local.peek() {
                        crate::editor::paint_editing_layers(
                            ctx,
                            crate::editor::EditingLayer::Rect(
                                SpaceRect::<Committed> {
                                    origin: SpacePoint::new(
                                        bounds.origin.x + local.origin.x,
                                        bounds.origin.y + local.origin.y,
                                    ),
                                    size: local.size,
                                },
                                th.caret,
                            ),
                        );
                    }
                }
            }
            (painted, gutter_style)
        });

        // Gutter pass — band + numbers, painted AFTER (= over) the text
        // pass so h-scrolled glyphs slide under it; clipped to the widget
        // rect only (the gutter never h-scrolls).
        if gutter_w > 0.0 {
            ctx.painter.save();
            ctx.painter.clip_rect(bounds);
            ctx.painter.fill_rect(
                self.layout_bounds.to_committed_visual_rect(
                    self.gutter_rect(self.layout_bounds.to_local_rect(bounds), line_count),
                ),
                &Paint::Solid(th.gutter_background),
            );
            for line in painted {
                let y = bounds.origin.y + self.line_top(line) - scroll_y;
                let num = (line + 1).to_string();
                let num_para =
                    self.gutter_shapes
                        .borrow_mut()
                        .shape(&num, &gutter_style, ctx.direction);
                let pad = (lh - num_para.intrinsic_size().height).max(0.0) / 2.0;
                let origin = SpacePoint::<Committed>::new(
                    crate::prepared_paint::place_committed(
                        ctx,
                        &self.layout_bounds,
                        self.layout_bounds.is_bound(),
                        bounds,
                        SpaceRect::<Committed>::new(
                            bounds.origin.x + gutter_w
                                - self.pad_x.get()
                                - num_para.intrinsic_size().width,
                            0.0,
                            num_para.intrinsic_size().width,
                            0.0,
                        ),
                    )
                    .origin
                    .x,
                    y + pad,
                );
                ctx.painter.draw_paragraph(num_para.as_ref(), origin);
            }
            ctx.painter.restore();
        }
        self.shapes
            .borrow_mut()
            .release_unused(SHAPE_KEEP_LINES, SHAPE_KEEP_TEXT);
        self.gutter_shapes
            .borrow_mut()
            .release_unused(SHAPE_KEEP_LINES, SHAPE_KEEP_TEXT);
    }
}

impl<M: TextModel + 'static> CodeArea<M> {
    /// The event arms (seam #4: the `handle` wrapper below snapshots
    /// caret/anchor around this and runs the post-dispatch damage tail).
    fn handle_inner(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if !self.edit_gate.permits_event(event) {
            return EventResult::Ignored;
        }
        if let UiEvent::MouseDown {
            button: openapp_platform::MouseButton::Right,
            pos,
            modifiers,
            ..
        } = event
        {
            if matches!(
                self.context_menu_binding.choice(),
                crate::editor::caret_edit::ContextMenuChoice::None
            ) {
                return EventResult::Ignored;
            }
            self.refresh_doc();
            let native =
                crate::DefaultTextContextMenu::new().with_ops(Rc::new(self.control_snapshot()));
            return crate::correction_menu::text_menu(
                ctx,
                *pos,
                *modifiers,
                crate::correction_menu::TextMenuState {
                    binding: &self.context_menu_binding,
                    default: Some(&native),
                    target: crate::MenuTarget::Host,
                    has_selection: self.selection_range().is_some(),
                    content_empty: self.doc.borrow().text.is_empty(),
                    gate: &self.edit_gate,
                    spelling: self.spell.enabled(),
                    clipboard: crate::correction_menu::live_ctx,
                },
                || {
                    crate::editor::spell::misspelled_rows_at(
                        self.edit_document(),
                        *pos,
                        &self.spell,
                        self.spell.store(),
                    )
                },
            );
        }

        match event {
            // Own-viewport 2D wheel scroll (`offset += delta`, the
            // ScrollArea convention; positive delta = content down/right).
            UiEvent::MouseDown {
                pos,
                modifiers,
                click_count,
                ..
            } => {
                self.refresh_doc();
                let Some(_) = self.layout_bounds.get() else {
                    return EventResult::Ignored;
                };
                // Shift-click extends from the existing caret/anchor; a plain
                // click re-anchors at the old caret THEN moves it, so the
                // ensuing drag (if any) grows from the press point.
                let prior = self.caret.peek().at;
                let (line, x) = self.pos_to_line_x(*pos);
                // A click IN the gutter addresses the line, not a column:
                // caret to the line START (audit-v3: `x + scroll_x` mapped a
                // gutter click mid-line on an h-scrolled view).
                let count = self.doc.borrow().index.line_count();
                let local = self.layout_bounds.to_local(*pos);
                let in_gutter = self.layout_bounds.visual_contains(
                    self.gutter_rect(
                        self.layout_bounds
                            .local()
                            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                        count,
                    ),
                    local,
                );
                self.press_caret_to_line_x(line, if in_gutter { 0.0 } else { x });
                // CodeArea's established multi-click precedence is explicit:
                // Shift extends character clicks; word/line clicks select units.
                let shift_anchor = (modifiers.shift && *click_count < 2)
                    .then(|| self.anchor.peek().unwrap_or(prior));
                let placed = self.caret.peek();
                let hit = placed.at;
                let Some((anchor, active)) = self.selection_gesture.press(
                    *pos,
                    *click_count,
                    shift_anchor,
                    hit,
                    |byte, granularity| {
                        let doc = self.doc.borrow();
                        let range = doc.index.line_range(line.min(doc.index.line_count() - 1));
                        Some(match granularity {
                            crate::editor::selection::SelectGranularity::Char => (byte, byte),
                            crate::editor::selection::SelectGranularity::Line => {
                                (range.start, range.end)
                            }
                            crate::editor::selection::SelectGranularity::Word => {
                                let text = &doc.text[range.clone()];
                                let local = (byte - range.start).min(text.len().saturating_sub(1));
                                let word = word_range_at(text, local);
                                (range.start + word.start, range.start + word.end)
                            }
                        })
                    },
                ) else {
                    return EventResult::Ignored;
                };
                self.anchor.set(Some(anchor));
                self.caret.set(
                    if self.selection_gesture.granularity()
                        == crate::editor::selection::SelectGranularity::Char
                    {
                        placed
                    } else {
                        Placed::down(active)
                    },
                );
                self.selection_gesture.start_drag(ctx);
                EventResult::Handled
            }

            UiEvent::MouseMove { pos, .. } if self.selection_gesture.is_dragging() => {
                if self.layout_bounds.get().is_none() {
                    return EventResult::Ignored;
                }
                self.extend_pointer_selection(*pos);
                EventResult::Handled
            }

            UiEvent::MouseUp { pos, .. } if self.selection_gesture.is_dragging() => {
                self.extend_pointer_selection(*pos);
                self.selection_gesture.stop_drag();
                // A press-release with no travel is a bare caret, not an
                // empty selection.
                if self.anchor.peek() == Some(self.caret.peek().at) {
                    self.anchor.set(None);
                }
                EventResult::Handled
            }

            UiEvent::TextInput { text } => {
                if text.is_empty() {
                    return EventResult::Ignored;
                }
                // Refresh-then-edit, like every other input arm: after an
                // external edit (shared-model seam) the live caret may sit
                // past the buffer — unrefreshed, `replace_target` hands the
                // model a range it rejects and the keystroke is DROPPED.
                self.refresh_doc();
                // Typed characters coalesce into one undo step exactly as in
                // the other editors: the edit runs as a typing edit, and the
                // history folds adjacent single-grapheme insertions into the
                // live run.
                let previous = self.model.borrow_mut().set_typing_edit(true);
                self.edit(ctx, self.replace_target(), text);
                self.model.borrow_mut().set_typing_edit(previous);
                EventResult::Handled
            }

            // Detached event delivery shares the same document adapter as Runtime.
            UiEvent::ImeCommit { .. } | UiEvent::ImeComposition { .. } => {
                self.apply_ime_document_event(ctx, event)
            }

            // ⌘-shortcuts handled in-widget, mirroring TextArea (clipboard is
            // a text-surface behavior, not app policy). `!alt` keeps ⌘⌥
            // combos free for app commands.
            UiEvent::KeyDown { key, modifiers, .. }
                if matches!(key, Key::Character(_))
                    && modifiers
                        .is_accelerator_chord(crate::editor::caret_edit::nav_platform()) =>
            {
                // U5-3 — the six edit commands decode through the ONE
                // EditCommand table (Exact, case-insensitive: ⇧⌘Z arrives
                // with a `Z` payload).
                // Any other accelerator letter stays swallowed (`Ignored`).
                use openapp_platform::EditCommand;
                match EditCommand::from_key(
                    key,
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) {
                    Some(EditCommand::Undo) => {
                        if self.try_undo() {
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    }
                    // ⇧⌘Z and the Windows-refugee ⌘Y both redo (the table's alias).
                    Some(EditCommand::Redo) => {
                        if self.try_redo() {
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    }
                    Some(EditCommand::Copy) => {
                        if self.control_snapshot().copy() {
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    }
                    Some(EditCommand::Cut) => {
                        if crate::editor::clipboard::cut(&CodeClipboard {
                            editor: self,
                            ctx: RefCell::new(ctx),
                        }) {
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    }
                    Some(EditCommand::Paste) => {
                        if crate::editor::clipboard::paste(&CodeClipboard {
                            editor: self,
                            ctx: RefCell::new(ctx),
                        }) {
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    }
                    Some(EditCommand::SelectAll) => {
                        self.control_snapshot().select_all();
                        EventResult::Handled
                    }
                    None => EventResult::Ignored,
                }
            }

            // ⌥-chords: UAX-29 word motion (⌥←/→, ⇧ extends) and word
            // deletion (⌥⌫/⌥Del), via the word walks `openapp-text` now
            // exports. Other ⌥ keys bubble (⌥-char TextInput arrives
            // separately as the composed character).
            // ⌘-arrow navigation (the mac Home/End/doc-jump idiom): ⌘←/→
            // line start/end, ⌘↑/⌘↓ document start/end; ⇧ extends. `!alt`
            // keeps ⌘⌥-combos free for app commands.
            UiEvent::KeyDown { key, modifiers, .. }
                if crate::editor::caret_edit::nav_platform().accelerator_is_command()
                    && openapp_platform::Shortcut::modifiers_match(
                        openapp_platform::Modifiers::ACCELERATOR
                            | (*modifiers & openapp_platform::Modifiers::SHIFT),
                        *modifiers,
                        crate::editor::caret_edit::nav_platform(),
                        openapp_platform::ModifierMatch::Exact,
                    )
                    && matches!(
                        key,
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                    ) =>
            {
                self.refresh_doc();
                let at = self.caret.peek().at;
                let extend = modifiers.shift;
                if extend {
                    if self.anchor.peek().is_none() {
                        self.anchor.set(Some(at));
                    }
                } else {
                    self.anchor.set(None);
                }
                let target = {
                    let doc = self.doc.borrow();
                    match key {
                        Key::ArrowLeft => doc.index.line_range(doc.index.line_of_byte(at)).start,
                        Key::ArrowRight => doc.index.line_range(doc.index.line_of_byte(at)).end,
                        Key::ArrowUp => 0,
                        _ => doc.text.len(),
                    }
                };
                // w5-141b2 — the End family stands upstream (normalised),
                // the Home family downstream.
                let affinity = if matches!(key, Key::ArrowRight | Key::ArrowDown) {
                    openapp_text::Affinity::Upstream
                } else {
                    openapp_text::Affinity::Downstream
                };
                self.caret.set(self.placed(target, affinity));
                self.publish_caret_band();
                EventResult::Handled
            }

            UiEvent::KeyDown { key, modifiers, .. }
                if crate::editor::caret_edit::word_nav_chord(
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) =>
            {
                self.refresh_doc();
                let at = self.caret.peek().at;
                let extend = modifiers.shift;
                // SCOPED doc borrows (no whole-buffer clone — that was an
                // O(buffer) copy per keystroke): each word-walk borrows the
                // snapshot just long enough to compute its target, released
                // before `edit`/`publish_caret_band` re-borrow `doc`.
                let motion = |target: usize, affinity: openapp_text::Affinity| {
                    if extend {
                        if self.anchor.peek().is_none() {
                            self.anchor.set(Some(at));
                        }
                    } else {
                        self.anchor.set(None);
                    }
                    self.caret.set(self.placed(target, affinity));
                    self.publish_caret_band();
                    EventResult::Handled
                };
                self.vertical_goal.set(None);
                match key {
                    Key::ArrowLeft => {
                        let target = { prev_word_boundary(&self.doc.borrow().text, at) };
                        motion(target, openapp_text::Affinity::Downstream)
                    }
                    Key::ArrowRight => {
                        let target = { next_word_boundary(&self.doc.borrow().text, at) };
                        motion(target, openapp_text::Affinity::Upstream)
                    }
                    // Linux/Windows document bounds accompany Ctrl word motion.
                    Key::Home => motion(0, openapp_text::Affinity::Downstream),
                    Key::End => {
                        let target = self.doc.borrow().text.len();
                        motion(target, openapp_text::Affinity::Upstream)
                    }
                    Key::Backspace => {
                        let sel = self
                            .selection_range()
                            .unwrap_or_else(|| prev_word_boundary(&self.doc.borrow().text, at)..at);
                        if !sel.is_empty() {
                            self.edit(ctx, sel, "");
                        }
                        EventResult::Handled
                    }
                    Key::Delete => {
                        let sel = self
                            .selection_range()
                            .unwrap_or_else(|| at..next_word_boundary(&self.doc.borrow().text, at));
                        if !sel.is_empty() {
                            self.edit(ctx, sel, "");
                        }
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }

            UiEvent::KeyDown { key, modifiers, .. }
                if !openapp_platform::Shortcut::accelerator_class(
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) && !modifiers.alt =>
            {
                self.refresh_doc();
                let at = self.caret.peek().at;
                let selection = self.selection_range();
                // Shift + motion extends: pin the anchor before moving.
                // Plain motion with a live selection collapses it first.
                let extend = modifiers.shift;
                let arm_motion = |this: &Self| {
                    if extend && this.anchor.peek().is_none() {
                        this.anchor.set(Some(at));
                    } else if !extend {
                        this.anchor.set(None);
                    }
                };
                if !matches!(
                    key,
                    Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown
                ) {
                    self.vertical_goal.set(None);
                }
                // SCOPED doc borrows (no whole-buffer clone — audit target:
                // this arm cloned the ENTIRE text every plain keystroke):
                // each boundary walk borrows the snapshot only to compute a
                // target/range, released before `edit` re-borrows `doc`.
                match key {
                    Key::Backspace => {
                        if let Some(sel) = selection {
                            self.edit(ctx, sel, "");
                        } else if at > 0 {
                            let start = { prev_boundary(&self.doc.borrow().text, at) };
                            self.edit(ctx, start..at, "");
                        }
                        EventResult::Handled
                    }
                    Key::Delete => {
                        let fwd = {
                            let doc = self.doc.borrow();
                            (at < doc.text.len()).then(|| at..next_boundary(&doc.text, at))
                        };
                        if let Some(sel) = selection {
                            self.edit(ctx, sel, "");
                        } else if let Some(range) = fwd {
                            self.edit(ctx, range, "");
                        }
                        EventResult::Handled
                    }
                    Key::Enter => {
                        // Auto-indent: continue the current line's leading
                        // whitespace, truncated at the caret (a caret
                        // INSIDE the indent carries only what precedes it —
                        // the every-editor default; language-aware indent
                        // is app tier).
                        let target = self.replace_target();
                        let indent = {
                            let doc = self.doc.borrow();
                            let line_start = doc
                                .index
                                .line_range(doc.index.line_of_byte(target.start))
                                .start;
                            let prefix = &doc.text[line_start..target.start];
                            let ws: String = prefix
                                .chars()
                                .take_while(|&c| c == ' ' || c == '\t')
                                .collect();
                            ws
                        };
                        let text = format!("\n{indent}");
                        self.edit(ctx, target, &text);
                        EventResult::Handled
                    }
                    Key::Tab => {
                        // The editor Tab contract: Ctrl+Tab and Ctrl+Shift+Tab
                        // move keyboard focus out of the editor on every host,
                        // so they are never consumed here, whether or not
                        // Control is the host's accelerator.
                        if modifiers.ctrl {
                            return EventResult::Ignored;
                        }
                        if extend {
                            // ⇧Tab outdent — consumed ONLY when it removes
                            // indentation: a bare caret on an unindented
                            // line falls through to reverse focus-traversal
                            // (the escape hatch out of a wants_tab widget).
                            if self.outdent_lines(ctx) {
                                return EventResult::Handled;
                            }
                            return EventResult::Ignored;
                        }
                        let multi_line = {
                            let (first, last) = self.selected_line_block();
                            first != last
                        };
                        if multi_line {
                            self.indent_lines(ctx);
                        } else {
                            self.edit(ctx, self.replace_target(), &self.indent_unit());
                        }
                        EventResult::Handled
                    }
                    Key::ArrowLeft => {
                        arm_motion(self);
                        // Plain ← with a selection collapses to its START
                        // (the ↔-standard); otherwise a grapheme step.
                        let target = match (&extend, selection) {
                            (false, Some(sel)) => sel.start,
                            _ => prev_boundary(&self.doc.borrow().text, at),
                        };
                        self.caret.set(Placed::down(target));
                        self.publish_caret_band();
                        EventResult::Handled
                    }
                    Key::ArrowRight => {
                        arm_motion(self);
                        let target = match (&extend, selection) {
                            (false, Some(sel)) => sel.end,
                            _ => next_boundary(&self.doc.borrow().text, at),
                        };
                        // w5-141b2 — → stands upstream of what it crossed.
                        self.caret
                            .set(self.placed(target, openapp_text::Affinity::Upstream));
                        self.publish_caret_band();
                        EventResult::Handled
                    }
                    Key::ArrowUp => {
                        arm_motion(self);
                        let (line, x) = self.vertical_aim();
                        if line > 0 {
                            self.vertical_move(line - 1, x);
                        }
                        EventResult::Handled
                    }
                    Key::ArrowDown => {
                        arm_motion(self);
                        let (line, x) = self.vertical_aim();
                        self.vertical_move(line + 1, x);
                        EventResult::Handled
                    }
                    Key::Home => {
                        arm_motion(self);
                        let target = {
                            let doc = self.doc.borrow();
                            doc.index.line_range(doc.index.line_of_byte(at)).start
                        };
                        self.caret.set(Placed::down(target));
                        self.publish_caret_band();
                        EventResult::Handled
                    }
                    Key::End => {
                        arm_motion(self);
                        let target = {
                            let doc = self.doc.borrow();
                            doc.index.line_range(doc.index.line_of_byte(at)).end
                        };
                        // w5-141b2 — End stands upstream (normalised).
                        self.caret
                            .set(self.placed(target, openapp_text::Affinity::Upstream));
                        self.publish_caret_band();
                        EventResult::Handled
                    }
                    Key::PageUp => {
                        arm_motion(self);
                        let (line, x) = self.vertical_aim();
                        self.vertical_move(line.saturating_sub(self.page_lines()), x);
                        EventResult::Handled
                    }
                    Key::PageDown => {
                        arm_motion(self);
                        let (line, x) = self.vertical_aim();
                        self.vertical_move(line + self.page_lines(), x);
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }

            _ => EventResult::Ignored,
        }
    }
}

impl<M: TextModel + 'static> openapp_widget::Sizable for CodeArea<M> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// Code content keeps its own base font (a declared `font_size` mirrored into
/// the handle-shared cell; `font_family` over the `monospace-ui` stock). It
/// paints its own editor chrome from the code theme and resolves no
/// pseudo-state through the style slots, so every box property and every
/// state is rejected.
impl<M: TextModel + 'static> Styleable for CodeArea<M> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, _target: StyleTarget) -> bool {
        false
    }
}

impl<M: TextModel + 'static> CodeArea<M> {
    fn apply_ime_document_event(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> EventResult {
        openapp_widget::ImeDocumentEdit::from_event(event).map_or(EventResult::Ignored, |edit| {
            self.apply_document_input(ctx, edit)
        })
    }

    fn apply_document_input(
        &self,
        ctx: &mut EventCtx<'_>,
        edit: openapp_widget::ImeDocumentEdit<'_>,
    ) -> EventResult {
        if !matches!(edit, openapp_widget::ImeDocumentEdit::Cancel)
            && !self.edit_gate.permits_edit()
        {
            return EventResult::Ignored;
        }
        match self.preedit.apply_edit(edit) {
            Some(crate::editor::DocumentPreeditEvent::Cancel { had_preedit })
            | Some(crate::editor::DocumentPreeditEvent::Commit {
                text: "",
                had_preedit,
            }) => {
                if !had_preedit {
                    return EventResult::Ignored;
                }
                self.refresh_doc();
                let line = {
                    let doc = self.doc.borrow();
                    doc.index
                        .line_of_byte(self.caret.peek().at.min(doc.text.len()))
                };
                self.damage_edit_band(ctx, line, false);
                EventResult::Handled
            }
            Some(crate::editor::DocumentPreeditEvent::Commit { text, .. }) => {
                self.refresh_doc();
                self.edit(ctx, self.replace_target(), text);
                EventResult::Handled
            }
            Some(crate::editor::DocumentPreeditEvent::Composition) => {
                // Inline preedit: store (empty = "composition reset" per the
                // event contract → clear). The model is untouched, so no MODEL
                // signal fires — but two things are still owed:
                self.refresh_doc();
                // (a) FOLLOW the composition caret. Every other edit/motion
                //     path scrolls the caret into view; composition did not, so
                //     a preedit wider than the viewport clipped the composition
                //     point off-screen. `publish_caret_band` now tracks the
                //     COMPOSITION caret (preedit-aware `visual_caret_x`).
                self.publish_caret_band();
                // (b) REPAINT the composed line AND republish AccessKit — both
                //     off ONE narrow caret-line damage band, NOT a whole-widget
                //     `full_damage` bump (which would violate the code_area
                //     narrow-band damage doctrine that `opus_codearea_damage`
                //     pins, re-inflating every IME-preedit keystroke to a
                //     whole-widget repaint). The preedit is off-model view
                //     state (a `RefCell`, not a Signal), so no model signal
                //     fires — but `damage_edit_band` raises the caret line's
                //     `ctx.damage_rect`, and that ONE rect carries both owed
                //     effects:
                //       • PAINT — the paint walk narrows to `ctx.damage_rect`
                //         (line ~1804), so the caret line re-shapes with the
                //         composed string spliced in (line ~1845) and the
                //         composition caret bar renders inside the band.
                //       • ACCESSIBILITY — the raised content rect flows through
                //         the runtime's post-dispatch content-damage→AX seam
                //         (`Runtime::drain_content_damage`, Seam #5): a focused,
                //         AX-published widget with any `ctx.damage_rect` is
                //         inserted into `ax_dirty_set`, so the next incremental
                //         publish re-reads `accessibility()` /
                //         `accessibility_text()` (both preedit-aware: value +
                //         caret reflect the composition). The composed VALUE/
                //         caret splice — NOT this republish carrier — is #14's
                //         actual fix; the carrier is the pre-existing band.
                let line = {
                    let doc = self.doc.borrow();
                    doc.index
                        .line_of_byte(self.caret.peek().at.min(doc.text.len()))
                };
                self.damage_edit_band(ctx, line, false);
                EventResult::Handled
            }
            None => EventResult::Ignored,
        }
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl<M: TextModel + 'static> openapp_widget::Accessible for CodeArea<M> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M: TextModel + 'static> CodeArea<M> {
    fn apply_ax_selection(
        &self,
        anchor: openapp_widget::AxTextPosition,
        focus: openapp_widget::AxTextPosition,
    ) {
        self.refresh_doc();
        // Card `w5-141c`: invert the SAME carving the runs were published under
        // (CodeArea's base is left-to-right). A position past the last run is
        // dropped, as before.
        let byte_of = |pos: &openapp_widget::AxTextPosition| -> Option<usize> {
            let doc = self.doc.borrow();
            if pos.run >= crate::text_ax::ax_run_spans(&doc.text, false).len() {
                return None;
            }
            Some(crate::text_ax::byte_of_position(&doc.text, false, *pos))
        };
        let (Some(anchor_byte), Some(focus_byte)) = (byte_of(&anchor), byte_of(&focus)) else {
            return;
        };
        // w5-141b2 — the AT's focus position carries its affinity (a run's
        // END is upstream).
        let affinity = {
            let doc = self.doc.borrow();
            crate::text_ax::ax_position_affinity(
                &doc.text,
                &crate::text_ax::ax_run_spans(&doc.text, false),
                focus,
            )
        };
        self.anchor
            .set((anchor_byte != focus_byte).then_some(anchor_byte));
        self.caret.set(self.placed(focus_byte, affinity));
        self.publish_caret_band();
        // Whole-widget repaint: an AT-driven selection has no damage-band
        // context, and the paint's full frame also refreshes the
        // CaretView caches the drains read.
        crate::editor::caret::repaint(&self.editor_repaint);
    }
}

impl<M: TextModel + 'static> CodeArea<M> {
    /// The document IME operation the mounted adapter applies: cancellation
    /// clears the provisional presentation, never a synthetic commit.
    fn ime_document_edit(
        &self,
        ctx: &mut EventCtx<'_>,
        edit: openapp_widget::ImeDocumentEdit<'_>,
    ) -> openapp_widget::ImeEditOutcome {
        if matches!(edit, openapp_widget::ImeDocumentEdit::Cancel) && !self.preedit.is_active() {
            return openapp_widget::ImeEditOutcome::Unchanged;
        }
        openapp_widget::ImeEditOutcome::from_event(self.apply_document_input(ctx, edit))
    }
}

impl<M: TextModel + 'static> Widget for CodeArea<M> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        // Hunt U5-12: no producer call — this editor always publishes its text
        // (`accessibility_text` is `Some`), so the only predicate is the
        // target. Building this table never runs the producer, so the carving
        // an AT position was minted on survives until it is applied.
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default()
            .click_to_focus()
            .text_selection(|anchor, focus, _ctx| self.apply_ax_selection(anchor, focus))
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// The focus ring sits outside the editor box.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring).
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.font_size.set_type_scale(&cascade.type_scale);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }
    // Seam #4 — CodeArea owns a NARROW damage channel: typing raises a
    // line-band `EventCtx::damage_rect`, caret moves ride the caret sliver, and
    // unknown-shape changes use the current EventCtx allocation or the mounted
    // whole repaint channel. Its `prepare_geometry` reads caret / anchor /
    // version with `get()` so a change re-prepares the geometry, but those
    // reads must NOT whole-mark the widget (D2): declaring content-damage
    // ownership makes the runtime track them `FieldTag::ContentScoped` — the
    // write re-prepares (revision bumps) without flipping a paint-dirty bit, so
    // the targeted band stays narrow instead of unioning to the whole box.
    /// Code lines are structurally left-to-right whatever the window
    /// (`text_style` pins every line's base); the gutter and the scrollbar's
    /// strips mirror.
    fn content_direction(&self) -> Option<openapp_geo::LayoutDirection> {
        Some(LayoutDirection::Ltr)
    }
    fn owns_content_damage(&self) -> bool {
        true
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.font_size.set_type_scale(&ctx.theme.type_scale);
        // w6-04a2b (G3) — the ONE caret width: the theme's.
        self.caret_width
            .set(Some(openapp_style::defaults::caret_width(ctx.app_theme)));
        self.stamp_pad_x(ctx.theme);
        let _ = self.model.revision_signal().get();
        let _ = self.caret.get().at;
        let _ = self.anchor.get();
        let _ = self.scroll.offset_signal().get().x;
        let _ = self.scroll.offset_signal().get().y;
        self.prepare_metrics(ctx);
        let count = self.doc.borrow().index.line_count();
        // w5-115 — over the controller's scroll viewport (committed before
        // this preparation; the body less the horizontal strip's band).
        // w7-15c — read clamped; the engine's commit clamps the stored offset.
        let max_y =
            (self.extent(count) - self.scroll.viewport_size_signal().peek().height).max(0.0);
        let scroll_y = self.scroll.offset_signal().peek().y.clamp(0.0, max_y);
        let style = self.text_style();
        let mut rows = Vec::new();
        {
            let doc = self.doc.borrow();
            let caret_line = doc.index.line_of_byte(self.caret.peek().at);
            let focused = crate::pseudo_state_paint::read_pseudo_state_geometry(ctx).focused();
            let selection = self.selection_range().is_some();
            for line in self.visible_line_range(scroll_y, bounds.size.height) {
                let range = doc.index.line_range(line);
                let (para, _) = self.shape_display_line(
                    line,
                    range.start,
                    &doc.text[range.clone()],
                    &style,
                    focused && !selection && line == caret_line,
                    ctx.app_theme,
                );
                let text = self.layout_bounds.to_committed_visual_rect(
                    self.text_rect(self.layout_bounds.to_local_rect(bounds), count),
                );
                rows.push(crate::editor::spell::SpellRow {
                    range: range.clone(),
                    para: Rc::clone(&para),
                    origin: SpacePoint::new(
                        text.origin.x + self.pad_x.get() - self.scroll.offset_signal().peek().x,
                        bounds.origin.y + self.line_top(line) - scroll_y,
                    ),
                    bounds,
                });
                self.seen_max_w
                    .set(self.seen_max_w.get().max(para.intrinsic_size().width));
            }
        }
        // w5-14b — the extents are the declaration's (`Self::scroll_extents`).
        self.spell_rows.set_detached(rows);
        let band = self.caret_band();
        if crate::pseudo_state_paint::read_pseudo_state_geometry(ctx).focused()
            && self.pressed_caret.get() != Some(self.caret.peek().at)
        {
            crate::editor::reveal::reveal_caret(self.mounted.get(), &self.caret_follow, band, true);
        } else {
            self.caret_follow.set_if_changed(None);
        }
        self.refresh_caret_cache();
        self.refresh_selection_cache();
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // phase6.6 A-sizing conformance — an empty `LayoutStyle` delegates to the
        // default `LayoutStyle` (fill-allocation unchanged); a declared
        // `.width()`/`.height()` participates.
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The connected-tree fill SOURCE — a `CodeArea` is
    /// [`TaffyStyleContribution::IntrinsicFill`](openapp_widget::TaffyStyleContribution::IntrinsicFill),
    /// the `TextArea`/`RichTextArea` fill-the-parent shape: its
    /// `Renderable::layout` returns `c.max` on BOTH axes (the widget IS its
    /// scrolling viewport), so the reconciler stamps `flex_grow 1` +
    /// `flex_shrink 1` + `flex_basis Length(0)` + `align_self Stretch` +
    /// `Auto × Auto` size. Without this the leaf falls to the no-hook
    /// (`no_hook_leaf_measure`) arm, which freezes the `c.max` answer as a rigid
    /// `Length × Length` min-content floor — inside a `.fill()` flex cell that
    /// floor DISPLACES the fixed siblings clean out of the window (an editor
    /// next to a fixed file-tree sidebar erases the sidebar). `basis 0` is the
    /// cure: the box grows to fill via `flex_grow` but imposes NO minimum.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }

    /// **Hug-preferred size (the IntrinsicFill × measure compose).** A pure
    /// `IntrinsicFill` leaf has ZERO intrinsic extent, so a hug-sized ancestor
    /// chain (a bare non-root `column()`, wrapped or not) silently renders the
    /// editor 0-area. This closure feeds taffy's INTRINSIC sizing only — the
    /// reconciler keeps the fill facets (grow 1 / basis 0 / Stretch) and stamps
    /// an explicit ZERO min floor — so hug ancestors read a real preferred
    /// extent (a size hint: a few line boxes) while fill contexts and
    /// the no-displacement contract stay byte-identical. Metrics share the
    /// widget's own grid SSOT (`font_size × the stamped grid multiplier`).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.font_size.set_type_scale(&theme.type_scale);
        self.stamp_pad_x(theme);
        let line_h = self.line_height();
        // A tracked model read would make every edit LayoutAffecting and defeat
        // the editor's narrow damage. The preferred box is content-independent:
        // sample the current first-line geometry without widening the content
        // channel.
        let text = self
            .model
            .borrow_untracked()
            .full_text()
            .lines()
            .next()
            .unwrap_or("")
            .to_owned();
        let paragraph = self.shape_line(0, &text, &self.text_style(), &self.stored_app_theme());
        let baseline = openapp_paint::Paragraph::first_baseline(&*paragraph);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                openapp_geo::Size {
                    // "As wide as offered" (a definite budget is echoed, so the
                    // min-content width — probed at 0 — stays 0); the preferred hug
                    // width only answers an UNBOUNDED (max-content) probe.
                    width: match width {
                        Some(w) if w.is_finite() => w,
                        _ => line_h * HUG_PREFERRED_WIDTH_LINES,
                    },
                    height: line_h * HUG_PREFERRED_LINES,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
            .with_first_baseline(baseline)
        }))
    }

    /// The runtime hold retires an in-flight selection drag (cancel,
    /// focus loss, a positionless release, …) without extending it.
    fn cancel_pointer_gesture(&self) {
        self.selection_gesture.stop_drag();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Seam #4 — snapshot caret/anchor, run the arms, then the ONE
        // post-dispatch damage tail for every handled event that moved
        // them (fresh CaretView caches + damage_caret/damage_selection).
        let pre_caret = self.caret.peek();
        let pre_anchor = self.anchor.peek();
        // The editors' one typing-run rule: a click, a focus change, an
        // input-method event or any non-typing key ends the live run.
        if crate::editor::caret_edit::breaks_typing_run(event) {
            self.model.borrow_mut().break_typing_run();
        }
        let result = self.handle_inner(ctx, event);
        if matches!(result, EventResult::Handled) {
            self.post_dispatch_damage(ctx, pre_caret, pre_anchor);
        }
        result
    }

    /// Arena-registration mount hook (the built-in text widgets piggyback
    /// their caret machinery here — TextArea precedent). Registrations
    /// make the OS IME candidate window follow this widget's caret with
    /// ZERO new framework surface, and feed the runtime's damage drains:
    /// 1. the caret-position signal → the runtime's focus/caret effect
    ///    marks the step-7 publisher dirty on every caret move;
    /// 2. a [`CaretView`](openapp_widget::CaretView) whose `local_rect` resolver reads the cached
    ///    rect (paint publishes it each caret-line frame; the
    ///    post-dispatch tail refreshes it BEFORE the caret-damage drain
    ///    reads it) and whose `selection_rect` resolver reads the
    ///    selection band the tail maintains for the selection-damage
    ///    drain.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        mount.publish_id(&self.id_publication);
        // Hunt U6-11 — the handle's `has_focus_signal` reads THIS node's
        // produced FOCUS bit (card `w5-42`), bound once here.
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.observation.node_states, source);
        }
        *self.editor_repaint.borrow_mut() = Some(mount.repaint_handle());
        self.edit_gate.attach_mounted(mount);
        if let Some(handle) = &self.handle {
            handle.slot.attach(Rc::new(self.control_snapshot()));
        }
        // w5-14a — the editor viewport's wheel and gesture latch are the
        // runtime's, both axes. `Contain`: an editor viewport never lets the
        // page scroll under the pointer (the documented always-`Handled`). The
        // user-scroll watch re-arms the overlay bars; its first run only
        // records the generation.
        let declaration =
            openapp_widget::ScrollViewport::new(&self.scroll, openapp_widget::ScrollAxes::Both, openapp_widget::EdgePolicy::Contain)
                .viewport(|editor: &Self, ctx, bounds| editor.scroll_extents(ctx, bounds).0)
                // w5-104 — the ink runs past the body: the text starts in the
                // padding beside the gutter, so the clip is the text rect
                // (bounds minus the gutter), not the text view.
                .clip(|editor: &Self, ctx, bounds| {
                    let count = editor.doc.borrow().index.line_count();
                    let gutter = editor.gutter_width(count);
                    let width = (bounds.size.width - gutter).max(0.0);
                    SpaceRect::<Committed>::new(
                        bounds.origin.x + ctx.direction.leading_offset(bounds.size.width - width, gutter),
                        bounds.origin.y, width, bounds.size.height,
                    )
                })
                .extent(|editor: &Self, ctx, bounds| editor.scroll_extents(ctx, bounds).1)
                // w5-154 (ruling a1′) — code lines are structurally
                // left-to-right whatever the window (`text_style` pins every
                // line's base to LTR), so the CONTENT owns the horizontal axis:
                // the thumb, a wheel's horizontal delta and a thumb drag run
                // left-to-right; the gutter and the bar's strips still mirror.
                .horizontal_content_direction(openapp_geo::LayoutDirection::Ltr)
                .follow(|editor: &Self, _, _| editor.caret_follow.get())
                .scrollbar(openapp_widget::ScrollbarKind::Interactive, openapp_widget::ScrollbarMode::Auto)
                // w7-15c — the caret follow (`Self::publish_caret_band`).
                ;
        mount.scroll_viewport(declaration);
        self.mounted.set(Some(mount.mounted_node()));
        self.spell.attach_mounted(
            mount,
            self.id_publication.read_only(),
            crate::editor::spell::mounted_damage(&self.document_view),
        );
        // w6-04a2b / w6-04a2c — the ONE caret mount over the ONE edit document.
        let document = self.edit_document();
        *self.document_view.borrow_mut() = Some(Rc::downgrade(&document));
        let (position, view) = crate::editor::caret::declaration(document);
        let model = self.model.clone();
        let gate = self.edit_gate.clone();
        let adapter = self.preedit.adapter_with_settlement(
            move || gate.permits_edit() && model.input_is_writable(),
            crate::editor::caret::document_edit(Self::ime_document_edit),
        );
        mount.editor(openapp_widget::EditorMount::ime(
            openapp_widget::ImeBinding::document(position, view, adapter),
        ));
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
    }

    /// Seam #5 (a11y text semantics, focus-mode tier): CodeArea always
    /// publishes `MultilineTextField` + the full buffer as `value` — the
    /// same role+value contract TextArea ships, with the net-new multiline
    /// role (`accesskit::Role::MultilineTextInput`) so AT announces an
    /// editor, not a one-line field. Unlike TextArea the node is NOT
    /// opt-in: an editable surface absent from the AX tree is never the
    /// right default. `refresh_doc` first — the publish engine calls this
    /// outside dispatch/paint, and the snapshot must reflect a
    /// handle-mutated model. The caret, the selection and the per-line text
    /// runs are published by `accessibility_text` below.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.refresh_doc();
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::MultilineTextField)
                // Unnamed unless declared (w5-160: folded by the runtime).
                .with_name(None)
                // #14 — the node VALUE reflects an active IME preedit: the composed
                // string is what the user is editing, so it must be what an AT
                // reads (VoiceOver speaks the value while composing). The preedit
                // is off-model, so splice it at the caret for the AX read WITHOUT
                // touching the model. No preedit → the bare model text (unchanged).
                .with_value(Some(self.ax_visible_value()))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_read_only(self.edit_gate.is_read_only())
                        .with_disabled(!self.edit_gate.permits_input()),
                ),
        )
    }

    /// Seam #5 leg 2 (browse-mode text semantics): one [`AxTextRun`](openapp_a11y::AxTextRun) per
    /// line — text INCLUDING the hard break (the consumer's paragraph /
    /// global-index math reads the break out of the run value) + per-
    /// grapheme UTF-8 `character_lengths` — plus the live caret/selection
    /// as `(anchor, focus)` run positions. The publish engine expands
    /// these into synthetic `Role::TextRun` children, which is what flips
    /// `accesskit_consumer::supports_text_ranges` and exposes
    /// `AXSelectedTextRange` / `AXNumberOfCharacters` / caret-line
    /// reporting to VoiceOver.
    ///
    /// Cost: O(buffer) per call — same order as the `value` string the
    /// node already publishes, and only paid when the widget is AX-dirty
    /// with an active adapter. Pixel-geometry properties
    /// (`AXBoundsForRange`) are not published.
    fn accessibility_text(&self) -> Option<openapp_widget::AxTextContent> {
        self.refresh_doc();
        let doc = self.doc.borrow();
        let count = doc.index.line_count();
        // Geometry legs (AXBoundsForRange / magnifier caret tracking) are
        // published for the VISIBLE band only: per-grapheme positions
        // require the line's shaped paragraph, and shaping every off-
        // screen line of a large buffer per publish would thrash the
        // shape cache for data no magnifier can use (they track the
        // on-screen caret). Off-screen runs degrade per the accesskit
        // contract: selection/caret/line reporting stay exact.
        let lh = self.line_height();
        let geometry = self.layout_bounds.get().map(|bounds| {
            let visible =
                self.visible_line_range(self.scroll.offset_signal().peek().y, bounds.size.height);
            let local = SpaceRect::<Local>::new(0.0, 0.0, bounds.size.width, bounds.size.height);
            let text_x = self.text_rect(local, count).origin.x + self.pad_x.get()
                - self.scroll.offset_signal().peek().x;
            (visible, text_x)
        });
        let style = self.text_style();
        // Card `w5-141c` — the runs are the SHARED carving: one run per
        // direction run of each line, under CodeArea's base (left-to-right:
        // `text_style` pins every line's base to `Ltr`), so the inbound mapping
        // indexes the very same list.
        let spans = crate::text_ax::ax_run_spans(&doc.text, false);

        let placed = self.caret.peek();
        let caret = placed.at.min(doc.text.len());
        let anchor = self.anchor.peek().map_or(caret, |a| a.min(doc.text.len()));
        // Hunt U5-12 — the editors' ONE assembler (run text, character
        // lengths, word starts, direction, the AX caret rule) with CodeArea's
        // per-line shaping in the geometry closure.
        let mut shaped: Option<(usize, Rc<LaidOutParagraph>)> = None;
        let mut content = crate::text_ax::line_text_content_geom(
            &doc.text,
            anchor,
            (caret, placed.affinity),
            &spans,
            |span, text, boundaries| {
                let (s, e) = span.range;
                let line = doc.index.line_of_byte(s).min(count.saturating_sub(1));
                let start = doc.index.line_range(line).start;
                match &geometry {
                    Some((visible, text_x)) if visible.contains(&line) => {
                        // Shape THIS line (cache-hot: it is on screen) — once per
                        // line, shared by its direction runs — and pack the run
                        // off its painted glyph boxes (the line's paragraph holds
                        // its CONTENT only: the terminator has no box and stands at
                        // the run's trailing edge with width 0).
                        let shaped_len = doc.index.line_range(line).len();
                        if shaped.as_ref().is_none_or(|(l, _)| *l != line) {
                            let para = self.shape_line(
                                line,
                                &doc.text[start..start + shaped_len],
                                &style,
                                &self.stored_app_theme(),
                            );
                            shaped = Some((line, para));
                        }
                        let para = &shaped.as_ref().expect("shaped above").1;
                        let geo = crate::text_ax::run_geometry_clipped(
                            para,
                            (s - start, e - start),
                            text,
                            boundaries,
                            span.rtl,
                            *text_x,
                            0.0,
                        );
                        match geo.bounds {
                            // CodeArea's row is its projected fixed line box,
                            // below the scroll, `lh` tall.
                            Some([x, _, w, _]) => crate::text_ax::RunGeometry {
                                bounds: Some([
                                    x,
                                    self.line_top(line) - self.scroll.offset_signal().peek().y,
                                    w,
                                    lh,
                                ]),
                                character_positions: geo.character_positions,
                                character_widths: geo.character_widths,
                            },
                            None => crate::text_ax::RunGeometry::NONE,
                        }
                    }
                    _ => crate::text_ax::RunGeometry::NONE,
                }
            },
        );
        // The live IME preedit, spliced into the caret's run as a post-pass
        // (the shared `DocumentPreedit` helper); the collapsed caret then stands
        // at the composition cursor.
        let caret_run = crate::text_ax::ax_caret_position(
            &doc.text,
            &spans,
            caret,
            openapp_text::Affinity::Downstream,
        )
        .run;
        let (start, end) = spans[caret_run].range;
        if let Some(character) = self.preedit.splice_ax_run(
            &mut content.runs[caret_run],
            &doc.text[start..end],
            caret.saturating_sub(start),
            |composed, boundaries, _| {
                (
                    composed.to_string(),
                    character_lengths(composed, boundaries),
                )
            },
        ) {
            let pos = openapp_widget::AxTextPosition::new(caret_run, character);
            content.selection = Some((pos, pos));
        }
        Some(content)
    }

    /// Expose the live find capability; the arena owns its index and lifetime.
    fn as_findable(&self) -> Option<&dyn openapp_widget::Findable> {
        if !self.register_as_findable {
            return None;
        }
        Some(self)
    }

    /// Page-scope find participation. An `exclude_from_find()` editor
    /// (`register_as_findable == false`) is
    /// [`Excluded`](openapp_widget::FindParticipation::Excluded) — skipped by
    /// BOTH the precise walk (its `as_findable` is already `None`) AND the
    /// accessible-text fallback. Every other editor participates via `Auto`.
    /// Mirrors `TextArea::find_participation`.
    fn find_participation(&self) -> openapp_widget::FindParticipation {
        if !self.register_as_findable {
            openapp_widget::FindParticipation::Excluded
        } else {
            openapp_widget::FindParticipation::Auto
        }
    }

    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.edit_gate.disabled_source())
    }
    fn is_focusable(&self) -> bool {
        self.edit_gate.permits_input()
    }

    /// **Explicit editability declaration (default-DENY).**
    ///
    /// `CodeArea` is a **custom editor**: it owns its own document model and
    /// handles `ImeCommit` / `ImeComposition` in its own [`Widget::handle`]
    /// (registering no framework `TextModel`). `Widget::accepts_text_input()`
    /// now defaults to `false`, so this editor MUST declare `-> true` to keep
    /// the OS IME enabled + the candidate window anchored while it is focused
    /// (`Runtime::publish_ime_allowed` / `publish_ime_cursor_area` gate on it).
    /// Without this override the default-deny flip would leave a focused
    /// `CodeArea` with `set_ime_allowed(false)` — no CJK/JP/KR composition.
    ///
    /// A `read_only` viewer returns `false`: it stays focusable, selectable and
    /// copyable, but every user-input mutation (typing, IME commit, paste)
    /// funnels through `Self::edit`, which no-ops when `read_only` — so the
    /// OS IME is correctly disabled, mirroring the framework
    /// `TextField::accepts_text_input` (`!read_only && !disabled`) contract.
    fn accepts_text_input(&self) -> bool {
        self.edit_gate.permits_edit()
    }

    /// Tab is an editing keystroke here (inserts an indent), not focus
    /// traversal, while the area accepts edits; a read-only or disabled area
    /// leaves Tab to focus traversal (the multi-line Tab contract).
    fn wants_tab(&self) -> bool {
        self.edit_gate.permits_edit()
    }
}

impl<M: TextModel + 'static> openapp_widget::__private::WidgetProbes for CodeArea<M> {
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}

// w5-14c: `specialized_wave_scroll_contract` (the thumb stays inside a tiny
// track, both axes) moved with the thumb geometry to openapp-widget's
// `scrollbar.rs`, names kept.

#[cfg(test)]
mod w320_event_time_shaping_tests {
    use super::*;

    /// The three event-time shape sites (caret column memory,
    /// the pointer's line-x hit, the AX text) hand the highlighter the theme
    /// the LAST `prepare_geometry` saw, not the painting one. That is sound
    /// only because a span's COLOUR never moves a glyph: the same line
    /// highlighted under two themes whose token inks differ must shape to the
    /// same advances at every boundary. Control: a METRIC change (a larger
    /// keyword; bold would not do — the editor face is monospace) in the same
    /// comparison is seen, so the comparison is not blind.
    #[test]
    fn event_time_shaping_matches_paint_time_advances() {
        crate::test_worker::on_main(|| {
            use openapp_style::{defaults, ColorRole, GroundRole, Theme};
            use openapp_text::ResolvedRunStyle;
            const LINE: &str = "fn main() { let s = \"hi\"; 42 }";
            fn spans(line: &str, theme: &Theme, big: bool) -> Vec<HighlightSpan> {
                let ink = |role| Some(defaults::accent_ink(theme, role, GroundRole::Surface));
                let at = |tok: &str| line.find(tok).map(|i| i..i + tok.len()).expect("token");
                vec![
                    HighlightSpan::new(
                        at("fn"),
                        ResolvedRunStyle::default()
                            .with_color(ink(ColorRole::Primary))
                            .with_size(big.then_some(26.0)),
                    ),
                    HighlightSpan::new(
                        at("\"hi\""),
                        ResolvedRunStyle::default().with_color(ink(ColorRole::Error)),
                    ),
                    HighlightSpan::new(
                        at("42"),
                        ResolvedRunStyle::default().with_color(ink(ColorRole::Info)),
                    ),
                ]
            }
            let (light, dark) = (Theme::light(), Theme::dark());
            assert_ne!(
                spans(LINE, &light, false)[0].style.color,
                spans(LINE, &dark, false)[0].style.color,
                "precondition: the two themes must give the tokens different inks"
            );
            let advances = |para: &LaidOutParagraph| -> Vec<f32> {
                (0..=LINE.len())
                    .filter(|&b| LINE.is_char_boundary(b))
                    .map(|b| para.caret_rect(BytePos(b)).origin.x)
                    .collect()
            };
            let editor = code_area(openapp_text::GapBuffer::from(LINE.to_string()))
                .highlighter(|line: &str, _: usize, theme: &Theme| spans(line, theme, false));
            let style = editor.text_style();
            let at_event = editor.shape_line(0, LINE, &style, &light);
            let at_paint = editor.shape_line(0, LINE, &style, &dark);
            assert_eq!(
                advances(&at_event),
                advances(&at_paint),
                "a token's colour moved a glyph: event-time shaping (stored theme) and \
                 paint-time shaping (painting theme) disagree on the caret geometry"
            );
            // Control: the comparison sees a metric change.
            let bolder = code_area(openapp_text::GapBuffer::from(LINE.to_string()))
                .highlighter(|line: &str, _: usize, theme: &Theme| spans(line, theme, true));
            let big = bolder.shape_line(0, LINE, &style, &dark);
            assert_ne!(
                advances(&big),
                advances(&at_paint),
                "control: a larger keyword must move the following glyphs, or the \
                 advance comparison is blind"
            );
        });
    }
}

#[cfg(test)]
mod w5188_scoped_code_family_tests {
    use super::*;
    use crate::{with_theme, Styled};
    use openapp_text::EditHistory;
    use openapp_widget::WidgetApp;

    #[test]
    fn mounted_code_family_uses_the_scoped_theme_and_local_override_wins() {
        crate::test_worker::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            for local in [None, Some("Local Mono")] {
                let mut theme = openapp_style::Theme::light();
                theme.code_font_family = "Scoped Mono".into();
                let mut h = {
                    let __w606_mount_app = WidgetApp::new(move || {
                        let mut editor =
                            code_area(EditHistory::new(openapp_text::GapBuffer::from("scope")));
                        if let Some(local) = local {
                            editor = editor.font_family(local);
                        }
                        WidgetApp::root(with_theme(
                            openapp_style::ThemeSpec::from(theme.clone()),
                            editor,
                        ))
                    });
                    let __w606_mount_size = Size {
                        width: 300.0,
                        height: 160.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let runtime = h.app().runtime(h.window_id()).unwrap();
                let arena = runtime.arena();
                let root = runtime.root().unwrap();
                let family = runtime
                    .descendants(root)
                    .into_iter()
                    .find_map(|id| {
                        let w = arena.get(id)?;
                        (w as &dyn std::any::Any)
                            .downcast_ref::<CodeArea<EditHistory<openapp_text::GapBuffer>>>()
                            .map(|editor| editor.text_style().font_family)
                    })
                    .expect("mounted CodeArea");
                assert_eq!(family, local.unwrap_or("Scoped Mono"));
            }
        });
    }
}

impl<M: TextModel + 'static> crate::context_menu::TextEditOps for CodeAreaControl<M> {
    fn can_edit(&self) -> bool {
        self.edit_gate.permits_edit()
    }
    fn copy(&self) {
        let _ = CodeAreaControl::copy(self);
    }
    fn cut(&self) {
        let _ = CodeAreaControl::cut(self);
    }
    fn paste(&self) {
        let _ = CodeAreaControl::paste(self);
    }
    fn select_all(&self) {
        CodeAreaControl::select_all(self);
    }
}
// The same clipboard policy applies a dispatch edit through the native narrow
// damage owner. Menu/handle edits retain their native asynchronous damage owner.
struct CodeClipboard<'a, 'ctx, M: TextModel + 'static> {
    editor: &'a CodeArea<M>,
    ctx: RefCell<&'a mut EventCtx<'ctx>>,
}
impl<M: TextModel + 'static> crate::editor::clipboard::ClipboardDocument
    for CodeClipboard<'_, '_, M>
{
    fn clipboard_mode(&self) -> crate::editor::clipboard::ClipboardMode {
        crate::editor::clipboard::ClipboardMode::Plain
    }
    fn clipboard_can_copy(&self) -> bool {
        self.editor.edit_gate.permits_input()
    }
    fn clipboard_can_edit(&self) -> bool {
        self.editor.edit_gate.permits_edit()
    }
    fn clipboard_selection(&self) -> Option<crate::editor::clipboard::CopyContent> {
        self.editor.control_snapshot().clipboard_selection()
    }
    fn clipboard_delete(&self) -> bool {
        let Some(range) = self.editor.selection_range() else {
            return false;
        };
        self.editor.edit(&mut self.ctx.borrow_mut(), range, "");
        true
    }
    fn clipboard_apply(&self, content: crate::editor::clipboard::ClipboardInput) -> bool {
        let Some(text) = crate::editor::clipboard::plain_input(content) else {
            return false;
        };
        self.editor.control_snapshot().abort_composition();
        self.editor.edit(
            &mut self.ctx.borrow_mut(),
            self.editor.replace_target(),
            &text,
        );
        true
    }
}

impl<M: TextModel + 'static> crate::editor::clipboard::ClipboardDocument for CodeAreaControl<M> {
    fn clipboard_mode(&self) -> crate::editor::clipboard::ClipboardMode {
        crate::editor::clipboard::ClipboardMode::Plain
    }
    fn clipboard_can_copy(&self) -> bool {
        self.edit_gate.permits_input()
    }
    fn clipboard_can_edit(&self) -> bool {
        self.edit_gate.permits_edit()
    }
    fn clipboard_selection(&self) -> Option<crate::editor::clipboard::CopyContent> {
        let range = self.selection()?;
        let model = self.model.borrow_untracked();
        let len = model.len().0;
        let start = model.caret_pos_to_byte(model.byte_to_caret_pos(BytePos(range.start.min(len))));
        let end = model.caret_pos_to_byte(model.byte_to_caret_pos(BytePos(range.end.min(len))));
        (start < end).then(|| crate::editor::clipboard::CopyContent {
            transfer: openapp_text::TextTransfer::plain(&*model.text_slice(start..end)),
            document: None,
        })
    }
    fn clipboard_delete(&self) -> bool {
        self.selection()
            .is_some_and(|range| self.replace(range, "").is_ok())
    }
    fn clipboard_apply(&self, content: crate::editor::clipboard::ClipboardInput) -> bool {
        let Some(text) = crate::editor::clipboard::plain_input(content) else {
            return false;
        };
        self.replace(
            self.selection().unwrap_or_else(|| {
                let at = self.caret.peek().at;
                at..at
            }),
            &text,
        )
        .is_ok()
    }
}

impl<M: TextModel + 'static> crate::editor::selection::AllSelection for CodeAreaControl<M> {
    fn after_preedit(&self, command: Box<dyn FnOnce()>) {
        if let Some(target) = self.editor_repaint.borrow().as_ref() {
            openapp_widget::editor_after_preedit(target, command);
        } else {
            command();
        }
    }

    type Range = core::ops::Range<usize>;
    fn whole_range(&self) -> Self::Range {
        0..self.model.borrow_untracked().len().0
    }
    fn apply_range(&self, range: Self::Range) {
        self.select(range);
    }
}

impl<M: TextModel + 'static> crate::editor::spell::SpellConfiguration for CodeArea<M> {
    fn configure_spell(&mut self, config: crate::SpellcheckConfig) {
        self.spell.configure_enabled(config.into_binding(), true);
    }
}
impl<M: TextModel + 'static> crate::editor::spell::SpellingDocument for CodeAreaControl<M> {
    fn spell_text(&self) -> String {
        self.text().with(str::to_owned)
    }
    fn spell_can_edit(&self) -> bool {
        self.edit_gate.permits_edit()
    }
    fn spell_replace(&self, range: core::ops::Range<usize>, suggestion: &str) {
        let _ = self.replace(range, suggestion);
    }
}

// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for CodeArea<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}

#[cfg(test)]
mod provisional_projection_tests {
    use super::*;
    #[test]
    fn native_composition_cursor_and_painted_cache_share_projection() {
        crate::test_worker::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            for text in ["Aé🙂", "אé🙂", ""] {
                let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
                let editor = runtime.scope_run(|| code_area(openapp_text::GapBuffer::from(text)));
                let id = runtime.insert_dyn_scoped(Box::new(editor)).0;
                runtime.set_root(id);
                let mut painter = openapp_paint::test_support::mock::MockPainter::new();
                runtime.tick(
                    &[],
                    Size {
                        width: 300.0,
                        height: 90.0,
                    },
                    &mut painter,
                );
                let arena = runtime.arena();
                let editor = (arena.get(id).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<CodeArea<openapp_text::GapBuffer>>()
                    .unwrap();
                editor.caret.set(Placed::down(0));
                for (cursor, bytes) in [(None, 6), (Some((0, 2)), 2), (Some((2, 6)), 6)] {
                    editor
                        .preedit
                        .apply_edit(openapp_widget::ImeDocumentEdit::Preedit {
                            text: "é🙂",
                            cursor,
                        });
                    let composed = format!("é🙂{text}");
                    let expected = editor
                        .shapes
                        .borrow_mut()
                        .shape(
                            &composed,
                            &editor.text_style(),
                            editor.layout_bounds.direction().unwrap_or_default(),
                        )
                        .caret_rect_at(BytePos(bytes), openapp_text::Affinity::Downstream)
                        .origin
                        .x;
                    assert_eq!(editor.visual_caret_x(), (0, expected));
                    editor.refresh_caret_cache();
                    let bounds = editor.layout_bounds.local().unwrap();
                    let origin = editor
                        .text_rect(bounds, editor.doc.borrow().index.line_count())
                        .origin
                        .x
                        + editor.pad_x.get();
                    assert_eq!(
                        editor.last_caret_local.peek().unwrap().origin.x,
                        origin + expected - editor.scroll.offset_signal().peek().x
                    );
                }
            }
        });
    }
}
