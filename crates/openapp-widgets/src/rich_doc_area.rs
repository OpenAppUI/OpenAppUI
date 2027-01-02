//! [`RichDocArea`] — a multi-block rich-document editor.
//!
//! The document tier of the text widgets, one structural level above
//! [`crate::code_area::CodeArea`]:
//!
//! | widget | model | unit of structure / damage |
//! |--------|-------|----------------------------|
//! | `TextArea` | plain text buffer | whole buffer |
//! | `RichTextArea` | styled text buffer (multi-line) | whole buffer |
//! | `CodeArea` | line buffer | line |
//! | **`RichDocArea`** | [`RichDocModel`] (blocks of styled paragraphs, rules, embeds, tables) | **block** |
//!
//! The engine lives in `openapp-text`: [`RichDocModel`] (the block list with
//! per-block versions) and [`DocLayoutIndex`] (per-block shape cache and
//! y-offset stack, which reshapes only the blocks whose version changed).
//!
//! # Editing
//!
//! - Click to place the caret, typing, Backspace / Delete (merging blocks at
//!   their boundaries), Enter (a styled paragraph split), Shift+Enter (a line
//!   break inside the paragraph), and arrow, Home / End and Page Up / Down
//!   navigation.
//! - Selection across blocks (Shift+arrows, Shift+click, drag); an edit
//!   replaces the selection; cut, copy and paste through the platform
//!   shortcuts (Cmd on macOS, Ctrl elsewhere), where a multi-line paste
//!   splits paragraphs.
//! - Undo and redo over [`DocHistory`] snapshots, with typing coalesced into
//!   runs.
//! - Formatting shortcuts — bold, italic, underline and strikethrough;
//!   paragraph alignment; font-size steps — on the platform accelerator. With
//!   a collapsed caret, a format toggle applies to the next insertion.
//! - Bullet and numbered lists with nested levels. Inside a list, Tab and
//!   Shift+Tab indent and outdent the selected items, and Backspace at an
//!   item's start outdents one level. Outside a list, Tab inserts a tab
//!   character and Shift+Tab moves keyboard focus backward. Ctrl+Tab and
//!   Ctrl+Shift+Tab move keyboard focus forward and backward out of the
//!   document.
//! - Rules and app-payload embeds ([`DocEmbedRenderer`]) are atomic blocks:
//!   clicking one selects it as a unit, Backspace / Delete remove it, and an
//!   embed whose renderer offers resize handles resizes from its corners as
//!   one undo step.
//! - Tables edit inline: a click in a cell edits its text; Escape switches to
//!   cell selection ([`Selection2D`]); at the document caret the whole table
//!   is one atomic unit. In cell selection, Alt+Shift chords change the
//!   structure around the active cell, one undo step each and the same on
//!   every platform: Alt+Shift+Down / Up insert a row below / above,
//!   Alt+Shift+Right / Left insert a column on that side (mirrored with the
//!   grid in a right-to-left window), Alt+Shift+Backspace deletes the row and
//!   Alt+Shift+Delete deletes the column.
//! - Find and replace over the document's plain text, with the current match
//!   painted under the glyphs and each replace (and Replace All) one undo
//!   step.
//!
//! # Programmatic control
//!
//! [`RichDocAreaHandle`] runs the same operations the shortcuts do —
//! formatting, alignment, line spacing, numbering, lists, selection, undo and
//! redo, table structure — one undo step each, and reads the caret's format
//! back as a [`CaretFormat`] for toolbar state (a selection that spans
//! different formats reads as mixed).
//!
//! # Rendering and accessibility
//!
//! Paint is block-granular: typing repaints the edited block's band, caret and
//! selection moves repaint their own bands, and blocks outside the frame's
//! damage are neither shaped nor drawn. The colors come from the theme's
//! rich-document palette, resolved every frame. A vertical overlay scrollbar
//! auto-hides, and caret moves scroll the caret into view. The accessibility
//! tree carries one text run per block, with the live selection, and accepts
//! selection changes from assistive technology.

mod cell_piece_projection;
mod cell_row_projection;
mod query;
mod table_sections;
use table_sections::{PagedView, TableOccurrence, TablePresentation, TableSection};
mod block_movement;
mod builders;
mod cell_editor;
mod editing;
mod line_insertion;
mod region_editing;
mod region_geometry;
mod region_pointer;
mod region_source;
mod session;
mod style_commands;
mod transactions;
pub use block_movement::DocBlockMove;
pub use line_insertion::{DocLineTarget, DocLineTargetError};
mod formatting;
mod history_checkpoint;
mod input_read;
pub use input_read::{DocInputRead, DocInputReadStatus, DocInputSnapshot};
mod preview;
pub use preview::RichDocPreview;
mod prepared_table;
pub use prepared_table::{PreparedTableBorder, PreparedTableCell, PreparedTableFragment};
mod link_targets;
pub use link_targets::DocLinkEditTarget;
mod addressed_find;
pub use addressed_find::{DocFindMatch, DocFindMode};
mod reference_navigation;
pub use reference_navigation::{DocPageViewTarget, DocPrintedPageMap, DocViewTarget};
// Existing explicit reveal request, shared by caret navigation and quiet source reveal.
#[derive(Clone, Copy, PartialEq)]
enum DocQuietView {
    Address(openapp_text::DocAddress),
    Page(usize),
    Find,
    Zoom {
        page: usize,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
        user_scroll: u64,
        pending: bool,
    },
}
type DocViewReveal = (u64, openapp_text::DocEditState, Option<DocQuietView>);
mod content;
mod handle;
mod page_content;
mod paint;
mod story_input;
pub use page_content::RichDocPageContent;
mod pdf_export;
pub use pdf_export::{PdfFontPolicy, RichDocPdfError, RichDocPdfSnapshot, RichDocPdfStyle};
mod accessibility;
mod events;
mod gestures;
mod widget;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Content, Local, Point, Rect, View};
use openapp_geo::{ContentInsets, Insets, LayoutDirection, Size};
use openapp_grid::engine::{CellDirection, Selection2D};
use openapp_model::CellAddr;
use openapp_paint::{Color, Paint, Paragraph as _, Stroke};
use openapp_platform::CursorIcon;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::{derived, MaybeSignal, ReadSignal, Signal};
use openapp_style::TextAlign;
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_text::{
    BlockId, BlockLayout, BlockLayoutKind, BytePos, DocBlockKind, DocCaret, DocEmbedEvent,
    DocEmbedRenderer, DocHistory, DocLayoutIndex, DocObjectRenderer, DocPageLayout,
    EmbedRendererRegistry, FormatState, LaidOutParagraph, ListStyle, NumberStyle, ObjectId,
    PageSetup, RichDocModel, RichStyle, RunFormat, SnapshotSource, StyledString, StyledTextModel,
    TableCellLayout, TextLayoutEngine, TextModel, TextStyle, TypedDocEmbedRenderer,
    OBJECT_REPLACEMENT, TABLE_COL_MIN_WIDTH,
};
use openapp_widget::{EditorInkStyle, FillStyle};
use openapp_widget::{EventCtx, HairlineStyle, PaintCtx, Renderable, Widget};

use crate::editor::caret::Placed;
use crate::scroll::ScrollController;
use crate::Orientation;

/// Padding between the widget edge and the document text.
const PAD: f32 = 16.0;

/// View chrome insets; document margins and paged fragmentation remain model-owned.
#[inline]
fn continuous_view_insets() -> ContentInsets {
    ContentInsets::new(Insets::uniform(PAD))
}

/// Shaping retains its existing one-pixel floor even when content space is empty.
#[inline]
fn continuous_wrap_width(outer_width: f32) -> f32 {
    continuous_view_insets()
        .deflate(Size {
            width: outer_width,
            height: 0.0,
        })
        .width
        .max(1.0)
}

/// Stock selected-block outline width (the [`RichDocArea::block_outline_style`]
/// `thickness` default); the outline sits just OUTSIDE the framed box.
const OUTLINE_W: f32 = 2.0;
/// Stock table grid-line width (the [`RichDocArea::table_rule_style`]
/// `thickness` default).
const TABLE_RULE_W: f32 = 1.0;
/// Side length of each resize handle square (one centred on every corner
/// of a selected embed's display box), and the extra grab slop
/// around it.
const RESIZE_HANDLE: f32 = 8.0;
/// Side of a table insert "+", window px — its glyph box AND its hit
/// rect.
const INSERT_PLUS: f32 = 12.0;
/// The gap between a table insert "+" and the grid edge it sits beside.
const INSERT_PLUS_GAP: f32 = 2.0;
/// The table insert "+" glyph — a template icon on the icon ink ladder.
const TABLE_INSERT_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::Plus;
const RESIZE_SLOP: f32 = 4.0;
/// E2 hover seam — how close (TEXT-space px) the pointer must be to a table
/// grid boundary / a block row edge for [`DocHoverTarget`] to classify it as
/// "near the edge" (`table_edge` / `block_edge`). Matches [`RESIZE_SLOP`] so
/// every affordance-proximity band in this widget feels the same; in the
/// paged view the band scales with the zoom on screen (classification runs
/// in text space).
const EDGE_SLOP: f32 = 4.0;

/// Default vertical gap between pages in PAGED presentation.
/// Sanitized on the builder — a non-finite / negative value
/// falls back to this.
const PAGE_GAP_DEFAULT: f32 = 24.0;

/// **Zoom.** Default PAGED view-scale factor — `1.0` =
/// true size (1pt == 1 logical px, the document tier's unit). Sanitized on
/// the builder — a non-finite / non-positive value falls back to this.
const PAGE_ZOOM_DEFAULT: f32 = 1.0;
/// Sanitization floor for [`RichDocArea::page_zoom`] — a smaller factor would
/// degenerate every page below the engine's 1pt column floor.
const PAGE_ZOOM_MIN: f32 = 0.1;
/// Sanitization ceiling for [`RichDocArea::page_zoom`] — bounds the scaled
/// content extent (and the per-frame page walk) the same way
/// `MAX_COLUMN_COUNT` bounds the column walk.
const PAGE_ZOOM_MAX: f32 = 16.0;

/// Default PAGED leading inset — the workspace
/// padding above the first page / below the last / beside a
/// narrower-than-page viewport. Matches the continuous chrome inset [`PAD`]
/// so the flip is visually stable by default; a word-processor-style app may
/// set a wider one (e.g. `48.0`).
const PAGE_INSET_DEFAULT: f32 = PAD;

/// **The resolved selected-block outline** — the
/// [`RichDocArea::block_outline_style`] PART (a [`HairlineStyle`]) over its
/// stock values. `color` is the theme bundle's `block_outline` (the part's
/// `color` is resolved into the cached bundle in `prepare_geometry`, so paint
/// and event geometry agree); `thickness` defaults to [`OUTLINE_W`]; `inset`
/// to `0.0`. Resolved once per paint by [`RichDocArea::block_outline`].
#[derive(Clone, Copy, Debug)]
struct BlockOutline {
    color: Color,
    thickness: f32,
    inset: f32,
}

impl BlockOutline {
    /// Frame `content` with the outline. The outline is FOUR hairline runs,
    /// each `thickness` wide, in a band just OUTSIDE `content` (a
    /// `thickness / 2` gap), each laid out by the HAIRLINE kind's ONE geometry
    /// ([`HairlineStyle::rule_rect`]) and so trimmed by `inset` at both ends:
    /// the horizontal runs span the band's full width, the vertical runs are
    /// trimmed by `max(inset, thickness)` so a corner is never painted twice
    /// (a translucent outline stays even) and the corner opening reads `inset`
    /// along both edges. At `inset == 0` the runs close into a box, which is
    /// stroked as ONE path so its corners join without anti-aliasing seams —
    /// byte-identical to the pre-part outline at the stock thickness.
    fn paint(&self, ctx: &mut PaintCtx<'_>, content: Rect<Committed>) {
        let t = self.thickness;
        if t <= 0.0 {
            return;
        }
        let paint = Paint::Solid(self.color);
        if self.inset <= 0.0 {
            ctx.painter.stroke_rect(
                Rect {
                    origin: Point::new(content.origin.x - t, content.origin.y - t),
                    size: Size {
                        width: content.size.width + 2.0 * t,
                        height: content.size.height + 2.0 * t,
                    },
                },
                &paint,
                &Stroke::default().with_width(t),
            );
            return;
        }
        // The band's outer box: `content` outset by `1.5 · t` (the stroke
        // above is centred on `content` outset by `t`).
        let o: Rect<Committed> = Rect {
            origin: Point::new(content.origin.x - 1.5 * t, content.origin.y - 1.5 * t),
            size: Size {
                width: content.size.width + 3.0 * t,
                height: content.size.height + 3.0 * t,
            },
        };
        let (right, bottom) = (o.origin.x + o.size.width, o.origin.y + o.size.height);
        let runs = [
            (
                Rect::new(o.origin.x, o.origin.y, o.size.width, t),
                Orientation::Horizontal,
                self.inset,
            ),
            (
                Rect::new(o.origin.x, bottom - t, o.size.width, t),
                Orientation::Horizontal,
                self.inset,
            ),
            (
                Rect::new(o.origin.x, o.origin.y, t, o.size.height),
                Orientation::Vertical,
                self.inset.max(t),
            ),
            (
                Rect::new(right - t, o.origin.y, t, o.size.height),
                Orientation::Vertical,
                self.inset.max(t),
            ),
        ];
        for (band, run, trim) in runs {
            let rule = HairlineStyle::rule_rect(band, run, t, trim);
            if rule.size.width > 0.0 && rule.size.height > 0.0 {
                ctx.painter.fill_rect(rule, &paint);
            }
        }
    }
}

/// A [`RichDocArea`] over a fresh empty document — the document-tier
/// rich-text editor (styled paragraphs, lists, embeds, per-block layout).
///
/// ```ignore
/// use openapp::{rich_doc_area, RunFormat};
///
/// let editor = rich_doc_area();
/// let handle = editor.handle();
/// // Drive formatting programmatically (toolbars, menu commands):
/// handle.toggle_format(RunFormat::Bold);
/// ```
pub fn rich_doc_area() -> RichDocArea {
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(RichDocModel::new()))
}

/// Lane-A closer: the caret's GLOBAL offset in Unicode scalar values over
/// [`RichDocModel::full_text`] (paragraph joins count 1 for the `\n`), for
/// the runtime's caret placement (whose unit is USV; a byte never goes in it).
///
/// O(blocks), as the byte offset it replaced: each preceding paragraph answers its USV
/// length from its version-keyed cache ([`openapp_text::DocParagraph::usv_len`]
/// — a block an edit touched recounts once), and only the caret's own block is
/// converted in place. Never a count over the document's characters.
fn doc_caret_global_usv(model: &RichDocModel, caret: DocCaret) -> usize {
    let caret = model.clamp(caret);
    let preceding: usize = (0..caret.block)
        .map(|index| {
            model
                .block(index)
                .as_paragraph()
                .map_or(0, |paragraph| paragraph.usv_len())
                + 1
        })
        .sum();
    let within = model
        .block(caret.block)
        .as_paragraph()
        .and_then(|paragraph| paragraph.text().as_str().get(..caret.pos.0))
        .map_or(0, |head| head.chars().count());
    preceding + within
}

thread_local! {
    /// The one undo history per shared document, keyed by the document's
    /// source identity and held weakly: it lives as long as an editor on that
    /// document does.
    #[allow(clippy::type_complexity)]
    static DOCUMENT_PREEDITS: RefCell<Vec<(openapp_text::DocSourceToken, Rc<dyn Fn() -> Option<bool>>)>> = const { RefCell::new(Vec::new()) };
    static DOCUMENT_HISTORIES: RefCell<Vec<(openapp_text::DocSourceToken, std::rc::Weak<RefCell<DocHistory>>)>> =
        const { RefCell::new(Vec::new()) };
}

/// The undo history every editor of `model`'s document shares (created by
/// the first editor bound to it). Creating it also installs the document's
/// capture for plain-connection writes, so a write through the model itself
/// or its external handle is recorded as one undo step in this history.
#[cfg_attr(debug_assertions, inline(never))]
fn document_history(model: &openapp_text::SharedRichDocModel) -> Rc<RefCell<DocHistory>> {
    let token = model.source_token();
    DOCUMENT_HISTORIES.with(|histories| {
        let mut histories = histories.borrow_mut();
        histories.retain(|(_, history)| history.strong_count() > 0);
        if let Some(history) = histories
            .iter()
            .find(|(owner, _)| *owner == token)
            .and_then(|(_, history)| history.upgrade())
        {
            return history;
        }
        let history = Rc::new(RefCell::new(DocHistory::new()));
        histories.push((token, Rc::downgrade(&history)));
        let weak = Rc::downgrade(&history);
        model.set_external_write_capture(Some(Rc::new(move |before: &RichDocModel| {
            // The history is gone (no editor left) or busy mid-step: the
            // write stays unrecorded and the editors reset their history.
            let Some(history) = weak.upgrade() else {
                return false;
            };
            let Ok(mut history) = history.try_borrow_mut() else {
                return false;
            };
            history.snapshot(before, DocCaret::start(), SnapshotSource::Structural);
            true
        })));
        history
    })
}

/// Whether the document's latest write is missing from its history, so the
/// history can no longer restore the document: a plain model connection
/// (origin `0`) wrote it and the document history's capture did not record
/// it. Every editor connection (`bind_view`) records its own writes.
pub(crate) fn last_write_unrecorded(model: &openapp_text::SharedRichDocModel) -> bool {
    let unrecorded = model.last_write_unrecorded();
    if unrecorded {
        document_history(model)
            .borrow_mut()
            .invalidate_external(model.revision());
    }
    unrecorded
}

/// A RichDocArea over a shared document model (tests and apps that
/// keep an outside handle on the document).
///
/// # Undo across connections
///
/// Every `RichDocArea` bound to the same document (a split view, a second
/// window) records into the document's ONE undo history: an edit in one
/// editor keeps the others' history, and Undo in any of them steps back
/// through the document's edits in order. A write through a plain model
/// connection (the `SharedRichDocModel` itself or
/// [`SharedRichDocModel::external_handle`](openapp_text::SharedRichDocModel::external_handle))
/// is recorded in that same history as one undo step, so an app or sync
/// layer writing the document keeps the editors' Undo: Undo steps back
/// through it like any editor's edit.
#[cfg_attr(debug_assertions, inline(never))]
pub fn rich_doc_area_shared(model: openapp_text::SharedRichDocModel) -> RichDocArea {
    // api-h3 W: the context-menu attach reads this probe before mount.
    openapp_widget::__private::register_widget_probes::<RichDocArea>();
    let model = model.bind_view();
    let version = model.revision_signal();
    let session = session::DocEditSession::new(&model);
    let caret = session.caret_signal();
    let caret_at = {
        let caret = caret.clone();
        derived(move || caret.get().at)
    };
    let anchor = session.anchor_signal();
    let selected_block = session.selected_signal();
    let widget_id_cell = openapp_widget::IdPublication::new();
    let mounted = Rc::new(Cell::new(None));
    let history = document_history(&model);
    let pending_format = Rc::new(RefCell::new(None));
    let object_renderer: ObjectRendererCell = Rc::new(RefCell::new(None));
    let cell_selection = Signal::new(Selection2D::default());
    let editing_cell = session.editing_cell_signal();
    let editing_table = session.editing_table_signal();
    let cell_text_selection = session.cell_grapheme_selection_signal();
    let active_cell = {
        let editing_cell = editing_cell.clone();
        let editing_table = editing_table.clone();
        let cell_selection = cell_selection.clone();
        derived(move || {
            let block = editing_table.get()?;
            let addr = editing_cell
                .get()
                .unwrap_or_else(|| cell_selection.get().active());
            Some((block, addr))
        })
    };
    // The same live cell, its table addressed by the stable `BlockId` every
    // public table door takes (indices shift as blocks move).
    let active_cell_id = {
        let active_cell = active_cell.clone();
        let model = model.clone();
        derived(move || {
            let (block, addr) = active_cell.get()?;
            let id = model.borrow().blocks().nth(block)?.id();
            Some((id, addr))
        })
    };
    let gesture = Rc::new(RefCell::new(None));
    let table_occurrence = Rc::new(Cell::new(None));
    // Card K1: the paged/view-query ingredients, built HERE behind `Rc`s (and the
    // shared `ScrollController`) so they can be SHARED — the SAME cells — into both
    // the `menu_handle` below and the widget struct literal. This is what lets the
    // handle's paged-query mirrors (`page_count` / `page_rect` / `current_page` /
    // `scroll_to_page` / `with_page_layout` / `block_rects`) resolve byte-identical
    // geometry + sync-first freshness against the widget's inherent methods (K6
    // state-sharing, not plain forwarding).
    let index: Rc<RefCell<DocLayoutIndex>> = Rc::new(RefCell::new(DocLayoutIndex::new()));
    let page_layout: Rc<RefCell<DocPageLayout>> = Rc::new(RefCell::new(DocPageLayout::new()));
    let layout_bounds = Rc::new(openapp_widget::GeometryBounds::default());
    let theme_cache: Rc<RefCell<openapp_style::RichDocAreaTheme>> = Rc::new(RefCell::new(
        openapp_style::defaults::rich_doc_area(&openapp_style::Theme::light()),
    ));
    let presentation: Rc<Cell<Presentation>> = Rc::new(Cell::new(Presentation::Continuous {
        page_gap: PAGE_GAP_DEFAULT,
        inset: PAGE_INSET_DEFAULT,
    }));
    // **Card K2.** The paged view-scale factor, lifted OUT of `Presentation`
    // into a reactive `Signal` shared (clone) with the handle. Paint subscribes
    // to it while paged (the whole live-re-zoom repaint story); the query core
    // peeks it (`view_zoom`). Seeded at true size.
    let zoom: Signal<f32> = Signal::new(PAGE_ZOOM_DEFAULT);
    // Chart heat: built-in renderers (a `Chart` payload) seed the registry;
    // the app's `embed_renderer_for` registrations replace them.
    let mut seeded = EmbedRendererRegistry::new();
    crate::chart::seed_builtin(&mut seeded);
    let embeds: Rc<RefCell<EmbedRendererRegistry>> = Rc::new(RefCell::new(seeded));
    let controller = ScrollController::new();
    // p6-08: the spell-check pass driver, built HERE so both the widget and
    // every handle it hands out share ONE runner — a toolbar/undo edit through
    // a handle must re-scan exactly like typing does. Its text thunk snapshots
    // the FLATTENED document (`full_text`'s `\n`-join), the offset convention
    // the spans and the squiggle paint agree on.
    let spell = {
        let model = model.clone();
        crate::spell_runner::SpellRunner::new(Rc::new(move || model.borrow_untracked().full_text()))
    };
    {
        let source = model.clone();
        spell.set_authored_source(Rc::new(move || {
            source.borrow_untracked().kept_proofing_text()
        }));
    }
    let composition_model = model.clone();
    let composition_session = Rc::downgrade(&session);
    let composition_mounted = Rc::downgrade(&mounted);
    let composition_presentation = Rc::downgrade(&presentation);
    let composition_pages = Rc::downgrade(&page_layout);
    let composition_selection_model = model.clone();
    let preedit = crate::editor::DocumentPreedit::with_selection(
        move || composition_model.revision(),
        move || {
            let session = composition_session.upgrade()?;
            // The real mounted page view admits regional provisional input. The
            // same native selection/revision stamp still owns currentness; a
            // source-only handle has no regional IME view to admit.
            let state = session.edit_state();
            if session.region_edit_active() {
                if composition_mounted.upgrade()?.get().is_none()
                    || !composition_presentation.upgrade()?.get().is_paged()
                {
                    return None;
                }
                let model = composition_selection_model.try_borrow_untracked().ok()?;
                let pages = composition_pages.upgrade()?;
                let pages = pages.try_borrow().ok()?;
                if !region_geometry::supports_region_composition(
                    &model,
                    &pages,
                    state.selection,
                    state.region_occurrence,
                ) {
                    return None;
                }
            }
            Some(state.selection)
        },
    );
    DOCUMENT_PREEDITS.with(|entries| {
        let mut entries = entries.borrow_mut();
        entries.retain(|(_, live)| live().is_some());
        entries.push((model.source_token(), preedit.weak_status()));
    });
    let editor_repaint = Rc::new(RefCell::new(None));
    let model_changes = {
        let source = model.clone();
        let origin = model.origin();
        let session = Rc::clone(&session);
        let preedit = preedit.clone();
        let external_repaint = Rc::clone(&editor_repaint);
        let spell = spell.clone();
        let history = Rc::clone(&history);
        let cell_selection = cell_selection.clone();
        let gesture = Rc::clone(&gesture);
        let pending_format = Rc::clone(&pending_format);
        model.changes().subscribe(move |change| {
            if change.origin == origin {
                return;
            }
            // Cancel stale native composition before any session fallback.
            preedit.cancel_if_stale(&external_repaint);
            let retire = source.try_borrow_untracked().ok().is_some_and(|m| {
                !region_editing::available(&m, session.edit_state().selection.caret)
            });
            if retire {
                region_editing::finish(
                    &session,
                    &preedit,
                    &external_repaint,
                    &history,
                    &pending_format,
                    &gesture,
                    &cell_selection,
                );
            }
            session.external_change(&change.moves);
            cell_selection.set_if_changed(Selection2D::default());
            gestures::retire(&gesture);
            if last_write_unrecorded(&source) {
                // Start over at the document's own depth (`undo_limit`).
                let mut history = history.borrow_mut();
                history.invalidate_external(change.revision);
            }
            spell.invalidate();
        })
    };
    // Right-click default text rows wired to REAL ops through the
    // clone-cheap handle (not placeholder closures): the menu and the
    // ⌘C/⌘X/⌘V/⌘A key arms share the same model + history + signals.
    let paged_geom_cache: PagedGeomCache = Rc::new(RefCell::new(None));
    let caret_content_geometry = Signal::new(None);
    let document_view = Rc::new(RefCell::new(None));
    let edit_gate = crate::editor::EditGate::new();
    let preedit_cache = Rc::new(RefCell::new(
        preedit_cache_admission::PreeditCache::default(),
    ));
    let preedit_engine = Rc::new(RefCell::new(TextLayoutEngine::new()));
    let caret_width = Rc::new(Cell::new(None));
    let last_selection_local = Rc::new(Cell::new(None));
    let font_size = crate::typography::ContentFontSize::new(16.0);
    let explicit_reveal = Rc::new(Cell::new(None));
    let menu_handle = RichDocAreaHandle {
        explicit_reveal: Rc::clone(&explicit_reveal),
        document_view: Rc::clone(&document_view),
        editor_repaint: Rc::clone(&editor_repaint),
        edit_gate: Rc::clone(&edit_gate),
        caret_content_geometry: caret_content_geometry.clone(),
        caret_width: Rc::clone(&caret_width),
        last_selection_local: Rc::clone(&last_selection_local),
        preedit: preedit.clone(),
        preedit_cache: Rc::clone(&preedit_cache),
        model: model.clone(),
        version: version.clone(),
        caret: caret.clone(),
        caret_at: caret_at.clone(),
        anchor: anchor.clone(),
        selected_block: selected_block.clone(),
        history: Rc::clone(&history),
        font_size: font_size.clone(),
        pending_format: Rc::clone(&pending_format),
        object_renderer: Rc::clone(&object_renderer),
        session: Rc::clone(&session),
        gesture: Rc::clone(&gesture),
        table_occurrence: Rc::clone(&table_occurrence),
        cell_selection: cell_selection.clone(),
        active_cell: active_cell.clone(),
        active_cell_id: active_cell_id.clone(),
        index: Rc::clone(&index),
        page_layout: Rc::clone(&page_layout),
        paged_geom_cache: Rc::clone(&paged_geom_cache),
        layout_bounds: Rc::clone(&layout_bounds),
        theme_cache: Rc::clone(&theme_cache),
        presentation: Rc::clone(&presentation),
        zoom: zoom.clone(),
        embeds: Rc::clone(&embeds),
        controller: controller.clone(),
        spell: Rc::clone(&spell),
        widget_id_cell: widget_id_cell.read_only(),
        mounted: Rc::clone(&mounted),
    };
    // W5 (A6-15): the default rows drive the handle through the crate-private
    // NAMED `TextEditOps` policy object — no closures; every row also fires
    // `context_menu_activated()` with its `ActionId`.
    let context_menu: Box<dyn crate::context_menu::ContextMenuSource> = Box::new(
        crate::context_menu::DefaultTextContextMenu::new()
            .with_ops(Rc::new(menu_handle) as Rc<dyn crate::context_menu::TextEditOps>),
    );
    RichDocArea {
        ax: openapp_widget::AxDecl::default(),
        _model_changes: model_changes,
        foreign_revision: model.foreign_revision_signal(),
        context_menu_binding: crate::context_menu::ContextMenuBinding::new(
            crate::editor::caret_edit::ContextMenuChoice::Default,
        ),
        model,
        version,
        caret,
        caret_at,
        anchor,
        selected_block,
        controller,
        caret_visible: Signal::new(true),
        index,
        history,
        preedit,
        preedit_cache,
        preedit_engine,
        layout_bounds,
        caret_content_geometry,
        caret_width,
        last_selection_local,
        gesture,
        table_occurrence,
        table_insert_hover: Signal::new(None),
        theme_cache,
        #[cfg(any(test, feature = "__test-support"))]
        painted_probe: None,
        pending_format,
        find_batch: RefCell::new(None),
        addressed_find: Signal::new(None),
        prepared_find: RefCell::new(Default::default()),
        find_mode: Cell::new(DocFindMode::SourceOnce),
        spell,
        auto_list: true,
        context_menu,
        hover_reporter: None,
        document_view: Rc::clone(&document_view),
        editor_repaint: Rc::clone(&editor_repaint),
        edit_gate: Rc::clone(&edit_gate),
        sizing: openapp_widget::LayoutStyle::default(),
        font_size,
        slots: StyleSlots::default(),
        focus_effects: Default::default(),
        block_outline_style: HairlineStyle::new(),
        table_rule_style: HairlineStyle::new(),
        ink_style: openapp_widget::EditorInkStyle::new(),
        paint_parts: content::DocPaintParts {
            rule: HairlineStyle::new(),
            embed_placeholder: openapp_widget::SurfaceStyle::new(),
        },
        paged: None,
        ax_text_cache: RefCell::new(std::collections::HashMap::new()),
        ax_published_runs: RefCell::new(Vec::new()),
        ax_published_cell_runs: RefCell::new(Vec::new()),
        embeds,
        object_renderer,
        session,
        #[cfg(any(test, feature = "__test-support"))]
        editing_cell,
        cell_selection,
        active_cell,
        active_cell_id,
        cell_text_selection,
        presentation,
        zoom,
        page_layout,
        paged_geom_cache,
        workspace_surface: openapp_widget::SurfaceChrome::default(),
        page_surface: openapp_widget::SurfaceChrome::default(),
        page_radius: Cell::new(None),
        chrome_layers: Vec::new(),
        presentation_settings: PresentationSettings::default(),
        locale: None,
        widget_id_cell,
        mounted,
        explicit_reveal,
        caret_follow: Signal::new(None),
        find_reveal: Signal::new(None),
        pressed_caret: Cell::new(None),
    }
}

/// The inverse: a block caret's FLAT byte offset (same join accounting). The
/// per-block contribution flows through the model-tier SSOT
/// ([`RichDocModel::block_flat_text_len`]) so a table's full row-major cell span
/// is accounted — a paragraph after a table gets the right flat
/// offset (a table never counts as zero bytes).
fn flat_offset_of(m: &RichDocModel, at: DocCaret) -> usize {
    let mut off = 0usize;
    for b in 0..at.block {
        if b > 0 {
            off += 1;
        }
        off += m.block_flat_text_len(b);
    }
    if at.block > 0 {
        off += 1;
    }
    off + at.pos.0
}

/// Clamp an inline object's accessible description so it
/// reads as EXACTLY ONE accesskit character: accesskit `character_lengths`
/// entries are `u8`, so a description over `u8::MAX` bytes cannot be one
/// entry — trim it on a char boundary. An empty description would publish a
/// zero-length character (a silent object), so fall back to the generic
/// label. Screen-reader labels are short; the clamp is defensive.
fn ax_clamp_object_label(mut s: String) -> String {
    const MAX: usize = u8::MAX as usize;
    if s.len() > MAX {
        let mut cut = MAX;
        cut = openapp_text::grapheme::floor_char_boundary(&s, cut);
        s.truncate(cut);
    }
    if s.is_empty() {
        s.push_str(openapp_text::INLINE_OBJECT_AX_LABEL);
    }
    s
}

/// **The SHARED alt-text hook (clipboard + a11y).** The
/// accessible description a screen reader announces for an inline object AND
/// the substitute a plain-text copy writes to the system clipboard for the
/// object's `U+FFFC` char — ONE hook ([`DocObjectRenderer::describe`]) serving
/// both surfaces (a11y readout == clipboard
/// substitution, so the two never drift). Clamped to `<= u8::MAX` bytes /
/// never-empty via [`ax_clamp_object_label`] so the object always reads as
/// exactly one addressable character. With no renderer installed, the generic
/// [`INLINE_OBJECT_AX_LABEL`](openapp_text::INLINE_OBJECT_AX_LABEL).
fn object_alt_text(renderer: Option<&dyn DocObjectRenderer>, payload: &Rc<dyn Any>) -> String {
    let d = match renderer {
        Some(r) => r.describe(payload.as_ref()),
        None => openapp_text::INLINE_OBJECT_AX_LABEL.to_string(),
    };
    ax_clamp_object_label(d)
}

/// Shared, mutable slot for the inline-object renderer. Shared because the
/// right-click context-menu handle is built (in `rich_doc_area_shared`)
/// BEFORE the `.object_renderer(..)` builder runs — routing the renderer
/// through one `Rc<RefCell<..>>` both the widget and every handle clone hold
/// means a later `.object_renderer(..)` is visible to the menu's Copy/Cut
/// (which substitute object alt text) too, so the keyboard and menu paths
/// never disagree.
type ObjectRendererCell = Rc<RefCell<Option<Rc<dyn DocObjectRenderer>>>>;

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    /// Test instrument — the number of per-grapheme
    /// [`openapp_text::LaidOutParagraph::caret_rect`] queries the AX text-run
    /// geometry loop in [`RichDocArea::accessibility_text`] has issued since
    /// the last [`RichDocArea::ax_caret_rect_calls_for_test`] reset. The
    /// hotspot: without the block-version-keyed geometry cache this scaled with
    /// the whole document's grapheme count every keystroke; with it, a
    /// steady-state keystroke recomputes only the edited (and any newly-visible)
    /// block's geometry, so the count is bounded by the CHANGED region, not the
    /// document size.
    static AX_CARET_RECT_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Bump the caret-rect test counter (no-op unless the `__test-support`
/// feature — or a `cfg(test)` build — is active, so the shipping geometry loop
/// pays nothing).
#[inline(always)]
fn note_ax_caret_rect_call() {
    #[cfg(any(test, feature = "__test-support"))]
    AX_CARET_RECT_CALLS.with(|c| c.set(c.get() + 1));
}

// Compute the plain-text form of `slice` (objects → alt text) via `renderer`,
// write it to the system clipboard, and stash the rich carrier for a possible
// in-document round-trip. The copy/cut content half, shared by the handle and
// the keyboard paths.

use crate::editor::clipboard::PasteContent;

/// Build a block's a11y run `text` + `character_lengths`
/// substituting each inline object's `U+FFFC` grapheme with its accessible
/// description. Walks the MODEL grapheme `boundaries`, emitting the
/// description (already `<= u8::MAX` bytes via [`ax_clamp_object_label`]) for
/// an object boundary and the grapheme's own bytes otherwise. The result has
/// EXACTLY ONE `character_lengths` entry per model grapheme — the same count
/// as `boundaries` and the geometry legs — so the object stays one
/// addressable character and every byte↔character mapping agrees.
fn build_ax_text_with_objects(
    text: &str,
    boundaries: &[usize],
    object_desc: &[(usize, String)],
) -> (String, Vec<u8>) {
    let mut ax = String::with_capacity(text.len());
    let mut lens: Vec<u8> = Vec::with_capacity(boundaries.len());
    for (i, &b) in boundaries.iter().enumerate() {
        let end = boundaries.get(i + 1).copied().unwrap_or(text.len());
        match object_desc.iter().find(|(pos, _)| *pos == b) {
            Some((_, desc)) => {
                ax.push_str(desc);
                lens.push(desc.len() as u8);
            }
            None => {
                ax.push_str(&text[b..end]);
                lens.push((end - b) as u8);
            }
        }
    }
    (ax, lens)
}

/// A style patch armed at a COLLAPSED caret, applied to the NEXT insertion
/// (including the valued run ops). It carries normalized relative or absolute
/// flags (⌘B/I/U/⌘⇧X plus super/subscript) AND optional VALUE assignments for
/// the valued run attributes (color / highlight / link / family / run size).
///
/// Each valued field distinguishes THREE states: `None` = "not pending" (leave
/// the inserted text's inherited value alone); `Some(inner)` = "pend setting
/// the attribute to `inner`", where the inner `Option` is the attribute's own
/// clear-vs-set — `Some(None)` pends CLEARING it (overriding boundary
/// inheritance), `Some(Some(x))` pends setting it to `x`. A second set at the
/// same caret REPLACES the pending value; re-anchoring the caret drops the
/// whole stale patch.
///
/// Flags retain the existing canonical RunEdit commands: relative Toggle or
/// absolute Flag. An absolute Off survives insertion into a later linked run.
#[derive(Clone, Default, PartialEq)]
struct PendingStyle {
    /// Normalized flag requests, in arm order (last script request wins).
    flags: Vec<openapp_text::RunEdit>,
    /// Pend the foreground color (`Some(None)` clears it).
    color: Option<Option<Color>>,
    /// Pend the highlight wash (`Some(None)` clears it).
    highlight: Option<Option<Color>>,
    /// Pend the link target (`Some(None)` clears it).
    link: Option<Option<String>>,
    /// Pend the font-family override (`Some(None)` inherits the base family).
    font_family: Option<Option<String>>,
    /// Pend the run font-size override (`Some(None)` inherits the base size).
    run_font_size: Option<Option<f32>>,
}

impl PendingStyle {
    /// One native command order for insertion, inspector and review preview.
    fn ordered_edits(&self) -> Vec<openapp_text::RunEdit> {
        use openapp_text::RunEdit;
        let mut edits = Vec::with_capacity(self.flags.len() + 5);
        if let Some(link) = &self.link {
            edits.push(RunEdit::Link(link.clone()));
        }
        edits.extend(self.flags.iter().cloned());
        edits.extend(
            [
                self.color.map(RunEdit::Color),
                self.highlight.map(RunEdit::Highlight),
                self.font_family.clone().map(RunEdit::FontFamily),
                self.run_font_size.map(RunEdit::FontSize),
            ]
            .into_iter()
            .flatten(),
        );
        edits
    }
    /// No flip and no valued assignment armed — the slot must hold `None`
    /// rather than an empty patch (so `take_pending` / read-backs treat "armed
    /// nothing" identically to "never armed").
    fn is_empty(&self) -> bool {
        self.flags.is_empty()
            && self.color.is_none()
            && self.highlight.is_none()
            && self.link.is_none()
            && self.font_family.is_none()
            && self.run_font_size.is_none()
    }
}

/// Alias for the shared pending-style slot — spelled OUT on the two
/// struct fields (a source scan classifies those) and aliased here
/// so a function PARAMETER does not read as a field to the
/// scan.
type PendingSlot = Rc<RefCell<Option<(openapp_text::DocAddress, PendingStyle)>>>;

/// Fetch the patch anchored at `anchor`, or a fresh one — dropping any stale
/// patch anchored elsewhere. Shared by [`toggle_pending`] and
/// [`set_pending_value`] so re-anchoring behaves identically for flips and
/// valued assignments.
fn take_patch_at(
    slot: &mut Option<(openapp_text::DocAddress, PendingStyle)>,
    anchor: openapp_text::DocAddress,
) -> PendingStyle {
    match slot.take() {
        Some((a, p)) if a == anchor => p,
        _ => PendingStyle::default(),
    }
}

/// Arm/disarm one pending format flip at `anchor` (re-anchoring drops
/// a stale set first; toggling a format already pending removes it —
/// pressing ⌘B twice on a collapsed caret is a no-op, the document
/// convention).
fn toggle_pending(slot: &PendingSlot, anchor: openapp_text::DocAddress, fmt: RunFormat) {
    let mut s = slot.borrow_mut();
    let mut patch = take_patch_at(&mut s, anchor);
    use openapp_text::RunEdit;
    // The request reads its own flag axis (api-h2 lane E2): a pending
    // absolute flag flips, a pending toggle toggled again cancels.
    if let Some(i) = patch
        .flags
        .iter()
        .position(|edit| edit.flag().is_some_and(|(f, _)| f == fmt))
    {
        match patch.flags[i].flag() {
            Some((format, Some(on))) => patch.flags[i] = RunEdit::absolute_flag(format, !on),
            Some((_, None)) | None => {
                patch.flags.remove(i);
            }
        }
    } else {
        patch.flags.push(RunEdit::Toggle(fmt));
    }
    *s = (!patch.is_empty()).then_some((anchor, patch));
}

/// Arm (or REPLACE) a pending VALUED assignment at `anchor` — a second set at
/// the same caret overwrites the pending value; re-anchoring drops the stale
/// patch (mirroring [`toggle_pending`]). `assign` mutates the field's slot on
/// the patch (e.g. `|p| p.color = Some(color)`).
fn set_pending_value(
    slot: &PendingSlot,
    anchor: openapp_text::DocAddress,
    assign: impl FnOnce(&mut PendingStyle),
) {
    let mut s = slot.borrow_mut();
    let mut patch = take_patch_at(&mut s, anchor);
    assign(&mut patch);
    *s = (!patch.is_empty()).then_some((anchor, patch));
}

/// One live resize-handle drag (see `RichDocArea::gesture`).
#[derive(Clone, Copy)]
struct ResizeDrag {
    /// The embed block being resized.
    block: usize,
    /// The corner whose handle was grabbed: its signs turn the
    /// pointer deltas into growth, and a LEFT corner also moves the box's
    /// `x_offset` so the right edge stays.
    corner: EmbedCorner,
    /// Pointer at the handle grab (window space).
    start: Point<Committed>,
    /// The display box at the grab, in TEXT units (the window box ÷ zoom).
    start_size: Size,
    /// The box's effective left offset at the grab (text units) — the
    /// stored `x_offset` after [`embed_box`]'s band clamp.
    start_x_offset: f32,
    /// The wrap width the row laid out at (text units — the continuous
    /// wrap, or the paged column band) — handed verbatim to
    /// [`DocEmbedRenderer::resize`] so the clamp sees the SAME band the
    /// row measured against.
    wrap: f32,
    /// The view zoom at the grab (`1.0` in continuous mode): window deltas
    /// divide by it into text units.
    zoom: f32,
}

/// **The ONE geometry of an embed's display box.** The box in
/// WINDOW space plus the frame a resize drag works in. Read by the resize
/// handles (paint, hover, press, cursor), the embed hook's bounds and the
/// embed's own cursor, in BOTH view modes — so a handle sits on the box that
/// was painted and the clamp sees the band the row laid out in.
#[derive(Clone, Copy, Debug)]
struct EmbedFrame {
    /// The display box, window space (post-zoom).
    rect: Rect<Committed>,
    /// The window x of the block's own origin (offset 0).
    origin_x: f32,
    /// The wrap the row laid out at, TEXT units.
    wrap: f32,
    /// The view zoom (`1.0` in continuous mode).
    zoom: f32,
}

/// The four corner handle squares of a selected embed, window space,
/// in [`EmbedCorner::all`] order.
type CornerHandles = [(EmbedCorner, Rect<Committed>); 4];

/// **One table structure op**, the argument of the ONE body
/// (`RichDocAreaHandle::apply_table_op`) every door and the border drags share.
#[derive(Clone, Copy, Debug)]
enum TableOp<'a> {
    InsertRow(u32),
    InsertCol(u32),
    DeleteRow(u32),
    DeleteCol(u32),
    /// `(col, width weight)`.
    ResizeCol(u32, f32),
    /// `(row, min height)`.
    ResizeRow(u32, f32),
    /// Original leading-header count; changes no canonical cell address.
    HeaderRows(u32),
    /// Original row page/column policy; no canonical cell address changes.
    RowCanSplit(u32, bool),
    /// Original sparse span edits preserve hidden stories and axis identities.
    MergeCells(openapp_model::CellRect),
    UnmergeCell(CellAddr),
    /// Explicit pixel column widths + the table's left offset (the outer
    /// border drags only).
    ColumnsPx(&'a [f32], f32),
}

impl TableOp<'_> {
    /// The four ops that remap cell ADDRESSES: a real change through one
    /// invalidates the spell overlay, since cells shifted (a resize remaps
    /// none).
    fn is_structural(self) -> bool {
        matches!(
            self,
            TableOp::InsertRow(_)
                | TableOp::InsertCol(_)
                | TableOp::DeleteRow(_)
                | TableOp::DeleteCol(_)
        )
    }
}

/// **THE ONE column geometry of a laid-out table** (the
/// `TableView::column_band` precedent). Every reader of a table's
/// horizontal geometry — the extent, the cell hit-test, the border-edge
/// classification, the column rules, the insert "+", the drag's delta — goes
/// through it, so a mirrored grid (a right-to-left window: the logical column 0
/// at the trailing, RIGHT edge — `layout_table`) reads the same way everywhere.
/// Positions are entry-local TEXT space (`cell.x`, physical left-to-right).
#[derive(Clone, Copy)]
struct TableColumns<'a> {
    cells: &'a [openapp_text::TableCellLayout],
    rtl: bool,
}

impl<'a> TableColumns<'a> {
    /// The columns of a laid-out table (row 0 carries the column tiling),
    /// or `None` for an empty grid.
    fn new(
        rows: &'a [openapp_text::TableRowLayout],
        direction: openapp_geo::LayoutDirection,
    ) -> Option<Self> {
        let cells = rows.first()?.cells.as_slice();
        (!cells.is_empty()).then_some(Self {
            cells,
            rtl: direction == openapp_geo::LayoutDirection::Rtl,
        })
    }

    /// The physical `(left, right)` band of logical column `c`.
    fn band(&self, c: usize) -> (f32, f32) {
        let cell = &self.cells[c];
        (cell.x, cell.x + cell.width)
    }

    /// The grid's physical `(left, right)` extent.
    fn extent(&self) -> (f32, f32) {
        self.cells
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), c| {
                (l.min(c.x), r.max(c.x + c.width))
            })
    }

    /// The physical x of logical boundary `k` (`0..=cols`): `0` is the LEADING
    /// outer edge, `k` the trailing edge of column `k − 1`, `cols` the TRAILING
    /// outer edge.
    fn boundary(&self, k: usize) -> f32 {
        let (l, r) = if k == 0 {
            self.band(0)
        } else {
            self.band((k - 1).min(self.cells.len() - 1))
        };
        match (k == 0, self.rtl) {
            (true, false) | (false, true) => l,
            (true, true) | (false, false) => r,
        }
    }

    /// The logical column whose band holds physical `x`; a point beyond the
    /// TRAILING outer edge clamps to the last column; a point in the slack
    /// beyond the LEADING outer edge is no cell (`None`).
    fn col_at(&self, x: f32) -> Option<usize> {
        let lead = self.boundary(0);
        if (!self.rtl && x < lead) || (self.rtl && x > lead) {
            return None;
        }
        (0..self.cells.len())
            .find(|&c| {
                let (l, r) = self.band(c);
                x >= l && x < r
            })
            .or(Some(self.cells.len() - 1))
    }

    /// A physical pointer delta read in LOGICAL direction (toward the trailing
    /// side is positive) — the one place the border drag mirrors.
    fn logical_dx(&self, dx: f32) -> f32 {
        if self.rtl {
            -dx
        } else {
            dx
        }
    }

    /// Whether the grid is mirrored (a right-to-left window).
    fn is_rtl(&self) -> bool {
        self.rtl
    }
}

/// Read the engine-owned border-charged row bands without rebuilding prefixes.
#[derive(Clone, Copy)]
struct TableRows<'a> {
    rows: &'a [openapp_text::TableRowLayout],
    /// The grid-line width the rows were laid out with ([`BlockLayout::table_rule`]).
    rule: f32,
}
impl<'a> TableRows<'a> {
    fn new(rows: &'a [openapp_text::TableRowLayout], rule: f32) -> Self {
        Self { rows, rule }
    }
    fn row_top(&self, row: usize) -> Option<f32> {
        self.rows.get(row).map(|r| r.top)
    }
    fn grid_bottom(&self) -> f32 {
        openapp_text::doc_page_layout::table_grid_bottom(self.rows, self.rule)
    }
    /// Border bands choose the following row; the lower edge retains slop.
    fn row_at(&self, y: f32, slop: f32) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| y < r.top + r.height)
            .or_else(|| {
                (!self.rows.is_empty() && y <= self.grid_bottom() + slop)
                    .then(|| self.rows.len() - 1)
            })
    }
}

/// One live table border-resize drag (see `RichDocArea::gesture`).
///
/// Armed by a left press within [`EDGE_SLOP`] of a [`DocTableEdge`] (the SAME
/// classification the E2 hover reporter publishes), instead of placing a caret
/// or entering a cell edit. Each `MouseMove` drives the FT-9-ungated
/// [`RichDocAreaHandle::resize_table_col`] / [`RichDocAreaHandle::resize_table_row`] body (unrecorded) —
/// col: neighbor-scaling weight transfer, row: min-height set — and the FIRST
/// version-changing step records the ONE pre-drag `Structural` snapshot
/// (the shared lazy gesture undo bracket), so
/// a whole drag undoes in one step and a no-change drag records nothing.
struct TableEdgeDrag {
    /// The table block whose border is being dragged.
    block: usize,
    /// Which boundary was grabbed — `Col { k }` is column `k`'s RIGHT edge
    /// (the `resize_table_col` address), `Row { k }` is row `k`'s BOTTOM
    /// edge (the `resize_table_row` address).
    edge: DocTableEdge,
    /// Immutable grab/scroll/zoom frame; table reflow cannot move its origin.
    frame: editing::TableEdgeFrame,
    /// INTERIOR Col: the grabbed column's WEIGHT at the grab. Row (interior
    /// or bottom-outer) / [`DocTableEdge::RowOuterTop`]: the row's painted
    /// height at the grab (the min-height target's base). Unused by the OUTER
    /// column arms (they drive absolute px through [`Self::base_cols_px`]).
    base: f32,
    /// INTERIOR Col: layout-px → weight scale (`Σweights / Σpainted`), stable
    /// across the drag because neighbor scaling preserves the weight sum. Row:
    /// `1.0` (min-height is already in layout px). Unused by the OUTER column
    /// arms.
    px_to_weight: f32,
    /// the OUTER column arms ([`DocTableEdge::Col`] on the LAST column =
    /// right-outer, and [`DocTableEdge::ColOuterLeading`]): the table's painted
    /// per-column widths (px) at the grab, so each step recomputes the whole
    /// vector from the fixed base (only the edge column changes). Empty for the
    /// interior/row arms.
    base_cols_px: Vec<f32>,
    /// the OUTER column arms: the table's `x_offset` at the grab (the
    /// left-outer arm moves it; the right-outer arm keeps it).
    base_x_offset: f32,
    /// the OUTER column arms: the document wrap (content measure) the
    /// table laid out against, so the right-outer arm clamps the table's growth
    /// to the measure (never overflow / never trigger the layout's
    /// proportional down-scale). `0.0` for the interior/row arms.
    wrap: f32,
}

/// The embed's display box in window space: with a model
/// display size (`Some`) the box honours it — `width = display.width`
/// clamped to `wrap`, `height = row_height`, and the left edge is
/// `block_origin.x + x_offset` clamped so the box stays inside the wrap
/// band. `None` yields the full-wrap row (byte-identical to pre-R5), so
/// paint / hit-test / outline / handle all agree through this SSOT.
fn embed_box<S>(
    block_origin: Point<S>,
    wrap: f32,
    display: Option<Size>,
    x_offset: f32,
    row_height: f32,
) -> Rect<S> {
    match display {
        Some(size) => {
            let width = size.width.min(wrap).max(1.0);
            // Keep the box inside [content-left, content-left + wrap].
            let max_off = (wrap - width).max(0.0);
            let off = x_offset.clamp(0.0, max_off);
            Rect {
                origin: Point::new(block_origin.x + off, block_origin.y),
                size: Size {
                    width,
                    height: row_height,
                },
            }
        }
        None => Rect {
            origin: block_origin,
            size: Size {
                width: wrap,
                height: row_height,
            },
        },
    }
}

/// **The presentation mode.** The document renders either as a
/// single continuous scroll (default) or
/// as PAGED pages (the word-processor page view). An internal enum
/// (not two bools): the `page_gap` / `inset` ride along in BOTH variants so a
/// builder that sets them before flipping to paged (or vice versa) never loses
/// them.
///
/// The view-scale factor does not live here — it is a reactive
/// [`Signal<f32>`](openapp_signals::Signal) on the widget (and its handle), so
/// a live `handle.set_page_zoom` re-zooms the painted view through the paint's
/// zoom subscription with no re-shape and no re-carve. The applied factor is
/// resolved by [`DocQueryCore::view_zoom`] (`is_paged ? zoom.peek() : 1.0`),
/// so a zoom set while continuous stays pending until the view is paged.
#[derive(Clone, Copy, PartialEq)]
enum Presentation {
    /// Continuous scroll. Carries the pending page gap / inset so a later
    /// `.paged(true)` keeps a `.page_gap(..)` / `.page_inset(..)` set
    /// beforehand.
    Continuous { page_gap: f32, inset: f32 },
    /// Paged stack: pages `page_height` tall / `page_width` wide,
    /// separated by `page_gap`, centered when the viewport is wider than a
    /// page (else left-aligned at the leading `inset`) — all scaled by the
    /// reactive zoom factor (the view-scale chip: scene chrome scales WITH the
    /// factor).
    Paged { page_gap: f32, inset: f32 },
}

impl Presentation {
    fn is_paged(self) -> bool {
        matches!(self, Presentation::Paged { .. })
    }

    /// The pending / active inter-page gap (finite, `>= 0`).
    fn page_gap(self) -> f32 {
        match self {
            Presentation::Continuous { page_gap, .. } | Presentation::Paged { page_gap, .. } => {
                page_gap
            }
        }
    }

    /// The pending / active PAGED leading inset (finite, `>= 0`,
    /// PRE-zoom scene units — the paged geometry scales it with the view).
    fn page_inset(self) -> f32 {
        match self {
            Presentation::Continuous { inset, .. } | Presentation::Paged { inset, .. } => inset,
        }
    }

    /// This mode with `page_gap` replaced (sanitized by the caller).
    fn with_page_gap(self, page_gap: f32) -> Self {
        match self {
            Presentation::Continuous { inset, .. } => Presentation::Continuous { page_gap, inset },
            Presentation::Paged { inset, .. } => Presentation::Paged { page_gap, inset },
        }
    }

    /// This mode with `inset` replaced (sanitized by the caller).
    fn with_page_inset(self, inset: f32) -> Self {
        match self {
            Presentation::Continuous { page_gap, .. } => {
                Presentation::Continuous { page_gap, inset }
            }
            Presentation::Paged { page_gap, .. } => Presentation::Paged { page_gap, inset },
        }
    }
}

/// **Zoom chip.** `setup` with every LINEAR length scaled by `z`
/// (`column_count` is a count, unchanged). The scaled copy drives the paged
/// VIEW paper and authored configuration only. Actual prepared body/column
/// rectangles scale once from native page assignments; authored margin
/// recomputation cannot replace header/footer reserves. It is NEVER fed to
/// text shaping or [`DocPageLayout::paginate`] (both stay in true 72pt —
/// pagination is zoom-invariant by construction).
fn scale_page_setup(mut s: PageSetup, z: f32) -> PageSetup {
    if z == 1.0 {
        return s;
    }
    s.page_width *= z;
    s.page_height *= z;
    s.margin_top *= z;
    s.margin_right *= z;
    s.margin_bottom *= z;
    s.margin_left *= z;
    s.column_gap *= z;
    if let openapp_text::PageColumns::Explicit(columns) = &s.columns {
        s.columns = openapp_text::PageColumns::Explicit(
            columns
                .iter()
                .map(|c| openapp_text::PageColumn::new(c.width * z, c.gap_after * z))
                .collect(),
        );
    }
    s
}

/// **One placed block fragment in [`PagedGeometry`].** A block's
/// slice on one page/column, with its column-local top resolved (the
/// gap-charged accounting the engine's private `column_walk` owns, replayed
/// here per fragment because a paragraph that splits across a COLUMN boundary
/// on the SAME page places two fragments of one block in different columns,
/// which the block-keyed [`PageAssignment::y_offset_for_block`] cannot
/// disambiguate).
#[derive(Clone)]
struct PagedSlice {
    /// Absolute entry index of the block in the [`DocLayoutIndex`].
    block_index: usize,
    /// Immutable native shape and exact source/frame receipt, prepared once.
    prepared: Option<Rc<BlockLayout>>,
    source_start: usize,
    column_rect: Rect<Local>,
    native_setup: PageSetup,
    /// Page this fragment sits on.
    page: usize,
    /// 0-based column within the page.
    column: u32,
    /// Top of the fragment from its column's content top (gap-charged,
    /// POST-zoom — scaled like every [`PagedGeometry`] length).
    col_top: f32,
    /// Height the fragment consumes (POST-zoom).
    height: f32,
    /// First visual line of the block placed in this fragment.
    first_line: usize,
    /// Number of visual lines in this fragment (`0` == atomic / weightless).
    line_count: usize,
    /// Half-open original table row range; paragraph line fields stay separate.
    table_rows: Option<std::ops::Range<usize>>,
    repeated_table_rows: Option<std::ops::Range<usize>>,
    /// Native unscaled row/cell/line receipts; column top/height above are
    /// already zoomed, so only these source lengths cross zoom at projection.
    table_pieces: Option<Vec<openapp_text::doc_page_layout::TableRowPiece>>,
}

/// **The PAGED presentation's per-frame geometry.** The resolved
/// window placement of every page + every placed block fragment,
/// computed once (from the widget's cached [`DocPageLayout`] + the model's
/// [`PageSetup`]) and OWNED by value so the paged arm of [`DocViewTransform`]
/// can outlive the index / page-layout borrows it was built from. The
/// block-keyed seam queries anchor a block at its PRIMARY (first) fragment
/// only; deep per-fragment addressing (IME / AX / cross-page selection) is
/// not part of this geometry.
#[derive(Clone)]
struct PagedGeometry<S = Committed> {
    prepared_generation: u64,
    /// The widget's window rect (its `origin` anchors the pages).
    bounds: Rect<S>,
    /// Settled vertical scroll (content-space px scrolled off the top —
    /// POST-zoom, the space the [`ScrollController`] slides).
    scroll_y: f32,
    /// Physical paper offset; the viewport explicitly owns a left-to-right canvas.
    scroll_x: f32,
    /// **Zoom chip.** The paged view-scale factor this geometry was resolved
    /// under (`1.0` = true size). Every stored length in this struct is
    /// already scaled by it; the factor itself is carried for the TEXT-space
    /// boundary — glyph painting, paragraph hit-tests, and caret-line deltas
    /// cross between text space and view space through exactly this value.
    zoom: f32,
    /// One resolved page per carved page, in document order.
    pages: Vec<PagedPage>,
    /// `BlockId` → its primary fragment (the block-keyed seam anchor).
    primary: std::collections::HashMap<BlockId, PagedSlice>,
    /// Scroll-free page metrics shared by query, paint, navigation and extent.
    stack: query::PagedStack,
}

/// **One resolved page in [`PagedGeometry`].**
#[derive(Clone)]
struct PagedPage {
    /// The page's top in CONTENT (scroll-axis) space (`PAD + p·(page_height +
    /// page_gap)`).
    card_content_top: f32,
    setup: PageSetup,
    /// The page's window-space LEFT edge (centered / left-padded).
    card_left: f32,
    /// The fragments placed on this page, column-major, tops resolved.
    slices: Vec<PagedSlice>,
    /// Actual prepared per-page body/columns, scaled once with this geometry.
    body_rect: Rect<Local>,
    #[cfg_attr(not(test), allow(dead_code))]
    columns: Vec<Rect<Local>>,
    // The active provisional region protects this fixed body destination.
    provisional_region: bool,
}

/// **The doc↔view coordinate seam.** The ONE place the linear
/// document↔window transform lives: `doc_y = window_y − bounds.origin.y −
/// PAD + scroll_y` and its inverse `window_y = bounds.origin.y + PAD +
/// entry.y − scroll_y`. Every hit-test, paint-origin, damage-band,
/// scroll-target, culling, and a11y-geometry site in [`RichDocArea`] routes
/// through this instead of re-deriving the arithmetic inline.
///
/// It maps between the three coordinate spaces the widget works in:
///   * **WINDOW-absolute** — includes `bounds.origin`; the space raw
///     [`UiEvent`] points and painter output live in (hit-testing, the
///     embed / inline-object / resize-handle geometry).
///   * **WIDGET-local** — relative to the widget's top-left (window −
///     `bounds.origin`); the space the paint walk, damage bands, caret
///     cache, table-cell rects, and a11y run bounds are expressed in.
///   * **CONTENT** — the scroll-INdependent stacked-layout space (0 = top of
///     the document), the axis `scroll_y` slides along and the space
///     scroll-to-caret / scroll-match target computations clamp in.
///
/// Every position that crosses a block boundary is keyed by BLOCK (or takes
/// the block's own [`BlockLayout`] entry / returns a per-block origin):
/// nothing here assumes block-y is a single monotonic linear axis, so a PAGED
/// (piecewise) map — pages have inter-page margins that break
/// the uniform axis — sits behind these exact signatures without touching a single
/// call site. The [`DocViewTransform::Continuous`] arm is the linear
/// realization; the [`DocViewTransform::Paged`] arm
/// resolves a point's page / column / fragment first.
enum DocViewTransform<S = Committed> {
    /// Continuous scroll: `bounds` + settled `scroll_y`, the linear axis.
    Continuous {
        /// The widget's window rect (its `origin` is the window anchor).
        bounds: Rect<S>,
        /// Settled vertical scroll offset (content-space px scrolled off top).
        scroll_y: f32,
    },
    /// Paged stack: the resolved per-frame [`PagedGeometry`], shared out
    /// of the frame-keyed cache (`Rc` — it owns per-block maps, so the
    /// variant stays small AND every `view_tx` within an unchanged frame
    /// hands out the SAME resolved geometry instead of rebuilding it; see
    /// [`DocQueryCore::build_paged_geometry`]).
    Paged(PagedView<S>),
}

/// Validity fingerprint for the shared [`PagedGeometry`] cache — every input
/// [`DocQueryCore::build_paged_geometry`] reads, so an equal key means a
/// byte-identical rebuild (the [`DocLayoutIndex`] early-out argument, one
/// tier up): the viewport (`bounds`, `scroll_y`), the view scale, the
/// document state (`doc_version` covers content, structure AND `page_setup`;
/// `layout_width` covers the wrap-generation the shapes/pages were carved
/// under; `block_gap` the stacking), and the paged chrome (`page_gap`,
/// `inset`). Float equality is exact-match on purpose — any drift rebuilds.
#[derive(Clone, PartialEq)]
struct PagedGeomKey {
    /// Typography can reflow pages without a model edit.
    base_style: TextStyle,
    bounds: Rect<Committed>,
    scroll_y: f32,
    scroll_x: f32,
    zoom: f32,
    doc_version: u64,
    layout_width: f32,
    block_gap: f32,
    page_gap: f32,
    inset: f32,
    font_generation: u64,
    object_layout: Option<(usize, std::any::TypeId, u64)>,
    embed_layout: Option<(usize, std::any::TypeId, u64)>,
    prepared_generation: u64,
    region_projection: Option<region_geometry::CurrentRegionGeometryInput>,
}

/// The shared paged-geometry cache slot (shared by widget + handle).
type PagedGeomCache = Rc<RefCell<Option<(PagedGeomKey, Rc<PagedGeometry>)>>>;

/// **A test-only snapshot of the `DocViewTransform` seam's
/// outputs for one block**, paired with the raw index geometry + view
/// parameters they were derived from. Returned by
/// [`RichDocArea::view_transform_probe_for_test`] so the parity pins can
/// assert the (private) seam equals the legacy linear formula. Not part of
/// the shipping surface — a `_for_test` accessor's return type, like the
/// sibling `*_for_test` methods.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Clone, Copy, Debug)]
pub struct ViewTransformProbe {
    /// Window-absolute text-origin of the block (`entry_window_origin`).
    pub window_origin: Point<Committed>,
    /// Widget-local text-origin of the block (`entry_local_origin`).
    pub local_origin: Point<Local>,
    /// Scroll-independent content-space top of the block's row.
    pub content_top: f32,
    /// Scroll-independent content-space bottom of the block's row.
    pub content_bottom: f32,
    /// The block's content-space top (`BlockLayout::y`).
    pub entry_y: f32,
    /// The block's row height (`BlockLayout::height`).
    pub entry_height: f32,
    /// The block's text indent (`BlockLayout::indent`).
    pub entry_indent: f32,
    /// The settled vertical scroll offset the probe was taken at.
    pub scroll_y: f32,
    /// The widget's window rect the probe was taken at.
    pub bounds: Rect<Committed>,
}

/// **A test-only snapshot of one PAGED block fragment's placement.**
/// Returned by [`RichDocArea::paged_block_fragments_for_test`] so the paged
/// witnesses can assert per-fragment geometry (page, column, the continuation
/// line-alignment invariant) without scraping the paint op-stream. Not part of
/// the shipping surface — a `_for_test` accessor's return type.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Clone, Copy, Debug)]
pub struct PagedFragmentProbe {
    /// The page index this fragment sits on.
    pub page: usize,
    /// The 0-based column within the page.
    pub column: u32,
    /// First visual line of the block placed in this fragment.
    pub first_line: usize,
    /// Number of visual lines in this fragment (`0` == atomic / weightless).
    pub line_count: usize,
    /// The window-space paint origin (line-0 anchor) the paged walk draws the
    /// block's paragraph at for THIS fragment — shifted up by
    /// [`Self::first_line_top`] so the fragment's first line lands at
    /// [`Self::clip_top_window`].
    pub paint_origin: Point<Committed>,
    /// The window-space TOP of this fragment's clip band (the fragment's first
    /// painted line sits exactly here).
    pub clip_top_window: f32,
    /// The fragment's clip-band height.
    pub clip_height: f32,
    /// The paragraph-local top of `first_line` (`0.0` for an atomic block) —
    /// the shift the continuation alignment applies:
    /// `paint_origin.y + first_line_top == clip_top_window`.
    pub first_line_top: f32,
}

// ─────────────────────────────────────────────────────────────────────────
// E2 enabler — the app-facing context-menu + hover seams (model vocabulary)
// ─────────────────────────────────────────────────────────────────────────

/// **What was under the pointer when the user right-clicked a document**
/// the [`crate::MenuTarget::Document`] arm of the one
/// context-menu door's [`crate::MenuRequest`], handed to a
/// `RichDocArea::context_menu` policy.
///
/// Every field speaks MODEL terms (block index + stable [`BlockId`] +
/// [`DocBlockKind`], [`CellAddr`] inside a table, [`ObjectId`] on an inline
/// object, [`DocCaret`]) so an app's menu policy — and the paged view —
/// consume it unchanged. The press point (window space) is the request's
/// `position`.
///
/// `#[non_exhaustive]` — a later release may add fields (e.g. the clicked
/// fragment's page) without breaking app code.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DocMenuTarget {
    /// The document caret the click resolves to. Always addresses a
    /// PARAGRAPH (the [`RichDocModel::clamp`] convention): a click on an
    /// atomic block (rule / embed / table / break) resolves to the nearest
    /// paragraph — read [`Self::block_index`] / [`Self::block_kind`] for the
    /// block that was ACTUALLY hit.
    pub caret: DocCaret,
    /// Index of the hit block in the model's block list at the time of the
    /// click.
    pub block_index: usize,
    /// The hit block's stable identity (survives sibling edits — the
    /// [`RichDocAreaHandle::block_rects`] key, and the address the table
    /// structure ops ([`RichDocAreaHandle::insert_table_row`] et al.) take).
    pub block_id: BlockId,
    /// The hit block's kind discriminant.
    pub block_kind: DocBlockKind,
    /// The table cell under the click, when [`Self::block_kind`] is
    /// [`DocBlockKind::Table`] — `None` otherwise.
    pub cell: Option<CellAddr>,
    /// The inline object under the click (the pointer landed inside its
    /// reserved placeholder rect) — `None` when the click hit plain text.
    pub object: Option<ObjectId>,
    /// `true` iff the click landed inside the live selection: within the
    /// document text selection's span, or on the selected atomic block.
    pub in_selection: bool,
}

/// A table GRID BOUNDARY the pointer is near — the hover seam's
/// "resize affordance here" classification (see [`DocHoverTarget::table_edge`]).
///
/// Boundary indexing: `Col { index: k }` is the TRAILING edge of column `k` —
/// its right edge in a left-to-right window, its LEFT edge under Rtl, where the
/// grid mirrors — so dragging an INTERIOR one resizes column `k` (the
/// [`RichDocAreaHandle::resize_table_col`] address); the LAST column's trailing
/// edge is the table's TRAILING OUTER edge, which widens the table; `Row { index:
/// k }` is the BOTTOM edge of row `k` (the [`RichDocAreaHandle::resize_table_row`]
/// address; the last row's bottom edge is the BOTTOM OUTER edge, which grows
/// the table down). The two remaining outer edges — which arm nothing in the
/// column/row-boundary vocabulary — get their own names ([`Self::ColOuterLeading`]
/// / [`Self::RowOuterTop`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocTableEdge {
    /// Within slop of the BOTTOM edge of row `index`.
    Row {
        /// 0-based row whose bottom edge the pointer is near.
        index: u32,
    },
    /// Within slop of the TRAILING edge of column `index` (right in a
    /// left-to-right window, left under Rtl).
    Col {
        /// 0-based column whose trailing edge the pointer is near.
        index: u32,
    },
    /// Within slop of the table's LEADING OUTER edge (left in a
    /// left-to-right window, right under Rtl). Dragging it resizes the FIRST
    /// column and moves the table's [`x_offset`](openapp_text::DocTable::x_offset)
    /// (measured from the leading edge) so the table's TRAILING edge stays
    /// pinned while its leading edge follows the pointer. Resolves to the
    /// horizontal (`EwResize`) cursor, like an interior column boundary.
    ColOuterLeading,
    /// Within slop of the table's TOP OUTER edge. Dragging it grows the
    /// FIRST row's minimum height (inverted delta — the table's top is placed
    /// by flow and does not move, so the row grows downward). Resolves to the
    /// vertical (`NsResize`) cursor, like an interior row boundary.
    RowOuterTop,
}

/// Which vertical EDGE of the hovered block's row the pointer is near —
/// the future block drag-reorder-grip anchor (see
/// [`DocHoverTarget::block_edge`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocBlockEdge {
    /// Within slop of the block row's TOP edge.
    Top,
    /// Within slop of the block row's BOTTOM edge.
    Bottom,
}

/// **A table's built-in insert "+"** (see
/// [`DocHoverTarget::table_insert`]): one small "+" at every row boundary, in
/// the gutter on the grid's leading side, and at every column boundary, centred
/// on the grid's top outer edge. The "+" is revealed while the pointer is on it
/// (its rect IS its hit rect); pressing it inserts through the one table door
/// ([`RichDocAreaHandle::insert_table_row`] / [`RichDocAreaHandle::insert_table_col`]),
/// one undo step. It follows the GRID, which mirrors under Rtl: the row "+"
/// gutter moves to the grid's right side, and the append-column "+" sits at
/// the grid's logical end, its left edge.
///
/// The variant carries its table's stable [`BlockId`] — the id every table door
/// takes, so `insert_table_row(insert.table(), at)` needs no conversion — and
/// it carries it itself because a column "+" sits ABOVE the table, where the
/// hover target's `block_index` is the block before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocTableInsert {
    /// Insert a row AT `at` (`0..=rows`: `0` above the first row, `rows`
    /// below the last) in the table block `table`.
    Row {
        /// The table's stable block id.
        table: BlockId,
        /// The row index the new row takes.
        at: u32,
    },
    /// Insert a column AT `at` (`0..=cols`) in the table block `table`.
    Col {
        /// The table's stable block id.
        table: BlockId,
        /// The column index the new column takes.
        at: u32,
    },
}

impl DocTableInsert {
    /// The table block this "+" inserts into.
    pub fn table(self) -> BlockId {
        match self {
            DocTableInsert::Row { table, .. } | DocTableInsert::Col { table, .. } => table,
        }
    }
}

/// **Which corner of the selected embed's display box a built-in
/// resize handle sits on**, named by its PAINTED position (the editor places
/// an embed's box from the band's left in both window directions, so the
/// names never mirror). See [`DocHoverTarget::resize_corner`].
///
/// A corner drag grows the box by BOTH pointer deltas (signed by the corner)
/// and hands that request to the renderer's clamp, which alone decides
/// aspect, minimum, maximum and wrap. The horizontal anchor is the opposite
/// edge; the vertical anchor is the box's FLOW TOP — a document flow fixes
/// where a block starts, so a top-corner drag (up = grow) grows the box
/// downward from it, the macOS status quo for inline images.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EmbedCorner {
    /// The box's top-left corner.
    TopLeft,
    /// The box's top-right corner.
    TopRight,
    /// The box's bottom-left corner.
    BottomLeft,
    /// The box's bottom-right corner.
    BottomRight,
}

impl EmbedCorner {
    /// All four, in hit-test priority order (a box smaller than two handles
    /// resolves an overlap to the earlier one). A slice: its length is not
    /// API (A13).
    pub const fn all() -> &'static [EmbedCorner] {
        &Self::CORNERS
    }

    /// The four corners as a fixed array, for the crate's per-corner handle
    /// table ([`CornerHandles`]); the public door is [`all`](Self::all).
    pub(crate) const CORNERS: [EmbedCorner; 4] = [
        EmbedCorner::BottomRight,
        EmbedCorner::BottomLeft,
        EmbedCorner::TopRight,
        EmbedCorner::TopLeft,
    ];

    /// The diagonal resize cursor this corner shows: top-left / bottom-right
    /// resize along `NwseResize`, the other two along `NeswResize`.
    pub fn cursor(self) -> CursorIcon {
        match self {
            EmbedCorner::TopLeft | EmbedCorner::BottomRight => CursorIcon::NwseResize,
            EmbedCorner::TopRight | EmbedCorner::BottomLeft => CursorIcon::NeswResize,
        }
    }

    fn is_left(self) -> bool {
        matches!(self, EmbedCorner::TopLeft | EmbedCorner::BottomLeft)
    }

    fn is_top(self) -> bool {
        matches!(self, EmbedCorner::TopLeft | EmbedCorner::TopRight)
    }

    /// This corner's point on `rect`.
    fn of(self, rect: Rect<Committed>) -> Point<Committed> {
        let x = if self.is_left() {
            rect.origin.x
        } else {
            rect.origin.x + rect.size.width
        };
        let y = if self.is_top() {
            rect.origin.y
        } else {
            rect.origin.y + rect.size.height
        };
        Point::new(x, y)
    }
}

//

/// **What the pointer is over right now**, in model vocabulary — the value a
/// [`DocHoverReporter`] publishes (see [`RichDocArea::with_hover_reporter`]).
///
/// Same P3-proof construction as [`DocMenuTarget`]: block index + stable id
/// + kind, table [`CellAddr`], inline [`ObjectId`] — plus the AFFORDANCE
/// classifications the widget already computes for itself: proximity to a
/// table grid boundary ([`Self::table_edge`]), to the block row's own edges
/// ([`Self::block_edge`]), and whether the pointer sits on the selected
/// embed's corner resize handles ([`Self::resize_corner`], the exact
/// `cursor_icon` diagonal-resize regions) — plus the pointer's own position
/// ([`Self::pos`]), so an app can re-tint the exact affordance under the
/// cursor.
///
/// `#[non_exhaustive]` — a later release may add classifications (e.g. the
/// hovered fragment's page) without breaking app matches.
///
/// No `Eq` (the [`Self::pos`] float rules it out — mirroring
/// [`DocDragRequest`]); `PartialEq` compares every field including `pos`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocHoverTarget {
    /// Index of the hovered block in the model's block list.
    pub block_index: usize,
    /// The hovered block's stable identity.
    pub block_id: BlockId,
    /// The hovered block's kind discriminant.
    pub block_kind: DocBlockKind,
    /// The table cell under the pointer, when [`Self::block_kind`] is
    /// [`DocBlockKind::Table`] — `None` otherwise.
    pub cell: Option<CellAddr>,
    /// The inline object under the pointer — `None` off any object.
    pub object: Option<ObjectId>,
    /// The table grid boundary the pointer is within 4 px of
    /// (TEXT-space px — the slop scales with the paged zoom on screen).
    /// When both a row and a column boundary are in range, the NEARER one
    /// wins (a tie prefers the column — the word-processor convention:
    /// column resize is the more common affordance).
    pub table_edge: Option<DocTableEdge>,
    /// The table insert "+" the pointer is on, if any — the SAME
    /// rect the widget paints the "+" in and presses insert through, exposed
    /// instead of re-derived.
    pub table_insert: Option<DocTableInsert>,
    /// The hovered block row's own edge the pointer is within 4 px of
    /// (TEXT-space px) — where a block drag-reorder grip would anchor.
    pub block_edge: Option<DocBlockEdge>,
    /// The selected embed's corner resize handle (+ grab slop) the pointer
    /// sits on, if any — the SAME regions `cursor_icon` resolves to the
    /// corner's diagonal resize cursor, exposed instead of re-derived.
    pub resize_corner: Option<EmbedCorner>,
    /// The pointer's own position, in the widget's LOCAL space (the window
    /// pointer position MINUS the widget's window origin) — the SAME
    /// position carried by [`DocDragRequest::target`], so hover and press seams
    /// address one point identically. In CONTINUOUS presentation this is
    /// also the chrome layers' [`BlockOverlayCtx`] paint space, so an app can
    /// place its affordance chrome against it directly; in PAGED
    /// presentation it is NOT the page-local overlay space (the paged
    /// overlay paints from each page's origin — [`DocDragRequest`]
    /// exposes `page_pos` for that, which this field does not mirror).
    ///
    /// Space vs the boundary-slop fields: [`Self::table_edge`] /
    /// [`Self::block_edge`] are classified in TEXT-space px (un-zoomed
    /// document px, so the slop scales with the paged zoom on screen),
    /// whereas `pos` is POST-zoom widget-local SCREEN px. The two coincide
    /// only in CONTINUOUS presentation (zoom `1.0`); in PAGED, screen px =
    /// `zoom × text-space px` plus the page's window offset. Use `pos`
    /// to position on-screen affordance chrome (which lives in screen
    /// space) — never to re-derive a model address (the classification
    /// fields already carry the model vocabulary).
    ///
    /// Refresh cadence: `pos` refreshes on every real pointer move within a
    /// classifiable region (see the [`DocHoverReporter`] publish
    /// discipline), so it is exact after each processed `MouseMove`; only a
    /// re-injected IDENTICAL point publishes nothing.
    pub pos: Point<Local>,
}

/// **RichDocArea hover — opt-in reactive handle to "what is the pointer
/// over"** (the document tier's [`crate::HoverReporter`] sibling, in model
/// vocabulary).
///
/// Construct one, attach via [`RichDocArea::with_hover_reporter`], then read
/// [`Self::target`] from paint/derived contexts — e.g. mount an add-column
/// affordance while `target().and_then(|t| t.table_edge)` is `Some`.
///
/// # Publish discipline (deduped by construction)
///
/// The widget re-classifies on every `MouseMove` it receives and WRITES on any
/// change to the WHOLE value `(classification, pos)`: a real pointer move
/// republishes with the fresh [`DocHoverTarget::pos`] so an app tracking the
/// affordance under the cursor never reads a stale point, while re-injecting
/// the IDENTICAL point (same classification AND same `pos`) publishes nothing
/// — the exact-equality dedupe. At most one write per processed `MouseMove`.
/// Leaving the document (onto a sibling widget, onto the widget's own context
/// menu, or out of the window) reads as `None` through the node's runtime
/// `pseudo::HOVER` bit, without waiting for another widget-delivered event. So subscribers re-run once per real pointer move,
/// not per redundant re-injection of the same point.
///
/// **ALWAYS read through [`Self::target`]** — it composes the raw
/// classification with "the pointer is over the document"; the raw signal
/// deliberately isn't exposed (a stale classification survives inside it
/// while the pointer is away).
///
/// **It reads the node's OWN `HOVER`, not `HOVER_WITHIN`**.
/// A document region can be under the pointer only while the RichDocArea
/// itself is the hit leaf. `HOVER_WITHIN` reaches it only through a popup it
/// declared (its context menu), and then no region is under the pointer.
/// [`crate::HoverReporter`] reads `HOVER | HOVER_WITHIN` because a
/// container's subtree is real content. A disabled document reads not
/// hovered.
#[derive(Clone)]
pub struct DocHoverReporter {
    /// The last classification the widget published (stale while the pointer
    /// is not over the document — [`Self::target`] masks it).
    target: Signal<Option<DocHoverTarget>>,
    /// The attached document's pseudo-state source (its own, bound once per
    /// mount); the widget re-attaches it on every mount, so an app-held
    /// reporter follows a rebuilt document. Read for `pseudo::HOVER`.
    over_document: openapp_widget::Attached<openapp_widget::MountBound<openapp_widget::PseudoBits>>,
}

impl DocHoverReporter {
    /// New reporter: no target, pointer not over the document.
    pub fn new() -> Self {
        Self {
            target: Signal::new(None),
            over_document: openapp_widget::Attached::new(),
        }
    }

    /// The pointer's current classification, `None` when the pointer is not
    /// over the document (outside it, over its context menu, or over nothing
    /// classifiable). Subscribes the calling reactive context to BOTH the
    /// classification and the node's hover bit, so a derived view/affordance
    /// re-runs when either changes.
    pub fn target(&self) -> Option<DocHoverTarget> {
        let over = self
            .over_document
            .get()
            .and_then(|states| states.get())
            .is_some_and(|bits| {
                crate::pseudo_state_paint::PseudoStateRead::from_bits(bits).hovered()
            });
        if over {
            self.target.get()
        } else {
            None
        }
    }
}

impl Default for DocHoverReporter {
    fn default() -> Self {
        Self::new()
    }
}

/// A prepared pointer classification offered to app chrome before the
/// document's built-in press behavior. Cursor and hover use the same target.
/// `target.pos` is widget-local; paged chrome uses `page_pos` in page-local space.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocDragRequest {
    /// Shared model classification and widget-local pointer position.
    pub target: DocHoverTarget,
    /// Modifier keys held at press time.
    pub modifiers: Modifiers,
    /// The physical page and page-local point, or `None` in continuous
    /// presentation or outside every page. Independent of the target block's
    /// resolved fragment so page margins and blank pages retain their identity.
    pub page_pos: Option<(usize, Point<Local>)>,
}

/// **Which band a [`DocChromeLayer`] paints in.** `Underlay`
/// paints under a fragment's content and the widget's selection chrome,
/// `Overlay` above them. The band orders LAYERS against each other only (an
/// Overlay layer is above every Underlay layer); it never reorders a layer
/// against the built-in chrome (the embed corner handles, the table insert
/// "+", the border arm), which a press reaches only after every layer has
/// declined.
// Exhaustive on purpose: a new band is a compile error an app's `match`
// should see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeZ {
    /// Under the fragment's content and selection chrome.
    Underlay,
    /// Above the fragment's content and selection chrome.
    Overlay,
}

/// A chrome layer's placement. Continuous presentation constructs only
/// `Fragment`; paged presentation also constructs one `Page` per visible page.
/// Coordinates are the anchor's existing local paint frame.
#[derive(Clone, Debug, PartialEq)]
pub enum ChromeAnchor {
    /// A block fragment in the continuous column or a page.
    Fragment(BlockOverlayCtx),
    /// A complete paper page, including its margins.
    Page(PageChromeCtx),
}

/// **One piece of app chrome over the document**: its
/// geometry once, its paint, its drag, its band. Registered as a LIST through
/// [`RichDocArea::chrome_layer`] (repeatable).
///
/// - **Paint.** Page anchors precede fragment anchors in each band; layers
///   retain registration order within each anchor class. Each piece is
///   clipped to its rect and, when paged, the prepared rounded paper shape.
/// - **Press.** A left press is offered to the layers BEFORE the built-in
///   chrome (the table insert "+", the embed corner handles, the
///   border arm, the caret / selection / cell-entry story), in REVERSE paint
///   order over the same layer instances — Overlay before Underlay, fragment
///   anchors before page anchors, with registration/fragment order reversed
///   inside each class — and only to a layer whose
///   [`Self::rect`] on the anchor under the press contains it. The first
///   [`Self::begin`] that answers `true` claims the gesture: its moves and its
///   release route to that layer's [`Self::step`] / [`Self::finish`]. So the
///   press order follows the paint order, and the rect a layer is painted in
///   IS the rect it is hit by.
///
/// A layer is a NAMED type implementing this trait —
/// there is no blanket closure impl.
///
/// User-implementable: required `z`, `rect`, `paint`, `begin`; every other item has a default.
pub trait DocChromeLayer {
    /// The band this layer paints in — read ONCE, at registration.
    fn z(&self) -> ChromeZ;
    /// This layer's piece on the anchor `ctx` describes, in `ctx`'s LOCAL
    /// space (the [`BlockOverlayCtx`] paint space) — the ONE value it is
    /// painted in (the widget clips its paint to it) and hit by (a press is
    /// offered only inside it). `None`: nothing on this fragment, neither
    /// painted nor offered.
    fn rect(&self, ctx: &ChromeAnchor) -> Option<Rect<Local>>;
    /// Paint this layer's piece; `rect` is [`Self::rect`]`(ctx)`, handed over so
    /// it is never recomputed, and the painter is clipped to it.
    fn paint(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &ChromeAnchor,
        rect: Rect<Local>,
    );
    /// A left press inside `rect` on `ctx`'s anchor: `true` claims the
    /// gesture (the widget places no caret, arms no selection, enters / exits
    /// no cell edit); `false` offers it to the next layer down.
    fn begin(&self, req: &DocDragRequest, ctx: &ChromeAnchor, rect: Rect<Local>) -> bool;
    /// Opt this hit into native offset-only table dragging. The framework owns
    /// admission, source policy, pointer lifecycle and one whole-drag Undo;
    /// step/finish callbacks are not used. The default keeps ordinary chrome.
    fn table_move(&self, _req: &DocDragRequest, _ctx: &ChromeAnchor, _rect: Rect<Local>) -> bool {
        false
    }
    /// Pure cursor answer inside this layer's prepared hit rect. `None`
    /// declines to the next layer or built-in region; this never calls begin.
    fn cursor(
        &self,
        _req: &DocDragRequest,
        _ctx: &ChromeAnchor,
        _rect: Rect<Local>,
    ) -> Option<CursorIcon> {
        None
    }
    /// A pointer move while this layer's claimed gesture is live (widget-local).
    fn step(&self, pos: Point<Local>) {
        let _ = pos;
    }
    /// Retire an accepted gesture without committing its preview. Exactly one
    /// finish or cancel is delivered after begin accepts, including native
    /// replacement, lost capture, missing layout and widget teardown. The native
    /// gesture borrow is released before this callback; reentrant retirement is
    /// quiet. Rejected begins receive neither terminal callback. Implementations
    /// should clear ephemeral state here and must not commit a release action.
    fn cancel(&self) {}
    /// This layer's claimed gesture's release (widget-local).
    fn finish(&self, pos: Point<Local>) {
        let _ = pos;
    }
}

/// **One entry of the chrome list**: a registered
/// [`DocChromeLayer`] and the band it paints in ([`DocChromeLayer::z`], read
/// once at registration).
struct ChromeEntry {
    z: ChromeZ,
    layer: Rc<dyn DocChromeLayer>,
}

/// **The frame a fragment context is built for**
/// ([`RichDocArea::chrome_ctxs`]): the continuous column (the visible rows,
/// optionally damage-culled) or one page.
enum ChromeFrame<'a> {
    Continuous {
        tx: &'a DocViewTransform,
        visible: std::ops::Range<usize>,
        wrap: f32,
        viewport_h: f32,
        /// The paint's damage band `(top, bottom)` in content space; `None`
        /// for the press (every visible row).
        cull: Option<(f32, f32)>,
    },
    Paged {
        geom: &'a PagedGeometry,
        page: usize,
        /// Each block's fragments in document order (`(page, column,
        /// first_line)`) — [`paged_fragment_ordinals`].
        frags: &'a std::collections::HashMap<usize, Vec<(usize, u32, usize)>>,
    },
}

/// Each block's paged fragments in document order (page ascending, then the
/// column-major push order — the order `fragments_of` / `block_rects` yield),
/// so a fragment context reports its TRUE ordinal and count even when an
/// earlier fragment sits on a culled page.
fn paged_fragment_ordinals(
    geom: &PagedGeometry,
) -> std::collections::HashMap<usize, Vec<(usize, u32, usize)>> {
    let mut m: std::collections::HashMap<usize, Vec<(usize, u32, usize)>> =
        std::collections::HashMap::new();
    for page in &geom.pages {
        for s in &page.slices {
            m.entry(s.block_index)
                .or_default()
                .push((s.page, s.column, s.first_line));
        }
    }
    m
}

/// The live in-cell edit passed into the paged content walk:
/// `(cell address, in-cell caret byte offset, optional selection flat byte
/// range)`. `None` = no cell of this block is being edited (the thumbnail
/// replay). The inner `Option` is the cell's own text selection
/// ([`RichDocArea::cell_text_selection`]) resolved to a flat byte range, or
/// `None` when collapsed.
type InCellEditPaint = Option<(CellAddr, Option<(usize, usize)>)>;

/// **Per-page decoration context** supplied to [`DocChromeLayer`]
/// through [`ChromeAnchor::Page`].
///
/// **Coordinate space (precise).** Every rect is in the PAINTER'S LOCAL SPACE at
/// call time: the widget has already translated `ctx.painter` so the page's
/// TOP-LEFT corner is the local origin `(0, 0)` (the same "paint from ZERO"
/// idiom as [`crate::CustomPaint`]). Consequently:
/// - [`card_rect`](Self::card_rect) is ALWAYS `Rect { origin: (0, 0), size:
///   (page_width, page_height) }` — the whole page canvas;
/// - [`content_rect`](Self::content_rect) is the current prepared body band
///   shared by its columns. Natural header/footer reserves can move its top
///   and bottom beyond the authored margins without changing the source setup.
///
/// A hook draws relative to this local origin (a flat page fill, a header band
/// in the top margin, a top-right page numeral); the widget's translate lands it
/// at the page's on-screen position and it scrolls with the page. The page hook
/// paints the page surface (it REPLACES the default paper fill + shadow); the
/// overlay hook paints ABOVE the page's content, clipped to the page.
///
/// This is placement-agnostic on purpose (by design): the
/// widget hands the rects over and the app paints its own chrome wherever it
/// wants inside them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PageChromeCtx {
    /// 0-based index of this page among the carved pages.
    pub page_index: usize,
    /// Total carved page count (so a footer can render e.g. "3 / 12").
    pub page_count: usize,
    /// The page rectangle in LOCAL space: origin `(0, 0)`, size
    /// `(page_width, page_height)`.
    pub card_rect: Rect<Local>,
    /// The current prepared body rectangle shared by the page's columns.
    /// Header/footer reserves may move its top or bottom beyond authored
    /// margins. Chrome in the surrounding band stays outside this rectangle
    /// and inside [`Self::card_rect`].
    pub content_rect: Rect<Local>,
    /// The authored [`PageSetup`] in the same view units as these rectangles.
    /// Its paper and horizontal column geometry stay authored; use
    /// [`Self::content_rect`] for the actual prepared vertical body band.
    pub setup: PageSetup,
}

/// **The paged view's presentation settings.** The
/// presentation-settings HOME promised (see
/// [`PageSetup`]'s rustdoc): DISPLAY-only flags that ride on the WIDGET, never
/// on the model's [`PageSetup`] (which is document state serialized + undone
/// with the document). A small config struct — deliberately NOT a pile of
/// loose `bool` builders — so a future display flag (a two-page spread, a
/// page-shadow toggle, line numbers) has one obvious home.
///
/// Set the whole struct via [`RichDocArea::presentation_settings`], or flip an
/// individual flag via its convenience builder (e.g.
/// [`RichDocArea::show_page_numbers`]). All flags are PAGED-mode only — they are
/// inert in continuous presentation.
///
/// [`Default`] is display-OFF on every flag (`show_page_numbers: false`) — a
/// paged view shows no page numbers until an app opts in. Build one from
/// [`Default`] and the `with_*` setters
/// ([`Self::with_show_page_numbers`]); a new flag gets its own setter.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct PresentationSettings {
    /// Paint the DEFAULT 1-based page numeral — bottom-center of the bottom
    /// margin, in the theme's secondary ink — after each page's content +
    /// overlay layers. Default `false`. An app wanting a different placement
    /// (a top-right numeral, say) leaves this off and paints the numeral
    /// itself with a page-anchored chrome layer.
    pub show_page_numbers: bool,
}

impl PresentationSettings {
    /// These settings with the default page numeral on or off.
    pub fn with_show_page_numbers(mut self, show_page_numbers: bool) -> Self {
        self.show_page_numbers = show_page_numbers;
        self
    }
}

/// **One fragment's rectangle**, the unit
/// [`RichDocAreaHandle::block_rects`] returns. A block whole on one page yields one;
/// a paragraph split across a column / page boundary yields one per fragment,
/// in document order (page ascending, then the column-major push order).
///
/// The [`Self::rect`] lives in the SAME CONTENT coordinate space
/// [`RichDocAreaHandle::page_rect`] reports — widget-local x, content-space
/// (scroll-independent) y — so a diff-wash / thumbnail / floating-pill consumer
/// places it against the [`ScrollController`] `offset` exactly like a page rect.
/// [`Self::page`] disambiguates fragments a rect alone cannot (a block that
/// spans two pages), and feeds the thumbnail / cross-page consumers a rect
/// alone would strand.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BlockFragmentRect {
    /// The 0-based page this fragment sits on in PAGED presentation; `None` in
    /// CONTINUOUS presentation (a single scroll has no pages).
    pub page: Option<usize>,
    /// The fragment's rectangle in CONTENT coordinates (the
    /// [`RichDocAreaHandle::page_rect`] / [`ScrollController`] `offset` space:
    /// widget-local x, content-space y). Paged: the page's placement + the
    /// page-local column rect + the fragment's gap-charged column top, width the
    /// column, height the fragment. Continuous: the block's content band across
    /// the text column (x `PAD`, width the wrap width, y the block's
    /// scroll-axis band).
    pub rect: Rect<Content>,
}

impl BlockFragmentRect {
    /// A fragment on `page` (`None` in continuous presentation) at `rect`
    /// in content coordinates. The widget reports these through
    /// [`RichDocAreaHandle::block_rects`]; this spelling is for a caller that
    /// compares against one.
    pub fn new(page: Option<usize>, rect: Rect<Content>) -> Self {
        Self { page, rect }
    }
}

/// **The per-block-fragment OVERLAY context** handed to the
/// [`DocChromeLayer`]s ([`RichDocArea::chrome_layer`]), once per VISIBLE block fragment.
///
/// **Coordinate space (precise).** [`Self::rect`] is in the PAINTER'S LOCAL
/// space at call time (the same "paint from ZERO" idiom as [`crate::CustomPaint`]
/// and the A5 chrome hooks):
/// - PAGED: the widget has translated `painter` to the page's TOP-LEFT, so
///   `rect` is the page-local column band and [`Self::content_rect`] equals
///   [`PageSetup::content_rect`]. Add [`RichDocAreaHandle::page_rect`]`(page).origin`
///   to recover the matching [`BlockFragmentRect::rect`].
/// - CONTINUOUS: the widget has translated `painter` to the widget TOP-LEFT, so
///   `rect` is the widget-local band (`content_rect` mapped through the scroll
///   offset) and [`Self::content_rect`] is the widget's content column in local
///   space. Add `(0, scroll_offset_y)` to recover the content rect.
///
/// The legacy rect is the full column fragment band. Tables also expose an
/// immutable table receipt whose rect is the actual fitted grid allocation.
/// For nontable fragments, mapping rect to content space equals
/// the [`RichDocAreaHandle::block_rects`] fragment rect (the one SSOT), so a wash /
/// gutter bar / outline painted at `rect` lands exactly on the fragment and is
/// clipped to the page (paged) / viewport (continuous). The consumer decides
/// the ink.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct BlockOverlayCtx {
    /// Shared accepted table preparation in this callback coordinate space.
    /// No live layout/model query is needed or permitted while replaying it.
    pub table: Option<Rc<PreparedTableFragment>>,
    /// The block this fragment belongs to.
    pub block: BlockId,
    /// The fragment's rectangle in the painter's LOCAL space (see the type
    /// docs' coordinate-space note).
    pub rect: Rect<Local>,
    /// The 0-based page this fragment sits on in PAGED presentation; `None` in
    /// CONTINUOUS.
    pub page: Option<usize>,
    /// This fragment's 0-based ordinal among the block's fragments, in document
    /// order (a block whole on one page has `fragment_index == 0`). The true
    /// document-order ordinal even when an earlier fragment sits on a CULLED
    /// page (so the consumer can tell "the last fragment" apart).
    pub fragment_index: usize,
    /// The block's TOTAL fragment count (`1` for a block whole on one page).
    pub fragment_count: usize,
    /// The content rectangle of the page — PAGED: [`PageSetup::content_rect`],
    /// the actual prepared body band; CONTINUOUS: the widget's content column in local
    /// space (origin `(PAD, 0)`, width the wrap width, height the viewport).
    /// A hook keeps its ink inside this (e.g. a gutter bar just left of the
    /// column) so it never spills into the margin.
    pub content_rect: Rect<Local>,
}

/// Multi-block rich-document editor widget — the document tier above
/// [`RichTextArea`](crate::RichTextArea): a stack of independently-laid-out
/// blocks (styled paragraphs, bullet/numbered lists, horizontal rules,
/// app-payload embeds) with cross-block selection, undo/redo, IME, find,
/// and a full AccessKit text surface. Construct via [`rich_doc_area`] (fresh
/// document) or [`rich_doc_area_shared`] (external [`RichDocModel`] handle);
/// drive it programmatically through [`RichDocArea::handle`].
///
/// # Tab and keyboard focus
///
/// Every multi-line editor follows one Tab contract on every platform: Tab
/// indents the selected list items inside a list and otherwise inserts a tab
/// character; Shift+Tab outdents the selected list items inside a list and
/// otherwise moves keyboard focus backward; Ctrl+Tab moves focus forward out of
/// the document and Ctrl+Shift+Tab backward (Control, not Command, on macOS). A
/// read-only or disabled document leaves Tab and Shift+Tab to focus traversal.
pub struct RichDocArea {
    session: Rc<session::DocEditSession>,
    document_view: crate::editor::DocumentSlot,
    editor_repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    edit_gate: Rc<crate::editor::EditGate>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    _model_changes: openapp_signals::EventSubscription,
    foreign_revision: ReadSignal<u64>,
    /// The document (shared so callers can seed/observe it).
    model: openapp_text::SharedRichDocModel,
    /// Mirror of the model's version counter. `layout` subscribes (the
    /// widget re-lays-out on edits); the PIXEL story travels separately
    /// via the seam-#4 damage channels.
    version: ReadSignal<u64>,
    /// Read-only body caret projection; a live cell retains its body return context.
    caret: ReadSignal<Placed<DocCaret>>,
    /// The public caret read ([`RichDocAreaHandle::caret_signal`]): the
    /// stored caret's position, memoised.
    caret_at: ReadSignal<DocCaret>,
    /// Read-only body selection anchor projection.
    anchor: ReadSignal<Option<DocCaret>>,
    /// Read-only projection of the selected atomic BlockId.
    selected_block: ReadSignal<Option<usize>>,
    /// The scroll SSOT — the framework's shared
    /// [`ScrollController`].
    /// Only the y-axis is used (a document scrolls vertically; `offset.x`
    /// stays `0`). The widget commits `content_size` (from the seam's
    /// `content_extent`) and `viewport_size` (from bounds) into it at paint —
    /// both equality-guarded — and reads `offset` through a tracked `get` in
    /// paint so the reactive repaint path the old `scroll_y` subscribe
    /// provided is preserved. Owned by default; a caller can inject a SHARED
    /// controller via [`Self::scroll`] (a thumbnail sidebar / external
    /// scrollbar co-owns the same cell). NEVER reassign a controller field;
    /// the offset is written only through the controller's clamped methods and
    /// the engine's doors (see [`ScrollController::offset_signal`]).
    controller: ScrollController,
    /// Blink flag published through the registered [`openapp_widget::CaretView`];
    /// the runtime's blink timer toggles it and damages the caret sliver.
    /// Paint draws the bar only while it peeks `true`.
    caret_visible: Signal<bool>,
    /// Block layout cache — reshapes only version-bumped blocks.
    ///
    /// Held behind an [`Rc`] and shared (clone) into
    /// [`RichDocAreaHandle`] so the handle's paged-query mirrors and the widget's
    /// inherent queries relayout / read the SAME layout index (the
    /// state-sharing pattern) — a handle query after a handle edit re-syncs this
    /// very cache and agrees with the next paint.
    index: Rc<RefCell<DocLayoutIndex>>,
    /// Undo/redo snapshot stacks (pre-edit snapshots; typing runs
    /// coalesce — see [`DocHistory`]). Rc-shared with any
    /// [`RichDocAreaHandle`] so programmatic ops land in the SAME undo
    /// story as keystrokes.
    history: Rc<RefCell<DocHistory>>,
    /// Live IME composition: `(preedit text, cursor byte-range within
    /// the preedit)`. Rendered INLINE by temp-shaping the caret block;
    /// the model is untouched until [`UiEvent::ImeCommit`].
    preedit: crate::editor::DocumentPreedit,
    preedit_cache: SharedPreeditParagraphCache,
    /// Scratch engine for preedit temp-shaping — the composition
    /// paragraph (block text + spliced preedit) is NOT a model state, so
    /// it must not pollute the version-keyed [`DocLayoutIndex`].
    preedit_engine: Rc<RefCell<TextLayoutEngine>>,
    /// Read-only handle to the runtime's committed layout bounds.
    /// Shared with event, caret and accessibility consumers; paint never writes it.
    layout_bounds: Rc<openapp_widget::GeometryBounds>,
    /// Widget-LOCAL caret bar rect — the [`openapp_widget::CaretView`]
    /// resolver's backing cell (paint publishes the drawn rect,
    /// including the in-preedit position during composition; the
    /// post-dispatch tail refreshes it on caret motion).
    caret_content_geometry: Signal<Option<Rect<Content>>>,
    /// The caret bar's width: the theme's `caret_width`, as
    /// the last `prepare_geometry` resolved it (`None` before the first) —
    /// the caret stamp, the in-cell bar and the empty-paragraph clamp read
    /// it, so the painted bar, the blink sliver and the IME anchor are one
    /// width.
    caret_width: Rc<Cell<Option<f32>>>,
    /// Widget-LOCAL selection BOUNDING band — the
    /// `CaretView::selection_rect` resolver's backing cell
    /// (over-approximation is safe: it is a damage bound).
    last_selection_local: Rc<Cell<Option<Rect<Local>>>>,
    /// The single live outer pointer gesture; CellText joins after the S2 adapter.
    gesture: Rc<RefCell<Option<gestures::DocGesture>>>,
    table_occurrence: Rc<Cell<Option<TableOccurrence>>>,
    /// The table insert "+" under the pointer — set on every
    /// processed `MouseMove` (written only on a change), cleared on
    /// `MouseLeave`; the "+" paints only while it is `Some` (painted ⇔
    /// grabbable). A hover is no edit (`EventCtx::damage_rect` drops rects
    /// raised while unfocused), so paint SUBSCRIBES this signal: a reveal or a
    /// hide repaints the widget once.
    table_insert_hover: Signal<Option<DocTableInsert>>,
    /// **The app chrome over the document, ONE list**
    /// ([`Self::chrome_layer`]), in registration order: painted in that order within each band,
    /// offered a press in the reverse paint order.
    chrome_layers: Vec<ChromeEntry>,
    /// The `RichDocAreaTheme` slot resolved at the LAST paint (falls
    /// back to light before the first frame). Re-derived every frame
    /// from `ctx.app_theme()` (Cache) — event-time style reads (shaping
    /// from `sync_layout`) go through this cache, CodeArea's idiom.
    ///
    /// Rc-shared into [`RichDocAreaHandle`] so the handle's
    /// `sync_layout` shapes with the SAME foreground the widget last resolved.
    theme_cache: Rc<RefCell<openapp_style::RichDocAreaTheme>>,
    /// CURRENT ⌘F match (findable seam): painted as a find band under
    /// the glyphs; `None` when the FindBar is closed / cleared. Holds the
    /// PARAGRAPH-block band; a match landing inside a `DocBlock::Table` cell
    /// uses the native addressed receipt instead (this stays `None` so the
    /// paragraph band never paints on the table's clamped-neighbour block).

    /// CURRENT ⌘F match when it lands inside a `DocBlock::Table` cell:
    /// `(block, row, col, lo,
    /// hi)` — the band is painted INSIDE the resolved cell's rect (the
    /// per-cell geometry), `lo..hi` being the cell-paragraph-local byte range,
    /// rather than clamped to the table-boundary paragraph. `None` when the
    /// current match is in a paragraph / no match.

    /// Open Replace-All undo bracket (findable seam): while set,
    /// per-replace history records are suppressed — the bracket's ONE
    /// opening snapshot makes the whole batch a single undo step.
    find_batch: RefCell<Option<addressed_find::FindBatch>>,
    addressed_find: Signal<Option<DocFindMatch>>,
    prepared_find: RefCell<addressed_find::PreparedFind>,
    find_mode: Cell<DocFindMode>,
    /// The spell-check pass driver — squiggle `Signal` +
    /// installed provider + generation guard + the worker round-trip that
    /// lands a pass back on the main thread. Shared (`Rc`) with
    /// [`RichDocAreaHandle`] so a handle-driven edit re-scans through the
    /// same runner the widget's own typing does.
    spell: Rc<crate::spell_runner::SpellRunner>,
    /// auto-list input-rule opt-out ([`Self::auto_list`]). Default
    /// `true`: typing a list-trigger prefix (`- `, `* `, `• `, `1. `, `a. `,
    /// `A. `, `i. `) at the start of a plain paragraph converts it into the
    /// matching list and swallows the prefix through [`RichDocModel::convert_auto_list`].
    auto_list: bool,
    /// Right-click context menu: the default text rows (REAL ops through
    /// the clone-cheap handle — cut/copy/paste/select-all); correction
    /// rows merge in when a provider is installed.
    context_menu: Box<dyn crate::context_menu::ContextMenuSource>,
    /// The ONE context-menu activation event —
    /// default rows, spell rows and every keyed row of a policy's menu
    /// (`MenuDefaults::item`) fire their `ActionId` here.
    context_menu_binding: std::rc::Rc<crate::context_menu::ContextMenuBinding>,
    /// The context-menu policy (the one door —
    /// [`crate::WidgetContextMenu::context_menu`](RichDocArea::context_menu) /
    /// [`crate::WidgetContextMenu::no_context_menu`](RichDocArea::no_context_menu)).
    /// E2 — the app's opt-in hover classification sink
    /// ([`Self::with_hover_reporter`]). `None` (unset) skips the whole
    /// per-MouseMove classification walk.
    hover_reporter: Option<DocHoverReporter>,
    /// Declared sizing — default-empty, so an
    /// undeclared RichDocArea keeps the fill-allocation layout unchanged.
    sizing: openapp_widget::LayoutStyle,
    /// Test probe: blocks actually painted last frame (the paint-walk
    /// culling ship-gate's observable — CodeArea's
    /// `debug_painted_lines` mirror). `None` in production.
    #[cfg(any(test, feature = "__test-support"))]
    painted_probe: Option<Signal<usize>>,
    /// Multi-click drag state: the press's granularity + pivot span.
    /// A double/triple-click drag EXTENDS by words/paragraphs from the
    /// initially selected span (micro-movement before MouseUp must not
    /// shrink the word selection to characters — the flicker bug).
    /// Pending style patch for the NEXT insertion (collapsed-caret
    /// ⌘B/I/U/⌘⇧X + the valued run ops — the document convention):
    /// the anchor caret + the [`PendingStyle`] to apply to the inserted
    /// range. Validated LAZILY — any use checks the anchor against the
    /// live caret, so caret motion invalidates it with no explicit
    /// clearing choreography. Rc-shared with [`RichDocAreaHandle`]
    /// (toolbar ⌘B / `set_color` on a collapsed caret arms the same slot
    /// the keyboard does).
    pending_format: Rc<RefCell<Option<(openapp_text::DocAddress, PendingStyle)>>>,
    /// Content-owned live base font shared with programmatic handles.
    font_size: crate::typography::ContentFontSize,
    /// The ONE style storage. A declared
    /// `font_size` is the document base font; it is mirrored into the separate
    /// handle-shared source ([`Self::content_font_size`]) so existing handles
    /// and layout queries see live updates.
    slots: StyleSlots<StyleProps>,
    focus_effects: openapp_widget::SurfacePaintState,
    /// **The selected-block OUTLINE part** (a [`HairlineStyle`]), all-unset
    /// by default. Its `color` is applied in [`Widget::prepare_geometry`] on top
    /// of the theme-derived [`openapp_style::defaults::rich_doc_area`] bundle
    /// before it is stored into `theme_cache` — so every `th.block_outline` read
    /// (paint + event geometry) sees the resolved value and the PART wins over
    /// the derived default. `thickness` / `inset` are resolved at paint
    /// ([`Self::block_outline`]). Set via [`RichDocArea::block_outline_style`].
    block_outline_style: HairlineStyle,
    /// **The table grid-line part** (a [`HairlineStyle`]), all-unset by
    /// default. Set via [`RichDocArea::table_rule_style`]; resolved once per
    /// preparation into the doc layout index (width) and the palette (ink).
    table_rule_style: HairlineStyle,
    /// The editor-ink part ([`RichDocArea::ink_style`]): folded into the
    /// palette at each geometry preparation, like the outline part.
    ink_style: openapp_widget::EditorInkStyle,
    /// The rule and embed-placeholder parts ([`RichDocArea::rule_style`],
    /// [`RichDocArea::embed_placeholder_style`]), resolved at paint.
    paint_parts: content::DocPaintParts,
    /// The bound paged / continuous input of [`RichDocArea::paged`]; `None`
    /// keeps the default continuous view. Read (subscribing) in
    /// [`Widget::prepare_geometry`], which flips [`Self::presentation`] on a
    /// change.
    paged: Option<MaybeSignal<bool>>,
    /// Perf cache for [`Widget::accessibility_text`]'s per-block
    /// TEXT-derived run fields (published text + grapheme/word
    /// segmentation) keyed by [`BlockId`] and validated against
    /// `(block version, joined)` — see [`AxRunCache`]. Without it every
    /// publish re-segmented ALL blocks (grapheme + UAX-29 word walks over
    /// the whole document per keystroke — the measured 8.5% of the paged
    /// keystroke at book scale); with it only the edited block re-derives.
    /// The map is rebuilt by moves each publish (stale ids of removed
    /// blocks prune automatically); AX output is byte-identical — the
    /// cache holds exactly what the fresh derivation produces, keyed by
    /// the same version discipline [`DocLayoutIndex`] shapes under.
    ax_text_cache: RefCell<std::collections::HashMap<BlockId, AxRunCache>>,
    /// **The document run table last PUBLISHED**: per block,
    /// its typed model-byte run spans, retaining direction and line links.
    /// The runs split at the painted rows,
    /// so the carving depends on the wrap; the inbound AT selection maps
    /// through THIS record ([`Self::ax_run_table`]) — a position minted before
    /// a re-wrap names the rows it was minted on.
    ax_published_runs: RefCell<Vec<Vec<crate::text_ax::AxRunSpan>>>,
    /// Model-byte spans of the cell runs last published, including each
    /// painted row boundary; inbound AT positions invert this same carving.
    ax_published_cell_runs: RefCell<Vec<crate::text_ax::AxRunSpan>>,
    /// App renderers for [`openapp_text::DocBlock::Embed`] blocks —
    /// a [`EmbedRendererRegistry`] keyed by the CONCRETE payload type
    /// ([`Self::embed_renderer_for`]) plus one untyped fallback slot
    /// ([`Self::embed_renderer`]). Empty by default → every embed lays
    /// out at [`openapp_text::EMBED_FALLBACK_HEIGHT`] and paints a
    /// placeholder frame. Every embed seam (measure through
    /// [`DocLayoutIndex::relayout_with_renderers`], paint, handle,
    /// resizable, resize) resolves the typed renderer first, else the
    /// fallback, else the no-renderer behavior.
    ///
    /// Held behind an [`Rc<RefCell<…>>`] and shared (clone) into
    /// [`RichDocAreaHandle`] so the handle's `sync_layout` measures embeds with
    /// the SAME registry — an embed-carrying document paginates identically
    /// whether the widget or the handle drives the sync.
    embeds: Rc<RefCell<EmbedRendererRegistry>>,
    /// App renderer for INLINE objects (the `U+FFFC`
    /// run content a paragraph carries) — builder-set; `None` → each
    /// object reserves an `INLINE_OBJECT_FALLBACK`-sized (openapp-text's crate-private square)
    /// box and paints a placeholder frame.
    object_renderer: ObjectRendererCell,
    /// Read-only live-cell projection of the shared addressed session.
    #[cfg(any(test, feature = "__test-support"))]
    editing_cell: ReadSignal<Option<CellAddr>>,
    /// CELL-mode selection: after Esc the
    /// [`Selection2D`] covers the just-edited cell (`contains(Cell{r,c})`).
    /// Reactive and shared with pointer/key handling and external read-only
    /// observers.
    ///
    /// The same signal is cloned into
    /// [`RichDocAreaHandle`] so the handle's [`RichDocAreaHandle::commit_cell_edit`]
    /// sanctioned exit clears the SAME CELL-mode selection the widget's
    /// [`Self::exit_cell_edit`] does — the two exits reach byte-identical state.
    cell_selection: Signal<Selection2D>,
    /// Published active cell: TEXT session, or the active cell of CELL-mode Selection2D.
    active_cell: ReadSignal<Option<(usize, CellAddr)>>,
    /// [`Self::active_cell`] with its table addressed by `BlockId` (the handle's door).
    active_cell_id: ReadSignal<Option<(openapp_text::BlockId, CellAddr)>>,
    /// Read-only grapheme projection for existing observers. Native selection lives in session bytes.
    cell_text_selection: ReadSignal<Option<(usize, usize)>>,
    /// Continuous scroll (default) or
    /// PAGED pages. Set by [`Self::paged`] / [`Self::page_gap`].
    ///
    /// [`Presentation`] is `Copy`, held behind an [`Rc<Cell<…>>`]
    /// and shared (clone) into [`RichDocAreaHandle`]. Builder writes go through
    /// `.set`, the read sites through `.get`; the handle's paged-query mirrors
    /// observe the SAME mode / gap / inset the widget paints in.
    presentation: Rc<Cell<Presentation>>,
    /// **The reactive paged view-scale factor.** Lifted out of
    /// [`Presentation`] so a live [`RichDocAreaHandle::set_page_zoom`] re-zooms
    /// the painted view. Paint SUBSCRIBES to it while paged (`self.zoom.get()`)
    /// — the entire live-re-zoom repaint story, riding neither `version` nor
    /// mounted repaint — so a zoom set re-runs paint with NO re-shape and NO
    /// re-carve. Every query / caret / event path PEEKS it (never subscribes)
    /// through [`DocQueryCore::view_zoom`], which applies `zoom.peek()` while
    /// paged and `1.0` while continuous (the pending-zoom semantics). Shared
    /// (clone) with the handle: the widget and its handle read/write the SAME
    /// cell, and the sanitized stored factor is the one the handle emits.
    zoom: Signal<f32>,
    /// The cached pagination engine, repaginated inside
    /// [`Self::sync_layout`] while PAGED (idle — never carved — while
    /// continuous). The engine fingerprints on `(setup, block_gap)` so a
    /// steady frame reuses the carve.
    ///
    /// Rc-shared into [`RichDocAreaHandle`] so the handle's
    /// pagination queries ([`RichDocAreaHandle::page_count`] /
    /// [`RichDocAreaHandle::with_page_layout`] …) read the SAME carve the widget
    /// paginated — including after a handle edit re-syncs it.
    page_layout: Rc<RefCell<DocPageLayout>>,
    /// The shared frame-keyed [`PagedGeometry`] cache (see [`PagedGeomKey`])
    /// — Rc-shared with [`RichDocAreaHandle`] so the widget's
    /// paint/caret/damage/AX paths and the handle's paged-query mirrors
    /// resolve the SAME per-frame geometry ONCE instead of rebuilding the
    /// page × slice walk per call (a dominant per-keystroke cost at book
    /// scale).
    paged_geom_cache: PagedGeomCache,
    /// Viewport-fixed surface behind the paged paper pages.
    workspace_surface: openapp_widget::SurfaceChrome,
    /// Paper decoration, resolved through the shared surface part.
    page_surface: openapp_widget::SurfaceChrome,
    /// Prepared paper radius shared by paint and chrome picking. No theme
    /// fallback is invented by an event-time query before preparation.
    page_radius: Cell<Option<f32>>,
    // w7-21a: the per-block OVERLAY / UNDERLAY paint hooks (Card B3 / K8)
    // are entries of `chrome_layers`.
    /// Paged-view presentation settings (display-only flags
    /// that ride on the widget, never on the model [`PageSetup`]).
    presentation_settings: PresentationSettings,
    /// An explicit format locale for the page numerals
    /// (`.locale(..)`, static), else the app's format locale, live.
    locale: Option<crate::Locale>,
    /// **the canonical [`WidgetId`] the arena writes at insert
    /// time.** Populated through [`openapp_widget::MountCtx::publish_id`] (the first-class
    /// insert-time id hook, mirroring `TextField::widget_id_cell`) and shared
    /// with every [`RichDocAreaHandle`] clone so [`RichDocAreaHandle::widget_id`]
    /// can report it. `None` until the widget is inserted. Id plumbing, not
    /// paint-state.
    widget_id_cell: openapp_widget::IdPublication,
    /// **This node's mount**, shared with every
    /// [`RichDocAreaHandle`]: the one-shot jumps (`scroll_to_page`, a find
    /// match) reveal through it. `None` detached.
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    /// **The caret band the declared viewport follows** (the
    /// page-aware CONTENT frame, offset-free). Written by
    /// [`Self::publish_caret_band`] on a caret move; the declaration's
    /// `.follow` reveals a changed band at the next commit (after the extent
    /// commit, so against the fresh page-aware extent), chains every
    /// enclosing viewport and flashes the bar when it moved.
    explicit_reveal: Rc<Cell<Option<DocViewReveal>>>,
    caret_follow: Signal<Option<openapp_geo::space::Rect<openapp_geo::space::Content>>>,
    /// A value-only find request keyed on the existing caret owners and revision.
    find_reveal: Signal<Option<DocFindMatch>>,
    pressed_caret: Cell<Option<DocCaret>>,
}

/// **The shared paged/view query engine.**
///
/// A borrowed view over the exact `Rc`-shared ingredients the paged queries
/// consume, built identically from [`RichDocArea`] (its inherent methods) and
/// from [`RichDocAreaHandle`] (its query mirrors) via `query_core()`. Both tiers —
/// and widget paint, through the widget's own `view_tx` / `build_paged_geometry`
/// delegators — resolve through this ONE implementation, so paint, the inherent
/// queries, and the handle mirrors observe byte-identical geometry, coordinate
/// spaces, and sync-first freshness: they cannot drift.
///
/// Every method is a read-only / VIEW op. The query methods re-sync the SHARED
/// layout index + pagination first (so a query issued after an edit with no
/// intervening paint agrees with what the next paint will show) and then read
/// coordinates. [`Self::scroll_to_page`] moves only the shared scroll offset —
/// the sanctioned [`ScrollController`] escape hatch — mutating no document state
/// and no caret.
struct DocQueryCore<'a> {
    // Lexical input from the SAME admitted publication, never a stored cache.
    accepted_query_view: Option<DocViewTransform>,
    preparation_owner: bool,
    font_size: f32,
    inputs: DocQueryInputs<'a>,
}

/// Shared query dependencies. Accepted-publication views and preparation
/// ownership are lexical query state, never part of this borrowed bundle.
struct DocQueryInputs<'a> {
    preedit_cache: &'a SharedPreeditParagraphCache,
    model: &'a openapp_text::SharedRichDocModel,
    index: &'a Rc<RefCell<DocLayoutIndex>>,
    page_layout: &'a Rc<RefCell<DocPageLayout>>,
    paged_geom_cache: &'a PagedGeomCache,
    table_occurrence: &'a Rc<Cell<Option<TableOccurrence>>>,
    active_cell: &'a ReadSignal<Option<(usize, CellAddr)>>,
    layout_bounds: &'a Rc<openapp_widget::GeometryBounds>,
    theme_cache: &'a Rc<RefCell<openapp_style::RichDocAreaTheme>>,
    presentation: &'a Rc<Cell<Presentation>>,
    zoom: &'a Signal<f32>,
    embeds: &'a Rc<RefCell<EmbedRendererRegistry>>,
    object_renderer: &'a ObjectRendererCell,
    controller: &'a ScrollController,
    mounted: &'a Rc<Cell<Option<openapp_widget::MountedNode>>>,
}
impl<'a> std::ops::Deref for DocQueryCore<'a> {
    type Target = DocQueryInputs<'a>;
    fn deref(&self) -> &Self::Target {
        &self.inputs
    }
}
impl<'a> DocQueryCore<'a> {
    fn new(inputs: DocQueryInputs<'a>, font_size: f32) -> Self {
        Self {
            accepted_query_view: None,
            preparation_owner: false,
            inputs,
            font_size,
        }
    }
}
// Both owners expose these same cells. Keep the projection in one definition so
// adding a dependency cannot silently update the widget but omit its handle.
macro_rules! query_inputs {
    ($owner:ty) => {
        impl<'a> From<&'a $owner> for DocQueryInputs<'a> {
            fn from(owner: &'a $owner) -> Self {
                Self {
                    preedit_cache: &owner.preedit_cache,
                    model: &owner.model,
                    index: &owner.index,
                    page_layout: &owner.page_layout,
                    paged_geom_cache: &owner.paged_geom_cache,
                    table_occurrence: &owner.table_occurrence,
                    active_cell: &owner.active_cell,
                    layout_bounds: &owner.layout_bounds,
                    theme_cache: &owner.theme_cache,
                    presentation: &owner.presentation,
                    zoom: &owner.zoom,
                    embeds: &owner.embeds,
                    object_renderer: &owner.object_renderer,
                    controller: &owner.controller,
                    mounted: &owner.mounted,
                }
            }
        }
    };
}
query_inputs!(RichDocArea);
query_inputs!(RichDocAreaHandle);

/// Complete shaping inputs for the temporary IME paragraph. Cursor movement
/// within unchanged preedit text changes only the returned caret byte.
#[derive(PartialEq)]
struct PreeditParagraphKey {
    address: openapp_text::DocAddress,
    version: u64,
    model_version: u64,
    window_direction: Option<openapp_geo::LayoutDirection>,
    insertion: BytePos,
    replacement_end: BytePos,
    props: openapp_text::ParagraphProps,
    text: String,
    style: openapp_text::TextStyle,
    width_bits: u32,
    resources: Rc<preedit_resources::PreparedResourceInputs>,
    accepted_page_generation: Option<u64>,
    cell_identity: Option<current_cell_native_identity::CurrentCellIdentity>,
    body_identity: Option<current_cell_native_identity::CurrentBodyNativeIdentity>,
    region_identity: Option<region_geometry::CurrentRegionNativeIdentity>,
}

/// One shared provisional shape cache for the widget and all of its handles.
type PreeditCacheValue = preedit_cache::PreparedPreeditParagraph;
type SharedPreeditParagraphCache =
    Rc<RefCell<preedit_cache_admission::PreeditCache<PreeditParagraphKey, PreeditCacheValue>>>;
type PreeditAdmission = preedit_cache_admission::Admission<PreeditParagraphKey, PreeditCacheValue>;

/// The format state at the caret, for toolbar reflection — the one
/// read-back every rich editor's handle answers
/// ([`RichDocAreaHandle::caret_format`],
/// [`crate::RichTextAreaHandle::caret_format`],
/// [`crate::RichTextFieldHandle::caret_format`]). A collapsed
/// caret probes the character BEFORE it (the document convention:
/// typing continues the left neighbor's style) — never `Mixed`, always
/// `Some`. A live selection reads honestly across everything it spans:
/// run flags go [`FormatState::Mixed`] when the spanned characters
/// disagree, and the paragraph properties read `None` when the spanned
/// paragraphs disagree. A rich text area or field has no paragraph
/// properties: its paragraph fields (`align`, `paragraph_font_size`, `list`,
/// `line_spacing`, `number_style`) are always `None`.
///
/// The valued run attributes (`color` / `highlight` / `link` /
/// `font_family` / `run_font_size`) read as the uniformly-agreed value, or
/// `None` when the span is empty, mixed, or uniformly unset — the toolbar shows
/// a swatch/size only for a `Some`. At a collapsed caret they follow the same
/// probe-the-char-before convention as the flags, plus any armed pending
/// assignment.
///
/// `Copy` is intentionally NOT derived: `link` / `font_family` are owned
/// `String`s (unreleased-API break — decision 6's Eq-drop lineage).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CaretFormat {
    /// `RichStyle::bold` over the span.
    pub bold: FormatState,
    /// `RichStyle::italic` over the span.
    pub italic: FormatState,
    /// `RichStyle::underline` over the span.
    pub underline: FormatState,
    /// `RichStyle::strikethrough` over the span.
    pub strikethrough: FormatState,
    /// `RichStyle::superscript` over the span. Mutually exclusive with
    /// `subscript` — both are never `On` at once.
    pub superscript: FormatState,
    /// `RichStyle::subscript` over the span.
    pub subscript: FormatState,
    /// The spanned paragraphs' alignment; `None` when they disagree.
    pub align: Option<TextAlign>,
    /// The spanned paragraphs' EFFECTIVE **paragraph-level** font size
    /// (paragraph override or widget base); `None` when they disagree. This is
    /// the base a per-run [`RichDocAreaHandle::set_run_font_size`] override
    /// layers on top of — see `run_font_size` for the run tier.
    pub paragraph_font_size: Option<f32>,
    /// The uniformly-agreed **run-level** font-size override, or `None`
    /// when the span is empty/mixed or uniformly has no run override (the runs
    /// shape at the paragraph `paragraph_font_size`). Where both are set the
    /// run size is the one the run shapes at.
    pub run_font_size: Option<f32>,
    /// The uniformly-agreed run foreground color, or `None` when
    /// empty/mixed/uniformly-uncolored.
    pub color: Option<Color>,
    /// The uniformly-agreed run highlight wash, or `None`.
    pub highlight: Option<Color>,
    /// The uniformly-agreed run link target, or `None`.
    pub link: Option<String>,
    /// The uniformly-agreed run font-family override, or `None`.
    pub font_family: Option<String>,
    /// The spanned paragraphs' list membership; `None` when they
    /// disagree.
    pub list: Option<ListStyle>,
    /// The spanned paragraphs' line-spacing multiplier (the stored,
    /// already-normalized value); `None` when they disagree. `Some(1.0)` is
    /// the no-override default — the align/list agreement convention.
    pub line_spacing: Option<f32>,
    /// The spanned paragraphs' fixed numbering convention (incl.
    /// [`NumberStyle::Auto`]); `None` when they disagree.
    pub number_style: Option<NumberStyle>,
}

impl CaretFormat {
    /// The run-tier read-back over the voting `styles` (the selection's runs,
    /// or the one insertion style at a collapsed caret): each flag votes
    /// On / Off / Mixed (empty → Off), each valued attribute reads its
    /// uniformly-agreed `Some` value. The paragraph fields read `None`; a
    /// paragraph-aware editor fills them in.
    pub(crate) fn from_runs(styles: &[RichStyle]) -> Self {
        let flag = |get: fn(&RichStyle) -> bool| -> FormatState {
            let any_set = styles.iter().any(get);
            let any_clear = styles.iter().any(|s| !get(s));
            if any_set && any_clear {
                FormatState::Mixed
            } else {
                FormatState::from_flag(any_set)
            }
        };
        fn uniform<T: PartialEq>(
            styles: &[RichStyle],
            read: impl Fn(&RichStyle) -> Option<T>,
        ) -> Option<T> {
            let mut acc: Option<Option<T>> = None;
            for s in styles {
                let v = read(s);
                match &acc {
                    None => acc = Some(v),
                    Some(prev) if *prev != v => return None,
                    _ => {}
                }
            }
            acc.flatten()
        }
        CaretFormat {
            bold: flag(|s| s.bold),
            italic: flag(|s| s.italic),
            underline: flag(|s| s.underline),
            strikethrough: flag(|s| s.strikethrough),
            superscript: flag(|s| s.superscript),
            subscript: flag(|s| s.subscript),
            align: None,
            paragraph_font_size: None,
            run_font_size: uniform(styles, |s| s.font_size),
            color: uniform(styles, |s| s.color),
            highlight: uniform(styles, |s| s.highlight),
            link: uniform(styles, |s| s.link.clone()),
            font_family: uniform(styles, |s| s.font_family.clone()),
            list: None,
            line_spacing: None,
            number_style: None,
        }
    }
}

/// Programmatic seam for [`RichDocArea`] — the document-tier
/// CodeAreaHandle: apps drive the SAME formatting ops the shortcuts
/// use (one undo step each, same version-bump repaint path) and read
/// the caret's format back for toolbar state. Clone-cheap (shared
/// signals + Rc model).
/// Live layout queries refuse reentry during native preedit preparation:
/// optional geometry is unavailable and collections are empty. The explicit
/// producer alone uses its preparation context; cached caret signals retain
/// their last genuine position until the owner publishes a replacement.
#[derive(Clone)]
pub struct RichDocAreaHandle {
    explicit_reveal: Rc<Cell<Option<DocViewReveal>>>,
    session: Rc<session::DocEditSession>,
    gesture: Rc<RefCell<Option<gestures::DocGesture>>>,
    table_occurrence: Rc<Cell<Option<TableOccurrence>>>,
    // The widget and handle publish through these same view/cache owners.
    caret_width: Rc<Cell<Option<f32>>>,
    last_selection_local: Rc<Cell<Option<Rect<Local>>>>,
    preedit: crate::editor::DocumentPreedit,
    preedit_cache: SharedPreeditParagraphCache,

    document_view: crate::editor::DocumentSlot,
    editor_repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    edit_gate: Rc<crate::editor::EditGate>,
    caret_content_geometry: Signal<Option<Rect<Content>>>,
    model: openapp_text::SharedRichDocModel,
    version: ReadSignal<u64>,
    caret: ReadSignal<Placed<DocCaret>>,
    caret_at: ReadSignal<DocCaret>,
    anchor: ReadSignal<Option<DocCaret>>,
    /// Read-only projection of the selected atomic BlockId.
    selected_block: ReadSignal<Option<usize>>,
    history: Rc<RefCell<DocHistory>>,
    font_size: crate::typography::ContentFontSize,
    pending_format: Rc<RefCell<Option<(openapp_text::DocAddress, PendingStyle)>>>,
    /// Shared clone of the widget's inline-object renderer
    /// — the handle's clipboard ops need [`DocObjectRenderer::describe`] to
    /// substitute each object's alt text on a plain-text copy. `None` mirrors
    /// the widget's no-renderer state (objects read as the generic label).
    object_renderer: ObjectRendererCell,
    /// Shared clones of the widget's remaining cell-edit tear-down
    /// state — the CELL-mode [`Selection2D`], WHICH table block is being edited,
    /// and the cell-buffer AT selection — held behind `Rc`s on the widget and
    /// shared here so [`Self::commit_cell_edit`] (the sanctioned programmatic
    /// exit) clears the EXACT same fields the widget's
    /// [`RichDocArea::exit_cell_edit`] does, reaching byte-identical state.
    cell_selection: Signal<Selection2D>,
    /// Published active cell: TEXT session, or the active cell of CELL-mode Selection2D.
    active_cell: ReadSignal<Option<(usize, CellAddr)>>,
    /// [`Self::active_cell`] with its table addressed by `BlockId`.
    active_cell_id: ReadSignal<Option<(openapp_text::BlockId, CellAddr)>>,
    /// **The shared paged/view-query ingredients.** Clones of the
    /// widget's `Rc`-held query state (the SAME cells, not copies), plus the
    /// widget's [`ScrollController`]. The handle builds a [`DocQueryCore`] over
    /// these — the exact engine the widget's inherent queries and paint run — so
    /// [`Self::page_count`] / [`Self::page_rect`] / [`Self::current_page`] /
    /// [`Self::scroll_to_page`] / [`Self::with_page_layout`] / [`Self::block_rects`]
    /// agree with the widget's inherent methods coordinate-for-coordinate,
    /// INCLUDING after a handle edit re-syncs the shared index/pagination with no
    /// intervening paint (sync-first freshness).
    index: Rc<RefCell<DocLayoutIndex>>,
    page_layout: Rc<RefCell<DocPageLayout>>,
    paged_geom_cache: PagedGeomCache,
    layout_bounds: Rc<openapp_widget::GeometryBounds>,
    theme_cache: Rc<RefCell<openapp_style::RichDocAreaTheme>>,
    presentation: Rc<Cell<Presentation>>,
    /// A clone of the widget's reactive view-scale [`Signal`] (the
    /// SAME cell). [`Self::set_page_zoom`] writes it (sanitized, equality-guarded)
    /// to re-zoom the live view; [`Self::zoom_signal`] mirrors it read-only. The
    /// query core reads it through [`DocQueryCore::view_zoom`], so the handle's
    /// paged queries agree with the widget's paint at the current factor.
    zoom: Signal<f32>,
    embeds: Rc<RefCell<EmbedRendererRegistry>>,
    controller: ScrollController,
    /// The widget's spell-check pass driver. A handle mutator shifts
    /// document bytes exactly like typing does, so the overlay it leaves behind
    /// is at pre-edit offsets — the mutator must re-scan through the SAME
    /// runner the widget's own typing uses, or a toolbar edit / undo leaves
    /// squiggles sitting under the wrong words until the user happens to type.
    spell: Rc<crate::spell_runner::SpellRunner>,
    /// Read-only mount-bound identity publication.
    /// Read via [`Self::widget_id`]; `None` before insertion and after severance.
    widget_id_cell: openapp_signals::ReadSignal<Option<openapp_geo::WidgetId>>,
    /// Shared clone of the widget's mount slot (the page jumps
    /// reveal through the engine).
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
}

/// Per-block cache of [`RichDocArea::accessibility_text`]'s TEXT-derived run
/// fields (the block's accessibility runs — one per direction
/// run of the paragraph — with their published text and grapheme/word
/// segmentation), keyed by block identity and validated against `(version,
/// joined, window direction)` — see the field docs on
/// [`RichDocArea::ax_text_cache`]. Object-bearing paragraphs are never cached
/// (their published text splices renderer-supplied alt descriptions, which the
/// block version cannot see).
struct AxRunCache {
    /// The block version the fields were derived under.
    version: u64,
    /// Whether the block carried the inter-block join `\n` (every block but
    /// the document's last). A trailing-block delete makes its predecessor
    /// last WITHOUT bumping that predecessor's version, so the join state
    /// is part of the validation key, not just the version.
    joined: bool,
    /// The window direction the runs were carved under: a
    /// paragraph with no strong character takes it as its base.
    window_rtl: bool,
    /// The painted rows' soft-wrap starts the runs were split
    /// at (a re-wrap moves them without a version bump).
    rows: Vec<usize>,
    /// The block's accessibility runs, in order.
    pieces: Vec<AxRunPiece>,
    /// The visible-band PER-CHARACTER geometry legs of every run, filled
    /// lazily the first time the block is published while visible and reused
    /// until the block's shape inputs change: `character_positions` /
    /// `character_widths` are RUN-LOCAL (scroll-independent — only the run
    /// `bounds` moves with the viewport), derived from the shaped paragraph's
    /// glyph boxes — the single most expensive per-publish leg (thousands of
    /// Skia queries per keystroke without this). Keyed by `(ax_zoom,
    /// layout_width)`: the shape is version-keyed by the OWNING cache entry,
    /// but a wrap-width (page-setup) or zoom change re-shapes/re-scales WITHOUT
    /// a block version bump, so both are part of this leg's own key.
    geometry: Option<AxRunGeometry>,
}

/// One accessibility run of a block: a maximal span of the
/// paragraph in ONE direction.
#[derive(Clone)]
struct AxRunPiece {
    /// Block-local model byte range (the last run holds the join `\n`).
    range: (usize, usize),
    /// Right-to-left.
    rtl: bool,
    /// After a direction change inside its painted row (chained to the run
    /// before by the publish engine — one line to the AT); a row's first run
    /// starts a line.
    continues_line: bool,
    /// The run's published text (its model slice; an inline object reads as
    /// its description).
    ax_text: String,
    /// Per-grapheme UTF-8 byte lengths of `ax_text`.
    character_lengths: Vec<u8>,
    /// The run's word starts (`text_ax::run_word_starts_in`).
    word_starts: Vec<u8>,
}

/// The cached visible-band geometry legs of one [`AxRunCache`] entry — see
/// its `geometry` field doc for the validity key and the derivation.
struct AxRunGeometry {
    /// Shaping identity includes live base typography even without a model edit.
    shape_key: Option<openapp_paint::PaintCacheKey>,
    /// Paged native inputs retained by the same per-block geometry cache.
    paged_shapes: Option<Vec<Option<Rc<LaidOutParagraph>>>>,
    base_font_bits: u32,
    /// The paged view-scale the legs were scaled under (`1.0` continuous).
    zoom: f32,
    /// The wrap width the shape was produced at
    /// ([`DocLayoutIndex::layout_width`]).
    layout_width: f32,
    /// Per run: its legs, or `None` for a run that publishes no geometry (a
    /// stale shape the row guard rejects).
    legs: Vec<Option<AxRunLegs>>,
}

/// One run's published geometry: `(bounds, positions, widths)`.
type AxPublishedLegs = ([f32; 4], Vec<f32>, Vec<f32>);

/// Run-local geometry legs: scaled for continuous publication, native units
/// until the existing paged fragment projection. The cache keys the mode.
#[derive(Clone)]
struct AxRunLegs {
    /// The run's left edge from the paragraph's text origin (scaled).
    x: f32,
    /// Its painted row's top from the paragraph's text origin (scaled).
    y: f32,
    /// Its painted row's height (scaled).
    height: f32,
    /// The run's `bounds` width (scaled, ≥ 1).
    width: f32,
    /// Per-character positions in the run's direction (scaled).
    positions: Vec<f32>,
    /// Per-character advance widths (scaled).
    widths: Vec<f32>,
}

/// Content-only export replay, owned by an explicit detached destination.
/// This private adapter grants no native painter access to application hooks.
// api-plumbing-drop: only `RichDocAreaHandle::paint_page` (__test-support) replays.
#[cfg(any(test, feature = "__test-support"))]
struct PageReplay {
    sizing: openapp_widget::LayoutStyle,
    handle: RichDocAreaHandle,
    page: usize,
    result: Rc<Cell<bool>>,
}

#[cfg(test)]
mod deferred_geometry_tests {
    use super::*;
    #[test]
    fn coordinate_only_transform_keeps_insets_with_no_allocation() {
        let tx = DocViewTransform::widget_local(37.0);
        assert_eq!(tx.content_to_local(Point::ZERO), Point::new(16.0, -21.0));
        assert_eq!(tx.content_y_at_window_y(-21.0), 0.0);
    }
    #[test]
    fn translated_zero_size_view_keeps_offscreen_document_coordinates() {
        let tx = DocViewTransform::<Committed>::new(Rect::new(100.0, 200.0, 0.0, 0.0), 37.0);
        let p = Point::new(-10.0, 1000.0);
        assert_eq!(tx.content_to_window(p), Point::new(106.0, 1179.0));
        assert_eq!(tx.content_y_at_window_y(1179.0), 1000.0);
        let view = tx.window_to_view(tx.content_to_window(p));
        let local = tx.content_to_local(p);
        assert_eq!((view.x, view.y), (local.x, local.y));
    }
    #[test]
    fn document_scroll_is_applied_once_at_each_origin() {
        for origin in [Point::<Committed>::ZERO, Point::new(123.0, 456.0)] {
            for scroll in [0.0, 13.0, 10000.0] {
                let tx = DocViewTransform::new(
                    Rect {
                        origin,
                        size: Size {
                            width: 3.0,
                            height: 2.0,
                        },
                    },
                    scroll,
                );
                for y in [-20.0, 0.0, 300.0] {
                    let p = Point::new(31.0, y);
                    let win = tx.content_to_window(p);
                    assert_eq!(win.x, origin.x + 47.0);
                    assert_eq!(win.y, origin.y + 16.0 + y - scroll);
                    assert_eq!(tx.content_y_at_window_y(win.y), y);
                }
            }
        }
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_ax_caret_rect_calls_for_test() {
    let _ = RichDocArea::ax_caret_rect_calls_for_test();
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widgets::rich_doc_area::ax_caret_rect_calls",
        Affinity::OwnerThread,
        &["openapp_widgets::rich_doc_area::AX_CARET_RECT_CALLS"],
        reset_ax_caret_rect_calls_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_caret_count_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        AX_CARET_RECT_CALLS.with(|c| c.set(23));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_widgets::rich_doc_area::ax_caret_rect_calls"])
            .unwrap();
        assert_eq!(RichDocArea::ax_caret_rect_calls_for_test(), 0);
    });
}

// A live cell owns a grapheme range; document endpoints never move beneath it.
pub(crate) enum DocAllRange {
    Cell(usize),
    Document(DocCaret, DocCaret),
    Source(Option<openapp_text::DocSelection>),
}

#[cfg(test)]
mod lane_a_caret_usv_tests {
    use super::*;

    /// Lane-A closer — the cost pin of the document caret's GLOBAL USV offset:
    /// it is a prefix sum over blocks of their cached USV lengths, so after a
    /// warm-up, caret moves across blocks recount NOTHING, and typing in one
    /// block recounts exactly that block — never a count over the document's
    /// characters (work counted, not time). And the value is the USV offset:
    /// the byte twin's count over a non-ASCII document differs.
    #[test]
    fn the_global_usv_offset_costs_blocks_not_characters() {
        let mut m = RichDocModel::new();
        for _ in 0..40 {
            m.push_paragraph(
                "gr\u{fc}\u{df}e \u{e0} tous \u{2014} \u{3053}\u{3093}\u{306b}\u{3061}\u{306f}",
                RichStyle::plain(),
            );
        }
        let last = m.block_count() - 1;
        let end = DocCaret {
            block: last,
            pos: m.paragraph(last).len(),
        };
        // Warm-up: every preceding block counts once.
        let usv = doc_caret_global_usv(&m, end);
        assert_eq!(
            openapp_text::DocParagraph::take_usv_recounts_for_test(),
            last,
            "the warm-up counts each preceding block once"
        );
        let full: String = m.full_text();
        assert_eq!(
            usv,
            full.chars().count(),
            "the end caret's global USV offset is the document's USV length"
        );
        assert!(
            full.len() > usv,
            "a non-ASCII document: its byte length differs from its USV length"
        );

        // Caret moves across blocks: nothing is recounted.
        for block in [0, 7, 19, last, 3] {
            let _ = doc_caret_global_usv(
                &m,
                DocCaret {
                    block,
                    pos: BytePos(0),
                },
            );
        }
        assert_eq!(
            openapp_text::DocParagraph::take_usv_recounts_for_test(),
            0,
            "caret moves across blocks recount nothing"
        );

        // Typing in one block recounts exactly that block.
        let _ = m.insert_text(
            DocCaret {
                block: 5,
                pos: BytePos(0),
            },
            "\u{e9}",
        );
        let _ = doc_caret_global_usv(&m, end);
        assert_eq!(
            openapp_text::DocParagraph::take_usv_recounts_for_test(),
            1,
            "typing in one block recounts that block only"
        );
    }
}

#[path = "rich_doc_area/cell_piece_object_query.rs"]
mod cell_piece_object_query;
#[path = "rich_doc_area/cell_piece_query.rs"]
mod cell_piece_query;
#[path = "rich_doc_area/current_cell_geometry.rs"]
mod current_cell_geometry;
#[path = "rich_doc_area/current_cell_native_identity.rs"]
mod current_cell_native_identity;
#[path = "rich_doc_area/current_cell_overlay.rs"]
mod current_cell_overlay;
#[cfg(test)]
#[path = "rich_doc_area/f9c_current_projection_tests.rs"]
mod f9c_current_projection_tests;
#[path = "rich_doc_area/preedit_cache.rs"]
mod preedit_cache;
#[path = "rich_doc_area/preedit_cache_admission.rs"]
mod preedit_cache_admission;
#[cfg(test)]
#[path = "rich_doc_area/typed_text_tests.rs"]
mod typed_text_tests;

#[path = "rich_doc_area/preedit_resources.rs"]
mod preedit_resources;

#[path = "rich_doc_area/cell_ax.rs"]
mod cell_ax;

#[path = "rich_doc_area/table_ax.rs"]
mod table_ax;

#[path = "rich_doc_area/ax_publication.rs"]
mod ax_publication;
#[path = "rich_doc_area/body_ax_committed.rs"]
mod body_ax_committed;
#[cfg(test)]
mod cowriter_input_source_checks;
#[path = "rich_doc_area/current_body_ax.rs"]
mod current_body_ax;
mod current_body_overlay;
mod embed_accessibility;
mod field_text;

#[cfg(test)]
#[path = "rich_doc_area/f9c_current_callback_tests.rs"]
mod f9c_current_callback_tests;
#[cfg(test)]
#[path = "rich_doc_area/f9c_preparation_reentry_tests.rs"]
mod f9c_preparation_reentry_tests;

#[cfg(test)]
#[path = "rich_doc_area/f9d_current_span_matrix.rs"]
mod f9d_current_span_matrix;

#[cfg(test)]
mod cowriter_gap_checks;

#[cfg(test)]
use openapp_text::TABLE_CELL_PADDING;

impl Drop for RichDocArea {
    fn drop(&mut self) {
        gestures::retire(&self.gesture);
        self.explicit_reveal.set(None);
    }
}

#[cfg(test)]
mod cowriter_table_spacing_checks;

#[cfg(test)]
mod cowriter_g242_g252_checks;

mod note_editing;

#[cfg(test)]
mod note_native_checks;

#[cfg(test)]
mod cowriter_g261_g268_checks;

mod embed_geometry;
pub use embed_geometry::DocEmbedGeometry;

#[cfg(test)]
mod cowriter_g276_g285_checks;

#[cfg(test)]
mod cowriter_g286_g295_checks;

mod document;
pub use document::{RichDocument, RichDocumentSavepoint};

#[cfg_attr(debug_assertions, inline(never))]
fn document_has_preedit(model: &openapp_text::SharedRichDocModel) -> bool {
    DOCUMENT_PREEDITS.with(|entries| {
        let mut entries = entries.borrow_mut();
        entries.retain(|(_, live)| live().is_some());
        entries
            .iter()
            .any(|(token, active)| *token == model.source_token() && active() == Some(true))
    })
}
