//! P4.5-fix1 — GradientCache behavioral hit/miss test closing §10.14
//! F-4 follow-on.
//!
//! # What this pins (post-P4.5-fix1)
//!
//! The existing `gradient_cache_epsilon_match.rs` pins only the
//! `GradientKey` quantization function (a pure function of
//! `LinearGradient` → key bytes). None of its 4 tests calls
//! `GradientCache::get_or_build`. Mutation C (`get_or_build` short-
//! circuits without consulting the entry map or incrementing counters)
//! goes undetected.
//!
//! This test pins the cache BEHAVIOR — `get_or_build` invokes the
//! builder on miss + skips the builder on hit + increments
//! `hit_count` / `miss_count` correctly + evicts when capacity is
//! reached (the simple wholesale-eviction shape per
//! `crates/openapp-paint/src/gradient_cache.rs:227-231`).
//!
//! # Mutation matrix (BINDING)
//!
//! Each test must FAIL under at least one production-code mutation:
//!
//! | Test | Mutation that turns it RED |
//! |---|---|
//! | `first_get_or_build_increments_miss_count_and_invokes_builder` | replace `self.misses = self.misses.saturating_add(1)` with no-op |
//! | `second_get_or_build_same_key_increments_hit_count_and_skips_builder` | remove `if self.shaders.contains_key(&key)` early-return (forces re-build) |
//! | `different_keys_each_increment_miss_count` | tampered `GradientKey::from_linear` returning constant key |
//! | `capacity_overflow_evicts_lru_entries` | remove the `self.shaders.clear()` eviction branch |
//!
//! # Citations
//!
//! - `docs/build/phase4/p4-5-fix1-avatar-image-cache-gradient-fabrications.md`
//!   § Sub-deliverable E (closes §10.14 F-4).
//! - `crates/openapp-paint/src/gradient_cache.rs:215-238` —
//!   `GradientCache::get_or_build` body (mutation targets).

use openapp_paint::{Color, GradientCache, GradientKey, LinearGradient};
use skia_safe::{gradient, Color4f, Point as SkPoint, Shader, TileMode};

/// Construct a `LinearGradient` with the given x-extent (start at origin,
/// end at `end_x` along the x-axis). Red→Blue stops; identical color
/// stops so `GradientKey::from_linear` differs only on positional
/// extent (the quantization tested in
/// `gradient_cache_epsilon_match.rs`).
fn linear(end_x: f32) -> LinearGradient {
    LinearGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        openapp_geo::space::Point::new(end_x, 0.0),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    )
}

/// Construct a real `skia_safe::Shader` for the test harness. The
/// `GradientCache::get_or_build` body takes a `FnOnce() -> Option<Shader>`
/// (airtight card A-gradient — Skia's degenerate-gradient `None` is
/// forwarded, not `.expect()`-panicked); the test's concern is the cache
/// behavior, NOT the shader content. A minimal valid linear gradient with
/// two opaque stops always yields `Some` from Skia's allocator.
fn build_real_shader() -> Option<Shader> {
    let colors = [
        Color4f::new(1.0, 0.0, 0.0, 1.0),
        Color4f::new(0.0, 0.0, 1.0, 1.0),
    ];
    let grad_colors = gradient::Colors::new(&colors[..], None, TileMode::Clamp, None);
    let grad = gradient::Gradient::new(grad_colors, gradient::Interpolation::default());
    gradient::shaders::linear_gradient(
        (SkPoint::new(0.0, 0.0), SkPoint::new(100.0, 0.0)),
        &grad,
        None,
    )
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-hit-miss-behavioral
#[test]
fn first_get_or_build_increments_miss_count_and_invokes_builder() {
    let mut cache = GradientCache::new(GradientCache::DEFAULT_CAPACITY);
    let key = GradientKey::from_linear(&linear(100.0));
    let mut builder_invocations = 0;
    let _shader = cache.get_or_build_for_test(key.clone(), || {
        builder_invocations += 1;
        build_real_shader()
    });
    assert_eq!(
        builder_invocations, 1,
        "P4.5-fix1 F-4 — first get_or_build with a fresh key must invoke the builder \
         closure exactly once (cache miss). got builder_invocations={}",
        builder_invocations
    );
    assert_eq!(
        cache.miss_count(),
        1,
        "P4.5-fix1 F-4 — first get_or_build must increment miss_count to 1; got {}",
        cache.miss_count()
    );
    assert_eq!(
        cache.hit_count(),
        0,
        "P4.5-fix1 F-4 — first get_or_build must NOT increment hit_count (no prior \
         entry to hit); got {}",
        cache.hit_count()
    );
    assert_eq!(cache.len(), 1, "miss must populate one entry");
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-hit-miss-behavioral
#[test]
fn second_get_or_build_same_key_increments_hit_count_and_skips_builder() {
    let mut cache = GradientCache::new(GradientCache::DEFAULT_CAPACITY);
    let key = GradientKey::from_linear(&linear(100.0));
    // First call — populate the entry.
    let _ = cache.get_or_build_for_test(key.clone(), build_real_shader);

    // Second call — SAME key. Builder closure must NOT run.
    let mut builder_invocations = 0;
    let _ = cache.get_or_build_for_test(key.clone(), || {
        builder_invocations += 1;
        build_real_shader()
    });
    assert_eq!(
        builder_invocations, 0,
        "P4.5-fix1 F-4 — second get_or_build with the same key must SKIP the builder \
         closure (cache hit). got builder_invocations={} (production-code mutation \
         removing the contains_key short-circuit at gradient_cache.rs:219 would flip \
         this to 1)",
        builder_invocations
    );
    assert_eq!(
        cache.hit_count(),
        1,
        "P4.5-fix1 F-4 — second get_or_build with same key must increment hit_count \
         to 1; got {}",
        cache.hit_count()
    );
    assert_eq!(
        cache.miss_count(),
        1,
        "P4.5-fix1 F-4 — miss_count must remain at 1 (one miss + one hit total); got {}",
        cache.miss_count()
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-hit-miss-behavioral
#[test]
fn different_keys_each_increment_miss_count() {
    let mut cache = GradientCache::new(GradientCache::DEFAULT_CAPACITY);
    // 100.0 vs 200.0 differ by ≫0.5px → different keys after quantization.
    let k1 = GradientKey::from_linear(&linear(100.0));
    let k2 = GradientKey::from_linear(&linear(200.0));
    assert_ne!(k1, k2, "test setup: keys must differ");
    let _ = cache.get_or_build_for_test(k1.clone(), build_real_shader);
    let _ = cache.get_or_build_for_test(k2.clone(), build_real_shader);
    assert_eq!(
        cache.miss_count(),
        2,
        "P4.5-fix1 F-4 — two distinct keys must each increment miss_count to 2; got {}",
        cache.miss_count()
    );
    assert_eq!(
        cache.hit_count(),
        0,
        "P4.5-fix1 F-4 — distinct keys cannot hit the cache; got hit_count={}",
        cache.hit_count()
    );
    assert_eq!(cache.len(), 2, "two distinct keys populate two entries");
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-hit-miss-behavioral
#[test]
fn capacity_overflow_evicts_entries_and_refetch_invokes_builder_again() {
    // Capacity 2; insert 3 distinct keys. The current implementation
    // does wholesale eviction at capacity (per gradient_cache.rs:227-231
    // — refined to LRU in v0.2 per the rustdoc deferral); on insert #3
    // the entry map is cleared before insert. After insert #3 only k3
    // is in the cache; k1's re-fetch goes through the builder again
    // (eviction observed → miss + builder invocation).
    let mut cache = GradientCache::new(2);
    let k1 = GradientKey::from_linear(&linear(100.0));
    let k2 = GradientKey::from_linear(&linear(200.0));
    let k3 = GradientKey::from_linear(&linear(300.0));
    let _ = cache.get_or_build_for_test(k1.clone(), build_real_shader);
    let _ = cache.get_or_build_for_test(k2.clone(), build_real_shader);
    let _ = cache.get_or_build_for_test(k3.clone(), build_real_shader);
    assert_eq!(
        cache.miss_count(),
        3,
        "P4.5-fix1 F-4 — three distinct keys at capacity=2 must each miss; got {}",
        cache.miss_count()
    );

    // Re-fetch k1 — was evicted by the wholesale-clear on k3's insert.
    // The refetch must invoke the builder closure again AND increment
    // miss_count by 1 (the eviction-observable signal).
    let mut builder_invocations_on_k1_refetch = 0;
    let _ = cache.get_or_build_for_test(k1.clone(), || {
        builder_invocations_on_k1_refetch += 1;
        build_real_shader()
    });
    assert_eq!(
        builder_invocations_on_k1_refetch, 1,
        "P4.5-fix1 F-4 — k1 was evicted by the capacity-2 wholesale clear on k3's \
         insert; refetch must invoke the builder closure again (eviction-observable \
         signal). got {}",
        builder_invocations_on_k1_refetch
    );
    assert_eq!(
        cache.miss_count(),
        4,
        "P4.5-fix1 F-4 — k1's refetch (after eviction) must increment miss_count \
         from 3 to 4; got {}",
        cache.miss_count()
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-wholesale-eviction-policy
//
// Distinguishes the documented WHOLESALE-clear eviction (ARCHITECTURE.md
// §7.3 L2164-2166, gradient_cache.rs:227-231) from an LRU-of-1 pop. The
// prior test (capacity_overflow_evicts_entries_and_refetch_invokes_builder_again)
// cannot tell them apart: with cap=2 and keys [k1,k2,k3], BOTH wholesale-clear
// AND LRU evict the least-recently-used k1, so refetching k1 misses under either
// policy. This test pins the policy-specific signal: on the (capacity+1)th
// insert, wholesale-clear empties the ENTIRE map (len→1, holding only the
// just-inserted key), whereas an LRU-of-1 pop would leave len==2 holding the
// most-recently-used pair. Refetching k2 (which an LRU pop would keep resident)
// must MISS under wholesale-clear.
#[test]
fn capacity_overflow_wholesale_clears_all_prior_entries_not_lru() {
    let mut cache = GradientCache::new(2);
    let k1 = GradientKey::from_linear(&linear(100.0));
    let k2 = GradientKey::from_linear(&linear(200.0));
    let k3 = GradientKey::from_linear(&linear(300.0));

    // Fill to capacity: {k1, k2}.
    let _ = cache.get_or_build_for_test(k1.clone(), build_real_shader);
    let _ = cache.get_or_build_for_test(k2.clone(), build_real_shader);
    assert_eq!(
        cache.len(),
        2,
        "two distinct keys fill the capacity-2 cache"
    );

    // Overflow insert: k3 over a full {k1, k2}. The (capacity+1)th insert
    // triggers the eviction branch. Under WHOLESALE-clear the entire map is
    // emptied before inserting k3, leaving ONLY k3 (len==1). Under an LRU-of-1
    // pop the cache would drop k1 and keep {k2, k3} (len==2).
    let _ = cache.get_or_build_for_test(k3.clone(), build_real_shader);
    assert_eq!(
        cache.len(),
        1,
        "GradientCache evicts WHOLESALE per ARCHITECTURE.md §7.3 L2164-2166 — the \
         (capacity+1)th insert clears ALL prior entries, leaving len==1 (only k3). \
         An LRU-of-1 pop would leave len==2 ({{k2, k3}}); observed len={}",
        cache.len()
    );

    // k2's refetch: under wholesale-clear k2 was wiped by k3's insert, so this
    // must MISS and re-invoke the builder. Under an LRU pop k2 would still be
    // resident and this would HIT (builder skipped).
    let hits_before = cache.hit_count();
    let misses_before = cache.miss_count();
    let mut builder_invocations_on_k2_refetch = 0;
    let _ = cache.get_or_build_for_test(k2.clone(), || {
        builder_invocations_on_k2_refetch += 1;
        build_real_shader()
    });
    assert_eq!(
        builder_invocations_on_k2_refetch, 1,
        "GradientCache wholesale-clear: k2 was evicted by k3's overflow insert, so \
         its refetch must re-invoke the builder (an LRU pop would have kept k2 \
         resident → builder skipped). got {}",
        builder_invocations_on_k2_refetch
    );
    assert_eq!(
        cache.miss_count(),
        misses_before + 1,
        "k2's post-wholesale-clear refetch must increment miss_count"
    );
    assert_eq!(
        cache.hit_count(),
        hits_before,
        "k2's refetch is a MISS under wholesale-clear, so hit_count must NOT advance"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-within-frame-thrash-degeneracy
//
// Witnesses the near-zero-hit-rate degeneracy that wholesale-clear produces when
// a single frame paints MORE distinct gradients than the cache capacity. Per
// ARCHITECTURE.md §7.3 L2164-2166, painting >capacity distinct gradients in one
// frame degenerates to near-zero hit rate because the (capacity+1)th distinct
// gradient clears ALL prior entries. With cap=2 and a 4-distinct-gradient frame,
// the early keys (k1, k2) are wiped by the overflow and their refetch cannot
// hit. Under an LRU policy k2 could survive and refetching it would hit, so the
// "refetch k1 and k2 both miss, hit_count stays 0" assertions go RED under an
// LRU swap.
#[test]
fn within_frame_thrash_above_capacity_degenerates_to_zero_hit_rate() {
    let mut cache = GradientCache::new(2);
    let k1 = GradientKey::from_linear(&linear(100.0));
    let k2 = GradientKey::from_linear(&linear(200.0));
    let k3 = GradientKey::from_linear(&linear(300.0));
    let k4 = GradientKey::from_linear(&linear(400.0));

    // One frame: 4 distinct gradients at capacity=2. Sequence of inserts:
    //   k1 → {k1}; k2 → {k1,k2}; k3 → wholesale-clear → {k3}; k4 → {k3,k4}.
    // Every one is a miss (no key is ever re-seen within the frame).
    for k in [k1.clone(), k2.clone(), k3.clone(), k4.clone()] {
        let _ = cache.get_or_build_for_test(k, build_real_shader);
    }
    assert_eq!(
        cache.miss_count(),
        4,
        "4 distinct gradients in one frame all miss; got {}",
        cache.miss_count()
    );
    assert_eq!(
        cache.hit_count(),
        0,
        "no key is re-seen within the frame, so no hits; got {}",
        cache.hit_count()
    );

    // Refetch the EARLY keys k1 and k2: under wholesale-clear both were wiped by
    // k3's overflow insert and never re-added, so both MUST miss. Under an LRU
    // policy at least k2 could have survived (it was more recently used than k1),
    // making its refetch a hit — which would fail the hit_count==0 assertion.
    let _ = cache.get_or_build_for_test(k1.clone(), build_real_shader);
    let _ = cache.get_or_build_for_test(k2.clone(), build_real_shader);
    assert_eq!(
        cache.hit_count(),
        0,
        "GradientCache wholesale-clear degeneracy (ARCHITECTURE.md §7.3 L2164-2166): \
         painting >capacity distinct gradients per frame clears all prior entries, so \
         refetching the early keys k1/k2 cannot hit — hit_count must stay 0. An LRU \
         policy would have kept k2 resident → a hit here. got hit_count={}",
        cache.hit_count()
    );
    assert_eq!(
        cache.miss_count(),
        6,
        "k1 and k2 refetches both miss (wholesale-cleared), advancing miss_count \
         from 4 to 6; got {}",
        cache.miss_count()
    );
}
