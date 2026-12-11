//! Owner-thread texture admission. Leases survive caches and GPU retirement.
use std::{cell::Cell, rc::Rc};
pub(super) const GPU_LIMIT: u64 = 1024 * 1024 * 1024;
pub(super) const UI_LIMIT: u64 = 128 * 1024 * 1024;
pub(super) const SCRATCH_LIMIT: u64 = 128 * 1024 * 1024;
#[derive(Debug)]
pub(super) struct Budget {
    used: Cell<u64>,
    peak: Cell<u64>,
    limit: u64,
}
impl Budget {
    pub fn new(limit: u64) -> Rc<Self> {
        Rc::new(Self {
            used: Cell::new(0),
            peak: Cell::new(0),
            limit,
        })
    }
    pub fn fits(&self, bytes: u64) -> bool {
        self.used
            .get()
            .checked_add(bytes)
            .is_some_and(|next| next <= self.limit)
    }
    pub fn reserve(self: &Rc<Self>, bytes: u64) -> Option<Lease> {
        let next = self.used.get().checked_add(bytes)?;
        if next > self.limit {
            return None;
        }
        self.used.set(next);
        self.peak.set(self.peak.get().max(next));
        Some(Lease {
            budget: self.clone(),
            bytes,
        })
    }
    pub fn used(&self) -> u64 {
        self.used.get()
    }
    pub fn peak(&self) -> u64 {
        self.peak.get()
    }
}
pub(super) struct Lease {
    budget: Rc<Budget>,
    pub bytes: u64,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.budget.used.set(self.budget.used.get() - self.bytes);
    }
}
/// Conservative admission charge: aligned rows/pages and a floor for small
/// texture allocations. Driver heaps and presentation images remain opaque.
pub(super) fn texture_bytes(size: (u32, u32), bytes_per_pixel: u64) -> u64 {
    let row = (u64::from(size.0) * bytes_per_pixel).div_ceil(256) * 256;
    row.saturating_mul(u64::from(size.1))
        .div_ceil(4096)
        .saturating_mul(4096)
        .max(64 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_and_retired_leases_keep_the_budget_until_final_drop() {
        let b = Budget::new(10);
        let texture = Rc::new(b.reserve(8).unwrap());
        let retired = texture.clone();
        drop(texture);
        assert!(b.reserve(3).is_none());
        assert_eq!(b.used(), 8);
        drop(retired);
        assert_eq!(b.used(), 0);
        let _next = b.reserve(10).unwrap();
        assert_eq!(b.peak(), 10);
        assert!(b.reserve(u64::MAX).is_none());
    }
}
