//! INTENTIONAL RED — Phase 5.6 reactive-window-size public API (openapp-widget).
//!
//! ════════════════════════════════════════════════════════════════════════
//! EXPECTED TO FAIL until Phase 5.6 cards **RS-2** (ambient `window_size()` +
//! `SizeClass` + `size_class()` in a NEW `src/window_size.rs`) and **RS-4**
//! (umbrella re-export — though the widget-crate `pub use` this witness pins is
//! RS-2's own lib.rs edit) land. THIS WITNESS IS RED ON PURPOSE AT HEAD.
//! ════════════════════════════════════════════════════════════════════════
//!
//! ## What it pins (the GAP)
//!
//! Phase 5.6 surfaces the per-window viewport `Size` (already logical px at the
//! platform `to_logical` boundary, `app.rs:936` → `draw(logical_size):1003`) as
//! an APP-FACING reactive handle, plus a ratified `SizeClass` breakpoint helper
//! (Material-3 width-only logical-dp scheme: `Compact <600` / `Medium 600–840`
//! / `Expanded ≥840`). The full spec'd PUBLIC surface (per
//! `docs/build/phase5.6/INDEX.md` §1/§4/§8) is:
//!
//!   * `pub fn window_size() -> ReadSignal<Size>`   — ambient, clones the per-window
//!     `Runtime` field RS-1 adds; reads the active window-size scope (TLS, a
//!     clone of the Phase-5.5 timer scope `timer.rs:266`/`:273`).
//!   * `pub fn size_class() -> ReadSignal<SizeClass>` — `derived(|| SizeClass::
//!     classify(window_size().get()))`; its `PartialEq` memo collapses pixel
//!     churn to one fire per breakpoint crossing.
//!   * `pub enum SizeClass { Compact, Medium, Expanded }` — the ratified
//!     width-only breakpoint enum (§4 Decision 1, user-ratified 2026-06-19).
//!   * `pub fn classify(...) -> SizeClass` (a `SizeClass::classify` associated
//!     fn — width-only, `const`-able, pure) — the boundary classifier.
//!
//! Home: a NEW module `crates/openapp-widget/src/window_size.rs`, re-exported
//! from `crates/openapp-widget/src/lib.rs` (the `pub use timer::{interval,
//! IntervalHandle};` re-export at lib.rs:297 is the precedent shape).
//!
//! ## Why it's RED (the API is GENUINELY ABSENT at HEAD)
//!
//! Greenfield: there is ZERO `SizeClass` / `window_size` / `size_class` in the
//! widget crate `src/` today — `src/window_size.rs` does not exist and `lib.rs`
//! carries no re-export. So:
//!   * a BEHAVIORAL witness can't be written (the symbols don't exist → it would
//!     not COMPILE, masking the gap behind a build error instead of a clean
//!     assertion failure);
//!   * this witness therefore reads the crate source AT RUNTIME (`std::fs::
//!     read_to_string` via `CARGO_MANIFEST_DIR`) — NOT `include_str!` (a
//!     compile-time include of a NONEXISTENT `src/window_size.rs` would E-fail
//!     to COMPILE, so the file must instead COMPILE today and FAIL AT THE
//!     ASSERTION). Comment lines are stripped before every check, so writing the
//!     spec in a COMMENT cannot false-green it (AP#15 band-aid immunity).
//!
//! ## AP#18 revert-replay note
//!
//! When RS-2 lands, these assertions green. The standing regression contract is
//! then: any future diff that REMOVES `window_size()`, `size_class()`, the
//! `SizeClass` enum/variants, or `SizeClass::classify` from
//! `src/window_size.rs`, OR drops the `lib.rs` re-export, must flip this file
//! back to RED (revert-replay the API deletion → witness RED). That is the
//! point of the file: it is the source-presence anchor for the Phase 5.6 widget
//! public surface.
//!
//! ## House rules for this file
//!
//! DO NOT delete this witness. DO NOT `#[ignore]` it. DO NOT weaken the
//! asserted signatures to a looser substring. It is RED-on-purpose until RS-2
//! greens it, then it stands as the permanent regression guard. A rename of the
//! module/symbols must RE-ANCHOR this witness to the new shape, never delete it
//! (precedent: `spec_red_runtime_scale_factor.rs`,
//! `spec_red_arch-s3-interaction-primitives.rs`).
//!
//! ## Registry
//!
//! Phase 5.6 buildout INDEX (cards RS-0..RS-7, witness map §3, doctrine §6,
//! citations §8): `docs/build/phase5.6/INDEX.md`.
//!
//! Per house convention this file is dependency-free (std-only) and ungated so
//! it always runs.

use std::fs;
use std::path::Path;

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file is absent — at HEAD `src/window_size.rs` does NOT exist, so
/// the assertions that depend on it report the absence as a clean panic message
/// (still a FAILED test, still RED-for-the-right-reason: the API is missing).
fn try_src_file(rel: &str) -> Option<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path).ok()
}

/// Read a file under this crate's `src/` that MUST exist (the crate's own
/// `lib.rs`).
fn src_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune:
/// writing the required signature in a COMMENT cannot green these tests.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// RS-2 — `window_size() -> ReadSignal<Size>` ambient accessor lives in
//        src/window_size.rs
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `pub fn window_size() -> ReadSignal<Size>` — INDEX §1/§8.
//
// The ambient accessor that clones the per-window `Runtime.window_size` field
// RS-1 adds, surfaced as a free fn from the new `src/window_size.rs` module.
// RED at HEAD: `src/window_size.rs` does not exist. Greens at RS-2.
#[test]
fn window_size_module_declares_window_size_accessor() {
    let src = try_src_file("window_size.rs").unwrap_or_else(|| {
        panic!(
            "Phase 5.6 RS-2: crates/openapp-widget/src/window_size.rs must exist \
             and declare `pub fn window_size() -> ReadSignal<Size>`. The module is \
             ABSENT at HEAD (the API is genuinely missing — this witness is \
             RED-for-the-right-reason). Registry: docs/build/phase5.6/INDEX.md."
        )
    });
    let norm = normalize_ws(&strip_comment_lines(&src));
    assert!(
        norm.contains("pub fn window_size() -> ReadSignal<Size>"),
        "Phase 5.6 RS-2 (INDEX §1/§8): src/window_size.rs must declare the \
         ambient accessor `pub fn window_size() -> ReadSignal<Size>` (clones the \
         per-window `Runtime.window_size` field; logical pixels). Present \
         signatures (comments stripped) did NOT contain that exact spec'd \
         signature. Registry: docs/build/phase5.6/INDEX.md."
    );
}

// SPEC-RED: `pub fn size_class() -> ReadSignal<SizeClass>` — INDEX §1/§8.
//
// The derived breakpoint accessor — `derived(|| SizeClass::classify(
// window_size().get()))` — whose memo collapses pixel churn to one fire per
// crossing. RED at HEAD; greened at RS-2.
//
// RE-BASELINED 2026-07-27 (sv2-adversarial finding N2): `derived` now returns
// `ReadSignal<T>`, so this accessor's spec'd return type moved with it. The
// pin is NOT weakened — it is the same exact-signature source-presence check,
// against the CURRENT blessed signature, and it additionally pins the
// read-only half: a `size_class()` that handed back a writable `Signal` would
// let app code `set` a breakpoint the classifier never computed and have it
// STICK until the next resize.
#[test]
fn window_size_module_declares_size_class_accessor() {
    let src = try_src_file("window_size.rs").unwrap_or_else(|| {
        panic!(
            "Phase 5.6 RS-2: crates/openapp-widget/src/window_size.rs must exist \
             and declare `pub fn size_class() -> ReadSignal<SizeClass>`. The \
             module is ABSENT at HEAD. Registry: docs/build/phase5.6/INDEX.md."
        )
    });
    let norm = normalize_ws(&strip_comment_lines(&src));
    assert!(
        norm.contains("pub fn size_class() -> ReadSignal<SizeClass>"),
        "Phase 5.6 RS-2 (INDEX §1/§8): src/window_size.rs must declare the \
         derived breakpoint accessor \
         `pub fn size_class() -> ReadSignal<SizeClass>` (a \
         `derived(|| SizeClass::classify(window_size().get()))` composition — \
         compose over EXISTING primitives, no new reactive primitive). The \
         return type is the READ-ONLY handle per sv2-adversarial finding N2: a \
         writable `Signal<SizeClass>` would let app code inject a breakpoint \
         the classifier never computed, and it would STICK until the next \
         resize. Present signatures (comments stripped) did NOT contain that \
         exact spec'd signature. Registry: docs/build/phase5.6/INDEX.md."
    );
}

// SPEC-RED: `pub enum SizeClass { Compact, Medium, Expanded }` — INDEX §4
// Decision 1 (user-ratified 2026-06-19).
//
// The width-only, logical-dp Material-3 breakpoint enum. RED at HEAD; greens at
// RS-2.
#[test]
fn window_size_module_declares_size_class_enum_with_three_variants() {
    let src = try_src_file("window_size.rs").unwrap_or_else(|| {
        panic!(
            "Phase 5.6 RS-2: crates/openapp-widget/src/window_size.rs must exist \
             and declare `pub enum SizeClass {{ Compact, Medium, Expanded }}`. \
             The module is ABSENT at HEAD. Registry: docs/build/phase5.6/INDEX.md."
        )
    });
    let stripped = strip_comment_lines(&src);
    let norm = normalize_ws(&stripped);

    // The enum declaration itself.
    assert!(
        norm.contains("pub enum SizeClass"),
        "Phase 5.6 RS-2 (INDEX §4 Decision 1): src/window_size.rs must declare \
         `pub enum SizeClass` (the ratified width-only, logical-dp breakpoint \
         enum). Not present (comments stripped). Registry: \
         docs/build/phase5.6/INDEX.md."
    );

    // All three ratified variants, in the declared order Compact / Medium /
    // Expanded (<600 / 600–840 / ≥840).
    for variant in ["Compact", "Medium", "Expanded"] {
        assert!(
            stripped.contains(variant),
            "Phase 5.6 RS-2 (INDEX §4 Decision 1): `SizeClass` must declare the \
             ratified variant `{variant}` (scheme: Compact <600 / Medium \
             600–840 / Expanded ≥840, logical dp, width-only). It is absent \
             (comments stripped). Registry: docs/build/phase5.6/INDEX.md."
        );
    }
}

// SPEC-RED: `SizeClass::classify` — INDEX §4 Decision 1.
//
// The width-only, `const`-able, pure boundary classifier `fn classify(...) ->
// SizeClass`. RED at HEAD; greens at RS-2.
#[test]
fn size_class_declares_classify_fn_returning_size_class() {
    let src = try_src_file("window_size.rs").unwrap_or_else(|| {
        panic!(
            "Phase 5.6 RS-2: crates/openapp-widget/src/window_size.rs must exist \
             and declare a `SizeClass::classify(...) -> SizeClass` fn. The \
             module is ABSENT at HEAD. Registry: docs/build/phase5.6/INDEX.md."
        )
    });
    let norm = normalize_ws(&strip_comment_lines(&src));

    // The classifier fn — name + `-> SizeClass` return. Asserted as a substring
    // pair so the exact parameter type (the §4 ratified signature takes the
    // logical `Size`, width-only) can land as `fn classify(size: Size) ->
    // SizeClass` (optionally `const`/`pub`) without over-pinning the param
    // spelling here.
    assert!(
        norm.contains("fn classify(") && norm.contains("-> SizeClass"),
        "Phase 5.6 RS-2 (INDEX §4 Decision 1): `SizeClass` must declare a \
         width-only, const-able, pure classifier `fn classify(...) -> \
         SizeClass`. Either the `fn classify(` declaration or the `-> SizeClass` \
         return was absent (comments stripped). Registry: \
         docs/build/phase5.6/INDEX.md."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// RS-2 lib.rs re-export — reachability is BOTH crates (doctrine #9). The
// widget-crate `pub use` is the FIRST hop; RS-4 carries the umbrella hop.
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `lib.rs` re-exports the new window_size surface — INDEX §1/§6
// doctrine #9 (do not repeat the timer `interval`/`IntervalHandle` umbrella
// gap).
//
// `crates/openapp-widget/src/lib.rs` must `mod window_size;` + `pub use
// window_size::{window_size, size_class, SizeClass};` (mirroring the timer
// re-export `pub use timer::{interval, IntervalHandle};` at lib.rs:297). RED at
// HEAD: lib.rs carries no such module or re-export. Greens at RS-2.
#[test]
fn lib_reexports_window_size_surface() {
    let lib = src_file("lib.rs");
    let stripped = strip_comment_lines(&lib);
    let norm = normalize_ws(&stripped);

    // (a) the module is declared.
    assert!(
        norm.contains("mod window_size"),
        "Phase 5.6 RS-2 (INDEX §1): src/lib.rs must declare the new module \
         (`mod window_size;`). It is absent at HEAD (comments stripped). \
         Registry: docs/build/phase5.6/INDEX.md."
    );

    // (b) the public surface is re-exported from the crate root so the umbrella
    //     `openapp` crate (RS-4) can re-export it into the prelude. Assert each
    //     of the three public names is re-exported from the `window_size`
    //     module (the exact grouping/order of the `pub use` is not over-pinned;
    //     a `window_size::` re-export carrying each name satisfies it).
    let has_window_size_reexport =
        stripped.contains("window_size::") || norm.contains("mod window_size");
    for name in ["window_size", "size_class", "SizeClass"] {
        assert!(
            has_window_size_reexport
                && (norm.contains(&format!("pub use window_size::{name}"))
                    || norm.contains(&format!("{name},"))
                    || norm.contains(&format!("{name}}}"))
                    || norm.contains(&format!("pub use window_size::{{{name}"))
                    || norm.contains(&format!(" {name} "))),
            "Phase 5.6 RS-2 (INDEX §6 doctrine #9 — reachability is BOTH crates): \
             src/lib.rs must `pub use window_size::{{window_size, size_class, \
             SizeClass}}` (mirroring `pub use timer::{{interval, IntervalHandle}}` \
             at lib.rs:297) so the umbrella `openapp` crate can re-export it. \
             The re-export of `{name}` is absent at HEAD (comments stripped). Do \
             NOT repeat the timer umbrella gap. Registry: \
             docs/build/phase5.6/INDEX.md."
        );
    }
}
