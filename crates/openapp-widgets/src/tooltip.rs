//! Tooltip dwell and presentation over the runtime's resolved physical target.
//! Install in the app's own window with
//! `app.with_detached(window, OverlayOrigin::Window, TooltipOverlay::new)`, and in
//! every window opened later with
//! `app.with_per_window_detached(|_| TooltipOverlay::new())`.
//! Mount binds the authoritative target; its live Node owner supplies the cascade.
use openapp_geo::{Alignment, LayoutDirection, Size, WidgetId};
#[cfg(test)]
use openapp_geo::{Point, Rect};
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::clock::Instant;
use openapp_signals::{derived, ReadSignal, Signal};
use openapp_widget::{
    ChildSlot, DeadlineRequest, MountBound, PaintCtx, Renderable, TooltipTarget, Widget,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const DEFAULT_TOOLTIP_DELAY: Duration = Duration::from_millis(500);
// w5-31: the crate-visible alias `TOOLTIP_DEFAULT_DELAY` served only the retired
// `Tooltip` carrier's default.

struct TooltipStyle {
    color: Option<openapp_widget::MaybeSignal<openapp_style::ThemeColor>>,
    font_size: Option<openapp_widget::MaybeSignal<openapp_style::FontSize>>,
    /// The presenter's own surface (`bubble_style`); a target's part is
    /// layered over it into `bubble_style.style`.
    surface: openapp_widget::SurfaceStyle,
    bubble_style: openapp_widget::SurfaceChrome,
}
impl TooltipStyle {
    /// Layer `target`'s own part ([`TooltipTarget::style`]) over the
    /// presenter's style, field by field; returns the text ink and size.
    #[allow(clippy::type_complexity)]
    fn layer(
        &mut self,
        target: &TooltipTarget,
    ) -> (
        Option<openapp_widget::MaybeSignal<openapp_style::ThemeColor>>,
        Option<openapp_widget::MaybeSignal<openapp_style::FontSize>>,
    ) {
        let owner = target.style.as_ref();
        let own = owner.map(|o| &o.surface);
        let base = &self.surface;
        let mut style = openapp_widget::SurfaceStyle::new();
        style.background = own
            .and_then(|o| o.background.clone())
            .or_else(|| base.background.clone());
        style.border = own
            .and_then(|o| o.border.clone())
            .or_else(|| base.border.clone());
        style.corner_radius = own
            .and_then(|o| o.corner_radius.clone())
            .or_else(|| base.corner_radius.clone());
        style.shadow = own
            .and_then(|o| o.shadow.clone())
            .or_else(|| base.shadow.clone());
        style.padding = own
            .and_then(|o| o.padding.clone())
            .or_else(|| base.padding.clone());
        self.bubble_style.style = style;
        (
            owner
                .and_then(|o| o.color.clone())
                .or_else(|| self.color.clone()),
            owner
                .and_then(|o| o.font_size.clone())
                .or_else(|| self.font_size.clone()),
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct TooltipIdentity {
    window: openapp_platform::WindowId,
    owner: WidgetId,
    // w5-31: A declared text is a
    // handle the bubble reads where it paints, so re-wording the SAME target is
    // not a new target: a shown bubble re-words in place instead of hiding
    // until a dwell nobody re-arms. A new target is a new owner / window /
    // entry time.
    since: Instant,
    mount_generation: u64,
}
// A completed dwell retains no former target text. Generation belongs to
// identity, while the actual tick remains the threshold evidence.
#[derive(Clone, Copy, Debug)]
struct TooltipCompletion {
    generation: u64,
    at: Instant,
}

struct TooltipState {
    style: RefCell<TooltipStyle>,
    target: MountBound<Option<(TooltipTarget, Instant)>>,
    delay: Signal<Duration>,
    due: Signal<Option<TooltipCompletion>>,
    mount_generation: Cell<u64>,
    request_identity: RefCell<Option<TooltipIdentity>>,
    request_generation: Cell<u64>,
}
impl TooltipState {
    fn identity(&self, target: &TooltipTarget, since: Instant) -> TooltipIdentity {
        TooltipIdentity {
            window: target.window,
            owner: target.owner,
            since,
            mount_generation: self.mount_generation.get(),
        }
    }
    fn visible_target(&self) -> Option<TooltipTarget> {
        let (target, since) = self.target.get().flatten()?;
        let delay = self.delay.get();
        let deadline = since.checked_add(delay)?;
        let identity = self.identity(&target, since);
        // A source may have changed before its derived request is observed.
        // Match the current identity too, so its previous generation cannot
        // make a just-retargeted (or remounted) tooltip visible prematurely.
        // Always subscribe to completion, including the first target frame
        // before the derived request has settled its identity. Short-circuiting
        // this read would leave an idle window asleep when the deadline fires.
        let completion = self.due.get();
        let current = self.request_identity.borrow().as_ref() == Some(&identity);
        (delay.is_zero()
            || (current
                && completion.is_some_and(|done| {
                    done.generation == self.request_generation.get() && done.at >= deadline
                })))
        .then_some(target)
    }
    fn measured_size(&self, theme: &openapp_style::ComputedStyle) -> Size {
        let Some((target, _)) = self.target.get().flatten() else {
            return Size::default();
        };
        let (_, font_size) = self.style.borrow_mut().layer(&target);
        let style = self.style.borrow();
        let label_size = crate::typography::label_size(
            theme,
            &target.text.get(),
            crate::typography::font_size(
                theme,
                theme.type_scale.small,
                font_size.as_ref().map(|value| value.get()),
            ),
        );
        style
            .bubble_style
            .box_insets(
                openapp_style::defaults::tooltip_padding(&theme.spacing),
                openapp_style::Border::NONE,
                &theme.spacing,
            )
            .expand(label_size)
    }
}

/// One window's hover-delayed ordinary widget presenter. Construct it in the
/// receiving `WidgetApp::with_detached` or `WidgetApp::with_per_window_detached`
/// factory. Cloned handles observe the same presenter;
/// one instance may be mounted at a time, and each window needs its own instance.
pub struct TooltipOverlay {
    state: Rc<TooltipState>,
    request: ReadSignal<Option<DeadlineRequest>>,
    bubble: ChildSlot<TooltipBubble>,
    gap: Rc<Cell<f32>>,
    bubble_bounds: openapp_widget::GeometryBounds,
    frame_bounds: openapp_widget::GeometryBounds,
    sizing: openapp_widget::LayoutStyle,
}
impl Clone for TooltipOverlay {
    fn clone(&self) -> Self {
        let bubble_bounds = openapp_widget::GeometryBounds::default();
        Self {
            state: self.state.clone(),
            request: self.request.clone(),
            bubble: ChildSlot::deferred(TooltipBubble::new(
                self.state.clone(),
                bubble_bounds.clone(),
            )),
            gap: Rc::new(Cell::new(self.gap.get())),
            bubble_bounds,
            frame_bounds: openapp_widget::GeometryBounds::default(),
            sizing: self.sizing,
        }
    }
}
impl TooltipOverlay {
    /// Override the bubble's surface, padding, text colour and font size.
    /// Unset size follows Small; invalid sizes inherit it. Accessibility text
    /// scaling applies once. All surface fields retain the shared chrome path.
    pub fn bubble_style(self, style: openapp_widget::InkSurfaceStyle) -> Self {
        let openapp_widget::InkSurfaceStyle {
            surface,
            color,
            font_size,
            ..
        } = style;
        *self.state.style.borrow_mut() = TooltipStyle {
            color,
            font_size,
            surface: surface.clone(),
            bubble_style: openapp_widget::SurfaceChrome::new(surface),
        };
        self
    }
    /// Create an empty presenter with the default dwell delay.
    pub fn new() -> Self {
        let state = Rc::new(TooltipState {
            style: RefCell::new(TooltipStyle {
                color: None,
                font_size: None,
                surface: openapp_widget::SurfaceStyle::default(),
                bubble_style: openapp_widget::SurfaceChrome::default(),
            }),
            target: MountBound::new(),
            delay: Signal::new(DEFAULT_TOOLTIP_DELAY),
            due: Signal::new(None),
            mount_generation: Cell::new(0),
            request_identity: RefCell::new(None),
            request_generation: Cell::new(0),
        });
        let source = state.clone();
        let request = derived(move || {
            let next = source
                .target
                .get()
                .flatten()
                .map(|(target, since)| source.identity(&target, since));
            if *source.request_identity.borrow() != next {
                source.request_generation.set(
                    source
                        .request_generation
                        .get()
                        .checked_add(1)
                        .expect("tooltip deadline generation exhausted"),
                );
                *source.request_identity.borrow_mut() = next.clone();
            }
            let identity = next?;
            let delay = source.delay.get();
            let at = identity.since.checked_add(delay)?;
            // Delay edits retime `at`; they do not change target identity.
            // A prior actual tick still proves a shorter threshold elapsed.
            if delay.is_zero()
                || source.due.get().is_some_and(|done| {
                    done.generation == source.request_generation.get() && done.at >= at
                })
            {
                return None;
            }
            Some(DeadlineRequest::new(source.request_generation.get(), at))
        });
        let bubble_bounds = openapp_widget::GeometryBounds::default();
        Self {
            bubble: ChildSlot::deferred(TooltipBubble::new(state.clone(), bubble_bounds.clone())),
            state,
            request,
            gap: Rc::new(Cell::new(0.0)),
            bubble_bounds,
            frame_bounds: openapp_widget::GeometryBounds::default(),
            sizing: openapp_widget::LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Percent(1.0))
                .with_height(openapp_widget::Dimension::Percent(1.0)),
        }
    }
    /// Configure the hover dwell threshold. Mounted deadlines follow this value.
    pub fn set_delay(&mut self, delay: Duration) -> &mut Self {
        self.state.delay.set(delay);
        self
    }
    /// Current dwell threshold.
    pub fn delay(&self) -> Duration {
        self.state.delay.peek()
    }
}
impl Default for TooltipOverlay {
    fn default() -> Self {
        Self::new()
    }
}
impl Renderable for TooltipOverlay {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Sizable for TooltipOverlay {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for TooltipOverlay {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "TooltipOverlay"
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.bubble.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.bubble.id() {
            out.push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.bubble.forget(id);
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let generation = self
            .state
            .mount_generation
            .get()
            .checked_add(1)
            .expect("tooltip mount generation exhausted");
        self.state.mount_generation.set(generation);
        mount.bind_tooltip_target(&self.state.target);
        let state = self.state.clone();
        mount.deadline(self.request.clone(), move |now| {
            // The generic bridge validates its arm/request. Also validate this
            // presenter's live bound target, never a cached previous owner's due.
            if state.mount_generation.get() != generation {
                return;
            }
            let Some((target, since)) = state.target.peek().flatten() else {
                return;
            };
            if target.text.peek().is_empty() {
                return;
            }
            let identity = state.identity(&target, since);
            let delay = state.delay.peek();
            if state.request_identity.borrow().as_ref() != Some(&identity) {
                return;
            }
            let Some(deadline) = since.checked_add(delay) else {
                return;
            };
            if now < deadline {
                return;
            }
            state.due.set(Some(TooltipCompletion {
                generation: state.request_generation.get(),
                at: now,
            }));
        });
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.frame_bounds))
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        let state = self.state.clone();
        let bounds = self.bubble_bounds.clone();
        let gap = self.gap.clone();
        let geometry = self.frame_bounds.clone();
        // Only the source reads occur here. The projection below sees a borrowed
        // current frame; its result is the ordinary shared Mapping publication.
        let placement = openapp_widget::MappingValue::computed(move |_| {
            // The anchor is read HERE (tracked), so a moved anchor re-places
            // a shown bubble.
            let target = state.visible_target();
            let under = target.as_ref().map(TooltipTarget::anchor_rect);
            (
                target,
                bounds.get().map(|rect| rect.size),
                gap.get(),
                geometry.clone(),
                under,
            )
        })
        .with_frame(tooltip_placement);
        openapp_widget::Mapping::new()
            .skip_hits(true)
            .visible(placement.clone().map(|placement| placement.is_some()))
            .transform(
                placement.map(|placement| placement.unwrap_or(openapp_geo::Affine::IDENTITY)),
            )
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let _ = self.state.visible_target();
        self.gap
            .set(openapp_style::defaults::tooltip_anchor_gap(&theme.spacing));
        self.layout_style()
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.bubble.id()))
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        // The bubble's measured height is intrinsic, not the window's cross extent.
        Some(openapp_widget::AlignItems::Start)
    }
    fn structural_placement(
        &self,
        _: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        solved: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let hidden = self.state.visible_target().is_none();
        let children = self
            .bubble
            .id()
            .into_iter()
            .map(|id| {
                let bubble = solved
                    .iter()
                    .find(|child| child.id == id)
                    .expect("tooltip bubble participates in the solve")
                    .size;
                // Layout owns the natural child box. Mapping places that box using
                // the current ancestor frame after committed geometry is available.
                openapp_widget::StructuralChildPlacement::new(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO,
                        size: bubble,
                    },
                )
                .with_hidden(hidden)
            })
            .collect();
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(size))
    }
}

#[allow(clippy::type_complexity)]
fn tooltip_placement(
    (target, bubble, gap, geometry, under): (
        Option<TooltipTarget>,
        Option<Size>,
        f32,
        openapp_widget::GeometryBounds,
        Option<openapp_geo::Rect>,
    ),
    frame: &openapp_widget::Frame<'_>,
) -> Option<openapp_geo::Affine> {
    let target = target?;
    // `under`: the target's anchor rect (its node's bounds when it declares
    // none), read where the mapping's source is tracked.
    let under = under?;
    let bubble = bubble?;
    let trailing = frame.direction().is_rtl();
    let anchor = geometry.window_to_local(
        frame,
        target.window,
        openapp_geo::space::Point::new(
            under.origin.x + if trailing { under.size.width } else { 0.0 },
            under.origin.y + under.size.height,
        ),
    )?;
    let bounds = frame.local_bounds();
    let allowed = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
        bounds.origin.x,
        bounds.origin.y,
        (bounds.size.width - bubble.width).max(0.0),
        (bounds.size.height - bubble.height).max(0.0),
    );
    let proposed = openapp_geo::space::Point::new(
        anchor.x - if trailing { bubble.width } else { 0.0 },
        anchor.y + gap,
    );
    let origin = if allowed.contains(proposed) {
        proposed
    } else {
        // Half-open containment excludes the maximum edges and zero slack;
        // both still have their usual inclusive clamped anchor.
        openapp_geo::space::Point::new(
            proposed
                .x
                .clamp(allowed.origin.x, allowed.origin.x + allowed.size.width),
            proposed
                .y
                .clamp(allowed.origin.y, allowed.origin.y + allowed.size.height),
        )
    };
    Some(openapp_geo::Affine::translate(origin.x, origin.y))
}

struct TooltipBubble {
    state: Rc<TooltipState>,
    sizing: openapp_widget::LayoutStyle,
    bounds: openapp_widget::GeometryBounds,
}
impl TooltipBubble {
    fn new(state: Rc<TooltipState>, bounds: openapp_widget::GeometryBounds) -> Self {
        Self {
            state,
            sizing: openapp_widget::LayoutStyle::default(),
            bounds,
        }
    }
}
impl openapp_widget::Sizable for TooltipBubble {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Renderable for TooltipBubble {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bubble_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Gate on dwell: paint NOTHING (emit zero ops) until a hovered
        // target's dwell has elapsed `>= delay`. This is the PRE-DELAY /
        // HOVER-AWAY observable — an empty op-stream.
        let Some(target) = self.state.visible_target() else {
            return;
        };
        // w5-159: read where painted — a live language change re-words it.
        let text = target.text.get();
        if text.is_empty() {
            return;
        }

        // The bubble reads ROLES from the resolved app theme, never the
        // inherited ink `ctx.theme.color`: an overlay inherits its owner's
        // cascade, and an owner's `color` must not recolor the bubble. Fill =
        // `on_background` (the opposite shade of the backdrop it floats over),
        // text = `background` (contrast-safe by the role contract), unless
        // the bubble's explicit InkSurfaceStyle declares its own text ink.
        let bubble_color = openapp_style::defaults::tooltip_fill(ctx.app_theme());
        let (color, font_size) = self.state.style.borrow_mut().layer(&target);
        let text_color = color.as_ref().map_or_else(
            || openapp_style::defaults::tooltip_ink(ctx.app_theme()),
            |color| color.get().resolve(ctx.app_theme()),
        );
        let paragraph = crate::typography::paragraph(
            &ctx.theme,
            ctx.direction,
            &text,
            crate::typography::font_size(
                &ctx.theme,
                ctx.theme.type_scale.small,
                font_size.as_ref().map(|value| value.get()),
            ),
            text_color,
        );
        let insets = self.state.style.borrow().bubble_style.box_insets(
            openapp_style::defaults::tooltip_padding(&ctx.theme.spacing),
            openapp_style::Border::NONE,
            &ctx.theme.spacing,
        );

        // Bubble background — a theme-derived elevated rounded-rect (the
        // tooltip convention). The load-bearing observable for the POST-DELAY
        // arm is the text `DrawParagraph` below; the background is chrome.
        let bg = Paint::Solid(bubble_color);
        self.state.style.borrow().bubble_style.paint(
            ctx,
            bubble_rect,
            openapp_style::Style::default()
                .with_background(bg)
                .with_corner_radius(ctx.app_theme().radius.md),
        );

        let content = insets.content_rect(bubble_rect);
        let clip = self.state.style.borrow().bubble_style.content_clip(
            bubble_rect,
            ctx.app_theme().radius.md,
            openapp_style::Border::NONE,
            &ctx.theme.radius,
        );
        ctx.painter.save();
        ctx.painter.clip_rrect(clip.band, clip.corner_radius);
        // The tooltip text bubble — the band-aid-immune observable.
        // The bubble is sized TO its text, so the box to place is the
        // advance box at the content's leading corner — centring a cap band in
        // a box that is already the text's own height would push the
        // descenders onto the edge.
        ctx.painter.draw_paragraph(
            &paragraph,
            paragraph.origin_in(content, TextBox::Advance, Alignment::TopLeft),
        );
        ctx.painter.restore();
    }
}
impl Widget for TooltipBubble {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "TooltipBubble"
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.bounds))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        // A tooltip is a natural single-line box, not a width-reflowing text
        // leaf. Declare that exact fractional extent so the connected solve
        // does not enlarge its padding through max-content fit rounding.
        // Oversized content retains its natural size; the parent clamps only
        // its origin, matching the original Tooltip presentation contract.
        let size = self.state.measured_size(theme);
        let mut declared = self.layout_style();
        declared
            .width
            .get_or_insert(openapp_widget::Dimension::Px(size.width));
        declared
            .height
            .get_or_insert(openapp_widget::Dimension::Px(size.height));
        declared
    }
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        Some(self.state.measured_size(theme).into())
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let target = self.state.visible_target()?;
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Generic)
                // w5-159 + w5-120a: a tracked read — a live language change
                // republishes the bubble's node.
                .with_name(Some(target.text.get()))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_live_region(Some(openapp_a11y::AxLiveRegion::Polite)),
                ),
        )
    }
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.state
            .style
            .borrow()
            .bubble_style
            .overflow(openapp_paint::Shadow::NONE)
    }
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.state.style.borrow().bubble_style.ink_overflow()
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;
    use std::num::NonZeroU64;

    // These are private state controls for identities that the production
    // runtime currently cannot emit through immutable mounted tooltip metadata.
    // Public hover/deadline/AX behavior is exercised in tooltip_publication.rs.
    fn target(window: u64, text: &str) -> TooltipTarget {
        TooltipTarget::new(
            openapp_platform::WindowId::from_raw(NonZeroU64::new(window).unwrap()),
            // Fixture id: identity unit input, never inserted into an arena.
            WidgetId::from_raw(NonZeroU64::new(1).unwrap()),
            Rect {
                origin: Point::ZERO,
                size: Size {
                    width: 80.,
                    height: 24.,
                },
            },
            text.to_owned(),
        )
    }
    // This private state fixture keeps its synthetic target metadata, but the
    // source itself is connected/retired by the real mounted capability path.
    struct TargetBinding {
        target: MountBound<Option<(TooltipTarget, Instant)>>,
        source: ReadSignal<Option<(TooltipTarget, Instant)>>,
    }
    impl Renderable for TargetBinding {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for TargetBinding {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
            mount.bind(&self.target, self.source.clone());
        }
    }
    type BoundTooltip = (
        TooltipOverlay,
        Signal<Option<(TooltipTarget, Instant)>>,
        Instant,
        openapp_widget::WidgetArena,
    );
    fn bound() -> BoundTooltip {
        let tooltip = TooltipOverlay::new();
        let now = Instant::now();
        // The payload's text is a STATIC MaybeSignal (w5-159); the release
        // tests swap in a derived one that owns only its `Rc<str>` — no cycle.
        let source = Signal::new_shared_payload(Some((target(1, "first"), now)));
        tooltip.state.mount_generation.set(1);
        let mut arena = openapp_widget::WidgetArena::new();
        let (id, _) = arena.insert_dyn(Box::new(TargetBinding {
            target: tooltip.state.target.clone(),
            source: source.read_only(),
        }));
        assert!(
            arena.get(id).is_some(),
            "the source binding belongs to a real mounted node"
        );
        assert!(tooltip.state.target.is_bound());
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            tooltip.request.get().unwrap().at,
            now + Duration::from_millis(500)
        );
        (tooltip, source, now, arena)
    }
    #[test]
    fn changed_text_restarts_dwell() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, t, _arena) = bound();
            let first = tooltip.request.get().unwrap();
            source.set(Some((target(1, "changed"), t + Duration::from_millis(200))));
            openapp_signals::SignalRuntime::flush();
            let next = tooltip.request.get().unwrap();
            assert_eq!(next.at, t + Duration::from_millis(700));
            assert_ne!(next.generation, first.generation);
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: first.generation,
                at: t + Duration::from_millis(500),
            }));
            assert!(tooltip.state.visible_target().is_none());
        });
    }
    #[test]
    fn colliding_owner_in_another_window_restarts_dwell() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, t, _arena) = bound();
            let first = tooltip.request.get().unwrap();
            let next_target = target(2, "first");
            assert_eq!(next_target.owner, target(1, "first").owner);
            source.set(Some((next_target, t + Duration::from_millis(200))));
            openapp_signals::SignalRuntime::flush();
            let next = tooltip.request.get().unwrap();
            assert_eq!(next.at, t + Duration::from_millis(700));
            assert_ne!(next.generation, first.generation);
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: first.generation,
                at: t + Duration::from_millis(500),
            }));
            assert!(tooltip.state.visible_target().is_none());
        });
    }
    #[test]
    fn bounds_only_refresh_preserves_completion_and_request_identity() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, t, _arena) = bound();
            let first = tooltip.request.get().unwrap();
            let mut moved = target(1, "first");
            moved.bounds.origin.x = 50.;
            source.set(Some((moved.clone(), t)));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(tooltip.request.get(), Some(first));
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: first.generation,
                at: first.at,
            }));
            assert_eq!(tooltip.state.visible_target().unwrap().bounds, moved.bounds);
        });
    }
    #[test]
    fn prior_completion_does_not_alias_same_instant_remount() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, t, _arena) = bound();
            let first = tooltip.request.get().unwrap();
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: first.generation,
                at: first.at,
            }));
            assert!(tooltip.state.visible_target().is_some());
            // Simulate only the private mount epoch here. The actual MountCtx
            // unbind/remount and timer cancellation are covered by the bridge.
            tooltip.state.mount_generation.set(2);
            source.set(Some((target(1, "first"), t)));
            openapp_signals::SignalRuntime::flush();
            let next = tooltip.request.get().unwrap();
            assert_eq!(next.at, first.at);
            assert_ne!(next.generation, first.generation);
            assert!(tooltip.state.visible_target().is_none());
        });
    }
    #[test]
    fn retained_handles_survive_their_construction_scope() {
        openapp_widgets_testkit::on_main(|| {
            let scope = openapp_signals::SignalScope::new();
            let (tooltip, source, t, _arena) = scope.run(bound);
            let retained = tooltip.clone();
            drop(tooltip);
            drop(scope);
            source.set(Some((target(1, "changed"), t + Duration::from_millis(200))));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(retained.delay(), Duration::from_millis(500));
            assert_eq!(
                retained.request.get().unwrap().at,
                t + Duration::from_millis(700)
            );
        });
    }
    // These observe the actual private bound source payload. Runtime mounting
    // copies a widget's &str, so a Weak of fixture-owned text would miss leaks.
    #[test]
    fn superseded_target_text_is_released() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, now, _arena) = bound();
            let text: Rc<str> = "retire me".into();
            let weak = Rc::downgrade(&text);
            let mut first = target(1, "ignored");
            // w5-159: the target's text is a reactive handle; this one holds
            // the `Rc` itself, so the release of the text stays observable.
            first.text = openapp_widget::MaybeSignal::computed(move || text.to_string());
            source.set(Some((first, now)));
            openapp_signals::SignalRuntime::flush();
            let _ = tooltip.request.get(); // Same consumer read as the mounted deadline arm.
            assert!(weak.upgrade().is_some());
            source.set(Some((target(2, "next"), now)));
            openapp_signals::SignalRuntime::flush();
            let _ = tooltip.request.get(); // Same consumer read as the mounted deadline arm.
            assert!(weak.upgrade().is_none());
            assert!(tooltip.state.visible_target().is_none());
        });
    }
    #[test]
    fn departed_target_text_is_released_and_never_reappears() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, now, _arena) = bound();
            let text: Rc<str> = "retire me".into();
            let weak = Rc::downgrade(&text);
            let mut first = target(1, "ignored");
            // w5-159: the target's text is a reactive handle; this one holds
            // the `Rc` itself, so the release of the text stays observable.
            first.text = openapp_widget::MaybeSignal::computed(move || text.to_string());
            source.set(Some((first, now)));
            openapp_signals::SignalRuntime::flush();
            let _ = tooltip.request.get(); // Same consumer read as the mounted deadline arm.
            source.set(None);
            openapp_signals::SignalRuntime::flush();
            let _ = tooltip.request.get(); // Same consumer read as the mounted deadline arm.
            assert!(weak.upgrade().is_none());
            assert!(
                tooltip.request.get().is_none(),
                "no deadline survives departure"
            );
            assert!(tooltip.state.visible_target().is_none());
        });
    }

    // Supplemental RED for post-completion metadata, beyond the old pending-
    // dwell release controls. No fixture-owned strong text reference survives.
    #[test]
    fn completed_target_text_is_released_on_departure() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, now, _arena) = bound();
            let text: Rc<str> = "completed then departed".into();
            let weak = Rc::downgrade(&text);
            let mut first = target(1, "ignored");
            // w5-159: the target's text is a reactive handle; this one holds
            // the `Rc` itself, so the release of the text stays observable.
            first.text = openapp_widget::MaybeSignal::computed(move || text.to_string());
            source.set(Some((first, now)));
            openapp_signals::SignalRuntime::flush();
            let request = tooltip.request.get().unwrap();
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: request.generation,
                at: request.at,
            }));
            openapp_signals::SignalRuntime::flush();
            assert!(
                tooltip.state.visible_target().is_some(),
                "the control must actually complete its dwell"
            );
            source.set(None);
            openapp_signals::SignalRuntime::flush();
            assert!(tooltip.request.get().is_none());
            assert!(tooltip.state.visible_target().is_none());
            assert!(
                weak.upgrade().is_none(),
                "completed metadata must retire with the departed target"
            );
        });
    }
    #[test]
    fn completion_uses_the_current_delay_without_retiring_same_identity() {
        openapp_widgets_testkit::on_main(|| {
            let (mut tooltip, _source, _, _arena) = bound();
            let first = tooltip.request.get().unwrap();
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: first.generation,
                at: first.at,
            }));
            openapp_signals::SignalRuntime::flush();
            assert!(tooltip.state.visible_target().is_some());
            tooltip.set_delay(Duration::from_millis(100));
            openapp_signals::SignalRuntime::flush();
            assert!(
                tooltip.request.get().is_none(),
                "the actual 500ms tick already proves the shorter delay"
            );
            assert!(tooltip.state.visible_target().is_some());
            tooltip.set_delay(Duration::from_millis(750));
            openapp_signals::SignalRuntime::flush();
            let later = tooltip
                .request
                .get()
                .expect("the larger threshold requires another deadline");
            assert_eq!(later.at, first.at + Duration::from_millis(250));
            assert!(tooltip.state.visible_target().is_none());
        });
    }
    #[test]
    fn retarget_before_request_settle_cannot_reuse_previous_completion() {
        openapp_widgets_testkit::on_main(|| {
            let (tooltip, source, t, _arena) = bound();
            let first = tooltip.request.get().unwrap();
            tooltip.state.due.set(Some(TooltipCompletion {
                generation: first.generation,
                at: first.at,
            }));
            openapp_signals::SignalRuntime::flush();
            assert!(tooltip.state.visible_target().is_some());
            source.set(Some((target(2, "new"), t)));
            // Deliberately no flush or request.get() before this observation.
            assert!(
                tooltip.state.visible_target().is_none(),
                "live target identity is authoritative immediately"
            );
            openapp_signals::SignalRuntime::flush();
            assert_ne!(tooltip.request.get().unwrap().generation, first.generation);
            assert!(tooltip.state.visible_target().is_none());
        });
    }
}
