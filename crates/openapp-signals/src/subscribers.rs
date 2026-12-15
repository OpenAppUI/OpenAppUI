//! Ordered subscriber membership. Small lists retain their compact vector;
//! large lists use indexed tombstones for amortized constant-time unsubscribe.
use crate::graph::ComputationKey;
use std::collections::HashMap;

const INDEX_THRESHOLD: usize = 256;

/// Insertion-ordered membership, with indexing only above the small-list cutoff.
pub(crate) enum Subscribers {
    Small(Vec<ComputationKey>),
    Indexed(Box<IndexedSubscribers>),
}

/// Sparse ordered slots plus the exact live slot for each generational key.
pub(crate) struct IndexedSubscribers {
    entries: Vec<Option<ComputationKey>>,
    positions: HashMap<ComputationKey, usize>,
}

impl Default for Subscribers {
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}

impl Subscribers {
    /// Number of live subscribers, excluding holes.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Small(entries) => entries.len(),
            Self::Indexed(indexed) => indexed.positions.len(),
        }
    }
    /// Whether this signal has no computation subscribers.
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Live subscribers in insertion order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &ComputationKey> {
        let (small, indexed): (&[ComputationKey], &[Option<ComputationKey>]) = match self {
            Self::Small(entries) => (entries, &[]),
            Self::Indexed(indexed) => (&[], &indexed.entries),
        };
        small
            .iter()
            .chain(indexed.iter().filter_map(Option::as_ref))
    }
    /// Copy the ordered membership before graph mutation or user code.
    pub(crate) fn snapshot(&self) -> Vec<ComputationKey> {
        let mut out = Vec::with_capacity(self.len());
        out.extend(self.iter().copied());
        out
    }
    /// Test live membership using the index when available.
    pub(crate) fn contains(&self, key: &ComputationKey) -> bool {
        match self {
            Self::Small(entries) => entries.contains(key),
            Self::Indexed(indexed) => indexed.positions.contains_key(key),
        }
    }
    /// Append a subscriber known to be absent (the computation owns deduplication).
    pub(crate) fn push(&mut self, key: ComputationKey) {
        debug_assert!(!self.contains(&key), "subscriber edge must be unique");
        if let Self::Small(entries) = self {
            if entries.len() < INDEX_THRESHOLD {
                entries.push(key);
                return;
            }
            let positions = entries
                .iter()
                .copied()
                .enumerate()
                .map(|(i, key)| (key, i))
                .collect();
            *self = Self::Indexed(Box::new(IndexedSubscribers {
                entries: entries.iter().copied().map(Some).collect(),
                positions,
            }));
        }
        if let Self::Indexed(indexed) = self {
            indexed.positions.insert(key, indexed.entries.len());
            indexed.entries.push(Some(key));
        }
    }
    /// Remove a subscriber while preserving the order of all survivors.
    pub(crate) fn remove(&mut self, key: &ComputationKey) {
        match self {
            Self::Small(entries) => {
                if let Some(index) = entries.iter().position(|entry| entry == key) {
                    entries.remove(index);
                }
            }
            Self::Indexed(indexed) => {
                let Some(index) = indexed.positions.remove(key) else {
                    return;
                };
                indexed.entries[index] = None;
                let len = indexed.positions.len();
                if len <= INDEX_THRESHOLD / 2 {
                    // Hysteresis avoids repeatedly promoting at the boundary.
                    *self = Self::Small(indexed.entries.iter().filter_map(|key| *key).collect());
                } else if indexed.entries.len() > len.saturating_mul(2) {
                    // Charge this linear pass to at least as many removals.
                    // Preserve insertion order: re-subscribing appends at the end.
                    indexed.entries.retain(Option::is_some);
                    if indexed.entries.capacity() > len.saturating_mul(4) {
                        indexed.entries.shrink_to(len.saturating_mul(2));
                    }
                    indexed.positions = indexed
                        .entries
                        .iter()
                        .enumerate()
                        .filter_map(|(i, key)| key.map(|key| (key, i)))
                        .collect();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slotmap::SlotMap;

    #[test]
    /// Compare ordered membership with a vector oracle through growth, churn and key reuse.
    fn indexed_churn_preserves_order_and_bounds_tombstones() {
        let mut arena: SlotMap<ComputationKey, ()> = SlotMap::with_key();
        let keys: Vec<_> = (0..512).map(|_| arena.insert(())).collect();
        let mut actual = Subscribers::default();
        let mut expected = Vec::new();
        // Cross the small-list threshold, churn through many compactions, and
        // include absent removals, membership checks, and slot generation reuse.
        let mut random = 7_u64;
        for _ in 0..20_000 {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            let key = keys[((random >> 32) as usize) % keys.len()];
            if random & 4 == 0 {
                actual.remove(&key);
                expected.retain(|entry| *entry != key);
            } else {
                if !expected.contains(&key) {
                    actual.push(key);
                    expected.push(key);
                }
            }
            assert_eq!(actual.snapshot(), expected);
            assert_eq!(actual.len(), expected.len());
            if let Subscribers::Indexed(indexed) = &actual {
                assert!(indexed.entries.len() <= 2 * actual.len());
            }
            for key in &keys {
                assert_eq!(actual.contains(key), expected.contains(key));
            }
        }
        for key in &keys {
            actual.remove(key);
        }
        assert!(actual.is_empty());
        assert!(matches!(actual, Subscribers::Small(_)));
        let old = keys[0];
        arena.remove(old);
        let new = arena.insert(());
        actual.push(new);
        actual.remove(&old);
        assert_eq!(actual.snapshot(), vec![new]);
    }

    /// Reusing an arena slot cannot let a stale key remove its new occupant.
    #[test]
    fn indexed_membership_distinguishes_key_generations() {
        let mut arena: SlotMap<ComputationKey, ()> = SlotMap::with_key();
        let keys: Vec<_> = (0..512).map(|_| arena.insert(())).collect();
        let mut actual = Subscribers::default();
        for &key in &keys {
            actual.push(key);
        }
        let old = keys[0];
        actual.remove(&old);
        arena.remove(old);
        let new = arena.insert(());
        actual.push(new);
        actual.remove(&old);
        assert_eq!(actual.len(), keys.len());
        assert!(!actual.contains(&old));
        assert!(actual.contains(&new));
        assert_eq!(actual.snapshot().last(), Some(&new));
    }
}
