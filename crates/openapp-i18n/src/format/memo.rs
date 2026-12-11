//! Bounded per-thread formatter memoization. Each family keeps at most 64
//! entries, evicting the oldest inserted key (hits do not reorder entries).
//! Successful values and ordinary construction failures (`None`) use the same
//! bounded policy. A panic is never cached. Build outside the RefCell borrow so
//! constructors may use another formatter memo without a borrow panic.
use openapp_geo::Locale;
use std::cell::RefCell;
use std::collections::VecDeque;

const CAPACITY: usize = 64;
pub(crate) struct FormatterMemo<K, V>(VecDeque<(K, V)>);
impl<K, V> FormatterMemo<K, V> {
    pub(crate) const fn new() -> Self {
        Self(VecDeque::new())
    }
}
pub(crate) fn normalized_locale(locale: &Locale) -> icu_locale::Locale {
    crate::bridge::to_icu_locale(locale)
}
pub(crate) fn memoize<K: Eq, V: Clone>(
    cache: &RefCell<FormatterMemo<K, V>>,
    key: K,
    build: impl FnOnce() -> V,
) -> V {
    if let Some((_, value)) = cache.borrow().0.iter().find(|(stored, _)| stored == &key) {
        return value.clone();
    }
    let value = build();
    let mut cache = cache.borrow_mut();
    if cache.0.len() == CAPACITY {
        cache.0.pop_front();
    }
    cache.0.push_back((key, value.clone()));
    value
}
#[cfg(test)]
#[path = "../../tests/misc_3/lower_crates_l30_memo.rs"]
mod tests;
