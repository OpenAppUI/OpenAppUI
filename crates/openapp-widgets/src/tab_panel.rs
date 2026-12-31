//! [`TabPanel`] — a tab container: a bar of tab labels and one visible body,
//! driven by a caller-owned selection signal.
//!
//! A `TabPanel<T>` hosts N content bodies behind a row or column of clickable
//! tab labels (the **tab bar**). Exactly ONE body — the one whose tab value
//! equals the selected value — is visible at a time.
//!
//! # Selection model — a caller-owned `Signal<T>`
//!
//! The selected tab value lives in a caller-owned [`openapp_signals::Signal<T>`]
//! passed to [`TabPanel::new`], as with `RadioGroup` and `SegmentedControl`:
//! the widget reads it in its own [`Widget::children`] / [`Renderable::paint`]
//! and writes it in [`Widget::handle`] when the user picks a tab (re-selecting
//! the current tab writes nothing).
//!
//! # Bodies stay built
//!
//! Tab bodies are stored inline at build time in an
//! [`openapp_widget::ChildList`] and all move into the window's arena when the
//! panel mounts. [`TabPanel::children`] reports EVERY body: the docked ones
//! (active, inactive and closed) in declaration order, then the torn-off ones
//! last, in the order they were torn off, so a floating body paints and
//! hit-tests above the docked content. [`Widget::structural_placement`] places
//! the active body in the content box, places each torn-off body in its float,
//! and hides the other docked bodies. Inactive bodies therefore keep their
//! state, and re-selecting a tab shows it again without rebuilding it.
//!
//! # Layout
//!
//! `TabPanel` is a structural-placement container: the bar takes a band at
//! the edge [`TabPosition`] names (`Top` / `Bottom` reserve a header band;
//! `Leading` / `Trailing` reserve a side rail at the window's start or end
//! edge) and the active body fills the rest.
//!
//! # Closing tabs (`closable`, `closed()`)
//!
//! `.closable(true)` paints a close affordance on each header; activating it
//! fires the [`closed()`](TabPanel::closed) [`Event<T>`] with the closed value
//! and removes that tab's header and body from view. An app that owns its tab
//! set removes the tab from its model in response.
//!
//! # Accessibility
//!
//! The panel publishes a `TabList` container (no name, never selected); each
//! tab is a `Tab` item carrying its own selected state, with roving keyboard
//! navigation across the tabs.
//!
//! # Tear-off — `.detachable(true)`
//!
//! Press a tab header, drag past the drag threshold, and release over the
//! panel's content region (anywhere outside the bar) to tear the tab out of
//! the strip into an in-window floating panel. The panel is both the drag
//! source and the drop target and accepts only its own tabs, so a tab cannot
//! land on another `TabPanel` of the same `T`. The torn tab's header leaves the
//! strip, its body moves to a cascaded floating rect, and when the torn tab
//! was selected the selection moves to the first remaining tab so the content
//! pane never goes blank. [`TabPanel::detached`] reports each tear-off; an app
//! re-attaches a tab by rebuilding its tab model.
//!
//! The float is an overlay inside the window, at a fixed cascaded position;
//! tearing a tab into its own OS window, cursor-anchored placement,
//! re-attaching by drag and reordering headers by drag are not supported.

#![allow(clippy::type_complexity)]

use openapp_signals::SignalBinding;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_geo::space::{Committed, Local, Point, Rect, Visual};
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::{Key, MouseButton};
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::ReadSignal;
use openapp_signals::{Event, Signal};
use openapp_style::{
    AccessibilityPreferences, PseudoStates, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_widget::{
    AccessibilityNode, AxRole, EventCtx, EventResult, PaintCtx, Renderable, UiEvent, Widget,
    WidgetArena,
};

use openapp_widget::ChildList;

/// Visual constants (macOS HIG conventions).
const BAR_THICKNESS: f32 = 32.0;
// Card `padding-defaults`: a tab header's horizontal padding (retired
// `TAB_H_PADDING`, 16) and the label↔close gap (retired `CLOSE_AFFORDANCE_GAP`,
// 6 = `half(lg)`) are `defaults::tab_padding_x` / `tab_close_gap` over the
// ramp of the resolved typography cascade (the supplied resolved cascade).
const CLOSE_GLYPH_SIZE: f32 = 12.0;
/// The close glyph: the one place to swap it.
const CLOSE_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::CloseX;

// ─────────────────────────────────────────────────────────────────────────
// TabPosition
// ─────────────────────────────────────────────────────────────────────────

/// Where the TabBar (the row/column of tab labels) renders relative to the
/// content area. `Top`/`Bottom` reserve a header band of
/// the bar thickness; `Leading`/`Trailing` reserve a side rail of the bar
/// thickness at the window's start / end edge.
///
/// `#[non_exhaustive]` per the workspace's enum-stability convention.
/// `Default` is a hand-written `impl` (not `#[derive(Default)]` + `#[default]`)
/// so no `#[default]` attribute is glued to a variant token — the
/// source-presence guard canon-strips whitespace and splits the enum body on
/// `{`/`,`/`}`, and an attribute-prefixed `Top` would not match the bare `Top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TabPosition {
    /// Bar across the top edge — the macOS default. Reserves a header band.
    Top,
    /// Bar across the bottom edge. Reserves a footer band.
    Bottom,
    /// Bar down the LEADING edge — the left in a left-to-right window, the
    /// right in a right-to-left one. Reserves a side rail.
    Leading,
    /// Bar down the TRAILING edge. Reserves a side rail.
    Trailing,
}

/// The physical edge a tab bar stands on once its logical [`TabPosition`]
/// is resolved against the window's direction.
/// The bar geometry and the tear-zone test read this, never the position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarEdge {
    Top,
    Bottom,
    Left,
    Right,
}

impl BarEdge {
    fn of(position: TabPosition, direction: openapp_geo::LayoutDirection) -> Self {
        let start_left = crate::mirror::start_is_left(direction);
        match position {
            TabPosition::Top => Self::Top,
            TabPosition::Bottom => Self::Bottom,
            TabPosition::Leading if start_left => Self::Left,
            TabPosition::Leading => Self::Right,
            TabPosition::Trailing if start_left => Self::Right,
            TabPosition::Trailing => Self::Left,
        }
    }

    fn rect_edge(self) -> openapp_geo::RectEdge {
        match self {
            Self::Top => openapp_geo::RectEdge::Top,
            Self::Bottom => openapp_geo::RectEdge::Bottom,
            Self::Left => openapp_geo::RectEdge::Left,
            Self::Right => openapp_geo::RectEdge::Right,
        }
    }
}

impl Default for TabPosition {
    /// macOS default — bar across the top edge.
    fn default() -> Self {
        TabPosition::Top
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tear-off payload surface (WIDGETS.md §A.1.7 — `.detachable(true)`)
// ─────────────────────────────────────────────────────────────────────────

/// Fraction of the panel frame a torn-out tab's floating body occupies on
/// each axis. Deterministic (not cursor-anchored, like the dock's float
/// rect), and materially SMALLER than the content box so a
/// torn tab's resolved arena rect provably MOVES off its docked placement
/// (the tear witness observable).
const TEAR_FLOAT_FRACTION: f32 = 0.5;
/// Fractional inset of the first float rect from the panel's top-left.
const TEAR_FLOAT_INSET_FRACTION: f32 = 0.18;
/// Cascade step between successive floats (logical px), so multiple torn
/// tabs never stack pixel-identically. Wraps every 8 slots to stay
/// in-frame under deep detach chains.
const TEAR_FLOAT_CASCADE_STEP: f32 = 24.0;

/// Monotonic mint for [`TabTearToken`]. Atomic (not a thread-local) so
/// tokens stay unique across the test harness's worker threads; relaxed
/// ordering suffices — uniqueness needs only the atomic RMW, not an
/// ordering edge.
static NEXT_TAB_TEAR_TOKEN: AtomicU64 = AtomicU64::new(1);

/// Stable identity of one `TabPanel` instance on the tear-off drag channel.
///
/// Minted per-panel at construction ([`TabPanel::new`]). Carried inside
/// [`TabTearPayload`] so a tear drop is accepted ONLY by the panel the drag
/// originated from: two detachable `TabPanel<T>`s of the SAME `T` in one
/// window share a payload `TypeId`, and without this token a tab dragged
/// from panel A and released over panel B would detach a value B never
/// owned (or worse, a value B ALSO owns). Cross-panel tab TRANSFER is
/// deliberately OUT OF SCOPE for this channel; the token scopes the typed
/// channel per-panel by design.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabTearToken(u64);

impl TabTearToken {
    /// Mint the next unique token (construction-time only).
    fn mint() -> Self {
        Self(NEXT_TAB_TEAR_TOKEN.fetch_add(1, Ordering::Relaxed))
    }
}

/// The typed drag payload a detachable [`TabPanel<T>`]'s tab-header drag
/// carries (the [`openapp_widget::DragSourceDecl`] of `TabPanel<T>`).
///
/// A DEDICATED payload type (not a bare `T`) so the tear-off channel does
/// not collide with any app-level `DropTarget<T>` of the same value type —
/// the `TypeId`-keyed pair-match (`drag.rs`) sees
/// `TabTearPayload<T>`, which only tab-tear-aware targets register for.
#[derive(Clone)]
#[non_exhaustive]
pub struct TabTearPayload<T> {
    /// The originating panel's identity token — [`openapp_widget::DropDecl`]
    /// admits only payloads whose token matches the receiving panel's own
    /// (see [`TabTearToken`]).
    pub panel: TabTearToken,
    /// The dragged tab's value. `None` when the press that armed the drag
    /// did not land on a live tab header (the payload-snapshot closure has
    /// no "refuse to snapshot" channel — `WidgetArena::register_drag_source`
    /// closures are infallible — so a header-miss is encoded as a `None`
    /// payload that every tear `can_accept` rejects).
    pub value: Option<T>,
}

/// Shared tear-off state cell — one per panel, `Rc`-shared between the
/// widget (which writes it from `handle`/`paint`) and the `'static`
/// arena-registered drag/drop closures (which read it at drag time). The
/// documented `` "state convention" (`drag.rs:106-113`) realized
/// as a shared cell because the registered closures cannot borrow the
/// widget.
struct TearState<T> {
    /// Tab values in DECLARATION order — parallel to `TabPanel::tabs`.
    /// Pushed by [`TabPanel::tab`]; read by the detach body to resolve the
    /// selection auto-move target.
    values: RefCell<Vec<T>>,
    /// The value whose live header the current press landed on (armed in
    /// `handle`'s `MouseDown` arm, cleared on `MouseUp`) — what the
    /// registered payload-snapshot closure reads at threshold-cross time.
    armed: RefCell<Option<T>>,
    /// Set when the armed press CROSSED the drag threshold and the runtime
    /// snapshotted a tear payload (the `DragSource` payload closure ran). A
    /// release that TERMINATES a tear drag is a drop (accepted or refused),
    /// never a click: the `MouseUp` arm consumes this flag and must not
    /// click-select whatever header the pointer happens to land on. Cleared
    /// on every fresh press.
    promoted: Cell<bool>,
    geometry: Rc<openapp_widget::PreparedGeometry<TabGeometry>>,
    /// Panel frame size from the most recent paint — the bar-band geometry
    /// the tear-zone test (`in_bar_band`) evaluates drop positions against.
    frame: openapp_widget::GeometryBounds,
}

impl<T> TearState<T> {
    fn bar_thickness(&self, position: TabPosition) -> f32 {
        let bar = self
            .geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .bar;
        match position {
            TabPosition::Top | TabPosition::Bottom => bar.size.height,
            TabPosition::Leading | TabPosition::Trailing => bar.size.width,
        }
    }

    fn new(geometry: Rc<openapp_widget::PreparedGeometry<TabGeometry>>) -> Self {
        Self {
            values: RefCell::new(Vec::new()),
            armed: RefCell::new(None),
            promoted: Cell::new(false),
            geometry,
            frame: Default::default(),
        }
    }
}

/// The deterministic in-window float rect (panel-LOCAL) for the `order`-th
/// torn-out tab. Inset from the panel's top-left by
/// [`TEAR_FLOAT_INSET_FRACTION`] and cascaded by
/// [`TEAR_FLOAT_CASCADE_STEP`] per detach-order slot (wrapping every 8),
/// clamped so the float stays inside the frame. The float is not anchored to
/// the cursor, as with the dock's floats.
fn tear_float_rect<S>(frame: Rect<S>, order: usize) -> Rect<S> {
    let step = TEAR_FLOAT_CASCADE_STEP * ((order % 8) as f32);
    let w = (frame.size.width * TEAR_FLOAT_FRACTION).max(0.0);
    let h = (frame.size.height * TEAR_FLOAT_FRACTION).max(0.0);
    let x =
        (frame.size.width * TEAR_FLOAT_INSET_FRACTION + step).min((frame.size.width - w).max(0.0));
    let y = (frame.size.height * TEAR_FLOAT_INSET_FRACTION + step)
        .min((frame.size.height - h).max(0.0));
    Rect {
        origin: Point::new(frame.origin.x + x, frame.origin.y + y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Whether a panel-LOCAL position falls inside the reserved bar band on
/// `edge` in a panel of `frame` size. The tear zone is the COMPLEMENT:
/// a tab released back onto the bar is a no-tear no-op (`can_accept`
/// rejects it and the drop walk carries the payload past this panel).
fn in_bar_band(edge: BarEdge, frame: Size, pos: Point<Local>, thickness: f32) -> bool {
    match edge {
        BarEdge::Top => pos.y < thickness.min(frame.height),
        BarEdge::Bottom => pos.y >= (frame.height - thickness).max(0.0),
        BarEdge::Left => pos.x < thickness.min(frame.width),
        BarEdge::Right => pos.x >= (frame.width - thickness).max(0.0),
    }
}

/// **The tear mutation (band-aid-immune core).** Shared verbatim by the
/// [`openapp_widget::DropDecl`] trait body and the arena-registered drop
/// closures ([`Widget::mount`]) — the dock discipline where
/// the trait impl and the registered handler perform the SAME
/// `&self`-compatible signal mutation (`dock/mod.rs:761`).
///
/// Steps (each a `&self` signal write, as every drop handler must be):
/// 1. Reject a value that names no tab, or is already closed/detached
///    (idempotent — a duplicate drop is a no-op).
/// 2. Push the value into `detached` (its header leaves the strip; its
///    body re-homes to the float rect on the next re-solve — both read
///    `detached` reactively).
/// 3. If the torn tab WAS selected, auto-move the selection to the first
///    live (non-closed, non-detached) tab so the content pane does not
///    silently blank; when NO live tab remains the bound value is left
///    alone and the pane shows the documented blank all-off-bar state.
/// 4. Fire the `detached()` one-shot, then disarm the press cell.
fn perform_detach<T: Clone + Eq + Send + 'static>(
    value: &T,
    tear: &TearState<T>,
    detached: Signal<Vec<T>>,
    closed: Signal<Vec<T>>,
    selected: SignalBinding<T>,
    detached_event: &crate::lazy_event::LazyEvent<T>,
) {
    if !tear.values.borrow().contains(value) {
        return;
    }
    if closed.peek().contains(value) || detached.peek().contains(value) {
        return;
    }
    detached.update(|d| d.push(value.clone()));
    if selected.peek() == *value {
        // First live tab AFTER the push above (the fresh `detached.peek()`
        // already excludes the torn value, so no explicit `!= value` arm).
        let closed_now = closed.peek();
        let detached_now = detached.peek();
        let next = tear
            .values
            .borrow()
            .iter()
            .find(|v| !closed_now.contains(v) && !detached_now.contains(v))
            .cloned();
        if let Some(next) = next {
            selected.set_if_changed(next);
        }
    }
    detached_event.fire(value.clone());
    tear.armed.borrow_mut().take();
}

// ─────────────────────────────────────────────────────────────────────────
// TabPanel
// ─────────────────────────────────────────────────────────────────────────

/// Selection-driven tab container. Caller binds a `Signal<T>` holding the
/// currently-selected tab's value; the widget shows ONLY the matching body.
///
/// Construct via [`tab_panel`] / [`TabPanel::new`], append tabs via
/// [`TabPanel::tab`], and chain [`TabPanel::position`] / [`TabPanel::closable`]
/// (observe the bound `selected` Signal with an `effect`; it is the change
/// channel).
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{container, tab_panel};
/// use openapp_signals::Signal;
///
/// let selected = Signal::new(0_usize);
/// let _tabs = tab_panel(selected)
///     .tab(0, "General", container())
///     .tab(1, "Advanced", container());
/// ```
pub struct TabPanel<T: Clone + Eq + Send + 'static> {
    sizing: openapp_widget::LayoutStyle,
    /// Caller-owned selection. The widget READS it in `children()`/`paint` via
    /// `peek()`/`get()` and WRITES it in `handle` via `set()` (the
    /// RadioGroup/SegmentedControl idiom — NOT the prod-dead reactive swap).
    selected: SignalBinding<T>,
    /// The `(value, label)` pairs in declaration order — parallel to
    /// [`Self::bodies`]. Drives the bar paint + the active-id lookup.
    /// `(value, label)`; the label is reactive, read where measured
    /// and painted.
    tabs: Vec<(T, openapp_widget::MaybeSignal<String>)>,
    header_keys: Vec<usize>,
    next_header_key: usize,
    /// Child ownership and mounted references in declaration order.
    bodies: ChildList,
    /// Post-registration arena ids in DECLARATION ORDER (parallel to
    /// [`Self::tabs`]). Empty until `register_children` runs. Both
    /// [`Widget::children`] (content switch) and
    /// [`Widget::structural_placement`] (active-body placement) read this.
    /// Bar placement. Default [`TabPosition::Top`].
    position: TabPosition,
    /// styleable-adoption family 4 — the tab bar's ONE style storage, resolved
    /// over [`openapp_style::defaults::tab_panel_slots`] per surface through
    /// [`openapp_widget::ItemSurfaces`]: the bar, the tab under the pointer,
    /// the active tab.
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// The header under the live pointer (index parallel to [`Self::tabs`]),
    /// written by the `MouseMove` arm — which ONE tab a pointer rung paints.
    items: openapp_widget::ItemPointerState<usize>,
    /// The held press began beside the tabs, so its release selects none.
    pressed_beside: Cell<bool>,
    /// Whether the per-tab close ("×") affordance is shown + active.
    closable: bool,
    /// The tab labels' LABEL part (ink + type size).
    tab_label_style: openapp_widget::LabelStyle,
    /// **ONE-SHOT: a tab's close affordance was clicked** — the
    /// lazily-minted [`Self::closed`] slot, fired with the
    /// closed tab's value.
    closed_event: crate::lazy_event::LazyEvent<T>,
    /// The close button (if any) under the press in progress; `None` when no
    /// press is.
    pressed_close: Cell<Option<Option<usize>>>,
    /// Per-tab header rects from the most recent paint (indexed parallel to
    /// [`Self::tabs`]). Written by `paint`, read by `handle` for hit-test —
    /// the RadioGroup `option_rects` / SegmentedControl `segment_rects` pattern.
    /// Per-tab close-affordance rects from the most recent paint (indexed
    /// parallel to [`Self::tabs`]; degenerate when `!closable`). Read by
    /// `handle` to route a `MouseUp` on the "×" to the `closed()` one-shot.
    /// Values dropped via the close affordance. A dropped value's header leaves
    /// the strip and its body is placed hidden; the body stays mounted until
    /// the panel unmounts (an app that owns its tab set rebuilds without it).
    closed: Signal<Vec<T>>,
    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_geometry: Rc<openapp_widget::PreparedGeometry<TabGeometry>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// Whether the tear-off mode is enabled. `false`
    /// (default) registers NO drag source / drop target — the panel is
    /// byte-identical to the pre-tear-off widget.
    detachable: bool,
    /// **ONE-SHOT: a tab was torn out** — the [`Self::detached`] slot, fired
    /// with the torn tab's value AFTER the detach mutation lands (the
    /// `closed()` convention). `Rc` because the arena-registered drop closure
    /// shares it with the widget (the closure is `'static` and cannot borrow
    /// `self`).
    detached_event: Rc<crate::lazy_event::LazyEvent<T>>,
    /// Values torn out via the tear gesture, in DETACH order (the float
    /// cascade order). A detached value's header leaves the strip (the
    /// `closed` off-bar discipline) while its BODY re-homes to the
    /// `tear_float_rect` float placement — unlike `closed`, the body
    /// stays walked/painted. Internal (mirrors [`Self::closed`]); the
    /// caller observes detaches via [`Self::detached`].
    detached: Signal<Vec<T>>,
    /// Tear-off state shared with the `'static` arena-registered drag/drop
    /// closures (see `TearState`).
    tear: Rc<TearState<T>>,
    /// This panel's identity on the tear-off drag channel (see
    /// [`TabTearToken`]).
    tear_token: TabTearToken,
}
#[derive(Clone, PartialEq)]
struct TabGeometry {
    bar: Rect<Local>,
    headers: Rc<Vec<Rect<Visual>>>,
    closes: Rc<Vec<Rect<Visual>>>,
    // The identical resolved inputs that sized these regions also shape paint.
    // Equality includes typography even when a style change leaves boxes equal.
    typography: Rc<openapp_style::ComputedStyle>,
    label_font: f32,
}
fn tab_row_thickness(theme: &openapp_style::ComputedStyle, font: f32) -> f32 {
    BAR_THICKNESS.max(crate::typography::label_size(theme, "Ag", font).height + 18.0)
}
fn tab_header_extent(
    theme: &openapp_style::ComputedStyle,
    font: f32,
    closable: bool,
    label: &str,
) -> f32 {
    let close = if closable {
        openapp_style::defaults::tab_close_gap(&theme.spacing) + CLOSE_GLYPH_SIZE
    } else {
        0.0
    };
    crate::typography::label_size(theme, label, font).width
        + openapp_style::defaults::tab_padding_x(&theme.spacing) * 2.0
        + close
}
fn tab_bar_thickness<T>(
    theme: &openapp_style::ComputedStyle,
    font: f32,
    position: TabPosition,
    closable: bool,
    tabs: &[(T, openapp_widget::MaybeSignal<String>)],
) -> f32 {
    let row = tab_row_thickness(theme, font);
    if matches!(position, TabPosition::Top | TabPosition::Bottom) {
        row
    } else {
        tabs.iter()
            .map(|(_, label)| tab_header_extent(theme, font, closable, &label.get()))
            .fold(row, f32::max)
    }
}
// Borrow the current model inputs for this evaluation; no new cached state.
struct TabGeometryInputs<'a, T> {
    font: f32,
    position: TabPosition,
    closable: bool,
    // w5-159: the labels are reactive; the geometry reads them (`get`).
    tabs: &'a [(T, openapp_widget::MaybeSignal<String>)],
    closed: &'a [T],
    detached: &'a [T],
}
fn tab_geometry<T: Eq>(
    bounds: Rect<Committed>,
    direction: openapp_geo::LayoutDirection,
    theme: &openapp_style::ComputedStyle,
    inputs: TabGeometryInputs<'_, T>,
) -> TabGeometry {
    let TabGeometryInputs {
        font,
        position,
        closable,
        tabs,
        closed,
        detached,
    } = inputs;
    let bounds = Rect {
        origin: Point::ZERO,
        size: bounds.size,
    };
    let edge = BarEdge::of(position, direction).rect_edge();
    let bar_rect = bounds
        .split_edge(
            edge,
            tab_bar_thickness(theme, font, position, closable, tabs),
            0.0,
        )
        .0;

    let horizontal = matches!(position, TabPosition::Top | TabPosition::Bottom);
    let mut cursor = if horizontal {
        bar_rect.origin.x
    } else {
        bar_rect.origin.y
    };
    let mut headers = Vec::with_capacity(tabs.len());
    let mut closes = Vec::with_capacity(tabs.len());
    for (value, label) in tabs {
        if closed.contains(value) || detached.contains(value) {
            headers.push(Rect::default());
            closes.push(Rect::default());
            continue;
        }
        let header = if horizontal {
            Rect::new(
                cursor,
                bar_rect.origin.y,
                tab_header_extent(theme, font, closable, &label.get()),
                bar_rect.size.height,
            )
        } else {
            Rect::new(
                bar_rect.origin.x,
                cursor,
                bar_rect.size.width,
                tab_row_thickness(theme, font),
            )
        };
        let close = if closable {
            Rect::new(
                header.origin.x + header.size.width
                    - openapp_style::defaults::tab_padding_x(&theme.spacing)
                    - CLOSE_GLYPH_SIZE,
                header.origin.y + (header.size.height - CLOSE_GLYPH_SIZE) * 0.5,
                CLOSE_GLYPH_SIZE,
                CLOSE_GLYPH_SIZE,
            )
        } else {
            Rect::default()
        };
        cursor += if horizontal {
            header.size.width
        } else {
            header.size.height
        };
        headers.push(header);
        closes.push(close);
    }
    TabGeometry {
        bar: bar_rect,
        typography: Rc::new(theme.clone()),
        label_font: font,
        headers: Rc::new(
            headers
                .into_iter()
                .map(|rect| direction.visual(bar_rect, rect))
                .collect(),
        ),
        closes: Rc::new(
            closes
                .into_iter()
                .map(|rect| direction.visual(bar_rect, rect))
                .collect(),
        ),
    }
}

impl<T: Clone + Eq + Send + 'static> TabPanel<T> {
    /// Disable the panel: its tabs take no pointer or keyboard
    /// input, and the runtime dims the bar and the active body in one layer.
    /// Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    fn resolved_label_font(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        // Card `w3-21`: the tab LABEL part over the declared size.
        crate::typography::label_part_font_size(
            cascade,
            cascade.type_scale.body,
            self.style_properties()
                .and_then(|declared| declared.font_size.as_ref())
                .map(|value| value.get()),
            &self.tab_label_style,
        )
    }
    fn row_thickness(&self, cascade: &openapp_style::ComputedStyle, font: f32) -> f32 {
        tab_row_thickness(cascade, font)
    }
    fn bar_thickness(&self, cascade: &openapp_style::ComputedStyle, font: f32) -> f32 {
        tab_bar_thickness(cascade, font, self.position, self.closable, &self.tabs)
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn header_rects_for_test(&self) -> Vec<Rect<Visual>> {
        self.prepared_geometry().headers.as_ref().clone()
    }

    fn prepared_geometry(&self) -> TabGeometry {
        self.prepared_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    /// Construct an empty `TabPanel` bound to `selected`. Append tabs via
    /// [`Self::tab`].
    pub fn new(selected: impl Into<SignalBinding<T>>) -> Self {
        let selected: SignalBinding<T> = selected.into();
        let prepared_geometry = Rc::new(openapp_widget::PreparedGeometry::default());
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            selected,
            tabs: Vec::new(),
            header_keys: Vec::new(),
            next_header_key: 0,
            bodies: ChildList::new(),
            position: TabPosition::default(),
            slots: StyleSlots::default(),
            is_disabled: openapp_widget::MaybeSignal::value(false),
            items: openapp_widget::ItemPointerState::new(),
            pressed_beside: Cell::new(false),
            closable: false,
            tab_label_style: openapp_widget::LabelStyle::new(),
            closed_event: crate::lazy_event::LazyEvent::new(),
            pressed_close: Cell::new(None),
            closed: Signal::new(Vec::new()),
            geometry_bounds: Default::default(),
            prepared_geometry: prepared_geometry.clone(),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            // GAPS G14h — no AT-name override by default (active tab drives it).
            ax: openapp_widget::AxDecl::default(),
            detachable: false,
            detached_event: Rc::new(crate::lazy_event::LazyEvent::new()),
            detached: Signal::new(Vec::new()),
            tear: Rc::new(TearState::new(prepared_geometry)),
            tear_token: TabTearToken::mint(),
        }
    }

    /// Access the authoritative selection signal; clones share the same state.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> ReadSignal<T> {
        self.selected.read_only()
    }

    /// Append a tab with the given value, label, and content body.
    ///
    /// **Dual-mode adoption (coexistence).** The body
    /// routes through [`openapp_widget::ChildSlot::new`]: with a live
    /// ambient build cx it self-inserts through the `insert_dyn` funnel AT
    /// CONSTRUCTION and its arena id is appended to `body_ids`; otherwise (the
    /// value-box fallback) it is held inline in `bodies` and drained by the
    /// RETAINED [`Self::register_children`] compat hook when this `TabPanel` is
    /// inserted into a [`WidgetArena`]. Mode-stable ordering: a body
    /// is adopted cx-live ONLY while no value box is pending, so cx-adopted ids
    /// always precede the drained ids and `body_ids[idx]` stays aligned 1:1 with
    /// `tabs[idx]` (the index parity `active_body_id` zips) — the drain appends
    /// its ids after the adopted ones, preserving declaration order. `tabs` is
    /// pushed unconditionally (it is bar metadata, always index-parallel).
    pub fn tab(
        mut self,
        value: T,
        label: impl Into<openapp_widget::MaybeSignal<String>>,
        content: impl Widget + 'static,
    ) -> Self {
        // Mirror the value into the tear-off shared cell (declaration order,
        // parallel to `tabs`) so the `'static` drop closures can resolve the
        // selection auto-move target without borrowing the widget.
        self.tear.values.borrow_mut().push(value.clone());
        let header_key = self.mint_header_key();
        self.header_keys.push(header_key);
        self.tabs.push((value, label.into()));
        self.bodies.push(content);
        self
    }

    // Construction identity generation, like TabTearToken::mint: the counter
    // is not a stored public builder argument. Its output is retained in
    // header_keys and consumed by the item pointer, geometry and AX paths.
    fn mint_header_key(&mut self) -> usize {
        let key = self.next_header_key;
        self.next_header_key += 1;
        key
    }

    /// Override the bar position (default [`TabPosition::Top`]).
    pub fn position(mut self, pos: TabPosition) -> Self {
        self.position = pos;
        self
    }

    /// Enable the per-tab close ("×") affordance: activating it fires
    /// [`Self::closed`] and hides that tab's header and body. An app that owns
    /// its tab set removes the tab from its model in response.
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// Style the tab labels — a [`LabelStyle`](openapp_widget::LabelStyle)
    /// part: the resting tabs' ink (the active tab keeps its look's) and the
    /// labels' type size (unset or invalid: the panel's declared size, else
    /// the Body step), WITHOUT the body — `Styled::font_size` sizes both. Read
    /// by the tab bar's measure AND paint.
    pub fn tab_label_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.tab_label_style = style;
        self
    }

    /// **ONE-SHOT event: a tab's close affordance was clicked** (requires
    /// [`Self::closable`]) — the payload is the closed tab's value: WHICH tab
    /// left the strip, which no bound state carries (the tab model is
    /// caller-owned; drop that value from the model and rebuild). An [`Event`]
    /// the consumer
    /// `listen`s to (delivered in the flush's effect phase; `subscribe`
    /// returns a guard for a listener that must end before its scope). Every call returns a handle
    /// to the SAME event; take it before handing the panel to the tree
    /// (`&self` accessor — composes with the builder chain).
    pub fn closed(&self) -> Event<T> {
        self.closed_event.get()
    }

    /// Enable the tear-off mode: a live tab header can be
    /// press-dragged past the 4-px threshold and released over the panel's
    /// content region to tear the tab out into an in-window floating panel
    /// (see the module-level "Tear-off" section for the mechanism and its
    /// limits). `false` (default) registers no drag/drop wiring at all.
    pub fn detachable(mut self, detachable: bool) -> Self {
        self.detachable = detachable;
        self
    }

    /// **ONE-SHOT event: a tab was torn out** (requires [`Self::detachable`])
    /// — fires with the torn tab's value after the detach mutation lands. An
    /// app re-attaches a tab by rebuilding its tab model in response, as with
    /// `closable`. Same delivery +
    /// handle-identity rules as [`Self::closed`].
    pub fn detached(&self) -> Event<T> {
        self.detached_event.get()
    }

    /// The index of the currently-active, DISPLAYABLE tab — the tab whose value
    /// `== selected.peek()` AND is neither in [`Self::closed`] nor in
    /// [`Self::detached`]. `None` when the bound value names no tab OR names an
    /// off-bar (non-displayable-as-content) tab. This is the "is there a body
    /// to show IN THE CONTENT PANE" predicate: `None` here is exactly the blank
    /// content-pane state (a detached tab's body still shows, but as a FLOAT,
    /// not as content). Distinct from [`Self::selected_index`], which does NOT
    /// filter the off-bar set.
    fn active_tab_index(&self) -> Option<usize> {
        let active = self.selected.peek();
        let idx = self.tabs.iter().position(|(value, _)| *value == active)?;
        if self.is_off_bar_index(idx) {
            None
        } else {
            Some(idx)
        }
    }

    /// The body id for the currently-active tab (value `== selected.peek()`),
    /// skipping any value dropped via the close affordance. `None` when no tab
    /// matches the bound value (or the panel has no tabs / is unregistered).
    fn active_body_id(&self) -> Option<WidgetId> {
        if self.bodies.ids().is_empty() {
            return None;
        }
        self.active_tab_index()
            .and_then(|idx| self.bodies.ids().get(idx).copied())
    }

    /// Whether the tab at `idx` has been dropped via the close affordance (its
    /// value is in [`Self::closed`]). A closed tab is excluded from every
    /// selection path: its value is non-displayable (`active_body_id` filters it
    /// → `children()` returns nothing → blank content), so the pointer + keyboard
    /// arms must never write the bound `Signal` to it. The single source of the
    /// closed-set membership test (mirrors the `active_body_id` filter at the
    /// `&& !closed.iter().any(..)` clause).
    fn is_closed_index(&self, idx: usize) -> bool {
        match self.tabs.get(idx) {
            Some((value, _)) => self.closed.peek().iter().any(|c| c == value),
            None => false,
        }
    }

    /// The live tab whose close button is at `local`.
    fn close_at(&self, local: Point<Local>) -> Option<usize> {
        if !self.closable {
            return None;
        }
        self.prepared_geometry().closes.iter().position(|r| {
            r.size.width > 0.0
                && r.size.height > 0.0
                && self.geometry_bounds.visual_contains(*r, local)
        })
    }

    /// Whether the tab at `idx` has been torn out via the tear-off gesture
    /// (its value is in [`Self::detached`]). A detached tab is OFF-BAR (no
    /// header, non-selectable) exactly like a closed one, but its body stays
    /// walked — floating at the `tear_float_rect` placement.
    fn is_detached_index(&self, idx: usize) -> bool {
        match self.tabs.get(idx) {
            Some((value, _)) => self.detached.peek().iter().any(|d| d == value),
            None => false,
        }
    }

    /// Whether the tab at `idx` is OFF-BAR — closed OR detached. The single
    /// membership test every selection path consults: an off-bar tab has no
    /// live header, must never be written into the bound `Signal`, and never
    /// resolves as the content-pane active tab (the closed-tab hardening
    /// generalized over both off-bar sets).
    fn is_off_bar_index(&self, idx: usize) -> bool {
        self.is_closed_index(idx) || self.is_detached_index(idx)
    }

    /// The first LIVE (non-off-bar) tab index (declaration order), or `None`
    /// when every tab is closed/detached. The "no current selection" default
    /// for the keyboard confirm + first-arrow paths: resolving these to the
    /// literal index 0 would land on an off-bar tab 0 → blank content (the
    /// `RadioGroup` `unwrap_or(0)` precedent is off-bar-set-unaware because
    /// RadioGroup has neither `closable` nor `detachable`).
    fn first_live_index(&self) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| !self.is_off_bar_index(i))
    }

    /// Index of the currently-selected tab (the one whose `value ==
    /// selected.peek()`), or `None` when the bound value matches no tab.
    /// Non-subscribing (`peek`) — paint already registers the repaint edge via
    /// `selected.get()`; the selection path must not register a spurious
    /// subscription. The RadioGroup `selected_index` precedent (radio.rs:316).
    fn selected_index(&self) -> Option<usize> {
        let cur = self.selected.peek();
        self.tabs.iter().position(|(value, _)| *value == cur)
    }

    /// **The signal-write selection path (NOT the P0-dead reactive swap).**
    /// Writes the caller-owned `Signal<T>` to the tab at `idx` (the Signal
    /// write IS the change notification). Mirrors `RadioGroup::select`
    /// (radio.rs:296-310): a `T: Eq`
    /// re-select no-op gate (no spurious signal write), then
    /// `selected.set_if_changed(value)`. Both the pointer
    /// (`MouseUp` header) and keyboard (Arrow / Home / End / Enter / Space) arms
    /// of [`Widget::handle`] route through here.
    ///
    /// **Load-bearing.** The `self.selected.set_if_changed(value)` write is
    /// the real mechanism the keyboard spy-`Signal` round-trip behavioral
    /// test asserts.
    fn select(&self, idx: usize) {
        let Some((value, _label)) = self.tabs.get(idx) else {
            return;
        };
        // An off-bar (closed OR detached) tab's value is non-displayable as
        // CONTENT (`active_body_id` filters it → `children()` returns no
        // content body → blank pane). Selecting it would desync the bound
        // `Signal` to a dead value, so every selection path (pointer header
        // hit, Home/End, the no-selection confirm fallback) short-circuits
        // here rather than each having to pre-filter. Mirrors the
        // `active_body_id` off-bar filter.
        if self.is_off_bar_index(idx) {
            return;
        }
        // Re-selecting the current value is a no-op (gated by `T: Eq`) — no
        // signal write.
        if self.selected.peek() == *value {
            return;
        }
        let value = value.clone();
        self.selected.set_if_changed(value.clone());
    }

    fn step_selection(&self, step: crate::row_cursor::RowStep) {
        let cursor = crate::row_cursor::RowCursor::bind(
            |_| {
                Some(
                    self.selected_index()
                        .or_else(|| self.first_live_index())
                        .unwrap_or(0),
                )
            },
            |next| {
                if let Some(index) = next {
                    self.select(index);
                }
            },
            false,
        );
        cursor.step(
            &crate::row_cursor::IndexRows(self.tabs.len()),
            step,
            1,
            |index| !self.is_off_bar_index(index),
        );
    }

    /// Test-only: synthesize a selection of tab `idx` through the SAME
    /// production `select` path the pointer/keyboard arms use (writes the
    /// signal, with the re-select no-op gate). Lets the
    /// round-trip behavioral tests drive a selection without
    /// standing up the full event-dispatch pipeline (mirrors
    /// `RadioGroup::select_for_test`, radio.rs:353).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn select_for_test(&self, idx: usize) {
        self.select(idx);
    }

    /// Test-only: drive a roving-focus arrow move through the production
    /// shared `step_selection` path. `delta` is `+1` (next) / `-1` (previous). Lets
    /// the keyboard behavioral test assert arrow-move semantics + the
    /// `TabPosition`-axis honoring without the dispatch pipeline (mirrors
    /// `RadioGroup::arrow_move_for_test`, radio.rs:362).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arrow_move_for_test(&self, delta: isize) {
        self.step_selection(if delta < 0 {
            crate::row_cursor::RowStep::Previous
        } else {
            crate::row_cursor::RowStep::Next
        });
    }

    /// Test-only: the index of the currently-active, DISPLAYABLE tab (the
    /// closed-set-filtered `Self::active_tab_index`). `None` is exactly the
    /// blank-content state (`children()` returns no body id) — the
    /// band-aid-immune downstream observable for the closed-tab-selection
    /// hardening (a closed value selected → `None` here → blank). Independent of
    /// arena registration (`body_ids`), so a unit test can assert "content is
    /// NOT blank" without standing up a full `Runtime` mount.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn active_tab_index_for_test(&self) -> Option<usize> {
        self.active_tab_index()
    }

    /// Test-only: drive a detach of tab `idx` through the SAME production
    /// `perform_detach` body the tear-drop handlers use (detached-set push,
    /// selection auto-move, `detached()` fire, disarm). Lets the widget-level
    /// behavioral tests assert detach semantics without standing up the full
    /// drag-dispatch pipeline (mirrors [`Self::select_for_test`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn detach_for_test(&self, idx: usize) {
        if let Some((value, _)) = self.tabs.get(idx) {
            perform_detach(
                value,
                &self.tear,
                self.detached.clone(),
                self.closed.clone(),
                self.selected.clone(),
                &self.detached_event,
            );
        }
    }

    /// Test-only: arm the tear press cell with tab `idx`'s value — the state
    /// [`Widget::handle`]'s `MouseDown` arm writes when a press lands on a
    /// live header. Lets a full-runtime witness drive the REAL threshold-cross
    /// payload snapshot + drop path without a prior paint pass (the header
    /// hit-test needs paint-cached rects; arming is the only step shimmed).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arm_tear_for_test(&self, idx: usize) {
        *self.tear.armed.borrow_mut() = self.tabs.get(idx).map(|(v, _)| v.clone());
    }

    /// Test-only: the currently-armed tear press value (what the payload
    /// snapshot closure would carry) — `None` when no live header is armed.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn armed_tear_value_for_test(&self) -> Option<T> {
        self.tear.armed.borrow().clone()
    }

    /// Test-only: the detached (torn-out) values in detach order.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn detached_values_for_test(&self) -> Vec<T> {
        self.detached.peek()
    }

    /// **Test-support: map a tab index → the arena `WidgetId` whose resolved
    /// rect to read from [`openapp_widget::Runtime::bounds_for_test_support`]
    /// (the dock `panel_node_id_for_test_support` idiom, `dock/mod.rs:236`).**
    ///
    /// Resolves the `TabPanel<T>` root by `panel_id` out of the runtime arena
    /// (the `&dyn Widget → &dyn Any` upcast), then looks up the `idx`-th tab
    /// body's arena id via `body_ids`. `None` if `panel_id` is not a
    /// `TabPanel<T>` or `idx` is out of range / unregistered.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn body_node_id_for_test_support(
        runtime: &openapp_widget::Runtime,
        panel_id: WidgetId,
        idx: usize,
    ) -> Option<WidgetId> {
        let arena = runtime.arena();
        let widget = arena.get(panel_id)?;
        let panel = (widget as &dyn std::any::Any).downcast_ref::<TabPanel<T>>()?;
        panel.bodies.ids().get(idx).copied()
    }
}

/// Shorthand free fn — equivalent to [`TabPanel::new`]. Mirrors the rest of the
/// `openapp-widgets` convention (`segmented_control(...)`, `radio_group(...)`,
/// `stack()`).
pub fn tab_panel<T: Clone + Eq + Send + 'static>(
    selected: impl Into<SignalBinding<T>>,
) -> TabPanel<T> {
    let selected: SignalBinding<T> = selected.into();
    TabPanel::new(selected)
}

impl<T: Clone + Eq + Send + 'static> TabPanel<T> {
    /// ONE header's main-axis extent — the IDENTICAL expression `paint` lays
    /// the strip out with (label width + horizontal padding + the close
    /// affordance). The label is shaped color-independently (intrinsic width
    /// does not vary with paint color), so this is callable from the
    /// painter-less `structural_placement` pass too.
    fn header_main_extent(
        &self,
        cascade: &openapp_style::ComputedStyle,
        font: f32,
        label: &str,
    ) -> f32 {
        tab_header_extent(cascade, font, self.closable, label)
    }

    /// Natural MAIN-AXIS extent of the ON-BAR header strip: the sum of every
    /// on-bar header's extent (horizontal bar — [`Self::header_main_extent`]
    /// per header; vertical rail — a fixed [`BAR_THICKNESS`] row per header),
    /// with NO inter-header gaps (the paint cursor advances by exact extents).
    /// This is the footprint floor `structural_placement` pins so a HUGGING
    /// panel can never be narrower than its own strip (the chip-a9682f5c
    /// hug-overflow defect: a 57px body under a 67.81px first header painted
    /// the strip outside the box and made the overflow un-clickable). Pure
    /// over the supplied off-bar sets so paint and placement share it without
    /// double-subscribing.
    fn strip_natural_main_extent(
        &self,
        cascade: &openapp_style::ComputedStyle,
        font: f32,
        closed: &[T],
        detached: &[T],
    ) -> f32 {
        let horizontal = matches!(self.position, TabPosition::Top | TabPosition::Bottom);
        self.tabs
            .iter()
            .filter(|(v, _)| !closed.iter().any(|c| c == v) && !detached.iter().any(|d| d == v))
            .map(|(_, label)| {
                if horizontal {
                    self.header_main_extent(cascade, font, &label.get())
                } else {
                    self.row_thickness(cascade, font)
                }
            })
            .sum()
    }
}

/// Raise a declared minimum to `floor` logical px. An absent or `Px` minimum
/// becomes the larger of the two; a `Percent` / `Auto` minimum is the caller's
/// own relative rule and is left alone (the mixed-unit arm of the reconciler's
/// `compose_min_floor`).
fn raise_min(
    declared: Option<openapp_style::Dimension>,
    floor: f32,
) -> Option<openapp_style::Dimension> {
    if !(floor > 0.0 && floor.is_finite()) {
        return declared;
    }
    // A declared pixel minimum is raised to the floor; any other declared
    // minimum (a percentage, `Auto`) is kept as written.
    Some(declared.map_or(openapp_style::Dimension::Px(floor), |d| {
        d.px()
            .map_or(d, |px| openapp_style::Dimension::Px(px.max(floor)))
    }))
}

impl<T: Clone + Eq + Send + 'static> Renderable for TabPanel<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Subscribe the repaint edge on `selected` (the RadioGroup `.get()`
        // idiom) so an external/programmatic `selected.set_if_changed(..)` marks this
        // widget paint-dirty and the bar re-paints with the new active tab.
        let selected_val = self.selected.get();

        let count = self.tabs.len();
        // An empty model has no tab surfaces to paint.
        if count == 0 {
            return;
        }

        // ── The bar's surfaces (styleable-adoption family 4) — the ONE slot
        // stack resolved per surface through the shared item resolver (the
        // SegmentedControl split): `bar` is the neutral track and carries the
        // idle labels' ink, `pointer` is the tab under the live pointer (a
        // wash), `active` is THE raised surface of the current tab (card
        // `w3-03`: "the current one of N", not a selection) with the page
        // ink. Nothing follows the inherited text ink.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let pointer = self.items.pointer_signal().get();
        let openapp_widget::ItemSurfaces {
            base: bar_look,
            pointer: pointer_look,
            selected: active_look,
            ..
        } = openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &self.slots,
            &openapp_style::defaults::tab_panel_slots(ctx.app_theme()),
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(pointer.hovered.is_some() && !psr.disabled())
                .with_focus(psr.focused())
                .with_focus_visible(psr.focus_ring())
                .with_active(pointer.active.is_some() && !psr.disabled())
                .with_disabled(psr.disabled())
                .with_pressed(pointer.active.is_some() && psr.pressed() && !psr.disabled()),
        );
        let app = ctx.app_theme();
        let active_label = active_look.ink(app);
        // Card `w3-21`: the tab LABEL part's ink is the resting tabs'.
        let idle_label = self.tab_label_style.resolve_color(bar_look.ink(app), app);
        let pointer_label = pointer_look
            .as_ref()
            .map_or(idle_label, |look| look.ink(app));
        let bar_surface = openapp_widget::ResolvedSurface::of(&bar_look, app).without_border();

        let hovered = pointer.hovered.and_then(|key| self.item_index(key));
        let active_index = self
            .tabs
            .iter()
            .position(|(value, _)| *value == selected_val);
        let pointer_look = if hovered.is_some() && hovered == active_index && pointer_look.is_some()
        {
            Some(openapp_style::resolve_style_slots(
                &ctx.theme,
                &self.slots,
                &openapp_style::defaults::tab_panel_slots(app),
                AccessibilityPreferences::default(),
                PseudoStates::new()
                    .with_hover(pointer.hovered.is_some() && !psr.disabled())
                    .with_active(pointer.active.is_some() && !psr.disabled())
                    .with_pressed(pointer.active.is_some() && psr.pressed() && !psr.disabled())
                    .with_focus(psr.focused())
                    .with_focus_visible(psr.focus_ring())
                    .with_disabled(psr.disabled())
                    .with_selected(true),
            ))
        } else {
            pointer_look
        };
        let surfaces =
            openapp_widget::ItemSurfaces::new(bar_look.clone(), pointer_look, active_look.clone());
        let ring = bar_look.outline(app);

        // ── 1. The bar band rect (reserved per `TabPosition`). ──────────────
        // D6 — the prepared bar/header/close geometry is owned by
        // `prepare_geometry`. The mounted runtime always runs it before paint
        // (revision-gated on the signal clock, so a `closed`/`detached` write
        // re-walks and every band re-places); the testkit's `paint_into_mock`
        // prepares first too. The R2 paint-time recompute was a production-
        // dead, fixture-live fallback that quietly hid an unprepared paint — it
        // is removed. Paint READS the prepared cache and is LOUD in debug when
        // it is stale/empty for a non-empty panel (a raw `Renderable::paint`
        // that skipped preparation would otherwise OOB the `headers[i]` loop).
        let geometry = self.prepared_geometry();
        openapp_widget::assert_geometry_prepared(geometry.headers.len() == count);
        let (bar, headers, closes) = (geometry.bar, &geometry.headers, &geometry.closes);
        let bar_rect = crate::prepared_paint::rect(
            ctx,
            &self.geometry_bounds,
            self.prepared_geometry.is_reactive(),
            bar,
        );
        openapp_widget::paint_resolved_surface(ctx, bar_rect, bar_look.corner_radius, &bar_surface);
        for (i, (value, label)) in self.tabs.iter().enumerate() {
            let header_rect = crate::prepared_paint::visual_rect(
                ctx,
                &self.geometry_bounds,
                self.prepared_geometry.is_reactive(),
                headers[i],
            );
            if header_rect.size.width <= 0.0 || header_rect.size.height <= 0.0 {
                continue;
            }
            let is_selected = *value == selected_val;
            let (hovered_item, active) = pointer.of(&self.header_keys[i]);
            openapp_widget::paint_item(
                ctx,
                header_rect,
                if is_selected {
                    active_look.corner_radius
                } else {
                    bar_look.corner_radius
                },
                openapp_widget::ItemState::default()
                    .with_hovered(hovered_item && !psr.disabled())
                    .with_active(active && !psr.disabled())
                    .with_selected(is_selected)
                    .with_disabled(psr.disabled()),
                &surfaces,
                |_| {},
            );
            // The label takes the ink of the surface it sits on.
            let label_ink = if is_selected {
                active_label
            } else if hovered == Some(i) {
                pointer_label
            } else {
                idle_label
            };
            let paragraph = crate::typography::paragraph(
                &geometry.typography,
                ctx.direction,
                &label.get(),
                geometry.label_font,
                label_ink,
            );
            let label_x = header_rect.origin.x
                + openapp_style::defaults::tab_padding_x(&geometry.typography.spacing);
            let band = Rect {
                origin: Point::new(label_x, header_rect.origin.y),
                size: Size {
                    width: (header_rect.origin.x + header_rect.size.width - label_x).max(0.0),
                    height: header_rect.size.height,
                },
            };
            let band = crate::prepared_paint::visual_rect(
                ctx,
                &self.geometry_bounds,
                self.prepared_geometry.is_reactive(),
                crate::prepared_paint::visual(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_geometry.is_reactive(),
                    crate::prepared_paint::to_local_rect(
                        ctx,
                        &self.geometry_bounds,
                        self.prepared_geometry.is_reactive(),
                        header_rect,
                    ),
                    crate::prepared_paint::to_local_rect(
                        ctx,
                        &self.geometry_bounds,
                        self.prepared_geometry.is_reactive(),
                        band,
                    ),
                ),
            );
            ctx.painter.draw_paragraph(
                &paragraph,
                paragraph.origin_in(
                    band,
                    TextBox::CapBand,
                    if ctx.direction.is_rtl() {
                        Alignment::CenterRight
                    } else {
                        Alignment::CenterLeft
                    },
                ),
            );
            if self.closable {
                // Card glyph-icons: the close cross is a template icon centred
                // in its hit box.
                let close = crate::prepared_paint::visual_rect(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_geometry.is_reactive(),
                    closes[i],
                );
                crate::glyph_icon::draw_glyph_icon(
                    ctx.painter,
                    ctx.scale_factor,
                    CLOSE_GLYPH,
                    Point::new(
                        close.origin.x + close.size.width * 0.5,
                        close.origin.y + close.size.height * 0.5,
                    ),
                    CLOSE_GLYPH_SIZE,
                    label_ink,
                    false,
                );
            }
        }

        // ── 3. Float chrome for torn-out tabs (tear-off, §A.1.7). ───────────
        // An opaque backdrop + hairline frame under each detached body's
        // float rect, so a torn tab reads as a distinct floating panel (the
        // `surface_fallback` occluding-overlay legibility floor). Honesty
        // note: this paints in the PANEL's own pass, i.e. UNDER the child
        // walk — an active body that fully covers the overlap region paints
        // over the backdrop before the float body paints on top of both. The
        // float CONTENT still wins (floats are emitted LAST in `children()`,
        // and forward paint order puts later children on top); a true
        // z-interleaved overlay layer is the same v0.2 refinement the dock
        // records for its floats.
        // focus-outline (T1) — the stock keyboard focus ring marks the thing
        // the arrow keys move: the ACTIVE tab's header. Drawn just INSIDE it
        // (headers are contiguous and the content pane sits below), through
        // the one painter.
        // The ring is the resolved `focus` rung's (on the bar's resolve: the
        // focus bit is the widget's, not a tab's).
        if let Some(i) = self
            .tabs
            .iter()
            .position(|(value, _)| *value == selected_val)
        {
            let header_rect = crate::prepared_paint::visual_rect(
                ctx,
                &self.geometry_bounds,
                self.prepared_geometry.is_reactive(),
                headers[i],
            );
            if header_rect.size.width > 0.0 && header_rect.size.height > 0.0 {
                openapp_widget::paint_outline_ring(
                    ctx,
                    header_rect,
                    active_look.corner_radius,
                    ring.inside(),
                );
            }
        }

        let detached_vals = self.detached.get();
        if !detached_vals.is_empty() {
            let float_fill = crate::surface_fallback::opaque_surface_or_floor(ctx.app_theme());
            // The torn-out panel's frame is a silhouette: THE border ink.
            let float_frame = Paint::Solid(openapp_style::defaults::border(ctx.app_theme()));
            for order in 0..detached_vals.len() {
                let local = tear_float_rect(
                    crate::prepared_paint::local(
                        ctx,
                        &self.geometry_bounds,
                        self.prepared_geometry.is_reactive(),
                    ),
                    order,
                );
                let float_rect = crate::prepared_paint::rect_with_offset(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_geometry.is_reactive(),
                    local,
                    0.0,
                    0.0,
                );
                ctx.painter.fill_rect(float_rect, &float_fill);
                ctx.painter.stroke_rect(
                    float_rect,
                    &float_frame,
                    &openapp_paint::Stroke::default(),
                );
            }
        }

        // The active body paints itself via the runtime's `paint_subtree`
        // (which walks `children()` → the active body id + the detached
        // floats). No TabPanel paint code for the bodies themselves.
    }
}

/// styleable-adoption family 4 — the panel's one style storage styles its TAB
/// BAR, per surface (the SegmentedControl split, through
/// [`openapp_widget::ItemSurfaces`]): the base slot is the bar (its fill and
/// radius, and as `color` the idle labels' ink), `hover` / `active` wash the ONE
/// tab under the pointer, `selected` is the active tab's surface and ink,
/// `focus` rings the active tab, `disabled` is the one dim. Rejected:
/// `padding` (the bar's metrics are tokens), `border` and `shadow` (the bar
/// paints neither).
impl<T: Clone + Eq + Send + 'static> Styleable for TabPanel<T> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Border | StyleTarget::Shadow
        )
    }
}

impl<T: Clone + Eq + Send + 'static> openapp_widget::Sizable for TabPanel<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<T: Clone + Eq + Send + 'static> openapp_widget::Accessible for TabPanel<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<T: Clone + Eq + Send + 'static> TabPanel<T> {
    fn item_keys(&self) -> crate::row_keys::ItemKeys<usize> {
        crate::row_keys::ItemKeys::new(
            self.header_keys
                .iter()
                .enumerate()
                .filter(|(index, _)| !self.is_off_bar_index(*index))
                .map(|(_, key)| Some(*key))
                .collect(),
        )
    }
    fn item_index(&self, key: usize) -> Option<usize> {
        self.header_keys
            .iter()
            .position(|candidate| *candidate == key)
            .filter(|index| !self.is_off_bar_index(*index))
    }
    fn item_rects(&self) -> Rc<[openapp_geo::space::Rect<Committed>]> {
        let geometry = self.prepared_geometry();
        self.header_keys
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.is_off_bar_index(*index))
            .map(|(index, _)| {
                self.geometry_bounds
                    .to_committed_visual_rect(geometry.headers[index])
            })
            .collect::<Vec<_>>()
            .into()
    }
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        if let openapp_a11y::AxItemAction::Click = action {
            if let Some((_, key)) = openapp_widget::row_of_ax_key(&self.item_keys(), key) {
                if let Some(index) = self.item_index(key) {
                    self.select(index);
                }
            }
        }
    }
}

impl<T: Clone + Eq + Send + 'static> Widget for TabPanel<T> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click))
    }

    /// **The panel's own chrome is an INTRINSIC SIZE FLOOR**.
    ///
    /// A `StructuralContainer` places its children absolutely, so the panel's
    /// node carries no in-flow content: in a HUGGING parent the solve has
    /// nothing to size it from. [`Self::structural_placement`] pins the
    /// footprint post-solve, but the own-size arm FREES a flex-filled axis
    /// (a cross axis becomes `Percent(1.0)` so the container
    /// tracks its parent instead of freezing), and a percentage of a hugging
    /// parent is whatever its OTHER children make it — for a lone panel, zero.
    /// The panel then committed a 0-wide box, painted its strip OUTSIDE it and
    /// could not be clicked at all.
    ///
    /// A floor is the one expression that survives the freeing: `min_size` is
    /// stamped from this resolved layout style (the `C::StructuralContainer`
    /// SWEEP-01 arm) and the post-solve pass re-stamps only `size`. So the
    /// panel declares what it always has regardless of its body — the strip's
    /// natural extent along the bar, the bar band across it — and the axis can
    /// still GROW past it.
    ///
    /// Composed only onto an axis the caller did not size explicitly (a
    /// declared `.width()` / `.height()` is authoritative, the same precedence
    /// `structural_placement` applies), and only over a `Px` / absent minimum,
    /// so a caller's own `min_width` is raised, never lowered.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let font = self.resolved_label_font(cascade);
        let mut style = self.layout_style().resolve_spacing(&cascade.spacing);
        // `peek` — the reactive LAYOUT edges for these two live in
        // `structural_placement` (`closed.get()` / `detached.get()`), which
        // runs in the same pass; subscribing again here would only duplicate
        // the tuple.
        let strip = self.strip_natural_main_extent(
            cascade,
            font,
            &self.closed.peek(),
            &self.detached.peek(),
        );
        if !(strip > 0.0 && strip.is_finite()) {
            // No displayable tab ⇒ no chrome ⇒ no floor.
            return style;
        }
        let horizontal_bar = matches!(self.position, TabPosition::Top | TabPosition::Bottom);
        let (floor_w, floor_h) = if horizontal_bar {
            (strip, self.bar_thickness(cascade, font))
        } else {
            (self.bar_thickness(cascade, font), strip)
        };
        if style.width.is_none() {
            style.min_width = raise_min(style.min_width, floor_w);
        }
        if style.height.is_none() {
            style.min_height = raise_min(style.min_height, floor_h);
        }
        style
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        if ctx.detached_frame().is_some() {
            if self.prepared_geometry.is_reactive() {
                let _ = self.prepared_geometry.get();
            } else {
                self.prepared_geometry.set_detached(tab_geometry(
                    bounds,
                    ctx.direction,
                    ctx.theme,
                    TabGeometryInputs {
                        font: self.resolved_label_font(ctx.theme),
                        position: self.position,
                        closable: self.closable,
                        tabs: &self.tabs,
                        closed: &self.closed.get(),
                        detached: &self.detached.get(),
                    },
                ));
            }
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let tabs = self.tabs.clone();
        let closed = self.closed.clone();
        let detached = self.detached.clone();
        let (position, closable) = (self.position, self.closable);
        let declared = self
            .style_properties()
            .and_then(|props| props.font_size.clone());
        let tab_label = self.tab_label_style.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.tear.frame)
                .also_bounds(&self.geometry_bounds)
                .and(openapp_widget::GeometryMount::derived(
                    &self.prepared_geometry,
                    move |bounds| {
                        openapp_signals::derived_with_eq(
                            |a, b| a == b,
                            move || {
                                #[cfg(any(test, feature = "__test-support"))]
                                evaluations.set(evaluations.get() + 1);
                                let bounds = bounds.get()?;
                                let theme = inputs.style()?;
                                let font = crate::typography::label_part_font_size(
                                    &theme,
                                    theme.type_scale.body,
                                    declared.as_ref().map(|value| value.get()),
                                    &tab_label,
                                );
                                Some(tab_geometry(
                                    bounds,
                                    inputs.direction()?,
                                    &theme,
                                    TabGeometryInputs {
                                        font,
                                        position,
                                        closable,
                                        tabs: &tabs,
                                        closed: &closed.get(),
                                        detached: &detached.get(),
                                    },
                                ))
                            },
                        )
                    },
                )),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states the bar paints with — for the runtime's layer. A
    // pointer rung's BACKGROUND is the hovered tab's; its OPACITY is the
    // node's (the SegmentedControl rule).
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::tab_panel_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled panel takes no input (the Radio / Checkbox gate): the
        // runtime routes events to a disabled leaf, so the widget ignores them.
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            // styleable-adoption family 4 — track the header under the live
            // pointer, so a pointer rung paints that ONE tab (the
            // SegmentedControl `hovered_segment` arm). G12 event-space: the
            // bands are LOCAL, the delivered `pos` is committed-space.
            // TEAR-ARM (the documented `DragSource` "state convention",
            // `drag.rs:106-113`): record which LIVE header the press landed
            // on so the arena-registered payload-snapshot closure can carry
            // its value at threshold-cross time. Deliberately NEVER consumes
            // the press — selection stays a `MouseUp` gesture, and the
            // runtime's pending-drag arm runs independently of this result.
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                self.pressed_close
                    .set(Some(self.close_at(self.geometry_bounds.to_local(*pos))));
                self.pressed_beside.set(self.items.peek().active.is_none());
                if self.detachable {
                    *self.tear.armed.borrow_mut() = self
                        .items
                        .peek()
                        .active
                        .and_then(|key| self.item_index(key))
                        .map(|index| self.tabs[index].0.clone());
                    self.tear.promoted.set(false);
                }
                EventResult::Ignored
            }
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                // A press that began beside the tabs, in the body or on the
                // empty bar, selects none of them.
                let pressed_beside = self.pressed_beside.take();
                // Disarm the tear press cell — the payload (if a drag
                // promoted) was snapshotted at threshold-cross time, well
                // before any release; a plain click must not leave a stale
                // armed value behind.
                if self.detachable {
                    self.tear.armed.borrow_mut().take();
                    // The press was consumed by the tear GESTURE: the release
                    // is the drop (the tear-zone `can_accept` already ruled on
                    // it), so a REFUSED bar-band drop is a no-op — not a
                    // click-select of the header the pointer lands on. The
                    // header bands are prepared before paint, so this arm is
                    // reachable on every mounted release.
                    if self.tear.promoted.replace(false) {
                        return EventResult::Ignored;
                    }
                }
                // G12 event-space: translate the committed-space `pos` into the
                // LOCAL band space (see the MouseDown arm) — the prepared bar /
                // header / close rects are all origin-zero. D6 —
                // `require_prepared` reads the runtime-bound committed bounds
                // (loud in debug if dispatched to before preparation; the R2
                // `cached_bounds` origin fallback is removed).
                let committed = self.geometry_bounds.require_prepared();
                let local = self.geometry_bounds.to_local(*pos);
                let b: Rect<Local> = Rect {
                    origin: Point::ZERO,
                    size: committed.size,
                };
                if !b.contains(local) {
                    return EventResult::Ignored;
                }
                // Close affordance FIRST (it sits inside the header rect, so the
                // header arm would otherwise eat the click).
                // A close button takes a click that began on it: a press that
                // slid onto the button from the label beside it still selects,
                // and one that slid off the button is cancelled.
                let pressed_close = self.pressed_close.take();
                let close = self.close_at(local);
                if pressed_close.is_some_and(|pressed| pressed.is_some() && pressed != close) {
                    return EventResult::Handled;
                }
                if let Some(i) = close.filter(|_| pressed_close != Some(None)) {
                    let value = self.tabs[i].0.clone();
                    self.closed_event.fire(value.clone());
                    // Drop the value from the `children()`-eligible set
                    // so its body is no longer walked (the v0.1 scope
                    // fence; arena teardown is deferred to a caller-owned
                    // model).
                    // `Signal::update` notifies subscribers → the
                    // paint body's `closed.get()` dep marks this panel
                    // paint-dirty, so the closed tab visually drops even
                    // when no `closed()` model swap fires (the one-state
                    // repaint channel — P4.5.3 gap closure, mirrors the
                    // FindBar Cell->Signal migration).
                    self.closed.update(|closed| {
                        if !closed.contains(&value) {
                            closed.push(value);
                        }
                    });
                    return EventResult::Handled;
                }
                if pressed_beside {
                    return EventResult::Ignored;
                }
                // Header rect → the RadioGroup `select` idiom. Resolve the
                // clicked header index, then route through the production
                // `select` fn (the signal-write path, re-select no-op gated).
                // An off-bar (closed/detached) tab keeps a slot in
                // `header_rects` (index parity with `tabs`), so reject any
                // off-bar index here — a click landing in an off-bar tab's
                // still-present header band must NOT select the
                // (non-displayable) off-bar value, which would blank content.
                // (`select` also guards on `is_off_bar_index`; rejecting here
                // keeps the click Ignored rather than swallowed-as-Handled.)
                if let Some(index) = self
                    .items
                    .peek()
                    .hovered
                    .and_then(|key| self.item_index(key))
                {
                    self.select(index);
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            // Keyboard roving focus — Arrow keys move the selection honoring the
            // `TabPosition` axis; Home/End jump to the first/last tab;
            // Space/Enter re-confirm the focused tab. Mirrors the RadioGroup
            // `KeyDown` arm (radio.rs:682-717), re-axised onto `TabPosition`
            // (Top/Bottom = horizontal bar → Left/Right step; Leading/Trailing
            // = vertical bar → Up/Down step) + the NET-NEW Home/End arms. `repeat`
            // is filtered so a held key does not auto-advance per OS repeat.
            // Only the bar's own keys: one that a control in the shown body left
            // unhandled does not switch the tab under the user.
            UiEvent::KeyDown { key, repeat, .. } if !*repeat && ctx.bubbled_from().is_none() => {
                // `Top`/`Bottom` = a horizontal tab bar (arrows step Left/Right);
                // `Leading`/`Trailing` = a vertical tab bar (arrows step Up/Down).
                let axis = if matches!(self.position, TabPosition::Top | TabPosition::Bottom) {
                    openapp_geo::Orientation::Horizontal
                } else {
                    openapp_geo::Orientation::Vertical
                };
                if let Some(step) = crate::row_cursor::RowStep::for_axis_key(
                    &ctx.direction().horizontal_key(key),
                    axis,
                ) {
                    self.step_selection(step);
                    return EventResult::Handled;
                }
                match key {
                    // Space/Enter re-confirm the currently-focused tab (a no-op
                    // if it is already selected — the radio idiom where
                    // arrow-move IS the change). No current selection → confirm
                    // lands on the first NON-closed tab (never a closed tab 0).
                    Key::Space | Key::Enter => {
                        match self.selected_index() {
                            Some(idx) => self.select(idx),
                            None => {
                                if let Some(i) = self.first_live_index() {
                                    self.select(i);
                                }
                            }
                        }
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "TabPanel"
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// **Every body, then the torn-off floats.** The content switch is NOT made
    /// here: reporting only the active body hid the others from the
    /// teardown walk too, so every inactive body outlived its panel. Which
    /// body is shown is the placement's HIDDEN fact
    /// ([`Self::structural_placement`]).
    fn children(&self, out: &mut Vec<WidgetId>) {
        // Self-managed selection read INSIDE `children()` (NOT a reactive node):
        // `self.active_body_id` resolves the body whose tab value ==
        // `self.selected.peek()`.
        let _active = self.selected.peek();
        // w3-32 — EVERY body is reported (active, inactive and closed, in
        // declaration order): the teardown walk discovers descendants through
        // this same list, and a body left out of it was never torn down (the
        // panel leaked every inactive body on unmount). An inactive or closed
        // body is kept out of sight by the HIDDEN placement fact instead
        // (`Self::structural_placement`). Floats are emitted last, below.
        let detached = self.detached.peek();
        for (idx, &id) in self.bodies.ids().iter().enumerate() {
            let floating = self
                .tabs
                .get(idx)
                .is_some_and(|(value, _)| detached.contains(value));
            if !floating {
                out.push(id);
            }
        }
        // Tear-off floats — emitted AFTER the docked bodies (the dock
        // carve/float order discipline, `dock/mod.rs:291`): the runtime
        // paints `children()` in FORWARD order (later on top) and hit-tests
        // in REVERSE (later wins), so a floating torn-out body both paints
        // over and hit-tests over the docked content it overlays. `peek`
        // (read-WITHOUT-subscribe) — `children()` is the topology accessor;
        // the reactive edges live in paint (`detached.get()`) and
        // `structural_placement` (`detached.get()`).
        for value in detached.iter() {
            if let Some(idx) = self.tabs.iter().position(|(v, _)| v == value) {
                if let Some(id) = self.bodies.ids().get(idx).copied() {
                    if !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
    }

    /// The panel stacks its tab strip against the active body along
    /// the position axis, flush (`gap: 0.0` — the body starts where the bar
    /// ends, the seam [`Self::structural_placement`] places at).
    ///
    /// This floors the panel by its BODIES. The STRIP is the panel's own
    /// chrome, not a child, so it is not in this floor and the hand floor in
    /// [`Self::layout_style_resolved`] stays: the two compose (both are
    /// `min_size`, the larger wins), and without the strip floor a panel whose
    /// bodies are empty would paint nothing at all again.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        // The docked (active) body only: a torn-off float must not floor the
        // docked panel (w3-16). With no displayable tab left the panel pins
        // nothing (see `structural_placement`) and its floats are carved from
        // its frame, so there they DO floor it — excluded, the panel and its
        // floats collapse to nothing in a hugging parent.
        let floored: Vec<WidgetId> = match self.active_body_id() {
            Some(body) => vec![body],
            None => {
                let detached = self.detached.peek();
                detached
                    .iter()
                    .filter_map(|value| {
                        let idx = self.tabs.iter().position(|(v, _)| v == value)?;
                        self.bodies.ids().get(idx).copied()
                    })
                    .collect()
            }
        };
        Some(openapp_widget::ContentFloor::sequence(
            match self.position {
                TabPosition::Top | TabPosition::Bottom => openapp_widget::FlexDirection::Column,
                TabPosition::Leading | TabPosition::Trailing => openapp_widget::FlexDirection::Row,
            },
            0.0,
            openapp_widget::FloorAxes::Both,
            floored,
        ))
    }
    /// The connected-tree structural-style source. Returns an own-size-only
    /// [`openapp_widget::TaffyStyleContribution::StructuralContainer`] when
    /// there is ≥1 tab (the body solves its intrinsic size in-flow, then the
    /// post-solve `structural_placement` pass re-stamps it Absolute at the
    /// content-box rect). `None` when there are no tabs. Mirrors
    /// `Stack::taffy_style_contribution` (stack.rs:193).
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        if self.bodies.ids().is_empty() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// The driver-independent placement: place the active body at the
    /// content-box rect deflated by the bar band per [`Self::position`], pin
    /// the panel's OWN footprint to `body + bar band` on any axis the caller
    /// did NOT explicitly size, and stamp one `tear_float_rect` placement
    /// per torn-out (detached) body — the tear-off float layer. With no
    /// detached tabs this returns exactly one
    /// [`openapp_widget::StructuralChildPlacement`] for the active body
    /// (byte-identical to the pre-tear-off shape).
    ///
    /// # `own_size` — derive the panel's footprint from the active body (scroll-fix)
    ///
    /// Before the scroll-reactive fix this returned `own_size: None`, which made
    /// the panel host NO intrinsic: its `taffy_style_contribution` node is
    /// `Auto × Auto` with children EMPTY (the active body is placed Absolute,
    /// out of flow, by this very pass) and no `measure_context`, so once the
    /// active body left the flow the trailing window-root re-solve collapsed the
    /// panel to `0 × 0` (a parent Column's Stretch cannot grow an Auto item with
    /// zero hypothetical content, and never grows a child on its main axis). The
    /// ONLY thing that gave it a size was an explicit `.width()` / `.height()`.
    ///
    /// Now the panel pins its footprint from the active body's SOLVED size
    /// (available in `solved_children`, paired by id) plus the reserved bar band
    /// — the [`crate::DisclosureGroup`] `own_size: Some(..)` contract. An axis
    /// the caller sized explicitly (`self.sizing().width` / `.height()` is
    /// `Some`) passes the SOLVED box through instead (the declaration already
    /// pinned that axis via the SWEEP-01 reconcile arm — `shadow.rs` — and the
    /// solve honored it), so a user `.width()` / `.height()` still WINS, mirroring
    /// the own-vs-declared precedence.
    ///
    /// A body with no POSITIVE solved size on both axes — a genuinely empty
    /// panel body, or a not-yet-solved one (the FIRST structural pass for a
    /// panel inside a scroll, before the content-root solve hands the subtree a
    /// width budget) — contributes NOTHING to the footprint. It does not take
    /// the panel's OWN chrome away, though: the pin falls back to the bar band
    /// plus the strip's natural extent, never to nothing (an
    /// `own_size: None` fallback would collapse an empty-bodied panel to
    /// `0 × 0`, so it would paint no strip and could not be clicked). The
    /// scroll-scoped SECOND structural pass re-runs this hook once the body is
    /// solved and then pins the full footprint. Only a panel with no
    /// displayable tab AT ALL pins nothing and keeps the solved box.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let font = self.resolved_label_font(cascade);
        // Subscribe to `selected` here (the connected reconcile runs this hook
        // under a per-container `push_widget_tracking(self, LayoutAffecting)`
        // guard — the DisclosureGroup `structural_placement` precedent at
        // disclosure_group.rs:963 `self.expanded.get()`). So a
        // `selected.set_if_changed(..)` marks the panel LAYOUT-dirty and the NEXT pass
        // re-solves → the newly-active body (which had no committed bounds
        // before) is placed at the content box and `paint_subtree` walks it.
        // Without this subscribing read the switch would freeze at the initial
        // tab (the `children()` gate flips, but no re-solve places the new body).
        let _track = self.selected.get();
        // Subscribing read — a tear (`detached` push in the drop handler)
        // marks the panel LAYOUT-dirty so the NEXT pass re-solves and stamps
        // the torn body onto its float rect (the same reactive-edge
        // discipline as the `selected` read above).
        let detached = self.detached.get();
        let active_id = self.active_body_id();
        // Nothing to place: no body at all. (A panel whose every tab is closed
        // still PLACES its bodies — hidden — or they would stay in flow.)
        if self.bodies.ids().is_empty() {
            return None;
        }

        // The active body's solved size (paired by id from `solved_children`;
        // floats are stamped at the deterministic float rect regardless of
        // their solved size). Missing entry / no active body → zero-area,
        // which trips the positive-size guard below and returns
        // `own_size: None`.
        let body_size = active_id
            .and_then(|id| {
                solved_children
                    .iter()
                    .find(|child| child.id == id)
                    .map(|child| child.size)
            })
            .unwrap_or(Size {
                width: 0.0,
                height: 0.0,
            });

        // The reserved bar band: a horizontal bar (Top/Bottom) reserves HEIGHT;
        // a vertical rail (Leading/Trailing) reserves WIDTH.
        let horizontal_bar = matches!(self.position, TabPosition::Top | TabPosition::Bottom);
        let bar_w = if horizontal_bar {
            0.0
        } else {
            self.bar_thickness(cascade, font)
        };
        let bar_h = if horizontal_bar {
            self.bar_thickness(cascade, font)
        } else {
            0.0
        };
        // Subscribing read (mirrors `detached` above): closing a tab shrinks
        // the strip's natural extent, which feeds the hugging footprint floor
        // below — a `closed.update(..)` must re-run this LAYOUT pass, not just
        // repaint.
        let closed = self.closed.get();
        // The hugging footprint may never be narrower (Top/Bottom) or shorter
        // (Leading/Trailing) than the panel's OWN header strip — otherwise the strip
        // paints outside the box and its overflow is un-hit-testable
        // (`handle` gates on `geometry_bounds`). Chip task_a9682f5c.
        let strip_extent = self.strip_natural_main_extent(cascade, font, &closed, &detached);

        // Derive the panel's OWN footprint: `body + bar band` on an axis the
        // caller did NOT size explicitly; the SOLVED box (which already honors
        // the declaration) on an axis the caller DID size. Guarded finite +
        // non-negative.
        // A panel that FILLS its parent (`.fill()`: it grows along the
        // parent's main axis and stretches across it) is sized by the solve on
        // both axes, exactly as a declared extent is: deriving its footprint
        // from a body that itself fills would add the bar band to a box the
        // body already took whole, and push the body past the panel.
        let sizing = openapp_widget::Sizable::sizing(self);
        let fills = sizing.flex_grow.is_some_and(|grow| grow > 0.0);
        let declared_w = sizing.width.is_some() || fills;
        let declared_h = sizing.height.is_some() || fills;
        // A body that has not solved to a positive area contributes NOTHING to
        // the footprint — but it cannot take the panel's OWN chrome away: the
        // strip along the bar axis and the bar band across it are content the
        // panel always has (w3-01 item 8). Before this the whole pin was
        // dropped when the body was zero-area, so a panel whose tabs hold
        // empty bodies solved to `0 × 0` and painted NOTHING — strip included.
        let body_positive = body_size.width > 0.0
            && body_size.height > 0.0
            && body_size.width.is_finite()
            && body_size.height.is_finite();
        let body = if body_positive {
            body_size
        } else {
            Size {
                width: 0.0,
                height: 0.0,
            }
        };
        let own_w = if declared_w {
            own_solved_size.width
        } else {
            let floor = if horizontal_bar { strip_extent } else { 0.0 };
            (body.width + bar_w).max(floor).max(0.0)
        };
        let own_h = if declared_h {
            own_solved_size.height
        } else {
            let floor = if horizontal_bar { 0.0 } else { strip_extent };
            (body.height + bar_h).max(floor).max(0.0)
        };
        // A panel with no displayable tab at all (every tab closed or torn out)
        // has no chrome either — it pins nothing and keeps the solved box.
        let own_size = if own_w.is_finite() && own_h.is_finite() && own_w > 0.0 && own_h > 0.0 {
            Some(Size {
                width: own_w,
                height: own_h,
            })
        } else {
            None
        };

        // The frame the body is deflated within: the DERIVED own size when the
        // body CONTRIBUTED to it (so the body fills the panel MINUS the bar
        // band). When it did not — a genuinely empty body, or one the solve has
        // not reached yet — the frame stays the SOLVED box, so the body keeps
        // the whole budget the solve gave the panel and the next pass can grow
        // into it. The two can only disagree while the body is zero-area, i.e.
        // while it has nothing to paint, so no body is ever placed outside the
        // footprint this same pass pinned.
        let frame = if body_positive {
            own_size.unwrap_or(own_solved_size)
        } else {
            own_solved_size
        };

        // Publish the tear-off frame at PLACEMENT time, not first-paint. The
        // drop walk's `can_accept` evaluates `in_bar_band` at DROP time,
        // which can fire after layout but before any paint — with the cell
        // still `Size::ZERO` the Top-band test degenerates
        // (`pos.y < min(BAR, 0.0)` is always false) and a release ON the bar
        // band wrongly detaches (the `tear_release_on_bar_band_is_noop`
        // witness). `paint` re-publishes the same geometry each frame; a
        // plain `Cell` write carries no signal edge, so this is
        // layout-write-safe.

        // Deflate the content box by the reserved bar band per position. The
        // placement is parent-local (panel's own (0,0)).
        let content_rect = match self.position {
            TabPosition::Top => openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    0.0,
                    self.bar_thickness(cascade, font).min(frame.height),
                ),
                size: Size {
                    width: frame.width,
                    height: (frame.height - self.bar_thickness(cascade, font)).max(0.0),
                },
            },
            TabPosition::Bottom => openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                size: Size {
                    width: frame.width,
                    height: (frame.height - self.bar_thickness(cascade, font)).max(0.0),
                },
            },
            TabPosition::Leading => openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    self.bar_thickness(cascade, font).min(frame.width),
                    0.0,
                ),
                size: Size {
                    width: (frame.width - self.bar_thickness(cascade, font)).max(0.0),
                    height: frame.height,
                },
            },
            TabPosition::Trailing => openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                size: Size {
                    width: (frame.width - self.bar_thickness(cascade, font)).max(0.0),
                    height: frame.height,
                },
            },
        };
        // w5-105b — the frame is laid out for a left-to-right window, from
        // the left of the solved box (a Leading rail on the left); in a
        // right-to-left window every placement stands at its mirror about the
        // solved box — where the bar and its headers stand
        // (`tab_geometry` resolves the rail's edge, `prepare_geometry`
        // mirrors the headers). A panel whose frame is narrower than the
        // solved box (a hugging panel the solve stretched) thereby starts at
        // the box's start in either direction.
        let solved_bounds = Rect {
            origin: Point::ZERO,
            size: own_solved_size,
        };
        let place = |rect: Rect<Local>| direction.visual(solved_bounds, rect);
        let content_rect = place(content_rect);
        // Assemble: the active body at the content box (when displayable) +
        // one float placement per torn-out body in detach (cascade) order —
        // parallel to the `children()` emit order, so the float that paints
        // LAST also sits at the deepest cascade slot.
        let mut children: Vec<openapp_widget::StructuralChildPlacement> = Vec::new();
        if let Some(id) = active_id {
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id,
                content_rect,
                false,
            ));
        }
        // w3-32 — every other docked body (inactive or closed) is placed
        // HIDDEN at the content box: mounted, reported, laid out, and out of
        // sight for paint, hit-test, accessibility and focus.
        for (idx, &id) in self.bodies.ids().iter().enumerate() {
            let floating = self
                .tabs
                .get(idx)
                .is_some_and(|(value, _)| detached.contains(value));
            if Some(id) != active_id && !floating {
                children.push(openapp_widget::StructuralChildPlacement::visual(
                    id,
                    content_rect,
                    true,
                ));
            }
        }
        for (order, value) in detached.iter().enumerate() {
            if let Some(idx) = self.tabs.iter().position(|(v, _)| v == value) {
                if let Some(fid) = self.bodies.ids().get(idx).copied() {
                    children.push(openapp_widget::StructuralChildPlacement::visual(
                        fid,
                        place(tear_float_rect(
                            Rect {
                                origin: Point::ZERO,
                                size: frame,
                            },
                            order,
                        )),
                        false,
                    ));
                }
            }
        }
        if children.is_empty() {
            return None;
        }
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(own_size))
    }

    /// TabPanel consents to keyboard activation — Arrow/Home/End/Space/Enter on
    /// a focused panel drive the runtime's activation transition AND reach
    /// [`Widget::handle`]'s KeyDown arm (the roving selection move). Same
    /// activation-consent contract as [`crate::Button`] / [`crate::Checkbox`] /
    /// `RadioGroup` (radio.rs:751).
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// **`AxRole::TabList` container, NS-tier.** Built by
    /// `crate::collection_a11y::container_node`: `no` name (a declared
    /// `.accessibility_label(..)` is folded by the runtime), never `selected` —
    /// the active tab is the one `Tab` item ([`Self::accessibility_items`])
    /// carrying `selected`. Published unconditionally: a `TabPanel` is always a
    /// `TabList`.
    //
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(crate::collection_a11y::container_node(
            AxRole::TabList,
            None,
        ))
    }

    /// **container-item-nodes (a11y-airtight) — per-tab `Tab` children BY
    /// DEFAULT.** Each LIVE (on-bar) tab publishes as a `Tab` node carrying the
    /// live active-tab verdict + its 1-based position among the visible tabs, so
    /// a VoiceOver user enumerates the tab strip, hears which is active + "2 of
    /// 3", and presses one to switch — the developer writes ZERO a11y code
    /// (the item name is the tab's label). OFF-BAR tabs (closed / detached —
    /// their headers have left the strip) are EXCLUDED, exactly as they are from
    /// the painted strip + every selection path.
    ///
    /// - `total` = the count of live (non-off-bar) tabs.
    /// - `position` = the tab's 0-based index AMONG the live tabs (its strip
    ///   ordinal), so the stamped `position_in_set` matches what the AT sees.
    /// - `key` = the tab's ORIGINAL declaration index (a stable identity that
    ///   survives a sibling close; `Self::select` itself no-ops an off-bar
    ///   target), reused by the inbound routing.
    ///
    /// Peeked (non-subscribing); the paint-side `selected.get()` (+ the
    /// `closed`/`detached` subscriptions) own the republish edge, so a selection
    /// change OR a tab close republishes the strip items.
    ///
    /// **GEOMETRY.** Each tab's [`openapp_a11y::AxItem::rect`] is its OWN
    /// painted header — the the prepared header vector slot `paint` laid out along
    /// the bar (label-width + padding + the close affordance) and `handle`
    /// hit-tests — folded to widget-local by
    /// `crate::collection_a11y::item_rect_local`. Off-bar (closed / detached)
    /// tabs keep an index-parity ZERO slot in that cache and are excluded here
    /// anyway; the fold's degenerate guard is the belt-and-braces. Without the
    /// rect every tab node is an `NSRect::ZERO` element the macOS accessibility
    /// cursor skips and Voice Control cannot click.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let _ = self.selected.get();
        let selected_idx = self.selected_index();
        let _ = self.closed.get();
        let _ = self.detached.get();
        let keys = self.item_keys();
        let frame = self.geometry_bounds.peek().unwrap_or_default();
        let geometry = self.prepared_geometry.peek();
        let items = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.is_off_bar_index(*index))
            .filter_map(|(index, (_value, label))| {
                let name = label.get();
                let node = crate::collection_a11y::item_node_full(
                    openapp_a11y::AxRole::Tab,
                    (!name.is_empty()).then_some(name),
                    selected_idx == Some(index),
                    None,
                    None,
                );
                let rect = geometry
                    .as_ref()
                    .and_then(|geometry| geometry.headers.get(index))
                    .and_then(|band| {
                        crate::collection_a11y::item_rect_local(
                            frame,
                            self.geometry_bounds.to_committed_visual_rect(*band),
                        )
                    });
                openapp_widget::ax_item(&keys, &self.header_keys[index], node, rect)
            });
        Some(openapp_widget::ax_items(&keys, items))
    }

    /// Drain the inline `InlineChildBuf` into the per-window arena. Each body is
    /// run through [`WidgetArena::insert_dyn`] (which recursively registers the
    /// body's own children), pushing each minted id onto `Self::bodies` in
    /// DECLARATION ORDER (parallel to `Self::tabs`) — ALL bodies registered →
    /// arena-resident. Mirrors `Stack::register_children` (stack.rs:255).
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.bodies.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        if let Some(index) = self.bodies.forget(id) {
            self.tabs.remove(index);
            self.header_keys.remove(index);
        }
    }

    /// Tear-off drag origination: register the payload
    /// snapshot the runtime's MouseDown→`DragEvent::Start` threshold-cross
    /// arm invokes. The snapshot reads the `TearState::armed` cell (written
    /// by `handle`'s `MouseDown` arm — the documented `DragSource` state
    /// convention) rather than resolving from the press position, so it is
    /// coordinate-space-independent. Registered ONLY when
    /// [`Self::detachable`] is set — a plain `TabPanel` stays entirely off
    /// the drag substrate.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.item_host(openapp_widget::ItemHost::new(
            &self.items,
            |view: &Self| Rc::new(view.item_keys()) as Rc<dyn openapp_widget::RowKeys<usize>>,
            |view: &Self, _| openapp_widget::ItemGeometry::rects(view.item_rects()),
        ));

        {
            if self.detachable {
                let token = self.tear_token;
                let position = self.position;
                let detached = self.detached.clone();
                let closed = self.closed.clone();
                let selected = self.selected.clone();
                let detached_event = Rc::clone(&self.detached_event);
                let tear = Rc::clone(&self.tear);
                let on_drop: Rc<dyn Fn(TabTearPayload<T>, Point<Local>)> =
                    Rc::new(move |payload: TabTearPayload<T>, _pos: Point<Local>| {
                        // Mirrors `DropTarget::on_drop` below: same-panel gate +
                        // armed-value gate, then the shared tear mutation.
                        if payload.panel != token {
                            return;
                        }
                        let Some(value) = payload.value else {
                            return;
                        };
                        perform_detach(
                            &value,
                            &tear,
                            detached.clone(),
                            closed.clone(),
                            selected.clone(),
                            &detached_event,
                        );
                    });
                // Mirrors `DropTarget::can_accept` below: own-panel payloads with an
                // armed value, released OUTSIDE the bar band (the tear zone). The
                // erased form downcasts `&dyn Any → &TabTearPayload<T>` first (the
                // arena registry's mandated shape, `arena.rs:1047`).
                let tear_zone = Rc::clone(&self.tear);
                let can_accept: Rc<dyn Fn(&TabTearPayload<T>, Point<Local>) -> bool> =
                    Rc::new(move |p: &TabTearPayload<T>, pos: Point<Local>| {
                        {
                            p.panel == token
                                && p.value.is_some()
                                && !in_bar_band(
                                    BarEdge::of(
                                        position,
                                        tear_zone
                                            .frame
                                            .direction()
                                            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                                    ),
                                    tear_zone
                                        .frame
                                        .local_peek()
                                        .map(|bounds| bounds.size)
                                        .unwrap_or_default(),
                                    pos,
                                    tear_zone.bar_thickness(position),
                                )
                        }
                    });
                // No drag-hover highlight on a tab strip: no hover signal declared.
                mount.drop_target(
                    openapp_widget::DropDecl::new(move |payload: TabTearPayload<T>, pos| {
                        on_drop(payload, pos)
                    })
                    .resolve(move |payload, pos| {
                        can_accept(payload, pos).then_some(openapp_widget::DropPlacement::Accept)
                    }),
                );
            }
        }
        {
            if self.detachable {
                let token = self.tear_token;
                let tear = Rc::clone(&self.tear);
                mount.drag_source(
                    openapp_widget::DragSourceDecl::new(move |_press_pos_local: Point<Local>| {
                        // Threshold-cross: the press is now a tear drag (see
                        // `TearState::promoted`).
                        tear.promoted.set(true);
                        TabTearPayload {
                            panel: token,
                            value: tear.armed.borrow().clone(),
                        }
                    })
                    .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
                );
            }
        }
    }
}

// ── Trait conformance: the panel IS the tear drag source + tear drop target ──
//
// The arena registration above (`mount` /
// `mount`) is the MECHANISM the production drag dispatch
// drives; these trait impls declare the typed `DragSource` (associated
// `type Payload = TabTearPayload<T>`) / `DropTarget<TabTearPayload<T>>`
// contract on `TabPanel<T>` (the dock discipline, `dock/mod.rs:761`). They
// share the exact mutation the registered closures perform
// (`perform_detach`).
