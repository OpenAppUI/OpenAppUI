//! [`Sidebar`] — collapsible side panel with optional drag-resize handle.
//!
//! # Surface
//!
//! - [`Sidebar`] — the builder and widget body.
//! - [`SidebarPosition`] — the logical edge it attaches to (`Leading` or
//!   `Trailing`, resolved against the window's text direction).
//! - [`sidebar`] — the free-function shorthand.
//!
//! # Show and hide
//!
//! Toggling `visible` animates the rendered width between collapsed (`0`) and
//! the clamped target width, timed by the `ExpandCollapse` motion role of the
//! cascade's `MotionScale`. The widget always calls
//! [`openapp_widget::animation::Animated::animate_to`]; when the user asks the
//! OS for reduced motion, that call snaps instead of animating, so the
//! reduce-motion rule lives in one place and the Sidebar never branches on it.
//!
//! The inner content is laid out at the target width once, and the paint clip
//! follows the animated width, so the content slides in rather than reflowing
//! on every frame.
//!
//! # Drag-resize
//!
//! With [`Sidebar::resizable`] on, a press within the handle's hit band on the
//! sidebar's inner edge starts a drag; each move writes the caller-owned
//! width signal ([`Sidebar::resizable_width`]), clamped to
//! [`Sidebar::resizable_width_range`], and snaps the animated width to it, so
//! a drag cancels any running show/hide animation.
//!
//! # Width clamping
//!
//! The caller owns the width signal and may write any value to it; the
//! widget clamps on every read (the visible toggle, the drag, and the first
//! paint), so the rendered width always stays within the range.
//! [`Sidebar::resizable_width_range`] panics on an inverted or invalid range,
//! at the call that wrote it.

use openapp_widget::ChildSlot;
use std::cell::Cell;
use std::cell::RefCell;
use std::time::Duration;

use openapp_geo::space::{Local, Point as SpacePoint};
use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::{CursorIcon, EventResult, UiEvent};
use openapp_signals::Signal;
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::animation::{motion_animated, Animated};
use openapp_widget::{EventCtx, MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena};

// ─────────────────────────────────────────────────────────────────────────
// Constants
// ─────────────────────────────────────────────────────────────────────────

/// Default expanded width, in logical pixels.
const DEFAULT_WIDTH: f32 = 240.0;

/// Width of the rendered resize-handle indicator in logical pixels.
/// The handle's HIT AREA is wider ([`SPLIT_HANDLE_HIT_HALF_WIDTH`] on each
/// side of the boundary) for usability.
const HANDLE_VISUAL_WIDTH: f32 = 4.0;

// The resize handle's hit band is the splitter's: a press within
// `SPLIT_HANDLE_HIT_HALF_WIDTH` of the boundary (along the axis perpendicular
// to the sidebar's edge) starts a drag.
use crate::Orientation;

use crate::splitter::{
    divider_cursor, divider_pointer, nearest_divider, DividerStart, SPLIT_HANDLE_HIT_HALF_WIDTH,
};

// ─────────────────────────────────────────────────────────────────────────
// SidebarPosition
// ─────────────────────────────────────────────────────────────────────────

/// Which edge of the parent container the sidebar attaches to.
///
/// The enum is `#[non_exhaustive]`: a `match` in user code needs a
/// `_ => { ... }` arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SidebarPosition {
    /// Sidebar attaches to the parent's LEADING edge — the left in a
    /// left-to-right window, the right in a right-to-left one; resize handle
    /// (when [`Sidebar::resizable`] is `true`)
    /// lives on the sidebar's trailing edge (the boundary between sidebar
    /// and content).
    Leading,
    /// Sidebar attaches to the parent's TRAILING edge; resize handle lives
    /// on the sidebar's leading edge (mirrored geometry from `Leading`).
    Trailing,
}

/// The physical side a sidebar stands on once its logical
/// [`SidebarPosition`] is resolved against the window's direction. Every
/// placement, ink and pick of the sidebar reads
/// this, never the position directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarSide {
    Left,
    Right,
}

impl SidebarSide {
    /// The side a sidebar at `position` stands on in a window of
    /// `direction`: the leading edge is the window's start.
    fn of(position: SidebarPosition, direction: openapp_geo::LayoutDirection) -> Self {
        let leading = matches!(position, SidebarPosition::Leading);
        if leading == crate::mirror::start_is_left(direction) {
            Self::Left
        } else {
            Self::Right
        }
    }

    /// The parent's edge the sidebar attaches to.
    fn edge(self) -> openapp_geo::RectEdge {
        match self {
            Self::Left => openapp_geo::RectEdge::Left,
            Self::Right => openapp_geo::RectEdge::Right,
        }
    }

    /// The sidebar's own edge facing the content (where the handle lives).
    fn inner_edge(self) -> openapp_geo::RectEdge {
        match self {
            Self::Left => openapp_geo::RectEdge::Right,
            Self::Right => openapp_geo::RectEdge::Left,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Sidebar
// ─────────────────────────────────────────────────────────────────────────

/// Collapsible side panel with an optional drag-resize handle.
///
/// The builder surface is `new` / `visible` / `resizable_width` /
/// `resizable_width_range` / `resizable` / `position`, plus the
/// `SidebarPosition` enum. Internally owns an `Animated<f32>` that
/// interpolates the rendered sidebar width between
/// collapsed (`0`) and expanded (`width` signal value) on `visible`
/// toggle.
///
/// # Defaults
///
/// - `visible`: `Signal::new(true)` (sidebar starts expanded).
/// - `width`: `Signal::new(240.0)`.
/// - resize range: `0.0..=f32::INFINITY` (no upper bound).
/// - `resizable`: `false` (drag handle hidden + inert).
/// - `position`: [`SidebarPosition::Leading`].
/// - the show / hide timing: the `ExpandCollapse` motion role of the
///   cascade's `MotionScale`.
///
/// # Construction-time panic
///
/// [`Sidebar::resizable_width_range`] panics at the call when the bounds are
/// inverted (`min > max`) or invalid. This is a programmer error — the bounds
/// are nonsensical — not user-input shape.
///
/// # Examples
///
/// ```ignore
/// use openapp_widgets::{sidebar, column, Text, SidebarPosition};
/// use openapp_signals::Signal;
///
/// let visible = Signal::new(true);
/// let _sb = sidebar(column().child(Text::new("hello")))
///     .visible(visible)
///     .resizable_width_range(120.0..=400.0)
///     .resizable(true)
///     .position(SidebarPosition::Leading);
/// ```
pub struct Sidebar<W: Widget> {
    geometry_bounds: openapp_widget::GeometryBounds,
    /// styleable-adoption family 4 — the pane's ONE style storage, resolved
    /// over [`openapp_style::defaults::sidebar_slots`].
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: MaybeSignal<bool>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    content: ChildSlot<W>,

    /// Registered [`WidgetId`] of [`Self::content`] after the first
    /// [`Widget::register_children`] call has migrated it into the
    /// per-window arena. `None` pre-registration; `Some(id)` post-
    /// registration.
    ///
    /// Populated atomically in
    /// `register_children`. Exposed to the runtime's `paint_subtree`
    /// walk via [`Widget::children(out)`] which pushes this id when
    /// `Some`. The runtime's `WidgetBounds` map binds the content's
    /// rect via the Sidebar's [`Widget::__lay_out_children`]
    /// override.
    ///
    /// **Idempotency invariant.** Once `Some(_)`, this field stays
    /// `Some(_)` for the widget's remaining lifetime. The early-return
    /// guard in `register_children` (`if self.content.id().is_some()
    /// { return; }`) prevents a hypothetical future double-call from
    /// the runtime (e.g., a rebuild-and-reinsert path) from
    /// double-registering the content — the second call observes
    /// `Some(_)` and skips.

    /// Reactive visibility flag. `false` animates width to `0`; `true`
    /// animates to the (clamped) `width` signal value.
    visible: openapp_signals::SignalBinding<bool>,

    /// Reactive target width when visible. User-owned; the widget
    /// reads-then-clamps to `[min_width, max_width]` on every target
    /// computation.
    width: openapp_signals::SignalBinding<f32>,

    /// Inclusive lower bound on rendered width.
    min_width: f32,

    /// Inclusive upper bound on rendered width. May be `f32::INFINITY`
    /// (the default — no upper bound).
    max_width: f32,

    /// Whether the resize handle is rendered + interactive.
    resizable: bool,

    /// Which edge the sidebar attaches to (drives the resize handle's
    /// position via [`Pitfall 7`] mirrored geometry).
    position: SidebarPosition,

    /// The window direction captured during geometry preparation, for the
    /// resize-handle pick and cursor (the Splitter idiom).

    /// The motion scale of the cascade this widget sits in,
    /// stamped on the layout pass; its transitions read their role from it
    /// (`openapp_style::defaults::motion`). Reduce motion arrives as the
    /// `instant` scale.
    motion: std::cell::Cell<openapp_style::MotionScale>,

    /// Internal `Animated<f32>` that drives the per-frame rendered
    /// width. Lazy-initialized on first paint via the `RefCell` slot
    /// because [`animated()`] requires the active animation scope —
    /// constructing it at builder time would fail outside any
    /// scope (the animation leak-detection invariant).
    ///
    /// **Invariant.** Once initialized, the slot is `Some(_)` for the
    /// widget's remaining lifetime. The first `paint` / `layout` /
    /// `handle` call on the widget triggers the lazy init via
    /// [`Sidebar::ensure_animated`].
    animated_width: RefCell<Option<Animated<f32>>>,

    /// The clamped target width the animation was last driven toward by
    /// [`Widget::structural_placement`] (the connected-path animation
    /// driver — the sidebar counterpart of DisclosureGroup's
    /// `prior_expanded` diff). `structural_placement` re-runs on EVERY
    /// per-tick animation-value re-solve; re-calling `animate_to(target)`
    /// each time would reset the easing's elapsed counter every frame and
    /// the animation would never progress. Diffing against this cell
    /// re-arms the animation only when the TARGET actually changed
    /// (a `visible`/`width` write), never on the tween's own re-solves.
    /// `None` until the first connected solve.
    prior_anim_target: Cell<Option<f32>>,

    /// In-flight resize drag, when `resizable(true)` and the user is
    /// holding the handle. `None` between drags.
    ///
    /// **One-state.** A `Signal`: entering AND leaving a drag both go
    /// through `Signal::set`, which enqueues onto the signals runtime's
    /// dirty-signals queue. [`Renderable::layout`] reads it via
    /// `Signal::get` (subscribing the widget), so both drag edges
    /// schedule a repaint through the framework's OWN one-state path —
    /// no `request_repaint` needed.
    ///
    /// `Signal<T>` is `&self`-safe (interior mutability into the signals
    /// runtime registry) so `Widget::handle(&self, ...)`
    /// mutates without `&mut self`.
    drag_state: Signal<Option<crate::splitter::DividerDrag<f32>>>,

    /// **The staged content rect (test-support only).** The content child's
    /// parent-local rect (the documented "target-width layout + animated
    /// clip" rect — on the left side at `x=0` / the right side at `x=(parent_w−content_w).max(0)`,
    /// size `content_width × parent_height`). `structural_placement` derives
    /// the content rect from the SOLVED box, so production never reads this
    /// cell; it exists ONLY as the substrate corpus's poison target
    /// (`__poison_pending_for_test`).
    #[cfg(any(test, feature = "__test-support"))]
    pending_content_rect: Cell<Option<openapp_geo::space::Rect<Local>>>,
}

impl<W: Widget> Sidebar<W> {
    fn handle_at(&self, local_pos: SpacePoint<Local>) -> bool {
        let Some(bounds) = self.geometry_bounds.peek() else {
            return false;
        };
        let side = SidebarSide::of(
            self.position,
            self.geometry_bounds
                .direction()
                .expect("Sidebar geometry direction must be published"),
        );
        let width = sidebar_region(bounds, self.current_rendered_width(), side)
            .size
            .width;
        if width <= 0.0 {
            return false;
        }
        let edge = match side {
            SidebarSide::Left => width,
            SidebarSide::Right => bounds.size.width - width,
        };
        nearest_divider(local_pos.x, &[edge], SPLIT_HANDLE_HIT_HALF_WIDTH).is_some()
    }

    /// Construct a Sidebar with the given content widget.
    ///
    /// Defaults match the [`Sidebar`] doc-comment enumeration. The
    /// builder methods chain via `.visible(...)` /
    /// `.resizable_width(...)` / `.resizable_width_range(...)` /
    /// `.resizable(...)` / `.position(...)` (all return `Self` by value;
    /// [`Sidebar::resizable_width_range`] refuses invalid bounds at the call).
    pub fn new(content: W) -> Self {
        let content = ChildSlot::adopt(content);
        Self {
            geometry_bounds: Default::default(),
            slots: StyleSlots::default(),
            is_disabled: MaybeSignal::value(false),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            // P3.2.1 (D1 BINDING): pre-registration the user-supplied content
            // lives inline as `Some(_)` so [`Widget::register_children`] can
            // `take()` it out and move it into the per-window arena via
            // `arena.insert_dyn`; with a live build cx it is already resident
            // and this slot is `None`. The constructor's user-facing signature
            // (`Sidebar::new(content: W)`) is unchanged.
            content,
            // P3.2.1 (D1 BINDING): minted by `register_children` on the first
            // insertion into a `WidgetArena` (the value-box fallback), or at
            // CONSTRUCTION via the ambient cx. Stays `None` for Sidebars that
            // never enter an arena (e.g., the __test-support `sidebar_goldens.rs`
            // direct-paint harness with no build cx).
            // Allocate the `Signal<bool>` lazily — `Signal::new`
            // requires the active scope. The default is visible
            // (`true`); we encode that by lazy-initializing on first
            // call to any builder method or paint pass. Simplification:
            // the user calls `.visible(...)` / `.width(...)` inside the
            // app's build closure (`WidgetApp::new(|| ...)`), where a
            // scope is active, OR constructs the Sidebar in that scope.
            //
            // Note (Pitfall 9): the `Signal<bool>` / `Signal<f32>`
            // values are allocated at builder-call time inside the
            // active scope. If the user wraps `Sidebar::new(...)` in
            // a reactive scope that rebuilds on every signal write,
            // the signals reset; document this in rustdoc and refer
            // users to allocate the signals OUTSIDE the rebuild loop
            // (the canonical Phase-3 pattern — owning state lives in
            // the app's `main()` scope, not in a per-frame body).
            visible: Signal::new(true).into(),
            width: Signal::new(DEFAULT_WIDTH).into(),
            min_width: 0.0,
            max_width: f32::INFINITY,
            resizable: false,
            position: SidebarPosition::Leading,
            motion: std::cell::Cell::new(openapp_style::MotionScale::baseline()),
            animated_width: RefCell::new(None),
            prior_anim_target: Cell::new(None),
            drag_state: Signal::new(None),
            #[cfg(any(test, feature = "__test-support"))]
            pending_content_rect: Cell::new(None),
            // P3.7.7 — default `None` ⇒ Widget::accessibility() returns
            // None (opt-in shape mirroring Button + Divider).
        }
    }

    /// Set the reactive visibility flag. `false` animates the sidebar
    /// width to `0`; `true` animates back to the (clamped) `width`
    /// signal value.
    ///
    /// The visible-toggle handler reads the active
    /// `AccessibilityPreferences::reduce_motion` at the moment of
    /// toggle (through the animation's own gate) — NOT via subscription.
    /// A `reduce_motion` change mid-animation does NOT retarget the
    /// in-flight animation.
    pub fn visible(mut self, visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self {
        let visible = visible.into();

        self.visible = visible;
        self
    }

    /// Set the reactive target width signal of the INNER content panel —
    /// the drag-resizable grey content region inside the Sidebar frame. The
    /// user-owned signal MAY hold unclamped values; the widget always
    /// reads-then-clamps to the [`Self::resizable_width_range`].
    ///
    /// **Distinct from the inherited [`Sizable::width`](openapp_widget::Sizable::width).**
    /// `resizable_width` drives the INNER content target-width (what the resize
    /// handle mutates); the inherited `.width(Dimension)` sets the OUTER
    /// structural frame box. They are complementary axes, NOT aliases — see the
    /// `impl Sizable for Sidebar` doc.
    pub fn resizable_width(
        mut self,
        width: impl Into<openapp_signals::SignalBinding<f32>>,
    ) -> Self {
        let width = width.into();

        self.width = width;
        self
    }

    /// Set the inclusive `min..=max` range the rendered width is clamped to
    /// (default `0.0..=f32::INFINITY`; an `f32::INFINITY` end has no upper
    /// bound). The pair is one call, so no builder order can matter, and it
    /// is validated HERE.
    ///
    /// # Panics
    ///
    /// When `min` is not finite or is negative, when `max` is NaN, or when
    /// `min > max` — inverted or invalid bounds are a programmer error, refused
    /// at the call that wrote them.
    pub fn resizable_width_range(mut self, range: std::ops::RangeInclusive<f32>) -> Self {
        let (min, max) = range.into_inner();
        assert!(
            min.is_finite() && min >= 0.0 && !max.is_nan() && max >= min,
            "Sidebar::resizable_width_range({min}..={max}): require a finite non-negative min <= max"
        );
        self.min_width = min;
        self.max_width = max;
        self
    }

    /// Disable the pane: the runtime dims it and its content in
    /// one layer, and the content takes no input. Accepts a static value or a
    /// signal.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Toggle the drag-resize handle on (the trailing edge of the
    /// sidebar; mirrored by `position`). Default `false` — the
    /// handle is hidden + inert.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Set the sidebar's edge-attachment.
    pub fn position(mut self, pos: SidebarPosition) -> Self {
        self.position = pos;
        self
    }
}

/// Free-function shorthand — equivalent to [`Sidebar::new`].
///
/// Matches the rest of the `openapp-widgets` convention
/// (`button(...)`, `container()`, `column()`, `row()`, ...).
pub fn sidebar<W: Widget>(content: W) -> Sidebar<W> {
    Sidebar::new(content)
}

impl<W: Widget> Sidebar<W> {
    /// Lazy-initialize the internal `Animated<f32>` if it has not yet
    /// been constructed. Idempotent — subsequent calls observe the
    /// existing instance.
    ///
    /// **Why lazy.** [`animated()`] requires the active animation
    /// scope, but `Sidebar::new` is called from the user's builder body —
    /// which may or may not be inside one. The
    /// lazy hook defers the `animated()` call until the first
    /// paint/layout/handle invocation, which the runtime always
    /// drives inside its animation scope.
    ///
    /// **Seed value.** The animation starts at the clamped initial
    /// target — `width.peek().clamp(min, max)` if `visible.peek() ==
    /// true`, otherwise `0.0`. Per the `animated()` semantics, the
    /// new `Animated<f32>` reports `is_animating() == false` until
    /// the first `animate_to` call, so the first paint renders at
    /// the seeded width without an intermediate `0.0 → target`
    /// transition.
    fn ensure_animated(&self) {
        if self.animated_width.borrow().is_some() {
            return;
        }
        let initial_target = if self.visible.peek() {
            openapp_geo::finitize_for_clamp(self.width.peek(), self.min_width)
                .clamp(self.min_width, self.max_width)
        } else {
            0.0
        };
        let anim = motion_animated::<f32>(initial_target);
        *self.animated_width.borrow_mut() = Some(anim);
    }

    /// The rail's show / hide timing: the `ExpandCollapse`
    /// motion role of the stamped scale.
    fn expand_motion(&self) -> (Duration, openapp_style::MotionEasing) {
        openapp_style::defaults::motion(
            &self.motion.get(),
            openapp_style::defaults::MotionRole::ExpandCollapse,
        )
    }

    /// Read the current rendered width — what the paint pass uses to
    /// size the sidebar's clip + content origin.
    ///
    /// Always lazy-initializes the `Animated<f32>` if it hasn't been
    /// yet. Returns `0.0` defensively if for some reason the lazy
    /// init couldn't run (e.g. called outside any scope — should not
    /// happen on the production path, but the defensive default
    /// avoids a panic on `unwrap`).
    fn current_rendered_width(&self) -> f32 {
        self.ensure_animated();
        match self.animated_width.borrow().as_ref() {
            // `.get()`, NOT `.peek()` (connected-path animation re-home,
            // 2026-07-07 — the DisclosureGroup Phase 5.8 Fix A idiom,
            // disclosure_group.rs:1202): now that `structural_placement`
            // actually ARMS the animation, this value changes every
            // `advance_animations` tick, and each caller must subscribe
            // under whatever tracking guard is active — `paint()` gets a
            // PaintOnly edge, `layout_style()` a LayoutAffecting edge —
            // so a tick re-solves/repaints instead of being idle-skipped.
            // From `handle()` / test hooks no tracking scope is active
            // and the `.get()` registers nothing (harmless).
            Some(anim) => anim.value_signal().get(),
            None => 0.0,
        }
    }

    /// Compute the clamped target width given the current `visible` +
    /// `width` signal values via `.peek()` (no subscription).
    /// Centralizes the three clamp sites.
    ///
    /// `cfg(any(test, feature = "__test-support"))`-gated because the
    /// production [`Renderable::layout`] path inlines the same
    /// computation but uses `.get()` (which subscribes); exposing
    /// the `.peek`-only helper to non-test code would invite
    /// consumers to bypass the subscription seam.
    #[cfg(any(test, feature = "__test-support"))]
    fn compute_target_width(&self) -> f32 {
        if self.visible.peek() {
            openapp_geo::finitize_for_clamp(self.width.peek(), self.min_width)
                .clamp(self.min_width, self.max_width)
        } else {
            0.0
        }
    }

    /// Drive the `Animated<f32>` toward the computed target. Used
    /// only by the __test-support hook
    /// [`Sidebar::__p3_11_drive_animation_to_target`]; the CONNECTED
    /// production path drives the animation from
    /// [`Widget::structural_placement`] ([`Renderable::layout`] retains a parallel copy that only the
    /// no-hook childless-leaf measure fallback could reach).
    ///
    /// **Reduce-motion is honored at the producer.**
    /// [`Animated::animate_to`] internally checks
    /// `AccessibilityPreferences::signal().peek().reduce_motion`
    /// and short-circuits to `snap_to` when set; the Sidebar does NOT
    /// branch on `reduce_motion` itself. This keeps the contract at
    /// a single source-of-truth (the animation primitive).
    #[cfg(any(test, feature = "__test-support"))]
    fn drive_animation_to_target(&self) {
        self.ensure_animated();
        let target = self.compute_target_width();
        if let Some(anim) = self.animated_width.borrow().as_ref() {
            anim.animate_to_with(target, self.expand_motion());
        }
    }
}

impl<W: Widget> Renderable for Sidebar<W> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Sidebar paint contract (post-P3.2.1 D1 BINDING):
        //   1. Read the current animated width.
        //   2. Compute the sidebar's rendered rect (offset for
        //      a sidebar on the right side; at the origin on the left side).
        //   3. Paint a translucent background fill so the user binary
        //      shows a visible sidebar region against the surrounding
        //      parent.
        //   4. If `resizable`, paint the handle indicator on the
        //      trailing edge.
        //
        // **The inner content is NOT painted here.** Pre-P3.2.1 this
        // body called `self.content.paint(ctx, rendered_rect)` inline
        // wrapped in a `save()` / `clip_rect()` / `restore()`
        // envelope. P3.2.1 (D1 BINDING) removes the inline call: the
        // content is migrated into the per-window arena by
        // `register_children`, and the runtime's `paint_subtree`
        // recursion (`crates/openapp-widget/src/runtime.rs:3969-4057`)
        // reaches it via `Widget::children(out)` AFTER this body
        // returns. The content's bounds rect — set by the Sidebar's
        // `__lay_out_children` override — is already
        // `rendered_rect`-derived, so a per-paint save/clip envelope
        // is redundant (the content paints at its own bounds without
        // crossing the Sidebar boundary). Per the spec's
        // Sub-deliverable D.1 "Resolution A": drop the save/clip
        // envelope and trust the layout-pass-set bounds.
        //
        // **Why no envelope.** The runtime's `paint_subtree` calls
        // `widget.paint(ctx, rect)` on the parent FIRST then walks
        // children. If we pushed `ctx.painter.save()` /
        // `ctx.painter.clip_rect(rendered_rect)` /
        // `ctx.painter.restore()` here, the `restore()` would fire
        // BEFORE the runtime's child recursion, lifting the clip
        // before the child paints — defeating the envelope's purpose.
        // Keeping the envelope would require the Sidebar to omit its
        // own `restore()` and let the runtime pop it later, but
        // that's a layering violation (a widget should pop what it
        // pushes). Hence Resolution A: no envelope at all.
        let rendered_width = self.current_rendered_width();
        if rendered_width <= 0.0 {
            // Collapsed — no visible region. Skip the chrome paint
            // (background fill + resize handle). The runtime's
            // `paint_subtree` recursion still walks into the content
            // widget AFTER this body returns; the content's bounds
            // rect (set by `__lay_out_children`) collapses to zero
            // width when `visible.peek() == false` so its paint body
            // either short-circuits via the damage-rect intersection
            // check at `runtime.rs:3999-4001` or paints zero pixels.
            // The collapsed semantic is preserved.
            return;
        }

        // Compute the sidebar's rendered rect in window-local
        // coordinates. On the left side (`SidebarSide`) the sidebar starts at
        // bounds.origin; on the right side it ends at bounds.origin + bounds.size.width
        // (origin shifts left as `rendered_width` grows).
        let side = SidebarSide::of(self.position, ctx.direction);
        let rendered_rect = sidebar_region(bounds, rendered_width, side);

        // The pane's ground (styleable-adoption family 4): the resolved box
        // of its one slot stack over the stock pack, which NAMES the page
        // ground — a sidebar is a pane of its own, not a view onto whatever
        // cascade it sits in. (P3.3.1-fix1 read the cascaded `theme.fill`
        // and fell back to `neutral_fill` when the cascade was transparent;
        // on a fully engaged cascade that was the page ground anyway.) The
        // disabled dim is the runtime's one layer.
        let pane = openapp_style::resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &openapp_style::defaults::sidebar_slots(ctx.app_theme()),
            openapp_style::AccessibilityPreferences::default(),
            // The pane has no pointer, focus or ON state; its disabled rung is
            // the one it resolves.
            openapp_style::PseudoStates::new()
                .with_disabled(crate::pseudo_state_paint::read_pseudo_state(ctx).disabled()),
        );
        openapp_widget::paint_resolved_surface(
            ctx,
            rendered_rect,
            pane.corner_radius,
            &openapp_widget::ResolvedSurface::of(&pane, ctx.app_theme()),
        );

        // Resize handle indicator (when `resizable(true)`).
        if self.resizable {
            let handle_rect = rendered_rect
                .split_edge(side.inner_edge(), HANDLE_VISUAL_WIDTH, 0.0)
                .0;
            // The resize handle is a PART of the sidebar the user drags: THE
            // derived handle ink (card `w5-151`, WCAG 1.4.11).
            let handle_paint = Paint::Solid(openapp_style::defaults::handle(ctx.app_theme()));
            ctx.painter.fill_rect(handle_rect, &handle_paint);
        }
    }
}

/// **Sizing — two DISTINCT, complementary effective axes (AIRTIGHT SWEEP-02).**
///
/// A `Sidebar` exposes BOTH the inherited [`Sizable`](openapp_widget::Sizable)
/// builders (`.width()`/`.height()`/`.min_*()/.max_*()`, taking a
/// [`Dimension`](openapp_style::Dimension)) AND the inherent reactive
/// [`Sidebar::resizable_width`] / [`Sidebar::resizable_width_range`] builders
/// (taking a `Signal<f32>` / a `RangeInclusive<f32>`).
/// These are NOT redundant — they target DIFFERENT boxes:
///
/// * **`Sizable::width(...)` → the OUTER structural box** of the whole Sidebar
///   frame. It routes through [`Widget::layout_style`] into the connected-tree
///   reconciler's `C::StructuralContainer` arm (which honors `node_sizing`
///   per-axis — the SWEEP-01 fix), so `.width(Px(280))` sets the Sidebar node's
///   solved width to 280. With NO `.width()` call the Sidebar fills the area its
///   parent assigns (the non-root → `Auto` unpin rule).
///
/// * **`resizable_width(Signal)` → the INNER content panel's target-width**
///   — the reactive, drag-resizable grey content region inside the frame
///   ([`Sidebar::structural_placement`] reads `self.width.peek()`). This is the
///   value the resize handle mutates; the outer `.width()` does not move under
///   a drag.
///
/// So `sidebar(c).width(Px(280)).resizable_width(Signal::new(160.0))` lays out a
/// 280-px-wide frame containing a 160-px-wide resizable content panel. Pinned by
/// `tests/behav_p66_airtight_footguns.rs::
/// sidebar_outer_width_and_resizable_inner_width_are_distinct_axes`.
impl<W: Widget> openapp_widget::Sizable for Sidebar<W> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<W: Widget> Sidebar<W> {}

/// styleable-adoption family 4 — the pane's one style storage styles its
/// GROUND: the fill (stock: the page ground, named), a border and a radius on
/// the rendered pane, and the disabled dim, over
/// [`openapp_style::defaults::sidebar_slots`]. Rejected: `padding` (the content
/// is placed by the pane's own structural placement), `shadow` (the pane casts
/// none), `outline` / `focus` (not focusable) and the pointer / `selected`
/// rungs — a pane has no pointer or ON state of its own; its rows do.
impl<W: Widget> Styleable for Sidebar<W> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Border
                | StyleTarget::CornerRadius
                | StyleTarget::Disabled
        )
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<W: Widget> openapp_widget::Accessible for Sidebar<W> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<W: Widget> Widget for Sidebar<W> {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn prepare_geometry(
        &self,
        _ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.ensure_animated();
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity over the SAME pack it
    // paints with, for the runtime's layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::sidebar_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    // P4.2.2: `_ctx` is now unused — both drag edges route their repaint
    // through the migrated `drag_state` (`Signal::set`) and the drag-move
    // through `self.width` (`Signal::set`); no arm calls
    // `ctx.request_repaint()` any longer (all three codas were removed).
    fn cancel_pointer_gesture(&self) {
        self.drag_state.set(None);
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The widget's event surface covers exactly two contracts:
        //   1. visible-toggle producer: when `visible` flips (which
        //      happens via the user-owned signal — not an event
        //      reaching this widget), the renderer's next paint
        //      observes the new value and we'd want to schedule
        //      animation. v0.1 ships this via the user calling
        //      `visible.set(...)` from outside the widget's event
        //      stream; the next paint frame's
        //      `current_rendered_width()` reads the new target
        //      through the subscription chain. The animate_to call
        //      lands inside `drive_animation_to_target` when this
        //      handle wants to re-target — happens on drag events.
        //   2. Drag-resize: MouseDown / MouseMove / MouseUp form a
        //      three-event state machine per card §S5.
        //
        // **Reactive visible-toggle.** The maker noted that an
        // alternative approach is for the widget itself to subscribe
        // to `visible` change events and call `animate_to` reactively.
        // v0.1 ships the simpler approach: users call
        // `visible.set(...)` and the next layout pass observes the
        // new target. The PLAN §8.4 #17 test exercises the producer
        // directly: it instantiates the widget, calls
        // `drive_animation_to_target` via a __test-support hook (or
        // observes the lazy-init's target) to drive the
        // `Animated<f32>`, then advances the runtime.
        if !self.resizable {
            return EventResult::Ignored;
        }
        let side = SidebarSide::of(
            self.position,
            self.geometry_bounds
                .direction()
                .expect("Sidebar geometry direction must be published"),
        );
        divider_pointer(
            &self.drag_state,
            ctx,
            event,
            divider_cursor(Orientation::Horizontal),
            |pos| match side {
                SidebarSide::Left => pos.x,
                SidebarSide::Right => -pos.x,
            },
            |pos, _| {
                self.ensure_animated();
                if !self.handle_at(self.geometry_bounds.to_local(pos)) {
                    return None;
                }
                let width = self
                    .geometry_bounds
                    .peek()
                    .map(|bounds| {
                        sidebar_region(bounds, self.current_rendered_width(), side)
                            .size
                            .width
                    })
                    .unwrap_or(0.0);
                if let Some(animation) = self.animated_width.borrow().as_ref() {
                    animation.snap_to(width);
                }
                Some(DividerStart::Drag(width))
            },
            |width, delta| {
                let width = (width + delta).clamp(self.min_width, self.max_width);
                self.width.set(width);
                if let Some(animation) = self.animated_width.borrow().as_ref() {
                    animation.snap_to(width);
                }
            },
        )
        .unwrap_or(EventResult::Ignored)
    }

    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        if !self.resizable {
            return None;
        }
        self.handle_at(local_pos)
            .then_some(divider_cursor(Orientation::Horizontal))
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        // FRAME-WIDTH RESERVATION (footgun fix). The Sidebar's
        // `taffy_style_contribution` is a `StructuralContainer` with EMPTY
        // children (the content is placed absolutely, post-solve, by
        // `structural_placement`). So if the OUTER frame has no explicit
        // width, the node solves to its min-content width = 0 in a flex
        // row, and the absolutely-placed inner content (`resizable_width`)
        // OVERFLOWS onto the next sibling — the whole app's left rail
        // collapses onto the main content. Previously the only way to
        // avoid this was to ALSO call `.width(Px(n))` on the frame in
        // addition to `.resizable_width(n)`; forgetting it silently
        // collapsed the rail (frame-dump-proven in `examples/todo`).
        //
        // **Reserve a min-width FLOOR, NOT a pinned preferred width.** When
        // the caller set no explicit frame width, floor the frame at the
        // resolved CONTENT width (`visible ? clamp(width) : 0`) while leaving
        // the *preferred* width `Auto`. This is load-bearing for two DISTINCT
        // layout contexts that a pinned `Px(content_width)` cannot both serve:
        //
        //   * **Flex-child (the `examples/todo` rail).** The node's natural
        //     (empty-children) width is 0, so the min floor clamps the solved
        //     frame up to EXACTLY `content_width` — same footprint a pinned
        //     width gave, so a sibling main column still gets the rest and the
        //     rail no longer collapses. (`behav_sidebar_reserves_frame_width`.)
        //   * **Fills-parent (a Sidebar that is the window root or a
        //     flex-grow region).** `Auto` lets the frame grow to the FULL
        //     parent extent (ADR §(a): root → viewport). `structural_placement`
        //     insets the content against `own_solved_size.width`, so a
        //     Right-position sidebar only lands flush-right (`parent_w −
        //     content_w`) when the frame spans the true parent width. A pinned
        //     `Px(content_width)` shrank the frame to `content_width`, so the
        //     Right inset resolved to `(content_w − content_w) = 0` and the
        //     panel rendered on the WRONG (left) edge — and the Left resize
        //     handle at widget-local `x = rendered_width` fell on the frame's
        //     exclusive right edge, outside the half-open hit box, so its
        //     MouseDown returned `Ignored` (dead drag). The floor fixes both:
        //     the frame spans the parent, the content pins to the correct
        //     edge, and the handle's `x` sits strictly inside the frame.
        //     (`par_p415_structural_*`, `seam_workspace_widget_signal_repaint`.)
        //
        // An EXPLICIT `.width(...)` / `.min_width(...)` (`Some`) is respected
        // untouched — the documented outer-frame vs inner-`resizable_width`
        // distinction is preserved for callers who want a fixed-width frame.
        //
        // **`get()`, NOT `peek()` — load-bearing.** The frame floor now
        // DEPENDS on `width`/`visible`, so the connected-tree reconcile
        // (which calls `layout_style` under its LayoutAffecting tracking
        // guard) must SUBSCRIBE: a drag-resize writes `self.width`
        // (`Sidebar::handle` MouseMove), and without this subscription
        // nothing flips the node `layout_dirty`, so the reconcile never
        // re-reads `layout_style` and the frame stays pinned at its first
        // solved width (the resize silently no-ops — the drag sets the
        // signal but the rail never moves). `structural_placement` runs
        // POST-solve on the box this subscription already re-triggered,
        // and (animation re-home, 2026-07-07) is where the collapse
        // animation is ARMED.
        //
        // **The floor follows the ANIMATED width (connected-path animation
        // re-home, 2026-07-07 — DisclosureGroup Phase 5.8 Fix A ported to
        // Sidebar).** Pre-re-home the floor read the TARGET
        // (`visible ? clamp(width) : 0`), so a `visible` toggle SNAPPED the
        // frame in one solve — the `Animated<f32>` was armed only by
        // `Renderable::layout`, which the connected runtime never calls for
        // a hooked container (only the no-hook childless-leaf measure
        // fallback reaches it — shadow.rs `no_hook_leaf_measure`), so
        // `animate_to` was dead code and the anim value never left its
        // seed. Now `structural_placement` arms the animation and this
        // floor tracks `anim.value().get()` — a LayoutAffecting edge under
        // the reconcile's tracking guard, so EVERY `advance_animations`
        // value tick re-solves and the frame eases through the tween
        // (siblings reflow with it). Two carve-outs:
        //
        //   * **Mid-drag the floor follows the TARGET (the live `width`
        //     signal), not the tween.** The drag owns the width — easing
        //     behind the pointer would make the rail lag/fight the cursor
        //     (and `structural_placement` `snap_to`s the anim only
        //     POST-solve, one pass late). Instant follow preserves the
        //     pre-re-home drag feel (`seam_workspace_widget_signal_repaint`).
        //   * **Pre-first-solve (`animated_width` still `None`) the floor
        //     is the TARGET.** `ensure_animated` needs the active
        //     animation scope, which `structural_placement` (the shadow
        //     solve) is guaranteed to run inside; `layout_style` avoids
        //     the lazy-init and falls back to the seed-equal target, so
        //     frame 1 solves identically either way.
        if style.width.is_none() && style.min_width.is_none() {
            let dragging = self.drag_state.get().is_some();
            let target = if self.visible.get() {
                openapp_geo::finitize_for_clamp(self.width.get(), self.min_width)
                    .clamp(self.min_width, self.max_width)
            } else {
                0.0
            };
            let content_width = if dragging {
                target
            } else {
                match self.animated_width.borrow().as_ref() {
                    Some(anim) => anim.value_signal().get().max(0.0),
                    None => target,
                }
            };
            style.min_width = Some(openapp_style::Dimension::Px(content_width));
        }
        // FRAME-HEIGHT RESERVATION. Same collapse on the cross axis: with an
        // `Auto` height + EMPTY structural children the node solves to
        // min-content = 0. A 0-height frame is invisible to HIT-TESTING —
        // `rect_contains` needs a non-zero box — so a click on the rail's
        // content (e.g. a filter row) never reaches it even though the
        // content OVERFLOWS the node and paints. Fill the parent's height
        // (the standard full-height rail) when no explicit `.height(...)`
        // was set, so the node is a real hit-testable box. Explicit
        // `.height(...)` is respected untouched.
        if style.height.is_none() {
            style.height = Some(openapp_style::Dimension::Percent(1.0));
        }
        style
    }

    /// Stamp the cascade's motion scale for the transitions.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.motion.set(cascade.motion);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "Sidebar"
    }

    /// Expose the registered inner content widget's id so the
    /// runtime's `paint_subtree` walk
    /// (`crates/openapp-widget/src/runtime.rs:4053-4057`) reaches the
    /// content via the canonical arena traversal.
    ///
    /// Pre-registration the field is `None` (the Sidebar was
    /// constructed but never inserted into a `WidgetArena` — e.g.,
    /// exercised by `sidebar_goldens.rs`'s direct-paint harness);
    /// post-registration the field is `Some(id)` and the runtime
    /// walk reaches the content via that id.
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.content.id() {
            out.push(id);
        }
    }

    /// The Sidebar places its ONE content child over its own box.
    /// Its content floors its HEIGHT only: the WIDTH is the rail's own — the
    /// `resizable_width` / animated width [`Self::layout_style`] stamps, which
    /// the user drags. A content floor on the width beat that drag: measured,
    /// `behav_sidebar_resize_drag_applies::sidebar_resize_drag_shrinks_the_rail`
    /// held a rail dragged to its 180px minimum at its content's 196px. (The
    /// roster sweep renders the Sidebar pixel-identically with and without a
    /// width floor: the rail's own width already keeps it off zero.) One child
    /// in a `Row` with `CrossOnly` says exactly that.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::sequence(
            openapp_widget::FlexDirection::Row,
            0.0,
            openapp_widget::FloorAxes::CrossOnly,
            self.content.id(),
        ))
    }
    /// **The connected-tree structural-style source.**
    ///
    /// Returns an own-size-only [`TaffyStyleContribution::StructuralContainer`](openapp_widget::TaffyStyleContribution::StructuralContainer)
    /// (children EMPTY) for the reconciler (`openapp_widget::shadow::ShadowTree`)
    /// to stamp onto the Sidebar's PERSISTENT shadow node: the content child
    /// solves in flow, then the post-solve `structural_placement` pass
    /// re-stamps it Absolute at the target-width rect. The Sidebar fills the
    /// area its parent assigns, taking the size-unpin rule (root → viewport,
    /// non-root → `Auto`). A Sidebar with no content returns `IntrinsicFill`:
    /// it fills the box its parent gives it.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // P4.15.14-a1 — the child placement is now supplied POST-solve by
        // `structural_placement` (computed from the SOLVED box), NOT the
        // old driver's `pending_content_rect` stage. `taffy_style_contribution` returns
        // an own-size-only `StructuralContainer` (children EMPTY): the
        // content child is left as a normal in-flow child of the Sidebar node
        // (so it solves to its intrinsic size in the window-root solve, the
        // natural-width input the structural pass reads), then the post-solve
        // pass re-stamps it Absolute at the target-width rect. CORRECTION
        // (w3-12) — that in-flow solve happens on the FIRST solve of fresh
        // topology ONLY: the re-stamp lands on the shadow node and PERSISTS,
        // so from the second solve on the content contributes NOTHING to this
        // Sidebar's own size. What keeps the rail from collapsing is the
        // min-width FLOOR below, not the content. This retires
        // the `pending_content_rect` read as the authoritative placement
        // source (the unread counter is ZERO); 14-a deletes the now-unread
        // producer. The contribution is still `Some` so the reconcile records
        // this Sidebar as a structural-placement container.
        if self.content.id().is_none() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **The DRIVER-INDEPENDENT
    /// structural-placement source.**
    ///
    /// Computes the content child's target-width rect from the SOLVED Sidebar
    /// box (`own_solved_size`), the box sourced from the connected single-solve
    /// (the post-window-solve pass in
    /// `openapp_widget::shadow::ShadowTree::solve` calls this with the solved
    /// box). This hook
    /// is ALSO the animation driver (see the body comment): it subscribes to
    /// `visible`/`width`/the animated value via `.get()`, arms
    /// `animate_to(target)` on a target change, and places the content at
    /// the ANIMATED width — `content_width = anim.value()` easing toward
    /// `visible ? width.clamp(min,max) : 0` — left side at x=0, right side at
    /// `(own_w − content_w).max(0)`, full solved height. `own_size` is `None` (the Sidebar fills the box its parent
    /// assigned, taking the box the solve gave it). The
    /// `pending_content_rect` stage is never read here.
    /// `solved_children` is unused (the
    /// content rect is a pure function of the solved box + the target width).
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let content_id = self.content.id()?;
        // **Connected-path animation re-home (2026-07-07) — the Sidebar port
        // of DisclosureGroup's Phase 5.8 Fix A (disclosure_group.rs:1144-1205,
        // same rationale verbatim).**
        //
        // The bug this closes: the Sidebar's animation-driving logic —
        // subscribe to `visible`/`width`, lazy-create the `Animated<f32>`,
        // and `animate_to(target)` on a toggle — lived ONLY in
        // [`Renderable::layout`]. But the production connected runtime NEVER
        // calls a hooked widget's `Renderable::layout` (it drives layout via
        // `taffy_style_contribution` + `structural_placement`;
        // `Renderable::layout` is only the no-hook childless-leaf measure
        // fallback — shadow.rs `no_hook_leaf_measure`, and the Sidebar has
        // both a hook and a child). So on the connected path the animation
        // was never armed: `animate_to` was dead code, the anim value sat at
        // its lazy-init seed forever, and a `visible` toggle SNAPPED (the
        // `layout_style` floor re-solved straight to the new target).
        //
        // `structural_placement` runs once per solve under the connected
        // reconcile's per-container `push_widget_tracking(self,
        // LayoutAffecting)` guard (shadow.rs site 3 — the same guard the
        // DisclosureGroup drive relies on), so it is the correct connected
        // home:
        //   - `visible.get()` / `width.get()` re-register the toggle edges
        //     (belt-and-braces with `layout_style`'s).
        //   - `anim.value().get()` (below) registers the PER-TICK edge —
        //     every `advance_animations` value tick re-solves, so the
        //     content rect and the `layout_style` frame floor track the
        //     easing curve frame-by-frame instead of being idle-skipped.
        //
        // **Re-arm on TARGET CHANGE only** (`prior_anim_target` diff — the
        // DG `prior_expanded` idiom): this hook re-runs on every tween
        // tick's own re-solve, and re-calling `animate_to` each pass would
        // reset the easing's elapsed counter every frame (the animation
        // would crawl at its EaseInOut toe forever). Reduce-motion is
        // honored INSIDE `animate_to` (it short-circuits to `snap_to` —
        // producer-side gate, card §S4), so no branch here.
        //
        // **Mid-drag the anim SNAPS to the live width** — the drag owns the
        // value (Pitfall 4 option b); easing behind the pointer would fight
        // the cursor. Snapping (rather than skipping) also keeps the anim
        // value — which `paint` + the `layout_style` floor now render —
        // coherent with the dragged width, and leaves nothing to animate at
        // drag-end.
        let visible = self.visible.get();
        let target_width = openapp_geo::finitize_for_clamp(self.width.get(), self.min_width)
            .clamp(self.min_width, self.max_width);
        let target = if visible { target_width } else { 0.0 };
        self.ensure_animated();
        let dragging = self.drag_state.get().is_some();
        if dragging {
            if let Some(anim) = self.animated_width.borrow().as_ref() {
                if (anim.value_signal().peek() - target).abs() > f32::EPSILON {
                    anim.snap_to(target);
                }
            }
            self.prior_anim_target.set(Some(target));
        } else {
            let target_changed = match self.prior_anim_target.get() {
                Some(prior) => (prior - target).abs() > 0.5,
                None => true,
            };
            if target_changed {
                // Skip arming a no-op tween when already settled at the
                // target (the lazy-init seed on frame 1, or a redundant
                // same-value write) — mirrors `Renderable::layout`'s
                // `already_settled` guard (no spurious animation events
                // in the trace stream).
                let already_settled = match self.animated_width.borrow().as_ref() {
                    Some(anim) => {
                        !anim.is_animating() && (anim.value_signal().peek() - target).abs() < 0.5
                    }
                    None => true,
                };
                if !already_settled {
                    if let Some(anim) = self.animated_width.borrow().as_ref() {
                        anim.animate_to_with(target, self.expand_motion());
                    }
                }
                self.prior_anim_target.set(Some(target));
            }
        }
        // The RENDERED width — the animated value, `.get()`-tracked (the
        // per-tick re-solve edge). Pre-first-init fallback matches the
        // seed (`target`).
        let content_width = match self.animated_width.borrow().as_ref() {
            Some(anim) => anim.value_signal().get().max(0.0),
            None => target,
        };
        let content_rect = sidebar_region(
            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO,
                size: own_solved_size,
            },
            content_width,
            SidebarSide::of(self.position, direction),
        );
        Some(openapp_widget::StructuralPlacement::new(vec![
            openapp_widget::StructuralChildPlacement::new(content_id, content_rect),
        ]))
    }

    /// Migrate the inline `content` field into the per-window arena.
    ///
    /// Mirrors the child-migration pattern that Container / Column / Row use
    /// (see `crates/openapp-widgets/src/column.rs:257-274`). Called
    /// recursively pre-insert by [`WidgetArena::insert_dyn`]
    /// (`crates/openapp-widget/src/arena.rs:378`), so by the time
    /// `insert_dyn` returns the Sidebar's id, the entire subtree
    /// rooted at `content` (and its descendants — e.g. a Column's
    /// own children migrate recursively through their own
    /// `register_children` hooks during this very call) lives in
    /// the arena in post-order.
    ///
    /// **Idempotency.** Guarded by `self.content.id().is_some()`. The
    /// hook fires exactly once per Sidebar instance under the runtime
    /// lifecycle (a Sidebar is constructed once, inserted
    /// once, remains in the arena for its container's lifetime).
    /// The early-return defensively guards against hypothetical
    /// future framework evolution (hot-reload, widget pool reuse)
    /// where the hook might fire multiple times
    /// on the same `&mut self` reference. The
    /// explicit guard is the documented anti-double-register pin,
    /// preferred over relying on `Option::take` returning `None` as
    /// an implicit guard.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.content.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.content.forget(id);
    }

    // Return the inner content widget's bounds rect, per-frame, for
    // the runtime's `WidgetBounds` map. The runtime's layout pass
    // (`crates/openapp-widget/src/runtime.rs:3745-3888`) calls this
    // hook after the parent's own `Renderable::layout` returns, then
    // stamps the returned rects into `WidgetBounds` so
    // `paint_subtree` can position each child widget.
    //
    // **P3.2.1 (D1 BINDING — Sub-deliverable D.2).** The Sidebar
    // has exactly zero or one child (the migrated content widget).
    // When `content_id == None` (pre-registration; not expected on
    // the production runtime path) we return an empty `Vec` — the
    // runtime falls back to the SA32 "no per-child placement"
    // branch which is a no-op for a Sidebar with no arena
    // children. When `content_id == Some(id)` we compute the
    // content's parent-local rect using the SAME geometry the
    // `paint` body uses for the grey background fill — but at
    // the TARGET width (via `.peek()`), not the per-frame
    // `current_rendered_width()`. This is the documented "target-
    // width layout + animated clip" contract (P3.11 §S3 /
    // Pitfall 3): the content is laid out ONCE at target width;
    // the slide-in animation is a chrome-level narrowing of the
    // visible grey region. The content's bounds extend to target
    // width even mid-animation so a click on the not-yet-visible
    // region still hit-tests correctly.
    //
    // **Why `.peek()` and not `.get()`.** The `Renderable::layout`
    // body above already subscribed to `visible` and `width` via
    // `.get()` calls — the layout-pass tracking guard captures
    // those subscriptions for THIS widget. Calling `.get()` again
    // inside `__lay_out_children` would record DUPLICATE
    // subscription edges in the widget-tracking pipeline. The
    // single-subscription invariant is per the framework's signal-
    // tracking discipline (P3.6 widget-tracking pipeline).
    //
    // P4.15.14-a — `Sidebar::__lay_out_children` (the SA32 content-placement
    // hook the deleted old driver called: it invoked `widget.layout(ctx,
    // child_c)` then `ctx.record_pre_measure(id)` for the debug-only SA32
    // contract check, staged `pending_content_rect`, and pre-measured the
    // content) is RETIRED. Under the connected tree the Sidebar's
    // `structural_placement` (P4.15.14-a1) derives its content rect from the
    // SOLVED Sidebar box via the SAME target-width geometry, and the
    // post-solve structural-placement pass stamps it; the
    // `pending_content_rect` staging channel is gone.

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when a role or name was declared (`Accessible`)
    /// to opt the sidebar into AT publishing. Mirrors the
    /// canonical opt-in pattern (Button / Divider / TextField / TextArea
    /// — `let role = self.accessibility_role?;`). The framework default
    /// is `None` (Sidebar is skipped from the AT tree) so existing
    /// Sidebar consumers that have not opted in see no behavior change.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER a declared role (`Accessible::accessibility_role`) OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Generic` group
        // role when only a name was supplied. A plain sidebar with no a11y
        // builder still returns `None` (the v0.1 opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Generic;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Test-support hooks
// ─────────────────────────────────────────────────────────────────────────

#[cfg(any(test, feature = "__test-support"))]
impl<W: Widget> Sidebar<W> {
    /// **Test-support — forcibly set the animated width to a specific
    /// value.** Used by golden-image captures to deterministically
    /// pin the mid-animation state at `t = 0.5` (where `lerp(0,
    /// target, 0.5) = target / 2`).
    ///
    /// **Why a __test-support accessor.** Driving
    /// `Runtime::advance_animations` for exactly half the duration is
    /// fragile: tick granularity (`Duration::from_millis(16)` at
    /// 60Hz) may not land at exactly `t = 0.5`, AND the default
    /// `Easing::EaseInOut` curve means half-elapsed-time produces
    /// `lerp(0, target, 0.5)` only under `Easing::Linear`. The
    /// __test-support accessor bypasses both issues by writing the
    /// rendered width directly via [`Animated::snap_to`].
    ///
    /// **Foreign-type discipline.** Takes only
    /// `f32` (primitive); returns nothing. Does NOT expose
    /// `Animated<f32>` or any other internal type. The leading `__`
    /// marks a test-only public symbol.
    #[doc(hidden)]
    pub fn __p3_11_set_animated_width(&self, width: f32) {
        self.ensure_animated();
        if let Some(anim) = self.animated_width.borrow().as_ref() {
            anim.snap_to(width);
        }
    }

    /// **Test-support — drive the visible-toggle handler.** The
    /// boundary test (`tests/sidebar_reduce_motion.rs`) flips the
    /// `visible` signal externally and then calls this hook to make
    /// the widget recompute its target + animate. Mirrors the pattern where
    /// the widget itself does NOT subscribe to
    /// `visible` change events (the runtime drives event-based
    /// retargeting; the test harness emulates that path).
    #[doc(hidden)]
    pub fn __p3_11_drive_animation_to_target(&self) {
        self.drive_animation_to_target();
    }

    /// **Test-support — read the current animated width.** Used by
    /// the animation tests to assert the per-frame width
    /// against the expected progression.
    #[doc(hidden)]
    pub fn __p3_11_current_width(&self) -> f32 {
        self.current_rendered_width()
    }

    /// **Test-support — read `is_animating` on the internal
    /// `Animated<f32>`.** Sub-case (a) asserts this is `true` mid-
    /// animation; sub-case (b) asserts `false` post-snap.
    #[doc(hidden)]
    pub fn __p3_11_is_animating(&self) -> bool {
        self.ensure_animated();
        self.animated_width
            .borrow()
            .as_ref()
            .map(|a| a.is_animating())
            .unwrap_or(false)
    }

    /// **__test-support — POISON the `pending_content_rect`
    /// stage.** Overwrites the staged content rect with a deliberately-wrong
    /// (garbage) value so the substrate corpus can prove the
    /// `structural_placement` post-solve hook IGNORES it: the committed
    /// content bounds must stay correct (derived from the SOLVED box) even
    /// with the stage poisoned. If the placement read the stage as
    /// authoritative, the poisoned rect would surface. The staged cell is
    /// test-support-gated, so this poison seam is too.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn __poison_pending_for_test(&self) {
        self.pending_content_rect
            .set(Some(openapp_geo::space::Rect::<Local>::new(
                -9999.0, -9999.0, -1.0, -1.0,
            )));
    }
}

/// One bounded region for sidebar placement, ink, and resize picking.
fn sidebar_region<S>(
    bounds: openapp_geo::space::Rect<S>,
    width: f32,
    side: SidebarSide,
) -> openapp_geo::space::Rect<S> {
    bounds.split_edge(side.edge(), width, 0.0).0
}
