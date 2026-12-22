//! [`RichTextArea`] — a multi-line styled-text editor.
//!
//! The multi-line counterpart of [`crate::RichTextField`] and the styled
//! counterpart of [`crate::TextArea`]: it edits an
//! [`openapp_text::StyledTextModel`] (per-range styles), lays out the styled
//! runs, and applies the bold / italic / underline shortcuts as
//! [`openapp_text::RichStyle`] attributes over the selection. A plain Enter
//! inserts a newline that carries the style at the insertion boundary; by
//! default Shift+Enter submits instead (the area's submit key swaps the two).
//!
//! Undo restores the run list as well as the text, including an edit that
//! changed only a style.

use openapp_signals::SignalBinding;
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::SignalSetFallback as _;

use crate::editor::{EditorCore, PreparedEditor};
use openapp_widget::EditorInkStyle;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

#[cfg(any(test, feature = "__test-support"))]
use openapp_geo::space::Local;
use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::{EffectHandle, Event, Signal};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_text::{
    BytePos, Caret, RichStyle, RunEdit, RunFormat, StyledString, StyledTextModel, TextError,
    TextLayoutEngine, TextModel,
};
#[cfg(any(test, feature = "__test-support"))]
use openapp_widget::TextModelToken;
use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

use crate::context_menu::ContextMenuSource;
use crate::correction_menu;
use crate::scroll::ScrollController;

/// A boxed deferred-action closure (the `FnOnce` a mounted correction-menu row
/// fires against an [`EventCtx`]). Aliased to dodge clippy `type_complexity` at
/// the __test-support accessor that hands one back.
#[cfg(any(test, feature = "__test-support"))]
type DeferredAction = Box<dyn FnOnce()>;

// ─────────────────────────────────────────────────────────────────────────
// Internal: ContextMenuChoice (cloned verbatim from RichTextField)
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// RichTextArea
// ─────────────────────────────────────────────────────────────────────────

/// Multi-line styled-text editor.
///
/// The multi-line styled analogue of [`crate::TextArea`] and multi-line
/// sibling of the single-line [`crate::RichTextField`]. Binds to
/// `M: StyledTextModel + 'static` (the styled extension of `TextModel`).
/// Applies the bold / italic / underline shortcuts as [`RichStyle`]
/// attributes over the selection, lays out the styled runs, preserves runs
/// through paste / undo / IME, and — being multi-line — inserts a newline on
/// a plain Enter, routed through [`StyledTextModel::replace_styled`] so the
/// newline carries the boundary-insertion style (Shift+Enter submits by
/// default; see the builder's `submit_key`).
///
/// # Tab and keyboard focus
///
/// Every multi-line editor follows one Tab contract on every platform: Tab
/// inserts a tab character at the caret; Shift+Tab moves keyboard focus
/// backward; Ctrl+Tab moves focus forward out of the editor and Ctrl+Shift+Tab
/// backward (Control, not Command, on macOS). A read-only or disabled area
/// leaves Tab and Shift+Tab to focus traversal. Single-line fields keep Tab as
/// a focus key.
///
/// The framework-default model is [`StyledString`]
/// (`impl StyledTextModel<Style = RichStyle>`) — the editing surface
/// (shortcuts / styled paste / styled layout) is pinned to `Style = RichStyle`
/// so the shortcuts + the N-run layout have a concrete `RichStyle` target out
/// of the box.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct RichTextArea<M: StyledTextModel + 'static> {
    actions: Rc<crate::editor::ModelEditor<M>>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    /// Shared-ownership wrapper around the bound styled-text model. Mirrors
    /// `RichTextField::model` — the widget keeps its own clone for
    /// read/mutate paths; the optional [`RichTextAreaHandle`] holds a clone;
    /// registration clones the Rc into an [`crate::editor::ime::SharedModelAdapter`] adapter delegating
    /// [`TextModel`] through the same `RefCell`.
    model: openapp_text::SharedTextModel<M>,
    /// Arena-issued `TextModelToken` after registration (sentinel `0` before).
    /// Arena-issued `TextModelId`, or `None` pre-registration.
    #[allow(dead_code)]
    /// Mount-bound identity publication for outside readers; cleared on severance.
    widget_id_cell: openapp_widget::IdPublication,
    /// Caret + selection state. Installed by [`openapp_widget::EditorMount::ime`].
    caret: Signal<Option<Caret>>,
    primary_selection: RefCell<Option<String>>,

    /// The spell-check pass driver — the installed provider, the
    /// squiggle spans the overlay paints, the generation guard, and the worker
    /// round-trip that lands a pass back on the main thread. Shared (`Rc`) with
    /// the handle so a handle-driven edit re-scans exactly like typing does.
    spell: Rc<crate::spell_runner::SpellRunner>,
    /// **The carving last PUBLISHED** ([`openapp_widget::Widget::accessibility_text`]):
    /// the runs split at the painted rows, so the carving depends on the wrap
    /// width. The inbound AT selection maps through THIS record — a position
    /// minted before a re-wrap names the rows it was minted on.
    ax_selection: crate::text_ax::SelectionMapping,
    /// Read-only handle to the runtime's committed layout bounds.
    /// Shared with event, caret and accessibility consumers; paint never writes it.
    layout_bounds: Rc<openapp_widget::GeometryBounds>,
    /// The stock padding, stamped from the covering cascade by layout,
    /// measurement and geometry preparation, so the
    /// theme-less readers — paint helpers, the caret / selection resolvers, the
    /// edit core — frame the same box. Shared like `caret_height`.
    stock_padding: Rc<RefCell<(Insets, openapp_style::SpacingScale)>>,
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

    /// Current model-byte FindBar match. Its subscribed paint read owns damage.
    find_highlight: Signal<Option<Range<usize>>>,
    /// The MODEL byte of a find match to keep scrolled into view (mirror
    /// of `TextArea::find_reveal`). While `Some`, a `.max_rows`-capped area's
    /// [`Self::vscroll_offset`] reveals THAT line instead of chasing the caret.
    /// Cleared when the find highlight is cleared.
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
    /// **Findable opt-out (parity with `TextField`/`TextArea`).** When `false`
    /// (via [`RichTextAreaBuilder::exclude_from_find`]) the
    /// [`Widget::register_findable`] / [`Widget::as_findable`] overrides
    /// short-circuit to `None` and [`Widget::find_participation`] reports
    /// `Excluded`. Default `true`.
    register_as_findable: bool,

    // ── Builder-set configuration (immutable once built) ─────────────
    /// Placeholder ghost-text shown when the model is empty.
    placeholder: MaybeSignal<String>,
    /// **Max user-visible length**, counted in GRAPHEME CLUSTERS of PLAINTEXT
    /// ([`RichTextAreaBuilder::max_length`]). `None` (default) = no limit. Caps
    /// USER input (typing, paste, Enter, IME commit) at the insert chokepoints;
    /// programmatic handle edits are UNcapped (mirrors HTML `maxlength`).
    max_length: Option<usize>,
    /// **Spell-check opt-out** ([`RichTextAreaBuilder::spellcheck`]). Default
    /// `true`. `false` gates BOTH the squiggle pass ([`Self::run_spellcheck_pass`]
    /// early-returns) AND the correction-menu spell rows. FEATURE-FREE: the field
    /// + builder always exist even without `--features spellcheck`. (A multi-line
    /// area has no `password` mode, so this is its only per-field spell gate.)

    /// **Minimum reserved HEIGHT in text ROWS** ([`RichTextAreaBuilder::min_rows`]).
    /// `0` (the default) is INERT — the area keeps its pure
    /// [`openapp_widget::TaffyStyleContribution::IntrinsicFill`] fill-the-parent
    /// behavior (goldens stay green). A non-zero value floors the box at
    /// `min_rows * `[resolved line box][`RichTextArea::row_box_height`]. Consumed
    /// in [`Widget::layout_style`](openapp_widget::Widget::layout_style), the
    /// mirror of `TextArea::min_rows`. NOTE: `RichTextArea`'s `measure_context`
    /// already reserves a ≈3-line content floor, so a `min_rows` below 3 is
    /// effectively floored at 3.
    min_rows: usize,
    /// **Maximum HEIGHT in text ROWS** ([`RichTextAreaBuilder::max_rows`]). `None`
    /// (the default) is INERT. `Some(n)` caps the box at
    /// `n * `[resolved line box][`RichTextArea::row_box_height`]; past `max_rows`
    /// the box stops growing and the content scrolls vertically to keep the
    /// caret's line in view.
    /// Mirror of `TextArea::max_rows`. NOTE: a `max_rows` below the ≈3-line
    /// `measure_context` floor is raised to it (Taffy resolves the content
    /// minimum over the max).
    max_rows: Option<usize>,
    /// Declared sizing — default-empty, so an
    /// unadorned area keeps its fill-the-parent behavior byte-identically;
    /// a declared `.width()`/`.height()` participates via [`Widget::layout_style`].
    sizing: openapp_widget::LayoutStyle,
    /// Right-click context menu (or `None` to opt out).
    context_menu: Option<Box<dyn ContextMenuSource>>,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// **ONE-SHOT: Shift+Enter submitted the widget**, fired with the text at
    /// submit time without inserting a newline. A lazily-minted
    /// `Event<String>` slot shared (`Rc`) with the builder + every handle.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.

    /// **`with_theme` C4** — the ONE [`StyleSlots`] carrier that replaced the
    /// per-widget `base_style` / `focus_style` / `disabled_style` fields + the
    /// `theme_default_styles` gate (mirrors `RichTextField`). Unset slots fall
    /// back at paint time to the resolved frame palette
    /// (`from_text_field_palette(ctx.app_theme().text_field)`) via
    /// [`openapp_style::resolve_style_slots`].
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,

    /// **auto-focus-on-mount** ([`RichTextAreaBuilder::auto_focus`]). When
    /// `true` the area self-registers its canonical id via
    /// [`openapp_widget::WidgetArena::register_initial_focus`] in
    /// [`Widget::mount`]; the owning runtime grabs focus to it
    /// EXACTLY ONCE at the tail of the first layout pass. Default `false`.
    auto_focus: bool,
    /// **select-all-on-focus** ([`RichTextAreaBuilder::select_all_on_focus`]).
    /// When `true` the area selects its entire content on each `FocusGained`
    /// (native "tab into a field selects it" behavior). Default `false`.
    select_all_on_focus: bool,
    /// The editor-ink part (caret, selection and find inks); see
    /// [`RichTextAreaBuilder::ink_style`].
    ink_style: openapp_widget::EditorInkStyle,

    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,
    /// Shared observation Signal bundle (mirrors `RichTextField`).
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// Styled-layout engine — constructed once per widget (the
    /// "one engine per logical owner" pattern, layout.rs) and reused by the
    /// paint pass to shape the model's N styled runs (`layout_styled`).
    layout_engine: TextLayoutEngine,

    /// **Stage B (caret-blink cost-completion)** — per-field cached
    /// `LaidOutParagraph` so a focus-gated caret-blink repaint (caret sliver
    /// only) is a cache HIT, not a fresh `layout_styled` re-shape of every
    /// run. Keyed on the model `version`, the resolved color, and (unlike
    /// the single-line fields) the soft-wrap `content_width` — a resize MUST
    /// rebuild. See [`crate::field_paragraph_cache`].
    ///
    /// `Rc`-wrapped (C2) so the `'static` `CaretView::local_rect` resolver
    /// registered in `mount` can read the SAME cached paragraph
    /// the painter drew. Interior-mutable, so the shared `&self` access is sound.
    paragraph_cache: Rc<crate::field_paragraph_cache::FieldParagraphCache>,

    /// The caret-bar height the PAINT path last drew
    /// (the line box), stamped every paint frame.
    ///
    /// This is the FALLBACK height only: like `TextArea`, the area frames its
    /// caret to its own visual LINE BOX via `LaidOutParagraph::line_box_for_byte`
    /// (which tracks the resolved size automatically once paint shapes at it),
    /// and this `Cell` is read only when that returns `None`. It is an
    /// `Rc<Cell<f32>>` for the same reason `paragraph_cache` is `Rc`: the
    /// `CaretView::local_rect` resolver registered in `mount` is
    /// a `'static` closure with no theme. Both the draw site and the damage site
    /// read this ONE cell, so their fallbacks cannot diverge — a diverging
    /// height leaves stale caret pixels under partial repaint. Seeded with the
    /// `DEFAULT_FONT_SIZE` line box (what a cold field would have drawn).
    caret_height: Rc<Cell<f32>>,

    /// **CARD A — internal vertical scroll controller.** Owns the `.max_rows`
    /// scroll-to-caret `offset` (mirror of `TextArea::scroll`). `viewport_size` /
    /// `content_size` / `offset` are updated in `paint`; the hit-test (`pad_top`)
    /// and the `'static` CaretView resolver read `offset.y` so every x-site folds
    /// the same vertical scroll. `0` for an unset / fitting area.
    scroll: Rc<ScrollController>,
    /// **The rect the declared viewport follows** (the logical
    /// content frame: the top padding inset included, offset-free): the
    /// caret's line box at its glyph x, or a pinned find match's line. Written
    /// by [`Self::vscroll_offset`] on a CHANGE of the caret / find key; the
    /// declaration's `.follow` reveals it in the same frame and chains every
    /// enclosing viewport.
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    caret_follow: Signal<Option<Rect<openapp_geo::space::Content>>>,
    /// **The caret byte a POINTER placed** (a press):
    /// the preparation that sees the caret key change to it DISARMS the
    /// follow instead of arming it (the user put the caret where they can see
    /// it — nothing scrolls); the next key move arms it again.
    pressed_caret: Cell<Option<usize>>,

    /// Owns the two-way `Signal<String>` binding effects installed by
    /// [`rich_text_area_bound`], so the reactive `signal → area` subscription
    /// is disposed exactly when this widget drops (dropping the [`EffectHandle`]
    /// unsubscribes the effect). Empty for the plain [`rich_text_area`]
    /// constructor. The leading underscore marks it as a lifetime-owner: it is
    /// never read, only held. It is a `Vec` because the plaintext binding
    /// installs TWO effects (`signal → area` and `edit → signal`) — unlike
    /// `TextField`, whose `edit → signal` leg writes the bound value straight
    /// from its edit path rather than through a second effect. Mirrors `RichTextField::_bound_effect`.
    _bound_effect: Vec<EffectHandle>,
}

// ─────────────────────────────────────────────────────────────────────────
// RichTextAreaBuilder
// ─────────────────────────────────────────────────────────────────────────

/// Fluent builder for [`RichTextArea`]. Returned by [`rich_text_area`];
/// chain builder methods, then call [`Self::build`] to obtain the widget.
///
/// Generic over the model `M` (`RichTextAreaBuilder<M>`).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct RichTextAreaBuilder<M: StyledTextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), handed to the built widget.
    ax: openapp_widget::AxDecl,
    model: openapp_text::SharedTextModel<M>,
    widget_id_cell: openapp_widget::IdPublication,
    caret: Signal<Option<Caret>>,
    placeholder: MaybeSignal<String>,
    /// The builder and every mounted edit surface share this permission owner.
    edit_gate: Rc<crate::editor::EditGate>,
    /// Max user-visible length in GRAPHEME CLUSTERS of plaintext; plumbs verbatim
    /// into [`RichTextArea::max_length`]. `None` (default) = no limit. See
    /// [`Self::max_length`].
    max_length: Option<usize>,
    /// Spell-check opt-out; plumbs verbatim into [`RichTextArea::spellcheck`].
    /// Default `true`. FEATURE-FREE (present without `--features spellcheck`).
    /// See [`Self::spellcheck`].
    spellcheck: crate::SpellcheckConfig,
    /// Minimum reserved height in text ROWS; plumbs verbatim into
    /// [`RichTextArea::min_rows`]. `0` (default) = inert. See [`Self::min_rows`].
    min_rows: usize,
    /// Maximum height in text ROWS; plumbs verbatim into
    /// [`RichTextArea::max_rows`]. `None` (default) = inert. See [`Self::max_rows`].
    max_rows: Option<usize>,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// The `submitted` one-shot slot, shared into the built widget + handles.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    /// **`with_theme` C4** — the [`StyleSlots`] carrier written by the
    /// [`Styleable`] builders and moved verbatim into the built widget.
    slots: StyleSlots<StyleProps>,
    /// auto-focus-on-mount flag (default `false`). See [`Self::auto_focus`].
    auto_focus: bool,
    /// select-all-on-focus flag (default `false`). See
    /// [`Self::select_all_on_focus`].
    select_all_on_focus: bool,
    /// The editor-ink part, all-unset by default.
    ink_style: openapp_widget::EditorInkStyle,
    /// Findable opt-out flag, plumbed verbatim into the built
    /// [`RichTextArea::register_as_findable`]. Flipped `false` by
    /// [`Self::exclude_from_find`]. Default `true`.
    register_as_findable: bool,
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// Two-way `Signal<String>` binding effects (set only by
    /// [`rich_text_area_bound`]). Holds the reactive `signal → area` +
    /// `edit → signal` effects whose [`EffectHandle`]s are moved into the built
    /// [`RichTextArea`] so the binding lives exactly as long as the widget
    /// (dropping the handles disposes the effects). Empty for the plain
    /// [`rich_text_area`] constructor.
    bound_effect: Vec<EffectHandle>,
}

/// Construct a [`RichTextArea`] builder bound to `model`.
///
/// Mirrors `crate::text_area`: `the` model is taken by value. The
/// framework-default model is [`StyledString`] —
/// `rich_text_area(StyledString::new())` is the out-of-the-box multi-line
/// styled editor (D2b). Apps may bring a custom `M: StyledTextModel`.
pub fn rich_text_area<M: StyledTextModel + 'static>(model: M) -> RichTextAreaBuilder<M> {
    rich_text_area_shared(openapp_text::SharedTextModel::new(model))
}

/// Build an editor observing shared model storage. Every managed edit updates this view and its peers automatically.
pub fn rich_text_area_shared<M: StyledTextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> RichTextAreaBuilder<M> {
    // `with_theme` C4: empty `StyleSlots` — no constructor seed. Unset slots
    // fall back at paint time to the resolved frame palette
    // (`from_text_field_palette(ctx.app_theme().text_field)`), so a default
    // RichTextArea looks like a TextArea/TextField (mode-correct pill).
    let crate::editor::construction::ObservedModel {
        model: model_rc,
        caret: caret_binding,
        observation,
    } = crate::editor::construction::observe(model);
    RichTextAreaBuilder {
        actions: Rc::new(std::cell::OnceCell::new()),
        ax: openapp_widget::AxDecl::default(),
        model: model_rc,
        widget_id_cell: openapp_widget::IdPublication::new(),
        caret: caret_binding,
        placeholder: MaybeSignal::value(String::new()),
        // New input capabilities default to their inert / backward-compatible
        // value so a default-constructed area is BYTE-IDENTICAL (the pixel
        // goldens stay green): no input gate, no length cap, spell-check ON.
        edit_gate: crate::editor::EditGate::new(),
        max_length: None,
        spellcheck: true.into(),
        // Row-sizing defaults are INERT (`0` / `None`) so a default-constructed
        // area keeps its pure `IntrinsicFill` fill-the-parent behavior BYTE-
        // IDENTICALLY (the goldens stay green).
        min_rows: 0,
        max_rows: None,
        context_menu_binding: crate::context_menu::ContextMenuBinding::new(
            crate::editor::caret_edit::ContextMenuChoice::Default,
        ),
        submitted: Rc::new(crate::lazy_event::LazyEvent::new()),
        // `with_theme` C4 — empty slots; unset slots fall back to the resolved
        // frame palette at paint time.
        slots: StyleSlots::default(),
        // Focus behaviors default OFF (inert — no auto-focus, no select-on-focus).
        auto_focus: false,
        select_all_on_focus: false,
        ink_style: openapp_widget::EditorInkStyle::new(),
        // Default Findable; opt out via `.exclude_from_find()` (TextField parity).
        register_as_findable: true,
        submit_focus: MaybeSignal::value(openapp_widget::SubmitFocus::Keep),
        submit_key: MaybeSignal::value(openapp_widget::SubmitKey::ShiftEnter),
        observation,
        // Allocated here (not in `build()`) so `rich_text_area_bound` can share
        // the repaint-trigger version with its `signal → area` effect.
        // Only `rich_text_area_bound` installs two-way binding effects.
        bound_effect: Vec::new(),
    }
}

/// Construct a multi-line **styled** text area with **two-way reactive,
/// PLAINTEXT binding** to a `Signal<String>`: the area shows the signal's
/// value, user edits write their plaintext back to the signal, and external
/// writes to the signal replace the area's content.
///
/// This is the `Signal`-first constructor for [`RichTextArea`] — the multi-line
/// styled analogue of [`crate::text_area_bound`] and the area sibling of
/// [`crate::rich_text_field_bound`] — for callers who want a bound styled
/// editor without hand-wiring a [`StyledString`] model. It wraps a
/// [`StyledString`] (the framework-default styled model, which implements
/// [`openapp_text::UndoableTextModel`] directly, so undo/redo keep working)
/// seeded from `value`'s current contents as a single plain run. Newlines round
/// trip through the binding intact (multi-line: `Enter` inserts `\n`).
///
/// # Plaintext contract
///
/// The binding is over a `Signal<String>`, so **only plaintext crosses the
/// binding** — per-range styles are NOT observable through it:
///
/// - **edit → signal:** every committed edit publishes the model's plaintext to
///   the signal (guarded so writing the same text is a no-op). Bold/italic/etc.
///   applied in the area do not change the plaintext and so do not notify the
///   signal.
/// - **signal → area:** a reactive [`openapp_signals::root_effect`] pushes external `value`
///   writes into the area via [`RichTextAreaHandle::set_text`], guarded so it
///   never re-applies text already shown. **An external write replaces the
///   whole document with plain (unstyled) text** — it resets any styling, which
///   is the documented `set_text` semantics, not a bug. The two guards together
///   make the binding cycle-free.
/// - **caret:** an external write clamps the caret to the end of the new text
///   (the existing `set_text` behavior). Preserving the caret column across an
///   external write is a documented future refinement.
///
/// The binding's reactive effects are owned by the returned widget, so they
/// live exactly as long as the area and are disposed when the area drops.
///
/// ```ignore
/// use openapp::prelude::*;
/// let body = Signal::new("Line 1\nLine 2".to_string());
/// let area = rich_text_area_bound(body).placeholder("Body").build();
/// // Typing in `area` updates `body`; `body.set("New".into())` updates `area`.
/// ```
pub fn rich_text_area_bound(
    value: impl Into<SignalBinding<String>>,
) -> RichTextAreaBuilder<StyledString> {
    let value: SignalBinding<String> = value.into();
    let mut builder = rich_text_area(StyledString::with_text(value.peek(), RichStyle::plain()));
    let handle = builder.handle();
    let text = handle.text_signal();
    let sync = crate::editor::binding::external(value.clone(), handle);
    builder.bound_effect = [sync, crate::editor::binding::publication(value, text)].into();
    builder
}

/// `with_theme` C4 — the shared [`Styleable`] surface replaces the deleted
/// inherent `style` / `focus_style` / `disabled_style` builders. `hover_style`
/// / `active_style` are inert for the text family.
impl<M: StyledTextModel + 'static> Styleable for RichTextAreaBuilder<M> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    fn supports(&self, target: StyleTarget) -> bool {
        // The rich editors paint their fill, radius and focus ring but NO
        // border band (their content insets reserve none either), so the
        // border is rejected rather than stored and never painted.
        crate::text_field::text_family_supports(target) && target != StyleTarget::Border
    }
}

impl<M: StyledTextModel + 'static> RichTextAreaBuilder<M> {
    /// Set placeholder ghost-text shown when the model is empty.
    pub fn placeholder(mut self, placeholder: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// **Read-only viewer mode.** When `true` the area DISPLAYS its content and
    /// still takes focus, moves the caret, extends selections, and answers Copy
    /// (Cmd/Ctrl+C) / Select-All (Cmd/Ctrl+A) — but every edit-producing USER input is
    /// blocked: typing, Backspace/Delete, Enter (the multi-line newline insert),
    /// Cut (Cmd/Ctrl+X), Paste (Cmd/Ctrl+V), the IME commit path, the bold/italic/underline
    /// style toggles (Cmd/Ctrl+B/I/U), and undo/redo (Cmd/Ctrl+Z / Cmd/Ctrl+Y). The default
    /// right-click menu drops its Cut / Paste rows and keeps Copy / Select-All;
    /// the spell-correction rows are suppressed too (applying a suggestion would
    /// mutate the model), though a read-only area still shows squiggles — its text
    /// is real and readable, so the pass runs; only the correcting is blocked.
    ///
    /// This is a UI-INPUT gate, **not** a lock: programmatic
    /// [`RichTextAreaHandle`] edits (`set_text` / `replace` / `clear`) and its
    /// programmatic styling (`toggle_format`, `set_color`, …) remain fully live,
    /// mirroring [`crate::code_area::CodeArea::read_only`] and
    /// [`crate::text_field::TextField`].
    ///
    /// Distinct from [`Self::disabled`], which greys the area out and blocks ALL
    /// interaction including focus and selection. Default: `false`.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_read_only(read_only.into());
        self
    }

    /// **Cap the area's user-visible length**, counted in **grapheme clusters**
    /// of the model's PLAINTEXT (so one emoji / flag / ZWJ sequence / combining
    /// sequence counts as exactly ONE unit, never its byte or code-point count; a
    /// newline is one cluster). Per-range styling does not affect the count.
    ///
    /// The cap is enforced on USER input:
    ///
    /// - Typing at the limit is a no-op; Enter at the limit inserts no newline.
    /// - A paste / multi-grapheme insert that would overflow is TRUNCATED to the
    ///   largest whole-grapheme prefix that fits (never split mid-cluster), not
    ///   rejected wholesale.
    /// - A selection-replace respects the NET length: the graphemes the replaced
    ///   selection frees are returned to the budget.
    ///
    /// Typing routes through `Self::insert_at_caret` and paste through
    /// `crate::editor::clipboard::paste`; both re-apply the same grapheme cap. **IME input is
    /// capped too**, but at a different chokepoint: an inline-IME commit mutates
    /// through the registry adapter (`SharedModelAdapter::replace`, driven by
    /// `runtime::dispatch_ime_commit`), not through `insert_at_caret`, so the same
    /// grapheme cap is re-applied there. An over-cap commit truncates exactly like
    /// a paste. **IME edge (documented, by design):** the pre-edit *composition*
    /// is NOT capped as it grows — a composition can transiently render more
    /// clusters than the cap — because truncating a live composition would desync
    /// the IME's marked range against the model; the cap is applied when the
    /// composition **commits**, so the settled model never exceeds `max_length`.
    ///
    /// Programmatic [`RichTextAreaHandle`] edits (`set_text` / `replace`) are
    /// **not** capped — they are trusted, mirroring the HTML `maxlength` attribute
    /// (which limits typing / paste / IME, not the value a script assigns).
    /// Default: **no limit**.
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
    /// only the default editable rows (no suggestion / Add / Ignore rows).
    ///
    /// The field and this builder are FEATURE-FREE: they exist and compile
    /// without `--features spellcheck`. Only the `spellcheck`-gated squiggle pass
    /// reads the flag.
    pub fn spellcheck(self, spellcheck: impl Into<crate::SpellcheckConfig>) -> Self {
        crate::editor::spell::configure(self, spellcheck)
    }

    /// **Reserve at least `rows` text ROWS of HEIGHT.** The multi-line styled
    /// mirror of [`TextAreaBuilder::min_rows`](crate::TextAreaBuilder::min_rows):
    /// `0` (the default) is inert (pure `IntrinsicFill` fill-the-parent); a
    /// non-zero value floors the box at `rows *`
    /// `resolved_font_size`` * line_height`,
    /// riding [`Widget::layout_style`](openapp_widget::Widget::layout_style) as a
    /// Taffy `min_size.height` clamp (which, on a `Column`'s main axis, also parks
    /// the box AT the floor instead of filling).
    ///
    /// NOTE: `RichTextArea` already reserves a ≈3-line content floor through its
    /// `measure_context`, so `min_rows` below 3 is effectively floored at 3.
    pub fn min_rows(mut self, rows: usize) -> Self {
        self.min_rows = rows;
        self
    }

    /// **Cap the box at `rows` text ROWS of HEIGHT** (`Some(n)`), or lift the cap
    /// (`None`, the default). The mirror of
    /// [`TextAreaBuilder::max_rows`](crate::TextAreaBuilder::max_rows): past the
    /// cap the box stops growing and over-tall content clips (no scroll-to-caret
    /// yet). Rides `layout_style` as a Taffy `max_size.height` clamp.
    ///
    /// NOTE: a `max_rows` below the ≈3-line `measure_context` content floor is
    /// raised to it (Taffy resolves the content minimum over the max).
    pub fn max_rows(mut self, rows: Option<usize>) -> Self {
        self.max_rows = rows;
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
    /// use openapp_text::StyledString;
    /// use openapp_widgets::rich_text_area;
    /// let _w = rich_text_area(StyledString::new()).auto_focus(true);
    /// ```
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// **Select the whole content each time the area gains focus** (native
    /// "tab into a field selects its text" behavior). When `true` a
    /// `UiEvent::FocusGained` selects `0..content` on the bound caret. Default:
    /// `false` (focus places a collapsed caret, preserving any prior selection).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::StyledString;
    /// use openapp_widgets::rich_text_area;
    /// let _w = rich_text_area(StyledString::new()).select_all_on_focus(true);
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

    /// Opt this area OUT of the Findable registry: its
    /// `Widget::register_findable` / [`Widget::as_findable`] overrides return
    /// `None` and [`Widget::find_participation`] reports `Excluded`, so the
    /// ⌘F focus-drain's `is_widget_findable` gate reports `false` and a
    /// page-wide find never surfaces or targets this area. Default (without this
    /// call) a `RichTextArea` IS Findable. Mirrors [`crate::TextField`] /
    /// [`crate::TextArea`]'s `exclude_from_find`.
    pub fn exclude_from_find(mut self) -> Self {
        self.register_as_findable = false;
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

    /// Shift+Enter submits the current text without inserting a newline.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// Set the reactive disabled flag (default `MaybeSignal::value(false)`).
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_disabled(disabled.into());
        self
    }

    /// Construct a [`RichTextAreaHandle`] sharing the builder's bound model.
    /// Mirrors `RichTextFieldBuilder::handle` — constructed BEFORE `.build()`,
    /// survives builder consumption.
    pub fn handle(&self) -> RichTextAreaHandle<M> {
        RichTextAreaHandle {
            actions: Rc::clone(&self.actions),
            refusal: self.edit_gate.refusal.read_only(),
            spellcheck: self.spellcheck.clone().into_binding(),
            inner: self.model.clone(),
            widget_id_cell: self.widget_id_cell.read_only(),
            caret: self.caret.clone(),
            submitted: Rc::clone(&self.submitted),
            context_menu_activated: self.context_menu_binding.activated_slot(),
            context_menu_owner: Rc::downgrade(&self.context_menu_binding),
            observation: Rc::clone(&self.observation),
        }
    }

    /// Finalize the builder into a [`RichTextArea<M>`].
    ///
    /// `build` asks the bound the [`Widget`] impl asks (`Style = RichStyle`):
    /// what it returns is mounted, so a model the widget cannot render has no
    /// build.
    pub fn build(self) -> RichTextArea<M>
    where
        M: StyledTextModel<Style = RichStyle>,
    {
        // api Q: the context-menu attach reads this probe before mount, so a
        // boxed editor wrapped in a carrier shares its native binding even
        // when no instance of its type has mounted on this thread yet.
        openapp_widget::__private::register_widget_probes::<RichTextArea<M>>();
        // p6-08: the spell-check pass driver. Its text thunk snapshots exactly
        // the string the spans index into (the model plaintext), so a span
        // offset means the same thing to the scan, the overlay, and the menu.
        // Built AHEAD of the menu block (A4-02) so the edit core shares the SAME
        // `SpellRunner` the widget body owns.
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
        .styled()
        .finish(&self.actions);
        let spell = Rc::clone(&edit_core.spell);
        // A4-02: the per-instance paint cache is `Rc`-shared so the default
        // context menu's edit core reads the SAME painted geometry the widget
        // body draws. Built here (ahead of the struct literal) so both the menu
        // closures and the struct body reference ONE cache.
        // tt-3: the cache owns the display fold. Seeded against the root
        // cascade (the local property, else none); every layout / geometry pass
        // re-stamps it against the live cascade.
        let paragraph_cache = Rc::clone(&edit_core.cache);
        // A4-02: the shared editing surface the framework-default context menu's
        // Cut / Copy / Paste / Select-All rows drive (see [`crate::editor::ModelEditor`]).
        let layout_bounds = Rc::new(openapp_widget::GeometryBounds::default());
        let stock_padding = Rc::new(crate::typography::padding_metrics(
            RichTextArea::<M>::stock_padding_for(&openapp_style::SpacingScale::baseline()),
        ));

        let context_menu = crate::editor::construction::default_menu(&edit_core);
        // The menu closures hold their own `Rc` clones; a custom / no menu
        // simply leaves the core unused.
        // Shared with keyboard and handles below.
        // CARD A7 / w5-172 — the caret-height line-box seed: the default size's
        // line box under the one line-height rule (role `ProseEditor`).
        let seed = crate::pseudo_state_paint::resolve_declared_for_layout(
            &openapp_style::ComputedStyle::root_default(),
            &self.slots,
        );
        let caret_seed = crate::typography::line_box(
            &seed,
            openapp_style::defaults::LineBoxRole::ProseEditor,
            RichTextArea::<M>::DEFAULT_FONT_SIZE,
        );
        RichTextArea {
            actions: edit_core,
            ax: self.ax,
            model: self.model,
            widget_id_cell: self.widget_id_cell,
            caret: self.caret,
            primary_selection: RefCell::new(None),
            // p6-08: eager squiggle source + worker inbox + generation counter.
            spell,
            // p6-09: no provider/store installed by default; bounds unset.
            ax_selection: Default::default(),
            layout_bounds,
            stock_padding,
            prepared_geometry: Rc::new(openapp_widget::PreparedGeometry::default()),
            selection: crate::editor::selection::SelectionModel::default(),
            find_highlight: Signal::new(None),
            find_reveal: Signal::new(None),
            text_extent: Signal::new(Size::default()),
            reveal_key: Cell::new(None),
            placeholder: self.placeholder,
            // New input capabilities plumb from the builder verbatim.
            max_length: self.max_length,
            // Row-sizing clamps plumb verbatim.
            min_rows: self.min_rows,
            max_rows: self.max_rows,
            sizing: openapp_widget::LayoutStyle::default(),
            context_menu,
            context_menu_binding: Rc::clone(&self.context_menu_binding),
            submitted: Rc::clone(&self.submitted),
            // `with_theme` C4 — move the StyleSlots carrier verbatim.
            slots: self.slots,
            effects: openapp_widget::SurfacePaintState::default(),
            // Focus behaviors plumb verbatim.
            auto_focus: self.auto_focus,
            select_all_on_focus: self.select_all_on_focus,
            ink_style: self.ink_style,
            register_as_findable: self.register_as_findable,
            submit_focus: self.submit_focus,
            submit_key: self.submit_key,
            observation: self.observation,
            layout_engine: TextLayoutEngine::new(),
            paragraph_cache,
            // Seeded with the default-font line box at THIS area's resolved
            // line-height factor (the `.line_height(..)` override if set, else
            // `1.4`); paint re-stamps the fully-resolved box every frame.
            caret_height: Rc::new(Cell::new(caret_seed)),
            // CARD A — fresh internal vertical scroll controller (mirror of
            // `TextArea`); process-global signal cells (transient-scope safe).
            scroll: Rc::new(ScrollController::new()),
            mounted: Rc::new(Cell::new(None)),
            caret_follow: Signal::new(None),
            pressed_caret: Cell::new(None),
            _bound_effect: self.bound_effect,
        }
    }
}

/// Build the DISPLAY styled-layout item list for a rich editor whose display
/// map is not the identity — the display-only mirror of
/// [`openapp_text::TextLayoutEngine::layout_styled`]'s internal run
/// reconciliation, shared by `RichTextField` and `RichTextArea`.
///
/// The reconciliation is the SAME as `layout_styled` (clamp each run to
/// `[0, len]`, drop inverted, sort ascending, sweep left-to-right filling gaps
/// with a default-styled run and clipping overlaps to the frontier — the
/// "framework sorts + covers" obligation for a conformant `StyledTextModel`),
/// so an out-of-order / gapped / overlapping custom model still lays out its
/// text in byte order. Only the emitted run TEXT differs: each run is the slice
/// of `map`'s display between its boundaries mapped into display space, while
/// its resolved [`crate::RichStyle`] ([`openapp_text::ResolvedRunStyle`]) is
/// preserved verbatim — so per-run bold / italic / color composes over the
/// displayed base.
///
/// **tt-3:** the fold runs ONCE over the whole text (inside the map) and is cut
/// at the runs, so a `Capitalize` word that crosses a run boundary is
/// capitalized once and the pieces concatenate to exactly `map.display()`. The
/// boundaries are monotone (the map snaps a boundary inside a cluster to the
/// cluster's start), so the slices partition the display.
pub(crate) fn display_styled_items<M>(
    model: &M,
    map: &openapp_text::DisplayMap,
) -> Vec<openapp_text::StyledLayoutItem>
where
    M: StyledTextModel,
    M::Style: openapp_text::ShapedRunStyle,
{
    use openapp_text::{ResolvedRunStyle, ShapedRunStyle, StyledLayoutItem};
    let len = model.len();
    let mut runs: Vec<(usize, usize, ResolvedRunStyle)> = model
        .runs_in(BytePos(0)..len)
        .filter_map(|(range, style)| {
            let s = range.start.0.min(len.0);
            let e = range.end.0.min(len.0);
            // Drop inverted / zero-length runs; they carry no text.
            (e > s).then(|| (s, e, ShapedRunStyle::resolve(style)))
        })
        .collect();
    runs.sort_by_key(|(s, _, _)| *s);

    let default_style = ResolvedRunStyle::default();
    let mut items: Vec<StyledLayoutItem> = Vec::with_capacity(runs.len() + 1);
    let mut frontier = 0usize;
    let mut push_text = |range: core::ops::Range<usize>, style: &ResolvedRunStyle| {
        if range.start >= range.end {
            return;
        }
        // This run's piece of the display; its resolved RichStyle is pushed
        // unchanged so per-run styling composes over the displayed base.
        let text = &map.display()[map.to_display(range.start)..map.to_display(range.end)];
        if !text.is_empty() {
            items.push(StyledLayoutItem::text(text.to_owned(), style.clone()));
        }
    };
    for (s, e, style) in &runs {
        if *s > frontier {
            push_text(frontier..*s, &default_style);
        }
        let run_start = (*s).max(frontier);
        if *e > run_start {
            push_text(run_start..*e, style);
            frontier = *e;
        }
    }
    if frontier < len.0 {
        push_text(frontier..len.0, &default_style);
    }
    items
}

// ─────────────────────────────────────────────────────────────────────────
// RichTextArea — internal helpers (generic over any StyledTextModel + B)
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel + 'static> RichTextArea<M> {
    /// The padding band, read for layout through the one resolver: the
    /// declared padding over the stock padding from the cascade's ramp.
    fn content_insets(&self) -> openapp_geo::ContentInsets {
        openapp_geo::ContentInsets::new(Self::resolved_padding_over(
            &self.slots,
            self.stock_padding.borrow().0,
            &self.stock_padding.borrow().1,
        ))
    }

    /// The declared padding over `stock`, through the one resolver (layout
    /// read: a bound padding signal subscribes the measure).
    fn resolved_padding_over(
        slots: &StyleSlots<StyleProps>,
        stock: Insets,
        spacing: &openapp_style::SpacingScale,
    ) -> Insets {
        crate::editor::metrics::padding(slots, stock, spacing)
    }

    /// Stamp the stock padding from the covering cascade's spacing ramp.
    fn stamp_stock_padding(&self, spacing: &openapp_style::SpacingScale) {
        *self.stock_padding.borrow_mut() = (Self::stock_padding_for(spacing), spacing.clone());
    }

    /// The padding source for `'static` consumers: the declared padding, else
    /// the stamped stock padding (read on every `get`, never memoized).
    /// The padding as a source for the `'static` caret / selection resolvers:
    /// [`Self::resolved_padding_over`] over a handle-clone of the declaration
    /// and the live stock-padding cell, re-resolved on every read.
    fn padding_source(
        slots: &StyleSlots<StyleProps>,
        stock: &Rc<RefCell<(Insets, openapp_style::SpacingScale)>>,
    ) -> MaybeSignal<Insets> {
        crate::editor::metrics::padding_source(slots, stock)
    }
    fn resolved_padding(&self) -> Insets {
        let insets = self.content_insets();
        self.layout_bounds
            .get()
            .map_or(insets, |b| insets.bounded(b.size))
            .edges()
    }

    fn prepare_text_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>)
    where
        M: StyledTextModel<Style = RichStyle>,
    {
        // w6-04a2b (G3) — the ONE caret width: the theme's.
        let caret_width = openapp_style::defaults::caret_width(ctx.app_theme);
        self.stamp_stock_padding(&ctx.theme.spacing);
        let padding = self.content_insets().bounded(bounds.size).edges();
        let content_insets = openapp_geo::ContentInsets::new(padding);
        let _ = self.observation.publication.render_revision_signal().get();
        // A programmatic handle mutation publishes the model revision here
        // (never `version`); observe it so the paragraph re-shapes.
        let _ = self.observation.publication.render_revision_signal().get();
        // Card w3-05: DISABLED is the runtime's bit (the own `.disabled(..)`
        // input OR a disabled ancestor), produced before geometry preparation;
        // `focused` is already `!disabled && FOCUS`.

        // `with_theme` C4 — resolve the area's final style through the ONE
        // shared substrate (`openapp_style::resolve_style_slots`), mirroring
        // `RichTextField::paint`. The frame-palette `fallback` is built from
        // the resolved `ctx.app_theme.text_field` sub-theme (mode-correct,
        // resolved at the p57-04 ingestion edge) — this REPLACES the pre-C4
        // `theme_default_styles && is_dark()` swap. An unset slot falls back to
        // the palette (SPEC §Q9 / §Breaking B7). `engaged = None`; `hover` /
        // `active` hardcoded false (P3.3 binding contract).
        // `style-one-storage` — the declared base (properties and `.style(..)`)
        // over the default pack, the state slots over it: a state slot beats the
        // resting property, an unset slot lets it stand.
        let fallback = openapp_style::defaults::text_field_slots(ctx.app_theme);
        let crate::editor::metrics::EditorStyle {
            computed,
            focused: is_focused,
        } = crate::editor::metrics::style(ctx, ctx.theme, &self.slots, &fallback);

        // Stamp the resolved caret-bar FALLBACK height for this frame so the
        // `CaretView::local_rect` resolver (the blink-damage sliver + the IME
        // candidate-window anchor) and the draw site below agree when
        // `line_box_for_byte` reports nothing. Those resolvers are `'static`
        // closures with no theme — they cannot re-resolve the size themselves,
        // and a diverging height leaves stale caret pixels under partial
        // repaint.
        self.caret_height
            .set(self.line_box(&computed, computed.font_size));

        // tt-3: resolve the display fold (local `text_transform`, else the
        // cascade) — the body paragraph below is shaped from the cache's map
        // of the model's CURRENT text.
        self.stamp_display_fold(ctx.theme);
        let is_empty = self.model.borrow_untracked().len() == BytePos(0);
        let text_origin = Point::new(padding.left, padding.top);
        // w5-105a / w6-04a2b (G2): an empty area's caret — painted now that a
        // focused empty editor shows one — stands at its empty line's start
        // in the window (the empty state is shaped single-line at an unbounded
        // width, so its own caret answer is x 0 whatever the window); every
        // caret reader (the painted bar, the blink sliver, the IME anchor)
        // takes the stamped x through the cache, as TextField's does. `None`
        // while the area shows its value.
        self.paragraph_cache.stamp_empty_line(is_empty.then(|| {
            crate::field_paragraph_cache::align_offset_for_ink(
                0.0,
                content_insets.deflate(bounds.size).width,
                computed.text_align,
                ctx.direction,
                caret_width,
            )
        }));

        if is_empty {
            // Empty state — render the placeholder in the placeholder color.
            // Stage B: cache-routed. Mode bit (bit 32) `0` keeps this entry
            // disjoint from the body entry. `version = 0` — the placeholder
            // string is the full content identity. The placeholder is laid
            // out single-line (`INFINITY` width via `from_simple_string`).
            // placeholder-transform: the placeholder shows under the owner's
            // case fold (never the mask), shaped and keyed as displayed.
            let para = crate::editor::metrics::placeholder_paragraph(
                &self.paragraph_cache,
                &self.placeholder.get(),
                &computed,
                Self::EDITOR_SHAPE,
                self.paragraph_options(&computed),
                ctx,
            );
            self.prepared_geometry.set_detached(PreparedEditor {
                insets: content_insets,
                computed,
                focused: is_focused,
                caret_height: self.caret_height.get(),
                empty: is_empty,
                para,
                origin: text_origin,
                content_scroll: 0.0,
                line_top: text_origin.y,
                caret_width,
            });
            return;
        }
        // Non-empty: lay out the model's N styled runs (p6-04), soft-wrapping
        // to the available content width (multi-line). An inline-block run
        // reserves its intrinsic size via the p6-04 placeholder seam; under the
        // default `NoBlockRenderer` (uninhabited `Block`) no block run can
        // exist, so the dispatch arms below are statically dead.
        let content_width = content_insets.deflate(bounds.size).width;
        // The §8 cascade drives the BASE every run composes over — see
        // `resolve_text_style`'s rustdoc for the precedence (bold/italic
        // runs WIN over the cascade; a `false` run attribute INHERITS it).
        let base = crate::typography::editor_text_style(
            &computed,
            computed.ink(ctx.app_theme),
            Self::EDITOR_SHAPE,
        );
        // U4-17: the shared resolver and typography key own window fallback.
        // Stage B (caret-blink cost-completion): route the styled shape
        // through the per-field paragraph cache so a focus-gated caret
        // blink (caret sliver only) is a cache HIT, not a fresh
        // `layout_styled` re-shape.
        //
        // The cache key is THREE-PART and ALL parts are load-bearing:
        //   * `content` = the live model plaintext — catches IME PRE-EDIT /
        //     composition, which mutates the registered-adapter model
        //     (plaintext changes) but does NOT bump the widget's `version`
        //     Signal (the IME dispatch path marks the widget paint-dirty
        //     directly). Keying on the live plaintext keeps composition
        //     text visible.
        //   * `version` = the mutation counter — catches a per-run RESTYLE
        //     that re-lays-out WITHOUT changing the plaintext.
        //   * `content_width` (the width arg) — UNLIKE the single-line
        //     fields the area soft-wraps, so a resize re-wraps and MUST
        //     rebuild.
        // Mode bit (bit 32 = `1`, body) keeps this disjoint from the
        // placeholder entry.
        let body_disc = u64::from(computed.ink(ctx.app_theme).to_rgba_u32()) | (1_u64 << 32);
        // tt-3: the key's content is the DISPLAY (the map of the current model
        // under the resolved fold), so a fold change — a flip, an inherited
        // change — reshapes even though the model text and version held.
        let map = self.paragraph_cache.display_map(&self.model);
        let para = self.paragraph_cache.get_or_build_display(
            &map,
            body_disc,
            self.observation.publication.render_revision_signal().peek(),
            crate::field_paragraph_cache::width_centipx(content_width),
            // The RESOLVED BASE typography the styled layout below shapes
            // from. Per-RUN restyles layered on that base do not move this
            // key; they ride the `version` slot above (the documented
            // three-part contract just above). The BASE, however, is now
            // cascade-driven: a `text_scale` write moves the ink WITHOUT
            // moving the text, the color, the version or the wrap width, so
            // only this key can bust the cache. The display fold rides the
            // content slot (the map's display).
            &crate::field_paragraph_cache::typography_key(
                &computed,
                Self::EDITOR_SHAPE,
                &self.paragraph_options(&computed),
                ctx.direction,
            ),
            || {
                let model = self.model.borrow_untracked();
                if map.is_identity() {
                    self.layout_engine.layout_styled_with_options(
                        &*model,
                        &base,
                        content_width,
                        self.paragraph_options(&computed),
                        ctx.direction,
                    )
                } else {
                    // A case fold: shape the model's N styled runs as pieces of
                    // the map's display (folded ONCE over the whole text, cut at
                    // the runs), per-run RichStyle preserved.
                    let items = display_styled_items(&*model, &map);
                    self.layout_engine.layout_styled_items_with_options(
                        &items,
                        &base,
                        content_width,
                        self.paragraph_options(&computed),
                        ctx.direction,
                    )
                }
            },
        );
        // ── Vertical scroll-to-caret (CARD A — `.max_rows` cap only) ──────
        // Mirror of `TextArea::paint`: a `.max_rows`-capped area scrolls its
        // content up to keep the caret's line inside the viewport instead of
        // clipping the overflow. The content anchor
        // (`PreparedEditor::content_origin`) is `text_origin` (=
        // `bounds.origin + PADDING`) shifted UP by the scroll offset; every
        // ink x-site draws against it, and the hit-test / CaretView
        // resolver fold the same `offset.y`. UNSET / fitting ⇒ `scroll_y` is
        // 0 and the anchor is `text_origin` (byte-identical — the goldens
        // + `behav_rich_text_area_rows` cap witness stay green).
        let revealed_offset = self.vscroll_offset(bounds, &para, caret_width);
        let scroll_y = if self.max_rows.is_some() {
            revealed_offset
        } else {
            0.0
        };
        self.prepared_geometry.set_detached(PreparedEditor {
            insets: content_insets,
            computed,
            focused: is_focused,
            caret_height: self.caret_height.get(),
            empty: is_empty,
            para,
            origin: text_origin,
            content_scroll: scroll_y,
            line_top: text_origin.y,
            caret_width,
        });
    }

    /// How this editor shapes its text: the one policy it adds to
    /// the shared resolver ([`crate::typography::editor_text_style`]).
    const EDITOR_SHAPE: crate::typography::EditorShape = crate::typography::EditorShape::Block;

    /// Default font size (logical pixels). Equals `ComputedStyle::root_default`'s
    /// `font_size` (not by accident) — which is why routing the area through the
    /// cascade leaves the default ink byte-identical.
    ///
    /// Retained as the documented default and the cold [`Self::caret_height`]
    /// seed.
    const DEFAULT_FONT_SIZE: f32 = 14.0;
    /// Internal padding around the text content — the stock pack over the
    /// cascade's spacing ramp. `.padding(..)` overrides it.
    fn stock_padding_for(spacing: &openapp_style::SpacingScale) -> Insets {
        openapp_style::defaults::field_padding(spacing)
    }
    /// Minimum multi-line height (≈ 3 text lines + padding) — the area is
    /// taller than the single-line field by default.
    const MIN_LINES: f32 = 3.0;

    /// Intrinsic size: fill-width floored at 120px + a multi-line line-box
    /// height (≈ 3 lines) at the RESOLVED font size. Mirrors
    /// `RichTextField::intrinsic` but multi-line.
    ///
    /// `font_size` is the cascade-resolved, accessibility-scaled size
    /// ([`Self::resolved_font_size`]) — a PARAMETER, not the
    /// `DEFAULT_FONT_SIZE` constant it used to hardcode. `MIN_LINES` is a count
    /// of TEXT LINES, so the box it reserves is only "3 lines tall" if the line
    /// box tracks the size the text actually shapes at; frozen at 14pt it
    /// reserved 3 lines' worth of 14pt while painting 3 lines' worth of 21pt.
    /// Both callers (`Renderable::layout` and the `measure_context` closure)
    /// resolve through the SAME helper, so they cannot drift.
    fn intrinsic(proposed_width: Option<f32>, line_height: f32, padding: Insets) -> Size {
        Size {
            width: proposed_width.map_or(120.0, |w| w.max(120.0)),
            height: line_height * Self::MIN_LINES + padding.top + padding.bottom,
        }
    }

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
    /// `max_rows` reservation multiplies: the line box of this area's resting
    /// cascade over `cascade` (the one rule), DERIVED at layout — the
    /// reading scale, a declared `font_size` and a ramp change all reach the
    /// measured box. No stored row height remains: the paint-stamped
    /// [`Self::caret_height`] cell feeds the caret only. A
    /// finite-positive guard (the P0 non-finite-gap class) falls back to the
    /// default-font line box.
    fn row_box_height(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        crate::editor::metrics::row_height(cascade, &self.slots, Self::DEFAULT_FONT_SIZE)
    }

    /// The declared layout style with the `min_rows` / `max_rows` height
    /// clamps at `row_h` per row (the shape is cascade-independent; the value
    /// is [`Self::row_box_height`]'s).
    fn rows_layout_style(&self, row_h: f32) -> openapp_widget::LayoutStyle {
        // phase6.6 A-sizing conformance — an empty `LayoutStyle` delegates to the
        // default `LayoutStyle` (fill-allocation unchanged); a declared
        // `.width()`/`.height()` participates. Row clamps overlay on top,
        // exactly the `TextArea` idiom.
        crate::editor::metrics::rows(
            openapp_widget::Sizable::into_layout_style(self),
            self.min_rows,
            self.max_rows,
            row_h,
            || 0.0,
        )
    }

    /// The paragraph-level [`openapp_text::ParagraphOptions`] the PLACEHOLDER's
    /// shape consumes — carries the `.line_height(..)` override as the
    /// inter-line multiplier (Skia `set_height`), exactly like
    /// [`crate::Text::line_height`]. `None` (the default) yields
    /// [`openapp_text::ParagraphOptions::default`], so the shaped placeholder is
    /// byte-identical to the pre-line-height path. (The multi-line styled BODY
    /// does NOT route through this — see [`Self::line_height`].)
    fn paragraph_options(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_text::ParagraphOptions {
        openapp_text::ParagraphOptions::default()
            // w5-172 — the one line-height rule (role `ProseEditor`).
            .with_line_height(openapp_style::defaults::line_height(
                theme,
                openapp_style::defaults::LineBoxRole::ProseEditor,
            ))
    }

    /// Invalidate the stored misspelled-span overlay on a TEXT edit.
    ///
    /// **Stale-squiggle invalidation.** The squiggle spans
    /// are word-byte ranges produced by a worker pass against an EARLIER text
    /// snapshot. No edit path used to clear or shift them, so an
    /// insert/delete BEFORE a span left the overlay painting over the WRONG
    /// (shifted) glyphs until a fresh pass landed; a delete that shrank the
    /// doc below a span end left an out-of-range span (the paint clamp keeps
    /// it from panicking, but it still mis-painted). On any text mutation we:
    ///   1. RETIRE any in-flight pass (the runner's generation bump), so a scan
    ///      of the pre-edit text cannot land stale spans onto shifted bytes, and
    ///   2. SCHEDULE a fresh pass, whose landing replaces the overlay and
    ///      damages only the region that changed.
    ///
    /// The overlay is deliberately NOT cleared on the spot: a clear is a repaint
    /// of its own, and the spans ride one pass behind the bytes for the few
    /// milliseconds until the re-scan lands (what a native editor does).
    ///
    /// NOT called on a pure restyle (`set_style` / Cmd/Ctrl+B/I/U), which does not
    /// shift byte offsets — those spans stay valid.
    fn invalidate_squiggle_on_text_edit(&self) {
        // The runner owns the generation guard AND the re-scan: the edit
        // retires any in-flight pass and schedules a fresh one, whose
        // landing damages only the changed region. The overlay is NOT
        // cleared eagerly — clearing is a repaint of its own, and the
        // spans ride one pass behind the bytes (a native editor's
        // behavior) until the re-scan lands.
        self.spell.invalidate();
    }

    /// AccessKit `value` accessor.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn ax_value(&self) -> String {
        self.plaintext()
    }

    /// Read the model's full plaintext.
    fn plaintext(&self) -> String {
        let model = self.model.borrow_untracked();
        let len = model.len();
        if len == BytePos(0) {
            return String::new();
        }
        model.text_slice(BytePos(0)..len).into_owned()
    }

    /// **The SSOT display string the paint body shapes** — the display of the
    /// area's [`DisplayMap`](openapp_text::DisplayMap) (the resolved case fold,
    /// or the model verbatim). The styled paragraph is shaped from this same
    /// display, cut at the runs ([`display_styled_items`]), so a `Capitalize`
    /// word across a run boundary is capitalized once. Test-support only.
    #[cfg(any(test, feature = "__test-support"))]
    fn display_string(&self) -> String {
        self.paragraph_cache
            .display_map(&self.model)
            .display()
            .to_owned()
    }

    /// Test-support: the SSOT DISPLAY string the paint body shapes — the
    /// [`TextTransform`] case fold OR the verbatim model text. A witness pins
    /// that a `.text_transform(..)` area DISPLAYS the folded glyphs while
    /// [`RichTextAreaHandle::text`] still returns the raw model.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn display_string_for_test(&self) -> String {
        self.display_string()
    }

    /// Plaintext accessor consumed by the `Findable::find` impl (mirrors
    /// `TextArea::plaintext_for_findable`).
    pub(crate) fn revision_for_findable(&self) -> u64 {
        self.model.borrow_untracked().version()
    }

    pub(crate) fn plaintext_for_findable(&self) -> String {
        self.plaintext()
    }

    /// Mutate-the-model accessor consumed by the `Findable::replace` impl
    /// (mirrors `TextArea::replace_for_findable`). Public `Range<usize>` API;
    /// inner model speaks `Range<BytePos>`.
    pub(crate) fn replace_for_findable(
        &self,
        range: Range<usize>,
        with: &str,
    ) -> Result<usize, TextError> {
        self.actions.replace_for_find(range, with)
    }

    /// Find-highlight setter consumed by the `Findable` impl. Clearing the
    /// highlight (`None`) also drops the find scroll reveal, handing the
    /// viewport back to the caret-chasing scroll.
    pub(crate) fn set_find_highlight_for_findable(&self, range: Option<Range<usize>>) {
        if range.is_none() {
            self.find_reveal.set_if_changed(None);
        }
        self.find_highlight.set_if_changed(range);
    }

    /// Findable seam — scroll the match's line into view (vertical; the
    /// caret is NOT moved). Records the match's MODEL byte as the scroll-reveal
    /// target so the next paint's [`Self::vscroll_offset`] homes the
    /// `.max_rows`-capped content on that line (mirror of
    /// `TextArea::scroll_match_into_view_for_findable`). Bumps `version` so a
    /// body repaint runs (find calls carry no dispatch/damage context).
    pub(crate) fn scroll_match_into_view_for_findable(&self, byte: usize) {
        self.find_reveal.set_if_changed(Some(byte));
    }

    /// Open a Replace-All undo transaction through the object-safe
    /// [`TextModel::try_begin_transaction`] transaction door. Returns
    /// `true` when the bound model owns an undo history that accepted the
    /// bracket (the framework-default `StyledString`, or any `EditHistory<_>`);
    /// `false` for a history-less model. Supersedes the concrete
    /// `downcast_mut::<StyledString>()` / `<EditHistory<openapp_text::GapBuffer>>()`, which opened
    /// no transaction for any other buffer. Mirrors `TextField` / `CodeArea`.
    pub(crate) fn begin_undo_transaction_for_findable(&self) -> bool {
        self.model.borrow_mut().try_begin_transaction()
    }

    /// Close the Replace-All transaction opened by
    /// [`Self::begin_undo_transaction_for_findable`], through the same funnel.
    pub(crate) fn commit_undo_transaction_for_findable(&self) {
        let _ = self.model.borrow_mut().try_commit_transaction();
    }

    /// Test-support: read the current find-highlight range.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn find_highlight_for_test(&self) -> Option<Range<usize>> {
        self.find_highlight.peek()
    }

    /// Test-support: a shared clone of the bound model `openapp_text::SharedTextModel<M>` (lets
    /// the stale-span paint witness shrink the model out-of-band).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn model_rc_for_test(&self) -> openapp_text::SharedTextModel<M> {
        self.model.external_handle()
    }

    /// **Install the spell-check provider** — the production seam that makes
    /// squiggles + the right-click correction menu real.
    ///
    /// On macOS with `--features spellcheck` this is already done for you (the
    /// system dictionary). Call this to override it with your own backend, or
    /// to bring one where the OS has none. The provider must be `Send + Sync`:
    /// a pass runs it OFF the main thread. Installing scans the current text
    /// immediately, and every committed edit re-scans by itself.
    /// `spellcheck(false)` is the per-widget opt-out.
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
    /// the correction menu's "Add to Dictionary" / "Ignore" persist.
    /// Without one they route to the OS delegate.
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

    /// The cached paragraph to read AX pixel geometry off — `Some` only when the
    /// legs are trustworthy: painted at least once, an identity display map
    /// (cached DISPLAY bytes == AX MODEL bytes), and the cache FRESH (shaped byte
    /// length == current text). The SAME [`openapp_text::LaidOutParagraph`] the
    /// painter drew (zero re-shape); the per-run visible-band gate and row guard live in
    /// [`crate::text_ax::run_geometry`]. Mirror of
    /// [`crate::TextArea::ax_geometry_paragraph`].
    fn ax_geometry_paragraph(
        &self,
        text: &str,
    ) -> Option<std::sync::Arc<openapp_text::LaidOutParagraph>> {
        crate::editor::accessibility::paragraph(
            &self.paragraph_cache,
            &self.model,
            text,
            self.layout_bounds.get().is_some(),
            true,
        )
    }

    /// **CARD A — vertical scroll-to-caret** when `.max_rows(Some(n))` caps the
    /// box (mirror of `TextArea::vscroll_offset`, padding-aware). Publishes the
    /// content extent, hands a CHANGED caret / find-match rect to the declared
    /// viewport's follow (the engine reveals it, clamped, in this
    /// frame), and returns the controller's offset — read clamped, untracked —
    /// that the content is translated up by; the hit-test (`pad_top`) and the
    /// `'static` CaretView resolver read the same controller offset.
    fn vscroll_offset(
        &self,
        bounds: Rect<Committed>,
        para: &openapp_text::LaidOutParagraph,
        caret_width: f32,
    ) -> f32 {
        let padding = self.resolved_padding();
        // Full content height = the shaped paragraph plus the top+bottom padding
        // the ink is inset by (so scrolling to the bottom reveals the last line
        // AND its bottom padding).
        let content_h = {
            use openapp_paint::Paragraph as _;
            para.intrinsic_size().height + padding.top + padding.bottom
        };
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
                width: bounds.size.width,
                height: content_h,
            },
            bounds.size,
            || {
                let (line_box, x) = match self.find_reveal.get() {
                    Some(byte) => (
                        self.line_box_for_model_byte(
                            para,
                            byte,
                            openapp_text::Affinity::Downstream,
                        ),
                        0.0,
                    ),
                    None => (
                        self.caret_line_box(para),
                        self.caret_glyph_x(para).unwrap_or(0.0),
                    ),
                };
                line_box.map(|(top, height)| {
                    Rect::new(padding.left + x, padding.top + top, caret_width, height)
                })
            },
        )
    }

    /// **The `pad_top` the hit-test / CaretView resolver must use.** The
    /// content y-inset (bounds-relative) the ink sits at: `PADDING.top` shifted
    /// UP by the vertical scroll for a `.max_rows`-capped area, else plain
    /// `PADDING.top`. All reads are
    /// `.peek()` (untracked — off the event path / a `'static` resolver).
    fn vscroll_pad_top(&self) -> f32 {
        let padding = self.resolved_padding();
        if self.max_rows.is_some() {
            padding.top - self.scroll.offset_signal().peek().y
        } else {
            padding.top
        }
    }

    /// Test-support: the widget-owned [`ScrollController`]'s current vertical
    /// `offset.y` — how far (px, `>= 0`) the `.max_rows`-capped content is
    /// scrolled up to keep the caret's line in view (CARD A). `0` unset / fitting.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn vscroll_offset_for_test(&self) -> f32 {
        self.scroll.offset_signal().peek().y
    }

    /// Test-support: the selection-highlight bounding rect in LOCAL
    /// (bounds-relative) coords, via the SAME production
    /// [`crate::editor::caret::selection_local_rect`] resolver the `CaretView`
    /// selection-rect closure registers — so a witness can pin that a
    /// `text_transform` area maps the selection onto the FOLDED display byte
    /// range (not the model byte range). Requires geometry preparation (warm cache).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_local_rect_for_test(&self) -> Option<Rect<Local>> {
        let caret_guard = self.caret.peek();
        let caret = caret_guard.as_ref()?;
        crate::editor::caret::selection_local_rect(
            &self.paragraph_cache,
            &self.model,
            caret,
            // CARD A vertical scroll fold (== `PADDING.top` unset).
            Point::new(self.resolved_padding().left, self.vscroll_pad_top()),
        )
    }

    /// Test-support: the resolved BASE [`openapp_text::TextStyle`] the styled
    /// shaper composes each run OVER for `theme` (dummy color). Lets a witness
    /// pin that a builder override (decoration / letter_spacing / word_spacing)
    /// actually reaches the base fed to `layout_styled` — the SSOT the body
    /// shapes with — without re-deriving Skia geometry.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn resolve_text_style_for_test(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_text::TextStyle {
        // `theme` is a bare cascade: resolve the declaration over it first,
        // exactly as the paint path does, so a declared property reaches the
        // style the shaper gets.
        crate::typography::editor_text_style(
            &crate::typography::editor_cascade(theme, &self.slots, openapp_paint::TextKind::Label),
            Color::default(),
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

    /// Test-support accessor for the `pub(crate) ax_value` function.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ax_value_for_test(&self) -> String {
        self.ax_value()
    }

    /// Test-support: read the current `version` Signal value.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn version_for_test(&self) -> u64 {
        self.observation.publication.render_revision_signal().peek()
    }

    /// Test-support: append `text` to the bound model and bump version +
    /// publish the observation. Routes through the SAME
    /// [`openapp_text::SharedTextModel`] commit convergence point as the
    /// production `TextInput` path, so the `edit → signal` binding effect
    /// installed by [`rich_text_area_bound`] observes it. Mirrors
    /// `RichTextField::append_for_test`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn append_for_test(&self, text: &str) -> bool {
        let result = {
            let mut model = self.model.borrow_mut();
            let len = model.len();
            model.replace(len..len, text)
        };
        result.is_ok()
    }

    /// Test-support: peek the registered `TextModelToken`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn token_for_test(&self) -> TextModelToken {
        self.caret
            .peek()
            .as_ref()
            .map_or(TextModelToken::new(0), |caret| caret.model_id().to_token())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable — pinned to `Style = RichStyle` so it lays out N styled runs
// (p6-04 `layout_styled`).
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel<Style = RichStyle> + 'static> Renderable for RichTextArea<M> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Subscribe to the version signal so any mutation forces a repaint —
        // and to the published model revision, which is the ONLY channel a
        // programmatic `RichTextAreaHandle` mutation writes.
        let _v = self.observation.publication.render_revision_signal().get();
        let _r = self.observation.publication.render_revision_signal().get();

        // Runtime and explicit detached fixtures prepare before painting.
        // Painting consumes the prepared snapshot; it never publishes geometry.
        let prepared = self
            .prepared_geometry
            .peek()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let content_origin = prepared.content_origin();
        let content_origin = self.layout_bounds.to_committed(content_origin);
        let PreparedEditor {
            computed,
            empty: is_empty,
            para,
            origin: text_origin,
            ..
        } = prepared;
        let text_origin = self.layout_bounds.to_committed(text_origin);

        // Card `w3-03` — this body paints UNDIMMED: every state rung's opacity
        // (the disabled dim included) is the runtime's STATE layer, which
        // composites the whole node — fill, label, icon, caret — once
        // (`Widget::state_opacity`).
        let chrome_radius = computed.corner_radius;
        let chrome_bg = computed.fill(ctx.app_theme());
        {
            // Background fill (rounded rect) per the resolved style. This is the
            // ONLY stroke drawn OUTSIDE the ink clip below — it fills exactly
            // `bounds`, so clipping it would be a no-op, and it is the surface the
            // clipped ink composes over.
            ctx.painter.fill_rrect(bounds, chrome_radius, &chrome_bg);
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

            // **Overflow clip (Card B — TextField/CodeArea doctrine).** All ink
            // below — placeholder, styled glyphs, selection wash, squiggles,
            // preedit underline, caret — clips to `bounds`. The area soft-wraps to
            // the content width, but a single word wider than the box (or a
            // `.max_rows` vertical scroll) still shapes glyphs PAST the box edges;
            // drawn unclipped they land in whatever sits beside the area, OUTSIDE
            // both `bounds` and the damage set (`paint_overflow() == 0`), so a
            // later edit that shortens the line can never erase them (a stale
            // ghost). Clipping keeps every ink stroke inside the damage-tracked
            // region, so a partial frame renders byte-identically to a full one.
            // Mirrors `TextField::paint` (`clip_rect(bounds)`) — the area has no
            // gutter, so the clip target is `bounds`, not CodeArea's `text_rect`.
            // The scoped `restore()` is issued at BOTH closure exits (the empty
            // placeholder `return` and the end of the body).
            ctx.painter.save();
            ctx.painter.clip_rect(bounds);

            if is_empty {
                ctx.painter.draw_paragraph_cached(
                    std::sync::Arc::clone(&para) as std::sync::Arc<dyn openapp_paint::Paragraph>,
                    text_origin,
                );
                // w6-04a2b (G2): a focused empty area shows its caret (at the
                // start, over the placeholder).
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
                ctx.painter.restore(); // close the Card B ink clip on the empty-branch exit.
                return;
            }

            crate::editor::paint::paint_content(
                ctx,
                self,
                crate::editor::paint::Content {
                    paragraph: &para,
                    origin: content_origin,
                    empty: is_empty,
                    find: self.find_highlight.get(),
                    spell: &self.spell,
                    ink: computed.ink(ctx.app_theme()),
                },
                |_ctx| {},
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

            ctx.painter.restore(); // close the Card B ink clip on the body exit.
        }
    }
}

// Phase 5.8 p58-06 — the per-element `paint_with_opacity` background-only fold
// is RETIRED, and since card `w3-03` so is the body-local group bracket that
// replaced it: a state dim is the RUNTIME's state layer, composited over the
// whole node once. Do NOT re-add a background-only `paint_with_opacity` fold
// or a per-widget dim — it under-dims or double-dims.

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling; pinned to `Style = RichStyle` (the shortcut + styled-paste
// path constructs `RichStyle` attrs, D9).
// ─────────────────────────────────────────────────────────────────────────

/// This editor's caret face for the testkit's `EditorProbe`.
#[cfg(any(test, feature = "__test-support"))]
impl<M: StyledTextModel + 'static> crate::editor::probe::EditorProbeTarget for RichTextArea<M> {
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
        "RichTextArea"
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

impl<M: StyledTextModel + 'static> RichTextArea<M> {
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
        // w6-04a2a — the ONE caret view (`editor::caret`): RichTextArea's frame
        // is its content box — the declared padding (bounded by the laid-out
        // size) and the CARD A vertical scroll (only a `max_rows`-capped area
        // scrolls), read at query time.
        let padding_source = Self::padding_source(&self.slots, &self.stock_padding);
        let geometry = Rc::clone(&self.prepared_geometry);
        let bounds = Rc::clone(&self.layout_bounds);
        let scroll = Rc::clone(&self.scroll);
        let capped = self.max_rows.is_some();
        let caret_h = Rc::clone(&self.caret_height);
        let frame = Box::new(move || {
            let caret_width = geometry.peek()?.caret_width;
            let insets = openapp_geo::ContentInsets::new(padding_source.get());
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
                origin: Point::new(padding.left, padding.top - scroll_y),
                caret_height: caret_h.get(),
                caret_width,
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
impl<M: StyledTextModel + 'static> EditorCore<M> for RichTextArea<M> {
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
        crate::editor::caret_edit::EditTarget {
            pad_top: self.vscroll_pad_top(),
            ..self.edit_target(caret)
        }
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
    /// never consume the scroll fold (they act on the model / caret, not a
    /// window point), so the target sits at the unscrolled `PADDING` origin.
    /// Multi-line, STYLED. The ONE target every non-hit-test caret op on this
    /// area builds.
    fn edit_target<'a>(&'a self, caret: &'a Caret) -> crate::editor::caret_edit::EditTarget<'a, M> {
        let padding = self.resolved_padding();
        crate::editor::caret_edit::EditTarget {
            model: &self.model,
            caret,
            paragraph_cache: &self.paragraph_cache,
            single_line: false,
            styled: true,
            pad_left: padding.left,
            pad_top: padding.top,
        }
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> RichTextArea<M> {
    /// The [`crate::editor::caret_edit::EditTarget`] for a **point → caret hit-test**
    /// (click / drag-select). Identical to [`Self::edit_target`] but folds the
    /// vertical scroll of a `.max_rows`-capped area into `pad_top` so a click
    /// maps to the glyph it VISUALLY hits. The ONE target every hit-test caret op
    /// on this area builds.
    fn point_target<'a>(
        &'a self,
        caret: &'a Caret,
    ) -> crate::editor::caret_edit::EditTarget<'a, M> {
        crate::editor::caret_edit::EditTarget {
            pad_top: self.vscroll_pad_top(),
            ..self.edit_target(caret)
        }
    }

    /// **C4 — click-to-position.** Build an [`crate::editor::caret_edit::EditTarget`] over
    /// this area's model / caret / paragraph-cache + geometry and delegate to the
    /// shared [`crate::editor::caret_edit::place_at`] (hit-test the window-local `pos`
    /// against the painted MULTI-LINE paragraph → caret position; a click on
    /// visual line N lands on a line-N byte). Returns `true` when the caret moved
    /// (the caller then calls [`EventCtx::damage_caret`]). Never password.
    fn place_caret_at(&self, pos: Point<Committed>) -> bool {
        let caret_guard = self.caret.peek();
        let Some(caret) = caret_guard.as_ref() else {
            return false;
        };
        let target = self.point_target(caret);
        crate::editor::caret_edit::place_at(&target, pos, self.layout_bounds.get())
    }

    /// Test-support: drive the production [`Self::place_caret_at`] click hit-test
    /// at a window-local `pos` (against the last painted bounds). A witness pins
    /// that a click on the FOLDED display glyphs of a `text_transform` area
    /// round-trips through the display→model inverse map to the correct MODEL
    /// caret position. Returns `true` when the caret moved.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn place_caret_at_for_test(&self, pos: Point<Committed>) -> bool {
        self.place_caret_at(pos)
    }

    /// **Is there a live (non-degenerate) selection?**
    /// The dispatch-edge guard for [`EventCtx::damage_selection`]: a keyboard
    /// arm that COLLAPSES a selection (a non-Shift `Home`/`End`/arrow, or typing
    /// over it) must damage the OLD highlight region, but a plain arrow with NO
    /// selection must stay caret-only (no wasted selection repaint). `selection`
    /// peeks internally (non-tracking — event dispatch, not a reactive scope).
    fn has_active_selection(&self) -> bool {
        self.caret
            .peek()
            .as_ref()
            .and_then(|c| c.peek_selection())
            .is_some_and(|r| r.start != r.end)
    }

    /// **Real right-click correction menu** (multi-line sibling of
    /// `RichTextField::handle_right_click`). Maps the window-local click to a
    /// model byte offset against the soft-wrapped styled layout, reads the
    /// misspelled-range `Signal`, and mounts suggestions + Add/Ignore + the
    /// default rows. Suggestion replacement inherits the word's style via
    /// `StyledTextModel::replace_styled` (CRATES.md:1124). A non-misspelled click
    /// mounts exactly the default editable-text menu.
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
                clipboard: correction_menu::live_rich_ctx,
            },
            || self.spell_rows(pos),
        )
    }

    /// Build the spell-specific rows for a right-click at `pos` (multi-line
    /// styled layout hit-test), or `None` when the click is not inside a
    /// misspelled word / no provider is installed.
    ///
    /// # It must invert the geometry the painter drew
    ///
    /// This maps a click into the AREA'S OWN text, so it reads
    /// [`crate::field_paragraph_cache::FieldParagraphCache::peek`] — the exact
    /// paragraph `paint` shaped — mirroring [`Self::place_caret_at`] (via
    /// `caret_edit::place_at`), which has always done this.
    ///
    /// It does NOT re-shape at `TextStyle::plain(DEFAULT_FONT_SIZE, ..)`: paint
    /// honours the cascade and shapes at [`Self::resolved_font_size`] — the
    /// cascaded size with the accessibility `text_scale` applied — so a re-shape
    /// pinned to the constant would disagree by exactly that ratio and a
    /// right-click on a squiggled word would map into a DIFFERENT word (at
    /// `text_scale` 1.5 the click would land ~1.5 words to the right). A re-shape
    /// would also need its own base color and re-run the whole soft-wrap for
    /// every right-click. `TextArea::misspelled_rows_at` follows the same
    /// reasoning.
    ///
    /// A cold cache (never painted) returns `None`: no geometry, no hit-test —
    /// the menu degrades to exactly the default editable rows, coinciding with
    /// the `layout_bounds` `None` arm before geometry preparation.
    fn spell_rows(&self, pos: Point<Committed>) -> Option<correction_menu::SpellRows> {
        crate::editor::spell::model_rows_at(&self.actions, pos, |caret| {
            self.edit_document_factory()(caret)
        })
    }

    /// **Hardening __test-support:** build the REAL correction-menu replace
    /// `FnOnce` for the misspelled word at `pos` + `suggestion` (the exact
    /// closure the mounted suggestion row fires). Returns `None` when the click
    /// is not inside a misspelled word. Lets the stale-range degrade witness
    /// capture the closure (snapshotting the live byte range), mutate the model
    /// out-of-band, then fire the closure (zero-arg since W5 — the row runs
    /// in-dispatch with no `EventCtx`) and assert the stale bytes are NOT
    /// overwritten — exercising the production degrade, not a
    /// re-implementation.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn correction_replace_fnonce_for_test(
        &self,
        pos: Point<Committed>,
        suggestion: &str,
    ) -> Option<DeferredAction> {
        let rows = self.spell_rows(pos)?;
        Some((rows.make_replace)(suggestion.to_string()))
    }

    /// **C6 — caret-anchored insert** (now via the shared core). Delegate to
    /// [`crate::editor::caret_edit::insert_at_caret`] (splice AT the caret / replace the
    /// active selection, inheriting the surrounding run style). Returns `true`
    /// when the model was mutated (the caller then calls [`EventCtx::damage_caret`]).
    /// Pre-C6 this was already caret-anchored in a bespoke body; routing through
    /// the shared core collapses the duplicate. No-caret fallback inserts at the
    /// model END so the unregistered/standalone path still mutates + publishes.
    fn insert_at_caret(&self, text: &str) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Insert(text),
            false,
            self.max_length,
            || self.invalidate_squiggle_on_text_edit(),
        )
    }

    /// **C6 — caret-anchored Backspace** (now via the shared core). Delete the
    /// grapheme BEFORE the caret (or the active selection) and move the caret to
    /// the deletion point. Returns `true` when the model was mutated. Pre-C6 this
    /// was already caret-anchored + carried a redundant trailing clamp; the shared
    /// core makes the caret in-range by construction, so the clamp is dropped.
    /// No-caret fallback deletes the model's last grapheme (pre-C6 behavior).
    fn backspace_at_caret(&self) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Backspace,
            false,
            self.max_length,
            || self.invalidate_squiggle_on_text_edit(),
        )
    }

    /// **C6 — caret-anchored forward Delete.** Delete the grapheme AFTER the
    /// caret (or the active selection), leaving the caret put. Returns `true`
    /// when the model was mutated.
    fn delete_at_caret(&self) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Delete,
            false,
            self.max_length,
            || self.invalidate_squiggle_on_text_edit(),
        )
    }

    fn handle_key_down(&self, key: &Key, modifiers: Modifiers) -> EventResult {
        // U5-3 — the six edit commands decode through the ONE EditCommand
        // table (Exact, case-insensitive).
        if let Some(result) = crate::editor::input::shortcut(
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
                self.actions.paste();
            },
        ) {
            return result;
        }
        if let Some(crate::editor::input::FormattingCommand::Toggle(
            format @ (RunFormat::Bold | RunFormat::Italic | RunFormat::Underline),
        )) = crate::editor::input::formatting(key, modifiers)
        {
            self.toggle_style_attr(format);
            return EventResult::Handled;
        }
        match key {
            Key::Enter => {
                // read_only — Enter inserts a `\n` (edit-producing USER input);
                // block it (no newline, no `on_submit`), mirroring the other
                // edit gates. A read-only viewer's Enter is inert.
                if !self.editor_gate().permits_edit() {
                    return EventResult::Handled;
                }
                self.insert_at_caret("\n");
                EventResult::Handled
            }
            // C6 — Backspace / forward-Delete are caret-anchored and intercepted
            // in `Widget::handle` (ctx live for `damage_caret`); they never
            // reach this `ctx`-less keyboard handler.
            _ => EventResult::Ignored,
        }
    }

    /// Toggle a boolean [`RichStyle`] attribute over the current caret
    /// selection. The toggle reads the attribute at the selection START and
    /// flips it (so re-applying an already-set attr clears it).
    fn toggle_style_attr(&self, attr: RunFormat) {
        // read_only — Cmd+B/I/U is edit-producing USER input (it mutates the run
        // list); block it. The programmatic handle doors (`toggle_format`,
        // `set_color`, …) stay live — read_only gates the keyboard toggle at
        // THIS entry point, not the shared mutation core.
        if !self.editor_gate().permits_edit() {
            return;
        }
        self.apply_style_over_selection(RunEdit::Toggle(attr));
    }

    /// Apply one common request using the generic selection-START policy.
    fn apply_style_over_selection(&self, edit: RunEdit) {
        crate::editor::styled_selection::apply(&self.model, self.caret.peek().as_ref(), edit);
    }

    // Cmd+C copy publishes plain text and the shared engine HTML payload.
    // C8 — Cmd+C copy, SELECTION-AWARE (native): copies exactly the
    // selected substring (plaintext); no selection → no-op.

    // C8 — Cmd+X cut, SELECTION-AWARE (native): copies the selected
    // substring then deletes exactly the selection; no selection → no-op.

    // Cmd+V paste — the **styled** branch (mirrors `RichTextField`; p6-06
    // rich-HTML graft).
    //
    // **Rich-HTML preference (p6-06).** A paste first consults
    // [`openapp_platform::Clipboard::get_html`]: if the clipboard holds an HTML payload, the raw
    // bytes are passed through [`String::from_utf8_lossy`] at the `&str`
    // boundary (a no-op for the already-`String` macOS backend; the seam that
    // matters when the Windows `CF_HTML` envelope peel lands a raw body later)
    // and normalized with [`openapp_text::normalize_html`], which strips all
    // Office / browser cruft and recovers the bold / italic / underline /
    // strikethrough / color / link runs as a [`StyledString`]. Those runs are
    // spliced into the model at the insertion point via
    // [`StyledTextModel::replace_styled`], so pasted styling survives.
    //
    // **Plain fallback (UNCHANGED).** If the clipboard holds no HTML payload
    // (or the normalized HTML is empty), the paste falls through to the v1
    // plain-text path: [`openapp_platform::Clipboard::get_text`] spliced at the model end
    // carrying the insertion-point run style (left-bias). The plain path is
    // byte-identical to before this graft — no regression for non-HTML pastes.

    /// Styled undo — restores text + run list byte-identical (a
    /// `StyledString` snapshot undo).
    ///
    /// Routes through the object-safe [`TextModel::try_undo`] funnel
    /// instead of a concrete `downcast_mut::<StyledString>()`, so
    /// a future non-default [`StyledTextModel`] no longer silently loses undo.
    /// `StyledString`'s `try_undo` dispatches to its own `UndoableTextModel::undo`
    /// (byte-identical behavior for the default model). Mirrors TextField/CodeArea.
    #[cfg(any(test, feature = "__test-support"))]
    fn try_undo(&self) -> bool {
        crate::editor::caret_edit::restore_text_history(
            &self.model,
            self.caret.peek().as_ref(),
            crate::editor::caret_edit::HistoryDirection::Undo,
        )
    }

    /// Styled redo sibling of [`Self::try_undo`].
    #[cfg(any(test, feature = "__test-support"))]
    fn try_redo(&self) -> bool {
        crate::editor::caret_edit::restore_text_history(
            &self.model,
            self.caret.peek().as_ref(),
            crate::editor::caret_edit::HistoryDirection::Redo,
        )
    }

    /// Test-support: drive one styled undo step (the Cmd/Ctrl+Z body without an
    /// `EventCtx`), returning whether a step applied. Lets a parity test
    /// prove the run-level style ops participate in `StyledString`'s
    /// style-aware undo stack — the same `(text, runs)` snapshots every
    /// format door rides.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn undo_for_test(&self) -> bool {
        self.try_undo()
    }

    /// Test-support: styled redo sibling of [`Self::undo_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn redo_for_test(&self) -> bool {
        self.try_redo()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Free helpers — the `max_length` grapheme-cluster counting unit (mirrors the
// TextField reference; shared by the typing/paste chokepoints + the IME adapter).
// ─────────────────────────────────────────────────────────────────────────

/// Programmatic-mutation handle for [`RichTextArea`].
///
/// Returned by [`RichTextAreaBuilder::handle`] BEFORE `.build()`; survives
/// builder consumption. Wraps a shared `openapp_text::SharedTextModel<M>` clone of the widget's
/// bound model — mutations land on the same model the widget renders.
pub struct RichTextAreaHandle<M: StyledTextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    /// The edit gate's refusal reading, shared with the builder from the start.
    refusal: openapp_signals::ReadSignal<Option<crate::TextInputRefusal>>,
    spellcheck: openapp_signals::SignalBinding<bool>,
    inner: openapp_text::SharedTextModel<M>,
    widget_id_cell: openapp_signals::ReadSignal<Option<openapp_geo::WidgetId>>,
    caret: Signal<Option<Caret>>,
    /// The widget's `submitted` one-shot slot.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    context_menu_activated: Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>>,
    context_menu_owner: std::rc::Weak<crate::context_menu::ContextMenuBinding>,
    observation: Rc<crate::editor::observation::EditorObservation>,
}

impl<M: StyledTextModel + 'static> Clone for RichTextAreaHandle<M> {
    fn clone(&self) -> Self {
        RichTextAreaHandle {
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

impl<M: StyledTextModel + 'static> RichTextAreaHandle<M> {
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
    pub fn text(&self) -> openapp_text::TextView {
        self.inner.text_view()
    }

    /// Length of the bound model in bytes.
    pub fn length(&self) -> usize {
        self.inner.borrow_untracked().len().0
    }

    /// Replace a byte range with `replacement`; returns the new caret byte
    /// position on success. Propagates [`TextError`] on a malformed range.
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

    /// Clear the bound model (`set_text("")`).
    pub fn clear(&self) {
        self.set_text("");
    }

    /// The byte range of the area's active IME composition (preedit), or
    /// `None` when no composition is in flight. Mirrors
    /// [`openapp_text::TextModel::composition_range`].
    pub fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.borrow_untracked().composition_range()
    }

    /// Cancel any in-flight IME composition, restoring the pre-composition
    /// buffer via the model's
    /// [`abort_composition`](openapp_text::TextModel::abort_composition)
    /// primitive. Returns `true` iff a composition was actually cancelled; a
    /// no-op returning `false` when none is active.
    ///
    /// The `signal → area` effect of [`rich_text_area_bound`]
    /// calls this to settle an active composition BEFORE an external `Signal`
    /// write lands, so the write never replaces the buffer out from under the
    /// marked composition range (dangling-range corruption on the next commit).
    /// Publishes the observation signals on a real cancel.
    pub(crate) fn abort_composition(&self) -> bool {
        crate::editor::caret_edit::abort_composition(&self.inner)
    }

    /// Clone the widget's bound [`Caret`] (read-only snapshot).
    pub fn caret(&self) -> Option<Caret> {
        self.caret.peek().clone()
    }

    /// Select the full document.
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
    /// `range.start` becomes the selection anchor, `range.end` the caret
    /// position (a reversed range selects backward). No-op if no caret is
    /// installed yet (pre-arena insertion).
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

    /// Canonical [`WidgetId`] once the widget is inserted into an arena.
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.widget_id_cell.peek()
    }

    /// **ONE-SHOT event: Shift+Enter submitted the widget**, fired with the text at
    /// submit time (the same event the builder's `submitted()` mints). Owner
    /// ruling #1: subscribe and keep the `Subscription` alive.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// Reactive plaintext mirror.
    pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView> {
        self.observation.publication.text_signal()
    }

    /// Reactive byte-length mirror.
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

    /// Reactive focus-flag mirror.
    pub fn has_focus_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.observation.has_focus.clone()
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> RichTextAreaHandle<M> {
    /// Apply `style` over the byte `range` without changing text (the styled
    /// analogue of the keyboard shortcuts, reachable from app event handlers).
    /// Bounded on the framework-default `RichStyle` model.
    pub fn set_style(&self, range: Range<usize>, style: RichStyle) {
        self.inner
            .borrow_mut()
            .set_style(BytePos(range.start)..BytePos(range.end), style);
    }

    /// Toggle a run format over the selection (flipping the flag the
    /// selection START carries, so a second toggle clears it). Superscript and
    /// subscript are mutually exclusive. A collapsed caret is a no-op: this
    /// editor keeps no pending format for the next keystroke. Programmatic, so
    /// it applies under `read_only` like [`Self::set_style`]; one undo step.
    pub fn toggle_format(&self, fmt: RunFormat) {
        let _ = self.edit_runs(RunEdit::Toggle(fmt));
    }

    /// Set a run format flag to `on` over the whole selection — the absolute
    /// twin of [`Self::toggle_format`]. Returns `false` (and changes nothing)
    /// for a collapsed caret.
    pub fn set_format(&self, fmt: RunFormat, on: bool) -> bool {
        self.edit_runs(RunEdit::absolute_flag(fmt, on))
    }

    /// Set the text colour over the selection; `None` clears the run override
    /// (the text inherits the widget's colour). A collapsed caret is a no-op.
    pub fn set_color(&self, color: Option<Color>) {
        let _ = self.edit_runs(RunEdit::Color(color));
    }

    /// Set the highlight (background wash) over the selection; `None` clears
    /// it. A collapsed caret is a no-op.
    pub fn set_highlight(&self, color: Option<Color>) {
        let _ = self.edit_runs(RunEdit::Highlight(color));
    }

    /// Set the font family over the selection; `None` (or an empty name)
    /// clears the run override. A collapsed caret is a no-op.
    pub fn set_font_family(&self, family: Option<String>) {
        let _ = self.edit_runs(RunEdit::FontFamily(family));
    }

    /// Set the run font size over the selection; `None` clears the override.
    /// A non-finite or non-positive size is refused and nothing changes. A
    /// collapsed caret is a no-op.
    pub fn set_run_font_size(&self, size: Option<f32>) {
        let _ = self.edit_runs(RunEdit::FontSize(size));
    }

    /// The run format at the caret, for a toolbar's pressed and value states
    /// (the [`crate::CaretFormat`] every rich editor's handle answers; the
    /// paragraph fields are `None` here). A selection votes across its runs; a
    /// collapsed caret reads the character before it. Tracked: read it in a
    /// `derived` and the toolbar follows the caret, the selection and edits.
    pub fn caret_format(&self) -> crate::CaretFormat {
        let caret = self.caret.get();
        crate::editor::styled_selection::caret_format(&self.inner, caret.as_ref())
    }

    /// The one run-edit body every format door shares: the generic editors'
    /// selection-START policy over the bound caret's selection.
    fn edit_runs(&self, edit: RunEdit) -> bool {
        crate::editor::styled_selection::apply(&self.inner, self.caret.peek().as_ref(), edit)
    }

    /// Test-support: the model's full run list as `(byte-range, style)` pairs,
    /// shared via the same `openapp_text::SharedTextModel<M>` the widget edits. Lets the
    /// behavioral witness assert the REAL run list (never a return value).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn runs_snapshot_for_test(&self) -> Vec<(Range<usize>, RichStyle)> {
        let model = self.inner.borrow_untracked();
        let len = model.len();
        model
            .runs_in(BytePos(0)..len)
            .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
            .collect()
    }

    /// Test-support: the style applied at byte `pos` (the model's `style_at`).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn style_at_for_test(&self, pos: usize) -> RichStyle {
        self.inner.borrow_untracked().style_at(BytePos(pos)).clone()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — the two-type-param impl boxing into `Box<dyn Widget>` via the
// arena (every generic widget erases to `dyn Widget` at the arena boundary).
// Bound on
// `Style = RichStyle` so it composes with the Renderable/Widget impls on
// the same bound, mirroring the RichTextField generic shape.
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel + 'static> openapp_widget::Sizable for RichTextArea<M> {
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
impl<M: StyledTextModel + 'static> openapp_widget::Accessible for RichTextAreaBuilder<M> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> RichTextArea<M> {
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

impl<M: StyledTextModel<Style = RichStyle> + 'static> Widget for RichTextArea<M> {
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
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Completion is already authorized by the runtime. Do not re-run an
        // input edit or let a later disabled-state change suppress publication.
        if let Some(result) =
            crate::editor::ime::notification(ctx, e, self.layout_bounds.get(), || {
                self.invalidate_squiggle_on_text_edit();
            })
        {
            return result;
        }

        if crate::editor::caret_edit::breaks_typing_run(e) {
            self.model.borrow_mut().break_typing_run();
        }

        // Card IG — disabled input gate. A `disabled(true)` area is inert to ALL
        // input. `is_focusable()` is false so the tab-ring / auto-focus-fallback
        // / auto-focus-at-mount never focus it, but a plain click's own
        // `request_focus` AND every mutating edit arm bypass focusability, so
        // short-circuit the whole dispatch here. `Ignored` keeps a disabled
        // control click-transparent to its container. `peek()` reads the
        // reactive flag without subscribing (event dispatch, not a reactive
        // scope).
        if !self.actions.gate.permits_input() {
            return EventResult::Ignored;
        }
        if let Some(result) = crate::editor::input::primary_paste(
            ctx,
            e,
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
        if let Some(result) = crate::editor::input::dispatch(self, ctx, e) {
            return result;
        }
        match e {
            UiEvent::FocusGained => {
                // select-all-on-focus — native "tab into a field selects it".
                // Selects the whole content + publishes the new selection; damage
                // the caret + selection region so the highlight repaints this
                // frame. Guarded by the builder flag; a collapsed/empty area is a
                // no-op inside `select_all_content`.
                if self.select_all_on_focus {
                    crate::editor::selection::select_all(self.actions.selection_document());
                    ctx.damage_caret();
                    ctx.damage_selection();
                }
                EventResult::Handled
            }
            UiEvent::FocusLost => EventResult::Handled,
            UiEvent::MouseDown {
                button: MouseButton::Right,
                pos,
                modifiers,
                ..
            } => self.handle_right_click(ctx, *pos, *modifiers),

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
                e,
                |pos| self.place_caret_at(pos),
                || self.pressed_caret.set(self.caret_model_byte()),
            ),
            UiEvent::MouseDown { .. } | UiEvent::MouseUp { .. } => EventResult::Handled,
            // C6 — caret-anchored insert (ctx live for `damage_caret`). The text
            // is spliced AT the caret / replaces the active selection, inheriting
            // the surrounding run style (StyledString contract).

            // C6 — caret-anchored Backspace / forward-Delete (ctx live);
            // `handle_key_down` keeps the Enter/style/shortcut/Cmd arms. (Backspace
            // was already caret-anchored pre-C6 — this routes it through the SAME
            // shared core the other widgets now use, collapsing the duplicate
            // body, and adds forward Delete.)

            // C5 — keyboard caret navigation (multi-line styled area).
            // Intercepted here (where `ctx` is live) so the move can call
            // `ctx.damage_caret()`; `handle_key_down` keeps the edit/style/shortcut
            // arms. Multi-line: Home/End are LINE bounds, ArrowUp/Down move by
            // logical line preserving the column, Alt+arrow word, plain Left/Right
            // grapheme.

            // `submit_key` policy: by default Shift+Enter submits and a plain
            // Enter breaks the line (the `handle_key_down` arm below); the
            // `Enter` opt-in swaps them.
            UiEvent::KeyDown {
                key: Key::Enter,
                modifiers,
                ..
            } if crate::editor::caret_edit::area_enter_submits(
                self.submit_key.peek(),
                modifiers.shift,
            ) =>
            {
                if !self.actions.gate.is_read_only() {
                    crate::editor::caret_edit::submit(
                        ctx,
                        &self.submitted,
                        self.plaintext(),
                        self.caret.peek().as_ref(),
                        self.submit_focus.peek(),
                    );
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
            } if crate::editor::caret_edit::plain_tab(*modifiers)
                && self.actions.gate.permits_edit() =>
            {
                let selected = self.has_active_selection();
                if self.insert_at_caret("\t") {
                    ctx.damage_caret();
                    if selected {
                        ctx.damage_selection();
                    }
                }
                EventResult::Handled
            }
            UiEvent::KeyDown { key, modifiers, .. } => {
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
                if *key == Key::Enter {
                    let selected = self.has_active_selection();
                    if self.insert_at_caret("\n") {
                        ctx.damage_caret();
                        if selected {
                            ctx.damage_selection();
                        }
                    }
                    return EventResult::Handled;
                }
                self.handle_key_down(key, *modifiers)
            }
            _ => EventResult::Ignored,
        }
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_platform::CursorIcon> {
        Some(openapp_platform::CursorIcon::IBeam)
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

    /// Tab is an editing key while the area accepts edits (the multi-line Tab
    /// contract); a read-only or disabled area leaves it to focus traversal.
    fn wants_tab(&self) -> bool {
        self.actions.gate.permits_edit()
    }

    fn type_name(&self) -> &'static str {
        "RichTextArea"
    }

    /// **min_rows / max_rows → definite HEIGHT clamps on the `IntrinsicFill`
    /// node (the `TextArea::layout_style` mirror).**
    ///
    /// UNSET (`min_rows == 0 && max_rows == None`) returns
    /// [`LayoutStyle::default`](openapp_widget::LayoutStyle) — the SAME empty
    /// contribution the default `Widget::layout_style` hook returns — so the area
    /// keeps its pure `IntrinsicFill` fill-the-parent behavior BYTE-IDENTICALLY
    /// (the goldens stay green). Dropping the two
    /// stamps below makes min/max_rows inert and `behav_rich_text_area_rows` flips
    /// RED.
    ///
    /// When SET, the row count × the resolved line box becomes an `ls.min_height`
    /// / `ls.max_height` the reconciler's W1b overlay stamps onto this leaf's Taffy
    /// `min_size.height` (via `compose_min_floor`) / `max_size.height`. The min
    /// FLOORS the box AND (a definite min on a `Column`'s main axis trips the
    /// reconciler's CSZ-1 grow/shrink zeroing) parks it AT the floor; the max CAPS
    /// the fill. NOTE: this area's `measure_context` already reserves a ≈3-line
    /// content floor, so a `min_rows`/`max_rows` below 3 is effectively floored at
    /// 3 (Taffy resolves the content minimum over the max).
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.rows_layout_style(self.row_box_height(&openapp_style::ComputedStyle::root_default()))
    }

    /// The rows reservation's VALUE against the
    /// covering cascade: the row height derived at layout (see
    /// `RichTextArea::row_box_height`), the shape the theme-blind
    /// [`Self::layout_style`] declares.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.rows_layout_style(self.row_box_height(cascade))
            .resolve_spacing(&cascade.spacing)
    }

    /// **Parent-fill in a Taffy-connected tree.**
    ///
    /// `Renderable::layout` returns `c.constrain(intrinsic)` with a FIXED
    /// ≈3-line height, but the multi-line area must FILL its parent-assigned
    /// box on both axes exactly like the [`crate::TextArea`] it was cloned
    /// from — otherwise a connected Taffy tree reads the fixed 3-line
    /// intrinsic and the area cannot grow (content beyond ~3 lines has no
    /// room). The clone source `text_area.rs` is the ONE enumerated leaf that
    /// needs the third Taffy mechanism,
    /// [`TaffyStyleContribution::IntrinsicFill`](openapp_widget::TaffyStyleContribution::IntrinsicFill) (stamped `flex_grow 1` +
    /// `flex_shrink 1` + `flex_basis Length(0)` + `align_self Stretch`), to
    /// reproduce its `c.max` fill; `RichTextArea` (clone-drift dropped it)
    /// restores the identical 3-line override so its parent-fill behavior
    /// matches the source. The single-line `RichTextField` deliberately does
    /// NOT carry this (it is an intrinsic-leaf, not a fill leaf).
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }

    /// The connected-tree measure closure. `theme` used to be `_theme` —
    /// ignored — reserving a box off the hardcoded constant while the ink grew.
    /// The size is resolved EAGERLY here (the closure is `'static` and cannot
    /// borrow `self`) through the SAME `RichTextArea::resolved_font_size` the
    /// live `Renderable::layout` uses, so the two cannot drift.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.stamp_stock_padding(&theme.spacing);
        let padding = self.content_insets().edges();
        self.stamp_display_fold(theme);
        // Capture the resolved line box BY VALUE (the closure is `'static` and
        // cannot re-read `self`), so an overridden line height reserves the
        // taller box on the connected-tree measure path as well (w5-172).
        let line_box = self.line_box(
            theme,
            crate::typography::editor_cascade(theme, &self.slots, openapp_paint::TextKind::Label)
                .font_size,
        );
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = { Self::intrinsic(width, line_box, padding) };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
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
        // bounds; the shaped paragraph plus its padding). An unset area grows
        // with its content and declares nothing.
        if self.max_rows.is_some() {
            mount.scroll_viewport(
                openapp_widget::ScrollViewport::new(
                    &self.scroll,
                    openapp_widget::ScrollAxes::Vertical,
                    openapp_widget::EdgePolicy::Contain,
                )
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
        // w5-42 — bind the node's pseudo-state bits: `has_focus_signal` is
        // derived from the runtime's FOCUS bit, the one focus producer.
        if let Some(source) = mount.arena().pseudo_state_source(my_id) {
            mount.bind(&self.observation.node_states, source);
        }

        // p6-08 partial-repaint: bind the spell runner to THIS widget. A field-
        // tier widget has no scroll-independent per-line geometry the mapper
        // could read without re-shaping the paragraph, so a landed pass damages
        // the widget's whole local box — which for a bounded field IS the
        // squiggle's neighborhood. (The document tier, whose box is a whole
        // window, maps to per-block bands instead.) The point stands either
        // way: NO paint-subscribed signal is written, so the widget is never
        // marked dirty by a pass.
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
    /// via `Auto`. Mirrors `TextArea::find_participation`.
    fn find_participation(&self) -> openapp_widget::FindParticipation {
        if !self.register_as_findable {
            openapp_widget::FindParticipation::Excluded
        } else {
            openapp_widget::FindParticipation::Auto
        }
    }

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
        // a11y-airtight — a RichTextArea is a MULTI-line editor: default AX role
        // is `MultilineTextField` (accesskit `Role::MultilineTextInput`). An
        // explicit a declared role (`Accessible::accessibility_role`) override still wins.
        Some(crate::editor::accessibility::node(
            openapp_a11y::AxRole::MultilineTextField,
            self.plaintext_for_findable(),
            self.placeholder.peek(),
            &self.actions.gate,
        ))
    }

    /// Browse-mode TEXT SEMANTICS (a11y-airtight) — per-line [`AxTextRun`](openapp_a11y::AxTextRun)s +
    /// live caret/selection, mirroring [`crate::TextArea`]. A RichTextArea's
    /// styling is DISPLAY-only, so the runs carry the model plaintext (the same
    /// source as the node `value`); an active IME preedit lives in the model, so
    /// it is reflected and an IME CANCEL is followed.
    ///
    /// **Pixel geometry (magnifier / Voice-Control caret tracking).** The runs
    /// are carved by PAINTED ROW, so each VISIBLE run lies on
    /// one row and carries `bounds` + per-character `character_positions` /
    /// `widths` read off the LAST-PAINTED cached paragraph
    /// (`Self::ax_geometry_paragraph`); off-screen runs and a `text_transform`
    /// area degrade to geometry-less runs (the RichDocArea visible-band
    /// precedent + the accesskit degradation contract).
    fn accessibility_text(&self) -> Option<openapp_widget::AxTextContent> {
        let padding = self.resolved_padding();
        let text = self.plaintext_for_findable();
        let para = self.ax_geometry_paragraph(&text);
        let rtl_base = crate::text_ax::ax_base_rtl(&text, para.as_deref());
        // Widget-local content origin: `bounds.origin + PADDING`; the CARD-A
        // vertical scroll folds into `base_y` (`PADDING.top - scroll_y`).
        let scroll_y = if self.max_rows.is_some() {
            self.scroll.offset_signal().peek().y
        } else {
            0.0
        };
        let base_x = padding.left;
        let base_y = padding.top - scroll_y;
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

impl<M: StyledTextModel<Style = RichStyle> + 'static> openapp_widget::__private::WidgetProbes
    for RichTextArea<M>
{
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> crate::editor::binding::BoundText
    for RichTextAreaHandle<M>
{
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

impl<M: StyledTextModel<Style = RichStyle> + 'static> crate::editor::input::ModelInput<M>
    for RichTextArea<M>
{
    const SINGLE_LINE: bool = false;
    fn input_text(&self, text: &str) -> bool {
        self.insert_at_caret(text)
    }
    fn input_delete(&self, backward: bool) -> bool {
        if backward {
            self.backspace_at_caret()
        } else {
            self.delete_at_caret()
        }
    }
    fn navigation_band(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        None
    }
}

#[cfg(test)]
mod w601_local_origin_controls {
    use super::*;

    #[test]
    fn prepared_paragraph_moves_with_owner_without_reshaping() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let mut widget = rich_text_area(openapp_text::StyledString::with_text(
                    "owner translation",
                    openapp_text::RichStyle::plain(),
                ))
                .build();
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

impl<M: StyledTextModel + 'static> crate::editor::spell::SpellConfiguration
    for RichTextAreaBuilder<M>
{
    fn configure_spell(&mut self, config: crate::SpellcheckConfig) {
        self.spellcheck = config;
    }
}

// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Bound for RichTextArea<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Bound for RichTextAreaBuilder<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Attach for RichTextAreaBuilder<M> {
    type Attached = Self;
    fn attach_context_menu(self, choice: crate::editor::caret_edit::ContextMenuChoice) -> Self {
        self.context_menu_binding.set_choice(choice);
        self
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Bound for RichTextAreaHandle<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_owner.upgrade().map_or_else(
            || Rc::clone(&self.context_menu_activated),
            |owner| owner.observe_activated(),
        )
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Facade for RichTextAreaBuilder<M> {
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
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Facade for RichTextAreaHandle<M> {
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

crate::context_menu::impl_context_menu_facade!(RichTextAreaBuilder, StyledTextModel);
crate::context_menu::impl_context_menu_facade!(RichTextAreaHandle, StyledTextModel);
