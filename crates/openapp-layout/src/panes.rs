//! Shared constrained-proportion sizing for resizable panes.
use openapp_geo::{finitize_length, RectEdge};

/// Reserve gutters before allocating pane proportions. Returns content extent
/// and the effective per-gutter width, capped when the allocation is tiny.
pub fn pane_space(extent: f32, count: usize, gutter: f32) -> (f32, f32) {
    let extent = finitize_length(extent);
    let gaps = count.saturating_sub(1);
    if gaps == 0 {
        return (extent, 0.0);
    }
    let total = (f64::from(finitize_length(gutter)) * gaps as f64).min(f64::from(extent)) as f32;
    (extent - total, total / gaps as f32)
}

/// Resolve proportions constrained by per-pane minimums into caller-owned output.
/// Nonbinding minimums do not change the requested proportions. If minimums
/// cannot fit, declaration order receives its minimum until space is exhausted.
/// Missing/invalid weights are zero; an all-zero active set shares equally.
/// No allocation or reactive state is introduced.
pub fn resolve_pane_extents(out: &mut [f32], content: f32, mins: &[f32], weights: &[f32]) {
    let min = |i: usize| f64::from(finitize_length(mins.get(i).copied().unwrap_or(0.0)));
    let weight = |i: usize| f64::from(finitize_length(weights.get(i).copied().unwrap_or(0.0)));
    let mut remaining = f64::from(finitize_length(content));
    if (0..out.len()).map(min).sum::<f64>() >= remaining {
        for (i, slot) in out.iter_mut().enumerate() {
            let give = min(i).min(remaining);
            *slot = give as f32;
            remaining -= give;
        }
        return;
    }
    out.fill(-1.0);
    loop {
        let active = out.iter().filter(|v| **v < 0.0).count();
        if active == 0 {
            break;
        }
        let sum = out
            .iter()
            .enumerate()
            .filter(|(_, v)| **v < 0.0)
            .map(|(i, _)| weight(i))
            .sum::<f64>();
        let budget = remaining;
        let quota = |i| {
            if sum > 0.0 {
                budget * weight(i) / sum
            } else {
                budget / active as f64
            }
        };
        let mut fixed = false;
        for (i, slot) in out.iter_mut().enumerate() {
            if *slot < 0.0 && min(i) > quota(i) {
                *slot = min(i) as f32;
                remaining -= min(i);
                fixed = true;
            }
        }
        if !fixed {
            for (i, slot) in out.iter_mut().enumerate() {
                if *slot < 0.0 {
                    *slot = quota(i).max(0.0) as f32;
                }
            }
            break;
        }
    }
}

/// Place solved extents from a physical edge, using the same bounded strip
/// operation as other content geometry. Output length must match extents.
pub fn place_panes<S>(
    out: &mut [openapp_geo::space::Rect<S>],
    mut bounds: openapp_geo::space::Rect<S>,
    edge: RectEdge,
    gap: f32,
    extents: &[f32],
) {
    assert_eq!(out.len(), extents.len());
    for (slot, extent) in out.iter_mut().zip(extents) {
        let (pane, rest) = bounds.split_edge(edge, *extent, gap);
        *slot = pane;
        bounds = rest;
    }
}

/// Clamp an adjacent-pane boundary while preserving the pair's total extent.
/// If minimums conflict, the leading pane has declaration-order priority.
pub fn clamp_pane_boundary(raw: f32, extent: f32, leading_min: f32, trailing_min: f32) -> f32 {
    let extent = finitize_length(extent);
    let lower = finitize_length(leading_min).min(extent);
    let upper = (extent - finitize_length(trailing_min)).max(lower);
    openapp_geo::finite_or(raw, lower).clamp(lower, upper)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonbinding_minimums_preserve_proportions() {
        let mut out = [0.0; 2];
        resolve_pane_extents(&mut out, 1000.0, &[200.0, 100.0], &[1.0, 1.0]);
        assert_eq!(out, [500.0, 500.0]);
    }
    #[test]
    fn constrained_pane_redistributes_to_remaining_weights() {
        let mut out = [0.0; 3];
        resolve_pane_extents(&mut out, 1000.0, &[600.0, 0.0, 0.0], &[1.0, 1.0, 2.0]);
        assert_eq!(out[0], 600.0);
        assert!((out[1] - 400.0 / 3.0).abs() < 0.001);
        assert!((out[2] - 800.0 / 3.0).abs() < 0.001);
    }
    #[test]
    fn oversubscription_is_bounded_in_declaration_order() {
        let mut out = [0.0; 3];
        resolve_pane_extents(&mut out, 100.0, &[60.0, 60.0, 60.0], &[1.0; 3]);
        assert_eq!(out, [60.0, 40.0, 0.0]);
    }
    #[test]
    fn invalid_and_extreme_weights_remain_finite() {
        for weights in [[f32::NAN, f32::INFINITY], [-1.0, 0.0], [f32::MAX, f32::MAX]] {
            let mut out = [0.0; 2];
            resolve_pane_extents(&mut out, 100.0, &[], &weights);
            assert_eq!(out, [50.0, 50.0]);
        }
    }
    #[test]
    fn gutter_budget_cannot_exceed_extent() {
        assert_eq!(pane_space(10.0, 3, 100.0), (0.0, 5.0));
    }
    #[test]
    fn impossible_minimum_cannot_overflow_pair() {
        assert_eq!(clamp_pane_boundary(500.0, 10.0, 100.0, 100.0), 10.0);
    }
}
