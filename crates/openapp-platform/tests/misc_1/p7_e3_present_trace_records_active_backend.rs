//! p7_e3_present_trace_records_active_backend.rs
//!
//! ┌─────────────────────────────────────────────────────────────────────┐
//! │ //! INTENTIONAL RED — EXPECTED TO FAIL until phase7 card E3           │
//! │ (backend election + GPU-init-failure fallback + present-trace).       │
//! └─────────────────────────────────────────────────────────────────────┘
//!
//! ## Entry / card
//!
//! Phase 7 — Metal GPU Backend (default-on). Entry **E1** (`MetalSkiaPainter`
//! core) — but the band-aid-immune *behavioral* observable for the present
//! seam is owned by entry **E3** (the `present` trace records the active
//! backend; ENTRIES.md:128–143). Registry pointer:
//! `docs/build/phase7-MetalGPU/INDEX.md`.
//!
//! ## D6 witness kind
//!
//! **Kind-2 — behavioral RED on pure logic / spec-mandated trace.** Per D6
//! (ENTRIES.md:54–71) an on-screen Metal `present()` cannot be witnessed
//! headless, BUT "the `present` trace records the active backend" is
//! explicitly listed as one of the three strongest headless-testable
//! behaviors (ENTRIES.md:63–64; E3 witness-targets ENTRIES.md:137–139).
//! This is AP#15-legal as a trace observable ONLY because the **spec
//! mandates the trace content itself** (the `backend` field == the elected
//! backend string) — it is NOT a return-value / NextWake / trace-as-proxy.
//! See the binding doctrine carve-out in
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("A trace event is a valid
//! observable ONLY when the SPEC mandates the trace content itself, e.g. E3
//! 'present records the active backend'").
//!
//! ## The observable it asserts (band-aid-immune)
//!
//! Driving a frame through the production-reachable present-seam frame
//! driver (`openapp_platform::run_synthetic::run_synthetic` — the same
//! __test-support entry point the Phase-0 soak ship-gate drives, whose paint
//! loop is where E3's present-trace emit lands) MUST record at least one
//! `present` trace **event** whose `backend` field is a NON-EMPTY string
//! equal to a legitimate backend identifier (`"softbuffer"` or `"metal"`).
//!
//! Observed via a recorded-trace spy `Subscriber` (the
//! `TestSubscriber`-equivalent — a custom `Subscriber` that owns the
//! captured `present` records; `openapp_trace::TestSubscriber` itself needs
//! the `openapp-trace/testing` feature, which `openapp-platform`'s
//! `__test-support` feature does not activate, so this witness records the
//! same `Trace::Event { name, fields, .. }` payload through the in-file
//! `PresentSpy` exactly as `TestSubscriber` would into `TraceRecord.fields`).
//!
//! ## Why it is RED today (RIGHT-REASON RED)
//!
//! There is **no `present` trace event anywhere in the tree** on `f69f518bc`.
//! A whole-tree grep for a `present` span/event or a `backend` trace field
//! over `crates/openapp-platform/src` + `crates/openapp-paint/src` returns
//! ZERO emit sites. The only `backend: "softbuffer"` / `backend: "winit"`
//! literals in `app.rs` are **`PlatformError` struct fields**
//! (`crates/openapp-platform/src/app.rs:842` softbuffer::Context::new error,
//! `:1559` the monitor-swap `name_monitor_swap_failure` PlatformError) — NOT
//! trace events. `run_synthetic` (crates/openapp-platform/src/run_synthetic.rs:208–243)
//! emits only `frame` / `event::dispatch` / `paint::pass` spans; it has no
//! `present` emit. So the spy captures ZERO `present` events and the
//! assertion fails at the genuine downstream check — not at a compile /
//! setup / proxy error.
//!
//! ## The production mechanism it greens on
//!
//! E3 (ENTRIES.md:128–143): add a `present` trace **event** carrying a
//! `backend` field on the redraw/present path that records the **active
//! (elected) backend** — `Auto` resolves to `"metal"` on macOS,
//! `"softbuffer"` on the fallback / non-macOS path. The emit must reach the
//! `run_synthetic` paint loop (the headless-drivable present seam) so this
//! witness can observe it, mirroring how the existing `paint::pass` span is
//! emitted there.
//!
//! ## AP#18 revert-replay
//!
//! Once E3 lands, reverting the `present` trace-emit (removing the
//! `event!("present", "backend" => ...)` line on the present path) deletes
//! the `present` event → the spy captures zero again → this test re-REDs.
//! The witness therefore tracks the wiring, not its shadow.
//!
//! ## DO NOT delete / DO NOT #[ignore] / DO NOT weaken
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point"): this file is committed UN-`#[ignore]`'d and STAYS RED until the
//! phase-7 E3 execution card lands the real present-trace wiring. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken / invert its
//! assertions. Flip it GREEN ONLY by landing the production present-trace
//! emit the E3 card specifies.
//!
//! ## How to run (__test-support is required; the metal feature is NOT)
//!
//! The present-seam frame driver (`run_synthetic`) and the `openapp_trace`
//! optional dep are gated behind `openapp-platform`'s `__test-support`
//! feature (lib.rs:58–59, Cargo.toml:260). This is the SAME gate the
//! sibling `seam_lifecycle_live_dpi_change_repaints.rs` uses
//! (`#![cfg(feature = "__test-support")]`). Run with:
//!
//! ```text
//! cargo test -p openapp-platform --features __test-support \
//!     --test p7_e3_present_trace_records_active_backend
//! ```
//!
//! Phase-7 planning witnesses do NOT enable the `metal` feature — they
//! assert the ABSENCE of Metal wiring (D7 note, ENTRIES.md:79–81). The
//! elected backend on this non-`metal` build is `"softbuffer"`; the witness
//! accepts EITHER legitimate backend string so it does not bake in a
//! pre-Metal default (it greens the moment E3 records *any* real elected
//! backend on the present seam).

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};
use openapp_trace::{set_subscriber, FieldValue, Subscriber, Trace};

/// The legitimate backend identifiers the present trace may record. The
/// spec (E3) mandates the `present` event's `backend` field equals the
/// elected backend; on a non-`metal` build that is `"softbuffer"`, on a
/// macOS `metal` build it is `"metal"`. The witness accepts EITHER so it
/// pins "records a *real* elected backend" without baking in the pre-Metal
/// default — the band-aid a maker would otherwise reach for (emitting an
/// empty / placeholder backend string) is rejected by both the
/// non-emptiness and the membership check.
const LEGIT_BACKENDS: &[&str] = &["softbuffer", "metal"];

/// Recorded-trace spy. The `TestSubscriber`-equivalent: it owns the
/// captured `present` records (name + the `backend` field value), exactly
/// the `TraceRecord.fields` surface `openapp_trace::TestSubscriber` would
/// expose — but without requiring `openapp-trace/testing`, which
/// `openapp-platform`'s `__test-support` feature does not activate.
///
/// Captures the `backend` field value of every `Trace::Event` named
/// `"present"`. Stores `Option<String>` so a `present` event emitted with
/// NO `backend` field (a partial band-aid) is still observable as a captured
/// record with `None`, and the assertion can distinguish "no present event"
/// from "present event without a backend field".
struct PresentSpy {
    /// One entry per captured `present` event: the value of its `backend`
    /// field if present, else `None`.
    backends: Arc<Mutex<Vec<Option<String>>>>,
}

impl Subscriber for PresentSpy {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { name, fields, .. } = trace {
            if name == "present" {
                // Pull the `backend` field's string value (owned copy — the
                // borrowed slice lives on the emitter's stack).
                let backend = fields.iter().find_map(|(k, v)| {
                    if *k == "backend" {
                        match v {
                            FieldValue::Str(s) => Some((*s).to_string()),
                            // A non-Str backend field is a malformed emit;
                            // capture it as a present-without-string-backend
                            // so the assertion below fails loudly rather than
                            // silently treating it as absent.
                            other => Some(format!("<non-str: {other:?}>")),
                        }
                    } else {
                        None
                    }
                });
                self.backends
                    .lock()
                    .expect("PresentSpy mutex poisoned")
                    .push(backend);
            }
        }
    }
}

/// Minimal `App` impl. Drives a light save/clip/restore each frame so the
/// production paint dispatch is exercised; the present-trace emit E3 adds is
/// on the present seam (run_synthetic's paint loop), not in `draw`, so this
/// App does nothing special — it only has to be paintable.
struct PresentApp;

impl App for PresentApp {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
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

/// **INTENTIONAL RED until phase7 E3.** Driving a frame through the
/// production present seam must record a `present` trace event whose
/// `backend` field == the elected backend string.
///
/// Thread-affinity (Q27 / openapp-trace SAFETY contract): `set_subscriber`
/// and every subsequent `dispatch` run on the same thread. `run_synthetic`
/// runs synchronously on the caller's thread, so installing the spy here and
/// driving the loop here satisfies the contract by construction (mirrors the
/// Phase-0 soak's pattern in `tests/p0_14_phase0_soak.rs`). This crate's
/// integration tests do NOT funnel through an `on_main` singleton worker for
/// this path because the trace subscriber slot + `run_synthetic` are both
/// single-thread-by-construction here (no winit / NSApp main-thread pin is
/// touched), matching the sibling `seam_lifecycle_live_dpi_change_repaints`
/// test which also drives `run_synthetic` directly on the test thread.
#[test]
fn present_seam_records_a_present_trace_event_carrying_the_active_backend() {
    let backends = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let spy = PresentSpy {
        backends: backends.clone(),
    };
    // Install the recorded-trace spy on THIS thread; restore is not needed
    // for the assertion, but we keep the prior slot so a sibling test in the
    // same binary is not left observing our spy.
    let _prev = set_subscriber(Box::new(spy));

    // Drive >1 frame through the production present seam. Several frames so a
    // per-frame present emit is observed deterministically (the present trace
    // is a per-frame event, like `paint::pass`).
    const FRAMES: u64 = 4;
    let report = run_synthetic(
        PresentApp,
        WindowConfig::default(),
        std::iter::empty(),
        FRAMES,
    )
    .expect("run_synthetic should drive the present seam without error");
    assert_eq!(
        report.frames, FRAMES,
        "harness sanity: run_synthetic must have run {FRAMES} frames (got {})",
        report.frames
    );

    let captured = backends.lock().expect("PresentSpy mutex poisoned").clone();

    // ── DOWNSTREAM ASSERTION 1: at least one `present` event was recorded.
    //    RED today: `run_synthetic` emits no `present` event (only frame /
    //    event::dispatch / paint::pass), so `captured` is empty. ───────────
    assert!(
        !captured.is_empty(),
        "no `present` trace event recorded over {FRAMES} frames — E3's \
         present-trace emit (a `present` event carrying a `backend` field on \
         the present seam) is NOT wired yet. Gap: no `present` emit exists in \
         crates/openapp-platform/src/run_synthetic.rs (only frame / \
         event::dispatch / paint::pass spans) nor anywhere in \
         crates/openapp-platform/src or crates/openapp-paint/src. \
         EXPECTED RED until phase7 E3."
    );

    // ── DOWNSTREAM ASSERTION 2 (band-aid-immune content): EVERY captured
    //    `present` event carries a NON-EMPTY `backend` field equal to a
    //    legitimate elected-backend string. Rejects the band-aids: a
    //    `present` event without a `backend` field (None), an empty backend
    //    string, a non-Str backend, or a garbage backend identifier. ───────
    for (i, backend) in captured.iter().enumerate() {
        let value = backend.as_deref().unwrap_or_else(|| {
            panic!(
                "`present` event #{i} recorded WITHOUT a `backend` field — E3 \
                 mandates the present trace records the active backend. \
                 EXPECTED RED until phase7 E3."
            )
        });
        assert!(
            !value.is_empty(),
            "`present` event #{i} has an EMPTY `backend` field — the present \
             trace must record the active (elected) backend string, not a \
             placeholder. EXPECTED RED until phase7 E3."
        );
        assert!(
            LEGIT_BACKENDS.contains(&value),
            "`present` event #{i} recorded backend = {value:?}, which is not a \
             legitimate elected backend ({LEGIT_BACKENDS:?}). The present trace \
             must record the genuinely-elected backend. EXPECTED RED until \
             phase7 E3."
        );
    }
}
