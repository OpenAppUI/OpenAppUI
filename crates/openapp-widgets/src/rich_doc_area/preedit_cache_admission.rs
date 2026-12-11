//! Admission at the existing shared preedit cache owner.
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Busy,
    Unavailable,
}
pub(super) struct PreeditCache<K, V> {
    last: Option<(K, Rc<V>)>,
    phase: Phase,
}
impl<K, V> Default for PreeditCache<K, V> {
    fn default() -> Self {
        Self {
            last: None,
            phase: Phase::Ready,
        }
    }
}
impl<K, V> PreeditCache<K, V> {
    pub(super) fn busy(&self) -> bool {
        self.phase == Phase::Busy
    }
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn last_value(&self) -> Option<Rc<V>> {
        self.last.as_ref().map(|(_, value)| Rc::clone(value))
    }
}
/// The producer's private capability to use the normal native owner while
/// public live-layout queries refuse reentry. This owns no RefCell loan.
pub(super) struct Admission<K, V> {
    cache: Rc<RefCell<PreeditCache<K, V>>>,
    preparing: bool,
    finished: bool,
}
impl<K: PartialEq, V> Admission<K, V> {
    pub(super) fn begin(cache: &Rc<RefCell<PreeditCache<K, V>>>) -> Option<Self> {
        {
            let mut slot = cache.borrow_mut();
            if slot.phase == Phase::Busy {
                return None;
            }
            slot.phase = Phase::Busy;
        }
        Some(Self {
            cache: Rc::clone(cache),
            preparing: true,
            finished: false,
        })
    }
    /// Pure readers borrow the same accepted value; an unavailable or busy
    /// publication never authorizes a repair or a replacement native shape.
    pub(super) fn consume(cache: &Rc<RefCell<PreeditCache<K, V>>>) -> Option<Self> {
        {
            let mut slot = cache.borrow_mut();
            if slot.phase != Phase::Ready {
                return None;
            }
            slot.phase = Phase::Busy;
        }
        Some(Self {
            cache: Rc::clone(cache),
            preparing: false,
            finished: false,
        })
    }
    pub(super) fn belongs_to(&self, cache: &Rc<RefCell<PreeditCache<K, V>>>) -> bool {
        Rc::ptr_eq(&self.cache, cache)
    }
    pub(super) fn is_preparing(&self) -> bool {
        self.preparing
    }
    pub(super) fn clear(mut self) {
        let retired = self.cache.borrow_mut().last.take();
        // Provider/native destructors, too, run outside the cache loan and
        // while reentrant ordinary queries still see Busy.
        drop(retired);
        self.cache.borrow_mut().phase = Phase::Ready;
        self.finished = true;
    }
    pub(super) fn matching(&self, key: &K) -> Option<Rc<V>> {
        self.cache
            .borrow()
            .last
            .as_ref()
            .and_then(|(accepted, value)| (accepted == key).then(|| Rc::clone(value)))
    }
    pub(super) fn accept_existing(mut self, value: Rc<V>) -> Rc<V> {
        self.cache.borrow_mut().phase = Phase::Ready;
        self.finished = true;
        value
    }
    pub(super) fn publish(mut self, key: K, value: Rc<V>) {
        let retired = self.cache.borrow_mut().last.replace((key, value));
        drop(retired);
        self.cache.borrow_mut().phase = Phase::Ready;
        self.finished = true;
    }
}
impl<K, V> Drop for Admission<K, V> {
    fn drop(&mut self) {
        if !self.finished {
            // Retain the last genuine native owner when a prepare refuses.
            self.cache.borrow_mut().phase = Phase::Unavailable;
        }
    }
}
