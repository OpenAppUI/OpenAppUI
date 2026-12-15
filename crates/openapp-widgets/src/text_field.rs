//! [`TextField`] — a single-line plain-text editor.
//!
//! The field edits a [`TextModel`] (the source of truth for editable text):
//! pass an [`openapp_text::EditHistory<openapp_text::GapBuffer>`][edit_history]
//! for undo, a bare `String` for a display-only stub, or start from a
//! `Signal<String>` with [`text_field_bound`], which keeps the signal and the
//! field in step both ways.
//!
//! The field registers its own model, caret and IME state when it mounts, so
//! typing, IME composition, undo / redo, find-and-replace and the default
//! Cut / Copy / Paste / Select All context menu all reach the same model.
//!
//! # Programmatic access
//!
//! [`TextFieldBuilder::handle`] returns a [`TextFieldHandle`] that shares the
//! field's model. Code elsewhere in the app — a Clear button's `clicked()`
//! subscription, for example — reads and edits the text through it (`text`,
//! `length`, `replace`, `set_text`, `clear`, `caret`, `select_all`, …) and
//! observes the field through its signals and events. A handle outlives the
//! widget: after the field drops, the handle keeps the model alive and its
//! edits still succeed, but no longer drive a visible widget.
//!
//! [edit_history]: openapp_text::EditHistory

use openapp_signals::SignalBinding;
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::SignalSetFallback as _;

use crate::editor::{EditorCore, PreparedEditor};
#[cfg(test)]
use crate::WidgetContextMenu as _;
use openapp_widget::EditorInkStyle;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, Modifiers, MouseButton};

// Canonical optional Caret uses the shared-payload fallback writer for a
// `Signal<Option<Caret>>`; `Caret` is not `Debug`, so the write resolves to
// the fallback `set` (no value payload) rather than the inherent method.
use openapp_signals::{EffectHandle, Event, Signal};

use openapp_style::{
    AccessibilityPreferences, PseudoStates, Style, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_text::{BytePos, Caret, EditHistory, LaidOutParagraph, TextError, TextModel};
#[cfg(any(test, feature = "__test-support"))]
use openapp_widget::TextModelToken;
use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

use crate::context_menu::ContextMenuSource;
use crate::correction_menu;
use crate::vertical_align::VerticalAlign;

// ─────────────────────────────────────────────────────────────────────────
// Internal: ContextMenuChoice
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// TextField
// ─────────────────────────────────────────────────────────────────────────

/// The crate-internal synchronous Enter hook ([`TextFieldBuilder::submit_hook`]).
type SubmitHook = Rc<dyn Fn(&str)>;

/// Single-line plain-text editor.
///
/// Binds to `M: TextModel + 'static` (use [`text_field_bound`] to start from
/// a `Signal<String>`). Wires the framework's default Cut/Copy/Paste/Select
/// All right-click menu; opt out via `.no_context_menu()`. IME composition
/// works out of the box: the field registers its model with the window's IME
/// dispatcher through the [`openapp_widget::EditorMount::ime`] hook.
///
/// # Keyboard: Enter, Escape, and the blur seam
///
/// **Submitting.** By default Shift+Enter submits: it fires
/// [`TextFieldBuilder::submitted`] with the current text. A plain Enter is
/// ignored by the field and bubbles to an enclosing default action. Opt in
/// to Enter-to-submit with [`TextFieldBuilder::submit_key`]`(SubmitKey::Enter)`
/// (a login field, a chat composer). No keystroke inserts a newline — the
/// field is single-line. Submitting keeps keyboard focus in the field, as a
/// web `<input>` and an AppKit `NSTextField` do, so a submit does NOT fire
/// [`blurred`](TextFieldBuilder::blurred).
///
/// **Escape** is deliberately reported [`EventResult::Ignored`] by the
/// field. This is a policy, not an oversight: a single-line field has no
/// intrinsic "cancel" action, so leaving Escape unhandled lets it BUBBLE
/// to ancestor widgets — an enclosing [`crate::Container::keys`] claim, a
/// modal dialog's dismiss, or (when a find bar is up) the runtime's
/// find-bar Esc chrome. Consumers that want revert-on-Escape for an
/// inline editor wrap the field in a `Container::keys(..)` claim and act on the
/// bubbled Escape. This behavior is stable API — do not rely on the field
/// consuming Escape.
///
/// **Blur.** [`blurred`](TextFieldBuilder::blurred) fires once each time
/// the field loses keyboard focus inside its window (click-away, Tab-away, a
/// programmatic focus change, or its removal) with the field's current text;
/// a window deactivation does not fire it, since the field keeps the window's
/// focus. It is the
/// direct, single-writer form of watching the falling edge of
/// [`TextFieldHandle::has_focus_signal`]. Submitting does not blur, so a
/// submit-then-focus-loss sequence fires `submitted` once and then
/// `blurred` once — never a double `blurred`.
///
/// # Reactivity
///
/// `TextField`'s [`Renderable::paint`] reads the bound model's content
/// via [`TextModel::text_slice`], the Caret's `position()` Signal, and
/// (when present) the Caret's selection range. Mutations to the model
/// bump an internal `version: Signal<u64>` cell that drives the
/// repaint scheduler — every keystroke produces exactly one
/// `signal::set` event.
///
/// # Password mode
///
/// `.password(true)` causes the visible glyph stream to be replaced
/// with `•` (U+2022 BULLET) per grapheme cluster — NOT per byte and
/// NOT per code-point — so a Finnish-flag emoji (`🇫🇮`, 2 codepoints,
/// 1 grapheme) renders as exactly one bullet. The accessibility value
/// applies the same redaction: screen readers read the bullet count, never
/// the plaintext.
///
/// # Appearance
///
/// [`text_field`] leaves style slots unset at construction. Paint resolves
/// those slots against the active frame's text-field palette, so the control
/// follows the current light/dark theme. The active focus/disabled cascade
/// applies over that palette. Override properties through
/// [`openapp_widget::Styled`] or the builder's style/state methods.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct TextField<M: TextModel + 'static> {
    actions: Rc<crate::editor::ModelEditor<M>>,
    text_kind: openapp_paint::TextKind,
    sizing: openapp_widget::LayoutStyle,
    /// Shared-ownership wrapper around the bound text model.
    ///
    /// **Shared model.** The model lives in `openapp_text::SharedTextModel<M>`
    /// (registration with the per-window [`openapp_widget::TextModelRegistry`]
    /// does not drain it, so keystroke handlers always see it):
    /// 1. The widget keeps its own clone for read/mutate paths
    ///    (`Findable::replace`, `do_copy/cut/paste`, `try_undo`,
    ///    keyboard handlers, paint).
    /// 2. The optional [`TextFieldHandle`] returned by
    ///    [`TextFieldBuilder::handle`] holds a clone, sharing model
    ///    state with the widget for programmatic mutation from user
    ///    event handlers.
    /// 3. Registration with the arena's [`openapp_widget::TextModelRegistry`] clones
    ///    the Rc into a [`crate::editor::ime::SharedModelAdapter`] adapter that delegates the
    ///    [`TextModel`] trait methods through the same `RefCell`. The
    ///    IME dispatcher and the registered adapter operate on
    ///    the same underlying model the widget + handle observe.
    ///
    /// **RefCell discipline.** Every borrow path in this widget
    /// (`replace_for_findable`, `begin/commit_undo_transaction_for_findable`,
    /// `do_copy/cut/paste`, `try_undo`, `handle_text_input`,
    /// `handle_key_down`'s Backspace) borrows synchronously and drops
    /// the borrow before any further widget call or event dispatch
    /// — no nested `borrow_mut` panics. The IME path mutates via
    /// the registry's adapter; the adapter takes its own borrow scoped
    /// to the trait-method call. Findable's begin/commit transaction
    /// pair takes separate scoped borrows (one per
    /// `begin/commit_undo_transaction_for_findable` invocation); the
    /// transaction state lives inside the EditHistory itself across calls.
    model: openapp_text::SharedTextModel<M>,
    /// The arena-issued `TextModelToken` after registration, or
    /// `TextModelToken(0)` (sentinel) before. Self-registered via
    /// `arena.register_ime_text_model` in `mount` (the IME
    /// dispatcher's target gate).
    /// The arena-issued `TextModelId`, or `None` pre-registration.
    /// `Caret` is rebound at registration time.
    #[allow(dead_code)]
    /// Mount-bound identity publication — bound by [`openapp_widget::MountCtx::publish_id`]
    /// after [`openapp_widget::WidgetArena::insert_dyn`] mints the canonical
    /// id. Cloned into [`TextFieldHandle`] so user code's
    /// `handle.widget_id()` returns the real id post-insertion.
    widget_id_cell: openapp_widget::IdPublication,
    /// Caret + selection state. `Signal<Option<Caret>>` so
    /// registration can install a `Caret::new(model_id)` after
    /// the lazy hook fires; tests that bypass the hook (e.g.
    /// the password test #13) install the Caret directly via
    /// [`Self::install_caret_for_test`]. The Rc clone is shared with
    /// any [`TextFieldHandle`] obtained via [`TextFieldBuilder::handle`]
    /// so `handle.caret()` observes the same state.
    caret: Signal<Option<Caret>>,
    primary_selection: RefCell<Option<String>>,

    /// The spell-check pass driver — the installed provider, the
    /// squiggle spans the overlay paints, the generation guard, and the worker
    /// round-trip that lands a pass back on the main thread. Shared (`Rc`) with
    /// the handle so a handle-driven edit re-scans exactly like typing does.
    spell: Rc<crate::spell_runner::SpellRunner>,
    /// Read-only handle to the runtime's committed layout bounds.
    /// Shared with event, caret and accessibility consumers; paint never writes it.
    layout_bounds: Rc<openapp_widget::GeometryBounds>,
    prepared_geometry: Rc<openapp_widget::PreparedGeometry<PreparedEditor>>,

    /// **C7 — drag-select in-flight flag.** Set `true` on a Left `MouseDown`
    /// (which anchors a collapsed caret at the hit byte), read by `MouseMove`
    /// (extend the selection to the moved point only while the button is held —
    /// `UiEvent::MouseMove` carries no button state), cleared on `MouseUp`.
    /// `Cell` so the immutable `Widget::handle(&self, ...)` body can toggle
    /// it without interior `RefCell` ceremony.
    selection: crate::editor::selection::SelectionModel<usize>,
    /// **C8 — multi-click gesture state.** The granularity the in-flight drag
    /// extends by (`Word` after a double-click, `Line` after a triple, `Char`
    /// for a plain drag) + the gesture's ORIGIN unit in model bytes — the
    /// clicked word/line a granular drag never deselects (native macOS
    /// drag-by-word/line).
    /// **Click tolerance**: a press released inside it is a click
    /// and never extends — see [`crate::editor::selection::ClickTolerance`].

    // ── Builder-set configuration (immutable once built) ─────────────
    /// Placeholder ghost-text shown when the model is empty. Reactive
    /// and read at geometry preparation, so a live language change
    /// re-shapes it.
    placeholder: MaybeSignal<String>,
    paragraph_decorations: MaybeSignal<Option<openapp_paint::ParagraphDecorations>>,
    /// Password redaction mode — `•` per grapheme cluster.
    password: bool,
    /// **Max user-visible length**, counted in GRAPHEME CLUSTERS
    /// ([`TextFieldBuilder::max_length`]). `None` (default) = no limit. Caps
    /// USER input (typing/paste) at the [`Self::insert_at_caret`] chokepoint;
    /// programmatic handle edits are UNcapped (mirrors HTML `maxlength`).
    max_length: Option<usize>,
    /// **Spell-check opt-out** ([`TextFieldBuilder::spellcheck`]). Default
    /// `true`. `false` gates BOTH the squiggle pass ([`Self::run_spellcheck_pass`]
    /// early-returns) AND the correction-menu spell rows, joining the existing
    /// `password` gate. FEATURE-FREE: the field + builder always exist even
    /// without `--features spellcheck`.

    /// Right-click context menu (or `None` to opt out).
    context_menu: Option<Box<dyn ContextMenuSource>>,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// **ONE-SHOT: the field was submitted** (with the keystroke
    /// `submit_key` names), fired with the text at submit time. A
    /// lazily-minted `Event<String>` slot shared (`Rc`) with the
    /// builder + every [`TextFieldHandle`]; minted by
    /// [`TextFieldBuilder::submitted`] / [`TextFieldHandle::submitted`].
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    /// The `blurred` one-shot slot — see
    /// [`TextFieldBuilder::blurred`].
    blurred: Rc<crate::lazy_event::LazyEvent<String>>,
    /// Crate-internal synchronous Enter hook ([`TextFieldBuilder::submit_hook`]).
    submit_hook: Option<SubmitHook>,
    /// Reactive focus policy applied by the shared submission operation.
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,

    /// whether this field registers itself in the
    /// `FindableRegistry` the ⌘F find-target tracker consults. Default
    /// `true` (every `TextField` is Findable, as before). Set `false`
    /// via [`TextFieldBuilder::exclude_from_find`] so the find bar's OWN
    /// search + replace inputs are invisible to the focus-drain and never
    /// clobber `find_target_id` onto themselves. Read ONLY in
    /// [`Widget::register_findable`] below: `false` short-circuits the
    /// override to `None`, so the arena registers nothing for the field.
    register_as_findable: bool,
    /// Current model-byte FindBar match. Its subscribed paint read owns damage.
    find_highlight: Signal<Option<core::ops::Range<usize>>>,
    /// Tracks whether [`openapp_widget::EditorMount::ime`] has
    /// fired. Used as an idempotency guard against repeated insertion
    /// (the production path never re-inserts a widget; defensive only).
    /// **Importantly, this flag is NOT used to gate keystroke paths**
    /// — keystrokes always mutate the shared `openapp_text::SharedTextModel<M>` model
    /// regardless of registration state.

    /// **Style slots** — the ONE [`StyleSlots`] carrier. Each slot is
    /// `Option<Style>`; an unset
    /// slot falls back at paint time to the resolved frame palette
    /// (`StyleSlots::from_text_field_palette(ctx.app_theme().text_field)`) via
    /// [`openapp_style::resolve_style_slots`], so a field overriding only
    /// `base` (or only `focus`) keeps a scope/theme-coherent remainder (dark
    /// mode stays coherent). [`StyleSlots::any_explicit`] answers per-slot
    /// presence. Set via the
    /// [`Styleable`] builders on [`TextFieldBuilder`]; the text-family widgets
    /// only ever resolve `base` / `focus` / `disabled` (their `PseudoStates`
    /// hardcode `hover = false` / `active = false`, so those slots are
    /// rejected). The property builders write the same base slot: every
    /// declared field, typography and chrome alike,
    /// reaches paint and measure through the one resolver.
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach (armed + last painted ring)
    /// `paint_overflow` reads, so partial repaint draws AND erases the ring.
    effects: openapp_widget::SurfacePaintState,

    /// **auto-focus-on-mount** ([`TextFieldBuilder::auto_focus`]). When `true`
    /// the field self-registers its canonical id via
    /// [`openapp_widget::WidgetArena::register_initial_focus`] in
    /// [`Widget::mount`]; the owning runtime grabs focus to it
    /// EXACTLY ONCE at the tail of the first layout pass. Default `false`.
    auto_focus: bool,
    /// **select-all-on-focus** ([`TextFieldBuilder::select_all_on_focus`]). When
    /// `true` the field selects its entire content on each `FocusGained`
    /// (native "tab into a field selects it" behavior). Default `false`.
    select_all_on_focus: bool,
    /// The editor-ink part (caret, selection and find inks); see
    /// [`TextFieldBuilder::ink_style`].
    ink_style: openapp_widget::EditorInkStyle,
    /// **caret-to-end-on-focus** ([`TextFieldBuilder::caret_to_end_on_focus`]).
    /// When `true` the field places its (collapsed) caret at the END of the
    /// content on each `FocusGained` — the Excel edit-from-value convention (F2 /
    /// double-click seeds the caret past the existing text). Mutually exclusive
    /// with [`Self::select_all_on_focus`] (select-all wins if both are set).
    /// Default `false`.
    caret_to_end_on_focus: bool,
    /// **wants-tab** ([`TextFieldBuilder::wants_tab`]). When `true` the field's
    /// [`Widget::wants_tab`] returns `true`, so a bare Tab is delivered to this
    /// field's dispatch path (and BUBBLES to an ancestor if this field ignores
    /// it) instead of being consumed by the runtime's focus-cycle. Default
    /// `false` (a plain field lets Tab cycle focus). The in-cell grid editor sets
    /// it so Tab bubbles to the editor host as a commit key.
    wants_tab: bool,
    key_claim: MaybeSignal<crate::KeyClaim>,
    claimed_keys: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,

    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). The LAYOUT reads the PRODUCED
    /// DISABLED bit through it (own input OR a disabled ancestor), so a
    /// disabled rung that changes the border / padding re-measures the box
    /// when an ancestor disables it. `None` until mounted (the own input then).
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,

    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// Crate-internal chrome suppression for composite hosts (see the
    /// builder's `chromeless`): `true` ⇒ the paint body skips the background
    /// pill + resting border (the host paints the chrome).
    chromeless: bool,
    /// Shared observation Signal bundle. Cloned from the
    /// builder so any [`TextFieldHandle`] minted before `.build()`
    /// observes the same Signals. Written by the widget body on
    /// every model mutation (`bump_version` helper) and on focus
    /// events.
    observation: Rc<crate::editor::observation::EditorObservation>,

    /// **Stage B (caret-blink cost-completion)** — per-field cached
    /// `LaidOutParagraph` so a focus-gated caret-blink repaint (which
    /// damages only the caret sliver) is a cache HIT, not a fresh
    /// `from_simple_string` shape. Keyed on the displayed text + resolved
    /// color (the only inputs `from_simple_string` consumes besides the
    /// constant font size). See [`crate::field_paragraph_cache`].
    ///
    /// `Rc`-wrapped (C2) so the `CaretView::local_rect` resolver registered in
    /// `mount` — a `'static` closure that cannot borrow `&self`
    /// — can read the SAME cached paragraph the painter drew (one source of
    /// truth between the drawn ink, the IME candidate-window publisher, and the
    /// blink-damaged sliver).
    /// `FieldParagraphCache` is interior-mutable (`RefCell`), so the shared
    /// `Rc` `&self` access from paint and the closure is sound.
    paragraph_cache: Rc<crate::field_paragraph_cache::FieldParagraphCache>,

    /// The caret-bar height the PAINT path last drew
    /// (the field's line box), stamped every paint frame.
    ///
    /// `Rc<Cell<f32>>` for the same reason `paragraph_cache` is `Rc`: the
    /// `CaretView::local_rect` resolver registered in `mount` is
    /// a `'static` closure that cannot borrow `&self`, has no theme, and so
    /// cannot re-resolve the size. Reading the stamp keeps the drawn caret and
    /// the blink-damage sliver ONE geometry — a diverging height leaves stale
    /// caret pixels under partial repaint. Seeded with the `DEFAULT_FONT_SIZE`
    /// line box, which is what a cold (un-painted) field would have drawn.
    caret_height: Rc<Cell<f32>>,
    /// The NET horizontal text-origin shift the PAINT path last applied — the
    /// single value added to `PADDING.left` at EVERY x-site (paint origin, caret
    /// x, selection, hit-test, IME anchor) so the ink, caret, selection and click
    /// all move together.
    ///
    /// It folds TWO contributions, which never both fire (a fitting line has no
    /// overflow to scroll; an overflowing line has zero alignment slack):
    ///
    /// * the single-line **alignment offset** (`>= 0`, shifts RIGHT) —
    ///   [`crate::field_paragraph_cache::single_line_align_offset`], which
    ///   positions SHORT text against `align` + the BiDi base direction; and
    /// * the horizontal **scroll-to-caret** amount (`<= 0`, shifts LEFT) — the
    ///   [`Self::scroll`] magnitude negated, which keeps the caret inside
    ///   the content box when the line OVERFLOWS.
    ///
    /// Stamped as `align - scroll` every paint frame. Because every x-site reads
    /// THIS one value, folding the scroll in here threads it through all of them
    /// with no risk of a missed site (a missed x-site would drift the caret off
    /// the ink).
    ///
    /// `Rc<Cell<f32>>` for the same reason `caret_height` is: the
    /// `CaretView::local_rect` resolver is a `'static` closure with no theme /
    /// bounds and cannot recompute the offset; reading the paint-stamp keeps the
    /// drawn caret, the blink-damage sliver and the IME anchor on the SAME
    /// geometry. Seeded `0.0` (a cold field, and every fitting LTR/Start field,
    /// draws at `PADDING.left` with no offset — byte-identical to pre-fix).
    align_offset: Rc<Cell<f32>>,
    /// The single-line **horizontal scroll offset** (`>= 0`, logical px) — how
    /// far the overflowing content is scrolled LEFT to keep the caret inside the
    /// content box. Persists across paint frames so the view only moves the
    /// minimum needed to reveal the caret (a keystroke in the middle of visible
    /// text does not recenter). Folded (negated) into [`Self::align_offset`] each
    /// paint; kept as its own cell only so the incremental keep-caret-in-view
    /// clamp can read the PREVIOUS frame's scroll. `0` whenever the line fits
    /// (then the alignment offset alone governs — byte-identical to pre-fix).
    scroll: openapp_widget::ScrollController,
    mounted: Rc<Cell<Option<openapp_widget::MountedNode>>>,
    caret_follow: Signal<Option<Rect<openapp_geo::space::Content>>>,
    pressed_caret: Cell<Option<usize>>,
    /// **Vertical placement of the line** inside a box taller than one row
    /// ([`TextFieldBuilder::vertical_align`]). Default [`VerticalAlign::Top`] —
    /// the historical `PADDING.top`-anchored ink. A `TextField`'s
    /// `Renderable::layout` returns a one-row intrinsic height, but a parent can
    /// stretch the box (a fixed-height row, a taller sibling); `Center` / `Bottom`
    /// then place the single line within the padded content box instead of
    /// pinning it to the top.
    vertical_align: VerticalAlign,
    /// The vertical origin offset the PAINT path last resolved — the y at which
    /// the line's top edge sits, in `bounds`-relative coords (INCLUDING the top
    /// padding). The vertical sibling of [`Self::align_offset`]: stamped every
    /// paint frame and read by every vertical x-site (paint origin, caret y,
    /// selection, hit-test, IME anchor) so they all track the drawn line.
    ///
    /// `Rc<Cell<f32>>` for the same reason [`Self::align_offset`] is: the
    /// `'static` `CaretView` resolvers cannot borrow `&self` / recompute it.
    /// Seeded with the stock padding's `top` — the [`VerticalAlign::Top`] default, so a
    /// cold (un-painted) `Top` field is byte-identical to before this field
    /// existed.
    v_align_offset: Rc<Cell<f32>>,
    /// Owns the two-way `Signal<String>` binding effect installed by
    /// [`text_field_bound`], so the reactive `signal → field` subscription is
    /// disposed exactly when this widget drops (dropping the [`EffectHandle`]
    /// unsubscribes the effect). `None` for the plain [`text_field`]
    /// constructor. The leading underscore marks it as a lifetime-owner: it is
    /// never read, only held.
    _bound_effects: Vec<EffectHandle>,
}

// ─────────────────────────────────────────────────────────────────────────
// TextFieldBuilder
// ─────────────────────────────────────────────────────────────────────────

/// Fluent builder for [`TextField`]. Returned by [`text_field`]; chain
/// builder methods, then call [`Self::build`] to obtain the widget.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct TextFieldBuilder<M: TextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    text_kind: openapp_paint::TextKind,
    /// Shared model — set at construction by [`text_field`] and
    /// cloned into the resulting widget at [`Self::build`] time.
    /// Stored as `openapp_text::SharedTextModel<M>` (rather than `Option<Box<M>>`) so
    /// [`Self::handle`] can clone the same reference into a
    /// [`TextFieldHandle`] BEFORE `.build()` consumes the builder.
    model: openapp_text::SharedTextModel<M>,
    /// Mount-bound identity publication — bound via `MountCtx::publish_id` post-
    /// build/insertion. Cloned into [`TextFieldHandle`] by
    /// [`Self::handle`] so the handle's `widget_id()` accessor
    /// resolves to the real id once the widget is inserted into an
    /// arena.
    widget_id_cell: openapp_widget::IdPublication,
    /// Shared caret cell — installed by
    /// [`openapp_widget::EditorMount::ime`] when the widget is inserted
    /// into an arena. Cloned into [`TextFieldHandle`] so
    /// `handle.caret()` returns the same snapshot the widget uses.
    caret: Signal<Option<Caret>>,
    placeholder: MaybeSignal<String>,
    paragraph_decorations: MaybeSignal<Option<openapp_paint::ParagraphDecorations>>,
    password: bool,
    /// The builder and every mounted edit surface share this permission owner.
    edit_gate: Rc<crate::editor::EditGate>,
    /// Max user-visible length in GRAPHEME CLUSTERS; plumbs verbatim into
    /// [`TextField::max_length`]. `None` (default) = no limit. See
    /// [`Self::max_length`].
    max_length: Option<usize>,
    /// Spell-check opt-out; plumbs verbatim into [`TextField::spellcheck`].
    /// Default `true`. FEATURE-FREE (present without `--features spellcheck`).
    /// See [`Self::spellcheck`].
    spellcheck: crate::SpellcheckConfig,
    /// The accessibility declaration the shared `Accessible`
    /// builder writes (a COMPOSITE host, the NumberField substrate, opts its
    /// embedded field out: the composite's own node carries the semantics).
    ax: openapp_widget::AxDecl,
    /// Crate-internal chrome suppression (see [`Self::chromeless`]).
    chromeless: bool,
    context_menu_binding: Rc<crate::context_menu::ContextMenuBinding>,
    /// The `submitted` one-shot slot, shared into the built field + handles.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    /// The `blurred` one-shot slot, shared into the built field + handles.
    blurred: Rc<crate::lazy_event::LazyEvent<String>>,
    /// Crate-internal SYNCHRONOUS Enter hook — see [`Self::submit_hook`].
    submit_hook: Option<SubmitHook>,
    /// pre-build opt-in: Enter-submit releases keyboard focus.
    submit_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    submit_key: MaybeSignal<openapp_widget::SubmitKey>,
    /// pre-build Findable opt-out flag, default `true`.
    /// Flipped `false` by [`Self::exclude_from_find`]; plumbed verbatim into
    /// the built [`TextField::register_as_findable`].
    register_as_findable: bool,
    /// The [`StyleSlots`] carrier written by the
    /// [`Styleable`] builders (`style` / `focus_style` / `disabled_style` /
    /// the inert `hover_style` / `active_style`) and moved verbatim into the
    /// built [`TextField`]. The property builders write its base slot.
    slots: StyleSlots<StyleProps>,
    /// Vertical placement of the line in a box taller than one row; plumbs
    /// verbatim into [`TextField::vertical_align`]. Default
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
    /// caret-to-end-on-focus flag (default `false`). See
    /// [`TextField::caret_to_end_on_focus`].
    caret_to_end_on_focus: bool,
    /// wants-tab flag (default `false`). See [`TextField::wants_tab`].
    wants_tab: bool,
    key_claim: MaybeSignal<crate::KeyClaim>,
    claimed_keys: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    /// Observation Signal bundle. Allocated at builder time
    /// so handles minted via [`Self::handle`] before `.build()` see
    /// the same Signals the widget writes to. Initial values seeded
    /// from the bound model's current text + length so Signal
    /// observers attached before any mutation see the correct
    /// initial state.
    observation: Rc<crate::editor::observation::EditorObservation>,
    /// Two-way `Signal<String>` binding effect (set only by
    /// [`text_field_bound`]). Holds the reactive `signal → field` effect that
    /// pushes external signal writes into the model via the handle; its
    /// [`EffectHandle`] is moved into the built [`TextField`] so the binding
    /// lives exactly as long as the widget (dropping the handle disposes the
    /// effect). `None` for the plain [`text_field`] constructor.
    bound_effects: Vec<EffectHandle>,
    /// The `text_field_bound` caller-owned value Signal the built field writes
    /// on every committed edit (see `TextField::bound_value`).
    bound_value: Option<SignalBinding<String>>,
    /// See `TextField::edit_revision`.
    edit_revision: Option<Signal<u64>>,
}

/// Construct a [`TextField`] builder bound to `model`. The model is
/// taken by value — typical callers pass [`openapp_text::EditHistory::new`][hist]
/// for an undoable empty field, or `EditHistory::new(openapp_text::GapBuffer::from(...))`
/// for an undoable seeded field.
///
/// Read-only-stub usage may pass a bare `String`; the resulting widget
/// will not support undo (no [`openapp_text::UndoableTextModel`] impl
/// on bare `String`).
///
/// [hist]: openapp_text::EditHistory::new
pub fn text_field<M: TextModel + 'static>(model: M) -> TextFieldBuilder<M> {
    text_field_shared(openapp_text::SharedTextModel::new(model))
}

/// Build an editor observing shared model storage. Every managed edit updates this view and its peers automatically.
pub fn text_field_shared<M: TextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> TextFieldBuilder<M> {
    // `with_theme` C4: the builder starts with an EMPTY `StyleSlots`
    // (`Default`, all `None`) — no constructor seed. Unset slots fall back at
    // paint time to the resolved frame palette
    // (`from_text_field_palette(ctx.app_theme().text_field)`), which is the
    // mode-correct default styling (SPEC §Q9 / §Breaking B4).
    // P1.8.4: seed observation bundle from model's initial state so
    // Signal observers attached before any mutation read correct values.
    //
    // **Phase 3.1 D2 BINDING.** [`TextModel::len`] returns [`BytePos`];
    // the `text_slice` boundary range is `Range<BytePos>`. The
    // `initial_length` published to the observation bundle stays
    // `usize` because that is the public API contract on
    // [`crate::editor::observation::EditorObservation::new`] (the observation bundle
    // pre-dates the BytePos refactor and the public `length_signal`
    // surface is `Signal<usize>`); we extract the inner `usize` via
    // `.0` at the publication boundary.
    let crate::editor::construction::ObservedModel {
        model: model_rc,
        caret: caret_binding,
        observation,
    } = crate::editor::construction::observe(model);
    TextFieldBuilder {
        actions: Rc::new(std::cell::OnceCell::new()),
        text_kind: openapp_paint::TextKind::Label,
        model: model_rc,
        widget_id_cell: openapp_widget::IdPublication::new(),
        caret: caret_binding,
        placeholder: MaybeSignal::value(String::new()),
        paragraph_decorations: MaybeSignal::value(None),
        ax: openapp_widget::AxDecl::default(),
        chromeless: false,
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
        blurred: Rc::new(crate::lazy_event::LazyEvent::new()),
        submit_hook: None,
        // GAPS G82 — the web/AppKit default: Enter keeps focus (opt-in off).
        submit_focus: MaybeSignal::value(openapp_widget::SubmitFocus::Keep),
        submit_key: MaybeSignal::value(openapp_widget::SubmitKey::ShiftEnter),
        // FB4 (phase6.7) — default Findable; opt out via `.exclude_from_find()`.
        register_as_findable: true,
        // `with_theme` C4 — empty slots; unset slots fall back to the resolved
        // frame palette at paint time.
        slots: StyleSlots::default(),
        // Vertical placement defaults to `Top` (inert — the historical
        // `PADDING.top`-anchored line), so a default field is BYTE-IDENTICAL.
        vertical_align: VerticalAlign::Top,
        // Focus behaviors default OFF (inert — no auto-focus, no select-on-focus,
        // no caret-to-end, no tab-opt-in).
        auto_focus: false,
        select_all_on_focus: false,
        ink_style: openapp_widget::EditorInkStyle::new(),
        caret_to_end_on_focus: false,
        wants_tab: false,
        key_claim: MaybeSignal::value(crate::KeyClaim::Observe),
        claimed_keys: Rc::new(crate::lazy_event::LazyEvent::new()),
        // P3.7b — disabled defaults to static-false; users override via
        // `TextFieldBuilder::disabled(true)` or pass a reactive Signal.
        // P3.7.6 — default `None`: widget skipped from AT tree until
        // the user opts in via `TextFieldBuilder::accessibility`.
        observation,
        // Allocated here (not in `build()`) so `text_field_bound` can share the
        // repaint-trigger version with its `signal → field` effect.
        // Only `text_field_bound` installs a two-way binding effect.
        bound_effects: Vec::new(),
        bound_value: None,
        edit_revision: None,
    }
}

/// Construct a single-line text field with **two-way reactive binding** to a
/// `Signal<String>`: the field shows the signal's value, user edits write back
/// to the signal, and external writes to the signal update the field.
///
/// This is the `Signal`-first constructor — mirroring `radio_group(sig)` /
/// `segmented_control(sig)` / `switch().value(sig)` — for callers who want a
/// bound input without hand-wiring an [`EditHistory<openapp_text::GapBuffer>`] model plus an
/// write-back effect. It wraps an undoable `EditHistory<openapp_text::GapBuffer>` seeded from
/// `value`'s current contents.
///
/// # Reconciliation
///
/// - **edit → signal:** every user edit writes the new text back to `value`,
///   guarded so writing the same text is a no-op.
/// - **signal → field:** a reactive [`effect`](openapp_signals::effect) pushes
///   external `value` writes into the field, guarded so it never re-applies
///   text already shown. The two guards together make the binding cycle-free.
/// - **caret:** an external write clamps the caret to the end of the new text
///   (the existing `set_text` behavior). Preserving the caret column across an
///   external write is a documented future refinement.
///
/// The binding's reactive effect is owned by the returned widget, so it lives
/// exactly as long as the field and is disposed when the field drops.
///
/// ```ignore
/// use openapp::prelude::*;
/// let name = Signal::new("Ada".to_string());
/// let field = text_field_bound(name).placeholder("Your name").build();
/// // Typing in `field` updates `name`; `name.set("Grace".into())` updates `field`.
/// ```
pub fn text_field_bound(
    value: impl Into<SignalBinding<String>>,
) -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>> {
    let value: SignalBinding<String> = value.into();
    let mut builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        value.peek(),
    )));
    builder.bound_value = Some(value.clone());
    let handle = builder.handle();
    let sync = crate::editor::binding::external(value.clone(), handle);
    builder.bound_effects = vec![sync];
    builder
}

/// `with_theme` C4 / `style-one-storage` — the shared [`Styleable`] surface
/// (`style` / `focus_style` / `disabled_style`) and, through it, the whole
/// property vocabulary ([`Styled`](openapp_widget::Styled): typography and the `background` / `border`
/// / `corner_radius` / `padding` chrome, the last two replacing the ad-hoc
/// V02-D `corner_radius(f32)`), all over the one style storage.
/// The shared accessibility builder writes the builder's
/// declaration, which plumbs into the field.
impl<M: TextModel + 'static> openapp_widget::Accessible for TextFieldBuilder<M> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M: TextModel + 'static> Styleable for TextFieldBuilder<M> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    fn supports(&self, target: StyleTarget) -> bool {
        text_family_supports(target)
    }
}

/// The style targets the text family honours: its field chrome (fill,
/// padding, border, corner radius, focus ring) and the two states it resolves,
/// `:focus` and `:disabled`. It paints no shadow, and its pseudo-states
/// hardcode `hover = false` / `active = false`, so those
/// are rejected.
///
/// `Selected` is rejected too. The family's resolve passes
/// `selected: false` unconditionally and its stock pack declares no `selected`
/// slot ("no persistent ON state" — `defaults::text_field_slots`), so a stored
/// `.selected_style(..)` could never be painted. A target that moves no pixel
/// is answered at the builder, never swallowed.
pub(crate) fn text_family_supports(target: StyleTarget) -> bool {
    !matches!(
        target,
        StyleTarget::Shadow | StyleTarget::Hover | StyleTarget::Active | StyleTarget::Selected
    )
}

impl<M: TextModel + 'static> TextFieldBuilder<M> {
    /// Crate-internal: suppress this field's OWN chrome (background pill +
    /// resting border). Used by composite hosts (the NumberField substrate)
    /// that paint the surface, outline, and focus ring themselves — the
    /// embedded field otherwise nests a second pill inside the host chrome
    /// (the Support-Desk "double-bordered stepper" finding). Text, caret,
    /// selection, squiggle, and IME preedit ink are untouched; never public
    /// surface.
    pub(crate) fn chromeless(mut self) -> Self {
        self.chromeless = true;
        self
    }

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

    /// Set placeholder ghost-text shown when `model.is_empty()`.
    /// Default: empty string (no placeholder rendered). Reactive:
    /// a `Signal` / `derived` label follows a live language change.
    pub fn placeholder(mut self, placeholder: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Set password redaction mode. When `true`, the rendered glyph
    /// stream and the AccessKit `value` path BOTH substitute `•`
    /// (U+2022 BULLET) per grapheme cluster. Default: `false`.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// **Read-only viewer mode.** When `true` the field DISPLAYS its content and
    /// still takes focus, moves the caret, extends selections, and answers Copy
    /// (Cmd+C) / Select-All (Cmd+A) — but every edit-producing USER input is
    /// blocked: typing, Backspace/Delete, Cut (Cmd+X), Paste (Cmd+V), the IME
    /// commit path, and undo/redo (Cmd+Z / Cmd+Y). The chords are the
    /// platform accelerator chords, named here in their macOS form (Ctrl on
    /// Windows and Linux). The default right-click menu
    /// drops its Cut / Paste rows and keeps Copy / Select-All; the spell-correction
    /// rows are suppressed too (applying a suggestion would mutate the model),
    /// though a read-only field still shows squiggles — its text is real and
    /// readable, so the pass runs; only the correcting is blocked.
    ///
    /// This is a UI-INPUT gate, **not** a lock: programmatic
    /// [`TextFieldHandle`] edits (`set_text` / `replace` / `insert` / `clear`)
    /// remain fully live, mirroring [`crate::code_area::CodeArea::read_only`].
    ///
    /// Distinct from [`Self::disabled`], which greys the field out and blocks
    /// ALL interaction including focus and selection. Default: `false`.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_read_only(read_only.into());
        self
    }

    /// **Cap the field's user-visible length**, counted in **grapheme
    /// clusters** (so one emoji / flag / ZWJ sequence / combining sequence
    /// counts as exactly ONE unit, never its byte or code-point count).
    ///
    /// The cap is enforced on USER input:
    ///
    /// - Typing at the limit is a no-op.
    /// - A paste / multi-grapheme insert that would overflow is TRUNCATED to
    ///   the largest whole-grapheme prefix that fits (never split mid-cluster),
    ///   not rejected wholesale.
    /// - A selection-replace respects the NET length: the graphemes the
    ///   replaced selection frees are returned to the budget.
    ///
    /// Typing and paste route through the single `Self::insert_at_caret`
    /// chokepoint. **IME input is capped too**, but at a different chokepoint:
    /// an inline-IME commit mutates through the registry adapter
    /// (`SharedModelAdapter::replace_recording_caret`, driven by
    /// `runtime::dispatch_ime_commit`), not through `insert_at_caret`, so the
    /// same grapheme cap is re-applied there. An over-cap commit truncates
    /// exactly like a paste. **IME edge (documented, by design):** the pre-edit
    /// *composition* is NOT capped as it grows — a composition can transiently
    /// render more clusters than the cap — because truncating a live
    /// composition would desync the IME's marked range against the model; the
    /// cap is applied when the composition **commits**, so the settled model
    /// never exceeds `max_length`.
    ///
    /// Programmatic [`TextFieldHandle`] edits (`set_text` / `replace` /
    /// `insert`) are **not** capped — they are trusted, mirroring the HTML
    /// `maxlength` attribute (which limits typing / paste / IME, not the value a
    /// script assigns). Default: **no limit**.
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

    /// Set the **vertical placement of the line** inside a box taller than one
    /// row. Default [`VerticalAlign::Top`] — the historical `PADDING.top`-anchored
    /// ink (a default field is byte-identical).
    ///
    /// A `TextField`'s `Renderable::layout` reserves a ONE-ROW intrinsic height,
    /// but a parent can stretch the box (a fixed-height row, a taller sibling).
    /// `Top` then leaves the extra space entirely BELOW the line; `Center` places
    /// the line in the middle of the padded content box (offset by
    /// `(content_box_height − line_height)/2`, clamped `≥ 0`); `Bottom` pins it to
    /// the bottom, respecting the bottom padding. Caret / selection / hit-test all
    /// shift by the same offset, so nothing drifts from the drawn ink. At the
    /// natural one-row box height every variant coincides with `Top`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::{text_field, VerticalAlign};
    /// let _w = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
    ///     .vertical_align(VerticalAlign::Center);
    /// ```
    pub fn vertical_align(mut self, align: VerticalAlign) -> Self {
        self.vertical_align = align;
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
    /// who has since tabbed away. Default: `false`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::text_field;
    /// let _w = text_field(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
    /// ```
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// **Select the whole content each time the field gains focus** (native
    /// "tab into a field selects its text" behavior). When `true` a
    /// `UiEvent::FocusGained` selects `0..content` on the bound caret. Default:
    /// `false` (focus places a collapsed caret, preserving any prior selection).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::text_field;
    /// let _w = text_field(EditHistory::new(openapp_text::GapBuffer::from("preset")))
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

    /// **Place the caret at the END of the content each time the field gains
    /// focus** (the Excel edit-from-value convention: F2 / double-click seeds the
    /// caret past the existing text, not at the start). When `true` a
    /// `UiEvent::FocusGained` collapses the selection and moves the caret to the
    /// content end. Default: `false`. Mutually exclusive with
    /// [`select_all_on_focus`](Self::select_all_on_focus) — if BOTH are set the
    /// select-all wins (it also lands the caret at the end, so a follow-up type
    /// replaces the selection). The in-cell grid editor sets this so an
    /// Enter/F2-begun edit resumes with the caret past the seeded value.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::text_field;
    /// let _w = text_field(EditHistory::new(openapp_text::GapBuffer::from("preset")))
    ///     .caret_to_end_on_focus(true);
    /// ```
    pub fn caret_to_end_on_focus(mut self, to_end: bool) -> Self {
        self.caret_to_end_on_focus = to_end;
        self
    }

    /// Declare unmodified keys consumed before ordinary text editing, such as
    /// completion navigation. Modifier chords retain the native editing path
    /// unless the claim declares them through
    /// [`KeyClaim::with_shortcuts`](crate::KeyClaim::with_shortcuts); active IME
    /// composition always does. Default Observe claims nothing. A claimed Tab
    /// opts into delivery while this reactive policy claims it; otherwise Tab
    /// retains the field's normal focus-cycle policy.
    pub fn keys(mut self, claim: impl Into<MaybeSignal<crate::KeyClaim>>) -> Self {
        self.key_claim = claim.into();
        self
    }
    /// One-shot event for each key the [`Self::keys`] claim consumed. Observe
    /// committed text and caret through the field handle; this event carries
    /// only the gesture.
    pub fn key_claimed(&self) -> Event<openapp_widget::KeyEvent> {
        self.claimed_keys.get()
    }
    /// **Opt this field into receiving a bare Tab key** (its
    /// [`Widget::wants_tab`] returns `true`). By default the runtime consumes a
    /// bare Tab to cycle window focus BEFORE it reaches the focused field; with
    /// this set the Tab is delivered to the field's dispatch path instead, and —
    /// because this field's own `handle` ignores Tab — it BUBBLES to an ancestor
    /// widget that can treat it as a semantic key. The in-cell grid editor sets
    /// this so Tab bubbles to its host wrapper as a commit-and-move-right key.
    /// Default: `false` (Tab cycles focus).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_text::EditHistory;
    /// use openapp_widgets::text_field;
    /// let _w = text_field(EditHistory::new(openapp_text::GapBuffer::new())).wants_tab(true);
    /// ```
    pub fn wants_tab(mut self, wants: bool) -> Self {
        self.wants_tab = wants;
        self
    }

    /// **ONE-SHOT event: the field was submitted**, fired with the text at
    /// submit time. Which keystroke submits is [`Self::submit_key`]: by
    /// default Shift+Enter, while a plain Enter is left to an enclosing
    /// default action; `.submit_key(SubmitKey::Enter)` makes a plain Enter
    /// submit. No keystroke inserts a newline (the field is single-line).
    ///
    /// An [`Event<String>`] the consumer `subscribe`s to (delivered in the
    /// flush's effect phase; keep the `Subscription` alive). The same event is
    /// reachable from the built field's [`TextFieldHandle::submitted`]. The
    /// text itself is STATE on `text_signal()`; this event carries the submit
    /// gesture.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// **ONE-SHOT event: the field lost keyboard focus** (click-away,
    /// Tab-away, a programmatic focus change, or the field's removal), fired
    /// ONCE per genuine focus loss with the field's text at that moment — the
    /// commit-on-blur seam. A window deactivation (switching to another app
    /// or window) does not fire it: the field keeps its window's keyboard
    /// focus and has it again when the window is reactivated. Submitting keeps focus and never fires it, so a
    /// submit-then-focus-loss sequence delivers `submitted` once and then
    /// `blurred` once. An [`Event<String>`]
    /// the consumer `subscribe`s to (delivered in the flush's effect phase;
    /// keep the `Subscription` alive). The focus itself is STATE on
    /// [`TextFieldHandle::has_focus_signal`]; this event is its falling edge
    /// with the committed text as payload. The same event is reachable from
    /// the built field's [`TextFieldHandle::blurred`].
    pub fn blurred(&self) -> Event<String> {
        self.blurred.get()
    }

    /// **Crate-internal composition seam (NOT public API): a SYNCHRONOUS
    /// Enter hook for a widget that EMBEDS this field** — today the
    /// [`crate::NumberField`] substrate, whose commit must parse the
    /// text exactly as of the Enter keystroke, inside the same dispatch, so
    /// its bound `Signal<T>` is written before the dispatch returns (a
    /// deferred, flush-time commit would read whatever the text is by then —
    /// the stale-text hazard `behav_number_field_ime_commit` pins). Runs
    /// BEFORE the public [`Self::submitted`] one-shot fires. The consumer-facing
    /// surface is that event — this is the owning widget's own
    /// wiring, invisible outside the crate, and never a builder a consumer
    /// can reach.
    pub(crate) fn submit_hook(mut self, hook: impl Fn(&str) + 'static) -> Self {
        self.submit_hook = Some(Rc::new(hook));
        self
    }

    /// Crate-internal: the built field bumps `revision` for
    /// every edit the USER makes (see `TextField::edit_revision`), so a host
    /// can react to typing — and only to typing — through a Signal (no
    /// callback). The Combobox opens its list from it.
    pub(crate) fn edit_revision(mut self, revision: Signal<u64>) -> Self {
        self.edit_revision = Some(revision);
        self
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

    /// opt this field OUT of the Findable registry: its
    /// [`openapp_widget::Widget::as_findable`] override returns `None`, so the
    /// focus-drain's `is_widget_findable` gate
    /// (`crates/openapp-widget/src/runtime.rs` FocusGained drain) reports
    /// `false` and ⌘F never retargets `find_target_id` to it. Used for the
    /// find bar's OWN search + replace inputs so they do not clobber the
    /// find target onto the external document field. Default (without this
    /// call) a `TextField` IS Findable, exactly as before.
    pub fn exclude_from_find(mut self) -> Self {
        self.register_as_findable = false;
        self
    }

    /// Set the reactive disabled flag.
    ///
    /// Default `MaybeSignal::value(false)`. Pass any `bool`,
    /// `Signal<bool>`, or `MaybeSignal<bool>` (via `From` impls). When
    /// `true` the [`Self::disabled_style`] overlay applies on every
    /// paint pass (M2 reads the arena's DISABLED bit; M3 polls this
    /// signal into the bit before the read).
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_disabled(disabled.into());
        self
    }

    /// Construct a [`TextFieldHandle`] sharing the builder's bound
    /// model.
    ///
    /// The handle is constructed BEFORE
    /// `.build()` and survives builder consumption — typical use:
    ///
    /// ```ignore
    /// let model = openapp::EditHistory::new(openapp::GapBuffer::new());
    /// let builder = openapp::text_field(model);
    /// let handle = builder.handle();
    /// let widget = builder.build();
    /// // later, in a click handler:
    /// handle.set_text("hello");
    /// ```
    ///
    /// Multiple `.handle()` calls return distinct handle clones that
    /// share the same underlying `openapp_text::SharedTextModel<M>`. The handle's
    /// `widget_id()` returns `None` until the resulting widget is
    /// inserted into a [`openapp_widget::WidgetArena`]; after insertion
    /// the handle observes the canonical id automatically (the arena
    /// writes through the cell the widget's [`openapp_widget::MountCtx::publish_id`]
    /// override exposes — the shared `openapp_widget::IdPublication`).
    ///
    /// **Cleanup semantic (works-with-stale-state).** When the widget
    /// is dropped, the registry's adapter clone is released and the
    /// handle's clone is the last live reference. Continued
    /// `replace` / `set_text` / `clear` calls on the handle mutate
    /// the model in-place but no longer have any visible effect (the
    /// widget that was rendering it is gone). This matches standard
    /// Rust shared-ownership semantics; user code that needs hard
    /// invalidation drops its handle when the widget unmounts.
    pub fn handle(&self) -> TextFieldHandle<M> {
        TextFieldHandle {
            actions: Rc::clone(&self.actions),
            refusal: self.edit_gate.refusal.read_only(),
            spellcheck: self.spellcheck.clone().into_binding(),
            inner: self.model.clone(),
            widget_id_cell: self.widget_id_cell.clone(),
            caret: self.caret.clone(),
            submitted: Rc::clone(&self.submitted),
            context_menu_activated: self.context_menu_binding.activated_slot(),
            context_menu_owner: Rc::downgrade(&self.context_menu_binding),
            blurred: Rc::clone(&self.blurred),
            observation: Rc::clone(&self.observation),
        }
    }

    /// Classify this field's value. Default Label preserves standalone behavior;
    /// Content clears inherited transform/decor while retaining local declarations.
    pub fn text_kind(mut self, kind: openapp_paint::TextKind) -> Self {
        self.text_kind = kind;
        self
    }

    /// Finalize the builder into a [`TextField<M>`].
    ///
    /// Builds the `DefaultTextContextMenu` at this site (when the
    /// builder's choice is `Default`) so the context-menu callbacks
    /// see the field's `Caret` / `model_id` after registration.
    /// Registration itself is deferred to
    /// [`openapp_widget::EditorMount::ime`] — the model lives in the
    /// shared `openapp_text::SharedTextModel<M>` and caret allocation
    /// happens lazily on insertion into an
    /// [`openapp_widget::WidgetArena`].
    ///
    /// The model lives in a shared `openapp_text::SharedTextModel<M>`; calling
    /// `.build()` clones the Rc into the resulting widget. If
    /// [`Self::handle`] was previously called, that handle and the
    /// returned widget share the same model.
    pub fn build(self) -> TextField<M> {
        // api-h3 W: the context-menu attach reads this probe before mount.
        openapp_widget::__private::register_widget_probes::<TextField<M>>();
        // p6-08: the spell-check pass driver. Its text thunk snapshots exactly
        // the string the spans index into (the model plaintext), so a span
        // offset means the same thing to the scan, the overlay, and the menu.
        // A4-02: built AHEAD of the context-menu block so the
        // default menu's edit core can share this exact runner.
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
        .bound(self.bound_value.clone(), self.edit_revision.clone())
        .finish(&self.actions);
        let spell = Rc::clone(&edit_core.spell);
        // A4-02: the per-instance paint cache + alignment offsets are `Rc`-shared
        // so the default context menu's edit core reads the SAME painted geometry
        // the widget body draws. Built here (ahead of the struct literal) so both
        // the menu closures and the struct body reference ONE set of cells.
        // tt-3: the cache owns the display fold. Seeded against the root
        // cascade (the local property, else none); every layout / geometry pass
        // re-stamps it against the live cascade.
        // Seeds only (layout / geometry preparation re-stamp them from the live
        // cascade): the declaration through the one resolver over the root
        // cascade and the baseline stock padding.
        let seed = TextField::<M>::seed_style(&self.slots);
        let paragraph_cache = Rc::clone(&edit_core.cache);
        let align_offset = Rc::new(Cell::new(0.0));
        let v_align_offset = Rc::new(Cell::new(
            openapp_geo::ContentInsets::new(seed.padding).edges().top,
        ));
        // A4-02: the shared editing surface the framework-default context menu's
        // Cut / Copy / Paste / Select-All rows drive (see [`crate::editor::ModelEditor`]). The
        // `Rc`/`Signal` fields clone the SAME cells the struct body owns, so a
        // menu edit and a keyboard edit converge on one model + caret.
        let layout_bounds = Rc::new(openapp_widget::GeometryBounds::default());
        let prepared_geometry = Rc::new(openapp_widget::PreparedGeometry::default());

        let context_menu = crate::editor::construction::default_menu(&edit_core);
        // Drop the builder-local edit-core handle; the menu closures hold their
        // own `Rc` clones (a custom / no menu simply leaves it unused).
        // Shared with keyboard and handles below.

        // CARD A7 / w5-172 — the caret-height line-box seed: the default size's
        // line box under the one line-height rule, as paint resolves it.
        let caret_seed = crate::typography::line_box(
            &seed,
            openapp_style::defaults::LineBoxRole::Text,
            TextField::<M>::DEFAULT_FONT_SIZE,
        );
        TextField {
            actions: edit_core,
            sizing: openapp_widget::LayoutStyle::default(),
            model: self.model,
            widget_id_cell: self.widget_id_cell,
            caret: self.caret,
            primary_selection: RefCell::new(None),
            // p6-08: eagerly allocate the squiggle source + worker inbox +
            // generation counter (mirrors the `version` Signal allocation).
            spell,
            // p6-09: no provider/store installed by default; bounds unset.
            layout_bounds,
            prepared_geometry,
            selection: crate::editor::selection::SelectionModel::default(),
            placeholder: self.placeholder,
            paragraph_decorations: self.paragraph_decorations,
            text_kind: self.text_kind,
            password: self.password,
            // New input capabilities plumb from the builder verbatim.
            max_length: self.max_length,
            context_menu,
            context_menu_binding: Rc::clone(&self.context_menu_binding),
            submitted: Rc::clone(&self.submitted),
            blurred: Rc::clone(&self.blurred),
            // GAPS G82 — the Enter-releases-focus opt-in plumbs verbatim.
            submit_focus: self.submit_focus,
            submit_key: self.submit_key,
            submit_hook: self.submit_hook.clone(),

            // FB4 (phase6.7) — plumb the Findable opt-out flag verbatim.
            register_as_findable: self.register_as_findable,
            find_highlight: Signal::new(None),
            // `with_theme` C4 — move the one style storage verbatim.
            slots: self.slots,
            effects: openapp_widget::SurfacePaintState::default(),
            // Focus behaviors plumb verbatim.
            auto_focus: self.auto_focus,
            select_all_on_focus: self.select_all_on_focus,
            ink_style: self.ink_style,
            caret_to_end_on_focus: self.caret_to_end_on_focus,
            wants_tab: self.wants_tab,
            key_claim: self.key_claim,
            claimed_keys: self.claimed_keys,
            // P3.7b — disabled flag plumbs from the builder verbatim.
            // w5-42 — the SAME mount-bound bits the observation derives
            // `has_focus` from (one source, bound once at mount).
            node_states: self.observation.node_states.clone(),
            // P3.7.6 — accessibility opt-in plumbs from the builder
            // verbatim. Default `None` ⇒ widget skipped from AT tree.
            ax: self.ax,
            chromeless: self.chromeless,
            observation: self.observation,
            // A4-02: the hoisted shared cells (also held by the default menu's
            // edit core), not fresh `Rc::new(..)`s — one paint cache + alignment
            // offset per field, seen by both the widget body and the menu rows.
            paragraph_cache,
            // Seeded with the default-font line box under the one line-height
            // rule (a carried line height, else R15's box); `paint` re-stamps the
            // fully-resolved box on the first frame.
            caret_height: Rc::new(Cell::new(caret_seed)),
            // Seeded 0.0 (no offset): a cold field and every fitting LTR/Start
            // field draws at `PADDING.left`; `paint` stamps `align - scroll`.
            align_offset,
            // Seeded 0.0 (no scroll): a cold / fitting field shows from its start.
            scroll: openapp_widget::ScrollController::new(),
            mounted: Rc::new(Cell::new(None)),
            caret_follow: Signal::new(None),
            pressed_caret: Cell::new(None),
            // Vertical placement of the line; `Top` is inert.
            vertical_align: self.vertical_align,
            // Seeded `PADDING.top` — the `Top` default's vertical origin, so a
            // cold un-painted `Top` field draws exactly where it always has.
            // `paint` re-stamps the resolved offset each frame.
            v_align_offset,
            // Owns the `text_field_bound` two-way binding effect (if any) so the
            // reactive `signal → field` subscription lives exactly as long as
            // this widget. `None` for the plain `text_field` constructor.
            _bound_effects: self.bound_effects,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// TextField — internal helpers
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> TextField<M> {
    /// The build-time seed of the declaration (root cascade, baseline stock
    /// padding) — only for values layout re-stamps from the live cascade.
    fn seed_style(slots: &StyleSlots<StyleProps>) -> openapp_style::ComputedStyle {
        openapp_style::resolve_style_slots_for_layout(
            &openapp_style::ComputedStyle::root_default(),
            slots,
            &StyleSlots::<Style>::default().with_base_fallback(
                &Style::default()
                    .with_padding(Self::stock_padding(&openapp_style::SpacingScale::baseline())),
            ),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
    }

    /// The border and padding bands, read for layout through the one resolver:
    /// the declaration over the stock field frame (its border width, the stock
    /// padding from `spacing`), in the live focus / disabled state. A
    /// chromeless field reserves no border band.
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
                    Color::default(),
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
        let border = if self.chromeless {
            Insets::ZERO
        } else {
            resolved.declared_border().insets()
        };
        openapp_geo::BoxInsets::new(border, resolved.padding).combined()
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

    /// The paragraph and ink origin used by the prepared field itself.
    pub(crate) fn prepared_ink(
        &self,
    ) -> Option<(std::sync::Arc<LaidOutParagraph>, Point<Committed>)> {
        self.prepared_geometry
            .peek()
            .map(|p| (p.para.clone(), self.layout_bounds.to_committed(p.origin)))
    }

    /// One caret geometry query for field painting and composite hosts.
    pub(crate) fn prepared_caret_committed_rect(&self) -> Option<Rect<Committed>> {
        self.prepared_caret_rect_with_origin(|point| self.layout_bounds.to_committed(point))
    }

    fn prepared_caret_rect_with_origin(
        &self,
        lift: impl Fn(Point<Local>) -> Point<Committed>,
    ) -> Option<Rect<Committed>> {
        let p = self.prepared_geometry.peek()?;
        let x = self.caret_glyph_x(&p.para).unwrap_or(0.0);
        // w5-172: the caret spans the LINE BOX (its top stamped at paint), not
        // a box derived back from the ink's place — the ink sits in the box by
        // its cap band.
        let origin = lift(Point::new(p.origin.x, p.line_top));
        Some(Rect::new(
            origin.x + x,
            origin.y,
            p.caret_width,
            p.caret_height,
        ))
    }

    /// How this editor shapes its text: the one policy it adds to
    /// the shared resolver ([`crate::typography::editor_text_style`]).
    const EDITOR_SHAPE: crate::typography::EditorShape = crate::typography::EditorShape::SingleLine;

    /// Default font size (logical pixels). Matches the `Text`
    /// widget default, and (not by accident) `ComputedStyle::root_default`'s
    /// `font_size` — which is why routing the field through the cascade leaves
    /// the default ink byte-identical.
    ///
    /// Retained for exactly two uses — it is NOT what paint shapes at (paint
    /// resolves the cascade via [`Self::resolved_font_size`]):
    ///
    /// 1. The documented default (the value the cascade coincides with above).
    /// 2. The pre-paint SEED for the `caret_height` cell, which `paint` restamps
    ///    with the resolved line box on the first frame.
    ///
    /// Any OTHER use is a bug: a second site that shapes the field's own text at
    /// this constant would disagree with the painted ink by exactly the
    /// `text_scale` ratio. The correction-menu hit-test was such a site and now
    /// reads the painter's cached paragraph instead — see
    /// [`crate::editor::spell::misspelled_rows_at`].
    const DEFAULT_FONT_SIZE: f32 = 14.0;

    /// Internal padding around the text content — the stock pack over the
    /// cascade's spacing ramp. `.padding(..)` overrides it.
    fn stock_padding(spacing: &openapp_style::SpacingScale) -> Insets {
        openapp_style::defaults::field_padding(spacing)
    }

    /// **The intrinsic size.** The field's intrinsic:
    /// width = the available width floored at 120px (`Some(w) ⇒ w.max(120)`;
    /// `None`/max-content ⇒ the 120 floor, since a fill field has no
    /// preferred max-content width — it just fills, bounded below by 120);
    /// height = the line box + the content insets + the
    /// closed-field row's room around the line when the field paints its own
    /// chrome ([`crate::field_chrome::row_room`]).
    ///
    /// `font_size` is the CASCADE-RESOLVED, accessibility-scaled size
    /// ([`Self::resolved_font_size`]) — it is a PARAMETER, not the
    /// `DEFAULT_FONT_SIZE` constant it used to hardcode. That constant made the
    /// reserved box theme-independent, so a themed body size / a
    /// `.font_size(24.0)` override / a system `text_scale = 1.5` all grew the
    /// ink inside a frozen 27.6px box — i.e. clipped text (the paint body runs
    /// under `clip_rect(bounds)`). Both callers — `Renderable::layout` (passing
    /// `Some(c.max.width)`) and the `measure_context` closure — resolve the size
    /// through the SAME helper, so the live measure and the first-class style
    /// source cannot drift.
    /// The inputs [`Self::textfield_intrinsic`] reads, resolved
    /// under `theme`: the line box, the content insets and
    /// whether the field paints its own chrome. One reader for the measure and
    /// the height floor.
    fn intrinsic_inputs(&self, theme: &openapp_style::ComputedStyle) -> (f32, Insets, bool) {
        (
            self.line_box(
                theme,
                crate::typography::editor_cascade(theme, &self.slots, self.text_kind).font_size,
            ),
            self.content_insets(&theme.spacing).edges(),
            !self.chromeless,
        )
    }

    /// The field's line box at `font_size` under `theme` — the one line-height
    /// rule (role `Text`), as the paragraph paints it.
    fn line_box(&self, theme: &openapp_style::ComputedStyle, font_size: f32) -> f32 {
        crate::typography::line_box(theme, openapp_style::defaults::LineBoxRole::Text, font_size)
    }

    /// The closed-field row's room around the line: what the
    /// row floor (`field_chrome::row_height`) adds beyond the line box and the
    /// content insets, for a field that paints its own chrome; `0` otherwise
    /// (an embedded, chromeless field is exactly its line + insets).
    fn row_room(line_box: f32, chrome: bool) -> f32 {
        if !chrome {
            return 0.0;
        }
        // The stock content insets: the field padding inside the stock border band.
        let stock = crate::field_chrome::stock_padding_vertical()
            + 2.0 * openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
        crate::field_chrome::row_room(line_box, stock)
    }

    fn textfield_intrinsic(
        proposed_width: Option<f32>,
        line_box: f32,
        padding: Insets,
        chrome: bool,
    ) -> Size {
        Size {
            width: proposed_width.map_or(120.0, |w| w.max(120.0)),
            height: line_box + padding.top + padding.bottom + Self::row_room(line_box, chrome),
        }
    }

    /// Stamp the display fold resolved against `theme` into the paragraph
    /// cache (masking wins), where every mapping consumer reads it.
    fn stamp_display_fold(&self, theme: &openapp_style::ComputedStyle) {
        self.paragraph_cache
            .stamp(self.password, theme.text_transform);
    }

    /// The cached paragraph to read AX pixel geometry off — `Some` only when the
    /// legs would be trustworthy: the field has painted at least once
    /// ([`Self::layout_bounds`] set), is not `password` and its display map is
    /// the identity (so the cached DISPLAY paragraph's bytes equal the AX MODEL
    /// text), holds a
    /// single visual line (no `'\n'`), and the cache is FRESH (its shaped byte
    /// length matches the current text — a model mutation since the last paint
    /// otherwise makes the stale paragraph's caret rects index the wrong text, so
    /// we degrade until the next paint reshapes). Returns the SAME
    /// [`LaidOutParagraph`] the painter drew (zero re-shape).
    fn ax_geometry_paragraph(&self, text: &str) -> Option<std::sync::Arc<LaidOutParagraph>> {
        crate::editor::accessibility::paragraph(
            &self.paragraph_cache,
            &self.model,
            text,
            self.layout_bounds.get().is_some(),
            !self.password && !text.contains('\n'),
        )
    }

    /// **CF-caret-nav-scroll-repaint-freeze — the damage escalation for a
    /// horizontal-scroll caret nav.**
    ///
    /// A single-line field keeps the caret visible by SCROLLING its overflowing
    /// text (the offset is re-homed during paint by [`crate::editor::reveal::field_offset`]).
    /// When keyboard navigation pushes the caret past a scroll edge the whole
    /// visible text band SHIFTS, but the nav only raised
    /// [`EventCtx::damage_caret`] — a thin sliver over the caret's own
    /// barely-moving screen position. Under partial repaint that sliver is the
    /// entire damage clip, so the text BODY freezes (the scrolled-out glyphs are
    /// never cleared).
    ///
    /// Called right after a caret move (the caret position signal already
    /// updated): predicts, against the WARM painted paragraph + last-painted
    /// bounds, whether the NEXT paint's scroll re-home will differ from the
    /// current [`Self::scroll`]. When it will, returns the widget-LOCAL
    /// content band (the whole field — the text is clipped to `bounds`) for the
    /// caller to hand to [`EventCtx::damage_rect`], so the body repaints to the
    /// scrolled position. `None` when nothing would scroll (a caret move within
    /// the visible box), the field has not painted yet (cold cache / no bounds),
    /// or it is empty (the placeholder has no caret to chase). Caret navigation
    /// does not mutate the text, so the warm paragraph is still valid.
    fn caret_nav_scroll_band(&self) -> Option<Rect<Local>> {
        let bounds = self.layout_bounds.get()?;
        crate::editor::reveal::field_navigation_damage(
            self,
            bounds,
            openapp_geo::ContentInsets::new(self.resolved_padding()),
            self.prepared_geometry.peek()?.caret_width,
            self.scroll.offset_signal().peek().x,
        )
    }

    /// The paragraph-level [`openapp_text::ParagraphOptions`] the field's shape
    /// consumes — carries the `.line_height(..)` override as the inter-line
    /// multiplier (Skia `set_height`), exactly like [`crate::Text::line_height`].
    /// `None` (the default) yields [`openapp_text::ParagraphOptions::default`],
    /// so the shaped paragraph is byte-identical to the pre-line-height path.
    fn paragraph_options(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_text::ParagraphOptions {
        openapp_text::ParagraphOptions::default()
            // CARD A7 / w5-172 — the one line-height rule (role `Text`): a
            // carried line height wins, else R15's normalised box.
            .with_line_height(openapp_style::defaults::line_height(
                theme,
                openapp_style::defaults::LineBoxRole::Text,
            ))
    }

    /// Shape `text` at `style` through the field's single shaping entry.
    ///
    /// **Hard breaks.** The pre-cascade path was
    /// [`LaidOutParagraph::from_simple_string`], which neutralises `'\n'` /
    /// `'\r'` to spaces before shaping to honour the single-line contract
    /// (`paragraph.rs`) — `TextLayoutEngine::layout` honours hard breaks
    /// instead. A `TextField` whose model holds a newline (a paste, or a
    /// programmatic `set`) must keep rendering ONE line, so the neutralisation
    /// moves here. `'\n'` and `' '` are both one byte, so every byte offset
    /// (caret / selection / squiggle) still indexes the shaped paragraph
    /// identically.
    ///
    /// **Perf.** `TextLayoutEngine::new()` clones a thread-local cached
    /// `FontCollection` (a Skia refcount bump). It must NOT be replaced with a
    /// `FontMgr::new()`-per-call path (~15ms of system font enumeration — the
    /// 115× regression fixed in `5a583c41f`).
    fn prepare_text_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: Rect<Committed>,
    ) {
        // w6-04a2b (G3) — the ONE caret width: the theme's.
        let caret_width = openapp_style::defaults::caret_width(ctx.app_theme);
        let _ = self.observation.publication.render_revision_signal().get();
        // P3.7b M2 — read pseudo-state bits from the arena sidecar.
        // **Class E #18 closure.** Pre-P3.7b this body constructed
        // `PseudoStates` with `disabled: false` hardcoded at line 863
        // — even if a `.disabled(true)` builder had been wired, the
        // `disabled_style` overlay would never apply. The DISABLED bit is
        // the runtime's (card w3-05: the own `.disabled(..)` input OR a
        // disabled ancestor, produced before geometry preparation).
        //
        // SA31: resolve pseudo-state cascade so the widget background
        // + text color come from `TextFieldTheme::light()` (or whatever
        // user override).
        //
        // P3.5.7 — focus is read from the arena's `pseudo::FOCUS` bit,
        // maintained by the runtime's focus-event dispatch
        // (`runtime.rs:2269 + 2287`). Pre-P3.5.7 this body read focus
        // from the bound caret's blink-visible signal — but the blink
        // driver (SA62 J4) toggles `visible_signal()` unconditionally
        // the moment a Caret is installed (SA49: every TextField
        // allocates a Caret at arena registration time), so the proxy
        // mis-classified every UNFOCUSED TextField with an installed
        // Caret as "focused" on every blink-on tick. The user-visible
        // symptom: "the caret never disappears even when the text area
        // isn't selected." The FOCUS bit, by contrast, is set only when
        // the FocusManager actually owns this widget, so the gate now
        // matches the spec.
        //
        // `hover` / `active` stay hardcoded `false` because TextField
        // does not respond visually to pointer hover or mouse-down
        // activate per P3.3's binding contract — the arena bits CAN
        // flip but the cascade ignores them for this widget category.

        // P3.7b M1 — read accessibility prefs through P3.6's auto-
        // tracking pipeline. `.get()` (NOT `.peek()`) registers a
        // PaintOnly tracking edge so a text_scale write re-cascades
        // this widget on the next frame.

        // `with_theme` C4 / CARD B5 — resolve the field's final style through
        // the ONE shared substrate: the one resolver reads the widget's one
        // style storage — the declared base (properties and `.style(..)`, last
        // call wins) over the token default pack, then the live state overlays
        // (a `.focus_style(..)` background beats the resting `.background(..)`
        // while focused). The frame palette (`fallback`) is the ONE resolved
        // `text_field` default pack the runtime threaded onto `ctx.app_theme`
        // (resolved ONCE at the `Runtime::subscribe_theme` ingestion edge,
        // p57-04), with the stock padding from the cascade's spacing ramp under
        // its base — an unset widget slot falls back to the mode-correct
        // palette so a field overriding ONLY `focus` keeps a theme-coherent
        // `base` (§Q9 / §Breaking B7). The text family passes `engaged = None`
        // (no latched/open phase) and hardcodes `hover = false` / `active =
        // false` (the P3.3 binding contract — arena HOVER/ACTIVE bits are
        // ignored for this category).
        let fallback = openapp_style::defaults::text_field_slots(ctx.app_theme).with_base_fallback(
            &Style::default().with_padding(Self::stock_padding(&ctx.theme.spacing)),
        );
        let crate::editor::metrics::EditorStyle {
            computed,
            focused: is_focused,
        } = crate::editor::metrics::style(
            ctx,
            &crate::typography::editor_parent(ctx.theme, self.text_kind),
            &self.slots,
            &fallback,
        );
        let content_insets = openapp_geo::BoxInsets::new(
            if self.chromeless {
                Insets::ZERO
            } else {
                computed.declared_border().insets()
            },
            openapp_geo::ContentInsets::new(computed.padding).edges(),
        )
        .combined()
        .bounded(bounds.size);
        let padding = content_insets.edges();

        // Stamp the resolved caret-bar height for this frame so the
        // `CaretView::local_rect` resolver (the blink-damage sliver + the IME
        // candidate-window anchor) measures the SAME bar the paint body draws
        // below. Those are `'static` closures with no theme — they cannot
        // re-resolve the size themselves.
        let caret_height = self.line_box(&computed, computed.font_size);
        self.caret_height.set(caret_height);

        // tt-3: resolve the display fold (local `text_transform`, else the
        // cascade; masking wins) and shape the display of the model's CURRENT
        // text through the cache's map — the one map the caret / selection /
        // hit-test / IME paths cross. The empty state shapes the placeholder
        // under the same case fold (never the mask — placeholder-transform).
        self.stamp_display_fold(&computed);
        let map = self.paragraph_cache.display_map(&self.model);
        let is_empty = map.display().is_empty();
        let placeholder_text = self.placeholder.get();
        let placeholder =
            is_empty.then(|| self.paragraph_cache.placeholder_display(&placeholder_text));
        let display = crate::editor::metrics::display_text(
            map.display(),
            placeholder.as_deref().unwrap_or(""),
        );
        let display_text = display.text;
        // Empty-state placeholder ink is the theme's subdued role
        // (independent of the resolved Style.color, which carries the
        // user-typed-text color). Non-empty rendering uses `computed.color`
        // so the cascade's text color (black under light, white under dark)
        // reaches the paragraph.
        let display_color = if is_empty {
            ctx.app_theme.on_background_muted
        } else {
            computed.ink(ctx.app_theme)
        };

        // The §8 cascade drives the shaping: `computed` is the
        // `resolve_style_slots` output (already `text_scale`-scaled), so the
        // resolved size / family / weight / style / align reach Skia instead
        // of being resolved and discarded.
        let text_style =
            crate::typography::editor_text_style(&computed, display_color, Self::EDITOR_SHAPE);

        // Stage B (caret-blink cost-completion): route the shape through
        // the per-field paragraph cache so a focus-gated caret blink
        // (which damages only the caret sliver) is a cache HIT, not a
        // fresh re-shape. The shape depends on (text, typography, color);
        // the typography is NO LONGER a constant now that the cascade drives
        // it, so it rides its own `TypographyKey` slot in the key — a size /
        // family / weight change moves the ink WITHOUT moving `display_text`,
        // and the old (display_text, display_color) key would serve the
        // paragraph shaped at the previous size. The returned
        // `Arc<LaidOutParagraph>` serves BOTH the painter (coerced to
        // `Arc<dyn Paragraph>`) and the caret-x / squiggle measurement below
        // (`&*para`), so the drawn ink and the measured geometry are the
        // SAME paragraph.
        let shape = || {
            crate::field_paragraph_cache::shape_single_line(
                display_text,
                &text_style,
                self.paragraph_options(&computed),
                ctx.direction,
            )
            .with_text_kind(self.text_kind)
        };
        // Single-line: the shaped string is the full content identity, so no
        // separate version key (`0`).
        let width = crate::field_paragraph_cache::width_centipx(f32::INFINITY);
        let typography = crate::field_paragraph_cache::typography_key(
            &computed,
            Self::EDITOR_SHAPE,
            &self.paragraph_options(&computed),
            ctx.direction,
        )
        .with_text_kind(self.text_kind);
        let para = if is_empty {
            self.paragraph_cache.get_or_build(
                display_text,
                u64::from(display_color.to_rgba_u32()),
                0,
                width,
                &typography,
                shape,
            )
        } else {
            self.paragraph_cache.get_or_build_display(
                &map,
                u64::from(display_color.to_rgba_u32()),
                0,
                width,
                &typography,
                shape,
            )
        };
        // Single-line NET horizontal offset = alignment offset − scroll. The
        // paragraph is shaped `Start` at INFINITY width (its own base, w5-134),
        // so BOTH the resolved alignment AND the
        // scroll-to-caret become a pure horizontal shift applied HERE and
        // stamped for every other x-site: the `'static` CaretView resolver
        // (blink sliver + IME anchor) and the event-time hit-test all read
        // this ONE value so the ink, caret, selection and click move
        // together. The two contributions never both fire (a fitting line
        // has zero scroll; an overflowing line has zero alignment slack), so
        // a default fitting LTR/Start field resolves 0 → byte-identical to
        // before this card.
        let content_width = content_insets.deflate(bounds.size).width;
        let align_off = crate::field_paragraph_cache::single_line_align_offset(
            &para,
            content_width,
            computed.text_align,
            ctx.direction,
            caret_width,
        );
        // Horizontal scroll-to-caret: keep the caret inside the content box
        // when the line overflows. The empty-state placeholder has no caret
        // to chase (caret at 0), so its scroll stays 0 (shows from the start).
        let caret_glyph_x = if is_empty {
            None
        } else {
            self.caret_glyph_x(&para)
        };
        let ink_width = {
            use openapp_paint::Paragraph as _;
            para.intrinsic_size().width
        };
        let scroll = if is_empty {
            // The empty-state placeholder has no caret to chase — RESET the
            // scroll so the placeholder shows from its HEAD (mirrors
            // `RichTextField`'s empty branch). Without this reset,
            // `caret_scroll_offset(None, ..)` RETAINS the just-cleared
            // overflowing content's scroll — clamped only to the (possibly
            // overflowing) placeholder's own `max_scroll` — so a cleared
            // search box would paint the placeholder head off the left edge,
            // showing only its tail.
            if self.scroll.offset_signal().peek().x != 0.0 {
                self.scroll.scroll_to_top();
            }
            0.0
        } else {
            crate::editor::reveal::field_offset(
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
            )
        };
        let offset = align_off - scroll;
        self.align_offset.set(offset);
        // w5-105a: the empty field's caret stands at its EMPTY line's start
        // (the window's), not at its placeholder's — relative to the painted
        // (placeholder) paragraph's origin.
        self.paragraph_cache.stamp_empty_line(is_empty.then(|| {
            crate::field_paragraph_cache::align_offset_for_ink(
                0.0,
                content_width,
                computed.text_align,
                ctx.direction,
                caret_width,
            ) - align_off
        }));
        // Vertical placement of the single line inside a box taller than one
        // row (opt-in; `Top` ⇒ `PADDING.top`, byte-identical). The line aligns
        // within the PADDED content box (height `box_h − top − bottom`), and
        // `PADDING.top` is re-added so `Bottom` respects the bottom pad and
        // `Center` stays centered within the padding. Stamped into
        // `v_align_offset` so every vertical x-site (caret y, selection,
        // hit-test, IME anchor) tracks the drawn line.
        //
        // The centered unit is the field's RESERVED LINE BOX — the caret-bar
        // height `caret_height` (`resolved_font_size × line_height_factor`,
        // stamped above) — NOT the shaped paragraph's tight intrinsic
        // (`para.intrinsic_size().height`, the font's natural line box, `≈
        // font`). The caret spans the reserved line box, so centering THAT box
        // centers the caret. Centering the shorter shaped ink instead left the
        // taller caret bar — pinned to the ink's top — hanging below the
        // centered ink and riding the box's bottom edge (the pre-fix caret-
        // rides-low defect). `Renderable::layout` reserves exactly this line
        // box (`caret_height + padding`) for the intrinsic height, so at the
        // natural one-row box the slack is EXACTLY 0 and every variant
        // coincides with the historical `PADDING.top` — `Top` stays
        // byte-identical (`offset(..) == 0` for `Top` regardless of the basis).
        // w5-172 — the closed-field row's room sits evenly above and below the
        // line, so at the natural (row) height the content box IS the line box
        // and every vertical-align variant coincides with `Top`.
        // Never more room than the content box holds beyond the line: an
        // oversized padding leaves the line at the padding's edge, in the box.
        let (v_off, glyph_y) = crate::field_paragraph_cache::single_line_origins(
            &*para,
            bounds.size,
            padding,
            caret_height,
            Self::row_room(caret_height, !self.chromeless),
            self.vertical_align,
        );
        self.v_align_offset.set(v_off);
        // Ink centering WITHIN the reserved line box: the shaped paragraph
        // is TIGHTER than the reserved `caret_height` line box (`font ×
        // line_height_factor`), and anchoring it at the box TOP dropped all
        // the leading BELOW the glyphs — the ink read ~3px high against a
        // Dropdown of the same 28px chrome (the Support-Desk "subject text
        // isn't centered" finding). Distribute the slack evenly, shifting
        // the GLYPH-anchored ink (paragraph, selection highlight, squiggle,
        // preedit underline — all para-relative) together; the CARET keeps
        // spanning the full reserved line box at `v_off` (the native look:
        // a caret slightly taller than the glyphs it brackets), as do the
        // blink-damage sliver + IME anchor (`v_align_offset`, stamped
        // above, is line-box-anchored and unchanged).
        //
        // w5-171a / w5-172: the line's place in its box is the CAP BAND's,
        // through the one placement door every control label uses (w3-06,
        // `Paragraph::origin_in`).
        let text_origin = Point::new(padding.left + offset, glyph_y);

        self.prepared_geometry.set_detached(PreparedEditor {
            insets: content_insets,
            computed,
            focused: is_focused,
            caret_height,
            para,
            empty: is_empty,
            origin: text_origin,
            // A single line does not scroll vertically.
            content_scroll: 0.0,
            line_top: v_off,
            caret_width,
        });
    }

    /// Publish the shared model revision and committed observations after
    /// releasing the mutable model borrow. Signal delivery remains deferred.
    fn publish_observation(&self) {
        self.actions.publish();
    }

    /// Collapse the selection and place the caret at the END of the content
    /// (`content` in USV units). No-op if no caret is installed (pre-arena
    /// insertion). Drives the `caret_to_end_on_focus` builder from `FocusGained`
    /// — the Excel edit-from-value caret seed.
    fn caret_to_end_content(&self) {
        let usv_len = {
            let model = self.model.borrow_untracked();
            model.byte_to_caret_pos(model.len())
        };
        if let Some(caret) = self.caret.peek().as_ref() {
            caret.set_position(usv_len);
        }
    }

    /// **Install the spell-check provider** — the production seam that makes
    /// squiggles + the right-click correction menu real.
    ///
    /// On macOS with `--features spellcheck` this is already done for you (the
    /// system dictionary). Call this to override it with your own backend, or
    /// to bring one where the OS has none. The provider must be `Send + Sync`:
    /// a pass runs it OFF the main thread. Installing scans the current text
    /// immediately, and every committed edit re-scans by itself. A `password`
    /// field is FORCED off — redacted text must never reach a dictionary — and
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
    /// SYNCHRONOUSLY — the spans are readable the instant this returns. NOTE
    /// the runner honors the SAME gate production does, so a `password` field
    /// yields no spans here either.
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

    /// Produce a string of `•` (U+2022 BULLET) characters, one per
    /// grapheme cluster of the bound model's text — the masked display, built
    /// by the same [`DisplayMap`] a masked field paints.
    ///
    /// [`DisplayMap`]: openapp_text::DisplayMap
    pub(crate) fn password_glyphs(&self) -> String {
        openapp_text::DisplayMap::new(&self.plaintext(), openapp_text::DisplayFold::Mask)
            .display()
            .to_owned()
    }

    /// AccessKit `value` accessor — the AX adapter consumes; tests
    /// reach via the `ax_value_for_test` shim.
    ///
    /// A `text_transform` is DISPLAY-only, so the AX value carries the MODEL
    /// text (assistive tech reads what was typed, exactly as a CSS
    /// `text-transform` does not alter the accessibility tree) — only
    /// `password` mode redacts the AX value.
    pub(crate) fn ax_value(&self) -> String {
        if self.password {
            self.password_glyphs()
        } else {
            self.plaintext()
        }
    }

    /// **The SSOT display string the paint body shapes** — the display of the
    /// field's [`DisplayMap`](openapp_text::DisplayMap): bullets for a masked
    /// field, the resolved case fold, or the model verbatim. The MODEL value is
    /// never mutated; the caret / selection / hit-test map between the two byte
    /// scales through the same map.
    #[cfg(any(test, feature = "__test-support"))]
    fn display_string(&self) -> String {
        self.paragraph_cache
            .display_map(&self.model)
            .display()
            .to_owned()
    }

    /// Read the model's full plaintext via the shared `openapp_text::SharedTextModel<M>`.
    ///
    /// Routes through the `BytePos`-typed range of
    /// `TextModel::text_slice`.
    fn plaintext(&self) -> String {
        let model = self.model.borrow_untracked();
        let len = model.len();
        if len == BytePos(0) {
            return String::new();
        }
        model.text_slice(BytePos(0)..len).into_owned()
    }

    /// Plaintext accessor consumed by the `Findable::find` impl.
    pub(crate) fn revision_for_findable(&self) -> u64 {
        self.model.borrow_untracked().version()
    }

    pub(crate) fn plaintext_for_findable(&self) -> String {
        self.plaintext()
    }

    /// Mutate-the-model accessor consumed by the
    /// `Findable::replace` impl in `findable_impls.rs`. The borrow is
    /// scoped — `borrow_mut` is taken inside the inner block, the
    /// `Result` propagates out, then the version Signal is bumped.
    /// This separation prevents any nested borrow conflict with the
    /// version Signal subscriber chain.
    pub(crate) fn replace_for_findable(
        &self,
        range: core::ops::Range<usize>,
        with: &str,
    ) -> Result<usize, openapp_text::TextError> {
        self.actions.replace_for_find(range, with)
    }

    /// Find-highlight setter consumed by
    /// `Findable::highlight_match` / `Findable::clear_find_highlights`.
    pub(crate) fn set_find_highlight_for_findable(&self, range: Option<core::ops::Range<usize>>) {
        self.find_highlight.set_if_changed(range);
    }

    /// `Findable::begin/commit_replace_all_transaction`
    /// support seam. Runs `f` against the bound model coerced to
    /// `&mut dyn Any`. The borrow is scoped to this call: each
    /// invocation (begin / commit) takes its own `borrow_mut`,
    /// runs the closure, drops the borrow at function return. Between
    /// begin and commit the FindBar's `replace` walk takes separate
    /// `borrow_mut` calls per `replace_for_findable` invocation — no
    /// concurrent borrow held across the begin/commit window.
    /// Open a Replace-All undo transaction through the object-safe
    /// [`TextModel::try_begin_transaction`] transaction door. Returns
    /// `true` when the bound model owns an undo history that accepted the
    /// bracket (any `EditHistory<_>`, `StyledString`, …); `false` for a
    /// history-less model, whose replaces then run unbracketed (nothing to
    /// group). Supersedes the concrete `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()`,
    /// which silently dropped the bracket for every non-`String` inner buffer
    /// (witness: `EditHistory<GapBuffer>` → N undo steps instead of one).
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
    pub fn find_highlight_for_test(&self) -> Option<core::ops::Range<usize>> {
        self.find_highlight.peek()
    }

    /// Test-support: drive the production click hit-test (`place_caret_at`)
    /// against the prepared geometry (`layout_bounds` + `paragraph_cache` +
    /// the prepared alignment offset), returning whether the caret moved.
    /// Lets a witness pin that a click resolves to the byte under the PAINTED
    /// (aligned) ink without standing up a full runtime.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn place_caret_at_for_test(&self, pos: Point<Committed>) -> bool {
        self.place_caret_at(pos)
    }

    /// Test-support accessor for the `pub(crate) ax_value` function.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ax_value_for_test(&self) -> String {
        self.ax_value()
    }

    /// Test-support: the SSOT DISPLAY string the paint body shapes — password
    /// redaction OR the resolved `text_transform` case fold OR the verbatim
    /// model text. A witness pins that a `.text_transform(..)` field DISPLAYS
    /// the folded glyphs while [`TextFieldHandle::text`] still returns the raw
    /// model.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn display_string_for_test(&self) -> String {
        self.display_string()
    }

    /// Test-support: the selection-highlight bounding rect in LOCAL
    /// (bounds-relative) coords, via the production
    /// [`crate::editor::caret::selection_local_rect`] resolver — so a witness can pin that
    /// a `text_transform` field maps the selection onto the FOLDED display byte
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
            Point::new(
                self.resolved_padding().left + self.align_offset.get(),
                self.v_align_offset.get(),
            ),
        )
    }

    /// Test-support: the resolved [`openapp_text::TextStyle`] the shaper is
    /// handed for `theme` (dummy color). Lets a witness pin that a builder
    /// override (decoration / letter_spacing / word_spacing) actually reaches
    /// the style fed to the paragraph shaper — the SSOT the paint path shapes
    /// with — without re-deriving Skia geometry.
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
            &crate::typography::editor_cascade(theme, &self.slots, self.text_kind),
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
            crate::typography::editor_cascade(theme, &self.slots, self.text_kind)
        };
        crate::field_paragraph_cache::typography_key(
            &resolve(a.0),
            Self::EDITOR_SHAPE,
            &self.paragraph_options(&resolve(a.0)),
            a.1,
        )
        .with_text_kind(self.text_kind)
            == crate::field_paragraph_cache::typography_key(
                &resolve(b.0),
                Self::EDITOR_SHAPE,
                &self.paragraph_options(&resolve(b.0)),
                b.1,
            )
            .with_text_kind(self.text_kind)
    }

    /// Test-support: read the current `version` Signal value.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn version_for_test(&self) -> u64 {
        self.observation.publication.render_revision_signal().peek()
    }

    /// Test-support: peek at the registered `TextModelToken`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn token_for_test(&self) -> TextModelToken {
        self.caret
            .peek()
            .as_ref()
            .map_or(TextModelToken::new(0), |caret| caret.model_id().to_token())
    }

    /// Test-support: append `text` to the bound model and bump
    /// version. Mirrors the production `TextInput` path.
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

    /// __test-support: drive the commit convergence point
    /// ([`openapp_text::SharedTextModel`]) WITHOUT mutating the model —
    /// the production caret-only paths publish exactly this way. Used by
    /// the behavioral witness to prove the fire-on-text-CHANGED guard
    /// suppresses a caret-only publish (the text is unchanged).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn publish_observation_for_test(&self) {
        self.publish_observation();
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> Renderable for TextField<M> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Subscribe to the version signal so any mutation forces a
        // repaint.
        let _v = self.observation.publication.render_revision_signal().get();

        // Runtime and explicit detached fixtures prepare before painting.
        // Painting consumes the prepared snapshot; it never publishes geometry.
        let PreparedEditor {
            insets,
            computed,
            para,
            empty: is_empty,
            origin: text_origin,
            ..
        } = self
            .prepared_geometry
            .peek()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let text_origin = crate::prepared_paint::point(
            ctx,
            &self.layout_bounds,
            self.layout_bounds.is_bound(),
            text_origin,
        );

        // Card `w3-03` — this body paints UNDIMMED: every state rung's opacity
        // (the disabled dim included) is the runtime's STATE layer, which
        // composites the whole node — fill, label, icon, caret — once
        // (`Widget::state_opacity`).
        {
            // Background fill (rounded rect) per the resolved style. With
            // the SA31 default theme this paints a white pill with a 4px
            // corner radius — the visible widget chrome.
            // CARD A7 / B5 / `style-one-storage` — the declared chrome
            // (`background` / `border` / `corner_radius`) is the base of
            // `computed` (the one resolver: declared base over the pack, the
            // live state slots over it), so `computed.*` already carries
            // `declared > default-pack` for the resting state and `state slot >
            // declared` while a matching slot is active; the in-cell grid
            // editor's `.corner_radius(0.0)`
            // square chrome still wins over the themed pill (the property folds
            // onto the base).
            let chrome_radius = computed.corner_radius;
            let chrome_bg = computed.fill(ctx.app_theme());
            let chrome_border = computed.border(ctx.app_theme());
            // `chromeless` (crate-internal, composite hosts): the HOST paints
            // the surface + outline — skipping the pill here prevents the
            // nested double-chrome (NumberField substrate).
            if !self.chromeless {
                ctx.painter.fill_rrect(bounds, chrome_radius, &chrome_bg);
                // Resting frame from the resolved sub-theme (`TextFieldTheme::base
                // .border`) — without it a white field on a white card is
                // invisible (the Support-Desk modal finding).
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
                // focus-outline — the resolved slot stack's ring (the text
                // family's focus_visible is plain focus), through the one
                // painter. A chromeless host paints its own.
                let fallback = openapp_style::defaults::text_field_slots(ctx.app_theme());
                let armed = openapp_style::armed_outline_reach(&self.slots, &fallback);
                self.effects.paint_outline(
                    ctx,
                    bounds,
                    chrome_radius,
                    computed.outline(ctx.app_theme()),
                    armed,
                );
            }

            // **Paint-damage garble fix (single-line overflow clip).** The
            // paragraph is laid out at INFINITE width (`width_centipx(f32::INFINITY)`
            // below) and drawn from a `text_origin` that now carries the
            // horizontal SCROLL-TO-CARET shift (see the `align_off - scroll` fold
            // below) — so a sentence wider than the field's committed width paints
            // its off-window glyphs (head AND tail) UNCLIPPED, past the box edges,
            // into whatever sits beside the field (here the card interior). That
            // overflow region lies OUTSIDE the field's bounds, so it is never
            // inside the per-keystroke damage clip (a content edit damages the
            // field's widget-dirty bounds + the caret sliver, both bounded by
            // `bounds`). On partial-repaint frames the escaped glyphs are
            // therefore never cleared: each keystroke re-draws the whole
            // (unclipped) paragraph but only the in-bounds columns reach the
            // surface, leaving the out-of-bounds ink as an accumulating smear of
            // overlapping glyphs from prior frames (the user's live "at so||ie
            // poi||it" garble). Clipping the text / squiggle / caret to `bounds`
            // keeps ALL field ink inside the damage-tracked region, so a partial
            // frame renders byte-identically to a full repaint (the clear==repaint
            // invariant, scoped to the field). The scroll keeps the CARET inside
            // the box as the line overflows; the glyphs beyond the box are clipped
            // here. The background rrect above is intentionally OUTSIDE the clip
            // (it fills exactly `bounds`, so clipping it would be a no-op).
            ctx.painter.save();
            ctx.painter.clip_rect(
                openapp_geo::ContentInsets::new(if self.chromeless {
                    Insets::ZERO
                } else {
                    chrome_border.insets()
                })
                .content_rect(bounds),
            );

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
                |ctx| {
                    if !(is_empty)
                        && let Some(decoration) = self.paragraph_decorations.get()
                        && (decoration.underline != openapp_paint::ParagraphUnderline::None
                            || decoration.strikethrough)
                    {
                        let paragraph: &dyn openapp_paint::Paragraph = &*para;
                        let lines = paragraph.decoration_lines_for_viewport(
                            bounds.origin.y - text_origin.y,
                            bounds.origin.y + bounds.size.height - text_origin.y,
                        );
                        for chunk in lines.chunks(128) {
                            for rect in openapp_paint::paragraph_decoration_rects(
                                chunk,
                                decoration.underline,
                                decoration.strikethrough,
                                text_origin,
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
            // Close the single-line overflow clip opened after the background
            // fill (keeps all text/caret/squiggle ink inside `bounds`).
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
impl<M: TextModel + 'static> crate::editor::probe::EditorProbeTarget for TextField<M> {
    fn probe_caret_follow_source(&self) -> u64 {
        self.caret_follow.id_for_test_support()
    }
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
        "TextField"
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

impl<M: TextModel + 'static> TextField<M> {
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
        // w6-04a2a — the ONE caret view (`editor::caret`): TextField's frame is
        // its single line's box — the paint-stamped insets (bounded by the
        // laid-out size), the alignment offset and the vertical-align offset
        // the paint body drew the line at, read at query time (a diverging
        // frame would leave the blink sliver / IME anchor off the drawn
        // caret; the selection rect shares the same origin).
        let geometry = Rc::clone(&self.prepared_geometry);
        let bounds = Rc::clone(&self.layout_bounds);
        let align = Rc::clone(&self.align_offset);
        let v_align = Rc::clone(&self.v_align_offset);
        let caret_h = Rc::clone(&self.caret_height);
        let frame = Box::new(move || {
            let prepared = geometry.peek()?;
            let insets = prepared.insets;
            let padding = bounds
                .get()
                .map_or(insets, |b| insets.bounded(b.size))
                .edges();
            Some(crate::editor::caret::CaretFrame {
                origin: Point::new(padding.left + align.get(), v_align.get()),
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
impl<M: TextModel + 'static> EditorCore<M> for TextField<M> {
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
    /// non-styled, at the painted alignment origin (`PADDING` + horizontal
    /// align-offset + vertical align-offset). A masked field's cache says so
    /// ([`FieldParagraphCache::masks`](crate::field_paragraph_cache::FieldParagraphCache::masks)),
    /// so `place_at` places the caret at the end instead of hit-testing the
    /// bullet paragraph.
    fn edit_target<'a>(&'a self, caret: &'a Caret) -> crate::editor::caret_edit::EditTarget<'a, M> {
        crate::editor::caret_edit::EditTarget {
            model: &self.model,
            caret,
            paragraph_cache: &self.paragraph_cache,
            single_line: true,
            styled: false,
            pad_left: self.resolved_padding().left + self.align_offset.get(),
            pad_top: self.v_align_offset.get(),
        }
    }
}

impl<M: TextModel + 'static> TextField<M> {
    /// **C4 — click-to-position.** Build an [`crate::editor::caret_edit::EditTarget`] over
    /// this field's model / caret / paragraph-cache + geometry and delegate to
    /// the shared [`crate::editor::caret_edit::place_at`] (hit-test the window-local
    /// `pos` against the painted paragraph → caret position). Returns `true` when
    /// the caret was moved (the caller then calls [`EventCtx::damage_caret`]).
    /// A no-caret-installed field (pre-focus race) or an unresolvable click
    /// returns `false`. Password fields place the caret at the end (native
    /// secure-field behavior — handled inside `place_at`).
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
    ///   `TextModel::replace` — the plain base model carries no per-run style) +
    ///   "Add to Dictionary" + "Ignore", then Cut/Copy/Paste/Select-All;
    /// - **otherwise (or no provider):** EXACTLY the default editable-text menu (a
    ///   strict superset — no regression).
    ///
    /// `EventResult::Ignored` only when the widget opted out of a context menu
    /// (`no_context_menu()`); otherwise `Handled`.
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
                clipboard: correction_menu::live_ctx,
            },
            || self.spell_rows(pos),
        )
    }

    /// Build the spell-specific menu rows for a right-click at `pos`, or `None`
    /// when the click is not inside a misspelled word (or no provider is
    /// installed). The base `TextField` replaces via `TextModel::replace` (no
    /// per-run style on the plain model).
    fn spell_rows(&self, pos: Point<Committed>) -> Option<correction_menu::SpellRows> {
        crate::editor::spell::model_rows_at(&self.actions, pos, |caret| {
            self.edit_document_factory()(caret)
        })
    }

    /// Keystroke handler: always mutates the shared
    /// `openapp_text::SharedTextModel<M>` model, regardless of registration state. The
    /// model lives
    /// unconditionally in the shared Rc, the IME path mutates the same
    /// underlying model via the registry's adapter, and the handle
    /// path also writes through the same Rc. All three paths converge
    /// on the same `M`.
    ///
    /// **C6 — caret-anchored insert.** Build an [`crate::editor::caret_edit::EditTarget`]
    /// and delegate to [`crate::editor::caret_edit::insert_at_caret`]: the typed `text`
    /// is spliced in AT the caret (or replaces the active selection, collapsing
    /// to the caret), then the caret advances past it. Returns `true` when the
    /// model was mutated (the caller then calls [`EventCtx::damage_caret`]).
    ///
    /// Replaces the pre-C6 END-anchored `replace(len..len, text)` path: typed
    /// text now lands where the caret is, the native-desktop contract. The
    /// caret-aware `EditHistory<openapp_text::GapBuffer>` undo pair is preserved inside
    /// `insert_at_caret` (Cmd/Ctrl+Z restores the pre-keystroke caret).
    ///
    /// **No-caret fallback.** When no `Caret` is installed yet (the
    /// pre-registration race, or a standalone widget driven directly in a unit
    /// test) the insert falls back to the model END — the only meaningful
    /// insertion point without a caret, and the exact pre-C6 behavior, so the
    /// observation publish path still fires.
    fn insert_at_caret(&self, text: &str) -> bool {
        crate::editor::caret_edit::user_edit(
            self,
            crate::editor::caret_edit::UserEdit::Insert(text),
            true,
            self.max_length,
            || self.publish_observation(),
        )
    }

    /// **C6 — caret-anchored Backspace.** Delegate to
    /// [`crate::editor::caret_edit::backspace_at_caret`]: delete the grapheme BEFORE the
    /// caret (or the active selection) and move the caret to the deletion point.
    /// Returns `true` when the model was mutated (the caller then calls
    /// [`EventCtx::damage_caret`]). The caret moves BACK to
    /// `prev_boundary(caret_byte)` (always `<= new len`), so the
    /// next paint's `caret_rect` stays in-range with no separate clamp. No-caret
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

    /// **C6 — caret-anchored forward Delete.** Delegate to
    /// [`crate::editor::caret_edit::delete_at_caret`]: delete the grapheme AFTER the
    /// caret (or the active selection), leaving the caret put. Returns `true`
    /// when the model was mutated (the caller then calls
    /// [`EventCtx::damage_caret`]). With no caret installed forward-delete is a
    /// no-op (there is no caret to delete in front of).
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
        // SA23 / Phase-2 ship-blocker fold: keyboard shortcuts.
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
        // Enter — single-line SUBMIT — is intercepted UPSTREAM in
        // `Widget::handle` (where `ctx` is live), so the GAPS G82
        // `submit_focus` opt-in can call `EventCtx::release_focus`.
        // It never reaches this `ctx`-less handler.
        //
        // C6 — Backspace / forward-Delete are caret-anchored and intercepted
        // in `Widget::handle` (where `ctx` is live for `damage_caret`).
        // They never reach this `ctx`-less keyboard handler.
        //
        // K8 (G56) — Escape falls here and is reported `Ignored` BY DESIGN.
        // A single-line field has no intrinsic cancel action, so Escape is
        // left unhandled so it BUBBLES to ancestor widgets (an enclosing
        // `Container::keys(..)` revert-on-Escape, a modal-dialog dismiss, or —
        // when a find bar is up — the runtime's find-bar Esc chrome). This
        // is stable policy: consumers depend on Escape bubbling. See the
        // type-level "Keyboard" doc section.
        EventResult::Ignored
    }

    // SA23 Fix 2 / C8 — Cmd+C copy, SELECTION-AWARE (native semantics):
    // copies exactly the selected substring; with NO selection, copy is a
    // no-op (the context menu's `has_selection` auto-disable already models
    // this contract; Cmd+A then Cmd+C copies all). A `password(true)` field
    // NEVER copies — native secure fields do not expose their content to the
    // clipboard (pre-C8 this leaked the model plaintext).

    // SA23 Fix 2 / C8 — Cmd+X cut, SELECTION-AWARE (native semantics):
    // copies the selected substring then deletes exactly the selection,
    // collapsing the caret to its start; with NO selection, cut is a no-op.
    // A `password(true)` field never cuts (secure-field clipboard contract).
    //
    // **Phase 3.1 D4 BINDING preserved.** The deletion routes through
    // [`crate::editor::caret_edit::delete_selection`] → the caret-aware
    // [`EditHistory::replace_with_caret`] when the model is the production
    // history — a subsequent Cmd+Z restores both the model AND the caret.

    // SA23 Fix 2 — Cmd+V paste. **P1.8.3-fix**: mutation is
    // unconditional.
    //
    // **Phase 3.1 D4 BINDING (SA64 closure; P3.1.5 carrier).** Routes
    // the paste through [`EditHistory::replace_with_caret`] when the
    // underlying model is an `EditHistory<openapp_text::GapBuffer>`. The post-paste
    // caret advances past the inserted text (matches every modern
    // text editor); pre-D4 v0.1 left the caret pinned (sibling defect
    // of pre-SA57 `handle_text_input`).
}

/// Programmatic-mutation handle for [`TextField`].
///
/// Returned by [`TextFieldBuilder::handle`] BEFORE `.build()`; survives
/// builder consumption. Wraps a shared `openapp_text::SharedTextModel<M>` clone of the
/// widget's bound model — `handle.replace(...)` / `handle.set_text(...)`
/// / `handle.clear()` mutate the same model the widget renders.
///
/// # 8-method surface
///
/// - [`Self::text`] — read full plaintext.
/// - [`Self::length`] — length in bytes.
/// - [`Self::replace`] — replace a byte range, propagating
///   [`TextError`] on malformed range.
/// - [`Self::set_text`] — replace the entire content.
/// - [`Self::clear`] — `set_text("")` shorthand.
/// - [`Self::caret`] — clone the widget's bound [`Caret`] snapshot
///   (read-only).
/// - [`Self::select_all`] — call
///   [`Caret::set_selection`]`(0..length())` on the bound caret.
/// - [`Self::select`] — select an arbitrary USV range on the bound caret
///   (observable via [`Self::selection_signal`]).
/// - [`Self::widget_id`] — canonical [`WidgetId`] once the widget is
///   inserted into a [`openapp_widget::WidgetArena`]; `None` pre-insertion.
///
/// # Cleanup semantic (works-with-stale-state)
///
/// When the widget is dropped, its Rc clone is released. The handle's
/// clone keeps the model alive until the handle itself drops. Continued
/// `replace` / `set_text` / `clear` calls succeed but no longer drive
/// that original widget. A bound handle still writes the caller's value signal,
/// so other active bindings to it follow those edits. Drop handles to invalidate
/// them; this is ordinary Rust shared ownership.
///
/// # Multiple handle clones
///
/// `Clone` shares the underlying Rc — two handle clones observe each
/// other's mutations. Both clones keep the model alive.
pub struct TextFieldHandle<M: TextModel + 'static> {
    actions: crate::editor::ActionsSlot<M>,
    /// The edit gate's refusal reading, shared with the builder from the start.
    refusal: openapp_signals::ReadSignal<Option<crate::TextInputRefusal>>,
    spellcheck: openapp_signals::SignalBinding<bool>,
    inner: openapp_text::SharedTextModel<M>,
    widget_id_cell: openapp_widget::IdPublication,
    caret: Signal<Option<Caret>>,
    /// The field's `submitted` one-shot slot.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    /// The context-menu activation event —
    /// every row of the default OR custom menu fires its `ActionId` here.
    context_menu_activated: Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>>,
    context_menu_owner: std::rc::Weak<crate::context_menu::ContextMenuBinding>,
    /// The field's `blurred` one-shot slot.
    blurred: Rc<crate::lazy_event::LazyEvent<String>>,
    /// Shared observation Signal bundle. Cloned from the
    /// builder; the widget body keeps another clone and writes to the
    /// signals on every model mutation (`version` bump). User code
    /// reads via `text_signal()` / `length_signal()` / `caret_signal()`
    /// / `has_focus_signal()`.
    observation: Rc<crate::editor::observation::EditorObservation>,
}

impl<M: TextModel + 'static> Clone for TextFieldHandle<M> {
    fn clone(&self) -> Self {
        TextFieldHandle {
            actions: Rc::clone(&self.actions),
            refusal: self.refusal.clone(),
            spellcheck: self.spellcheck.clone(),
            inner: self.inner.clone(),
            widget_id_cell: self.widget_id_cell.clone(),
            submitted: Rc::clone(&self.submitted),
            context_menu_activated: Rc::clone(&self.context_menu_activated),
            context_menu_owner: self.context_menu_owner.clone(),
            blurred: Rc::clone(&self.blurred),
            caret: self.caret.clone(),
            observation: Rc::clone(&self.observation),
        }
    }
}

impl<M: TextModel + 'static> crate::PrepareEditor for TextFieldHandle<M> {
    fn prepare(&self) -> Result<(), crate::EditorPreparationError> {
        if self.composition_range().is_some() {
            Err(crate::EditorPreparationError::Composing)
        } else {
            Ok(())
        }
    }
    fn cancel(&self) {
        self.abort_composition();
    }
}

impl<M: TextModel + 'static> TextFieldHandle<M> {
    /// Prepare this editor before a form applies. Active native composition
    /// refuses Apply; Cancel aborts that composition through the existing model.
    pub fn preparation(&self) -> crate::EditorPreparation {
        crate::EditorPreparation::new(self.clone())
    }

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
    /// Routes through the `BytePos`-typed range of
    /// `TextModel::text_slice`.
    pub fn text(&self) -> openapp_text::TextView {
        self.inner.text_view()
    }

    /// Length of the bound model in bytes.
    ///
    /// Internally [`TextModel::len`] returns `BytePos`; the public `length()`
    /// API is `usize`-typed — the caller-visible units are bytes either way.
    /// Extract via `.0` at the publication boundary.
    pub fn length(&self) -> usize {
        self.inner.borrow_untracked().len().0
    }

    /// Replace a byte range with `replacement`. Propagates
    /// [`TextError::InvalidByteRange`] on malformed ranges
    /// (`start > end`, `end > len`, or non-UTF-8-boundary endpoints) per
    /// [`TextModel::replace`]'s contract.
    /// Returns the new caret byte position on success.
    ///
    /// The public `replace(Range<usize>)`
    /// API takes a byte range and returns a byte position; the
    /// internal model calls `replace(Range<BytePos>) ->
    /// Result<BytePos, _>` — wrap at the entry and
    /// unwrap at the exit.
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

    /// Replace the entire content with `text`. Shorthand for
    /// `self.replace(0..self.length(), text)`. Silently swallows
    /// [`TextError`] — a debug-only assertion fires if the underlying
    /// replace yields `Err`.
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

    /// Clear the bound model. Shorthand for `self.set_text("")`.
    pub fn clear(&self) {
        self.set_text("");
    }

    /// The byte range of the field's active IME composition (preedit), or
    /// `None` when no composition is in flight.
    ///
    /// Non-`None` only between the first preedit of a composition session and
    /// its commit / cancel. Lets a caller observe — or reconcile its own
    /// external writes around — an in-progress composition. Mirrors
    /// [`openapp_text::TextModel::composition_range`].
    pub fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.borrow_untracked().composition_range()
    }

    /// Cancel any in-flight IME composition, restoring the pre-composition
    /// buffer and recording **no** undoable edit (the model's
    /// [`abort_composition`](openapp_text::TextModel::abort_composition)
    /// primitive). Returns `true` iff a composition was actually cancelled;
    /// a no-op returning `false` when none is active.
    ///
    /// The `signal → field` effect of [`text_field_bound`] calls
    /// this to settle an active composition BEFORE an external `Signal` write
    /// lands, so the write never replaces the buffer out from under the marked
    /// composition range (which would leave the range dangling into stale text
    /// and corrupt the next IME commit). Publishes the observation signals on a
    /// real cancel.
    pub(crate) fn abort_composition(&self) -> bool {
        crate::editor::caret_edit::abort_composition(&self.inner)
    }

    /// Clone the widget's bound [`Caret`] (read-only snapshot). Returns
    /// `None` until the widget has been inserted into an arena (the
    /// caret is allocated by [`openapp_widget::EditorMount::ime`] in
    /// production; tests may install one via the widget's
    /// `install_caret_for_test` shim).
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

    /// Select the full document — invokes
    /// [`Caret::set_selection`]`(CaretPos(0)..usv_len)` on the bound
    /// caret if one is installed. No-op pre-insertion.
    ///
    /// [`Caret::set_selection`] takes `Range<CaretPos>` (USV-counted);
    /// the byte length from [`TextModel::len`] converts to
    /// `CaretPos` via [`TextModel::byte_to_caret_pos`] at the
    /// call site. Mirrors the Cmd/Ctrl+A path in
    /// `TextField::handle_key_down`.
    pub fn select_all(&self) {
        crate::editor::selection::select_all(crate::editor::selection::model_selection(
            &self.actions,
            &self.inner,
            &self.caret,
        ));
    }

    /// Collapse the selection and place the caret at the END of the content
    /// (the `caret_to_end_on_focus` builder's programmatic sibling).
    ///
    /// Converts the byte length ([`TextModel::len`]) to a `CaretPos` (USV) via
    /// [`TextModel::byte_to_caret_pos`] and calls [`Caret::set_position`], so
    /// typing appends. No-op if no caret is installed yet (pre-arena insertion).
    /// The in-cell grid editor calls this at mount (post-insert) to seed the
    /// Excel edit-from-value caret synchronously, independent of the (deferred)
    /// `FocusGained` dispatch.
    pub fn caret_to_end(&self) {
        let usv_len = {
            let model = self.inner.borrow_untracked();
            model.byte_to_caret_pos(model.len())
        };
        if let Some(caret) = self.caret.peek().as_ref() {
            caret.set_position(usv_len);
        }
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
    /// responsibility" note.
    pub fn select(&self, range: Range<usize>) {
        crate::editor::selection::select_model_range(&self.inner, &self.caret, range);
    }

    /// Canonical [`WidgetId`] minted by [`openapp_widget::WidgetArena::insert_dyn`].
    /// Returns `None` until the widget has been inserted; once the arena
    /// writes through [`openapp_widget::MountCtx::publish_id`], the cell is populated and
    /// every handle clone observes the same id.
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.widget_id_cell.read_only().peek()
    }

    /// Observe this editor's canonical mounted identity without retaining its
    /// editing model. None before insertion and after the widget is severed.
    /// Read it when acting; a replacement editor has a new identity.
    /// An inactive widget awaiting deferred teardown may still have an identity;
    /// focus requests remain subject to the runtime's visibility validation.
    pub fn widget_id_signal(&self) -> openapp_signals::ReadSignal<Option<WidgetId>> {
        self.widget_id_cell.read_only()
    }

    // ── P1.8.4 Signal observers ───────────────────────────────────────

    /// **ONE-SHOT event: the field was submitted** (with the keystroke its
    /// `submit_key` names; Shift+Enter by default), fired with the text at
    /// submit time — the same event [`TextFieldBuilder::submitted`] mints.
    /// Subscribe and keep the `Subscription` alive.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// **ONE-SHOT event: the field lost keyboard focus** inside its window
    /// (not a window deactivation), fired with the text at that moment (the
    /// same event [`TextFieldBuilder::blurred`] mints). Subscribe and keep the `Subscription` alive.
    pub fn blurred(&self) -> Event<String> {
        self.blurred.get()
    }

    /// Reactive plaintext mirror. Updates on every model mutation
    /// (keystroke, paste, IME commit, Findable replace, undo/redo,
    /// programmatic `replace` / `set_text` / `clear` through this
    /// handle).
    ///
    /// Subscribers (passed through `derived(...)` or `effect(...)`)
    /// observe the new value on the next signal flush (the
    /// write-now / observe-next-frame discipline). Each publication allocates
    /// a `String` — high-throughput
    /// callers prefer [`Self::length_signal`] (cheap usize) or read
    /// via [`Self::text`] without subscribing.
    ///
    /// `Signal<String>` is an owning handle; the `clone()` is cheap
    /// (refcount bump) and shares the same cell.
    pub fn text_signal(&self) -> openapp_signals::ReadSignal<openapp_text::TextView> {
        self.observation.publication.text_signal()
    }

    /// Reactive byte-length mirror. Cheap — `usize` cell update on
    /// every model mutation. `Signal<usize>` is an owning handle;
    /// `clone()` shares the cell.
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

    /// Reactive focus flag: `true` while the widget's node carries the
    /// runtime's `FOCUS` pseudo-state bit (one source, the
    /// arena's node states, derived here; nothing in the widget writes it).
    /// Pre-insertion (no widget id yet) the flag is `false`. A
    /// `ReadSignal<bool>`; `clone()` shares the derivation.
    pub fn has_focus_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.observation.has_focus.clone()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — incl. P2.5 + P2.6 hidden hooks
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> openapp_widget::Sizable for TextField<M> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<M: TextModel + 'static> TextField<M> {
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

impl<M: TextModel + 'static> Widget for TextField<M> {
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
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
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
                self.publish_observation();
            })
        {
            return result;
        }

        if crate::editor::caret_edit::breaks_typing_run(e) {
            self.model.borrow_mut().break_typing_run();
        }

        // Card IG — disabled input gate. A `disabled(true)` field is inert to
        // ALL input. `is_focusable()` is false so the tab-ring, the
        // auto-focus-fallback and the auto-focus-at-mount registration never
        // focus it — but a plain click's own `request_focus` (the MouseDown arm
        // below) AND every mutating edit arm BYPASS focusability, so short-
        // circuit the whole dispatch here. Returns `Ignored` (not `Handled`) so
        // a disabled control is click-transparent to its container, matching a
        // native disabled input. `peek()` reads the reactive flag without
        // subscribing (this is event dispatch, not a reactive scope).
        if !self.actions.gate.permits_input() {
            return EventResult::Ignored;
        }
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
            ..
        } = e
        {
            if self.model.borrow_untracked().composition_range().is_none()
                && self.key_claim.peek().claims(key, modifiers)
            {
                self.claimed_keys.fire(openapp_widget::KeyEvent::new(
                    key.clone(),
                    *modifiers,
                    *repeat,
                ));
                return EventResult::Handled;
            }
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
                } else if self.caret_to_end_on_focus {
                    // Excel edit-from-value: seed the caret past the existing
                    // content (collapsed). Select-all wins when both are set (it
                    // already lands the caret at the end).
                    self.caret_to_end_content();
                    ctx.damage_caret();
                    ctx.damage_selection();
                }
                EventResult::Handled
            }
            UiEvent::FocusLost => {
                // Commit-on-blur. A focus change inside the window clears this
                // node's FOCUS bit before the loss is delivered; a WINDOW
                // deactivation delivers the same event while the field keeps
                // the window's keyboard focus (the bit stays set, and the
                // field has focus again on reactivation). Only the first is a
                // blur. Enter (submit) is handled in the KeyDown arm and never
                // reaches here, so a submit never fires `blurred`. No user
                // code runs here: the payload reaches subscribers at the flush.
                let still_focused = self
                    .observation
                    .node_states
                    .peek()
                    .is_some_and(|bits| bits & openapp_widget::pseudo::FOCUS != 0);
                if still_focused {
                    return EventResult::Handled;
                }
                self.blurred.fire(self.plaintext());
                EventResult::Handled
            }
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
            // C6 — caret-anchored insert. Intercepted HERE (where `ctx` is live)
            // so a real edit can call `ctx.damage_caret()` (solid caret + blink
            // re-anchor + sliver damage), replacing the END-anchored `len..len`
            // append of the old `handle_text_input`.

            // C6 — caret-anchored Backspace / forward-Delete. Intercepted HERE so
            // the edit can `ctx.damage_caret()`; `handle_key_down` (no `ctx`) keeps
            // the Enter/shortcut/Cmd arms. Cmd/Ctrl+Backspace fall through to
            // `handle_key_down` (which ignores it) — line/word delete is v0.2.

            // C5 — keyboard caret navigation (single-line field). Intercept the
            // navigation keys HERE (where `ctx` is in scope) so the move can call
            // `ctx.damage_caret()`; `handle_key_down` (which has no `ctx`) keeps
            // the edit/shortcut arms. ArrowUp/Down are no-ops on a single-line
            // field (no adjacent line) — `move_caret` returns `false`, so no
            // spurious repaint. Home/End/Cmd+arrow are doc bounds; Alt+arrow is
            // word; plain Left/Right are graphemes. A vertical arrow that moved
            // nothing is not the field's (`single_line_nav_result`): it bubbles.

            // Enter — single-line SUBMIT. Intercepted HERE (where `ctx` is
            // live) rather than in the `ctx`-less `handle_key_down` so the
            // GAPS G82 `submit_focus` opt-in can reach
            // `EventCtx::release_focus`. Enter NEVER inserts a newline (the
            // field is single-line). Which Enter submits is the `submit_key`
            // policy (default Shift+Enter; plain Enter is left to an
            // enclosing default action unless the field opted in).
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
                // Snapshot the text FIRST (the same snapshot-first discipline
                // the old `handle_key_down` arm used, so a re-entrant hook
                // cannot re-borrow mid-call). The crate-internal composition
                // seam runs synchronously (see `TextFieldBuilder::submit_hook`),
                // THEN — owner ruling #1 — the public `submitted` one-shot fires
                // (delivered at the flush) with the text at submit time.
                let text = self.plaintext();
                if let Some(hook) = self.submit_hook.as_ref() {
                    hook(&text);
                }
                crate::editor::caret_edit::submit(
                    ctx,
                    &self.submitted,
                    text,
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
    /// out, no focus, no keyboard, no IME, no selection). A `read_only` field
    /// stays focusable (it is still selectable + copyable). `peek()` reads the
    /// reactive disabled flag WITHOUT subscribing — this is a focus-system
    /// query, not a reactive scope.
    fn is_focusable(&self) -> bool {
        self.actions.gate.permits_input()
    }

    /// Tab opt-in (`caret_to_end_on_focus`'s sibling config, `wants_tab` builder).
    /// Default `false` (a bare Tab cycles focus before reaching this field); the
    /// in-cell grid editor sets it so Tab is delivered here and BUBBLES to the
    /// editor host as a commit key (this field's own `handle` ignores Tab).
    fn wants_tab(&self) -> bool {
        self.wants_tab
            || (self.actions.gate.permits_input()
                && self.model.borrow_untracked().composition_range().is_none()
                && self.key_claim.peek().claims_plain(&Key::Tab))
    }

    /// The framework IME model path (pre-edit + commit) is INERT for a
    /// `read_only` field (it stays focusable / selectable / copyable, but must
    /// not have its selection collapsed / caret moved / version bumped by IME)
    /// and for a `disabled` field (inert to ALL input; defense-in-depth for the
    /// programmatically-focused case, since a disabled field is already
    /// non-`is_focusable`). Read by `Runtime::focused_is_ime_model_target`.
    fn accepts_text_input(&self) -> bool {
        self.actions.gate.permits_edit()
    }

    /// **Secure-input gate — the SECURE (`password(true)`) IME contract.** A
    /// masked field masks its glyphs to bullets, refuses copy/cut, and is
    /// excluded from find; this extends that posture to the OS IME seam. The
    /// runtime reads it to DISABLE the OS IME (`set_ime_allowed(false)`, the
    /// winit analogue of macOS's `NSSecureTextField`), to keep the field OUT of
    /// the framework IME model path (no preedit stored), and to anchor NO
    /// candidate window over the caret — so a CJK/JP/KR candidate IME can never
    /// observe or surface the typed password. Latin keystrokes (the
    /// KeyboardInput→TextInput path) still type normally; only IME composition
    /// is severed. See [`Widget::secure_text_input`]. Read by
    /// `Runtime::focused_is_secure_text_input` / `focused_is_ime_model_target`.
    fn secure_text_input(&self) -> bool {
        self.password
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The band's floor (`crate::flex_helper::FIELD_BAND_FLOOR`) is
    /// the node's minimum: a declared `.width(..)` below it gets the floor (a
    /// `.min_width(..)` wins). The height twin: the line box (the box
    /// reserved so the text is never clipped) is the minimum height.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let (line_box, padding, chrome) = self.intrinsic_inputs(cascade);
        let line_box = Self::textfield_intrinsic(None, line_box, padding, chrome).height;
        crate::flex_helper::floor_min_height(
            crate::flex_helper::floor_min_width(
                self.layout_style().resolve_spacing(&cascade.spacing),
                crate::flex_helper::FIELD_BAND_FLOOR,
            ),
            line_box,
        )
    }

    fn type_name(&self) -> &'static str {
        "TextField"
    }

    /// The field's width tracks the available
    /// width (floored at 120px); the height is a fixed line box. So it is
    /// width-DEPENDENT and sources its first-class connected-tree size from a
    /// `width→Size` closure returning
    /// `Self::textfield_intrinsic` at the RESOLVED width — replacing the
    /// capture-from-bridge channel.
    ///
    /// `theme` is the cascaded style the connected-tree solve hands us; it used
    /// to be `_theme` (ignored), which froze the first-class reserved height at
    /// `DEFAULT_FONT_SIZE` exactly as `Renderable::layout` did. The font size is
    /// resolved HERE, on the `&self` borrow, and captured BY VALUE into the
    /// returned `'static` closure (which outlives this borrow, so it cannot
    /// re-read `self`). The reactive edges the resolve registers
    /// (`font_size` override + the a11y prefs) therefore land on the measure
    /// pass's tracking scope — which is what makes a `text_scale` write
    /// re-measure the field, not merely repaint it.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.stamp_display_fold(theme);
        let _ = self.observation.publication.render_revision_signal().get();
        let (line_box, padding, chrome) = self.intrinsic_inputs(theme);
        let resolved = crate::typography::editor_cascade(theme, &self.slots, self.text_kind);
        let style = crate::typography::editor_text_style(
            &resolved,
            openapp_paint::Color::default(),
            Self::EDITOR_SHAPE,
        );
        let map = self.paragraph_cache.display_map(&self.model);
        let hint_text = self.placeholder.get();
        let hint = self.paragraph_cache.placeholder_display(&hint_text);
        let display = if map.display().is_empty() {
            hint.as_ref()
        } else {
            map.display()
        };
        let options = self.paragraph_options(&resolved);
        let typography = crate::field_paragraph_cache::typography_key(
            &resolved,
            Self::EDITOR_SHAPE,
            &options,
            ctx.direction(),
        )
        .with_text_kind(self.text_kind);
        #[allow(clippy::arc_with_non_send_sync)]
        let paragraph = self
            .paragraph_cache
            .geometry_paragraph(
                display,
                crate::field_paragraph_cache::width_centipx(f32::INFINITY),
                &typography,
            )
            .unwrap_or_else(|| {
                std::sync::Arc::new(
                    crate::field_paragraph_cache::shape_single_line(
                        display,
                        &style,
                        options,
                        crate::typography::MEASURE_FALLBACK,
                    )
                    .with_text_kind(self.text_kind),
                )
            });
        let alignment = self.vertical_align;
        Some(Box::new(move |input| {
            let preferred = Self::textfield_intrinsic(input.width, line_box, padding, chrome);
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
            let (_, origin) = crate::field_paragraph_cache::single_line_origins(
                &*paragraph,
                placed,
                edges,
                line_box,
                Self::row_room(line_box, chrome),
                alignment,
            );
            openapp_widget::Measured::new(preferred).with_first_baseline(
                openapp_paint::Paragraph::first_baseline(&*paragraph)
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
        // Card `w3-03`: the layout reads this node's PRODUCED bits.
        if let Some(source) = mount.arena().pseudo_state_source(my_id) {
            mount.bind(&self.node_states, source);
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

    /// Page-scope find participation. A `password(true)`
    /// field (the framework's SECURE input) is [`Excluded`] BY DEFAULT so a
    /// page-wide ⌘F can never surface its redacted content — even when the
    /// query equals the secret text. An `exclude_from_find()` field (the find
    /// bar's own embedded search/replace inputs) is likewise `Excluded`, so it
    /// is skipped by BOTH the precise walk (its `as_findable` is already `None`)
    /// AND the accessible-text fallback. Every other field participates via its
    /// precise byte-range path.
    ///
    /// [`Excluded`]: openapp_widget::FindParticipation::Excluded
    fn find_participation(&self) -> openapp_widget::FindParticipation {
        if self.password || !self.register_as_findable {
            openapp_widget::FindParticipation::Excluded
        } else {
            openapp_widget::FindParticipation::Auto
        }
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when `TextFieldBuilder::accessibility`
    /// was called to opt the widget into AT publishing. Mirrors the
    /// opt-in shape of `Button::accessibility` per
    /// `crates/openapp-widgets/src/button.rs:885-902`.
    ///
    /// The published `value` field carries the bound text-model's
    /// current content via `Self::ax_value` — for `password(true)`
    /// fields this returns the `•` substitution string (mirroring the
    /// visible glyph stream), preserving the password
    /// redaction guarantee at the AT boundary. Reads
    /// `is_disabled.get()` (non-subscribing inside the
    /// `Runtime::publish_ax` call site per the Button sibling rustdoc)
    /// for the `state.disabled` field.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card B — text inputs PUBLISH BY DEFAULT (web
        // parity: an <input> is always in the a11y tree). Name ladder:
        // explicit override > labelled_by relation (resolved at the
        // consumer, not copied here) > unnamed (a11y_audit flags it — unless a
        // labelled_by edge is wired). Value carries the (password-masked)
        // content.
        //
        // a11y-airtight NS-tier — the placeholder is NO LONGER a name rung. A
        // placeholder is a HINT, not the accessible NAME: folding it into `name`
        // made VoiceOver announce the field's LABEL as its placeholder. It now
        // rides the dedicated accesskit Placeholder channel via
        // `state.placeholder` (`ax_node_to_accesskit` → `set_placeholder`), so
        // an unlabelled field is placeholder-hinted but NAME-unset (audit-
        // flagged) rather than mislabelled.
        Some(crate::editor::accessibility::node(
            openapp_a11y::AxRole::TextField,
            self.ax_value(),
            self.placeholder.peek(),
            &self.actions.gate,
        ))
    }

    /// Browse-mode TEXT SEMANTICS (a11y-airtight) — ONE [`AxTextRun`](openapp_a11y::AxTextRun) over the
    /// field's content with per-grapheme `character_lengths` + `word_starts` and
    /// the live caret/selection, so `accesskit_consumer::supports_text_ranges`
    /// flips and VoiceOver reads `AXSelectedTextRange` / `AXNumberOfCharacters`.
    ///
    /// **Secure-field contract:** a `password(true)` field returns `None` — NO
    /// text runs are published, so the secret never enters the AX tree even as
    /// per-grapheme runs (the node `value` is already the `•` mask). This is the
    /// conservative, IME-contract-consistent choice (a secure field also stores
    /// no preedit and anchors no candidate window).
    ///
    /// The run carries the MODEL plaintext (identical to the node `value` for a
    /// non-secure field — `text_transform` is display-only and does not alter the
    /// AX text, exactly as a CSS `text-transform` does not).
    ///
    /// **Pixel geometry (magnifier / Voice-Control caret tracking).** The single
    /// run carries `bounds` + per-character `character_positions` / `widths` read
    /// off the LAST-PAINTED cached paragraph (`Self::ax_geometry_paragraph`) —
    /// the exact `LaidOutParagraph` the painter drew, so the AX geometry and the
    /// on-screen ink can never drift. Degrades to a geometry-less run (the
    /// accesskit contract permits it) before first paint, for a `text_transform`
    /// field (display bytes ≠ AX bytes), or for a pathological single-line field
    /// whose content holds a `'\n'` (many runs, one visual line — the mapping is
    /// ambiguous). A `password(true)` field returns `None` above, so no geometry
    /// (nor text) ever leaks.
    fn accessibility_text(&self) -> Option<openapp_widget::AxTextContent> {
        if self.password {
            return None;
        }
        let text = self.plaintext();
        let para = self.ax_geometry_paragraph(&text);
        let rtl_base = crate::text_ax::ax_base_rtl(&text, para.as_deref());
        // A pathological `'\n'` in a single-line field: only its first line
        // has one visual line of geometry.
        let line0_end = text.find('\n').map_or(text.len(), |i| i + 1);
        // Widget-local text-draw origin (the paint-stamped offsets; h-scroll is
        // folded into `align_offset`, so it rides the run bounds, not positions).
        let base_x = self.resolved_padding().left + self.align_offset.get();
        let base_y = self.v_align_offset.get();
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

impl<M: TextModel + 'static> openapp_widget::__private::WidgetProbes for TextField<M> {
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Free helper — password-substitution algorithm (Pitfall 5)
// ─────────────────────────────────────────────────────────────────────────

/// **BUG 3 — shared helper: bound the `selection_rects(start..end)` boxes of a
/// laid-out paragraph into one LOCAL-coord rect, offset by the field padding.**
///
/// Clamps the byte range to the paragraph's length (the cache can lag a model
/// edit by one paint, exactly like `caret_sliver_local_lined`'s clamp — an un-clamped
/// range would trip `selection_rects`' debug-assert). `None` when the (clamped)
/// range is empty or yields no boxes. Shared by all four editable widgets.
pub(crate) fn selection_bbox_local(
    para: &LaidOutParagraph,
    start: usize,
    end: usize,
    padding_left: f32,
    padding_top: f32,
) -> Option<Rect<Local>> {
    let text_len = para.text_byte_len();
    let lo = start.min(end).min(text_len);
    let hi = start.max(end).min(text_len);
    if lo >= hi {
        return None;
    }
    let rects = para.selection_rects(lo..hi);
    let bounds = Rect::union_all(rects)?;
    Some(Rect::new(
        padding_left + bounds.origin.x,
        padding_top + bounds.origin.y,
        bounds.size.width,
        bounds.size.height,
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// Inline tests
// ─────────────────────────────────────────────────────────────────────────

impl TextFieldHandle<EditHistory<openapp_text::GapBuffer>> {
    /// NumberField's display projection; ordinary public setters remain undoable.
    pub(crate) fn project_display_text(&self, text: &str) {
        self.abort_composition();
        let result = self
            .inner
            .edit_storage(|history| history.project_presentation(text));
        debug_assert!(
            result.is_ok(),
            "display projection failed: {:?}",
            result.err()
        );
    }
}

impl<M: TextModel + 'static> crate::editor::binding::BoundText for TextFieldHandle<M> {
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

impl<M: TextModel + 'static> crate::editor::input::ModelInput<M> for TextField<M> {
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
mod tests {
    use super::*;
    use openapp_text::{EditHistory, TextError};

    /// Wrapper that routes through the shared `openapp-widgets`
    /// test-worker thread (per `crate::test_worker`).
    fn _on_main<R, F>(f: F) -> R
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        crate::test_worker::on_main(f)
    }

    #[test]
    fn text_field_constructs_via_builder() {
        _on_main(|| {
            let _f = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
        });
    }

    #[test]
    fn text_field_with_string_model_compiles() {
        _on_main(|| {
            let _f = text_field(openapp_text::GapBuffer::from("hello")).build();
        });
    }

    #[test]
    fn text_field_with_edit_history_string_model_compiles() {
        _on_main(|| {
            let _f = text_field(EditHistory::new(openapp_text::GapBuffer::from("hello"))).build();
        });
    }

    #[test]
    fn text_field_default_menu_returns_no_entries_when_empty_state() {
        _on_main(|| {
            let f = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
            // This in-crate unit inspects its internal producer.
            let entries = f
                .context_menu
                .as_ref()
                .expect("default producer installed")
                .entries(&crate::ContextMenuCtx::new(false, false, true));
            assert_eq!(entries.len(), 0);
        });
    }

    #[test]
    fn text_field_password_glyphs_handles_emoji_grapheme() {
        _on_main(|| {
            let f = text_field(openapp_text::GapBuffer::from("\u{1F1EB}\u{1F1EE}"))
                .password(true)
                .build();
            let glyphs = f.password_glyphs();
            assert_eq!(glyphs, "\u{2022}");
        });
    }

    #[test]
    fn text_field_context_menu_none_opts_out() {
        _on_main(|| {
            let f = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .no_context_menu()
                .build();
            // The shared binding suppresses actual dispatch.
            let scope = openapp_signals::SignalScope::new();
            let mut interception = openapp_widget::InterceptionStack::default();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
            assert_eq!(
                f.handle_right_click(&mut ctx, Point::new(4.0, 4.0), Modifiers::NONE),
                EventResult::Ignored
            );
        });
    }

    #[test]
    fn text_model_replace_result_reduces_to_bool() {
        _on_main(|| {
            // **Phase 3.1 D2 BINDING.** `TextModel::replace` takes
            // `Range<BytePos>` and returns `Result<BytePos, _>`.
            let mut m = openapp_text::GapBuffer::new();
            let result: Result<BytePos, TextError> = m.replace(BytePos(0)..BytePos(5), "x");
            assert!(result.is_err());
        });
    }

    /// The owned EditorMount::ime factory MUST reach production.
    /// After insertion into an arena using a
    /// `TextModelRegistryImpl`, the registry's count goes from 0 → 1
    /// AND the field's `token_for_test()` is non-zero.
    #[test]
    fn text_field_register_text_model_makes_token_reachable_in_production() {
        _on_main(|| {
            use openapp_text::caret::TextModelRegistryImpl;
            let field =
                text_field(EditHistory::new(openapp_text::GapBuffer::from("hello"))).build();
            assert_eq!(field.token_for_test().raw(), 0);
            let mut arena =
                openapp_widget::WidgetArena::with_registry(Box::new(TextModelRegistryImpl::new()));
            let (id, _) = arena.insert(Box::new(field));
            let field = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap();
            assert_eq!(arena.text_registry().count(), 1);
            assert!(field.token_for_test().raw() != 0);
        });
    }

    // ─────────────────────────────────────────────────────────────────
    // P1.8.3 inline tests — TextFieldHandle (3 required by AC #13)
    // ─────────────────────────────────────────────────────────────────

    /// AC #13 binding: handle reads text via the shared
    /// `Rc<RefCell<EditHistory<openapp_text::GapBuffer>>>` clone — mutations through
    /// the handle land on the same model the widget is bound to.
    #[test]
    fn text_field_handle_reads_text_via_shared_rc() {
        _on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from("seed"));
            let builder = text_field(model);
            let handle = builder.handle();
            let _widget = builder.build();
            assert_eq!(handle.text(), "seed");
            assert_eq!(handle.length(), 4);
            let new_end = handle.replace(0..4, "replaced").expect("valid range");
            assert_eq!(new_end, 8);
            assert_eq!(handle.text(), "replaced");
            assert_eq!(handle.length(), 8);
        });
    }

    /// AC #13 binding: an out-of-bounds replace returns
    /// `Err(TextError::InvalidByteRange)`.
    #[test]
    fn text_field_handle_replace_propagates_text_error() {
        _on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from("hello"));
            let builder = text_field(model);
            let handle = builder.handle();
            let _widget = builder.build();
            let result = handle.replace(100..200, "x");
            assert!(matches!(result, Err(TextError::InvalidByteRange)));
            assert_eq!(handle.text(), "hello");
        });
    }

    /// AC #13 binding: `clear()` zeros the model length.
    #[test]
    fn text_field_handle_clear_zeros_length() {
        _on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from("xyz"));
            let builder = text_field(model);
            let handle = builder.handle();
            let _widget = builder.build();
            assert_eq!(handle.length(), 3);
            handle.clear();
            assert_eq!(handle.length(), 0);
            assert_eq!(handle.text(), "");
        });
    }

    /// **Registration boundary:** the `insert_at_caret` keystroke
    /// path mutates the shared model regardless of registration state.
    /// After registration, a
    /// synthesized `insert_at_caret("xy")` STILL mutates the handle's
    /// view of the model (caret at end of the empty model ⇒ append).
    #[test]
    fn text_field_keystroke_mutates_model_after_registration() {
        _on_main(|| {
            use openapp_text::caret::TextModelRegistryImpl;
            let model = EditHistory::new(openapp_text::GapBuffer::from(""));
            let builder = text_field(model);
            let handle = builder.handle();
            let field = builder.build();
            // Drive the production mount.
            let mut arena =
                openapp_widget::WidgetArena::with_registry(Box::new(TextModelRegistryImpl::new()));
            let (id, _) = arena.insert(Box::new(field));
            let field = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap();
            assert!(field.token_for_test().raw() != 0);
            // Drive a TextInput keystroke through the widget's
            // private handler. The shared `openapp_text::SharedTextModel<M>` should
            // observe the mutation.
            field.insert_at_caret("xy");
            assert_eq!(handle.text(), "xy");
            assert_eq!(handle.length(), 2);
            // Verify multi-keystroke accumulation (the original bug
            // would yield "" after registration regardless of how
            // many keystrokes fire).
            field.insert_at_caret("z");
            assert_eq!(handle.text(), "xyz");
        });
    }

    // ─────────────────────────────────────────────────────────────────
    // P1.8.4 inline tests — TextFieldHandle Signal accessors
    // ─────────────────────────────────────────────────────────────────

    /// `text_signal()` reflects the model's initial state
    /// — observers attached before any mutation read the seeded value.
    #[test]
    fn text_field_handle_text_signal_reflects_initial_model() {
        _on_main(|| {
            use openapp_signals::SignalRuntime;
            let model = EditHistory::new(openapp_text::GapBuffer::from("seed"));
            let builder = text_field(model);
            let handle = builder.handle();
            let _widget = builder.build();
            let sig = handle.text_signal();
            // Initial value seeded from the bound model.
            SignalRuntime::flush();
            assert_eq!(sig.get(), "seed");
            assert_eq!(handle.length_signal().get(), 4);
        });
    }

    /// `text_signal` / `length_signal` update
    /// when the bound model is mutated through the handle. The
    /// observation Signals reflect the change after the handle's
    /// `replace` returns.
    #[test]
    fn text_field_handle_signals_update_after_handle_replace() {
        _on_main(|| {
            use openapp_signals::SignalRuntime;
            let model = EditHistory::new(openapp_text::GapBuffer::from("hello"));
            let builder = text_field(model);
            let handle = builder.handle();
            let _widget = builder.build();
            let text_sig = handle.text_signal();
            let length_sig = handle.length_signal();
            assert_eq!(text_sig.peek(), "hello");
            // Mutate via the handle.
            handle.replace(5..5, " world").expect("valid range");
            SignalRuntime::flush();
            assert_eq!(text_sig.get(), "hello world");
            assert_eq!(length_sig.get(), 11);
            // Set-text replaces the entire content.
            handle.set_text("xyz");
            SignalRuntime::flush();
            assert_eq!(text_sig.get(), "xyz");
            assert_eq!(length_sig.get(), 3);
            // Clear → zero-length, empty string.
            handle.clear();
            SignalRuntime::flush();
            assert_eq!(text_sig.get(), "");
            assert_eq!(length_sig.get(), 0);
        });
    }

    /// Signal observers update when the widget mutates
    /// the model via a synthesized keystroke (not just the handle's
    /// own mutation paths). The widget's `publish_observation`
    /// helper is the single canonical writer.
    #[test]
    fn text_field_handle_signals_update_on_keystroke() {
        _on_main(|| {
            use openapp_signals::SignalRuntime;
            let model = EditHistory::new(openapp_text::GapBuffer::from(""));
            let builder = text_field(model);
            let handle = builder.handle();
            let field = builder.build();
            let text_sig = handle.text_signal();
            let length_sig = handle.length_signal();

            field.insert_at_caret("ab");
            SignalRuntime::flush();
            assert_eq!(text_sig.get(), "ab");
            assert_eq!(length_sig.get(), 2);

            field.insert_at_caret("c");
            SignalRuntime::flush();
            assert_eq!(text_sig.get(), "abc");
            assert_eq!(length_sig.get(), 3);
        });
    }

    #[test]
    fn bound_handle_mutations_publish_before_submit_or_signal_flush() {
        _on_main(|| {
            let value = Signal::new("before".to_string());
            let builder = text_field_bound(value.clone());
            let handle = builder.handle();
            let _field = builder.build();
            handle.set_text("after");
            assert_eq!(value.peek(), "after");
            handle.replace(0..1, "Z").unwrap();
            assert_eq!(value.peek(), "Zfter");
            openapp_signals::SignalRuntime::flush();
            assert_eq!(handle.text(), "Zfter");
            handle.clear();
            assert_eq!(value.peek(), "");
        });
    }
    #[test]
    fn bound_handle_unicode_errors_and_read_only_programmatic_changes_are_atomic() {
        _on_main(|| {
            let value = Signal::new("café".to_string());
            let builder = text_field_bound(value.clone()).read_only(true);
            let handle = builder.handle();
            let _field = builder.build();
            assert!(handle.replace(3..4, "x").is_err());
            assert_eq!(value.peek(), "café");
            handle.replace(3..5, "e").unwrap();
            assert_eq!(value.peek(), "cafe");
            openapp_signals::SignalRuntime::flush();
            assert_eq!(handle.text(), "cafe");
        });
    }

    #[test]
    fn bound_context_menu_paste_publishes_source_before_any_followup_typing() {
        _on_main(|| {
            openapp_platform::clipboard::with_mock_backend(|| {
                let value = Signal::new("seed".to_string());
                let field = text_field_bound(value.clone()).max_length(6).build();
                let core = Rc::clone(&field.actions);
                openapp_platform::Clipboard::set_text("xyz").unwrap();
                core.paste();
                assert_eq!(value.peek(), "seedxy");
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    field
                        .model
                        .borrow_untracked()
                        .text_slice(BytePos(0)..BytePos(6)),
                    "seedxy"
                );
            });
        });
    }

    /// Clones of a handle observe the same Signal cells
    /// — a mutation through one clone is visible on the other clone's
    /// Signal subscription. Mirrors the clone-shares-Rc semantic of
    /// the underlying model.
    #[test]
    fn text_field_handle_signal_clones_share_state() {
        _on_main(|| {
            use openapp_signals::SignalRuntime;
            let model = EditHistory::new(openapp_text::GapBuffer::from(""));
            let builder = text_field(model);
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

    // ─────────────────────────────────────────────────────────────────────
    // api-harden3 (text-offsets) — pure offset-safety proptests over the
    // editors' `DisplayMap` (tt-3: the one model↔display map; these ran over the
    // retired per-grapheme maps before) and the `max_length` grapheme
    // truncation primitive. All pure compute over `unicode-segmentation` (no
    // skia / objc2), so miri-viable:
    //   cargo miri test -p openapp-widgets --lib apih3_transform_offsets
    // ─────────────────────────────────────────────────────────────────────
    mod apih3_transform_offsets {
        use crate::editor::caret_edit::{grapheme_count, truncate_to_graphemes};
        use openapp_style::TextTransform;
        use openapp_text::{DisplayMap, TextTransformExt};

        /// The map an editor showing `transform` builds.
        fn map(model: &str, transform: TextTransform) -> DisplayMap {
            DisplayMap::new(
                model,
                crate::field_paragraph_cache::editor_fold(false, transform),
            )
        }
        use proptest::prelude::*;
        use unicode_segmentation::UnicodeSegmentation;

        const TRANSFORMS: [TextTransform; 4] = [
            TextTransform::None,
            TextTransform::Uppercase,
            TextTransform::Lowercase,
            TextTransform::Capitalize,
        ];

        /// A model-text corpus mixing ASCII with the length-CHANGING case folds
        /// the maps must survive: `ﬀ→FF` (3→2), `ß→SS` (2→2 chars but bytes
        /// grow), `İ→i̇` (2→3), Greek final sigma (context-dependent), plus
        /// emoji / ZWJ / combining / RTL clusters whose per-grapheme fold length
        /// differs from the whole-string fold.
        fn model_corpus() -> impl Strategy<Value = String> {
            let alphabet: Vec<&'static str> = vec![
                "a",
                "B",
                " ",
                "'",
                "ß",
                "\u{fb00}", // ﬀ
                "\u{0130}", // İ
                "Σ",
                "σ",
                "ς", // Greek incl final sigma
                "😀",
                "👩\u{200d}👦",
                "e\u{0301}",
                "م",
                "ש",
                "1",
                ".",
            ];
            prop::collection::vec(prop::sample::select(alphabet), 0..12)
                .prop_map(|parts| parts.concat())
        }

        /// Every model grapheme boundary (0, each cluster start, and len).
        fn model_boundaries(s: &str) -> Vec<usize> {
            let mut b: Vec<usize> = s.grapheme_indices(true).map(|(i, _)| i).collect();
            b.push(s.len());
            b
        }

        fn is_grapheme_boundary(s: &str, byte: usize) -> bool {
            byte == s.len() || s.grapheme_indices(true).any(|(i, _)| i == byte)
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(384))]

            /// Round-trip totality: for every transform and every model grapheme
            /// boundary, the forward map lands a valid DISPLAY char boundary and
            /// the inverse recovers a valid MODEL grapheme boundary — NEVER
            /// mid-codepoint (the documented "clamp to grapheme boundary, never
            /// desync" guarantee that keeps `caret_rect`/`selection_rects` from
            /// indexing inside a scalar). Forward is monotonic non-decreasing.
            #[test]
            fn transform_byte_maps_round_trip_to_valid_boundaries(model_str in model_corpus()) {
                for transform in TRANSFORMS {
                    let map = map(&model_str, transform);
                    let display = transform.apply(&model_str);
                    prop_assert_eq!(map.display(), &*display);
                    let mut prev_display = 0usize;
                    for b in model_boundaries(&model_str) {
                        let d = map.to_display(b);
                        prop_assert!(d <= display.len(), "display byte {} > len", d);
                        prop_assert!(
                            display.is_char_boundary(d),
                            "forward({}) under {:?} = {} is not a display char boundary of {:?}",
                            b,
                            transform,
                            d,
                            display
                        );
                        prop_assert!(
                            d >= prev_display,
                            "forward not monotonic: {} < {}",
                            d,
                            prev_display
                        );
                        prev_display = d;

                        let m = map.to_model(d);
                        prop_assert!(m <= model_str.len(), "model byte {} > len", m);
                        prop_assert!(
                            is_grapheme_boundary(&model_str, m),
                            "inverse({}) under {:?} = {} is not a model grapheme boundary of {:?}",
                            d,
                            transform,
                            m,
                            model_str
                        );
                        // The fold's own cluster table: a model boundary
                        // round-trips EXACTLY (the retired per-grapheme maps
                        // could only promise "never overshoots").
                        prop_assert_eq!(m, b, "round trip of boundary {} under {:?}", b, transform);

                        // Identity fold must round-trip EXACTLY.
                        if transform == TextTransform::None {
                            prop_assert_eq!(d, b);
                            prop_assert_eq!(m, b);
                        }
                    }
                }
            }

            /// Forward/inverse are total for ARBITRARY (not-necessarily-boundary,
            /// possibly out-of-range) bytes — a defensive-input guard: never
            /// panic, always stay in range. A map with an offset table
            /// additionally SNAPS to a valid boundary; an identity map (display
            /// == model byte for byte) is the byte-identity (its contract is
            /// boundary inputs — covered exactly by the round-trip test above)
            /// so it passes a mid-scalar input straight through, which is why the
            /// boundary assertion is gated on a non-identity map.
            #[test]
            fn transform_maps_total_for_arbitrary_bytes(
                model_str in model_corpus(),
                seed in any::<u32>(),
            ) {
                for transform in TRANSFORMS {
                    let map = map(&model_str, transform);
                    let display = map.display();
                    let model_byte = (seed as usize) % (model_str.len() + 4);
                    let display_byte = (seed as usize) % (display.len() + 4);

                    let d = map.to_display(model_byte);
                    prop_assert!(d <= display.len());

                    let m = map.to_model(display_byte);
                    prop_assert!(m <= model_str.len());

                    if !map.is_identity() {
                        prop_assert!(
                            display.is_char_boundary(d),
                            "forward({}) under {:?} = {} not a display boundary of {:?}",
                            model_byte,
                            transform,
                            d,
                            display
                        );
                        prop_assert!(
                            is_grapheme_boundary(&model_str, m),
                            "inverse({}) under {:?} = {} not a model grapheme boundary of {:?}",
                            display_byte,
                            transform,
                            m,
                            model_str
                        );
                    }
                }
            }
        }

        /// A grapheme-cluster corpus stressing the `max_length` truncation
        /// primitive: emoji, regional-indicator flags, ZWJ sequences, combining
        /// marks — none may be split mid-cluster by a byte-count truncation.
        fn cluster_corpus() -> impl Strategy<Value = String> {
            let alphabet: Vec<&'static str> = vec![
                "a",
                "é",
                "😀",
                "🇺🇸",
                "👩\u{200d}👩\u{200d}👧\u{200d}👦",
                "e\u{0301}",
                "ن\u{0651}",
                " ",
                "Z",
            ];
            prop::collection::vec(prop::sample::select(alphabet), 0..10)
                .prop_map(|parts| parts.concat())
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(512))]

            /// `truncate_to_graphemes(s, n)` never splits a grapheme cluster and
            /// yields at most `n` clusters — for arbitrary `n` incl 0 and
            /// `usize::MAX`. It is always a valid-UTF-8 prefix of `s`.
            #[test]
            fn truncate_to_graphemes_never_splits_a_cluster(
                s in cluster_corpus(),
                n in prop_oneof![Just(0usize), Just(usize::MAX), 0usize..30],
            ) {
                let out = truncate_to_graphemes(&s, n);
                // Prefix of `s` ending on a char boundary (implied by &str, but
                // pin it explicitly — a byte-count truncation could not).
                prop_assert!(s.starts_with(out), "{:?} is not a prefix of {:?}", out, s);
                prop_assert!(s.is_char_boundary(out.len()));
                // Grapheme budget honored exactly: min(n, total).
                let total = grapheme_count(&s);
                let got = grapheme_count(out);
                prop_assert_eq!(got, n.min(total), "grapheme_count mismatch for n={}", n);
                prop_assert!(got <= n, "grapheme_count {} exceeds budget {}", got, n);
            }
        }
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
                    text_field(openapp_text::GapBuffer::from("owner translation")).build();
                let before = Rect::<Committed>::new(32.0, 48.0, 240.0, 96.0);
                let after = Rect::<Committed>::new(128.0, 112.0, 240.0, 96.0);
                let mut fixture = openapp_widgets_testkit::FixtureGeometry::default();
                fixture.prepare(&mut widget, before);
                let paragraph = widget.prepared_geometry.peek().unwrap().para.clone();
                let (ink_para, ink_before) = widget.prepared_ink().unwrap();
                let caret_before = widget.prepared_caret_committed_rect().unwrap();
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
                let (ink_after_para, ink_after) = widget.prepared_ink().unwrap();
                assert!(std::sync::Arc::ptr_eq(&ink_para, &ink_after_para));
                assert_eq!(ink_after.x - ink_before.x, 96.0);
                assert_eq!(ink_after.y - ink_before.y, 64.0);
                let caret_after = widget.prepared_caret_committed_rect().unwrap();
                assert_eq!(caret_after.origin.x - caret_before.origin.x, 96.0);
                assert_eq!(caret_after.origin.y - caret_before.origin.y, 64.0);
                assert_eq!(caret_after.size, caret_before.size);
            })
        });
    }
}

impl<M: TextModel + 'static> crate::editor::spell::SpellConfiguration for TextFieldBuilder<M> {
    fn configure_spell(&mut self, config: crate::SpellcheckConfig) {
        self.spellcheck = config;
    }
}

// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for TextField<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for TextFieldBuilder<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Attach for TextFieldBuilder<M> {
    type Attached = Self;
    fn attach_context_menu(self, choice: crate::editor::caret_edit::ContextMenuChoice) -> Self {
        self.context_menu_binding.set_choice(choice);
        self
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Bound for TextFieldHandle<M> {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_owner.upgrade().map_or_else(
            || Rc::clone(&self.context_menu_activated),
            |owner| owner.observe_activated(),
        )
    }
}
impl<M: TextModel + 'static> crate::context_menu::binding::Facade for TextFieldBuilder<M> {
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
impl<M: TextModel + 'static> crate::context_menu::binding::Facade for TextFieldHandle<M> {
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

crate::context_menu::impl_context_menu_facade!(TextFieldBuilder, TextModel);
crate::context_menu::impl_context_menu_facade!(TextFieldHandle, TextModel);
