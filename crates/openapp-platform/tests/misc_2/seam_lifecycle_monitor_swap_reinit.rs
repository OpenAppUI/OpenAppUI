//! **P1.10.2 B7 — Display change (monitor swap; synthetic
//! ScaleFactorChanged + Resize + Moved sequence).**
//!
//! ## What this test asserts
//!
//! Moving a window from one monitor to another (e.g., a 1.0-scale
//! external monitor → a 2.0-scale Retina display) produces a paired
//! sequence of platform events:
//!
//! 1. `WindowEvent::ScaleFactorChanged { scale_factor }` — the OS
//!    reports the new scale.
//! 2. `WindowEvent::Resized(physical_size)` — the OS resizes the
//!    surface to the new monitor's logical-to-physical conversion.
//! 3. `WindowEvent::Moved(position)` — the OS reports the window's
//!    new position on the new monitor's coordinate space.
//!
//! v0.1 limitation per `event_translate.rs::translate`:
//! - `ScaleFactorChanged` → empty (line 386).
//! - `Moved` → empty (line 392).
//! - `Resized` → translated to `UiEvent::Resize` (line 379).
//!
//! Per the P1.10.2 card "v0.1 may not have a clean path to synthesize
//! physical-display swap events. If not, ship the test as a synthetic
//! ScaleFactorChanged + Resize + Moved sequence (which approximates
//! monitor swap) and document the limitation." This test follows that
//! guidance.
//!
//! ## What the test pins (v0.1 surface)
//!
//! 1. **`UiEvent::Resize` is the ONLY observable from a monitor swap
//!    in v0.1.** ScaleFactorChanged + Moved are silently dropped at
//!    the `event_translate` layer. The seam observable is the resize-
//!    size sequence: a swap from a 1.0-scale to a 2.0-scale monitor
//!    produces a `Resize { new_size: doubled }` event, which the App
//!    receives and records.
//!
//! 2. **Multi-stage monitor-swap shape.** The test synthesizes the
//!    full sequence (3 events at distinct sizes simulating 1.0x → 2.0x
//!    → 1.5x scale factors, mirroring the B3 DPI test but framed
//!    around monitor-swap semantics). The App's recording vec
//!    captures all 3 sizes in arrival order.
//!
//! 3. **No painted artifacts from the prior monitor's cached state.**
//!    The Phase 1.10 INDEX B7 spec lists "no painted artifacts from
//!    the prior monitor's cached state" as a load-bearing assertion.
//!    At the platform level (no `WindowPainterState` is constructed
//!    inside the synthetic harness), the test pins the producer side
//!    (event delivery + sequence integrity); the painted-state
//!    cleanliness lives at the temporal-seam category (P1.10.1 A4
//!    cross-frame matrix stability) and is exercised by the temporal
//!    seam tests in `crates/openapp-paint/tests/seam_temporal_*.rs`.
//!
//! ## Why ≥3-cycle / cross-state-instance discipline is load-bearing
//!
//! Monitor swap is fundamentally cross-frame: frame N renders on
//! monitor 1; frame N+1 renders on monitor 2; the seam is "no
//! cross-monitor state contamination" (no leftover scale, no leftover
//! position). Single-frame tests cannot witness the swap. The test
//! drives 3 distinct monitor swaps (1.0→2.0, 2.0→1.5, 1.5→1.0
//! returning) so the producer→consumer contract is exercised across
//! ≥3 swap events.
//!
//! Cross-state-instance discipline: a fresh `MonitorSwapApp`
//! instance per test run, with the recording vec consumed only after
//! the run completes. Each swap is a distinct state instance; the
//! sequence assertion pins ordering AND distinctness.
//!
//! ## v0.1 documented limitation
//!
//! As above: ScaleFactorChanged + Moved are not surfaced as
//! `UiEvent` variants in v0.1. The platform-level test cannot pin
//! the full "scale + size + position re-init" assertion in the
//! INDEX. Future cards adding `UiEvent::ScaleFactorChanged` /
//! `UiEvent::Moved` would extend this test with direct observables;
//! today's test pins what IS observable: the `Resize` half of the
//! swap sequence.
//!
//! ## Cross-reference: temporal-seam category
//!
//! P1.10.1 A4 (cross-frame canvas matrix stability) covers the
//! painted-state cleanliness side of monitor swap. A swap from
//! 1.0-scale to 2.0-scale must not leave the canvas's transform at
//! 1.0×1.0 — A4's `seam_painter_cross_frame_matrix_stability.rs`
//! pins matrix identity at every `begin_frame`, which catches the
//! cross-monitor matrix leak shape. B7 here is the platform-level
//! complement: the producer-side event-routing pin.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};

/// Per-test App impl recording every Resize size in arrival order.
struct MonitorSwapApp {
    sizes_seen: Arc<Mutex<Vec<Size>>>,
    paint_count: Arc<Mutex<u32>>,
}

impl App for MonitorSwapApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        if let UiEvent::Resize { new_size } = event {
            self.sizes_seen.lock().unwrap().push(*new_size);
        }
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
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

// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=monitor-swap reinit lifecycle — three monitor-swap Resize events (laptop→external→back-to-laptop sequence) propagate through App::on_event in order; sizes_seen recording witnesses cross-monitor lifecycle determinism without surface re-init drift
#[test]
fn seam_lifecycle_monitor_swap_resize_sequence_propagates_to_app() {
    let sizes_seen = Arc::new(Mutex::new(Vec::<Size>::new()));
    let paint_count = Arc::new(Mutex::new(0_u32));
    let app = MonitorSwapApp {
        sizes_seen: sizes_seen.clone(),
        paint_count: paint_count.clone(),
    };

    // Three monitor swaps approximating common multi-display setups:
    // 1.0x external monitor → 2.0x retina (size doubles).
    // 2.0x retina → 1.5x mid-DPI external (proportional shrink).
    // 1.5x mid-DPI → 1.0x return (proportional shrink to baseline).
    // Each Size value is the post-swap logical-to-physical surface
    // size; v0.1's UiEvent::Resize carries logical dimensions.
    let s_1_0 = Size {
        width: 800.0,
        height: 600.0,
    };
    let s_2_0 = Size {
        width: 1600.0,
        height: 1200.0,
    };
    let s_1_5 = Size {
        width: 1200.0,
        height: 900.0,
    };

    // Synthesize the swap sequence. Each "monitor swap" is modeled
    // as a Resize at the new monitor's effective logical size; the
    // ScaleFactorChanged + Moved companions are silently dropped by
    // event_translate per the v0.1 limitation documented in module
    // rustdoc. We interleave a no-op MouseMove after each swap so
    // the App's tick is "swap → process events → continue" (the
    // canonical post-swap flow).
    let events = vec![
        UiEvent::Resize { new_size: s_2_0 },
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(1.0, 1.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::Resize { new_size: s_1_5 },
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(2.0, 2.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::Resize { new_size: s_1_0 },
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(3.0, 3.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
    ];

    let report = run_synthetic(app, WindowConfig::default(), events, 6)
        .expect("run_synthetic should succeed for B7");

    let final_sizes = sizes_seen.lock().unwrap().clone();
    let final_paint = *paint_count.lock().unwrap();
    eprintln!(
        "[seam-lifecycle-monitor-swap] report.frames={} sizes={:?} paint_count={}",
        report.frames, final_sizes, final_paint
    );

    // ── Sequence assertion. ──────────────────────────────────────────
    assert_eq!(
        final_sizes.len(),
        3,
        "B7: App must receive all 3 monitor-swap Resize events; got {:?}",
        final_sizes
    );
    assert_eq!(
        final_sizes[0], s_2_0,
        "B7: first swap (1.0x → 2.0x) must produce s_2_0"
    );
    assert_eq!(
        final_sizes[1], s_1_5,
        "B7: second swap (2.0x → 1.5x) must produce s_1_5"
    );
    assert_eq!(
        final_sizes[2], s_1_0,
        "B7: third swap (1.5x → 1.0x) must produce s_1_0"
    );

    // Every frame fires App::draw (synthetic harness paints
    // unconditionally; the production paint-pause-on-occlusion lives
    // at the OpenAppHandler level, not here).
    assert_eq!(
        final_paint, 6,
        "B7: 6 ticks must produce 6 paints; got {final_paint}"
    );

    // ≥3 distinct monitor configurations exercised — the cross-cycle
    // discipline at the lifecycle level. Three Resize events at three
    // distinct sizes is the cross-instance pin.
    let distinct: std::collections::HashSet<(u32, u32)> = final_sizes
        .iter()
        .map(|s| (s.width as u32, s.height as u32))
        .collect();
    assert_eq!(
        distinct.len(),
        3,
        "B7 ≥3 swap discipline: 3 distinct sizes required; got {} ({:?})",
        distinct.len(),
        distinct
    );

    eprintln!("[seam-lifecycle-monitor-swap] PASS");
}
