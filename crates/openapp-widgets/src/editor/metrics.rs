//! Small editor preparation stages; shaping and chrome remain host policies.
use openapp_geo::Insets;
use openapp_signals::MaybeSignal;
use openapp_style::{ComputedStyle, SpacingScale, Style, StyleProps, StyleSlots};
use std::{cell::RefCell, rc::Rc};

pub(crate) fn padding(
    slots: &StyleSlots<StyleProps>,
    stock: Insets,
    spacing: &SpacingScale,
) -> Insets {
    openapp_style::resolve_style_slots_for_layout(
        &crate::typography::padding_cascade(spacing),
        slots,
        &StyleSlots::<Style>::default().with_base_fallback(&Style::default().with_padding(stock)),
        openapp_style::AccessibilityPreferences::default(),
        openapp_style::PseudoStates::default(),
    )
    .padding
}
pub(crate) fn padding_source(
    slots: &StyleSlots<StyleProps>,
    stock: &Rc<RefCell<(Insets, SpacingScale)>>,
) -> MaybeSignal<Insets> {
    let slots = slots.clone();
    let stock = Rc::clone(stock);
    MaybeSignal::computed(move || {
        let stock = stock.borrow();
        padding(&slots, stock.0, &stock.1)
    })
}
pub(crate) fn row_height(
    cascade: &ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    default_size: f32,
) -> f32 {
    let resolved =
        crate::typography::editor_cascade(cascade, slots, openapp_paint::TextKind::Label);
    let height = crate::typography::line_box(
        &resolved,
        openapp_style::defaults::LineBoxRole::ProseEditor,
        resolved.font_size,
    );
    if height.is_finite() && height > 0.0 {
        height
    } else {
        crate::typography::line_box(
            &ComputedStyle::root_default(),
            openapp_style::defaults::LineBoxRole::ProseEditor,
            default_size,
        )
    }
}
pub(crate) fn rows(
    mut layout: openapp_widget::LayoutStyle,
    min: usize,
    max: Option<usize>,
    height: f32,
    bands: impl FnOnce() -> f32,
) -> openapp_widget::LayoutStyle {
    if min == 0 && max.is_none() {
        return layout;
    }
    let bands = bands();
    if min > 0 {
        layout.min_height = Some(openapp_style::Dimension::Px(height * min as f32 + bands));
    }
    if let Some(max) = max {
        layout.max_height = Some(openapp_style::Dimension::Px(
            height * max.max(1) as f32 + bands,
        ));
    }
    layout
}
/// Resolve the text-family state recipe without absorbing host chrome defaults
/// or the TextField's semantic typography parent.
pub(crate) struct EditorStyle {
    pub(crate) computed: ComputedStyle,
    pub(crate) focused: bool,
}
pub(crate) fn style(
    ctx: &openapp_widget::GeometryCtx<'_>,
    parent: &ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots<Style>,
) -> EditorStyle {
    let pseudo = crate::pseudo_state_paint::read_pseudo_state_geometry(ctx);
    let focused = pseudo.focused();
    let computed = openapp_style::resolve_style_slots(
        parent,
        slots,
        fallback,
        openapp_style::AccessibilityPreferences::signal().get(),
        crate::pseudo_state_paint::text_family_states(pseudo),
    );
    EditorStyle { computed, focused }
}

/// Placeholder selection is independent of shaping. The display map always
/// indexes model text; a placeholder never becomes a model-addressed source.
pub(crate) struct DisplayText<'a> {
    pub(crate) text: &'a str,
    pub(crate) truly_empty: bool,
    pub(crate) placeholder: bool,
}
pub(crate) fn display_text<'a>(model_display: &'a str, placeholder: &'a str) -> DisplayText<'a> {
    if !model_display.is_empty() {
        DisplayText {
            text: model_display,
            truly_empty: false,
            placeholder: false,
        }
    } else {
        DisplayText {
            text: placeholder,
            truly_empty: placeholder.is_empty(),
            placeholder: !placeholder.is_empty(),
        }
    }
}

/// Rich field/area placeholders share their single-line cache recipe while
/// retaining each host's typography key and paragraph options.
pub(crate) fn placeholder_paragraph(
    cache: &crate::field_paragraph_cache::FieldParagraphCache,
    text: &str,
    computed: &ComputedStyle,
    shape: crate::typography::EditorShape,
    options: openapp_text::ParagraphOptions,
    ctx: &openapp_widget::GeometryCtx<'_>,
) -> std::sync::Arc<openapp_text::LaidOutParagraph> {
    let display = cache.placeholder_display(text);
    let ink = ctx.app_theme.on_background_muted;
    let style = crate::typography::editor_text_style(computed, ink, shape);
    cache.get_or_build(
        &display,
        u64::from(ink.to_rgba_u32()),
        0,
        crate::field_paragraph_cache::width_centipx(f32::INFINITY),
        &crate::field_paragraph_cache::typography_key(computed, shape, &options, ctx.direction),
        || {
            crate::field_paragraph_cache::shape_single_line(
                &display,
                &style,
                options,
                ctx.direction,
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn row_caps_keep_host_padding_frames_and_zero_maximum_policy() {
        let plain = rows(Default::default(), 2, Some(0), 18.0, || 11.0);
        let rich = rows(Default::default(), 2, Some(0), 18.0, || 0.0);
        assert_eq!(plain.min_height, Some(openapp_style::Dimension::Px(47.0)));
        assert_eq!(plain.max_height, Some(openapp_style::Dimension::Px(29.0)));
        assert_eq!(rich.min_height, Some(openapp_style::Dimension::Px(36.0)));
        assert_eq!(rich.max_height, Some(openapp_style::Dimension::Px(18.0)));
    }
}
