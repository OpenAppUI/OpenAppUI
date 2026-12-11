//! One remove/insert convention for native list and board placement.
/// `before` names an insertion boundary in the ORIGINAL sequence (len = append).
/// Returns the final index, or None for an invalid original source/boundary.
pub(crate) fn move_before<T>(values: &mut Vec<T>, from: usize, before: usize) -> Option<usize> {
    if from >= values.len() || before > values.len() {
        return None;
    }
    let to = before - usize::from(from < before);
    if from != to {
        let value = values.remove(from);
        values.insert(to, value);
    }
    Some(to)
}
