//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — phase7-MetalGPU witness for entry E3 (backend           ║
//! ║  election + GPU-init-failure fallback). EXPECTED TO FAIL until phase7      ║
//! ║  card E3 ("Backend election + GPU-init-failure fallback") lands the        ║
//! ║  production `resolve_backend` election fn + `Backend`/`ResolvedBackend`.   ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! ## What this pins (D6 kind-2 — behavioral RED on PURE LOGIC)
//!
//! ENTRIES.md E3 (lines 128–143) + ARCHITECTURE.md §7.7 mandate the GPU-init-
//! failure fallback:
//!
//!   > §7.7:2801 — "When `MTLDevice::createDefault()` returns `None` (Metal)
//!   >   [...] the runtime falls back to `Softbuffer` transparently."
//!   > §7.7:2807 (election order, item 2) — "If user picks
//!   >   `Backend::Metal`/`Vulkan` and that backend's init fails → softbuffer
//!   >   (with one `log::warn`)."
//!
//! This witness drives the PRODUCTION election fn with an INJECTED device-init
//! result of `None` (the bricked-driver / VM case ENTRIES.md E3 + ARCH §7.7
//! call out) and asserts the two genuine spec-mandated downstream effects via
//! REAL observables — NOT a trace-as-proxy for "the code ran":
//!
//!   1. `resolve_backend(Backend::Metal, || None).backend == Backend::Softbuffer`
//!      — the transparent fallback (§7.7:2801). This is the REAL elected value
//!      (the discriminant the per-window backend field will be set from), not a
//!      proxy.
//!   2. The fallback fired, observed as a REAL STATE BIT: the `fell_back: bool`
//!      flag on the returned `ResolvedBackend` (R1 — the ONE consistent election
//!      contract every E3 witness pins). `fell_back == true` is the genuine
//!      "we degraded from a requested GPU backend" state the production redraw
//!      path reads to drive the single `log::warn`; it is a real struct field,
//!      not a return-value proxy for the elected-backend decision.
//!
//! The `init` closure is the device-init injection seam (`init: impl FnOnce()
//! -> Option<DeviceHandle>`) precisely so the init-failure path is testable
//! WITHOUT a live GPU — this is the D6-kind-2 "behavioral RED on pure logic"
//! path ENTRIES.md (lines 61–64) says to PREFER (no live `MTLDevice`, no on-
//! screen present; just the election/fallback decision + its mandated fallback
//! state-bit). The live drawable-present is the separate D6-kind-3 execution
//! gate (E1/E4/E5/E6), NOT this file.
//!
//! ## Relationship to the sibling E3 warn witness (complementary, not dup)
//!
//! `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs` pins the SAME
//! fallback contract through the OTHER spec'd observable surface: the same
//! `resolve_backend(Backend::Metal, || None) -> ResolvedBackend` (R1) + a real
//! `log::Log` capture sink that observes the genuine emitted `log::warn` record.
//! ENTRIES.md E3 admits BOTH faithful spies — "a captured-log spy OR the fn's
//! returned `fell_back: bool` flag" (task brief). This file owns the SECOND:
//! the returned `ResolvedBackend.fell_back` field IS the real state the redraw
//! path consults; the sibling owns the captured warn record. BOTH drive the ONE
//! canonical `resolve_backend -> ResolvedBackend` symbol, so the SAME execution
//! change greens them together (R1: no second `elect_backend`/`(Backend,bool)`
//! shape exists). Neither is reconciled away by `#[ignore]`.
//!
//! ## is_red = true — and WHY it is RED (for the RIGHT reason)
//!
//! Gap: NO backend election / fallback code exists on `f69f518bc`.
//!   - `pub enum Backend { Softbuffer, Metal, Vulkan, Auto }` is DOC-FICTION:
//!     specified at `docs/ARCHITECTURE.md:2776-2782` but absent from every
//!     `crates/**/src`. (`grep -rn 'enum Backend' crates/**/src` = 0 hits.)
//!   - `resolve_backend(...)` does not exist anywhere in production
//!     (`grep -rn 'resolve_backend' crates/**/src` = 0 hits; nor any
//!     `createDefault`/backend-election fn).
//!   - `DeviceHandle` / `ResolvedBackend` do not exist (`grep -rn 'DeviceHandle\|
//!     ResolvedBackend' crates/**/src` = 0 hits) — the device-init seam's
//!     `Option<DeviceHandle>` payload type and the `ResolvedBackend` result
//!     struct are part of E3's public surface (R1) and are also absent.
//!   - The only `backend:` tokens in `app.rs` are the string literals
//!     `backend: "softbuffer"` (`crates/openapp-platform/src/app.rs:842`,
//!     `:852`, `:1559`) — and these are `PlatformError::WindowCreation { backend
//!     }` ERROR TAGS, not an election result and not a `present` trace. There is
//!     no `Backend` *type* and no election fn; the runtime hard-wires softbuffer.
//!
//! Because the spec'd symbols (`Backend`, `resolve_backend`, `DeviceHandle`,
//! `ResolvedBackend`) are genuinely ABSENT, this witness is RED at COMPILE time
//! (`E0432` unresolved import of `openapp_platform::{Backend, DeviceHandle,
//! ResolvedBackend, resolve_backend}`). Per the WORKFLOW_PLANNING_GUIDE "RED for
//! the right reason" rule and AP#15's source-presence idiom, a behavioral
//! witness whose required production symbols are absent is RED *because the
//! symbols are absent* — the genuine downstream gap — NOT a stray setup/proxy
//! error. The instant the E3 card lands the `Backend` enum + the
//! `resolve_backend` election fn with the spec'd R1 signature, this file
//! compiles and the two assertions become live behavioral checks that a band-aid
//! CANNOT satisfy:
//!   - `.backend == Softbuffer` but `.fell_back == false` (a silent fallback
//!     that hides a degraded GPU) → RED on the `fell_back` assertion;
//!   - `.fell_back == true` but `.backend == Metal`/`Auto` (warning yet not
//!     actually falling back) → RED on the elected-variant assertion;
//!   - a stub `fn resolve_backend(_, _) -> ResolvedBackend` that never CALLS the
//!     injected `init` closure → RED (it cannot report `.fell_back == true`
//!     because it never observed the init failure it is supposed to be warning
//!     about). The witness asserts the `fell_back` BIT, which only the genuine
//!     init-failure path produces.
//!
//! ## Observable (band-aid-immune — AP#15)
//!
//! The OBSERVABLE is the `ResolvedBackend` struct the production `resolve_backend`
//! fn RETURNS when driven down the init-failure arm: (a) the `.backend` elected
//! discriminant (the real value the per-window backend field is set from) and
//! (b) the `.fell_back` boolean (a REAL STATE BIT — the production redraw path's
//! single `log::warn` is gated on exactly this bit, so it is the genuine
//! spec'd downstream effect of §7.7:2807, not a "did it run" proxy). ENTRIES.md
//! E3 names this exact observable ("the fn's returned `fell_back: bool` flag — a
//! REAL state bit, not a proxy"). We assert `.fell_back == true` (a single bit —
//! count-of-warns is enforced by the sibling log-capture witness; here the
//! contract is "the fallback SIGNALS a degrade", and `bool` is binary by
//! construction so a chatty per-frame warn cannot leak through THIS surface).
//!
//! ## AP#18 revert-replay
//!
//! Once E3 greens this: reverting the `resolve_backend` fallback wiring — making
//! the init-`None` arm return `.backend = Metal` (no actual fallback), or
//! `.fell_back = false` (silent fallback, no degrade bit) — MUST re-RED this
//! witness, because both assertions are wired to the genuine returned
//! `ResolvedBackend` struct. Confirm the revert re-REDs before accepting the E3
//! fix.
//!
//! ## Anchors
//!
//! - Spec: `docs/ARCHITECTURE.md` §7.7 — `enum Backend` (:2777), election order
//!   (:2803-2812, item 2 at :2807 "with one log::warn"), GPU-init-failure
//!   fallback (:2801 "falls back to Softbuffer transparently").
//! - Entry: `docs/build/phase7-MetalGPU/ENTRIES.md` E3 (lines 128–143).
//! - Gap (hardcoded backend, no election): `crates/openapp-platform/src/app.rs`
//!   :842 / :852 / :1559 — `backend: "softbuffer"` are `PlatformError`
//!   ERROR TAGS, not an election result.
//! - Planned wiring (E3 card): a new `crates/openapp-platform/src/backend.rs`
//!   with `#[non_exhaustive] pub enum Backend { Softbuffer, Metal, Vulkan, Auto }`
//!   + `pub struct DeviceHandle` + `pub struct ResolvedBackend { backend, device,
//!   fell_back }` + `pub fn resolve_backend(requested: Backend, init: impl
//!   FnOnce() -> Option<DeviceHandle>) -> ResolvedBackend` (R1) whose
//!   init-failure arm returns `ResolvedBackend { backend: Softbuffer, device:
//!   None, fell_back: true }` and drives one `log::warn`; re-exported from
//!   `crates/openapp-platform/src/lib.rs`.
//! - Sibling witness (the log-capture form of the SAME contract):
//!   `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs`.
//! - Registry: `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry, E3).
//!
//! ## Hygiene — DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken
//!
//! This RED is an executable acceptance gate for the E3 fallback contract.
//! DO NOT add `#[ignore]`. DO NOT delete or comment out the test. DO NOT weaken
//! the assertions (both the `.backend == Softbuffer` elected variant and the
//! `.fell_back == true` state bit are load-bearing). It flips GREEN only when the
//! real `resolve_backend` election + warn-on-fallback wiring lands in
//! `openapp-platform`.
//! Read this banner before assuming the RED is broken (per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` — "RED tests on `main` are the point").

#![forbid(unsafe_code)]

// ── The PRODUCTION symbols this witness drives. ALL FOUR are ABSENT on
//    `f69f518bc`, so this `use` is the source-presence RED: the file does not
//    compile until E3 adds, to `openapp-platform`'s public surface, the
//    `Backend` enum (§7.7:2777), the `DeviceHandle` device-init payload type,
//    the `ResolvedBackend` result struct, and the `resolve_backend` election fn
//    with the spec'd R1 signature. (D6 kind-2: once present, the body below is a
//    live behavioral check a band-aid cannot satisfy.) ──────────────────────────
// LAND-GATE (compile-on-main): gated on `gpu-metal` (no default feature enables it,
// so this compiles to EMPTY on the default CI build — never an unresolved-import
// build break). Becomes a live behavioral witness when Phase 7 execution lands
// `gpu-metal` + the election symbols; the absent-symbol gap stays tracked RED-on-main
// by the source-presence companions (p7_e3_backend_election_auto_to_metal.rs,
// spec_red_p7_backend_enum_and_config.rs).
use openapp_platform::{resolve_backend, Backend, DeviceHandle, ResolvedBackend};

/// E3 fallback: an explicit `Backend::Metal` request whose device-init is
/// injected as `None` (the bricked-driver / VM case — ARCH §7.7:2801) MUST
/// resolve to a `ResolvedBackend` with `.backend == Backend::Softbuffer` AND
/// `.fell_back == true` (the real state bit the production redraw path gates its
/// single `log::warn` on, ARCH §7.7:2807).
///
/// Drives the production election fn (`resolve_backend`) — not a hand-rolled
/// re-implementation — and observes the genuine returned `ResolvedBackend`
/// struct. RED on `f69f518bc` because `Backend` / `resolve_backend` /
/// `DeviceHandle` / `ResolvedBackend` are absent (source-presence RED for the
/// spec'd R1 symbols); becomes a live behavioral check the instant E3 lands the
/// election fn.
///
/// Thread-affinity: `resolve_backend` is PURE election logic (it touches no
/// winit / NSApp / openapp-signals main-thread-pinned runtime — the device-init
/// is an injected closure, here `|| None`), so this test needs NO `on_main`
/// singleton worker (matching the sibling
/// `p7_e3_metal_init_failure_falls_back_softbuffer.rs`, which also runs the
/// election directly on the test thread).
#[test]
fn metal_init_failure_elects_softbuffer_and_sets_the_fell_back_state_bit() {
    // The device-init seam (`init: impl FnOnce() -> Option<DeviceHandle>`):
    // `|| None` models `MTLDevice::createDefault()` returning `None`. Typed
    // explicitly so the witness pins the `Option<DeviceHandle>` payload type
    // that is part of E3's public surface (R1).
    let init = || -> Option<DeviceHandle> { None };

    // PRODUCTION path: explicit Metal request, injected device-init = None.
    let resolved: ResolvedBackend = resolve_backend(Backend::Metal, init);

    // ── DOWNSTREAM ASSERTION 1 (real value): transparent fallback to
    //    Softbuffer (§7.7:2801). This is the elected discriminant the per-window
    //    backend field is set from — the genuine decision, not a proxy. ────────
    assert_eq!(
        resolved.backend,
        Backend::Softbuffer,
        "resolve_backend(Backend::Metal, || None).backend must be \
         Backend::Softbuffer when Metal device-init returns None (the \
         bricked-driver / VM case) — ARCHITECTURE.md §7.7:2801 'falls back to \
         Softbuffer transparently'. Got .backend = {:?}. (RED until phase7 E3 \
         lands the election fn.)",
        resolved.backend
    );

    // ── DOWNSTREAM ASSERTION 2 (real state bit): the fallback SIGNALLED a
    //    degrade. `.fell_back` is the genuine bit the production redraw path
    //    gates its single `log::warn` on (§7.7:2807 'with one log::warn'); it is
    //    NOT a return-value proxy for the election decision — a silent fallback
    //    (`.fell_back == false`) hides a degraded GPU from the operator and is
    //    the band-aid this assertion forbids. ─────────────────────────────────
    assert!(
        resolved.fell_back,
        "resolve_backend(Backend::Metal, || None) elected Softbuffer but \
         reported .fell_back == false — the Metal-init-failure fallback MUST \
         signal the degrade (ARCHITECTURE.md §7.7:2807 election order item 2, \
         'with one log::warn'; the returned `.fell_back` bit is the real state \
         the redraw path drives that warn from). A silent fallback hides a \
         degraded GPU. (RED until phase7 E3 wires the fell_back bit.)"
    );
}
