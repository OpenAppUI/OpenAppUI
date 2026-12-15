//! **THE scroll thumb.** A declared scroll viewport
//! ([`crate::ScrollViewport::scrollbar`]) names its bar's [`ScrollbarKind`]
//! and [`ScrollbarMode`], and styles it only through its kind-typed parts
//! ([`crate::ScrollViewport::track_part`] / [`crate::ScrollViewport::thumb_part`],
//! each resolved over the kind's stock box). The runtime computes the one
//! geometry ([`ScrollbarBar`]) and paints it once, in the declaring node's
//! after-children slot: inside the node's transform, clip and group-opacity
//! brackets (so a disabled host's thumb dims with it), never translated by the
//! child scroll.
//!
//! Visibility is one predicate — the mode, the axis overflowing, and under
//! [`ScrollbarMode::Auto`] the autohide deadline or a live drag. Paint reads it
//! untracked; a change of it damages the bar's strips only
//! ([`crate::MountedNode::damage_rect`]), never the viewport's whole box.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::space::{
    Committed, Content, Local, Point as SpacePoint, Rect as SpaceRect, Window,
};
use openapp_geo::{LayoutDirection, Size, WidgetId};
type Rect = SpaceRect<Committed>;
type Point = SpacePoint<Content>;
use openapp_signals::Signal;

use crate::{PaintCtx, ScrollAxes, ScrollController, ScrollbarAutohide, SurfaceChrome};

/// How long an [`ScrollbarMode::Auto`] bar stays after the last scroll
/// activity (the macOS overlay timing).
pub(crate) const AUTOHIDE: Duration = Duration::from_secs(2);

/// **What a viewport's bar is** — its geometry and whether it takes the
/// pointer. The kind picks the stock track / thumb boxes its parts restyle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrollbarKind {
    /// The overlay scrollbar: a 12 px strip on the trailing edge (vertical)
    /// and the bottom edge (horizontal), a pill track and a pill thumb at
    /// least 24 px long. Both strips run the full length of the body and meet
    /// in the corner. A visible Interactive thumb takes the pointer: a drag,
    /// and a press on the track snaps the thumb centre under the cursor.
    Interactive,
    /// A position indicator: a 3 px thumb, 2 px in from the trailing edge
    /// (vertical) or the bottom edge (horizontal), at least 20 px long, no
    /// track. It never takes the pointer (the popup lists; ColumnView's
    /// horizontal bar).
    Indicator,
}

impl ScrollbarKind {
    /// The strip's cross-axis thickness.
    pub(crate) fn thickness(self) -> f32 {
        match self {
            Self::Interactive => 12.0,
            Self::Indicator => 3.0,
        }
    }

    /// The gap between the strip and the body's trailing edge.
    fn inset(self) -> f32 {
        match self {
            Self::Interactive => 0.0,
            Self::Indicator => 2.0,
        }
    }

    /// The thumb's minimum length.
    fn min_length(self) -> f32 {
        match self {
            Self::Interactive => 24.0,
            Self::Indicator => 20.0,
        }
    }

    /// How far the content must exceed the body before the axis has a bar.
    /// Interactive: 1 px — the measure path commits a fitting max-content
    /// leaf's width CEILED to the next whole pixel, so under a fractional body
    /// a strict gate would paint a stray thumb on content that fits; 1 px is
    /// exactly the ceil granularity. The popup lists' Indicator keeps its
    /// strict gate.
    fn overflow_eps(self) -> f32 {
        match self {
            Self::Interactive => 1.0,
            Self::Indicator => 0.0,
        }
    }

    /// Whether the kind paints a track under its thumb.
    fn has_track(self) -> bool {
        matches!(self, Self::Interactive)
    }
}

/// When a viewport's bar is painted.
///
/// **Honest naming.** The transient mode is auto-hide-on-scroll-**activity**
/// (the bar shows for ~2 s after the last user scroll and while a thumb drag
/// is live, then hides), NOT pointer-hover — so it is named `Auto`, not
/// `OnHover`.
///
/// `Copy` (build-time-fixed, not reactive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ScrollbarMode {
    /// Always painted while the axis overflows ("always **when
    /// scrollable**").
    Always,
    /// **Default.** Shown for ~2 s after each scroll that shows the bar
    /// ([`crate::ScrollController::scroll_activity_signal`]) and when an overflowing
    /// viewport appears (a mount, a reveal, content starting to
    /// overflow), and while a thumb drag is live; then the autohide wake
    /// hides it. A hidden bar takes no pointer.
    #[default]
    Auto,
    /// Never painted, and never interactive: a press on its strip is the
    /// content's. Wheel and keyboard scrolling are unaffected.
    Never,
}

/// Which strip of a declared viewport a [`ScrollbarBar`] runs in: the bottom
/// strip scrolls horizontally, the trailing strip (the left one under RTL)
/// vertically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollbarAxis {
    /// The bottom strip.
    Horizontal,
    /// The trailing strip.
    Vertical,
}

/// **One axis' resolved bar**, in the body's paint space (RTL-mirrored): the
/// strip, the thumb inside it, and the travel that maps a thumb move to a
/// scroll offset. The runtime paints exactly these rects and hit-tests the
/// same ones, so the painted thumb is the hit thumb. Its thickness, inset and
/// minimum length come from the viewport's [`ScrollbarKind`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollbarBar {
    /// The axis.
    pub(crate) axis: ScrollbarAxis,
    /// The strip the thumb runs in.
    pub(crate) track: Rect,
    /// The thumb.
    pub(crate) thumb: Rect,
    /// The thumb's travel along the track.
    pub(crate) travel: f32,
    /// The axis' maximum scroll offset.
    pub(crate) max_offset: f32,
}

/// **A thumb drag the runtime owns**: the viewport node, the axis,
/// the pointer's window coordinate along the axis at the press, the offset the
/// drag starts from (after a page-jump's snap) and the screen→offset ratio
/// PINNED at the press (a mid-drag extent change must not rescale the mapping
/// under the cursor — bug #13).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ThumbDrag {
    pub(crate) node: WidgetId,
    pub(crate) axis: ScrollbarAxis,
    origin: f32,
    origin_offset: f32,
    ratio: f32,
}

impl ThumbDrag {
    /// A press at `p` (the viewport node's space; `window` is the same point
    /// in window space) on `bar`: the drag it begins and the page-jump target
    /// — `None` on the thumb (the drag starts from `offset`, the current
    /// offset along the axis); elsewhere on the track the thumb's CENTRE snaps
    /// under the pointer.
    pub(crate) fn press(
        node: WidgetId,
        bar: &ScrollbarBar,
        p: SpacePoint<Committed>,
        window: SpacePoint<Window>,
        runs: LayoutDirection,
        offset: f32,
    ) -> (Self, Option<f32>) {
        let t = bar.track;
        let (along, length, origin) = match bar.axis {
            ScrollbarAxis::Vertical => (p.y - t.origin.y, bar.thumb.size.height, window.y),
            ScrollbarAxis::Horizontal => {
                // The horizontal offset-0 end is the RIGHT one when the axis
                // runs right-to-left (`runs`: the viewport's
                // `horizontal_runs`, w5-154).
                let along = if runs == LayoutDirection::Rtl {
                    t.origin.x + t.size.width - p.x
                } else {
                    p.x - t.origin.x
                };
                (along, bar.thumb.size.width, window.x)
            }
        };
        let jump = (!bar.thumb.contains(p))
            .then(|| ((along - length * 0.5).clamp(0.0, bar.travel) / bar.travel) * bar.max_offset);
        let drag = Self {
            node,
            axis: bar.axis,
            origin,
            origin_offset: jump.unwrap_or(offset),
            ratio: bar.max_offset / bar.travel,
        };
        (drag, jump)
    }

    /// The offset for the pointer at `window`: the start offset plus the
    /// pointer's travel along the axis by the PINNED ratio (the caller clamps
    /// to the live extents).
    pub(crate) fn offset_at(&self, window: SpacePoint<Window>, runs: LayoutDirection) -> f32 {
        let mut d = match self.axis {
            ScrollbarAxis::Vertical => window.y - self.origin,
            ScrollbarAxis::Horizontal => window.x - self.origin,
        };
        if self.axis == ScrollbarAxis::Horizontal && runs == LayoutDirection::Rtl {
            d = -d;
        }
        self.origin_offset + d * self.ratio
    }
}

/// A bar part's box, read off the declaring widget.
pub(crate) type BarPart = Rc<dyn for<'a> Fn(&'a dyn crate::Widget) -> &'a SurfaceChrome>;

/// The stock box a kind's TRACK part resolves over: the
/// `defaults::scroll_track` ink as a pill of the strip.
pub(crate) fn track_stock(
    theme: &openapp_style::Theme,
    kind: ScrollbarKind,
) -> openapp_style::Style {
    openapp_style::Style::default()
        .with_background(openapp_style::defaults::scroll_track(theme))
        .with_corner_radius(kind.thickness() * 0.5)
}

/// The stock box a kind's THUMB part resolves over: the
/// `defaults::scroll_thumb` ink as a pill of the strip.
pub(crate) fn thumb_stock(
    theme: &openapp_style::Theme,
    kind: ScrollbarKind,
) -> openapp_style::Style {
    openapp_style::Style::default()
        .with_background(openapp_style::defaults::scroll_thumb(theme))
        .with_corner_radius(kind.thickness() * 0.5)
}

/// **The one geometry for a viewport's strips** — both axes' bars for a
/// `body` (the declared scrolling body, in the node's paint space) over
/// `content` scrolled to `offset`, per `axes`; `None` for an axis the viewport
/// does not scroll or that does not overflow.
///
/// **The corner belongs to neither bar.** When BOTH axes overflow,
/// each track ends where the other strip begins: the vertical track stops
/// above the horizontal strip, the horizontal track before the vertical strip
/// (and its inset). The corner square is no bar's — a press there is the
/// content's. One axis overflowing: its track runs the full body.
///
/// `direction` is the window's: it places the strips (chrome). `runs` is the
/// direction the HORIZONTAL offset runs in — the window's, or the content's
/// when the content owns the axis
/// ([`crate::ScrollViewport::horizontal_content_direction`]); it places the
/// horizontal thumb inside its track.
#[allow(clippy::too_many_arguments)]
pub(crate) fn axis_bars(
    kind: ScrollbarKind,
    direction: LayoutDirection,
    runs: LayoutDirection,
    body: Rect,
    viewport: Size,
    axes: ScrollAxes,
    content: Size,
    offset: Point,
) -> [Option<ScrollbarBar>; 2] {
    let over = |axis: ScrollbarAxis| {
        let (content_main, body_main) = match axis {
            ScrollbarAxis::Vertical => (content.height, viewport.height),
            ScrollbarAxis::Horizontal => (content.width, viewport.width),
        };
        content_main - body_main > kind.overflow_eps()
    };
    let vertical = axes.vertical() && over(ScrollbarAxis::Vertical);
    let horizontal = axes.horizontal() && over(ScrollbarAxis::Horizontal);
    // w5-110: each track ends where the other strip begins — the other strip's
    // inset + thickness (the Indicator's inset is 2 px, the Interactive's 0).
    let v_corner = if horizontal {
        kind.inset() + strip_thickness(kind, body.size.height)
    } else {
        0.0
    };
    let h_corner = if vertical {
        kind.inset() + strip_thickness(kind, body.size.width)
    } else {
        0.0
    };
    [
        vertical
            .then(|| {
                bar(
                    kind,
                    direction,
                    runs,
                    body,
                    ScrollbarAxis::Vertical,
                    (content, viewport),
                    offset,
                    v_corner,
                )
            })
            .flatten(),
        horizontal
            .then(|| {
                bar(
                    kind,
                    direction,
                    runs,
                    body,
                    ScrollbarAxis::Horizontal,
                    (content, viewport),
                    offset,
                    h_corner,
                )
            })
            .flatten(),
    ]
}

/// **The band a bar of `kind` under `mode` reserves** across
/// its axis when content `content_main` long overflows a body `body_main` long
/// on that axis (the horizontal bar: widths, a band of the vertical extent;
/// the vertical bar: heights, a band at the trailing edge): the strip's share
/// (its inset + the thickness it paints with, as the corner of [`axis_bars`])
/// for an Interactive bar that can show; 0 for an Indicator (it lets the
/// pointer through), a `Never` bar, or a fitting axis.
pub(crate) fn strip_band(
    kind: ScrollbarKind,
    mode: ScrollbarMode,
    content_main: f32,
    body_main: f32,
) -> f32 {
    let reserves = kind == ScrollbarKind::Interactive && mode != ScrollbarMode::Never;
    if reserves && content_main - body_main > kind.overflow_eps() {
        kind.inset() + kind.thickness()
    } else {
        0.0
    }
}

/// A strip's thickness across a body `cross` long: the kind's, never more
/// than the body holds (a tiny viewport keeps its thumb inside itself).
fn strip_thickness(kind: ScrollbarKind, cross: f32) -> f32 {
    kind.thickness().min((cross - kind.inset()).max(0.0))
}

/// The actual local track rectangle. Full-length damage tracks pass zero
/// corner: they contain either prior corner configuration even after overflow ends.
fn track_rect(
    kind: ScrollbarKind,
    body: SpaceRect<Local>,
    axis: ScrollbarAxis,
    corner: f32,
) -> SpaceRect<Local> {
    let cross = match axis {
        ScrollbarAxis::Vertical => body.size.width,
        ScrollbarAxis::Horizontal => body.size.height,
    };
    let t = strip_thickness(kind, cross);
    match axis {
        ScrollbarAxis::Vertical => SpaceRect::<Local>::new(
            body.origin.x + body.size.width - kind.inset() - t,
            body.origin.y,
            t,
            (body.size.height - corner).max(0.0),
        ),
        // The vertical strip turned: `inset` in from the bottom edge.
        ScrollbarAxis::Horizontal => SpaceRect::<Local>::new(
            body.origin.x,
            body.origin.y + body.size.height - kind.inset() - t,
            (body.size.width - corner).max(0.0),
            t,
        ),
    }
}

/// The bar on `axis` alone, its track ending `corner` short of the body's end
/// (the other strip's share, [`axis_bars`]), or `None` when that axis does not
/// overflow. The track runs over `body`; the range is `(content, viewport)`
/// (the viewport is the body minus the horizontal strip's band on the
/// vertical axis).
#[allow(clippy::too_many_arguments)]
pub(crate) fn bar(
    kind: ScrollbarKind,
    direction: LayoutDirection,
    runs: LayoutDirection,
    body: Rect,
    axis: ScrollbarAxis,
    (content, viewport): (Size, Size),
    offset: Point,
    corner: f32,
) -> Option<ScrollbarBar> {
    // The runtime supplies this declared body's canonical committed allocation.
    // Reflect its local geometry, then lift through the same frame arithmetic
    // used by mounted and transient owners; no marker-only conversion.
    let origin = body.origin;
    let body = crate::frame::committed_rect_to_local(body, origin);
    let (content_main, body_main, offset_main) = match axis {
        ScrollbarAxis::Vertical => (content.height, viewport.height, offset.y),
        ScrollbarAxis::Horizontal => (content.width, viewport.width, offset.x),
    };
    if content_main - body_main <= kind.overflow_eps() {
        return None;
    }
    let track = track_rect(kind, body, axis, corner);
    let t = match axis {
        ScrollbarAxis::Vertical => track.size.width,
        ScrollbarAxis::Horizontal => track.size.height,
    };
    let max_offset = (content_main - body_main).max(0.0);
    let track_main = match axis {
        ScrollbarAxis::Vertical => track.size.height,
        ScrollbarAxis::Horizontal => track.size.width,
    };
    let thumb = openapp_geo::ScrollThumb::new(
        track_main,
        body_main,
        content_main,
        max_offset,
        offset_main.clamp(0.0, max_offset),
        kind.min_length(),
    );
    let track = crate::frame::visual_rect_to_committed(direction.visual(body, track), origin);
    // The thumb stands `thumb.offset` from its track's offset-0 end: the
    // vertical track's top; the horizontal track's start in the direction the
    // axis RUNS (`runs`: the window's, or the content's — w5-154), mirrored
    // about the placed track itself.
    let thumb_rect = match axis {
        ScrollbarAxis::Vertical => SpaceRect::<Local>::new(0.0, thumb.offset, t, thumb.length),
        ScrollbarAxis::Horizontal => SpaceRect::<Local>::new(thumb.offset, 0.0, thumb.length, t),
    };
    let local_track = crate::frame::committed_rect_to_local(track, track.origin);
    Some(ScrollbarBar {
        axis,
        track,
        thumb: crate::frame::visual_rect_to_committed(
            runs.visual(local_track, thumb_rect),
            track.origin,
        ),
        travel: thumb.travel,
        max_offset,
    })
}

/// A declared viewport's bar: its kind, mode, parts and live state. Cloning
/// shares the state.
#[derive(Clone)]
pub(crate) struct Scrollbar {
    inner: Rc<Inner>,
}

struct Inner {
    kind: ScrollbarKind,
    mode: ScrollbarMode,
    /// The autohide deadline (`Auto` only).
    autohide: Option<ScrollbarAutohide>,
    /// A live thumb drag keeps an `Auto` bar shown.
    dragging: Signal<bool>,
    track_part: RefCell<Option<BarPart>>,
    thumb_part: RefCell<Option<BarPart>>,
    /// The scroll-activity re-arm and the visibility-change strip damage.
    watches: RefCell<Vec<Rc<openapp_signals::EffectHandle>>>,
    /// The direction the bar was last painted in (its strips' side).
    direction: Rc<std::cell::Cell<LayoutDirection>>,
    /// The next visibility change arrives WITH its node's full paint
    /// (an appearance: a mount or a reveal), so it owes no strip repaint of
    /// its own. Consumed by the watch's next run.
    with_node_paint: Rc<std::cell::Cell<bool>>,
}

impl Scrollbar {
    /// A bar of `kind` shown per `mode`. An `Auto` bar starts hidden and arms
    /// nothing: its viewport's first commit decides whether it flashes
    /// ([`crate::ScrollViewport`]'s appearance rule).
    pub(crate) fn new(kind: ScrollbarKind, mode: ScrollbarMode) -> Self {
        let autohide = (mode == ScrollbarMode::Auto).then(ScrollbarAutohide::hidden);
        Self {
            inner: Rc::new(Inner {
                kind,
                mode,
                autohide,
                dragging: Signal::new(false),
                track_part: RefCell::new(None),
                thumb_part: RefCell::new(None),
                watches: RefCell::new(Vec::new()),
                direction: Rc::new(std::cell::Cell::new(LayoutDirection::Ltr)),
                with_node_paint: Rc::new(std::cell::Cell::new(false)),
            }),
        }
    }

    pub(crate) fn set_track_part(&self, part: BarPart) {
        *self.inner.track_part.borrow_mut() = Some(part);
    }

    pub(crate) fn set_thumb_part(&self, part: BarPart) {
        *self.inner.thumb_part.borrow_mut() = Some(part);
    }

    /// The bar's kind.
    pub(crate) fn kind(&self) -> ScrollbarKind {
        self.inner.kind
    }

    /// The bar's mode.
    pub(crate) fn mode(&self) -> ScrollbarMode {
        self.inner.mode
    }

    /// **The one visibility predicate** (untracked): the mode, and under
    /// `Auto` the autohide deadline or a live drag. Overflow is the
    /// geometry's ([`Self::bars`] answers `None` for a fitting axis).
    pub(crate) fn visible_now(&self) -> bool {
        match self.inner.mode {
            ScrollbarMode::Always => true,
            ScrollbarMode::Never => false,
            ScrollbarMode::Auto => {
                self.inner.dragging.peek()
                    || self
                        .inner
                        .autohide
                        .as_ref()
                        .is_some_and(ScrollbarAutohide::visible_now_peek)
            }
        }
    }

    /// Show the bar for the autohide window from now (`Auto`; a no-op
    /// otherwise).
    pub(crate) fn rearm(&self) {
        if let Some(autohide) = &self.inner.autohide {
            autohide.rearm(AUTOHIDE);
        }
    }

    /// **Show the bar for the autohide window with its node's full
    /// paint** (an appearance: the frame that mounts or reveals the node
    /// paints all of it, bar included), so the visibility change owes no
    /// strip repaint — and no second frame — of its own.
    pub(crate) fn rearm_with_node_paint(&self) {
        if let Some(autohide) = &self.inner.autohide {
            self.inner.with_node_paint.set(true);
            autohide.rearm(AUTOHIDE);
        }
    }

    /// A thumb drag began (`true`) or ended (`false`). Ending re-arms.
    pub(crate) fn set_dragging(&self, dragging: bool) {
        if self.inner.dragging.peek() != dragging {
            self.inner.dragging.set(dragging);
        }
        if !dragging {
            self.rearm();
        }
    }

    /// Existing part state includes declared, prepared and last-painted shadow
    /// reach. Unstyled stock bars add no effect beyond the damage channel's AA.
    pub(crate) fn damage_overflow(&self, node: &dyn crate::Widget) -> openapp_geo::Insets {
        let mut reach = openapp_geo::Insets::ZERO;
        let track = self.inner.track_part.borrow().clone();
        let thumb = self.inner.thumb_part.borrow().clone();
        for part in [
            self.inner.kind.has_track().then_some(track).flatten(),
            thumb,
        ]
        .into_iter()
        .flatten()
        {
            let chrome = part(node);
            if chrome.is_explicit() {
                reach =
                    crate::union_overflow(reach, chrome.overflow(openapp_style::ShadowStyle::NONE));
            }
        }
        reach
    }

    /// Current visible bars before this viewport publishes its own new extents.
    pub(crate) fn previously_visible_bars(
        &self,
        runs: LayoutDirection,
        body: Rect,
        axes: ScrollAxes,
        controller: &ScrollController,
    ) -> [Option<ScrollbarBar>; 2] {
        if !self.visible_now() {
            return [None, None];
        }
        self.bars(self.inner.direction.get(), runs, body, axes, controller)
    }

    /// Both axes’ bars, whether shown or not; fitting and undeclared axes are absent.
    pub(crate) fn bars(
        &self,
        direction: LayoutDirection,
        runs: LayoutDirection,
        body: Rect,
        axes: ScrollAxes,
        controller: &ScrollController,
    ) -> [Option<ScrollbarBar>; 2] {
        axis_bars(
            self.inner.kind,
            direction,
            runs,
            body,
            controller.viewport_size_signal().peek(),
            axes,
            controller.content_size_signal().peek(),
            controller.offset.peek(),
        )
    }

    /// **The one painter.** Paints the shown bars of `node` (the declaring
    /// widget) over `body`: the track part (Interactive) then the thumb part,
    /// each over its kind's stock box. Reads the offset UNTRACKED
    /// (the runtime repaints the strips on a move). Extents and visibility are untracked
    /// here: their watches damage the actual strips — [`Self::watch`].
    pub(crate) fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        node: &dyn crate::Widget,
        body: Rect,
        axes: ScrollAxes,
        controller: &ScrollController,
        runs: LayoutDirection,
    ) {
        self.inner.direction.set(ctx.direction);
        if !self.visible_now() {
            return;
        }
        // Extent changes damage old/new strips at their real commit. An
        // offset change is the runtime's: it repaints the whole node, or moves
        // its pixels and repaints these strips (`Runtime::apply_scroll_shift`).
        // A tracked read here would mark the node dirty on every scroll step
        // and rule the move out.
        let content = controller.content_size_signal().peek();
        let viewport = controller.viewport_size_signal().peek();
        let offset = controller.offset.peek();
        let kind = self.inner.kind;
        let stock = SurfaceChrome::default();
        let track_part = self.inner.track_part.borrow().clone();
        let thumb_part = self.inner.thumb_part.borrow().clone();
        for b in axis_bars(
            kind,
            ctx.direction,
            runs,
            body,
            viewport,
            axes,
            content,
            offset,
        )
        .into_iter()
        .flatten()
        {
            if kind.has_track() {
                let part = track_part.as_ref().map_or(&stock, |f| f(node));
                part.paint(ctx, b.track, track_stock(ctx.app_theme(), kind));
            }
            let part = thumb_part.as_ref().map_or(&stock, |f| f(node));
            part.paint(ctx, b.thumb, thumb_stock(ctx.app_theme(), kind));
        }
    }

    /// Service only the framework extent watch after this viewport's commit.
    /// Cloning its retained handle releases the watches borrow before execution.
    pub(crate) fn settle_extent_damage(&self) {
        let extent = self.inner.watches.borrow().first().cloned();
        if let Some(extent) = extent {
            extent.run_pending();
        }
    }

    /// Install the runtime's watches for the mounted `node`: a user scroll of
    /// `controller` re-arms an `Auto` bar, and a visibility change damages the
    /// actual overflowing tracks — the committed `body` in the node's
    /// committed `bounds`, node-local — never the whole node. (The watches
    /// capture no handle to the bar itself: no reference cycle.)
    pub(crate) fn watch(
        &self,
        node: crate::MountedNode,
        controller: &ScrollController,
        axes: ScrollAxes,
        body: Rc<std::cell::Cell<Option<Rect>>>,
        bounds: Rc<std::cell::Cell<Option<Rect>>>,
    ) {
        let kind = self.inner.kind;
        let direction = Rc::clone(&self.inner.direction);
        if self.inner.mode == ScrollbarMode::Never {
            return;
        }
        let mut watches = self.inner.watches.borrow_mut();
        if !watches.is_empty() {
            return;
        }
        // Visibility alone changes no extents: damage exactly the bars that
        // currently exist, including their actual two-axis corner shortening.
        let visibility_body = Rc::clone(&body);
        let visibility_bounds = Rc::clone(&bounds);
        let visibility_direction = Rc::clone(&direction);
        let visibility_controller = controller.clone();
        let visibility_strips = move || -> Vec<SpaceRect<Local>> {
            let (Some(body), Some(bounds)) = (visibility_body.get(), visibility_bounds.get())
            else {
                return Vec::new();
            };
            axis_bars(
                kind,
                visibility_direction.get(),
                visibility_direction.get(),
                body,
                visibility_controller.viewport_size_signal().peek(),
                axes,
                visibility_controller.content_size_signal().peek(),
                visibility_controller.offset.peek(),
            )
            .into_iter()
            .flatten()
            .map(|bar| crate::frame::committed_rect_to_local(bar.track, bounds.origin))
            .collect()
        };
        // No extent snapshot: public writes and shared controllers can change
        // either axis before this viewport's commit runs. Full declared tracks
        // cover old ink even when the new extent no longer overflows.
        let strips = Rc::new(move || -> Vec<SpaceRect<Local>> {
            let (Some(b), Some(n)) = (body.get(), bounds.get()) else {
                return Vec::new();
            };
            let origin = b.origin;
            let local = crate::frame::committed_rect_to_local(b, origin);
            [
                (axes.vertical(), ScrollbarAxis::Vertical),
                (axes.horizontal(), ScrollbarAxis::Horizontal),
            ]
            .into_iter()
            .filter(|(enabled, _)| *enabled)
            .map(|(_, axis)| {
                let track = track_rect(kind, local, axis, 0.0);
                let committed = crate::frame::visual_rect_to_committed(
                    direction.get().visual(local, track),
                    origin,
                );
                crate::frame::committed_rect_to_local(committed, n.origin)
            })
            .collect()
        });
        let extent_strips = Rc::clone(&strips);
        let extent_node = node;
        let extent_controller = controller.clone();
        // This is signal memoization, not retained geometry. Fitting-to-fitting
        // changes have neither old nor new bar ink. Some-to-None still notifies
        // the effect so disappearance erases its former declared tracks.
        let painted_extent = openapp_signals::derived_with_eq(
            |a: &Option<(Size, Size)>, b| a == b,
            move || {
                let content = extent_controller.content_size_signal().get();
                let viewport = extent_controller.viewport_size_signal().get();
                let overflowing = (axes.vertical()
                    && content.height - viewport.height > kind.overflow_eps())
                    || (axes.horizontal() && content.width - viewport.width > kind.overflow_eps());
                overflowing.then_some((content, viewport))
            },
        );
        watches.push(Rc::new(openapp_signals::guarded_root_effect(move || {
            let _ = painted_extent.get();
            // Extents can shrink past overflow in the same flush that Auto
            // hides. Current visibility/current bars cannot prove old ink was
            // absent; erase the bounded declared tracks for every memo change,
            // including Some-to-None. Never bars install no watch, and visibility-only
            // changes below still damage only the actual overflowing tracks.
            for rect in extent_strips() {
                extent_node.damage_scrollbar_rect(rect);
            }
        })));
        let Some(autohide) = self.inner.autohide.clone() else {
            return;
        };
        let generation = controller.scroll_activity_signal().clone();
        let seen = std::cell::Cell::new(generation.peek());
        let rearm = autohide.clone();
        watches.push(Rc::new(openapp_signals::guarded_root_effect(move || {
            let g = generation.get();
            if g != seen.replace(g) {
                rearm.rearm(AUTOHIDE);
            }
        })));
        let dragging = self.inner.dragging.clone();
        let with_node_paint = Rc::clone(&self.inner.with_node_paint);
        let shown: std::cell::Cell<Option<bool>> = std::cell::Cell::new(None);
        watches.push(Rc::new(openapp_signals::guarded_root_effect(move || {
            let deadline = autohide.visible_deadline_subscribing();
            let now_shown =
                dragging.get() || deadline.is_some_and(|t| openapp_platform::clock::now() < t);
            // Taken on every run: it announces only the change this run sees.
            let painted_with_node = with_node_paint.replace(false);
            // Only a change of visibility repaints the strips: re-arming a bar
            // that is already shown moves its deadline, not its pixels. An
            // appearance is painted with its node.
            if shown
                .replace(Some(now_shown))
                .is_none_or(|was| was == now_shown)
                || painted_with_node
            {
                return;
            }
            for rect in visibility_strips() {
                node.damage_scrollbar_rect(rect);
            }
        })));
    }
}

#[cfg(test)]
mod specialized_wave_scroll_contract {
    use super::*;

    /// The stock boxes read the scroll ROLES (the runtime's stock is their
    /// one reader), under both themes.
    #[test]
    fn the_stock_boxes_read_the_scroll_roles() {
        for theme in [openapp_style::Theme::light(), openapp_style::Theme::dark()] {
            for kind in [ScrollbarKind::Interactive, ScrollbarKind::Indicator] {
                assert_eq!(
                    track_stock(&theme, kind).background,
                    Some(openapp_style::defaults::scroll_track(&theme).into()),
                    "{kind:?} track stock"
                );
                assert_eq!(
                    thumb_stock(&theme, kind).background,
                    Some(openapp_style::defaults::scroll_thumb(&theme).into()),
                    "{kind:?} thumb stock"
                );
            }
        }
    }

    const LTR: LayoutDirection = LayoutDirection::Ltr;

    fn along(axis: ScrollbarAxis, r: Rect) -> (f32, f32) {
        match axis {
            ScrollbarAxis::Horizontal => (r.origin.x, r.size.width),
            ScrollbarAxis::Vertical => (r.origin.y, r.size.height),
        }
    }

    /// The Indicator on both axes is the vertical strip turned:
    /// the horizontal strip sits `inset` above the body's bottom, and the two
    /// strips MEET without overlapping (the corner rule), in either
    /// direction. No declared viewport has an Indicator on both axes today,
    /// so this is the one witness of `v_corner` and of the horizontal inset.
    #[test]
    fn an_indicator_on_both_axes_is_the_vertical_strip_turned() {
        let kind = ScrollbarKind::Indicator;
        let (inset, t) = (kind.inset(), kind.thickness());
        let body = Rect::new(17.0, 23.0, 300.0, 200.0);
        let content = Size {
            width: 1000.0,
            height: 1000.0,
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        for direction in [LTR, LayoutDirection::Rtl] {
            let [v, h] = axis_bars(
                kind,
                direction,
                direction,
                body,
                body.size,
                ScrollAxes::Both,
                content,
                Point::ZERO,
            );
            let v = v.expect("the vertical axis overflows").track;
            let h = h.expect("the horizontal axis overflows").track;
            let bottom = body.origin.y + body.size.height;
            // (a) the horizontal strip: `inset` above the bottom edge, `t` thick.
            assert!(
                near(h.origin.y + h.size.height, bottom - inset) && near(h.size.height, t),
                "{direction:?}: the horizontal strip {h:?} is not the vertical one turned (inset {inset}, thickness {t})"
            );
            // (b) the vertical track ends where the horizontal strip begins.
            assert!(
                near(v.origin.y + v.size.height, h.origin.y),
                "{direction:?}: the vertical track {v:?} does not end at the horizontal strip's top {}",
                h.origin.y
            );
            // (c) the horizontal track ends at the vertical strip's leading edge.
            let meets = match direction {
                LayoutDirection::Rtl => near(h.origin.x, v.origin.x + v.size.width),
                _ => near(h.origin.x + h.size.width, v.origin.x),
            };
            assert!(meets, "{direction:?}: the horizontal track {h:?} does not end at the vertical strip {v:?}");
            // (d) the two strips never overlap.
            let overlap_x = h.origin.x.max(v.origin.x)
                < (h.origin.x + h.size.width).min(v.origin.x + v.size.width) - 1e-3;
            let overlap_y = h.origin.y.max(v.origin.y)
                < (h.origin.y + h.size.height).min(v.origin.y + v.size.height) - 1e-3;
            assert!(
                !(overlap_x && overlap_y),
                "{direction:?}: the strips {v:?} and {h:?} overlap"
            );
        }
    }

    #[test]
    fn specialized_wave_scroll_thumb_capped_both_axes() {
        for axis in [ScrollbarAxis::Horizontal, ScrollbarAxis::Vertical] {
            for n in [0.0, 1.0, 5.0, 20.0] {
                let b = Rect::new(17.0, 23.0, n, n);
                let content = Size {
                    width: 1000.0 + n,
                    height: 1000.0 + n,
                };
                let bar = bar(
                    ScrollbarKind::Interactive,
                    LTR,
                    LTR,
                    b,
                    axis,
                    (content, b.size),
                    Point::ZERO,
                    0.0,
                )
                .expect("overflow");
                let ((_, tl), (_, hl)) = (along(axis, bar.track), along(axis, bar.thumb));
                assert!(
                    hl >= 0.0 && hl <= tl,
                    "thumb {:?} exceeds track {:?}",
                    bar.thumb,
                    bar.track
                );
            }
        }
    }

    #[test]
    fn specialized_wave_scroll_thumb_endpoints_and_monotonicity() {
        for axis in [ScrollbarAxis::Horizontal, ScrollbarAxis::Vertical] {
            let b = Rect::new(17.0, 23.0, 200.0, 200.0);
            let content = Size {
                width: 1000.0,
                height: 1000.0,
            };
            let mut prev = f32::NEG_INFINITY;
            for off in [-10.0, 0.0, 100.0, 400.0, 800.0, 900.0] {
                let bar = bar(
                    ScrollbarKind::Interactive,
                    LTR,
                    LTR,
                    b,
                    axis,
                    (content, b.size),
                    Point::new(off, off),
                    0.0,
                )
                .expect("overflow");
                let ((ts, tl), (hs, hl)) = (along(axis, bar.track), along(axis, bar.thumb));
                assert!(hs >= prev && hs >= ts && hs + hl <= ts + tl + 0.001);
                if off <= 0.0 {
                    assert_eq!(hs, ts);
                }
                if off >= 800.0 {
                    assert!((hs + hl - ts - tl).abs() < 0.001);
                }
                prev = hs;
            }
        }
    }

    #[test]
    fn specialized_wave_code_thumb_cross_axis_is_bounded() {
        let b = Rect::new(0.0, 0.0, 3.0, 3.0);
        let content = Size {
            width: 1000.0,
            height: 1000.0,
        };
        for axis in [ScrollbarAxis::Vertical, ScrollbarAxis::Horizontal] {
            let thumb = bar(
                ScrollbarKind::Interactive,
                LTR,
                LTR,
                b,
                axis,
                (content, b.size),
                Point::ZERO,
                0.0,
            )
            .expect("overflow")
            .thumb;
            assert!(
                thumb.origin.x >= 0.0
                    && thumb.origin.y >= 0.0
                    && thumb.origin.x + thumb.size.width <= 3.0
                    && thumb.origin.y + thumb.size.height <= 3.0,
                "{thumb:?}"
            );
        }
    }

    #[test]
    fn specialized_wave_code_vertical_thumb_capped_to_tiny_track() {
        for h in [1.0, 5.0, 10.0] {
            let b = Rect::new(0.0, 0.0, 200.0, h);
            let content = Size {
                width: 200.0,
                height: 1500.0,
            };
            let thumb = bar(
                ScrollbarKind::Interactive,
                LTR,
                LTR,
                b,
                ScrollbarAxis::Vertical,
                (content, b.size),
                Point::ZERO,
                0.0,
            )
            .expect("overflow must produce a thumb")
            .thumb;
            assert!(
                thumb.size.height <= h,
                "thumb height {} exceeds track {h}",
                thumb.size.height
            );
        }
    }

    #[test]
    fn specialized_wave_code_horizontal_thumb_capped_to_tiny_track() {
        for w in [1.0, 5.0, 10.0] {
            let b = Rect::new(0.0, 0.0, w, 100.0);
            let content = Size {
                width: 1000.0,
                height: 100.0,
            };
            let thumb = bar(
                ScrollbarKind::Interactive,
                LTR,
                LTR,
                b,
                ScrollbarAxis::Horizontal,
                (content, b.size),
                Point::ZERO,
                0.0,
            )
            .expect("overflow must produce a thumb")
            .thumb;
            assert!(
                thumb.size.width <= w,
                "thumb width {} exceeds track {w}",
                thumb.size.width
            );
        }
    }
}
