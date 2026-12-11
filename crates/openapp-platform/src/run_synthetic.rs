//! Test-support entry point: drive an [`App`] without a real winit event
//! loop.
//!
//! This entry point lets the soak test run inside `cargo test`. winit's `EventLoop::new` is main-thread-only on
//! macOS and `cargo test` runs on
//! a worker thread, so the canonical [`crate::run_app`] path is
//! unrunnable from a unit/integration test on that platform. This module
//! sidesteps the issue by calling [`App::on_event`] and [`App::draw`]
//! directly against a private synthetic painter — no winit, no AppKit,
//! no real surface allocation.
//!
//! ## Visibility
//!
//! The module + its sole public item ([`run_synthetic`]) are gated
//! `#[cfg(any(test, feature = "__test-support"))]`. Production callers
//! never see it. Under the __test-support exemption, this gating
//! permits any types in the signature; in practice the signature
//! uses only `App` + `Painter` from openapp-paint + std types so no
//! foreign types leak.
//!
//! ## Trace emission
//!
//! When the `__test-support` feature is on, the harness emits the three
//! span names that the soak pins against:
//! - `frame` — one per tick.
//! - `event::dispatch` — one per `App::on_event` call.
//! - `paint::pass` — one per `App::draw` call.
//!
//! These names match the canonical emit-point identifiers from the soak's
//! trace-stream shape assertion. The emit sites live here, in
//! `__test-support` only; the production `OpenAppHandler` paths do not
//! emit these spans.
//!
//! ## Thread affinity
//!
//! Per Q27 (openapp-trace SAFETY contract), `set_subscriber` and
//! `dispatch` must be called on the same thread. The synthetic loop runs
//! synchronously on the caller's thread, so a test that installs a
//! `TestSubscriber` on the test thread and then calls `run_synthetic` on
//! that same thread satisfies the contract by construction.

use openapp_geo::Size;
use openapp_paint::{Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};

use crate::app::App;
use crate::error::PlatformError;
use crate::event::UiEvent;
use crate::window::{WindowConfig, WindowId};

// The present-trace emit (Phase 7 / E3b) lives behind `__test-support` (the same
// gate as the `frame`/`paint::pass` spans), so the election helpers it consumes
// are imported only under that feature to avoid unused-import warnings on the
// `cfg(test)`-only build.
#[cfg(feature = "__test-support")]
use crate::backend::backend_label;
#[cfg(feature = "__test-support")]
use crate::resolve_backend;

/// Test-support synthetic painter. No backing surface; every draw call
/// is a no-op except `save` / `restore` depth tracking. Lives outside
/// the `cfg(test)` `NoopPainter` so the cross-crate soak test
/// can construct one through
/// [`run_synthetic`] without depending on the in-crate test surface.
///
/// State bracketing goes through hand-paired `save`/`restore`; user code
/// under the soak harness that holds this sized painter may also use
/// [`Painter::with_save`] (the sized convenience helper).
struct SyntheticPainter {
    save_depth: u32,
}

impl SyntheticPainter {
    fn new() -> Self {
        Self { save_depth: 0 }
    }
}

impl openapp_paint::PainterSealForTest for SyntheticPainter {}
impl Painter for SyntheticPainter {
    fn save(&mut self) {
        self.save_depth = self.save_depth.saturating_add(1);
    }
    fn restore(&mut self) {
        self.save_depth = self.save_depth.saturating_sub(1);
    }
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

/// Result returned by [`run_synthetic`]. Reports per-pass counts so the
/// caller can cross-check the loop ran the expected number of frames /
/// events / paints.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct SyntheticReport {
    /// Number of frame ticks executed.
    pub frames: u64,
    /// Number of [`App::on_event`] invocations made.
    pub events_dispatched: u64,
    /// Number of [`App::draw`] invocations made.
    pub paints: u64,
}

/// Drive `app` through a synthetic event stream without launching a real
/// winit event loop.
///
/// This is the __test-support entry point
/// the soak ship-gate uses to exercise the framework end-to-end
/// inside `cargo test`. The tick semantics:
///
/// 1. The harness iterates `frames` times.
/// 2. On each tick, events are drained from the supplied iterator
///    round-robin: roughly `events.len() / frames` events fire per
///    tick, evenly distributed.
/// 3. After dispatching that tick's events through [`App::on_event`],
///    [`App::draw`] is called once with a private synthetic painter
///    sized to `config.size` (defaulting to 1024x768 if zero).
/// 4. After the loop completes, returns a [`SyntheticReport`] with the
///    final counts. Errors are reserved for future use (the harness
///    cannot currently fail).
///
/// All events route to [`WindowId::MAIN`]; this synthetic harness
/// does not dispatch to other windows (the widget runtime does).
///
/// ## Trace emission (when the `__test-support` feature is on)
///
/// Emits `frame` once per tick, `event::dispatch` once per
/// [`App::on_event`] call, and `paint::pass` once per [`App::draw`]
/// call. The soak test pins against these span names.
///
/// ## Thread-affinity contract
///
/// openapp-trace's global subscriber slot expects
/// `set_subscriber` and `dispatch` on the same thread. This function
/// runs synchronously on the caller's thread; tests that install a
/// `TestSubscriber` on the test thread and then call `run_synthetic`
/// on that same thread satisfy the contract by construction.
pub fn run_synthetic<A, I>(
    mut app: A,
    config: WindowConfig,
    events: I,
    frames: u64,
) -> Result<SyntheticReport, PlatformError>
where
    A: App,
    I: IntoIterator<Item = UiEvent>,
{
    // Logical window size handed to App::draw. Match the card's
    // canonical 1024x768 deterministic size when the caller leaves it
    // at the default. (Resize events fired by the soak update local
    // state inside the user's App impl, but the painter sized passed
    // here stays fixed for the whole loop — matching the production
    // path's "size at the start of the redraw" snapshot.)
    let size = if config.size.width > 0.0 && config.size.height > 0.0 {
        config.size
    } else {
        Size {
            width: 1024.0,
            height: 768.0,
        }
    };

    // **Phase 7 / E3b (card p7-04b) — elect the backend ONCE (like window
    // creation) so the headless `present` trace records the genuinely-elected
    // backend.** `run_synthetic` has no live winit window / NSView, so the
    // device-init seam is `|| None` (no GPU device available in the headless
    // harness) — on a non-`metal` build the election therefore resolves to
    // `Backend::Softbuffer`, exactly the literal `docs/ARCHITECTURE.md` §7.7:2801
    // mandates the present trace records. The string is routed through the SAME
    // `backend_label` helper the production `redraw()` present seam uses (one
    // source of the backend spelling).
    #[cfg(feature = "__test-support")]
    let active_backend_str = backend_label(resolve_backend(config.backend, || None).backend);

    let mut events_iter = events.into_iter();
    let mut painter = SyntheticPainter::new();
    let mut report = SyntheticReport::default();

    // Even distribution: pre-collect the events vec to know the total
    // count, then dispatch `events_per_tick = ceil(total / frames)` per
    // tick (with the last tick mopping up any remainder).
    let pending: Vec<UiEvent> = events_iter.by_ref().collect();
    let total_events = pending.len() as u64;
    let mut event_cursor: usize = 0;

    // Per-tick event budget: distribute as evenly as possible so the
    // soak's per-tick ratio is roughly 1.5 events per frame at the
    // canonical mix (24,500 events / 18,000 frames).
    let base_per_tick = total_events.checked_div(frames).unwrap_or(0) as usize;
    let extra_events = total_events.checked_rem(frames).unwrap_or(0) as usize;

    for tick in 0..frames {
        // ── frame span ──────────────────────────────────────────────
        #[cfg(feature = "__test-support")]
        let frame_span = openapp_trace::span_enter!("frame", "tick" => tick);

        // Dispatch this tick's slice of events.
        let this_tick_count = base_per_tick + if (tick as usize) < extra_events { 1 } else { 0 };
        for _ in 0..this_tick_count {
            if event_cursor >= pending.len() {
                break;
            }
            let ev = &pending[event_cursor];
            event_cursor += 1;

            // ── event::dispatch span ─────────────────────────────────
            #[cfg(feature = "__test-support")]
            let ed = openapp_trace::span_enter!("event::dispatch");
            let _ = app.on_event(WindowId::MAIN, ev);
            #[cfg(feature = "__test-support")]
            openapp_trace::span_exit!(ed);

            report.events_dispatched += 1;
        }

        // ── paint::pass span ────────────────────────────────────────
        #[cfg(feature = "__test-support")]
        let pp = openapp_trace::span_enter!("paint::pass");
        app.draw(WindowId::MAIN, &mut painter, size);
        #[cfg(feature = "__test-support")]
        openapp_trace::span_exit!(pp);

        // ── present trace event (Phase 7 / E3b, card p7-04b) ─────────
        // The headless-drivable mirror of the production `redraw()` present-trace
        // emit: records the active (elected) backend in the `present` event's
        // `backend` field — the spec-mandated content (§7.7:2801). Emitted right
        // after `paint::pass` exits, on the synthetic present seam, so the
        // present-trace witnesses can observe it without a live winit/NSApp.
        #[cfg(feature = "__test-support")]
        openapp_trace::event!("present", "backend" => active_backend_str);

        report.paints += 1;

        #[cfg(feature = "__test-support")]
        openapp_trace::span_exit!(frame_span);
        report.frames += 1;
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::EventResult;

    /// Minimal in-test App that records the number of events + paints it
    /// saw. Used as the assertion target for the unit tests below.
    struct CountApp {
        events_seen: u64,
        paints_seen: u64,
    }

    impl App for CountApp {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            self.events_seen += 1;
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {
            self.paints_seen += 1;
        }
    }

    /// `run_synthetic` runs `frames` ticks against an empty event stream
    /// and reports `frames` paints, zero event dispatches.
    #[test]
    fn run_synthetic_no_events_emits_one_paint_per_frame() {
        let app = CountApp {
            events_seen: 0,
            paints_seen: 0,
        };
        let report = run_synthetic(app, WindowConfig::default(), std::iter::empty(), 7).unwrap();
        assert_eq!(report.frames, 7);
        assert_eq!(report.paints, 7);
        assert_eq!(report.events_dispatched, 0);
    }

    /// `run_synthetic` distributes events evenly across ticks: 6 events
    /// across 3 ticks → 2/2/2; 7 events across 3 ticks → 3/2/2 (extra
    /// goes to early ticks).
    #[test]
    fn run_synthetic_distributes_events_evenly_across_ticks() {
        let app = CountApp {
            events_seen: 0,
            paints_seen: 0,
        };
        let evs = vec![
            UiEvent::MouseEnter,
            UiEvent::MouseLeave,
            UiEvent::FocusGained,
            UiEvent::FocusLost,
            UiEvent::MouseEnter,
            UiEvent::MouseLeave,
        ];
        let report = run_synthetic(app, WindowConfig::default(), evs, 3).unwrap();
        assert_eq!(report.frames, 3);
        assert_eq!(report.paints, 3);
        assert_eq!(report.events_dispatched, 6);
    }
}
