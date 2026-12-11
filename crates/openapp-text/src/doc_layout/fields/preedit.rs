//! Field slot input of the SAME current native paragraph producer.
//! No field convergence, glyph shaping, resource sync or page preparation here.
use super::*;

#[derive(Clone)]
struct FieldBinding {
    key: FieldSlotKey,
    payload: Rc<dyn std::any::Any>,
    contexts: Vec<(FieldMetrics, PreparedFieldSourceStyle)>,
}
/// Immutable original paragraph field inputs from one ACTUAL accepted native
/// preparation, either physical pages or a continuous body/cell '?' request. A private Weak receipt identity and original resource inputs
/// prevent a later preparing request from reusing this as current. No model,
/// separate native cache, preparation clock or current-byte converter is owned.
#[derive(Clone)]
pub struct PreparedDocFieldInputs {
    inputs: FieldPreparationInputs,
    frame: std::rc::Weak<PreparedFieldFrame>,
    bindings: Vec<FieldBinding>,
}
/// Borrowed resource input for the actual provisional paragraph producer.
/// Provider bindings must be those already observed by the same preparing
/// owner. This record performs no metadata callbacks or resource preparation.
#[non_exhaustive]
pub struct DocPreeditFieldObjects<'a> {
    /// The retained ordinary object renderer; semantic fields bypass it.
    pub renderer: Option<&'a dyn crate::DocObjectRenderer>,
    /// SAME accepted source paragraph field slots, not a new page plan.
    pub fields: &'a PreparedDocFieldInputs,
}

impl<'a> DocPreeditFieldObjects<'a> {
    /// Preedit object inputs over the accepted paragraph field slots `fields`, with no ordinary object renderer.
    pub fn new(fields: &'a PreparedDocFieldInputs) -> Self {
        Self {
            renderer: None,
            fields,
        }
    }

    /// This value with [`Self::renderer`] set to `renderer`.
    #[must_use]
    pub fn with_renderer(mut self, renderer: Option<&'a dyn crate::DocObjectRenderer>) -> Self {
        self.renderer = renderer;
        self
    }
}
impl PreparedDocFieldInputs {
    fn current(&self, index: &crate::DocLayoutIndex) -> bool {
        index.field_request.as_ref().is_some_and(|key| {
            key.inputs == self.inputs
                && std::rc::Weak::ptr_eq(&key.frame, &self.frame)
                && key.source_current(index)
        }) && self.frame.upgrade().is_some()
    }
    fn supports(&self, text: &crate::StyledString) -> bool {
        let mut fields: Vec<_> = text
            .objects()
            .filter(|(_, _, payload)| payload.is::<NativeFieldSource>())
            .collect();
        fields.sort_by_key(|(object, _, _)| *object);
        // Native composition can replace an original selection containing
        // fields. Removed placeholders need no current slot; every REMAINING
        // field must still be one exact original scoped identity/payload.
        // Composition text cannot introduce an unaccepted semantic object.
        !fields.windows(2).any(|pair| pair[0].0 == pair[1].0)
            && fields.into_iter().all(|(object, _, payload)| {
                self.bindings
                    .binary_search_by_key(&object, |binding| binding.key.object)
                    .ok()
                    .is_some_and(|index| Rc::ptr_eq(&payload, &self.bindings[index].payload))
            })
    }
    pub(in crate::doc_layout) fn measure(
        &self,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
        context: &ObjectMeasureCtx,
        run: &crate::ResolvedRunStyle,
    ) -> Option<crate::inline_object::TransientObjectMetrics> {
        // Scoped ORIGINAL IDs, full original address and exact payload were
        // captured before shape. Current placeholder bytes are deliberately
        // irrelevant here; C's outer byte map remains the only byte converter.
        let index = self
            .bindings
            .binary_search_by_key(&object, |binding| binding.key.object)
            .ok()?;
        let binding = &self.bindings[index];
        if !Rc::ptr_eq(&binding.payload, payload) {
            return None;
        }
        let (metrics, _) = binding
            .contexts
            .iter()
            .find(|(_, style)| style.agrees(context, run))?;
        Some((metrics.size(), Some(metrics.baseline_offset())))
    }
}
impl crate::DocLayoutIndex {
    /// Capture exact original paragraph slots from this SAME accepted native
    /// page owner. This pure input capture is valid at MAX for this receipt;
    /// the next actual MAX preparing request creates a fresh owner identity.
    /// The preparing caller keeps normal current-resource/model admission.
    pub fn prepared_preedit_fields(
        &self,
        model: &RichDocModel,
        pages: &crate::DocPageLayout,
        address: DocAddress,
    ) -> Option<PreparedDocFieldInputs> {
        let key = self.field_request.as_ref()?;
        if key.inputs.setup != Some(pages.setup())
            || !pages
                .field_frame_identity()
                .is_some_and(|frame| std::rc::Weak::ptr_eq(&frame, &key.frame))
        {
            return None;
        }
        self.prepared_source_fields(model, address)
    }
    /// Same current original-paragraph slot capture for either a physical
    /// request or a native '?' unpaged request. No page is invented here.
    pub fn prepared_source_fields(
        &self,
        model: &RichDocModel,
        address: DocAddress,
    ) -> Option<PreparedDocFieldInputs> {
        let key = self.field_request.as_ref()?;
        if key.inputs.model_version != model.version() {
            return None;
        }
        let frame = key.frame.upgrade()?;
        let sources = model.native_field_paragraph_sources(address)?;
        let mut bindings = Vec::with_capacity(sources.len());
        for source in sources {
            let slot = FieldSlotKey {
                address: source.address,
                object: source.object,
            };
            let contexts = frame
                .occurrences
                .iter()
                .filter(|field| field.key == slot && Rc::ptr_eq(&field.payload, &source.payload))
                .map(|original| (original.reserved, original.glyph.source_style.clone()))
                .collect::<Vec<_>>();
            if contexts.is_empty() {
                return None;
            }
            bindings.push(FieldBinding {
                key: slot,
                payload: source.payload,
                contexts,
            });
        }
        bindings.sort_by_key(|binding| binding.key.object);
        if bindings
            .windows(2)
            .any(|pair| pair[0].key.object == pair[1].key.object)
        {
            return None;
        }
        let captured = PreparedDocFieldInputs {
            inputs: key.inputs.clone(),
            frame: std::rc::Weak::clone(&key.frame),
            bindings,
        };
        captured.current(self).then_some(captured)
    }
    /// Shape the current paragraph from SAME accepted native field slots and
    /// the existing native object/run fold. Preparing owner ONLY: no ordinary
    /// synchronization, provider key callbacks, field resolution/convergence or
    /// label shaping occurs. Original entries/pages/native glyph receipts stay
    /// intact; only the actual provisional paragraph is newly shaped.
    ///
    /// None refuses stale source/resource/style/object attribution. It cannot
    /// authorize an opaque field fallback or a new current paragraph owner.
    pub fn layout_provisional_paragraph_with_fields(
        &mut self,
        text: &crate::StyledString,
        props: crate::ParagraphProps,
        formatting: &crate::ParagraphFormatting,
        base: &crate::TextStyle,
        width: f32,
        inputs: DocPreeditFieldObjects<'_>,
    ) -> Option<LaidOutParagraph> {
        self.layout_provisional_paragraph_window_with_fields(
            text, props, formatting, base, width, inputs, 0,
        )
    }
    /// The same accepted provisional story producer at an original current-text
    /// boundary. Fixed destinations retain their own widths; source bytes and
    /// authored object ordinals are preserved by the normal native projection.
    /// No page planning, resource synchronization or field convergence occurs.
    /// A stale or unavailable accepted field context refuses before publication.
    #[allow(clippy::too_many_arguments)]
    pub fn layout_provisional_paragraph_window_with_fields(
        &mut self,
        text: &crate::StyledString,
        props: crate::ParagraphProps,
        formatting: &crate::ParagraphFormatting,
        base: &crate::TextStyle,
        width: f32,
        inputs: DocPreeditFieldObjects<'_>,
        start: usize,
    ) -> Option<LaidOutParagraph> {
        if !text.as_str().is_char_boundary(start) {
            return None;
        }
        if !inputs.fields.current(self)
            || base != &inputs.fields.inputs.base
            || !inputs
                .fields
                .inputs
                .resources
                .object_binding_matches(inputs.renderer)
            || !inputs.fields.supports(text)
        {
            return None;
        }
        let mut available = true;
        let prepared = self.prepare_story_paragraph_window(
            text,
            props,
            formatting,
            base,
            (width, start),
            crate::doc_layout::NativeStoryInputs {
                objects: inputs.renderer,
                origin: None,
                fields: None,
                prepared: Some((inputs.fields, &mut available)),
            },
        );
        (available && inputs.fields.current(self)).then_some(prepared.shaped)
    }
}

impl crate::DocLayoutIndex {
    /// Prepare the current cell story in its unchanged physical destinations.
    /// Original source/styles and accepted field receipts are explicit inputs;
    /// no model, page request or application admission policy is constructed.
    /// The existing native cell-progress owner retains spacing/alignment debt,
    /// terminal overflow and original source identity at width transitions.
    /// Returned native cells are immutable resources of those SAME windows.
    #[allow(clippy::too_many_arguments)]
    pub fn layout_provisional_cell_windows_with_fields(
        &mut self,
        block: crate::BlockId,
        addr: openapp_model::CellAddr,
        source: &crate::StyledParagraphCell,
        active: usize,
        text: &crate::StyledString,
        base: &crate::TextStyle,
        fields: &[PreparedDocFieldInputs],
        renderer: Option<&dyn crate::DocObjectRenderer>,
        templates: &[(
            crate::TableCellLayout,
            crate::doc_page_layout::CurrentCellDestination,
        )],
    ) -> Option<(
        crate::doc_page_layout::CurrentCellWindows,
        Vec<crate::TableCellLayout>,
    )> {
        if fields.len() != source.paras.len() || active >= source.paras.len() {
            return None;
        }
        let mut story = source.clone();
        story.paras[active].text = text.clone();
        let prepare = |index: &mut Self,
                       template: &crate::TableCellLayout,
                       start: Option<crate::doc_layout::CellSourceWindow>| {
            let mut current = template.clone();
            let insets = current.content_insets();
            let width = (current.display_width() - insets.left - insets.right).max(1.0);
            for (paragraph, (source, fields)) in story.paras.iter().zip(fields).enumerate() {
                let byte = start
                    .as_ref()
                    .filter(|start| start.paragraph == paragraph)
                    .map_or(0, |start| start.byte);
                let shape = index.layout_provisional_paragraph_window_with_fields(
                    &source.text,
                    source.props,
                    &source.formatting,
                    base,
                    width,
                    DocPreeditFieldObjects { renderer, fields },
                    byte,
                )?;
                current = current.with_current_native_objects(
                    paragraph,
                    Rc::new(shape),
                    source
                        .text
                        .objects()
                        .map(|(id, byte, _)| (id, byte.0))
                        .collect(),
                )?;
            }
            Some(current)
        };
        let mut first = prepare(self, &templates.first()?.0, None)?;
        first.prepare_content_origin(templates.first()?.1.row_height)?;
        let mut width = first.display_width();
        let destinations = templates
            .iter()
            .map(|(_, destination)| *destination)
            .collect::<Vec<_>>();
        crate::doc_page_layout::prepare_current_cell_windows_reflow(
            block,
            addr,
            &first,
            &destinations,
            |at, start, previous| {
                let template = &templates.get(at)?.0;
                if width.to_bits() == template.display_width().to_bits() {
                    return Some((previous.clone(), false));
                }
                let next = prepare(self, template, start)?;
                width = template.display_width();
                Some((next, true))
            },
        )
        .ok()
    }
}
