//! [`CommandPalette<I>`] — a fuzzy-find command dialog: type to filter a list
//! of commands, then run one.
//!
//! # Items and activation
//!
//! The palette is generic over plain `I: Clone + Send + 'static` — NO trait to
//! implement; each item axis maps to the closure surface:
//!
//! | item axis | closure surface |
//! |---|---|
//! | `label()` | the item's `Display` text, or the label function [`CommandPalette::with_label`] takes (default matcher + renderer, the row's accessible name) |
//! | `keywords()` | a custom [`CommandPalette::matcher`] via [`rank::score_with_keywords`] |
//! | `icon()` | a custom [`CommandPalette::item_renderer`] (compose [`ImageWidget`](crate::ImageWidget) inside) |
//!
//! Items are REACTIVE: [`CommandPalette::items`] binds the caller's item
//! source directly — `impl Into<ReadSignal<Vec<I>>>`, so a plain `Signal` or a
//! `derived(..)` output both work (re-evaluated on every query/write).
//! Matching produces the shared [`MatchScore`] type: the default
//! matcher is [`rank::score_label_match`] over the item's label, and
//! the default row renderer highlights `matched_indices` in-place.
//!
//! # `Popup` is the structural carrier
//!
//! The palette instantiates [`openapp_widget::Popup`]. The wrapper is
//! non-generic: the palette keeps its templated `PaletteBody<I>` in its OWN
//! field and wraps a fresh
//! `Popup` around a body clone only at mount time
//! (`CommandPalette::popup_factory`), where the body drains
//! into the arena. The wrapper supplies a window-centered
//! anchor by writing a [`PopupAnchor::AtPoint`] computed from the
//! host's last-known viewport size. `dismiss_on_escape = true`;
//! `dismiss_on_outside_click = true`; the popup's dismiss bindings reset
//! visible, query and selection before its observers so a runtime-level
//! popup-stack dismissal closes the palette THROUGH the Popup
//! primitive (no parallel bespoke dismiss surface).
//!
//! # Determinism contract
//!
//! The fuzzy ranking is deterministic across HashMap iteration order.
//! See [`command_palette::rank`](rank) for the discipline + the
//! proptest witness at
//! `crates/openapp-widgets/tests/misc_20/command_palette_fuzzy_determinism_proptest.rs`.
//! Custom `MatchScore.score` values are `f32`; the sort uses
//! [`f32::total_cmp`] (total order — NaN cannot poison the comparator)
//! then original-index ASC, so determinism survives user matchers.
//!
//! # Production callers
//!
//! `examples/todo` and `examples/palette-demo` mount the
//! `CommandPalette<CommandEntry>` that `action_palette(visible)`
//! returns: the palette lists the registered actions, and a registered
//! palette action (`ActionDef::palette`) toggles it. See
//! `examples/todo/src/palette.rs` and `examples/todo/src/lib.rs`.

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]

use std::cell::{Cell, RefCell};
use std::fmt::Display;
use std::rc::Rc;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_paint::{Color, Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::{EventResult, Key, MouseButton, Shortcut, UiEvent};
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_text::EditHistory;
use openapp_widget::{
    EventCtx, PaintCtx, Popup, PopupAnchor, PopupWhen, Renderable, Widget, WidgetArena,
};

/// styleable-adoption family 4 — the palette's stock [`StyleSlots`] pack, the
/// fallback its ONE slot stack resolves over (through
/// [`openapp_widget::ItemSurfaces::resolve`]): the base is the PANEL — an
/// opaque surface (with the floor, so an occluding palette never renders
/// see-through under an unthemed cascade) framed by THE derived rule; the
/// pointer rungs are the stock layers on the panel's surface ground (the
/// result row under the pointer, or the whole panel while no pointer band is
/// known); `selected` is the keyboard-selected result row — the accent
/// selection pair; `disabled` is the one dim.
pub(crate) fn palette_slots(app: &openapp_style::Theme) -> StyleSlots {
    use openapp_style::defaults::{wash_slot, WashState};
    let ground = openapp_style::GroundRole::Surface;
    StyleSlots::default()
        .with_base(
            openapp_style::Style::default()
                .with_background(openapp_style::Background::from(
                    crate::surface_fallback::opaque_surface_or_floor(app),
                ))
                .with_border(openapp_style::Border::new(
                    openapp_paint::Stroke::default().width,
                    openapp_style::BorderStyle::Solid,
                    openapp_style::defaults::rule(app),
                )),
        )
        .with_hover(wash_slot(app, ground, WashState::Hover))
        .with_active(wash_slot(app, ground, WashState::Pressed))
        .with_selected(openapp_style::defaults::selected_row(app, true))
        .with_disabled(openapp_style::defaults::disabled_slot(app))
}

use crate::bundled_i18n::tr;
use crate::text_field::{text_field_bound, TextField};
use crate::MatchScore;

pub mod rank;

// ─────────────────────────────────────────────────────────────────────────
// PaletteBody<I> — the popup-content widget
// ─────────────────────────────────────────────────────────────────────────

/// Rc-shared matcher slot: `Some(MatchScore)` keeps + ranks an
/// item (higher `score` earlier; ties break on original order), `None`
/// filters it out.
type PaletteMatcherFn<I> = Rc<dyn Fn(&I, &str) -> Option<MatchScore>>;

/// Rc-shared custom row-renderer slot: maps a row's item + its
/// live [`MatchScore`] to a widget painted into that row's rect (in
/// place of the default `Display`-text row).
type ItemRendererFn<I> = Rc<dyn Fn(&I, &MatchScore) -> Box<dyn Widget>>;

/// Inner widget rendered as the [`Popup`] content.
/// Holds the visible state + signals; the outer [`CommandPalette`]
/// owns this body directly and wraps a clone in a fresh
/// [`Popup`] at mount time.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct PaletteBody<I: Clone + Send + 'static> {
    sizing: openapp_widget::LayoutStyle,
    /// The covering cascade's spacing ramp, captured by
    /// `layout_style_resolved` (read before the contribution that insets the
    /// search field by the palette padding). The shared
    /// `LengthContext` stash every widget's cascade-less readers use.
    length_context: crate::typography::LengthContext,
    /// The CALLER's item signal (`.items(..)` — REACTIVE: the
    /// layout pass subscribes, so caller writes re-rank on the next
    /// frame). Stored READ-ONLY: the palette never writes the pool, so
    /// `.items(..)` accepts a `derived(..)` output too. `RefCell` because
    /// `ReadSignal` is a non-`Copy` owning handle and the builder rebinds it
    /// through `&self`. Defaults to an empty
    /// pool minted at construction (the Combobox `.options(..)` idiom).
    items: RefCell<ReadSignal<Vec<I>>>,
    /// The query SSOT — the text the palette filters against. It is
    /// DRIVEN by an embedded,
    /// auto-focused `TextField` (below) via a two-way `text_field_bound`
    /// binding: the field receives keyboard + IME (preedit/commit) as the
    /// focused arena node and writes committed edits back to this signal, and
    /// `recompute_filtered` + `query_signal()` read it. The bespoke
    /// KeyDown-`Character` / `TextInput` append arms in `handle` are RETIRED —
    /// typed/composed text now flows through the registered `TextModel` path
    /// (the find-bar FB2 precedent), so CJK/JP/KR input works.
    query: Signal<String>,
    /// **The embedded search
    /// `TextField`, owned inline until drained into the arena.**
    ///
    /// `Some` on a freshly-built MOUNTED body clone
    /// ([`CommandPalette::popup_factory`]); `None` on the never-mounted
    /// TEMPLATE body (which stays an arena LEAF so its custom-paint search row
    /// + `Renderable::layout` recompute are byte-unchanged — the direct-paint
    /// pixel harnesses). The field is `text_field_bound(query)` so every clone
    /// shares the ONE query SSOT across the per-open rebuild. It is held here
    /// until [`Self::register_children`] drains it into the popup-scope arena
    /// via `insert_dyn` — which fires `register_text_model`, allocating the
    /// live `Caret` (the ONLY path that gives the field a real cursor + IME).
    /// After the drain the slot is `None` and the field lives in the arena as
    /// this body's focusable child.
    search_field: RefCell<Option<TextField<EditHistory<openapp_text::GapBuffer>>>>,
    /// **The drained search field's
    /// arena id.** `None` until [`Self::register_children`] mounts the field;
    /// thereafter [`Self::children`] exposes it so the popup's `.autofocus()`
    /// focuses it on open (the "type immediately" behavior) and the runtime IME
    /// pre-dispatch arm resolves ITS token. Its presence is also the
    /// TEMPLATE-vs-CLONE discriminator the paint body reads to skip the
    /// fallback query-text draw (the drained field paints its own text + caret
    /// + preedit underline through `paint_subtree`).
    search_field_id: Cell<Option<WidgetId>>,
    /// The RESULTS host ([`PaletteRows`]): the
    /// node the results viewport is declared on (`.children()`, so a scroll
    /// translates the rows and never the search field) and the custom rows
    /// mount under. Held until [`Self::register_children`] mounts it; `None`
    /// on the never-mounted TEMPLATE body.
    results: RefCell<Option<PaletteRows<I>>>,
    results_id: Cell<Option<WidgetId>>,
    /// The custom rows' handle (shared with [`Self::results`]) — the body
    /// publishes their inks; `None` without an `item_renderer`.
    custom_rows: Option<openapp_widget::ItemRows<usize>>,
    selected_index: Signal<Option<usize>>,
    cursor: crate::row_cursor::RowCursor<'static, usize>,
    row_enabled: Option<Rc<dyn Fn(&I) -> bool>>,
    visible: openapp_signals::SignalBinding<bool>,
    /// Display-text closure — the label source for the DEFAULT matcher
    /// and the DEFAULT row renderer, seeded from `I: Display` at
    /// construction (the default text representation).
    label_fn: Rc<dyn Fn(&I) -> String>,
    /// `.matcher(..)` slot. Default: [`rank::score_label_match`]
    /// over `label_fn`.
    matcher: RefCell<PaletteMatcherFn<I>>,
    /// `.item_renderer(..)` slot. `None` (default) → the
    /// `Display`-text row with matched-char highlighting.
    item_renderer: RefCell<Option<ItemRendererFn<I>>>,
    placeholder: RefCell<openapp_signals::MaybeSignal<String>>,
    /// `.max_results(..)` — the RESULT cap (default 50). The
    /// filtered list keeps every match; paint shows the first
    /// `max_results` of them inside a scrolling viewport of at most
    /// `visible_rows` rows, and the keyboard clamp walks
    /// `min(filtered.len(), max_results)` rows (scroll-into-view keeps
    /// the highlight reachable — no keyboard-stranded rows).
    max_results: Cell<usize>,
    /// `.visible_rows(..)` — the results VIEWPORT cap (default 10): how many
    /// result rows show before the list scrolls.
    visible_rows: Cell<usize>,
    /// **ONE-SHOT: a row was activated** (Enter / left-click) — the chosen
    /// item BY VALUE (cloned out of the snapshot). A lazily-minted `Event<I>`,
    /// shared (`Rc`) with the paint-only clone; minted by
    /// [`CommandPalette::activated`].
    activated: Rc<crate::lazy_event::LazyEvent<I>>,
    /// Filtered indices into the items snapshot — recomputed per
    /// `recompute_filtered` (score DESC via `total_cmp`, then original
    /// index ASC).
    /// Shared (`Rc`) with the results host, which mounts the custom rows
    /// over them.
    filtered: Rc<RefCell<Vec<usize>>>,
    /// Per-row [`MatchScore`]s aligned 1:1 with `filtered` — consumed
    /// by the renderer paths (highlighting / custom renderer).
    /// Empty-query rows carry `MatchScore::default()`.
    scores: Rc<RefCell<Vec<MatchScore>>>,
    /// Last receiving-window size observed at geometry preparation — used
    /// by the outer wrapper to position the popup at window-center via
    /// [`PopupAnchor::AtPoint`], and by the mounted panel's width.
    last_viewport: Rc<Cell<Size>>,
    /// The window's layout direction observed beside [`Self::last_viewport`].
    /// A [`PopupAnchor::AtPoint`] is the popup's START corner — its
    /// right one in a right-to-left window — so the centring anchor reads it.
    last_direction: Rc<Cell<openapp_geo::LayoutDirection>>,
    /// **The RESULTS list's scroll viewport**: `offset.y` is the
    /// vertical offset in logical px, read in `paint` through the subscribing
    /// [`Signal::get`]; the runtime drives the wheel for it (declared at mount,
    /// `EdgePolicy::Chain`) and the highlight-into-view reconciler reveals rows
    /// through it.
    scroll: openapp_widget::ScrollController,
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// The results-row extents published by `prepare_geometry` — the clamp
    /// extent for the wheel arm and the highlight-into-view reveal.
    row_extents: Rc<RowExtents>,
    /// Owner slot for the highlight-into-view effect: a `selected_index`
    /// write — from the keyboard arms or from the app driving
    /// [`CommandPalette::selected_index_signal`] — scrolls that row into the
    /// viewport at the next flush — never inside the PAINT body, where it
    /// would be a `Signal` write in a tracked read pass and would not run
    /// until a frame happened to paint.
    _reveal_effect: Option<openapp_signals::EffectHandle>,
    /// styleable-adoption family 4 — the palette's ONE style storage, shared
    /// by the template and every mounted clone ([`palette_slots`] is its
    /// stock pack; the wrapper's `Styleable` writes it).
    slots: StyleSlots<StyleProps>,
    /// The storage [`CommandPalette::disabled`] writes (handed
    /// to the runtime's DISABLED producer through `disabled_source`).
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// Per-row SCREEN-SPACE bounds published by `prepare_geometry`
    /// (index-aligned with the navigable window, including scrolled-out
    /// rows) — the rows' geometry the item host declares
    /// and the accessibility items' frames — prepared, not painted, so the
    /// first click after ⌘K opens the palette hit-tests the real rows.
    row_bounds: RefCell<Vec<Rect<Committed>>>,
    /// The result rows' pointer state — the RUNTIME writes it through this
    /// body's item host (`MountCtx::item_host`): the row under
    /// the pointer (its wash) and the row a held press is on. A pointer over
    /// the search row, the padding or outside the rows is over no row. Fresh
    /// per open (each mounted clone mints its own).
    pointer: openapp_widget::ItemPointerState<usize>,
    /// Read-only binding to the runtime's committed bounds — the origin the
    /// result rows' accessibility frames are expressed against.
    /// Fresh per open (each mounted clone binds its own).
    geometry_bounds: openapp_widget::GeometryBounds,
}

/// `CommandPalette<I>` — the public widget.
///
/// Construction (the closure model — no trait to implement):
///
/// ```ignore
/// use openapp_widgets::{command_palette, CommandPalette};
/// use openapp_signals::Signal;
///
/// #[derive(Clone)]
/// struct Cmd { title: String }
/// impl std::fmt::Display for Cmd {
///     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
///         f.write_str(&self.title)
///     }
/// }
///
/// let items: Signal<Vec<Cmd>> = Signal::new(vec![]);
/// let visible: Signal<bool> = Signal::new(false);
/// let palette = CommandPalette::new(visible)
///     .items(items)
///     .placeholder("Type a command...");
/// let _sub = palette.activated().subscribe(|cmd: &Cmd| {
///     eprintln!("selected: {cmd}");
/// });
/// ```
///
/// The widget tree exposed by this struct is a `PaletteBody<I>`-hosting
/// `Popup` minted at mount time (the body itself is
/// held in the palette's own `body` field). The `Popup`'s anchor is
/// reactively recomputed each frame from the host viewport so the
/// palette stays centered when the window resizes.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct CommandPalette<I: Clone + Send + 'static> {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// The canonical signal-bound popup host, composed by value after builders
    /// finish. It shares this widget's one arena identity; it is not a child.
    popup_host: Option<PopupWhen>,
    sizing: openapp_widget::LayoutStyle,
    /// The TEMPLATE body — owns the builder state (the body's
    /// interior-mutable cells + Rc closures). NEVER mounted itself: on
    /// open, a fresh clone ([`Self::popup_factory`]) is wrapped
    /// in a non-generic [`Popup`] and pushed onto the runtime popup
    /// stack so the non-spatial key router (pal-4) can reach it; this
    /// template stays the source of truth for the builder methods + the
    /// wrapper's scrim geometry.
    ///
    /// **The template body lives here.** [`Popup`] is non-generic and
    /// value-boxes its content into the arena at its own insert; it holds no
    /// typed body by value. So the template body is kept HERE;
    /// a fresh `Popup` is wrapped around a clone of it ONLY at mount time
    /// ([`Self::popup_factory`]).
    body: PaletteBody<I>,
    /// Staged window-centered anchor for the direct-paint (un-mounted)
    /// fallback — the reactive descriptor the wrapper's `paint` resolves
    /// when no runtime is present. The
    /// MOUNTED popup receives the same signal from [`Self::popup_factory`].
    anchor: Signal<PopupAnchor>,
    /// Mounted shortcut registration; retires with this widget or its scope.
    shortcut_registration: Option<openapp_signals::EffectHandle>,
    /// Cross-window isolation — owner slot for the [`action_palette`]
    /// registry-projection [`openapp_signals::EffectHandle`]: dropping
    /// the palette (its window's arena teardown) disposes the effect,
    /// so a closed window's projection never re-runs against its
    /// orphaned items signal. `None` for palettes built without the
    /// projection. Never read — load-bearing purely for its `Drop`.
    #[allow(dead_code)]
    _projection_effect: Rc<RefCell<Option<openapp_signals::EffectHandle>>>,
    /// **Query-narrowing `selected_index` reset (council fix, 2026-07-21).**
    ///
    /// Owner slot for the `root_effect` that resets `selected_index` back
    /// to the top row on every `query` change. Installed ONCE in
    /// [`Self::new`] on the template body's shared `query` +
    /// `selected_index` signals (NEVER per mounted clone — the effect must
    /// not multiply across per-open rebuilds). Stored here so it persists
    /// for the palette's lifetime yet dies with the widget on `Drop` (the
    /// [`_projection_effect`](Self::_projection_effect) discipline), so a
    /// closed window's palette never fires this effect against its orphaned
    /// signals.
    ///
    /// WHY reactive, not layout/nav/paint: the mounted clone is an
    /// arena CONTAINER, so no `Renderable::layout` clamps
    /// `selected_index` on a `query` write. The
    /// paint-side `recompute_filtered_cells` deliberately omits a clamp (no
    /// paint-time signal writes), and the template leaf's `layout` clamp
    /// only fires on an explicit layout pass. Absent this effect, typing to
    /// narrow the results BELOW the highlighted row left `selected_index`
    /// stale-high — a dead highlight + a dead-no-op Enter — until a layout
    /// pass or arrow key rescued it. Resetting to the top row on a `query`
    /// change is also the standard command-palette UX (typing re-filters
    /// and re-highlights the first result).
    ///
    /// Never read — load-bearing purely for its `Drop`.
    #[allow(dead_code)]
    _query_reset_effect: Rc<RefCell<Option<openapp_signals::EffectHandle>>>,
    /// Caller-owned visibility signal — duplicate handle of
    /// `popup.content.visible` for the outer-builder ergonomic. Reads
    /// + writes flow through the same `SignalCell`.
    visibility: openapp_signals::SignalBinding<bool>,
    /// `shortcut_palette` — when `Some`, the wrapper's `handle`
    /// intercepts a matching KeyDown (even while hidden) and TOGGLES
    /// the palette (the familiar command-palette chord behavior).
    shortcut: RefCell<Option<Shortcut>>,
}

impl<I: Clone + Send + 'static> CommandPalette<I> {
    /// Set a live row eligibility predicate. Navigation and activation consult
    /// current row data (or stable node identity), never a child's paint state.
    pub fn row_enabled(mut self, predicate: impl Fn(&I) -> bool + 'static) -> Self {
        self.body.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }

    /// Construct a new palette bound to a caller-owned visibility
    /// flag.
    ///
    /// The visibility flag is the SOLE source of truth for whether the
    /// palette is shown. Apps flip it from an Accelerator+P handler (Cmd on
    /// macOS, Ctrl on Windows and Linux) (or install
    /// one via [`shortcut_palette`]); the palette's Escape /
    /// outside-click + Enter arms write `false` to close.
    ///
    /// Starts with an EMPTY item pool — chain [`Self::items`] to bind
    /// the reactive candidate signal (the construction idiom).
    ///
    /// The item's `Display` text is its label: the text the default
    /// matcher scores, the default row shows and an assistive technology
    /// reads for the row. An item type without `Display` builds through
    /// [`Self::with_label`].
    pub fn new(visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self
    where
        I: Display,
    {
        Self::with_label(visible, |item: &I| item.to_string())
    }

    /// Construct a palette over any item type, with `label` as the item's
    /// text: the text the default matcher scores, the default row shows and
    /// an assistive technology reads for the row. [`Self::matcher`] and
    /// [`Self::item_renderer`] replace the first two; the label stays the
    /// row's accessible name. Otherwise the same as [`Self::new`].
    pub fn with_label(
        visible: impl Into<openapp_signals::SignalBinding<bool>>,
        label: impl Fn(&I) -> String + 'static,
    ) -> Self {
        let visible = visible.into();
        let items: ReadSignal<Vec<I>> = Signal::new(Vec::new()).read_only();
        let query: Signal<String> = Signal::new(String::new());
        let selected_index: Signal<Option<usize>> = Signal::new(None);
        let label_fn: Rc<dyn Fn(&I) -> String> = Rc::new(label);
        // Default matcher — deterministic fuzzy scoring of the item's
        // label: substring and word-prefix matches, ranked.
        let label_for_matcher = label_fn.clone();
        let matcher: PaletteMatcherFn<I> = Rc::new(move |item: &I, q: &str| {
            rank::score_label_match(q, &(label_for_matcher)(item))
        });

        let mut body = PaletteBody {
            sizing: openapp_widget::LayoutStyle::default(),
            length_context: crate::typography::LengthContext::default(),
            items: RefCell::new(items),
            query: query.clone(),
            // The TEMPLATE body carries NO embedded field — it is never mounted
            // (only a fresh clone is, per `popup_factory`), so it stays
            // an arena leaf whose `Renderable::layout` recompute + custom-paint
            // search row are byte-unchanged. `popup_factory` builds the real
            // field bound to the shared `query`.
            search_field: RefCell::new(None),
            search_field_id: Cell::new(None),
            results: RefCell::new(None),
            results_id: Cell::new(None),
            custom_rows: None,
            selected_index: selected_index.clone(),
            cursor: crate::row_cursor::RowCursor::from_signal(selected_index.clone(), false),
            row_enabled: None,
            visible: visible.clone(),
            label_fn,
            matcher: RefCell::new(matcher),
            item_renderer: RefCell::new(None),
            // w5-155 / w5-159: the catalog's word, one key for both palettes,
            // read where shown — a live language change re-words the empty
            // search box.
            placeholder: RefCell::new(openapp_signals::MaybeSignal::computed(|| {
                tr!("command-palette-placeholder").into_owned()
            })),
            max_results: Cell::new(DEFAULT_MAX_RESULTS),
            visible_rows: Cell::new(DEFAULT_VISIBLE_RESULT_ROWS),
            activated: Rc::new(crate::lazy_event::LazyEvent::new()),
            filtered: Rc::new(RefCell::new(Vec::new())),
            scores: Rc::new(RefCell::new(Vec::new())),
            last_viewport: Rc::new(Cell::new(Size {
                width: 800.0,
                height: 600.0,
            })),
            last_direction: Rc::new(Cell::new(openapp_geo::LayoutDirection::Ltr)),
            scroll: openapp_widget::ScrollController::new(),
            node_states: openapp_widget::MountBound::new(),
            row_extents: Rc::new(RowExtents::default()),
            _reveal_effect: None,
            row_bounds: RefCell::new(Vec::new()),
            pointer: openapp_widget::ItemPointerState::new(),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            slots: StyleSlots::default(),
            is_disabled: openapp_widget::MaybeSignal::from(false),
        };
        body._reveal_effect = Some(PaletteBody::<I>::reveal_effect(
            body.selected_index.clone(),
            body.scroll.clone(),
        ));

        // **The template body.** The template
        // body is stored DIRECTLY. The D4-BINDING dismiss policy +
        // `on_dismiss` closure live
        // on the fresh `Popup` built at mount time
        // ([`Self::popup_factory`]) — the ONLY popup that is ever
        // pushed onto the runtime stack — so the template's own dismiss
        // wiring (dead pre-migration: the template popup was never mounted)
        // is no longer constructed here.
        //
        // Set the initial anchor at the window center using a default
        // 800×600 viewport assumption; the layout pass refreshes this each
        // frame as it observes the actual viewport size.
        let anchor = Signal::new(PopupAnchor::AtPoint(Point::new(
            400.0 - PALETTE_WIDTH * 0.5,
            80.0,
        )));

        // **Query-narrowing `selected_index` reset (council fix).** Install
        // ONCE on the shared `query` + `selected_index` signals: every
        // `query` change re-highlights the top result. `root_effect` runs
        // the body once at registration (query is empty, index already 0 —
        // a no-op) to capture the `query` subscription; thereafter a
        // `query` write reactively resets the index BEFORE the next paint /
        // Enter, so a narrowing query can never strand the selection above
        // the result range. `.peek()` on the index (not `.get()`) keeps the
        // effect's dep set to `query` alone — no self-trigger loop. The
        // handle is homed on the widget (below) so it dies with the palette.
        let query_reset = query;
        let reset_visible = visible.clone();
        let selected_reset = selected_index;
        let query_reset_handle = openapp_signals::guarded_root_effect(move || {
            // Visibility and query share one owned reset. A registry action
            // only changes visibility; closing must still clear the query.
            if reset_visible.get() {
                let _ = query_reset.get();
                selected_reset.set_if_changed(Some(0));
            } else {
                query_reset.set_if_changed(String::new());
                selected_reset.set_if_changed(None);
            }
        });
        let query_reset_effect = Rc::new(RefCell::new(Some(query_reset_handle)));

        Self {
            ax: openapp_widget::AxDecl::default(),
            popup_host: None,
            sizing: openapp_widget::LayoutStyle::default(),
            body,
            anchor,
            shortcut_registration: None,
            _projection_effect: Rc::new(RefCell::new(None)),
            _query_reset_effect: query_reset_effect,
            visibility: visible,
            shortcut: RefCell::new(None),
        }
    }

    /// Build the embedded search
    /// `TextField` two-way-bound to the shared query SSOT (`text_field_bound`).
    /// `exclude_from_find()` (the find-bar FB4 precedent) so the palette's own
    /// input never registers as a ⌘F Findable target, and the palette's
    /// placeholder rides onto the field so the empty search box reads the same
    /// hint the template's custom-paint row does.
    fn build_search_field(
        query: Signal<String>,
        placeholder: openapp_signals::MaybeSignal<String>,
    ) -> TextField<EditHistory<openapp_text::GapBuffer>> {
        use openapp_widget::{Accessible as _, Sizable, Styled as _};
        let builder = text_field_bound(query)
            // This editor is mounted in a popup owner, not under the
            // palette trigger's layout label. Give the search task its own
            // stable name; placeholder and current query are separate AX data.
            // w5-155: the catalog's words; w5-160: through the one name door, a
            // derived signal, so a live language change renames it.
            .accessibility_label(openapp_signals::derived(|| {
                crate::collection_a11y::ax_readout(crate::bundled_i18n::tr!(
                    "command-palette-search-label"
                ))
            }))
            .placeholder(placeholder)
            .exclude_from_find()
            // A command query is not prose: no squiggles under an abbreviation
            // (the lookalike this field replaces never spell-checked either).
            .spellcheck(false)
            .chromeless()
            .font_size(openapp_style::FontSize::Step(
                openapp_style::TypeStep::Title,
            ))
            // w5-172 — the field IS the search row (one row high, below), so
            // its line sits centred in it.
            .vertical_align(crate::VerticalAlign::Center);
        // w3-33 — the field IS the search row: it is laid out AT the row (the
        // body insets it by the palette padding, see the body's contribution),
        // one row high, and draws its own text, caret, selection, IME preedit
        // and placeholder in the palette's search face (the title step). It is
        // `chromeless`: the body paints the row's surface, divider and focus
        // ring. Before, it was a 0×0 headless proxy that held focus while the
        // body drew a lookalike — focus sat on a widget with no rect.
        builder.build().height(search_row_height())
    }

    /// Capture the finished builder declaration, retaining the template's live
    /// viewport and spacing inputs. Each actual open builds one fresh body and
    /// search field; the canonical PopupWhen owns all mount/dismiss state.
    fn popup_factory(&self) -> Rc<dyn Fn() -> Popup> {
        let t = &self.body;
        let items = t.items.borrow().clone();
        let query = t.query.clone();
        let selected = t.selected_index.clone();
        let cursor = t.cursor.clone();
        let row_enabled = t.row_enabled.clone();
        let visible = self.visibility.clone();
        let label_fn = t.label_fn.clone();
        let matcher = t.matcher.borrow().clone();
        let item_renderer = t.item_renderer.borrow().clone();
        let placeholder = t.placeholder.borrow().clone();
        let max_results = t.max_results.get();
        let visible_rows = t.visible_rows.get();
        let activated = Rc::clone(&t.activated);
        let slots = t.slots.clone();
        let is_disabled = t.is_disabled.clone();
        let length_context = t.length_context.clone();
        let last_viewport = Rc::clone(&t.last_viewport);
        let last_direction = Rc::clone(&t.last_direction);
        let anchor = self.anchor.clone();
        Rc::new(move || {
            let items = items.clone();
            let n = items.peek().len();
            let search_field = Self::build_search_field(query.clone(), placeholder.clone());
            // Card `w6-05b2-ii` (F4) — the results host shares the ranking,
            // the scroll, the pitch and the row pointer with this body.
            let filtered = Rc::new(RefCell::new((0..n).collect::<Vec<usize>>()));
            let scores = Rc::new(RefCell::new(vec![MatchScore::default(); n]));
            let scroll = openapp_widget::ScrollController::new();
            let row_extents = Rc::new(RowExtents::default());
            let pointer = openapp_widget::ItemPointerState::new();
            let results = PaletteRows::new(PaletteRowsSource {
                items: items.clone(),
                query: query.read_only(),
                selected: selected.clone(),
                pointer: pointer.clone(),
                row_enabled: row_enabled.clone(),
                filtered: Rc::clone(&filtered),
                scores: Rc::clone(&scores),
                renderer: item_renderer.clone(),
                max_results,
                scroll: scroll.clone(),
                extents: Rc::clone(&row_extents),
            });
            let custom_rows = item_renderer.as_ref().map(|_| results.rows.clone());
            // The sole fresh-body field-copy list. Shared application signals
            // and callbacks remain shared; per-open transient state is fresh.
            let mut body = PaletteBody {
                sizing: openapp_widget::LayoutStyle::default(),
                // Each open snapshots the template's ramp into its own context.
                length_context: {
                    let fresh = crate::typography::LengthContext::default();
                    fresh.capture(&length_context.cascade());
                    fresh
                },
                items: RefCell::new(items),
                query: query.clone(),
                search_field: RefCell::new(Some(search_field)),
                search_field_id: Cell::new(None),
                results: RefCell::new(Some(results)),
                results_id: Cell::new(None),
                custom_rows,
                selected_index: selected.clone(),
                cursor: cursor.clone(),
                row_enabled: row_enabled.clone(),
                visible: visible.clone(),
                label_fn: label_fn.clone(),
                matcher: RefCell::new(matcher.clone()),
                item_renderer: RefCell::new(item_renderer.clone()),
                placeholder: RefCell::new(placeholder.clone()),
                max_results: Cell::new(max_results),
                visible_rows: Cell::new(visible_rows),
                activated: Rc::clone(&activated),
                filtered,
                scores,
                // Heat 3 / U5-1 c — SHARED with the template: the wrapper's
                // `prepare_geometry` records the receiving window there, and the
                // mounted panel's width (`layout_style_resolved`) reads it.
                last_viewport: Rc::clone(&last_viewport),
                last_direction: Rc::clone(&last_direction),
                scroll,
                node_states: openapp_widget::MountBound::new(),
                row_extents,
                _reveal_effect: None,
                row_bounds: RefCell::new(Vec::new()),
                pointer,
                geometry_bounds: openapp_widget::GeometryBounds::default(),
                slots: slots.clone(),
                is_disabled: is_disabled.clone(),
            };
            body._reveal_effect = Some(PaletteBody::<I>::reveal_effect(
                body.selected_index.clone(),
                body.scroll.clone(),
            ));
            let mut popup = Popup::new(body)
                .dismiss_on_escape(true)
                .dismiss_on_outside_click(true)
                .autofocus()
                .reset_on_dismiss(visible.clone(), false)
                .reset_on_dismiss(query.clone(), String::new())
                .reset_on_dismiss(selected.clone(), None);
            // Mounted and standalone presentation consume the same descriptor
            // published by the existing layout commit, never a paint snapshot.
            popup = popup.anchor(anchor.clone());
            popup
        })
    }

    /// Cross-window isolation (crate-internal) — store the
    /// [`action_palette`](crate::action_palette) projection effect so it
    /// dies with this widget.
    pub(crate) fn with_owned_projection_effect(
        self,
        handle: openapp_signals::EffectHandle,
    ) -> Self {
        *self._projection_effect.borrow_mut() = Some(handle);
        self
    }

    /// Bind the item pool the palette searches over — the caller's item
    /// source, held DIRECTLY (re-evaluated on every query): writes
    /// through the caller's handle re-rank the filtered set reactively on the
    /// next frame.
    ///
    /// Takes `impl Into<ReadSignal<..>>`, so a `derived(..)`-computed pool is
    /// accepted alongside a plain `Signal`; the palette only READS the pool.
    pub fn items(self, items: impl Into<ReadSignal<Vec<I>>>) -> Self {
        let items: ReadSignal<Vec<I>> = items.into();
        *self.body.items.borrow_mut() = items.clone();
        // Seed the filtered set to the identity of the freshly-bound
        // pool (empty query ⇒ every item, default scores) so a
        // paint-only harness that never runs a layout pass — the
        // pixel-contrast probes drive `PaletteBody::paint` directly —
        // still paints rows. Layout / `recompute_filtered` refreshes
        // this against the live signals every pass (the reactive path).
        {
            let n = items.peek().len();
            *self.body.filtered.borrow_mut() = (0..n).collect();
            *self.body.scores.borrow_mut() = vec![MatchScore::default(); n];
            self.body
                .selected_index
                .set_if_changed((n > 0).then_some(0));
        }
        self
    }

    /// Install a custom matcher: `impl Fn(&I, &str)
    /// -> Option<MatchScore>`. Return `None` to exclude the item;
    /// higher `score` sorts earlier (ties break on original order).
    /// Default: [`rank::score_label_match`] over the item's `Display`
    /// text. For the keyword-axis capability the deleted
    /// `PaletteItem::keywords()` provided, delegate to
    /// [`rank::score_with_keywords`].
    pub fn matcher(self, f: impl Fn(&I, &str) -> Option<MatchScore> + 'static) -> Self {
        *self.body.matcher.borrow_mut() = Rc::new(f);
        self
    }

    /// Install a custom row renderer: `impl Fn(&I,
    /// &MatchScore) -> Box<dyn Widget>`. Each visible result row
    /// paints the returned widget into its row rect (in place of the
    /// default `Display`-text row); the [`MatchScore`] is the live
    /// score the active matcher produced (so a renderer can highlight
    /// `matched_indices`, mirror the default renderer, or compose an
    /// [`ImageWidget`](crate::ImageWidget) icon — the former `PaletteItem::icon()`
    /// axis). Runs per visible row per paint; should be cheap.
    pub fn item_renderer(self, f: impl Fn(&I, &MatchScore) -> Box<dyn Widget> + 'static) -> Self {
        *self.body.item_renderer.borrow_mut() = Some(Rc::new(f));
        self
    }

    /// **ONE-SHOT event: a row was activated** (Enter / left-click), fired
    /// with the chosen item BY VALUE (cloned out of the snapshot).
    /// An [`Event<I>`] the consumer hears with [`listen`](Event::listen) —
    /// "a command dispatched" is the canonical one-shot. Delivered in the
    /// flush's effect phase; the palette closes (`visible` → false) in the
    /// same dispatch that fires, so a listener observes the closed state.
    /// The listener lives as long as the scope it was made in.
    pub fn activated(&self) -> Event<I> {
        self.body.activated.get()
    }

    /// Set the placeholder text shown in the empty search input.
    /// Default: the catalog's `command-palette-placeholder` ("Type a command…"
    /// in en-US), read where shown. Reactive: a `Signal` / `derived`
    /// label follows a live language change.
    pub fn placeholder(self, text: impl Into<openapp_signals::MaybeSignal<String>>) -> Self {
        *self.body.placeholder.borrow_mut() = text.into();
        self
    }

    /// Cap the number of results shown. Default `50`.
    /// The result list scrolls inside a viewport of at most
    /// [`Self::visible_rows`] rows; arrow-key navigation walks the
    /// full `min(filtered, max_results)` window with
    /// scroll-into-view.
    pub fn max_results(self, n: usize) -> Self {
        self.body.max_results.set(n.max(1));
        self
    }

    /// How many result rows are visible at once before the list scrolls —
    /// the results viewport cap. Default `10`; a `0` is read as `1`. The
    /// palette's height is the search row plus `min(results, visible_rows)`
    /// row pitches.
    pub fn visible_rows(self, n: usize) -> Self {
        self.body.visible_rows.set(n.max(1));
        self
    }

    /// Visibility-signal handle. Reads + writes route through the
    /// same `SignalCell` the constructor received.
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        self.visibility.read_only()
    }

    /// Query-signal handle — the read side of the palette-owned query SSOT
    /// (the embedded field writes it; owned state goes out
    /// read-only). Tests that need to seed a query without typing use
    /// [`Self::set_query_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn query_signal(&self) -> ReadSignal<String> {
        self.body.query.read_only()
    }

    /// **Test-support writer** for the palette-owned query.
    /// Writes the same SSOT the embedded field writes, so the query-change
    /// effect re-highlights the top row exactly as a typed edit does.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_query_for_test(&self, query: String) {
        self.body.query.set(query);
    }

    /// **Test-support detached writer** for the query: for a
    /// fixture that writes it after the palette has moved into the tree (the
    /// read side is [`Self::query_signal`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn query_writer_for_test(&self) -> impl Fn(String) + 'static + use<I> {
        let cell = self.body.query.clone();
        move |value| cell.set(value)
    }

    /// **Test-support writer** for the palette-owned selected row.
    /// Production moves the row through the keyboard router.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_selected_index_for_test(&self, index: Option<usize>) {
        self.body.selected_index.set(index);
    }

    /// **Test-support detached writer** for the selected row: for a
    /// fixture that seeds it after the widget has moved into the tree (the
    /// read side is the read-only getter above).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selected_index_writer_for_test(&self) -> impl Fn(Option<usize>) + 'static + use<I> {
        let cell = self.body.selected_index.clone();
        move |value| cell.set(value)
    }

    /// The palette's cursor — the highlighted result row, which the arrows move
    /// (read-only). It is not the run command: that is [`Self::activated`].
    pub fn cursor_signal(&self) -> openapp_signals::ReadSignal<Option<usize>> {
        self.body.selected_index.read_only()
    }

    /// Filtered indices snapshot — __test-support read of the most
    /// recent fuzzy-ranked result list. Recomputed lazily on
    /// `query` + `items` writes via [`PaletteBody::recompute_filtered`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn filtered_for_test(&self) -> Vec<usize> {
        // Force a recompute against the current signals so tests that
        // dispatch `query.set(...)` + read this accessor see the
        // ranked list without spinning a paint pass.
        self.body.recompute_filtered();
        self.body.filtered.borrow().clone()
    }

    /// **Test-support — borrow the template [`PaletteBody`].** The
    /// non-generic [`Popup`] value-boxes its content into the arena and
    /// exposes no typed `content`, so the body lives on the palette wrapper
    /// directly.
    #[doc(hidden)]
    pub fn body(&self) -> &PaletteBody<I> {
        &self.body
    }

    /// **Test-support — CONSUME the palette and yield a freshly-built
    /// mountable [`Popup`]** ([`Popup`] is non-generic) so a popup-shape witness can mount the palette's REAL
    /// popup on a `Runtime` via the canonical production `Runtime::push_popup`
    /// wrapper (which consumes the popup by value). The returned popup carries
    /// the palette's dismiss policy (`dismiss_on_escape = true`,
    /// `dismiss_on_outside_click = true`) + the dismiss reset handler — the
    /// same popup [`Self::popup_factory`] pushes on open — wrapping a body
    /// clone that shares the palette's live signals.
    ///
    /// The palette's `visible()` signal handle (a `Copy` `Signal<bool>`)
    /// must be captured BEFORE this call, since it consumes `self`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __into_popup_for_test(self) -> Popup {
        self.popup_factory()()
    }
}

// PaletteBody fuzzy-ranking + dispatch helpers
impl<I: Clone + Send + 'static> PaletteBody<I> {
    /// Recompute ONLY the `self.filtered` + `self.scores` cells against the
    /// current `query` + `items` snapshot through the installed matcher — NO
    /// `selected_index` signal write. Idempotent — calling this twice on the
    /// same input yields byte-identical output (the determinism carrier;
    /// `f32` scores sort via `total_cmp`, a TOTAL order).
    ///
    /// Split out of
    /// [`Self::recompute_filtered`] so the MOUNTED clone's `paint` can refresh
    /// its filtered rows WITHOUT a signal write (the clone is an arena container
    /// once it embeds the focused field, so its `Renderable::layout` recompute
    /// no longer runs via the leaf-measure path — paint refreshes the cells; the
    /// clamp stays on the write-eligible `layout` + nav paths).
    fn recompute_filtered_cells(&self) {
        let query = self.query.peek();
        let items_snapshot = self.items.borrow().peek();
        let (ranked, ranked_scores): (Vec<usize>, Vec<MatchScore>) = if query.is_empty() {
            (
                (0..items_snapshot.len()).collect(),
                vec![MatchScore::default(); items_snapshot.len()],
            )
        } else {
            let matcher = self.matcher.borrow().clone();
            let mut scored: Vec<(MatchScore, usize)> = Vec::with_capacity(items_snapshot.len());
            for (idx, item) in items_snapshot.iter().enumerate() {
                if let Some(s) = (matcher)(item, &query) {
                    scored.push((s, idx));
                }
            }
            scored.sort_by(|(s1, i1), (s2, i2)| s2.score.total_cmp(&s1.score).then(i1.cmp(i2)));
            scored.into_iter().map(|(s, idx)| (idx, s)).unzip()
        };
        *self.filtered.borrow_mut() = ranked;
        *self.scores.borrow_mut() = ranked_scores;
    }

    /// Recompute `self.filtered` + `self.scores`, THEN clamp `selected_index`
    /// into the navigable window. Called from `Renderable::layout` (the template
    /// leaf) + `filtered_for_test` — the write-eligible paths.
    fn recompute_filtered(&self) {
        // These reads belong to preparation/layout, so live query, data and
        // eligibility changes invalidate the prepared row geometry.
        let _ = self.query.get();
        let items = self.items.borrow().get();
        self.recompute_filtered_cells();
        // A close may be drained before this frame refreshes the template or
        // the departing mounted body. Refresh ranking, but preserve the
        // synchronous dismiss reset instead of reselecting an invisible row.
        if !self.visible.peek() {
            return;
        }
        let indices = self.filtered.borrow().clone();
        let count = indices.len().min(self.max_results.get());
        self.cursor
            .reconcile(&crate::row_cursor::IndexRows(count), true, |index| {
                items.get(indices[index]).is_some_and(|item| {
                    self.row_enabled
                        .as_ref()
                        .is_none_or(|enabled| enabled(item))
                })
            });
    }

    fn row_is_enabled(&self, index: usize) -> bool {
        let original = self.filtered.borrow().get(index).copied();
        let items = self.items.borrow().peek();
        original
            .and_then(|original| items.get(original))
            .is_some_and(|item| {
                self.row_enabled
                    .as_ref()
                    .is_none_or(|enabled| enabled(item))
            })
    }

    fn navigate(&self, step: crate::row_cursor::RowStep) {
        self.recompute_filtered_cells();
        let indices = self.filtered.borrow().clone();
        let items = self.items.borrow().peek();
        let count = indices.len().min(self.max_results.get());
        let pitch = self.row_extents.row_pitch.get();
        let page = crate::row_cursor::page_size(self.row_extents.viewport_h.get(), pitch);
        let next = self
            .cursor
            .step(&crate::row_cursor::IndexRows(count), step, page, |index| {
                items.get(indices[index]).is_some_and(|item| {
                    self.row_enabled
                        .as_ref()
                        .is_none_or(|enabled| enabled(item))
                })
            });
        // w7-15b — the selected row is the declaration's `follow` (revealed by
        // the engine at its commit); no navigable row is the reset door.
        if next.is_none() {
            self.scroll.scroll_to_top();
        }
    }

    /// The result rows' ACCESSIBILITY identity (fork F8): each match named
    /// by its ORIGINAL item index, in display order. (The pointer and the
    /// keys name rows by display slot.)
    fn result_keys(&self) -> crate::row_keys::ItemKeys<usize> {
        crate::row_keys::ItemKeys::new(
            self.filtered
                .borrow()
                .iter()
                .map(|&original| Some(original))
                .collect(),
        )
    }

    /// The keyboard-navigable result-row count:
    /// `min(filtered.len(), max_results)`.
    fn navigable_len(&self) -> usize {
        self.filtered.borrow().len().min(self.max_results.get())
    }

    /// THE result-row geometry for `bounds`: the rows viewport, the clamped
    /// scroll offset, and one SCREEN-SPACE rect per navigable row (including
    /// scrolled-out ones, so the rects stay index-aligned). `prepare_geometry`
    /// publishes it and `paint` draws it — one formula, so the rects a click
    /// hit-tests are the rects the rows were drawn at.
    fn rows_geometry(
        &self,
        bounds: Rect<Committed>,
        cascade: &openapp_style::ComputedStyle,
    ) -> (Rect<Committed>, f32, Vec<Rect<Committed>>) {
        let (_, rows_rect) = palette_regions(bounds, &cascade.spacing);
        let shown = self.navigable_len();
        let pitch = result_row_pitch(cascade);
        let content_h = (shown as f32) * pitch;
        let max_scroll = (content_h - rows_rect.size.height).max(0.0);
        let scroll = self.scroll.offset_signal().peek().y.clamp(0.0, max_scroll);
        let rects = (0..shown)
            .map(|i| Rect {
                origin: Point::new(
                    rows_rect.origin.x,
                    rows_rect.origin.y - scroll + (i as f32) * pitch,
                ),
                size: Size {
                    width: rows_rect.size.width,
                    height: pitch,
                },
            })
            .collect();
        (rows_rect, scroll, rects)
    }

    /// The selection-cleared reset: a `selected_index` write of `None` — the
    /// keyboard arms, or an app driving
    /// [`CommandPalette::selected_index_signal`] — takes the results back to
    /// the top through the controller's clamped reset door at the next flush.
    /// A `Some` selection is the declaration's `follow`.
    fn reveal_effect(
        selected_index: Signal<Option<usize>>,
        scroll: openapp_widget::ScrollController,
    ) -> openapp_signals::EffectHandle {
        openapp_signals::guarded_root_effect(move || {
            if selected_index.get().is_none() {
                scroll.scroll_to_top();
            }
        })
    }

    /// **Test-support — invoke [`Self::dispatch_select`] without
    /// constructing a full `EventCtx`.** The end-to-end test uses
    /// the production keyboard path; per-mechanism tests at
    /// `crates/openapp-widgets/tests/misc_20/command_palette_widget_behavior.rs`
    /// call this hook to exercise the callback wiring without
    /// spinning a `Runtime`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p4_11_dispatch_select_for_test(&self) {
        self.dispatch_select();
    }

    /// **Test-support — the current results-list scroll offset
    /// (logical px).** Mirrors `ComboboxBody::scroll_offset_for_test`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scroll_offset_for_test(&self) -> f32 {
        self.scroll.offset_signal().peek().y
    }

    /// Fire the [`CommandPalette::activated`] event with the item at
    /// `filtered[selected_index]`, then close the palette + clear the
    /// query. No-op if no row is selected.
    fn dispatch_select(&self) {
        self.recompute_filtered();
        if let Some(sel) = self.selected_index.peek() {
            self.select_visual(sel);
        }
    }

    /// Shared Enter/click selection funnel: fire `activated` with a
    /// BY-VALUE clone of the item at `filtered[visual_idx]`, then
    /// close + reset. No-op when the index is out of the filtered
    /// range.
    fn select_visual(&self, visual_idx: usize) {
        if !self.row_is_enabled(visual_idx) {
            return;
        }
        let item_idx = {
            let filtered = self.filtered.borrow();
            let Some(&item_idx) = filtered.get(visual_idx) else {
                return;
            };
            item_idx
        };
        let items_snapshot = self.items.borrow().peek();
        let Some(item) = items_snapshot.get(item_idx).cloned() else {
            return;
        };
        // Fire the one-shot (delivered at the flush), then
        // close + reset synchronously.
        self.activated.fire(item);
        // Close + reset.
        self.visible.set(false);
        self.query.set(String::new());
        self.selected_index.set_if_changed(None);
        // w7-15b — the reset door (clamped).
        self.scroll.scroll_to_top();
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget impls for PaletteBody<I>
// ─────────────────────────────────────────────────────────────────────────

/// Fixed palette width in logical pixels.
const PALETTE_WIDTH: f32 = 600.0;

/// **The palette's width in a window `viewport_width` wide**:
/// [`PALETTE_WIDTH`] at most, and in a narrower window the window less the
/// palette's margin each side ([`crate::window_overlay::overlay_width_in`],
/// the one rule for overlays that anchor to the window, with
/// [`openapp_style::defaults::palette_margin`]). Every width the palette takes
/// — the body's measure, the mounted clone's pinned box, the inline fallback's
/// popup — reads it.
fn palette_width(viewport_width: f32, spacing: &openapp_style::SpacingScale) -> f32 {
    crate::window_overlay::overlay_width_in(
        viewport_width,
        PALETTE_WIDTH,
        openapp_style::defaults::palette_margin(spacing),
    )
}

/// **The [`PopupAnchor::AtPoint`] x that centres the palette**
/// ([`palette_width`]) in a window `viewport_width` wide: its margin from each
/// side edge whenever the window is narrower than the palette's wish plus its
/// margins. The point is the popup's START corner (the popup solve mirrors a
/// point anchor in a right-to-left window), so there it is the centred box's
/// RIGHT edge.
fn palette_anchor_x(
    viewport_width: f32,
    spacing: &openapp_style::SpacingScale,
    direction: openapp_geo::LayoutDirection,
) -> f32 {
    let width = palette_width(viewport_width, spacing);
    let left = (viewport_width - width) * 0.5;
    if direction.is_rtl() {
        left + width
    } else {
        left
    }
}
/// Search-input row height in logical pixels, at the stock text size.
const SEARCH_ROW_HEIGHT: f32 = 36.0;

/// The height of the search row with the user's text size.
fn search_row_height() -> f32 {
    crate::typography::for_text_size(SEARCH_ROW_HEIGHT)
}

/// A result row's pitch under `cascade`: the band type the rows
/// paint at ([`crate::menu_chrome::menu_band_font_size`]) × the density.
fn result_row_pitch(cascade: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::row_pitch(
        crate::menu_chrome::menu_band_font_size(cascade),
        &cascade.density,
    )
}

/// The results-row extents `PaletteBody::prepare_geometry` publishes: the
/// viewport the rows scroll inside, the content they add up to and the row
/// pitch. Shared (`Rc`) with the highlight-into-view effect, which runs outside
/// `&self`.
struct RowExtents {
    /// The results viewport's height — the wheel clamp + reveal extent.
    viewport_h: Cell<f32>,
    /// The result-row pitch the last layout / preparation resolved —
    /// the cascade-less paths' (keys, reveal) value.
    row_pitch: Cell<f32>,
}

impl Default for RowExtents {
    fn default() -> Self {
        Self {
            viewport_h: Cell::new(0.0),
            row_pitch: Cell::new(openapp_style::defaults::row_pitch(
                openapp_style::TypeScale::baseline().body,
                &openapp_style::Density::regular(),
            )),
        }
    }
}

/// Default result cap (`max_results`).
const DEFAULT_MAX_RESULTS: usize = 50;
/// Stock result rows visible at once — the results VIEWPORT cap, the
/// default of [`CommandPalette::visible_rows`]. A longer result list (up to
/// `max_results`) scrolls within it (wheel + highlight-into-view), mirroring
/// the Combobox `MAX_VISIBLE_ROWS` machinery.
const DEFAULT_VISIBLE_RESULT_ROWS: usize = 10;
// Width of the scrollbar thumb painted at the results' right edge on
// overflow.

fn palette_insets(spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
    openapp_geo::ContentInsets::new(openapp_style::defaults::palette_padding(spacing))
}
fn palette_regions<S>(
    bounds: Rect<S>,
    spacing: &openapp_style::SpacingScale,
) -> (Rect<S>, Rect<S>) {
    palette_insets(spacing).content_rect(bounds).split_edge(
        openapp_geo::RectEdge::Top,
        search_row_height(),
        openapp_style::defaults::palette_section_gap(spacing),
    )
}

impl<I: Clone + Send + 'static> PaletteBody<I> {
    /// The template body's reactive inputs: subscribe the
    /// measuring node to visibility, query and items (a write re-measures it),
    /// and refresh the filtered rows.
    fn observe_inputs(&self) {
        let _vis = self.visible.get();
        let _q = self.query.get();
        let _n = self.items.borrow().get();
        self.recompute_filtered();
    }

    /// The body's intrinsic height for the CURRENT filtered count:
    /// pads + search row + gap + `min(results, viewport-rows)` rows.
    fn intrinsic_height(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        let spacing = &cascade.spacing;
        let result_count = self.navigable_len();
        let visible_rows = result_count.min(self.visible_rows.get());
        palette_insets(spacing)
            .expand(Size {
                width: 0.0,
                height: search_row_height()
                    + openapp_style::defaults::palette_section_gap(spacing)
                    + visible_rows as f32 * result_row_pitch(cascade),
            })
            .height
    }
}

impl<I: Clone + Send + 'static> Renderable for PaletteBody<I> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // P4.21 #REACT-1 — `.get()` so the painting widget's tracking
        // entry registers a PaintOnly subscription.
        if !self.visible.get() {
            return;
        }
        // **Card CP-command-palette-embed-textfield.** Refresh the ranked rows
        // against the live query + items BEFORE painting. Once the mounted clone
        // embeds the focused field it is an arena CONTAINER, so its
        // `Renderable::layout` recompute no longer runs via the leaf-measure
        // path; recompute the cells here (no `selected_index` signal write — the
        // clamp stays on `layout`/nav). No-op-cheap + idempotent for the template
        // leaf, which also recomputes in `layout`. The reactive `query.get()` /
        // `items.get()` subscriptions below mark this body paint-dirty on a
        // filter-affecting write so this refreshed set actually reaches pixels.
        self.recompute_filtered_cells();
        // P4.22 §3.11 AP#11 — pseudo-state-bit read.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states);
        // Phase 5.7 (Color Wiring, p57-11 / D8): the chrome-overlay +
        // focus-ring discriminator reads the AUTHORITATIVE mode bit on the
        // resolved `Theme` (guess->fact; byte-identical for the built-in
        // themes per D8b/D5) instead of the eradicated luminance guess.
        // D9 BINDING — read theme.surface per paint for the palette
        // backdrop. The palette is one of the highest-risk Phase 4
        // widgets for Class E #25 re-introduction (custom Popup
        // background); the per-paint theme read is the structural
        // defense. Opaque floor so this occluding palette panel never
        // renders see-through under the transparent `root_default` cascade
        // (`.no_theme()` / unseeded FollowSystem); no-op when themed.
        // styleable-adoption family 4 — the palette's surfaces from its ONE
        // slot stack through the shared item resolver: the PANEL (`base`), the
        // result row under the pointer (`pointer` — a wash), the
        // keyboard-selected row (`selected` — the accent pair). A disabled
        // palette paints no wash and no dimmed ink of its own (w3-03): the
        // runtime composites the whole node once at `disabled_opacity`.
        // w6-05b1 — the row pointer state is the runtime's (this body's item
        // host); read untracked: the runtime damages exactly the rows whose
        // state changed.
        let pointer = self.pointer.peek();
        let looks = self.looks(ctx, psr, &pointer);
        let app = ctx.app_theme();
        // P4.22 §3.11 — the pointer rung washes the RESULT ROW under the
        // pointer (the SegmentedControl per-segment recipe), never the whole
        // panel (the Support-Desk ⌘K finding); the row wash paints inside the
        // row loop below (it must ride the scroll clip).
        let mut panel = openapp_widget::ResolvedSurface::of(&looks.base, app);
        // The text family's ONE focus visual (the text pack's focus slot —
        // focus-outline) may swap the frame's colour.
        // The mounted search child holds focus and is deliberately chromeless;
        // this row owns its delegated text-family chrome, not the list's state.
        let focus = crate::pseudo_state_paint::text_family_focus(psr.with_focus_within(), app);
        if let Some(colour) = focus.border {
            panel.border.color = colour;
        }
        let fg = looks.base.ink(app);
        // The search/results divider: THE derived rule ink.
        let rule = openapp_style::defaults::rule(app);
        // The row inks, decided once for every row below (the surfaces are
        // the item paint door's, from `looks`).
        let row_radius = looks.selected.corner_radius;
        let selected_ink = looks.selected.ink(app);
        let pointer_ink = looks.pointer.as_ref().map(|pointer| pointer.ink(app));
        let disabled_dim = openapp_style::defaults::disabled_opacity(app);
        openapp_widget::paint_resolved_surface(ctx, bounds, looks.base.corner_radius, &panel);

        // Search-input row.
        let (search_rect, rows_rect) = palette_regions(bounds, &ctx.theme.spacing);
        // …and the focus ring marks the search input (the palette's text
        // field), drawn just INSIDE its full-width row, through the one painter.
        openapp_widget::paint_outline_ring(ctx, search_rect, 0.0, focus.ring.inside());
        // w3-33 — the search row's TEXT is the embedded field's own paint: on
        // the MOUNTED clone the field is laid out at this row and draws its
        // text, caret, selection, IME preedit and placeholder itself (its caret
        // blink damages only the caret sliver). The body draws the row's
        // chrome only — the focus ring above and the divider below. The
        // retired lookalike (a second copy of the query text, preedit
        // underline and caret drawn here from a 0×0 proxy's model, with a
        // whole-body 2 Hz blink) is gone. Only the never-mounted TEMPLATE body,
        // which has no field, still draws the committed query / placeholder,
        // so a direct-paint harness sees the row.
        let _q_sub = self.query.get();
        if self.search_field_id.get().is_none() {
            let (display, color) = if _q_sub.is_empty() {
                (
                    self.placeholder.borrow().get(),
                    ctx.app_theme().on_background_muted,
                )
            } else {
                (_q_sub.clone(), fg)
            };
            let search_font = crate::menu_chrome::palette_search_font_size(&ctx.theme);
            let para = crate::typography::paragraph(
                &ctx.theme,
                ctx.direction,
                &display,
                search_font,
                color,
            );
            // w5-105a: the query starts at the window's start.
            let query_origin = para.origin_in(
                search_rect,
                TextBox::CapBand,
                crate::mirror::align(ctx.direction, Alignment::CenterLeft),
            );
            ctx.painter.draw_paragraph(&para, query_origin);
        }
        // Underline for the search input — a divider between the search
        // field and the results: THE derived rule ink.
        let underline = search_rect
            .split_edge(openapp_geo::RectEdge::Bottom, 1.0, 0.0)
            .0;
        ctx.painter.fill_rect(underline, &Paint::Solid(rule));

        // ── Result rows — a scrolling viewport (the Combobox idiom). ──
        let filtered = self.filtered.borrow();
        let scores = self.scores.borrow();
        // P4.21 #REACT-1 — `.get()` for `items` + `selected_index` so
        // ArrowDown/Up + items mutations mark paint-dirty.
        let items_snapshot = self.items.borrow().get();
        let sel = self.selected_index.get();
        let max_results = self.max_results.get();
        let shown = filtered.len().min(max_results);

        let viewport_h = rows_rect.size.height;
        let pitch = result_row_pitch(&ctx.theme);
        let content_h = (shown as f32) * pitch;
        let max_scroll = (content_h - viewport_h).max(0.0);
        // Wheel offset (subscribing so a scroll re-paints), clamped for the
        // read. w3-01 item 1: paint neither publishes the viewport height nor
        // moves the offset — `prepare_geometry` publishes the geometry and the
        // keyboard arms reveal the selection, so a first-frame click and a
        // skipped paint both behave.
        let scroll = self.scroll.offset_signal().get().y.clamp(0.0, max_scroll);

        // w5-104 — the rows are scrolled content, cut to the results region so
        // scrolled-out rows are hidden. Card `w6-05b2-ii` (F4): the results
        // viewport is declared on the results host (`PaletteRows`, placed ON
        // `rows_rect`), whose children the runtime cuts to that body; the
        // washes and default rows this body paints for the same region are
        // cut to it here.
        ctx.painter.save();
        ctx.painter.clip_rect(rows_rect);
        {
            let mut y = rows_rect.origin.y - scroll;
            for (visual_idx, &item_idx) in filtered.iter().take(max_results).enumerate() {
                let row_bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(rows_rect.origin.x, y),
                    size: Size {
                        width: rows_rect.size.width,
                        height: pitch,
                    },
                };
                // Skip painting rows fully outside the viewport, but still
                // record their (screen-space) rects so the click hit-test
                // stays index-aligned.
                let visible = y + pitch > rows_rect.origin.y && y < rows_rect.origin.y + viewport_h;
                if visible {
                    // Card `w3-03`: the keyboard-selected row is the SELECTION
                    // pair (the accent fill, its label inked `on_selection`); a
                    // row under the pointer takes THE state layer on the panel's
                    // `surface` ground. (Both were the inherited text ink at a
                    // private alpha — 32 and 16.)
                    // The keyboard-selected row is the `selected` look (the
                    // accent pair); a row under the pointer takes the `pointer`
                    // look (the stock layer on the panel's surface ground). The
                    // selected row takes no pointer layer: it IS the palette's
                    // highlight (a native palette does not wash its highlight).
                    // w6-05b1 — the item paint door: the selected row takes
                    // no pointer layer (it IS the highlight; the item state
                    // says so), a row under the pointer the pointer look.
                    let selected = Some(visual_idx) == sel;
                    let (hovered, active) = pointer.of(&visual_idx);
                    let enabled = self.row_is_enabled(visual_idx);
                    let state = openapp_widget::ItemState::default()
                        .with_selected(selected)
                        .with_hovered(hovered && !selected)
                        .with_active(active && !selected)
                        .with_disabled(!enabled);
                    let fg = if selected {
                        selected_ink
                    } else if let (true, Some(ink)) = (state.hovered || state.active, pointer_ink) {
                        ink
                    } else {
                        fg
                    };
                    // A MODEL-disabled row paints its content at the one disabled
                    // token, inline (a painted row has no node for the runtime's
                    // layer — the family-4 ruling Q3).
                    let row_opacity = if enabled { 1.0 } else { disabled_dim };
                    if let Some(item) = items_snapshot.get(item_idx) {
                        openapp_widget::paint_item(
                            ctx,
                            row_bounds,
                            row_radius,
                            state,
                            &looks,
                            |ctx| {
                                crate::pseudo_state_paint::with_inline_opacity_layer(
                                    ctx,
                                    row_opacity,
                                    |ctx| {
                                        let score =
                                            scores.get(visual_idx).cloned().unwrap_or_default();
                                        if self.item_renderer.borrow().is_some() {
                                            // The custom rows are MOUNTED nodes under the
                                            // results host; the runtime paints them over
                                            // this wash in their `ItemRow`'s ink.
                                        } else {
                                            self.paint_default_row(
                                                ctx, item, &score, row_bounds, fg,
                                            );
                                        }
                                    },
                                );
                            },
                        );
                    }
                }
                y += pitch;
            }
        }
        ctx.painter.restore();
    }
}

impl<I: Clone + Send + 'static> PaletteBody<I> {
    /// Disable the panel: the storage its `disabled_source`
    /// hands the runtime. [`CommandPalette::disabled`] delegates here.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// The palette's surfaces for the node's live states with the pointer
    /// bits taken from its ROWS (the pointer surface is the
    /// hovered / held row's) — the ONE decision the panel, the pointer row and
    /// the selected row read.
    fn looks(
        &self,
        ctx: &PaintCtx<'_>,
        psr: crate::pseudo_state_paint::PseudoStateRead,
        pointer: &openapp_widget::ItemPointer<usize>,
    ) -> openapp_widget::ItemSurfaces {
        openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &self.slots,
            &palette_slots(ctx.app_theme()),
            openapp_style::AccessibilityPreferences::default(),
            pointer.states(
                openapp_style::PseudoStates::new()
                    .with_focus(psr.focused())
                    .with_focus_visible(psr.focus_ring())
                    .with_disabled(psr.disabled()),
            ),
        )
    }

    /// The DEFAULT row renderer: the item's `Display` text with
    /// **matched-character highlighting** — each `matched_indices`
    /// char run gets the text-selection highlight painted behind its glyphs
    /// (rects from [`openapp_text::LaidOutParagraph::selection_rects`])
    /// before the label paragraph draws on top.
    fn paint_default_row(
        &self,
        ctx: &mut PaintCtx<'_>,
        item: &I,
        score: &MatchScore,
        row_bounds: Rect<Committed>,
        fg: Color,
    ) {
        let label = (self.label_fn)(item);
        // GAPS G83 — the result row is menu-family BAND type (the same face
        // the menu-bar titles and the `MenuButton` trigger resolve), read
        // through the shared ladder instead of a literal `14.0`. The default
        // cascade resolves `14.0`, byte-identical.
        let label_para = crate::typography::paragraph(
            &ctx.theme,
            ctx.direction,
            &label,
            crate::menu_chrome::menu_band_font_size(&ctx.theme),
            fg,
        );
        // Centred in the row by its cap band — what the retired `+ 6.0` was
        // standing in for.
        let label_band = Rect::new(
            row_bounds.origin.x + 4.0,
            row_bounds.origin.y,
            (row_bounds.size.width - 4.0).max(0.0),
            row_bounds.size.height,
        );
        // w5-105a: the row's label starts at the window's start.
        let label_origin = label_para.origin_in(
            {
                let mut placed = label_band;
                placed.origin.x = row_bounds.origin.x
                    + ctx.direction.leading_offset(
                        row_bounds.size.width - placed.size.width,
                        placed.origin.x - row_bounds.origin.x,
                    );
                placed
            },
            TextBox::CapBand,
            crate::mirror::align(ctx.direction, Alignment::CenterLeft),
        );
        if !score.matched_indices.is_empty() {
            // Char indices → byte ranges, merging consecutive chars
            // into runs so a contiguous match paints ONE wash rect.
            let char_bytes: Vec<(usize, usize)> = label
                .char_indices()
                .map(|(b, c)| (b, b + c.len_utf8()))
                .collect();
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for &ci in &score.matched_indices {
                let Some(&(bs, be)) = char_bytes.get(ci) else {
                    continue;
                };
                if let Some(last) = runs.last_mut() {
                    if last.1 == bs {
                        last.1 = be;
                        continue;
                    }
                }
                runs.push((bs, be));
            }
            // Card `w3-03`: the matched glyphs sit on THE text-selection
            // highlight (the `selection` role at its alpha), under glyphs that
            // keep their ink — it was the inherited text ink @ 56.
            let match_highlight = openapp_style::defaults::text_selection(ctx.app_theme());
            for (bs, be) in runs {
                for r in label_para.selection_rects(bs..be) {
                    let dr = Rect {
                        origin: Point::new(
                            label_origin.x + r.origin.x,
                            label_origin.y + r.origin.y,
                        ),
                        size: r.size,
                    };
                    ctx.painter.fill_rect(dr, &Paint::Solid(match_highlight));
                }
            }
        }
        ctx.painter.draw_paragraph(&label_para, label_origin);
    }
}

impl<I: Clone + Send + 'static> openapp_widget::Sizable for PaletteBody<I> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<I: Clone + Send + 'static> Widget for PaletteBody<I> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `CommandPalette::disabled` writes, handed to
    // the runtime's DISABLED producer (focus, input, cursor, AX and paint
    // read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity over the SAME pack the
    // palette paints with, for the runtime's layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        // w6-05b2-ii (F4) — the results host and its rows are children: the
        // pointer over the results is hover-WITHIN the body.
        let states = crate::pseudo_state_paint::selected_states(state, false)
            .with_hover(state.with_hover_within().hovered());
        crate::pseudo_state_paint::state_opacity_of(&self.slots, &palette_slots(theme), states)
    }

    /// The result rows' hit geometry is PREPARED, not painted, and the
    /// committed bounds bind for the rows' accessibility
    /// frames.
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default().click(move |_ctx| {
            if let Some((position, _)) = openapp_widget::row_of_ax_key(&self.result_keys(), key) {
                self.select_visual(position);
            }
        })
    }

    /// **One `ListBoxOption` item per result row**, through
    /// the ONE accessibility-item door (`items::ax_item`): named by the row's
    /// label, `selected` on the keyboard's row, its frame the SAME prepared
    /// row the item host resolves. The identity is the result's ORIGINAL item
    /// index (fork F8 — a survivor keeps its node when the query moves it);
    /// its place is its display slot among the matches. `None` while hidden.
    /// Peeked (the paint-side reads own the republish edge).
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        if !self.visible.peek() {
            return None;
        }
        let keys = self.result_keys();
        let items = self.items.borrow().peek();
        let selected = self.selected_index.peek();
        let painted_bounds = self.geometry_bounds.peek().unwrap_or_default();
        let rows = self.row_bounds.borrow();
        let filtered = self.filtered.borrow();
        let ax: Vec<_> = filtered
            .iter()
            .take(self.navigable_len())
            .enumerate()
            .filter_map(|(visual, &original)| {
                let item = items.get(original)?;
                let mut node = crate::collection_a11y::item_node_full(
                    openapp_a11y::AxRole::ListBoxOption,
                    Some((self.label_fn)(item)),
                    selected == Some(visual),
                    None,
                    None,
                );
                node.state.disabled = self
                    .row_enabled
                    .as_ref()
                    .is_some_and(|enabled| !enabled(item));
                openapp_widget::ax_item(
                    &keys,
                    &original,
                    node,
                    rows.get(visual)
                        .and_then(|r| crate::collection_a11y::item_rect_local(painted_bounds, *r)),
                )
            })
            .collect();
        Some(openapp_widget::ax_items(&keys, ax))
    }

    /// Publish the results viewport + the per-row rects the click and hover
    /// arms hit-test. The runtime runs this after every layout and BEFORE it
    /// dispatches, so the first click after ⌘K opens the palette lands on the
    /// row under the pointer (it used to hit-test the previous frame's rects —
    /// none at all on the first frame).
    /// The results list is a scroll viewport the runtime
    /// drives (`EdgePolicy::Chain`; its chain ends at the overlay root) and
    /// commits: the viewport is the rows region, the content its rows.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
        // The results viewport's declaration is the results host's
        // (`PaletteRows::mount`), with `.children()`, so a scroll moves the
        // mounted rows and never the search field.
        // w6-05b1 — this body is its result rows' item host: the runtime
        // resolves the enabled row under the pointer (inside the declared rows
        // viewport — never the search row) and writes `pointer`. The rows are
        // the navigable window by visual position, at the prepared pitch.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.pointer,
                |palette: &Self| {
                    Rc::new(crate::row_keys::PositionKeys(palette.navigable_len()))
                        as Rc<dyn openapp_widget::RowKeys<usize>>
                },
                // The rows' top moved by the LIVE scroll offset (clamped as
                // `rows_geometry` clamps it), so a wheel under a still pointer
                // re-resolves the row now under it.
                |palette: &Self, bounds| {
                    let rows = palette_regions(bounds, &palette.length_context.cascade().spacing).1;
                    let pitch = palette.row_extents.row_pitch.get();
                    let max = (palette.navigable_len() as f32 * pitch - rows.size.height).max(0.0);
                    let offset = palette.scroll.offset_signal().peek().y.clamp(0.0, max);
                    openapp_widget::ItemGeometry::uniform(rows.origin.y - offset, pitch)
                },
            )
            .enabled(|palette: &Self, row: &usize| palette.row_is_enabled(*row)),
        );
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Heat 3 / U5-1 c — the receiving window's size and direction, which
        // `layout_style_resolved` sizes the mounted panel from.
        self.last_viewport.set(ctx.viewport.size);
        self.last_direction.set(ctx.direction);
        self.recompute_filtered();
        let (rows_rect, _, _) = self.rows_geometry(bounds, ctx.theme);
        let pitch = result_row_pitch(ctx.theme);
        self.row_extents.row_pitch.set(pitch);
        self.row_extents.viewport_h.set(rows_rect.size.height);
        // w5-14b — the extents are the declaration's (committed before this
        // preparation, from the same geometry). The engine clamps the offset
        // at its commit, `rows_geometry` reads the clamped offset, and the
        // selected row is the declaration's `follow`.
        let (_, _, rects) = self.rows_geometry(bounds, ctx.theme);
        *self.row_bounds.borrow_mut() = rects;
        // w6-05b2-ii — the custom rows' inks: the SAME looks the washes paint
        // from (the keyboard's row the selected pair, the row under the
        // pointer the pointer look), published once for every mounted row.
        if let Some(rows) = &self.custom_rows {
            let psr = crate::pseudo_state_paint::read_pseudo_state_geometry(ctx);
            let looks = openapp_widget::ItemSurfaces::resolve(
                ctx.theme,
                &self.slots,
                &palette_slots(ctx.app_theme),
                openapp_style::AccessibilityPreferences::default(),
                self.pointer.peek().states(
                    openapp_style::PseudoStates::new()
                        .with_focus(psr.focused())
                        .with_focus_visible(psr.focus_ring())
                        .with_disabled(psr.disabled()),
                ),
            );
            rows.set_inks(
                crate::pseudo_state_paint::RowInks::of(&looks, ctx.app_theme, true)
                    .item_inks(openapp_style::defaults::disabled_opacity(ctx.app_theme)),
            );
        }
    }

    /// **The focus-scoped input
    /// gate (find-bar precedent).**
    ///
    /// The palette body claims ONLY the LIST-navigation keys
    /// (Up/Down/Enter/Escape) + wheel scroll + row-click. It YIELDS
    /// (`Ignored`) every EDITING key — printable-character `KeyDown`,
    /// `Backspace`, and `TextInput` — so the runtime popup-body route's
    /// `== Handled` match-guard FAILS and the event falls through to the
    /// generic focused-widget walk, which delivers it to the auto-focused
    /// embedded search `TextField` (the query SSOT). IME (`ImeComposition` /
    /// `ImeCommit`) never reaches this method at all — the runtime IME
    /// pre-dispatch arm routes it straight to the focused field's registered
    /// `TextModel`. The bespoke `Character`/`TextInput`/`Backspace` append arms
    /// are RETIRED: typed + composed text now flows through the real field, so
    /// CJK/JP/KR input works and the preedit renders.
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled palette takes no input (the Radio / Checkbox gate).
        if !self.visible.peek() || self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
                ..
            } => {
                if let Some(step) = crate::row_cursor::RowStep::for_key(key, *modifiers, true) {
                    self.navigate(step);
                    return EventResult::Handled;
                }
                match key {
                    Key::Escape => {
                        // Mirrors Popup::dismiss_on_escape — the popup
                        // primitive's dispatch arm (via the wired
                        // `on_dismiss`) handles dismissal when the
                        // palette is mounted on the stack; we also flip
                        // the visibility signal directly so the
                        // visibility-driven paint body hides
                        // immediately in tests that drive events
                        // through the body's handle() without a full
                        // runtime mount.
                        self.visible.set(false);
                        self.query.set(String::new());
                        self.selected_index.set_if_changed(None);
                        // w7-15b — the reset door.
                        self.scroll.scroll_to_top();
                        EventResult::Handled
                    }
                    // The key that opened the palette may still be held: only
                    // a fresh press runs a command.
                    Key::Enter if *repeat => EventResult::Handled,
                    Key::Enter => {
                        self.dispatch_select();
                        EventResult::Handled
                    }
                    // Editing keys (printable `Character`, `Backspace`) YIELD to
                    // the auto-focused embedded field via the popup-body-route
                    // fall-through (find-bar FB1). The bespoke append arms are
                    // retired — the field owns the query text.
                    _ => EventResult::Ignored,
                }
            }
            // Typed-character `TextInput` — the editing-key half of the gate;
            // YIELD so it reaches the focused embedded field, not the bespoke
            // (retired) query append.
            // The user picks an item with Enter or a click: a left-click on
            // a result row selects it through the SAME funnel the Enter arm
            // uses.
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                // The released-on row is the ITEM under the pointer — the
                // runtime resolved it through this body's item host before this
                // dispatch (card `w6-05b1`; a disabled row is never an item, so
                // a release on it bubbles).
                if let Some(visual_idx) = self.pointer.peek().hovered {
                    self.select_visual(visual_idx);
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    /// On the MOUNTED clone (which
    /// embeds the focused field, so it is an arena CONTAINER) PIN the body's box
    /// to `palette_width × intrinsic_height` so the popup solve commits the
    /// panel at its real size (NOT the shrink-wrapped field width / filled
    /// viewport height). The `FillContainer` contribution below then insets the
    /// single field child by the search-row padding; the result rows are
    /// custom-painted below. The TEMPLATE body (no field, an arena leaf) keeps
    /// the default sizing so its `Renderable::layout` measure stands unchanged.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Stamp the covering spacing ramp (the contribution below insets
    /// the field by it), and on the MOUNTED clone pin the body's box to
    /// `palette_width × intrinsic_height` (the body is an arena container with a
    /// real, row-high field inside).
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        let mut style = self.layout_style().resolve_spacing(&cascade.spacing);
        if self.search_field_id.get().is_some() {
            self.recompute_filtered();
            let viewport = self.last_viewport.get().width;
            let width = if viewport > 0.0 {
                palette_width(viewport, &cascade.spacing)
            } else {
                PALETTE_WIDTH
            };
            style.width = Some(openapp_style::Dimension::Px(width));
            style.height = Some(openapp_style::Dimension::Px(self.intrinsic_height(cascade)));
        }
        style
    }

    /// The MOUNTED clone is a single-child fill container: its one
    /// child, the search field, sits at the padding origin (the search row's
    /// top-left) and fills the row's width at one row's height. The result
    /// rows below it are custom-painted. The TEMPLATE body has no child and
    /// stays a leaf.
    ///
    /// A structural container of TWO children: the
    /// search field on the search row and the results host on the results
    /// region.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.search_field_id.get()?;
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// The search field on the search row, the
    /// results host on the results region (the palette's padding and the
    /// section gap between them).
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let own = openapp_geo::space::Rect::<openapp_geo::space::Visual>::new(
            0.0,
            0.0,
            own_solved_size.width,
            own_solved_size.height,
        );
        let (search, results) = palette_regions(own, &cascade.spacing);
        let mut children = Vec::new();
        if let Some(id) = self.search_field_id.get() {
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id, search, false,
            ));
        }
        if let Some(id) = self.results_id.get() {
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id, results, false,
            ));
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PaletteBody"
    }

    /// **Drain the embedded search
    /// `TextField` into the arena.**
    ///
    /// Fired during the MOUNTED clone's own `insert_dyn` (the `push_popup` →
    /// `Popup::register_children` → `insert_dyn(cloneBody)` mount, bracketed in
    /// the popup-scope build + reactive-queue scopes). Drain the owned-inline
    /// field by value via `insert_dyn` — whose pre-insert hook fires the field's
    /// `register_text_model`, allocating its live `Caret` (the ONLY path that
    /// gives the field a real cursor + IME). Record the minted id so
    /// [`Self::children`] can expose it (autofocus + arena teardown) and `paint`
    /// can discriminate the clone from the template. Idempotent: once drained
    /// the slot is `None`. The TEMPLATE body's slot is `None`, so it stays a
    /// leaf (this visits nothing) — its custom-paint search row + leaf-measure
    /// recompute are unchanged.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(field) = self.search_field.borrow_mut().take() {
            let (id, _handle) = arena.insert_dyn(Box::new(field));
            self.search_field_id.set(Some(id));
        }
        // w6-05b2-ii (F4) — the results host, the custom rows' parent.
        if let Some(results) = self.results.borrow_mut().take() {
            let (id, _handle) = arena.insert_dyn(Box::new(results));
            self.results_id.set(Some(id));
        }
    }

    /// Expose the drained search
    /// field as this body's child so the popup's `.autofocus()`
    /// (`first_focusable_in`) focuses it on open, the popup `paint_subtree`
    /// descent renders it (its own text + caret + preedit underline), and the
    /// arena teardown on dismiss removes it (no orphan-node leak across opens).
    /// The TEMPLATE body has no field (`None`), so it stays a leaf.
    /// The results host is the second child — the custom
    /// `item_renderer` rows are mounted under it.
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.search_field_id.get() {
            out.push(id);
        }
        if let Some(id) = self.results_id.get() {
            out.push(id);
        }
    }

    /// **AccessKit accessibility-node override (the composition
    /// leg).** Publishes a `ListBox` node when the
    /// palette body is visible. The outer CommandPalette publishes
    /// the dialog frame; this listbox attaches as a descendant via
    /// the popup-stack walk.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        if !self.visible.peek() {
            return None;
        }
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ListBox)
                .with_value(Some(self.query.peek())),
        )
    }
}

/// What the results host reads from its palette body.
struct PaletteRowsSource<I: Clone + Send + 'static> {
    items: ReadSignal<Vec<I>>,
    query: ReadSignal<String>,
    selected: Signal<Option<usize>>,
    pointer: openapp_widget::ItemPointerState<usize>,
    row_enabled: Option<Rc<dyn Fn(&I) -> bool>>,
    filtered: Rc<RefCell<Vec<usize>>>,
    scores: Rc<RefCell<Vec<MatchScore>>>,
    renderer: Option<ItemRendererFn<I>>,
    max_results: usize,
    scroll: openapp_widget::ScrollController,
    extents: Rc<RowExtents>,
}

/// The palette's RESULTS host: the node the
/// results viewport is declared on (`.children()`), placed on the results
/// region beside the search field, so a scroll translates the mounted rows
/// and never the field. With an `item_renderer` its children are the custom
/// rows: `ItemRows<usize>` keyed by the result's ORIGINAL item index (F3),
/// its band the scroll window ± the overscan over the first `max_results`
/// matches, its content revision a derived counter over the items and the
/// query; the keyboard's row is the row's SELECTED state, the row under the
/// pointer its hovered state. The body paints the washes and the default rows
/// (F5) in the region it owns.
struct PaletteRows<I: Clone + Send + 'static> {
    sizing: openapp_widget::LayoutStyle,
    rows: openapp_widget::ItemRows<usize>,
    source: PaletteRowsSource<I>,
    /// The scroll window in rows (unbounded by the match count, which the
    /// layout reads first-hand), re-derived only when it changes.
    window: ReadSignal<std::ops::Range<usize>>,
    /// The rows' content revision (items or query changed).
    content: ReadSignal<u64>,
}

impl<I: Clone + Send + 'static> PaletteRows<I> {
    fn new(source: PaletteRowsSource<I>) -> Self {
        let window = {
            let (extents, scroll) = (Rc::clone(&source.extents), source.scroll.clone());
            openapp_signals::derived(move || {
                openapp_layout::rows::FixedRows::new(extents.row_pitch.get()).visible(
                    usize::MAX,
                    scroll.offset_signal().get().y,
                    scroll.viewport_size_signal().get().height,
                )
            })
        };
        let content = {
            let (items, query) = (source.items.clone(), source.query.clone());
            let revision = Cell::new(0u64);
            openapp_signals::derived(move || {
                let _ = items.get();
                let _ = query.get();
                revision.set(revision.get().wrapping_add(1));
                revision.get()
            })
        };
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            rows: openapp_widget::ItemRows::new(),
            source,
            window,
            content,
        }
    }

    /// The keyboard-navigable result count (`min(matches, max_results)`).
    fn shown(&self) -> usize {
        self.source
            .filtered
            .borrow()
            .len()
            .min(self.source.max_results)
    }
}

impl<I: Clone + Send + 'static> Renderable for PaletteRows<I> {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect<Committed>) {}
}

impl<I: Clone + Send + 'static> openapp_widget::Sizable for PaletteRows<I> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<I: Clone + Send + 'static> Widget for PaletteRows<I> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "PaletteRows"
    }

    /// The results list is a scroll viewport the runtime
    /// drives (`EdgePolicy::Chain`; its chain ends at the overlay root) and
    /// commits: the viewport is this host (the results region), the content
    /// the shown rows, declared HERE, with
    /// `.children()`.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.rows.bind(mount);
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.source.scroll,
                openapp_widget::ScrollAxes::Vertical,
                openapp_widget::EdgePolicy::Chain,
            )
            .scrollbar(
                openapp_widget::ScrollbarKind::Indicator,
                openapp_widget::ScrollbarMode::Always,
            )
            .children()
            .extent(|results: &Self, ctx, bounds| Size {
                width: bounds.size.width,
                height: results.shown() as f32 * result_row_pitch(ctx.theme),
            })
            // w7-15b (D3) — the selected row (keyboard arms or an app
            // driving `selected_index_signal`), revealed by the engine at
            // its commit when it changes.
            .follow(|results: &Self, ctx, bounds| {
                let index = results.source.selected.get()?;
                let pitch = result_row_pitch(ctx.theme);
                Some(Rect::<openapp_geo::space::Content>::new(
                    0.0,
                    index as f32 * pitch,
                    bounds.size.width,
                    pitch,
                ))
            }),
        );
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        self.rows.children(out);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.rows.forget(id);
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The custom rows' band (through the window gate), each placed on its
    /// result band, offset-free (the viewport translates and clips them).
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let Some(renderer) = self.source.renderer.clone() else {
            return Some(openapp_widget::StructuralPlacement::new(Vec::new()));
        };
        let pitch = result_row_pitch(cascade);
        self.source.extents.row_pitch.set(pitch);
        let shown: Vec<usize> = self
            .source
            .filtered
            .borrow()
            .iter()
            .take(self.source.max_results)
            .copied()
            .collect();
        let count = shown.len();
        let window = self.window.get();
        let band = openapp_widget::ItemRows::<usize>::band(
            window.start.min(count)..window.end.min(count),
            count,
        );
        let wanted: Vec<usize> = shown[band].to_vec();
        let scores: std::collections::HashMap<usize, MatchScore> = shown
            .iter()
            .copied()
            .zip(self.source.scores.borrow().iter().cloned())
            .collect();
        let positions: Rc<std::collections::HashMap<usize, usize>> = Rc::new(
            shown
                .iter()
                .enumerate()
                .map(|(position, &original)| (original, position))
                .collect(),
        );
        let state: openapp_widget::RowState<usize> = {
            let (selected, pointer, items, enabled, positions) = (
                self.source.selected.clone(),
                self.source.pointer.clone(),
                self.source.items.clone(),
                self.source.row_enabled.clone(),
                Rc::clone(&positions),
            );
            Rc::new(move |original: &usize| {
                let Some(&position) = positions.get(original) else {
                    return openapp_widget::ItemState::default();
                };
                let is_selected = selected.get() == Some(position);
                let (hovered, active) = pointer.pointer_signal().get().of(&position);
                openapp_widget::ItemState::default()
                    .with_selected(is_selected)
                    .with_hovered(hovered && !is_selected)
                    .with_active(active && !is_selected)
                    .with_disabled(enabled.as_ref().is_some_and(|enabled| {
                        items
                            .peek()
                            .get(*original)
                            .is_some_and(|item| !enabled(item))
                    }))
            })
        };
        let items = self.source.items.clone();
        let template: openapp_widget::RowTemplate<usize> = Rc::new(
            move |original: &usize, _state| match items.peek().get(*original) {
                Some(item) => renderer(item, &scores.get(original).cloned().unwrap_or_default()),
                None => Box::new(crate::spacer::spacer()) as Box<dyn Widget>,
            },
        );
        self.rows
            .want(wanted, Some(self.content.get()), &state, &template);
        Some(openapp_widget::StructuralPlacement::new(
            self.rows.placements(|original| {
                positions.get(original).map(|&position| {
                    openapp_geo::space::Rect::new(
                        0.0,
                        position as f32 * pitch,
                        own_solved_size.width,
                        pitch,
                    )
                })
            }),
        ))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget impls for CommandPalette<I> — delegates to inner Popup
// ─────────────────────────────────────────────────────────────────────────

impl<I: Clone + Send + 'static> Renderable for CommandPalette<I> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // `.get()`, NOT `.peek()` (an overlay damage fix):
        // paint must SUBSCRIBE the wrapper to the visibility flag so a
        // `visible.set(..)` marks it paint-dirty and the overlay
        // appears/disappears under ENGAGED partial repaint. The
        // original `.peek()` predates default-on partial repaint —
        // back then every frame repainted everything, so the missing
        // subscription was invisible; once partial repaint engaged,
        // an idle app's palette could NEVER paint (the flip marked
        // nothing dirty → empty damage → idle-skip). Same idiom as
        // bughunt-58 #11 (the Menu highlight `.get()`).
        if !self.visibility.get() {
            return;
        }
        // The wrapper's layout reports zero size so siblings aren't
        // displaced; the scrim needs the FULL viewport. Use the popup
        // content's last observed viewport (captured in
        // `PaletteBody::layout`).
        let viewport_size = self.body.last_viewport.get();
        let viewport_rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: viewport_size,
        };
        // Draw a translucent scrim across the full viewport so the
        // palette pops visually above the rest of the UI (mirrors
        // ModalDialog's scrim layer per P3.5.4) — the ONE scrim token
        // (card w3-04).
        let scrim = openapp_style::defaults::scrim(ctx.app_theme());
        ctx.painter.fill_rect(viewport_rect, &Paint::Solid(scrim));

        // The palette BODY is painted by the runtime's overlay pass while
        // it is mounted on the popup stack (the signal-driven mount, see
        // `PopupWhen`) — which is ALSO what routes typing / arrows /
        // Enter to it (the non-spatial key router visits only popup-stack
        // bodies). So when mounted, the wrapper paints ONLY the scrim and
        // lets the overlay pass draw the body on top.
        //
        // The unmounted inline paint fallback is retired: only the installed
        // popup owner has authority to replay its body in native placement.
    }
}

impl<I: Clone + Send + 'static> openapp_widget::Sizable for CommandPalette<I> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<I: Clone + Send + 'static> CommandPalette<I> {
    /// Disable the palette: the open panel takes no input and
    /// the runtime composites it once at the theme's `disabled_opacity`.
    /// Accepts a `bool` or a `Signal<bool>`.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.body = self.body.disabled(disabled);
        self
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<I: Clone + Send + 'static> openapp_widget::Accessible for CommandPalette<I> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// styleable-adoption family 4 — the palette's ONE style storage (held by
/// its body, so the mounted panel paints it): the base slot is the PANEL
/// (background, border, radius, shadow), `hover` the result row under the
/// pointer, `selected` the keyboard-selected row, `disabled` the one dim.
/// Focus is family 3's focus-within question (the search field holds it), so
/// the focus rung is rejected rather than a silent no-op; the press is the
/// stock layer only; padding and the outline are not the panel's.
impl<I: Clone + Send + 'static> Styleable for CommandPalette<I> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.body.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.body.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Outline | StyleTarget::Focus | StyleTarget::Active
        )
    }
}

impl<I: Clone + Send + 'static> Widget for CommandPalette<I> {
    /// **Overlay-shape slot.** The wrapper is a ZERO-size node so
    /// it never displaces the rest of the root row; the scrim + (stack-mounted)
    /// body render over the full viewport at paint time. Measuring it keeps
    /// the wrapper subscribed to the template body's visibility / query /
    /// items. The answer is a FLOOR — zero on the main axis, stretched on a
    /// stretching cross axis — so the door is the stretchable zero, not a
    /// rigid one.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.body.observe_inputs();
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }

    /// The receiving window's viewport and direction, observed after every
    /// layout that moves them: the scrim, the damage overflow and the
    /// window-centred popup anchor read them.
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, _bounds: Rect<Committed>) {
        let viewport = ctx.viewport.size;
        self.body.last_viewport.set(viewport);
        self.body.last_direction.set(ctx.direction);
        let center_x = palette_anchor_x(
            viewport.width,
            &self.body.length_context.cascade().spacing,
            ctx.direction,
        );
        let center_y = 80.0_f32.min(viewport.height * 0.25);
        self.anchor.set(PopupAnchor::AtPoint(Point::new(
            center_x,
            center_y.max(0.0),
        )));
    }

    // The palette's one storage lives on its body (the mounted panel paints
    // it); the declaring node hands the runtime the SAME storage.
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, forwarded from the
    // body that holds it (the same door as `style_properties`).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.body.disabled_source()
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.shortcut_registration.is_none() {
            if let (Some(shortcut), Some(window)) =
                (self.shortcut.borrow().clone(), arena.owning_window())
            {
                use std::sync::atomic::{AtomicUsize, Ordering};
                static NEXT: AtomicUsize = AtomicUsize::new(0);
                let id = format!(
                    "{SHORTCUT_PALETTE_ACTION_PREFIX}{}",
                    NEXT.fetch_add(1, Ordering::Relaxed)
                );
                let visible = self.visibility.clone();
                let query = self.body.query.clone();
                let selected = self.body.selected_index.clone();
                let (_, lifetime) = openapp_platform_services::commands::owned_action(
                    openapp_platform_services::ActionDef::new(
                        id,
                        openapp_signals::MaybeSignal::computed(|| {
                            tr!("command-palette-toggle-title").into_owned()
                        }),
                    )
                    .shortcut(shortcut)
                    .owner_window(window),
                    move || {
                        if visible.peek() {
                            visible.set(false);
                            query.set(String::new());
                            selected.set_if_changed(None);
                        } else {
                            visible.set(true);
                        }
                    },
                );
                self.shortcut_registration = Some(lifetime);
            }
        }
        if self.popup_host.is_none() {
            let factory = self.popup_factory();
            self.popup_host = Some(
                PopupWhen::from_popup(self.visibility.clone(), move || factory())
                    .anchor(self.anchor.clone()),
            );
        }
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.popup_host
            .as_ref()
            .expect("Palette host initialized before mount")
            .mount(mount);
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The palette's shortcut — a matching KeyDown TOGGLES the
        // palette, consulted even while the
        // palette is hidden (the body's own arms short-circuit on
        // `!visible`). Auto-repeat fires are ignored so a held chord
        // doesn't strobe the overlay.
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
        } = event
        {
            if !repeat {
                if let Some(sc) = self.shortcut.borrow().as_ref() {
                    if crate::button::shortcut_matches(sc, modifiers, key) {
                        if self.visibility.peek() {
                            // Close through the same reset the Escape
                            // arm performs.
                            self.visibility.set(false);
                            self.body.query.set(String::new());
                            self.body.selected_index.set_if_changed(None);
                        } else {
                            self.visibility.set(true);
                        }
                        return EventResult::Handled;
                    }
                }
            }
        }
        // Delegate to the popup's content (which itself short-circuits
        // when invisible).
        self.body.handle(ctx, event)
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "CommandPalette"
    }

    /// **Damage coverage for the zero-slot overlay.** The wrapper's layout reports `Size::default()`
    /// (overlay shape — it must not displace siblings) while its paint
    /// covers the FULL viewport (scrim + panel). `DamageSet::add` drops
    /// zero-area rects, so without this override a visibility flip
    /// marked the wrapper dirty but contributed NO damage — the overlay
    /// neither appeared nor (worse) got ERASED on close under engaged
    /// partial repaint. Inflating the committed zero-rect by the last
    /// observed viewport's max dimension makes the wrapper's damage
    /// contribution cover everything its paint can ink.
    fn paint_overflow(&self) -> Insets {
        let v = self.body.last_viewport.get();
        Insets::uniform(v.width.max(v.height))
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {
        // The wrapper is arena-leaf-shaped: the palette body is re-homed on
        // the wrapper itself and the
        // mountable `Popup` (whose drained content IS an arena child) is
        // built fresh per open and lives only on the popup stack.
    }

    /// **AccessKit accessibility-node override.** Returns `Some(_)` only when the palette is
    /// visible AND either a declared role /
    /// [`Self::accessibility_label`](openapp_widget::Accessible::accessibility_label) opted the palette in OR the search
    /// input carries a non-empty `placeholder` hint (name-from-content: a
    /// visible palette names itself from its placeholder with zero a11y
    /// calls). Path A: maps to
    /// `AxRole::Dialog` with `state.is_modal = true` (confines focus
    /// traversal to the modal subtree per the existing modal-flag plumbing
    /// in `crates/openapp-a11y/src/lib.rs`). The popup-body's listbox
    /// attaches as a descendant via the popup-stack walk per
    /// PaletteBody::accessibility().
    ///
    /// The announced name resolves in priority: the explicit
    /// [`Self::accessibility_label`](openapp_widget::Accessible::accessibility_label) override FIRST, else the palette's
    /// `placeholder` hint (empty-aware), else `None`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Visibility gate FIRST (unchanged — a closed overlay is
        // AT-invisible regardless of any name source).
        if !self.visibility.peek() {
            return None;
        }
        // NAME-FROM-CONTENT gate: publish when a role OR an explicit
        // name was set, OR the search input has a non-empty placeholder
        // hint; a placeholder-less palette with no a11y builder → None.
        let placeholder = self.body.placeholder.borrow().peek();
        if !self.ax.opted_in() && placeholder.is_empty() {
            return None;
        }
        let role = openapp_a11y::AxRole::Dialog;
        let state = openapp_widget::AxState::default().with_is_modal(true);
        let placeholder_name = if placeholder.is_empty() {
            None
        } else {
            Some(placeholder)
        };
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(placeholder_name)
                .with_state(state),
        )
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Free-function constructors
// ─────────────────────────────────────────────────────────────────────────

/// Construct a [`CommandPalette<I>`] bound to a visibility signal.
/// Equivalent to [`CommandPalette::new`] — chain [`CommandPalette::items`]
/// to bind the reactive item pool:
///
/// ```ignore
/// let visible = Signal::new(false);
/// let items = Signal::new(default_commands());
/// let palette = command_palette(visible).items(items);
/// let _sub = palette.activated().subscribe(|cmd| { /* dispatch */ });
/// ```
pub fn command_palette<I: Clone + Send + Display + 'static>(
    visible: impl Into<openapp_signals::SignalBinding<bool>>,
) -> CommandPalette<I> {
    let visible = visible.into();
    CommandPalette::new(visible)
}

/// The id prefix of the toggle actions [`shortcut_palette`] registers (one
/// per binding, `openapp.shortcut_palette.N`). They are the framework's own
/// chrome, not app commands: the action palette leaves them out.
pub(crate) const SHORTCUT_PALETTE_ACTION_PREFIX: &str = "openapp.shortcut_palette.";

/// Convenience — bind a [`CommandPalette`] to a global keyboard
/// shortcut. A `KeyDown` matching `shortcut` (accelerator-normalized;
/// auto-repeat ignored) TOGGLES the palette — open when hidden, close
/// (with query/selection reset) when showing. Returns the palette so the
/// binding chains like any other builder:
///
/// ```ignore
/// use openapp_platform::{Modifiers, Shortcut, Key};
///
/// let palette = shortcut_palette(
///     Shortcut::new(Modifiers::ACCELERATOR, Key::Character("p".into())),
///     command_palette(visible).items(items),
/// );
/// let _sub = palette.activated().subscribe(run);
/// ```
///
/// Registration occurs at mount, with the arena's receiving window. The
/// existing generation-checked action guard retires it when either the palette
/// or its scope ends. Unmounted palettes install nothing. The local handler
/// remains available for direct widget dispatch; live accelerator routing uses
/// the action registry and its shared enabled/precedence rules. The toggle is
/// no row of an [`action_palette`](crate::action_palette::action_palette).
pub fn shortcut_palette<I: Clone + Send + 'static>(
    shortcut: Shortcut,
    palette: CommandPalette<I>,
) -> CommandPalette<I> {
    *palette.shortcut.borrow_mut() = Some(shortcut);

    palette
}

// In-lib tests for CommandPalette are NOT shipped inline — they would
// each spawn on a separate libtest worker thread and trip the
// `openapp-signals` thread-affinity assert. The behavioral coverage
// lives in:
//
// - `crates/openapp-widgets/tests/misc_20/command_palette_widget_behavior.rs`
//   (routes through `common::on_main` per the canonical pattern at
//   `crates/openapp-widgets/tests/common/mod.rs:304`)
// - `crates/openapp-widgets/tests/misc_20/command_palette_s30_surface.rs`
//   (the closure-model surface: reactive items, matcher/item_renderer,
//   max_results=50, shortcut toggle, click-select, scroll)
// - `crates/openapp-widgets/tests/misc_20/command_palette_fuzzy_determinism_proptest.rs`
//   (PLAN §8.5 #24 determinism witness)
// - `tests/phase4_command_palette_e2e.rs` (PLAN §8.5 #57 V-22 + behavior)

#[cfg(test)]
mod direct_region_contract {
    use super::*;
    fn bounds(w: f32, h: f32) -> Rect<Committed> {
        Rect {
            origin: Point::new(17.0, 23.0),
            size: Size {
                width: w,
                height: h,
            },
        }
    }
    fn inside(parent: Rect<Committed>, child: Rect<Committed>) {
        assert!(child.origin.x >= parent.origin.x && child.origin.y >= parent.origin.y);
        assert!(child.size.width >= 0.0 && child.size.height >= 0.0);
        assert!(child.origin.x + child.size.width <= parent.origin.x + parent.size.width + 0.001);
        assert!(child.origin.y + child.size.height <= parent.origin.y + parent.size.height + 0.001);
    }

    #[test]
    fn direct_region_palette_default() {
        let b = bounds(300.0, 200.0);
        let stock = openapp_style::SpacingScale::baseline();
        let (s, r) = palette_regions(b, &stock);
        assert_eq!(s.origin.x, 29.0);
        assert_eq!(s.origin.y, 31.0);
        assert_eq!(s.size.height, search_row_height());
        assert_eq!(
            r.origin.y,
            s.origin.y + s.size.height + openapp_style::defaults::palette_section_gap(&stock)
        );
        inside(b, s);
        inside(b, r);
    }
    #[test]
    fn direct_region_palette_tiny() {
        for w in [0.0, 1.0, 15.0, 30.0] {
            for h in [0.0, 1.0, 15.0, 40.0] {
                let b = bounds(w, h);
                let (s, r) = palette_regions(b, &openapp_style::SpacingScale::baseline());
                inside(b, s);
                inside(b, r);
            }
        }
    }
}
