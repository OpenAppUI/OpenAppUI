//! INTENTIONAL RED — C3 `tr!` proc-macro sub-crate scaffold (source-presence guard).
//!
//! Card: Phase5.0-i18n C3 (new `crates/openapp-i18n-macros` member + macro-time `.ftl`
//! parse/validation + `include_str!` rebuild-tracking + `openapp_i18n::tr` re-export).
//! Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//! Gap: `crates/openapp-i18n-macros/` DOES NOT EXIST (re-derived on `main`; see
//! I18N_BUILDOUT_BLAST_RADIUS.md:1.1 "the spec'd proc-macro sub-crate
//! `openapp-i18n-macros` does not exist at all", :53). The root Cargo.toml members block
//! (Cargo.toml:36-67) does NOT list `crates/openapp-i18n-macros`, and
//! `crates/openapp-i18n/src/lib.rs:1-8` (the 8-line Phase-0 placeholder) has no
//! `pub use openapp_i18n_macros::tr` re-export.
//!
//! ── EXPECTED TO FAIL until Phase5.0-i18n C3 (p5i18n-06) ─────────────────────────────────
//!
//! WHY THIS IS A SOURCE-PRESENCE GUARD (the house scaffold-guard mechanism, not a behavioral
//! `tr!` call): a *behavioral* `tr!("welcome", name = …)` witness cannot be authored in
//! COMPILING code today — the proc-macro crate it would import does not exist, so any file
//! that names `openapp_i18n::tr!` fails to COMPILE, which is a setup/compile error, NOT a
//! genuine downstream assertion (forbidden by AP#15 / WORKFLOW_PLANNING_GUIDE.md § "RED for
//! the right reason"). The established house response (precedent:
//! `crates/openapp-a11y/tests/misc/spec_red_crates-widgets-spec-scaffold.rs`,
//! `crates/openapp-trace/tests/misc_3/spec_red_arch_overview_scaffold_1.rs`) is a SOURCE-PRESENCE
//! guard: this test compiles today (it names ZERO production symbols — pure `std::fs`),
//! reads the GENUINE on-disk artifacts via `CARGO_MANIFEST_DIR/..`, and asserts the four
//! spec-mandated scaffold facts are textually present. It FAILS today because every one of
//! them is absent, and GREENS only when C3 lands the real member + macro core + re-export.
//!
//! WHY RED (the four genuine downstream artifacts this asserts, band-aid-immune):
//!   (a) the ROOT `Cargo.toml` `[workspace] members` array contains
//!       `"crates/openapp-i18n-macros"` — the member registration that makes the sub-crate a
//!       real compile unit and joins it to the audit-all walks (CRATES.md:3669 already lists
//!       it in the spec snippet; the real manifest does not — Cargo.toml:36-67).
//!   (b) `crates/openapp-i18n-macros/Cargo.toml` declares BOTH `proc-macro = true`
//!       (the `[lib]` that makes it a proc-macro crate) AND a `fluent-syntax = "0.12"` dep
//!       (the macro-time `.ftl` parser — DECISIONS.md Q6, fluent-syntax 0.12 not the stale
//!       0.11; modeled on `openapp-model-derive`'s manifest-local literal-dep precedent).
//!   (c) the macro source (`crates/openapp-i18n-macros/src/lib.rs`) contains the macro-time
//!       `.ftl` parse (a `fluent_syntax` USAGE — `fluent_syntax::parser::parse` per Q6 step 2)
//!       AND the `include_str!` rebuild-tracking emission (Q6 step 4: cargo's native
//!       source-change tracking forces re-expansion on `.ftl` edit, since
//!       `proc_macro::tracked_path` is unstable on the 1.96-stable channel).
//!   (d) `crates/openapp-i18n/src/lib.rs` re-exports `pub use openapp_i18n_macros::tr`
//!       (CRATES.md:3082 — the re-export through which `openapp_i18n::tr!` reaches every
//!       consumer: C3 trybuild fixtures, C8 widget strings).
//!
//! STUB-IMMUNITY: this guard is one leg of a THREE-WITNESS lock (W1 = this source-presence
//! scaffold; W2 = C3's trybuild key-miss fixture compiled by the REAL rustc; W3 = the runtime
//! round-trip through the installed `Translator`). A validation-less stub that satisfies (a)-(d)
//! TEXTUALLY — a proc-macro that parses nothing and emits a constant — still FAILS the real
//! compiler (W2: no span-pointed error on a misspelled key) and the runtime witness (W3: no
//! bundle-resolved interpolated string). Textual presence here is necessary, not sufficient;
//! the behavioral legs carry the rest. This split is forced by the compile-order constraint
//! above, not a weakening of rigor.
//!
//! GREENS ON: p5i18n-06 landing (1) the `"crates/openapp-i18n-macros"` member, (2) the new
//! crate's `Cargo.toml` (`proc-macro = true` + manifest-local `fluent-syntax = "0.12"`) and
//! `src/lib.rs` (the `fluent_syntax` macro-time parse + `include_str!` track emission), and
//! (3) the `pub use openapp_i18n_macros::tr` re-export in `openapp-i18n/src/lib.rs`. No
//! production file changes outside the new member + those two `openapp-i18n` lines.
//!
//! AP#18 REVERT-REPLAY: once C3 greens this, reverting ANY ONE of — member registration, the
//! `proc-macro = true`/`fluent-syntax` manifest, the `fluent_syntax` parse OR the `include_str!`
//! emission in the macro source, or the `pub use …::tr` re-export — must re-RED the
//! corresponding assertion. Each of the four facts is independently load-bearing and
//! independently observed.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert the assertions. It is
//! an intentional RED acceptance gate on `main` and STAYS RED until C3 lands the real wiring;
//! its RED status is NOT a CI failure to "fix" by editing the test (see
//! docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED tests on main are the point").

use std::fs;
use std::path::PathBuf;

/// The workspace root = the directory ABOVE `crates/` — i.e. `CARGO_MANIFEST_DIR/..` for the
/// `openapp-i18n` crate (whose manifest dir is `<root>/crates/openapp-i18n`). Resolving the
/// root this way (the same `concat!(env!("CARGO_MANIFEST_DIR"), …)` idiom the a11y/trace
/// scaffold guards use) reads the GENUINE on-disk artifacts, never a copy.
fn workspace_root() -> PathBuf {
    // <root>/crates/openapp-i18n  ->  pop "openapp-i18n"  ->  pop "crates"  ->  <root>
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent() // <root>/crates
        .and_then(|p| p.parent()) // <root>
        .expect("CARGO_MANIFEST_DIR must have a grandparent (the workspace root)")
        .to_path_buf()
}

/// Read a file under the workspace root. Returns `String::new()` if the file is absent — the
/// macros crate and its sources DO NOT EXIST today, so a missing file is the EXPECTED RED
/// condition (the symbol is absent), NOT a setup error to `.expect()`-panic on. An empty
/// string fails every `contains(...)` assertion below, surfacing as a genuine downstream
/// "spec'd artifact absent" failure — exactly the RED we want.
fn read_under_root(relative: &str) -> String {
    fs::read_to_string(workspace_root().join(relative)).unwrap_or_default()
}

// ── (a) root Cargo.toml members array registers the new member ────────────────────────────
//
// Gap: Cargo.toml:36-67 lists `crates/openapp-model-derive` but NOT
// `crates/openapp-i18n-macros`. CRATES.md:3669 already names it in the spec snippet; this
// reconciles the real manifest toward that spec. The member registration is what makes the
// sub-crate a real compile unit and auto-joins it to the workspace audit-all walks (§9).
#[test]
fn root_cargo_members_registers_openapp_i18n_macros() {
    let root_cargo = read_under_root("Cargo.toml");
    assert!(
        !root_cargo.is_empty(),
        "root Cargo.toml must be readable at the workspace root"
    );
    assert!(
        root_cargo.contains("\"crates/openapp-i18n-macros\""),
        "DECISIONS.md Q6 + CRATES.md:3669 require the root Cargo.toml [workspace] members \
         array to list `\"crates/openapp-i18n-macros\"` (beside `\"crates/openapp-model-derive\"`), \
         but it is absent — the sub-crate is not a registered compile unit. \
         GREENS when p5i18n-06 adds the member line."
    );
}

// ── (b) the macros crate Cargo.toml: proc-macro = true AND fluent-syntax = "0.12" ─────────
//
// Gap: `crates/openapp-i18n-macros/Cargo.toml` does not exist. Per DECISIONS.md Q6 (modeled on
// `openapp-model-derive`) the manifest must set `[lib] proc-macro = true` AND declare a
// manifest-local `fluent-syntax = "0.12"` dep (the macro-time `.ftl` parser — 0.12, NOT the
// stale 0.11 of CRATES.md:3031). Asserting BOTH (not just file existence) keeps a bare empty
// stub manifest from false-greening.
#[test]
fn macros_cargo_declares_proc_macro_and_fluent_syntax_0_12() {
    let macros_cargo = read_under_root("crates/openapp-i18n-macros/Cargo.toml");
    assert!(
        macros_cargo.contains("proc-macro = true"),
        "DECISIONS.md Q6 requires crates/openapp-i18n-macros/Cargo.toml to declare \
         `[lib] proc-macro = true` (the `openapp-model-derive` precedent), but the manifest is \
         absent or lacks it. GREENS when p5i18n-06 adds the proc-macro sub-crate manifest."
    );
    assert!(
        macros_cargo.contains("fluent-syntax = \"0.12\"")
            || macros_cargo.contains("fluent-syntax = { version = \"0.12\""),
        "DECISIONS.md Q6 step 2 requires a manifest-local `fluent-syntax = \"0.12\"` dep (the \
         macro-time .ftl parser; 0.12 NOT the stale 0.11 of CRATES.md:3031), but it is absent. \
         A proc-macro that does not depend on fluent-syntax cannot parse the bundle at \
         macro-expansion time. GREENS when p5i18n-06 adds the fluent-syntax dep."
    );
}

// ── (c) the macro source: macro-time fluent_syntax parse + include_str! track emission ─────
//
// Gap: `crates/openapp-i18n-macros/src/lib.rs` does not exist. Per DECISIONS.md Q6 steps 2+4
// the macro source must (i) USE `fluent_syntax` to parse the source-language `.ftl` at
// macro-expansion time and (ii) emit `include_str!` for each parsed `.ftl` so cargo's native
// source-change tracking forces re-expansion on edit (`proc_macro::tracked_path` is unstable
// on the 1.96-stable channel). Asserting the USAGE substrings (`fluent_syntax` + `include_str!`)
// — not merely that the file is non-empty — keeps a do-nothing stub macro from false-greening.
#[test]
fn macro_source_parses_ftl_and_emits_include_str_track() {
    let macro_src = read_under_root("crates/openapp-i18n-macros/src/lib.rs");
    assert!(
        macro_src.contains("fluent_syntax"),
        "DECISIONS.md Q6 step 2 requires the macro source to USE `fluent_syntax` (e.g. \
         `fluent_syntax::parser::parse`) to parse the en-US bundle at macro-expansion time for \
         key/arg validation, but no `fluent_syntax` usage is present (file absent or stub). \
         GREENS when p5i18n-06 wires the macro-time parse."
    );
    assert!(
        macro_src.contains("include_str!"),
        "DECISIONS.md Q6 step 4 requires the macro to emit `include_str!(<abs .ftl path>)` into \
         a hidden const so cargo's native source tracking re-expands on .ftl edit \
         (`proc_macro::tracked_path` is unstable on 1.96-stable), but no `include_str!` emission \
         is present. Without it, editing a .ftl would not trigger re-validation. GREENS when \
         p5i18n-06 adds the rebuild-tracking emission."
    );
}

// ── (d) openapp-i18n re-exports openapp_i18n_macros::tr ───────────────────────────────────
//
// Gap: `crates/openapp-i18n/src/lib.rs:1-8` (the 8-line Phase-0 placeholder) has no i18n-macros
// reference. CRATES.md:3082 specifies `pub use openapp_i18n_macros::tr;` — the re-export through
// which `openapp_i18n::tr!` reaches the C3 trybuild fixtures and C8's widget strings. Without it
// the macro is unreachable through the public crate even after the member lands.
#[test]
fn i18n_lib_reexports_tr_macro() {
    let i18n_lib = read_under_root("crates/openapp-i18n/src/lib.rs");
    assert!(
        !i18n_lib.is_empty(),
        "crates/openapp-i18n/src/lib.rs must be readable"
    );
    assert!(
        i18n_lib.contains("pub use openapp_i18n_macros::tr"),
        "CRATES.md:3082 requires `crates/openapp-i18n/src/lib.rs` to re-export \
         `pub use openapp_i18n_macros::tr;` (the path by which `openapp_i18n::tr!` reaches every \
         consumer), but the 8-line Phase-0 placeholder has no i18n-macros re-export. \
         GREENS when p5i18n-06 adds the re-export."
    );
}
