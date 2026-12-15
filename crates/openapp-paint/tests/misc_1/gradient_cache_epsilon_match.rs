//! P4.5 § Sub-deliverable G — GradientCache hits within 0.5px
//! positional epsilon; misses outside.
//!
//! Asserts the ARCH §7.3 line 2070 contract: gradient keys quantize
//! positional parameters to 0.5px granularity. Two gradients whose
//! endpoints differ by less than 0.5px AND share identical color
//! stops resolve to the same [`GradientKey`].

use openapp_paint::{Color, GradientCache, GradientKey, LinearGradient, RadialGradient};

fn lin(start_x: f32, start_y: f32, end_x: f32, end_y: f32) -> LinearGradient {
    LinearGradient::new(
        openapp_geo::space::Point::new(start_x, start_y),
        openapp_geo::space::Point::new(end_x, end_y),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    )
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-epsilon
#[test]
fn sub_half_pixel_drift_hits_same_key() {
    // 100.0 -> bucket 200; 100.2 -> bucket 200 (within 0.5px).
    let a = lin(0.0, 0.0, 100.0, 0.0);
    let b = lin(0.0, 0.0, 100.2, 0.0);
    let ka = GradientKey::from_linear(&a);
    let kb = GradientKey::from_linear(&b);
    assert_eq!(ka, kb, "sub-0.5px drift must hit same key");
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-epsilon
#[test]
fn supra_half_pixel_drift_misses() {
    // 100.0 -> bucket 200; 100.6 -> bucket 201 (outside 0.5px).
    let a = lin(0.0, 0.0, 100.0, 0.0);
    let c = lin(0.0, 0.0, 100.6, 0.0);
    let ka = GradientKey::from_linear(&a);
    let kc = GradientKey::from_linear(&c);
    assert_ne!(ka, kc, "0.6px drift must hit different key");
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-collision-soundness
//
// Per-component discrimination sweep. A single hand-picked color pair
// (the prior shape) only proves ONE non-colliding input; it stays GREEN
// even if key entropy is drastically reduced (e.g. alpha dropped from
// the per-stop hash) as long as the chosen pair happens to differ in a
// surviving component. ARCH §7.3 L2164 requires content-derived keys to
// be collision-safe: two gradients differing in ANY single key input
// (stop r/g/b/a, stop position bucket, stop order, or gradient kind)
// must map to DISTINCT keys — otherwise `get_or_build` returns the wrong
// cached Shader and gradient A paints with gradient B's colors (a
// wrong-pixel aliasing bug, not a perf miss).
//
// Each assertion below changes exactly ONE key input from a fixed
// baseline. Dropping that component from `GradientKey::build`
// (gradient_cache.rs:55-80) flips the corresponding `assert_ne!` to
// equal and fails this test.
#[test]
fn different_color_stops_produce_different_keys() {
    // Baseline gradient: opaque red→blue along the x-axis.
    let base = lin(0.0, 0.0, 100.0, 0.0);
    let base_key = GradientKey::from_linear(&base);

    // Helper: build a variant whose stops are the supplied vec, all else
    // identical to `base`, and assert its key differs from baseline.
    let assert_stops_differ = |stops: Vec<(f32, Color)>, component: &str| {
        let mut variant = lin(0.0, 0.0, 100.0, 0.0);
        variant.stops = stops;
        let key = GradientKey::from_linear(&variant);
        assert_ne!(
            base_key, key,
            "{component} must participate in GradientKey (collision-soundness)"
        );
    };

    // (a) stop[0].r differs.
    assert_stops_differ(
        vec![
            (0.0, Color::rgba(254, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
        "stop[0] red channel",
    );
    // (b) stop[0].g differs.
    assert_stops_differ(
        vec![
            (0.0, Color::rgba(255, 1, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
        "stop[0] green channel",
    );
    // (c) stop[0].b differs.
    assert_stops_differ(
        vec![
            (0.0, Color::rgba(255, 0, 1, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
        "stop[0] blue channel",
    );
    // (d) stop[0].a differs (catches dropped-alpha — the canonical
    // entropy-reduction the old single-pair test missed).
    assert_stops_differ(
        vec![
            (0.0, Color::rgba(255, 0, 0, 254)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
        "stop[0] alpha channel",
    );
    // (e) stop[1] color differs.
    assert_stops_differ(
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 1, 255, 255)),
        ],
        "stop[1] color",
    );
    // (f) a stop POSITION differs across the (pos*1000).round() bucket
    // boundary: 0.0 → bucket 0 vs 0.001 → bucket 1.
    assert_stops_differ(
        vec![
            (0.001, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
        "stop position bucket",
    );
    // (g) stop ORDER / position-vs-color binding: swap which color sits
    // at position 0.0 vs 1.0 (start vs end). The position-keyed-to-color
    // binding must change the key.
    assert_stops_differ(
        vec![
            (0.0, Color::rgba(0, 0, 255, 255)),
            (1.0, Color::rgba(255, 0, 0, 255)),
        ],
        "stop order (start/end color binding)",
    );

    // (h) gradient KIND: a Linear and a Radial gradient produce distinct
    // keys (kind_tag 0 vs 1 at gradient_cache.rs:95/105). Distinct
    // gradient families must never alias.
    let radial = RadialGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        100.0,
        base.stops.clone(),
    );
    assert_ne!(
        base_key,
        GradientKey::from_radial(&radial),
        "gradient kind (Linear vs Radial) must produce distinct keys"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-epsilon
//
// Secondary doc-pin only. `DEFAULT_CAPACITY == 64` and the getter
// round-trip witness NO behavior: the eviction policy, thrash dynamics,
// and capacity-bound enforcement could all change while the literal 64
// stays 64. The behavioral capacity-bound witness lives in the
// skia-gated `capacity_bound_enforcement` module below (the `len()`
// getter + `get_or_build` insert path are `#[cfg(feature = "skia")]`).
#[test]
fn gradient_cache_default_capacity_constant_present() {
    let cache = GradientCache::new(GradientCache::DEFAULT_CAPACITY);
    assert_eq!(cache.capacity(), GradientCache::DEFAULT_CAPACITY);
    assert_eq!(GradientCache::DEFAULT_CAPACITY, 64);
    assert!(cache.is_empty());
}

// ───────────────────────────────────────────────────────────────────
// Behavioral capacity-bound witness (skia-gated).
//
// `GradientCache::len()` returns the real entry count only under
// `feature = "skia"` (it is a const-0 stub otherwise), and the only
// insert path `get_or_build` is also skia-gated and needs a real
// `skia_safe::Shader`. So the wholesale-clear-at-capacity contract
// (ARCH §7.3 L2164-2166 — distinct from the LRU ImageCache/PaintCache)
// can only be witnessed with skia. This pins ENFORCEMENT of the bound,
// not just the constant: the cache never exceeds DEFAULT_CAPACITY, and
// on the (cap+1)th distinct insert the entry map is cleared wholesale
// (len → 1), which an LRU-pop (len would stay at cap) or no-eviction
// (len would grow past cap) policy mutation would fail.
// ───────────────────────────────────────────────────────────────────
#[cfg(all(target_os = "macos", feature = "skia"))]
mod capacity_bound_enforcement {
    use super::*;
    use skia_safe::{gradient, Color4f, Point as SkPoint, Shader, TileMode};

    /// A minimal valid linear-gradient `Shader` for the cache fixture.
    /// `get_or_build` takes `FnOnce() -> Option<Shader>` (airtight card
    /// A-gradient — Skia's degenerate-gradient `None` is forwarded, not
    /// `.expect()`-panicked); the cache behavior — not the shader content
    /// — is under test. A valid two-stop gradient always yields `Some`.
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

    // SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-cache-wholesale-eviction
    #[test]
    fn capacity_bound_is_enforced_with_wholesale_clear() {
        let cap = GradientCache::DEFAULT_CAPACITY;
        let mut cache = GradientCache::new(cap);

        // Insert `cap` distinct keys (extents 0,1,2,... px along x). The
        // 0.5px quantization buckets them distinctly (integer extents
        // differ by ≫0.5px). The cache must never exceed `cap`.
        for i in 0..cap {
            let key = GradientKey::from_linear(&lin(0.0, 0.0, i as f32 * 4.0, 0.0));
            let _ = cache.get_or_build_for_test(key.clone(), build_real_shader);
            assert!(
                cache.len() <= cap,
                "gradient cache exceeded its capacity bound: len={} > cap={} after \
                 inserting key #{}",
                cache.len(),
                cap,
                i
            );
        }
        // At exactly `cap` distinct entries the cache is full.
        assert_eq!(
            cache.len(),
            cap,
            "after {cap} distinct inserts the cache must hold exactly {cap} entries"
        );

        // The (cap+1)th distinct insert triggers wholesale eviction:
        // `len >= capacity` clears the entire map, then inserts the new
        // entry — so `len == 1` (NOT `cap`, which an LRU pop would leave,
        // and NOT `cap+1`, which no-eviction would leave). This is the
        // GradientCache-vs-LRU-caches asymmetry per ARCH §7.3
        // L2164-2166.
        let overflow_key = GradientKey::from_linear(&lin(0.0, 0.0, (cap as f32 + 1.0) * 4.0, 0.0));
        let _ = cache.get_or_build_for_test(overflow_key, build_real_shader);
        assert_eq!(
            cache.len(),
            1,
            "the (cap+1)th distinct insert must trigger WHOLESALE eviction \
             (len → 1), not an LRU pop (which would leave len == {cap}). \
             got len={}",
            cache.len()
        );
    }
}
