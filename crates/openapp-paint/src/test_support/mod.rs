//! Test-support utilities.
//!
//! Under the __test-support exemption from the public API discipline,
//! items inside this
//! module MAY leak `skia_safe::*` types in their public signatures. They
//! are NOT part of the stable user-facing surface; they are an
//! internal affordance for downstream test crates.
//!
//! The `golden` sub-module is a reusable golden-image test
//! harness that captures a Skia raster surface as PNG bytes and diffs
//! the result against a committed `tests/goldens/{name}.png` baseline.
//! See [`golden::assert_golden`] / [`golden::assert_golden_with`].
//!
//! ## Regenerating goldens
//!
//! The harness recognises the `UPDATE_GOLDENS` environment variable. When
//! set to a truthy value (`1`, `true`, `yes`), running the test rewrites
//! the committed PNG instead of asserting against it. CI never sets
//! `UPDATE_GOLDENS`; the verifier audits `.github/workflows/` for
//! occurrences and rejects any that set the variable.
//!
//! ```text
//! # When intentional visual changes land in the renderer:
//! UPDATE_GOLDENS=1 cargo test -p openapp-paint --features skia
//! # Review the diff in git, commit alongside the source change.
//! ```

pub mod counting;
pub mod native_fills;
pub use native_fills::{NativeFillProbe, NativeRectFill};
#[cfg(feature = "skia")]
pub mod golden;
pub mod mock;
pub mod pixels;
pub mod region_diff;

// P4.29 — WCAG 2.1 contrast + text-visibility helpers for D9 BINDING
// witnesses. User-found 2026-05-20 (confirmed 2026-05-24): the
// SHA-difference D9 witness is necessary-but-insufficient — it passes
// even when both themes render unreadable text. The two helpers below
// give D9 ship-gates a positive contrast + presence assertion shape
// instead of mere SHA inequality. Both gated by the same
// `__test-support` feature that scopes the rest of this module; both
// consume the `png` crate already pulled by `golden`.
pub mod contrast;

pub mod text_visibility;

// Encoded-asset fixture builders (`sample_png_bytes` / `host_font_bytes`)
// for the P3.10 asset hot-reload seam tests + the `Font`/`Image` decode
// unit tests. The font helper needs Skia's `FontMgr`; the Q18 exemption
// confines that to `test_support`.
pub mod fixtures;

pub use counting::CountingPainter;
pub use mock::{paint_solid_color, MockPainter, PaintCall};

/// Build a [`crate::SkiaPainter`] that paints into a caller-supplied
/// Skia raster `Surface`, bypassing softbuffer entirely.
///
/// Pairs with [`drain_test_painter`]: drive [`crate::Painter`] trait
/// methods, then reclaim the underlying `skia_safe::Surface` for
/// readback (e.g. via [`golden::assert_golden`]).
///
/// Foreign-type discipline: `skia_safe::Surface` in the signature is
/// the Q18 __test-support exemption. The whole `test_support` module is
/// gated `#[cfg(any(feature = "__test-support", all(test, feature =
/// "skia")))]` so this leak is invisible to stable callers.
#[doc(hidden)]
#[cfg(feature = "skia")]
pub fn build_test_painter(surface: skia_safe::Surface) -> crate::SkiaPainter<'static> {
    crate::SkiaPainter::for_test(surface)
}

/// Build a [`crate::SkiaPainter`] with an explicit
/// [`crate::PaintCacheConfig`]. Mirrors [`build_test_painter`]
/// in every other respect; consumed by the paint-cache
/// ship-gate tests that need a non-default LRU capacity (e.g.
/// [`crate::PaintCacheConfig::with_capacity(8)`] for the LRU
/// eviction test).
///
/// Foreign-type discipline: `skia_safe::Surface` is the Q18
/// __test-support exemption (see [`build_test_painter`]).
#[doc(hidden)]
#[cfg(feature = "skia")]
pub fn build_test_painter_with_cache_config(
    surface: skia_safe::Surface,
    cache_config: crate::PaintCacheConfig,
) -> crate::SkiaPainter<'static> {
    crate::SkiaPainter::for_test_with_cache_config(surface, cache_config)
}

/// Drain a test-mode [`crate::SkiaPainter`] (built via
/// [`build_test_painter`]) back to its underlying `skia_safe::Surface`.
/// Returns `None` if the painter was not built in test mode.
#[doc(hidden)]
#[cfg(feature = "skia")]
pub fn drain_test_painter(painter: crate::SkiaPainter<'static>) -> Option<skia_safe::Surface> {
    painter.into_test_surface()
}

// =========================================================================
// P4.5 diagnostic-foundation: AP#10 closure structural witness accessors.
// =========================================================================
//
// The AP#10 closure structural witness diagnostic
// (`crates/openapp-paint/tests/seam_3/seam_p4_5_ap10_closure_structural.rs`)
// asserts both that (a) `ImageCache` + `GradientCache` exist as public
// types in this crate AND (b) production-caller hooks for the cache
// reachability seam exist. The accessors below pin the (b) clause —
// they are `pub(crate)` … actually `pub` here because the diagnostic
// runs as an integration test (the `tests/*.rs` files see only the
// crate's public surface).
//
// **P4.25 — V-23 ship-gate behavioral upgrade (#AP15-P45-1).** Per
// `docs/build/phase4/p4-25-v23-ship-gate-behavioral-upgrade.md` § 3
// these helpers used to return hardcoded `true` after a type-only
// `ImageCache::new(...)` witness — fraud-equivalent per p4-20-INDEX §2
// row 5. The redesign below takes `&SkiaPainter<'_>` and consults the
// real `ImageCache` / `GradientCache` hit+miss counters: the helper
// returns `false` on a fresh painter that has never executed a draw,
// and flips to `true` after the first cached-image draw / gradient-fill.
// This makes the helpers falsifiable: a painter built with no draws
// proves the runtime-witness arm of the AP#10 closure.

/// Structural witness — return `true` iff
/// `painter`'s [`crate::ImageCache`] has recorded at least one hit or
/// miss (i.e. the production `Painter::draw_image_cached` arm has run
/// on this painter at least once).
///
/// # Falsifiable by design
///
/// The helper does not return a hardcoded `true`
/// after a type-only `ImageCache::new(_)` witness. It
/// consults the painter's live cache counters via
/// [`crate::SkiaPainter::image_cache`]:
///
/// - **No draws yet** — the cache has zero hits + zero misses; helper
///   returns `false`. This proves the helper is FALSIFIABLE — a
///   painter that has not run `draw_image_cached` cannot pass the
///   witness, which is the load-bearing runtime contract.
/// - **After at least one `draw_image_cached(...)` call** — the cache
///   has recorded a hit OR a miss; helper returns `true`. The first
///   draw is always a miss (cold cache); subsequent draws of the same
///   source are hits.
///
/// Reverting any of the three production wirings cited below flips the
/// witness back to either a failing compile (signature) or `false`
/// (no draws recorded).
///
/// 1. `crate::Painter::draw_image_cached` exists as a trait method in
///    `crates/openapp-paint/src/painter.rs`.
/// 2. `crate::SkiaPainter`'s `impl Painter` overrides
///    `draw_image_cached` to consult [`crate::ImageCache`] via
///    `image_cache.get_or_decode`.
/// 3. The [`crate::SkiaPainter::image_cache`] readback accessor
///    surfaces the cache counters for this helper + the resource-
///   budget checks.
#[doc(hidden)]
#[cfg(feature = "skia")]
pub fn painter_has_draw_image_cached(painter: &crate::SkiaPainter<'_>) -> bool {
    let cache = painter.image_cache();
    cache.hit_count() + cache.miss_count() > 0
}

/// Structural witness — return `true` iff
/// `painter`'s [`crate::GradientCache`] has recorded at least one hit
/// or miss (i.e. the production `SkiaPainter::fill_*` arms have built
/// a gradient paint on this painter at least once).
///
/// # Falsifiable by design
///
/// The helper does not return a hardcoded `true`
/// after a type-only `GradientCache::new(_)` witness. It
/// consults the painter's live cache counters via
/// [`crate::SkiaPainter::gradient_cache`].
///
/// - **No gradient draws yet** — zero hits + zero misses → `false`.
/// - **After at least one gradient `fill_*` call** — `true`.
///
/// 1. `crate::GradientCache::new` + `crate::GradientKey::from_linear`
///    + `crate::GradientKey::from_radial` exist as public types.
/// 2. `SkiaPainter::fill_rect` / `fill_rrect` / `fill_path` /
///    `fill_circle` all route gradient paints through
///    `paint_convert::build_fill_paint_with_cache(paint,
///    &mut self.gradient_cache)`.
/// 3. The [`crate::SkiaPainter::gradient_cache`] readback accessor
///    surfaces the cache counters for this helper + the resource-
///   budget checks.
#[doc(hidden)]
#[cfg(feature = "skia")]
pub fn painter_has_gradient_cache_path(painter: &crate::SkiaPainter<'_>) -> bool {
    let cache = painter.gradient_cache();
    cache.hit_count() + cache.miss_count() > 0
}

#[cfg(feature = "skia")]
pub mod scene;

/// Owned observation of actual native state; no frame-access capability.
#[derive(Clone, Copy, Debug)]
pub struct NativeGeometry {
    /// Actual device matrix, including fractional placement and perspective.
    pub matrix: [f32; 9],
    /// Actual device clip envelope, or none when empty.
    pub clip: Option<[i32; 4]>,
    /// Actual backend save depth.
    pub save_count: usize,
}
/// Native fixture access on an explicitly owned test backend ONLY. The live
/// Painter trait has no raw entry. Restores depth before reporting imbalance,
/// including unwind; the callback/reference cannot escape in the return value.
#[cfg(feature = "skia")]
pub fn with_test_canvas<R>(
    painter: &mut crate::SkiaPainter<'_>,
    draw: impl FnOnce(&skia_safe::Canvas) -> R,
) -> R {
    use crate::skia::painter::SkiaTarget as _;
    let canvas = painter
        .canvas()
        .expect("native fixture requires a real test backend");
    struct Restore<'a> {
        canvas: &'a skia_safe::Canvas,
        count: usize,
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            let actual = self.canvas.save_count();
            self.canvas.restore_to_count(self.count);
            if !std::thread::panicking() {
                debug_assert_eq!(
                    actual, self.count,
                    "native fixture: unbalanced save/restore"
                );
            }
        }
    }
    let restore = Restore {
        canvas,
        count: canvas.save_count(),
    };
    draw(restore.canvas)
}
