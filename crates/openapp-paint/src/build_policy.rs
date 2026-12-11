//! Shared successful-build caching and bounded failure diagnostics.
use crate::cache::SoftCache;
use std::{collections::HashSet, hash::Hash};

pub(crate) struct BuildPolicy<K> {
    pub(crate) hits: u64,
    pub(crate) misses: u64,
    pub(crate) failed_warned: HashSet<K>,
}
impl<K> Default for BuildPolicy<K> {
    fn default() -> Self {
        Self {
            hits: 0,
            misses: 0,
            failed_warned: HashSet::new(),
        }
    }
}
impl<K: Clone + Eq + Hash> BuildPolicy<K> {
    pub(crate) fn get_or_build<V: Clone, E>(
        &mut self,
        cache: &mut SoftCache<K, V>,
        key: K,
        warning_capacity: usize,
        build: impl FnOnce() -> Result<V, E>,
        warn: impl FnOnce(&K, E),
    ) -> Option<V> {
        if let Some(value) = cache.get(&key) {
            self.hits = self.hits.saturating_add(1);
            return Some(value.clone());
        }
        self.misses = self.misses.saturating_add(1);
        match build() {
            Ok(value) => {
                cache.insert(key, value.clone());
                Some(value)
            }
            Err(error) => {
                if self.failed_warned.len() >= warning_capacity {
                    self.failed_warned.clear();
                }
                if self.failed_warned.insert(key.clone()) {
                    warn(&key, error);
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_builds_retry_without_evicting_successes_or_spamming() {
        let mut cache = SoftCache::new(2);
        let mut policy = BuildPolicy::default();
        assert_eq!(
            policy.get_or_build(&mut cache, 1, 2, || Ok::<_, ()>(7), |_, _| panic!()),
            Some(7)
        );
        let mut warnings = 0;
        for _ in 0..3 {
            assert_eq!(
                policy.get_or_build(&mut cache, 2, 2, || Err::<i32, _>(()), |_, _| warnings += 1),
                None
            );
        }
        assert_eq!(warnings, 1);
        assert_eq!(
            policy.get_or_build(
                &mut cache,
                1,
                2,
                || -> Result<i32, ()> { panic!() },
                |_, _| panic!()
            ),
            Some(7)
        );
        assert_eq!((policy.hits, policy.misses), (1, 4));
        assert_eq!(
            policy.get_or_build(&mut cache, 2, 2, || Ok::<_, ()>(8), |_, _| panic!()),
            Some(8)
        );
    }
    #[test]
    fn zero_capacity_retains_no_values_and_warning_keys_remain_bounded() {
        let mut cache = SoftCache::new(0);
        let mut policy = BuildPolicy::default();
        assert_eq!(
            policy.get_or_build(&mut cache, 1, 0, || Ok::<_, ()>(7), |_, _| {}),
            Some(7)
        );
        assert!(cache.is_empty());
        for key in 0..8 {
            policy.get_or_build(&mut cache, key, 2, || Err::<i32, _>(()), |_, _| {});
        }
        assert!(policy.failed_warned.len() <= 2);
    }
}
