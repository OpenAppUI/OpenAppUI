//! The panel a popup body paints, as a wrapper.
//!
//! A popup body that occludes the page paints ONE panel: the opaque surface
//! floor, THE derived rule ink as its frame, `radius.lg`, the popup padding —
//! [`crate::surface_fallback::popup_panel_default`], the idiom Dropdown and
//! Combobox paint their own bodies with. Whether a panel exists is not a style
//! choice: `panel_style` OVERRIDES the panel, it never switches it on.
//!
//! [`PopupPanel`] is that panel for bodies that are not panels themselves: it
//! holds one child and the chrome, paints the chrome, and insets the child by
//! the chrome's frame + padding. The DatePicker's popup is a
//! `PopupPanel<CalendarView>` (the calendar inside stays unstyled — an INLINE
//! `calendar_view()` is decoration and paints a panel only when styled), the
//! ColorWell's a `PopupPanel<Column>`. Their `calendar_panel_style` /
//! `panel_style` builders set this wrapper's chrome.
//!
//! Without it, the DatePicker's calendar would paint its panel only when a caller
//! supplied one (`is_explicit()`), and the ColorWell's composite would have no chrome
//! at all: both popups would float on the page.
//!
//! It is also the [`crate::popover`]'s panel: a
//! popover's body is a `PopupPanel`, `Popover::panel_style` its override. Apps
//! never build one; it is not app API.
//! A popover's panel is also its accessibility node — a `Group` named by the
//! trigger, a `Dialog` when it holds a form; a picker's panel
//! publishes nothing (the picker's own content carries its semantics).

use std::cell::Cell;

use openapp_geo::{BoxInsets, Insets, WidgetId};
use openapp_widget::{
    ChildSlot, PaintCtx, Renderable, SurfaceChrome, TaffyStyleContribution, Widget, WidgetArena,
};

/// One child inside THE popup panel: the panel menus, pickers and popovers
/// paint (see the module docs).
pub struct PopupPanel<W: Widget> {
    chrome: SurfaceChrome,
    child: ChildSlot<W>,
    length_context: crate::typography::LengthContext,
    sizing: openapp_widget::LayoutStyle,
    /// Set for a popover's panel: its accessibility node.
    popover: Option<PopoverAx>,
    /// The popover's accessibility declaration (its app-declared name, role
    /// or opt-out), carried by the panel that publishes for it.
    ax: openapp_widget::AxDecl,
}

/// A popover panel's accessibility: named by the trigger it opened from, a
/// dialog when its content holds a form.
struct PopoverAx {
    trigger: Option<WidgetId>,
    /// Whether the realized content holds a form (decided when the content
    /// mounts, once per open — a popover's body is built per open).
    holds_form: Cell<bool>,
}

impl<W: Widget> PopupPanel<W> {
    /// Wrap `child` in the popup panel, `chrome` overriding its defaults.
    /// The child stays PENDING until the runtime mounts the popup (a popup
    /// body is built in an event handler or a test, outside any build
    /// session) and realizes at `register_children`.
    pub(crate) fn new(child: W, chrome: SurfaceChrome) -> Self {
        Self {
            chrome,
            child: ChildSlot::deferred(child),
            length_context: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            popover: None,
            ax: openapp_widget::AxDecl::default(),
        }
    }

    /// This panel is a popover's, opened from `trigger`: it publishes the
    /// popover's accessibility node, labelled by the trigger.
    pub(crate) fn popover(mut self, trigger: Option<WidgetId>) -> Self {
        self.popover = Some(PopoverAx {
            trigger,
            holds_form: Cell::new(false),
        });
        self
    }

    /// The popover's own declaration (hidden, a name, a role): the panel is
    /// the popover's accessibility node, so it publishes what the popover
    /// declared.
    pub(crate) fn declared(mut self, ax: openapp_widget::AxDecl) -> Self {
        self.ax = ax;
        self
    }

    /// The child while it is still pending (built, not yet mounted) — the
    /// __test-support reach through the panel to a popup body built by hand.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn pending_child(&self) -> Option<&W> {
        self.child.pending()
    }

    /// The frame + padding the child is inset by: the chrome's overrides over
    /// the popup panel's frame and the popup padding.
    fn insets(&self) -> BoxInsets {
        let spacing = &self.length_context.cascade().spacing;
        self.chrome.box_insets(
            openapp_style::defaults::popup_list_padding(spacing),
            crate::surface_fallback::popup_panel_frame(),
            spacing,
        )
    }
}

impl<W: Widget> Renderable for PopupPanel<W> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        self.chrome.paint(
            ctx,
            bounds,
            crate::surface_fallback::popup_panel_default(ctx.app_theme()),
        );
    }
}

impl<W: Widget> openapp_widget::Sizable for PopupPanel<W> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<W: Widget> Widget for PopupPanel<W> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "PopupPanel"
    }

    /// A popover's panel is labelled by its trigger (the arena's
    /// labelled_by edge, resolved by the publish engine).
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax
            .clone()
            .with_labelled_by(self.popover.as_ref().and_then(|ax| ax.trigger))
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let ax = self.popover.as_ref()?;
        Some(openapp_widget::AccessibilityNode::new(
            crate::popover::panel_role(ax.holds_form.get()),
        ))
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        self.chrome
            .prepare_box(ctx, bounds, self.insets(), openapp_paint::Shadow::NONE);
    }

    fn paint_overflow(&self) -> Insets {
        self.chrome.overflow(openapp_paint::Shadow::NONE)
    }

    fn ink_overflow(&self) -> Insets {
        self.chrome.ink_overflow()
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// A single-child box inset by the chrome's frame + padding (the
    /// GroupBox shape): the child fills the content box, the panel hugs the
    /// child when the popup measures its intrinsic size.
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        let insets = self.insets();
        Some(
            TaffyStyleContribution::fill()
                .with_border(insets.border().edges())
                .with_padding(insets.padding().edges()),
        )
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        let child = self.child.realize(arena);
        if let (Some(ax), Some(child)) = (&self.popover, child) {
            ax.holds_form.set(holds_form(arena, child));
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}

/// Whether the subtree at `root` holds a form: a focusable control other
/// than an action (the popover's `Group` / `Dialog` decision).
fn holds_form(arena: &WidgetArena, root: WidgetId) -> bool {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(widget) = arena.get(id) else {
            continue;
        };
        if widget.is_focusable()
            && widget
                .accessibility()
                .is_some_and(|node| crate::popover::is_form_control(node.role))
        {
            return true;
        }
        arena.structural_children(id, &mut stack);
    }
    false
}
