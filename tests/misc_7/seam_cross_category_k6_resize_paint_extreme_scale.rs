//! **P1.10.12 K6 — Cross-category seam interaction: resize × paint × extreme scale.**
//!
//! ## What this test asserts
//!
//! The seam-of-seams gap (Wave C gap-closure, K6). Composes ≥2 of the
//! P1.10.1-8 categories. K6 specifically exercises:
//!
//! - **Lifecycle (P1.10.2 B2)**: window resize delivered post-warmup;
//!   the App receives the resize event and the next paint pass
//!   observes the runtime's continued health (no panic, no state
//!   leak across the resize boundary).
//! - **Concurrency (P1.10.6 F3)**: resize fires DURING the paint
//!   loop (i.e., interleaved with paint calls per `run_synthetic`'s
//!   event-dispatch-then-paint cycle).
//! - **Temporal (P1.10.1 A2)**: extreme scale factor witness — the
//!   resize sequence drives extreme dimensional changes (1024→64→
//!   4096→1024), exercising the same shape that A2's scale-factor
//!   lifecycle pins at the Skia-canvas layer. K6's witness is at
//!   the App-event layer (no real canvas; the App-level invariant
//!   "no state leak across the resize boundary" is the composition
//!   pin).
//!
//! K6 asserts: no state leak across the resize × paint × extreme-
//! scale composition.
//!
//! ## v0.1 scope honesty (per card §"Honest scope discipline")
//!
//! The "extreme scale factor" in v0.1's `run_synthetic` is encoded as
//! resize-event dimensions because the harness does not expose a
//! `ScaleFactorChanged` event (per `event_translate.rs` line 386 — no
//! `UiEvent::ScaleFactorChanged` variant in v0.1; the lifecycle B3
//! card pins this same limitation). K6 uses size-resize as the
//! composition proxy for scale-factor changes — the App-level
//! contract that survives the size sequence ALSO survives a
//! scale-factor sequence (both flow through the same App::on_event +
//! App::draw chain).
//!
//! The structural pin shape:
//!
//! 1. **Sequence of extreme resizes**: 1024→64→4096→1024 (the
//!    canonical "tiny → giant → back" pattern that exercises the
//!    full numeric range without hitting infinity / NaN).
//! 2. **Interleaved paint cycles**: every resize fires between
//!    paints; `run_synthetic`'s event-then-paint cycle ensures the
//!    pattern.
//! 3. **State-leak witness**: the App's internal observable counter
//!    advances monotonically across the full sequence (no
//!    re-initialization on resize); the resize observation matches
//!    the dispatch order exactly.
//!
//! ## What this catches
//!
//! - Future refactor where a resize event triggers App state
//!   re-init (counter would reset to 0).
//! - Future refactor where the paint pass panics under
//!   resize-during-paint (the run_synthetic call would not return Ok).
//! - Future refactor that drops resize events on dimension changes
//!   above a certain threshold (extreme-scale-factor crash bug
//!   surfaced in similar shape in pre-SA48 work).
//! - Future refactor where the resize-then-paint sequence produces
//!   an event-count vs paint-count drift.
//!
//! ## What this does NOT catch (out of scope)
//!
//! - Actual canvas-matrix scaling under real scale-factor changes —
//!   that's P1.10.1 A2.
//! - Real winit ScaleFactorChanged event delivery — v0.1 has no such
//!   event variant.
//! - GPU surface allocation under extreme dimensions (the synthetic
//!   harness has no GPU surface).
//!
//! ## Provenance
//!
//! P1.10.12 / SA63. Wave C cross-category. ARCH §3.10 row 88.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};

/// Per-test App for K6. Records every resize observed (size + order)
/// and tracks a monotonic state counter that survives the resize
/// sequence.
struct K6ResizeApp {
    /// Every Resize event's new_size in dispatch order.
    resize_log: Arc<Mutex<Vec<Size>>>,
    /// Monotonic counter — incremented on every event AND every
    /// draw. If state-leak occurs (e.g., resize triggers re-init),
    /// counter would reset and the post-sequence value would be less
    /// than the (events + frames) total.
    monotonic_counter: Arc<Mutex<u32>>,
    /// Paint count.
    paint_count: Arc<Mutex<u32>>,
}

impl App for K6ResizeApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        *self.monotonic_counter.lock().unwrap() += 1;
        if let UiEvent::Resize { new_size } = event {
            self.resize_log.lock().unwrap().push(*new_size);
        }
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        *self.monotonic_counter.lock().unwrap() += 1;
        *self.paint_count.lock().unwrap() += 1;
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

/// K6 composition test — resize × paint × extreme scale.
#[test]
fn k6_resize_paint_extreme_scale_composition() {
    // ── 1. App + observable cells. ──────────────────────────────────
    let resize_log = Arc::new(Mutex::new(Vec::new()));
    let monotonic_counter = Arc::new(Mutex::new(0_u32));
    let paint_count = Arc::new(Mutex::new(0_u32));
    let app = K6ResizeApp {
        resize_log: resize_log.clone(),
        monotonic_counter: monotonic_counter.clone(),
        paint_count: paint_count.clone(),
    };

    // ── 2. Build event sequence — 3 warmup MouseMoves + 4 extreme
    //     resizes interleaved with paint cycles. ─────────────────────
    let extreme_sizes = [
        Size {
            width: 1024.0,
            height: 768.0,
        },
        Size {
            width: 64.0,
            height: 64.0,
        }, // tiny
        Size {
            width: 4096.0,
            height: 4096.0,
        }, // giant — extreme scale proxy
        Size {
            width: 1024.0,
            height: 768.0,
        }, // back
    ];
    let events: Vec<UiEvent> = vec![
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(0.0, 0.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(1.0, 1.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(2.0, 2.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::Resize {
            new_size: extreme_sizes[0],
        },
        UiEvent::Resize {
            new_size: extreme_sizes[1],
        },
        UiEvent::Resize {
            new_size: extreme_sizes[2],
        },
        UiEvent::Resize {
            new_size: extreme_sizes[3],
        },
    ];

    // ── 3. Drive 7 frames so the 7 events distribute 1-per-tick. ────
    let report = run_synthetic(app, WindowConfig::default(), events, 7)
        .expect("K6 — run_synthetic must survive the resize × paint × extreme-scale composition");

    // ── 4. Read observables. ────────────────────────────────────────
    let observed_resizes = resize_log.lock().unwrap().clone();
    let observed_counter = *monotonic_counter.lock().unwrap();
    let observed_paints = *paint_count.lock().unwrap();

    eprintln!(
        "[K6 composed seam] report.frames={} report.events_dispatched={} \
         resizes={:?} counter={} paints={}",
        report.frames,
        report.events_dispatched,
        observed_resizes,
        observed_counter,
        observed_paints
    );

    // ── 5. Assertions ───────────────────────────────────────────────

    // 5a. Lifecycle B2: every resize observed verbatim, in order.
    assert_eq!(
        observed_resizes.len(),
        4,
        "K6 — lifecycle: expected 4 resizes observed; got {}. \
         A drop witnesses extreme-scale-factor crash OR resize-dropping bug.",
        observed_resizes.len()
    );
    for (i, expected) in extreme_sizes.iter().enumerate() {
        assert_eq!(
            observed_resizes[i], *expected,
            "K6 — lifecycle: resize index {i} mismatch. Expected {expected:?}; \
             got {:?}. Resize order witnesses dispatcher correctness under \
             extreme-scale-factor sequence.",
            observed_resizes[i]
        );
    }

    // 5b. Temporal A2 (extreme scale factor): the 64x64 → 4096x4096
    // transition is a 64x dimensional change (the canonical extreme).
    // The composition survived; the counter advanced past it.
    let extreme_resize_idx = extreme_sizes
        .iter()
        .enumerate()
        .find_map(|(i, s)| if s.width <= 64.1 { Some(i) } else { None })
        .expect("K6 — extreme-scale-factor index findable in sequence");
    assert!(
        observed_resizes.len() > extreme_resize_idx,
        "K6 — temporal A2: the extreme-scale-factor resize at index \
         {extreme_resize_idx} must have been observed (no early-exit \
         crash). got resize count {}.",
        observed_resizes.len()
    );

    // 5c. Concurrency F3 (resize during paint): paint count matches
    // frame budget. Resizes interleaved with paints did NOT block
    // paint progression — paint count is exactly the frame budget.
    assert_eq!(
        observed_paints, 7,
        "K6 — concurrency F3: paint count must equal frame budget (7); \
         got {observed_paints}. Resize-during-paint must NOT block paint \
         progression."
    );

    // 5d. State-leak witness (composition invariant): monotonic
    // counter advanced by exactly (event count + paint count) = 7+7
    // = 14. If a resize triggered re-init, counter would be < 14.
    // If a resize fired duplicate observers, counter would be > 14.
    let expected_counter = 7_u32 + 7_u32; // 7 events + 7 paints
    assert_eq!(
        observed_counter, expected_counter,
        "K6 — composition: monotonic counter must equal events + paints \
         ({expected_counter}); got {observed_counter}. Drift witnesses \
         state-leak across the resize × paint × extreme-scale composition."
    );

    // 5e. Report sanity.
    assert_eq!(
        report.events_dispatched, 7,
        "K6 — report.events_dispatched should equal the event vec size (7); \
         got {}.",
        report.events_dispatched
    );
    assert_eq!(
        report.paints, 7,
        "K6 — report.paints should equal frame budget (7); got {}.",
        report.paints
    );

    eprintln!("[K6 composed seam] PASS — resize × paint × extreme-scale composition holds");
}
