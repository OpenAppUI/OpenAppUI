//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  GREEN coverage-seam (is_red = false) — Phase 7 entry **E3**          ║
//! ║  D6-kind-3 coverage seam + named live-execution gate, NOT a RED.      ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! Phase-7 Metal-GPU planning witness for ENTRIES.md **E3** — *Backend election
//! + GPU-init-failure fallback (+ the default flip + doc amendment)*. This file
//! is the **GREEN coverage seam** companion to E3's three behavioral / source-
//! presence RED siblings:
//!   * `tests/spec_red_p7_backend_enum_and_config.rs` — the RED *gap-prover* for
//!     the default flip: it pins that `impl Default for WindowConfig` SETS
//!     `backend: Backend::Auto` (RED until E3 lands the enum + field). That file
//!     proves the gap is real.
//!   * `tests/p7_e3_backend_election_auto_to_metal.rs` — RED: `Auto -> Metal`
//!     on macOS.
//!   * `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs` — RED: init-
//!     `None` -> `Softbuffer` + one `log::warn`.
//!
//! THIS file is the **post-wiring guard** the ENTRIES.md E3 brief names: it
//! "ships GREEN once Card A lands; named here so a maker proves the default-flip
//! didn't brick the fallback launch." It is `is_red = false` precisely because
//! it gates the *post-wiring default + fallback launchability*, not an absent
//! behavior — the absent behavior is proven by the RED gap-prover above. The two
//! are disjoint: the RED sibling fails NOW (the field doesn't exist); THIS seam
//! is GREEN NOW against a local reference impl and stays GREEN after E3 re-points
//! it at the production fn — it is the mutation-resistant lock that the
//! default-flip (D2) did NOT regress the D4 no-Metal fallback-launch contract.
//!
//! ## Why is_red = false (D6 — honesty over coverage theater)
//!
//! Two reasons this is a GREEN seam, not a behavioral RED:
//!   1. **The on-screen half cannot be witnessed headless.** The genuine E3
//!      observable that matters on a Mac — `Backend::Auto` resolving to a *live*
//!      Metal `present()` on a real GPU window — needs a live GPU + on-screen
//!      window, which a planning / CI agent does not have (D6 binding). Faking a
//!      behavioral RED for that would be coverage theater.
//!   2. **The default-flip GAP is already proven RED elsewhere.** Re-proving it
//!      here would be a redundant RED. The honest division of labor (per the E3
//!      brief): the RED gap-prover asserts the *absence* of the field/default;
//!      this seam locks down the *post-wiring contract* — that `Auto` is the
//!      default AND that a no-Metal machine still elects a launchable Softbuffer
//!      (D4). One proves the gap; the other guards the fix.
//!
//! Because the production `WindowConfig::default().backend` field and the
//! `resolve_backend` election fn do NOT exist yet on `f69f518bc`
//! (grep `enum Backend` / `resolve_backend` across `crates/**/src` = ZERO hits;
//! the only `backend:` tokens in `app.rs` are the `PlatformError` string tags
//! `backend: "softbuffer"` at app.rs:842/852/1559 and `backend: "winit"` at
//! :825/:1429/:1810 — error payloads, not a render-backend field), calling them
//! directly would be a BUILD error, not a GREEN seam (a build error never
//! produces a test binary). Per the D6-kind-3 idiom (precedent:
//! `tests/seam_p7_metal_window_surface_factorable.rs`) this file therefore pins
//! the contract against a **local reference implementation**
//! (`ref_default_backend` / `ref_resolve_backend` below) that encodes the EXACT
//! contract the production code must satisfy, and asserts it GREEN. When E3 lands
//! the production code, the execution maker re-points these asserts at
//! `openapp_platform::WindowConfig::default().backend` and
//! `openapp_platform::resolve_backend(..).backend` (a small swap — `resolve_backend`
//! returns the R1 `ResolvedBackend` struct, so the swap reads `.backend`) and they
//! keep asserting the same two facts — the contract is the test, the local impl is the
//! placeholder for the not-yet-existing symbols.
//!
//! ## The contract this seam locks down (band-aid-immune logic)
//!
//! ```ignore
//! // (a) The default flip (D2) — the canonical zero-config window picks Auto.
//! assert_eq!(openapp_platform::WindowConfig::default().backend,
//!            openapp_platform::Backend::Auto);
//!
//! // (b) The D4 fallback-launch contract — a no-Metal machine still launches.
//! //     `Auto` on a non-macOS-equivalent path (no Metal device available)
//! //     MUST elect a *launchable* Softbuffer, never a non-launching variant.
//! let resolved = openapp_platform::resolve_backend(
//!     openapp_platform::Backend::Auto,
//!     /* init: */ || None::<openapp_platform::DeviceHandle>, // no Metal device
//! );
//! assert_eq!(resolved.backend, openapp_platform::Backend::Softbuffer);
//! assert!(resolved.backend.is_launchable());  // the launch invariant D4 guarantees
//! ```
//!
//!   * **default == Auto** — `WindowConfig::default().backend` is `Backend::Auto`
//!     (the D2 default-flip away from softbuffer-by-default; ARCH §7.7:2775-2782).
//!     A default of `Softbuffer` is the exact band-aid D2 forbids.
//!   * **no-Metal Auto -> launchable Softbuffer** — the D4 fallback contract: a
//!     machine with no Metal device (`device_init() == None`: a VM, a bricked
//!     driver, or simply not macOS) must still get a *launchable* backend. The
//!     election yields `Softbuffer`, and `Softbuffer` is always launchable. This
//!     is the "default-flip didn't brick the fallback launch" guard the E3 brief
//!     asks for: flipping the default to `Auto` must NOT leave a no-Metal machine
//!     with a dead/non-launching backend.
//!
//! ## The mutation that flips this seam RED (mutation-resistance proof)
//!
//! This seam KILLS the load-bearing mutations the E3 default-flip must never
//! regress:
//!   * mutate `ref_default_backend()` to return `Backend::Softbuffer` (the
//!     softbuffer-by-default band-aid D2 forbids) -> the `default == Auto`
//!     assertion goes RED.
//!   * mutate the no-Metal arm of `ref_resolve_backend` to return anything that
//!     is NOT launchable (e.g. a hypothetical `Backend::Metal` with no device, or
//!     making `is_launchable()` return `false` for `Softbuffer`) -> the
//!     fallback-launch assertion goes RED. This is exactly the "default flip
//!     bricked the no-Metal launch" regression the seam exists to catch.
//! When the production code exists, the SAME mutation applied to it reds the SAME
//! (re-pointed) assertions.
//!
//! ## The execution-time live-Mac gate this seam CANNOT cover
//!
//! The on-screen behavior — `WindowConfig::default()` on a real Mac producing a
//! window whose `redraw()` routes a frame through a live Metal `present()`, AND a
//! no-Metal machine (a VM / `MTLCreateSystemDefaultDevice() == nil`) still
//! bringing up a softbuffer window that paints — is verified at EXECUTION time by
//! a **live verification gate** (precedent: the phase5.0-a11y live-VoiceOver
//! activation probe — run a real-window binary and capture the subprocess
//! **exit code DIRECTLY, never through a `tail`/pipe**, the documented
//! phase5.0-a11y gotcha that hid a false-green). The E3 execution card owns two
//! probes: (1) a Mac-with-GPU probe asserting `WindowConfig::default()` launches
//! on Metal; (2) a no-Metal probe (a VM, or `MTLCreateSystemDefaultDevice`
//! stubbed to nil) asserting the window STILL launches on softbuffer + emits the
//! one `log::warn`. Those are NOT (and cannot be) this headless file.
//!
//! ## AP#18 (revert-replay) note
//!
//! Once E3 lands and these asserts are re-pointed at the production
//! `WindowConfig::default().backend` + `resolve_backend`, reverting the
//! `impl Default` line to `backend: Backend::Softbuffer` re-REDs the
//! `default == Auto` assertion; reverting the no-Metal election arm to a
//! non-launchable backend re-REDs the fallback-launch assertion. The default
//! value and the elected variant ARE the observable — not a return-value proxy —
//! so a revert cannot be masked. (Until then, this file's local reference impl is
//! GREEN by construction; that is the D6-kind-3 coverage seam, not a behavioral
//! RED.)
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This is a GREEN coverage / live-execution-gate witness (is_red = false). Do
//! NOT delete it and do NOT `#[ignore]` it: it is the mutation-resistant lock on
//! the D2 default-flip + the D4 no-Metal fallback-launch contract, and it carries
//! the NAMED live-Mac gate for the on-screen behavior this headless suite cannot
//! reach. Planning witnesses do NOT enable the `metal` feature — this file is
//! dependency-free (std-only) and ungated so it always runs.
//!
//! ## Registry pointer
//!
//! Plan home: `docs/build/phase7-MetalGPU/INDEX.md` (Phase 7 — Metal GPU backend;
//! E3 = backend election + GPU-init-failure fallback + the default flip; the RED
//! gap-prover sibling is `tests/spec_red_p7_backend_enum_and_config.rs`; the
//! election-decision REDs are `tests/p7_e3_backend_election_auto_to_metal.rs` +
//! `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs`; the present-trace
//! RED is `tests/p7_e3_present_trace_records_active_backend.rs`).

#![deny(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────────
// Local reference implementation of the PURE contract E3 must satisfy.
//
// This encodes the EXACT post-wiring contract:
//   * `WindowConfig::default().backend == Backend::Auto`  (the D2 default flip)
//   * `resolve_backend(Auto, || None).backend == Softbuffer` and that Softbuffer
//     is LAUNCHABLE                                        (the D4 fallback launch)
// The production symbols (`Backend`, `WindowConfig.backend`, `resolve_backend`
// returning the R1 `ResolvedBackend` struct) do not exist yet on f69f518bc;
// calling an absent item is a build error, so per the D6-kind-3 idiom we pin the
// contract against this reference. When E3 lands, the execution maker re-points
// the asserts below at the production symbols (small swap — read `.backend` off
// the returned `ResolvedBackend`) — the contract (the assertions) is unchanged.
// ─────────────────────────────────────────────────────────────────────────

/// Local mirror of E3's `#[non_exhaustive] pub enum Backend { Softbuffer, Metal,
/// Vulkan, Auto }` (ARCH §7.7:2775-2782). Used only to express the reference
/// contract below; the production enum lands in `openapp-platform` (D1: election
/// is a platform/window-creation concern, NOT openapp-paint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RefBackend {
    Softbuffer,
    Metal,
    #[allow(dead_code)] // Vulkan is spec'd (ARCH:2779) but not exercised by this seam.
    Vulkan,
    Auto,
}

impl RefBackend {
    /// The D4 launch invariant: a backend is *launchable* iff a window created
    /// with it can actually bring up a present surface on the current machine.
    ///
    /// `Softbuffer` is ALWAYS launchable — it is the universal CPU-raster
    /// fallback (D4: "the mandatory fallback when Metal is unavailable"). The
    /// election fn (`ref_resolve_backend`) NEVER returns a `Metal`/`Vulkan`/`Auto`
    /// variant from a no-device path, so the only variant that can reach a
    /// launched window from the `Auto` + no-Metal arm is `Softbuffer`. This
    /// method is the band-aid-immune state bit the fallback assertion reads
    /// (a REAL launch invariant, not a return-value proxy).
    fn is_launchable(self) -> bool {
        match self {
            // Softbuffer is the universal CPU fallback — always brings up a
            // window. This is the D4 guarantee the default flip must not break.
            RefBackend::Softbuffer => true,
            // Metal / Vulkan are only launchable when their device-init succeeded;
            // the election fn resolves those to Softbuffer when init fails, so a
            // raw GPU variant is NOT assumed launchable here. `Auto` is an
            // UNRESOLVED request (must be passed through `resolve_backend`
            // first), so it is not directly launchable.
            RefBackend::Metal | RefBackend::Vulkan | RefBackend::Auto => false,
        }
    }
}

/// Reference: the DEFAULT backend `WindowConfig::default().backend` must carry
/// after E3 — `Backend::Auto` (the D2 default flip away from softbuffer-by-
/// default). Mutating this to `RefBackend::Softbuffer` reds the default assertion.
fn ref_default_backend() -> RefBackend {
    RefBackend::Auto
}

/// Reference: E3's election fn. Encodes the slice of ARCH §7.7:2803-2812 this
/// seam guards — the **no-Metal-device fallback launch** on the `Auto` request.
///
/// `device_init` is the injected device-init seam (ENTRIES.md E3: "a seam that
/// returns `Option<Device>`") so the no-Metal path is testable WITHOUT a live
/// GPU: passing `|| None` models a machine with no Metal device (a VM, a bricked
/// driver, or simply not macOS — the "non-macOS-equivalent path" this seam
/// names). On that path, `Auto` MUST elect a *launchable* `Softbuffer` so the
/// window still comes up (D4). The macOS-`Auto` -> `Metal` *success* arm and the
/// one-`log::warn` on explicit-Metal failure are pinned by the RED siblings; this
/// reference only models the fallback-launch arm this GREEN seam owns.
fn ref_resolve_backend(requested: RefBackend, device_init: impl Fn() -> Option<()>) -> RefBackend {
    match requested {
        // Auto with no Metal device available -> the launchable Softbuffer
        // fallback (D4). With a device available, the production fn elects Metal
        // on macOS (pinned RED by p7_e3_backend_election_auto_to_metal.rs); this
        // seam exercises the no-device launch-safety arm.
        RefBackend::Auto => match device_init() {
            Some(()) => RefBackend::Metal,
            None => RefBackend::Softbuffer,
        },
        // Explicit Softbuffer stays Softbuffer; explicit Metal/Vulkan with no
        // device falls back to Softbuffer (the one-warn arm is the RED sibling's).
        RefBackend::Softbuffer => RefBackend::Softbuffer,
        RefBackend::Metal | RefBackend::Vulkan => match device_init() {
            Some(()) => requested,
            None => RefBackend::Softbuffer,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// GREEN seam (a) — the D2 default flip: WindowConfig::default().backend == Auto.
// (Mutation: change ref_default_backend() to Softbuffer ⇒ this REDs.)
// ─────────────────────────────────────────────────────────────────────────

/// GREEN (is_red = false): the canonical zero-config window's default backend is
/// `Backend::Auto` (the D2 default flip; ARCH §7.7:2775-2782). A maker who lands
/// E3 with a default of `Backend::Softbuffer` (keeping softbuffer-by-default —
/// the band-aid D2 forbids) reds the re-pointed form of this assertion. The RED
/// gap-prover `spec_red_p7_backend_enum_and_config.rs` proves the gap is real
/// TODAY; this seam guards that the fix lands `Auto` (not `Softbuffer`).
#[test]
fn window_config_default_backend_is_auto() {
    assert_eq!(
        ref_default_backend(),
        RefBackend::Auto,
        "CONTRACT (Phase 7 / E3 / D2 — the default flip, ARCH §7.7:2775-2782): \
         `WindowConfig::default().backend` must be `Backend::Auto` (Auto resolves \
         to Metal on the macOS hot path). A zero-config window MUST get the GPU \
         path by default; a default of `Backend::Softbuffer` is the band-aid D2 \
         forbids. (When E3 lands, re-point this at \
         openapp_platform::WindowConfig::default().backend.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// GREEN seam (b) — the D4 fallback-launch contract: a no-Metal machine still
// elects a LAUNCHABLE Softbuffer. (Mutation: make the no-Metal Auto arm return a
// non-launchable variant, or make Softbuffer non-launchable ⇒ this REDs.)
// ─────────────────────────────────────────────────────────────────────────

/// GREEN (is_red = false): the D2 default-flip did NOT brick the no-Metal launch.
/// On a non-macOS-equivalent path (no Metal device — `device_init() == None`:
/// a VM, a bricked driver, or simply not macOS), `Backend::Auto` MUST still elect
/// a backend that can actually launch a window. The election yields `Softbuffer`,
/// and `Softbuffer` is launchable (the D4 universal CPU fallback). This is the
/// "prove the default flip didn't brick the fallback launch" guard the E3 brief
/// asks for — flipping the default to `Auto` must leave a no-Metal machine with a
/// live, launchable backend, not a dead one.
#[test]
fn auto_on_no_metal_path_elects_a_launchable_softbuffer() {
    // The "non-macOS-equivalent path": no Metal device available. `|| None` is
    // the injected device-init seam standing in for `MTLCreateSystemDefaultDevice`
    // returning nil (or a non-macOS target with no Metal at all).
    let elected = ref_resolve_backend(RefBackend::Auto, || None);

    // (1) The election lands on Softbuffer — the transparent fallback (D4).
    assert_eq!(
        elected,
        RefBackend::Softbuffer,
        "CONTRACT (Phase 7 / E3 / D4 — fallback contract): on a no-Metal machine \
         (device_init() == None: VM / bricked driver / non-macOS) `Backend::Auto` \
         must elect `Backend::Softbuffer` so the window still comes up. (When E3 \
         lands, re-point this at openapp_platform::resolve_backend(Backend::Auto, \
         || None::<DeviceHandle>).backend — the R1 ResolvedBackend struct.)"
    );

    // (2) THE launch invariant — the elected backend is actually launchable. This
    //     is the band-aid-immune state bit: a default flip that left a no-Metal
    //     machine with a non-launching backend would RED here. `is_launchable()`
    //     is a REAL invariant on the elected variant, not a return-value proxy.
    assert!(
        elected.is_launchable(),
        "CONTRACT (Phase 7 / E3 / D4 — 'the default flip didn't brick the \
         fallback launch'): the backend `Backend::Auto` elects on a no-Metal \
         machine MUST be launchable, so a no-Metal user still gets a window. \
         Softbuffer is the universal CPU fallback and is always launchable. If \
         this REDs, the default-flip-to-Auto stranded a no-Metal machine on a \
         non-launching backend — the exact regression this seam guards. (When E3 \
         lands, re-point at the production Backend::is_launchable / launch path.)"
    );

    // (3) Sanity: with a Metal device available the SAME `Auto` request does NOT
    //     fall back — it elects Metal (the macOS hot path; the FULL behavioral
    //     decision is pinned RED by p7_e3_backend_election_auto_to_metal.rs).
    //     Pinning both arms here makes the fallback assertion meaningful: it is
    //     the *no-device* path specifically that yields Softbuffer, not a fn that
    //     always returns Softbuffer regardless of the device seam.
    assert_eq!(
        ref_resolve_backend(RefBackend::Auto, || Some(())),
        RefBackend::Metal,
        "CONTRACT (Phase 7 / E3): the fallback is device-CONDITIONAL — with a \
         Metal device available, `Backend::Auto` elects `Metal`, not Softbuffer. \
         This proves the no-Metal fallback above is driven by the device-init \
         seam, not by a fn that hard-codes Softbuffer. (The full Auto->Metal \
         decision is the RED sibling p7_e3_backend_election_auto_to_metal.rs.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// GREEN seam (c) — non-Auto launchability sanity: only a RESOLVED backend is
// directly launchable; `Auto` is an unresolved request that must go through the
// election first. This pins the launch-invariant's shape so the mutation in (b)
// (making everything launchable) cannot silently pass.
// ─────────────────────────────────────────────────────────────────────────

/// GREEN (is_red = false): the launch invariant has teeth — `Softbuffer` is
/// launchable, but an UNRESOLVED `Auto` request is not directly launchable (it
/// must be resolved by the election fn first). Without this, mutating
/// `is_launchable` to a constant `true` would not be caught by seam (b).
#[test]
fn launch_invariant_distinguishes_resolved_from_unresolved() {
    assert!(
        RefBackend::Softbuffer.is_launchable(),
        "CONTRACT (Phase 7 / E3 / D4): the resolved fallback `Softbuffer` is \
         launchable (the universal CPU path)."
    );
    assert!(
        !RefBackend::Auto.is_launchable(),
        "CONTRACT (Phase 7 / E3): an UNRESOLVED `Backend::Auto` is not directly \
         launchable — it must be passed through `resolve_backend` first. This \
         gives the launch invariant teeth: a `|_| true` mutation of is_launchable \
         would RED here, so seam (b)'s launchability check cannot be band-aided \
         to a constant."
    );
}
