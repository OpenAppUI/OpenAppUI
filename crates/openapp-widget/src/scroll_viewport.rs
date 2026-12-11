//! **The declared scroll viewport.** A widget that
//! scrolls declares its viewport once at mount
//! (`mount.scroll_viewport(ScrollViewport::new(&controller, axes, edge)…)`):
//! its [`ScrollController`], the axes it scrolls, its [`EdgePolicy`], and what
//! its content is. The runtime then owns the viewport's scroll:
//!
//! * **the wheel** — in the dispatcher's target → bubble order,
//!   honouring the gesture latch by identity and chaining by the policy;
//! * **the extents** — `viewport_size` / `content_size` are committed
//!   by [`ScrollViewport::commit`] and nowhere else: once per geometry
//!   preparation of the node, change-guarded, with the extent read TRACKED so
//!   an extent input change re-prepares the node without a relayout;
//! * **the child mapping** — a [`ScrollViewport::children`] viewport's
//!   arena children are translated by the controller's clamped offset (the one
//!   child scroll translation; `Mapping` has no public scroll builder);
//! * **the reveal** — a focused descendant, a
//!   [`crate::MountedNode::reveal`] rect, or a rect of the host's own content
//!   ([`crate::MountedNode::reveal_content`]) is scrolled into view through
//!   [`ScrollController::ensure_visible`] in EVERY enclosing viewport, each
//!   revealing the rect the target occupies in the inner viewport's box;
//! * **the keys** — a [`ScrollViewport::keyboard`] viewport scrolls on
//!   the PageUp / PageDown / Home / End (and, with
//!   [`ScrollViewport::arrow_step`], the arrows) the path left unhandled.
//!
//! No widget handles the wheel or the viewport keys, writes an extent, or
//! hands the runtime a child scroll translation for its own viewport. A
//! programmatic reset is the controller's clamped `scroll_to_top` /
//! `scroll_to_bottom`.

use std::rc::Rc;

use openapp_geo::space::{Committed, Content, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, LayoutDirection, Size};
type Point = SpacePoint<Content>;
type Rect = SpaceRect<Committed>;
use openapp_platform::EventResult;
use openapp_signals::{ReadSignal, Signal};

use crate::MappingValue;

// ─────────────────────────────────────────────────────────────────────────
// ScrollController (Phase 1 — pure state)
// ─────────────────────────────────────────────────────────────────────────

/// Pure-state controller for scroll position. Three signals plus a small
/// surface of imperative convenience methods.
///
/// The widget that consumes this controller — `ScrollArea` — owns its
/// controller by default. Multi-area-shared-scroll scenarios pass an
/// external controller via `ScrollArea::with_controller`.
///
/// All three signals are owning `Signal<T>` handles and may be
/// cloned freely into closures (a clone shares the cell). The offset is
/// read-only outside the engine ([`ScrollController::offset_signal`]): every
/// write path — the `scroll_*` / `ensure_visible` methods and the engine's
/// doors — clamps, and the engine's extent commit re-clamps it when the
/// extents move. Horizontal offsets are measured
/// from the logical leading edge: zero starts at the right in RTL. Rectangles
/// passed directly to `ensure_visible` use that same logical coordinate space.
///
/// ```ignore
/// use openapp_geo::{Point, Rect, Size};
/// use openapp_widgets::ScrollController;
///
/// let controller = ScrollController::new();
/// // The mounted viewport engine commits the content and viewport extents.
/// // … later, programmatically scroll a region into view:
/// controller.ensure_visible(Rect {
///     origin: Point { x: 0.0, y: 4000.0 },
///     size:   Size  { width: 10.0, height: 10.0 },
/// });
/// // controller.offset_signal().get() now reflects the new position.
/// ```
///
/// # Clone semantics
///
/// [`ScrollController`] is `Clone`. The private cells are owning
/// [`Signal`] handles: each `clone()` shares the SAME backing
/// cell, and the cell reclaims when the LAST surviving handle drops (at the
/// end of the next [`openapp_signals::SignalRuntime::flush`]). Cloning a
/// controller therefore yields another co-owner of the SAME three cells:
/// mutating via either clone observes through the other, and the cells live
/// until the LAST surviving clone drops. This is the canonical
/// pattern for the `let controller = area.controller().clone();` shape (capture
/// a clone of the widget-owned controller off the `scroll_area(child)` value)
/// used in `widget-showcase` Section 5 and the integration tests — such
/// an escaped clone keeps the cells valid for as long as the clone is held.
#[derive(Clone)]
pub struct ScrollController {
    /// Current scroll offset (top-left of the visible region in content
    /// coordinates, logical). **Read-only outside the engine:**
    /// read it through [`Self::offset_signal`]; write it only through the clamped
    /// controller methods ([`Self::scroll_to`], [`Self::scroll_by`],
    /// [`Self::scroll_to_top`], [`Self::scroll_to_bottom`],
    /// [`Self::ensure_visible`]) and the engine's doors
    /// (`MountedNode::reveal_content`, `ScrollViewport::follow` /
    /// `stick_to_end` / `anchor_leading` / `keyboard`). The engine's extent
    /// commit clamps it when the extents move.
    pub(crate) offset: Signal<Point>,
    /// Total content size — committed by the runtime for the viewport this
    /// controller is declared with ([`ScrollViewport::commit`]). Never
    /// REASSIGN this field (a clone co-owns the cell; reassigning severs it).
    pub(crate) content_size: Signal<Size>,
    /// Viewport size — committed by the runtime for the viewport this
    /// controller is declared with ([`ScrollViewport::commit`]): the
    /// SCROLL viewport, the declared body less the horizontal strip's band on
    /// the vertical axis ([`Self::horizontal_bar_band`]) — so the
    /// band is trailing scroll range and a reveal stops clear of it (the
    /// reveal inset). Paint and hit keep the full body. Never REASSIGN
    /// this field (a clone co-owns the cell; reassigning severs it).
    pub(crate) viewport_size: Signal<Size>,
    /// **The USER-scroll generation: the user took control.**
    /// Bumped ([`Self::note_user_scroll`]) by every scroll the user causes on
    /// a viewport declared with this controller
    /// ([`crate::MountCtx::scroll_viewport`]): the runtime's wheel / trackpad
    /// scroll (a move, a zero-delta re-arm, a `Contain` consumption at an
    /// edge), its thumb drag and page-jump, and a scroll key. `ScrollArea`'s
    /// stick-to-bottom re-evaluates its following on it. A programmatic
    /// scroll does not bump it — [`Self::scroll_to`], a reveal, an editor's
    /// caret-follow, find jump or `scroll_to_page`. Never
    /// REASSIGN this field (a clone co-owns the cell; reassigning severs it).
    pub(crate) user_scroll: Signal<u64>,
    /// **The scroll-ACTIVITY generation: a scroll that shows the
    /// bar.** Bumped by every user scroll (with [`Self::user_scroll_signal`]) and by
    /// a programmatic scroll the bar should show for
    /// ([`Self::note_scroll_activity`]: an editor's caret-follow, find jump,
    /// `scroll_to_page`). The declared bar's autohide re-arms on it. Never
    /// REASSIGN this field (a clone co-owns the cell; reassigning severs it).
    pub(crate) scroll_activity: Signal<u64>,
    /// **The scroll-COMMAND generation.** Bumped by every offset command on
    /// this controller ([`Self::scroll_to`], [`Self::scroll_by`],
    /// [`Self::scroll_to_top`], [`Self::scroll_to_bottom`], and an
    /// [`Self::ensure_visible`] that moved the offset). A
    /// [`Self::link_vertical`] link follows it beside the activity generation;
    /// it does not show the bar and the user did not take control.
    commanded: Signal<u64>,
    /// **The band the declared horizontal bar reserves**, as last
    /// committed ([`ScrollViewport::commit`]; [`Self::horizontal_bar_band`]).
    band: Signal<f32>,
    /// **The band the declared vertical bar reserves** at the trailing
    /// edge, as last committed ([`Self::vertical_bar_band`]).
    trailing_band: Signal<f32>,
    #[cfg(any(test, feature = "__test-support"))]
    reveal_writes: std::rc::Rc<std::cell::Cell<u64>>,
}

impl ScrollController {
    /// Construct a controller with all three signals initialised to
    /// zero.
    ///
    /// # Lifetime: the last handle reclaims (signals-v2)
    ///
    /// The three cells are minted as plain owning [`Signal::new`] handles.
    /// Under the V2 token model the handle IS the reclaim anchor: every
    /// controller clone co-owns the cells, and the cells reclaim when the
    /// LAST surviving handle drops (deferred to the end of the next
    /// [`openapp_signals::SignalRuntime::flush`]). No reactive scope owns
    /// them — a transient [`crate::dynamic`] / `show` child scope
    /// dropping around a rebuild leaves the cells alive as long as the
    /// slotted `ScrollArea` (or any escaped controller clone) holds its
    /// handles, which provably outlives the frame-N deferred-removal poll
    /// (`behav_scroll_area_survives_rebuildable_subtree`). And nothing
    /// leaks: a churned subtree returns `signal_count()` to baseline once
    /// the graveyard drains (`behav_scroll_controller_reclaim_soak`).
    ///
    /// **Invariant.** Stash the CONTROLLER (or a clone of the field — a
    /// clone co-owns the cell). Read observations through the getters; writes use named engine doors.
    pub fn new() -> Self {
        Self {
            offset: Signal::new(Point::ZERO),
            content_size: Signal::new(Size::default()),
            viewport_size: Signal::new(Size::default()),
            user_scroll: Signal::new(0),
            scroll_activity: Signal::new(0),
            commanded: Signal::new(0),
            band: Signal::new(0.0),
            trailing_band: Signal::new(0.0),
            #[cfg(any(test, feature = "__test-support"))]
            reveal_writes: std::rc::Rc::new(std::cell::Cell::new(0)),
        }
    }

    /// **The scroll offset, read-only** (logical, the content
    /// point at the viewport's top-left). Writes go through the clamped
    /// methods and the engine's doors (see the field's docs).
    pub fn offset_signal(&self) -> ReadSignal<Point> {
        self.offset.read_only()
    }

    /// The engine's content extent, published read-only.
    pub fn content_size_signal(&self) -> ReadSignal<Size> {
        self.content_size.read_only()
    }

    /// The engine's viewport extent, published read-only.
    pub fn viewport_size_signal(&self) -> ReadSignal<Size> {
        self.viewport_size.read_only()
    }

    /// The engine's user-scroll generation, published read-only.
    pub fn user_scroll_signal(&self) -> ReadSignal<u64> {
        self.user_scroll.read_only()
    }

    /// The engine's scroll activity generation, published read-only.
    pub fn scroll_activity_signal(&self) -> ReadSignal<u64> {
        self.scroll_activity.read_only()
    }

    /// Detached test fixture's content size stand-in. Production extents
    /// are committed by the mounted viewport engine.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_content_size_for_test(&self, size: Size) {
        self.content_size.set(size);
    }

    /// Detached test fixture's viewport size stand-in. Production extents
    /// are committed by the mounted viewport engine.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_viewport_size_for_test(&self, size: Size) {
        self.viewport_size.set(size);
    }

    /// Configure a detached editor fixture and apply the canonical reveal rule.
    /// Mounted editors declare extents and reveal through their receiving node.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn configure_editor_fixture(
        &self,
        content: Size,
        viewport: Size,
        caret: Option<SpaceRect<Content>>,
    ) {
        self.content_size.set(content);
        self.viewport_size.set(viewport);
        if let Some(caret) = caret {
            self.ensure_visible(caret);
        } else if self.offset.peek().x != 0.0 {
            self.scroll_to_top();
        }
    }

    /// **Test-support writer — a deliberately UNCLAMPED offset**: for a
    /// witness that must place the offset where no clamped
    /// door would (before any extent is committed, or past the extents to
    /// exercise a clamp). A test
    /// that only needs a position calls [`Self::scroll_to`] after the
    /// extents commit.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn offset_for_test_set(&self, offset: Point) {
        self.offset.set(offset);
    }

    /// **The band the declared horizontal bar reserves**, as the
    /// viewport's declaration last committed it: the strip's thickness while
    /// the horizontal axis overflows and the bar is
    /// [`crate::ScrollbarKind::Interactive`] with a mode other than
    /// [`crate::ScrollbarMode::Never`]; else 0 (an Indicator lets the pointer
    /// through, a `Never` bar is never there). 0 before the first commit.
    ///
    /// The one number, stated once by the declaration: the content gains a
    /// TRAILING BAND of vertical scroll range this tall (a row can always be
    /// scrolled clear of the strip) and a reveal stops clear of it (the reveal
    /// inset) — both carried as the committed [`Self::viewport_size_signal`], the
    /// body less the band; paint and hit keep the full body. A viewport that
    /// sizes itself from its rows adds it to its natural height (its last row
    /// never lies under the strip). The band depends only on whether the axis
    /// overflows, never on how far, and stays while an `Auto` bar is hidden.
    ///
    /// Read TRACKED: a measure that reads it re-runs when the committed band
    /// changes — it converges in one step, since the band never changes the
    /// width the overflow is decided on. A measure does not decide the
    /// overflow itself: the widths it is measured at are not the width the
    /// viewport is committed at.
    pub fn horizontal_bar_band(&self) -> f32 {
        self.band.get()
    }

    /// **The band the declared vertical bar reserves** at the body's
    /// trailing edge, as the viewport's declaration last committed it: the
    /// strip's thickness while the vertical axis overflows and the bar is
    /// [`crate::ScrollbarKind::Interactive`] with a mode other than
    /// [`crate::ScrollbarMode::Never`]; else 0. 0 before the first commit.
    ///
    /// The bar paints OVER the body's trailing strip, so content that lays
    /// itself out to the body's width (a row with a right-aligned column)
    /// ends this far before the trailing edge to stay readable — the strip
    /// never covers it. Like [`Self::horizontal_bar_band`] it depends only on
    /// whether the axis overflows and stays while an `Auto` bar is hidden.
    /// Read TRACKED: a paint or extent that reads it re-runs when it changes.
    pub fn vertical_bar_band(&self) -> f32 {
        self.trailing_band.get()
    }

    /// **A scroll the USER caused** (a wheel, a thumb drag or
    /// page-jump, a scroll key): bumps both facts — the user took control
    /// ([`Self::user_scroll_signal`]) and the scroll shows the bar
    /// ([`Self::scroll_activity_signal`]).
    pub fn note_user_scroll(&self) {
        self.user_scroll
            .set(self.user_scroll.peek().wrapping_add(1));
        self.note_scroll_activity();
    }

    /// **A programmatic scroll the bar should show for** (an editor's
    /// caret-follow, a find jump, `scroll_to_page`): bumps
    /// [`Self::scroll_activity_signal`] only — the user did not take control, so
    /// following is not re-evaluated.
    pub fn note_scroll_activity(&self) {
        self.scroll_activity
            .set(self.scroll_activity.peek().wrapping_add(1));
    }

    /// Keep two existing viewports at the same vertical offset.
    ///
    /// Either one is the source of a move: when it is scrolled, the other
    /// takes its vertical offset at the next flush, clamped against its own
    /// extents. Each viewport keeps its own horizontal offset, extents and
    /// bars. Three things drive the link:
    ///
    /// - scroll activity on either viewport ([`Self::scroll_activity_signal`]):
    ///   the wheel, the scrollbar, a scroll key, an editor's reveal;
    /// - a scroll command on either controller: [`Self::scroll_to`],
    ///   [`Self::scroll_by`], [`Self::scroll_to_top`],
    ///   [`Self::scroll_to_bottom`], and an [`Self::ensure_visible`] that moved
    ///   the offset;
    /// - a change of a viewport's own content or viewport size: the other
    ///   viewport's offset is applied to it again, so a viewport that had to
    ///   clamp returns to the linked position once it can reach it.
    ///
    /// A viewport that clamps does not pull the other one back, and the
    /// engine's own clamp when extents shrink is not a move.
    ///
    /// Retain the returned link; dropping it ends the link in both directions.
    pub fn link_vertical(&self, other: &Self) -> VerticalScrollLink {
        fn follow(
            source: ScrollController,
            target: ScrollController,
        ) -> openapp_signals::EffectHandle {
            openapp_signals::guarded_root_effect(move || {
                let _ = source.scroll_activity_signal().get();
                let _ = source.commanded.get();
                let _ = target.content_size_signal().get();
                let _ = target.viewport_size_signal().get();
                let wanted = source.offset_signal().peek().y;
                let current = target.offset_signal().peek();
                let clamped = clamp_scroll_offset(
                    Point::new(current.x, wanted),
                    target.content_size_signal().peek(),
                    target.viewport_size_signal().peek(),
                );
                // Written past the command doors: following is not itself a
                // command, so the follower's clamp never travels back.
                target.offset.set_if_changed(clamped);
            })
        }
        VerticalScrollLink {
            _forward: follow(self.clone(), other.clone()),
            _backward: follow(other.clone(), self.clone()),
        }
    }

    /// Record an offset command for a [`Self::link_vertical`] link.
    fn note_command(&self) {
        self.commanded.set(self.commanded.peek().wrapping_add(1));
    }

    /// Add `delta` to the current offset. Result is clamped per axis.
    /// A viewport linked with [`Self::link_vertical`] follows.
    pub fn scroll_by(&self, delta: Point) {
        let cur = self.offset.get();
        let next = Point::new(cur.x + delta.x, cur.y + delta.y);
        self.offset.set(clamp_scroll_offset(
            next,
            self.content_size.get(),
            self.viewport_size.get(),
        ));
        self.note_command();
    }

    /// Set the offset to `target`. Result is clamped per axis.
    /// A viewport linked with [`Self::link_vertical`] follows.
    pub fn scroll_to(&self, target: Point) {
        self.offset.set(clamp_scroll_offset(
            target,
            self.content_size.get(),
            self.viewport_size.get(),
        ));
        self.note_command();
    }

    /// Scroll to the very top: offset = `(0, 0)`.
    /// A viewport linked with [`Self::link_vertical`] follows.
    pub fn scroll_to_top(&self) {
        self.offset.set(Point::ZERO);
        self.note_command();
    }

    /// Scroll to the very bottom: `offset.y = max(0, content - viewport)`.
    /// `offset.x` is reset to `0`.
    /// A viewport linked with [`Self::link_vertical`] follows.
    pub fn scroll_to_bottom(&self) {
        let cs = self.content_size.get();
        let vs = self.viewport_size.get();
        self.offset
            .set(Point::new(0.0, (cs.height - vs.height).max(0.0)));
        self.note_command();
    }

    /// Count actual changed offset writes performed by the reveal engine.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn reveal_writes_for_test(&self) -> u64 {
        self.reveal_writes.get()
    }

    /// Adjust the offset so that `rect` (in content coordinates, logical) is
    /// shown — per axis:
    ///
    /// | the rect on the axis | the offset |
    /// |---|---|
    /// | fits the viewport | moves minimally until the rect is inside |
    /// | does not fit and intersects the viewport | does not move |
    /// | does not fit and lies wholly outside | aligns the rect's START |
    ///
    /// A focused collection taller than its scroll area is revealed where the
    /// user already sees it, never scrolled to its end.
    ///
    /// See the field-level rustdoc on `offset` for the clamp invariant.
    /// A viewport linked with [`Self::link_vertical`] follows a reveal that
    /// moved the offset.
    pub fn ensure_visible(&self, rect: SpaceRect<Content>) {
        let viewport = self.viewport_size.get();
        let content = self.content_size.get();
        let current = self.offset.get();
        let offset = Point::new(
            reveal_along(current.x, viewport.width, rect.origin.x, rect.size.width),
            reveal_along(current.y, viewport.height, rect.origin.y, rect.size.height),
        );

        // w5-14c — a rect already visible is a no-op: an unchanged offset is
        // not written (a `Signal::set` never equate-skips, so writing it woke
        // the loop and repainted the viewport for nothing).
        let changed = self
            .offset
            .set_if_changed(clamp_scroll_offset(offset, content, viewport));
        if changed {
            self.note_command();
            #[cfg(any(test, feature = "__test-support"))]
            self.reveal_writes.set(self.reveal_writes.get() + 1);
        }
    }
}

/// One axis of [`ScrollController::ensure_visible`]: the offset that shows the
/// span `start .. start + len` in a viewport `viewport` long at `offset`.
/// Unclamped: finite scroll controllers clamp afterward; unbounded framework
/// canvases reuse this same rule without inventing a finite content extent.
#[doc(hidden)]
pub fn reveal_along(offset: f32, viewport: f32, start: f32, len: f32) -> f32 {
    let end = start + len;
    if len <= viewport {
        if start < offset {
            start
        } else if end > offset + viewport {
            end - viewport
        } else {
            offset
        }
    } else if end <= offset || start >= offset + viewport {
        start
    } else {
        offset
    }
}

impl Default for ScrollController {
    fn default() -> Self {
        Self::new()
    }
}

/// Clamp `target` per axis to `[0, max(0, content - viewport)]` — the ONE
/// scroll-offset clamp (the controller's methods, a viewport's mapping and the
/// runtime's wheel all read it).
#[inline]
pub fn clamp_scroll_offset(target: Point, content: Size, viewport: Size) -> Point {
    let max_x = (content.width - viewport.width).max(0.0);
    let max_y = (content.height - viewport.height).max(0.0);
    Point::new(target.x.clamp(0.0, max_x), target.y.clamp(0.0, max_y))
}

/// The axes a declared viewport scrolls. A wheel delta on an axis the
/// viewport does not scroll is dropped for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAxes {
    /// Vertical only.
    Vertical,
    /// Horizontal only.
    Horizontal,
    /// Both axes.
    Both,
}

impl ScrollAxes {
    pub(crate) fn vertical(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }
    pub(crate) fn horizontal(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }
}

/// What a declared viewport does with a wheel it cannot use (it is at the edge
/// of its range on every moving axis, or its content fits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EdgePolicy {
    /// The platform rule and the default: a viewport that cannot move hands
    /// the wheel on to the enclosing viewport (bubble). A popup's chain ends
    /// at its overlay root — the page behind an open popup never scrolls.
    Chain,
    /// The viewport keeps the wheel over it even at its edge (consumed), for
    /// a viewport that is its own scroll universe — an editor that never lets
    /// the page scroll under the pointer.
    Contain,
}

/// The mounted node being prepared, as the widget type that declared its
/// viewport. A declaration names its own widget (`|w: &Self, ctx, bounds|`);
/// any other node type is a declaration bug, and it is loud.
fn declaring<'a, W: crate::Widget>(ctx: &crate::GeometryCtx<'a>) -> &'a W {
    let node = ctx
        .arena
        .get(ctx.widget_id())
        .expect("a declared scroll viewport is a mounted node");
    (node as &dyn std::any::Any).downcast_ref::<W>().unwrap_or_else(|| {
        panic!(
            "scroll viewport declared for `{}` but its node is a `{}` — a declaration's extent / viewport \
             closures take the declaring widget itself",
            std::any::type_name::<W>(),
            node.type_name()
        )
    })
}

/// A change of less than this (logical px) is no extent change: the commit
/// writes neither extent (a no-change pass notifies nothing).
const EXTENT_CHANGE_EPS: f32 = 0.5;

/// How close to the end (logical px) a user scroll may land and
/// leave a [`ScrollViewport::stick_to_end`] viewport stuck.
const STICK_TO_END_SLOP: f32 = 24.0;

/// A [`ScrollViewport::stick_to_end`] viewport's state: whether it
/// is stuck, and the `user_scroll` generation it last decided that from.
struct StickToEnd {
    stuck: std::cell::Cell<bool>,
    seen: std::cell::Cell<u64>,
}

/// Where a viewport's scrolling body sits inside its committed bounds.
type ViewportRect = Rc<dyn Fn(&crate::GeometryCtx<'_>, Rect) -> Rect>;
/// A viewport's content extent for its committed bounds.
type ContentExtent = Rc<dyn Fn(&crate::GeometryCtx<'_>, Rect) -> Size>;
/// The declaring node's ArrowUp / ArrowDown step ([`ScrollViewport::arrow_step`]).
type ArrowStep = Rc<dyn Fn(&dyn crate::Widget) -> f32>;
/// The declaring node's follow rect ([`ScrollViewport::follow`]).
type FollowRect = Rc<dyn Fn(&crate::GeometryCtx<'_>, Rect) -> Option<SpaceRect<Content>>>;
/// Declaring-widget permission for a follow's outward leg.
type FollowOutward = Rc<dyn Fn(&crate::GeometryCtx<'_>, Rect) -> bool>;
/// The declaring node's cumulative leading-edge insert height
/// ([`ScrollViewport::anchor_leading`]).
type LeadingInserts = Rc<dyn Fn(&crate::GeometryCtx<'_>) -> f64>;

/// **A scroll-viewport declaration**, handed to the runtime at mount through
/// [`crate::MountCtx::scroll_viewport`].
///
/// ```ignore
/// fn mount(&self, mount: &MountCtx<'_>) {
///     mount.scroll_viewport(
///         ScrollViewport::new(&self.scroll, ScrollAxes::Vertical, EdgePolicy::Chain)
///             // The declaring widget, its geometry context and its committed bounds.
///             .extent(|list: &Self, _ctx, bounds| Size {
///                 width: bounds.size.width,
///                 height: list.rows.get() as f32 * ROW_H,
///             }),
///     );
/// }
/// ```
///
/// * [`Self::children`] — the content is the node's arena children, laid out
///   offset-free: the runtime translates them by the clamped offset, and
///   reveals a focused one. Without it the widget paints its own content from
///   the controller's offset.
/// * [`Self::viewport`] — the scrolling body inside the bounds (default: the
///   bounds).
/// * [`Self::clip`] — where scrolled ink is cut (default: the body). The
///   runtime cuts a `children` viewport's children there; a self-painting
///   viewport paints its scrolled content inside
///   [`crate::PaintCtx::scrolled`], which cuts there too.
/// * [`Self::extent`] — the content extent for the bounds. It is read TRACKED
///   in the node's geometry preparation (with the node's
///   [`crate::GeometryCtx`]: its cascaded style, scale and direction), so a
///   change of anything it reads re-commits. A `children` viewport whose content the layout solves as a
///   separate root (`TaffyStyleContribution::ScrollViewport`) takes that solved
///   extent when it declares none.
/// * [`Self::fit_align`] — where fitting content sits on an axis with slack.
/// * [`Self::horizontal_content_direction`] — the content, not the window,
///   owns the horizontal axis (a code editor's left-to-right lines).
/// * [`Self::scrollbar`] — the bar the runtime paints for this viewport,
///   styled only through [`Self::track_part`] / [`Self::thumb_part`].
#[derive(Clone)]
pub struct ScrollViewport {
    pub(crate) controller: ScrollController,
    pub(crate) axes: ScrollAxes,
    pub(crate) edge: EdgePolicy,
    children: bool,
    viewport: Option<ViewportRect>,
    clip: Option<ViewportRect>,
    extent: Option<ContentExtent>,
    fit_align: Option<MappingValue<Alignment>>,
    /// **The direction the horizontal axis runs in when the CONTENT
    /// owns it** ([`Self::horizontal_content_direction`]); `None`: the
    /// window's ([`Self::horizontal_runs`]).
    content_runs: Option<LayoutDirection>,
    /// The layout's solved content extent (a separately solved content root),
    /// written change-guarded at the layout commit ([`Self::note_solved_extent`])
    /// and read tracked by [`Self::commit`].
    solved: Signal<Option<Size>>,
    /// The body rect of the last commit (the reveal's content frame).
    committed_body: Rc<std::cell::Cell<Option<Rect>>>,
    /// The bounds of the last commit (the bar's strips, node-local).
    committed_bounds: Rc<std::cell::Cell<Option<Rect>>>,
    /// The clip rect of the last commit ([`Self::clip`], else the
    /// body): where scrolled ink is cut.
    committed_clip: Rc<std::cell::Cell<Option<Rect>>>,
    /// The bar the runtime paints, if declared.
    bar: Option<crate::scrollbar::Scrollbar>,
    /// The viewport owes its APPEARANCE: set at construction (a
    /// mount) and by a reveal from a hidden subtree
    /// ([`Self::note_appearance`]); consumed by its first commit with a
    /// laid-out body (a hidden viewport does not commit).
    appear: Rc<std::cell::Cell<bool>>,
    /// Whether the last commit overflowed (`None` before the first):
    /// the fitting → overflowing transition flashes the bar.
    overflowed: Rc<std::cell::Cell<Option<bool>>>,
    track_part: Option<crate::scrollbar::BarPart>,
    thumb_part: Option<crate::scrollbar::BarPart>,
    /// The engine scrolls this viewport from the keyboard
    /// ([`Self::keyboard`]).
    keyboard: bool,
    /// The ArrowUp / ArrowDown step, computed by the declaring node
    /// ([`Self::arrow_step`]); `None`: the arrows are not bound.
    arrow_step: Option<ArrowStep>,
    /// The viewport follows its content's end ([`Self::stick_to_end`]).
    stick: Option<Rc<StickToEnd>>,
    /// The rect the viewport keeps in view ([`Self::follow`]) and the
    /// last one it revealed (the change guard).
    follow: Option<FollowRect>,
    /// Optional declaring-widget policy for the outward leg; ordinary follows always chain.
    follow_outward: Option<FollowOutward>,
    followed: Rc<std::cell::Cell<Option<SpaceRect<Content>>>>,
    /// The content inserted at the leading edge
    /// ([`Self::anchor_leading`]) and the total the last commit saw.
    anchor: Option<LeadingInserts>,
    #[allow(clippy::type_complexity)]
    anchor_position: Option<Rc<dyn Fn(&crate::GeometryCtx<'_>, Rect) -> Option<Point>>>,
    anchored: Rc<std::cell::Cell<Option<f64>>>,
    #[cfg(any(test, feature = "__test-support"))]
    counts: Rc<std::cell::Cell<(u32, u32)>>,
}

/// The declaring node as its widget type `W` — a bar part's owner.
fn declaring_node<W: crate::Widget>(node: &dyn crate::Widget) -> &W {
    (node as &dyn std::any::Any).downcast_ref::<W>().unwrap_or_else(|| {
        panic!(
            "scroll viewport bar parts declared for `{}` but its node is a `{}` — a part closure takes the \
             declaring widget itself",
            std::any::type_name::<W>(),
            node.type_name()
        )
    })
}

impl ScrollViewport {
    /// Declare a viewport scrolling `controller` on `axes`, with `edge` at the
    /// end of its range. Every declaration states its [`EdgePolicy`].
    pub fn new(controller: &ScrollController, axes: ScrollAxes, edge: EdgePolicy) -> Self {
        Self {
            controller: controller.clone(),
            axes,
            edge,
            children: false,
            viewport: None,
            clip: None,
            extent: None,
            fit_align: None,
            content_runs: None,
            solved: Signal::new(None),
            committed_body: Rc::new(std::cell::Cell::new(None)),
            committed_bounds: Rc::new(std::cell::Cell::new(None)),
            committed_clip: Rc::new(std::cell::Cell::new(None)),
            bar: None,
            appear: Rc::new(std::cell::Cell::new(true)),
            overflowed: Rc::new(std::cell::Cell::new(None)),
            track_part: None,
            thumb_part: None,
            keyboard: false,
            arrow_step: None,
            stick: None,
            follow: None,
            follow_outward: None,
            followed: Rc::new(std::cell::Cell::new(None)),
            anchor: None,
            anchor_position: None,
            anchored: Rc::new(std::cell::Cell::new(None)),
            #[cfg(any(test, feature = "__test-support"))]
            counts: Rc::new(std::cell::Cell::new((0, 0))),
        }
    }

    /// **The engine scrolls this viewport from the keyboard.** After
    /// the focused node and every node between it and this one leave a
    /// `KeyDown` `Ignored` (target → bubble, the wheel's order), PageUp /
    /// PageDown move the vertical offset by one body height and Home / End to
    /// the ends — through the clamp, as a user scroll (the bar re-arms;
    /// stick-to-bottom re-evaluates). A bound key the viewport could not move
    /// is still consumed: a viewport's keys never bubble into an outer
    /// scroller. A viewport that does not scroll vertically binds nothing.
    pub fn keyboard(mut self) -> Self {
        self.keyboard = true;
        self
    }

    /// **ArrowUp / ArrowDown scroll too**, by the step the declaring
    /// widget `W` computes (a list's row pitch); implies [`Self::keyboard`].
    pub fn arrow_step<W: crate::Widget>(mut self, step: impl Fn(&W) -> f32 + 'static) -> Self {
        self.keyboard = true;
        self.arrow_step = Some(Rc::new(move |node| step(declaring_node::<W>(node))));
        self
    }

    /// **The viewport follows its content's END** (a log, a
    /// streaming transcript): while it is STUCK, every commit that moves the
    /// extent or the body pins the vertical offset at the new end, the
    /// horizontal offset kept. It starts stuck (it opens at the end). Where a
    /// USER scroll (the wheel, a thumb drag, a viewport key — the controller's
    /// `user_scroll` generation) left the offset decides it: within 24 px of
    /// the end (`STICK_TO_END_SLOP`, measured before the extent moves)
    /// it is stuck, farther up it is not. Content growth alone never unsticks
    /// it, so a jump larger than the slop keeps following. A snap is not a
    /// reveal: no enclosing viewport moves.
    pub fn stick_to_end(mut self) -> Self {
        self.stick = Some(Rc::new(StickToEnd {
            stuck: std::cell::Cell::new(true),
            seen: std::cell::Cell::new(self.controller.user_scroll.peek()),
        }));
        self
    }

    /// **The rect this viewport keeps in view**, computed by the
    /// declaring widget `W` (the highlighted row of a popup list, a cursor's
    /// cell) in the controller's LOGICAL content frame, read TRACKED: a change
    /// of what it reads re-prepares the node. At each commit, when the rect
    /// differs from the one last revealed, the engine reveals it in this
    /// viewport at once (clamped `ensure_visible` — the same pass, so the
    /// frame paints it) and queues the outward chain (every enclosing viewport
    /// follows at the end of the tick, one frame later). The same rect again
    /// reveals nothing, so a wheel between two moves is never fought. `None`:
    /// nothing to follow.
    pub fn follow<W: crate::Widget>(
        mut self,
        rect: impl Fn(&W, &crate::GeometryCtx<'_>, Rect) -> Option<SpaceRect<Content>> + 'static,
    ) -> Self {
        self.follow = Some(Rc::new(move |ctx, bounds| {
            rect(declaring::<W>(ctx), ctx, bounds)
        }));
        self
    }

    /// Restrict only a follow's outward leg for framework editor declarations.
    /// The engine still positions its own viewport. Single-line fields use this
    /// for unfocused reading-start preparation; ordinary follows always chain.
    #[cfg(feature = "__runtime-internal")]
    #[doc(hidden)]
    pub fn follow_outward_when<W: crate::Widget>(
        mut self,
        allowed: impl Fn(&W, &crate::GeometryCtx<'_>, Rect) -> bool + 'static,
    ) -> Self {
        self.follow_outward = Some(Rc::new(move |ctx, bounds| {
            allowed(declaring::<W>(ctx), ctx, bounds)
        }));
        self
    }

    /// **Scroll anchoring for content inserted at the LEADING edge**
    /// (a newest-at-top log): `inserted` is the CUMULATIVE height (logical
    /// px) the declaring widget `W` has inserted above its content so far,
    /// read TRACKED. At each commit, after the extents, the engine adds the
    /// growth since the last commit to the vertical offset — clamped against
    /// the NEW extents, the horizontal offset kept — so a reader scrolled away
    /// stays on the same rows. A viewport at the start (offset.y 0) stays
    /// there: it follows the newest content. An anchor is not a reveal: no
    /// enclosing viewport moves. The total is an `f64` so a long-lived feed
    /// never rounds its deltas.
    pub fn anchor_leading<W: crate::Widget>(
        mut self,
        inserted: impl Fn(&W) -> f64 + 'static,
    ) -> Self {
        self.anchor = Some(Rc::new(move |ctx| inserted(declaring::<W>(ctx))));
        self
    }

    /// Restore a semantic position after extents are committed, before follow.
    /// The declaring widget supplies a one-shot content offset (for example a
    /// stable tile's new position after reflow). The runtime remains the sole
    /// offset/clamp owner. Returning None leaves ordinary scrolling untouched.
    pub fn anchor_to<W: crate::Widget>(
        mut self,
        position: impl Fn(&W) -> Option<Point> + 'static,
    ) -> Self {
        self.anchor_position = Some(Rc::new(move |ctx, _| position(declaring::<W>(ctx))));
        self
    }

    /// **The bar the runtime paints for this viewport**: its
    /// [`crate::ScrollbarKind`] (geometry, and whether it takes the pointer)
    /// and [`crate::ScrollbarMode`] (when it shows). Without it the viewport
    /// has no bar.
    pub fn scrollbar(mut self, kind: crate::ScrollbarKind, mode: crate::ScrollbarMode) -> Self {
        self.bar = Some(crate::scrollbar::Scrollbar::new(kind, mode));
        self
    }

    /// **The viewport APPEARS again** (a reveal from a hidden
    /// subtree): its next commit while shown flashes an overflowing `Auto`
    /// bar, as a mount does.
    pub(crate) fn note_appearance(&self) {
        self.appear.set(true);
    }

    /// **The bar's TRACK part**, read off the declaring widget `W`
    /// (the mounted node itself) and resolved over the kind's stock box (the
    /// `defaults::scroll_track` ink as a pill).
    pub fn track_part<W: crate::Widget>(
        mut self,
        part: impl for<'a> Fn(&'a W) -> &'a crate::SurfaceChrome + 'static,
    ) -> Self {
        self.track_part = Some(Rc::new(move |node| part(declaring_node::<W>(node))));
        self
    }

    /// **The bar's THUMB part**, read off the declaring widget `W`
    /// and resolved over the kind's stock box (the `defaults::scroll_thumb`
    /// ink as a pill).
    pub fn thumb_part<W: crate::Widget>(
        mut self,
        part: impl for<'a> Fn(&'a W) -> &'a crate::SurfaceChrome + 'static,
    ) -> Self {
        self.thumb_part = Some(Rc::new(move |node| part(declaring_node::<W>(node))));
        self
    }

    /// The declared bar, its parts attached (the runtime, at registration).
    pub(crate) fn bar(&self) -> Option<&crate::scrollbar::Scrollbar> {
        self.bar.as_ref()
    }

    /// Attach the parts to the bar and install its watches for the mounted
    /// `node` (the runtime, at registration).
    pub(crate) fn mount_bar(&self, node: crate::MountedNode) {
        let Some(bar) = &self.bar else { return };
        if let Some(part) = &self.track_part {
            bar.set_track_part(Rc::clone(part));
        }
        if let Some(part) = &self.thumb_part {
            bar.set_thumb_part(Rc::clone(part));
        }
        bar.watch(
            node,
            &self.controller,
            self.axes,
            Rc::clone(&self.committed_body),
            Rc::clone(&self.committed_bounds),
        );
    }

    /// The content is this node's arena children: the runtime translates them
    /// by the clamped offset and reveals a focused descendant.
    pub fn children(mut self) -> Self {
        self.children = true;
        self
    }

    /// The scrolling body inside the committed bounds (default: the bounds),
    /// computed by the declaring widget `W` — the mounted node itself.
    pub fn viewport<W: crate::Widget>(
        mut self,
        body: impl Fn(&W, &crate::GeometryCtx<'_>, Rect) -> Rect + 'static,
    ) -> Self {
        self.viewport = Some(Rc::new(move |ctx, bounds| {
            body(declaring::<W>(ctx), ctx, bounds)
        }));
        self
    }

    /// **Where this viewport's scrolled ink is cut**, computed by the
    /// declaring widget `W` — the mounted node itself. Default: the body
    /// ([`Self::viewport`]), which is right for almost every viewport.
    ///
    /// Declare it only where the ink must run past the body, and say why in
    /// the declaration. An editor's ink can: its text scrolls through its
    /// padding, which is not part of the body that scrolls. The framework's
    /// one declarer is `CodeArea`: its text starts in the padding beside the
    /// gutter, so a clip at its body (the text view) would cut its first
    /// column; it declares the text rect. (`TextArea` / `RichTextArea` keep
    /// the text family's overflow clip, which they have whether or not they
    /// scroll.)
    pub fn clip<W: crate::Widget>(
        mut self,
        clip: impl Fn(&W, &crate::GeometryCtx<'_>, Rect) -> Rect + 'static,
    ) -> Self {
        self.clip = Some(Rc::new(move |ctx, bounds| {
            clip(declaring::<W>(ctx), ctx, bounds)
        }));
        self
    }

    /// The content extent for the committed bounds, computed by the declaring
    /// widget `W` — the mounted node itself — and read tracked.
    pub fn extent<W: crate::Widget>(
        mut self,
        extent: impl Fn(&W, &crate::GeometryCtx<'_>, Rect) -> Size + 'static,
    ) -> Self {
        self.extent = Some(Rc::new(move |ctx, bounds| {
            extent(declaring::<W>(ctx), ctx, bounds)
        }));
        self
    }

    /// Where fitting content sits on an axis with slack (a `children` viewport).
    pub fn fit_align(mut self, align: impl Into<MappingValue<Alignment>>) -> Self {
        self.fit_align = Some(align.into());
        self
    }

    /// **The CONTENT owns the horizontal axis.** By default the
    /// window's direction owns it: in a right-to-left window the offset-0 end
    /// is the right one, the horizontal thumb starts at the right end of its
    /// track, a wheel's horizontal delta and a thumb drag mirror, and a reveal
    /// and the children's translation map through the mirror. A viewport whose
    /// content runs in a direction of its own — a code editor's lines are
    /// structurally left-to-right whatever the window (CodeArea) — declares
    /// that direction here, and every one of those reads it instead
    /// ([`Self::horizontal_runs`]). The bar's STRIPS stay the window's: chrome
    /// mirrors with the window, the axis does not.
    pub fn horizontal_content_direction(mut self, direction: LayoutDirection) -> Self {
        self.content_runs = Some(direction);
        self
    }

    /// The direction this viewport's horizontal offset runs in a window of
    /// `window` direction: the content's when it owns the axis
    /// ([`Self::horizontal_content_direction`]), else the window's.
    pub(crate) fn horizontal_runs(&self, window: LayoutDirection) -> LayoutDirection {
        self.content_runs.unwrap_or(window)
    }

    /// Whether the content is the node's arena children.
    pub(crate) fn has_children(&self) -> bool {
        self.children
    }

    /// The body rect of the last commit — `bounds` before the first.
    pub(crate) fn committed_body(&self, bounds: Rect) -> Rect {
        self.committed_body.get().unwrap_or(bounds)
    }

    /// **THE scrolled-content clip** for the node painted at
    /// `bounds`: the last commit's clip, moved with the node (a clip commits
    /// with its bounds; a node painted elsewhere — its bounds moved since —
    /// takes the clip at the same place inside it); `bounds` before the first
    /// commit. Read by the runtime's `children` scope and by
    /// [`crate::PaintCtx::scrolled`]; a test reads it as the content region.
    pub(crate) fn committed_clip(&self, bounds: Rect) -> Rect {
        match (self.committed_clip.get(), self.committed_bounds.get()) {
            (Some(clip), Some(at)) => Rect {
                origin: SpacePoint::<Committed>::new(
                    clip.origin.x + bounds.origin.x - at.origin.x,
                    clip.origin.y + bounds.origin.y - at.origin.y,
                ),
                size: clip.size,
            },
            _ => bounds,
        }
    }

    /// The layout solved this viewport's content root to `extent` (the layout
    /// commit). Change-guarded: an unchanged solve notifies nothing.
    pub(crate) fn note_solved_extent(&self, extent: Size) {
        let changed = self.solved.peek().is_none_or(|old| {
            (old.width - extent.width).abs() > EXTENT_CHANGE_EPS
                || (old.height - extent.height).abs() > EXTENT_CHANGE_EPS
        });
        if changed {
            self.solved.set(Some(extent));
        }
    }

    /// **The one extent commit.** Writes `viewport_size` (the body) and
    /// `content_size` (the declared extent, else the layout's solved extent)
    /// for `bounds`, each only on a genuine change. Runs in the node's
    /// geometry preparation under its widget tracking, so the extent's reads
    /// re-prepare the node when they change.
    pub(crate) fn commit(&self, ctx: &crate::GeometryCtx<'_>, bounds: Rect) {
        let old_bars = self.bar.as_ref().and_then(|bar| {
            self.committed_body.get().map(|body| {
                bar.previously_visible_bars(
                    self.horizontal_runs(ctx.direction),
                    body,
                    self.axes,
                    &self.controller,
                )
            })
        });
        let body_rect = self.viewport.as_ref().map_or(bounds, |f| f(ctx, bounds));
        // w5-81's resize test is the BODY's: a band that appears with an
        // overflow changes the scroll viewport, not the body (w5-115).
        let body_resized = self.committed_body.get().is_none_or(|old| {
            (old.size.width - body_rect.size.width).abs() > EXTENT_CHANGE_EPS
                || (old.size.height - body_rect.size.height).abs() > EXTENT_CHANGE_EPS
        });
        self.committed_body.set(Some(body_rect));
        self.committed_bounds.set(Some(bounds));
        self.committed_clip.set(Some(
            self.clip.as_ref().map_or(body_rect, |f| f(ctx, bounds)),
        ));
        let body = body_rect.size;
        let content = match &self.extent {
            Some(extent) => Some(extent(ctx, bounds)),
            None => self.solved.get(),
        };
        let c = &self.controller;
        let moved = |old: Size, new: Size| {
            (old.width - new.width).abs() > EXTENT_CHANGE_EPS
                || (old.height - new.height).abs() > EXTENT_CHANGE_EPS
        };
        #[cfg(any(test, feature = "__test-support"))]
        let (commits, sets) = self.counts.get();
        #[cfg(any(test, feature = "__test-support"))]
        let mut sets = sets;
        // w5-115 — the horizontal Interactive strip's band: trailing vertical
        // scroll range and the reveal inset, carried as the scroll viewport
        // (the body less the band). Paint and hit keep the body.
        let band = match (content, &self.bar) {
            (Some(content), Some(bar)) if self.axes.horizontal() => {
                crate::scrollbar::strip_band(bar.kind(), bar.mode(), content.width, body.width)
            }
            _ => 0.0,
        };
        if c.band.peek() != band {
            c.band.set(band);
        }
        // D-08 — the vertical strip's share of the trailing edge, decided on
        // the scroll viewport's height (the body less the horizontal band),
        // as `axis_bars` decides the vertical overflow.
        let trailing_band = match (content, &self.bar) {
            (Some(content), Some(bar)) if self.axes.vertical() => crate::scrollbar::strip_band(
                bar.kind(),
                bar.mode(),
                content.height,
                (body.height - band).max(0.0),
            ),
            _ => 0.0,
        };
        if c.trailing_band.peek() != trailing_band {
            c.trailing_band.set(trailing_band);
        }
        let viewport = Size {
            width: body.width,
            height: if self.axes.vertical() {
                (body.height - band).max(0.0)
            } else {
                body.height
            },
        };
        // w7-15b — a user scroll since the last commit re-decides the stuck
        // state, against the extents the user saw (before this commit moves
        // them).
        if let Some(stick) = &self.stick {
            let generation = c.user_scroll.peek();
            if stick.seen.replace(generation) != generation {
                let end = (c.content_size.peek().height - c.viewport_size.peek().height).max(0.0);
                stick
                    .stuck
                    .set(c.offset.peek().y >= end - STICK_TO_END_SLOP);
            }
        }
        let viewport_moved = moved(c.viewport_size.peek(), viewport);
        let extent_moved = content.is_some_and(|content| moved(c.content_size.peek(), content));
        if viewport_moved {
            c.viewport_size.set(viewport);
        }
        if let Some(content) = content {
            if moved(c.content_size.peek(), content) {
                #[cfg(any(test, feature = "__test-support"))]
                {
                    sets += 1;
                }
                openapp_trace::event!(
                    "scroll_viewport::commit_content_size",
                    "extent_w" => content.width as f64,
                    "extent_h" => content.height as f64,
                );
                c.content_size.set(content);
            }
        }
        // w7-15c (ruling Q2) — THE stored-offset clamp, the one every viewport
        // shares: when the extent or the scroll viewport moved, the stored
        // offset is clamped into the extents just committed (both axes,
        // change-guarded). Skipped while the body is unlaid or no extent is
        // known, so an offset set before the first layout survives. The ORDER is
        // pinned: extents → this clamp → stick_to_end / anchor_leading / follow,
        // so a stick or a follow is never undone by the clamp and the clamp
        // never fights an anchor.
        if (viewport_moved || extent_moved) && content.is_some() && body.height > 0.0 {
            let cur = c.offset.peek();
            c.offset.set_if_changed(clamp_scroll_offset(
                cur,
                c.content_size.peek(),
                c.viewport_size.peek(),
            ));
        }
        // w7-15b — a stuck viewport pins y at the new end (x kept); not a
        // user scroll, not a reveal.
        if self.stick.as_ref().is_some_and(|stick| stick.stuck.get())
            && c.viewport_size.peek().height > 0.0
        {
            let end = (c.content_size.peek().height - c.viewport_size.peek().height).max(0.0);
            let cur = c.offset.peek();
            c.offset.set_if_changed(Point::new(cur.x, end));
        }
        // w7-15b — the leading-edge anchor: the growth since the last commit
        // moves a scrolled-away offset with its rows (x kept, clamped against
        // the extents just committed); at the start it stays.
        if let Some(anchor) = &self.anchor {
            let total = anchor(ctx);
            if let Some(seen) = self.anchored.replace(Some(total)) {
                let cur = c.offset.peek();
                let delta = (total - seen) as f32;
                if delta != 0.0 && cur.y > 0.0 {
                    let end =
                        (c.content_size.peek().height - c.viewport_size.peek().height).max(0.0);
                    c.offset
                        .set_if_changed(Point::new(cur.x, (cur.y + delta).clamp(0.0, end)));
                }
            }
        }
        if let Some(anchor) = &self.anchor_position {
            if let Some(position) = anchor(ctx, bounds) {
                c.scroll_to(position);
            }
        }
        // w7-15b — the declared follow: a CHANGED rect is revealed here (the
        // same pass) and its shown place handed to the outward chain.
        if let Some(follow) = &self.follow {
            let rect = follow(ctx, bounds);
            if rect != self.followed.get() && c.viewport_size.peek().height > 0.0 {
                self.followed.set(rect);
                if let Some(rect) = rect {
                    let before = c.offset.peek();
                    c.ensure_visible(rect);
                    // w7-15c (ruling Q1) — a follow that MOVED the offset is
                    // scroll activity (w5-81: the bar shows, as NSScrollView
                    // flashes on any programmatic scroll); one that moved
                    // nothing notes nothing.
                    if c.offset.peek() != before {
                        c.note_scroll_activity();
                    }
                    let visual = self.visual_content(ctx.direction, rect);
                    let off = self.shown_offset(ctx.direction, bounds);
                    let clip = self.committed_clip(bounds);
                    let x0 = (body_rect.origin.x + visual.origin.x - off.x).max(clip.origin.x);
                    let y0 = (body_rect.origin.y + visual.origin.y - off.y).max(clip.origin.y);
                    let x1 = (body_rect.origin.x + visual.origin.x - off.x + visual.size.width)
                        .min(clip.origin.x + clip.size.width);
                    let y1 = (body_rect.origin.y + visual.origin.y - off.y + visual.size.height)
                        .min(clip.origin.y + clip.size.height);
                    if self
                        .follow_outward
                        .as_ref()
                        .is_none_or(|outward| outward(ctx, bounds))
                    {
                        ctx.arena
                            .mounted_node(ctx.widget_id())
                            .reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                                x0 - bounds.origin.x,
                                y0 - bounds.origin.y,
                                (x1 - x0).max(0.0),
                                (y1 - y0).max(0.0),
                            ));
                    }
                }
            }
        }
        self.flash_on_appearance(ctx, body_rect, body_resized, extent_moved);
        if viewport_moved || extent_moved || body_resized {
            if let (Some(bar), Some(old)) = (&self.bar, old_bars) {
                let new = if bar.visible_now() {
                    bar.bars(
                        ctx.direction,
                        self.horizontal_runs(ctx.direction),
                        body_rect,
                        self.axes,
                        c,
                    )
                } else {
                    [None, None]
                };
                if old != new {
                    let node = ctx.arena.mounted_node(ctx.widget_id());
                    for geometry in old.into_iter().chain(new).flatten() {
                        node.damage_scrollbar_rect(crate::frame::committed_rect_to_local(
                            geometry.track,
                            bounds.origin,
                        ));
                    }
                }
            }
        }
        // This commit can dirty the retained extent watch after the host flush.
        // Service that exact framework callback now; no user effects are run.
        // Its queued strips are drained against final geometry before painting.
        if let Some(bar) = &self.bar {
            bar.settle_extent_damage();
        }
        #[cfg(any(test, feature = "__test-support"))]
        self.counts.set((commits + 1, sets));
    }

    /// **The appearance rule** (the macOS overlay scroller's): an
    /// `Auto` bar on an OVERFLOWING viewport shows for its autohide window
    /// when the viewport appears — its first commit while shown after a mount
    /// or a reveal — or when its content STARTS to overflow while shown (the
    /// extent moved across the body; a resize, where the body moved, is no
    /// appearance). Later growth, a sibling's rebuild or a theme change
    /// re-commit without a flash. `Always` / `Never` bars do not re-arm.
    fn flash_on_appearance(
        &self,
        ctx: &crate::GeometryCtx<'_>,
        body: Rect,
        body_moved: bool,
        extent_moved: bool,
    ) {
        let Some(bar) = &self.bar else { return };
        // A body not laid out yet (a rebuilt node's commit before its first
        // layout) has not appeared: nothing is consumed or recorded.
        if body.size.width <= 0.0 || body.size.height <= 0.0 {
            return;
        }
        let [v, h] = bar.bars(
            ctx.direction,
            self.horizontal_runs(ctx.direction),
            body,
            self.axes,
            &self.controller,
        );
        let overflows = v.is_some() || h.is_some();
        let was = self.overflowed.replace(Some(overflows));
        let crossed = was == Some(false) && overflows && extent_moved && !body_moved;
        let appeared = self.appear.get();
        if !appeared && !crossed {
            return;
        }
        // No shown-check: a viewport inside a hidden subtree never commits
        // (w5-75's walk stops at a hidden root — pinned by conf_6
        // `a_viewport_in_a_hidden_tab_commits_nothing`), so every commit that
        // reaches here is a shown one.
        self.appear.set(false);
        if !overflows {
            return;
        }
        if appeared {
            // The frame that mounts or reveals the node paints all of it.
            bar.rearm_with_node_paint();
        } else {
            bar.rearm();
        }
    }

    /// Test-support: `(commits, content_size writes)` this declaration made —
    /// the commit runs every preparation; it writes only on a change.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn commit_counts(&self) -> (u32, u32) {
        self.counts.get()
    }

    /// The child scroll translation a `children` viewport's arena children are
    /// painted, hit and published under: the offset clamped per axis, an axis
    /// the viewport does not scroll pinned to 0, the fit-align pad on a fitting
    /// axis, and the horizontal offset mirrored in RTL (offsets are logical).
    pub(crate) fn child_scroll(&self) -> MappingValue<Option<Point>> {
        let horizontal = self.axes.horizontal();
        let vertical = self.axes.vertical();
        let align = self
            .fit_align
            .clone()
            .unwrap_or_else(|| MappingValue::from(Alignment::TopLeft));
        MappingValue::<Point>::from(self.controller.offset.clone())
            .zip::<Size>(self.controller.content_size.clone())
            .zip::<Size>(self.controller.viewport_size.clone())
            .zip::<(bool, bool)>((horizontal, vertical))
            .zip::<Alignment>(align)
            .zip::<Option<LayoutDirection>>(self.content_runs)
            .with_direction(
                |(
                    ((((requested, content), viewport), (horizontal, vertical)), align),
                    content_runs,
                ),
                 window| {
                    // w5-154: the content's direction when it owns the axis.
                    let direction = content_runs.unwrap_or(window);
                    let mut offset = clamp_scroll_offset(requested, content, viewport);
                    if !horizontal {
                        offset.x = 0.0;
                    }
                    if !vertical {
                        offset.y = 0.0;
                    }
                    // The fit-align pad: on an axis where the content FITS (positive
                    // slack, non-zero content) the content sits at `slack * anchor`;
                    // subtracting the pixel-snapped pad from the offset shifts it by
                    // `+pad` under the one translate.
                    let pad = align.resolve_directed(viewport, content, direction);
                    if viewport.width - content.width > 0.0 && content.width > 0.0 {
                        offset.x -= pad.x.round();
                    }
                    if viewport.height - content.height > 0.0 && content.height > 0.0 {
                        offset.y -= pad.y.round();
                    }
                    if horizontal && content.width > viewport.width {
                        offset.x =
                            direction.leading_offset(content.width - viewport.width, offset.x);
                    }
                    Some(offset)
                },
            )
    }

    /// Reveal `content_rect` (visual, relative to the body origin, offset-free)
    /// inside this viewport: the logical rect handed to
    /// [`ScrollController::ensure_visible`], a no-op when already visible.
    pub(crate) fn reveal(&self, window: LayoutDirection, content_rect: SpaceRect<Content>) {
        let direction = self.horizontal_runs(window);
        let size = self.controller.content_size.peek();
        let logical = direction.logical_content(
            SpaceRect::<Content>::new(0.0, 0.0, size.width, size.height),
            content_rect,
        );
        self.controller.ensure_visible(logical);
    }

    /// `logical` (the controller's frame: horizontal offsets
    /// from the reading edge, the frame `ScrollController::ensure_visible`
    /// takes) as the VISUAL content rect the reveal walk carries: mirrored
    /// across the content in a right-to-left horizontal axis, unchanged
    /// otherwise (the mirror is its own inverse).
    pub(crate) fn visual_content(
        &self,
        window: LayoutDirection,
        logical: SpaceRect<Content>,
    ) -> SpaceRect<Content> {
        let size = self.controller.content_size.peek();
        self.horizontal_runs(window).logical_content(
            SpaceRect::<Content>::new(0.0, 0.0, size.width, size.height),
            logical,
        )
    }

    /// The translation this viewport's content shows under
    /// for `bounds`: [`Self::child_scroll`] resolved now (the clamp, an
    /// unscrolled axis pinned, the fit pad, the RTL mirror). The chained
    /// reveal reads it to carry a revealed rect outward.
    pub(crate) fn shown_offset(&self, window: LayoutDirection, bounds: Rect) -> Point {
        crate::Mapping::new()
            .child_scroll(self.child_scroll())
            .resolve(window, bounds)
            .scroll
            .unwrap_or_else(|| Point::new(0.0, 0.0))
    }

    /// Apply one wheel / trackpad event to this viewport: the effective
    /// per-axis delta (the horizontal one mirrored in RTL — offsets are
    /// logical), clamped by [`clamp_scroll_offset`]. A zero effective delta is
    /// consumed (a scrollbar re-arm; nothing anywhere could move). A move is
    /// consumed; no move follows the [`EdgePolicy`]. Every consumption bumps
    /// [`ScrollController::user_scroll_signal`].
    /// Set one axis' offset to `value` (clamped to the live
    /// extents), the thumb drag's and page-jump's write. Returns whether the
    /// offset moved.
    pub(crate) fn scroll_axis_to(&self, axis: crate::ScrollbarAxis, value: f32) -> bool {
        let c = &self.controller;
        let before = c.offset.peek();
        let target = match axis {
            crate::ScrollbarAxis::Vertical => Point::new(before.x, value),
            crate::ScrollbarAxis::Horizontal => Point::new(value, before.y),
        };
        let after = clamp_scroll_offset(target, c.content_size.peek(), c.viewport_size.peek());
        c.offset.set_if_changed(after)
    }

    /// The offset along `axis`.
    pub(crate) fn offset_along(&self, axis: crate::ScrollbarAxis) -> f32 {
        let o = self.controller.offset.peek();
        match axis {
            crate::ScrollbarAxis::Vertical => o.y,
            crate::ScrollbarAxis::Horizontal => o.x,
        }
    }

    /// A thumb drag or a page-jump is a user scroll, as the
    /// wheel is: bump the generation (the bar re-arms, stick-to-bottom
    /// re-evaluates).
    pub(crate) fn note_user_scroll(&self) {
        let c = &self.controller;
        c.note_user_scroll();
    }

    /// **Apply one key to this viewport** (the runtime, after the
    /// path left it `Ignored`): `Ignored` unless [`Self::keyboard`] binds it.
    pub(crate) fn apply_key(
        &self,
        node: &dyn crate::Widget,
        key: &openapp_platform::Key,
    ) -> EventResult {
        use openapp_platform::Key;
        if !self.keyboard || !self.axes.vertical() {
            return EventResult::Ignored;
        }
        let c = &self.controller;
        let page = c.viewport_size.peek().height;
        let max_y = (c.content_size.peek().height - page).max(0.0);
        let before = c.offset.peek();
        let y = match key {
            Key::PageUp => before.y - page,
            Key::PageDown => before.y + page,
            Key::Home => 0.0,
            Key::End => max_y,
            Key::ArrowUp => match &self.arrow_step {
                Some(step) => before.y - step(node),
                None => return EventResult::Ignored,
            },
            Key::ArrowDown => match &self.arrow_step {
                Some(step) => before.y + step(node),
                None => return EventResult::Ignored,
            },
            _ => return EventResult::Ignored,
        };
        self.scroll_axis_to(crate::ScrollbarAxis::Vertical, y);
        c.note_user_scroll();
        let after = c.offset.peek().y;
        openapp_trace::event!(
            "scroll_area::scroll",
            "axis" => "vertical",
            "delta_y" => (after - before.y) as f64,
            "offset_y" => after as f64,
        );
        EventResult::Handled
    }

    /// A nonzero wheel has work on one of this viewport's declared axes.
    /// Zero-delta events keep the existing scrollbar re-arm path.
    pub(crate) fn accepts_wheel_axes(&self, delta_x: f32, delta_y: f32) -> bool {
        (delta_x != 0.0 && self.axes.horizontal()) || (delta_y != 0.0 && self.axes.vertical())
    }
    pub(crate) fn chains_other_wheel_axes(&self, delta_x: f32, delta_y: f32) -> bool {
        self.edge == EdgePolicy::Chain
            && (delta_x != 0.0 || delta_y != 0.0)
            && !self.accepts_wheel_axes(delta_x, delta_y)
    }

    pub(crate) fn apply_wheel(
        &self,
        delta_x: f32,
        delta_y: f32,
        window: LayoutDirection,
    ) -> EventResult {
        let direction = self.horizontal_runs(window);
        let dx = if self.axes.horizontal() {
            direction.delta(delta_x)
        } else {
            0.0
        };
        let dy = if self.axes.vertical() { delta_y } else { 0.0 };
        let c = &self.controller;
        if dx == 0.0 && dy == 0.0 {
            // A lifecycle event with no movement re-arms this viewport. A
            // movement on an axis this viewport does not own must reach its
            // scrolling ancestor, including through contained text editors.
            if delta_x != 0.0 || delta_y != 0.0 {
                return EventResult::Ignored;
            }
            c.note_user_scroll();
            return EventResult::Handled;
        }
        let before = c.offset.peek();
        let after = clamp_scroll_offset(
            Point::new(before.x + dx, before.y + dy),
            c.content_size.peek(),
            c.viewport_size.peek(),
        );
        let moved = (after.x - before.x).abs() >= f32::EPSILON
            || (after.y - before.y).abs() >= f32::EPSILON;
        if moved {
            c.offset.set(after);
            openapp_trace::event!(
                "scroll_area::scroll",
                "axis" => if (after.x - before.x).abs() >= f32::EPSILON { "horizontal" } else { "vertical" },
                "offset_x" => after.x as f64,
                "delta_x" => delta_x as f64,
                "delta_y" => delta_y as f64,
                "offset_y" => after.y as f64,
            );
        }
        if moved || self.edge == EdgePolicy::Contain {
            c.note_user_scroll();
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
}

/// Framework-only prediction for an editor's precise damage escalation.
#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub fn editor_reveal_offset(
    previous: f32,
    viewport: f32,
    content: f32,
    start: f32,
    width: f32,
) -> f32 {
    reveal_along(previous, viewport, start, width).clamp(0.0, (content - viewport).max(0.0))
}

/// Lifetime owner for a [`ScrollController::link_vertical`] link. No scroll
/// offsets or extent copies are stored here; existing controllers remain owners.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct VerticalScrollLink {
    _forward: openapp_signals::EffectHandle,
    _backward: openapp_signals::EffectHandle,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 200 × 200 viewport over 1000 × 1000 of content: max offset (800, 800).
    fn decl(axes: ScrollAxes, edge: EdgePolicy) -> ScrollViewport {
        let controller = ScrollController::new();
        controller.content_size.set(Size {
            width: 1000.0,
            height: 1000.0,
        });
        controller.viewport_size.set(Size {
            width: 200.0,
            height: 200.0,
        });
        ScrollViewport::new(&controller, axes, edge)
    }

    const LTR: LayoutDirection = LayoutDirection::Ltr;

    #[test]
    fn a_wheel_advances_by_its_delta_and_clamps_to_content_minus_viewport() {
        let d = decl(ScrollAxes::Vertical, EdgePolicy::Chain);
        assert_eq!(d.apply_wheel(0.0, 100.0, LTR), EventResult::Handled);
        assert_eq!(d.controller.offset.peek(), Point::new(0.0, 100.0));
        assert_eq!(d.apply_wheel(0.0, 10_000.0, LTR), EventResult::Handled);
        assert_eq!(
            d.controller.offset.peek().y,
            800.0,
            "clamps at content − viewport"
        );
        assert_eq!(d.apply_wheel(0.0, -10_000.0, LTR), EventResult::Handled);
        assert_eq!(d.controller.offset.peek().y, 0.0, "clamps at the origin");
    }

    #[test]
    fn at_an_edge_chain_hands_the_wheel_on_and_contain_keeps_it() {
        let chain = decl(ScrollAxes::Vertical, EdgePolicy::Chain);
        let contain = decl(ScrollAxes::Vertical, EdgePolicy::Contain);
        // At rest both sit at the top: an upward wheel cannot move either.
        assert_eq!(chain.apply_wheel(0.0, -40.0, LTR), EventResult::Ignored);
        assert_eq!(contain.apply_wheel(0.0, -40.0, LTR), EventResult::Handled);
        assert_eq!(
            chain.controller.user_scroll.peek(),
            0,
            "an unconsumed wheel is no user scroll"
        );
        assert_eq!(
            contain.controller.user_scroll.peek(),
            1,
            "a Contain consumption is a user scroll"
        );
        assert_eq!(chain.controller.offset.peek().y, 0.0);
        assert_eq!(contain.controller.offset.peek().y, 0.0);
    }

    #[test]
    fn a_zero_effective_delta_is_consumed_and_counts_as_a_user_scroll() {
        let d = decl(ScrollAxes::Vertical, EdgePolicy::Chain);
        // A genuine zero-delta lifecycle event re-arms the viewport.
        assert_eq!(d.apply_wheel(0.0, 0.0, LTR), EventResult::Handled);
        assert_eq!(d.controller.offset.peek(), Point::ZERO);
        assert_eq!(d.controller.user_scroll.peek(), 1);
    }

    #[test]
    fn orthogonal_wheels_chain_without_rearming_or_moving_the_inner_viewport() {
        for axes in [ScrollAxes::Horizontal, ScrollAxes::Vertical] {
            for edge in [EdgePolicy::Chain, EdgePolicy::Contain] {
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    let d = decl(axes, edge);
                    let (dx, dy) = if axes == ScrollAxes::Horizontal {
                        (0.0, 40.0)
                    } else {
                        (40.0, 0.0)
                    };
                    assert_eq!(d.apply_wheel(dx, dy, direction), EventResult::Ignored);
                    assert_eq!(d.controller.offset.peek(), Point::ZERO);
                    assert_eq!(d.controller.user_scroll.peek(), 0);
                }
            }
        }
    }

    #[test]
    fn a_move_bumps_the_user_scroll_generation() {
        let d = decl(ScrollAxes::Both, EdgePolicy::Chain);
        let _ = d.apply_wheel(10.0, 10.0, LTR);
        let _ = d.apply_wheel(10.0, 10.0, LTR);
        assert_eq!(d.controller.user_scroll.peek(), 2);
    }

    /// Per axis: a rect that FITS moves the offset minimally; one
    /// that does not fit moves nothing while it intersects the viewport and
    /// aligns its START when it lies wholly outside. Offsets are logical; the
    /// RTL mirroring sits one level up, in `ScrollViewport::reveal`.
    #[test]
    fn ensure_visible_moves_an_oversized_rect_only_when_it_lies_outside() {
        let at = |x: f32, y: f32| {
            let d = decl(ScrollAxes::Both, EdgePolicy::Chain);
            d.controller.offset.set(Point::new(x, y));
            d
        };
        // (case, rect in content coordinates, expected offset); the viewport
        // is 200 × 200 at (300, 300).
        let vertical: [(&str, SpaceRect<Content>, Point); 8] = [
            (
                "fits, below",
                SpaceRect::<Content>::new(350.0, 600.0, 10.0, 50.0),
                Point::new(300.0, 450.0),
            ),
            (
                "fits, above",
                SpaceRect::<Content>::new(350.0, 100.0, 10.0, 50.0),
                Point::new(300.0, 100.0),
            ),
            (
                "oversized, covers",
                SpaceRect::<Content>::new(350.0, 200.0, 10.0, 400.0),
                Point::new(300.0, 300.0),
            ),
            (
                "oversized, starts at the offset",
                SpaceRect::<Content>::new(350.0, 300.0, 10.0, 400.0),
                Point::new(300.0, 300.0),
            ),
            (
                "oversized, starts inside, overflows the end",
                SpaceRect::<Content>::new(350.0, 350.0, 10.0, 400.0),
                Point::new(300.0, 300.0),
            ),
            (
                "oversized, ends inside, starts above",
                SpaceRect::<Content>::new(350.0, 100.0, 10.0, 300.0),
                Point::new(300.0, 300.0),
            ),
            (
                "oversized, wholly below",
                SpaceRect::<Content>::new(350.0, 600.0, 10.0, 300.0),
                Point::new(300.0, 600.0),
            ),
            (
                "oversized, wholly above",
                SpaceRect::<Content>::new(350.0, 0.0, 10.0, 250.0),
                Point::new(300.0, 0.0),
            ),
        ];
        let mut failures = Vec::new();
        for (case, rect, want) in vertical {
            let d = at(300.0, 300.0);
            d.controller.ensure_visible(rect);
            if d.controller.offset.peek() != want {
                failures.push(format!(
                    "vertical {case}: offset {:?}, want {want:?}",
                    d.controller.offset.peek()
                ));
            }
            // The same case on the horizontal axis.
            let d = at(300.0, 300.0);
            let flipped = SpaceRect::<Content>::new(
                rect.origin.y,
                rect.origin.x,
                rect.size.height,
                rect.size.width,
            );
            d.controller.ensure_visible(flipped);
            let want = Point::new(want.y, want.x);
            if d.controller.offset.peek() != want {
                failures.push(format!(
                    "horizontal {case}: offset {:?}, want {want:?}",
                    d.controller.offset.peek()
                ));
            }
        }
        // The horizontal axis under RTL, through the reveal: an oversized rect
        // wholly outside at the logical end (the VISUAL left) aligns its
        // logical start. Logical x 600..900 of 1000 is visual x 100..400.
        let d = at(300.0, 300.0);
        d.reveal(
            LayoutDirection::Rtl,
            SpaceRect::<Content>::new(100.0, 350.0, 300.0, 10.0),
        );
        if d.controller.offset.peek() != (Point::new(600.0, 300.0)) {
            failures.push(format!(
                "horizontal under RTL, oversized, wholly outside: offset {:?}, want x 600",
                d.controller.offset.peek()
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-111] ensure_visible per axis:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn the_horizontal_delta_is_mirrored_in_rtl() {
        let ltr = decl(ScrollAxes::Both, EdgePolicy::Chain);
        let rtl = decl(ScrollAxes::Both, EdgePolicy::Chain);
        ltr.controller.offset.set(Point::new(400.0, 0.0));
        rtl.controller.offset.set(Point::new(400.0, 0.0));
        let _ = ltr.apply_wheel(50.0, 0.0, LayoutDirection::Ltr);
        let _ = rtl.apply_wheel(50.0, 0.0, LayoutDirection::Rtl);
        assert_eq!(ltr.controller.offset.peek().x, 450.0);
        assert_eq!(
            rtl.controller.offset.peek().x,
            350.0,
            "offsets are logical: RTL mirrors the delta"
        );
    }

    /// A viewport whose CONTENT owns the horizontal axis runs it in
    /// the content's direction in every window: the wheel and the child
    /// translation do not mirror in RTL.
    #[test]
    fn a_content_owned_axis_does_not_mirror_with_the_window() {
        crate::runtime::tests_support::on_main(|| {
            let d = decl(ScrollAxes::Both, EdgePolicy::Chain)
                .horizontal_content_direction(LayoutDirection::Ltr);
            d.controller.offset.set(Point::new(400.0, 0.0));
            let _ = d.apply_wheel(50.0, 0.0, LayoutDirection::Rtl);
            assert_eq!(
                d.controller.offset.peek().x,
                450.0,
                "the content's left-to-right axis takes the delta as it is"
            );
            d.controller.offset.set(Point::new(300.0, 0.0));
            assert_eq!(
                resolved(&d, LayoutDirection::Rtl).x,
                300.0,
                "the translation does not mirror"
            );
        });
    }

    /// Commit `decl` over `bounds` with a detached geometry context.
    fn commit(decl: &ScrollViewport, bounds: Rect) {
        let theme = openapp_style::ComputedStyle::root_default();
        let app_theme = openapp_style::Theme::light();
        let arena = crate::WidgetArena::new();
        // This pure declaration fixture explicitly supplies its native canvas.
        let viewport = SpaceRect::<openapp_geo::space::Window>::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        );
        let ctx = crate::GeometryCtx::new_detached(
            &theme,
            &app_theme,
            &arena,
            // Fixture id: inert placeholder; these callbacks address no node.
            openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap()),
            viewport,
            1.0,
            LTR,
        );
        decl.commit(&ctx, bounds);
    }

    #[test]
    fn the_commit_writes_an_extent_once_per_genuine_change() {
        crate::runtime::tests_support::on_main(|| {
            let controller = ScrollController::new();
            let decl = ScrollViewport::new(&controller, ScrollAxes::Vertical, EdgePolicy::Chain);
            let bounds = Rect::new(0.0, 0.0, 200.0, 100.0);
            decl.note_solved_extent(Size {
                width: 200.0,
                height: 900.0,
            });
            commit(&decl, bounds);
            assert_eq!(
                controller.viewport_size.peek(),
                Size {
                    width: 200.0,
                    height: 100.0
                }
            );
            assert_eq!(
                controller.content_size.peek(),
                Size {
                    width: 200.0,
                    height: 900.0
                }
            );
            assert_eq!(decl.commit_counts(), (1, 1));
            // The same solve, and a sub-epsilon jitter of it: no write.
            decl.note_solved_extent(Size {
                width: 200.0,
                height: 900.0,
            });
            commit(&decl, bounds);
            decl.note_solved_extent(Size {
                width: 200.25,
                height: 899.75,
            });
            commit(&decl, bounds);
            assert_eq!(
                decl.commit_counts(),
                (3, 1),
                "an unchanged extent is committed but not written"
            );
            assert_eq!(
                controller.content_size.peek(),
                Size {
                    width: 200.0,
                    height: 900.0
                }
            );
            // A genuine change: written once.
            decl.note_solved_extent(Size {
                width: 200.0,
                height: 950.0,
            });
            commit(&decl, bounds);
            assert_eq!(decl.commit_counts(), (4, 2));
            assert_eq!(controller.content_size.peek().height, 950.0);
        });
    }

    fn resolved(decl: &ScrollViewport, direction: LayoutDirection) -> Point {
        crate::Mapping::new()
            .child_scroll(decl.child_scroll())
            .resolve(direction, Rect::new(0.0, 0.0, 200.0, 200.0))
            .scroll
            .expect("a children viewport translates")
    }

    #[test]
    fn the_child_translation_clamps_pins_the_other_axis_and_mirrors_in_rtl() {
        crate::runtime::tests_support::on_main(|| {
            let d = decl(ScrollAxes::Vertical, EdgePolicy::Chain);
            d.controller.offset.set(Point::new(50.0, 5_000.0));
            assert_eq!(
                resolved(&d, LTR),
                Point::new(0.0, 800.0),
                "clamped; X pinned on a vertical viewport"
            );
            let both = decl(ScrollAxes::Both, EdgePolicy::Chain);
            both.controller.offset.set(Point::new(300.0, 0.0));
            assert_eq!(resolved(&both, LTR).x, 300.0);
            assert_eq!(
                resolved(&both, LayoutDirection::Rtl).x,
                500.0,
                "RTL: the logical offset mirrors (800 − 300)"
            );
        });
    }

    #[test]
    fn fitting_content_sits_at_its_fit_alignment() {
        crate::runtime::tests_support::on_main(|| {
            let controller = ScrollController::new();
            controller.content_size.set(Size {
                width: 100.0,
                height: 50.0,
            });
            controller.viewport_size.set(Size {
                width: 200.0,
                height: 200.0,
            });
            let d = ScrollViewport::new(&controller, ScrollAxes::Both, EdgePolicy::Chain)
                .fit_align(Alignment::Center);
            assert_eq!(
                resolved(&d, LTR),
                Point::new(-50.0, -75.0),
                "centred: the pad is half the slack"
            );
        });
    }

    #[test]
    fn a_reveal_scrolls_the_minimum_to_show_the_rect() {
        let d = decl(ScrollAxes::Vertical, EdgePolicy::Chain);
        d.reveal(LTR, SpaceRect::<Content>::new(0.0, 500.0, 50.0, 40.0));
        assert_eq!(
            d.controller.offset.peek().y,
            340.0,
            "the rect's bottom meets the viewport's bottom"
        );
        d.reveal(LTR, SpaceRect::<Content>::new(0.0, 400.0, 50.0, 40.0));
        assert_eq!(
            d.controller.offset.peek().y,
            340.0,
            "an already-visible rect does not scroll"
        );
    }

    #[test]
    fn an_axis_the_viewport_does_not_scroll_is_dropped() {
        let d = decl(ScrollAxes::Vertical, EdgePolicy::Chain);
        let _ = d.apply_wheel(50.0, 50.0, LTR);
        assert_eq!(d.controller.offset.peek(), Point::new(0.0, 50.0));
        let h = decl(ScrollAxes::Horizontal, EdgePolicy::Chain);
        let _ = h.apply_wheel(50.0, 50.0, LTR);
        assert_eq!(h.controller.offset.peek(), Point::new(50.0, 0.0));
    }
}
