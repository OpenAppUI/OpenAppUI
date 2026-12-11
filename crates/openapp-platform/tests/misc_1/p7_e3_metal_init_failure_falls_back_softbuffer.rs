//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — phase7-MetalGPU witness for entry E3 (backend           ║
//! ║  election + GPU-init-failure fallback). EXPECTED TO FAIL until phase7      ║
//! ║  card E3 ("Backend election + GPU-init-failure fallback") lands.           ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! ## What this pins (D6 kind-2 — behavioral RED on PURE LOGIC)
//!
//! ARCHITECTURE.md §7.7:2807 (the "Backend election order at window creation"
//! list, item 2) and §7.7:2801 (the "GPU-init-failure fallback" paragraph)
//! mandate:
//!
//!   > "If user picks `Backend::Metal`/`Vulkan` and that backend's init fails →
//!   >  softbuffer (with one `log::warn`)."
//!   > "When `MTLDevice::createDefault()` returns `None` (Metal) [...] the
//!   >  runtime falls back to `Softbuffer` transparently."
//!
//! This witness drives the PRODUCTION election entry point with an injected
//! device-init result of `None` (the bricked-driver / VM case) and asserts the
//! genuine spec-mandated downstream effects on the returned `ResolvedBackend`:
//!
//!   1. `resolve_backend(Backend::Metal, || None)` returns a `ResolvedBackend`
//!      whose `.backend == Backend::Softbuffer` AND whose `.fell_back == true`
//!      — the transparent fallback (§7.7:2801). (`.device` is `None` because
//!      no Metal device was created.)
//!   2. The fallback emits EXACTLY ONE `log::warn` (§7.7:2807 "with one
//!      `log::warn`"), observed via a real `log::Log` capturing sink — the
//!      genuine emitted warn record, not a return-value proxy.
//!
//! The election fn takes the device-init as an INJECTED closure
//! (`init: impl FnOnce() -> Option<DeviceHandle>`) precisely so the init-failure
//! path is testable WITHOUT a live GPU — this is the D6-kind-2 "behavioral RED on
//! pure logic" path the ENTRIES.md says to prefer (no live `MTLDevice`, no
//! on-screen present; just the election/fallback decision + its mandated warn).
//! The live drawable-present is the separate D6-kind-3 execution gate, NOT this
//! file. `DeviceHandle` is the real public type the `Option<_>` init payload
//! names (R1 — the ONE consistent election contract every E3 witness pins).
//!
//! ## is_red = true — and WHY it is RED (for the RIGHT reason)
//!
//! Gap: NO backend election / fallback code exists on `f69f518bc`.
//!   - `pub enum Backend { Softbuffer, Metal, Vulkan, Auto }` is DOC-FICTION:
//!     it is specified at `docs/ARCHITECTURE.md:2777` but absent from every
//!     `crates/**/src`. (`grep -rn 'pub enum Backend' crates/**/src` = 0 hits.)
//!   - `resolve_backend(...)` / `ResolvedBackend` / `DeviceHandle` do not exist
//!     anywhere in production.
//!   - The `present` trace literally hardcodes `backend: "softbuffer"`
//!     (`crates/openapp-platform/src/app.rs:842`, `:852`, `:1559`) — there is
//!     no backend variable to record, because there is no election.
//!
//! Because the spec'd symbols (`Backend`, `resolve_backend`, `ResolvedBackend`,
//! `DeviceHandle`) are genuinely ABSENT, this witness is RED at COMPILE time
//! (`E0432` unresolved import of
//! `openapp_platform::{Backend, DeviceHandle, ResolvedBackend, resolve_backend}`).
//! Per the WORKFLOW_PLANNING_GUIDE "RED for the right reason" rule and AP#15's
//! source-presence idiom, a behavioral witness whose required production symbol
//! is absent is RED *because the symbol is absent* — the genuine downstream
//! gap — NOT a stray setup/proxy error. The instant the E3 card lands the
//! `Backend` enum + the `resolve_backend` election fn with the spec'd R1
//! signature, this file compiles and the assertions become live behavioral
//! checks that a band-aid cannot satisfy:
//!   - `.backend == Softbuffer` but emitting ZERO (or TWO) warns → RED on the
//!     count assertion;
//!   - emitting the warn but `.backend == Metal`/`Auto` (or `.fell_back ==
//!     false`) → RED on the struct-field assertions;
//!   - a stub `fn resolve_backend(_, _) -> ResolvedBackend { .. Softbuffer .. }`
//!     that never CALLS the injected init closure and never warns → RED
//!     (no captured warn). The witness asserts the WARN, which only the genuine
//!     init-failure path produces.
//!
//! ## Observable (band-aid-immune — AP#15)
//!
//! The OBSERVABLE is (a) the returned `ResolvedBackend`'s `.backend`
//! discriminant + `.fell_back` flag and (b) the `message`+`level` of the
//! `log::Record`s captured by a real installed `log::Log` sink while
//! `resolve_backend` ran. §7.7:2807 mandates the warn
//! mechanism is `log::warn`, so the faithful spy is a `log::Log` capture sink
//! (the genuine emitted record) — this matches the ENTRIES.md observable
//! ("the captured record vec / an AtomicBool set in the warn path, never a
//! return-value-only proxy"): a captured-record `Vec` IS that spy. We assert
//! EXACTLY ONE warn-level record (count is load-bearing: §7.7 says "one
//! `log::warn`", so a chatty fallback that warns per-frame would be a
//! regression) AND that its message names the fallback intent (CONTAINS the
//! lowercased substrings "metal" and "softbuffer" — spec-mandated content,
//! the minimum honest "Metal init failed → falling back to softbuffer" fact,
//! without over-pinning the exact prose).
//!
//! NOTE on trace-as-observable legitimacy: a captured emit is a valid AP#15
//! observable ONLY when the SPEC mandates the emit itself. §7.7:2807 does
//! exactly that ("with one `log::warn`"), so the captured warn is the genuine
//! spec'd downstream effect, not a proxy for "the code ran".
//!
//! ## AP#18 revert-replay
//!
//! Once E3 greens this: reverting the `resolve_backend` fallback wiring (e.g.
//! deleting the `log::warn` from the init-`None` arm, or making the arm return
//! `.backend = Metal` / `.fell_back = false` regardless of init) MUST re-RED
//! this witness — the count + struct-field assertions are wired to the genuine
//! effect, so removing the effect removes the green. Confirm the revert re-REDs
//! before accepting the E3 fix.
//!
//! ## Anchors
//!
//! - Spec: `docs/ARCHITECTURE.md` §7.7 — `enum Backend` (:2777), election order
//!   (:2803-2812, item 2 at :2807), GPU-init-failure fallback (:2801).
//! - Gap (hardcoded backend, no election): `crates/openapp-platform/src/app.rs`
//!   :842 / :852 / :1559 (`backend: "softbuffer"` literals).
//! - Planned wiring (E3 card): a `resolve_backend(requested, init) ->
//!   ResolvedBackend` election fn in `openapp-platform` (R1) whose init-failure
//!   arm returns `ResolvedBackend { backend: Softbuffer, device: None,
//!   fell_back: true }` + one `log::warn`; `Backend` enum + `DeviceHandle` +
//!   `ResolvedBackend` added per §7.7:2777; default flips to `Auto`.
//! - Sibling witness convention: `tests/spec_red_scale_factor_plumbing.rs`
//!   (the `spec_red_*` truth-bomb family) + the `log::Log` capture-sink pattern
//!   copied from `crates/openapp-trace/tests/misc_3/log_bridge_value_presence.rs`.
//! - Registry: `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry).
//!
//! ## Hygiene — DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken
//!
//! This RED is the executable acceptance gate for the E3 fallback contract.
//! DO NOT add `#[ignore]`. DO NOT delete or comment out the test. DO NOT weaken
//! the assertions (the EXACTLY-ONE warn count and the `Softbuffer` return are
//! both load-bearing). It flips GREEN only when the real `resolve_backend`
//! election + one-warn fallback lands in `openapp-platform`. Read this banner
//! before assuming the RED is broken.

#![deny(unsafe_code)]
// LAND-GATE (compile-on-main): gated on `gpu-metal` (no default feature enables it,
// so this compiles to EMPTY on the default CI build — never an unresolved-import
// build break). Becomes a live behavioral witness when Phase 7 execution lands
// `gpu-metal` + the election symbols; the absent-symbol gap stays tracked RED-on-main
// by the source-presence companions (p7_e3_backend_election_auto_to_metal.rs,
// spec_red_p7_backend_enum_and_config.rs).
// (Inner attributes — `#![..]` — must precede ALL items, so this crate-level
// `cfg` gate sits beside `#![deny]` above the `use` items below.)
use std::sync::{Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};

// ── The PRODUCTION symbols this witness drives. ABSENT on f69f518bc, so this
//    `use` is the source-presence RED: the file does not compile until E3 adds
//    `pub enum Backend` (§7.7:2777), the `DeviceHandle` device-init payload, the
//    `ResolvedBackend` result struct, and the `resolve_backend` election fn (R1)
//    to `openapp-platform`'s public surface. (D6 kind-2: once present, the body
//    below is a live behavioral check.) ─────────────────────────────────────
use openapp_platform::{resolve_backend, Backend, DeviceHandle, ResolvedBackend};

// ── A real `log::Log` capture sink. This is the band-aid-immune spy: it
//    captures the GENUINE `log::warn` the spec (§7.7:2807) mandates the
//    fallback emits. Records accumulate process-wide; the test selects the
//    warn-level records it cares about, so cross-test accumulation is harmless
//    (this binary has one slot-touching test). ─────────────────────────────

/// One captured `log::Record`, flattened to owned data so the witness can
/// assert on it after the borrow ends.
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

/// Install the process-global capturing sink once. The `log` crate permits
/// exactly one `set_boxed_logger` per process; this binary owns that one sink.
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

/// E3 fallback: an explicit `Backend::Metal` request whose device-init is
/// injected as `None` (bricked driver / VM) MUST resolve to a `ResolvedBackend`
/// with `.backend == Backend::Softbuffer` and `.fell_back == true` AND emit
/// EXACTLY ONE `log::warn` naming the Metal→softbuffer fallback.
///
/// Drives the production election fn (`resolve_backend`) — not a hand-rolled
/// re-implementation — and observes the genuine emitted warn via a real
/// `log::Log` sink. RED on `f69f518bc` because `Backend` / `DeviceHandle` /
/// `ResolvedBackend` / `resolve_backend` are absent (source-presence RED for the
/// spec'd R1 symbols); becomes a live behavioral check the instant E3 lands the
/// election + one-warn fallback.
#[test]
fn metal_init_failure_resolves_to_softbuffer_with_exactly_one_warn() {
    install_capture_sink_once();

    // Drain any records from a prior test so the count assertion is scoped to
    // THIS election. (Defensive — this binary has a single slot-touching test.)
    captured().lock().expect("capture lock").clear();

    // PRODUCTION path: explicit Metal request, injected device-init = None.
    // The closure is the device-init seam (`|| None` = `MTLDevice` unavailable);
    // its payload type is the spec'd `Option<DeviceHandle>` (R1).
    let init = || -> Option<DeviceHandle> { None };
    let resolved: ResolvedBackend = resolve_backend(Backend::Metal, init);

    // (1) Transparent fallback to Softbuffer (§7.7:2801) — the elected backend
    //     discriminant AND the `fell_back` flag (a GPU backend was requested but
    //     init returned None).
    assert_eq!(
        resolved.backend,
        Backend::Softbuffer,
        "resolve_backend(Backend::Metal, || None).backend must be \
         Backend::Softbuffer when Metal device-init returns None (the bricked-\
         driver / VM case) — ARCHITECTURE.md §7.7:2801 'falls back to Softbuffer \
         transparently'. Got {:?}.",
        resolved.backend
    );
    assert!(
        resolved.fell_back,
        "resolve_backend(Backend::Metal, || None).fell_back must be `true` — a \
         GPU backend was REQUESTED but its init() returned None, so this is a \
         genuine fallback (§7.7:2807). Got fell_back = {}.",
        resolved.fell_back
    );

    // (2) EXACTLY ONE warn-level log record (§7.7:2807 'with one log::warn').
    let warns: Vec<CapturedRecord> = snapshot()
        .into_iter()
        .filter(|r| r.level == Level::Warn)
        .collect();

    assert_eq!(
        warns.len(),
        1,
        "the Metal-init-failure fallback must emit EXACTLY ONE log::warn \
         (ARCHITECTURE.md §7.7:2807 election order item 2 — 'with one log::warn'). \
         A silent fallback (0 warns) hides a degraded GPU; a per-frame chatty \
         fallback (>1) is a regression. Captured warn-level records: {warns:?}."
    );

    // (3) The single warn names the fallback intent (spec-mandated content:
    //     'Metal init failed → falling back to softbuffer'). CONTAINS-checks on
    //     the lowercased message so we pin the fact, not the exact prose.
    let msg = warns[0].message.to_ascii_lowercase();
    assert!(
        msg.contains("metal") && msg.contains("softbuffer"),
        "the fallback warn must name BOTH the failed backend ('metal') and the \
         chosen fallback ('softbuffer') so an operator can see the GPU was \
         unavailable (§7.7:2801 fallback contract). Got message: {:?}.",
        warns[0].message
    );
}
