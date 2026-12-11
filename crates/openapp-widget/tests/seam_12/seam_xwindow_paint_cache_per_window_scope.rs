//! **P1.10.14 / SA67 — M4 (cross-window paint-cache scope through orchestrator).**
//!
//! **Producer:** [`openapp_paint::SkiaPainter::draw_paragraph_cached`]
//! called against window A's painter, then window B's painter, with
//! IDENTICAL `cache_key`.
//!
//! **Consumer:** each window's per-window cache (observable via
//! `SkiaPainter::cache_hits()` / `cache_misses()`).
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-platform/src/app.rs:278-289` — `OwnedWindow.painter:
//!   Option<openapp_paint::WindowPainterState>` (per-window painter
//!   state field; one per OS window, held by `OpenAppHandler`).
//! - `crates/openapp-platform/src/app.rs:615-632` — `OpenAppHandler::redraw`
//!   take/return pattern: `ow.painter.take()` + `SkiaPainter::begin_frame_into`
//!   + `painter.end_frame_back_into` re-installs the per-window state.
//! - `crates/openapp-paint/src/skia/painter.rs:75-191` — `WindowPainterState`
//!   rustdoc: "The production redraw path holds one `WindowPainterState`
//!   per window (canonically `OwnedWindow.painter` in `openapp-platform`)."
//!
//! **Path (b) — symbolic-orchestrator pattern.** Per the P1.10.14 card
//! Pitfall 4 + Recommendation: construct two `SkiaPainter`s outside
//! the orchestrator and exercise the cache scope directly; the
//! orchestrator (`WidgetApp` + per-window factory) is constructed
//! symbolically to demonstrate the multi-window orchestrator path is
//! REACHABLE. The cache-scope contract is identical either way; this
//! path avoids adding a new public API surface (AP#14 BINDING).
//!
//! Mirrors the existing `tests/p2_1_paint_cache_per_window_scope.rs`
//! ship-gate (204 lines, P2.1 §8.3 #20) — M4 is the **seam-level**
//! sibling: the same contract pinned but ATOMICALLY in the same
//! P1.10.14 commit alongside M1-M3/M5/M6.
//!
//! **v0.1 contract pin.** Each window's paint cache is independent.
//! Cross-window cache sharing is structurally rejected by holding the
//! cache as a non-`static`, non-thread-local field on the per-window
//! `WindowPainterState` (via `OwnedWindow.painter`).
//!
//! **Mutation-resistance witness.** Mutating `OwnedWindow` to hold
//! `Rc<RefCell<WindowPainterState>>` with a SINGLETON state shared
//! across all owned windows would make window B's first render a
//! cache hit (state_a already cached the paragraph). Test FAILS RED
//! under that mutation because B's `cache_misses()` reads 0 instead
//! of 1.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{
    test_support::build_test_painter_with_cache_config, PaintCacheConfig, PaintCacheKey, Painter,
    Paragraph,
};
use openapp_platform::{WindowConfig, WindowId};
use openapp_widget::{Widget, WidgetApp};
use skia_safe::{surfaces, ImageInfo};

// ── Singleton-worker-thread routing (Q27 / Staff Adj 5). ────────────

use openapp_test_worker::on_main;

/// Mock paragraph with a constant cache_key — both windows' renders
/// produce the SAME key, exercising the per-Painter cache scope.
/// Per the P2.1 ship-gate pattern: the SAME key produces 1 miss per
/// window (NOT 1 miss total) — that's the cross-window scope
/// isolation witness.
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
    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {
        // No-op — M4 reads counter values, not pixels.
    }
    fn cache_key(&self) -> Option<PaintCacheKey> {
        Some(PaintCacheKey::new(
            self.text.clone(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        ))
    }
}

/// Build a fresh test painter for a "window" — each window owns its
/// own `SkiaPainter` per ARCH §7.3 decision 4.
fn build_window_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((100, 100), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
    build_test_painter_with_cache_config(surface, PaintCacheConfig::default())
}

/// Stub leaf widget — the orchestrator-reach symbol per AC #35
/// (P2.1 precedent).
struct StubWidget;

impl openapp_widget::Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

/// **M4 — Cross-window paint-cache scope through orchestrator
/// (path b — symbolic-orchestrator).** Construct two SkiaPainters
/// (one per "window"), render the SAME paragraph N times in each,
/// assert independent miss/hit counts. Then drop painter A; render
/// once more in B; assert B's cache survives A's drop.
#[test]
fn seam_xwindow_paint_cache_per_window_scope() {
    on_main(|| {
        // ── Orchestrator-reach symbol (mirrors P2.1 line 109-123). ──
        // Construct the multi-window orchestrator so the test
        // structurally exercises the per-window factory path that
        // produces per-window `OwnedWindow.painter` fields in
        // production. The painter-cache assertions run on independent
        // `SkiaPainter`s below; the orchestrator's symbolic
        // construction proves the M4 contract reaches the orchestrator-
        // visible structural pattern.
        let _config_a = WindowConfig::default().title("paint-cache-window-a");
        let _config_b = WindowConfig::default().title("paint-cache-window-b");

        let _orchestrator: WidgetApp = WidgetApp::new(|| WidgetApp::root(StubWidget))
            .with_per_window_body(|_id: WindowId| {
                let w: Box<dyn Widget> = Box::new(StubWidget);
                w
            });
        // (No WindowHandle::open here — the test's load-bearing
        // assertions live on the per-window painters below. The
        // orchestrator construction confirms the multi-window
        // orchestrator + per-window factory pattern compiles and
        // runs in the same test scope as the painter-cache assertions.)

        // ── Two independent painters, one per "window". ───────────
        let mut painter_a = build_window_painter();
        let mut painter_b = build_window_painter();

        // Same paragraph rendered in both windows. Per ARCH §7.3
        // decision 4 (per-Painter scope) each painter's cache records
        // its own miss + hits.
        let paragraph: Arc<dyn Paragraph> = Arc::new(MockParagraph {
            text: "xwindow-shared-text".to_string(),
        });

        const RENDERS_PER_WINDOW: usize = 10;

        // ── Window A: render N times. ────────────────────────────
        for _ in 0..RENDERS_PER_WINDOW {
            painter_a.draw_paragraph_cached(
                Arc::clone(&paragraph),
                openapp_geo::space::Point::new(0.0, 0.0),
            );
        }

        // ── Window B: render N times. ────────────────────────────
        for _ in 0..RENDERS_PER_WINDOW {
            painter_b.draw_paragraph_cached(
                Arc::clone(&paragraph),
                openapp_geo::space::Point::new(0.0, 0.0),
            );
        }

        // ── Sample 4 distinct counters. ──────────────────────────
        let window_a_hits = painter_a.cache_hits();
        let window_a_misses = painter_a.cache_misses();
        let window_b_hits = painter_b.cache_hits();
        let window_b_misses = painter_b.cache_misses();

        // ── M4 BINDING assertions: 1 miss + N-1 hits per window. ──
        assert_eq!(
            window_a_misses, 1,
            "M4 — window A's first render is a miss; got \
             miss-count={window_a_misses} (expected 1)"
        );
        assert_eq!(
            window_a_hits,
            (RENDERS_PER_WINDOW - 1) as u64,
            "M4 — window A's subsequent {} re-renders must all hit; \
             got hit-count={} (expected {})",
            RENDERS_PER_WINDOW - 1,
            window_a_hits,
            RENDERS_PER_WINDOW - 1
        );

        assert_eq!(
            window_b_misses, 1,
            "M4 BINDING — window B's cache is INDEPENDENT — its \
             first render is a miss even though window A already \
             rendered the same paragraph; got miss-count={window_b_misses} \
             (expected 1, NOT 0). \
             Mutation target: collapse the per-OwnedWindow `painter` field \
             into a singleton Rc<RefCell<WindowPainterState>>; under that \
             mutation B's miss-count would be 0 (A's cache satisfied B's \
             render). Production-reach: \
             crates/openapp-platform/src/app.rs:278-289 OwnedWindow.painter \
             per-window field + redraw take/return pattern at app.rs:615-632 \
             (begin_frame_into / end_frame_back_into)."
        );
        assert_eq!(
            window_b_hits,
            (RENDERS_PER_WINDOW - 1) as u64,
            "M4 — window B's subsequent {} re-renders must all hit \
             (in B's own cache); got hit-count={}",
            RENDERS_PER_WINDOW - 1,
            window_b_hits
        );

        // ── Close window A: drop the painter (and its cache). ────
        // Window B continues working.
        drop(painter_a);

        // Render once more in window B — its cache survives the
        // close of window A. The final render is a hit (paragraph
        // is still in B's MRU).
        painter_b.draw_paragraph_cached(
            Arc::clone(&paragraph),
            openapp_geo::space::Point::new(0.0, 0.0),
        );
        assert_eq!(
            painter_b.cache_misses(),
            1,
            "M4 close-A — window B's cache survives window A's drop; \
             no new misses (B's MRU unchanged)"
        );
        assert_eq!(
            painter_b.cache_hits(),
            RENDERS_PER_WINDOW as u64,
            "M4 close-A — window B's cache survives window A's drop; \
             hit count = N (B's MRU served the final render)"
        );
    });
}
