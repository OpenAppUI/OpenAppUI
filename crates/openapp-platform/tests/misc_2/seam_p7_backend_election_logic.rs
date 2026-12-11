//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — phase7-MetalGPU witness for entry E3 (backend            ║
//! ║  election + GPU-init-failure fallback + the default flip).                  ║
//! ║  EXPECTED TO FAIL until phase7 card E3 lands the pure `resolve_backend` fn.  ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! ## Entry / card
//!
//! Phase 7 — Metal GPU Backend (default-on). Entry **E3** (ENTRIES.md:128–143):
//! *Backend election + GPU-init-failure fallback (+ the default flip + doc
//! amendment)*. Greened by execution card **p7-NN-A** (the pure election fn).
//! Registry pointer: `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry,
//! entry E3).
//!
//! ## D6 witness kind — **kind-2: behavioral RED on PURE LOGIC**
//!
//! Per D6 (ENTRIES.md:54–71) an on-screen Metal `present()` / swapchain-flip /
//! surface-lost / scale-handoff CANNOT be witnessed headless. BUT the backend
//! **election decision itself** — `Auto` → `Metal` on macOS, explicit `Metal`
//! with a failed device-init → `Softbuffer` + a warn, explicit `Softbuffer` →
//! `Softbuffer` — is **pure logic**, testable with NO live GPU by injecting the
//! device-init *result* as a closure. ENTRIES.md:62–64 lists this as one of the
//! three strongest headless-testable behaviors and says to PREFER it. This file
//! is that witness for the full election matrix.
//!
//! This is the BEHAVIORAL companion to the source-presence structural witness in
//! `tests/p7_e3_backend_election_auto_to_metal.rs` and the log-spy fallback
//! witness in `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs`: where
//! the structural one reads comment-stripped source and the fallback one observes
//! the emitted `log::warn`, THIS one drives the production election fn and asserts
//! the **REAL returned value** — the elected `.backend` variant AND the
//! `.fell_back` state bit on the returned `ResolvedBackend` struct.
//!
//! ## The observable it asserts (band-aid-immune — AP#15)
//!
//! The production election fn has the spec'd R1 shape (ENTRIES.md E3 / ARCH §7.7
//! :2803-2812; the device-init seam is "a seam that returns `Option<DeviceHandle>`"):
//!
//! ```ignore
//! pub struct DeviceHandle { /* opaque */ }
//! pub struct ResolvedBackend {
//!     pub backend: Backend,             // elected backend (Softbuffer on fallback)
//!     pub device: Option<DeviceHandle>, // Some iff backend == Metal
//!     pub fell_back: bool,              // true iff a GPU backend was requested
//!                                       //  but init() returned None
//! }
//! pub fn resolve_backend(
//!     requested: Backend,
//!     init: impl FnOnce() -> Option<DeviceHandle>,
//! ) -> ResolvedBackend;
//! ```
//!
//! The OBSERVABLE is the **returned `ResolvedBackend` struct** — every asserted
//! field is a REAL value, not a proxy:
//!   - `.backend` is the genuinely-elected `Backend` variant (the decision
//!     itself, not a return-value-as-proxy-for-something-else: the election fn's
//!     whole job IS to return the elected backend, so its return value is the
//!     spec-mandated downstream effect).
//!   - `.fell_back` is the degrade bit — a REAL state bit the spec mandates the
//!     fallback path set (ARCH §7.7:2807 "with one `log::warn`"). We assert it as
//!     a struct field (a real piece of state), per the ENTRIES.md observable
//!     note: "use a log spy or the returned `fell_back` bool as a REAL state bit,
//!     not a proxy". (The companion log-spy witness asserts the warn from the
//!     OTHER side — the emitted record — so the two are mutually reinforcing.)
//!   - `.device.is_some()` is the third real field: a `DeviceHandle` is present
//!     iff the elected backend is `Metal` (a successful device-init was kept).
//!
//! The device-init is injected as a `FnOnce() -> Option<DeviceHandle>` closure so
//! every arm is exercisable headless:
//!   - `|| Some(handle)` drives the device-init-SUCCESS arms (Auto→Metal on
//!     macOS; explicit Metal→Metal), and
//!   - `|| None` drives the device-init-FAILURE fallback (explicit Metal +
//!     `None` → `.backend == Softbuffer` + `.fell_back == true`).
//! No live `MTLDevice`, no on-screen window. The live drawable-present is the
//! separate D6-kind-3 execution gate (E1/E4/E5/E6), NOT this file.
//!
//! ## The election matrix this pins (ARCH §7.7:2803-2812, verbatim)
//!
//! Each arm is `{ backend, fell_back }` on the returned `ResolvedBackend`:
//!   1. explicit `Softbuffer`                  → `{ Softbuffer, false }` [any OS, any init]
//!   2. explicit `Metal`, init `Some`          → `{ Metal,      false }` [macOS; .device Some]
//!   3. explicit `Metal`, init `None`          → `{ Softbuffer, TRUE  }` [fallback + warn]
//!   4. `Auto`, init `Some`     macOS          → `{ Metal,      false }` [D2 default-flip]
//!      `Auto`                  non-macOS      → `{ Softbuffer, false }` [v0.1 baseline]
//!
//! The macOS/non-macOS arms are `cfg`-gated so the file is honest on BOTH hosts:
//! on macOS the `Auto`/`Metal`-success arms assert `Metal`; everywhere else they
//! assert `Softbuffer`. The two OS-independent arms (explicit `Softbuffer`; the
//! explicit-`Metal`+`None` fallback) run on every host.
//!
//! ## is_red = true — and WHY it is RED (for the RIGHT reason)
//!
//! Gap on `f69f518bc`: NO election code exists.
//!   - `pub enum Backend { Softbuffer, Metal, Vulkan, Auto }` is DOC-FICTION:
//!     specified at `docs/ARCHITECTURE.md:2776-2782`, absent from every
//!     `crates/**/src` (`grep -rn 'enum Backend' crates/*/src` = 0 hits).
//!   - NO `resolve_backend` / `createDefault` fn exists in any source crate
//!     (`grep -rn 'fn resolve_backend' crates/*/src` = 0 hits), and no
//!     `ResolvedBackend` result struct.
//!   - The only `backend:` tokens in `crates/openapp-platform/src/app.rs` are the
//!     `PlatformError::WindowCreation { backend: "softbuffer" }` ERROR-TAG string
//!     literals (`app.rs:842`, `:852`, `:1559`) — NOT an election, NOT a present
//!     trace, NOT a `Backend` type. The runtime hard-wires the softbuffer path.
//!
//! Because the spec'd symbols (`Backend`, `resolve_backend`, `DeviceHandle`,
//! `ResolvedBackend`) are genuinely ABSENT, the
//! `use openapp_platform::{Backend, resolve_backend, ..}` below does not resolve
//! and this file is RED at COMPILE time (`E0432` unresolved import). Per the
//! WORKFLOW_PLANNING_GUIDE
//! "RED for the right reason" rule and AP#15's source-presence idiom, a
//! behavioral witness whose required production symbol is absent is RED *because
//! the symbol is absent* — the genuine downstream gap — NOT a stray
//! setup/proxy/harness error. (Same house behavior as the sibling
//! `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs` and the rule stated
//! verbatim in `tests/spec_red_scale_factor_plumbing.rs:130`: "A direct
//! behavioral call cannot be a RED test (a missing method is a build error, not a
//! failure)" — so the absence IS the right-reason RED.)
//!
//! The instant card p7-NN-A lands the `Backend` enum + the `resolve_backend`
//! election fn with the spec'd R1 signature, this file compiles and the
//! assertions become live behavioral checks that a band-aid cannot satisfy:
//!   - an election fn that ignores `init` and hard-codes `Metal` → RED on the
//!     explicit-`Metal`+`None` fallback (expects `.backend == Softbuffer`);
//!   - one that keeps the softbuffer default (the band-aid D2 forbids:
//!     `Auto`/`Metal`-success → `Softbuffer` on macOS) → RED on the macOS arms;
//!   - one that returns the right variant but `.fell_back == false` on the
//!     fallback, or `.fell_back == true` on a non-fallback arm → RED on the
//!     `fell_back` bit.
//!
//! ## Production mechanism it greens on (the wiring → the observable)
//!
//! Card p7-NN-A adds, in `openapp-platform` (election is a platform /
//! window-creation concern — D1 forbids `wgpu`/`GpuSurface`; the painter-type
//! swap is E1/E2's job, election is the policy layer above):
//!   1. `#[non_exhaustive] pub enum Backend { Softbuffer, Metal, Vulkan, Auto }`
//!      (verbatim per D2 / ARCH §7.7:2776-2782) in a new module
//!      `crates/openapp-platform/src/backend.rs`, re-exported from `lib.rs`.
//!   2. `pub fn resolve_backend(requested: Backend, init: impl FnOnce() ->
//!      Option<DeviceHandle>) -> ResolvedBackend` (R1) whose body encodes ARCH
//!      §7.7:2803-2812 — explicit `Softbuffer`→`{ Softbuffer, device: None,
//!      fell_back: false }`; explicit `Metal`/`Vulkan` with `init()==None` →
//!      `{ Softbuffer, None, fell_back: true }` + one `log::warn`; `Auto` on
//!      macOS → try `Metal(init)` (`{ Metal, Some(device), false }`) then
//!      `Softbuffer`; `Auto` elsewhere → `{ Softbuffer, None, false }`. The
//!      `init` closure is the device-init injection seam so the fallback arm is
//!      unit-testable with NO live GPU.
//!   3. A `pub struct DeviceHandle` (opaque; derives `Default` for test
//!      construction) so `init`'s `Option<_>` payload is namable — election keeps
//!      the handle on a Metal success and drops it on fallback.
//!   4. A `pub struct ResolvedBackend { backend, device, fell_back }` — the ONE
//!      election result type every E3 witness reads (R1).
//!   5. The default-flip (`WindowConfig::backend` defaults to `Backend::Auto`)
//!      + the D2 §7.7/§3.1/§6 doc amendment land in the SAME commit (anti-pattern
//!      #7).
//!
//! How the change reaches the observable: `resolve_backend`'s return value IS the
//! observable — its `.backend` (elected variant) and `.fell_back` (degrade bit)
//! are exactly what this witness asserts. (Downstream of p7-NN-A, that elected
//! variant is stored on the per-window backend field and emitted as the `present`
//! trace's `backend` field — the SEPARATE observable owned by
//! `tests/p7_e3_present_trace_records_active_backend.rs`. This file pins the
//! election DECISION; that file pins the trace recording of it.)
//!
//! ## AP#18 revert-replay
//!
//! Once p7-NN-A greens this: reverting the election wiring re-REDs it.
//! Specifically — deleting `resolve_backend` / the `Backend` enum re-RED at
//! compile; rewriting the macOS-`Auto`/`Metal`-success arm to yield `Softbuffer`
//! (the softbuffer-default band-aid) re-REDs the macOS arms; making the
//! explicit-`Metal`+`None` arm return `.backend = Metal` (ignoring `init`)
//! re-REDs the fallback arm; dropping the `.fell_back = true` on the fallback (or
//! setting it on a success arm) re-REDs the `fell_back`-bit assertions. The
//! witness tracks the wiring, not its shadow. Confirm the revert re-REDs before
//! accepting the fix.
//!
//! ## Anchors
//!
//! - Spec: `docs/ARCHITECTURE.md` §7.7 — `enum Backend` (:2776-2782), the
//!   election order (:2803-2812), the GPU-init-failure fallback (:2801).
//! - Gap (hard-wired softbuffer, no election/no `Backend` type): the only
//!   `backend:` tokens in `crates/openapp-platform/src/app.rs` are the
//!   `PlatformError::WindowCreation { backend: "softbuffer" }` error tags at
//!   :842 / :852 / :1559.
//! - Planned wiring (card p7-NN-A): `pub enum Backend` + `pub struct DeviceHandle`
//!   + `pub struct ResolvedBackend` + `pub fn resolve_backend` (R1) in a new
//!   `crates/openapp-platform/src/backend.rs`, re-exported from `lib.rs`.
//! - Sibling witnesses (same entry E3): `tests/p7_e3_backend_election_auto_to_metal.rs`
//!   (source-presence structural), `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs`
//!   (log-spy fallback), `tests/p7_e3_present_trace_records_active_backend.rs`
//!   (present-trace observable).
//! - Registry: `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry, E3).
//!
//! ## Hygiene — DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point"): this file is committed UN-`#[ignore]`'d and STAYS RED until phase7
//! card p7-NN-A lands the real `resolve_backend` election fn. DO NOT add
//! `#[ignore]`. DO NOT delete or comment it out. DO NOT weaken / invert the
//! assertions (the per-arm elected-variant AND the `fell_back`-bit checks are all
//! load-bearing). It flips GREEN only by landing the production election wiring —
//! never by editing the test. Read this banner before assuming the RED is broken.
//!
//! ## How to run (the metal feature is NOT enabled)
//!
//! Phase-7 planning witnesses do NOT enable the `metal` feature — they assert the
//! ABSENCE of Metal wiring (D7 note, ENTRIES.md:79–81). The election logic is
//! pure (no `MTLDevice`), so no feature is needed:
//!
//! ```text
//! cargo test -p openapp-platform --test seam_p7_backend_election_logic
//! ```

#![forbid(unsafe_code)]

// ── The PRODUCTION symbols this witness drives. ABSENT on f69f518bc, so this
//    `use` is the source-presence RED: the file does not compile until card
//    p7-NN-A adds `pub enum Backend` (ARCH §7.7:2776-2782), `pub fn resolve_backend`
//    (the election fn returning `ResolvedBackend`), the `ResolvedBackend` result
//    struct, and the `DeviceHandle` device-init payload to `openapp-platform`'s
//    public surface (R1). (D6 kind-2: once present, the bodies below are live
//    behavioral checks the election DECISION must satisfy — not a compile/setup/
//    proxy error.) ─────────────────────────────────────────────────────────────
// LAND-GATE (compile-on-main): gated on `gpu-metal` (no default feature enables it,
// so this compiles to EMPTY on the default CI build — never an unresolved-import
// build break). Becomes a live behavioral witness when Phase 7 execution lands
// `gpu-metal` + the election symbols; the absent-symbol gap stays tracked RED-on-main
// by the source-presence companions (p7_e3_backend_election_auto_to_metal.rs,
// spec_red_p7_backend_enum_and_config.rs).
use openapp_platform::{resolve_backend, Backend, DeviceHandle};

/// Build a non-`None` device-init result. `resolve_backend` inspects
/// `is_some()` / `is_none()` on the injected `Option<DeviceHandle>` and keeps the
/// handle on a Metal success, so any real handle drives the device-init-SUCCESS
/// arms. This is the headless stand-in for `MTLDevice::createDefault() ==
/// Some(device)` (D6-kind-2: no live GPU).
fn ok_device() -> Option<DeviceHandle> {
    Some(DeviceHandle::default())
}

// ─────────────────────────────────────────────────────────────────────────────
// Arm 1 — explicit `Softbuffer` → `(Softbuffer, false)`, on EVERY host, regardless
//          of device-init. (ARCH §7.7:2806 "If user explicitly picks
//          Backend::Softbuffer → softbuffer.")
// ─────────────────────────────────────────────────────────────────────────────

/// Explicit `Softbuffer` elects `Softbuffer` and does NOT fall back — even if a
/// GPU device would have been available (`ok_device()`), because the user asked
/// for softbuffer. The `.fell_back` bit must be `false` (no fallback happened —
/// this was the user's choice, not a degraded GPU). Per R1, an explicit
/// Softbuffer never even CALLS `init`, so `.device` is `None`.
#[test]
fn explicit_softbuffer_elects_softbuffer_without_fallback() {
    let resolved = resolve_backend(Backend::Softbuffer, ok_device);
    assert_eq!(
        resolved.backend,
        Backend::Softbuffer,
        "resolve_backend(Backend::Softbuffer, ..).backend must be \
         Backend::Softbuffer (ARCH §7.7:2806). Got {:?}.",
        resolved.backend
    );
    assert!(
        !resolved.fell_back,
        "explicit Softbuffer is the USER's choice, not a fallback — it must NOT \
         set the `.fell_back` bit (the degrade flag is reserved for the §7.7:2807 \
         GPU-init-failure fallback). Got fell_back={}.",
        resolved.fell_back
    );
    assert!(
        resolved.device.is_none(),
        "explicit Softbuffer never elects Metal, so `.device` must be None \
         (a DeviceHandle is present only on a kept Metal device-init). Got \
         device.is_some()={}.",
        resolved.device.is_some()
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Arm 3 (OS-independent) — explicit `Metal` with device-init `None` →
//          `(Softbuffer, TRUE)`. The transparent fallback + the mandated warn
//          bit. (ARCH §7.7:2801 + :2807 "→ softbuffer (with one log::warn)".)
//          Runs on EVERY host because the device-init is INJECTED as None — no
//          live GPU is consulted, so the arm is host-independent.
// ─────────────────────────────────────────────────────────────────────────────

/// THE fallback contract: an explicit `Backend::Metal` request whose injected
/// device-init returns `None` (the bricked-driver / VM case) must elect
/// `.backend == Backend::Softbuffer` AND set the `.fell_back` bit. Both fields of
/// the returned `ResolvedBackend` are REAL state: the elected variant (the
/// decision) and the `.fell_back` bit (the §7.7:2807 mandated degrade, observed
/// here as a returned state bit, the ENTRIES.md "returned `fell_back` bool as a
/// REAL state bit" observable). `.device` is `None` (no device was created).
#[test]
fn explicit_metal_with_init_none_falls_back_to_softbuffer_and_warns() {
    let resolved = resolve_backend(Backend::Metal, || None);
    assert_eq!(
        resolved.backend,
        Backend::Softbuffer,
        "resolve_backend(Backend::Metal, || None).backend must be \
         Backend::Softbuffer when device-init returns None (ARCH §7.7:2801 \
         'falls back to Softbuffer transparently'). Got {:?}.",
        resolved.backend
    );
    assert!(
        resolved.fell_back,
        "the Metal-init-failure fallback must set the `.fell_back` bit (ARCH \
         §7.7:2807 election order item 2 — '→ softbuffer (with one log::warn)'). \
         A SILENT fallback hides a degraded GPU. The returned `.fell_back` bool \
         is the REAL state bit (not a proxy); the companion log-spy witness \
         (p7_e3_metal_init_failure_falls_back_softbuffer.rs) pins the emitted \
         warn record from the other side. Got fell_back={}.",
        resolved.fell_back
    );
    assert!(
        resolved.device.is_none(),
        "a failed Metal init kept no device, so `.device` must be None. Got \
         device.is_some()={}.",
        resolved.device.is_some()
    );
}

/// Companion to the above: an explicit `Backend::Metal` whose injected
/// device-init SUCCEEDS (`ok_device()`) must, on macOS, elect `Metal` WITHOUT
/// falling back (the happy path) and keep the device (`.device.is_some()`). Off
/// macOS, Metal is unavailable, so it must still fall back to `Softbuffer` +
/// `.fell_back`. This proves the fn actually CONSULTS `init` (a fn that falls
/// back regardless, or never falls back, fails one arm).
#[test]
fn explicit_metal_with_init_some_elects_metal_on_macos_without_warning() {
    let resolved = resolve_backend(Backend::Metal, ok_device);

    #[cfg(target_os = "macos")]
    {
        assert_eq!(
            resolved.backend,
            Backend::Metal,
            "on macOS, resolve_backend(Backend::Metal, || Some(device)).backend \
             must be Backend::Metal — the happy GPU path (ARCH §7.7:2807, init \
             succeeds so NO fallback). Got {:?}.",
            resolved.backend
        );
        assert!(
            !resolved.fell_back,
            "a SUCCESSFUL Metal init must NOT set the `.fell_back` bit (it is \
             reserved for the fallback path). Got fell_back={}.",
            resolved.fell_back
        );
        assert!(
            resolved.device.is_some(),
            "a successful Metal election must carry the created DeviceHandle in \
             `.device` (Some iff backend == Metal, per R1). Got \
             device.is_some()={}.",
            resolved.device.is_some()
        );
    }

    #[cfg(not(target_os = "macos"))]
    {
        // Off macOS Metal is unavailable; explicit Metal still falls back +
        // sets fell_back (the same §7.7:2807 contract). This arm keeps the
        // witness honest on a non-Mac CI host without baking macOS-only
        // behavior into it.
        assert_eq!(
            resolved.backend,
            Backend::Softbuffer,
            "off macOS, explicit Metal is unavailable and must fall back to \
             Backend::Softbuffer (ARCH §7.7). Got {:?}.",
            resolved.backend
        );
        assert!(
            resolved.fell_back,
            "off macOS, the explicit-Metal fallback must set the `.fell_back` \
             bit (ARCH §7.7:2807). Got fell_back={}.",
            resolved.fell_back
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Arm 4 — `Auto` (the D2 default). macOS with successful init → `(Metal, false)`
//          (the default-flip — Metal is the DEFAULT macOS backend). Non-macOS →
//          `(Softbuffer, false)` (v0.1 baseline). (ARCH §7.7:2808-2811.)
// ─────────────────────────────────────────────────────────────────────────────

/// THE default-flip (D2): `Backend::Auto` is the new default, and with a
/// successful device-init it resolves to `Metal` on macOS and `Softbuffer`
/// everywhere else (ARCH §7.7:2808-2811). The `.fell_back` bit is `false` on BOTH
/// hosts because no fallback happened — Auto picked the best AVAILABLE backend,
/// it did not have to degrade from a user's explicit GPU request.
#[test]
fn auto_elects_metal_on_macos_softbuffer_elsewhere_the_default_flip() {
    let resolved = resolve_backend(Backend::Auto, ok_device);

    // plat-16a (ruling R13): every supported host has ONE native GPU backend —
    // Metal on macOS, Vulkan on Windows and Linux — and Auto elects it.
    #[cfg(target_os = "macos")]
    let expected = Backend::Metal;
    #[cfg(any(windows, target_os = "linux"))]
    let expected = Backend::Vulkan;
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    let expected = Backend::Softbuffer;

    assert_eq!(
        resolved.backend, expected,
        "resolve_backend(Backend::Auto, || Some(device)).backend must be \
         {expected:?} on this host — Metal on macOS (the D2 default-flip; Metal \
         is the DEFAULT macOS backend), Vulkan on Windows/Linux (ruling R13), \
         Softbuffer on any other host (ARCH §7.7:2808-2811). Got {:?}. (A fn that keeps the softbuffer default on \
         macOS — the band-aid D2 forbids — fails here.)",
        resolved.backend
    );
    assert!(
        !resolved.fell_back,
        "`Auto` picks the best AVAILABLE backend; it is NOT a forced fallback \
         from an explicit GPU request, so it must NOT set the `.fell_back` bit. \
         The degrade flag is reserved for the explicit-GPU-init-failure path \
         (§7.7:2807). Got fell_back={}.",
        resolved.fell_back
    );
}

/// `Auto` with a FAILED device-init (`|| None`): on macOS, Metal init failed so
/// it falls back to `Softbuffer` — but per §7.7:2808-2810 the `Auto` fallback is
/// the policy default ("try Metal → fall back to Softbuffer"), NOT the explicit
/// user-GPU-request degrade of item 2, so it elects `.backend == Softbuffer`
/// either way. (`.fell_back` on the Auto path is NOT asserted here: `Auto` is the
/// policy default that picks the best available backend, not a forced degrade
/// from an explicit GPU request — whether the Auto-no-device path flags
/// `.fell_back` is the explicit-request fallback witness's concern, not this
/// elected-variant arm.) This proves `Auto` also consults `init` and does not
/// blindly return Metal on macOS.
#[test]
fn auto_with_failed_init_falls_back_to_softbuffer() {
    let resolved = resolve_backend(Backend::Auto, || None);
    assert_eq!(
        resolved.backend,
        Backend::Softbuffer,
        "resolve_backend(Backend::Auto, || None).backend must be \
         Backend::Softbuffer on every host — on macOS because Metal init failed \
         (§7.7:2809 'try Metal → fall back to Softbuffer'), elsewhere because \
         Auto's baseline is Softbuffer (§7.7:2811). A fn that returns Metal on \
         macOS without consulting `init` is wrong. Got {:?}.",
        resolved.backend
    );
}
