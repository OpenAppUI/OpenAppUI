//! Detached widget origin and authoritative tooltip target data.

use openapp_geo::{Rect, WidgetId};

/// **Where an overlay's style cascade starts** — the declaring node, or the
/// window.
///
/// Every overlay (modal, popup / menu, tooltip, find bar, grid cell editor,
/// toast) is window-rooted for GEOMETRY and STACKING only. Its style cascade —
/// every inherited [`crate::Styled`] property AND the `with_theme` scope, both
/// channels — starts at the node that DECLARED it, exactly like any other
/// child: a modal's arena parent, a popup's mount site, a tooltip's owner, the
/// host of a find bar or grid cell editor. Measure, geometry preparation and
/// paint all resolve the root through the runtime's ONE resolver, so they
/// cannot disagree.
///
/// Every mount API takes the origin as a REQUIRED value (there is no default):
/// a surface that truly has no declaring node — the toast queue, the menu-bar
/// strip — says so with [`OverlayOrigin::Window`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OverlayOrigin {
    /// Declared at this node: the overlay inherits the node's computed style
    /// and theme scope, and follows them live.
    Node(WidgetId),
    /// A window-level surface: the cascade starts at the window root theme.
    Window,
}

/// A tooltip selected by the owning runtime's prepared physical hover path.
/// Identity includes the window because arena IDs are local to a runtime.
#[derive(Clone)]
#[non_exhaustive]
pub struct TooltipTarget {
    /// Owning runtime window.
    pub window: openapp_platform::WindowId,
    /// Mounted widget identity within the window.
    pub owner: openapp_geo::WidgetId,
    /// Prepared target rectangle mapped into window coordinates.
    pub bounds: Rect,
    /// Mount-owned tooltip text — reactive: the bubble reads it
    /// where it paints.
    pub text: crate::MaybeSignal<String>,
    /// The owner's node-local anchor ([`crate::TooltipDecl::anchor`]): the
    /// bubble hangs under it while it reads `Some`, under [`Self::bounds`]
    /// otherwise. Read where the bubble is placed, so it follows a move.
    pub anchor: Option<
        openapp_signals::ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>,
    >,
    /// The owner's part for the bubble ([`crate::TooltipDecl::style`]),
    /// field by field over the presenter's own style.
    pub style: Option<crate::InkSurfaceStyle>,
}

impl TooltipTarget {
    /// The window rectangle the bubble hangs under: the anchor offset by the
    /// owner's window origin while the anchor reads `Some`, else the owner's
    /// bounds. A tracked read of the anchor.
    pub fn anchor_rect(&self) -> Rect {
        match self.anchor.as_ref().and_then(|anchor| anchor.get()) {
            Some(local) => Rect::new(
                self.bounds.origin.x + local.origin.x,
                self.bounds.origin.y + local.origin.y,
                local.size.width,
                local.size.height,
            ),
            None => self.bounds,
        }
    }
}

impl TooltipTarget {
    /// The tooltip of widget `owner` in `window`, over `bounds`, reading `text`.
    pub fn new(
        window: openapp_platform::WindowId,
        owner: openapp_geo::WidgetId,
        bounds: Rect,
        text: impl Into<crate::MaybeSignal<String>>,
    ) -> Self {
        Self {
            window,
            owner,
            bounds,
            text: text.into(),
            anchor: None,
            style: None,
        }
    }
    /// This tooltip hanging under `anchor` ([`Self::anchor`]).
    #[must_use]
    pub fn with_anchor(
        mut self,
        anchor: Option<
            openapp_signals::ReadSignal<
                Option<openapp_geo::space::Rect<openapp_geo::space::Local>>,
            >,
        >,
    ) -> Self {
        self.anchor = anchor;
        self
    }
    /// This tooltip with the owner's bubble part ([`Self::style`]).
    #[must_use]
    pub fn with_style(mut self, style: Option<crate::InkSurfaceStyle>) -> Self {
        self.style = style;
        self
    }
}

impl std::fmt::Debug for TooltipTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TooltipTarget")
            .field("window", &self.window)
            .field("owner", &self.owner)
            .field("bounds", &self.bounds)
            .field("text", &self.text.peek())
            .field("anchor", &self.anchor.as_ref().map(|anchor| anchor.peek()))
            .field("style", &self.style.is_some())
            .finish()
    }
}

/// Identity of a selected tooltip: window, owner, bounds and the CURRENT text
/// (a reactive text compares by what it reads now).
impl PartialEq for TooltipTarget {
    fn eq(&self, other: &Self) -> bool {
        self.window == other.window
            && self.owner == other.owner
            && self.bounds == other.bounds
            && self.text.peek() == other.text.peek()
    }
}
