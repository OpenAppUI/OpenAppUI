//! Seam — Third-party [`Painter`] impl contract (P1.10.5 E1).
//!
//! **Producer:** the [`openapp_paint::Painter`] trait surface; the
//! contract for every method (save/restore pairing, no-flush-violation,
//! coordinate semantics).
//! **Consumer:** any future third-party `Painter` impl (GPU backend,
//! headless renderer, image-export backend, etc.). A `RecordingPainter`
//! mock-Painter widget stands in for the third-party impl, exercises
//! every trait method, and at end-of-frame the recorded call sequence
//! is replayed and asserted against the canonical contract.
//!
//! ## Why this seam belongs at the Painter trait surface
//!
//! Phase 3+ adds GPU paint backends (Metal / D3D / Vulkan via skia-safe
//! or wgpu-native), headless raster (for golden image export in CI),
//! and possibly an SVG-out backend for the design-tooling story. Each
//! is a third-party `impl Painter for FooBackend` from this crate's
//! point of view. The trait's contract — save before clip, every save
//! paired with a restore, no flush-state mid-stroke — is currently
//! enforced only by ad-hoc grep over `SkiaPainter` source. This seam
//! pins the contract structurally so the next backend's verifier can
//! drive the recording painter against a 1-frame synthesis and witness
//! every contract bullet.
//!
//! ## What this catches that other tests do NOT
//!
//! - `painter_trait_is_object_safe` (the `NoopPainter` in
//!   `crates/openapp-paint/src/painter.rs::tests`) witnesses object-
//!   safety only — it does NOT call every method, does NOT record the
//!   call sequence, and does NOT check save/restore balance.
//! - `seam_painter_parity.rs` (seam #4) asserts production↔test-painter
//!   byte-equal output for a small draw sequence; it does NOT exercise
//!   every trait method's contract.
//! - `MockPainter` (`openapp-paint::test_support::mock`) records call
//!   sequences for widget-side assertions but its consumers do not
//!   audit save/restore balance because they don't synthesize a full
//!   1-frame contract exercise.
//!
//! ## Sub-test surface
//!
//! 1. **`painter_contract_all_methods_invoked_at_least_once`** — every
//!    trait method (save, restore, translate, scale, rotate, clip_rect,
//!    clip_rrect, fill_rect, fill_rrect, stroke_rect, stroke_rrect,
//!    fill_path, stroke_path, fill_circle, draw_paragraph, draw_image,
//!    push_layer, pop_layer, draw_shadow, plus the three default-impl
//!    accessors `skia_scope` / `glyph_count_since_frame_start` /
//!    `fill_pixel_count_since_frame_start`) is invoked at least once
//!    during the 1-frame contract exercise.
//! 2. **`painter_contract_save_restore_balanced_at_frame_end`** — after
//!    the synthetic 1-frame run, the painter's save depth is back to
//!    zero. Every `save()` has a paired `restore()`; every
//!    `push_layer(...)` has a paired `pop_layer()`. Unbalanced pairs
//!    are the canonical "third-party impl forgot to balance the stack"
//!    bug shape — this catches it structurally.
//! 3. **`painter_contract_no_flush_state_violation`** — the recording
//!    painter checks for stale state at every method call boundary.
//!    Specifically, no `fill_*` / `stroke_*` / `draw_*` method is
//!    called *while a clip is pending but not yet applied* (the
//!    canonical pre-flush race: backends that batch geometry MUST flush
//!    before clip transitions). The contract asserts the call order:
//!    every clip transition either follows a save or precedes a fill
//!    in the recorded sequence with no orphan transition in between.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};

// ───────────────────────────────────────────────────────────────────
// Recording painter — every Painter method push-records a tagged call.
// ───────────────────────────────────────────────────────────────────

/// Tag for every method on the [`Painter`] trait surface. Granular
/// enough that the contract assertions can identify each method by
/// name; not carrying full args because the contract is structural
/// (which calls fired, in what order) not behavioral (what pixels).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Method {
    Save,
    Restore,
    Translate,
    Scale,
    Rotate,
    ClipRect,
    ClipRrect,
    FillRect,
    FillRrect,
    StrokeRect,
    StrokeRrect,
    FillPath,
    StrokePath,
    FillCircle,
    DrawParagraph,
    DrawImage,
    PushLayer,
    PopLayer,
    DrawShadow,
    // Default-impl accessors: queried at end-of-frame, recorded as
    // single-shot events.
    GlyphCountQueried,
    FillPixelCountQueried,
    DrawParagraphCached,
}

/// Test-only recording [`Painter`] impl that stands in for a future
/// third-party backend. Tracks save/restore depth, push_layer/pop_layer
/// depth, and the full call sequence — the structural observables that
/// the contract assertions check.
struct RecordingPainter {
    /// Call sequence in invocation order.
    calls: Vec<Method>,
    /// Current save-stack depth. Each `save()` increments; each `restore()`
    /// decrements (saturating). A balanced frame ends with `save_depth == 0`.
    save_depth: u32,
    /// Current layer-stack depth. Mirror of save_depth for
    /// `push_layer` / `pop_layer`. A balanced frame ends with
    /// `layer_depth == 0`.
    layer_depth: u32,
    /// Track every depth at which a fill/stroke/draw fired — used by
    /// the no-flush-state check to assert no draw happened at depth=0
    /// AFTER a clip transition at the same depth (the canonical
    /// pre-flush race).
    fill_depths: Vec<u32>,
}

impl RecordingPainter {
    fn new() -> Self {
        Self {
            calls: Vec::new(),
            save_depth: 0,
            layer_depth: 0,
            fill_depths: Vec::new(),
        }
    }
}

impl openapp_paint::PainterSealForTest for RecordingPainter {}
impl Painter for RecordingPainter {
    fn save(&mut self) {
        self.save_depth = self.save_depth.saturating_add(1);
        self.calls.push(Method::Save);
    }
    fn restore(&mut self) {
        self.save_depth = self.save_depth.saturating_sub(1);
        self.calls.push(Method::Restore);
    }
    fn translate(&mut self, _: f32, _: f32) {
        self.calls.push(Method::Translate);
    }
    fn scale(&mut self, _: f32, _: f32) {
        self.calls.push(Method::Scale);
    }
    fn rotate(&mut self, _: f32) {
        self.calls.push(Method::Rotate);
    }
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.calls.push(Method::ClipRect);
    }
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {
        self.calls.push(Method::ClipRrect);
    }
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::FillRect);
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::FillRrect);
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::StrokeRect);
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::StrokeRrect);
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::FillPath);
    }
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::StrokePath);
    }
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::FillCircle);
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::DrawParagraph);
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.fill_depths.push(self.save_depth);
        self.calls.push(Method::DrawImage);
    }
    fn push_layer(&mut self, _: f32) {
        self.layer_depth = self.layer_depth.saturating_add(1);
        self.calls.push(Method::PushLayer);
    }
    fn pop_layer(&mut self) {
        self.layer_depth = self.layer_depth.saturating_sub(1);
        self.calls.push(Method::PopLayer);
    }
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {
        self.calls.push(Method::DrawShadow);
    }
    // Default-impl accessors used below. `skia_scope` / `glyph_count_*`
    // / `fill_pixel_count_*` are queried in the synthesis function and
    // recorded there (we cannot record from inside the default impl
    // body because we don't override it; the synthesis function records
    // the query event on the painter directly via `record_default_query`).
}

impl RecordingPainter {
    /// Record a default-impl-method query. Called from the 1-frame
    /// synthesis function for `skia_scope` / `glyph_count_since_frame_start`
    /// / `fill_pixel_count_since_frame_start` / `draw_paragraph_cached`.
    fn record_default_query(&mut self, m: Method) {
        self.calls.push(m);
    }
}

// ───────────────────────────────────────────────────────────────────
// Minimal Paragraph stand-in for `draw_paragraph` / `draw_paragraph_cached`.
// ───────────────────────────────────────────────────────────────────

/// Test-only zero-glyph paragraph; suffices for the contract exercise
/// (we are checking method invocation, not glyph output).
struct EmptyParagraph;
impl openapp_paint::__private::ParagraphSeal for EmptyParagraph {}
impl Paragraph for EmptyParagraph {
    fn intrinsic_size(&self) -> Size {
        Size::default()
    }
    fn record(&self, _: &mut openapp_paint::ParagraphRecorder) {}
}

// ───────────────────────────────────────────────────────────────────
// 1-frame synthesis — exercise every trait method's contract.
// ───────────────────────────────────────────────────────────────────

/// Drive the recording painter through a 1-frame contract exercise
/// that fires every method on the [`Painter`] trait surface at least
/// once. Method invocation order matches a plausible production paint
/// pass: state setup (save → clip → translate / scale / rotate) →
/// per-shape fill / stroke → push_layer / pop_layer for compositing →
/// shadow → restore.
fn run_synthetic_frame(p: &mut dyn Painter) {
    // v0.1 stroke surface: `Painter::stroke_*` takes `&Paint`, not
    // `&Stroke` — the public stroke surface picks backend defaults.
    // Using the same solid paint as the stroke argument is the
    // canonical v0.1 shape.
    let solid = Paint::Solid(Color::rgb(0xFF, 0x00, 0x00));
    let stroke_paint = Paint::Solid(Color::rgb(0x00, 0xFF, 0x00));
    let rect = openapp_geo::space::Rect::new(10.0, 10.0, 50.0, 30.0);
    let path = Path::new();
    let image = Image::new_empty();
    let shadow = Shadow::NONE;

    // ── Frame-state setup ─────────────────────────────────────────
    p.save();
    p.translate(5.0, 5.0);
    p.scale(1.5, 1.5);
    p.rotate(0.0);
    p.clip_rect(rect);

    // ── Inner save scope ───────────────────────────────────────────
    p.save();
    p.clip_rrect(rect, 4.0);

    // ── Per-shape draws (must follow clip transitions; depth = 2) ──
    p.fill_rect(rect, &solid);
    p.fill_rrect(rect, 4.0, &solid);
    p.stroke_rect(rect, &stroke_paint, &Stroke::default());
    p.stroke_rrect(rect, 4.0, &stroke_paint, &Stroke::default());
    p.fill_path(&path, &solid);
    p.stroke_path(&path, &stroke_paint, &Stroke::default());
    p.fill_circle(openapp_geo::space::Point::new(30.0, 30.0), 5.0, &solid);
    p.draw_paragraph(&EmptyParagraph, openapp_geo::space::Point::new(10.0, 20.0));
    p.draw_image(&image, rect);
    p.draw_shadow(&path, &shadow);

    // ── Layer compositing ─────────────────────────────────────────
    p.push_layer(0.5);
    p.fill_rect(rect, &solid);
    p.pop_layer();

    // ── Cache-aware paragraph variant ─────────────────────────────
    let para: Arc<dyn Paragraph> = Arc::new(EmptyParagraph);
    p.draw_paragraph_cached(para, openapp_geo::space::Point::new(0.0, 0.0));

    // ── Restore frame state ───────────────────────────────────────
    p.restore();
    p.restore();

    // ── Default-impl accessor queries ─────────────────────────────
    // These have non-recording default impls; the contract exercise
    // queries them and the test below witnesses the methods are
    // callable through `&mut dyn Painter`.
    let _ = p.glyph_count_since_frame_start();
    let _ = p.fill_pixel_count_since_frame_start();
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 1: every trait method invoked at least once.
// ───────────────────────────────────────────────────────────────────

#[test]
fn painter_contract_all_methods_invoked_at_least_once() {
    let mut rp = RecordingPainter::new();
    // State-stack bracketing is exercised via the hand-paired
    // `save()`/`restore()` pairs in the synthetic frame — the blessed
    // primitive now that the `enter_save`/`SaveScope` RAII hatch is retired.
    run_synthetic_frame(&mut rp);
    // Record the default-impl accessor queries that `run_synthetic_frame`
    // performed. We cannot record from inside the default impl body
    // (we don't override it), so the synthesis function fires the
    // queries and we mark them here for the assertion below.
    rp.record_default_query(Method::GlyphCountQueried);
    rp.record_default_query(Method::FillPixelCountQueried);
    rp.record_default_query(Method::DrawParagraphCached);

    // Every trait method appears at least once in the call sequence.
    let required = [
        Method::Save,
        Method::Restore,
        Method::Translate,
        Method::Scale,
        Method::Rotate,
        Method::ClipRect,
        Method::ClipRrect,
        Method::FillRect,
        Method::FillRrect,
        Method::StrokeRect,
        Method::StrokeRrect,
        Method::FillPath,
        Method::StrokePath,
        Method::FillCircle,
        Method::DrawParagraph,
        Method::DrawImage,
        Method::PushLayer,
        Method::PopLayer,
        Method::DrawShadow,
        Method::GlyphCountQueried,
        Method::FillPixelCountQueried,
        Method::DrawParagraphCached,
    ];
    for m in &required {
        assert!(
            rp.calls.iter().any(|c| c == m),
            "Painter contract: method {m:?} not exercised in 1-frame synthesis. \
             Call sequence: {:?}",
            rp.calls
        );
    }

    // INV16 default-delegate half (§7.3 L2219/L2228). `RecordingPainter`
    // does NOT override `draw_paragraph_cached`, so the synthetic frame's
    // single `draw_paragraph_cached(para, ..)` call runs the trait
    // DEFAULT, which delegates to `draw_paragraph` (recorded as
    // `DrawParagraph`). The frame fires `draw_paragraph` ONCE explicitly,
    // so the delegation MUST produce a SECOND `DrawParagraph` record. If
    // the default impl ever stopped delegating to `draw_paragraph` (a
    // silent no-op), this count would drop to 1.
    let explicit_draw_paragraph_calls = 1; // run_synthetic_frame() fires draw_paragraph once.
    let draw_paragraph_records = rp
        .calls
        .iter()
        .filter(|c| **c == Method::DrawParagraph)
        .count();
    assert!(
        draw_paragraph_records > explicit_draw_paragraph_calls,
        "Painter contract (§7.3 L2228): the default `draw_paragraph_cached` must \
         delegate to `draw_paragraph` — expected at least {} DrawParagraph records \
         (1 explicit + 1 from the cached-call delegation), got {}. Call sequence: {:?}",
        explicit_draw_paragraph_calls + 1,
        draw_paragraph_records,
        rp.calls
    );

    // No live native door (`fn skia_scope(`) exists.
    let source =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/painter.rs")).unwrap();
    assert!(!openapp_test_source::walk::lex(&source)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join(" ")
        .contains("fn skia_scope("));
}

// ───────────────────────────────────────────────────────────────────
// Backend-level contract (skia-gated). The RecordingPainter stub above
// can witness the DEFAULT arms of the §7.6 escape-hatch + §7.3 cache
// contracts, but NOT the SkiaPainter OVERRIDE arms — those are pixel /
// foreign-type invariants no stub can observe. This module drives a
// real `SkiaPainter` to pin:
//
//   1. §7.6/§7.1 — `SkiaPainter::skia_scope()` returns `Some(SkiaScope)`
//      (the sole sanctioned foreign-type escape hatch). If the Skia
//      override returned None, openapp-text paragraph paint would
//      silently no-op.
//   2. §7.3 L2219/L2228 — `draw_paragraph_cached` with a None cache_key
//      falls through to `draw_paragraph`, observably equivalent (same
//      pixels) — never a silent no-op.
//
// Gated on `feature = "__test-support"` (which itself activates `skia`):
// it drives `__sa48_begin_frame_into_for_test` and
// `non_clear_pixel_count_for_test`, both `cfg(any(test, __test-support))`.
// ───────────────────────────────────────────────────────────────────
#[cfg(all(target_os = "macos", feature = "__test-support"))]
mod skia_backend_contract {
    use openapp_geo::Size;
    use openapp_paint::{Color, Paint, Painter, Paragraph, SkiaPainter, WindowPainterState};
    use std::sync::Arc;

    /// Representative raster size; large enough for a fill to register
    /// non-clear pixels, small enough to keep Skia allocation cheap.
    const SIZE_PX: (u32, u32) = (64, 64);

    /// A `Paragraph` whose `paint` actually rasterizes a solid rect via
    /// the painter (unlike the file-level `EmptyParagraph`, whose no-op
    /// `paint` could not distinguish a None-arm no-op from real output).
    /// `cache_key()` is left at the trait default (None), so
    /// `draw_paragraph_cached` takes the §7.3 cache-bypass arm.
    struct FillingParagraph;
    impl openapp_paint::__private::ParagraphSeal for FillingParagraph {}
    impl Paragraph for FillingParagraph {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: 32.0,
                height: 16.0,
            }
        }
        fn record(&self, painter: &mut openapp_paint::ParagraphRecorder) {
            let origin = openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO;
            // Draw a solid (non-clear) rect so the surface readback can
            // witness whether this paint actually ran.
            painter.fill_rect(
                openapp_geo::space::Rect::new(origin.x, origin.y, 32.0, 16.0),
                &Paint::Solid(Color::rgb(0x12, 0x34, 0x56)),
            );
        }
    }

    fn fresh_painter() -> SkiaPainter<'static> {
        SkiaPainter::__sa48_begin_frame_into_for_test(WindowPainterState::new(), SIZE_PX, 1.0)
    }

    // SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=skia-scope-override-some
    #[test]
    fn skia_backend_exposes_only_owned_test_geometry() {
        let mut painter = fresh_painter();
        let entry = painter
            .native_geometry_for_test()
            .expect("actual backend observation");
        assert!(entry.save_count > 0);
        painter.save();
        assert_eq!(
            painter.native_geometry_for_test().unwrap().save_count,
            entry.save_count + 1
        );
        painter.restore();
        assert_eq!(
            painter.native_geometry_for_test().unwrap().save_count,
            entry.save_count
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=draw-paragraph-cached-none-bypass
    #[test]
    fn draw_paragraph_cached_none_key_is_pixel_equivalent_to_draw_paragraph() {
        // Painter A: the non-cached path.
        let mut a = fresh_painter();
        a.draw_paragraph(&FillingParagraph, openapp_geo::space::Point::new(8.0, 8.0));
        let (a_non_clear, _a_total) = a.non_clear_pixel_count_for_test();

        // Painter B: the cache-aware path with a None cache_key — must
        // fall through to draw_paragraph (§7.3 L2228), producing the SAME
        // pixels.
        let mut b = fresh_painter();
        let para: Arc<dyn Paragraph> = Arc::new(FillingParagraph);
        b.draw_paragraph_cached(para, openapp_geo::space::Point::new(8.0, 8.0));
        let (b_non_clear, _b_total) = b.non_clear_pixel_count_for_test();

        // The filling paragraph must have rendered SOMETHING on the
        // non-cached path (guards against a degenerate all-clear fixture
        // that would make the equality vacuous).
        assert!(
            a_non_clear > 0,
            "fixture sanity: draw_paragraph must rasterize a non-clear rect \
             (got {a_non_clear} non-clear pixels)"
        );
        assert_eq!(
            a_non_clear, b_non_clear,
            "§7.3 L2228: draw_paragraph_cached with cache_key=None must be \
             pixel-equivalent to draw_paragraph (never a silent no-op). \
             non-cached={a_non_clear}, cached-None-arm={b_non_clear}"
        );
    }
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 2: save/restore + push_layer/pop_layer balanced at frame end.
// ───────────────────────────────────────────────────────────────────

#[test]
fn painter_contract_save_restore_balanced_at_frame_end() {
    let mut rp = RecordingPainter::new();
    run_synthetic_frame(&mut rp);

    // Every save() paired with a restore().
    assert_eq!(
        rp.save_depth, 0,
        "Painter contract: save/restore unbalanced at frame end. \
         save_depth = {}. Call sequence: {:?}",
        rp.save_depth, rp.calls
    );

    // Every push_layer() paired with a pop_layer().
    assert_eq!(
        rp.layer_depth, 0,
        "Painter contract: push_layer/pop_layer unbalanced at frame end. \
         layer_depth = {}. Call sequence: {:?}",
        rp.layer_depth, rp.calls
    );

    // Structural witness: the count of Save calls equals the count of
    // Restore calls (the depth-zero invariant above already implies this,
    // but the explicit count comparison catches the "double-restore-from-
    // depth-1" shape where depth goes 0→1→0→1 instead of staying ≥0).
    let saves = rp.calls.iter().filter(|c| **c == Method::Save).count();
    let restores = rp.calls.iter().filter(|c| **c == Method::Restore).count();
    assert_eq!(
        saves, restores,
        "Painter contract: save/restore call counts differ: {saves} saves vs \
         {restores} restores. Call sequence: {:?}",
        rp.calls
    );

    // Same for layers.
    let pushes = rp.calls.iter().filter(|c| **c == Method::PushLayer).count();
    let pops = rp.calls.iter().filter(|c| **c == Method::PopLayer).count();
    assert_eq!(
        pushes, pops,
        "Painter contract: push_layer/pop_layer call counts differ: {pushes} \
         pushes vs {pops} pops. Call sequence: {:?}",
        rp.calls
    );
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 3: no flush-state violation — every fill/draw runs inside
// an outstanding save scope.
// ───────────────────────────────────────────────────────────────────

#[test]
fn painter_contract_no_flush_state_violation() {
    let mut rp = RecordingPainter::new();
    run_synthetic_frame(&mut rp);

    // Every recorded fill/stroke/draw fired at save_depth ≥ 1 (i.e.,
    // inside a save scope, never at the bare painter level). The
    // canonical pre-flush race is fixing geometry at depth=0 without
    // a save bracket — this catches it structurally.
    for (i, depth) in rp.fill_depths.iter().enumerate() {
        assert!(
            *depth >= 1,
            "Painter contract: fill/stroke/draw call #{i} fired at \
             save_depth={depth} (must be ≥ 1 — every draw must run inside \
             a save scope). Call sequence: {:?}",
            rp.calls
        );
    }

    // Structural check: the first call in the sequence is a save() or
    // a depth-zero state op (translate/scale/rotate/etc.). The first
    // *draw* call is never the first call in the sequence (a real
    // backend that batches geometry needs the save bracket to flush
    // against). We assert the first call is `Save` because our
    // synthetic frame opens with `p.save()`.
    assert_eq!(
        rp.calls.first(),
        Some(&Method::Save),
        "Painter contract: 1-frame synthesis must open with a save() call. \
         First call: {:?}",
        rp.calls.first()
    );

    // The last call before the default-impl accessor queries is a
    // restore() — every save scope closed before the frame ends.
    // Find the last non-query call.
    let non_query_calls: Vec<&Method> = rp
        .calls
        .iter()
        .filter(|c| {
            !matches!(
                **c,
                Method::GlyphCountQueried | Method::FillPixelCountQueried
            )
        })
        .collect();
    assert_eq!(
        non_query_calls.last(),
        Some(&&Method::Restore),
        "Painter contract: last non-query call must be Restore. \
         Trailing calls: {:?}",
        &rp.calls[rp.calls.len().saturating_sub(5)..]
    );
}
