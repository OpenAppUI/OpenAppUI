//! Screen-distance navigation over sparse, variable-sized grid tracks.
use super::AxisMetrics;

/// Find the visible track start nearest one screen-distance from `from`.
///
/// The caller supplies the usable viewport extent (excluding frozen bands).
/// Hidden tracks are skipped without expanding them. A positive distance moves
/// at least one visible track, even when the current track exceeds a screen.
/// Boundaries stay in place; invalid origins or distances return `None`.
pub fn page_target(axis: &AxisMetrics, from: usize, distance: f32, forward: bool) -> Option<usize> {
    if !distance.is_finite() || distance <= 0.0 || axis.next_visible(from) != Some(from) {
        return None;
    }
    let origin = axis.offset_of(from);
    let desired = if forward {
        origin + distance
    } else {
        origin - distance
    }
    .max(0.0);
    let lower = axis.index_at(desired);
    let upper = axis.next_visible(lower.saturating_add(1));
    let mut target = lower;
    if let Some(upper) = upper {
        let low_distance = (desired - axis.offset_of(lower)).abs();
        let high_distance = (axis.offset_of(upper) - desired).abs();
        if high_distance < low_distance || (forward && high_distance == low_distance) {
            target = upper;
        }
    }
    if forward && target <= from {
        target = axis.next_visible(from.saturating_add(1)).unwrap_or(from);
    } else if !forward && target >= from {
        target = from
            .checked_sub(1)
            .and_then(|i| axis.previous_visible(i))
            .unwrap_or(from);
    }
    Some(target)
}
