//! Native field glyphs when no physical print context exists.
//! One existing source preparer; no synthetic pages/count, separate glyph cache,
//! read-time shape or opaque application field renderer is used.
use super::*;
impl crate::DocLayoutIndex {
    pub(in crate::doc_layout) fn prepare_unpaged_fields(
        &mut self,
        model: &RichDocModel,
        base: &crate::TextStyle,
        request: crate::doc_layout::NativeSourceInputs<'_, '_, '_>,
    ) {
        let crate::doc_layout::NativeSourceInputs {
            width,
            region_width,
            embeds,
            objects,
            ..
        } = request;
        let width = if width.is_finite() && width > 0.0 {
            width
        } else {
            1.0
        };
        let sources = model.native_field_sources();
        let inputs = FieldPreparationInputs {
            model_version: model.version(),
            base: base.clone(),
            setup: None,
            width,
            region_width,
            has_fields: !sources.is_empty(),
            table_rule: self.table_rule,
            labels: self.field_labels.clone(),
            gap: self.block_gap,
            direction: self.window_direction,
            resources: self.resources,
        };
        if self.field_request.as_ref().is_some_and(|key| {
            key.inputs == inputs
                && inputs.resources.reusable()
                && key.source_current(self)
                && self
                    .field_frame
                    .as_ref()
                    .is_some_and(|frame| std::rc::Weak::ptr_eq(&key.frame, &Rc::downgrade(frame)))
        }) {
            return;
        }
        self.field_request = Some(FieldPreparationKey {
            inputs: inputs.clone(),
            frame: std::rc::Weak::new(),
        });
        self.field_frame = None;
        self.field_error = None;
        let mut occurrences = Vec::new();
        let (error, available) = {
            let mut measure = FieldMeasurePass::unpaged(&sources, &mut occurrences);
            self.relayout_native_sources_in_context(
                model,
                base,
                crate::doc_layout::NativeSourceInputs {
                    width,
                    region_width,
                    embeds,
                    objects,
                    fields: Some(&mut measure),
                },
            );
            (measure.error, measure.available())
        };
        if available && error.is_none() {
            if let Some(frame) = PreparedFieldFrame::accept(model.version(), None, occurrences) {
                let frame = Rc::new(frame);
                self.field_request = Some(FieldPreparationKey {
                    inputs,
                    frame: Rc::downgrade(&frame),
                });
                self.field_frame = Some(frame);
                return;
            }
        }
        // No earlier live source glyphs survive a hard error/refused admission.
        self.field_error = error;
        self.entries.clear();
        self.base = None;
        self.regions.sources.clear();
        self.invalidate_region_resources();
        self.stacked_gap = f32::NAN;
    }
    /// Immutable glyph/value projection of this existing source preparer's
    /// accepted request. None after refused/failed preparation. Physical total
    /// is explicitly absent in continuous/unpaged mode; fields paint real '?'.
    /// Current callers still perform their normal model/resource admission.
    pub fn prepared_fields(&self) -> Option<PreparedDocFields> {
        let key = self.field_request.as_ref()?;
        let frame = self.field_frame.as_ref()?;
        if !key.source_current(self) {
            return None;
        }
        Some(PreparedDocFields {
            frame: Rc::clone(frame),
            owner: Rc::downgrade(frame),
            range: frame.total_pages.map(|total| 0..total.get()),
        })
    }
    /// Hard native field-metric failure of the current source preparation.
    /// This source/index owner also serves continuous views with no page plan.
    pub fn field_preparation_error(&self) -> Option<&FieldPreparationError> {
        self.field_error.as_ref()
    }
}
