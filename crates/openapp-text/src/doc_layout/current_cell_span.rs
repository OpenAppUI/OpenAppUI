//! Current native cell span through the same original paragraph stack owner.
use super::{LaidOutParagraph, ParagraphStack, Rc, StackOrder, TableCellLayout};

impl TableCellLayout {
    /// Substitute one already prepared native composition paragraph while
    /// preserving original paragraph/object identities and canonical spacing.
    /// This pure preparation does not shape, measure, mutate model/history,
    /// change row/page allocations, or acquire object payloads.
    ///
    /// `object_bytes` is the temporary StyledString's original-object order;
    /// an insertion changes byte positions without compacting native ordinals.
    pub fn with_current_native_paragraph(
        &self,
        paragraph: usize,
        shaped: Rc<LaidOutParagraph>,
        object_bytes: Vec<usize>,
    ) -> Option<Self> {
        let original = self.paras.get(paragraph)?;
        if object_bytes.len() != original.object_ids.len() {
            return None;
        }
        let objects = original
            .object_ids
            .iter()
            .copied()
            .zip(object_bytes)
            .collect();
        self.with_current_native_objects(paragraph, shaped, objects)
    }
    /// Substitute the SAME native paragraph with an ordered subset of its
    /// original objects after selected-source replacement. Object identity and
    /// current byte are explicit; removed slots never alias a later object.
    /// This delegates to the same canonical paragraph stack and prepares no
    /// shapes, measurements, model edits or physical page allocation.
    pub fn with_current_native_objects(
        &self,
        paragraph: usize,
        shaped: Rc<LaidOutParagraph>,
        objects: Vec<(crate::ObjectId, usize)>,
    ) -> Option<Self> {
        let original = self.paras.get(paragraph)?;
        if shaped.authored_placeholder_rects().len() != objects.len()
            || objects
                .iter()
                .any(|(_, byte)| *byte >= shaped.text_byte_len())
            || objects.windows(2).any(|pair| pair[0].1 >= pair[1].1)
        {
            return None;
        }
        let mut previous = None;
        for (id, _) in &objects {
            let ordinal = original
                .object_ids
                .iter()
                .position(|original| original == id)?;
            if previous.is_some_and(|before| before >= ordinal) {
                return None;
            }
            previous = Some(ordinal);
        }
        let mut current = self.clone();
        current.paras[paragraph].shaped = shaped;
        current.paras[paragraph].object_ids = objects.iter().map(|(id, _)| *id).collect();
        current.paras[paragraph].object_bytes = objects.into_iter().map(|(_, byte)| byte).collect();
        let mut stack = ParagraphStack::new(0.0, StackOrder::Linear);
        for para in &mut current.paras {
            let height = para.shaped.height();
            if !height.is_finite() || height < 0.0 {
                return None;
            }
            let (y, transition) = stack.push(para.transition.original_spacing(), height);
            if !y.is_finite() || y < 0.0 {
                return None;
            }
            para.y = y;
            para.transition = transition.with_pagination(para.transition.pagination());
        }
        current.content_height = stack.finish();
        (current.content_height.is_finite() && current.content_height >= 0.0).then_some(current)
    }
}

/// One original-row alignment formula; full canonical content includes After.
pub(super) fn cell_content_origin(
    row_height: f32,
    content_height: f32,
    alignment: crate::DocCellVerticalAlign,
    vertical_inset: f32,
) -> f32 {
    let free =
        (f64::from(row_height) - f64::from(vertical_inset) - f64::from(content_height)).max(0.0);
    match alignment {
        crate::DocCellVerticalAlign::Top => 0.0,
        crate::DocCellVerticalAlign::Center => (free * 0.5) as f32,
        crate::DocCellVerticalAlign::Bottom => free as f32,
    }
}
impl TableCellLayout {
    /// Prepare the same original-row origin for an already accepted current
    /// native span. This changes no model, row allocation, pages or shape.
    pub fn prepare_content_origin(&mut self, row_height: f32) -> Option<()> {
        if !row_height.is_finite()
            || row_height < 0.0
            || !self.content_height.is_finite()
            || self.content_height < 0.0
        {
            return None;
        }
        self.content_origin = cell_content_origin(
            self.display_height(row_height),
            self.content_height,
            self.props.vertical_align,
            self.vertical_inset(),
        );
        self.content_origin.is_finite().then_some(())
    }
}
