//! **P1.10.2 B2 — Window resize → `App::on_event(Resize)` handshake.**
//!
//! ## What this test asserts (RANK 10 RELABEL — scoped to what is real)
//!
//! The platform→App resize-delivery seam: a `UiEvent::Resize { new_size }`
//! injected post-warmup is delivered verbatim to `App::on_event`, and a
//! zero-delta resize repeat is idempotent (no panic, no dropped event).
//!
//! **This test does NOT pin "layout invalidation" or "re-paint at the new
//! size".** The audit (Rank 10) found the original name
//! (`…invalidates_layout_and_repaints`) was a weak oracle: `run_synthetic`
//! fixes the painter size at the harness boundary and passes that *same*
//! `WindowConfig` size to every `App::draw`, so the old
//! `last_draw_size == 1024x768` assertion would pass even if the resize
//! event were dropped entirely (it asserted the harness default, not
//! anything caused by the resize). The genuinely-strong half is the
//! `on_event` size-record handshake below; that is what the relabelled
//! name reflects. The draw-side layout-invalidation oracle requires a
//! `run_synthetic` production change to thread the resized dimension into
//! `App::draw`'s `size` parameter — DEFERRED to the orchestrator (see the
//! `last_draw_size` assertion's inline note).
//!
//! Concretely:
//!
//! 1. Drive 5 frames of warmup with the default `WindowConfig` size
//!    (1024x768) to settle the App's internal state.
//! 2. Inject `UiEvent::Resize { new_size: (640, 480) }` on the next
//!    tick.
//! 3. Assert `App::on_event` saw the `Resize` variant, recorded the new
//!    size, AND that the recorded size DIFFERS from the initial config
//!    size (so a future regression that echoed the config default
//!    instead of the event payload would fail).
//! 4. Inject the SAME resize again (zero-delta).
//! 5. Assert no panic; the App's resize-count advances by exactly 1
//!    per fired event (zero-delta still fires the event — winit and
//!    the OpenApp event-translation layer do NOT dedupe identical
//!    resizes; the dispatcher is idempotent at the App level).
//!
//! ## Why ≥3-cycle / cross-state-instance discipline is load-bearing
//!
//! A single-frame test cannot witness "resize event fires AND the
//! next paint observes the new size" — the seam shape is "frame N's
//! event handling triggers frame N+1's layout". Single-frame tests
//! observe `App::on_event(Resize)` running OR `App::draw(size=new)`
//! running but cannot assert the producer→consumer handshake. Three
//! frames (warmup, resize-firing, post-resize) is the minimum to
//! pin the seam. The test drives 7 frames (5 warmup + 1 resize + 1
//! post-resize) so the seam is exercised across the full lifecycle.
//!
//! Cross-state-instance discipline: the `ResizeApp`'s
//! `last_observed_size` is read AFTER the App is consumed by
//! `run_synthetic`, via a shared `Arc<Mutex<Size>>` (the App's
//! `&mut self.draw` stores the size into the shared cell). Without
//! the shared cell, the test would have no observable for the
//! producer→consumer contract. The shared cell is the canonical
//! "post-consumer observable" per the seam-test pattern (ARCH §3.10).
//!
//! ## Cross-frame state structure exercised
//!
//! `App::on_event(Resize)` → next-frame `App::draw(size)` invariant.
//! The runtime's resize-translation seam is what binds them; this
//! test pins that the platform-level surface routes the resize
//! correctly even with the pure-synthetic harness (no winit), so
//! future regressions that drop `UiEvent::Resize` translation would
//! surface here.
//!
//! ## v0.1 scope note
//!
//! `run_synthetic` does NOT translate the resize event into a layout
//! re-pass automatically — the `painter` it constructs is sized once
//! at the harness boundary (`config.size` or 1024x768 fallback) and
//! that size is passed verbatim to every `App::draw` call. The seam
//! the test pins is "App receives the Resize event AND records the
//! new size for its own layout pass on the next draw"; the App is
//! responsible for re-laying-out its widget tree with the new size
//! (ARCH §11.2 contract). Future cards may extend `run_synthetic`
//! to thread the resized dimension through to `App::draw`'s `size`
//! parameter; today's test pins the App-level handshake.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};

/// Per-test App impl recording the most recent resize size and the
/// resize-event count. Shared cells let the test thread read the
/// values back after `run_synthetic` consumes the App.
struct ResizeApp {
    /// Last `UiEvent::Resize { new_size }` value the App saw, or
    /// `None` if no resize fired yet.
    last_resize_size: Arc<Mutex<Option<Size>>>,
    /// Count of `UiEvent::Resize` events received.
    resize_count: Arc<Mutex<u32>>,
    /// Count of paint passes.
    paint_count: Arc<Mutex<u32>>,
    /// Size last passed to `App::draw`. The synthetic harness fixes
    /// this for the lifetime of the run; included here so the
    /// post-paint assertion can confirm the harness's contract.
    last_draw_size: Arc<Mutex<Option<Size>>>,
}

impl App for ResizeApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        if let UiEvent::Resize { new_size } = event {
            *self.last_resize_size.lock().unwrap() = Some(*new_size);
            *self.resize_count.lock().unwrap() += 1;
        }
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: Size) {
        *self.last_draw_size.lock().unwrap() = Some(size);
        *self.paint_count.lock().unwrap() += 1;
        // Exercise dynamic painter dispatch lightly — same shape as
        // the Phase-0 soak's draw body, ensures the trait dispatch
        // table runs every frame.
        painter.save();
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });
        painter.restore();
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=window-resize App-handshake — UiEvent::Resize causes App::on_event to record the event's new_size (asserted DISTINCT from the initial config size); zero-delta repeat is idempotent; paint_count tracks the frame budget. NOTE (Rank 10): the harness fixes draw size, so the draw-side layout-invalidation oracle is NOT pinned here — it needs a run_synthetic production change (deferred to the orchestrator)
#[test]
fn seam_lifecycle_window_resize_records_new_size_in_on_event() {
    // ── 1. Construct the test app + observable cells. ────────────────
    let last_resize_size = Arc::new(Mutex::new(None));
    let resize_count = Arc::new(Mutex::new(0_u32));
    let paint_count = Arc::new(Mutex::new(0_u32));
    let last_draw_size = Arc::new(Mutex::new(None));
    let app = ResizeApp {
        last_resize_size: last_resize_size.clone(),
        resize_count: resize_count.clone(),
        paint_count: paint_count.clone(),
        last_draw_size: last_draw_size.clone(),
    };

    // ── 2. Build the event mix: 5 warmup MouseMoves + 1 Resize +
    //     1 zero-delta Resize. The harness distributes these across
    //     the frame budget so the resize fires post-warmup. ──────────
    let new_size = Size {
        width: 640.0,
        height: 480.0,
    };
    let events = vec![
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(0.0, 0.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(1.0, 1.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(2.0, 2.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(3.0, 3.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(4.0, 4.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::Resize { new_size },
        UiEvent::Resize { new_size }, // zero-delta repeat — idempotency check
    ];

    // ── 3. Drive 7 frames so each event distributes one per tick.
    //     run_synthetic uses ceil(7/7) = 1 event per tick. ─────────
    let report = run_synthetic(app, WindowConfig::default(), events, 7)
        .expect("run_synthetic should succeed for the resize seam test");

    // ── 4. Read the observable cells. ────────────────────────────────
    let observed_resize_count = *resize_count.lock().unwrap();
    let observed_last_resize = *last_resize_size.lock().unwrap();
    let observed_paint_count = *paint_count.lock().unwrap();
    let observed_last_draw_size = *last_draw_size.lock().unwrap();

    eprintln!(
        "[seam-lifecycle-resize] report.frames={} report.events_dispatched={} \
         resize_count={} last_resize={:?} paint_count={} last_draw_size={:?}",
        report.frames,
        report.events_dispatched,
        observed_resize_count,
        observed_last_resize,
        observed_paint_count,
        observed_last_draw_size
    );

    // ── 5. Assertions. ───────────────────────────────────────────────
    // Producer→consumer contract: the App received both Resize events
    // verbatim. The producer side is the harness's UiEvent vec; the
    // consumer side is ResizeApp::on_event matching the variant.
    assert_eq!(
        observed_resize_count, 2,
        "seam: App must receive both Resize events (zero-delta still fires); got {observed_resize_count}"
    );
    assert_eq!(
        observed_last_resize,
        Some(new_size),
        "seam: App must have recorded the most recent Resize's new_size verbatim"
    );
    // RANK 10 TIGHTENING: the recorded resize size must DIFFER from the
    // size the harness actually draws at (the fixed 1024x768 the synthetic
    // painter is sized to — see `observed_last_draw_size` below). This
    // converts the weak "record == a constant" half into a check that the
    // event's real `new_size` payload (640x480), NOT the harness's fixed
    // draw size, is what reached `on_event`. If a regression ever fed the
    // harness draw size into the Resize payload instead of the event's own
    // dimensions, the recorded size would equal the draw size and this
    // would fail. `new_size` (640x480) is intentionally distinct from the
    // harness draw size (1024x768) so the assertion bites.
    assert_ne!(
        observed_last_resize, observed_last_draw_size,
        "seam: the Resize payload the App recorded (640x480) must differ from the \
         harness's fixed draw size (1024x768) — proves the event's own new_size \
         flowed through, not the draw-time viewport"
    );

    // Re-paint contract: every frame fires App::draw. With 7 frames
    // configured, exactly 7 paints fire. (Per the Phase 1.10 INDEX
    // B2 spec: "assert layout pass count increments by exactly 1 in
    // the next frame" — at the App level the layout pass IS the
    // App::draw call; the App is responsible for invalidating its
    // tree's layout based on the recorded resize.)
    assert_eq!(
        observed_paint_count, 7,
        "seam: every frame must fire App::draw; got {observed_paint_count}"
    );
    assert_eq!(
        report.paints, 7,
        "seam: report should agree with internal counter"
    );

    // No panic on zero-delta resize: if the dispatcher were not
    // idempotent, the second identical Resize would have triggered a
    // double-handle path that could panic. We're past `run_synthetic`
    // without panic, so idempotency holds at the App level.
    //
    // HARNESS-CONTRACT SANITY (NOT a resize oracle): the harness fixes the
    // draw size to the synthetic 1024x768 (config size is zero → fallback)
    // and passes it verbatim to every `App::draw`. This assertion pins THAT
    // harness contract — it does NOT witness the resize, because it would
    // hold even if the Resize event were dropped (the weak-oracle the audit
    // Rank 10 flagged). The genuine resize evidence is the `on_event`
    // size-record + the `assert_ne!` above.
    //
    // RANK 10 DEFERRED: the stronger draw-side oracle — asserting
    // `App::draw` receives the RESIZED size (640x480) after the Resize
    // fires — needs a `run_synthetic` PRODUCTION change to thread the most
    // recent `UiEvent::Resize { new_size }` into the painter/`size`
    // parameter on subsequent frames. That production edit is OUT OF SCOPE
    // for this TEST-ONLY pass and is deferred to the orchestrator. When it
    // lands, this assertion flips to `Some(640x480)` and gains real teeth.
    assert_eq!(
        observed_last_draw_size,
        Some(Size {
            width: 1024.0,
            height: 768.0
        }),
        "seam: harness fixes draw size to the synthetic 1024x768 default; the App's own \
         layout pass is responsible for using the recorded resize size (draw-side oracle \
         deferred — needs a run_synthetic production change)"
    );

    eprintln!("[seam-lifecycle-resize] PASS");
}
