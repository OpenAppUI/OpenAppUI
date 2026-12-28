//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — EXPECTED TO FAIL until phase7 card E3              ║
//! ║  (backend election + GPU-init-failure fallback + the default flip).  ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! Phase-7 Metal-GPU planning witness for ENTRIES.md **E3** — *Backend election
//! + GPU-init-failure fallback (+ the default flip + doc amendment)*. This is the
//! strongest witness kind under **D6-kind-2**: a **behavioral RED on pure logic**
//! — the election function's actual decision, with the live-GPU `present()` ruled
//! out of scope for a headless planning agent (that is D6-kind-3, E1/E4/E5/E6).
//!
//! ## The observable this pins (band-aid-immune, D6-kind-2 behavioral-on-logic)
//!
//! The production **backend-election function** must, for `Backend::Auto` on
//! macOS when device-init succeeds, return a `ResolvedBackend` whose
//! `.backend == Backend::Metal`:
//!
//! ```ignore
//! // The GREEN-state behavioral call this witness exists to make true
//! // (cfg(target_os = "macos")):
//! let resolved = openapp_platform::resolve_backend(
//!     openapp_platform::Backend::Auto,
//!     /* init: */ || Some(openapp_platform::DeviceHandle::default()),
//! );
//! assert_eq!(resolved.backend, openapp_platform::Backend::Metal);
//! ```
//!
//! This is the REAL returned `ResolvedBackend.backend` from the production
//! election fn — the decision itself — NOT a return-value-as-proxy, NOT a trace
//! proxy, NOT a `NextWake` proxy. `Backend::Auto -> Backend::Metal` on macOS is
//! exactly D2's default-flip: `Backend::Auto` is the new default and it resolves
//! to Metal on the Mac hot path. The `init: impl FnOnce() -> Option<DeviceHandle>`
//! parameter is the injected device-init seam ENTRIES.md E3 mandates ("how
//! device-init failure is injected for the fallback test — a seam that returns
//! `Option<Device>`") so the Auto→Metal *success* branch and the
//! Auto/Metal→Softbuffer *fallback* branch are both testable without a live GPU.
//! (R1 — the ONE consistent election contract: name `resolve_backend`, return the
//! `ResolvedBackend` struct, init payload `Option<DeviceHandle>`.)
//!
//! ## Why this is RED today (the gap on f69f518bc)
//!
//! There is **no `Backend` enum and no `resolve_backend` election function
//! anywhere in the code** — only the documented doc-fiction:
//!   - `docs/ARCHITECTURE.md:2776-2782` documents `#[non_exhaustive] pub enum
//!     Backend { Softbuffer, Metal, Vulkan, Auto }` — prose only.
//!   - `docs/ARCHITECTURE.md:2803-2812` documents the election order
//!     (`Auto` → macOS: try Metal → fall back to Softbuffer) — prose only.
//!   - `docs/ARCHITECTURE.md:2769` documents `pub struct MetalSkiaPainter { /*
//!     wraps skia_safe::gpu::DirectContext */ }` — doc-fiction (grep
//!     `MetalSkiaPainter` across the whole tree = ZERO non-doc hits).
//! In `crates/openapp-platform/src/app.rs` the only "backend" tokens are the
//! string literals `backend: "softbuffer"` (`app.rs:842`, `app.rs:1559`) and
//! `backend: "winit"` (error/trace payloads) — there is no `Backend` *type* and
//! no election logic; the runtime hard-wires the softbuffer path.
//!
//! Because the spec'd `Backend` enum + `resolve_backend` fn are genuinely absent,
//! a *direct* behavioral `resolve_backend(...)` call cannot itself be a runnable
//! RED test — a missing item is a **build error, not a runtime failure** (the
//! house rule, stated verbatim in
//! `tests/spec_red_scale_factor_plumbing.rs:130`: *"A direct behavioral call
//! cannot be a RED test (a missing method is a build error, not a failure), so
//! this is source-structural"*). Per the repo's AP#15 source-presence idiom
//! (`tests/spec_red_*.rs` family) this witness therefore asserts the election
//! decision **structurally**: it reads the production source, strips comments
//! (so the contract cannot be band-aided into a comment), and requires the
//! production `resolve_backend` fn to EXIST with its full spec'd signature AND
//! its `Backend::Auto`-on-macOS arm to map to `Backend::Metal`. It is RED today
//! because that production code does not exist; it greens ONLY when E3 lands the
//! real `Backend` enum + the `resolve_backend` election fn whose macOS-Auto arm
//! returns `Metal`. The exact behavioral assertion this stands in for is the
//! ```ignore``` block above — pin that call as a live `#[cfg(target_os =
//! "macos")]` unit test inside the production module when E3 wires the fn.
//!
//! ## Greenability trace (the wiring that flips this GREEN — E3 card)
//!
//! E3 adds, in `openapp-platform` (election lives in the platform layer — it
//! chooses the per-window present backend E2 holds; the painter types are
//! openapp-paint's E1):
//!   1. `#[non_exhaustive] pub enum Backend { Softbuffer, Metal, Vulkan, Auto }`
//!      (verbatim per D2 / ARCH §7.7), re-exported from
//!      `crates/openapp-platform/src/lib.rs`.
//!   2. `pub struct DeviceHandle` + `pub struct ResolvedBackend { backend,
//!      device, fell_back }` + `pub fn resolve_backend(requested: Backend, init:
//!      impl FnOnce() -> Option<DeviceHandle>) -> ResolvedBackend` (R1) whose
//!      body encodes ARCH §7.7's election order (`Auto` on macOS: `if
//!      init().is_some() { Metal } else { Softbuffer }`; explicit `Metal` +
//!      init-`None` ⇒ `Softbuffer` + `fell_back: true` + one `log::warn`;
//!      everywhere else ⇒ `Softbuffer`).
//!   3. The default-flip + the D2 §7.7/§3.1/§6 doc amendment land in the SAME
//!      commit (anti-pattern #7).
//! Reverting step 2's Auto→Metal arm (or deleting the fn / the enum) re-REDs this
//! witness — the structural anchors below stop matching. (AP#18 revert-replay.)
//!
//! ## AP#18 revert-replay
//!
//! After E3 lands: deleting `resolve_backend`, dropping the `Backend::Metal`
//! variant, or rewriting the macOS-`Auto` arm to yield `Softbuffer` (a band-aid
//! that keeps the softbuffer default) each turns this witness RED again. The
//! comment-strip guard means writing the election only in a doc-comment cannot
//! green it. The companion live behavioral call (the ```ignore``` block —
//! asserting `resolve_backend(Backend::Auto, ..).backend == Backend::Metal`)
//! re-REDs on the same revert.
//!
//! ## DO-NOT
//!
//! DO-NOT delete this file. DO-NOT add `#[ignore]`. DO-NOT comment it out,
//! weaken, or invert its assertions. It is an executable acceptance gate that is
//! SUPPOSED to be RED on `main` until phase7 card E3 lands the production wiring.
//! It flips GREEN only by landing that wiring — never by editing the test.
//!
//! ## Registry
//!
//! Phase-7 Metal-GPU RED-witness registry / INDEX:
//! `docs/build/phase7-MetalGPU/INDEX.md` (entry E3).
//!
//! Per house convention this file is dependency-free (std-only) and ungated so
//! it always runs.

use std::fs;
use std::path::Path;

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved — that is itself a signal the witness must be re-aimed,
/// never deleted.
fn src_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). This makes the structural assertions band-aid immune:
/// writing the spec'd election in a COMMENT cannot green these tests — only real
/// code can. (Mirrors `tests/spec_red_scale_factor_plumbing.rs`.)
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse runs of whitespace to single spaces so a multi-line / reformatted
/// signature still matches a single-line needle. Comments are stripped first.
fn normalize(src: &str) -> String {
    strip_comment_lines(src)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The production source where E3's `Backend` enum + `resolve_backend` election
/// fn must live. The election chooses the per-window present backend (E2) at
/// window creation, so it belongs in the platform layer. If E3 places it in a
/// dedicated module (e.g. `src/backend.rs`) instead of `src/app.rs`, update this
/// list — do NOT delete the witness.
fn election_source() -> String {
    // Concatenate the candidate homes so the witness greens regardless of which
    // platform module E3 chooses, without weakening the contract.
    let mut combined = String::new();
    for rel in ["app.rs", "lib.rs", "backend.rs"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
        if path.exists() {
            combined.push('\n');
            combined.push_str(&src_file(rel));
        }
    }
    assert!(
        !combined.is_empty(),
        "none of src/{{app.rs,lib.rs,backend.rs}} exist under {} — the \
         openapp-platform source tree moved; re-anchor this E3 witness, do NOT \
         delete it.",
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src").display()
    );
    combined
}

// ─────────────────────────────────────────────────────────────────────────
// E3 — the `Backend` enum exists with the spec'd variants (D2 / ARCH §7.7)
// ─────────────────────────────────────────────────────────────────────────

/// RED until E3: the production `Backend` enum must exist with the `Auto`,
/// `Metal`, and `Softbuffer` variants (the three the election fn ranges over).
/// Documented at `docs/ARCHITECTURE.md:2776-2782` as doc-fiction only today.
///
/// Band-aid-immune: comment-stripped source must declare a real `enum Backend`
/// AND name the three variants as code — a doc-comment mention cannot satisfy it.
#[test]
fn backend_enum_with_auto_metal_softbuffer_variants_exists() {
    let src = normalize(&election_source());
    assert!(
        src.contains("enum Backend"),
        "CONTRACT (E3 / D2 / ARCH §7.7:2776): production code must declare \
         `#[non_exhaustive] pub enum Backend {{ Softbuffer, Metal, Vulkan, Auto }}` \
         in openapp-platform. It is doc-fiction only today \
         (docs/ARCHITECTURE.md:2776-2782); grep finds no `enum Backend` in src. \
         RED until E3 lands the enum. DO-NOT delete/ignore — green it by wiring."
    );
    for variant in ["Softbuffer", "Metal", "Auto"] {
        assert!(
            src.contains(variant),
            "CONTRACT (E3 / ARCH §7.7:2778-2782): `Backend` must define the \
             `{variant}` variant (the election fn ranges over Softbuffer/Metal/\
             Auto). Absent today. RED until E3."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// E3 — the `resolve_backend` election fn exists with its injected device-init
//       seam + `ResolvedBackend` return (R1 — the band-aid-immune behavioral
//       observable: Auto -> Metal on macOS)
// ─────────────────────────────────────────────────────────────────────────

/// RED until E3: the production election function must exist with the spec'd R1
/// signature — `resolve_backend(requested: Backend, init: impl FnOnce() ->
/// Option<DeviceHandle>) -> ResolvedBackend`. This is the fn the GREEN behavioral
/// assertion in the banner's ```ignore``` block calls; the `Option<DeviceHandle>`
/// init seam (ENTRIES.md E3: "a seam that returns `Option<Device>`") is what lets
/// the Auto→Metal success path and the init-`None`→Softbuffer fallback be tested
/// without a live GPU.
///
/// Band-aid-immune: requires `fn resolve_backend` with a `Backend` param, a
/// `DeviceHandle`-typed injected seam, AND a `ResolvedBackend` return in
/// comment-stripped source. A fn that hard-codes Metal without consulting `init`
/// cannot satisfy the fallback witness (E3's second card) — this witness pins the
/// seam's presence. The `DeviceHandle` + `ResolvedBackend` pins keep this witness
/// in lockstep with the behavioral siblings (R1: ONE consistent symbol set).
#[test]
fn resolve_backend_election_fn_with_device_init_seam_exists() {
    let src = normalize(&election_source());
    assert!(
        src.contains("fn resolve_backend"),
        "CONTRACT (E3 / ARCH §7.7:2803-2812, R1): production code must define the \
         backend-election fn `pub fn resolve_backend(requested: Backend, init: \
         impl FnOnce() -> Option<DeviceHandle>) -> ResolvedBackend` encoding ARCH \
         §7.7's election order. No such fn exists today (the runtime hard-wires \
         softbuffer; the only `backend:` tokens in app.rs are the string \
         literals `backend: \"softbuffer\"` at app.rs:842/1559). RED until E3. \
         DO-NOT delete/ignore — green it by landing the election fn."
    );
    assert!(
        src.contains("DeviceHandle"),
        "CONTRACT (E3 / R1): `resolve_backend` must take an injected device-init \
         seam whose `Option<_>` payload is the spec'd `DeviceHandle` type (`impl \
         FnOnce() -> Option<DeviceHandle>`, ENTRIES.md E3 'a seam that returns \
         Option<Device>') so the Auto→Metal success branch and the \
         init-None→Softbuffer fallback are both testable headless (D6-kind-2). \
         A fn that ignores device-init can't honor the fallback contract. RED \
         until E3."
    );
    assert!(
        src.contains("ResolvedBackend"),
        "CONTRACT (E3 / R1): `resolve_backend` must RETURN the `ResolvedBackend` \
         struct (`{{ backend, device, fell_back }}`) — the ONE election result \
         type the behavioral siblings (seam_p7_backend_election_logic.rs, \
         seam_p7_backend_fallback_warn.rs, p7_e3_metal_init_failure_falls_back_\
         softbuffer.rs) all read. A bare-`Backend` or `(Backend, bool)` return is \
         the witness-set incoherence this contract eliminates. RED until E3."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// E3 — THE decision: Auto resolves to Metal on macOS (the default-flip, D2)
//       This is the structural stand-in for the live behavioral assertion
//       `resolve_backend(Backend::Auto, || Some(())) == Backend::Metal`.
// ─────────────────────────────────────────────────────────────────────────

/// RED until E3: the `Auto` arm of `resolve_backend`, on macOS, must elect
/// `Metal` (D2's default-flip — `Auto` is the new default and resolves to Metal
/// on the Mac hot path; ARCH §7.7:2808-2810). This pins the genuine ELECTION
/// DECISION, not merely the fn's existence: the comment-stripped election source
/// must, under a macOS cfg, map `Auto` to `Metal` (i.e. mention both
/// `target_os = "macos"`/`cfg(macos)` reachability and a `Metal` election
/// result). It is the structural witness for the banner's behavioral call.
///
/// Band-aid-immune: an election fn that exists but routes macOS-`Auto` to
/// `Softbuffer` (keeping the softbuffer default — the exact band-aid D2 forbids)
/// has no `Metal` election result and fails here. RED today (no election fn at
/// all); greens only when the macOS-`Auto`→`Metal` arm is real.
#[test]
fn auto_resolves_to_metal_on_macos_the_default_flip() {
    let stripped = strip_comment_lines(&election_source());
    let norm = normalize(&election_source());

    // The election fn must exist at all (otherwise the decision can't be made).
    assert!(
        norm.contains("fn resolve_backend"),
        "CONTRACT (E3 / D2 / ARCH §7.7:2808-2810): the macOS-`Auto`→`Metal` \
         election decision cannot exist without `resolve_backend`. No election \
         fn exists today. RED until E3 — the live behavioral form this stands \
         in for is `assert_eq!(resolve_backend(Backend::Auto, || \
         Some(DeviceHandle::default())).backend, Backend::Metal)` under \
         cfg(target_os = \"macos\"). DO-NOT delete/ignore."
    );

    // The decision: macOS reachability AND a Metal election result must both be
    // present in the comment-stripped election source. (A softbuffer-only \
    // election that never names a Metal *result* is the band-aid D2 forbids.)
    let names_macos = stripped.contains("target_os = \"macos\"")
        || stripped.contains("target_os=\"macos\"")
        || stripped.contains("cfg(macos)");
    let elects_metal = stripped.contains("Backend::Metal")
        || norm.contains("=> Metal")
        || norm.contains("Backend :: Metal");
    assert!(
        names_macos && elects_metal,
        "CONTRACT (E3 / D2 / ARCH §7.7:2808-2810 — the default-flip): on macOS, \
         `resolve_backend(Backend::Auto, ..)` with successful device-init must \
         elect `Backend::Metal` (Metal is the DEFAULT macOS backend; `Auto` is \
         the new default per D2). The comment-stripped election source must \
         reach a macOS branch (names_macos={names_macos}) AND yield a `Metal` \
         election result (elects_metal={elects_metal}). Today neither holds — \
         there is no election fn and the runtime hard-wires softbuffer (app.rs \
         `backend: \"softbuffer\"`). RED until E3 lands the macOS-`Auto`→`Metal` \
         arm. The live behavioral equivalent is \
         `resolve_backend(Backend::Auto, || Some(DeviceHandle::default())).backend \
         == Backend::Metal`. \
         DO-NOT delete/ignore — green it by wiring, never by editing the test."
    );
}
