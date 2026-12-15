//! Render-backend selection — the `Backend` enum, the device-init payload, the
//! election result, and the pure `resolve_backend` election function.
//!
//! This module holds the *public-surface + election-decision* half of the
//! GPU backend: the `Backend` enum, the [`DeviceHandle`] device-init payload,
//! the [`ResolvedBackend`] election result, and [`resolve_backend`] — the pure
//! election function that encodes the election order.
//!
//! ## Why the election lives in `openapp-platform`
//!
//! The election chooses the per-window present backend at window creation, so it
//! belongs in the platform layer — the only place that holds the live winit
//! `Window` + the per-window [`WindowConfig::backend`](crate::WindowConfig). The
//! pure election *logic* + the device-init injection seam live here so their
//! behavioral witnesses need no paint-crate dependency cycle (the
//! GPU compositor lives in `openapp-paint`; the *policy* above it
//! lives here).
//!
//! ## The `Auto` default
//!
//! [`Backend::Auto`] is the **default** (`WindowConfig::default().backend ==
//! Backend::Auto`). On macOS it resolves to [`Backend::Metal`] (the GPU hot
//! path); softbuffer is the transparent fallback.
//!
//! ## Pure logic, no live GPU
//!
//! `resolve_backend` takes the device-init *result* as an injected
//! `impl FnOnce() -> Option<DeviceHandle>` closure, so every election arm is
//! testable with NO live `MTLDevice` and NO on-screen window. The
//! genuine on-screen Metal `present()` is the separate live-Mac execution gate.
//!
//! ## R1 — the ONE election contract
//!
//! The canonical election API is `resolve_backend(requested: Backend, init: impl
//! FnOnce() -> Option<DeviceHandle>) -> ResolvedBackend`. NOT `elect_backend`,
//! NOT a bare-`Backend` / `(Backend, bool)` tuple return, NOT an `Option<()>`
//! init seam. The behavioral arms assert via [`ResolvedBackend::backend`] /
//! [`ResolvedBackend::fell_back`] / [`ResolvedBackend::device`].
//!
//! ## One native GPU backend per platform
//!
//! Every platform has exactly ONE GPU backend the runtime can present through:
//! Metal on macOS, Vulkan on Windows and Linux ([`native_gpu_backend`]). The
//! election is a pure function of `(platform, requested, init)` —
//! [`resolve_backend_for`] — and [`resolve_backend`] is its single
//! `Platform::current()` fold, so every arm (including the Windows ones) is
//! driven headless from any host. An explicit request for a GPU backend that is
//! NOT the platform's native one is un-honorable by construction (there is no
//! present path for it) and degrades exactly like a failed device-init. The
//! forward-compat `Backend::D3D12` variant this module used to carry is RETIRED
//! (owner ruling R13, 2026-09-15: the Windows GPU backend is Vulkan, shared with
//! Linux); it never had a present path and never elected.

// The `Backend` enum DECLARATION lives at the crate root (`src/lib.rs`) — the
// one module BOTH the p7-04a source-presence witness (which reads
// {app.rs, lib.rs, backend.rs}) AND the p7-03 sibling witness (which reads
// {window.rs, lib.rs}) consult, so the SINGLE declaration greens both without a
// second copy (p7-03 / E2: the `WindowBackend` field witness pins the public
// `Backend` enum's presence on the crate surface). The election logic + the
// device-init payload + the election result stay here, naming `Backend` through
// the crate-root re-export. This keeps the enum SSOT (one declaration) while
// satisfying both witness file-read sets — the intersection is `lib.rs`. The
// `pub use` keeps the historical `crate::backend::Backend` path resolving for
// existing consumers (e.g. `window.rs`).
pub use crate::Backend;
use openapp_geo::Platform;
use std::time::{Duration, Instant};

/// The GPU (Metal/Vulkan) device handle the init closure produces — the `Option<_>`
/// payload of the [`resolve_backend`] device-init seam.
///
/// Opaque today (it carries no public fields). It is a REAL public type so the
/// election arms — and the behavioral witnesses — can construct
/// `DeviceHandle::default()` to drive the device-init-SUCCESS path with no live
/// GPU. The window code that owns the per-window Metal surface attaches
/// the real `MTLDevice`/`MTLCommandQueue` state to the window; this handle is the
/// election-layer marker that a device WAS created.
/// The same marker serves the Vulkan track: the real `VkDevice`/swapchain state
/// lives in the per-window Vulkan state, never in this handle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeviceHandle {}

/// The result of [`resolve_backend`] — the elected backend plus its real state.
///
/// Every field is a REAL value the spec mandates, not a proxy:
/// - [`backend`](ResolvedBackend::backend) is the genuinely-elected variant (the
///   decision itself).
/// - [`device`](ResolvedBackend::device) is `Some` iff the elected backend is a
///   GPU backend ([`Backend::Metal`] or [`Backend::Vulkan`]) — a kept successful
///   device-init (the **device-iff-GPU** invariant).
/// - [`fell_back`](ResolvedBackend::fell_back) is the degrade bit — set ONLY when
///   an **explicit** GPU backend was requested but its device-init returned
///   `None`. It is NOT set on the [`Backend::Auto`] path (Auto
///   picked the best *available* backend — it did not degrade from an explicit
///   request) nor on an explicit [`Backend::Softbuffer`] (the user's own choice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResolvedBackend {
    /// The elected backend (the decision).
    pub backend: Backend,
    /// The kept device handle — `Some` iff `backend` is a GPU backend
    /// ([`Backend::Metal`] / [`Backend::Vulkan`]).
    pub device: Option<DeviceHandle>,
    /// The degrade bit — `true` iff an explicit GPU request fell back to
    /// Softbuffer because device-init returned `None`.
    pub fell_back: bool,
}

/// The ONE GPU backend `platform` can present through (ruling R13).
///
/// Metal on macOS; Vulkan on Windows and Linux. The value names the graphics
/// API the window presents through. The renderer above it is the same on
/// every platform: Skia Graphite on the wgpu compositor. This is the single
/// table the election consults; a GPU backend other than this one has no present path on
/// `platform` and is therefore never elected. `None` for a platform with no GPU
/// present path (none today; `Platform` is exhaustive, so a new host is a
/// compile error here): the election can only ever yield Softbuffer there.
pub fn native_gpu_backend(platform: Platform) -> Option<Backend> {
    match platform {
        Platform::MacOs => Some(Backend::Metal),
        Platform::Windows | Platform::Linux => Some(Backend::Vulkan),
    }
}

/// Elect the render backend for a window on the running
/// platform — the single `Platform::current()` fold over
/// [`resolve_backend_for`]. See that function for the election order.
pub fn resolve_backend(
    requested: Backend,
    init: impl FnOnce() -> Option<DeviceHandle>,
) -> ResolvedBackend {
    resolve_backend_for(Platform::current(), requested, init)
}

/// Elect the render backend for a window on `platform`.
///
/// `requested` is the per-window [`WindowConfig::backend`](crate::WindowConfig)
/// value (default [`Backend::Auto`]). `init` is the device-init injection seam:
/// an `impl FnOnce() -> Option<DeviceHandle>` returning `Some(handle)` when a GPU
/// device was created (the headless stand-in for
/// `MTLCreateSystemDefaultDevice() == Some(device)` / a Vulkan loader + device
/// coming up) or `None` when it failed. Injecting BOTH the platform and the
/// device-init result makes every arm testable from any host with NO live GPU.
///
/// Election order (R1 — returns [`ResolvedBackend`]); `native` below is
/// [`native_gpu_backend(platform)`](native_gpu_backend):
/// 1. Explicit [`Backend::Softbuffer`] → `{ Softbuffer, None, fell_back: false }`
///    — the user's own choice, never a fallback; `init` is not even called.
/// 2. Explicit GPU request ([`Backend::Metal`] / [`Backend::Vulkan`]) — the
///    **device-iff-GPU** invariant:
///    - `requested == native` with `init()` `Some(device)` → `{ native,
///      Some(device), false }` (the kept, honorable GPU election).
///    - `requested == native` with `init()` `None` → `{ Softbuffer, None,
///      fell_back: true }` + EXACTLY ONE `log::warn` (the GPU-init-failure
///      degrade).
///    - `requested != native` (Metal on Windows/Linux, Vulkan on macOS) **always
///      degrades** → `{ Softbuffer, None, fell_back: true }` + EXACTLY ONE
///      `log::warn`, and `init` is NOT consulted: the platform has no present
///      path for that backend, so even a "successful" device-init would be
///      un-honorable.
/// 3. [`Backend::Auto`] (the default): try the platform's native GPU backend
///    — `init()` `Some` → `{ native, Some(device), false }`, `None` →
///    `{ Softbuffer, None, false }`. Auto picks the best AVAILABLE backend, so
///    `fell_back` stays `false` on BOTH arms — it is NOT a forced degrade from
///    an explicit GPU request.
///
/// The production device-init probe (`app.rs`) returns `None` for a backend
/// whose per-window present path is not compiled in, so election never reports
/// a GPU backend the build cannot present.
pub fn resolve_backend_for(
    platform: Platform,
    requested: Backend,
    init: impl FnOnce() -> Option<DeviceHandle>,
) -> ResolvedBackend {
    const SOFTBUFFER: ResolvedBackend = ResolvedBackend {
        backend: Backend::Softbuffer,
        device: None,
        fell_back: false,
    };
    let native = native_gpu_backend(platform);
    match requested {
        // §7.7:2806 item 1 — explicit Softbuffer is the USER's choice (not a
        // fallback): never calls init, never sets fell_back.
        Backend::Softbuffer => SOFTBUFFER,

        // §7.7:2808-2811 item 3 — Auto is the D2 default: the platform's native
        // GPU backend when a device comes up, else Softbuffer. Auto picks the
        // best AVAILABLE backend — it is NOT a forced degrade, so fell_back
        // stays false on BOTH arms.
        Backend::Auto => match native.and_then(|native| Some((native, init()?))) {
            Some((native, device)) => ResolvedBackend {
                backend: native,
                device: Some(device),
                fell_back: false,
            },
            None => SOFTBUFFER,
        },

        // §7.7:2807 item 2 — an explicit GPU request is honorable iff BOTH (a) it
        // is the platform's native GPU backend (the only one with a present
        // path) AND (b) its device-init succeeds. `init` is consulted only when
        // (a) holds.
        Backend::Metal | Backend::Vulkan => {
            if native == Some(requested) {
                if let Some(device) = init() {
                    return ResolvedBackend {
                        backend: requested,
                        device: Some(device),
                        fell_back: false,
                    };
                }
                // §7.7:2807 — "with one log::warn". EXACTLY ONE warn, naming
                // BOTH the un-honorable backend (`{requested:?}`) and the chosen
                // fallback ("softbuffer"). `resolve_backend` runs ONCE at window
                // creation, so one call ⇒ one warn by construction.
                log::warn!(
                    "{requested:?} backend init failed (device unavailable) — \
                     falling back to softbuffer"
                );
            } else {
                log::warn!(
                    "{requested:?} backend has no present path on {platform:?} \
                     (native GPU backend: {native:?}) — falling back to softbuffer"
                );
            }
            ResolvedBackend {
                fell_back: true,
                ..SOFTBUFFER
            }
        }
    }
}

/// The ONE backend → `&'static str` mapping the `present` trace records.
/// Both present-trace emit sites — the production `redraw()` present
/// seam and the headless `run_synthetic` paint loop — route through THIS helper
/// so a future maker cannot drift the production spelling from the witnessed
/// spelling (mirroring how `paint::pass` is emitted in both paths).
///
/// The `present` trace records exactly these literals: `backend: "softbuffer"` /
/// `"metal"` / `"vulkan"`.
/// `Auto` is never the *resolved* value — election collapses it to a concrete
/// backend first — but it is mapped for totality.
pub(crate) fn backend_label(b: Backend) -> &'static str {
    match b {
        Backend::Softbuffer => "softbuffer",
        Backend::Metal => "metal",
        Backend::Vulkan => "vulkan",
        Backend::Auto => "auto",
    }
}

// ─── Frame-failure recovery (the policy the redraw path consults) ───────────

/// The recovery class of a compositor frame failure, as the paint crate reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFailureKind {
    /// A condition a later frame may not see again (device, surface, memory,
    /// recording limits): present through software for a while, then retry.
    Transient,
    /// The GPU device is gone under a live native window where re-creating it
    /// is unsafe: this window stays on software.
    DeviceLost,
}

/// What the redraw path does with the window after a frame failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFallback {
    /// Present through softbuffer; re-attempt the compositor once `Instant` has passed.
    SoftbufferUntil(Instant),
    /// Present through softbuffer for the rest of this window's life.
    SoftbufferForWindow,
}

/// Per-window recovery state for compositor frame failures: an exponential
/// backoff (1 s, 2 s, 4 s … capped at [`Self::MAX_BACKOFF`]) between compositor
/// attempts, reset by a healthy GPU frame, and the one permanent case
/// ([`FrameFailureKind::DeviceLost`]). Pure logic; the redraw path feeds it the
/// clock. A window is never demoted for good by a transient failure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuRecovery {
    /// Transient failures since the last healthy GPU frame.
    consecutive: u32,
    /// When the next compositor attempt may run; `None` while on the GPU.
    demoted_until: Option<Instant>,
    /// Set by a device loss: no further attempts.
    permanent: bool,
}

impl GpuRecovery {
    /// Backoff after the first failure.
    pub const FIRST_BACKOFF: Duration = Duration::from_secs(1);
    /// The backoff never grows past this.
    pub const MAX_BACKOFF: Duration = Duration::from_secs(30);

    /// Record a failed compositor frame at `now` and decide the fallback.
    pub fn note_frame_failure(&mut self, now: Instant, kind: FrameFailureKind) -> FrameFallback {
        if self.permanent || kind == FrameFailureKind::DeviceLost {
            self.permanent = true;
            self.demoted_until = None;
            return FrameFallback::SoftbufferForWindow;
        }
        let exponent = self.consecutive.min(5);
        let backoff = (Self::FIRST_BACKOFF * 2u32.pow(exponent)).min(Self::MAX_BACKOFF);
        self.consecutive = self.consecutive.saturating_add(1);
        let until = now + backoff;
        self.demoted_until = Some(until);
        FrameFallback::SoftbufferUntil(until)
    }

    /// Whether a demoted window should re-attempt its compositor at `now`.
    pub fn retry_due(&self, now: Instant) -> bool {
        !self.permanent && self.demoted_until.is_some_and(|until| now >= until)
    }

    /// Whether this window currently presents through software because of a failure.
    pub fn is_demoted(&self) -> bool {
        self.permanent || self.demoted_until.is_some()
    }

    /// A healthy compositor frame presented: the backoff starts over.
    pub fn note_frame_presented(&mut self) {
        if !self.permanent {
            self.consecutive = 0;
            self.demoted_until = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Auto` default's runtime half, asserted as a live unit test inside
    /// the production module: `Auto` with a successful device-init elects the
    /// platform's native GPU backend — Metal on macOS, Vulkan on Windows and
    /// Linux — on EVERY host, because the platform is injected.
    #[test]
    fn auto_with_device_elects_the_native_gpu_backend_per_platform() {
        for (platform, native) in [
            (Platform::MacOs, Backend::Metal),
            (Platform::Windows, Backend::Vulkan),
            (Platform::Linux, Backend::Vulkan),
        ] {
            assert_eq!(native_gpu_backend(platform), Some(native));
            let resolved =
                resolve_backend_for(platform, Backend::Auto, || Some(DeviceHandle::default()));
            assert_eq!(resolved.backend, native, "{platform:?}");
            assert!(!resolved.fell_back, "{platform:?}");
            assert!(resolved.device.is_some(), "{platform:?}");
        }
    }

    /// `resolve_backend` is exactly the `Platform::current()` fold.
    #[test]
    fn resolve_backend_is_the_current_platform_fold() {
        for requested in [
            Backend::Softbuffer,
            Backend::Metal,
            Backend::Vulkan,
            Backend::Auto,
        ] {
            for ok in [true, false] {
                let init = move || ok.then(DeviceHandle::default);
                assert_eq!(
                    resolve_backend(requested, init),
                    resolve_backend_for(Platform::current(), requested, init),
                    "{requested:?} ok={ok}"
                );
            }
        }
    }

    /// Explicit Softbuffer is the user's choice — never a fallback, never calls
    /// `init`.
    #[test]
    fn explicit_softbuffer_is_never_a_fallback() {
        let resolved = resolve_backend(Backend::Softbuffer, || {
            panic!("explicit Softbuffer must NOT consult the device-init seam")
        });
        assert_eq!(resolved.backend, Backend::Softbuffer);
        assert!(!resolved.fell_back);
        assert!(resolved.device.is_none());
    }

    /// Auto on a no-Metal machine still elects the launchable Softbuffer baseline
    /// (the launch-safety arm) without flagging a degrade.
    #[test]
    fn auto_without_device_elects_softbuffer_without_fallback_flag() {
        let resolved = resolve_backend(Backend::Auto, || None);
        assert_eq!(resolved.backend, Backend::Softbuffer);
        assert!(!resolved.fell_back);
    }

    /// An explicit GPU request that is NOT the
    /// platform's native backend has no present path — even a "successful"
    /// injected device-init must DEGRADE to the launchable Softbuffer baseline,
    /// keeping `device` `None` (device-iff-GPU), setting the `fell_back` degrade
    /// bit, and never consulting `init`. The integration witness
    /// `tests/misc_3/seam_p7h_election_device_iff_metal_totality.rs` additionally
    /// pins the single `log::warn`.
    #[test]
    fn explicit_foreign_gpu_backend_degrades_without_consulting_init() {
        for (platform, foreign) in [
            (Platform::MacOs, Backend::Vulkan),
            (Platform::Windows, Backend::Metal),
            (Platform::Linux, Backend::Metal),
        ] {
            let resolved = resolve_backend_for(platform, foreign, || {
                panic!("a foreign GPU backend must NOT consult the device-init seam")
            });
            assert_eq!(resolved.backend, Backend::Softbuffer, "{platform:?}");
            assert!(resolved.device.is_none(), "{platform:?}");
            assert!(resolved.fell_back, "{platform:?}");
        }
    }

    /// The honorable explicit arm on every platform: native + device ⇒ kept.
    #[test]
    fn explicit_native_gpu_backend_with_device_is_kept() {
        for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
            let native = native_gpu_backend(platform).expect("known platform");
            let resolved = resolve_backend_for(platform, native, || Some(DeviceHandle::default()));
            assert_eq!(resolved.backend, native, "{platform:?}");
            assert!(resolved.device.is_some(), "{platform:?}");
            assert!(!resolved.fell_back, "{platform:?}");
        }
    }

    /// `backend_label` totality: it maps every `Backend` variant to a
    /// NON-EMPTY label, and the mapping is INJECTIVE over the concrete spec
    /// literal set (distinct variants never collide on the same trace spelling, so
    /// a `present` trace's `backend` field unambiguously identifies the backend).
    /// Drives the production `backend_label` symbol directly (it is `pub(crate)`,
    /// so this in-crate unit test is the only call site that can reach it).
    #[test]
    fn backend_label_is_nonempty_and_injective() {
        use proptest::prelude::*;

        let all = [
            Backend::Softbuffer,
            Backend::Metal,
            Backend::Vulkan,
            Backend::Auto,
        ];

        // Injectivity over the full concrete variant set: 4 distinct labels.
        let labels: std::collections::HashSet<&'static str> =
            all.iter().map(|b| backend_label(*b)).collect();
        assert_eq!(
            labels.len(),
            all.len(),
            "backend_label must be injective — distinct Backend variants must map \
             to distinct trace spellings. Got labels: {labels:?}."
        );

        // Property: every variant (drawn randomly) gets a non-empty label, and a
        // label collision implies the SAME variant (the injectivity contract,
        // restated as a fuzzed pairwise check).
        fn any_backend() -> impl Strategy<Value = Backend> {
            prop_oneof![
                Just(Backend::Softbuffer),
                Just(Backend::Metal),
                Just(Backend::Vulkan),
                Just(Backend::Auto),
            ]
        }

        proptest!(|(a in any_backend(), b in any_backend())| {
            let la = backend_label(a);
            let lb = backend_label(b);
            prop_assert!(!la.is_empty(), "backend_label({a:?}) is empty");
            prop_assert!(!lb.is_empty(), "backend_label({b:?}) is empty");
            prop_assert_eq!(
                la == lb,
                a == b,
                "backend_label collision without variant equality: \
                 label({:?})={:?}, label({:?})={:?}", a, la, b, lb
            );
        });
    }
}
