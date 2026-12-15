//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  p7h cov4 — platform CONFIG + SYNTHETIC-DRIVER coverage (production        ║
//! ║  symbols). Closes the headless-testable gaps Wave-1 flagged as coverage    ║
//! ║  theater on the Phase-7 platform surface.                                   ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! ## Why this file exists (the gap)
//!
//! Two genuinely-uncovered headless-reachable surfaces survived the prior
//! "green" Phase-7 platform suite:
//!
//!  1. **`WindowConfig::backend` round-trip.** The in-crate
//!     `window_config_builder_sets_fields` (window.rs) exercises every builder
//!     EXCEPT `.backend(..)`, and never asserts the `backend` field — so the D2
//!     default (`Backend::Auto`) and the `.backend(..)` setter were untested at
//!     the field level. Mutating the default flip (`Auto` → `Softbuffer`) or the
//!     setter (drop the assignment) survived. This file pins all of it on the
//!     PRODUCTION `openapp_platform::WindowConfig` + `openapp_platform::Backend`,
//!     including a Clone/Debug round-trip.
//!
//!  2. **`run_synthetic` with a NON-default `config.backend`.** Every existing
//!     present-trace witness drives `run_synthetic(WindowConfig::default(), ..)`
//!     (i.e. `Backend::Auto`), so the production line
//!     `resolve_backend(config.backend, || None)` inside `run_synthetic`
//!     (run_synthetic.rs) was only ever fed `Auto`. The explicit-`Softbuffer`,
//!     explicit-`Metal`, and explicit-`Vulkan` arms — and the per-arm `log::warn`
//!     / `fell_back` degrade behavior they drive — were uncovered through the
//!     harness. This file feeds each non-default backend through the REAL
//!     `run_synthetic` and observes BOTH the `present`-trace backend label AND
//!     the genuine `log::warn` records the election emits inside the harness.
//!
//! ## Production symbols bound (NOT local copies)
//!
//!  - `openapp_platform::WindowConfig` (the real struct + `.backend(..)` builder +
//!    `Default`), `openapp_platform::Backend` (the real enum + D2 default).
//!  - `openapp_platform::run_synthetic::run_synthetic` (the real synthetic frame
//!    driver — the SAME __test-support entry the Phase-0 soak + the present-trace
//!    witness drive), which internally calls the PRODUCTION
//!    `openapp_platform::resolve_backend` + `backend_label` on `config.backend`.
//!  - The `present` trace event the production harness emits, captured through a
//!    spy `Subscriber` (the `TestSubscriber`-equivalent, mirroring the sibling
//!    `p7_e3_present_trace_records_active_backend.rs`).
//!  - The REAL `log::warn` the production election emits on the GPU-degrade arms,
//!    captured through a `log::Log` sink (mirroring
//!    `seam_p7h_election_device_iff_metal_totality.rs`).
//!
//! ## D6 headless honesty
//!
//! `run_synthetic` has NO live winit window / MTLDevice, so its device-init seam
//! is hard-wired `|| None`. On this headless / non-`gpu-metal` build EVERY arm
//! therefore resolves to `Backend::Softbuffer` (label `"softbuffer"`) — that is
//! the honest headless-reachable observable for the present trace. The arm-DISTINCT
//! behavior (an explicit `Metal`/`Vulkan` request emits a degrade `log::warn`;
//! `Softbuffer`/`Auto` emit none) IS observable headless and is what distinguishes
//! the non-default arms — so the warn-count assertions are the load-bearing,
//! arm-distinguishing checks. The on-screen Metal `present()` itself stays the
//! named live-Mac gate, never faked here.
//!
//! ## Mutation-catch (proven by-hand, reverted)
//!
//!  - `WindowConfig::default().backend = Auto → Softbuffer` (the D2 default-flip
//!    mutation) → `default_backend_is_auto` REDs.
//!  - `WindowConfig::backend(..)` setter no-op'd → `backend_setter_round_trips`
//!    + `backend_field_survives_clone_and_debug` RED.
//!  - `run_synthetic` hardcodes `resolve_backend(Backend::Auto, ..)` instead of
//!    `config.backend` (drops the config passthrough) → the explicit-Metal /
//!    explicit-Vulkan warn-count assertions RED (the warn vanishes), while
//!    explicit-Softbuffer / Auto stay green — the exact arm-distinguishing
//!    coverage this file adds.
//!
//! ## How to run (__test-support; the metal feature is NOT required)
//!
//! ```text
//! cargo test -p openapp-platform --features __test-support \
//!     --test seam_p7h_config_synthetic_coverage
//! ```

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};
use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, Backend, EventResult, UiEvent, WindowConfig, WindowId};
use openapp_trace::{clear_subscriber, set_subscriber, FieldValue, Subscriber, Trace};

// ═════════════════════════════════════════════════════════════════════════════
//  PART 1 — WindowConfig::backend round-trip on the PRODUCTION type.
//  (Feature-agnostic surface; lives in this test-support-gated file alongside the
//  run_synthetic coverage so the platform Phase-7 config gaps sit together.)
// ═════════════════════════════════════════════════════════════════════════════

/// The D2 default flip: a zero-config `WindowConfig` requests `Backend::Auto`
/// (the GPU hot path on macOS). Pins the PRODUCTION `WindowConfig::default()`
/// `backend` field — the existing `window_config_builder_sets_fields` never reads
/// it. Mutating the default (`Auto → Softbuffer`) REDs this.
#[test]
fn default_backend_is_auto() {
    let cfg = WindowConfig::default();
    assert_eq!(
        cfg.backend,
        Backend::Auto,
        "WindowConfig::default().backend must be Backend::Auto (the D2 default \
         flip — a zero-config window gets the GPU path by default). Got {:?}.",
        cfg.backend
    );
}

/// The `.backend(..)` builder sets the field — including the documented CPU
/// opt-out (`Backend::Softbuffer`) and every other variant. Pins the real setter
/// on the real type; the existing builder test omits this builder entirely.
#[test]
fn backend_setter_round_trips() {
    for requested in [
        Backend::Softbuffer,
        Backend::Metal,
        Backend::Vulkan,
        Backend::Auto,
    ] {
        let cfg = WindowConfig::default().backend(requested);
        assert_eq!(
            cfg.backend, requested,
            "WindowConfig::default().backend({requested:?}).backend must equal \
             {requested:?} (the setter must assign the field). Got {:?}.",
            cfg.backend
        );
    }
}

/// The CPU opt-out documented on `WindowConfig::backend` — forcing
/// `Backend::Softbuffer` — overrides the `Auto` default. Pins the exact public
/// usage the rustdoc advertises.
#[test]
fn backend_setter_overrides_the_auto_default() {
    let cfg = WindowConfig::default().backend(Backend::Softbuffer);
    assert_eq!(cfg.backend, Backend::Softbuffer);
    // And it does NOT silently revert to the default.
    assert_ne!(cfg.backend, WindowConfig::default().backend);
}

/// The `backend` field survives a `Clone` and is rendered by the derived `Debug`
/// (the struct is `#[derive(Clone, Debug)]`). A Clone that dropped the field, or
/// a Debug that omitted it, would be caught here on the production type.
#[test]
fn backend_field_survives_clone_and_debug() {
    let cfg = WindowConfig::default().backend(Backend::Metal);
    let cloned = cfg.clone();
    assert_eq!(
        cloned.backend, cfg.backend,
        "Clone must preserve the backend field; got {:?} vs {:?}.",
        cloned.backend, cfg.backend
    );
    assert_eq!(cloned.backend, Backend::Metal);

    // Debug round-trip: the field is rendered (the enum's own derived Debug
    // spells the variant), so the struct Debug contains it.
    let dbg = format!("{cfg:?}");
    assert!(
        dbg.contains("Metal"),
        "WindowConfig Debug must render the backend field (got: {dbg:?})."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  PART 2 — run_synthetic with a NON-default config.backend.
//
//  The harness elects the backend ONCE via the PRODUCTION resolve_backend on
//  config.backend (device-init seam = || None, the headless stand-in). Two
//  band-aid-immune observables:
//    (a) the `present` trace's `backend` label  — captured by a spy Subscriber;
//    (b) the genuine `log::warn` records the election emits on the GPU-degrade
//        arms — captured by a log::Log sink.
//  (a) proves config.backend flowed through resolve_backend → backend_label into
//  the present seam; (b) is the arm-DISTINGUISHING observable (explicit Metal /
//  Vulkan degrade-with-warn vs Softbuffer / Auto no-warn).
// ═════════════════════════════════════════════════════════════════════════════

/// Recorded-trace spy capturing the `backend` field of every `present` event.
/// (Mirrors `p7_e3_present_trace_records_active_backend.rs::PresentSpy`.)
struct PresentSpy {
    backends: Arc<Mutex<Vec<Option<String>>>>,
}

impl Subscriber for PresentSpy {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { name, fields, .. } = trace {
            if name == "present" {
                let backend = fields.iter().find_map(|(k, v)| {
                    if *k == "backend" {
                        match v {
                            FieldValue::Str(s) => Some((*s).to_string()),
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

/// Minimal paintable App — the present-trace emit lives on the harness present
/// seam, not in `draw`, so this App only has to be paintable.
struct NoopApp;

impl App for NoopApp {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
}

// ── log::warn capture sink (one set_boxed_logger per process; this binary owns
//    the slot). The election emits exactly one warn per GPU-degrade arm. ───────

#[derive(Clone, Debug)]
struct CapturedRecord {
    level: Level,
    message: String,
}

struct CapturingLog;

static CAPTURED: OnceLock<Mutex<Vec<CapturedRecord>>> = OnceLock::new();

fn captured() -> &'static Mutex<Vec<CapturedRecord>> {
    CAPTURED.get_or_init(|| Mutex::new(Vec::new()))
}

impl Log for CapturingLog {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }
    fn log(&self, record: &Record) {
        captured()
            .lock()
            .expect("capture lock")
            .push(CapturedRecord {
                level: record.level(),
                message: format!("{}", record.args()),
            });
    }
    fn flush(&self) {}
}

fn install_capture_sink_once() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let _ = log::set_boxed_logger(Box::new(CapturingLog));
        log::set_max_level(LevelFilter::Trace);
    });
}

/// Serialize EVERY test that drives `run_synthetic` and/or touches the
/// process-global trace subscriber slot. Two reasons:
///   1. The warn-counting tests share the ONE process-global `log` capture sink —
///      a parallel run must not interleave one election's warns into another's
///      snapshot window.
///   2. `openapp-trace`'s subscriber slot is pinned to the FIRST thread that
///      touches it and asserts single-thread access on every dispatch (ARCH
///      §15.2). The present-capture test installs a spy → every concurrent
///      `run_synthetic` would then dispatch its `frame`/`paint::pass`/`present`
///      spans against that spy from a DIFFERENT test-harness thread and panic.
///      Holding this one guard makes all subscriber-installed windows mutually
///      exclusive with all `run_synthetic` calls, so the contract holds under any
///      thread count / ordering.
fn synthetic_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

fn warn_records() -> Vec<CapturedRecord> {
    captured()
        .lock()
        .expect("capture lock")
        .iter()
        .filter(|r| r.level == Level::Warn)
        .cloned()
        .collect()
}

/// Install the present spy on THIS thread, drive `run_synthetic` with the given
/// `config.backend`, return the captured `present` backend labels, then CLEAR the
/// subscriber so the slot is empty again (so a sibling test's `run_synthetic`
/// short-circuits via `is_active() == false` and never dispatches against our spy
/// from another thread). Thread affinity (Q27 / ARCH §15.2): `set_subscriber` +
/// the synchronous `run_synthetic` + `clear_subscriber` all run on the same (test)
/// thread by construction. The caller MUST hold `synthetic_guard()` so no
/// concurrent `run_synthetic` dispatches against our installed spy.
fn drive_and_capture_present(requested: Backend, frames: u64) -> Vec<Option<String>> {
    let backends = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let _prev = set_subscriber(Box::new(PresentSpy {
        backends: backends.clone(),
    }));
    let report = run_synthetic(
        NoopApp,
        WindowConfig::default().backend(requested),
        std::iter::empty(),
        frames,
    )
    .expect("run_synthetic should drive the present seam without error");
    assert_eq!(
        report.frames, frames,
        "harness sanity: run_synthetic must run {frames} frames (got {}).",
        report.frames
    );
    let captured = backends.lock().expect("PresentSpy mutex poisoned").clone();
    // Clear the slot (drop our spy) on this same thread so the slot is inactive
    // for every other test.
    let _ = clear_subscriber();
    captured
}

/// Headless `run_synthetic` elects through the device-init `|| None` seam, so the
/// `present` trace ALWAYS records `"softbuffer"` regardless of the requested
/// non-default backend. This asserts the present-trace passthrough for each
/// non-default `config.backend` — proving `config.backend` flows through the
/// production `resolve_backend` + `backend_label` into the present seam (the
/// per-arm degrade DISTINCTION is the warn-count test below).
#[test]
fn run_synthetic_present_trace_passthrough_for_every_requested_backend() {
    let _g = synthetic_guard();
    const FRAMES: u64 = 3;
    for requested in [
        Backend::Softbuffer,
        Backend::Metal,
        Backend::Vulkan,
        Backend::Auto,
    ] {
        let labels = drive_and_capture_present(requested, FRAMES);
        assert_eq!(
            labels.len() as u64,
            FRAMES,
            "run_synthetic must emit one `present` event per frame for \
             config.backend={requested:?} (got {} over {FRAMES} frames).",
            labels.len()
        );
        for (i, label) in labels.iter().enumerate() {
            let value = label.as_deref().unwrap_or_else(|| {
                panic!("present event #{i} (requested={requested:?}) has no backend field")
            });
            // Headless device-init = || None ⇒ every arm resolves to softbuffer.
            assert_eq!(
                value, "softbuffer",
                "headless run_synthetic (device-init || None) must resolve \
                 config.backend={requested:?} to the softbuffer present label \
                 (no live GPU in the harness). Got {value:?}."
            );
        }
    }
}

/// **The arm-DISTINGUISHING coverage.** An explicit `Backend::Metal` request fed
/// through `run_synthetic`'s `resolve_backend(config.backend, || None)` is an
/// un-honorable GPU request (no device headless) → the election emits EXACTLY ONE
/// degrade `log::warn` naming metal + softbuffer. This is the observable that
/// distinguishes the non-default explicit-Metal arm from the default `Auto` arm
/// (which warns ZERO). A `run_synthetic` that ignored `config.backend` (hardcoded
/// `Auto`) would emit no warn → RED.
#[test]
fn run_synthetic_explicit_metal_emits_exactly_one_degrade_warn() {
    let _g = synthetic_guard();
    install_capture_sink_once();
    captured().lock().expect("capture lock").clear();

    let report = run_synthetic(
        NoopApp,
        WindowConfig::default().backend(Backend::Metal),
        std::iter::empty(),
        4,
    )
    .expect("run_synthetic must drive without error");
    assert_eq!(report.frames, 4);

    let warns = warn_records();
    assert_eq!(
        warns.len(),
        1,
        "run_synthetic with config.backend=Metal (headless device-init || None) \
         must emit EXACTLY ONE degrade log::warn from the election — the backend \
         is elected ONCE at the start of the harness loop, not per-frame. \
         Captured warns: {warns:?}."
    );
    let msg = warns[0].message.to_ascii_lowercase();
    assert!(
        msg.contains("metal") && msg.contains("softbuffer"),
        "the degrade warn must name the un-honorable backend ('metal') and the \
         fallback ('softbuffer'). Got: {:?}.",
        warns[0].message
    );
}

/// An explicit `Backend::Vulkan` request through `run_synthetic` likewise degrades
/// on EVERY host → EXACTLY ONE warn naming vulkan + softbuffer: on macOS Vulkan is
/// not the native GPU backend (no present path — ruling R13), and on
/// Windows/Linux `run_synthetic`'s device-init is `|| None` (no live GPU in the
/// harness), so the native request fails init. (This slot pinned the retired
/// `D3D12` variant before plat-16a.) Proves `config.backend == Vulkan` reaches
/// the election via run_synthetic.
#[test]
fn run_synthetic_explicit_vulkan_emits_exactly_one_degrade_warn() {
    let _g = synthetic_guard();
    install_capture_sink_once();
    captured().lock().expect("capture lock").clear();

    let report = run_synthetic(
        NoopApp,
        WindowConfig::default().backend(Backend::Vulkan),
        std::iter::empty(),
        2,
    )
    .expect("run_synthetic must drive without error");
    assert_eq!(report.frames, 2);

    let warns = warn_records();
    assert_eq!(
        warns.len(),
        1,
        "run_synthetic with config.backend=Vulkan must emit EXACTLY ONE degrade \
         log::warn (foreign backend on macOS; `|| None` device-init elsewhere). Captured \
         warns: {warns:?}."
    );
    let msg = warns[0].message.to_ascii_lowercase();
    assert!(
        msg.contains("vulkan") && msg.contains("softbuffer"),
        "the Vulkan degrade warn must name 'vulkan' and 'softbuffer'. Got: {:?}.",
        warns[0].message
    );
}

/// Explicit `Backend::Softbuffer` is the user's own choice — NOT a degrade — so
/// `run_synthetic` must emit ZERO warns for it. And the default `Backend::Auto`
/// (no device headless) picks the best AVAILABLE backend (softbuffer) — also NOT
/// a forced degrade — ZERO warns. These are the no-warn arms that the explicit
/// GPU arms above contrast against; together they pin the per-arm warn
/// DISCIPLINE (1 warn iff an explicit un-honorable GPU request).
#[test]
fn run_synthetic_softbuffer_and_auto_emit_no_degrade_warn() {
    let _g = synthetic_guard();
    install_capture_sink_once();

    for requested in [Backend::Softbuffer, Backend::Auto] {
        captured().lock().expect("capture lock").clear();
        let report = run_synthetic(
            NoopApp,
            WindowConfig::default().backend(requested),
            std::iter::empty(),
            3,
        )
        .expect("run_synthetic must drive without error");
        assert_eq!(report.frames, 3);

        let warns = warn_records();
        assert!(
            warns.is_empty(),
            "run_synthetic with config.backend={requested:?} must emit ZERO \
             degrade warns — it is not a forced degrade from an explicit GPU \
             request (Softbuffer is the user's choice; Auto picks the best \
             available backend). Captured warns: {warns:?}."
        );
    }
}
