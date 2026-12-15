//! Selection formatting for the existing generic styled models and carets.
use openapp_text::{
    BytePos, Caret, CaretPos, RichStyle, RunEdit, SharedTextModel, StyledTextModel,
};

/// The generic editors' existing policy: clone the selection START style and
/// write it over the complete range. The model owns no-op detection and Undo.
/// A true return means a nonempty selection was forwarded, not a model change.
pub(crate) fn apply<M: StyledTextModel<Style = RichStyle> + 'static>(
    model: &SharedTextModel<M>,
    caret: Option<&Caret>,
    edit: RunEdit,
) -> bool {
    let Some(selection) = caret.and_then(Caret::peek_selection) else {
        return false;
    };
    let (lo, hi, mut style) = {
        let model = model.borrow_untracked();
        let a = model.caret_pos_to_byte(CaretPos(selection.start));
        let b = model.caret_pos_to_byte(CaretPos(selection.end));
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        if lo >= hi {
            return false;
        }
        (lo, hi, model.style_at(lo).clone())
    };
    // An unchanged START sample does not make later selected runs identical.
    if edit.apply_normalized(&mut style).is_none() {
        return false;
    }
    model
        .borrow_mut()
        .set_style(BytePos(lo.0)..BytePos(hi.0), style);
    true
}

/// The run-tier format read-back for the generic styled editors (tracked: a
/// derived that calls it re-runs when the caret, the selection or the model
/// moves). A selection votes over every run it spans; a collapsed caret reads
/// the character before it (typing continues the left neighbour's style), or
/// the first position's style at the start of the text.
pub(crate) fn caret_format<M: StyledTextModel<Style = RichStyle> + 'static>(
    model: &SharedTextModel<M>,
    caret: Option<&Caret>,
) -> crate::CaretFormat {
    let selection = caret.and_then(Caret::selection);
    let position = caret.map(Caret::position_value);
    let model = model.borrow();
    let styles: Vec<RichStyle> = match selection {
        Some(selection) => {
            let a = model.caret_pos_to_byte(CaretPos(selection.start));
            let b = model.caret_pos_to_byte(CaretPos(selection.end));
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            model
                .runs_in(lo..hi)
                .map(|(_, style)| style.clone())
                .collect()
        }
        None => {
            let at = position.map_or(BytePos(0), |position| model.caret_pos_to_byte(position));
            vec![model.style_at(BytePos(at.0.saturating_sub(1))).clone()]
        }
    };
    crate::CaretFormat::from_runs(&styles)
}
