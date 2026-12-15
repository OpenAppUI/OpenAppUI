//! Current paragraph projections over the existing fixed body destinations.
//! The shared native preparer owns shaping; this value adds no page/fit policy.
use super::*;
impl RichDocAreaHandle {
    pub(super) fn prepare_current_body(
        &self,
        block: usize,
        geometry: &PagedView,
        inputs: &super::preedit_cache::Inputs,
        initial: &Rc<LaidOutParagraph>,
    ) -> Option<Vec<PagedSlice>> {
        let text = &inputs.temporary;
        let props = inputs.key.props;
        let formatting = &inputs.formatting;
        let base = &inputs.key.style;
        let objects = inputs.objects.as_deref();
        let fields = &inputs.fields;
        let original = geometry.fragments_of(block).collect::<Vec<_>>();
        if original.is_empty() {
            return None;
        }
        let mut prepared = Vec::with_capacity(original.len());
        let mut shape = Rc::clone(initial);
        let mut width = original[0].column_rect.size.width / geometry.zoom;
        let mut first = 0;
        let mut source_start = 0;
        for (ordinal, slice) in original.iter().enumerate() {
            let actual_width = slice.column_rect.size.width / geometry.zoom;
            if first < shape.line_count() && actual_width.to_bits() != width.to_bits() {
                let start = if first < shape.line_count() {
                    shape.line_range(first).start
                } else {
                    text.as_str().len()
                };
                shape = Rc::new(
                    self.index
                        .borrow_mut()
                        .layout_provisional_paragraph_window_with_fields(
                            text,
                            props,
                            formatting,
                            base,
                            actual_width,
                            openapp_text::DocPreeditFieldObjects::new(fields)
                                .with_renderer(objects),
                            start,
                        )?,
                );
                first = shape.source_window_first_line();
                source_start = start;
                width = actual_width;
            }
            let mut current = (*slice).clone();
            let mut entry = {
                let index = self.index.borrow();
                slice.entry(index.entries().get(block)?).clone()
            };
            entry.kind = BlockLayoutKind::Paragraph(Rc::clone(&shape));
            entry.height = shape.height();
            entry.object_ids = text.objects().map(|(id, _, _)| id).collect();
            if source_start > 0 {
                entry.marker = None;
            }
            current.first_line = first;
            current.source_start = source_start;
            // Existing body preview uses fixed committed line destinations.
            // The final destination owns the entire genuine temporary tail;
            // physical paper/fragment ink clipping stays independent.
            let remaining = shape.line_count().saturating_sub(first);
            current.line_count = if ordinal + 1 == original.len() {
                remaining
            } else {
                remaining.min(slice.line_count)
            };
            current.prepared = Some(Rc::new(entry));
            first += current.line_count;
            prepared.push(current);
        }
        Some(prepared)
    }
}
impl super::preedit_cache::PreparedPreeditParagraph {
    pub(super) fn project_body_view(&self, view: DocViewTransform) -> Option<DocViewTransform> {
        if self.body_fragments.is_empty() {
            return Some(view);
        }
        let DocViewTransform::Paged(mut view) = view else {
            return None;
        };
        let mut geometry = (*view.geometry).clone();
        for replacement in &self.body_fragments {
            let slice = geometry
                .pages
                .get_mut(replacement.page)?
                .slices
                .iter_mut()
                .find(|slice| {
                    slice.block_index == replacement.block_index
                        && slice.column == replacement.column
                })?;
            *slice = replacement.clone();
        }
        let first = self.body_fragments.first()?;
        let id = first.prepared.as_ref()?.id;
        geometry.primary.insert(id, first.clone());
        view.geometry = Rc::new(geometry);
        Some(DocViewTransform::Paged(view))
    }
}
