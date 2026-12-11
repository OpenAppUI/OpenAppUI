//! [`RichTextField`] — a single-line styled-text editor.
//!
//! The styled counterpart of [`crate::TextField`]: it edits an
//! [`openapp_text::StyledTextModel`] (per-range styles) instead of a plain
//! [`openapp_text::TextModel`], lays out the styled runs, and applies the
//! bold / italic / underline shortcuts (the platform accelerator — Cmd on
//! macOS, Ctrl elsewhere — with B, I or U) as [`openapp_text::RichStyle`]
//! attributes over the selection. A styled paste keeps the pasted runs'
//! styles, an IME composition over a styled span keeps the surrounding runs,
//! and undo restores the run list as well as the text.
//!
//! The field is single-line: no keystroke inserts a newline. Which keystroke
//! submits follows the field's submit key (Shift+Enter by default).
//!
//! The framework-default model is [`openapp_text::StyledString`]; the editing
//! surface is pinned to `Style = RichStyle`, so the shortcuts and the styled
//! layout have a concrete target out of the box.

use openapp_signals::SignalBinding;
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::SignalSetFallback as _;

use crate::editor::{EditorCore, PreparedEditor};
use openapp_widget::EditorInkStyle;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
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

// ─────────────────────────────────────────────────────────────────────────
// Internal: ContextMenuChoice (cloned verbatim from TextField)
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// RichTextField
// ─────────────────────────────────────────────────────────────────────────

/// Single-line styled-text editor.
///
/// The styled analogue of [`crate::TextField`]: binds to
/// `M: StyledTextModel + 'static` (the styled extension of `TextModel`),
/// applies the bold / italic / underline shortcuts as [`RichStyle`]
/// attributes over the selection, lays out the styled runs, and preserves runs
/// through paste / undo / IME. Single-line: no keystroke inserts a newline,
/// and which keystroke submits follows [`RichTextFieldBuilder::submit_key`]
/// (Shift+Enter by default).
///
/// The framework-default model is [`StyledString`]
/// (`impl StyledTextModel<Style = RichStyle>`) — the editing surface
/// (shortcuts / styled paste / styled layout) is pinned to `Style = RichStyle`
/// so the shortcuts + the N-run layout have a concrete `RichStyle` target out
/// of the box.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct RichTextField<M: StyledTextModel + 'static> {
    actions: Rc<crate::editor::ModelEditor<M>>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Shared-ownership wrapper around the bound styled-text model. Mirrors
    /// `TextField::model` — the widget keeps its own clone for read/mutate
    /// paths; the optional [`RichTextFieldHandle`] holds a clone; registration
    /// clones the Rc into an [`crate::editor::ime::SharedModelAdapter`] adapter delegating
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
    /// Optional app-installed [`openapp_text::SpellCheckStore`] override
    /// for Add/Ignore. `None` → Add/Ignore use the macOS OS delegate.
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

    // ── Builder-set configuration (immutable once built) ─────────────
    /// Placeholder ghost-text shown when the model is empty.
    placeholder: MaybeSignal<String>,
    /// Password redaction mode — `•` per grapheme cluster.
    password: bool,
    /// **Max user-visible length**, counted in GRAPHEME CLUSTERS over the
    /// PLAINTEXT across runs ([`RichTextFieldBuilder::max_length`]). `None`
    /// (default) = no limit. Caps USER input (typing/paste/IME); programmatic
    /// handle edits are UNcapped (mirrors HTML `maxlength`).
    max_length: Option<usize>,
    /// **Spell-check opt-out** ([`RichTextFieldBuilder::spellcheck`]). Default
    /// `true`. `false` gates BOTH the squiggle pass ([`Self::run_spellcheck_pass`]
    /// early-returns) AND the correction-menu spell rows, joining the existing
    /// `password` gate. FEATURE-FREE: the field + builder always exist even
    /// without `--features spellcheck`.

    /// Right-click context menu (or `None` to opt out).
    context_menu: Option<Box<dyn ContextMenuSource>>,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// **ONE-SHOT: the widget was submitted** (with the keystroke its
    /// `submit_key` names), fired with the text at submit time. A
    /// lazily-minted `Event<String>` slot
    /// shared (`Rc`) with the builder + every handle; minted by the
    /// builder's / handle's `submitted()`.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    /// Reactive focus policy applied by the shared submission operation.
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,

    /// **`with_theme` C4** — the ONE [`StyleSlots`] carrier that replaced the
    /// per-widget `base_style` / `focus_style` / `disabled_style` fields + the
    /// `theme_default_styles` gate (mirrors `TextField`). Unset slots fall back
    /// at paint time to the resolved frame palette
    /// (`from_text_field_palette(ctx.app_theme().text_field)`) via
    /// [`openapp_style::resolve_style_slots`].
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,

    /// **auto-focus-on-mount** ([`RichTextFieldBuilder::auto_focus`]). When
    /// `true` the field self-registers its canonical id via
    /// [`openapp_widget::WidgetArena::register_initial_focus`] in
    /// [`Widget::mount`]; the owning runtime grabs focus to it
    /// EXACTLY ONCE at the tail of the first layout pass. Default `false`.
    auto_focus: bool,
    /// **select-all-on-focus** ([`RichTextFieldBuilder::select_all_on_focus`]).
    /// When `true` the field selects its entire content on each `FocusGained`
    /// (native "tab into a field selects it"). Default `false`.
    select_all_on_focus: bool,
    /// The editor-ink part (caret, selection and find inks); see
    /// [`RichTextFieldBuilder::ink_style`].
    ink_style: openapp_widget::EditorInkStyle,

    /// Current model-byte FindBar match. Its subscribed paint read owns damage.
    find_highlight: Signal<Option<Range<usize>>>,
    /// **Findable opt-out** (parity with `TextField` / `TextArea` /
    /// `RichTextArea`). When `false` (via
    /// [`RichTextFieldBuilder::exclude_from_find`]) the
    /// [`Widget::register_findable`] / [`Widget::as_findable`] overrides
    /// short-circuit to `None` and [`Widget::find_participation`] reports
    /// `Excluded`. Default `true`.
    register_as_findable: bool,
    /// Shared observation Signal bundle (mirrors `TextField`).
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// Styled-layout engine — constructed once per widget (the
    /// "one engine per logical owner" pattern, layout.rs) and reused by the
    /// paint pass to shape the model's N styled runs (`layout_styled`).
    layout_engine: TextLayoutEngine,

    /// **Stage B (caret-blink cost-completion)** — per-field cached
    /// `LaidOutParagraph` so a focus-gated caret-blink repaint (caret sliver
    /// only) is a cache HIT, not a fresh `layout_styled` re-shape of every
    /// run. Keyed on the model `version` (bumped on EVERY model/run mutation
    /// — the single mutation choke point), the password flag, and the
    /// resolved color. See [`crate::field_paragraph_cache`].
    ///
    /// `Rc`-wrapped (C2) so the `'static` `CaretView::local_rect` resolver
    /// registered in `mount` can read the SAME cached paragraph
    /// the painter drew. Interior-mutable, so the shared `&self` access is sound.
    paragraph_cache: Rc<crate::field_paragraph_cache::FieldParagraphCache>,

    /// The caret-bar height the PAINT path last drew
    /// (the line box), stamped every paint frame.
    ///
    /// `Rc<Cell<f32>>` for the same reason `paragraph_cache` is `Rc`, and the
    /// same idiom as `TextField::caret_height`: the `CaretView::local_rect`
    /// resolver registered in `mount` is a `'static` closure
    /// that cannot borrow `&self`, has no theme, and so cannot re-resolve the
    /// size. Reading the stamp keeps the drawn caret and the blink-damage
    /// sliver ONE geometry — a diverging height leaves stale caret pixels under
    /// partial repaint. Seeded with the `DEFAULT_FONT_SIZE` line box, which is
    /// what a cold (un-painted) field would have drawn.
    caret_height: Rc<Cell<f32>>,

    /// The NET horizontal text-origin shift the PAINT path last applied — the
    /// single value added to `PADDING.left` at EVERY x-site (paint origin, caret
    /// x, selection, hit-test, IME anchor) so ink, caret, selection and click
    /// move together. Folds the single-line **alignment offset** (`>= 0`,
    /// [`crate::field_paragraph_cache::single_line_align_offset`], positions short
    /// text) and the **scroll-to-caret** amount (`<= 0`, [`Self::scroll`]
    /// negated, keeps the caret in view on overflow); the two never both fire.
    /// Stamped as `align - scroll` every paint. Same idiom as
    /// [`TextField::align_offset`] — an `Rc<Cell<f32>>` the `'static` CaretView
    /// resolver reads. Seeded `0.0` (the value for a fitting
    /// LTR/Start field).
    align_offset: Rc<Cell<f32>>,
    /// The single-line **horizontal scroll offset** (`>= 0`, logical px) — how
    /// far the overflowing content is scrolled LEFT to keep the caret inside the
    /// content box. Persists across paint frames so the view only moves the
    /// minimum needed (a keystroke mid-line does not recenter); folded (negated)
    /// into [`Self::align_offset`] each paint. Mirror of
    /// [`TextField::scroll`]. `0` whenever the line fits.
    scroll: openapp_widget::ScrollController,
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    caret_follow: Signal<Option<Rect<openapp_geo::space::Content>>>,
    pressed_caret: Cell<Option<usize>>,

    /// Owns the two-way `Signal<String>` binding effect installed by
    /// [`rich_text_field_bound`], so the reactive `signal → field` subscription
    /// is disposed exactly when this widget drops (dropping the [`EffectHandle`]
    /// unsubscribes the effect). `None` for the plain [`rich_text_field`]
    /// constructor. The leading underscore marks it as a lifetime-owner: it is
    /// never read, only held. It is a `Vec` because the plaintext binding
    /// installs TWO effects (`signal → field` and `edit → signal`) — unlike
    /// `TextField`, whose `edit → signal` leg writes the bound value straight
    /// from its edit path rather than through a second effect.
    _bound_effect: Vec<EffectHandle>,
}

// ─────────────────────────────────────────────────────────────────────────
// RichTextFieldBuilder
// ─────────────────────────────────────────────────────────────────────────

/// Fluent builder for [`RichTextField`]. Returned by [`rich_text_field`];
/// chain builder methods, then call [`Self::build`] to obtain the widget.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct RichTextFieldBuilder<M: StyledTextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), handed to the built widget.
    ax: openapp_widget::AxDecl,
    model: openapp_text::SharedTextModel<M>,
    widget_id_cell: openapp_widget::IdPublication,
    caret: Signal<Option<Caret>>,
    placeholder: MaybeSignal<String>,
    password: bool,
    /// The builder and every mounted edit surface share this permission owner.
    edit_gate: Rc<crate::editor::EditGate>,
    /// Max user-visible length in GRAPHEME CLUSTERS (plaintext across runs);
    /// plumbs verbatim into [`RichTextField::max_length`]. `None` (default) = no
    /// limit. See [`Self::max_length`].
    max_length: Option<usize>,
    /// Spell-check opt-out; plumbs verbatim into [`RichTextField::spellcheck`].
    /// Default `true`. FEATURE-FREE (present without `--features spellcheck`).
    /// See [`Self::spellcheck`].
    spellcheck: crate::SpellcheckConfig,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// The `submitted` one-shot slot, shared into the built widget + handles.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    /// pre-build opt-in: Enter-submit releases keyboard focus.
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,
    /// **`with_theme` C4** — the [`StyleSlots`] carrier written by the
    /// [`Styleable`] builders and moved verbatim into the built widget.
    slots: StyleSlots<StyleProps>,
    /// auto-focus-on-mount flag (default `false`).
    auto_focus: bool,
    /// select-all-on-focus flag (default `false`).
    select_all_on_focus: bool,
    /// The editor-ink part, all-unset by default.
    ink_style: openapp_widget::EditorInkStyle,
    /// Findable opt-out; plumbs into
    /// [`RichTextField::register_as_findable`]. Default `true`.
    register_as_findable: bool,
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// Two-way `Signal<String>` binding effect (set only by
    /// [`rich_text_field_bound`]). Holds the reactive `signal → field` effect
    /// that pushes external signal writes into the model via the handle; its
    /// [`EffectHandle`] is moved into the built [`RichTextField`] so the binding
    /// lives exactly as long as the widget (dropping the handles disposes the
    /// effects). Empty for the plain [`rich_text_field`] constructor; holds two
    /// effects (`signal → field` and `edit → signal`) for the bound one.
    bound_effect: Vec<EffectHandle>,
}

/// Construct a [`RichTextField`] builder bound to `model`.
///
/// Mirrors [`crate::text_field`]: the model is taken by value. The
/// framework-default model is [`StyledString`] — `rich_text_field(StyledString::new())`
/// is the out-of-the-box styled editor (D2b). Apps may bring a custom
/// `M: StyledTextModel`.
pub fn rich_text_field<M: StyledTextModel + 'static>(model: M) -> RichTextFieldBuilder<M> {
    rich_text_field_shared(openapp_text::SharedTextModel::new(model))
}

/// Build an editor observing shared model storage. Every managed edit updates this view and its peers automatically.
pub fn rich_text_field_shared<M: StyledTextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> RichTextFieldBuilder<M> {
    // `with_theme` C4: empty `StyleSlots` — no constructor seed. Unset slots
    // fall back at paint time to the resolved frame palette
    // (`from_text_field_palette(ctx.app_theme().text_field)`), so a default
    // RichTextField looks like a TextField (mode-correct pill).
    let crate::editor::construction::ObservedModel {
        model: model_rc,
        caret: caret_binding,
        observation,
    } = crate::editor::construction::observe(model);
    RichTextFieldBuilder {
        actions: Rc::new(std::cell::OnceCell::new()),
        ax: openapp_widget::AxDecl::default(),
        model: model_rc,
        widget_id_cell: openapp_widget::IdPublication::new(),
        caret: caret_binding,
        placeholder: MaybeSignal::value(String::new()),
        password: false,
        // New input capabilities default to their inert / backward-compatible
        // value so a default-constructed field is BYTE-IDENTICAL (the pixel
        // goldens stay green): no input gate, no length cap, spell-check ON.
        edit_gate: crate::editor::EditGate::new(),
        max_length: None,
        spellcheck: true.into(),
        context_menu_binding: crate::context_menu::ContextMenuBinding::new(
            crate::editor::caret_edit::ContextMenuChoice::Default,
        ),
        submitted: Rc::new(crate::lazy_event::LazyEvent::new()),
        // GAPS G82 — the web/AppKit default: Enter keeps focus (opt-in off).
        submit_focus: MaybeSignal::value(openapp_widget::SubmitFocus::Keep),
        submit_key: MaybeSignal::value(openapp_widget::SubmitKey::ShiftEnter),
        // `with_theme` C4 — empty slots; unset slots fall back to the resolved
        // frame palette at paint time.
        slots: StyleSlots::default(),
        // Focus behaviors default OFF (inert — no auto-focus, no select-on-focus).
        auto_focus: false,
        select_all_on_focus: false,
        ink_style: openapp_widget::EditorInkStyle::new(),
        // A4-21 — a default RichTextField IS Findable.
        register_as_findable: true,
        observation,
        // Allocated here (not in `build()`) so `rich_text_field_bound` can share
        // the repaint-trigger version with its `signal → field` effect.
        // Only `rich_text_field_bound` installs two-way binding effects.
        bound_effect: Vec::new(),
    }
}

/// Construct a single-line **styled** text field with **two-way reactive,
/// PLAINTEXT binding** to a `Signal<String>`: the field shows the signal's
/// value, user edits write their plaintext back to the signal, and external
/// writes to the signal replace the field's content.
///
/// This is the `Signal`-first constructor for [`RichTextField`] — the styled
/// analogue of [`crate::text_field_bound`] — for callers who want a bound
/// styled input without hand-wiring a [`StyledString`] model. It wraps a
/// [`StyledString`] (the framework-default styled model, which implements
/// [`openapp_text::UndoableTextModel`] directly, so undo/redo keep working)
/// seeded from `value`'s current contents as a single plain run.
///
/// # Plaintext contract
///
/// The binding is over a `Signal<String>`, so **only plaintext crosses the
/// binding** — per-range styles are NOT observable through it:
///
/// - **edit → signal:** every committed edit publishes the model's plaintext to
///   the signal (guarded so writing the same text is a no-op). Bold/italic/etc.
///   applied in the field do not change the plaintext and so do not notify the
///   signal.
/// - **signal → field:** a reactive [`openapp_signals::root_effect`] pushes external `value`
///   writes into the field via [`RichTextFieldHandle::set_text`], guarded so it
///   never re-applies text already shown. **An external write replaces the
///   whole document with plain (unstyled) text** — it resets any styling, which
///   is the documented `set_text` semantics, not a bug. The two guards together
///   make the binding cycle-free.
/// - **caret:** an external write clamps the caret to the end of the new text
///   (the existing `set_text` behavior).
///
/// The binding's reactive effect is owned by the returned widget, so it lives
/// exactly as long as the field and is disposed when the field drops.
///
/// ```ignore
/// use openapp::prelude::*;
/// let title = Signal::new("Draft".to_string());
/// let field = rich_text_field_bound(title).placeholder("Title").build();
/// // Typing in `field` updates `title`; `title.set("Final".into())` updates `field`.
/// ```
pub fn rich_text_field_bound(
    value: impl Into<SignalBinding<String>>,
) -> RichTextFieldBuilder<StyledString> {
    let value: SignalBinding<String> = value.into();
    let mut builder = rich_text_field(StyledString::with_text(value.peek(), RichStyle::plain()));
    let handle = builder.handle();
    let text = handle.text_signal();
    let sync = crate::editor::binding::external(value.clone(), handle);
    builder.bound_effect = [sync, crate::editor::binding::publication(value, text)].into();
    builder
}

/// `with_theme` C4 — the shared [`Styleable`] surface replaces the deleted
/// inherent `style` / `focus_style` / `disabled_style` builders. `hover_style`
/// / `active_style` are inert for the text family.
impl<M: StyledTextModel + 'static> Styleable for RichTextFieldBuilder<M> {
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

impl<M: StyledTextModel + 'static> RichTextFieldBuilder<M> {
    /// Set placeholder ghost-text shown when the model is empty.
    pub fn placeholder(mut self, placeholder: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    // `line_height` is `Styled::line_height` (openapp-widget/src/styled.rs) — the
    // inherent copy that shadowed the trait method was removed (no informal style
    // builders; the MULTIPLIER callout + dev advisory live on the trait).

    /// **Focus this field automatically when the window first mounts.** When
    /// `true` the field self-registers a one-shot initial-focus request via
    /// [`openapp_widget::WidgetArena::register_initial_focus`] from its
    /// [`Widget::mount`] hook; the owning runtime honors it
    /// EXACTLY ONCE at the tail of the first [`openapp_widget::Runtime::layout`]
    /// pass — so the field is focused after one frame without any event-time
    /// `request_focus` (which needs an `&mut EventCtx` unavailable at mount).
    ///
    /// One-shot: a re-layout does NOT re-grab focus, so it never fights a user
    /// who has since tabbed away. Default: `false`. Mirrors
    /// `crate::TextField::auto_focus`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::StyledString;
    /// use openapp_widgets::rich_text_field;
    /// let _w = rich_text_field(StyledString::new()).auto_focus(true);
    /// ```
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// **Select the whole content each time the field gains focus** (native
    /// "tab into a field selects its text" behavior). When `true` a
    /// `UiEvent::FocusGained` selects `0..content` on the bound caret. Default:
    /// `false` (focus places a collapsed caret, preserving any prior selection).
    /// Mirrors `crate::TextField::select_all_on_focus`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::{RichStyle, StyledString};
    /// use openapp_widgets::rich_text_field;
    /// let _w = rich_text_field(StyledString::with_text("preset", RichStyle::plain()))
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

    /// Set password redaction mode (`•` per grapheme cluster). Default `false`.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// **Read-only viewer mode.** When `true` the field DISPLAYS its content and
    /// still takes focus, moves the caret, extends selections, and answers Copy
    /// (Cmd/Ctrl+C) / Select-All (Cmd/Ctrl+A) — but every edit-producing USER input is
    /// blocked: typing, Backspace/Delete, Cut (Cmd/Ctrl+X), Paste (Cmd/Ctrl+V), the
    /// bold/italic/underline style shortcuts (Cmd/Ctrl+B / Cmd/Ctrl+I / Cmd/Ctrl+U — a style
    /// toggle mutates the run list), the IME commit path, and undo/redo
    /// (Cmd/Ctrl+Z / Cmd/Ctrl+Y). The default right-click menu drops its Cut / Paste rows
    /// and keeps Copy / Select-All; the spell-correction rows are suppressed too
    /// (applying a suggestion would mutate the model), though a read-only field
    /// still shows squiggles — its text is real and readable, so the pass runs;
    /// only the correcting is blocked.
    ///
    /// This is a UI-INPUT gate, **not** a lock: programmatic
    /// [`RichTextFieldHandle`] edits (`set_text` / `replace` / `clear`) remain
    /// fully live, mirroring [`crate::TextFieldBuilder::read_only`] and
    /// [`crate::code_area::CodeArea::read_only`].
    ///
    /// Distinct from [`Self::disabled`], which greys the field out and blocks
    /// ALL interaction including focus and selection. Default: `false`.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_read_only(read_only.into());
        self
    }

    /// **Cap the field's user-visible length**, counted in **grapheme
    /// clusters** over the field's PLAINTEXT across all styled runs (so one
    /// emoji / flag / ZWJ sequence / combining sequence counts as exactly ONE
    /// unit, never its byte or code-point count; a run's bold/italic/color does
    /// not change the count — only the text does).
    ///
    /// The cap is enforced on USER input:
    ///
    /// - Typing at the limit is a no-op.
    /// - A paste / multi-grapheme insert that would overflow is TRUNCATED to
    ///   the largest whole-grapheme prefix that fits (never split mid-cluster),
    ///   not rejected wholesale. A styled (HTML) paste truncates its run stream
    ///   at the same budget, dropping whole trailing runs and cluster-truncating
    ///   the run that straddles the limit.
    /// - A selection-replace respects the NET length: the graphemes the
    ///   replaced selection frees are returned to the budget.
    ///
    /// Typing routes through the single `Self::insert_at_caret` chokepoint;
    /// paste routes through `crate::editor::clipboard::paste` (a distinct chokepoint on this
    /// run-based widget — a styled paste cannot funnel through the plain typing
    /// path without losing its runs). **IME input is capped too**, at the
    /// registry adapter's `replace` (the IME commit mutates through
    /// `SharedModelAdapter`, driven by `runtime::dispatch_ime_commit`, not through
    /// `insert_at_caret`). An over-cap commit truncates exactly like a paste.
    /// **IME edge (documented, by design):** the pre-edit *composition* is NOT
    /// capped as it grows — a composition can transiently render more clusters
    /// than the cap — because truncating a live composition would desync the
    /// IME's marked range against the model; the cap is applied when the
    /// composition **commits**, so the settled model never exceeds `max_length`.
    ///
    /// Programmatic [`RichTextFieldHandle`] edits (`set_text` / `replace`) are
    /// **not** capped — they are trusted, mirroring the HTML `maxlength`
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

    /// **Opt out of spell-checking** for this field. Default: `true` (a field
    /// respects an installed spell-check provider). Setting `false` gates BOTH
    /// halves of the feature: the per-field squiggle pass is never run (no
    /// misspelled spans are produced) AND the right-click correction menu shows
    /// only the default editable rows (no suggestion / Add / Ignore rows) — the
    /// same suppression a `password(true)` field already receives.
    ///
    /// The field and this builder are FEATURE-FREE: they exist and compile
    /// without `--features spellcheck`. Only the `spellcheck`-gated squiggle
    /// pass reads the flag.
    pub fn spellcheck(self, spellcheck: impl Into<crate::SpellcheckConfig>) -> Self {
        crate::editor::spell::configure(self, spellcheck)
    }

    /// **ONE-SHOT event: the widget was submitted**, fired with the text at
    /// submit time. Which keystroke submits is [`Self::submit_key`]
    /// (Shift+Enter by default; no keystroke inserts a newline). An
    /// [`Event<String>`] the consumer `subscribe`s to (delivered in the
    /// flush's effect phase; keep the `Subscription` alive). The same event is
    /// reachable from the built widget's handle (`submitted()`). The text
    /// itself is STATE on `text_signal()`; this event carries the gesture.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// Set focus behavior after submission. Defaults to Keep; accepts a live signal.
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

    /// Set the reactive disabled flag (default `MaybeSignal::value(false)`).
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_disabled(disabled.into());
        self
    }

    /// Opt this field OUT of the Findable registry: the
    /// `Widget::register_findable` / [`Widget::as_findable`] overrides return
    /// `None` and [`Widget::find_participation`] reports `Excluded`, so a
    /// page-wide ⌘F never reaches it. Mirrors
    /// [`crate::TextField::exclude_from_find`](crate::CodeArea::exclude_from_find). Default (without this call) a
    /// `RichTextField` IS Findable.
    pub fn exclude_from_find(mut self) -> Self {
        self.register_as_findable = false;
        self
    }

    /// Construct a [`RichTextFieldHandle`] sharing the builder's bound model.
    /// Mirrors `TextFieldBuilder::handle` — constructed BEFORE `.build()`,
    /// survives builder consumption.
    pub fn handle(&self) -> RichTextFieldHandle<M> {
        RichTextFieldHandle {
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

    /// Finalize the builder into a [`RichTextField<M>`].
    ///
    /// `build` asks the bound the [`Widget`] impl asks (`Style = RichStyle`):
    /// what it returns is mounted, so a model the widget cannot render has no
    /// build.
    pub fn build(self) -> RichTextField<M>
    where
        M: StyledTextModel<Style = RichStyle>,
    {
        // api Q: the context-menu attach reads this probe before mount, so a
        // boxed editor wrapped in a carrier shares its native binding even
        // when no instance of its type has mounted on this thread yet.
        openapp_widget::__private::register_widget_probes::<RichTextField<M>>();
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
                password: self.password,
                single_line: true,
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
        // A4-02: the per-instance paint cache + alignment offset are `Rc`-shared
        // so the default context menu's edit core reads the SAME painted geometry
        // the widget body draws. Built here (ahead of the struct literal) so both
        // the menu closures and the struct body reference ONE set of cells.
        // tt-3: the cache owns the display fold. Seeded against the root
        // cascade (the local property, else none; masking wins); every layout /
        // geometry pass re-stamps it against the live cascade.
        let paragraph_cache = Rc::clone(&edit_core.cache);
        let align_offset = Rc::new(Cell::new(0.0));
        // A4-02: the shared editing surface the framework-default context menu's
        // Cut / Copy / Paste / Select-All rows drive (see [`crate::editor::ModelEditor`]).
        let layout_bounds = Rc::new(openapp_widget::GeometryBounds::default());
        let stock_padding = Rc::new(crate::typography::padding_metrics(
            RichTextField::<M>::stock_padding_for(&openapp_style::SpacingScale::baseline()),
        ));
        // w5-172: the paint-stamped line box, shared with the edit core (its
        // context-menu edits place the line where the paint body does); seeded
        // below, once the declaration's seed is resolved.
        let caret_height = Rc::new(Cell::new(0.0_f32));

        let context_menu = crate::editor::construction::default_menu(&edit_core);
        // The menu closures hold their own `Rc` clones; a custom / no menu
        // simply leaves the core unused.
        // Shared with keyboard and handles below.
        // CARD A7 / w5-172 — the caret-height line-box seed: the default size's
        // line box under the one line-height rule (role `Text`).
        let seed = crate::pseudo_state_paint::resolve_declared_for_layout(
            &openapp_style::ComputedStyle::root_default(),
            &self.slots,
        );
        let caret_seed = crate::typography::line_box(
            &seed,
            openapp_style::defaults::LineBoxRole::Text,
            RichTextField::<M>::DEFAULT_FONT_SIZE,
        );
        caret_height.set(caret_seed);
        RichTextField {
            actions: edit_core,
            ax: self.ax,
            sizing: openapp_widget::LayoutStyle::default(),
            model: self.model,
            widget_id_cell: self.widget_id_cell,
            caret: self.caret,
            primary_selection: RefCell::new(None),
            // p6-08: eager squiggle source + worker inbox + generation counter.
            spell,
            // p6-09: no provider/store installed by default; layout_bounds unset
            // until the first paint.
            layout_bounds,
            stock_padding,
            prepared_geometry: Rc::new(openapp_widget::PreparedGeometry::default()),
            selection: crate::editor::selection::SelectionModel::default(),
            placeholder: self.placeholder,
            password: self.password,
            // New input capabilities plumb from the builder verbatim.
            max_length: self.max_length,
            context_menu,
            context_menu_binding: Rc::clone(&self.context_menu_binding),
            submitted: Rc::clone(&self.submitted),
            // GAPS G82 — the Enter-releases-focus opt-in plumbs verbatim.
            submit_focus: self.submit_focus,
            submit_key: self.submit_key,
            // `with_theme` C4 — move the StyleSlots carrier verbatim.
            slots: self.slots,
            effects: openapp_widget::SurfacePaintState::default(),
            // Focus behaviors plumb verbatim.
            auto_focus: self.auto_focus,
            select_all_on_focus: self.select_all_on_focus,
            ink_style: self.ink_style,
            // A4-21 / A4-22 — first-class Findable state plumbs from the builder.
            find_highlight: Signal::new(None),
            register_as_findable: self.register_as_findable,
            observation: self.observation,
            layout_engine: TextLayoutEngine::new(),
            paragraph_cache,
            // Seeded with the default-font line box at THIS field's resolved
            // line-height factor (the `.line_height(..)` override if set, else
            // `1.4`); paint re-stamps the fully-resolved box on the first frame.
            caret_height,
            // Seeded 0.0 (no offset); paint stamps `align - scroll`.
            align_offset,
            // Seeded 0.0 (no scroll): a cold / fitting field shows from its start.
            scroll: openapp_widget::ScrollController::new(),
            mounted: Rc::new(Cell::new(None)),
            caret_follow: Signal::new(None),
            pressed_caret: Cell::new(None),
            _bound_effect: self.bound_effect,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// RichTextField — internal helpers (generic over any StyledTextModel)
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel + 'static> RichTextField<M> {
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
        // Card w3-05: DISABLED is the runtime's bit (the own `.disabled(..)`
        // input OR a disabled ancestor), produced before geometry preparation;
        // `focused` is already `!disabled && FOCUS`.

        // `with_theme` C4 — resolve the field's final style through the ONE
        // shared substrate (`openapp_style::resolve_style_slots`), mirroring
        // `TextField::paint`. The frame-palette `fallback` is built from the
        // resolved `ctx.app_theme.text_field` sub-theme (mode-correct,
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

        // Stamp the resolved caret-bar height for this frame so the
        // `CaretView::local_rect` resolver (the blink-damage sliver + the IME
        // candidate-window anchor) measures the SAME bar the paint body draws
        // below. Those are `'static` closures with no theme — they cannot
        // re-resolve the size themselves, and a diverging height leaves stale
        // caret pixels under partial repaint.
        let caret_height = self.line_box(&computed, computed.font_size);
        self.caret_height.set(caret_height);
        // w5-172 — the line's place: the closed-field row's room sits evenly
        // above and below it (the field paints its own chrome), and the ink
        // sits in the line box by its CAP BAND, through the one placement door
        // every control label uses (`Paragraph::origin_in`).
        let line_top = line_top_for(
            caret_height,
            padding,
            self.layout_bounds.get().map(|b| b.size.height),
        );
        let ink_top = |para: &openapp_text::LaidOutParagraph| {
            openapp_paint::ParagraphPlacement::origin_in(
                para,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    line_top,
                    openapp_paint::Paragraph::intrinsic_size(para).width,
                    caret_height,
                ),
                openapp_paint::TextBox::CapBand,
                openapp_geo::Alignment::CenterLeft,
            )
            .y
        };

        // tt-3: resolve the display fold (local `text_transform`, else the
        // cascade; masking wins) — every paragraph below is shaped from the
        // cache's map of the model's CURRENT text.
        self.stamp_display_fold(ctx.theme);
        let is_empty = self.model.borrow_untracked().len() == BytePos(0);
        // The single-line content-rect width the alignment slack is measured
        // against (see `single_line_align_offset`). The paragraph is shaped
        // `Start` at INFINITY width (its own base, w5-134), so the resolved
        // alignment is applied as a pure horizontal offset, stamped for every
        // x-site.
        let content_width = content_insets.deflate(bounds.size).width;
        let align = computed.text_align;

        if is_empty {
            // Empty state — render the placeholder in the placeholder color.
            // Stage B: cache-routed. The mode bit (bit 32) is `0` here
            // (placeholder), keeping this entry disjoint from the body
            // entry (mode bit `1`) even when the placeholder is the empty
            // string. `version = 0` — the placeholder string is the full
            // content identity here.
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
            let offset = crate::field_paragraph_cache::single_line_align_offset(
                &para,
                content_width,
                align,
                ctx.direction,
                caret_width,
            );
            self.align_offset.set(offset);
            // The empty-state placeholder has no caret to chase — reset the
            // scroll so the field shows the placeholder from its start.
            if self.scroll.offset_signal().peek().x != 0.0 {
                self.scroll.scroll_to_top();
            }
            let text_origin = Point::new(padding.left + offset, ink_top(&para));
            self.prepared_geometry.set_detached(PreparedEditor {
                insets: content_insets,
                computed,
                focused: is_focused,
                caret_height,
                empty: is_empty,
                para,
                origin: text_origin,
                // A single line does not scroll vertically.
                content_scroll: 0.0,
                line_top,
                caret_width,
            });
            return;
        }
        // Non-empty: lay out the model's N styled runs (p6-04). Password mode
        // redacts the visible glyph stream as a single-style bullet string.
        //
        // Stage B (caret-blink cost-completion): route this through the
        // per-field paragraph cache so a focus-gated caret blink (caret
        // sliver only) is a cache HIT, not a fresh `layout_styled`
        // re-shape of every run.
        //
        // The cache key is TWO-PART and BOTH parts are load-bearing:
        //   * `content` = the live model plaintext — this catches IME
        //     PRE-EDIT / composition, which mutates the registered-adapter
        //     model (so the plaintext changes) but does NOT bump the
        //     widget's `version` Signal (the IME dispatch path marks the
        //     widget paint-dirty directly, it does not route through
        //     `publish_observation`). Keying on the live plaintext
        //     keeps composition text visible.
        //   * `version` = the mutation counter — this catches a per-run
        //     RESTYLE (e.g. a bold/italic toggle over a selection) which
        //     re-lays-out the paragraph WITHOUT changing the plaintext.
        // Plaintext alone would miss restyles; version alone would miss
        // composition. Together they are the complete invalidation key.
        //
        // In PASSWORD mode the shaped paragraph is the bullet string, whose
        // length (and thus shape) tracks the model length; the plaintext
        // key still tracks edits and the password bit keeps the entry
        // disjoint. The mode bit (bit 32 = `1`, body) + the password bit
        // (bit 33) keep this entry disjoint from the placeholder entry
        // above. Width is constant (`INFINITY` — single-line field).
        let mode_password_disc = u64::from(computed.ink(ctx.app_theme).to_rgba_u32())
            | (1_u64 << 32)
            | ((self.password as u64) << 33);
        // tt-3: the key's content is the DISPLAY (the map of the current model
        // under the resolved fold), so a fold change — a flip, an inherited
        // change — reshapes even though the model text and version held.
        let map = self.paragraph_cache.display_map(&self.model);
        let para = self.paragraph_cache.get_or_build_display(
            &map,
            mode_password_disc,
            self.observation.publication.render_revision_signal().peek(),
            crate::field_paragraph_cache::width_centipx(f32::INFINITY),
            // The RESOLVED BASE typography of BOTH closure arms (the bullet
            // arm's single style, and the styled arm's `layout_styled`
            // base). Per-RUN restyles layered on that base do not move this
            // key — they ride the `version` slot above, which is exactly the
            // invalidation contract that field documents. The BASE, however,
            // is now cascade-driven: a `text_scale` write moves the ink
            // WITHOUT moving the text, the color or the version, so only
            // this key can bust the cache.
            &crate::field_paragraph_cache::typography_key(
                &computed,
                Self::EDITOR_SHAPE,
                &self.paragraph_options(&computed),
                ctx.direction,
            ),
            || {
                // ONE resolved base for both arms — see
                // `resolve_text_style`'s rustdoc for how each run's
                // `RichStyle` composes OVER it (bold/italic WIN over the
                // cascade; a `false` run attribute INHERITS from it).
                let base = crate::typography::editor_text_style(
                    &computed,
                    computed.ink(ctx.app_theme),
                    Self::EDITOR_SHAPE,
                );
                if self.password {
                    // Masked: the map's display IS the bullet string.
                    crate::field_paragraph_cache::shape_single_line(
                        map.display(),
                        &base,
                        self.paragraph_options(&computed),
                        ctx.direction,
                    )
                } else if !map.is_identity() {
                    // A case fold: shape the model's runs as pieces of the map's
                    // display (`display_styled_items` — folded ONCE over the
                    // whole text, cut at the runs), so every per-run `RichStyle`
                    // still composes over the displayed base. The MODEL is
                    // untouched; the caret / selection / hit-test cross the same
                    // map.
                    let model = self.model.borrow_untracked();
                    let items = crate::rich_text_area::display_styled_items(&*model, &map);
                    self.layout_engine.layout_styled_items_with_options(
                        &items,
                        &base,
                        f32::INFINITY,
                        self.paragraph_options(&computed),
                        ctx.direction,
                    )
                } else {
                    let model = self.model.borrow_untracked();
                    self.layout_engine.layout_styled_with_options(
                        &*model,
                        &base,
                        f32::INFINITY,
                        self.paragraph_options(&computed),
                        ctx.direction,
                    )
                }
            },
        );
        // Single-line NET horizontal offset for the body paragraph =
        // alignment offset − scroll-to-caret. `para` is shaped `Start` at
        // INFINITY width (its own base, w5-134) — BOTH the resolved alignment AND the
        // scroll are applied as a horizontal shift here and stamped for the
        // `'static` CaretView resolver (blink sliver + IME anchor) + the
        // event-time hit-test, so ink, caret, selection and click move
        // together. In password mode the offset rides the bullet paragraph's
        // own ink width (a redacted field aligns/scrolls its bullets like any
        // other content). The two contributions never both fire (a fitting
        // line has zero scroll; an overflowing line has zero alignment slack).
        // "Start" is the window's start (w5-105a: a field is a control).
        let align_off = crate::field_paragraph_cache::single_line_align_offset(
            &para,
            content_width,
            align,
            ctx.direction,
            caret_width,
        );
        // Horizontal scroll-to-caret: keep the caret inside the content box
        // when the styled line overflows.
        let caret_glyph_x = self.caret_glyph_x(&para);
        let ink_width = {
            use openapp_paint::Paragraph as _;
            para.intrinsic_size().width
        };
        let scroll = crate::editor::reveal::field_offset(
            self.mounted.get(),
            &self.scroll,
            &self.caret_follow,
            caret_glyph_x,
            crate::editor::reveal::FieldViewport {
                ink: ink_width,
                width: content_width,
                caret_width,
                height: caret_height,
                reveal: !is_focused || self.pressed_caret.get() != self.caret_model_byte(),
            },
        );
        let offset = align_off - scroll;
        self.align_offset.set(offset);
        let text_origin = Point::new(padding.left + offset, ink_top(&para));
        self.prepared_geometry.set_detached(PreparedEditor {
            insets: content_insets,
            computed,
            focused: is_focused,
            caret_height,
            empty: is_empty,
            para,
            origin: text_origin,
            // A single line does not scroll vertically.
            content_scroll: 0.0,
            line_top,
            caret_width,
        });
    }

    /// How this editor shapes its text: the one policy it adds to
    /// the shared resolver ([`crate::typography::editor_text_style`]).
    const EDITOR_SHAPE: crate::typography::EditorShape = crate::typography::EditorShape::SingleLine;

    /// Default font size (logical pixels). Equals `ComputedStyle::root_default`'s
    /// `font_size` (not by accident) — which is why routing the field through
    /// the cascade leaves the default ink byte-identical.
    ///
    /// Retained as the documented default and the cold [`Self::caret_height`]
    /// seed.
    const DEFAULT_FONT_SIZE: f32 = 14.0;
    /// Internal padding around the text content — the stock pack over the
    /// cascade's spacing ramp. `.padding(..)` overrides it.
    fn stock_padding_for(spacing: &openapp_style::SpacingScale) -> Insets {
        openapp_style::defaults::field_padding(spacing)
    }

    /// Intrinsic size: fill-width floored at 120px + a one-line box at the
    /// RESOLVED font size. Mirrors `TextField::textfield_intrinsic`.
    ///
    /// `font_size` is the cascade-resolved, accessibility-scaled size
    /// ([`Self::resolved_font_size`]) — a PARAMETER, not the
    /// `DEFAULT_FONT_SIZE` constant it used to hardcode. That constant made the
    /// reserved box theme-independent, so a themed body size / a
    /// `.font_size(24.0)` override / a system `text_scale = 1.5` all grew the
    /// ink inside a frozen 27.6px box — i.e. clipped text. Both callers
    /// (`Renderable::layout` and the `measure_context` closure) resolve through
    /// the SAME helper, so the live measure and the style source cannot drift.
    fn intrinsic(proposed_width: Option<f32>, line_box: f32, padding: Insets) -> Size {
        let vertical = padding.top + padding.bottom;
        Size {
            width: proposed_width.map_or(120.0, |w| w.max(120.0)),
            // w5-172 — the line box + its insets + the closed-field row's
            // room around the line (the field paints its own chrome).
            height: line_box + vertical + row_room(line_box),
        }
    }

    /// Stamp the display fold resolved against `theme` into the paragraph
    /// cache (masking wins), where every mapping consumer reads it.
    fn stamp_display_fold(&self, theme: &openapp_style::ComputedStyle) {
        self.paragraph_cache
            .stamp(self.password, theme.text_transform);
    }

    /// The line box at `font_size` under `theme` — the one line-height rule
    /// (role `Text`), as the paragraph paints it.
    fn line_box(&self, theme: &openapp_style::ComputedStyle, font_size: f32) -> f32 {
        crate::typography::line_box(theme, openapp_style::defaults::LineBoxRole::Text, font_size)
    }

    /// The cached paragraph to read AX pixel geometry off — `Some` only when the
    /// legs are trustworthy: painted at least once, not `password` and an
    /// identity display map (cached DISPLAY bytes == AX MODEL bytes), single visual
    /// line (no `'\n'`), and the cache FRESH (shaped byte length == current text).
    /// The SAME [`openapp_text::LaidOutParagraph`] the painter drew (zero
    /// re-shape). Mirror of [`TextField::ax_geometry_paragraph`].
    fn ax_geometry_paragraph(
        &self,
        text: &str,
    ) -> Option<std::sync::Arc<openapp_text::LaidOutParagraph>> {
        crate::editor::accessibility::paragraph(
            &self.paragraph_cache,
            &self.model,
            text,
            self.layout_bounds.get().is_some(),
            !self.password && !text.contains('\n'),
        )
    }

    /// **The damage escalation for a horizontal-scroll caret nav**
    /// (TextField's `caret_nav_scroll_band`, the field's twin). A caret nav that
    /// raised only `damage_caret` would never re-home the scroll when it pushes
    /// the caret past a scroll edge (End on an overflowing value, in either
    /// direction, for any script): the caret would clamp to the box over
    /// unmoved text. Predicts, against the warm
    /// painted paragraph and the last-committed bounds, whether the next
    /// preparation's scroll differs from [`Self::scroll`]; when it does,
    /// returns the widget-LOCAL content band (the whole field) for
    /// `EventCtx::damage_rect`. `None` when nothing would scroll, the field has
    /// not painted yet, or it is empty (the placeholder has no caret to chase).
    fn caret_nav_scroll_band(&self) -> Option<Rect<Local>> {
        let bounds = self.layout_bounds.get()?;
        crate::editor::reveal::field_navigation_damage(
            self,
            bounds,
            self.content_insets().bounded(bounds.size),
            self.prepared_geometry.peek()?.caret_width,
            self.scroll.offset_signal().peek().x,
        )
    }

    /// The paragraph-level [`openapp_text::ParagraphOptions`] the single-style
    /// shaping arms (placeholder + password bullets) consume — carries the
    /// `.line_height(..)` override as the inter-line multiplier (Skia
    /// `set_height`), exactly like [`crate::Text::line_height`]. `None` (the
    /// default) yields [`openapp_text::ParagraphOptions::default`], so the shaped
    /// paragraph is byte-identical to the pre-line-height path.
    ///
    /// **Styled-body limitation (documented, by design):** the N-run styled path
    /// (`TextLayoutEngine::layout_styled`) does not consume the line-height
    /// multiplier — that engine builder is documented-inert for `line_height`
    /// (`layout_styled_items_with_options`), and this widget does not change the
    /// shared engine. The reserved box + caret bar still reflect
    /// `.line_height(..)` via [`Self::line_box`] (the user-visible box growth),
    /// which is what the box/caret witnesses pin.
    fn paragraph_options(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_text::ParagraphOptions {
        openapp_text::ParagraphOptions::default()
            // CARD A7 / w5-172 — the one line-height rule (role `Text`).
            .with_line_height(openapp_style::defaults::line_height(
                theme,
                openapp_style::defaults::LineBoxRole::Text,
            ))
    }

    /// Publish the shared model revision and committed observations after
    /// releasing the mutable model borrow. Signal delivery remains deferred.
    fn publish_observation(&self) {
        // NOTE: the `selection_signal` is deliberately NOT written here (mirrors
        // `TextField::publish_observation`). This is the per-keystroke /
        // programmatic commit path; the selection signal is published only by
        // the EXPLICIT selection paths (derived selection ← `select_all_content`
        // / the handle's `select` / `select_all`), keeping the reflected value a
        // narrow, intentional observation rather than a per-edit fan-out.

        // p6-08: the text moved — every squiggle offset past the edit is stale.
        // Retire any in-flight pass and schedule a fresh one (coalesced,
        // off-main); its landing damages only the changed region and writes NO
        // paint-subscribed signal, so the per-keystroke write shape is
        // untouched. A no-op without an installed provider (and a `password`
        // field never has one — the runner is gated off at construction).
        self.spell.invalidate();
    }

    /// One `•` (U+2022 BULLET) per grapheme cluster of the bound model's text.
    pub(crate) fn password_glyphs(&self) -> String {
        openapp_text::DisplayMap::new(&self.plaintext(), openapp_text::DisplayFold::Mask)
            .display()
            .to_owned()
    }

    /// AccessKit `value` accessor (password-redacted when `password(true)`).
    pub(crate) fn ax_value(&self) -> String {
        if self.password {
            self.password_glyphs()
        } else {
            self.plaintext()
        }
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

    /// Plaintext accessor consumed by the `Findable::find` impl (mirrors
    /// `TextField::plaintext_for_findable`).
    pub(crate) fn revision_for_findable(&self) -> u64 {
        self.model.borrow_untracked().version()
    }

    pub(crate) fn plaintext_for_findable(&self) -> String {
        self.plaintext()
    }

    /// Mutate-the-model accessor consumed by the `Findable::replace`
    /// impl in `findable_impls.rs` (mirrors `RichTextArea::replace_for_findable`).
    /// Public `Range<usize>` API; the inner model speaks `Range<BytePos>`. On
    /// success bumps the version + publishes (which also retires any in-flight
    /// spell pass).
    pub(crate) fn replace_for_findable(
        &self,
        range: Range<usize>,
        with: &str,
    ) -> Result<usize, TextError> {
        self.actions.replace_for_find(range, with)
    }

    /// Find-highlight setter consumed by `Findable::highlight_match` /
    /// `Findable::clear_find_highlights`. Single-line, so there is no
    /// scroll-reveal to drop (mirrors `TextField::set_find_highlight_for_findable`).
    pub(crate) fn set_find_highlight_for_findable(&self, range: Option<Range<usize>>) {
        self.find_highlight.set_if_changed(range);
    }

    /// Open a Replace-All undo transaction through the object-safe
    /// [`openapp_text::TextModel::try_begin_transaction`] transaction door.
    /// `true` when the bound model owns an undo history (the framework-default
    /// `StyledString`, any `EditHistory<_>`, …); `false` for a history-less
    /// model. Mirrors `TextField` / `RichTextArea`.
    pub(crate) fn begin_undo_transaction_for_findable(&self) -> bool {
        self.model.borrow_mut().try_begin_transaction()
    }

    /// Close the Replace-All transaction opened by
    /// [`Self::begin_undo_transaction_for_findable`], through the same funnel.
    pub(crate) fn commit_undo_transaction_for_findable(&self) {
        let _ = self.model.borrow_mut().try_commit_transaction();
    }

    /// **The SSOT display string the paint body shapes** — the display of the
    /// field's [`DisplayMap`](openapp_text::DisplayMap): bullets for a masked
    /// field, the resolved case fold, or the model verbatim. The styled
    /// paragraph is shaped from this same display, cut at the runs
    /// ([`crate::rich_text_area::display_styled_items`]). Test-support only.
    #[cfg(any(test, feature = "__test-support"))]
    fn display_string(&self) -> String {
        self.paragraph_cache
            .display_map(&self.model)
            .display()
            .to_owned()
    }

    /// **Install the spell-check provider** — the production seam that makes
    /// squiggles + the right-click correction menu real.
    ///
    /// On macOS with `--features spellcheck` this is already done for you (the
    /// system dictionary). Call this to override it with your own backend, or
    /// to bring one where the OS has none. The provider must be `Send + Sync`:
    /// a pass runs it OFF the main thread. Installing scans the current text
    /// immediately, and every committed edit re-scans by itself.
    /// A `password` field never reaches a dictionary and
    /// `spellcheck(false)` opts any field out.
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

    /// __test-support: the find-highlight range set by the `Findable` impl.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn find_highlight_for_test(&self) -> Option<Range<usize>> {
        self.find_highlight.peek()
    }

    /// Test-support accessor for the `pub(crate) ax_value` function.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ax_value_for_test(&self) -> String {
        self.ax_value()
    }

    /// Test-support: the SSOT DISPLAY string the paint body's byte-scale maps
    /// against — password redaction OR the `text_transform` case fold OR the
    /// verbatim model text. A witness pins that a `.text_transform(..)` rich field
    /// DISPLAYS the folded glyphs while [`RichTextFieldHandle::text`] still returns
    /// the raw model.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn display_string_for_test(&self) -> String {
        self.display_string()
    }

    /// Test-support: read the current `version` Signal value.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn version_for_test(&self) -> u64 {
        self.observation.publication.render_revision_signal().peek()
    }

    /// Test-support: the resolved BASE [`openapp_text::TextStyle`] the shaper is
    /// handed for `theme` (dummy color). Lets a witness pin that a builder
    /// override (decoration / letter_spacing / word_spacing) actually reaches
    /// the BASE style fed to `layout_styled` — the SSOT the paint path shapes
    /// with — without re-deriving Skia geometry. Mirrors
    /// `TextField::resolve_text_style_for_test`.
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

    /// Test-support: append `text` to the bound model and bump version +
    /// publish the observation. Routes through the SAME
    /// [`openapp_text::SharedTextModel`] commit convergence point as the
    /// production `TextInput` path, so the `edit → signal` binding effect
    /// installed by [`rich_text_field_bound`] observes it. Mirrors
    /// `TextField::append_for_test`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn append_for_test(&self, text: &str) -> bool {
        let result = {
            let mut model = self.model.borrow_mut();
            let len = model.len();
            model.replace(len..len, text)
        };
        let ok = result.is_ok();
        if ok {
            self.publish_observation();
        }
        ok
    }

    /// Test-support: a clone of the shared `openapp_text::SharedTextModel<M>` the widget edits and
    /// paints. Lets the hardening witness mutate the model out-of-band (e.g.
    /// shrink the text WITHOUT running a fresh spell pass) to drive the
    /// edit-then-repaint-before-respell stale-span path, then repaint the SAME
    /// widget.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn model_rc_for_test(&self) -> openapp_text::SharedTextModel<M> {
        self.model.external_handle()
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

impl<M: StyledTextModel<Style = RichStyle> + 'static> Renderable for RichTextField<M> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Subscribe to the version signal so any mutation forces a repaint.
        let _v = self.observation.publication.render_revision_signal().get();

        // Runtime and explicit detached fixtures prepare before painting.
        // Painting consumes the prepared snapshot; it never publishes geometry.
        let PreparedEditor {
            computed,
            empty: is_empty,
            para,
            origin: text_origin,
            ..
        } = self
            .prepared_geometry
            .peek()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        // w5-172: how far the ink sits below the line box's top (its cap band
        // placed in the box) — the caret spans the box from its top.
        let text_origin = self.layout_bounds.to_committed(text_origin);

        // Card `w3-03` — this body paints UNDIMMED: every state rung's opacity
        // (the disabled dim included) is the runtime's STATE layer, which
        // composites the whole node — fill, label, icon, caret — once
        // (`Widget::state_opacity`).
        let chrome_radius = computed.corner_radius;
        let chrome_bg = computed.fill(ctx.app_theme());
        {
            // Background fill (rounded rect) per the resolved style.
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

            if is_empty {
                ctx.painter.draw_paragraph_cached(
                    std::sync::Arc::clone(&para) as std::sync::Arc<dyn openapp_paint::Paragraph>,
                    text_origin,
                );
                // w6-04a2b (G2): a focused empty field shows its caret (at the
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
                return;
            }

            crate::editor::paint::paint_content(
                ctx,
                self,
                crate::editor::paint::Content {
                    paragraph: &para,
                    origin: text_origin,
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
impl<M: StyledTextModel + 'static> crate::editor::probe::EditorProbeTarget for RichTextField<M> {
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
        "RichTextField"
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

impl<M: StyledTextModel + 'static> RichTextField<M> {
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
                single_line: true,
            },
            self.caret.clone(),
            self.edit_document_factory(),
        )
    }

    fn edit_document_factory(
        &self,
    ) -> impl FnOnce(Caret) -> Rc<dyn crate::editor::caret::EditDocument> + 'static {
        // w6-04a2a — the ONE caret view (`editor::caret`): RichTextField's
        // frame is its single line's box — the declared padding (bounded by
        // the laid-out size), the alignment offset and the line box's top
        // (w5-172's `line_top_for`), read at query time.
        let padding_source = Self::padding_source(&self.slots, &self.stock_padding);
        let geometry = Rc::clone(&self.prepared_geometry);
        let bounds = Rc::clone(&self.layout_bounds);
        let align = Rc::clone(&self.align_offset);
        let caret_h = Rc::clone(&self.caret_height);
        let frame = Box::new(move || {
            let caret_width = geometry.peek()?.caret_width;
            let insets = openapp_geo::ContentInsets::new(padding_source.get());
            let padding = bounds
                .get()
                .map_or(insets, |b| insets.bounded(b.size))
                .edges();
            let caret_height = caret_h.get();
            Some(crate::editor::caret::CaretFrame {
                origin: Point::new(
                    padding.left + align.get(),
                    line_top_for(caret_height, padding, bounds.get().map(|b| b.size.height)),
                ),
                caret_height,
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
impl<M: StyledTextModel + 'static> EditorCore<M> for RichTextField<M> {
    fn editor_gate(&self) -> &crate::editor::EditGate {
        &self.actions.gate
    }
    fn selection_model(&self) -> &crate::editor::selection::SelectionModel<usize> {
        &self.selection
    }
    fn selection_bounds(&self) -> Option<Rect<Committed>> {
        self.layout_bounds.get()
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

    /// The SINGLE [`crate::editor::caret_edit::EditTarget`] every caret op on this field
    /// builds — click hit-test, drag-select, nav, and every edit share ONE
    /// target so their geometry can never drift apart. Single-line,
    /// STYLED, at the painted alignment origin (`PADDING` + horizontal
    /// align-offset). A masked field's cache says so
    /// ([`FieldParagraphCache::masks`](crate::field_paragraph_cache::FieldParagraphCache::masks)),
    /// so `place_at` places the caret at the end instead of hit-testing the
    /// bullet paragraph.
    fn edit_target<'a>(&'a self, caret: &'a Caret) -> crate::editor::caret_edit::EditTarget<'a, M> {
        let padding = self.resolved_padding();
        crate::editor::caret_edit::EditTarget {
            model: &self.model,
            caret,
            paragraph_cache: &self.paragraph_cache,
            single_line: true,
            styled: true,
            pad_left: padding.left + self.align_offset.get(),
            // w5-172 — the line box's top, as the paint body places the line.
            pad_top: line_top_for(
                self.caret_height.get(),
                padding,
                self.layout_bounds.get().map(|b| b.size.height),
            ),
        }
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> RichTextField<M> {
    /// Test-support: drive the production click hit-test (`place_caret_at`)
    /// against the prepared geometry (`layout_bounds` + `paragraph_cache` +
    /// the prepared alignment offset), returning whether the caret moved.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn place_caret_at_for_test(&self, pos: Point<Committed>) -> bool {
        self.place_caret_at(pos)
    }

    /// Test-support: the selection-highlight bounding rect in LOCAL
    /// (bounds-relative) coords, via the SAME production geometry the
    /// `CaretView` selection-rect resolver uses — so a witness can pin that the
    /// selection maps onto the DISPLAY byte range (not the model byte range). Requires geometry preparation (warm cache).
    /// Mirrors [`crate::TextField::selection_local_rect_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_local_rect_for_test(&self) -> Option<Rect<Local>> {
        let padding = self.resolved_padding();
        let caret_guard = self.caret.peek();
        let caret = caret_guard.as_ref()?;
        crate::editor::caret::selection_local_rect(
            &self.paragraph_cache,
            &self.model,
            caret,
            Point::new(
                padding.left + self.align_offset.get(),
                line_top_for(
                    self.caret_height.get(),
                    padding,
                    self.layout_bounds.get().map(|b| b.size.height),
                ),
            ),
        )
    }

    /// **C4 — click-to-position.** Build an [`crate::editor::caret_edit::EditTarget`] over
    /// this field's model / caret / paragraph-cache + geometry and delegate to
    /// the shared [`crate::editor::caret_edit::place_at`]. Returns `true` when the caret
    /// moved (the caller then calls [`EventCtx::damage_caret`]). Password fields
    /// place the caret at the end (inside `place_at`).
    fn place_caret_at(&self, pos: Point<Committed>) -> bool {
        let caret_guard = self.caret.peek();
        let Some(caret) = caret_guard.as_ref() else {
            return false;
        };
        let target = self.edit_target(caret);
        let moved = crate::editor::caret_edit::place_at(&target, pos, self.layout_bounds.get());
        if moved {
            self.pressed_caret.set(Some(
                self.model
                    .borrow_untracked()
                    .caret_pos_to_byte(caret.peek_position())
                    .0,
            ));
        }
        moved
    }

    /// **Real right-click correction menu.** Maps the window-local click
    /// `pos` to a model byte offset, reads the misspelled-range `Signal` to
    /// learn whether the click landed inside a misspelled word, and mounts a
    /// context menu via [`crate::ContextMenuWidget::open_at`] →
    /// `EventCtx::mount_popup`:
    ///
    /// - **inside a misspelled word:** the provider's suggestions (≤
    ///   [`crate::correction_menu::MAX_SUGGESTIONS`], each replacing the word via
    ///   the style-preserving [`StyledTextModel::replace_styled`] so the
    ///   replacement inherits the original span's style — CRATES.md:1124) +
    ///   "Add to Dictionary" + "Ignore" (the app store, else the OS), then the standard
    ///   Cut/Copy/Paste/Select-All rows;
    /// - **otherwise (or no provider):** EXACTLY the default editable-text menu
    ///   (a strict superset of the spell-less case — no regression).
    ///
    /// Returns `EventResult::Ignored` only when the widget opted out of a context
    /// menu entirely (`no_context_menu()`); otherwise `Handled`.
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
                spelling: !self.password && self.spell.enabled(),
                clipboard: correction_menu::live_rich_ctx,
            },
            || self.spell_rows(pos),
        )
    }

    /// Build the spell-specific menu rows for a right-click at `pos`, or `None`
    /// when the click is not inside a misspelled word (or no provider is
    /// installed). The suggestion-replacement closures capture `Rc` clones of the
    /// shared model + version Signal so each fires against the live widget state.
    ///
    /// # It must invert the geometry the painter drew
    ///
    /// This maps a click into the FIELD'S OWN text, so it reads
    /// [`crate::field_paragraph_cache::FieldParagraphCache::peek`] — the exact
    /// paragraph `paint` shaped — mirroring [`Self::place_caret_at`] (via
    /// `caret_edit::place_at`), which has always done this.
    ///
    /// It does NOT re-shape (`correction_menu::simple_para(&text,
    /// DEFAULT_FONT_SIZE)`): paint honours the cascade and shapes at
    /// [`Self::resolved_font_size`] — the cascaded size, with the accessibility
    /// `text_scale` applied — so a re-shape pinned to the constant would disagree
    /// by exactly that ratio and a right-click on a squiggled word would map into
    /// a DIFFERENT word. `simple_para` is also a single-style paragraph, while a
    /// `RichTextField`'s paint is an N-run `layout_styled` — a bold run advances
    /// differently, so the two geometries would drift for any styled document
    /// even at 14pt. The cached paragraph IS the styled one.
    /// `TextArea::misspelled_rows_at` follows the same reasoning.
    ///
    /// A cold cache (never painted) returns `None`: no geometry, no hit-test —
    /// the menu degrades to exactly the default editable rows. `layout_bounds` is
    /// also only set by paint, so the two `None` arms coincide.
    fn spell_rows(&self, pos: Point<Committed>) -> Option<correction_menu::SpellRows> {
        crate::editor::spell::model_rows_at(&self.actions, pos, |caret| {
            self.edit_document_factory()(caret)
        })
    }

    /// **C6 — caret-anchored insert.** Flatten the typed text single-line,
    /// then delegate to [`crate::editor::caret_edit::insert_at_caret`] (splice AT the
    /// caret / replace the active selection). Returns `true` when the model was
    /// mutated (the caller then calls [`EventCtx::damage_caret`]).
    ///
    /// The plain-text insert path inherits the surrounding run style
    /// (`StyledString` contract — `TextModel::replace` carries the run style at
    /// the insertion point), so typing inside a styled run preserves that style.
    /// No-caret fallback inserts the (flattened) text at the model END (pre-C6
    /// behavior), so the unregistered/standalone path still mutates + publishes.
    fn insert_at_caret(&self, text: &str) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Insert(text),
            true,
            self.max_length,
            || self.publish_observation(),
        )
    }

    /// **C6 — caret-anchored Backspace.** Delete the grapheme BEFORE the caret
    /// (or the active selection) and move the caret to the deletion point.
    /// Returns `true` when the model was mutated. The no-caret
    /// fallback deletes the model's last grapheme.
    fn backspace_at_caret(&self) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Backspace,
            true,
            self.max_length,
            || self.publish_observation(),
        )
    }

    /// **C6 — caret-anchored forward Delete.** Delete the grapheme AFTER the
    /// caret (or the active selection), leaving the caret put. Returns `true`
    /// when the model was mutated. No caret installed → no-op.
    fn delete_at_caret(&self) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Delete,
            true,
            self.max_length,
            || self.publish_observation(),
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
        // Enter — single-line SUBMIT — is intercepted UPSTREAM in
        // `Widget::handle` (where `ctx` is live) so the GAPS G82
        // `submit_focus` opt-in can call `EventCtx::release_focus`.
        // It never reaches this `ctx`-less handler.
        //
        // C6 — Backspace / forward-Delete are caret-anchored and intercepted
        // in `Widget::handle` (ctx live for `damage_caret`); they never
        // reach this `ctx`-less keyboard handler.
        let _ = key; // every key falls through — see above
        EventResult::Ignored
    }

    /// Toggle a boolean [`RichStyle`] attribute over the current caret
    /// selection. The toggle reads the attribute at the selection START and
    /// flips it (so re-applying an already-set attr clears it).
    fn toggle_style_attr(&self, attr: RunFormat) {
        // read_only — a Cmd+B / Cmd+I / Cmd+U style toggle mutates the run list
        // (an edit-producing USER input), so a read-only field blocks it. This
        // is the styled-widget extension of the read_only gate the plain
        // `TextField` has no analogue for. The programmatic handle doors
        // (`toggle_format`, `set_color`, …) stay live (trusted app edits, not
        // user input).
        if !self.editor_gate().permits_edit() {
            return;
        }
        self.apply_style_over_selection(RunEdit::Toggle(attr));
    }

    /// Apply one common request using the generic selection-START policy.
    fn apply_style_over_selection(&self, edit: RunEdit) {
        if crate::editor::styled_selection::apply(&self.model, self.caret.peek().as_ref(), edit) {
            self.publish_observation();
        }
    }

    // Cmd+C copy publishes plain text and the shared engine HTML payload.
    // C8 — Cmd+C copy, SELECTION-AWARE (native): copies exactly the
    // selected substring (plaintext); no selection → no-op. A
    // `password(true)` field never copies (secure-field clipboard contract;
    // pre-C8 this leaked the model plaintext).

    // C8 — Cmd+X cut, SELECTION-AWARE (native): copies the selected
    // substring then deletes exactly the selection (styled runs re-merge via
    // the model's own `replace`); no selection → no-op; password → no-op.

    // Cmd+V paste — the **styled** branch (p6-05a delta; p6-06 rich-HTML graft).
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
    // plain-text path: [`openapp_platform::Clipboard::get_text`] spliced at the caret
    // carrying the insertion-point run style (left-bias).
}

/// Programmatic-mutation handle for [`RichTextField`].
///
/// Returned by [`RichTextFieldBuilder::handle`] BEFORE `.build()`; survives
/// builder consumption. Wraps a shared `openapp_text::SharedTextModel<M>` clone of the widget's
/// bound model — mutations land on the same model the widget renders.
pub struct RichTextFieldHandle<M: StyledTextModel + 'static> {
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

impl<M: StyledTextModel + 'static> Clone for RichTextFieldHandle<M> {
    fn clone(&self) -> Self {
        RichTextFieldHandle {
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

impl<M: StyledTextModel + 'static> RichTextFieldHandle<M> {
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

    /// The byte range of the field's active IME composition (preedit), or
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
    /// The `signal → field` effect of [`rich_text_field_bound`]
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

    /// Select the full document (observable via [`Self::selection_signal`]).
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
    /// units — the field's [`TextModel::byte_to_caret_pos`] of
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

    /// **ONE-SHOT event: the widget was submitted** (Shift+Enter by default),
    /// fired with the text at submit time — the same event the builder's
    /// `submitted()` mints. Subscribe and keep the `Subscription` alive.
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

impl<M: StyledTextModel<Style = RichStyle> + 'static> RichTextFieldHandle<M> {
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
// Widget — incl. the P2.5 + P2.6 hidden hooks (cloned from TextField; bound
// on `Style = RichStyle` so it composes with the Renderable/Widget impls
// on the same bound, mirroring the TextField generic shape).
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel<Style = RichStyle> + 'static> openapp_widget::Sizable for RichTextField<M> {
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
impl<M: StyledTextModel + 'static> openapp_widget::Accessible for RichTextFieldBuilder<M> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> RichTextField<M> {
    fn apply_ax_selection(
        &self,
        anchor: openapp_a11y::AxTextPosition,
        focus: openapp_a11y::AxTextPosition,
    ) {
        if self.password {
            return;
        }
        let text = self.plaintext();
        let paragraph = self.ax_geometry_paragraph(&text);
        let selection = crate::text_ax::resolve_selection(
            &*self.model.borrow_untracked(),
            &text,
            paragraph.as_deref(),
            &[],
            anchor,
            focus,
        );
        selection.apply(self.caret.peek().as_ref());
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> Widget for RichTextField<M> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        crate::editor::accessibility::actions(target, !self.password, |anchor, focus| {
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
    /// focus-outline — a focus ring sits outside the field.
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
                self.spell.invalidate();
            })
        {
            return result;
        }

        if crate::editor::caret_edit::breaks_typing_run(e) {
            self.model.borrow_mut().break_typing_run();
        }

        // Card IG — disabled input gate. A `disabled(true)` field is inert to
        // ALL input. `is_focusable()` is false so the tab-ring /
        // auto-focus-fallback / auto-focus-at-mount never focus it, but a plain
        // click's own `request_focus` AND every mutating edit arm bypass
        // focusability, so short-circuit the whole dispatch here. `Ignored`
        // keeps a disabled control click-transparent to its container. `peek()`
        // reads the reactive flag without subscribing (event dispatch, not a
        // reactive scope).
        if !self.actions.gate.permits_input() {
            return EventResult::Ignored;
        }
        if let Some(result) = crate::editor::input::primary_paste(
            ctx,
            e,
            self.actions.gate.permits_edit() && !self.password,
            |text| {
                self.actions.gate.admit_non_ime(&self.model).is_ok()
                    && self
                        .actions
                        .gate
                        .admit_bytes(self.model.borrow_untracked().len().0, 0, text, true)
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
                !self.password,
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
                // frame. Guarded by the builder flag; a collapsed/empty field is
                // a no-op inside `select_all_content`.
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
                || {},
            ),
            UiEvent::MouseDown { .. } | UiEvent::MouseUp { .. } => EventResult::Handled,
            // C6 — caret-anchored insert. Intercepted HERE (ctx live for
            // `damage_caret`); the typed text is flattened single-line (D7) then
            // spliced AT the caret, replacing the END-anchored `len..len` append.

            // C6 — caret-anchored Backspace / forward-Delete (ctx live);
            // `handle_key_down` keeps the Enter/style/shortcut/Cmd arms.

            // C5 — keyboard caret navigation (single-line styled field).
            // Intercepted here (where `ctx` is live) so the move can call
            // `ctx.damage_caret()`; `handle_key_down` keeps the edit/style/shortcut
            // arms. Single-line: Home/End/Cmd+arrow are doc bounds, ArrowUp/Down
            // move nothing (and so bubble — `single_line_nav_result`), Alt+arrow
            // word, plain Left/Right grapheme.

            // Enter — single-line SUBMIT, intercepted HERE (ctx live) so the
            // GAPS G82 `submit_focus` opt-in can reach
            // `EventCtx::release_focus`. Mirrors `TextField`'s Enter arm,
            // including the `submit_key` policy (default Shift+Enter).
            UiEvent::KeyDown {
                key: Key::Enter,
                modifiers,
                ..
            } => {
                if !crate::editor::caret_edit::field_enter_submits(
                    self.submit_key.peek(),
                    modifiers.shift,
                ) {
                    return EventResult::Ignored;
                }
                // Owner ruling #1: fire the `submitted` one-shot (delivered at
                // the flush) with the text at submit time.
                crate::editor::caret_edit::submit(
                    ctx,
                    &self.submitted,
                    self.plaintext(),
                    self.caret.peek().as_ref(),
                    self.submit_focus.peek(),
                );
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

    /// A `disabled` field is NOT focusable (native contract: greyed
    /// out, no focus / keyboard / IME / selection). A `read_only` field stays
    /// focusable (still selectable + copyable). `peek()` is a non-subscribing
    /// read — this is a focus-system query, not a reactive scope.
    fn is_focusable(&self) -> bool {
        self.actions.gate.permits_input()
    }

    /// The framework IME model path (pre-edit + commit) is INERT for a
    /// `read_only` field (stays focusable / selectable / copyable, but IME must
    /// not collapse its selection / move its caret / bump its version) and for a
    /// `disabled` field (inert to ALL input; defense-in-depth for a
    /// programmatically-focused disabled field). Read by
    /// `Runtime::focused_is_ime_model_target`.
    fn accepts_text_input(&self) -> bool {
        self.actions.gate.permits_edit()
    }

    /// **Secure-input gate — the SECURE (`password(true)`) IME contract**, the
    /// `RichTextField` sibling of `TextField::secure_text_input`. A masked field
    /// masks its glyphs, refuses copy/cut, and is excluded from find; this
    /// extends that to the OS IME seam, so the runtime disables the OS IME
    /// (`set_ime_allowed(false)`, the `NSSecureTextField` analogue), stores no
    /// preedit, and anchors no candidate window over a password. See
    /// [`Widget::secure_text_input`].
    fn secure_text_input(&self) -> bool {
        self.password
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "RichTextField"
    }

    /// The connected-tree measure closure. `theme` used to be `_theme` —
    /// ignored — reserving a box off the hardcoded constant while the ink grew.
    /// The size is resolved EAGERLY here (the closure is `'static` and cannot
    /// borrow `self`) through the SAME `RichTextField::resolved_font_size`
    /// the live `Renderable::layout` uses, so the two cannot drift.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.stamp_stock_padding(&theme.spacing);
        self.stamp_display_fold(theme);
        let _ = self.observation.publication.render_revision_signal().get();
        let padding = self.content_insets().edges();
        let resolved =
            crate::typography::editor_cascade(theme, &self.slots, openapp_paint::TextKind::Label);
        let line_box = self.line_box(&resolved, resolved.font_size);
        let base =
            crate::typography::editor_text_style(&resolved, Color::default(), Self::EDITOR_SHAPE);
        let options = self.paragraph_options(&resolved);
        let map = self.paragraph_cache.display_map(&self.model);
        let hint_text = self.placeholder.get();
        let hint = self.paragraph_cache.placeholder_display(&hint_text);
        let paragraph = if map.display().is_empty() {
            crate::field_paragraph_cache::shape_single_line(
                &hint,
                &base,
                options,
                crate::typography::MEASURE_FALLBACK,
            )
        } else if self.password {
            crate::field_paragraph_cache::shape_single_line(
                map.display(),
                &base,
                options,
                crate::typography::MEASURE_FALLBACK,
            )
        } else if !map.is_identity() {
            let model = self.model.borrow_untracked();
            let items = crate::rich_text_area::display_styled_items(&*model, &map);
            self.layout_engine.layout_styled_items_with_options(
                &items,
                &base,
                f32::INFINITY,
                options,
                crate::typography::MEASURE_FALLBACK,
            )
        } else {
            let model = self.model.borrow_untracked();
            self.layout_engine.layout_styled_with_options(
                &*model,
                &base,
                f32::INFINITY,
                options,
                crate::typography::MEASURE_FALLBACK,
            )
        };
        Some(Box::new(move |input| {
            let preferred = Self::intrinsic(input.width, line_box, padding);
            // U5-17: the baseline sits in the box the solve assigns (a known
            // height); the measured size stays the natural one.
            let placed_height = input.height.unwrap_or(preferred.height);
            let placed = Size {
                width: preferred.width,
                height: placed_height,
            };
            let edges = openapp_geo::ContentInsets::new(padding)
                .bounded(placed)
                .edges();
            let line = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0,
                line_top_for(line_box, edges, Some(placed.height)),
                openapp_paint::Paragraph::intrinsic_size(&paragraph).width,
                line_box,
            );
            let origin = openapp_paint::ParagraphPlacement::origin_in(
                &paragraph,
                line,
                openapp_paint::TextBox::CapBand,
                openapp_geo::Alignment::CenterLeft,
            )
            .y;
            openapp_widget::Measured::new(preferred).with_first_baseline(
                openapp_paint::Paragraph::first_baseline(&paragraph)
                    .map(|baseline| origin + baseline),
            )
        }))
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        self.actions.gate.attach_mounted(mount);
        mount.publish_id(&self.widget_id_cell);
        self.mounted.set(Some(mount.mounted_node()));
        mount.scroll_viewport(crate::editor::field_scroll::viewport(
            &self.scroll,
            Self::prepare_text_geometry,
            |field: &Self| field.prepared_geometry.peek(),
            |field: &Self, ctx| crate::editor::reveal::field_target(ctx, &field.caret_follow),
        ));

        *self.actions.repaint.borrow_mut() = Some(mount.repaint_handle());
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

    /// A `password(true)` rich field is the framework's
    /// SECURE rich input; it is [`Excluded`] from ⌘F page-scope find BY DEFAULT
    /// so a page-wide search can never surface its redacted content. An
    /// `exclude_from_find()` field (`register_as_findable == false`) is likewise
    /// [`Excluded`] — skipped by BOTH the precise walk (its `as_findable` is
    /// already `None`) AND the accessible-text fallback. Every other rich field
    /// now participates via its PRECISE byte-range path, mirroring
    /// `TextField` / `RichTextArea`.
    ///
    /// [`Excluded`]: openapp_widget::FindParticipation::Excluded
    fn find_participation(&self) -> openapp_widget::FindParticipation {
        if self.password || !self.register_as_findable {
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
        Some(crate::editor::accessibility::node(
            openapp_a11y::AxRole::TextField,
            self.ax_value(),
            self.placeholder.peek(),
            &self.actions.gate,
        ))
    }

    /// Browse-mode TEXT SEMANTICS (a11y-airtight) — ONE [`AxTextRun`](openapp_a11y::AxTextRun) over the
    /// field content + live caret/selection, mirroring [`crate::TextField`]. A
    /// RichTextField's styling is DISPLAY-only, so the run carries the model
    /// plaintext (identical to the node `value` for a non-secure field).
    ///
    /// **Secure-field contract:** a `password(true)` rich field returns `None` —
    /// no runs, so the redacted content never enters the AX tree (nor its
    /// geometry).
    ///
    /// **Pixel geometry (magnifier / Voice-Control caret tracking).** The single
    /// run carries `bounds` + per-character `character_positions` / `widths` read
    /// off the LAST-PAINTED cached paragraph (`Self::ax_geometry_paragraph`),
    /// degrading to a geometry-less run before first paint, for a `text_transform`
    /// field, or for a `'\n'`-bearing (multi-run, one visual line) field — the
    /// [`crate::TextField`] contract.
    fn accessibility_text(&self) -> Option<openapp_widget::AxTextContent> {
        let padding = self.resolved_padding();
        if self.password {
            return None;
        }
        let text = self.plaintext();
        let para = self.ax_geometry_paragraph(&text);
        let rtl_base = crate::text_ax::ax_base_rtl(&text, para.as_deref());
        // A pathological `'\n'` in a single-line field: only its first line
        // has one visual line of geometry.
        let line0_end = text.find('\n').map_or(text.len(), |i| i + 1);
        // Widget-local text-draw origin: `bounds.origin.x + PADDING.left +
        // align_offset` / `+ PADDING.top` (h-scroll folded into `align_offset`).
        let base_x = padding.left + self.align_offset.get();
        let base_y = line_top_for(
            self.caret_height.get(),
            padding,
            self.layout_bounds.get().map(|b| b.size.height),
        );
        Some(crate::editor::accessibility::content(
            &self.model,
            &self.caret,
            &text,
            &crate::text_ax::ax_run_spans(&text, rtl_base),
            crate::editor::accessibility::TextGeometry {
                paragraph: para.as_deref(),
                origin: Point::new(base_x, base_y),
                viewport_height: None,
                byte_limit: line0_end,
            },
        ))
    }
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> openapp_widget::__private::WidgetProbes
    for RichTextField<M>
{
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Free helpers — caret / selection geometry through the display map
// ─────────────────────────────────────────────────────────────────────────

/// **The line box's top** inside a rich field of content
/// `padding` (already bounded to the box), for a line box `line_box` tall: the
/// closed-field row's room sits evenly above and below the line, never more
/// room than the content box (`box_height` − `padding`) holds beyond the line
/// — an oversized padding leaves the line at the padding's edge, inside the
/// box. Every vertical site (caret, selection, hit-test, correction menu, AX
/// geometry) reads the line here, as the paint body places it.
fn line_top_for(line_box: f32, padding: Insets, box_height: Option<f32>) -> f32 {
    let room = box_height.map_or(row_room(line_box), |h| {
        row_room(line_box).min((h - padding.top - padding.bottom - line_box).max(0.0))
    });
    padding.top + room * 0.5
}

/// The closed-field row's room around a `line_box` line,
/// against the rich field's stock content insets (its padding; the border
/// paints inside it).
fn row_room(line_box: f32) -> f32 {
    crate::field_chrome::row_room(line_box, crate::field_chrome::stock_padding_vertical())
}

impl<M: StyledTextModel<Style = RichStyle> + 'static> crate::editor::binding::BoundText
    for RichTextFieldHandle<M>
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
    for RichTextField<M>
{
    const SINGLE_LINE: bool = true;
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
        self.caret_nav_scroll_band()
    }
}

#[cfg(test)]
mod w601_local_origin_controls {
    use super::*;

    #[test]
    fn prepared_paragraph_moves_with_owner_without_reshaping() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let mut widget = rich_text_field(openapp_text::StyledString::with_text(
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
    for RichTextFieldBuilder<M>
{
    fn configure_spell(&mut self, config: crate::SpellcheckConfig) {
        self.spellcheck = config;
    }
}

// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Bound for RichTextField<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Bound for RichTextFieldBuilder<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Attach
    for RichTextFieldBuilder<M>
{
    type Attached = Self;
    fn attach_context_menu(self, choice: crate::editor::caret_edit::ContextMenuChoice) -> Self {
        self.context_menu_binding.set_choice(choice);
        self
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Bound for RichTextFieldHandle<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_owner.upgrade().map_or_else(
            || Rc::clone(&self.context_menu_activated),
            |owner| owner.observe_activated(),
        )
    }
}
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Facade
    for RichTextFieldBuilder<M>
{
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
impl<M: StyledTextModel + 'static> crate::context_menu::binding::Facade for RichTextFieldHandle<M> {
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

crate::context_menu::impl_context_menu_facade!(RichTextFieldBuilder, StyledTextModel);
crate::context_menu::impl_context_menu_facade!(RichTextFieldHandle, StyledTextModel);
