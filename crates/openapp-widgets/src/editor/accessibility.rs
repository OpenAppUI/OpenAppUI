//! Model editor AX assembly over the existing text_ax projections.
use crate::field_paragraph_cache::FieldParagraphCache;
use openapp_signals::Signal;
use openapp_text::{Caret, LaidOutParagraph, SharedTextModel, TextModel};

pub(crate) fn node(
    role: openapp_a11y::AxRole,
    value: String,
    placeholder: String,
    gate: &super::EditGate,
) -> openapp_widget::AccessibilityNode {
    openapp_widget::AccessibilityNode::new(role)
        .with_name(None)
        .with_value(Some(value))
        .with_state(
            openapp_widget::AxState::default()
                .with_disabled(!gate.permits_input())
                .with_read_only(gate.is_read_only())
                .with_placeholder(Some(placeholder).filter(|text| !text.is_empty())),
        )
}
pub(crate) fn paragraph<M: TextModel + 'static>(
    cache: &FieldParagraphCache,
    model: &SharedTextModel<M>,
    text: &str,
    prepared: bool,
    allowed: bool,
) -> Option<std::sync::Arc<LaidOutParagraph>> {
    if !prepared || !allowed || !cache.display_map(model).is_identity() {
        return None;
    }
    let para = cache.peek()?;
    (para.text_byte_len() == text.len()).then_some(para)
}
pub(crate) fn actions<'a>(
    target: openapp_widget::AxActionTarget,
    disclose: bool,
    apply: impl Fn(openapp_a11y::AxTextPosition, openapp_a11y::AxTextPosition) + 'a,
) -> openapp_widget::AxActionTable<'a> {
    if target != openapp_widget::AxActionTarget::Node || !disclose {
        return Default::default();
    }
    openapp_widget::AxActionTable::default()
        .click_to_focus()
        .text_selection(move |anchor, focus, _| apply(anchor, focus))
}
/// Geometry origin, visible band and field first-line limit are explicit host
/// inputs. Published visual-row spans remain owned by the area adapter.
pub(crate) struct TextGeometry<'a> {
    pub(crate) paragraph: Option<&'a LaidOutParagraph>,
    pub(crate) origin: openapp_geo::space::Point<openapp_geo::space::Local>,
    pub(crate) viewport_height: Option<f32>,
    pub(crate) byte_limit: usize,
}
pub(crate) fn content<M: TextModel + 'static>(
    model: &SharedTextModel<M>,
    caret: &Signal<Option<Caret>>,
    text: &str,
    spans: &[crate::text_ax::AxRunSpan],
    geometry: TextGeometry<'_>,
) -> openapp_widget::AxTextContent {
    let guard = caret.peek();
    let (anchor, active) =
        crate::text_ax::selection_bytes(&*model.borrow_untracked(), guard.as_ref());
    let affinity = guard
        .as_ref()
        .map_or(openapp_text::Affinity::Downstream, |caret| {
            caret.peek_placement().affinity
        });
    crate::text_ax::line_text_content_geom(
        text,
        anchor,
        (active, affinity),
        spans,
        |span, _, boundaries| match geometry.paragraph {
            Some(para) if span.range.1 <= geometry.byte_limit => crate::text_ax::run_geometry(
                para,
                span.range,
                boundaries,
                span.rtl,
                geometry.origin.x,
                geometry.origin.y,
                geometry.viewport_height,
            ),
            _ => crate::text_ax::RunGeometry::NONE,
        },
    )
}
