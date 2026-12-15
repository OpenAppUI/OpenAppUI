//! §3.10 CONFORMANCE — Seam-map row 86 (K4): cross-category
//! composition — paint × temporal × lifecycle, driven cross-crate via
//! `run_synthetic`.
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §3.10 "Seam map (v0.1)",
//! row 86.
//!
//! DOC-CLAIMED CONTRACT (row 86 consumer column): "Per-frame start/end
//! counter snapshots are recorded; frame N's paint-start value MUST
//! equal frame N-1's paint-end value (P1.10.1 temporal-seam contract —
//! `paint defers to next frame`, NOT synchronous re-entrant paint);
//! counter advances monotonically by exactly 1 per frame (no silent
//! drops); event count partitions exactly with frame count (no paint-
//! time event interference)."
//!
//! Cross-crate: an `impl App` (consumer of openapp-platform's App
//! trait) whose `draw` exercises dynamic openapp-paint Painter dispatch,
//! driven by `run_synthetic`. CONFORMANT → GREEN.

use std::sync::{Arc, Mutex};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, Modifiers, UiEvent, WindowConfig, WindowId};

/// App that mutates a counter during paint and records the counter
/// value at paint start + end of each frame.
struct K4App {
    counter: Arc<Mutex<u32>>,
    paint_start: Arc<Mutex<Vec<u32>>>,
    paint_end: Arc<Mutex<Vec<u32>>>,
    event_count: Arc<Mutex<u32>>,
}

impl App for K4App {
    fn on_event(&mut self, _: WindowId, _event: &UiEvent) -> EventResult {
        *self.event_count.lock().unwrap() += 1;
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        let start = *self.counter.lock().unwrap();
        self.paint_start.lock().unwrap().push(start);
        // Exercise dynamic Painter trait dispatch every frame.
        painter.save();
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });
        painter.restore();
        // The F3-shape paint-time mutation.
        *self.counter.lock().unwrap() += 1;
        let end = *self.counter.lock().unwrap();
        self.paint_end.lock().unwrap().push(end);
    }
}

/// Row 86 (K4) — DOC FEATURE: cross-frame paint deferral + monotonic
/// advance + event-partition discipline, all witnessed in one
/// `run_synthetic` cycle.
///
/// CONFORMANT → GREEN.
#[test]
fn s86_paint_temporal_lifecycle_composition() {
    let counter = Arc::new(Mutex::new(0_u32));
    let paint_start = Arc::new(Mutex::new(Vec::new()));
    let paint_end = Arc::new(Mutex::new(Vec::new()));
    let event_count = Arc::new(Mutex::new(0_u32));
    let app = K4App {
        counter: counter.clone(),
        paint_start: paint_start.clone(),
        paint_end: paint_end.clone(),
        event_count: event_count.clone(),
    };

    let events: Vec<UiEvent> = (0..5)
        .map(|i| {
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(i as f32, i as f32),
                modifiers: Modifiers::NONE,
            }
            .build()
        })
        .collect();

    let report = run_synthetic(app, WindowConfig::default(), events, 5)
        .expect("ARCH §3.10 row 86 (K4): run_synthetic MUST succeed");

    let starts = paint_start.lock().unwrap().clone();
    let ends = paint_end.lock().unwrap().clone();

    assert_eq!(
        starts.len() as u64,
        report.paints,
        "ARCH §3.10 row 86 (K4): one paint-start snapshot per paint"
    );
    assert!(
        report.paints >= 5,
        "ARCH §3.10 row 86 (K4): at least 5 frames must paint, got {}",
        report.paints
    );

    // Temporal: frame N's paint-start == frame N-1's paint-end (paint
    // defers to next frame; no synchronous re-entrant paint).
    for n in 1..starts.len() {
        assert_eq!(
            starts[n],
            ends[n - 1],
            "ARCH §3.10 row 86 (K4): frame {n}'s paint-start ({}) MUST equal frame {}'s \
             paint-end ({}) — the temporal-seam deferral contract",
            starts[n],
            n - 1,
            ends[n - 1]
        );
    }

    // Monotonic advance by exactly 1 per frame (no silent drops).
    for (n, &end) in ends.iter().enumerate() {
        assert_eq!(
            end,
            (n as u32) + 1,
            "ARCH §3.10 row 86 (K4): counter MUST advance by exactly 1 per frame; \
             frame {n} paint-end was {end} (expected {})",
            n + 1
        );
    }

    // Event partition: every dispatched event observed, no paint-time
    // interference inflating the count.
    assert_eq!(
        *event_count.lock().unwrap() as u64,
        report.events_dispatched,
        "ARCH §3.10 row 86 (K4): on_event observations MUST equal events_dispatched \
         (no paint-time event interference)"
    );
    assert_eq!(
        report.events_dispatched, 5,
        "ARCH §3.10 row 86 (K4): exactly the 5 dispatched MouseMove events fire"
    );
}
