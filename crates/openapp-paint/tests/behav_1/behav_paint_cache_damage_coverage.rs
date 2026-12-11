//! **cache-damage coverage** (openapp-paint airtight, Wave 3) — closes the
//! hunt's remaining gaps in `cache.rs` (`PaintCacheKey` / `PaintCache`) and
//! `damage.rs` (`DamageSet`) with behavioral, band-aid-immune assertions on
//! real observables (computed key equality / hash, cache hit-miss counters +
//! eviction order, and `DamageSet` panic-freedom + threshold/bounding-rect
//! observables). NO source-string greps; every test makes a meaningful
//! assertion.
//!
//! The pre-existing `inv_p413_text_paint_cache_no_collision.rs` proptest already
//! covers the non-collision law over `{text, family, size, color, max_width,
//! weight, style, align}`. This file deliberately does NOT duplicate it; it adds
//! the GENUINELY-missed coverage:
//!
//!   (A) `PaintCacheKey::new` TOTALITY — never panics for ANY `f32` (NaN, ±Inf,
//!       ±0, subnormal, `f32::MAX`); a FINITE `max_width` never collides with
//!       the `f32::INFINITY` sentinel slot; a huge finite `font_size` saturates
//!       into a defined (finite-comparable) key. Proptest over all-`f32`, since
//!       `PaintCacheKey::new` is pure.
//!   (B) NON-COLLISION extended to the **p64-14** layout fields
//!       (`max_lines`, `ellipsis`, `line_height`) via `with_paragraph_options` —
//!       the one axis the `inv_p413` suite does not reach.
//!   (C) `PaintCache` `get()` promoting the touched entry to MRU so it SURVIVES
//!       a subsequent capacity eviction that would otherwise drop it — observed
//!       through the only public caller, `SkiaPainter::draw_paragraph_cached`,
//!       via the `cache_hits`/`cache_misses` counters (with a no-promotion
//!       control proving the eviction-order swing is caused by the promotion).
//!       (The `PaintCache::insert` overwrite-same-key sub-path is unreachable
//!       from public scope — a hit short-circuits before any re-insert — so the
//!       in-crate unit tests own it; it is intentionally not asserted here.)
//!   (D) `DamageSet::add` boundary: a NaN-DIMENSION rect (NaN survives the
//!       `<= 0.0` empty drop) does NOT panic; an Inf-COORDINATE rect drives
//!       `total_area = Inf` → safe full-repaint collapse.
//!
//! All assertions go through the PUBLIC surface (`PaintCacheKey`'s derived
//! `PartialEq`/`Eq`/`Hash`, the `SkiaPainter`-backed cache via `test_support`,
//! and `DamageSet`'s public observables) — the crate-private `inner` tuple is
//! never read directly.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --features __test-support \
//!     --test behav_paint_cache_damage_coverage
//! ```

#![forbid(unsafe_code)]

use std::hash::{Hash, Hasher};

use openapp_geo::Rect;
use openapp_paint::{DamageSet, PaintCacheKey};
use proptest::prelude::*;

/// Hash a key to a `u64` through the DERIVED `Hash` over the inner tuple — the
/// same hash the per-window LRU keys on. Used for the equality anchor (equal
/// keys MUST hash-equal) and the distinctness signal (distinct keys SHOULD, by
/// the pigeonhole principle, almost always hash-differ; we only assert this for
/// the deterministic single-field-flip witnesses where a collision would be a
/// genuine encoding bug).
fn hash_of(k: &PaintCacheKey) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    k.hash(&mut h);
    h.finish()
}

/// Canonical base-key builder — the common 5-tuple every witness perturbs from.
fn base_key() -> PaintCacheKey {
    PaintCacheKey::new(
        "Save All".to_string(),
        "Helvetica".to_string(),
        14.0,
        0xFF00_00FF,
        320.0,
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// (A) PaintCacheKey::new TOTALITY — pure, so a proptest over ALL f32.
// ─────────────────────────────────────────────────────────────────────────────

proptest! {
    /// `PaintCacheKey::new` must TOTALIZE every `f32` `font_size` / `max_width`
    /// (NaN, ±Inf, ±0, subnormal, huge magnitude) with NO panic. The pure
    /// centipx encoding (`(v.max(0.0) * 100.0).round() as u32`) plus the
    /// `is_infinite()` sentinel branch must absorb every category.
    ///
    /// Band-aid-immune observable: a key built TWICE from the identical (incl.
    /// pathological) inputs compares `==` and hash-equal — proof the encoding is
    /// deterministic, not a NaN-poisoned nonce that would make a paragraph miss
    /// its own cache slot every frame.
    #[test]
    fn cache_key_new_is_total_over_any_f32(
        font_size in proptest::num::f32::ANY,
        max_width in proptest::num::f32::ANY,
        color in any::<u32>(),
    ) {
        // The construction itself must not panic across all f32 categories.
        let a = PaintCacheKey::new(
            "T".to_string(),
            "Fam".to_string(),
            font_size,
            color,
            max_width,
        );
        let b = PaintCacheKey::new(
            "T".to_string(),
            "Fam".to_string(),
            font_size,
            color,
            max_width,
        );
        // Determinism: identical (even pathological) inputs land in the SAME
        // slot. A NaN that hashed inconsistently would break this.
        prop_assert_eq!(&a, &b,
            "PaintCacheKey::new must be deterministic for font_size={}, \
             max_width={}", font_size, max_width);
        prop_assert_eq!(hash_of(&a), hash_of(&b),
            "equal keys must hash-equal (font_size={}, max_width={})",
            font_size, max_width);
    }

    /// A FINITE `max_width` must NEVER collide with the `f32::INFINITY`
    /// single-line sentinel slot. Encoding: finite → `min(u32::MAX - 1)`,
    /// infinity → `u32::MAX`; the two regions are disjoint by construction.
    /// Observable through the public `PartialEq`: the finite-width key and the
    /// infinity-width key (identical in every other input) must compare `!=`,
    /// for EVERY finite `f32` width incl. `f32::MAX` and huge subnormals.
    #[test]
    fn finite_max_width_never_aliases_infinity_sentinel(width in proptest::num::f32::ANY) {
        prop_assume!(width.is_finite());
        let finite = PaintCacheKey::new(
            "x".to_string(), "F".to_string(), 12.0, 0xFFFFFFFF, width,
        );
        let infinite = PaintCacheKey::new(
            "x".to_string(), "F".to_string(), 12.0, 0xFFFFFFFF, f32::INFINITY,
        );
        prop_assert_ne!(finite, infinite,
            "finite max_width={} must NOT alias the f32::INFINITY (u32::MAX) \
             sentinel slot", width);
    }
}

/// `f32::MAX` (and other huge finite `max_width` values) must SATURATE into a
/// defined finite-region slot — clamped to `u32::MAX - 1`, distinct from the
/// `u32::MAX` infinity sentinel — and equal to another `f32::MAX` key (the
/// saturation is deterministic, not a wrapping/overflow artifact).
#[test]
fn huge_finite_max_width_saturates_below_infinity_sentinel() {
    let huge_a = PaintCacheKey::new("s".to_string(), "F".to_string(), 10.0, 0, f32::MAX);
    let huge_b = PaintCacheKey::new("s".to_string(), "F".to_string(), 10.0, 0, f32::MAX);
    let infinity = PaintCacheKey::new("s".to_string(), "F".to_string(), 10.0, 0, f32::INFINITY);
    // Two f32::MAX keys saturate to the SAME (defined) slot.
    assert_eq!(
        huge_a, huge_b,
        "f32::MAX max_width must saturate deterministically to a single slot"
    );
    assert_eq!(hash_of(&huge_a), hash_of(&huge_b));
    // ...and that saturated slot is NOT the infinity sentinel slot.
    assert_ne!(
        huge_a, infinity,
        "saturated f32::MAX finite width (u32::MAX-1) must stay disjoint from \
         the f32::INFINITY sentinel (u32::MAX)"
    );
}

/// A huge finite `font_size` must SATURATE into a defined u32 slot (the
/// `(v * 100).round() as u32` cast saturates at `u32::MAX` on overflow in Rust
/// — a defined value, not UB) and remain deterministic. Two `f32::MAX`
/// font-size keys are equal; a normal-size key is distinct.
#[test]
fn huge_finite_font_size_encodes_to_a_defined_slot() {
    let big_a = PaintCacheKey::new("f".to_string(), "F".to_string(), f32::MAX, 0, 100.0);
    let big_b = PaintCacheKey::new("f".to_string(), "F".to_string(), f32::MAX, 0, 100.0);
    let small = PaintCacheKey::new("f".to_string(), "F".to_string(), 14.0, 0, 100.0);
    assert_eq!(
        big_a, big_b,
        "f32::MAX font_size must encode to a single defined slot (saturating cast)"
    );
    assert_ne!(
        big_a, small,
        "a saturated huge font_size must not collide with a normal 14px size"
    );
}

/// NaN / negative / ±0 `font_size` and `max_width` all sanitize to the `0`
/// centipx bucket (`v.max(0.0)` returns the non-NaN / clamped operand). Observe
/// it behaviorally: NaN-size, negative-size, and exactly-0-size keys (identical
/// otherwise) all compare `==` because they all encode to the same `0` bucket.
#[test]
fn nan_negative_and_zero_dimensions_collapse_to_zero_bucket() {
    let mk = |size: f32, width: f32| {
        PaintCacheKey::new("z".to_string(), "F".to_string(), size, 0, width)
    };
    let nan = mk(f32::NAN, f32::NAN);
    let neg = mk(-50.0, -50.0);
    let zero = mk(0.0, 0.0);
    let neg_zero = mk(-0.0, -0.0);
    assert_eq!(nan, zero, "NaN size/width must sanitize to the 0 bucket");
    assert_eq!(neg, zero, "negative size/width must clamp to the 0 bucket");
    assert_eq!(
        neg_zero, zero,
        "negative zero must encode identically to positive zero"
    );
    // But NaN max_width is NOT the infinity sentinel (NaN is not infinite).
    let inf_width = mk(14.0, f32::INFINITY);
    let nan_width = mk(14.0, f32::NAN);
    assert_ne!(
        nan_width, inf_width,
        "NaN max_width (→ 0 bucket) must NOT alias the infinity sentinel"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// (B) NON-COLLISION extended to the p64-14 paragraph-layout fields.
//     (inv_p413 covers text/family/size/color/width/weight/style/align;
//      these three fields are the uncovered axis.)
// ─────────────────────────────────────────────────────────────────────────────

/// `with_paragraph_options` stamps `max_lines` distinctly: an uncapped key
/// (`new(..)` default) and a `max_lines(2)` key — identical in every other
/// input — must NOT ghost-collide; two DIFFERENT caps must also differ.
#[test]
fn max_lines_field_disambiguates_cache_keys() {
    let uncapped = base_key();
    let capped_2 = base_key().with_paragraph_options(Some(2), false, None);
    let capped_3 = base_key().with_paragraph_options(Some(3), false, None);
    assert_ne!(
        uncapped, capped_2,
        "max_lines(2) must not ghost-collide with the uncapped key"
    );
    assert_ne!(
        capped_2, capped_3,
        "distinct max_lines caps (2 vs 3) must produce distinct keys"
    );
    assert_ne!(
        hash_of(&uncapped),
        hash_of(&capped_2),
        "uncapped vs max_lines(2) must hash-differ (no LRU ghost)"
    );
}

/// `ellipsis = true` vs `false` (the truncation-mode flag) must fence apart —
/// an ellipsized last line renders different glyphs than a hard clip.
#[test]
fn ellipsis_flag_disambiguates_cache_keys() {
    let clipped = base_key().with_paragraph_options(Some(2), false, None);
    let ellipsized = base_key().with_paragraph_options(Some(2), true, None);
    assert_ne!(
        clipped, ellipsized,
        "ellipsis=true must not ghost-collide with ellipsis=false at the same cap"
    );
    // The default `new(..)` leaves ellipsis=false; a bare ellipsis stamp must
    // also differ from the default.
    let default_key = base_key();
    let ellipsis_only = base_key().with_paragraph_options(None, true, None);
    assert_ne!(
        default_key, ellipsis_only,
        "stamping ellipsis=true must distinguish from the new(..) default"
    );
}

/// `line_height` multiplier must fence apart: a line-height override paragraph
/// and the default-spacing one — same `(text, width)` — must NOT collide; two
/// DIFFERENT multipliers must also differ. (`line_height_disc` is an OPAQUE
/// discriminant to the painter — the openapp-text encoder folds the full `f32`
/// bits — so any two distinct discriminants, here `200` vs `150`, are distinct
/// buckets.)
#[test]
fn line_height_field_disambiguates_cache_keys() {
    let default_spacing = base_key();
    let lh_a = base_key().with_paragraph_options(None, false, Some(200));
    let lh_b = base_key().with_paragraph_options(None, false, Some(150));
    assert_ne!(
        default_spacing, lh_a,
        "a line-height override must not ghost-collide with default spacing"
    );
    assert_ne!(
        lh_a, lh_b,
        "distinct line-height discriminants (200 vs 150) must differ"
    );
}

/// Anti-vacuity anchor for (B): two keys built with the IDENTICAL
/// `with_paragraph_options` stamp compare `==` and hash-equal. Without this, a
/// degenerate everything-distinct key would pass the three difference laws for
/// free.
#[test]
fn identical_paragraph_options_stamp_yields_equal_keys() {
    let a = base_key().with_paragraph_options(Some(3), true, Some(175));
    let b = base_key().with_paragraph_options(Some(3), true, Some(175));
    assert_eq!(
        a, b,
        "identical paragraph-options stamp must produce equal keys (slot identity)"
    );
    assert_eq!(
        hash_of(&a),
        hash_of(&b),
        "equal paragraph-options keys must hash-equal"
    );
}

proptest! {
    /// Cross-field p64-14 non-collision over random tuples: flipping EXACTLY ONE
    /// of `{max_lines, ellipsis, line_height}` to a provably-different value
    /// must always produce a distinct key. Generalizes the deterministic
    /// witnesses above across the layout-option space.
    #[test]
    fn p64_14_single_field_flip_always_distinct(
        max_lines in prop::option::of(1u32..=20),
        ellipsis in any::<bool>(),
        lh in prop::option::of(50u32..=400),
    ) {
        let base = base_key().with_paragraph_options(max_lines, ellipsis, lh);

        // Flip max_lines to a guaranteed-different value.
        let other_lines = match max_lines {
            None => Some(7),
            Some(n) => if n == 7 { Some(8) } else { Some(7) },
        };
        let flip_lines = base_key().with_paragraph_options(other_lines, ellipsis, lh);
        prop_assert_ne!(base.clone(), flip_lines,
            "flipping max_lines {:?}→{:?} must distinguish the key",
            max_lines, other_lines);

        // Flip ellipsis.
        let flip_ellipsis = base_key().with_paragraph_options(max_lines, !ellipsis, lh);
        prop_assert_ne!(base.clone(), flip_ellipsis,
            "flipping ellipsis {}→{} must distinguish the key", ellipsis, !ellipsis);

        // Flip line_height to a guaranteed-different value.
        let other_lh = match lh {
            None => Some(123),
            Some(v) => if v == 123 { Some(124) } else { Some(123) },
        };
        let flip_lh = base_key().with_paragraph_options(max_lines, ellipsis, other_lh);
        prop_assert_ne!(base, flip_lh,
            "flipping line_height {:?}→{:?} must distinguish the key", lh, other_lh);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// (C) PaintCache get()-promotes-MRU, observed through the REAL public painter
//     path (`SkiaPainter::draw_paragraph_cached` + `cache_hits`/`cache_misses`).
//     `draw_paragraph_cached` is the only production caller: a cache HIT
//     promotes the entry to MRU per `lru::get` semantics, which CHANGES which
//     entry the next capacity eviction drops. (The `PaintCache::insert`
//     overwrite-same-key sub-path is NOT reachable from public scope — a hit
//     short-circuits before any re-insert — so it is intentionally not asserted
//     here; the in-crate unit tests own the `insert` paths.)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(feature = "__test-support")]
mod cache_behavior {
    use std::sync::Arc;

    use openapp_geo::Size;
    use openapp_paint::{
        test_support::build_test_painter_with_cache_config, PaintCacheConfig, PaintCacheKey,
        Painter, Paragraph,
    };
    use skia_safe::{surfaces, ImageInfo};

    /// Distinct-by-`text` paragraph whose `cache_key` differs iff `text`
    /// differs — the same shape the §8.3 ship-gate tests use.
    struct MockParagraph {
        text: String,
    }

    impl openapp_paint::__private::ParagraphSeal for MockParagraph {}
    impl Paragraph for MockParagraph {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: 50.0,
                height: 16.0,
            }
        }
        fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {}
        fn cache_key(&self) -> Option<PaintCacheKey> {
            Some(PaintCacheKey::new(
                self.text.clone(),
                "Helvetica".to_string(),
                14.0,
                0xFF00_00FF,
                f32::INFINITY,
            ))
        }
    }

    fn para(text: &str) -> Arc<dyn Paragraph> {
        Arc::new(MockParagraph {
            text: text.to_string(),
        }) as Arc<dyn Paragraph>
    }

    fn painter_cap(cap: usize) -> openapp_paint::SkiaPainter<'static> {
        let info = ImageInfo::new_n32_premul((64, 64), None);
        let surface = surfaces::raster(&info, None, None).expect("raster surface");
        build_test_painter_with_cache_config(surface, PaintCacheConfig::with_capacity(cap))
    }

    /// get()-promotes-MRU (changes eviction order). Capacity 2 holds k1,k2.
    /// Re-rendering k1 HITS and promotes it to MRU, making k2 the LRU. Inserting
    /// k3 must then evict **k2**, and k1 must SURVIVE. Without promote-on-get,
    /// k1 (older insert) would be the LRU and would be evicted instead — so this
    /// pins the `lru::get`-touch semantics through the real painter path.
    #[test]
    fn get_promotes_to_mru_and_changes_eviction_order() {
        let mut p = painter_cap(2);
        let origin = openapp_geo::space::Point::new(0.0, 0.0);

        // k1, k2 inserted (two misses).
        p.draw_paragraph_cached(para("one"), origin);
        p.draw_paragraph_cached(para("two"), origin);
        assert_eq!(p.cache_misses(), 2, "two cold inserts → two misses");
        assert_eq!(p.cache_hits(), 0);

        // Re-render k1 → HIT, promotes k1 to MRU. k2 is now the LRU.
        p.draw_paragraph_cached(para("one"), origin);
        assert_eq!(p.cache_hits(), 1, "re-render of k1 must hit");

        // Insert k3 → capacity-2 cache evicts the LRU (now k2).
        p.draw_paragraph_cached(para("three"), origin);

        // Sample deltas precisely around each probe re-render.
        let (h0, m0) = (p.cache_hits(), p.cache_misses());
        p.draw_paragraph_cached(para("one"), origin); // expect HIT (survived)
        let (h1, m1) = (p.cache_hits(), p.cache_misses());
        assert_eq!(
            (h1 - h0, m1 - m0),
            (1, 0),
            "k1 was promoted to MRU → must SURVIVE the k3 insert (hit, no miss)"
        );

        p.draw_paragraph_cached(para("two"), origin); // expect MISS (evicted)
        let (h2, m2) = (p.cache_hits(), p.cache_misses());
        assert_eq!(
            (h2 - h1, m2 - m1),
            (0, 1),
            "k2 was the LRU after k1's promotion → must be EVICTED by the k3 insert (miss)"
        );
        // (We do NOT probe k3 here: the k2 re-render above is itself a miss that
        // re-inserts k2 and evicts the then-LRU, so k3's residency is already
        // mutated. k1-survives + k2-evicted are the load-bearing MRU signals.)
    }

    /// Anti-vacuity / control for the promotion test: WITHOUT the intervening
    /// re-render-of-k1 (no promotion), k1 stays the LRU and the k3 insert evicts
    /// **k1** instead of k2. This proves the eviction-order swing in the test
    /// above is caused by the get-promotion, not by insertion order alone.
    #[test]
    fn without_promotion_oldest_entry_is_the_one_evicted() {
        let mut p = painter_cap(2);
        let origin = openapp_geo::space::Point::new(0.0, 0.0);

        p.draw_paragraph_cached(para("one"), origin); // miss
        p.draw_paragraph_cached(para("two"), origin); // miss
                                                      // NO re-render of k1 → k1 stays LRU.
        p.draw_paragraph_cached(para("three"), origin); // miss, evicts k1

        let (h0, m0) = (p.cache_hits(), p.cache_misses());
        p.draw_paragraph_cached(para("one"), origin); // expect MISS (evicted)
        let (h1, m1) = (p.cache_hits(), p.cache_misses());
        assert_eq!(
            (h1 - h0, m1 - m0),
            (0, 1),
            "without promotion, k1 (oldest) is the LRU → must be EVICTED (miss)"
        );

        p.draw_paragraph_cached(para("two"), origin); // expect MISS — k1's re-insert evicted k2
        let (h2, m2) = (p.cache_hits(), p.cache_misses());
        assert_eq!(
            (h2 - h1, m2 - m1),
            (0, 1),
            "k1's re-insert (a miss) evicted the new LRU (k2) → k2 now misses too"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// (D) DamageSet boundary: NaN-dimension survives the `<= 0.0` drop without
//     panicking; Inf-coordinate → total_area Inf → safe full-repaint.
// ─────────────────────────────────────────────────────────────────────────────

/// A NaN-WIDTH rect survives the `width <= 0.0` empty-drop (`NaN <= 0.0` is
/// `false`) and reaches the heuristic. `add()` must NOT panic. This boundary is
/// undefended by design (layout finitizes upstream); the test documents the
/// observed behavior: the NaN rect is retained (no overlap matches a NaN rect),
/// the area sum stays finite (`NaN.max(0.0) == 0.0`) so NO spurious
/// full-repaint fires, and the bounding-rect width becomes NaN (the documented
/// undefended consequence).
#[test]
fn nan_dimension_rect_does_not_panic_add() {
    let mut set = DamageSet::new((1000, 1000));
    // NaN width survives the `<= 0.0` drop.
    set.add(openapp_geo::space::Rect::new(10.0, 10.0, f32::NAN, 50.0));

    // No panic reached here ⇒ add() total-ized over the NaN dimension.
    // The NaN-width rect contributes 0.0 area (NaN.max(0.0) == 0.0), so the
    // 80% threshold cannot trip — the set must NOT spuriously full-repaint.
    assert!(
        !set.is_full_repaint(),
        "a single NaN-width rect (zero finite area) must not trip full-repaint"
    );
    assert_eq!(set.len(), 1, "the NaN-width rect is retained (not dropped)");

    // Documented undefended consequence: the bounding-rect width is NaN
    // (origin.x + NaN). Assert it explicitly so a future finitization of `add`
    // (which would be a behavior change worth catching) flips this.
    let bbox = set
        .bounding_rect()
        .expect("set is non-empty → bounding_rect is Some");
    assert!(
        bbox.size.width.is_nan(),
        "NaN width propagates into the bounding-rect width (undefended boundary); \
         got {}",
        bbox.size.width
    );
}

/// A NaN-HEIGHT rect (height NaN, finite width) likewise survives and does not
/// panic; symmetric to the width case.
#[test]
fn nan_height_rect_does_not_panic_add() {
    let mut set = DamageSet::new((1000, 1000));
    set.add(openapp_geo::space::Rect::new(10.0, 10.0, 50.0, f32::NAN));
    assert!(!set.is_full_repaint());
    assert_eq!(set.len(), 1);
    let bbox = set.bounding_rect().expect("non-empty");
    assert!(
        bbox.size.height.is_nan(),
        "NaN height propagates into the bounding-rect height; got {}",
        bbox.size.height
    );
}

/// An Inf-DIMENSION rect drives `total_area = Inf` (`Inf.max(0.0) * h == Inf`),
/// and `Inf / window_area > 0.8` → the set safely collapses to the single
/// full-window rect. The fall-through is the SAFE outcome (repaint everything),
/// and it must not panic.
#[test]
fn inf_dimension_rect_falls_through_to_full_window_safely() {
    let mut set = DamageSet::new((800, 600));
    // Infinite width → infinite area → ratio Inf > 0.8 → full-repaint.
    set.add(openapp_geo::space::Rect::new(
        0.0,
        0.0,
        f32::INFINITY,
        100.0,
    ));

    assert!(
        set.is_full_repaint(),
        "an infinite-area rect must collapse the set to a full-window repaint"
    );
    assert_eq!(set.len(), 1, "full-repaint state holds exactly one rect");
    assert_eq!(
        set.rects().next(),
        Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
        "the collapsed rect is the finite full-window rect (not the Inf input)"
    );
    // The collapsed full-window rect is finite — the Inf input did NOT leak into
    // the retained geometry.
    let bbox = set.bounding_rect().expect("non-empty");
    assert!(
        bbox.size.width.is_finite() && bbox.size.height.is_finite(),
        "the collapsed full-window rect must be finite; got {}x{}",
        bbox.size.width,
        bbox.size.height
    );
}

/// An Inf-COORDINATE (origin) rect with finite dimensions: the area is finite
/// (`width * height`), so it does NOT trip the threshold by area, but the
/// coordinate arithmetic must still not panic. Documents that an Inf origin is
/// retained and propagates into a non-finite bounding rect (undefended, like
/// the NaN case) — the assertion pins the observed boundary.
#[test]
fn inf_coordinate_rect_does_not_panic_add() {
    let mut set = DamageSet::new((1000, 1000));
    // Finite small area (10×10 = 100 px²) but an infinite origin.x.
    set.add(openapp_geo::space::Rect::new(
        f32::INFINITY,
        0.0,
        10.0,
        10.0,
    ));

    // 100 px² is far below 80% of 1M px² → no full-repaint from area.
    assert!(
        !set.is_full_repaint(),
        "a finite-area rect (even at an Inf origin) must not trip full-repaint by area"
    );
    assert_eq!(set.len(), 1);
    // The Inf origin propagates: origin.x + width = Inf → bounding width Inf.
    let bbox = set.bounding_rect().expect("non-empty");
    assert!(
        bbox.origin.x.is_infinite(),
        "the Inf origin.x is retained in the bounding rect; got {}",
        bbox.origin.x
    );
}

proptest! {
    /// `DamageSet::add` must NEVER panic for ANY sequence of rects drawn from
    /// arbitrary `f32` coordinates AND dimensions (including NaN / ±Inf /
    /// subnormal) — the totality guard for the per-window damage walk. After a
    /// random sequence the set is in a self-consistent state: either
    /// full-repaint (len == 1) or a bounded multi-rect (len <= CAPACITY).
    #[test]
    fn damage_add_is_total_over_arbitrary_rects(
        rects in prop::collection::vec(
            (
                proptest::num::f32::ANY,
                proptest::num::f32::ANY,
                proptest::num::f32::ANY,
                proptest::num::f32::ANY,
            ),
            0..24,
        ),
    ) {
        let mut set = DamageSet::new((1920, 1080));
        for (x, y, w, h) in rects {
            // Must not panic for any f32 quadruple.
            set.add(Rect::new(x, y, w, h));
        }
        // State invariant: either collapsed to one full-window rect, or a
        // bounded disjoint set never exceeding CAPACITY.
        if set.is_full_repaint() {
            prop_assert_eq!(set.len(), 1,
                "full-repaint state must hold exactly one rect");
        } else {
            prop_assert!(set.len() <= openapp_paint::DAMAGE_SET_CAPACITY,
                "non-full-repaint set must stay bounded by CAPACITY; len={}",
                set.len());
        }
    }
}
