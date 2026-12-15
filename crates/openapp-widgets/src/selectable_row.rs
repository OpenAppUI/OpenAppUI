//! [`SelectableRow`] — a row widget that paints a translucent macOS-HIG
//! selection overlay over its bounds when its `selected: ReadSignal<bool>`
//! reads `true`.
//!
//! # macOS HIG framing
//!
//! Per Apple HIG "Sidebars" (and the Finder / Mail / Notes implementation
//! convention), a sidebar's SELECTED row uses a translucent overlay
//! rectangle — `secondaryLabel` grey at ~15% alpha — NOT a solid-fill
//! button-style accent and NOT a full border.
//!
//! # Why a dedicated widget
//!
//! `SelectableRow` is its own widget rather than a `selectable_row(...)`
//! method on `Sidebar`'s builder, because:
//!
//! 1. `Sidebar` has no per-row composition seam today (its `content` is
//!    a single child slot; the user composes rows via their own
//!    `column().child(...)` construction). Adding `selectable_row` to
//!    `Sidebar` would couple row semantics to the sidebar's builder
//!    surface and prevent the same primitive from composing inside
//!    other widgets.
//!
//! 2. A dedicated widget's composition cleanly mirrors Container — single child,
//!    arena-driven child placement, paint body that draws chrome then
//!    delegates content paint to the runtime's recursive walk.
//!
//! # Example
//!
//! A filter button that reads as selected while its filter is active:
//!
//! ```ignore
//! let all = button("All");
//! let _sub = all.clicked().subscribe(move |_| f_all.set(Filter::All));
//! selectable_row(
//!     all,
//!     filter_eq_all_signal, // derived(move || filter.get() == Filter::All)
//! )
//! ```
//!
//! # Foreign-type discipline
//!
//! Every `pub` signature uses `openapp-*` types only. The internal
//! `selected` field is `ReadSignal<bool>` (an `openapp-signals` type, which
//! is re-exported through `openapp-widget`) — the row only READS the
//! binding, so the builder takes `impl Into<ReadSignal<bool>>` and accepts a
//! plain `Signal` or a `derived(..)` output interchangeably. No foreign crate
//! types escape the surface.

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, MouseButton, UiEvent};
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, PseudoStates, StyleProps, StyleSlots,
    StyleTarget, Styleable,
};
use openapp_widget::{MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena};

use openapp_widget::ChildSlot;

// ─────────────────────────────────────────────────────────────────────────
// Selection overlay constant
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// SelectableRow
// ─────────────────────────────────────────────────────────────────────────

/// A row widget that paints a translucent macOS-HIG selection overlay
/// over its bounds when its `selected: ReadSignal<bool>` reads `true`.
///
/// Composition mirrors [`crate::Container`] — single child stored
/// inline at construction, migrated to the per-window
/// [`openapp_widget::WidgetArena`] on first
/// `Widget::register_children` call. The paint body paints the
/// translucent overlay FIRST (when selected) then returns; the
/// runtime's `paint_subtree` recursion walks into the child widget via
/// `Widget::children` AFTER the body returns, so the child's content
/// (typically a label / icon) paints OVER the overlay rectangle.
///
/// # Surface
///
/// - [`SelectableRow::new`] — construct with content widget.
/// - [`SelectableRow::selected`] — bind a reactive `bool` source (a plain
///   `Signal<bool>` or a `derived(..)` output; the parameter is
///   `impl Into<ReadSignal<bool>>`).
/// - [`selectable_row`] — free-function shorthand.
///
/// # Paint contract
///
/// 1. Read `selected.get()` (subscribes — re-paint fires on signal flip).
/// 2. If `selected == true`, fill `bounds` with the selected-row fill
///    (`openapp_style::defaults::selected_row`) via
///    `ctx.painter.fill_rect`.
/// 3. (Runtime walks into child AFTER this body returns; child paints
///    on top of the overlay at its arena-resolved bounds.)
///
/// # Widget interaction contract
///
/// `SelectableRow` itself does NOT consume click events — clicks bubble
/// through to its child (typically a Button whose `clicked()` subscriber
/// writes the selection signal). This composition pattern
/// keeps `SelectableRow` purely a chrome decorator; the click-handling
/// stays in the child widget's surface where users already wire it.
///
/// # Examples
///
/// (Runs in its own process: the example touches the signals runtime, whose thread-affinity pin is process-wide, and the merged doctest binary runs every example on its own thread.)
/// ```standalone_crate,no_run
/// use openapp_widgets::{selectable_row, button};
/// use openapp_signals::{derived, Signal, SignalScope};
///
/// let _scope = SignalScope::new();
/// let selected_filter = Signal::new(0_u8);
/// let s_all = selected_filter.clone();
/// // `derived(..)` yields a `ReadSignal<bool>`; `.selected` takes
/// // `impl Into<ReadSignal<bool>>`, so a plain `Signal<bool>` works too.
/// let all_selected = derived(move || s_all.get() == 0);
///
/// // Widget trees are built inside the app's build closure.
/// let _app = openapp_widget::WidgetApp::new_once(move || {
///     openapp_widget::WidgetApp::root(selectable_row(button("All")).selected(all_selected))
/// });
/// ```
pub struct SelectableRow {
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    content: ChildSlot,

    /// Registered [`WidgetId`] of [`Self::content`] after the first
    /// `register_children` call has migrated it into the arena.
    /// `None` pre-registration; `Some(id)` post-registration.

    /// Reactive selected flag. When `true`, the paint body fills the
    /// row's bounds with the selected-row fill. When `false`,
    /// no chrome is painted — the row is visually identical to a
    /// plain `Container` containing the same child.
    ///
    /// User code typically derives this from an enum-valued signal:
    ///
    /// ```ignore
    /// let filter: Signal<Filter> = Signal::new(Filter::All);
    /// let f_all = filter;
    /// let all_selected = derived(move || f_all.get() == Filter::All);
    /// ```
    ///
    /// Defaults to `Signal::new(false)` on construction so a row with
    /// no `.selected(...)` builder call paints no overlay.
    selected: ReadSignal<bool>,

    /// styleable-adoption family 4 — the row's ONE style storage, resolved
    /// over [`openapp_style::defaults::selectable_row_slots`].
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: MaybeSignal<bool>,
    /// This node's
    /// pseudo-state source, bound at mount. The row's full-bleed content owns
    /// the leaf `:hover` bit, so the row's own `hover` rung reads the runtime's
    /// `HOVER_WITHIN` (a flip marks nothing dirty; the paint read subscribes).
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// The row's activation, observed through
    /// [`Self::activated`]: Space / Enter while the row holds keyboard focus,
    /// or a primary click on the row that its content did not consume.
    /// Minted lazily (an unobserved row allocates nothing).
    activated: std::rc::Rc<crate::lazy_event::LazyEvent<()>>,
    /// Whether the row's CONTENT already holds a Tab stop
    /// (a Button, a field), decided ONCE at mount from the mounted subtree:
    /// then the content IS the row's keyboard target and the row is no
    /// second Tab stop (the Chip rule — operability decides).
    content_tab_stop: Signal<bool>,
}

impl SelectableRow {
    /// Construct a `SelectableRow` with the given content widget.
    /// Defaults `selected` to `Signal::new(false)` (no overlay).
    ///
    /// The content widget MUST be `'static` + `Widget` to satisfy the
    /// `Box<dyn Widget>` trait object stored inline. The widget's
    /// concrete type is erased at construction.
    ///
    /// **Dual-mode adoption (coexistence).** The
    /// content routes through [`openapp_widget::ChildSlot::new`]
    /// (the clean `Container::child` single-slot template): when an ambient
    /// build cx is live (a build session — the `WidgetApp` build closure or a
    /// reactive builder), the content is inserted
    /// through the `insert_dyn` funnel AT CONSTRUCTION and only its arena id
    /// is stored (`content_id`); otherwise (the value-box fallback) it is
    /// held inline as a boxed trait-object until this row is itself inserted
    /// into a [`WidgetArena`], at which point the retained
    /// [`Widget::register_children`] compat drain inserts it and stores the
    /// resulting [`WidgetId`] in `content_id`. Either way the content ends up
    /// a first-class arena node — reachable through the live `children()`
    /// walk — and the paint/layout dual-mode branches (`content` `Some`)
    /// fire ONLY for the pre-drain, never-mounted direct-paint fallback. The
    /// user-facing API surface + post-mount behavior are unchanged.
    pub fn new<C: Widget + 'static>(content: C) -> Self {
        let mut row = Self {
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            content: ChildSlot::default(),

            selected: Signal::new(false).read_only(),
            slots: StyleSlots::default(),
            is_disabled: MaybeSignal::value(false),
            node_states: openapp_widget::MountBound::new(),
            activated: std::rc::Rc::new(crate::lazy_event::LazyEvent::new()),
            content_tab_stop: Signal::new(false),
            // P3.7.7 — default `None` ⇒ Widget::accessibility() returns
            // None (opt-in shape mirroring Button + Divider + Sidebar).
        };
        row.content = ChildSlot::new(content);
        row
    }

    /// Bind a reactive `selected: Signal<bool>` to drive the overlay
    /// paint. When the signal reads `true`, the row paints the
    /// translucent overlay; when `false`, no overlay paints.
    ///
    /// The parameter is `impl Into<ReadSignal<bool>>`, so a plain
    /// `Signal<bool>` AND a `derived(move || ...)` output (a
    /// `ReadSignal<bool>`) are both accepted. The row only ever READS the
    /// binding, so it stores the read-only handle — it cannot write back
    /// through the caller's signal.
    pub fn selected(mut self, selected: impl Into<ReadSignal<bool>>) -> Self {
        self.selected = selected.into();
        self
    }

    /// Disable the row: the runtime dims it in one layer and its
    /// content takes no input. Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Observe the authoritative selection without granting mutation access.
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.selected.clone()
    }

    /// The row's activation: fires on Space / Enter while the row
    /// holds keyboard focus, and on a primary click on the row that its
    /// content did not consume. A row whose content is itself a Tab stop is
    /// reached — and pressed — through that content instead.
    ///
    /// ```ignore
    /// let row = selectable_row(text("Inbox")).selected(inbox_selected);
    /// let _sub = row.activated().subscribe(move |_| folder.set(Folder::Inbox));
    /// ```
    pub fn activated(&self) -> Event<()> {
        self.activated.get()
    }
}

/// Free-function shorthand — equivalent to [`SelectableRow::new`].
///
/// Matches the rest of the `openapp-widgets` convention
/// (`button(...)`, `container()`, `column()`, `row()`,
/// `sidebar(...)`, ...).
//
// sizing-ssot-33 (S3): SelectableRow constructs NO bare `column()`/`row()`
// internally (the `Row::new` the Class-3 grep matched is a false positive — it
// is the `SelectableRow::new(content)` builder-fn call above, not a layout
// Row), so the `-31` cross-default flip does not reach its internals. Its
// child fills the row through the full-bleed placement
// (`structural_placement` below), which is align-inert. Framedump
// confirm-no-change (taken when the fill was a `Percent(1.0)` seam):
// 06_selectable_row.png (session scratchpad/ssot33) — the selection overlay
// spans the full row width and the content renders unchanged. No edit.
pub fn selectable_row<C: Widget + 'static>(content: C) -> SelectableRow {
    SelectableRow::new(content)
}

impl Renderable for SelectableRow {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Step 1: subscribe to `selected.get()` so a downstream
        // `selected.set(true)` invalidates the paint and triggers
        // re-paint next frame. The widget-tracking pipeline (P3.6)
        // routes the subscription through the per-widget tracking
        // guard installed before `widget.paint(...)` runs.
        let is_selected = self.selected.get();

        // Step 2: resolve the row's one slot stack over its stock pack
        // (styleable-adoption family 4) and paint the resulting box: nothing
        // at rest (the child paints over whatever backdrop the parent
        // established), the quiet selected-row fill (card `w3-03`: a
        // SelectableRow is not focusable, so its selection is always the quiet
        // one) while `selected` reads true, the page wash while the pointer
        // is anywhere inside the row. The content keeps its own ink: it is a
        // runtime-painted child, and the quiet row's ink IS the page ink.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_hover_within()
            .with_active_within();
        let row = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &openapp_style::defaults::selectable_row_slots(ctx.app_theme()),
            AccessibilityPreferences::default(),
            // `hover` is hover-WITHIN (the content owns the leaf bit);
            // ACTIVE_WITHIN feeds the press rung. The focus rung is the row's
            // own keyboard focus; its ring paints OVER the content
            // (`paint_over_children`).
            PseudoStates::new()
                .with_hover(psr.hovered())
                .with_active(psr.active())
                .with_focus(psr.focused())
                .with_focus_visible(psr.focus_ring())
                .with_disabled(psr.disabled())
                .with_selected(is_selected),
        );
        // Round-to-pixel SNAP (ARCH §7.2 step 4; v0.1 polish): align the
        // row's edges to whole device pixels so the chrome's boundary reads
        // crisp on HiDPI / fractional-DPI surfaces instead of AA-blurred.
        // Rule A (`PaintCtx::snap_fill_rect`) snaps both axes' near edges to
        // device integers and single-rounds the device extents, reading the
        // live per-frame `ctx.scale_factor`. Passthrough at degenerate scale.
        let row_rect = crate::prepared_paint::place_committed(
            ctx,
            &self.geometry_bounds,
            self.geometry_bounds.is_bound(),
            bounds,
            ctx.snap_fill_rect(bounds),
        );
        openapp_widget::paint_resolved_surface(
            ctx,
            row_rect,
            row.corner_radius,
            &openapp_widget::ResolvedSurface::of(&row, ctx.app_theme()),
        );

        // Registered content paints over this chrome in the runtime traversal.
    }
}

impl openapp_widget::Sizable for SelectableRow {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// styleable-adoption family 4 — the row's one style storage styles the ROW'S
/// BOX: its fill, border and radius, the hover look (hover-WITHIN: the pointer
/// anywhere inside the row, through the runtime's hover-reporter door, since
/// the full-bleed content owns the leaf `:hover` bit), the selected look (the
/// `selected` slot is what `.selected(..)` turns on) and the disabled dim, over
/// [`openapp_style::defaults::selectable_row_slots`]. Rejected: `padding` (the
/// child is full-bleed, so nothing reads an inset), `shadow` (the row casts
/// none), `outline` / `focus` (a SelectableRow is not focusable) and `active`
/// (the content owns the press, and there is no press-within door).
impl Styleable for SelectableRow {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Active is supported through the runtime's ACTIVE_WITHIN
        // publication.
        // w3-19 (family 4): the row is a Tab stop (unless its content is
        // one), so its focus rung and ring are real now.
        !matches!(target, StyleTarget::Padding | StyleTarget::Shadow)
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for SelectableRow {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for SelectableRow {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node && self.is_focusable() {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                self.activated.fire(());
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states it paints with — for the runtime's layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::selectable_row_slots(theme),
            crate::pseudo_state_paint::selected_states(state, self.selected.get())
                .with_active(state.with_active_within().active())
                // hover-WITHIN (the content owns the leaf `:hover` bit).
                .with_hover(state.with_hover_within().hovered()),
        )
    }

    /// The row's resolved OUTLINE, painted OVER the
    /// content (a filled content would cover a ring painted under it), inside
    /// the row so a clipping list keeps it: THE keyboard focus ring while the
    /// row holds focus (its `focus` rung), a declared `.outline(..)` at rest,
    /// nothing otherwise.
    fn paint_over_children(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_hover_within()
            .with_active_within();
        let row = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &openapp_style::defaults::selectable_row_slots(ctx.app_theme()),
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(psr.hovered())
                .with_active(psr.active())
                .with_focus(psr.focused())
                .with_focus_visible(psr.focus_ring())
                .with_disabled(psr.disabled())
                .with_selected(self.selected.get()),
        );
        let ring = row.outline(ctx.app_theme());
        openapp_widget::paint_outline_ring(ctx, rect, row.corner_radius, ring.inside());
    }

    /// Bind this node's pseudo-state source (the paint reads
    /// the runtime's `HOVER_WITHIN` through it).
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
        // w3-19 — declared once at mount: does the content already hold a
        // Tab stop? Then the row is no second one.
        self.content_tab_stop
            .set_if_changed(subtree_has_tab_stop(mount.arena(), self.content.id()));
    }

    /// A list item is a Tab stop, unless its content
    /// already is one (then the content is the row's keyboard target).
    fn is_focusable(&self) -> bool {
        !self.content_tab_stop.peek()
    }

    /// Space / Enter on the focused row drive the runtime's pressed arm and
    /// reach the KeyDown arm (the `Button` contract) — only while the row is
    /// the Tab stop.
    fn activates_on_space_enter(&self) -> bool {
        self.is_focusable()
    }

    fn handle(
        &self,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            // A descendant's handled release never reaches this arm. Pointer
            // activation no longer uses the keyboard Tab-stop proxy.
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if ctx.press_released_outside() {
                    return EventResult::Handled;
                }
                self.activated.fire(());
                EventResult::Handled
            }
            UiEvent::KeyDown {
                key: Key::Space | Key::Enter,
                repeat: false,
                ..
            } if self.is_focusable() => {
                self.activated.fire(());
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "SelectableRow"
    }

    /// The row's one child is FULL-BLEED: it covers the row's box at local
    /// `(0,0)`. That makes it a structural container — the child is solved
    /// IN-FLOW at its intrinsic size, then [`Self::structural_placement`]
    /// re-stamps it over the row's solved box.
    ///
    /// It is not a `FillContainer {
    /// full_bleed_child: true }`: the reconciler would size that child
    /// `Percent(1.0)` of the row, so a row in a HUGGING parent would have nothing to
    /// size itself from and stacked rows would solve to a sliver each. As a
    /// structural container it declares its [`Self::content_floor`] and the
    /// runtime floors it by its child.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// Its one child is a layer over the row's whole box.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.content.id()))
    }

    /// The full-bleed placement: the one child over the row's solved box.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let id = self.content.id()?;
        // SELF-PIN (the Stack shape): once the child is re-stamped
        // `Absolute` the row has no in-flow child left, so an unpinned
        // re-solve would collapse it.
        Some(
            openapp_widget::StructuralPlacement::new(vec![
                openapp_widget::StructuralChildPlacement::new(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                            0.0, 0.0,
                        ),
                        size: own_solved_size,
                    },
                ),
            ])
            .with_own_size(own_solved_size),
        )
    }

    /// Expose the registered content widget's id so the runtime's
    /// `paint_subtree` walk reaches the child via the canonical arena
    /// traversal. Mirrors `Container::children`.
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.content.id() {
            out.push(id);
        }
    }

    /// Migrate the inline `content` field into the per-window arena.
    /// Mirrors `Container::register_children` verbatim — see the
    /// canonical rationale on `crates/openapp-widgets/src/container.rs`.
    ///
    /// The RETAINED compat drain of the
    /// coexistence dual-mode: a content adopted cx-live at construction is
    /// already resident (`content_id` `Some`, `content` `None`) and this
    /// drain visits nothing (the idempotent guard returns early); a
    /// value-boxed content (constructed outside a session) is drained here
    /// at the row's own `insert_dyn`, so its arena id exists at ZERO harness
    /// ticks.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.content.realize(arena);
    }

    /// **Register/forget lockstep** (the
    /// `Container::forget_child` template): clear the single owned content
    /// id when the arena drops its slot, so a post-remove `children()`
    /// readback no longer emits the stale id. Guarded on identity (a
    /// SelectableRow owns at most one content child) — forgetting an
    /// unrelated id is a no-op.
    fn forget_child(&mut self, id: WidgetId) {
        self.content.forget(id);
    }

    // P4.15.14-a — `SelectableRow::__lay_out_children` (the SA32 full-bleed
    // content placement hook the deleted old driver called — it returned the
    // inner content widget's bounds rect per-frame for the runtime's
    // `WidgetBounds` map, single-child placement at local (0,0) sized to the
    // parent, mirroring `Container::__lay_out_children`) is RETIRED. Under the
    // connected tree `structural_placement` places the content child over the
    // row's solved box.

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when a role or name was
    /// declared (`Accessible`) to opt the row into AT publishing. The `state.selected`
    /// bit is sourced from `self.selected.peek()` (non-subscribing per
    /// the canonical pattern — Button uses `.get()` because `MaybeSignal`
    /// abstracts the seam; SelectableRow holds a `ReadSignal<bool>` so
    /// the `.peek()` call is the direct non-subscribing read). The
    /// repaint + republish edge fires through the `paint` body's
    /// existing `.get()` subscription; the accessibility republish
    /// piggybacks on the paint-dirty bit via the framework's
    /// `accessibility_dirty` propagation.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card J — rows PUBLISH BY DEFAULT (a list row
        // is real content). Name: explicit `.accessibility_label` wins at
        // the consumer; otherwise the content-derived `labelled_by`
        // relation (see `accessibility_labelled_by`) names the row from
        // its content node — `selectable_row(text("Inbox"))` announces
        // "Inbox" with zero a11y calls. A row whose DIRECT content
        // publishes no named node stays unnamed (a11y_audit flags it —
        // composite contents still take an explicit label in v1).
        let role = openapp_a11y::AxRole::ListItem;
        let state = openapp_widget::AxState::default().with_selected(self.selected.peek());
        Some(openapp_widget::AccessibilityNode::new(role).with_state(state))
    }

    /// The row declares its DEFAULT label edge: its content
    /// child names it (child-derived naming: a `Text` content names the row
    /// for free). The arena stores it at insert, and an explicit association
    /// written later (`labeled(..)`) replaces it. The explicit
    /// `.accessibility_label` string still always wins at the consumer.
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone().with_labelled_by(self.content.id())
    }
}

/// Whether any node of the subtree rooted at `root` is a Tab stop.
fn subtree_has_tab_stop(arena: &WidgetArena, root: Option<WidgetId>) -> bool {
    let mut stack: Vec<WidgetId> = root.into_iter().collect();
    while let Some(id) = stack.pop() {
        // A HIDDEN subtree (an inactive tab body) holds no reachable stop.
        if arena.visibility(id) != openapp_widget::Visibility::Shown {
            continue;
        }
        let Some(widget) = arena.get(id) else {
            continue;
        };
        if widget.is_focusable() {
            return true;
        }
        arena.structural_children(id, &mut stack);
    }
    false
}
