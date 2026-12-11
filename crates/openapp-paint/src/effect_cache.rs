//! Compile-once cache for runtime-effect SkSL shaders, keyed on the shader
//! source.
//!
//! Sibling of [`crate::GradientCache`] and modeled on it VERBATIM (the
//! shader-cache precedent): compiling an SkSL [`skia_safe::RuntimeEffect`] is
//! the expensive step (parse + typecheck + codegen), and it depends ONLY on the
//! source — the per-call uniforms change every frame but do NOT require
//! recompilation. So the cache stores the compiled `RuntimeEffect` keyed on a
//! hash of the source; the per-call shader (uniforms baked in) is built cheaply
//! by the caller from the cached effect.
//!
//! ## Totality / no-spam error discipline (mirrors [`crate::GradientCache`])
//!
//! - A shader whose SkSL fails to compile is **never cached as success** and is
//!   reported **once per distinct source** via
//!   [`crate::PaintError::ShaderCompilation`] through `log::warn!` — a
//!   degenerate shader painted every frame does not spam the log. The builder
//!   re-runs on the next call (the failure is not negatively cached), matching
//!   [`crate::GradientCache::get_or_build`]'s contract.
//! - A per-call **uniform-block size mismatch** (the caller fed the wrong number
//!   of `f32`s for the shader's declared uniforms) is likewise reported once per
//!   source and degrades to the fallback fill — never a Skia draw-time fault.

#[cfg(feature = "skia")]
use crate::cache::SoftCache;
#[cfg(feature = "skia")]
use std::collections::HashSet;

/// Default soft capacity: 32 entries. Distinct SkSL sources are far rarer than
/// gradients in steady-state UI (a handful of effect shaders at most), so the
/// bound is smaller than [`crate::GradientCache`]'s 64. `pub` so a
/// resource-budget check can cite the constant rather than a magic number.
pub const DEFAULT_CAPACITY: usize = 32;

/// Opaque cache key for [`EffectCache`] — the exact SkSL source.
///
/// Two [`crate::EffectParams`] with byte-identical `sksl` map to the same key
/// (so distinct string literals with the same text still share one compiled
/// effect). Equality compares the full source text; a hash collision cannot
/// alias different shaders. Static paint parameters retain a borrowed string.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EffectKey(std::borrow::Cow<'static, str>);

impl EffectKey {
    /// Retain an [`EffectKey`]'s full SkSL source text for exact equality.
    pub fn from_source(sksl: &str) -> Self {
        Self(std::borrow::Cow::Owned(sksl.to_owned()))
    }
    /// Paint parameters have static source text; avoid allocating a key per rect.
    #[cfg(feature = "skia")]
    pub(crate) fn from_static_source(sksl: &'static str) -> Self {
        Self(std::borrow::Cow::Borrowed(sksl))
    }
}

/// Per-window cache of compiled runtime-effect shaders.
///
/// Owned by [`crate::WindowPainterState`] (per-window scope, moved in/out of the
/// per-frame [`crate::SkiaPainter`] alongside [`crate::GradientCache`]) so an
/// SkSL source compiles **once and is reused across every rect AND every
/// frame**. When the entry count reaches `capacity` the cache is cleared before
/// the next insert (simple wholesale eviction; refined to LRU only if profiling
/// shows churn). `!Send + !Sync` by construction (a `RuntimeEffect` value
/// carries Skia handles).
#[cfg(feature = "skia")]
pub struct EffectCache {
    effects: SoftCache<EffectKey, skia_safe::RuntimeEffect>,
    capacity: usize,
    policy: crate::build_policy::BuildPolicy<EffectKey>,
    /// Warn-dedup set for sources whose per-call uniform block was the wrong
    /// size. Separate from `failed_warned`: a size mismatch is a per-call CALLER
    /// error, not a compile failure — the shader itself is fine and stays
    /// cached, so this set must NOT gate recompilation, only warn spam.
    uniform_warned: HashSet<EffectKey>,
}

/// Stub non-skia body — same surface, no real cache. Mirrors
/// [`crate::GradientCache`]'s non-skia stub so the type name resolves on every
/// build; the production paint path requires `skia`.
#[cfg(not(feature = "skia"))]
pub struct EffectCache {
    capacity: usize,
}

impl EffectCache {
    /// Construct an empty effect cache with the given soft capacity. Use
    /// [`Self::DEFAULT_CAPACITY`].
    pub fn new(capacity: usize) -> Self {
        #[cfg(feature = "skia")]
        {
            Self {
                effects: SoftCache::new(capacity),
                capacity,
                policy: Default::default(),
                uniform_warned: HashSet::new(),
            }
        }
        #[cfg(not(feature = "skia"))]
        {
            Self { capacity }
        }
    }

    /// The compile-time default capacity recommended for production callers.
    pub const DEFAULT_CAPACITY: usize = DEFAULT_CAPACITY;

    /// Cumulative cache-hit counter. Monotonically increases.
    pub fn hit_count(&self) -> u64 {
        #[cfg(feature = "skia")]
        {
            self.policy.hits
        }
        #[cfg(not(feature = "skia"))]
        {
            0
        }
    }

    /// Cumulative cache-miss counter. Monotonically increases.
    pub fn miss_count(&self) -> u64 {
        #[cfg(feature = "skia")]
        {
            self.policy.misses
        }
        #[cfg(not(feature = "skia"))]
        {
            0
        }
    }

    /// Return the current entry count.
    #[cfg(feature = "skia")]
    pub fn len(&self) -> usize {
        self.effects.len()
    }

    /// Non-skia stub — always 0.
    #[cfg(not(feature = "skia"))]
    pub fn len(&self) -> usize {
        0
    }

    /// Return `true` iff the cache currently holds zero entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return the cache's soft capacity (entry-count bound; constant after
    /// construction).
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Look up a compiled effect by key; on miss, invoke `builder` (which
    /// compiles the SkSL) and insert. Returns `None` — WITHOUT caching — when
    /// the builder yields `Err`, reporting the compile error **once per distinct
    /// source** as [`crate::PaintError::ShaderCompilation`].
    ///
    /// `builder` returns the raw `Result<RuntimeEffect, String>` that
    /// `skia_safe::RuntimeEffect::make_for_shader` yields; the `Err(String)` is
    /// the SkSL compiler diagnostic. Mirrors
    /// [`crate::GradientCache::get_or_build`]'s totality contract exactly: a
    /// failed build is never negatively cached (the builder re-runs next call),
    /// and a `Some` compiled effect is cached and returned; a subsequent hit
    /// returns the cached effect and bumps [`Self::hit_count`].
    #[cfg(feature = "skia")]
    // The painter is the only production caller; tests use the
    // __test-support twin below.
    pub(crate) fn get_or_compile<F>(
        &mut self,
        key: EffectKey,
        builder: F,
    ) -> Option<skia_safe::RuntimeEffect>
    where
        F: FnOnce() -> Result<skia_safe::RuntimeEffect, String>,
    {
        self.policy.get_or_build(&mut self.effects, key, self.capacity, builder, |key, diag| {
            let err = crate::PaintError::ShaderCompilation(format!(
                "runtime-effect SkSL failed to compile for {key:?}: {diag}; painting fallback fill"));
            log::warn!("{err}");
        })
    }

    /// Test-support twin of the crate-visible `get_or_compile` (Q18).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    #[cfg(feature = "skia")]
    pub fn get_or_compile_for_test<F>(
        &mut self,
        key: EffectKey,
        compile: F,
    ) -> Option<skia_safe::RuntimeEffect>
    where
        F: FnOnce() -> Result<skia_safe::RuntimeEffect, String>,
    {
        self.get_or_compile(key, compile)
    }

    /// Report a per-call uniform-block **size mismatch** once per distinct
    /// source, via [`crate::PaintError::ShaderCompilation`]. Called by the
    /// backend's effect-paint builder when `uniforms.len() * 4` does not equal
    /// the compiled effect's `uniform_size()`. Deduped independently of
    /// compile failures (the shader is fine — it stays cached — so this must not
    /// gate recompilation).
    #[cfg(feature = "skia")]
    pub(crate) fn warn_uniform_mismatch_once(
        &mut self,
        key: EffectKey,
        expected_bytes: usize,
        got_bytes: usize,
    ) {
        if self.uniform_warned.len() >= self.capacity {
            self.uniform_warned.clear();
        }
        if self.uniform_warned.insert(key.clone()) {
            let err = crate::PaintError::ShaderCompilation(format!(
                "runtime-effect uniform block size mismatch for {key:?}: shader \
                 expects {expected_bytes} bytes ({} f32s) but got {got_bytes} \
                 bytes ({} f32s); painting fallback fill",
                expected_bytes / 4,
                got_bytes / 4
            ));
            log::warn!("{err}");
        }
    }
}

impl std::fmt::Debug for EffectCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EffectCache")
            .field("len", &self.len())
            .field("capacity", &self.capacity)
            .field("hits", &self.hit_count())
            .field("misses", &self.miss_count())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_sources_map_to_identical_keys() {
        // Distinct &str values, same text → same key (source-content keyed).
        let a = "half4 main(float2 c) { return half4(1.0); }".to_string();
        let b = format!("half4 main(float2 c) {{ return half4({}); }}", "1.0");
        assert_eq!(a, b);
        assert_eq!(EffectKey::from_source(&a), EffectKey::from_source(&b));
        // Different text → different key.
        let c = "half4 main(float2 c) { return half4(0.0); }";
        assert_ne!(EffectKey::from_source(&a), EffectKey::from_source(c));
    }

    // Valid SkSL for the skia-gated tests. `main(float2)` is Skia's runtime
    // *shader* entry-point signature; this shader ignores its coord.
    #[cfg(feature = "skia")]
    const VALID_SKSL: &str = "half4 main(float2 coord) { return half4(1.0, 0.0, 0.0, 1.0); }";

    /// **Totality (mirrors `GradientCache::failed_build_warns_once...`).** A
    /// source whose SkSL fails to compile is NEVER negatively cached — the
    /// builder re-runs on every call, `None` is returned each time, the cache
    /// stays empty, and the [`crate::PaintError::ShaderCompilation`] diagnostic
    /// is emitted exactly ONCE per distinct failing source.
    #[cfg(feature = "skia")]
    #[test]
    fn failed_compile_warns_once_without_negatively_caching() {
        let bad = "this is not valid SkSL {{{";
        let key = EffectKey::from_source(bad);
        let mut cache = EffectCache::new(4);

        let mut builder_invocations = 0u32;
        for _ in 0..3 {
            let got = cache.get_or_compile(key.clone(), || {
                builder_invocations += 1;
                skia_safe::RuntimeEffect::make_for_shader(bad, None)
            });
            assert!(got.is_none(), "a failed compile must return None");
        }
        // Builder re-runs every call — the failure is not negatively cached.
        assert_eq!(builder_invocations, 3, "None must not be negatively cached");
        assert_eq!(
            cache.len(),
            0,
            "a failed compile must not populate the cache"
        );
        assert_eq!(cache.miss_count(), 3);
        assert_eq!(cache.hit_count(), 0);
        // The ShaderCompilation diagnostic dedups per source: one entry
        // regardless of how many frames repainted the degenerate effect.
        assert_eq!(
            cache.policy.failed_warned.len(),
            1,
            "warn-dedup set must hold exactly the one failing source"
        );
    }

    /// **Compile-once.** A valid source compiles on first use (miss) and is
    /// reused on the second (hit) — one cached entry, one hit, one miss.
    #[cfg(feature = "skia")]
    #[test]
    fn valid_source_compiles_once_then_hits() {
        let key = EffectKey::from_source(VALID_SKSL);
        let mut cache = EffectCache::new(4);

        let mut compiles = 0u32;
        for _ in 0..2 {
            let got = cache.get_or_compile(key.clone(), || {
                compiles += 1;
                skia_safe::RuntimeEffect::make_for_shader(VALID_SKSL, None)
            });
            assert!(got.is_some(), "a valid source must compile + cache");
        }
        assert_eq!(compiles, 1, "the SkSL must compile ONCE, not per call");
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.miss_count(), 1);
        assert_eq!(cache.hit_count(), 1);
    }

    /// The uniform-mismatch warn is deduped independently of compile failures
    /// (a mismatch is a per-call caller error; the shader stays cached).
    #[cfg(feature = "skia")]
    #[test]
    fn uniform_mismatch_warns_once_independent_of_compile_dedup() {
        let key = EffectKey::from_source(VALID_SKSL);
        let mut cache = EffectCache::new(4);
        for _ in 0..3 {
            cache.warn_uniform_mismatch_once(key.clone(), 8, 4);
        }
        assert_eq!(
            cache.uniform_warned.len(),
            1,
            "uniform-mismatch warn must dedup per source"
        );
        assert!(
            cache.policy.failed_warned.is_empty(),
            "a uniform mismatch is NOT a compile failure — it must not touch \
             the compile-failure dedup set"
        );
    }
}
