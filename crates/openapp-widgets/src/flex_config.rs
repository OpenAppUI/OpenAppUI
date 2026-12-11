//! Shared Row/Column layout configuration and cascade resolution.
use openapp_layout::{AlignItems, FlexDirection, JustifyContent};
use openapp_style::{Spacing, StyleProps, StyleSlots};
use openapp_widget::{LayoutStyle, TaffyStyleContribution};

pub(crate) struct FlexConfig {
    pub(crate) length_context: crate::typography::LengthContext,
    gap: Spacing,
    resolved_gap: std::cell::Cell<f32>,
    pub(crate) align: AlignItems,
    pub(crate) justify: JustifyContent,
    pub(crate) slots: StyleSlots<StyleProps>,
    pub(crate) sizing: LayoutStyle,
}
impl Default for FlexConfig {
    fn default() -> Self {
        Self {
            length_context: Default::default(),
            gap: Spacing::ZERO,
            resolved_gap: std::cell::Cell::new(0.0),
            align: openapp_widget::DEFAULT_FLEX_CROSS_ALIGN,
            justify: JustifyContent::Start,
            slots: StyleSlots::default(),
            sizing: LayoutStyle::default(),
        }
    }
}
impl FlexConfig {
    pub(crate) fn set_gap(&mut self, gap: Spacing) {
        self.gap = gap;
        self.resolved_gap
            .set(gap.resolve(&openapp_style::SpacingScale::baseline()));
    }

    pub(crate) fn contribution(&self, direction: FlexDirection) -> TaffyStyleContribution {
        let padding = openapp_geo::ContentInsets::new(
            crate::pseudo_state_paint::resolve_declared_for_layout(
                &self.length_context.cascade(),
                &self.slots,
            )
            .padding,
        )
        .edges();
        TaffyStyleContribution::flex(direction)
            .with_gap(self.resolved_gap.get())
            .with_padding(padding)
            .with_align(self.align)
            .with_justify(self.justify)
    }
    pub(crate) fn resolve_style(&self, cascade: &openapp_style::ComputedStyle) -> LayoutStyle {
        self.length_context.capture(cascade);
        self.resolved_gap.set(self.gap.resolve(&cascade.spacing));
        self.sizing.resolve_spacing(&cascade.spacing)
    }
}
