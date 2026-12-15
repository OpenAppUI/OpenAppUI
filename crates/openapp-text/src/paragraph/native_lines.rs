//! Bounded immutable programs for the SAME already laid out native lines.
use super::*;
impl LaidOutParagraph {
    /// Original native visual-line drawing, lazily retained by this immutable
    /// paragraph. At most one program per native source line; no second layout,
    /// model, provider measurement or receiving frame enters construction.
    #[doc(hidden)]
    pub fn recorded_line(&self, line: usize) -> Option<openapp_paint::RecordedParagraph> {
        let count = self.line_count();
        if line >= count {
            return None;
        }
        let mut programs = self.shape.line_recordings().borrow_mut();
        if programs.is_empty() {
            programs.resize_with(count, || None);
        }
        Some(
            programs[line]
                .get_or_insert_with(|| {
                    openapp_paint::RecordedParagraph::record(&NativeLine { owner: self, line })
                })
                .clone(),
        )
    }
}
struct NativeLine<'a> {
    owner: &'a LaidOutParagraph,
    line: usize,
}
impl openapp_paint::__private::ParagraphSeal for NativeLine<'_> {}
impl Paragraph for NativeLine<'_> {
    fn intrinsic_size(&self) -> Size {
        Paragraph::intrinsic_size(self.owner)
    }
    fn ink_bounds(&self) -> Rect {
        Paragraph::ink_bounds(self.owner)
    }
    fn glyph_count(&self) -> u32 {
        self.owner.text[self.owner.line_range(self.line)]
            .chars()
            .count()
            .min(u32::MAX as usize) as u32
    }
    fn record(&self, recorder: &mut openapp_paint::ParagraphRecorder) {
        if let Some(native) = self.owner.native() {
            openapp_paint::__private::record_native_text_lines(
                recorder,
                &native,
                Point::ZERO,
                self.line..self.line + 1,
            );
        }
        if let Some(projection) = &self.owner.source_projection {
            for leader in projection
                .leaders
                .iter()
                .filter(|leader| leader.row == self.line)
            {
                recorder.stroke_path(&leader.path, &leader.paint, &leader.stroke);
            }
        }
    }
}
