//! W2 — `Eq` / `Hash` consistency at full HashSet/HashMap cardinality.
//!
//! `WidgetId` is the key into the widget arena's `HashMap<WidgetId, WidgetSlot>`
//! (openapp-widget/src/arena.rs:137) and flows through the signals-runtime
//! subscription index. The arena invariant is: N distinct minted ids occupy
//! N distinct map slots, and equal ids collide onto one. This witness pins:
//!   (a) `Eq` exactly mirrors the underlying `NonZeroU64` `Eq`
//!       (`from_raw(x) == from_raw(y)` iff `x == y`);
//!   (b) full cardinality — N distinct raws -> HashSet len N; M repeats -> len 1;
//!   (c) the Hash<->Eq law measured directly via a `Hasher`
//!       (equal ids -> identical `finish()`);
//!   (d) `WidgetId` as a `HashMap` key round-trips insert-then-get
//!       (the arena's actual usage).
//!
//! Comparisons are EXACT — `NonZeroU64`-backed identity, float tolerance N/A.

use core::num::NonZeroU64;
use openapp_geo::WidgetId;
use proptest::prelude::*;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

fn nz(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).expect("non-zero by construction")
}

/// Hash a single value through the std default hasher and return the digest.
fn hash_of<T: Hash>(t: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// N distinct raw values (1..=N) produce a HashSet of exactly N elements:
/// no two distinct ids may collide into one slot. This is the exact arena
/// "N distinct ids -> N map entries" invariant at non-trivial cardinality.
#[test]
fn distinct_ids_fill_hashset_at_full_cardinality() {
    const N: u64 = 1000;
    let set: HashSet<WidgetId> = (1..=N).map(|i| WidgetId::from_raw(nz(i))).collect();
    assert_eq!(
        set.len() as u64,
        N,
        "{N} distinct raws must yield {N} set entries"
    );
}

/// M copies of the SAME raw dedupe to a single element (equal ids collide).
#[test]
fn repeated_id_dedupes_to_one() {
    const M: usize = 500;
    let id = WidgetId::from_raw(nz(7));
    let set: HashSet<WidgetId> = std::iter::repeat_n(id, M).collect();
    assert_eq!(set.len(), 1, "{M} copies of one id must dedupe to len 1");
}

/// `WidgetId` works as a `HashMap` key exactly like `arena.rs:137`:
/// insert under an id, then `get` the same id returns the value; a distinct
/// id misses.
#[test]
fn widget_id_is_hashmap_key() {
    let mut map: HashMap<WidgetId, &'static str> = HashMap::new();
    let key = WidgetId::from_raw(nz(42));
    map.insert(key, "slot");
    // Re-mint an equal key from the same raw — must hit the same slot.
    let same = WidgetId::from_raw(nz(42));
    assert_eq!(
        map.get(&same),
        Some(&"slot"),
        "equal key must retrieve the value"
    );
    let other = WidgetId::from_raw(nz(43));
    assert_eq!(map.get(&other), None, "distinct key must miss");
}

/// Equal ids hash identically (the Hash<->Eq law: a == b => hash(a) == hash(b)),
/// measured directly through a `Hasher`.
#[test]
fn equal_ids_hash_equal() {
    let a = WidgetId::from_raw(nz(123));
    let b = WidgetId::from_raw(nz(123));
    assert_eq!(a, b);
    assert_eq!(
        hash_of(&a),
        hash_of(&b),
        "equal ids must produce identical hashes"
    );
}

proptest! {
    /// `Eq` mirrors the underlying `NonZeroU64` `Eq` EXACTLY:
    /// `from_raw(x) == from_raw(y)` iff `x == y`.
    #[test]
    fn eq_mirrors_nonzero_eq(
        x in any::<u64>().prop_filter("nz", |&n| n != 0),
        y in any::<u64>().prop_filter("nz", |&n| n != 0),
    ) {
        let a = WidgetId::from_raw(nz(x));
        let b = WidgetId::from_raw(nz(y));
        prop_assert_eq!(a == b, x == y);
        // And the Hash<->Eq law: whenever they're equal, hashes must match.
        if a == b {
            prop_assert_eq!(hash_of(&a), hash_of(&b));
        }
    }
}
