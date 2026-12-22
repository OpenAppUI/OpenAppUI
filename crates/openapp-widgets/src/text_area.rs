//! [`TextArea`] — multi-line plain-text editor with opt-in multi-cursor.
//!
//! The multi-line sibling of the read-only [`crate::Text`] and the
//! single-line [`crate::TextField`]. A `TextArea`:
//!
//! - shapes multiple lines and soft-wraps by default;
//! - inserts a newline on a plain Enter (Shift+Enter submits by default; the
//!   builder's `submit_key` swaps the two);
//! - offers multiple carets through `.multi_cursor(true)`;
//! - wires the default Cut / Copy / Paste / Select All context menu;
//! - registers its model, caret and IME state when it mounts, so IME
//!   composition works out of the box.
//!
//! # Public API
//!
//! - [`text_area`] — fluent builder constructor.
//! - [`TextAreaBuilder`] — builder methods.
//! - [`TextArea`] — the resulting widget value.
//! - [`TextAreaHandle`] — programmatic access.
//!
//! # Programmatic access
//!
//! [`TextAreaBuilder::handle`] returns a [`TextAreaHandle`] sharing the
//! widget's model, with the same text surface as [`crate::TextFieldHandle`]
//! (`text`, `length`, `replace`, `set_text`, `clear`, `caret`, `select_all`,
//! `widget_id`, …). It is a distinct type, so a handle to a `TextArea` cannot
//! be passed where a `TextField` handle is expected.

use openapp_signals::SignalBinding;
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::SignalSetFallback as _;

use crate::editor::caret_edit::{grapheme_count, truncate_to_graphemes};
use crate::editor::{EditorCore, PreparedEditor};
use openapp_widget::EditorInkStyle;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::{CursorIcon, EventResult, Key, Modifiers, MouseButton, UiEvent};

// Canonical optional Caret uses the shared-payload fallback writer for a
// `Signal<Option<Caret>>`; `Caret` is not `Debug`, so the write resolves to
// the fallback `set` (no value payload) rather than the inherent method.
use openapp_signals::{EffectHandle, Event, Signal};

use openapp_style::{
    AccessibilityPreferences, PseudoStates, Style, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_text::{BytePos, Caret, CaretPos, CursorPos, TextModel};
use openapp_text::{EditHistory, LaidOutParagraph, TextError};
use openapp_widget::{EventCtx, MaybeSignal, PaintCtx, Renderable, Widget};

use crate::context_menu::ContextMenuSource;
use crate::correction_menu;
use crate::scroll::ScrollController;
use crate::vertical_align::VerticalAlign;

pub use openapp_text::FindOptions;

/// What a plain Tab does in a [`TextArea`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabKey {
    /// Inserts a tab character (the multi-line default).
    Insert,
    /// Moves focus, as in a single-line field ([`TextAreaBuilder::wants_tab`]`(false)`).
    Focus,
    /// Reaches the area but is not an edit; it bubbles to the host.
    Bubble,
}

/// Multi-line plain-text editor — the multi-line sibling of
/// [`TextField`](crate::TextField). Bound to a [`TextModel`] (typically
/// [`EditHistory<openapp_text::GapBuffer>`](openapp_text::EditHistory)) and
/// offering find-and-replace, the context menu, IME, undo / redo and
/// `ScrollArea` integration.
///
/// # Tab and keyboard focus
///
/// Every multi-line editor follows one Tab contract on every platform: Tab
/// inserts a tab character at the caret; Shift+Tab moves keyboard focus
/// backward; Ctrl+Tab moves focus forward out of the editor and Ctrl+Shift+Tab
/// backward (Control, not Command, on macOS). A read-only or disabled area
/// leaves Tab and Shift+Tab to focus traversal, and
/// [`TextAreaBuilder::wants_tab`]`(false)` does the same for an editable one.
/// Single-line fields keep Tab as a focus key.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct TextArea<M: TextModel + 'static> {
    actions: Rc<crate::editor::ModelEditor<M>>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Shared-ownership wrapper around the bound text model.
    ///
    /// Sibling of
    /// [`crate::TextField::model`] (the field of that name in
    /// `text_field.rs`). The widget keeps an Rc clone for read/mutate
    /// paths; any [`TextAreaHandle`] obtained via
    /// [`TextAreaBuilder::handle`] holds another clone of the same
    /// `openapp_text::SharedTextModel<M>`. Registration with the per-window
    /// [`openapp_widget::TextModelRegistry`] clones the Rc into a [`crate::editor::ime::SharedModelAdapter`]
    /// adapter. See `text_field.rs` for the canonical RefCell-borrow-
    /// discipline notes.
    model: openapp_text::SharedTextModel<M>,
    /// Stable id of the registered model. `None` before the widget is
    /// inserted into an arena.
    #[allow(dead_code)]
    /// Registry token returned by `register_any` — self-registered via
    /// `arena.register_ime_text_model` in `mount` (the
    /// per-window IME dispatcher's target gate).
    /// Caret bound to the model. Allocated lazily on
    /// `register_text_model` once `model_id` is known. Shared with
    /// [`TextAreaHandle`] clones via the wrapping `Rc`.
    caret: Signal<Option<Caret>>,
    primary_selection: RefCell<Option<String>>,
    /// Mount-bound identity publication — bound via
    /// [`openapp_widget::MountCtx::publish_id`] post-arena-insertion.
    widget_id_cell: openapp_widget::IdPublication,
    /// Idempotency flag for [`openapp_widget::EditorMount::ime`].
    /// **Not used to gate keystrokes** — only as a re-insert guard.
    /// Placeholder text shown when the model is empty.
    #[allow(dead_code)]
    placeholder: MaybeSignal<String>,
    paragraph_decorations: MaybeSignal<Option<openapp_paint::ParagraphDecorations>>,
    /// Multi-cursor enabled. Default `false`.
    multi_cursor: bool,
    /// Soft-wrap enabled. Default `true`.
    #[allow(dead_code)]
    soft_wrap: bool,
    /// Opt-in grapheme fallback for tokens wider than the wrapping budget.
    overflow_wrap: openapp_text::OverflowWrap,

    /// **Max user-visible length**, counted in GRAPHEME CLUSTERS across newlines
    /// ([`TextAreaBuilder::max_length`]). `None` (default) = no limit. Caps USER
    /// input (typing / paste / IME commit / multi-cursor batch) at the insert
    /// chokepoints; programmatic [`TextAreaHandle`] edits are UNcapped (mirrors
    /// HTML `maxlength`).
    max_length: Option<usize>,
    /// **Spell-check opt-out** ([`TextAreaBuilder::spellcheck`]). Default `true`.
    /// `false` gates BOTH the squiggle pass ([`Self::run_spellcheck_pass`]
    /// early-returns) AND the correction-menu spell rows. A multi-line area has
    /// no `password` gate (unlike `TextField`), so this is the sole per-area
    /// spell gate. FEATURE-FREE: the field + builder always exist even without
    /// `--features spellcheck`.

    /// **Minimum reserved HEIGHT in text ROWS** ([`TextAreaBuilder::min_rows`]).
    /// `0` (the default) is INERT — the area keeps its pure
    /// [`openapp_widget::TaffyStyleContribution::IntrinsicFill`] fill-the-parent
    /// behavior byte-identically (the pixel goldens stay green). A non-zero value
    /// floors the box at `min_rows * `[resolved line box][`TextArea::row_box_height`]
    /// (a 3-line field with `min_rows(5)` reserves 5 rows). Consumed in
    /// [`Widget::layout_style`](openapp_widget::Widget::layout_style), NOT in
    /// `Renderable::layout`, so it coexists with `IntrinsicFill`.
    min_rows: usize,
    /// **Maximum HEIGHT in text ROWS** ([`TextAreaBuilder::max_rows`]). `None`
    /// (the default) is INERT (no ceiling — pure `IntrinsicFill`). `Some(n)` caps
    /// the box at `n * `[resolved line box][`TextArea::row_box_height`]: past
    /// `max_rows` the box stops growing and the content scrolls vertically to
    /// keep the caret's line (or the current find match) in view.
    max_rows: Option<usize>,

    /// **Vertical placement of the paragraph BLOCK** inside a box taller than
    /// the content ([`TextAreaBuilder::vertical_align`]). Default
    /// [`VerticalAlign::Top`] — the historical top-anchored behavior, so a
    /// default area is BYTE-IDENTICAL (the pixel goldens stay green). `Center` /
    /// `Bottom` offset the shaped paragraph by `(box_h − content_h)/2` (resp.
    /// the full slack), clamped `≥ 0`, so a single line centers in a taller fill
    /// box and a multi-line block centers as one unit. The slack is measured
    /// against the CONTENT box — `bounds` minus the widget's `PADDING` insets —
    /// so the inset is honoured on both edges. Composes with the CARD-A
    /// `.max_rows` scroll: an overflowing
    /// (content taller than box) area has zero slack, so the offset is `0` and
    /// scrolling owns the vertical placement.
    vertical_align: VerticalAlign,
    /// **auto-focus-on-mount** ([`TextAreaBuilder::auto_focus`]). When `true`
    /// the area self-registers its canonical id via
    /// [`openapp_widget::WidgetArena::register_initial_focus`] in
    /// [`Widget::mount`]; the owning runtime grabs focus to it
    /// EXACTLY ONCE at the tail of the first layout pass. Default `false`.
    auto_focus: bool,
    /// **select-all-on-focus** ([`TextAreaBuilder::select_all_on_focus`]). When
    /// `true` the area selects its entire content on each `FocusGained` (native
    /// "tab into a field selects it" behavior); the selection spans newlines.
    /// Default `false`.
    select_all_on_focus: bool,
    /// The editor-ink part (caret, selection and find inks); see
    /// [`TextAreaBuilder::ink_style`].
    ink_style: openapp_widget::EditorInkStyle,
    /// **Findable opt-out (parity with `TextField::exclude_from_find`).** When
    /// `false` (via [`TextAreaBuilder::exclude_from_find`]) the
    /// [`Widget::register_findable`] / [`Widget::as_findable`] overrides
    /// short-circuit to `None` and [`Widget::find_participation`] reports
    /// `Excluded`, so ⌘F never targets this area. Default `true` (an area IS
    /// Findable). Mirrors `text_field.rs`.
    register_as_findable: bool,
    /// Current model-byte FindBar match. Its subscribed paint read owns damage.
    find_highlight: Signal<Option<core::ops::Range<usize>>>,
    /// The MODEL byte of a find match to keep scrolled into view. While
    /// `Some`, a `.max_rows`-capped area's [`Self::vscroll_offset`] reveals THAT
    /// line instead of chasing the caret — so `Findable::scroll_to` brings an
    /// off-screen match into the viewport without moving the edit caret. Cleared
    /// when the find highlight is cleared ([`Self::set_find_highlight_for_findable`]
    /// with `None`).
    // w7-15c — a Signal: the preparation reads it TRACKED, so a
    // `Findable::scroll_to` re-prepares the area and its follow reveals the
    // match (as a `Cell` nothing re-prepared a mounted area; only the detached
    // test harness, which prepared every frame, saw the reveal).
    find_reveal: Signal<Option<usize>>,
    /// A `.max_rows`-capped area's content extent (the shaped
    /// paragraph), published by the geometry preparation and committed by the
    /// declared viewport (read tracked there).
    text_extent: Signal<Size>,
    /// The `(caret model byte, pinned find match)` the viewport last
    /// revealed: the reveal fires on a CHANGE of it, never on every
    /// preparation, so a wheel scroll away from the caret line stays put.
    reveal_key: Cell<Option<crate::editor::reveal::RevealKey>>,
    /// Active context menu.
    #[allow(dead_code)]
    context_menu: Option<Box<dyn ContextMenuSource>>,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// Internal vertical scroll controller.
    scroll: Rc<ScrollController>,
    /// **The rect the declared viewport follows** (the logical
    /// content frame: paragraph-local, offset-free): the caret's line box at
    /// its glyph x, or a pinned find match's line. Written by
    /// [`Self::vscroll_offset`] on a CHANGE of the caret / find key; the
    /// declaration's `.follow` reads it tracked and the engine reveals it in
    /// the same frame (the geometry pass converges), chaining every enclosing
    /// viewport.
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    caret_follow: Signal<Option<Rect<openapp_geo::space::Content>>>,
    /// **The caret byte a POINTER placed** (a press):
    /// the preparation that sees the caret key change to it DISARMS the
    /// follow instead of arming it (the user put the caret where they can see
    /// it — nothing scrolls); the next key move arms it again.
    pressed_caret: Cell<Option<usize>>,
    /// **Style slots** — the ONE [`StyleSlots`] carrier (sibling of
    /// `TextField`). Each slot is
    /// `Option<Style>`; an unset slot falls back at paint time to the resolved
    /// frame palette (`from_text_field_palette(ctx.app_theme().text_field)`)
    /// via [`openapp_style::resolve_style_slots`], so a field overriding only
    /// one slot keeps a scope/theme-coherent remainder (dark mode stays
    /// coherent). Set via the [`Styleable`] builders
    /// on [`TextAreaBuilder`].
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). The LAYOUT reads the PRODUCED
    /// DISABLED bit through it (own input OR a disabled ancestor), so a
    /// disabled rung that changes the border / padding re-measures the box
    /// when an ancestor disables it. `None` until mounted (the own input then).
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,
    key_claim: MaybeSignal<crate::KeyClaim>,
    claimed_keys: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    submitted_keys: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    tab: TabKey,
    alt_enter_newline: bool,
    /// Phantom marker to bind `M` into the type without storing it
    /// (the model lives in the registry post-`register_text_model`).
    _phantom: core::marker::PhantomData<fn() -> M>,
    /// Shared observation Signal bundle. Cloned from the
    /// builder. See [`crate::editor::observation::EditorObservation`].
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// The spell-check pass driver — the installed provider, the
    /// squiggle spans the overlay paints, the generation guard, and the
    /// worker round-trip that lands a pass back on the main thread. Shared
    /// (`Rc`) with the handle so a handle-driven edit re-scans exactly like
    /// typing does.
    spell: Rc<crate::spell_runner::SpellRunner>,
    /// Read-only handle to the runtime's committed layout bounds.
    /// Shared with event, caret and accessibility consumers; paint never writes it.
    /// **The carving last PUBLISHED** ([`openapp_widget::Widget::accessibility_text`]):
    /// the runs split at the painted rows, so the carving depends on the wrap
    /// width. The inbound AT selection maps through THIS record — a position
    /// minted before a re-wrap names the rows it was minted on.
    ax_selection: crate::text_ax::SelectionMapping,
    layout_bounds: Rc<openapp_widget::GeometryBounds>,
    prepared_geometry: Rc<openapp_widget::PreparedGeometry<PreparedEditor>>,
    /// **C7 — drag-select in-flight flag.** `true` between a Left `MouseDown`
    /// (anchors a collapsed caret) and the matching `MouseUp`; gates `MouseMove`
    /// selection-extend (which carries no button state). See `text_field.rs`.
    selection: crate::editor::selection::SelectionModel<usize>,
    /// **C8 — multi-click gesture state.** The granularity the in-flight drag
    /// extends by (`Word` after a double-click, `Line` after a triple, `Char`
    /// for a plain drag) + the gesture's ORIGIN unit in model bytes — the
    /// clicked word/line a granular drag never deselects (native macOS
    /// drag-by-word/line).
    /// **Click tolerance**: a press released inside it is a click
    /// and never extends — see [`crate::editor::selection::ClickTolerance`].
    /// **ONE-SHOT: Shift+Enter submitted the widget**, fired with the text at
    /// submit time. A lazily-minted `Event<String>` slot
    /// shared (`Rc`) with the builder + every handle; minted by the
    /// builder's / handle's `submitted()`.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.

    /// **Stage B (caret-blink cost-completion)** — per-field cached
    /// `LaidOutParagraph` so a focus-gated caret-blink repaint (caret
    /// sliver only) is a cache HIT, not a fresh `from_simple_string`
    /// re-shape. Keyed on the displayed text + resolved color. See
    /// [`crate::field_paragraph_cache`].
    ///
    /// `Rc`-wrapped (C2) so the `'static` `CaretView::local_rect` resolver
    /// registered in `mount` can read the SAME cached paragraph
    /// the painter drew. `FieldParagraphCache` is interior-mutable, so shared
    /// `&self` access from paint and the closure is sound.
    paragraph_cache: Rc<crate::field_paragraph_cache::FieldParagraphCache>,

    /// The caret-bar FALLBACK height the PAINT path last resolved
    /// (the line box), stamped every paint frame.
    ///
    /// **Only the fallback.** Unlike `TextField`, a `TextArea` caret normally
    /// spans its own visual LINE BOX, measured off the shaped paragraph via
    /// [`openapp_text::LaidOutParagraph::line_box_for_byte`] — so it already
    /// tracks the resolved size the moment paint shapes at that size, on BOTH
    /// the draw and the damage side. This stamp feeds the `None` arm both sides
    /// fall back to (an unshaped / fontless host). It is stamped rather than
    /// recomputed for the same reason `TextField` stamps its own: the
    /// `CaretView::local_rect` resolver registered in `mount` is
    /// a `'static` closure that cannot borrow `&self`, has no theme, and so
    /// cannot re-resolve the size. Both sides reading ONE stamp is what keeps the
    /// drawn caret and the blink-damage sliver a single geometry even on the
    /// fallback path — a diverging height leaves stale caret pixels under partial
    /// repaint (the coherence contract documented on `caret_sliver_local_lined`).
    /// Seeded with the `DEFAULT_FONT_SIZE` line box, which is what a cold
    /// (un-painted) area would have drawn.
    caret_height: Rc<Cell<f32>>,
    /// The vertical-align content offset the PAINT path last resolved
    /// (`vertical_align.offset(box_h, content_h)`), stamped every paint frame so
    /// the hit-test ([`Self::content_pad_top`]) and the two `'static`
    /// `CaretView` resolvers ([`crate::editor::caret::caret_local_rect`] /
    /// [`crate::editor::caret::selection_local_rect`]) fold in the SAME offset the ink was
    /// drawn at. `Rc<Cell<f32>>` for the same reason [`Self::caret_height`] is:
    /// the resolvers are `'static` closures that cannot borrow `&self` and have
    /// no box height. Seeded `0.0` (the [`VerticalAlign::Top`] default) so a
    /// cold (un-painted) `Top` area is byte-identical.
    v_align_offset: Rc<Cell<f32>>,
    /// Owns the `text_area_bound` two-way binding effect (if any), so the
    /// reactive `signal → area` subscription is disposed exactly when this
    /// widget drops (dropping the [`EffectHandle`] tears it down). `None` for
    /// a plain `text_area(model)`. Never read — held only for its `Drop`.
    #[allow(dead_code)]
    _bound_effects: Vec<EffectHandle>,
}

/// Fluent builder for [`TextArea`].
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct TextAreaBuilder<M: TextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), handed to the built widget.
    ax: openapp_widget::AxDecl,
    model: openapp_text::SharedTextModel<M>,
    widget_id_cell: openapp_widget::IdPublication,
    caret: Signal<Option<Caret>>,
    placeholder: MaybeSignal<String>,
    paragraph_decorations: MaybeSignal<Option<openapp_paint::ParagraphDecorations>>,
    multi_cursor: bool,
    soft_wrap: bool,
    /// Opt-in grapheme fallback for tokens wider than the wrapping budget.
    overflow_wrap: openapp_text::OverflowWrap,
    /// The builder and every mounted edit surface share this permission owner.
    edit_gate: Rc<crate::editor::EditGate>,
    /// Max user-visible length in GRAPHEME CLUSTERS; plumbs verbatim into
    /// [`TextArea::max_length`]. `None` (default) = no limit. See
    /// [`Self::max_length`].
    max_length: Option<usize>,
    /// Spell-check opt-out; plumbs verbatim into [`TextArea::spellcheck`].
    /// Default `true`. FEATURE-FREE (present without `--features spellcheck`).
    /// See [`Self::spellcheck`].
    spellcheck: crate::SpellcheckConfig,
    /// Minimum reserved height in text ROWS; plumbs verbatim into
    /// [`TextArea::min_rows`]. `0` (default) = inert (pure `IntrinsicFill`).
    /// See [`Self::min_rows`].
    min_rows: usize,
    /// Maximum height in text ROWS; plumbs verbatim into [`TextArea::max_rows`].
    /// `None` (default) = inert (no ceiling). See [`Self::max_rows`].
    max_rows: Option<usize>,
    /// Vertical placement of the paragraph block in a box taller than the
    /// content; plumbs verbatim into [`TextArea::vertical_align`]. Default
    /// [`VerticalAlign::Top`] (inert / backward-compatible). See
    /// [`Self::vertical_align`].
    vertical_align: VerticalAlign,
    /// auto-focus-on-mount flag (default `false`). See [`Self::auto_focus`].
    auto_focus: bool,
    /// select-all-on-focus flag (default `false`). See
    /// [`Self::select_all_on_focus`].
    select_all_on_focus: bool,
    /// The editor-ink part, all-unset by default.
    ink_style: openapp_widget::EditorInkStyle,
    /// Findable opt-out flag, plumbed verbatim into the built
    /// [`TextArea::register_as_findable`]. Flipped `false` by
    /// [`Self::exclude_from_find`]. Default `true`.
    register_as_findable: bool,
    /// Three-way context-menu choice, resolved at [`Self::build`] time (so the
    /// default menu can read the resolved `read_only` flag). See
    /// [`crate::editor::caret_edit::ContextMenuChoice`].
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// The [`StyleSlots`] carrier written by the
    /// [`Styleable`] builders and moved verbatim into the built [`TextArea`].
    slots: StyleSlots<StyleProps>,
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,
    key_claim: MaybeSignal<crate::KeyClaim>,
    claimed_keys: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    submitted_keys: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    tab: TabKey,
    alt_enter_newline: bool,
    /// Observation Signal bundle.
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// The `submitted` one-shot slot, shared into the built widget + handles.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    /// Only `text_area_bound` installs a two-way binding effect. Holds the
    /// reactive `signal → area` effect that [`build`](Self::build) moves into
    /// the built [`TextArea`] so the binding lives exactly as long as the widget.
    bound_effects: Vec<EffectHandle>,
    /// The `text_area_bound` caller-owned value Signal the built area writes
    /// on every committed edit (see `TextArea::bound_value`).
    bound_value: Option<SignalBinding<String>>,
}

/// Construct a [`TextArea`] builder bound to `model`.
///
/// # Appearance
///
/// Like [`crate::text_field()`], this constructor leaves style slots unset.
/// Paint resolves them against the active frame's text-field palette, including
/// focus/disabled states. The area follows the current light/dark theme;
/// [`openapp_widget::Styled`] and the builder's style methods can override it.
pub fn text_area<M: TextModel + 'static>(model: M) -> TextAreaBuilder<M> {
    text_area_shared(openapp_text::SharedTextModel::new(model))
}

/// Build an editor observing shared model storage. Every managed edit updates this view and its peers automatically.
pub fn text_area_shared<M: TextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> TextAreaBuilder<M> {
    // `with_theme` C4: empty `StyleSlots` — no constructor seed. Unset slots
    // fall back at paint time to the resolved frame palette
    // (`from_text_field_palette(ctx.app_theme().text_field)`).
    // P1.8.4: seed observation bundle from model's initial state.
    //
    // **Phase 3.1 D2 BINDING.** Mirrors the TextField constructor —
    // `TextModel::len` returns `BytePos`; `text_slice` takes
    // `Range<BytePos>`. Inner `usize` extracted via `.0` only at the
    // boundary that publishes to the observation bundle (whose
    // `Signal<usize>` API is the pre-Phase-3.1 contract).
    let crate::editor::construction::ObservedModel {
        model: model_rc,
        caret: caret_binding,
        observation,
    } = crate::editor::construction::observe(model);
    TextAreaBuilder {
        actions: Rc::new(std::cell::OnceCell::new()),
        ax: openapp_widget::AxDecl::default(),
        model: model_rc,
        widget_id_cell: openapp_widget::IdPublication::new(),
        caret: caret_binding,
        placeholder: MaybeSignal::value(String::new()),
        paragraph_decorations: MaybeSignal::value(None),
        multi_cursor: false,
        soft_wrap: true,
        overflow_wrap: openapp_text::OverflowWrap::Normal,
        // New input capabilities default to their inert / backward-compatible
        // value so a default-constructed area is BYTE-IDENTICAL (the pixel
        // goldens stay green): no input gate, no length cap, spell-check ON.
        edit_gate: crate::editor::EditGate::new(),
        max_length: None,
        spellcheck: true.into(),
        // Row-sizing defaults are INERT (`0` / `None`) so a default-constructed
        // area keeps its pure `IntrinsicFill` fill-the-parent behavior BYTE-
        // IDENTICALLY (the pixel goldens stay green + un-re-blessed).
        min_rows: 0,
        max_rows: None,
        // Vertical placement defaults to `Top` (inert — the historical
        // top-anchored ink), so a default area is BYTE-IDENTICAL.
        vertical_align: VerticalAlign::Top,
        // Focus behaviors default OFF (inert — no auto-focus, no select-on-focus).
        auto_focus: false,
        select_all_on_focus: false,
        ink_style: openapp_widget::EditorInkStyle::new(),
        // Default Findable; opt out via `.exclude_from_find()` (TextField parity).
        register_as_findable: true,
        // Resolved at `build()` time so the default menu can read `read_only`.
        context_menu_binding: crate::context_menu::ContextMenuBinding::new(
            crate::editor::caret_edit::ContextMenuChoice::Default,
        ),
        // `with_theme` C4 — empty slots; unset slots fall back to the resolved
        // frame palette at paint time.
        slots: StyleSlots::default(),
        // P3.7b — disabled defaults to static-false.
        submit_focus: MaybeSignal::value(openapp_widget::SubmitFocus::Keep),
        submit_key: MaybeSignal::value(openapp_widget::SubmitKey::ShiftEnter),
        key_claim: MaybeSignal::value(crate::KeyClaim::Observe),
        claimed_keys: Rc::new(crate::lazy_event::LazyEvent::new()),
        submitted_keys: Rc::new(crate::lazy_event::LazyEvent::new()),
        tab: TabKey::Insert,
        alt_enter_newline: false,
        // P3.7.6 — default `None`: widget skipped from AT tree until
        // the user opts in via `TextAreaBuilder::accessibility`.
        observation,
        submitted: Rc::new(crate::lazy_event::LazyEvent::new()),
        // Only `text_area_bound` installs a two-way binding effect.
        bound_effects: Vec::new(),
        bound_value: None,
    }
}

/// Construct a multi-line text area with **two-way reactive binding** to a
/// `Signal<String>`: the area shows the signal's value, user edits write back to
/// the signal, and external writes to the signal update the area.
///
/// Sibling of [`crate::text_field_bound`] — the `Signal`-first constructor for
/// callers who want a bound multi-line input without hand-wiring an
/// [`EditHistory<openapp_text::GapBuffer>`] model plus a write-back effect. The binding
/// round-trips multi-line (`\n`-bearing) text verbatim.
///
/// # Reconciliation
///
/// - **edit → signal:** every user edit writes the new text back to `value`,
///   guarded so writing the same text is a no-op. Wired through the area's
///   `text_signal()` (published at the single commit convergence point
///   `TextArea::publish_observation`) — the committed text is STATE.
/// - **signal → area:** a reactive [`openapp_signals::root_effect`]
///   subscribed to `value` pushes external writes into the area via a handle,
///   guarded so it never re-applies text already shown. The two guards together
///   make the binding cycle-free.
/// - **caret:** an external write clamps the caret to the end of the new text
///   (the existing [`TextAreaHandle::set_text`] behavior).
///
/// # Repaint threading
///
/// TextArea preparation and paint observe `render_version`, the published
/// revision of the authoritative TextModel. [`TextAreaHandle::set_text`] routes
/// through `publish_observation`, which updates that revision when the model
/// changes; the binding effect needs no separate repaint trigger.
///
/// # Effect lifetime
///
/// The binding's reactive effect is homed in the never-swept default scope via
/// `root_effect` (a scope-owned `effect` would be swept when the transient
/// body-build scope unwinds — before the first frame — so the binding would
/// silently never run). Its handle is owned by the returned widget, so it lives
/// exactly as long as the area and is disposed when the area drops.
///
/// ```ignore
/// use openapp::prelude::*;
/// let notes = Signal::new("first line\nsecond line".to_string());
/// let area = text_area_bound(notes).placeholder("Notes").build();
/// // Typing in `area` updates `notes`; `notes.set(..)` updates `area`.
/// ```
pub fn text_area_bound(
    value: impl Into<SignalBinding<String>>,
) -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>> {
    let value: SignalBinding<String> = value.into();
    let mut builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(
        value.peek(),
    )));
    builder.bound_value = Some(value.clone());
    let handle = builder.handle();
    let sync = crate::editor::binding::external(value.clone(), handle);
    builder.bound_effects = vec![sync];
    builder
}

/// `with_theme` C4 — the shared [`Styleable`] surface replaces the deleted
/// inherent `style` / `focus_style` / `disabled_style` builders. `hover_style`
/// / `active_style` are inert for the text family.
impl<M: TextModel + 'static> Styleable for TextAreaBuilder<M> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    fn supports(&self, target: StyleTarget) -> bool {
        crate::text_field::text_family_supports(target)
    }
}

impl<M: TextModel + 'static> TextAreaBuilder<M> {
    /// Override shaping decorations with uniform font-derived paragraph strokes.
    /// `Some` supports independent underline/strike and double/accounting modes.
    /// `None` (the default) retains the inherited `Styled::text_decoration`.
    /// Strokes share the text's origin, scrolling, content insets and viewport clip;
    /// placeholders are not decorated. This does not alter text or caret geometry.
    pub fn paragraph_decorations(
        mut self,
        value: impl Into<MaybeSignal<Option<openapp_paint::ParagraphDecorations>>>,
    ) -> Self {
        self.paragraph_decorations = value.into();
        self
    }

    /// Set placeholder ghost-text shown when the model is empty.
    pub fn placeholder(mut self, placeholder: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Enable multi-cursor mode. Default: `false`.
    pub fn multi_cursor(mut self, enable: bool) -> Self {
        self.multi_cursor = enable;
        self
    }

    /// Enable / disable soft-wrap. Default: `true`.
    pub fn soft_wrap(mut self, enable: bool) -> Self {
        self.soft_wrap = enable;
        self
    }

    /// **Read-only viewer mode.** When `true` the area DISPLAYS its content and
    /// still takes focus, moves the caret, extends selections, and answers Copy
    /// (Cmd/Ctrl+C) / Select-All (Cmd/Ctrl+A) — but every edit-producing USER input is
    /// blocked: typing, Backspace/Delete, Enter (the multi-line newline insert),
    /// Cut (Cmd/Ctrl+X), Paste (Cmd/Ctrl+V), the IME commit path, and undo/redo (Cmd/Ctrl+Z /
    /// Cmd/Ctrl+Y). The default right-click menu drops its Cut / Paste rows and keeps
    /// Copy / Select-All; the spell-correction rows are suppressed too (applying
    /// a suggestion would mutate the model), though a read-only area still shows
    /// squiggles — its text is real and readable, so the pass runs; only the
    /// correcting is blocked.
    ///
    /// This is a UI-INPUT gate, **not** a lock: programmatic
    /// [`TextAreaHandle`] edits (`set_text` / `replace` / `insert` / `clear`)
    /// remain fully live, mirroring [`crate::code_area::CodeArea::read_only`] and
    /// [`crate::text_field::TextField`].
    ///
    /// Distinct from [`Self::disabled`], which greys the area out and blocks ALL
    /// interaction including focus and selection. Default: `false`.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_read_only(read_only.into());
        self
    }

    /// Wrap overlong tokens at grapheme boundaries when soft wrapping is enabled.
    /// Default `OverflowWrap::Normal` preserves word overflow. Selection and clipboard
    /// retain the original text; no separators are inserted into the model.
    /// Combine with `max_rows(Some(n))` for a bounded, vertically scrollable area.
    pub fn overflow_wrap(mut self, policy: openapp_text::OverflowWrap) -> Self {
        self.overflow_wrap = policy;
        self
    }

    /// **Cap the area's user-visible length**, counted in **grapheme clusters**
    /// across newlines (so one emoji / flag / ZWJ sequence / combining sequence
    /// counts as exactly ONE unit, never its byte or code-point count; a newline
    /// is one cluster).
    ///
    /// The cap is enforced on USER input:
    ///
    /// - Typing at the limit is a no-op; Enter at the limit inserts no newline.
    /// - A paste / multi-grapheme insert that would overflow is TRUNCATED to the
    ///   largest whole-grapheme prefix that fits (never split mid-cluster), not
    ///   rejected wholesale.
    /// - A selection-replace respects the NET length: the graphemes the replaced
    ///   selection frees are returned to the budget.
    /// - A `multi_cursor(true)` batch is capped UNIFORMLY: the typed text is
    ///   truncated to `floor(budget / N)` clusters so N simultaneous inserts stay
    ///   within the cap.
    ///
    /// Typing routes through `Self::insert_at_caret` and paste through
    /// `crate::editor::clipboard::paste` (which funnels into the same chokepoint). **IME input
    /// is capped too**, but at a different chokepoint: an inline-IME commit
    /// mutates through the registry adapter (`SharedModelAdapter::replace`, driven by
    /// `runtime::dispatch_ime_commit`), not through `insert_at_caret`, so the same
    /// grapheme cap is re-applied there. An over-cap commit truncates exactly like
    /// a paste. **IME edge (documented, by design):** the pre-edit *composition*
    /// is NOT capped as it grows — a composition can transiently render more
    /// clusters than the cap — because truncating a live composition would desync
    /// the IME's marked range against the model; the cap is applied when the
    /// composition **commits**, so the settled model never exceeds `max_length`.
    ///
    /// Programmatic [`TextAreaHandle`] edits (`set_text` / `replace` / `insert`)
    /// are **not** capped — they are trusted, mirroring the HTML `maxlength`
    /// attribute (which limits typing / paste / IME, not the value a script
    /// assigns). Default: **no limit**.
    pub fn max_length(mut self, max: usize) -> Self {
        self.max_length = Some(max);
        self
    }

    /// Refuse whole user edits exceeding the resulting UTF-8 byte budget.
    /// Existing initial source is retained; decreasing over-limit edits remain
    /// available. The legacy max_length cap still truncates graphemes if also
    /// selected. IME preedit/commit is admitted before materialization; ordinary
    /// paste and checked writes during composition refuse until it finishes.
    /// Trusted handles/raw shared models bypass this view-local policy; use
    /// replace_checked/set_text_checked for checked programmatic writes.
    pub fn max_utf8_bytes(self, max: usize) -> Self {
        self.edit_gate.max_utf8_bytes.set(Some(max));
        self
    }

    /// **Opt out of spell-checking** for this area. Default: `true` (an area
    /// respects an installed spell-check provider). Setting `false` gates BOTH
    /// halves of the feature: the per-field squiggle pass is never run (no
    /// misspelled spans are produced) AND the right-click correction menu shows
    /// only the default editable rows (no suggestion / Add / Ignore rows). A
    /// multi-line area has no `password` mode (unlike `TextField`), so this is its
    /// only per-area spell gate.
    ///
    /// The field and this builder are FEATURE-FREE: they exist and compile
    /// without `--features spellcheck`. Only the `spellcheck`-gated squiggle pass
    /// reads the flag.
    pub fn spellcheck(self, spellcheck: impl Into<crate::SpellcheckConfig>) -> Self {
        crate::editor::spell::configure(self, spellcheck)
    }

    /// **Reserve at least `rows` text ROWS of HEIGHT.** `0` (the default) is inert
    /// — the area keeps the pure [`IntrinsicFill`] fill-the-parent-box behavior it
    /// has always had. A non-zero value floors the box at `rows *`
    /// `resolved_font_size`` * line_height`: a
    /// `min_rows(5)` area is at least 5 lines tall even when its content (or the
    /// parent's free space) is shorter, so a 3-line body still reserves 5 rows.
    ///
    /// # How it coexists with `IntrinsicFill`
    ///
    /// Unlike a fixed `Renderable::layout` size, this rides
    /// [`Widget::layout_style`] as a
    /// `min_height` clamp the reconciler stamps onto this leaf's Taffy
    /// `min_size.height` (composed with the reconciler's content floor). Declaring
    /// a definite min on the parent's MAIN axis (height in a `Column`) also stops
    /// the flex-grow fill, so the box sits AT the floor rather than absorbing all
    /// the parent's free height — this is what makes a `min_rows` area "reserve N
    /// rows" instead of filling its panel. In a `Row` (height is the CROSS axis)
    /// the width still fills. See [`Self::max_rows`] for the ceiling.
    ///
    /// [`IntrinsicFill`]: openapp_widget::TaffyStyleContribution::IntrinsicFill
    pub fn min_rows(mut self, rows: usize) -> Self {
        self.min_rows = rows;
        self
    }

    /// **Cap the box at `rows` text ROWS of HEIGHT** (`Some(n)`), or lift the cap
    /// (`None`, the default). With a cap the box grows to fill its parent's free
    /// height only up to `n *`
    /// `resolved_font_size`` * line_height`; past
    /// that the box stops and the over-tall content scrolls inside the viewport.
    /// The capped area supports wheel scrolling and follows keyboard caret
    /// navigation. So `max_rows(Some(4))` on a 10-line body is 4 rows tall.
    ///
    /// Rides [`Widget::layout_style`] as a
    /// `max_height` clamp on this leaf's Taffy `max_size.height`, coexisting with
    /// [`IntrinsicFill`](openapp_widget::TaffyStyleContribution::IntrinsicFill).
    /// A `max_rows` BELOW a set [`Self::min_rows`] is overridden by the floor
    /// (Taffy resolves min over max).
    pub fn max_rows(mut self, rows: Option<usize>) -> Self {
        self.max_rows = rows;
        self
    }

    /// Set the **vertical placement of the paragraph block** inside a box taller
    /// than the content. Default [`VerticalAlign::Top`] — the historical
    /// top-anchored ink (a default area is byte-identical).
    ///
    /// A base `TextArea` is [`IntrinsicFill`](openapp_widget::TaffyStyleContribution::IntrinsicFill):
    /// it takes its height from the parent, so a short body in a tall panel
    /// leaves empty space that `Top` puts entirely BELOW the text. `Center`
    /// splits that space evenly (the shaped paragraph is offset by
    /// `(box_height − content_height)/2`, clamped `≥ 0`); `Bottom` puts it all
    /// above. A single line centers within a taller box, and a multi-line block
    /// centers as one unit. The caret / selection / hit-test all shift by the
    /// same offset, so nothing drifts from the drawn ink.
    ///
    /// Composes with `.max_rows(..)`: an area whose content overflows the cap
    /// has no slack, so the vertical-align offset is `0` and the CARD-A scroll
    /// owns the vertical placement.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::{text_area, VerticalAlign};
    /// // Center a chromeless composer field's text in a taller send-button row.
    /// let _w = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
    ///     .vertical_align(VerticalAlign::Center);
    /// ```
    pub fn vertical_align(mut self, align: VerticalAlign) -> Self {
        self.vertical_align = align;
        self
    }

    // `line_height` is `Styled::line_height` (openapp-widget/src/styled.rs) — the
    // inherent copy that shadowed the trait method was removed (no informal style
    // builders; the MULTIPLIER callout + dev advisory live on the trait).

    /// **Focus this area automatically when the window first mounts.** When
    /// `true` the area self-registers a one-shot initial-focus request via
    /// [`openapp_widget::WidgetArena::register_initial_focus`] from its
    /// [`Widget::mount`] hook; the owning runtime honors it
    /// EXACTLY ONCE at the tail of the first [`openapp_widget::Runtime::layout`]
    /// pass — so the area is focused after one frame without any event-time
    /// `request_focus` (which needs an `&mut EventCtx` unavailable at mount).
    ///
    /// One-shot: a re-layout does NOT re-grab focus, so it never fights a user
    /// who has since tabbed away. Default: `false`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::text_area;
    /// let _w = text_area(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
    /// ```
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// **Select the whole content each time the area gains focus** (native "tab
    /// into a field selects its text" behavior). When `true` a
    /// `UiEvent::FocusGained` selects `0..content` on the bound caret — the
    /// selection spans newlines across the whole multi-line document. Default:
    /// `false` (focus places a collapsed caret, preserving any prior selection).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::text_area;
    /// let _w = text_area(EditHistory::new(openapp_text::GapBuffer::from("preset\nlines")))
    ///     .select_all_on_focus(true);
    /// ```
    pub fn select_all_on_focus(mut self, select: bool) -> Self {
        self.select_all_on_focus = select;
        self
    }

    /// **The editor-ink part** — the caret, the selection band and the current
    /// find-match band, each a colour that may name a theme role. Unset fields
    /// keep the theme-derived inks: the caret in the text colour, the
    /// selection and find bands in the theme's selection and find inks. A
    /// field bound to a `Signal` repaints when it changes.
    pub fn ink_style(mut self, style: EditorInkStyle) -> Self {
        self.ink_style = style;
        self
    }

    /// Focus policy after Shift+Enter submission; defaults to Keep.
    pub fn submit_focus(
        mut self,
        policy: impl Into<MaybeSignal<openapp_widget::SubmitFocus>>,
    ) -> Self {
        self.submit_focus = policy.into();
        self
    }

    /// Which keystroke submits. Defaults to
    /// [`openapp_widget::SubmitKey::ShiftEnter`]; opt in to
    /// [`openapp_widget::SubmitKey::Enter`] for Enter-to-submit. Accepts a live
    /// signal.
    pub fn submit_key(mut self, key: impl Into<MaybeSignal<openapp_widget::SubmitKey>>) -> Self {
        self.submit_key = key.into();
        self
    }

    /// Claim unmodified keys before editing. Modifier chords keep the native
    /// editing path unless the claim declares them through
    /// [`KeyClaim::with_shortcuts`](crate::KeyClaim::with_shortcuts); active IME
    /// composition always does.
    pub fn keys(mut self, keys: impl Into<MaybeSignal<crate::KeyClaim>>) -> Self {
        self.key_claim = keys.into();
        self
    }
    /// One-shot event for each key the reactive [`Self::keys`] claim consumed.
    pub fn key_claimed(&self) -> Event<openapp_widget::KeyEvent> {
        self.claimed_keys.get()
    }
    /// Whether a plain Tab is an editing key here (default `true`: Tab inserts
    /// a tab character and Shift+Tab moves focus backward, the multi-line
    /// contract in the [`TextArea`] docs). `false` makes Tab a focus key as in
    /// a single-line field — a notes field in a form. Ctrl+Tab and
    /// Ctrl+Shift+Tab move focus either way.
    pub fn wants_tab(mut self, wants: bool) -> Self {
        self.tab = if wants { TabKey::Insert } else { TabKey::Focus };
        self
    }
    /// Tab reaches this area's dispatch but is not an edit, so it bubbles to the
    /// host: a spreadsheet's multi-line cell editor commits on Tab.
    pub(crate) fn tab_bubbles(mut self) -> Self {
        self.tab = TabKey::Bubble;
        self
    }
    /// Insert a hard line break on Alt+Enter independently of submission policy.
    pub fn alt_enter_newline(mut self, enabled: bool) -> Self {
        self.alt_enter_newline = enabled;
        self
    }
    /// Accepted Enter submission with its modifiers, for directional navigation.
    pub fn submitted_key(&self) -> Event<openapp_widget::KeyEvent> {
        self.submitted_keys.get()
    }

    /// Submit the current source under the configured Enter policy.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// Opt this area OUT of the Findable registry: its
    /// [`Widget::as_findable`] overrides return
    /// `None` and [`Widget::find_participation`] reports `Excluded`, so the
    /// ⌘F focus-drain's `is_widget_findable` gate reports `false` and a
    /// page-wide find never surfaces or targets this area. Used for an editor
    /// embedded inside the find bar's own chrome so it does not clobber the
    /// find target onto itself. Default (without this call) a `TextArea` IS
    /// Findable. Mirrors [`crate::TextField`]'s `exclude_from_find`.
    pub fn exclude_from_find(mut self) -> Self {
        self.register_as_findable = false;
        self
    }

    /// Set the reactive disabled flag.
    ///
    /// Sibling of [`crate::TextFieldBuilder::disabled`]. Default
    /// `MaybeSignal::value(false)`. Pass any `bool`, `Signal<bool>`,
    /// or `MaybeSignal<bool>` (via `From` impls). When `true` the
    /// [`Self::disabled_style`] overlay applies on every paint pass.
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_disabled(disabled.into());
        self
    }

    /// Construct a [`TextAreaHandle`] sharing the builder's bound
    /// model.
    ///
    /// Mirrors [`crate::TextFieldBuilder::handle`]; called BEFORE
    /// `.build()` so the resulting handle survives builder consumption.
    /// See [`crate::TextFieldHandle`] for canonical rustdoc on
    /// cleanup-semantic ("works-with-stale-state"), clone semantics,
    /// and `widget_id()` lifecycle.
    pub fn handle(&self) -> TextAreaHandle<M> {
        TextAreaHandle {
            actions: Rc::clone(&self.actions),
            refusal: self.edit_gate.refusal.read_only(),
            spellcheck: self.spellcheck.clone().into_binding(),
            inner: self.model.clone(),
            widget_id_cell: self.widget_id_cell.clone(),
            caret: self.caret.clone(),
            submitted: Rc::clone(&self.submitted),
            context_menu_activated: self.context_menu_binding.activated_slot(),
            context_menu_owner: Rc::downgrade(&self.context_menu_binding),
            observation: Rc::clone(&self.observation),
        }
    }

    /// Finalize into a [`TextArea<M>`].
    pub fn build(self) -> TextArea<M> {
        // api-h3 W: the context-menu attach reads this probe before mount.
        openapp_widget::__private::register_widget_probes::<TextArea<M>>();
        // p61-02: seed the fire-on-text-CHANGED guard with the model's
        // initial plaintext (reads the canonical text the same way
        // `publish_observation` does: BytePos arithmetic, `.0` boundary).

        // p6-08: the spell-check pass driver. Its text thunk snapshots exactly
        // the string the spans index into (the `Findable` plaintext), so a span
        // offset means the same thing to the scan, the overlay, and the menu.
        // Built AHEAD of the menu block (A4-02) so the edit core shares the SAME
        // `SpellRunner` the widget body owns (a menu edit invalidates squiggles).
        let edit_core = crate::editor::construction::ModelState::new(
            crate::editor::construction::ModelView {
                model: self.model.clone(),
                caret: self.caret.clone(),
                gate: Rc::clone(&self.edit_gate),
            },
            crate::editor::construction::EditPolicy {
                password: false,
                single_line: false,
                max_length: self.max_length,
            },
            crate::pseudo_state_paint::resolve_declared_for_layout(
                &openapp_style::ComputedStyle::root_default(),
                &self.slots,
            )
            .text_transform,
            self.spellcheck.clone(),
        )
        .bound(self.bound_value.clone(), None)
        .finish(&self.actions);
        let spell = Rc::clone(&edit_core.spell);
        // A4-02: the per-instance paint cache is `Rc`-shared so the default
        // context menu's edit core reads the SAME painted geometry the widget
        // body draws. Built here (ahead of the struct literal) so both the menu
        // closures and the struct body reference ONE cache.
        // tt-3: the cache owns the display fold. Seeded against the root
        // cascade (the local property, else none); every layout / geometry pass
        // re-stamps it against the live cascade.
        // Seeds only (layout / geometry preparation re-stamp them from the live
        // cascade): the declaration through the one resolver over the root
        // cascade.
        let seed = crate::pseudo_state_paint::resolve_declared_for_layout(
            &openapp_style::ComputedStyle::root_default(),
            &self.slots,
        );
        let paragraph_cache = Rc::clone(&edit_core.cache);
        // A4-02: the shared editing surface the framework-default context menu's
        // Cut / Copy / Paste / Select-All rows drive (see [`crate::editor::ModelEditor`]).
        // Its `Rc` fields clone the SAME cells the struct body owns, so a menu
        // edit and a keyboard edit converge on one model + caret.

        // Resolve the three-way context-menu choice HERE (not in the factory) so
        // the default menu can read the builder's resolved `read_only` flag and
        // drop its Cut / Paste rows. A `Custom` menu is passed through untouched.
        let context_menu = crate::editor::construction::default_menu(&edit_core);
        // The menu closures hold their own `Rc` clones; a custom / no menu
        // simply leaves the core unused.
        // Shared with keyboard and handles below.
        // CARD A7 / w5-172 — the caret-height line-box seed: the default size's
        // line box under the one line-height rule (role `ProseEditor`).
        let caret_seed = crate::typography::line_box(
            &seed,
            openapp_style::defaults::LineBoxRole::ProseEditor,
            TextArea::<M>::DEFAULT_FONT_SIZE,
        );
        TextArea {
            actions: edit_core,
            ax: self.ax,
            sizing: openapp_widget::LayoutStyle::default(),
            model: self.model,
            caret: self.caret,
            primary_selection: RefCell::new(None),
            widget_id_cell: self.widget_id_cell,
            placeholder: self.placeholder,
            paragraph_decorations: self.paragraph_decorations,
            multi_cursor: self.multi_cursor,
            soft_wrap: self.soft_wrap,
            overflow_wrap: self.overflow_wrap,
            // New input capabilities plumb from the builder verbatim.
            max_length: self.max_length,
            // Row-sizing clamps plumb verbatim.
            min_rows: self.min_rows,
            max_rows: self.max_rows,
            // Focus behaviors plumb verbatim.
            auto_focus: self.auto_focus,
            select_all_on_focus: self.select_all_on_focus,
            ink_style: self.ink_style,
            register_as_findable: self.register_as_findable,
            find_highlight: Signal::new(None),
            find_reveal: Signal::new(None),
            text_extent: Signal::new(Size::default()),
            reveal_key: Cell::new(None),
            context_menu,
            context_menu_binding: Rc::clone(&self.context_menu_binding),
            scroll: Rc::new(ScrollController::new()),
            mounted: Rc::new(Cell::new(None)),
            caret_follow: Signal::new(None),
            pressed_caret: Cell::new(None),
            // `with_theme` C4 — move the StyleSlots carrier verbatim.
            slots: self.slots,
            effects: openapp_widget::SurfacePaintState::default(),
            // P3.7b — disabled flag plumbs from the builder verbatim.
            // w5-42 — the SAME mount-bound bits the observation derives
            // `has_focus` from (one source, bound once at mount).
            node_states: self.observation.node_states.clone(),
            submit_focus: self.submit_focus,
            submit_key: self.submit_key,
            key_claim: self.key_claim,
            claimed_keys: self.claimed_keys,
            submitted_keys: self.submitted_keys,
            tab: self.tab,
            alt_enter_newline: self.alt_enter_newline,
            // P3.7.6 — accessibility opt-in plumbs from the builder
            // verbatim. Default `None` ⇒ widget skipped from AT tree.
            _phantom: core::marker::PhantomData,
            observation: self.observation,
            // p6-08: eager squiggle source + worker inbox + generation counter.
            spell,
            // p6-09: no provider/store installed by default; bounds unset.
            ax_selection: Default::default(),
            layout_bounds: Rc::new(openapp_widget::GeometryBounds::default()),
            prepared_geometry: Rc::new(openapp_widget::PreparedGeometry::default()),
            selection: crate::editor::selection::SelectionModel::default(),
            // p61-02: change handler + fire-on-text-changed guard.
            submitted: Rc::clone(&self.submitted),
            paragraph_cache,
            // Seeded with the default-font line box under the one line-height
            // rule (a carried line height, else the editors' declared 1.4);
            // `paint` re-stamps the fully-resolved fallback on the first frame.
            caret_height: Rc::new(Cell::new(caret_seed)),
            // Vertical placement of the paragraph block; `Top` is inert.
            vertical_align: self.vertical_align,
            // Seeded `0.0` (the `Top` default): a cold un-painted `Top` area
            // folds no vertical offset. `paint` re-stamps the resolved offset.
            v_align_offset: Rc::new(Cell::new(0.0)),
            // Owns the `text_area_bound` two-way binding effect (if any) so the
            // reactive `signal → area` subscription is disposed when the widget
            // drops. `None` for a plain `text_area(model)`.
            _bound_effects: self.bound_effects,
        }
    }
}

impl<M: TextModel + 'static> TextArea<M> {
    /// The declared layout style with the `min_rows` / `max_rows` height
    /// clamps (`row_h` × the row count), their padding bands resolved against
    /// `spacing`.
    fn rows_layout_style(
        &self,
        spacing: &openapp_style::SpacingScale,
        row_h: f32,
    ) -> openapp_widget::LayoutStyle {
        crate::editor::metrics::rows(
            openapp_widget::Sizable::into_layout_style(self),
            self.min_rows,
            self.max_rows,
            row_h,
            || self.content_insets(spacing).vertical(),
        )
    }

    /// The border and padding bands, read for layout through the one resolver:
    /// the declaration over the stock field frame (its border width, the stock
    /// padding from `spacing`), in the live focus / disabled state.
    fn content_insets(&self, spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
        // The PRODUCED DISABLED bit (card `w3-03`: a disabled ancestor too),
        // read through the node's state signal so a flip re-measures; the own
        // input only before mount.
        // w5-42 — the node's PRODUCED bits (focus and disabled, card `w3-03`:
        // a disabled ancestor too) through the SAME `text_family_states`
        // mapping paint resolves with, read through the mount-bound state
        // signal so a flip re-measures. Before mount: the own disabled input,
        // unfocused.
        let states = self.node_states.get().map_or_else(
            || PseudoStates::new().with_disabled(!self.actions.gate.permits_input()),
            |bits| {
                crate::pseudo_state_paint::text_family_states(
                    crate::pseudo_state_paint::PseudoStateRead::from_bits(bits),
                )
            },
        );
        let stock = StyleSlots::<Style>::default().with_base_fallback(
            &Style::default()
                .with_border(openapp_style::Border::new(
                    openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH,
                    openapp_style::BorderStyle::Solid,
                    openapp_paint::Color::default(),
                ))
                .with_padding(Self::stock_padding(spacing)),
        );
        let resolved = openapp_style::resolve_style_slots_for_layout(
            &crate::typography::padding_cascade(spacing),
            &self.slots,
            &stock,
            AccessibilityPreferences::default(),
            states,
        );
        openapp_geo::BoxInsets::new(resolved.declared_border().insets(), resolved.padding)
            .combined()
    }
    fn resolved_padding(&self) -> Insets {
        // Unprepared (never mounted): the stock ramp's padding.
        let insets = self.prepared_geometry.peek().map_or_else(
            || self.content_insets(&openapp_style::SpacingScale::baseline()),
            |p| p.insets,
        );
        self.layout_bounds
            .get()
            .map_or(insets, |b| insets.bounded(b.size))
            .edges()
    }

    fn prepare_text_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: Rect<Committed>,
    ) {
        let _ = self.observation.publication.render_revision_signal().get();
        let _ = self.caret.get();

        // P3.7b M2 — read pseudo-state bits from the arena sidecar.
        // **Class E #18 closure (TextArea half — sibling of TextField).**
        // Pre-P3.7b this body constructed `PseudoStates` with
        // `disabled: false` HARDCODED at line 594. The DISABLED bit is the
        // runtime's (card w3-05), so the `disabled_style` overlay paints for
        // an own disable and an inherited one alike.
        //
        // SA31: resolve cascade so the widget background + text color
        // come from `TextFieldTheme::light()` (or whatever user
        // override). Pre-SA31 the body painted only a paragraph — no
        // widget background — and skipped paint entirely when text was
        // empty.
        // P3.5.7 — focus from arena's `pseudo::FOCUS` bit; sibling of
        // the TextField paint body. See canonical rustdoc at
        // `text_field.rs::TextField::paint` for the user-visible-bug
        // rationale (caret-painted-on-unfocused-widget). The
        // pseudo::FOCUS bit is maintained by the runtime's focus-event
        // dispatch (`runtime.rs:2269 + 2287`).

        // P3.7b M1 — read accessibility prefs through P3.6's auto-
        // tracking pipeline. `.get()` (NOT `.peek()`) so text_scale
        // writes re-cascade this widget on the next frame.

        // `with_theme` C4 — resolve the area's final style through the ONE
        // shared substrate (`openapp_style::resolve_style_slots`), sibling of
        // `TextField::paint`. The frame-palette `fallback` is built from the
        // resolved `ctx.app_theme.text_field` sub-theme, which already
        // carries the correct light-vs-dark palette (resolved ONCE at the
        // `Runtime::subscribe_theme` ingestion edge, p57-04) — this REPLACES
        // the pre-C4 `theme_default_styles && is_dark()` swap that
        // reconstructed a fresh `TextFieldTheme::dark()`. Per-slot each style
        // is `self.slots.X.or(fallback.X)`: an unset slot falls back to the
        // mode-correct palette so an area overriding ONLY `focus` keeps a
        // theme-coherent `base` (SPEC §Q9 / §Breaking B7 — the dark-mode fix).
        // The text family passes `engaged = None` and hardcodes `hover = false`
        // / `active = false` (P3.3 binding contract).
        // `style-one-storage` — the declared base (properties and `.style(..)`)
        // over the default pack (with the cascade's stock padding under its
        // base), the state slots over it: a state slot beats the resting
        // property, an unset slot lets it stand.
        let fallback = openapp_style::defaults::text_field_slots(ctx.app_theme).with_base_fallback(
            &Style::default().with_padding(Self::stock_padding(&ctx.theme.spacing)),
        );
        let crate::editor::metrics::EditorStyle {
            computed,
            focused: is_focused,
        } = crate::editor::metrics::style(ctx, ctx.theme, &self.slots, &fallback);
        let content_insets = openapp_geo::BoxInsets::new(
            computed.declared_border().insets(),
            openapp_geo::ContentInsets::new(computed.padding).edges(),
        )
        .combined()
        .bounded(bounds.size);
        let padding = content_insets.edges();

        // Stamp the resolved caret-bar FALLBACK height for this frame so the
        // `CaretView::local_rect` resolver (the blink-damage sliver + the IME
        // candidate-window anchor) falls back to the SAME bar the paint body
        // below falls back to. Those are `'static` closures with no theme — they
        // cannot re-resolve the size themselves. On the normal path both sides
        // instead measure the caret's own line box off the shaped paragraph, so
        // both already track the resolved size.
        let caret_fallback_height = self.line_box(&computed, computed.font_size);
        self.caret_height.set(caret_fallback_height);

        // Post-SA28: model lives in shared `openapp_text::SharedTextModel<M>` regardless
        // of arena registration state.
        //
        // SA65 — split the text computation so we can detect "truly
        // empty model" (no text content, no placeholder) versus
        // "showing placeholder" versus "non-empty". Pre-SA65 the body
        // collapsed placeholder + model-text into a single `text` and
        // early-returned when both were empty — that path bypassed
        // caret rendering entirely, so a focused empty TextArea showed
        // ZERO caret pixels. Post-SA65 the empty-model branch still
        // paints the caret (if installed + visible) so an editor with
        // an empty buffer still surfaces the blinking cursor.
        // tt-3: resolve the display fold (local `text_transform`, else the
        // cascade) and shape the display of the model's CURRENT text through
        // the cache's map — the one map the caret / selection / hit-test / IME
        // paths cross. The placeholder is NEVER mapped (it is not model text);
        // it shows under the same case fold (placeholder-transform).
        self.stamp_display_fold(ctx.theme);
        let map = self.paragraph_cache.display_map(&self.model);
        let placeholder_text = self.placeholder.get();
        let placeholder = self.paragraph_cache.placeholder_display(&placeholder_text);
        let display = crate::editor::metrics::display_text(map.display(), &placeholder);
        let (text, is_truly_empty, showing_placeholder) =
            (display.text, display.truly_empty, display.placeholder);

        // Lay out the paragraph even when the model + placeholder are
        // both empty so `caret_rect(0)` can synthesise a sensible empty
        // caret rect (the `text_len == 0` branch at
        // `crates/openapp-text/src/paragraph.rs:356-359` returns
        // `(0, 0, 0, line_height)`).
        //
        // **Line-break rendering (hard `\n` + soft wrap).** The base
        // `TextArea` shapes its paint paragraph through the MULTI-LINE
        // shaper [`TextLayoutEngine::layout`] — NOT `from_simple_string`.
        // `from_simple_string` collapses every `\n` to a space and shapes
        // one line at infinite width (its v0.1 single-line contract, kept
        // for `TextField`), so an editor rendered ALL content as one
        // unwrapped line. `engine.layout(text, style, shape_width)` honors
        // hard `\n` breaks and — when `soft_wrap` — wraps at the content
        // width. `shape_width = soft_wrap ? bounds.width : INFINITY`
        // mirrors `__test_lay_out`'s intended semantics. The `text` well
        // is clipped to `bounds` below, so a no-wrap (or over-tall wrapped)
        // paragraph clips at the edge rather than escaping (v0.1 has no
        // scroll-to-caret — a declared limitation).
        //
        // Stage B (caret-blink cost-completion): the shape still routes
        // through the per-field paragraph cache so a focus-gated caret
        // blink (caret sliver only) is a cache HIT, not a fresh re-shape.
        // The cache key folds the real wrap `width_centipx` (not a constant
        // INFINITY), so a resize that changes the wrap width rebuilds while
        // steady-state typing at a stable width stays a hit. The same
        // `Arc<LaidOutParagraph>` serves the painter AND the caret-x /
        // squiggle / line-y measurement (`&*para`) so ink and geometry are
        // one paragraph. Built even for the empty model so `caret_rect(0)`
        // can synthesise the empty caret rect.
        let shape_width = if self.soft_wrap {
            // Wrap inside the PADDING insets so glyphs never touch the frame.
            content_insets.deflate(bounds.size).width
        } else {
            f32::INFINITY
        };
        // The §8 cascade drives the shaping: `computed` is the
        // `resolve_style_slots` output (already `text_scale`-scaled), so the
        // resolved size / family / weight / style / align reach Skia instead
        // of being resolved and discarded.
        //
        // The PLACEHOLDER paints in the theme's subdued `on_background_muted`
        // (the TextField parity) — the pre-fix single
        // `computed.color` made placeholder text indistinguishable from
        // typed body text. The effective color also keys the paragraph
        // cache, so the first keystroke (placeholder -> body) re-shapes.
        let ink = if showing_placeholder {
            ctx.app_theme.on_background_muted
        } else {
            computed.ink(ctx.app_theme)
        };
        let text_style = crate::typography::editor_text_style(&computed, ink, Self::EDITOR_SHAPE);
        // U4-17: the typography key already carries the window fallback.
        let discriminant = u64::from(ink.to_rgba_u32());
        // The typography is NO LONGER a constant now that the cascade drives
        // it, so it rides its own `TypographyKey` slot in the key: a size /
        // family / weight change moves the ink WITHOUT moving `text`, `color`,
        // the version, or the wrap width, and the old key would serve the
        // paragraph shaped at the previous size. The live user path is a
        // `text_scale` write under an already-mounted area — same text, same
        // width, different size.
        let typography = crate::field_paragraph_cache::typography_key(
            &computed,
            Self::EDITOR_SHAPE,
            &self.paragraph_options(&computed),
            ctx.direction,
        );
        let width = crate::field_paragraph_cache::width_centipx(shape_width);
        let shape = || -> LaidOutParagraph {
            // `TextLayoutEngine::new()` clones a thread-local cached
            // `FontCollection` (a Skia refcount bump) — it must NOT be
            // replaced with a `FontMgr::new()`-per-call path (~15ms of
            // system font enumeration; the 115× regression fixed in
            // `5a583c41f`).
            //
            // `layout_with_paragraph_options` carries the `.line_height(..)`
            // multiplier across the (wrapped / hard-broken) lines;
            // `ParagraphOptions::default()` (the no-override case) is
            // byte-identical to the historical `layout(..)` output.
            openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
                text,
                &text_style,
                shape_width,
                self.paragraph_options(&computed),
                ctx.direction,
            )
        };
        // The shaped string is the full content identity, so no separate
        // version key (`0`); the wrap width is the second axis. A body
        // paragraph keys on the display map itself (no text copy).
        let para = if showing_placeholder {
            self.paragraph_cache
                .get_or_build(text, discriminant, 0, width, &typography, shape)
        } else {
            self.paragraph_cache.get_or_build_display(
                &map,
                discriminant,
                0,
                width,
                &typography,
                shape,
            )
        };

        // ── Vertical scroll-to-caret (CARD A — `.max_rows` cap only) ──────
        // When `.max_rows(Some(n))` caps the box (CARD 4's `layout_style`
        // stamps a definite `max_height`) and the content is taller than the
        // cap, the area SCROLLS its content up to keep the caret's own visual
        // line inside the viewport — instead of clipping the overflow at the
        // edge. The offset lives in the widget-owned `scroll` controller so
        // the hit-test (`pad_top`) and the `'static` CaretView resolver
        // (blink sliver + IME anchor) read the SAME value the ink below is
        // translated by; no x-site can drift from the caret. Vertical mirror
        // of the single-line horizontal scroll-to-caret in `text_field.rs`.
        //
        // UNSET (`max_rows.is_none()`, or content that fits): the block is
        // skipped, `scroll_y` is 0, `content_origin == bounds.origin`, and the
        // paint is BYTE-IDENTICAL to before this card — the pixel goldens +
        // the phase-4 `behav_text_area_rows` cap witness stay green.
        let revealed_offset = self.vscroll_offset(
            bounds,
            &para,
            content_insets,
            openapp_style::defaults::caret_width(ctx.app_theme),
        );
        let scroll_y = if self.max_rows.is_some() {
            revealed_offset
        } else {
            0.0
        };
        // Vertical-align the paragraph BLOCK inside a box taller than the
        // content (opt-in; `Top` ⇒ `0.0`, byte-identical). `content_h` is the
        // shaped paragraph's intrinsic height (the base area draws with NO
        // padding, so the raw box height is the alignment region). Stamped
        // into the shared cell so the hit-test + the `'static` CaretView
        // resolvers fold in the SAME offset. When the content overflows a
        // `.max_rows` cap `content_h > bounds.height`, so the slack is `0` and
        // this is `0.0` — scrolling (above) owns the vertical placement.
        let content_h = {
            use openapp_paint::Paragraph as _;
            para.intrinsic_size().height
        };
        let v_align = self
            .vertical_align
            .offset(content_insets.deflate(bounds.size).height, content_h);
        self.v_align_offset.set(v_align);
        // Where the first line draws at scroll 0: the box origin moved DOWN by
        // the vertical-align offset. The content anchor every ink x-site
        // (selection, glyphs, squiggle, caret) draws against is this origin
        // moved UP by the scroll offset (`PreparedEditor::content_origin`),
        // so the whole content pans as one; the clip still fences to
        // `bounds` (the viewport).
        let text_origin = Point::new(padding.left, padding.top + v_align);
        self.prepared_geometry.set_detached(PreparedEditor {
            insets: content_insets,
            computed,
            focused: is_focused,
            caret_height: caret_fallback_height,
            empty: is_truly_empty,
            para,
            origin: text_origin,
            content_scroll: scroll_y,
            line_top: text_origin.y,
            // w6-04a2b (G3) — the ONE caret width: the theme's.
            caret_width: openapp_style::defaults::caret_width(ctx.app_theme),
        });
    }

    /// Internal content inset — the breathing room between the area's themed
    /// frame and its text. The bare widget previously drew text flush against
    /// `bounds.origin` (zero inset), which is exactly why every consumer
    /// wrapped areas in bespoke padded boxes (the day-1 wrap-vs-bare
    /// inconsistency); the inset makes the STANDALONE widget the finished
    /// article. Folded at ONE anchor per axis: `content_origin` (paint) /
    /// `content_pad_top()` + the `pad_left` fields (hit-test, caret resolver,
    /// AX geometry) — the same fold discipline as the `TextField` padding.
    /// The stock pack over the cascade's spacing ramp; `.padding(..)`
    /// overrides it.
    fn stock_padding(spacing: &openapp_style::SpacingScale) -> Insets {
        openapp_style::defaults::text_area_padding(spacing)
    }

    /// How this editor shapes its text: the one policy it adds to
    /// the shared resolver ([`crate::typography::editor_text_style`]).
    const EDITOR_SHAPE: crate::typography::EditorShape = crate::typography::EditorShape::Block;

    /// Default font size (logical pixels). Matches `TextField::DEFAULT_FONT_SIZE`
    /// and (not by accident) `ComputedStyle::root_default`'s `font_size` — which
    /// is why routing the area through the cascade leaves the default ink
    /// byte-identical.
    ///
    /// Retained for exactly ONE live use: the seed for the cold
    /// [`Self::caret_height`] stamp, which is what an un-painted area would have
    /// drawn. Nothing that maps a coordinate into the area's own text may read
    /// it — those sites must invert the geometry paint actually shaped
    /// ([`Self::resolved_font_size`]), which they do by reading the painter's
    /// cached paragraph. See [`crate::editor::spell::misspelled_rows_at`], the site that got this
    /// wrong.
    const DEFAULT_FONT_SIZE: f32 = 14.0;

    /// Stamp the display fold resolved against `theme` into the paragraph
    /// cache, where every mapping consumer reads it.
    fn stamp_display_fold(&self, theme: &openapp_style::ComputedStyle) {
        self.paragraph_cache.stamp(false, theme.text_transform);
    }

    /// The line box at `font_size` under `theme` — the one line-height rule
    /// (role `ProseEditor`), as the paragraph shapes it.
    fn line_box(&self, theme: &openapp_style::ComputedStyle, font_size: f32) -> f32 {
        crate::typography::line_box(
            theme,
            openapp_style::defaults::LineBoxRole::ProseEditor,
            font_size,
        )
    }

    /// The row height the `min_rows` /
    /// `max_rows` reservation and the hug measure multiply: the line box of this
    /// area's resting cascade over `cascade` (the one rule), DERIVED at
    /// layout — the reading scale, a declared `font_size` and a ramp change all
    /// reach the measured box. No stored row height remains: the paint-stamped
    /// [`Self::caret_height`] cell feeds the caret fallback only. A
    /// finite-positive guard
    /// (the P0 non-finite-gap class — a `NaN`/`±∞` height hangs Taffy) falls
    /// back to the default-font line box.
    fn row_box_height(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        crate::editor::metrics::row_height(cascade, &self.slots, Self::DEFAULT_FONT_SIZE)
    }

    /// The paragraph-level [`openapp_text::ParagraphOptions`] the area's shape
    /// consumes — carries the `.line_height(..)` override as the inter-line
    /// multiplier (Skia `set_height`), exactly like [`crate::Text::line_height`].
    /// `None` (the default) yields [`openapp_text::ParagraphOptions::default`],
    /// so the shaped paragraph is byte-identical to the pre-line-height path.
    fn paragraph_options(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_text::ParagraphOptions {
        openapp_text::ParagraphOptions::default()
            .with_overflow_wrap(self.overflow_wrap)
            // CARD A7 — the per-instance `line_height` property read + sanitized
            // (finite-positive) at the read site, matching the pre-A7 builder-
            // sanitized `Option<f32>` field: `Some(mult)` or `None` (natural
            // metrics). Byte-identical for every finite value.
            // w5-172 — the one line-height rule (role `ProseEditor`).
            .with_line_height(openapp_style::defaults::line_height(
                theme,
                openapp_style::defaults::LineBoxRole::ProseEditor,
            ))
    }

    /// Publish a snapshot of the model + caret to the
    /// observation Signal bundle. Called on every mutation path
    /// (`handle_text_input`, Backspace, Enter-inserts-newline, Cmd/Ctrl+X
    /// cut, Cmd/Ctrl+V paste, Cmd/Ctrl+Z undo / redo, Findable replace).
    ///
    /// **Borrow discipline.** Caller must have released any
    /// `borrow_mut` on `self.model` before invoking — this function
    /// takes its own immutable borrow to read the canonical text +
    /// length. All mutation paths in this widget
    /// scope their `borrow_mut` to a tight block and drop before any
    /// further widget call; the observation publish slots in after
    /// the mutation without reintroducing nested-borrow risk.
    fn publish_observation(&self) {
        self.actions.publish();
    }

    /// **Install the spell-check provider** — the production seam that makes
    /// squiggles + the right-click correction menu real.
    ///
    /// On macOS with `--features spellcheck` this is already done for you (the
    /// system dictionary). Call this to override it with your own backend, or
    /// to bring one where the OS has none. The provider must be `Send + Sync`:
    /// a pass runs it OFF the main thread. Installing scans the current text
    /// immediately, and every committed edit re-scans by itself — a multi-line
    /// area has no `password` concept, so `spellcheck(false)` is its only
    /// per-area gate.
    // The returned widget type carries the lifetime diagnostic.
    // AP#11-DEFERRED: app-facing builder (spellcheck-reachable wave): the APPLICATION installs its dictionary; mirrors the deferred install_spell_provider twin directly below
    pub fn spell_provider<P>(self, provider: P) -> Self
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.install_spell_provider(provider);
        self
    }

    /// The `&self` form of [`Self::spell_provider`] — install (or swap) the
    /// provider on a live widget (a language change, a different dictionary).
    /// Rescans immediately.
    pub fn install_spell_provider<P>(&self, provider: P)
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.spell.install_provider(std::sync::Arc::new(provider));
    }

    /// **Install an app dictionary store** — the optional override for where
    /// the correction menu's "Add to Dictionary" / "Ignore" persist. Without
    /// one they route to the OS delegate.
    // The returned widget type carries the lifetime diagnostic.
    pub fn spell_store<S>(self, store: S) -> Self
    where
        S: openapp_text::SpellCheckStore + 'static,
    {
        let store: crate::correction_menu::SharedStore = Rc::new(RefCell::new(store));
        self.spell.install_store(store);
        self
    }

    /// __test-support: drive ONE pass with an injected provider,
    /// SYNCHRONOUSLY — the spans are readable the instant this returns.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn run_spellcheck_pass_for_test<P>(&self, provider: P, locale: openapp_geo::Locale)
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.spell.scan_blocking(&provider, &locale);
    }

    /// __test-support: read the current squiggle-span set.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn squiggle_spans_for_test(&self) -> Vec<openapp_text::MisspelledSpan> {
        self.spell.spans()
    }

    /// Plaintext accessor consumed by the `Findable::find` impl.
    /// Reads from the shared `openapp_text::SharedTextModel<M>` regardless of registration.
    ///
    /// See the TextField sibling.
    pub(crate) fn revision_for_findable(&self) -> u64 {
        self.model.borrow_untracked().version()
    }

    pub(crate) fn plaintext_for_findable(&self) -> String {
        let model = self.model.borrow_untracked();
        let len = model.len();
        if len == BytePos(0) {
            return String::new();
        }
        model.text_slice(BytePos(0)..len).into_owned()
    }

    /// Mutate-the-model accessor consumed by the
    /// `Findable::replace` impl.
    ///
    /// The public API speaks `Range<usize>`;
    /// the inner model speaks `Range<BytePos>`. Wrap at
    /// entry, unwrap at exit. See TextField sibling.
    pub(crate) fn replace_for_findable(
        &self,
        range: core::ops::Range<usize>,
        with: &str,
    ) -> Result<usize, openapp_text::TextError> {
        self.actions.replace_for_find(range, with)
    }

    /// Find-highlight setter. Clearing the highlight (`None`) also drops
    /// the scroll reveal, so dismissing the find UI hands the viewport
    /// back to the caret-chasing scroll.
    pub(crate) fn set_find_highlight_for_findable(&self, range: Option<core::ops::Range<usize>>) {
        if range.is_none() {
            self.find_reveal.set_if_changed(None);
        }
        self.find_highlight.set_if_changed(range);
    }

    /// Findable seam — scroll the match's line into view (vertical; the
    /// caret is NOT moved — find navigation must not disturb the edit position).
    /// Records the match's MODEL byte as the scroll-reveal target; the next
    /// paint's [`Self::vscroll_offset`] re-homes the `.max_rows`-capped content
    /// so that line is visible. Mirrors `CodeArea::scroll_match_into_view_for_findable`
    /// for the base area (whose scroll is caret-driven rather than an independent
    /// `scroll_y`). Forces a body repaint (find calls carry no dispatch/damage
    /// context) via the `canonical Caret binding` paint anchor.
    pub(crate) fn scroll_match_into_view_for_findable(&self, byte: usize) {
        self.find_reveal.set_if_changed(Some(byte));
    }

    /// Open a Replace-All undo transaction through the object-safe
    /// [`TextModel::try_begin_transaction`] transaction door. Returns
    /// `true` when the bound model owns an undo history that accepted the
    /// bracket (any `EditHistory<_>`, …); `false` for a history-less model.
    /// Supersedes the concrete `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()`, which
    /// opened NO transaction for a non-`String` inner buffer (witness:
    /// `EditHistory<GapBuffer>` → N undo steps for an N-match Replace-All).
    /// Mirrors `TextField` / `CodeArea`.
    pub(crate) fn begin_undo_transaction_for_findable(&self) -> bool {
        self.model.borrow_mut().try_begin_transaction()
    }

    /// Close the Replace-All transaction opened by
    /// [`Self::begin_undo_transaction_for_findable`], through the same funnel.
    pub(crate) fn commit_undo_transaction_for_findable(&self) {
        let _ = self.model.borrow_mut().try_commit_transaction();
    }

    /// Test-support: return the model's full plaintext.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn plaintext_for_test(&self) -> String {
        self.plaintext_for_findable()
    }

    /// Test-support: the widget-owned [`crate::scroll::ScrollController`]'s
    /// current vertical `offset.y` — how far (px, `>= 0`) the `.max_rows`-capped
    /// content is scrolled UP to keep the caret's line inside the viewport
    /// (CARD A). `0` for an unset / fitting area. Lets a witness pin that the
    /// controller offset moves in lockstep with the painted ink origin.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn vscroll_offset_for_test(&self) -> f32 {
        self.scroll.offset_signal().peek().y
    }

    /// Test-support: the SSOT DISPLAY string the paint body shapes for a
    /// NON-EMPTY model — the `text_transform` case fold over the model plaintext
    /// ([`TextTransform::None`] returns it verbatim). A witness pins that a
    /// `.text_transform(..)` area DISPLAYS the folded glyphs while
    /// [`TextAreaHandle::text`] still returns the raw model. Mirror of
    /// [`crate::TextField::display_string_for_test`] (TextArea has no `password`
    /// mode). The placeholder is not model text (it shows under the same case
    /// fold, but nothing maps into it), so this reflects only model text.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn display_string_for_test(&self) -> String {
        self.display_string()
    }

    /// The SSOT DISPLAY string for the MODEL text — the display of the area's
    /// [`DisplayMap`](openapp_text::DisplayMap) (the resolved case fold, or the
    /// model verbatim). The placeholder is never mapped and is not model text,
    /// so an empty model yields an empty string. Test-support only: production
    /// reads the map itself.
    #[cfg(any(test, feature = "__test-support"))]
    fn display_string(&self) -> String {
        self.paragraph_cache
            .display_map(&self.model)
            .display()
            .to_owned()
    }

    /// Test-support: drive the production click hit-test (`place_caret_at`)
    /// against the prepared geometry (`layout_bounds` + `paragraph_cache`),
    /// returning whether the caret moved. Lets a witness pin that a click on the
    /// folded ink round-trips to the correct MODEL byte (the display→model
    /// un-fold in [`crate::editor::caret_edit::place_at`]) without standing up a full
    /// runtime. Mirror of [`crate::TextField::place_caret_at_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn place_caret_at_for_test(&self, pos: Point<Committed>) -> bool {
        self.place_caret_at(pos)
    }

    /// Test-support: the selection-highlight bounding rect in LOCAL
    /// (bounds-relative) coords, via the production
    /// [`crate::editor::caret::selection_local_rect`] resolver — so a witness can pin that a
    /// `text_transform` area maps the selection onto the FOLDED display byte
    /// range (not the model byte range). Requires geometry preparation (warm cache).
    /// Mirror of [`crate::TextField::selection_local_rect_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_local_rect_for_test(&self) -> Option<Rect<Local>> {
        let caret_guard = self.caret.peek();
        let caret = caret_guard.as_ref()?;
        crate::editor::caret::selection_local_rect(
            &self.paragraph_cache,
            &self.model,
            caret,
            // The drawn content inset (CARD A scroll + vertical-align; `0` for a
            // default `Top` / unset area).
            Point::new(self.resolved_padding().left, self.content_pad_top()),
        )
    }

    /// Test-support: the resolved [`openapp_text::TextStyle`] the shaper is
    /// handed for `theme` (dummy color). Lets a witness pin that a builder
    /// override (decoration / letter_spacing / word_spacing) actually reaches
    /// the style fed to the paragraph shaper — the SSOT the paint path shapes
    /// with — without re-deriving Skia geometry. Mirror of
    /// [`crate::TextField::resolve_text_style_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn resolve_text_style_for_test(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_text::TextStyle {
        // `theme` is a bare cascade: resolve the declaration over it first
        // through the editors' one resting resolve (w6-04a1), so a declared
        // property reaches the style the shaper gets. (w3-05 hygiene: this was
        // a private `scaled_theme` whose only caller is this __test-support fn.)
        let resolved =
            crate::typography::editor_cascade(theme, &self.slots, openapp_paint::TextKind::Label);
        crate::typography::editor_text_style(
            &resolved,
            openapp_paint::Color::default(),
            Self::EDITOR_SHAPE,
        )
    }

    /// Test-support: whether two bare cascades (each in its window
    /// direction) key this editor's paragraph cache the SAME — resolved over
    /// the declaration exactly as the paint path does. Lets a witness pin the
    /// key's invariant (equal key ⇔ equal shaped input) without naming the
    /// crate-private `TypographyKey`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn typography_key_eq_for_test(
        &self,
        a: (&openapp_style::ComputedStyle, openapp_geo::LayoutDirection),
        b: (&openapp_style::ComputedStyle, openapp_geo::LayoutDirection),
    ) -> bool {
        let resolve = |theme: &openapp_style::ComputedStyle| {
            crate::typography::editor_cascade(theme, &self.slots, openapp_paint::TextKind::Label)
        };
        crate::field_paragraph_cache::typography_key(
            &resolve(a.0),
            Self::EDITOR_SHAPE,
            &self.paragraph_options(&resolve(a.0)),
            a.1,
        ) == crate::field_paragraph_cache::typography_key(
            &resolve(b.0),
            Self::EDITOR_SHAPE,
            &self.paragraph_options(&resolve(b.0)),
            b.1,
        )
    }

    /// __test-support: append `text` to the bound model and publish
    /// through the widget-body commit convergence point
    /// ([`openapp_text::SharedTextModel`]) — mirrors `TextField::append_for_test`
    /// Drives a real
    /// committed edit through the same publish path production typing
    /// takes, so the behavioral witness's `text_signal` observer fires.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn append_for_test(&self, text: &str) -> bool {
        let ok = {
            let mut model = self.model.borrow_mut();
            let len = model.len();
            model.replace(len..len, text).is_ok()
        };
        if ok {
            self.publish_observation();
        }
        ok
    }

    /// __test-support: drive the commit convergence point
    /// ([`openapp_text::SharedTextModel`]) WITHOUT mutating the model — the
    /// production caret-only paths publish exactly this way. Used by the
    /// behavioral witness to prove the fire-on-text-CHANGED guard
    /// suppresses a caret-only publish (the text is unchanged).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn publish_observation_for_test(&self) {
        self.publish_observation();
    }

    /// Test-support: read the current find-highlight range.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn find_highlight_for_test(&self) -> Option<core::ops::Range<usize>> {
        self.find_highlight.peek()
    }

    /// **Vertical scroll-to-caret** when `.max_rows(Some(n))` caps the
    /// box. Publishes the content extent, hands a CHANGED caret / find-match
    /// rect to the declared viewport's follow (the engine reveals it,
    /// clamped, in this frame), and returns the controller's offset — read
    /// clamped, untracked (`peek`: the preparation subscribes to the offset
    /// once at its head) — that the content is translated up by. Vertical
    /// mirror of the single-line horizontal
    /// [`crate::TextField::caret_scroll_offset`]; the hit-test (`pad_top`) and
    /// the `'static` CaretView resolver read the SAME controller offset.
    fn vscroll_offset(
        &self,
        bounds: Rect<Committed>,
        para: &openapp_text::LaidOutParagraph,
        content_insets: openapp_geo::ContentInsets,
        caret_width: f32,
    ) -> f32 {
        // The full content height = the shaped paragraph's intrinsic height. Only
        // computed on the capped path — the unset path never calls this. (The
        // viewport it is compared against subtracts the `PADDING` insets; the
        // content extent itself is pure paragraph height.)
        let content_h = {
            use openapp_paint::Paragraph as _;
            para.intrinsic_size().height
        };
        let viewport = content_insets.deflate(bounds.size);
        crate::editor::reveal::area_offset(
            crate::editor::reveal::AreaReveal {
                key: &self.reveal_key,
                pressed: &self.pressed_caret,
                follow: &self.caret_follow,
                extent: &self.text_extent,
                controller: &self.scroll,
                node: self.mounted.get(),
                own: self.max_rows.is_some(),
            },
            (self.caret_placement(), self.find_reveal.get()),
            Size {
                width: viewport.width,
                height: content_h,
            },
            viewport,
            || {
                let rect = match self.find_reveal.get() {
                    Some(byte) => self
                        .line_box_for_model_byte(para, byte, openapp_text::Affinity::Downstream)
                        .map(|(top, height)| {
                            Rect::<openapp_geo::space::Content>::new(0.0, top, caret_width, height)
                        }),
                    None => self.caret_line_box(para).map(|(top, height)| {
                        Rect::new(
                            self.caret_glyph_x(para).unwrap_or(0.0),
                            top,
                            caret_width,
                            height,
                        )
                    }),
                };
                rect.map(|mut rect| {
                    if self.max_rows.is_none() {
                        let padding = content_insets.edges();
                        rect.origin.x += padding.left;
                        rect.origin.y += padding.top;
                    }
                    rect
                })
            },
        )
    }

    /// The PURE vertical scroll-to-caret computation behind
    /// [`Self::vscroll_offset`] — returns the offset that WOULD result WITHOUT
    /// re-stamping the [`ScrollController`] (no `content_size` / `viewport_size`
    /// / `offset` writes). Split out so the caret-nav event path can PREDICT a
    /// scroll change (against the warm painted paragraph) and escalate its damage
    /// from the caret sliver to the whole content band BEFORE the paint that
    /// would actually move the body — see [`Self::caret_nav_vscroll_band`]. Every
    /// clamp/reveal branch mirrors the paint call exactly.
    fn compute_vscroll_offset(
        &self,
        bounds: Rect<Committed>,
        para: &openapp_text::LaidOutParagraph,
        content_insets: openapp_geo::ContentInsets,
    ) -> f32 {
        // The scrollable viewport is the box MINUS the PADDING insets — the
        // content pans behind the padded frame, not behind the raw bounds.
        let viewport_h = content_insets.deflate(bounds.size).height;
        let content_h = {
            use openapp_paint::Paragraph as _;
            para.intrinsic_size().height
        };
        // Predict with the exact engine rule used by the mounted viewport.
        let previous = self.scroll.offset_signal().peek().y;
        let (top, height) = self.caret_line_box(para).unwrap_or((previous, 0.0));
        openapp_widget::editor_reveal_offset(previous, viewport_h, content_h, top, height)
    }

    /// **CF-caret-nav-scroll-repaint-freeze — the damage escalation for a
    /// vertical-scroll caret nav (the TextArea mirror of
    /// [`crate::TextField::caret_nav_scroll_band`]).**
    ///
    /// A `.max_rows`-capped area keeps the caret visible by SCROLLING its
    /// overflowing content (the offset is re-homed during paint by
    /// [`Self::vscroll_offset`]). When keyboard navigation pushes the caret past
    /// a scroll edge the whole visible text band SHIFTS, but the nav only raised
    /// [`EventCtx::damage_caret`] — a thin sliver over the caret's own
    /// edge-pinned screen line. Under partial repaint that sliver is the entire
    /// damage clip, so the text BODY freezes.
    ///
    /// Called right after a caret move: predicts, against the WARM painted
    /// paragraph + last-painted bounds, whether the NEXT paint's scroll re-home
    /// will differ from the current controller offset. When it will, returns the
    /// widget-LOCAL content band (the whole area — the text is clipped to the
    /// viewport `bounds`) for the caller to hand to [`EventCtx::damage_rect`].
    /// `None` when nothing would scroll: an UNSET area (`max_rows.is_none()` —
    /// never scrolls), a move within the visible box, a cold cache / no bounds,
    /// or an empty model (no caret line to chase).
    fn caret_nav_vscroll_band(&self) -> Option<Rect<Local>> {
        // An unset area is a pure `IntrinsicFill` leaf — it never enters the
        // scroll path (the paint skips `vscroll_offset` when `max_rows` is None).
        self.max_rows?;
        let bounds = self.layout_bounds.get()?;
        // THE paragraph the painter drew this frame (never a re-shape).
        let para = self.paragraph_cache.peek()?;
        if self
            .paragraph_cache
            .display_map(&self.model)
            .display()
            .is_empty()
        {
            return None;
        }
        let predicted = self.compute_vscroll_offset(
            bounds,
            &para,
            openapp_geo::ContentInsets::new(self.resolved_padding()),
        );
        if (predicted - self.scroll.offset_signal().peek().y).abs() > f32::EPSILON {
            // The whole area is the damage band (all ink is clipped to the
            // viewport `bounds`); LOCAL coords, origin = the area's top-left.
            Some(Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height))
        } else {
            None
        }
    }

    /// **The vertical inset the hit-test / CaretView resolver must fold in** —
    /// the `pad_top` at which the content's top edge sits in `bounds`-relative
    /// coords, matching `TextArea::paint`'s `content_origin.y` displacement.
    ///
    /// Two terms sum here (mirroring the paint body):
    /// * **CARD A vertical scroll** — `-offset.y` for a `.max_rows`-capped area
    ///   scrolled up, else `0.0` (an unset area never enters the scroll path);
    /// * **vertical-align** — the paint-stamped [`Self::v_align_offset`]
    ///   (`0.0` for the default [`VerticalAlign::Top`]).
    ///
    /// A default (`Top`, unset) area is byte-identical (`0.0`). All reads are
    /// `.peek()`/`.get()` (untracked — this runs off the event path, never a
    /// tracking scope).
    fn content_pad_top(&self) -> f32 {
        let scroll = if self.max_rows.is_some() {
            -self.scroll.offset_signal().peek().y
        } else {
            0.0
        };
        self.resolved_padding().top + scroll + self.v_align_offset.get()
    }

    /// The [`crate::editor::caret_edit::EditTarget`] for a **point → caret hit-test**
    /// (click / drag-select). Identical to [`Self::edit_target`] but folds in the
    /// SAME content inset the paint body drew at (`PADDING` + scroll +
    /// vertical-align) so a click maps to the glyph it VISUALLY hits. The ONE
    /// target every hit-test caret op on this area builds.
    fn point_target<'a>(
        &'a self,
        caret: &'a Caret,
    ) -> crate::editor::caret_edit::EditTarget<'a, M> {
        crate::editor::caret_edit::EditTarget {
            pad_left: self.resolved_padding().left,
            pad_top: self.content_pad_top(),
            ..self.edit_target(caret)
        }
    }

    /// The cached (soft-wrapped) paragraph to read AX pixel geometry off — `Some`
    /// only when the legs are trustworthy: the area has painted at least once, its
    /// display map is the identity (cached DISPLAY bytes == AX MODEL bytes), and
    /// the cache is FRESH (its shaped byte length equals the current text — a
    /// model mutation since the last paint otherwise makes the stale paragraph's
    /// caret rects index the wrong text, so we degrade until the next paint).
    /// Returns the SAME [`LaidOutParagraph`] the painter drew (zero re-shape); the
    /// per-run visible-band gate and row guard live in
    /// [`crate::text_ax::run_geometry`].
    fn ax_geometry_paragraph(&self, text: &str) -> Option<std::sync::Arc<LaidOutParagraph>> {
        crate::editor::accessibility::paragraph(
            &self.paragraph_cache,
            &self.model,
            text,
            self.layout_bounds.get().is_some(),
            true,
        )
    }

    /// **C4 — click-to-position.** Build an [`crate::editor::caret_edit::EditTarget`] over
    /// this area's model / caret / paragraph-cache and delegate to the shared
    /// [`crate::editor::caret_edit::place_at`] (hit-test the window-local `pos` against
    /// the painted MULTI-LINE paragraph → caret position). Returns `true` when
    /// the caret moved (the caller then calls [`EventCtx::damage_caret`]). Both
    /// pads carry the widget's own content inset — `PADDING.left` horizontally and
    /// [`Self::content_pad_top`] vertically (PADDING.top + scroll + vertical
    /// align) — so a click maps to the glyph it VISUALLY hits. Never password.
    fn place_caret_at(&self, pos: Point<Committed>) -> bool {
        let caret_guard = self.caret.peek();
        let Some(caret) = caret_guard.as_ref() else {
            return false;
        };
        let target = self.point_target(caret);
        crate::editor::caret_edit::place_at(&target, pos, self.layout_bounds.get())
    }

    /// **Real right-click correction menu** (base, plain-model sibling of
    /// the rich variants). Maps the window-local click to a model byte offset,
    /// reads the misspelled-range `Signal`, and mounts suggestions +
    /// Add/Ignore + the default rows. A non-misspelled click (or no provider)
    /// mounts exactly the default editable-text menu (a strict superset).
    ///
    /// `EventResult::Ignored` only when the widget opted out of a context menu;
    /// otherwise `Handled`.
    fn handle_right_click(
        &self,
        ctx: &mut EventCtx<'_>,
        pos: Point<Committed>,
        modifiers: Modifiers,
    ) -> EventResult {
        correction_menu::text_menu(
            ctx,
            pos,
            modifiers,
            correction_menu::TextMenuState {
                binding: &self.context_menu_binding,
                target: crate::MenuTarget::Host,
                default: self.context_menu.as_deref(),
                has_selection: self
                    .caret
                    .peek()
                    .as_ref()
                    .and_then(|caret| caret.peek_selection())
                    .is_some(),
                content_empty: self.model.borrow_untracked().len() == BytePos(0),
                gate: &self.actions.gate,
                spelling: self.spell.enabled(),
                clipboard: correction_menu::live_ctx,
            },
            || self.spell_rows(pos),
        )
    }

    /// Build the spell-specific menu rows for a right-click at `pos`, or `None`
    /// when the click is not inside a misspelled word (or no provider is
    /// installed, or the area has not painted yet). Replacement uses
    /// `TextModel::replace` (no per-run style on the plain model).
    ///
    /// ## The hit-test reads the PAINTER'S paragraph
    ///
    /// This maps a click into the AREA'S OWN text, so it must invert the exact
    /// geometry the painter drew — anything else selects the wrong word. It
    /// therefore reads [`FieldParagraphCache::peek`], the paragraph `paint` just
    /// shaped, mirroring [`Self::place_caret_at`] (via `caret_edit::place_at`),
    /// which has always done this.
    ///
    /// A re-shape (`correction_menu::simple_para(&text, DEFAULT_FONT_SIZE)`)
    /// would diverge on TWO axes:
    ///
    /// 1. **Size.** Paint shapes at [`Self::resolved_font_size`] — the cascaded
    ///    size, with the accessibility `text_scale` applied. A re-shape pinned to
    ///    the constant `DEFAULT_FONT_SIZE` disagrees by exactly that ratio, so a
    ///    right-click on a squiggled word maps into a DIFFERENT word (at
    ///    `text_scale` 1.5 the click lands ~1.5 words to the right). Pinned by
    ///    `behav_text_area_correction_hit_test`.
    /// 2. **Lines.** `simple_para` is single-line; the area's production paint is
    ///    a soft-wrapped / hard-broken MULTILINE `TextLayoutEngine::layout`. A
    ///    single-line paragraph has no line-2 geometry to find, so a click below
    ///    line 1 could not resolve correctly either. (Pre-existing, and closed by
    ///    the same read — the cached paragraph IS the multiline one. This is the
    ///    identical reasoning `caret_edit::place_at`'s rustdoc gives for reading
    ///    the cache rather than `simple_para`.)
    ///
    /// A cold cache (never painted) returns `None`: no geometry, no hit-test —
    /// the menu degrades to exactly the default editable rows. `layout_bounds` is
    /// also only set by paint, so the two `None` arms coincide.
    ///
    /// [`FieldParagraphCache::peek`]: crate::field_paragraph_cache::FieldParagraphCache::peek
    fn spell_rows(&self, pos: Point<Committed>) -> Option<correction_menu::SpellRows> {
        crate::editor::spell::model_rows_at(&self.actions, pos, |caret| {
            self.edit_document_factory()(caret)
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> Renderable for TextArea<M> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Focus-gated-blink repaint anchor (sibling of TextField's
        // `self.version.get()` at `text_field.rs` paint head). Subscribe the
        // Subscribe to model changes, including provisional composition, while
        // caret/selection movement keeps the runtime's precise damage path.
        let _ = self.observation.publication.render_revision_signal().get();
        let _ = self.caret.get();

        // Runtime and explicit detached fixtures prepare before painting.
        // Painting consumes the prepared snapshot; it never publishes geometry.
        let prepared = self
            .prepared_geometry
            .peek()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let content_origin = prepared.content_origin();
        let content_origin = self.layout_bounds.to_committed(content_origin);
        let PreparedEditor {
            insets,
            computed,
            para,
            ..
        } = prepared;

        // Card `w3-03` — this body paints UNDIMMED: every state rung's opacity
        // (the disabled dim included) is the runtime's STATE layer, which
        // composites the whole node — fill, label, icon, caret — once
        // (`Widget::state_opacity`).
        let chrome_radius = computed.corner_radius;
        let chrome_bg = computed.fill(ctx.app_theme());
        let chrome_border = computed.border(ctx.app_theme());
        {
            // Background fill (rounded rect). SA31 paints the chrome even
            // when the text is empty so the field is visible at rest.
            ctx.painter.fill_rrect(bounds, chrome_radius, &chrome_bg);
            // Resting frame from the resolved sub-theme (the `TextField` twin —
            // see `text_field.rs`): keeps the area visible on same-color cards.
            let b = &chrome_border;
            if b.is_visible() {
                openapp_paint::paint_box_border(
                    ctx.painter,
                    bounds,
                    chrome_radius,
                    &Paint::Solid(b.color),
                    &b.stroke(),
                );
            }
            // focus-outline — the resolved slot stack's ring (the text pack's
            // focus slot unless this editor overrides it), on any focus.
            let fallback = openapp_style::defaults::text_field_slots(ctx.app_theme());
            let armed = openapp_style::armed_outline_reach(&self.slots, &fallback);
            self.effects.paint_outline(
                ctx,
                bounds,
                chrome_radius,
                computed.outline(ctx.app_theme()),
                armed,
            );

            // Bounded-widget clip (Card-D idiom, sibling of the just-landed
            // `TextField` clip): fence ALL of the area's ink (text, squiggle,
            // caret) to `bounds` (the viewport) so a no-wrap line wider than the
            // well — or a `.max_rows`-capped paragraph taller than the well —
            // clips at the edge instead of escaping into the surrounding window.
            // The `content_origin` translate above pans the content behind this
            // clip so the caret's line stays inside it. Under engaged partial
            // repaint the escaped region is never in any keystroke's damage clip,
            // so unclipped tail glyphs would accumulate as a stale smear (the
            // clear==repaint invariant, scoped to the area). The background rrect
            // above is intentionally OUTSIDE the clip (it fills exactly `bounds`,
            // so clipping it would be a no-op).
            ctx.painter.save();
            ctx.painter.clip_rect(
                openapp_geo::ContentInsets::new(chrome_border.insets()).content_rect(bounds),
            );

            crate::editor::paint::paint_content(
                ctx,
                self,
                crate::editor::paint::Content {
                    paragraph: &para,
                    origin: content_origin,
                    empty: self.model.borrow_untracked().len() == BytePos(0),
                    find: self.find_highlight.get(),
                    spell: &self.spell,
                    ink: computed.ink(ctx.app_theme()),
                },
                |ctx| {
                    if self.model.borrow_untracked().len() != BytePos(0)
                        && let Some(decoration) = self.paragraph_decorations.get()
                        && (decoration.underline != openapp_paint::ParagraphUnderline::None
                            || decoration.strikethrough)
                    {
                        let paragraph: &dyn openapp_paint::Paragraph = &*para;
                        let lines = paragraph.decoration_lines_for_viewport(
                            bounds.origin.y - content_origin.y,
                            bounds.origin.y + bounds.size.height - content_origin.y,
                        );
                        for chunk in lines.chunks(128) {
                            for rect in openapp_paint::paragraph_decoration_rects(
                                chunk,
                                decoration.underline,
                                decoration.strikethrough,
                                content_origin,
                                insets.content_rect(bounds),
                            ) {
                                ctx.painter
                                    .fill_rect(rect, &Paint::Solid(computed.ink(ctx.app_theme())));
                            }
                        }
                    }
                },
            );

            crate::editor::paint::paint_prepared_caret(
                ctx,
                self,
                bounds,
                &self
                    .prepared_geometry
                    .peek()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                &self.layout_bounds,
                Self::EDITOR_SHAPE,
            );
            // Close the bounded-widget clip opened before the paragraph draw
            // (keeps all text / squiggle / caret ink inside `bounds`).
            ctx.painter.restore();
        }
    }
}

// Phase 5.8 p58-06 — the per-element `paint_with_opacity` background-only fold
// is RETIRED, and since card `w3-03` so is the body-local group bracket that
// replaced it: a state dim is the RUNTIME's state layer, composited over the
// whole node once. Do NOT re-add a background-only `paint_with_opacity` fold
// or a per-widget dim — it under-dims or double-dims.

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling
// ─────────────────────────────────────────────────────────────────────────

/// This editor's caret face for the testkit's `EditorProbe`.
#[cfg(any(test, feature = "__test-support"))]
impl<M: TextModel + 'static> crate::editor::probe::EditorProbeTarget for TextArea<M> {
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
    ) -> Vec<Rect<Local>> {
        self.edit_document()
            .map_or_else(Vec::new, |doc| doc.spell_damage(before, after))
    }
    fn probe_editor_name(&self) -> &'static str {
        "TextArea"
    }

    fn probe_ime_binding(&self) -> openapp_widget::ImeBinding {
        assert!(
            self.widget_id_cell.read_only().peek().is_none(),
            "EditorProbe::register_model requires a detached fixture"
        );
        self.ime_binding()
    }
    fn probe_caret(&self) -> Option<Caret> {
        self.caret.peek().clone()
    }

    fn probe_doc_caret(&self) -> openapp_text::DocCaret {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "doc_caret")
    }

    fn probe_install_caret(&self, caret: Caret) {
        self.caret.set(Some(caret));
    }

    fn probe_paragraph(&self) -> Option<std::sync::Arc<openapp_text::LaidOutParagraph>> {
        self.paragraph_cache.peek()
    }

    fn probe_caret_local_rect(
        &self,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        self.edit_document()?.caret_local_rect()
    }

    fn probe_caret_height(&self) -> f32 {
        self.caret_height.get()
    }

    fn probe_move_caret_down_with_layout(
        &self,
        para: &openapp_text::LaidOutParagraph,
        text: &str,
        pos: usize,
    ) -> usize {
        crate::editor::caret_edit::visual_line_move(
            para,
            text,
            pos,
            openapp_text::Affinity::Downstream,
            false,
            None,
        )
        .pos
    }
}

impl<M: TextModel + 'static> TextArea<M> {
    /// **This editor's ONE edit document**: what its mount hands
    /// the runtime's caret view and what the test probe
    /// (`editor::probe::EditorProbeTarget`) reads — one constructor, so a
    /// detached fixture probes the answers the mounted view gives. `None`
    /// before the caret is installed.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn edit_document(&self) -> Option<Rc<dyn crate::editor::caret::EditDocument>> {
        let caret_guard = self.caret.peek();
        Some(self.edit_document_factory()(caret_guard.as_ref()?.clone()))
    }

    fn ime_binding(&self) -> openapp_widget::ImeBinding {
        crate::editor::ime::binding(
            crate::editor::ime::SharedModelAdapter {
                inner: self.model.clone(),
                gate: Rc::clone(&self.actions.gate),
                max_length: self.max_length,
                single_line: false,
            },
            self.caret.clone(),
            self.edit_document_factory(),
        )
    }

    fn edit_document_factory(
        &self,
    ) -> impl FnOnce(Caret) -> Rc<dyn crate::editor::caret::EditDocument> + 'static {
        // w6-04a2a — the ONE caret view (`editor::caret`): TextArea's frame is
        // its content box — the paint-stamped insets (bounded by the laid-out
        // size), the CARD A vertical scroll (only a `max_rows`-capped area
        // scrolls) and the vertical-align offset, read at query time.
        let geometry = Rc::clone(&self.prepared_geometry);
        let bounds = Rc::clone(&self.layout_bounds);
        let scroll = Rc::clone(&self.scroll);
        let capped = self.max_rows.is_some();
        let v_align = Rc::clone(&self.v_align_offset);
        let caret_h = Rc::clone(&self.caret_height);
        let frame = Box::new(move || {
            let prepared = geometry.peek()?;
            let insets = prepared.insets;
            let padding = bounds
                .get()
                .map_or(insets, |b| insets.bounded(b.size))
                .edges();
            let scroll_y = if capped {
                scroll.offset_signal().peek().y
            } else {
                0.0
            };
            Some(crate::editor::caret::CaretFrame {
                origin: Point::new(padding.left, padding.top - scroll_y + v_align.get()),
                caret_height: caret_h.get(),
                caret_width: prepared.caret_width,
            })
        });
        crate::editor::construction::document_factory(
            Rc::clone(&self.actions),
            Rc::clone(&self.layout_bounds),
            Self::EDITOR_SHAPE,
            frame,
        )
    }
}

/// The editor substrate's core over this editor (the caret
/// helpers [`EditorCore`] provides once for the four editors).
impl<M: TextModel + 'static> EditorCore<M> for TextArea<M> {
    fn editor_gate(&self) -> &crate::editor::EditGate {
        &self.actions.gate
    }
    fn selection_model(&self) -> &crate::editor::selection::SelectionModel<usize> {
        &self.selection
    }
    fn selection_bounds(&self) -> Option<Rect<Committed>> {
        self.layout_bounds.get()
    }
    fn selection_target<'a>(
        &'a self,
        caret: &'a Caret,
    ) -> crate::editor::caret_edit::EditTarget<'a, M> {
        self.point_target(caret)
    }
    fn editor_model(&self) -> &openapp_text::SharedTextModel<M> {
        &self.model
    }

    fn editor_caret(&self) -> &Signal<Option<Caret>> {
        &self.caret
    }

    fn editor_ink(&self) -> &openapp_widget::EditorInkStyle {
        &self.ink_style
    }
    fn editor_cache(&self) -> &crate::field_paragraph_cache::FieldParagraphCache {
        &self.paragraph_cache
    }

    /// The [`crate::editor::caret_edit::EditTarget`] for a plain edit / nav op — these
    /// never consume `pad_*` (they act on the model / caret, not a window point),
    /// so the target carries a ZERO inset. Multi-line, non-styled. The ONE target
    /// every non-hit-test caret op on this area builds.
    fn edit_target<'a>(&'a self, caret: &'a Caret) -> crate::editor::caret_edit::EditTarget<'a, M> {
        crate::editor::caret_edit::EditTarget {
            model: &self.model,
            caret,
            paragraph_cache: &self.paragraph_cache,
            single_line: false,
            styled: false,
            pad_left: 0.0,
            pad_top: 0.0,
        }
    }
}

impl<M: TextModel + 'static> TextArea<M> {
    /// TextInput keystroke handler — mutates the shared model
    /// unconditionally.
    ///
    /// **Caret advance on keystroke.** Post-mutation we MUST
    /// advance the bound [`Caret`] past the inserted text, as the IME-commit
    /// path (the `CaretView::set_position` writer) and the arrow-key handlers
    /// do; otherwise typed text appears while the caret stays at the left edge.
    ///
    /// **Grapheme-naive simplification.** It advances by
    /// `text.chars().count()` (USV count) rather than
    /// `text.graphemes(true).count()` (UAX-29 grapheme clusters);
    /// see the sibling rustdoc on
    /// `TextField::handle_text_input` for the full rationale.
    /// Returns `true` when the model was mutated (the `Widget::handle`
    /// caller then calls `ctx.damage_caret()`); `false` on a no-op.
    fn handle_text_input(&self, text: &str) -> bool {
        // read_only — the input gate. Typing routes here on BOTH the single-cursor
        // and multi-cursor branches (the latter does direct per-cursor `replace`s
        // that never touch `insert_at_caret`), so this single top guard blocks all
        // typed + Enter-newline input. Programmatic handle edits do NOT reach this
        // method (they mutate `self.model` directly), so they stay live.
        if !self.editor_gate().permits_edit() {
            return false;
        }
        // **P4.10.10 BINDING (ARCHITECTURE.md §9.3 / INV12 "type once,
        // insert at every cursor").** When `multi_cursor` is enabled and
        // the bound caret carries N>1 cursors, the typed text must be
        // inserted at EVERY cursor — reverse-sorted by byte offset so
        // higher-offset inserts do not invalidate lower-offset offsets —
        // with the N cursor-advances collapsed into ONE batched
        // `Caret::for_each_cursor` write (the §9.3 atomicity contract:
        // exactly one `Signal::set` on `cursors`). Pre-P4.10.10 the
        // every-cursor logic lived only in the test-only
        // `__test_multi_cursor_type` shim and was never reached by the
        // production typing surface; this branch wires it in. Single-
        // cursor (or `multi_cursor(false)`) typing falls through to the
        // unchanged single-append body below.
        if self.multi_cursor {
            // Snapshot the cursor positions under a short caret borrow,
            // then drop it before taking `self.model.borrow_mut()`
            // (mirrors the publish-outside-the-caret-borrow discipline).
            let cursors: Vec<CursorPos> = self
                .caret
                .peek()
                .as_ref()
                .map(|c| c.cursors_value())
                .unwrap_or_default();
            if cursors.len() > 1 {
                if self.actions.gate.admit_non_ime(&self.model).is_err() {
                    return false;
                }
                let added = text.len().checked_mul(cursors.len());
                let current = self.model.borrow_untracked().len().0;
                // Whole batch before any transaction/cursor movement. The
                // existing multicursor route inserts at each original point.
                if let Some(limit) = self.actions.gate.max_utf8_bytes.get() {
                    if added
                        .and_then(|n| current.checked_add(n))
                        .is_none_or(|n| n > limit)
                    {
                        self.actions.gate.refusal.set(Some(
                            crate::TextInputRefusal::Utf8ByteLimit {
                                limit,
                                resulting_bytes: added
                                    .and_then(|n| current.checked_add(n))
                                    .unwrap_or(usize::MAX),
                            },
                        ));
                        return false;
                    }
                }
                // max_length — cap the multi-cursor batch. Each of the N cursors
                // inserts the SAME text once, so the shared text is truncated to
                // `floor(budget / N)` whole grapheme clusters (`budget = max −
                // current`), keeping `current + N·clusters(text)` within the cap.
                // A budget too small to give even one cluster to each cursor
                // no-ops the whole batch (conservative + uniform: may leave up to
                // N−1 clusters of budget unused rather than fill some cursors and
                // not others). Uncapped (`max_length == None`) passes the raw text
                // unchanged, so this branch is byte-identical to before the cap.
                let text: &str = if let Some(max) = self.max_length {
                    let current = grapheme_count(&self.plaintext_for_findable());
                    let per_cursor = max.saturating_sub(current) / cursors.len();
                    if per_cursor == 0 {
                        return false; // no room for even one cluster at each cursor
                    }
                    truncate_to_graphemes(text, per_cursor)
                } else {
                    text
                };
                // **A4-06** — `CursorPos.position` is USV-counted (D1), but
                // `TextModel::replace` indexes in BYTES. Convert each cursor's
                // USV position to a MODEL byte offset UP FRONT (against the
                // pre-edit text, under a short read borrow), pairing each byte
                // with its USV so `replace_with_caret`'s caret-before stays
                // USV-typed. Pre-fix this wrapped the raw USV as `BytePos`, so a
                // non-ASCII cursor indexed a mid-scalar byte → `InvalidByteRange`
                // (swallowed) while the cursor still advanced.
                let mut sorted: Vec<(usize, usize)> = {
                    let model = self.model.borrow_untracked();
                    cursors
                        .iter()
                        .map(|c| (model.caret_pos_to_byte(CaretPos(c.position)).0, c.position))
                        .collect()
                };
                // Reverse-sort by BYTE offset so per-cursor inserts at higher
                // offsets do not shift the lower offsets we have yet to apply.
                sorted.sort_by_key(|&(byte, _)| std::cmp::Reverse(byte));

                // Apply every per-cursor insert under ONE model borrow.
                // For an `EditHistory<openapp_text::GapBuffer>`-backed model, group the N
                // inserts into a single undo transaction (so multi-cursor
                // typing is one undo step); for a plain model, fall back to
                // direct `replace`.
                {
                    let mut model = self.model.borrow_mut();
                    let transaction = model.try_begin_transaction();
                    for &(byte, usv) in &sorted {
                        let _ = model.replace_recording_caret(
                            BytePos(byte)..BytePos(byte),
                            text,
                            CaretPos(usv),
                        );
                    }
                    if transaction {
                        model.try_commit_transaction();
                    }
                }

                // Advance each cursor by the cumulative shift of its own
                // insert plus every earlier (lower-or-equal-offset) insert
                // (§9.3 running-offset rule). Positions are USV, so the shift
                // is the inserted text's USV (scalar) count — NOT its byte len
                // (A4-06: a byte shift over USV positions over-advances on
                // non-ASCII). Written in ONE batched `for_each_cursor` call
                // (exactly one `cursors`/`primary_index`/`position`
                // `Signal::set` — the AC #25 STRICT `==1` atomicity gate).
                let inserted = text.chars().count();
                if let Some(caret) = self.caret.peek().as_ref() {
                    caret.for_each_cursor(|idx, old| {
                        let original = cursors.get(idx).map(|c| c.position).unwrap_or(old.position);
                        let shift =
                            cursors.iter().filter(|c| c.position <= original).count() * inserted;
                        CursorPos::point(original + shift)
                    });
                }

                // The real `Signal::set` repaint route (same as the
                // single-cursor arm below).
                self.publish_observation();
                return true;
            }
        }

        // C6 — single-cursor: caret-anchored insert via the shared core (splice
        // AT the caret / replace the active selection), replacing the pre-C6
        // END-anchored `replace(len..len, text)`. The `EditHistory<openapp_text::GapBuffer>`
        // caret-aware undo pair is preserved inside `insert_at_caret`.
        self.insert_at_caret(text)
    }

    /// **C6 — caret-anchored insert** (single-cursor path). Build an
    /// [`crate::editor::caret_edit::EditTarget`] and delegate to
    /// [`crate::editor::caret_edit::insert_at_caret`]. Returns `true` when the model was
    /// mutated. A no-caret-installed area (pre-focus race) returns `false`.
    fn insert_at_caret(&self, text: &str) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Insert(text),
            false,
            self.max_length,
            || self.publish_observation(),
        )
    }

    /// **C6 — caret-anchored Backspace.** Delete the grapheme BEFORE the caret
    /// (or the active selection), moving the caret to the deletion point.
    /// Returns `true` when the model was mutated (the caller then calls
    /// `ctx.damage_caret()` + `publish_observation`).
    fn backspace_at_caret(&self) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Backspace,
            false,
            self.max_length,
            || self.publish_observation(),
        )
    }

    /// **C6 — caret-anchored forward Delete.** Delete the grapheme AFTER the
    /// caret (or the active selection), leaving the caret put. Returns `true`
    /// when the model was mutated. With no caret installed forward-delete is a
    /// no-op (there is no caret to delete in front of).
    fn delete_at_caret(&self) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Delete,
            false,
            self.max_length,
            || self.publish_observation(),
        )
    }

    /// **Pre-edit snapshot for the multi-cursor secondary shift.**
    /// Backspace / forward-Delete / paste act on the PRIMARY caret only; in
    /// multi-cursor mode every SECONDARY cursor must then slide by the edit's
    /// USV delta (a deletion of `k` USVs before a secondary shifts it back by
    /// `k`). Returns `None` unless a multi-cursor edit is actually pending
    /// (`multi_cursor` on AND > 1 live cursor), so the single-cursor path pays
    /// nothing. Captured BEFORE the primary edit; [`Self::shift_secondary_cursors`]
    /// consumes it AFTER.
    fn multicursor_edit_snapshot(&self) -> Option<MultiCursorEditSnapshot> {
        if !self.multi_cursor {
            return None;
        }
        let caret_guard = self.caret.peek();
        let caret = caret_guard.as_ref()?;
        let (cursors, primary_idx) = caret.peek_snapshot();
        if cursors.len() <= 1 {
            return None;
        }
        let primary = cursors.get(primary_idx).copied()?;
        let primary_before = primary.position;
        let (sel_start, sel_len) = match primary.anchor {
            Some(a) => (
                a.min(primary_before),
                a.max(primary_before) - a.min(primary_before),
            ),
            None => (primary_before, 0),
        };
        let usv_len_before = {
            let model = self.model.borrow_untracked();
            model.byte_to_caret_pos(model.len()).0
        };
        Some(MultiCursorEditSnapshot {
            usv_len_before,
            primary_before,
            sel_start,
            sel_len,
        })
    }

    /// **Slide the SECONDARY cursors after a primary-only edit.** The
    /// primary already sits at its post-edit position (the C6 edit moved it);
    /// this reconstructs the edit's USV footprint `(at, removed, inserted)` from
    /// the pre-edit `snap` plus the post-edit model length, then shifts every
    /// non-primary cursor by that footprint in ONE batched `for_each_cursor`
    /// write (the primary is returned unchanged, so it is never double-shifted).
    /// Without this the secondaries drift out of sync.
    fn shift_secondary_cursors(&self, snap: MultiCursorEditSnapshot) {
        let caret_guard = self.caret.peek();
        let Some(caret) = caret_guard.as_ref() else {
            return;
        };
        if caret.cursors_value().len() <= 1 {
            return;
        }
        let usv_len_after = {
            let model = self.model.borrow_untracked();
            model.byte_to_caret_pos(model.len()).0
        };
        let net = usv_len_after as isize - snap.usv_len_before as isize;
        let (at, removed, inserted) = if snap.sel_len > 0 {
            // Selection-replacing edit (paste over a selection, or a selection
            // delete): the removed span is the pre-edit primary selection.
            let removed = snap.sel_len;
            let inserted = (removed as isize + net).max(0) as usize;
            (snap.sel_start, removed, inserted)
        } else if net < 0 {
            // Pure deletion at a collapsed caret (Backspace / forward-Delete):
            // the primary now sits at the deletion start.
            let primary_after = caret.peek_position().0;
            (primary_after.min(snap.primary_before), (-net) as usize, 0)
        } else if net > 0 {
            // Pure insertion at a collapsed caret (paste with no selection).
            (snap.primary_before, 0, net as usize)
        } else {
            return; // no net change and no selection ⇒ nothing to slide.
        };
        let primary_idx = caret.primary_index_value();
        caret.for_each_cursor(|idx, old| {
            if idx == primary_idx {
                old
            } else {
                let position = shift_usv_offset(old.position, at, removed, inserted);
                match old
                    .anchor
                    .map(|a| shift_usv_offset(a, at, removed, inserted))
                {
                    Some(anchor) => CursorPos::range(anchor, position),
                    None => CursorPos::point(position),
                }
            }
        });
    }

    fn handle_shortcut(&self, key: &Key, modifiers: Modifiers) -> Option<EventResult> {
        crate::editor::input::shortcut(
            key,
            modifiers,
            &self.actions,
            |direction| {
                crate::editor::caret_edit::restore_text_history(
                    &self.model,
                    self.caret.peek().as_ref(),
                    direction,
                )
            },
            || {
                let snapshot = self.multicursor_edit_snapshot();
                self.actions.paste();
                if let Some(snapshot) = snapshot {
                    self.shift_secondary_cursors(snapshot);
                }
                self.publish_observation();
            },
        )
    }

    // SA23 Fix 2 — Cmd+C copy.
    //
    // **Phase 3.1 D2 BINDING.** Byte-domain text read; `BytePos`
    // throughout.
    // C8 — Cmd+C copy, SELECTION-AWARE (native semantics): copies exactly
    // the selected substring; with no selection, copy is a no-op (Cmd+A then
    // Cmd+C copies all).

    // SA23 Fix 2 / C8 — Cmd+X cut, SELECTION-AWARE (native semantics):
    // copies the selected substring then deletes exactly the selection
    // (caret collapses to its start); no selection → no-op. The deletion
    // routes through [`crate::editor::caret_edit::delete_selection`] → the
    // caret-aware [`EditHistory::replace_with_caret`] (D4 preserved: Cmd+Z
    // restores model AND caret). The caller (accel dispatch) publishes.

    // SA23 Fix 2 — Cmd+V paste. **P1.8.3-fix**: unconditional.
    //
    // **Phase 3.1 D4 BINDING (SA64 closure; P3.1.5 carrier).** Routes
    // the paste through [`EditHistory::replace_with_caret`] when the
    // model is an `EditHistory<openapp_text::GapBuffer>`; the post-paste caret advances
    // past the inserted text.
}

/// Pre-edit snapshot the multi-cursor secondary-shift consumes
/// after a primary-only Backspace / forward-Delete / paste. All fields are USV
/// — the units [`CursorPos.position`](openapp_text::CursorPos) is counted
/// in. See [`TextArea::multicursor_edit_snapshot`] /
/// [`TextArea::shift_secondary_cursors`].
struct MultiCursorEditSnapshot {
    /// Model USV length before the edit.
    usv_len_before: usize,
    /// Primary caret USV position before the edit.
    primary_before: usize,
    /// USV start of the primary selection before the edit (== `primary_before`
    /// when collapsed).
    sel_start: usize,
    /// USV length of the primary selection before the edit (`0` when collapsed).
    sel_len: usize,
}

/// Slide a USV offset across an edit that removed `removed` USVs and inserted
/// `inserted` USVs starting at USV `at` — the [`CursorPos`] shift contract
/// [`openapp_text::Caret::notify_edit_at`] documents. Offsets before `at` are
/// unmoved; offsets past the removed span shift by `inserted − removed`; an
/// offset inside the removed span collapses to the end of the inserted text.
/// (`offset ≥ at + removed ⇒ offset ≥ removed`, so `offset − removed` never
/// underflows.)
fn shift_usv_offset(offset: usize, at: usize, removed: usize, inserted: usize) -> usize {
    openapp_text::position_through_splice(
        offset,
        at,
        removed,
        inserted,
        openapp_text::AnchorGravity::After,
    )
}

// ─────────────────────────────────────────────────────────────────────────
// Free helpers — the `max_length` grapheme-cluster counting unit (mirrors the
// TextField reference; shared by the typing/paste/multi-cursor chokepoints + the
// IME adapter).
// ─────────────────────────────────────────────────────────────────────────

/// Programmatic-mutation handle for [`TextArea`].
///
/// Sibling of [`crate::TextFieldHandle`] — identical 8-method
/// surface. Constructed via [`TextAreaBuilder::handle`] BEFORE
/// `.build()`. See `TextFieldHandle` for canonical rustdoc on
/// cleanup semantic ("works-with-stale-state"), clone semantics, and
/// `widget_id()` lifecycle.
///
/// # Statically distinct from `TextFieldHandle`
///
/// `TextFieldHandle` and `TextAreaHandle` are different
/// concrete types. A handle to a TextArea cannot be passed to an API
/// expecting a TextField handle at the type level — no runtime kind
/// discrimination is required.
pub struct TextAreaHandle<M: TextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    /// The edit gate's refusal reading, shared with the builder from the start.
    refusal: openapp_signals::ReadSignal<Option<crate::TextInputRefusal>>,
    spellcheck: openapp_signals::SignalBinding<bool>,
    inner: openapp_text::SharedTextModel<M>,
    widget_id_cell: openapp_widget::IdPublication,
    caret: Signal<Option<Caret>>,
    /// The widget's `submitted` one-shot slot.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    context_menu_activated: Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>>,
    context_menu_owner: std::rc::Weak<crate::context_menu::ContextMenuBinding>,
    /// Shared observation Signal bundle. Mirror of
    /// [`crate::TextFieldHandle`]'s field.
    observation: Rc<crate::editor::observation::EditorObservation>,
}

impl<M: TextModel + 'static> Clone for TextAreaHandle<M> {
    fn clone(&self) -> Self {
        TextAreaHandle {
            actions: Rc::clone(&self.actions),
            refusal: self.refusal.clone(),
            spellcheck: self.spellcheck.clone(),
            inner: self.inner.clone(),
            widget_id_cell: self.widget_id_cell.clone(),
            caret: self.caret.clone(),
            submitted: Rc::clone(&self.submitted),
            context_menu_activated: Rc::clone(&self.context_menu_activated),
            context_menu_owner: self.context_menu_owner.clone(),
            observation: Rc::clone(&self.observation),
        }
    }
}

impl<M: TextModel + 'static> TextAreaHandle<M> {
    /// Last budget/composition refusal: `None` until the editor refuses an
    /// edit, then the latest refusal. Repeated identical refusals retain the
    /// same value. The signal is the same one before and after the builder is
    /// finalized, so a handle taken from the builder can bind it at once. No
    /// source or history is owned.
    pub fn input_refusal_signal(
        &self,
    ) -> openapp_signals::ReadSignal<Option<crate::TextInputRefusal>> {
        self.refusal.clone()
    }
    /// Checked verbatim replacement using the same early byte gate as input.
    /// Before builder finalization or during composition it refuses unchanged.
    /// The existing replace/set_text remain trusted programmatic doors.
    pub fn replace_checked(
        &self,
        range: std::ops::Range<usize>,
        text: &str,
    ) -> Result<usize, openapp_text::TextError> {
        let editor = self
            .actions
            .get()
            .ok_or(openapp_text::TextError::EditInProgress)?;
        crate::editor::admission::checked(editor, Some(range), text)
    }
    /// Replace all source through the checked byte-admission door, without
    /// truncation or aborting live composition on refusal.
    pub fn set_text_checked(&self, text: &str) -> Result<usize, openapp_text::TextError> {
        let editor = self
            .actions
            .get()
            .ok_or(openapp_text::TextError::EditInProgress)?;
        crate::editor::admission::checked(editor, None, text)
    }

    /// Copy through the shared editor policy after the builder is finalized;
    /// `true` when the command ran (one return shape on every
    /// editor handle). `false` before the builder is finalized.
    pub fn copy(&self) -> bool {
        self.actions.get().is_some_and(|editor| editor.copy())
    }

    /// Cut through the shared editor policy after the builder is finalized;
    /// `true` when the command ran (one return shape on every
    /// editor handle). `false` before the builder is finalized.
    pub fn cut(&self) -> bool {
        self.actions.get().is_some_and(|editor| editor.cut())
    }

    /// Paste through the shared editor policy after the builder is finalized;
    /// `true` when the command ran (one return shape on every
    /// editor handle). `false` before the builder is finalized.
    pub fn paste(&self) -> bool {
        self.actions.get().is_some_and(|editor| editor.paste())
    }

    /// Set the same spellcheck source configured by the builder.
    pub fn set_spellcheck(&self, enabled: bool) {
        self.spellcheck.set_if_changed(enabled);
    }

    /// Read the bound model's full plaintext.
    ///
    /// See the TextFieldHandle sibling.
    pub fn text(&self) -> openapp_text::TextView {
        self.inner.text_view()
    }

    /// Length of the bound model in bytes.
    ///
    /// See the TextFieldHandle sibling — the public API speaks `usize`;
    /// the inner `BytePos` is extracted via `.0`.
    pub fn length(&self) -> usize {
        self.inner.borrow_untracked().len().0
    }

    /// Replace a byte range with `replacement`.
    ///
    /// See the TextFieldHandle sibling.
    pub fn replace(&self, range: Range<usize>, replacement: &str) -> Result<usize, TextError> {
        crate::editor::caret_edit::programmatic_replace(
            &self.inner,
            &self.caret,
            Some(range),
            replacement,
            || {
                if let Some(editor) = self.actions.get() {
                    editor.publish_programmatic();
                }
            },
        )
    }

    /// Replace the entire content with `text`.
    pub fn set_text(&self, text: &str) {
        let result = crate::editor::caret_edit::programmatic_replace(
            &self.inner,
            &self.caret,
            None,
            text,
            || {
                if let Some(editor) = self.actions.get() {
                    editor.publish_programmatic();
                }
            },
        );
        debug_assert!(
            result.is_ok(),
            "whole-model replacement failed: {:?}",
            result.err()
        );
    }

    /// Clear the bound model.
    pub fn clear(&self) {
        self.set_text("");
    }

    /// Cancel any in-flight IME composition cleanly, restoring
    /// the pre-composition buffer and clearing the marker + bookkeeping. Returns
    /// whether a composition was active. Mirrors
    /// [`crate::TextFieldHandle::abort_composition`] — the `text_area_bound`
    /// signal->field sync calls this BEFORE `set_text` so an external write that
    /// lands during composition cannot leave `composition_range()` dangling into
    /// the freshly-written text (which the next IME commit would slice through
    /// and corrupt).
    pub(crate) fn abort_composition(&self) -> bool {
        crate::editor::caret_edit::abort_composition(&self.inner)
    }

    /// The active IME composition's marked byte range, if a composition is in
    /// flight. Mirrors [`crate::TextFieldHandle::composition_range`].
    pub fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.borrow_untracked().composition_range()
    }

    /// Clone the widget's bound [`Caret`] (read-only snapshot).
    pub fn caret(&self) -> Option<Caret> {
        self.caret.peek().clone()
    }

    /// Queue focus through this editor's owning window. One latest request
    /// may wait for its first mount; retirement cancels it. Hidden, disabled,
    /// or modal-blocked targets are refused without retrying.
    pub fn focus(&self) {
        self.widget_id_cell.focus();
    }
    /// Reveal the mounted editor without changing keyboard focus.
    pub fn reveal(&self) {
        self.widget_id_cell.reveal();
    }
    /// Focus, then select all only on acceptance, using the normal IME-aware
    /// editor selection path. A refused request leaves selection unchanged.
    ///
    /// Focus requests are last-wins per window: if another focus request for
    /// the same window is queued before its next frame, only the later one is
    /// applied, and this call's select-all is dropped without running (traced
    /// as `focus::command_dropped`).
    pub fn focus_and_select_all(&self) {
        let actions = self.actions.clone();
        let inner = self.inner.clone();
        let caret = self.caret.clone();
        self.widget_id_cell.focus_then(move || {
            crate::editor::selection::select_all(crate::editor::selection::model_selection(
                &actions, &inner, &caret,
            ));
        });
    }

    /// Select the full document via
    /// [`Caret::set_selection`]`(CaretPos(0)..usv_len)`.
    ///
    /// See the TextFieldHandle sibling.
    pub fn select_all(&self) {
        crate::editor::selection::select_all(crate::editor::selection::model_selection(
            &self.actions,
            &self.inner,
            &self.caret,
        ));
    }

    /// Select an ARBITRARY range on the bound caret and publish it.
    ///
    /// `range` is in **USV units** (Unicode scalar values — the same unit as
    /// [`Caret::position_signal`] / [`Self::selection_signal`], and as
    /// [`Self::select_all`]'s `0..usv_len`); for ASCII this equals byte offsets.
    /// The range may span newlines (a `TextArea` is multi-line). `range.start`
    /// becomes the selection anchor, `range.end` the caret position (a reversed
    /// range selects backward). No-op if no caret is installed yet (pre-arena
    /// insertion).
    ///
    /// This is the programmatic, arbitrary-range sibling of [`Self::select_all`]
    /// — the observation counterpart of [`Self::selection_signal`].
    ///
    /// **Both endpoints are CLAMPED to the content length** (in USV
    /// units — the area's [`TextModel::byte_to_caret_pos`] of
    /// [`TextModel::len`]). An out-of-range endpoint (e.g. `usize::MAX`) is
    /// snapped to the end of the content rather than stored verbatim, so the
    /// stored selection never runs past the text and a following
    /// `caret_rect` / glyph-slicing paint cannot index out of bounds. The
    /// public API is hardened here regardless of the prior "caller's
    /// responsibility" note (mirrors `TextFieldHandle::select`).
    pub fn select(&self, range: Range<usize>) {
        crate::editor::selection::select_model_range(&self.inner, &self.caret, range);
    }

    /// Canonical [`WidgetId`] minted by [`openapp_widget::WidgetArena::insert_dyn`].
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.widget_id_cell.read_only().peek()
    }

    // ── P1.8.4 Signal observers (sibling of TextFieldHandle) ──────────

    /// **ONE-SHOT event: Shift+Enter submitted the widget**, fired with the text at
    /// submit time (the same event the builder's `submitted()` mints). Owner
    /// ruling #1: subscribe and keep the `Subscription` alive.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// Reactive plaintext mirror. Updates on every model mutation.
    /// See [`crate::TextFieldHandle::text_signal`] for canonical
    /// rustdoc.
    pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView> {
        self.observation.publication.text_signal()
    }

    /// Reactive byte-length mirror. Cheap. `Signal<usize>` is an owning
    /// handle; `clone()` shares the cell.
    pub fn length_signal(&self) -> openapp_signals::ReadSignal<usize> {
        self.observation.publication.length_signal()
    }

    /// Read-only observation of the canonical optional Caret binding.
    /// Registration or replacement changes this handle; movement is observed
    /// through the Caret's position and selection projections.
    pub fn caret_signal(&self) -> openapp_signals::ReadSignal<Option<Caret>> {
        self.caret.read_only()
    }

    /// Read-only normalized primary selection in Unicode scalar value units.
    /// Derived from the canonical optional Caret binding and its cursor state,
    /// including keyboard, pointer, IME and programmatic mutations. The value
    /// updates at normal derived settling; no manual publication is required.
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<Option<Range<usize>>> {
        self.observation.selection.clone()
    }

    /// Reactive focus-flag mirror. `Signal<bool>` is an owning handle;
    /// `clone()` shares the cell.
    pub fn has_focus_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.observation.has_focus.clone()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — composition + the IME hooks (per P2.6) + lazy text-model hook
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> openapp_widget::Sizable for TextArea<M> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl<M: TextModel + 'static> openapp_widget::Accessible for TextAreaBuilder<M> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M: TextModel + 'static> TextArea<M> {
    fn apply_ax_selection(
        &self,
        anchor: openapp_a11y::AxTextPosition,
        focus: openapp_a11y::AxTextPosition,
    ) {
        let text = self.plaintext_for_findable();
        let paragraph = self.ax_geometry_paragraph(&text);
        let selection = self.ax_selection.resolve(
            &*self.model.borrow_untracked(),
            &text,
            paragraph.as_deref(),
            anchor,
            focus,
        );
        selection.apply(self.caret.peek().as_ref());
    }
}

impl<M: TextModel + 'static> Widget for TextArea<M> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        crate::editor::accessibility::actions(target, true, |anchor, focus| {
            self.apply_ax_selection(anchor, focus)
        })
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.actions.gate.disabled_source())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::text_field_slots(theme),
            crate::pseudo_state_paint::text_family_states(state),
        )
    }
    /// focus-outline — a focus ring sits outside the area.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Capped areas track their declared viewport offset before preparing ink.
        if self.max_rows.is_some() {
            let _ = self.scroll.offset_signal().get();
        }
        self.prepare_text_geometry(ctx, bounds);
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    /// The runtime hold retires an in-flight selection drag (cancel,
    /// focus loss, a positionless release, …) without extending it.
    fn cancel_pointer_gesture(&self) {
        self.selection.stop_drag();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Completion is already authorized by the runtime. Do not re-run an
        // input edit or let a later disabled-state change suppress publication.
        if let Some(result) =
            crate::editor::ime::notification(ctx, event, self.layout_bounds.get(), || {
                self.publish_observation();
            })
        {
            return result;
        }

        if crate::editor::caret_edit::breaks_typing_run(event) {
            self.model.borrow_mut().break_typing_run();
        }

        // Card IG — disabled input gate. A `disabled(true)` area is inert to ALL
        // input. `is_focusable()` is false so the tab-ring / auto-focus-fallback
        // / auto-focus-at-mount never focus it, but a plain click's own
        // `request_focus` AND every mutating edit arm bypass focusability, so
        // short-circuit the whole dispatch here. `Ignored` keeps a disabled
        // control click-transparent to its container. `peek()` reads the
        // reactive flag without subscribing (event dispatch, not reactive scope).
        if !self.actions.gate.permits_input() {
            return EventResult::Ignored;
        }
        // transitions before any other event handling.
        if let Some(result) = crate::editor::input::primary_paste(
            ctx,
            event,
            self.actions.gate.permits_edit(),
            |text| {
                self.actions.gate.admit_non_ime(&self.model).is_ok()
                    && self
                        .actions
                        .gate
                        .admit_bytes(self.model.borrow_untracked().len().0, 0, text, false)
                        .is_ok()
            },
            |pos| {
                self.place_caret_at(pos);
            },
            |text| self.insert_at_caret(text),
        ) {
            return result;
        }
        let _primary_publisher = openapp_platform_services::primary_selection::on_return(|| {
            crate::editor::input::publish_primary(
                true,
                &self.model,
                &self.caret,
                &self.primary_selection,
            );
        });
        match event {
            UiEvent::FocusGained => {
                // select-all-on-focus — native "tab into a field selects it".
                // Selects the whole content (spanning newlines) + publishes the
                // new selection; damage the caret + selection region so the
                // highlight repaints this frame. Guarded by the builder flag; a
                // collapsed/empty area is a no-op inside `select_all_content`.
                if self.select_all_on_focus {
                    crate::editor::selection::select_all(self.actions.selection_document());
                    ctx.damage_caret();
                    ctx.damage_selection();
                }
                return EventResult::Handled;
            }
            UiEvent::FocusLost => {
                return EventResult::Handled;
            }
            _ => {}
        }
        if let UiEvent::KeyDown { key, modifiers, .. } = event {
            if let Some(handled) = self.handle_shortcut(key, *modifiers) {
                // C8 — the select-all chord (Cmd+A) mutates only the caret's
                // selection (no model version bump), and the highlight is now
                // VISIBLE — damage the selection region + caret here at the
                // dispatch edge (the shortcut helper runs without `ctx`).
                if openapp_platform::EditCommand::from_key(
                    key,
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) == Some(openapp_platform::EditCommand::SelectAll)
                {
                    ctx.damage_caret();
                    ctx.damage_selection();
                }
                return handled;
            }
        }
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
            ..
        } = event
            && self.model.borrow_untracked().composition_range().is_none()
            && self.key_claim.peek().claims(key, modifiers)
        {
            self.claimed_keys.fire(openapp_widget::KeyEvent::new(
                key.clone(),
                *modifiers,
                *repeat,
            ));
            return EventResult::Handled;
        }
        if let Some(result) = crate::editor::input::dispatch(self, ctx, event) {
            return result;
        }
        match event {
            // Additive cursors use the shared painted-paragraph hit-test path.
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                modifiers,
                ..
            } if self.multi_cursor && modifiers.accelerator_class() => {
                if let Some(id) = ctx.widget_id() {
                    ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
                }
                if let Some(caret) = self.caret.peek().as_ref() {
                    let target = self.point_target(caret);
                    if let Some((position, _)) =
                        crate::editor::caret_edit::hit_at(&target, *pos, self.layout_bounds.get())
                    {
                        caret.add_cursor(position.0, false);
                        self.publish_observation();
                        ctx.damage_caret();
                        ctx.damage_selection();
                    }
                }
                EventResult::Handled
            }
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            }
            | UiEvent::MouseMove { .. }
            | UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => crate::editor::selection::handle_pointer(
                self,
                ctx,
                event,
                |pos| self.place_caret_at(pos),
                || self.pressed_caret.set(self.caret_model_byte()),
            ),
            UiEvent::MouseDown {
                button: MouseButton::Right,
                pos,
                modifiers,
                ..
            } => self.handle_right_click(ctx, *pos, *modifiers),
            UiEvent::KeyDown {
                key: Key::Escape, ..
            } if self.multi_cursor => {
                if let Some(caret) = self.caret.peek().as_ref() {
                    caret.clear_secondary_cursors();
                }
                // P4.2.2 one-state migration: publish the caret change
                // through the existing `observation.*` Signal path (replaces
                // the no-op `ctx.request_repaint()` coda). Called outside the
                // `self.caret` borrow above.
                self.publish_observation();
                EventResult::Handled
            }
            // C6 — caret-anchored Backspace / forward-Delete. Deletes the
            // grapheme BEFORE / AFTER the caret (or the active selection),
            // replacing the pre-C6 END-anchored `prev_boundary(len)..len` delete +
            // SA78 caret-end-clamp: the caret moves to the deletion point (always
            // `<= new len`), so the next paint's `caret_rect` stays in-range with
            // no separate clamp. `ctx.damage_caret()` on a real edit (solid caret +
            // blink re-anchor + sliver damage).

            // ── C5 — keyboard caret navigation (multi-line area). ──
            // The structural no-op self-writes (`set_position(same_pos)`) the
            // Phase-3.1 arms carried are REPLACED by real navigation over the
            // model + the cached laid-out paragraph. Each arm moves the caret
            // and, on a real move, calls `ctx.damage_caret()` so the move
            // repaints ONLY the caret sliver (window-scoped, no full repaint).
            UiEvent::KeyDown {
                key: Key::Enter,
                modifiers,
                ..
            } => {
                // read_only — a read-only viewer's Enter is inert: no newline AND
                // no `on_submit` fire (mirroring the other edit gates + the
                // RichTextArea sibling's "no newline, no on_submit"). The
                // `handle_text_input("\n")` below is independently gated, but
                // returning here also keeps `on_submit` from firing on a read-only
                // area.
                if self.actions.gate.is_read_only() {
                    return EventResult::Handled;
                }
                // `submit_key` policy: by default Shift+Enter submits and a
                // plain Enter breaks the line; the `Enter` opt-in swaps them.
                let newline =
                    self.alt_enter_newline && modifiers.alt && !modifiers.accelerator_class();
                if !newline
                    && crate::editor::caret_edit::area_enter_submits(
                        self.submit_key.peek(),
                        modifiers.shift,
                    )
                {
                    self.submitted_keys.fire(openapp_widget::KeyEvent::new(
                        Key::Enter,
                        *modifiers,
                        false,
                    ));
                    crate::editor::caret_edit::submit(
                        ctx,
                        &self.submitted,
                        self.observation
                            .publication
                            .text_signal()
                            .peek()
                            .with(str::to_owned),
                        self.caret.peek().as_ref(),
                        self.submit_focus.peek(),
                    );
                    return EventResult::Handled;
                }
                // Q1 — Enter is a caret-anchored `\n` insert, identical to a
                // `TextInput` carrying a newline. It routes through the SAME
                // `handle_text_input` path as typed text so the '\n' SPLICES at
                // the caret (single-cursor: `insert_at_caret`; multi-cursor: the
                // batched running-offset write) and the caret advances PAST it —
                // instead of the pre-Q1 END-anchored `replace(len..len, "\n")` +
                // manual `+1` caret bump, which appended the newline at the
                // document END and desynced the caret. `handle_text_input`
                // publishes the observation internally; a real edit damages the
                // caret (solid caret + blink re-anchor + sliver damage), exactly
                // like the `TextInput` / Backspace / Delete arms.
                let mutated = self.handle_text_input("\n");
                if mutated {
                    ctx.damage_caret();
                }
                EventResult::Handled
            }
            // The multi-line Tab contract (see the type docs): a plain Tab
            // inserts a tab character at the caret. Shift+Tab, Ctrl+Tab and
            // Ctrl+Shift+Tab stay `Ignored`, so the runtime moves focus.
            UiEvent::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if self.tab == TabKey::Insert
                && crate::editor::caret_edit::plain_tab(*modifiers)
                && self.actions.gate.permits_edit() =>
            {
                if self.handle_text_input("\t") {
                    ctx.damage_caret();
                }
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn wants_tab(&self) -> bool {
        let takes_tab = match self.tab {
            TabKey::Insert => self.actions.gate.permits_edit(),
            TabKey::Bubble => true,
            TabKey::Focus => false,
        };
        takes_tab
            || (self.actions.gate.permits_input()
                && self.model.borrow_untracked().composition_range().is_none()
                && self.key_claim.peek().claims_plain(&Key::Tab))
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
    }

    /// A `disabled` area is NOT focusable (native contract: greyed
    /// out, no focus / keyboard / IME / selection). A `read_only` area stays
    /// focusable (still selectable + copyable). `peek()` is a non-subscribing
    /// read — this is a focus-system query, not a reactive scope.
    fn is_focusable(&self) -> bool {
        self.actions.gate.permits_input()
    }

    /// The framework IME model path (pre-edit + commit) is INERT for a
    /// `read_only` area (stays focusable / selectable / copyable, but IME must
    /// not collapse its selection / move its caret / bump its version) and for a
    /// `disabled` area (inert to ALL input; defense-in-depth for a
    /// programmatically-focused disabled area). Read by
    /// `Runtime::focused_is_ime_model_target`.
    fn accepts_text_input(&self) -> bool {
        self.actions.gate.permits_edit()
    }

    /// The theme-blind declaration (its SHAPE is cascade-independent); the
    /// row bands' VALUE is resolved against the stock ramp here and against
    /// the covering cascade in [`Widget::layout_style_resolved`].
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.rows_layout_style(
            &openapp_style::SpacingScale::baseline(),
            self.row_box_height(&openapp_style::ComputedStyle::root_default()),
        )
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.rows_layout_style(&cascade.spacing, self.row_box_height(cascade))
            .resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "TextArea"
    }

    /// **The FILL intrinsic.**
    ///
    /// `TextArea::layout` returns `c.max` UNCONDITIONALLY: the
    /// area FILLS its parent-assigned box on BOTH axes (and side-effects
    /// `scroll.viewport_size` / `content_size`). Its intrinsic IS the
    /// available box — a *circular* dependency on the parent's assignment.
    /// That makes it a leaf neither a rigid intrinsic
    /// ([`IntrinsicSize::rigid`](openapp_widget::IntrinsicSize::rigid), a definite `Length`, can't
    /// see the available HEIGHT) nor a `measure_context` (whose
    /// width-in input never receives a proposed HEIGHT) can reproduce.
    ///
    /// So it declares the third first-class mechanism:
    /// [`TaffyStyleContribution::IntrinsicFill`](openapp_widget::TaffyStyleContribution::IntrinsicFill) — "fill the parent-assigned
    /// box on both axes," stamped by the reconciler as `flex_grow 1` +
    /// `flex_shrink 1` + `flex_basis Length(0)` + `align_self Stretch` +
    /// `Auto × Auto` size. This reproduces the live `c.max` fill to parity
    /// (solo / flex-row / grid-cell).
    ///
    /// `Renderable::layout` is UNCHANGED — the scroll viewport/content_size
    /// side-effects keep firing once per live pass; this hook only adds the
    /// first-class connected-tree SOURCE.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }

    /// **Hug-preferred size (the IntrinsicFill × measure compose).** A pure
    /// `IntrinsicFill` leaf has ZERO intrinsic extent, so a hug-sized ancestor
    /// chain (a bare non-root `column()`, wrapped or not) silently renders the
    /// area 0-area. This closure feeds taffy's INTRINSIC sizing only — the
    /// reconciler keeps the fill facets and stamps an explicit ZERO min floor
    /// (declared `min_rows`/`max_rows` clamps still compose over it via the
    /// W1b `compose_min_floor`, which never weakens) — so hug ancestors read a
    /// real preferred extent (a size hint) while fill contexts and
    /// the no-displacement contract stay byte-identical. Metrics share the
    /// rows-machinery SSOT (`Self::row_box_height`).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.stamp_display_fold(theme);
        let _ = self.observation.publication.render_revision_signal().get();
        const HUG_PREFERRED_LINES: f32 = 4.0;
        const HUG_PREFERRED_WIDTH_LINES: f32 = 16.0;
        let row_h = self.row_box_height(theme);
        let insets = self.content_insets(&theme.spacing);
        let resolved =
            crate::typography::editor_cascade(theme, &self.slots, openapp_paint::TextKind::Label);
        let style = crate::typography::editor_text_style(
            &resolved,
            openapp_paint::Color::default(),
            Self::EDITOR_SHAPE,
        );
        let options = self.paragraph_options(&resolved);
        let map = self.paragraph_cache.display_map(&self.model);
        let hint_text = self.placeholder.get();
        let hint = self.paragraph_cache.placeholder_display(&hint_text);
        let display = if map.display().is_empty() {
            hint.into_owned()
        } else {
            map.display().to_owned()
        };
        let soft_wrap = self.soft_wrap;
        let alignment = self.vertical_align;
        let typography = crate::field_paragraph_cache::typography_key(
            &resolved,
            Self::EDITOR_SHAPE,
            &options,
            ctx.direction(),
        );
        let prepared = Rc::clone(&self.paragraph_cache);
        let cached = std::cell::RefCell::new(std::collections::HashMap::<
            u32,
            std::sync::Arc<openapp_text::LaidOutParagraph>,
        >::new());
        Some(Box::new(move |input| {
            let width = input.width.filter(|w| w.is_finite()).unwrap_or_else(|| {
                insets
                    .expand(Size {
                        width: row_h * HUG_PREFERRED_WIDTH_LINES,
                        height: 0.0,
                    })
                    .width
            });
            let height = input.height.unwrap_or_else(|| {
                insets
                    .expand(Size {
                        width: 0.0,
                        height: row_h * HUG_PREFERRED_LINES,
                    })
                    .height
            });
            let size = Size { width, height };
            let bands = insets.bounded(size);
            let shape_width = if soft_wrap {
                bands.deflate(size).width
            } else {
                f32::INFINITY
            };
            let mut cache = cached.borrow_mut();
            #[allow(clippy::arc_with_non_send_sync)]
            let paragraph = cache.entry(shape_width.to_bits()).or_insert_with(|| {
                prepared
                    .geometry_paragraph(
                        &display,
                        crate::field_paragraph_cache::width_centipx(shape_width),
                        &typography,
                    )
                    .unwrap_or_else(|| {
                        std::sync::Arc::new(
                            openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
                                &display,
                                &style,
                                shape_width,
                                options,
                                crate::typography::MEASURE_FALLBACK,
                            ),
                        )
                    })
            });
            let origin = bands.edges().top
                + alignment.offset(
                    bands.deflate(size).height,
                    openapp_paint::Paragraph::intrinsic_size(&**paragraph).height,
                );
            openapp_widget::Measured::new(size).with_first_baseline(
                openapp_paint::Paragraph::first_baseline(&**paragraph)
                    .map(|baseline| origin + baseline),
            )
        }))
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        self.actions.gate.attach_mounted(mount);
        mount.publish_id(&self.widget_id_cell);
        self.mounted.set(Some(mount.mounted_node()));
        *self.actions.repaint.borrow_mut() = Some(mount.repaint_handle());
        // w5-14b — a `.max_rows`-capped area is an editor viewport: the runtime
        // drives its wheel (`EdgePolicy::Contain` — an editor viewport never
        // lets the page scroll under the pointer) and commits its extents (the
        // text view inside the padding; the shaped paragraph). An unset area
        // grows with its content and declares nothing.
        if self.max_rows.is_some() {
            mount.scroll_viewport(
                openapp_widget::ScrollViewport::new(
                    &self.scroll,
                    openapp_widget::ScrollAxes::Vertical,
                    openapp_widget::EdgePolicy::Contain,
                )
                .viewport(|area: &Self, ctx, bounds| {
                    // The text view's rows (inside the top / bottom padding),
                    // running to the trailing edge: the bar sits at the
                    // widget's edge over the padding, as CodeArea's (w5-14c;
                    // mirrored under RTL). Only the height scrolls.
                    let pad = area.resolved_padding();
                    let body = openapp_geo::ContentInsets::new(pad).deflate(bounds.size);
                    let logical = Rect::new(
                        bounds.origin.x + pad.left,
                        bounds.origin.y + pad.top,
                        (bounds.size.width - pad.left).max(0.0),
                        body.height,
                    );
                    // Same Committed allocation: orient its leading padding
                    // before the runtime installs the declared viewport.
                    let mut visual = logical;
                    visual.origin.x = bounds.origin.x
                        + ctx.direction.leading_offset(
                            bounds.size.width - visual.size.width,
                            visual.origin.x - bounds.origin.x,
                        );
                    visual
                })
                .extent(|area: &Self, _ctx, _bounds| area.text_extent.get())
                .follow(|area: &Self, _, _| area.caret_follow.get())
                // w7-15c — the caret / find-match follow (`Self::vscroll_offset`).
                // w5-14c — the runtime paints the capped area's bar and owns
                // its drag.
                .scrollbar(
                    openapp_widget::ScrollbarKind::Interactive,
                    openapp_widget::ScrollbarMode::Auto,
                ),
            );
        }
        let my_id = mount.widget_id();
        // Card `w3-03`: the layout reads this node's PRODUCED bits.
        if let Some(source) = mount.arena().pseudo_state_source(my_id) {
            mount.bind(&self.node_states, source);
        }

        // p6-08 partial-repaint: bind the spell runner to THIS widget. A field-
        // tier widget has no scroll-independent per-line geometry the mapper
        // could read without re-shaping the paragraph, so a landed pass damages
        // the widget's whole local box — which for a bounded field/area IS the
        // squiggle's neighborhood. (The document tier, whose box is a whole
        // window, maps to per-block bands instead.)
        crate::editor::construction::mount(
            &self.actions,
            mount,
            self.widget_id_cell.read_only(),
            self.ime_binding(),
            self.auto_focus,
        );
    }

    /// Expose the live find capability; the arena owns its index and lifetime.
    fn as_findable(&self) -> Option<&dyn openapp_widget::Findable> {
        if !self.register_as_findable {
            return None;
        }
        Some(self)
    }

    /// Page-scope find participation. An
    /// `exclude_from_find()` area (`register_as_findable == false`) is
    /// [`Excluded`](openapp_widget::FindParticipation::Excluded) so a page-wide
    /// ⌘F skips it via BOTH the precise walk (its `as_findable` is already
    /// `None`) AND the accessible-text fallback. Every other area participates
    /// via `Auto`. Mirrors `TextField::find_participation` (a TextArea carries
    /// no `password` leg).
    fn find_participation(&self) -> openapp_widget::FindParticipation {
        if !self.register_as_findable {
            openapp_widget::FindParticipation::Excluded
        } else {
            openapp_widget::FindParticipation::Auto
        }
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when `TextAreaBuilder::accessibility`
    /// was called to opt the widget into AT publishing. Mirrors the
    /// opt-in shape of `TextField::accessibility` per the sibling
    /// rustdoc in `crates/openapp-widgets/src/text_field.rs`.
    ///
    /// The published `value` field carries the bound text-model's
    /// current content via `Self::plaintext_for_findable` (the same
    /// shared `openapp_text::SharedTextModel<M>` read used by Findable). Reads
    /// `is_disabled.get()` (non-subscribing inside the
    /// `Runtime::publish_ax` call site) for `state.disabled`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card B — text inputs PUBLISH BY DEFAULT (web
        // parity: an <input> is always in the a11y tree). Name ladder:
        // explicit override > labelled_by relation (resolved at the
        // consumer, not copied here) > unnamed (a11y_audit flags it — unless a
        // labelled_by edge is wired).
        //
        // a11y-airtight NS-tier — the placeholder is NO LONGER a name rung; it
        // is a HINT, published on the dedicated accesskit Placeholder channel
        // via `state.placeholder` (folding it into `name` made VoiceOver
        // announce the field's label as its placeholder).
        //
        // a11y-airtight — a TextArea is a MULTI-line editor: its default AX role
        // is `MultilineTextField` (accesskit `Role::MultilineTextInput`) so an AT
        // announces an editor with line/caret navigation, not a one-line field.
        // An explicit a declared role (`Accessible::accessibility_role`) override still wins.
        Some(crate::editor::accessibility::node(
            openapp_a11y::AxRole::MultilineTextField,
            self.plaintext_for_findable(),
            self.placeholder.peek(),
            &self.actions.gate,
        ))
    }

    /// Browse-mode TEXT SEMANTICS (a11y-airtight) — one [`AxTextRun`](openapp_a11y::AxTextRun) per line
    /// (text INCLUDING the hard break) with per-grapheme `character_lengths` +
    /// `word_starts`, plus the live caret/selection as `(anchor, focus)` run
    /// positions. The publish engine expands the runs into synthetic
    /// `Role::TextRun` children, which is what flips
    /// `accesskit_consumer::supports_text_ranges` and exposes
    /// `AXSelectedTextRange` / `AXNumberOfCharacters` / caret-line reporting to
    /// VoiceOver.
    ///
    /// Reads the MODEL plaintext (same source as the node `value`), so an active
    /// IME preedit — which lives IN the composition-aware model — is reflected,
    /// and an IME CANCEL (which reverts the model + republishes AX, the
    /// `da1961a98` leg) is followed automatically. Pixel geometry
    /// (`AXBoundsForRange`) is not published; selection / caret / line
    /// reporting are exact without it (the accesskit degradation contract).
    ///
    /// **Pixel geometry (magnifier / Voice-Control caret tracking).** The runs
    /// are carved by PAINTED ROW (a soft-wrapped row is its own
    /// consumer line, the paragraph runs on to the hard break), so each VISIBLE
    /// run lies on one row and carries `bounds` + per-character
    /// `character_positions` / `widths` read off the LAST-PAINTED cached
    /// (soft-wrapped) paragraph (`Self::ax_geometry_paragraph`). Off-screen
    /// runs degrade to geometry-less runs (per the RichDocArea visible-band
    /// precedent — no magnifier tracks an off-screen caret). A `text_transform`
    /// area (display bytes ≠ AX bytes) degrades wholesale.
    fn accessibility_text(&self) -> Option<openapp_widget::AxTextContent> {
        let text = self.plaintext_for_findable();
        let para = self.ax_geometry_paragraph(&text);
        let rtl_base = crate::text_ax::ax_base_rtl(&text, para.as_deref());
        // Widget-local content origin: the area draws its paragraph at
        // `bounds.origin + PADDING` — `PADDING.left` horizontally (card
        // `w5-141c`: was `0.0`, "no horizontal padding", which shifted every
        // frame left by the inset), `content_pad_top` (PADDING.top + vertical
        // scroll + vertical-align) vertically. `viewport_h` gates the visible
        // band.
        let base_x = self.resolved_padding().left;
        let base_y = self.content_pad_top();
        let viewport_h = self
            .layout_bounds
            .get()
            .map(|b| b.size.height)
            .unwrap_or(0.0);
        // Card `w5-165`: each line splits at its painted rows (a soft-wrapped
        // row is one consumer line), then into its direction runs; recorded
        // for the inbound mapping.
        let rows = para
            .as_deref()
            .map(|p| crate::text_ax::row_starts(p, &text))
            .unwrap_or_default();
        let spans = crate::text_ax::ax_run_spans_rows(&text, |_| rtl_base, &rows);
        let content = crate::editor::accessibility::content(
            &self.model,
            &self.caret,
            &text,
            &spans,
            crate::editor::accessibility::TextGeometry {
                paragraph: para.as_deref(),
                origin: Point::new(base_x, base_y),
                viewport_height: Some(viewport_h),
                byte_limit: usize::MAX,
            },
        );
        self.ax_selection.publish(spans);
        Some(content)
    }
}

impl<M: TextModel + 'static> openapp_widget::__private::WidgetProbes for TextArea<M> {
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Test-support: setter for tests that drive Caret + registry directly
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> TextArea<M> {}

// ─────────────────────────────────────────────────────────────────────────
// Inline tests
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> crate::editor::binding::BoundText for TextAreaHandle<M> {
    fn cancel_composition(&self) {
        self.abort_composition();
    }
    fn current_text(&self) -> String {
        self.text().with(str::to_owned)
    }
    fn replace_text(&self, text: &str) {
        self.set_text(text);
    }
}

impl<M: TextModel + 'static> crate::editor::input::ModelInput<M> for TextArea<M> {
    const SINGLE_LINE: bool = false;
    fn input_text(&self, text: &str) -> bool {
        self.handle_text_input(text)
    }
    fn input_delete(&self, backward: bool) -> bool {
        let snapshot = self.multicursor_edit_snapshot();
        let changed = if backward {
            self.backspace_at_caret()
        } else {
            self.delete_at_caret()
        };
        if changed && let Some(snapshot) = snapshot {
            self.shift_secondary_cursors(snapshot);
        }
        changed
    }
    fn navigation_band(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        self.caret_nav_vscroll_band()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_main<R, F>(f: F) -> R
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        crate::test_worker::on_main(f)
    }

    #[test]
    fn text_area_constructs_via_builder() {
        on_main(|| {
            let _w: TextArea<openapp_text::GapBuffer> =
                text_area(openapp_text::GapBuffer::from("hello")).build();
        });
    }

    #[test]
    fn text_area_multi_cursor_default_is_false() {
        on_main(|| {
            let w: TextArea<openapp_text::GapBuffer> =
                text_area(openapp_text::GapBuffer::new()).build();
            assert!(!w.multi_cursor);
        });
    }

    #[test]
    fn text_area_soft_wrap_default_is_true() {
        on_main(|| {
            let w: TextArea<openapp_text::GapBuffer> =
                text_area(openapp_text::GapBuffer::new()).build();
            assert!(w.soft_wrap);
        });
    }

    #[test]
    fn text_area_builder_methods_apply() {
        on_main(|| {
            let w: TextArea<openapp_text::GapBuffer> = text_area(openapp_text::GapBuffer::new())
                .placeholder("Type here…")
                .multi_cursor(true)
                .soft_wrap(false)
                .build();
            assert_eq!(w.placeholder.peek(), "Type here…");
            assert!(w.multi_cursor);
            assert!(!w.soft_wrap);
        });
    }

    #[test]
    fn text_area_multi_cursor_disabled_ignores_cmd_click() {
        on_main(|| {
            let w: TextArea<openapp_text::GapBuffer> = text_area(openapp_text::GapBuffer::new())
                .multi_cursor(false)
                .build();
            assert!(!w.multi_cursor);
        });
    }

    // ─────────────────────────────────────────────────────────────────
    // P1.8.3 inline tests — TextAreaHandle (2 required by AC #14)
    // ─────────────────────────────────────────────────────────────────

    /// AC #14 binding: handle reads text via the shared
    /// `Rc<RefCell<EditHistory<openapp_text::GapBuffer>>>` clone.
    #[test]
    fn text_area_handle_reads_text_via_shared_rc() {
        on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from("seed text"));
            let builder = text_area(model);
            let handle = builder.handle();
            let _widget = builder.build();
            assert_eq!(handle.text(), "seed text");
            assert_eq!(handle.length(), 9);
            handle.replace(0..4, "REPLACED").expect("valid range");
            assert_eq!(handle.text(), "REPLACED text");
        });
    }

    /// AC #14 binding: out-of-bounds replace returns
    /// `Err(TextError::InvalidByteRange)`.
    #[test]
    fn text_area_handle_replace_propagates_text_error() {
        on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from("abc"));
            let builder = text_area(model);
            let handle = builder.handle();
            let _widget = builder.build();
            let result = handle.replace(100..200, "x");
            assert!(
                matches!(result, Err(openapp_text::TextError::InvalidByteRange)),
                "expected InvalidByteRange, got {:?}",
                result,
            );
            assert_eq!(handle.text(), "abc");
        });
    }

    // ─────────────────────────────────────────────────────────────────
    // P1.8.4 inline tests — TextAreaHandle Signal accessors
    // ─────────────────────────────────────────────────────────────────

    /// text_signal reflects initial model + updates after
    /// handle mutation.
    #[test]
    fn text_area_handle_signals_update_after_handle_replace() {
        on_main(|| {
            use openapp_signals::SignalRuntime;
            let model = EditHistory::new(openapp_text::GapBuffer::from("multi"));
            let builder = text_area(model);
            let handle = builder.handle();
            let _widget = builder.build();
            let text_sig = handle.text_signal();
            let length_sig = handle.length_signal();
            assert_eq!(text_sig.peek(), "multi");
            assert_eq!(length_sig.peek(), 5);

            handle.set_text("multi\nline");
            SignalRuntime::flush();
            assert_eq!(text_sig.get(), "multi\nline");
            assert_eq!(length_sig.get(), 10);
        });
    }

    /// Clones of a TextAreaHandle observe the same Signal.
    #[test]
    fn text_area_handle_signal_clones_share_state() {
        on_main(|| {
            use openapp_signals::SignalRuntime;
            let model = EditHistory::new(openapp_text::GapBuffer::new());
            let builder = text_area(model);
            let handle_a = builder.handle();
            let handle_b = handle_a.clone();
            let _widget = builder.build();
            let sig_a = handle_a.text_signal();
            let sig_b = handle_b.text_signal();
            handle_a.set_text("from_a");
            SignalRuntime::flush();
            assert_eq!(sig_a.get(), "from_a");
            assert_eq!(sig_b.get(), "from_a");
        });
    }
}

#[cfg(test)]
mod w601_local_origin_controls {
    use super::*;

    #[test]
    fn prepared_paragraph_moves_with_owner_without_reshaping() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let mut widget =
                    text_area(openapp_text::GapBuffer::from("owner translation")).build();
                let before = Rect::<Committed>::new(32.0, 48.0, 240.0, 96.0);
                let after = Rect::<Committed>::new(128.0, 112.0, 240.0, 96.0);
                let mut fixture = openapp_widgets_testkit::FixtureGeometry::default();
                fixture.prepare(&mut widget, before);
                let paragraph = widget.prepared_geometry.peek().unwrap().para.clone();
                let arena = openapp_widget::WidgetArena::new();
                // Fixture id: detached fixture paint has its own actual owner key.
                let id = WidgetId::from_raw(std::num::NonZeroU64::new(0xED180).unwrap());
                let style = openapp_style::ComputedStyle::root_default();
                let paint =
                    |widget: &dyn Widget, fixture: &openapp_widgets_testkit::FixtureGeometry| {
                        let mut painter = openapp_paint::test_support::MockPainter::new();
                        let mut ctx = PaintCtx::new(&mut painter, style.clone(), 1.0, id, &arena);
                        fixture.paint(&mut ctx, widget);
                        drop(ctx);
                        painter.paragraph_calls().collect::<Vec<_>>()
                    };
                let old_ink = paint(&widget, &fixture);
                assert!(!old_ink.is_empty());
                fixture.publish(&widget, after);
                openapp_signals::SignalRuntime::settle_derived();
                // No preparation or model/style change: only canonical allocation moved.
                let new_ink = paint(&widget, &fixture);
                assert_eq!(old_ink.len(), new_ink.len());
                for ((old, old_size), (new, new_size)) in old_ink.iter().zip(&new_ink) {
                    assert_eq!(new.x - old.x, 96.0);
                    assert_eq!(new.y - old.y, 64.0);
                    assert_eq!(new_size, old_size);
                }
                assert!(
                    std::sync::Arc::ptr_eq(
                        &paragraph,
                        &widget.prepared_geometry.peek().unwrap().para
                    ),
                    "translation must consume the same prepared paragraph, not shape or replace it"
                );
            })
        });
    }
}

impl<M: TextModel + 'static> crate::editor::spell::SpellConfiguration for TextAreaBuilder<M> {
    fn configure_spell(&mut self, config: crate::SpellcheckConfig) {
        self.spellcheck = config;
    }
}

// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for TextArea<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for TextAreaBuilder<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Attach for TextAreaBuilder<M> {
    type Attached = Self;
    fn attach_context_menu(self, choice: crate::editor::caret_edit::ContextMenuChoice) -> Self {
        self.context_menu_binding.set_choice(choice);
        self
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for TextAreaHandle<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_owner.upgrade().map_or_else(
            || Rc::clone(&self.context_menu_activated),
            |owner| owner.observe_activated(),
        )
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Facade for TextAreaBuilder<M> {
    type Host = Self;
    fn configure_context(self, choice: crate::editor::caret_edit::ContextMenuChoice) -> Self {
        crate::context_menu::binding::Attach::attach_context_menu(self, choice)
    }
    fn context_activation(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        crate::context_menu::binding::Bound::menu_activated(self)
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Facade for TextAreaHandle<M> {
    type Host = Self;
    fn configure_context(self, choice: crate::editor::caret_edit::ContextMenuChoice) -> Self {
        if let Some(owner) = self.context_menu_owner.upgrade() {
            owner.set_choice(choice);
        }
        self
    }
    fn context_activation(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        crate::context_menu::binding::Bound::menu_activated(self)
    }
}

crate::context_menu::impl_context_menu_facade!(TextAreaBuilder, TextModel);
crate::context_menu::impl_context_menu_facade!(TextAreaHandle, TextModel);
