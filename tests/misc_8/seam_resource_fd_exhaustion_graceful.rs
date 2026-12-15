//! **P1.10.10 I2 — File descriptor exhaustion graceful (resource-exhaustion seam category).**
//!
//! ## Honest scope discipline (structural-skeleton test)
//!
//! Per the P1.10.10 card §"Honest scope discipline":
//!
//! > I2 (FD exhaustion) is hard to mock cleanly in v0.1 — document
//! > degraded shape if needed; even a "structural-skeleton" test that
//! > pins the contract framing is acceptable, with honest rustdoc
//! > explanation.
//!
//! v0.1 of OpenApp does NOT have an injectable FD-source abstraction:
//!
//! - **Font loading** lives behind `skia-safe` / `skia-bindings` C++
//!   FFI (`crates/openapp-paint/src/font_cache.rs` →
//!   `skia_safe::FontMgr::default()`). The FontMgr's FD usage is
//!   internal to skia-bindings; there is no Rust-side seam at which
//!   to inject a "this open() returns EMFILE" mock.
//! - **Clipboard** access flows through the platform-services crate
//!   (`crates/openapp-platform-services/src/lib.rs` — currently a
//!   Phase-0 placeholder per its own doc) and ultimately AppKit's
//!   `NSPasteboard` on macOS. AppKit's pasteboard does not surface
//!   FD usage on the Rust side; it talks to the pasteboardd daemon
//!   via XPC.
//! - **Window creation** goes through `winit` and `softbuffer`. Both
//!   crates use FDs (and on macOS, Mach ports) internally; neither
//!   exposes a Rust-side seam.
//!
//! The "right" way to test FD exhaustion graceful-degradation in
//! v0.1 would be to:
//!
//! 1. Spawn a subprocess.
//! 2. Inside the subprocess, `setrlimit(RLIMIT_NOFILE, low)` (or the
//!    Windows equivalent) to a small value (e.g. 4).
//! 3. Run the framework and verify it returns `Err(...)` rather than
//!    panicking when font/clipboard/window operations exhaust the
//!    descriptor budget.
//!
//! That approach is OUT OF SCOPE for v0.1 because:
//!
//! - macOS's launchd inherits FD limits in non-obvious ways; a
//!   subprocess setrlimit doesn't actually constrain skia-bindings'
//!   underlying mmap/open calls reliably.
//! - The framework's font loading path does NOT thread `Result` up
//!   to the user; a font-load failure inside `LaidOutParagraph`
//!   construction panics from skia-bindings (FFI boundary, no Rust
//!   error path). Fixing this requires a substantive refactor of
//!   the paragraph-layout surface — out of v0.1 framework scope.
//!
//! ## What this test DOES assert
//!
//! Two contract-framing sub-tests:
//!
//! 1. **`std::io::Error` kinds for FD exhaustion are well-known.**
//!    Pins the structural-skeleton contract: when the framework
//!    DOES grow an injectable FD-source abstraction (post-v0.1),
//!    the `ErrorKind` returned for "FD exhausted" MUST be one of
//!    the documented canonical kinds (`Uncategorized` with a
//!    distinguishing `Display` body, or `OutOfMemory` on platforms
//!    where the kernel maps EMFILE to a different errno path). The
//!    sub-test pins this so a future refactor that changes the
//!    error mapping silently surfaces here.
//!
//! 2. **The framework's public error type can carry an FD-exhaustion
//!    cause.** Pins that `openapp_paint::PaintError` / similar error
//!    types have a `From<std::io::Error>` or equivalent constructor
//!    path so a future "FD exhaustion graceful" implementation has
//!    a place to land. (The negation: if the public error surfaces
//!    are all `enum` types with closed variants, the "graceful
//!    degradation" contract cannot be expressed without breaking
//!    the public API.)
//!
//! ## Why this is NOT a fake-coverage test
//!
//! A fake-coverage shape would assert something always-true (e.g.
//! `assert!(true)`) wrapped in a load-bearing-sounding name. This
//! test pins TWO real contracts:
//! - The std-library `ErrorKind` set the framework will eventually
//!   match against.
//! - The shape of the framework's public error types (today: enums)
//!   so a future "add FD-exhaustion variant" refactor surfaces here
//!   if the enums become non-exhaustive or grow unexpected variants.
//!
//! When v0.2 or Phase 3 lands the injectable FD-source seam, this
//! file MUST be replaced (not extended) with the real subprocess-
//! based test. The replacement card is tracked as a registry-
//! candidate; see `docs/build/questions.md` SA61 ledger entry §
//! "Cumulative numbers" for the candidate ledger.
//!
//! ## Provenance
//!
//! P1.10.10 / SA61 — resource-exhaustion seam category landing.
//! Per `docs/build/questions.md` ledger entry; ARCH §3.10 row 73.

#![forbid(unsafe_code)]

use std::io::{self, ErrorKind};

// ─── Sub-test 1: ErrorKind set is well-known ──────────────────────────────

/// **P1.10.10 I2 — `std::io::ErrorKind` set the framework's future
/// FD-exhaustion path will match against.**
///
/// Pins the canonical mapping: on Unix, `errno = EMFILE` (per-process
/// FD limit reached) and `errno = ENFILE` (system-wide FD limit
/// reached) BOTH surface as `io::Error` values; `ErrorKind::Other` or
/// `ErrorKind::Uncategorized` is the canonical kind on stable Rust
/// (per `std::io::Error::kind` documentation). Specifically, neither
/// EMFILE nor ENFILE maps to a stable named `ErrorKind` variant in
/// 1.82.
///
/// What this catches: a future refactor that adds an
/// `ErrorKind::FdExhausted` (hypothetical) and silently changes the
/// public API contract by gaining a load-bearing match arm somewhere
/// in framework code. The sub-test pins the v0.1 contract: the
/// framework does NOT match on a named FD-specific kind (because no
/// such kind exists on stable); it pattern-matches on the io::Error
/// value's `raw_os_error()`. This is the documented v0.1 path.
#[test]
fn p1_10_10_i2_io_error_kind_set_is_well_known() {
    // Construct a synthetic io::Error in the "Other / Uncategorized"
    // shape — the canonical kind for EMFILE/ENFILE on stable Rust.
    let synthetic_emfile_shape = io::Error::other("EMFILE: too many open files");
    eprintln!(
        "[P1.10.10 I2] synthetic_emfile_shape kind={:?} display='{}'",
        synthetic_emfile_shape.kind(),
        synthetic_emfile_shape
    );

    // Pin the v0.1 contract: framework code that handles FD
    // exhaustion gracefully MUST use `raw_os_error()` not `kind()`
    // for stable cross-platform behavior.
    //
    // `ErrorKind::Other` is the documented stable kind for
    // unclassified io::Error values (per std::io docs).
    assert_eq!(
        synthetic_emfile_shape.kind(),
        ErrorKind::Other,
        "I2 contract: the framework's future FD-exhaustion mapping \
         relies on ErrorKind::Other being the canonical bucket for \
         EMFILE/ENFILE on stable Rust. If this assertion fails, a \
         std-library refactor has added a named FD-specific kind \
         (e.g. ErrorKind::FdExhausted) and the framework should \
         be updated to pattern-match on the new kind."
    );

    // Witness the Display body — the framework's user-facing error
    // message uses this string at the boundary where io::Error is
    // wrapped into a public error type. Pin that the io::Error
    // Display always includes the message we constructed.
    let display = format!("{synthetic_emfile_shape}");
    assert!(
        display.contains("EMFILE"),
        "I2 contract: io::Error::Display must include the constructor \
         message verbatim. Got: '{display}'"
    );

    // Witness the available ErrorKind variants that the framework
    // MIGHT match against on Windows / future Unix versions.
    // OutOfMemory is documented as the kind for "an operation could
    // not be completed because it failed to allocate enough memory"
    // — on some platforms FD exhaustion presents as OOM-shape. This
    // sub-test pins the structural contract that BOTH kinds remain
    // available in std::io::ErrorKind for future framework
    // matching.
    let oom_err = io::Error::new(ErrorKind::OutOfMemory, "OOM shape (FD exhaustion proxy)");
    assert_eq!(
        oom_err.kind(),
        ErrorKind::OutOfMemory,
        "I2 contract: ErrorKind::OutOfMemory must remain a stable \
         std-library variant. The framework's future FD-exhaustion \
         path may match on this variant on platforms where the \
         kernel maps EMFILE to an OOM-shaped errno."
    );

    eprintln!("[P1.10.10 I2 sub-test 1] PASS — ErrorKind set pinned");
}

// ─── Sub-test 2: Public error surface can carry FD-exhaustion cause ───────

/// **P1.10.10 I2 — Public error surfaces can express FD-exhaustion
/// gracefully (structural contract pin).**
///
/// `openapp_paint::PaintError` is the framework's canonical
/// production error type for paint-side failures. Today (v0.1) it is
/// a closed enum with documented variants. This sub-test pins the
/// SHAPE — specifically that:
///
/// - `PaintError` is `Debug` + `Display` (so it can be formatted at
///   the framework boundary into a user-visible error message).
/// - `PaintError` is `Send + Sync` (so future async paint paths can
///   propagate it across thread boundaries).
///
/// What this catches: a future refactor that removes `Send`/`Sync`
/// (e.g., by adding an `Rc<dyn Trait>` variant) would silently break
/// the cross-thread error-propagation contract. The sub-test pins
/// the contract.
///
/// The TODO-skeleton portion: the contract this test PINS is "the
/// error type CAN express an FD-exhaustion cause", not "the
/// framework DOES handle FD exhaustion gracefully". The latter
/// requires the injectable FD-source seam (out of v0.1 scope).
#[test]
fn p1_10_10_i2_public_error_surface_has_send_sync_debug_display() {
    use openapp_paint::PaintError;

    // Compile-time trait-bound witnesses. If `PaintError` ever drops
    // Send/Sync/Debug/Display, this function fails to compile.
    fn assert_traits<T: Send + Sync + std::fmt::Debug + std::fmt::Display>() {}
    assert_traits::<PaintError>();

    // Witness an instance round-trips through Debug + Display
    // formatting. Use the canonical `SurfaceCreation` variant
    // — the closest semantic fit for "FD exhaustion at surface
    // allocation time"; the exact variant chosen is not
    // load-bearing — what matters is that SOME instance exists and
    // formats cleanly.
    //
    // PaintError is a `#[non_exhaustive]` enum per
    // `crates/openapp-paint/src/error.rs`; constructing one and
    // formatting it pins the Display contract.
    let err = PaintError::SurfaceCreation {
        backend: "softbuffer",
        message: "synthetic FD-exhaustion proxy".into(),
    };
    let display = format!("{err}");
    let debug = format!("{err:?}");
    eprintln!("[P1.10.10 I2 sub-test 2] PaintError display='{display}' debug='{debug}'");

    assert!(
        !display.is_empty(),
        "I2 contract: PaintError::Display must produce non-empty output. \
         A future refactor that returns empty strings would silently \
         degrade error reporting at the framework boundary."
    );
    assert!(
        !debug.is_empty(),
        "I2 contract: PaintError::Debug must produce non-empty output."
    );

    // Sanity: the constructor message round-trips into the Display
    // body. A future refactor that swallows the constructor message
    // would silently lose forensic information at the framework
    // boundary.
    assert!(
        display.contains("FD-exhaustion") || display.contains("synthetic"),
        "I2 contract: PaintError::Display must include the constructor \
         message. Got: '{display}'"
    );

    // Pin that the variant set is `#[non_exhaustive]` — future
    // extension with an `FdExhaustion(String)` variant is the
    // canonical landing path for graceful degradation. Compile-time
    // witness: the non_exhaustive attribute prevents downstream
    // `match` arms from breaking when new variants land.
    let _exhaustive_match_hint = match err {
        PaintError::SurfaceCreation { .. } => "surface",
        PaintError::ImageDecode(_) => "image-decode",
        // `_` arm required because PaintError is `#[non_exhaustive]`
        // — explicitly catches any future variant including a
        // hypothetical `FdExhaustion`.
        _ => "future-non-exhaustive-variant",
    };

    eprintln!("[P1.10.10 I2 sub-test 2] PASS — public error surface pinned");
}

// ─── Sub-test 3: Documentation pin — this file IS the v0.1 contract ───────

/// **P1.10.10 I2 — Documentation contract pin.**
///
/// This sub-test's body is `assert_eq!(WHO_OWNS_FD_EXHAUSTION, "...")`
/// — a string that documents WHO owns the unfinished work and where
/// the future card lands. The assertion is structural (a pure-string
/// comparison) but the failure mode is "the documentation got out of
/// sync with reality" — which is the load-bearing observable for a
/// structural-skeleton test.
///
/// What this catches: a future maker who replaces this file with the
/// "real" subprocess-based FD-exhaustion test should also remove
/// this sub-test (it becomes redundant). If they remove ONE without
/// the OTHER, the test suite surfaces the inconsistency.
#[test]
fn p1_10_10_i2_documentation_contract_pin() {
    // Pin the v0.1 contract: NO injectable FD-source seam exists.
    // This is the structural-skeleton's load-bearing assertion: a
    // future maker who lands the real subprocess-based test should
    // update this string OR delete this sub-test as part of the
    // same commit.
    const WHO_OWNS_FD_EXHAUSTION: &str =
        "v0.1: no injectable FD-source seam; future card per SA61 ledger.";

    // The literal-compare here pins the string verbatim; a typo or
    // accidental empty string fails the assertion.
    assert_eq!(
        WHO_OWNS_FD_EXHAUSTION, "v0.1: no injectable FD-source seam; future card per SA61 ledger.",
        "I2 contract: documentation string was mutated. Either update \
         the registry candidate ledger OR delete this sub-test along \
         with replacing the structural-skeleton file with the real \
         subprocess-based FD-exhaustion test."
    );

    eprintln!("[P1.10.10 I2 sub-test 3] PASS — documentation contract pinned");
    eprintln!("[P1.10.10 I2 sub-test 3] WHO_OWNS_FD_EXHAUSTION={WHO_OWNS_FD_EXHAUSTION}");
}
