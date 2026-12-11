//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  p7h-03 (P3) — election device-iff-GPU invariant + foreign-backend degrade- ║
//! ║  with-warn + totality proptest. REGRESSION GATE (band-aid-immune, AP#18).  ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! ## The latent defect this pins (p7h-03)
//!
//! `resolve_backend`'s `Backend::Metal | Backend::D3D12` init-`Some` arm
//! (`crates/openapp-platform/src/backend.rs`) returned `device: Some(_)` for BOTH
//! a Metal AND a D3D12 request, with NO `log::warn` — directly violating the
//! documented device-iff-Metal invariant (`backend.rs:76/88`: "`device` is `Some`
//! iff the elected backend is `Backend::Metal`"). Concretely, on the pre-fix tree:
//!
//! ```ignore
//! resolve_backend(Backend::D3D12, || Some(DeviceHandle::default()))
//!   == ResolvedBackend { backend: D3D12, device: Some(_), fell_back: false }
//! ```
//!
//! That is wrong on three counts at once:
//!   1. `device.is_some()` with `backend != Metal` — the invariant break.
//!   2. `fell_back == false` — election reports SUCCESS for a backend the runtime
//!      cannot honor. Phase 7's `build_window_backend` gates the GPU path on
//!      `== Backend::Metal`, so an explicit D3D12 request would then silently
//!      degrade to softbuffer at build time with NO warn — a degraded GPU hidden
//!      from the operator.
//!   3. NO `log::warn` — the §7.7:2807 "with one log::warn" contract is skipped.
//!
//! D3D12 is **forward-compat-only** in Phase 7 (no live build arm; the `Auto` arm
//! never elects it). The correct behavior for an explicit, un-honorable GPU
//! request is the SAME transparent degrade an un-honorable explicit Metal request
//! gets: `{ Softbuffer, device: None, fell_back: true }` + EXACTLY ONE `log::warn`,
//! which preserves device-iff-Metal.
//!
//! ## plat-16a (ruling R13, 2026-09-15) — the invariant, generalised
//!
//! `Backend::D3D12` is RETIRED (the Windows GPU backend is Vulkan, shared with
//! Linux). The rule it obeyed — *an explicit GPU request the platform has no
//! present path for degrades with one warn* — is now the general election rule:
//! each platform has ONE native GPU backend (`native_gpu_backend`: Metal on macOS,
//! Vulkan on Windows/Linux), and the invariant is **device-iff-GPU**, precisely
//! `device.is_some() ⇔ backend == native_gpu_backend(platform)`. The platform is
//! INJECTED (`resolve_backend_for`), so the unit arm and the totality proptest
//! below drive every platform's arms from any host. The defect history above is
//! kept verbatim: the `(foreign GPU backend, Some)` case is the same break.
//!
//! ## Production symbol — NOT a local copy
//!
//! Every assertion below drives the PRODUCTION `openapp_platform::resolve_backend`
//! (re-exported from `crates/openapp-platform/src/backend.rs`) and observes the
//! REAL returned `ResolvedBackend` struct fields + the REAL emitted `log::warn`
//! record via a `log::Log` capture sink. There is NO re-implementation of the
//! election math here — mutating the production fn changes what these tests see
//! (AP#18 holds).
//!
//! ## Feature-agnostic — run un-gated
//!
//! `resolve_backend` is pure election logic (no `MTLDevice`, no winit, no
//! main-thread-pinned runtime — the device-init is an injected closure). It needs
//! no `gpu-metal` / `__test-support` feature, so this file is NOT `cfg`-gated and
//! runs on the default build:
//!
//! ```text
//! cargo test -p openapp-platform --test seam_p7h_election_device_iff_metal_totality
//! ```

#![forbid(unsafe_code)]

use std::sync::{Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};
use openapp_geo::Platform;
use openapp_platform::{
    native_gpu_backend, resolve_backend_for, Backend, DeviceHandle, ResolvedBackend,
};
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────────────
// A real `log::Log` capture sink — the band-aid-immune warn spy. `log` permits
// exactly one `set_boxed_logger` per process; THIS binary owns that one slot.
// Records accumulate process-wide; the asserting test drains + filters to the
// warn it cares about. (`proptest` re-runs `resolve_backend` thousands of times
// and would flood the sink, so only the focused unit test installs/reads it; the
// proptest never touches the sink.)
// ─────────────────────────────────────────────────────────────────────────────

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
    fn enabled(&self, _metadata: &Metadata) -> bool {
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

fn snapshot() -> Vec<CapturedRecord> {
    captured().lock().expect("capture lock").clone()
}

fn ok_device() -> Option<DeviceHandle> {
    Some(DeviceHandle::default())
}

// ═════════════════════════════════════════════════════════════════════════════
// UNIT — an explicit FOREIGN GPU backend with a "succeeding" device-init must
//   DEGRADE, not honor. Pins the exact p7h-03 defect shape for every platform:
//   (Vulkan on macOS, Some) and (Metal on Windows/Linux, Some). The broken shape
//   is { foreign, Some, false } + zero warns; correct is { Softbuffer, None,
//   true } + EXACTLY ONE warn naming the backend and the fallback — and the
//   device-init seam is never even consulted (there is no present path to init).
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn explicit_foreign_gpu_backend_degrades_with_one_warn_preserving_device_iff_gpu() {
    install_capture_sink_once();

    for (platform, foreign, name) in [
        (Platform::MacOs, Backend::Vulkan, "vulkan"),
        (Platform::Windows, Backend::Metal, "metal"),
        (Platform::Linux, Backend::Metal, "metal"),
    ] {
        // Scope the warn count to THIS election (this binary's only
        // sink-touching test).
        captured().lock().expect("capture lock").clear();

        let init_called = std::cell::Cell::new(false);
        let resolved: ResolvedBackend = resolve_backend_for(platform, foreign, || {
            init_called.set(true);
            ok_device()
        });

        assert_eq!(
            resolved.backend,
            Backend::Softbuffer,
            "resolve_backend_for({platform:?}, {foreign:?}, || Some(device)).backend \
             must be Backend::Softbuffer — {foreign:?} has no present path on \
             {platform:?}, so an explicit request must transparently degrade. \
             Returning {foreign:?} reports a backend the runtime cannot present."
        );
        assert!(
            resolved.device.is_none(),
            "device-iff-GPU: `.device` must be None whenever the elected backend \
             is not the platform's native GPU backend ({platform:?}, {foreign:?})."
        );
        assert!(
            resolved.fell_back,
            "an explicit GPU request the runtime cannot honor is a genuine DEGRADE \
             — `.fell_back` must be true (§7.7:2807) ({platform:?}, {foreign:?})."
        );
        assert!(
            !init_called.get(),
            "a foreign GPU backend must NOT consult the device-init seam — no \
             device-init result could make it presentable ({platform:?})."
        );

        // EXACTLY ONE warn-level record (§7.7:2807 "with one log::warn"), naming
        // the un-honorable backend + the fallback so an operator sees the degrade.
        let warns: Vec<CapturedRecord> = snapshot()
            .into_iter()
            .filter(|r| r.level == Level::Warn)
            .collect();
        assert_eq!(
            warns.len(),
            1,
            "the foreign-backend degrade must emit EXACTLY ONE log::warn \
             (§7.7:2807) on {platform:?}. Captured warn records: {warns:?}."
        );
        let msg = warns[0].message.to_ascii_lowercase();
        assert!(
            msg.contains(name) && msg.contains("softbuffer"),
            "the degrade warn must name BOTH the un-honorable backend ({name:?}) \
             and the chosen fallback ('softbuffer'). Got message: {:?}.",
            warns[0].message
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// PROPTEST — election TOTALITY over the full {MacOs,Windows,Linux} ×
//   {Softbuffer,Metal,Vulkan,Auto} × {Some,None} product. Drives the PRODUCTION
//   fn; asserts the load-bearing invariants on EVERY input:
//     (I1) never panics;
//     (I2) device.is_some() == (backend == native GPU backend)  [device-iff-GPU];
//     (I3) fell_back == true  ⇒  backend == Softbuffer     [degrade ⇒ softbuffer];
//     (I4) the returned backend is CONCRETE and presentable on the platform:
//          Softbuffer or the platform's native GPU backend — never Auto, never a
//          foreign GPU backend;
//     (I5) a GPU election happens ONLY when the device-init succeeded;
//   plus the init-call discipline: explicit Softbuffer and an explicit foreign
//   GPU backend NEVER consult init.
// ═════════════════════════════════════════════════════════════════════════════

fn any_backend() -> impl Strategy<Value = Backend> {
    prop_oneof![
        Just(Backend::Softbuffer),
        Just(Backend::Metal),
        Just(Backend::Vulkan),
        Just(Backend::Auto),
    ]
}

fn any_platform() -> impl Strategy<Value = Platform> {
    prop_oneof![
        Just(Platform::MacOs),
        Just(Platform::Windows),
        Just(Platform::Linux),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// Totality: over every (platform, requested, init-result) triple, the
    /// production election fn upholds device-iff-GPU, the degrade⇒softbuffer
    /// implication, presentable-backend totality, and the init-call discipline —
    /// and never panics.
    #[test]
    fn resolve_backend_is_total_and_upholds_device_iff_gpu(
        platform in any_platform(),
        requested in any_backend(),
        init_succeeds in any::<bool>(),
    ) {
        // The injected device-init seam. A `Cell` records whether the production
        // fn actually CALLED init, so the never-calls-init discipline is a REAL
        // observable (not source-text).
        let init_called = std::cell::Cell::new(false);
        let init = || -> Option<DeviceHandle> {
            init_called.set(true);
            if init_succeeds { Some(DeviceHandle::default()) } else { None }
        };

        let native = native_gpu_backend(platform).expect("every listed platform has one");
        let resolved: ResolvedBackend = resolve_backend_for(platform, requested, init);

        // (I2) device-iff-GPU — the core invariant.
        prop_assert_eq!(
            resolved.device.is_some(),
            resolved.backend == native,
            "device-iff-GPU broken: backend={:?}, device.is_some()={} \
             (platform={:?}, requested={:?}, init_succeeds={})",
            resolved.backend, resolved.device.is_some(), platform, requested, init_succeeds
        );

        // (I3) degrade ⇒ softbuffer.
        if resolved.fell_back {
            prop_assert_eq!(
                resolved.backend,
                Backend::Softbuffer,
                "fell_back=true but backend={:?} (platform={:?}, requested={:?}, \
                 init_succeeds={}) — a degrade must land on Softbuffer",
                resolved.backend, platform, requested, init_succeeds
            );
        }

        // (I4) concrete + presentable on THIS platform.
        prop_assert!(
            resolved.backend == Backend::Softbuffer || resolved.backend == native,
            "resolved backend {:?} is not presentable on {:?} (Softbuffer or the \
             native {:?}); Auto must collapse and a foreign GPU backend must \
             degrade (requested={:?}, init_succeeds={})",
            resolved.backend, platform, native, requested, init_succeeds
        );

        // (I5) no GPU election without a device.
        if !init_succeeds {
            prop_assert_eq!(
                resolved.backend,
                Backend::Softbuffer,
                "a failed device-init must never elect a GPU backend \
                 (platform={:?}, requested={:?})", platform, requested
            );
        }

        // An explicit request never silently succeeds as something else: it is
        // either kept exactly, or flagged as a degrade.
        if matches!(requested, Backend::Metal | Backend::Vulkan) {
            prop_assert!(
                resolved.backend == requested || resolved.fell_back,
                "explicit {:?} on {:?} resolved to {:?} without the degrade bit",
                requested, platform, resolved.backend
            );
        }

        // init-call discipline: explicit Softbuffer is the user's choice, and a
        // foreign GPU backend has no present path — neither consults the seam.
        let foreign = matches!(requested, Backend::Metal | Backend::Vulkan) && requested != native;
        if requested == Backend::Softbuffer || foreign {
            prop_assert!(
                !init_called.get(),
                "{:?} on {:?} must NOT call the device-init seam (init_succeeds={})",
                requested, platform, init_succeeds
            );
        }
    }
}
