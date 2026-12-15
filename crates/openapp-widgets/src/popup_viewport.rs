//! Derived popup-body geometry. This contains geometry, never scroll-controller state.
use openapp_geo::space::{Committed, Local, Rect};
use openapp_geo::{BoxInsets, Size};
use openapp_widget::{ChildClip, GeometryBounds, SurfaceChrome};

/// Shared intrinsic and prepared popup row geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PopupMetrics {
    pub insets: BoxInsets,
    pub font_size: f32,
    pub row_height: f32,
}
impl PopupMetrics {
    pub fn resolve(
        style: &openapp_style::ComputedStyle,
        panel: &SurfaceChrome,
        row_label: &openapp_widget::LabelStyle,
    ) -> Self {
        let insets = panel.box_insets(
            openapp_style::defaults::popup_list_padding(&style.spacing),
            crate::surface_fallback::popup_panel_frame(),
            &style.spacing,
        );
        let row = crate::typography::row(
            style,
            style.type_scale.small,
            crate::typography::RowType::Label(row_label),
        );
        Self {
            insets,
            font_size: row.font,
            row_height: row.pitch,
        }
    }
    pub fn content_height(&self, rows: usize) -> f32 {
        content_height(self.insets, rows, self.row_height)
    }
}
pub(crate) fn content_height(insets: BoxInsets, rows: usize, row_height: f32) -> f32 {
    insets
        .expand(Size {
            width: 0.0,
            height: rows as f32 * row_height,
        })
        .height
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PopupViewport {
    pub bounds: Rect<Local>,
    pub content: Rect<Local>,
    clip: Rect<Local>,
    corner_radius: f32,
    pub insets: BoxInsets,
    pub font_size: f32,
    pub row_height: f32,
}
impl PopupViewport {
    /// Bind the prepared viewport to mounted bounds, style and app theme. The
    /// mount owns the derived binding and releases it with the popup body.
    pub fn binding(
        owner: &GeometryBounds,
        viewport: &std::rc::Rc<openapp_widget::PreparedGeometry<Self>>,
        panel: std::rc::Rc<SurfaceChrome>,
        row_label: openapp_widget::LabelStyle,
        #[cfg(any(test, feature = "__test-support"))] evaluations: std::rc::Rc<
            std::cell::Cell<usize>,
        >,
    ) -> openapp_widget::GeometryMount {
        let inputs = owner.clone();
        openapp_widget::GeometryMount::bounds(owner).and(openapp_widget::GeometryMount::derived(
            viewport,
            move |bounds| {
                openapp_signals::derived_with_eq(
                    |a, b| a == b,
                    move || {
                        #[cfg(any(test, feature = "__test-support"))]
                        evaluations.set(evaluations.get() + 1);
                        let committed = bounds.get()?;
                        let style = inputs.style()?;
                        let app_theme = inputs.app_theme()?;
                        let local =
                            Rect::new(0.0, 0.0, committed.size.width, committed.size.height);
                        Some(Self::resolve(local, &style, &app_theme, &panel, &row_label))
                    },
                )
            },
        ))
    }

    /// Resolve rows against the live offset, including wheel events that run
    /// before the next preparation. Consumers supply their visible row count.
    pub fn items(
        viewport: &openapp_widget::PreparedGeometry<Self>,
        owner: &GeometryBounds,
        scroll: &openapp_widget::ScrollController,
        rows: usize,
    ) -> openapp_widget::ItemGeometry {
        let Some(geometry) = viewport.get() else {
            return openapp_widget::ItemGeometry::uniform(0.0, 0.0);
        };
        let max = (geometry.content_height(rows) - geometry.height()).max(0.0);
        let offset = scroll.offset_signal().peek().y;
        let offset = if offset.is_finite() {
            offset.clamp(0.0, max)
        } else {
            0.0
        };
        openapp_widget::ItemGeometry::uniform(
            geometry.content_in(owner).origin.y - offset,
            geometry.row_height,
        )
    }

    pub fn resolve(
        bounds: Rect<Local>,
        style: &openapp_style::ComputedStyle,
        app_theme: &openapp_style::Theme,
        panel: &SurfaceChrome,
        row_label: &openapp_widget::LabelStyle,
    ) -> Self {
        let PopupMetrics {
            insets,
            font_size,
            row_height,
        } = PopupMetrics::resolve(style, panel, row_label);
        let (clip, corner_radius) = panel.local_content_clip(
            bounds,
            app_theme.radius.lg,
            crate::surface_fallback::popup_panel_frame(),
            &style.radius,
        );
        Self {
            bounds,
            content: insets.content_rect(bounds),
            clip,
            corner_radius,
            insets,
            font_size,
            row_height,
        }
    }
    pub fn height(&self) -> f32 {
        self.bounds.size.height
    }
    pub fn content_height(&self, rows: usize) -> f32 {
        content_height(self.insets, rows, self.row_height)
    }
    pub fn content_in(&self, owner: &GeometryBounds) -> Rect<Committed> {
        owner.to_committed_rect_with_offset(self.content, 0.0, 0.0)
    }
    pub fn clip_in(&self, owner: &GeometryBounds) -> ChildClip {
        ChildClip::rounded(
            owner.to_committed_rect_with_offset(self.clip, 0.0, 0.0),
            self.corner_radius,
        )
    }
}
