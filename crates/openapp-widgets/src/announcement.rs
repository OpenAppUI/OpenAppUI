//! Nonvisual announcements using the existing accessibility live-region path.
use openapp_a11y::AxLiveRegion;
use openapp_widget::{AccessibilityNode, AxRole, AxState, MaybeSignal, Renderable, Widget};

/// Mounted, non-focusable live region with no visual paint and no layout extent.
/// The accessibility publisher keeps zero-size live regions in the tree (other
/// zero-size nodes are dropped as invisible); a parent layout may still apply
/// its gap around this child. The role is [`AxRole::Alert`], the only live-region
/// role `openapp-a11y` has (there is no `Status` role); the politeness is carried
/// by the live-region state, so a polite region is announced politely.
/// Keep it mounted and update its message, rather than creating a transient
/// widget for each announcement. Identical text is not forced to reannounce.
pub struct Announcement {
    message: MaybeSignal<String>,
    politeness: AxLiveRegion,
    sizing: openapp_widget::LayoutStyle,
}

/// Announce changing text politely without displaying a toast or moving focus.
/// Mount one [`Announcement`] and update its message; each change is spoken by
/// assistive technology through the live-region path.
pub fn announcement(message: impl Into<MaybeSignal<String>>) -> Announcement {
    Announcement {
        message: message.into(),
        politeness: AxLiveRegion::Polite,
        sizing: {
            // Spoken, never shown: a zero box unless the app sizes it.
            let extent = Some(openapp_style::Dimension::Px(0.0));
            let mut style = openapp_widget::LayoutStyle::default();
            style.width = extent;
            style.height = extent;
            style.min_width = extent;
            style.min_height = extent;
            style.max_width = extent;
            style.max_height = extent;
            style
        },
    }
}
impl Announcement {
    /// Choose the existing live-region priority. Assertive messages interrupt
    /// speech and should be reserved for urgent application feedback.
    pub fn politeness(mut self, politeness: AxLiveRegion) -> Self {
        self.politeness = politeness;
        self
    }
}
impl openapp_widget::Sizable for Announcement {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Renderable for Announcement {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Announcement {
    fn type_name(&self) -> &'static str {
        "Announcement"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(openapp_geo::Size {
            width: 0.,
            height: 0.,
        }))
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Alert)
                .with_name(Some(self.message.get()))
                .with_state(AxState::default().with_live_region(Some(self.politeness))),
        )
    }
}
