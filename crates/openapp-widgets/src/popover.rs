//! Popover — a panel anchored to a trigger, built on popup_when + PopupPanel.
//!
//! A popover is composition, not a new popup:
//!
//! - **the trigger** is the popover's single child ([`Popover::trigger`]):
//!   the popover node wraps it without changing its geometry or its input,
//!   anchors the panel to it and is named by it;
//! - **the host** is a [`PopupWhen`] the popover node hosts (its mount is the
//!   popover's mount), so `open` is the one binding: Escape, an outside click
//!   and `open.set(false)` all end it and leave `open` reading `false`;
//! - **the placement** is the chosen [`PopoverSide`] of the trigger; the
//!   popup solve flips it to the opposite side when it would overflow the
//!   window;
//! - **the panel** is [`PopupPanel`] — THE popup panel menus and pickers
//!   paint (surface floor, rule frame, `radius.lg`, popup padding), with
//!   [`Popover::panel_style`] as its override. No arrow: one popup look;
//! - **focus** moves to the first focusable inside on open (a trapping
//!   scope) and returns to the widget focused before it — the trigger that
//!   opened it — on every ending;
//! - **AX**: the panel is a `Group` named by the trigger, a `Dialog` when it
//!   holds a form (a focusable control other than a button or a link).
//!
//! ```ignore
//! let open = Signal::new(false);
//! let info = button("Info");
//! info.clicked().listen({ let open = open.clone(); move |_| open.set(true) });
//! popover(open, || text("Saved two minutes ago")).trigger(info)
//! ```

use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, WidgetId};
use openapp_signals::{MaybeSignal, ReadSignal, Signal};
use openapp_widget::{
    ChildSlot, GeometryBounds, LayoutStyle, MountCtx, PaintCtx, Popup, PopupAnchor, PopupWhen,
    Renderable, SurfaceChrome, SurfaceStyle, Widget, WidgetArena,
};

use crate::popup_panel::PopupPanel;

/// The side of its trigger a popover opens on. The popup solve flips it to
/// the opposite side when it would overflow the window.
///
/// Exhaustive (policy P1): the four sides of a trigger are the whole set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopoverSide {
    /// Below the trigger, leading edges aligned (the default).
    #[default]
    Below,
    /// Above the trigger, leading edges aligned.
    Above,
    /// On the trigger's leading side: its left in a left-to-right window,
    /// its right in a right-to-left one.
    Leading,
    /// On the trigger's trailing side: its right in a left-to-right window,
    /// its left in a right-to-left one.
    Trailing,
}

impl PopoverSide {
    /// The popup anchor this side resolves to in a window of `direction`.
    /// `Below` / `Above` are logical already (the solve aligns leading
    /// edges); the horizontal sides are physical, so they mirror here.
    fn anchor(self, direction: LayoutDirection) -> PopupAnchor {
        let rtl = direction == LayoutDirection::Rtl;
        match self {
            Self::Below => PopupAnchor::below(),
            Self::Above => PopupAnchor::above(),
            Self::Leading if rtl => PopupAnchor::right(),
            Self::Leading => PopupAnchor::left(),
            Self::Trailing if rtl => PopupAnchor::left(),
            Self::Trailing => PopupAnchor::right(),
        }
    }
}

/// A panel anchored to its trigger, shown while `open` reads `true`. Build
/// with [`popover`] and wrap the trigger with [`Popover::trigger`]; the
/// popover sits in the tree where the trigger would.
pub struct Popover {
    /// The accessibility declaration (`Accessible`): the panel publishes it.
    ax: openapp_widget::AxDecl,
    sizing: LayoutStyle,
    /// The trigger: the popover's single child.
    child: ChildSlot,
    /// The trigger's mounted id, written at mount: the panel's anchor target
    /// and its label.
    trigger_id: Signal<Option<WidgetId>>,
    open: openapp_signals::SignalBinding<bool>,
    build: Rc<dyn Fn() -> Box<dyn Widget>>,
    side: PopoverSide,
    panel: SurfaceStyle,
    /// The parent popover's `open` (`within`).
    within: Option<ReadSignal<bool>>,
    /// The popover node's geometry: its window's live layout direction, which
    /// resolves `Leading` / `Trailing`.
    bounds: GeometryBounds,
    /// The host, rebuilt from the fields above by every builder.
    host: PopupWhen,
}

/// A popover showing `build()`'s content while `open` reads `true`; `build`
/// runs afresh on every open. Wrap its trigger with [`Popover::trigger`].
pub fn popover<W: Widget + 'static>(
    open: impl Into<openapp_signals::SignalBinding<bool>>,
    build: impl Fn() -> W + 'static,
) -> Popover {
    let open = open.into();
    let build: Rc<dyn Fn() -> Box<dyn Widget>> =
        Rc::new(move || openapp_widget::Widget::into_boxed_widget(build()));
    let trigger_id = Signal::new(None);
    let bounds = GeometryBounds::default();
    let host = host(
        &open,
        &build,
        PopoverSide::Below,
        &SurfaceStyle::new(),
        None,
        None,
        &bounds,
        &openapp_widget::AxDecl::default(),
    );
    Popover {
        ax: openapp_widget::AxDecl::default(),
        sizing: LayoutStyle::default(),
        child: ChildSlot::default(),
        trigger_id,
        open,
        build,
        side: PopoverSide::Below,
        panel: SurfaceStyle::new(),
        within: None,
        bounds,
        host,
    }
}

/// The [`PopupWhen`] a popover hosts.
#[allow(clippy::too_many_arguments)]
fn host(
    open: &openapp_signals::SignalBinding<bool>,
    build: &Rc<dyn Fn() -> Box<dyn Widget>>,
    side: PopoverSide,
    panel: &SurfaceStyle,
    trigger: Option<ReadSignal<Option<WidgetId>>>,
    within: Option<&ReadSignal<bool>>,
    bounds: &GeometryBounds,
    ax: &openapp_widget::AxDecl,
) -> PopupWhen {
    let body = {
        let (build, panel, trigger) = (Rc::clone(build), panel.clone(), trigger.clone());
        let ax = ax.clone();
        move || {
            // The panel is named by the trigger it opened from, unless the
            // popover declared its own name.
            let named_by = trigger.as_ref().and_then(|trigger| trigger.peek());
            let content = PopupPanel::new(build(), SurfaceChrome::new(panel.clone()))
                .popover(named_by)
                .declared(ax.clone());
            Popup::new(content)
        }
    };
    let anchor = {
        let bounds = bounds.clone();
        MaybeSignal::computed(move || side.anchor(bounds.direction().unwrap_or_default()))
    };
    let host = PopupWhen::from_popup(open.clone(), body)
        .anchor(anchor)
        .autofocus();
    // No trigger: the host's implicit anchor, the popover's parent node.
    let host = match trigger {
        Some(trigger) => host.anchor_target(trigger),
        None => host,
    };
    match within {
        Some(parent) => host.within_read(parent.clone()),
        None => host,
    }
}

impl Popover {
    /// The trigger the host anchors to and is named by: none until one is
    /// wrapped.
    fn trigger_source(&self) -> Option<ReadSignal<Option<WidgetId>>> {
        (!self.child.is_empty()).then(|| self.trigger_id.read_only())
    }

    // Every builder rebuilds the host from the full configuration (a
    // `PopupWhen` takes its body factory at construction).

    /// Wrap `trigger`: the popover sits in the tree in its place (its
    /// geometry and input unchanged), the panel opens against it and is
    /// named by it. Without a trigger the popover is zero-size and anchors to
    /// its parent node.
    pub fn trigger(mut self, trigger: impl Widget + 'static) -> Self {
        self.child.clear();
        self.child = ChildSlot::new(trigger);
        self.host = host(
            &self.open,
            &self.build,
            self.side,
            &self.panel,
            self.trigger_source(),
            self.within.as_ref(),
            &self.bounds,
            &self.ax,
        );
        self
    }

    /// Open on `side` of the trigger ([`PopoverSide::Below`] by default).
    pub fn placement(mut self, side: PopoverSide) -> Self {
        self.side = side;
        self.host = host(
            &self.open,
            &self.build,
            self.side,
            &self.panel,
            self.trigger_source(),
            self.within.as_ref(),
            &self.bounds,
            &self.ax,
        );
        self
    }

    /// Override the panel: its fill, frame, radius, shadow or padding. Unset
    /// fields keep THE popup panel's defaults.
    pub fn panel_style(mut self, style: SurfaceStyle) -> Self {
        self.panel = style;
        self.host = host(
            &self.open,
            &self.build,
            self.side,
            &self.panel,
            self.trigger_source(),
            self.within.as_ref(),
            &self.bounds,
            &self.ax,
        );
        self
    }

    /// Keep this popover open only while the parent popover bound to
    /// `parent_open` is: closing the parent resets this popover's `open` and
    /// closes it too. A popover opened from inside another is built inside
    /// the parent's body, so it names the parent by its binding.
    pub fn within(mut self, parent_open: impl Into<ReadSignal<bool>>) -> Self {
        self.within = Some(parent_open.into());
        self.host = host(
            &self.open,
            &self.build,
            self.side,
            &self.panel,
            self.trigger_source(),
            self.within.as_ref(),
            &self.bounds,
            &self.ax,
        );
        self
    }
}

/// The shared accessibility builders: name the popover's panel (it is
/// named by its trigger otherwise), give it a role, or hide it.
impl openapp_widget::Accessible for Popover {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Renderable for Popover {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint: the trigger paints itself, the panel is the popup.
    }
}

impl openapp_widget::Sizable for Popover {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Popover {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Popover"
    }

    fn layout_style(&self) -> LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// With no trigger the popover occupies no space wherever it sits.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.child
            .is_empty()
            .then(|| openapp_geo::Size::default().into())
    }

    /// A transparent single-child wrapper (the `ContextMenuWrapper` shape):
    /// the trigger keeps its own geometry.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        (!self.child.is_empty()).then_some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_anchor(openapp_geo::Alignment::StartTop)
                .with_pass_through(true),
        )
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.bounds))
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// The popover node IS the popup host: the host's mount runs here. The
    /// trigger's id becomes the panel's anchor target and label.
    fn mount(&self, mount: &MountCtx<'_>) {
        self.trigger_id.set_if_changed(self.child.id());
        self.host.mount(mount);
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
        // The accessibility builders write `ax` without rebuilding the host;
        // the host the runtime mounts carries the final declaration.
        self.host = host(
            &self.open,
            &self.build,
            self.side,
            &self.panel,
            self.trigger_source(),
            self.within.as_ref(),
            &self.bounds,
            &self.ax,
        );
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.child.forget(id) {
            self.trigger_id.set_if_changed(None);
        }
    }
}

/// The AX role of a popover panel: a `Dialog` when it holds a form, a
/// `Group` otherwise.
pub(crate) fn panel_role(holds_form: bool) -> AxRole {
    if holds_form {
        AxRole::Dialog
    } else {
        AxRole::Group
    }
}

/// Whether a focusable control publishing `role` makes a popover a form: any
/// focusable control but an action (a button, a link) — a field, a checkbox,
/// a slider, a list.
pub(crate) fn is_form_control(role: AxRole) -> bool {
    !matches!(role, AxRole::Button | AxRole::Link)
}
