//! Bounded native measurement metadata, using the shared axis implementation.
use openapp_grid::engine::AxisMetrics;
use openapp_signals::Signal;
use std::{cell::RefCell, collections::HashMap, hash::Hash, sync::Arc};

pub(crate) struct MeasuredRows<K> {
    pub estimate: f32,
    pub limit: usize,
    pub axis: Signal<Arc<AxisMetrics>>,
    state: RefCell<State<K>>,
}
struct Sample {
    height: f32,
    used: u64,
}
struct State<K> {
    samples: HashMap<K, Sample>,
    context: String,
    revision: u64,
    shape: (usize, usize),
    clock: u64,
}
impl<K: Clone + Eq + Hash + 'static> MeasuredRows<K> {
    pub fn new(estimate: f32, limit: usize) -> Self {
        let estimate = openapp_geo::finite_or(estimate, 32.0).max(1.0);
        Self {
            estimate,
            limit: limit.max(1),
            axis: Signal::new(Arc::new(AxisMetrics::new(0, estimate))),
            state: RefCell::new(State {
                samples: HashMap::new(),
                context: String::new(),
                revision: 0,
                shape: (0, 0),
                clock: 0,
            }),
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &self,
        keys: &dyn openapp_widget::RowKeys<K>,
        measured: Vec<(K, f32, f32)>,
        columns: usize,
        width: f32,
        gap: f32,
        style: &openapp_style::ComputedStyle,
        revision: u64,
    ) {
        let context = format!(
            "{:?}",
            (
                width,
                columns,
                crate::typography::content_scale(),
                &style.font_family,
                style.font_size,
                style.font_weight,
                style.font_style,
                style.line_height,
                style.letter_spacing,
                style.word_spacing,
                style.text_transform,
                (style.density, &style.type_scale)
            )
        );
        let mut state = self.state.borrow_mut();
        let changed_context = state.context != context;
        let mut changed =
            changed_context || state.shape != (keys.len(), columns) || state.revision != revision;
        if changed_context {
            state.samples.clear();
            state.context = context;
        }
        if state.revision != revision {
            state.samples.retain(|key, _| keys.position(key).is_some());
            state.revision = revision;
        }
        state.shape = (keys.len(), columns);
        state.clock = state.clock.wrapping_add(1);
        let clock = state.clock;
        let cell_width = ((width + gap) / columns as f32 - gap).max(1.0);
        let budget = self.limit.max(measured.len());
        if !changed_context {
            for (key, height, measured_width) in measured {
                if height < 0.0
                    || !height.is_finite()
                    || (measured_width - cell_width).abs() > 0.5
                    || keys.position(&key).is_none()
                {
                    continue;
                }
                let height = height.max(1.0);
                if state
                    .samples
                    .get(&key)
                    .is_none_or(|old| (old.height - height).abs() > 0.5)
                {
                    changed = true;
                }
                state.samples.insert(
                    key,
                    Sample {
                        height,
                        used: clock,
                    },
                );
            }
        }
        if state.samples.len() > budget {
            let mut ages: Vec<_> = state
                .samples
                .iter()
                .map(|(k, v)| (k.clone(), v.used))
                .collect();
            ages.sort_by_key(|v| v.1);
            for (key, _) in ages.into_iter().take(state.samples.len() - budget) {
                state.samples.remove(&key);
            }
            changed = true;
        }
        if !changed {
            return;
        }
        let rows = keys.len() / columns + usize::from(keys.len() % columns != 0);
        let mut sizes = std::collections::BTreeMap::<usize, f32>::new();
        for (key, sample) in &state.samples {
            if let Some(index) = keys.position(key) {
                sizes
                    .entry(index / columns)
                    .and_modify(|h| *h = h.max(sample.height))
                    .or_insert(sample.height);
            }
        }
        // An unmeasured cell in a grid row keeps its estimate until measured;
        // every measured peer still contributes to the row's maximum.
        for (row, height) in &mut sizes {
            let start = *row * columns;
            let count = columns.min(keys.len() - start);
            if (start..start + count).any(|i| {
                keys.key_at(i)
                    .is_none_or(|k| !state.samples.contains_key(&k))
            }) {
                *height = height.max(self.estimate);
            }
        }
        let mut axis = AxisMetrics::new(rows, self.estimate + gap);
        axis.set_extent_ranges(
            sizes
                .into_iter()
                .map(|(row, height)| (row..row + 1, height + gap)),
        );
        drop(state);
        self.axis.set(Arc::new(axis));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_measurements_bound_cache_and_reuse_the_shared_inverse_at_mass_scale() {
        openapp_test_worker::on_main(|| {
            let core = MeasuredRows::new(64.0, 2);
            let keys = crate::row_keys::PositionKeys(100_000_000);
            let style = openapp_style::ComputedStyle::root_default();
            core.prepare(&keys, vec![], 1, 400.0, 0.0, &style, 1);
            core.prepare(
                &keys,
                (0..12).map(|i| (i, 100.0 + i as f32, 400.0)).collect(),
                1,
                400.0,
                0.0,
                &style,
                1,
            );
            assert_eq!(
                core.state.borrow().samples.len(),
                12,
                "mounted rows may exceed the soft budget"
            );
            core.prepare(&keys, vec![(11, 111.0, 400.0)], 1, 400.0, 0.0, &style, 1);
            assert_eq!(core.state.borrow().samples.len(), 2);
            let axis = core.axis.peek();
            assert_eq!(axis.count(), 100_000_000);
            assert_eq!(axis.extent_of(11), 111.0);
            // Probe within f32 pixel precision; the 100M-row baseline remains sparse.
            let y = axis.offset_of(80_000);
            assert_eq!(axis.index_at(y + 1.0), 80_000);
            let old = core.axis.peek();
            core.prepare(&keys, vec![(11, 111.0, 400.0)], 1, 400.0, 0.0, &style, 1);
            assert!(
                Arc::ptr_eq(&old, &core.axis.peek()),
                "idle measurements must publish nothing"
            );
            core.prepare(&keys, vec![(11, 111.0, 400.0)], 1, 200.0, 0.0, &style, 1);
            assert_eq!(
                core.axis.peek().extent_of(11),
                64.0,
                "width changes invalidate old measurements"
            );
            core.prepare(&keys, vec![(11, 222.0, 200.0)], 1, 200.0, 0.0, &style, 1);
            assert_eq!(core.axis.peek().extent_of(11), 222.0);
            let mut heading_changed = style.clone();
            heading_changed.type_scale.heading = 48.0;
            assert_eq!(heading_changed.font_size, style.font_size);
            core.prepare(&keys, vec![], 1, 200.0, 0.0, &heading_changed, 1);
            assert_eq!(
                core.axis.peek().extent_of(11),
                64.0,
                "a role-specific type-scale change invalidates offscreen metadata too"
            );
        });
    }
    #[test]
    fn grid_rows_use_tallest_peer_and_removed_keys_leave_the_cache() {
        openapp_test_worker::on_main(|| {
            let core = MeasuredRows::new(64.0, 16);
            let keys = crate::row_keys::PositionKeys(5);
            let style = openapp_style::ComputedStyle::root_default();
            core.prepare(&keys, vec![], 2, 410.0, 10.0, &style, 1);
            core.prepare(
                &keys,
                vec![(0, 20.0, 200.0), (1, 130.0, 200.0), (4, 90.0, 200.0)],
                2,
                410.0,
                10.0,
                &style,
                1,
            );
            assert_eq!(core.axis.peek().extent_of(0), 140.0);
            assert_eq!(core.axis.peek().extent_of(1), 74.0);
            assert_eq!(core.axis.peek().extent_of(2), 100.0);
            core.prepare(
                &crate::row_keys::PositionKeys(2),
                vec![],
                2,
                410.0,
                10.0,
                &style,
                2,
            );
            assert!(!core.state.borrow().samples.contains_key(&4));
            assert_eq!(core.axis.peek().count(), 1);
        });
    }
}
