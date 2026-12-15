//! `cargo xtask audit-foreign-types` — Dependency_Roadmap §Fix #3 /
//! v0.2-backlog AP#10 foreign-type / public-API CI lint.
//!
//! ## The invariant this enforces
//!
//! Per `docs/build/README.md` §"Public API discipline",
//! `docs/Dependency_Roadmap.md` §Fix #3 (line 233), and ARCHITECTURE.md
//! §7.6 / §14.1: **a foreign type — a type from an EXTERNAL dependency
//! (`skia_safe`, `winit`, `taffy`, `objc2`, `softbuffer`, `wgpu`,
//! `arboard`, `rfd`, `muda`, `metal`, `accesskit`, `ureq`, …) — must NOT
//! appear in the public API of the `openapp-*` framework crates**, with
//! NO escape hatch. Sibling crates reach a backend through a
//! `#[doc(hidden)] pub mod __private` (exemption 7 below), never through
//! the umbrella.
//!
//! Until this card, the discipline was enforced only by the manual
//! per-PR verifier protocol; this audit automates it as a CI-gate
//! subcommand (Dependency_Roadmap §Fix #3 / §10.1).
//!
//! ## What counts as a leak
//!
//! A line matched by this audit is a `pub` item — `pub fn` / `pub struct`
//! / `pub enum` / `pub trait` / `pub type` / `pub use` / a `pub` struct
//! field — whose text references a forbidden foreign-crate path prefix
//! (e.g. `skia_safe::Surface`, `taffy::Style`, `objc2_foundation::…`)
//! OUTSIDE a string / comment, and that is not covered by one of the
//! sanctioned exemptions below.
//!
//! ## Forbidden foreign-crate prefixes
//!
//! The set is built from the workspace's external dependencies (README
//! §"Public API discipline" forbidden list + the Roadmap §Fix #3 /
//! §10.1 `FORBIDDEN` grep) minus the `openapp-*` / `std` / `core` /
//! `alloc` "own" set and minus the ALLOWED-vocab crates. See
//! [`FORBIDDEN_PREFIXES`](crate::audit_foreign_types::FORBIDDEN_PREFIXES).
//!
//! The release ships ONE semver boundary — the umbrella — and no foreign
//! 0.x type may sit on it, so `accesskit::` (and `ureq::` /
//! `raw_window_handle::`) are forbidden like every other dependency crate.
//! The openapp-owned `AxTreeUpdate` / `AxActionRequest` / `AxAction`
//! newtypes in `openapp-widget` are the public vocabulary.
//!
//! ## Sanctioned exemptions (why the clean tree PASSes)
//!
//! An otherwise-matching hit is EXEMPT when any of the following holds —
//! each mirrors a rule the manual verifier protocol already applies:
//!
//! 1. **Skia paragraph input** — none: the recorder's Skia input is
//!    `pub(crate)`, fed by `openapp_paint::__private::record_native_text`.
//! 2. **Test-support gate** — the item (or its enclosing `impl` / `mod`
//!    block) carries a `#[cfg(…)]` that can only be true in a test world:
//!    `#[cfg(test)]`, `#[cfg(any(test, feature = "__test-support"))]`,
//!    `#[cfg(all(feature = "ureq", any(test, feature = "__test-support")))]`
//!    (README §"Test-support exemption", Q18). The predicate is EVALUATED
//!    three-valued (the same rule as the w6-10 umbrella census's
//!    `possible`), so `any(test, feature = "layout-internals")` — which an
//!    always-on production feature can satisfy — exempts nothing. Includes
//!    any file under a
//!    `test_support/` module directory.
//! 3. **`#[doc(hidden)]`** — exempts nothing: a doc-hidden
//!    `pub fn` is still app-callable (the w6-10 census rule "doc-hidden
//!    alone cannot exempt an app-callable signature"). Hide a seam with
//!    `pub(crate)`, a __test-support gate, or a `__private` module whose
//!    contents name no foreign type in a portable world.
//! 4. **`pub(crate)` / `pub(super)` / `pub(in …)`** — restricted
//!    visibility is not a public-API leak.
//! 5. **Non-portable cfg-gate** — the item (or its enclosing `impl` /
//!    `mod` block, or a file-head `#![cfg(…)]`) can only be compiled
//!    OUTSIDE the portable default world: a platform predicate
//!    (`target_os = "…"` / `windows` / `unix` / `target_family`) or a
//!    feature that is in NO crate's `default` set (transitively through
//!    `dep/feature` forwards — see `Policy::default_features`). Such an
//!    item is backend/platform-locked by construction — the "you opted out
//!    of portability" doctrine (ARCH §7.6). A `#[cfg(feature = "skia")]`
//!    item is NOT exempt: `skia` is a default feature of the umbrella and
//!    of openapp-widget, so a stock app can name it. Also honors a
//!    backend/platform path segment
//!    (`/skia/`, `/macos/`, `/windows/`, `/linux/`, `/unix/`).
//! 6. **Inline waivers** — none: a leak is fixed in the signature, not
//!    annotated.
//! 7. **Workspace plumbing module** — the item sits inside a
//!    `#[doc(hidden)] pub mod __private` (an enclosing `pub mod __private {`
//!    block, or a file under `src/__private/` / `src/__private.rs`). That
//!    module is the documented "outside semver, workspace-only" seam
//!    between sibling crates (openapp-platform's Skia present path reaches
//!    openapp-paint's painter through it). It is NOT exempt by being
//!    doc-hidden: the w6-10 umbrella census and its foreign-crate arm
//!    (`tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`) fail if
//!    the umbrella ever re-exports a `__private` module, so nothing in it
//!    is app-nameable through the one semver boundary.
//!
//! ## Scan strategy — source-text over `pub` items
//!
//! v0.1 uses pure-string scanning over file content (NOT `syn` AST),
//! matching the sibling `audit_peek_in_reactive_scope` /
//! `audit_sketches` idiom: zero new dep cost + determinism + trivially
//! unit-testable pure parsers. Only files under `crates/openapp-*/src/`
//! are scanned (the framework surface); `xtask/` is a test-runner
//! outside the framework and is explicitly exempt (see `xtask/src/lib.rs`
//! §"Foreign-type discipline (test-runner exemption)"); `examples/` and
//! `tests/` are consumers, not the framework API.
//!
//! ## Crate-level exemption — `publish = false`
//!
//! An `openapp-*` crate whose manifest says `publish = false` is NOT part
//! of the shipped surface: nothing outside this repository can depend on
//! it, so it has no PORTABLE public API for this lint to protect. Today
//! that is exactly one crate, `openapp-widgets-testkit` — the shared
//! integration-test helper library the test-loop consolidation extracted
//! out of the per-target `tests/common/` copies. It is a
//! dev-dependency-only crate that exists to hand Skia surfaces to widget
//! test bodies; its `skia_safe::Surface` signatures are its whole point,
//! and marking each one `// foreign-type-ok:` would put a per-helper tax
//! on a crate the discipline was never aimed at. This is the same
//! test-runner exemption `xtask/` already carries, applied by a manifest
//! fact rather than by a hardcoded name, so it neither needs maintaining
//! nor silently widens: a crate that starts shipping loses `publish =
//! false` and comes back under the lint in the same commit.
//!
//! Documented limitations (acceptable for the v0.1 CI-gate, matching the
//! peek audit's stance): a forbidden prefix appearing only inside a
//! `"..."` / `r#"..."#` string body or a `//` / `/* */` comment is NOT
//! flagged (the scanner tracks string/comment state). A `pub` item whose
//! forbidden type is introduced on a CONTINUATION line (the `pub`
//! keyword and the foreign path split across lines) is matched when the
//! foreign path shares the `pub`-item's first line; the common single-
//! line signature form (and multi-line `fn` signatures whose return type
//! names the foreign path on the first line) are covered.
//!
//! ## Feature policy
//!
//! Exemption 5 needs to know which features a stock build turns on. The
//! audit reads every workspace member's `[features]` from cargo metadata
//! (`crate::roster`) and expands each crate's `default` set transitively
//! (`default = ["skia"]`, `skia = ["openapp-platform/skia"]` ⇒
//! `openapp-platform`'s `skia` is default-reached too). The resulting
//! name set is `Policy::default_features`; a `feature = "X"` predicate
//! evaluates TRUE in the portable default world iff `X` is in it.
//!
//! ## Exit codes
//!
//! - `0` — no unsanctioned foreign types in the public API (verdict PASS).
//! - `1` — one or more leaks (verdict FAIL). Each is reported `file:line`
//!   with the offending prefix + the raw line.
//! - `2` — tool error (git ls-files failed, file read failed, unknown arg).
//!
//! ## Audit output shape
//!
//! ```text
//! [audit-foreign-types] workspace root: /path/to/openapp
//! [audit-foreign-types] scanning 86 framework source files for foreign
//!   types in the public API...
//!
//! [audit-foreign-types] no leaks.
//!
//! [audit-foreign-types] verdict: PASS (0 leaks)
//! ```
//!
//! With a leak:
//!
//! ```text
//! LEAKS:
//!   - crates/openapp-foo/src/lib.rs:42  (foreign prefix `skia_safe::`)
//!     content: | pub fn foo() -> skia_safe::Color { ... }
//!     hint: wrap the foreign type in an openapp-* type, make it
//!           pub(crate), or gate the item behind __test-support / a
//!           non-default backend feature.
//!
//! [audit-foreign-types] verdict: FAIL (1 leak)
//! ```

#![deny(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Forbidden foreign-crate path prefixes. A `pub` item naming any of
/// these (outside a string / comment, and not exempted) is a public-API
/// leak.
///
/// Built from `docs/build/README.md` §"Public API discipline" (the
/// forbidden list) + `docs/Dependency_Roadmap.md` §Fix #3 / §10.1
/// (`FORBIDDEN='winit::|skia_safe::|taffy::|arboard::|rfd::|muda::|softbuffer::'`),
/// extended with the `objc2*` implementation-detail crates (README:
/// "`objc2::*`, `objc2_*::*` … safe wrappers only") and the GPU back-end
/// crates (`metal`, `wgpu`) the Phase 7 work pulled in.
///
/// `accesskit::`, `ureq::` and `raw_window_handle::` joined the set with
/// the release-surface cleanup (A4 / A6 / A7): every dependency crate is
/// forbidden, no vocabulary exception. The `objc2_*` entries use the Rust
/// module path form (underscore), which is how they appear in source
/// (`objc2_foundation::MainThreadMarker`).
pub const FORBIDDEN_PREFIXES: &[&str] = &[
    "skia_safe::",
    "winit::",
    "taffy::",
    "softbuffer::",
    "raw_window_handle::",
    "accesskit::",
    "ureq::",
    "wgpu::",
    "arboard::",
    "rfd::",
    "muda::",
    "metal::",
    "objc2::",
    "objc2_foundation::",
    "objc2_app_kit::",
    "objc2_user_notifications::",
    "objc2_uniform_type_identifiers::",
    "core_graphics::",
    "core_graphics_types::",
    "block2::",
];

/// One foreign-type leak discovered in a framework `pub` item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leak {
    /// Workspace-relative file path.
    pub file: String,
    /// 1-based line number of the `pub` item.
    pub line: u32,
    /// The forbidden foreign-crate prefix that matched (e.g. `skia_safe::`).
    pub prefix: String,
    /// Raw line content (trimmed of the trailing newline) for the report.
    pub raw_line: String,
}

/// Run the full audit against the current workspace + write the report
/// to stdout. Returns the process exit code (0 PASS, 1 FAIL, 2 tool error).
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

/// Inner entry point. Args do NOT include `argv[0]` or the subcommand;
/// only trailing options. v0.1 supports no flags.
pub fn run_with_args(args: &[String]) -> i32 {
    if let Some(a) = args.first() {
        eprintln!("[audit-foreign-types] error: unknown argument: {a}");
        eprintln!("usage: cargo xtask audit-foreign-types");
        return 2;
    }

    let repo_root = match find_repo_root() {
        Some(p) => p,
        None => {
            eprintln!(
                "[audit-foreign-types] error: could not locate workspace root (no Cargo.toml ancestor with [workspace])"
            );
            return 2;
        }
    };
    println!(
        "[audit-foreign-types] workspace root: {}",
        repo_root.display()
    );

    let roster = match crate::roster::load(&repo_root) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[audit-foreign-types] error: {e}");
            return 2;
        }
    };
    let files = match list_framework_rs_files(&roster) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[audit-foreign-types] error: {e}");
            return 2;
        }
    };
    let policy = Policy::from_roster(&roster);
    println!(
        "[audit-foreign-types] scanning {} framework source files for foreign types in the public API...",
        files.len()
    );

    let mut leaks: Vec<Leak> = Vec::new();
    for rel in &files {
        let abs = repo_root.join(rel);
        let content = match std::fs::read_to_string(&abs) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[audit-foreign-types] error: read {}: {e}", abs.display());
                return 2;
            }
        };
        for h in scan_file_content(&content, rel, &policy) {
            leaks.push(Leak {
                file: rel.clone(),
                line: h.line,
                prefix: h.prefix,
                raw_line: h.raw_line,
            });
        }
    }

    println!();
    if leaks.is_empty() {
        println!("[audit-foreign-types] no leaks.");
        println!();
        println!("[audit-foreign-types] verdict: PASS (0 leaks)");
        0
    } else {
        println!("LEAKS:");
        for l in &leaks {
            println!("  - {}:{}  (foreign prefix `{}`)", l.file, l.line, l.prefix);
            println!("    content: |{}", l.raw_line);
            println!(
                "    hint: wrap the foreign type in an openapp-* type, make it pub(crate), or \
                 gate the item behind __test-support / a non-default backend feature."
            );
        }
        println!();
        println!(
            "[audit-foreign-types] verdict: FAIL ({} leak{})",
            leaks.len(),
            if leaks.len() == 1 { "" } else { "s" }
        );
        1
    }
}

/// A file-local leak produced by [`scan_file_content`] — no file path
/// attached yet (the caller adds it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalLeak {
    /// 1-based line number of the `pub` item.
    pub line: u32,
    /// The forbidden prefix that matched.
    pub prefix: String,
    /// Raw line text.
    pub raw_line: String,
}

/// Pure parser — find every unsanctioned foreign-type reference in a
/// framework `pub` item within `content`. Pure function (except that it
/// consults `rel_path` for the path-segment + `test_support/` exemptions);
/// no I/O. Unit-testable.
///
/// Algorithm:
/// 1. Split into lines; precompute a byte→line map is unnecessary — we
///    scan line by line, tracking multi-line string / block-comment state
///    across lines so a forbidden prefix inside a `/* … */` block or a
///    multi-line raw string is not mis-flagged.
/// 2. A line is a candidate only if, with strings/comments masked, it
///    contains a `pub`-item token (`pub fn` / `pub struct` / `pub enum`
///    / `pub trait` / `pub type` / `pub use` / `pub const` / `pub static`
///    / a `pub`-prefixed struct field) AND a forbidden prefix.
/// 3. The candidate is a LEAK unless `is_exempt` holds (known text
///    recording input / __test-support / restricted visibility /
///    non-portable cfg).
pub fn scan_file_content(content: &str, rel_path: &str, policy: &Policy) -> Vec<LocalLeak> {
    let lines: Vec<&str> = content.lines().collect();

    // File-head `#![cfg(...)]` gate (e.g. metal_painter.rs's
    // `#![cfg(feature = "gpu-metal")]`) exempts the whole file when the
    // predicate cannot hold in a portable default / production world.
    let file_head_nonportable_cfg = lines.iter().take(60).any(|l| {
        let t = l.trim_start();
        t.starts_with("#![cfg(") && cfg_line_grants_exemption(t, policy)
    });

    // Path-segment exemption: a backend / platform module directory is
    // non-portable by construction.
    let path_nonportable = path_has_nonportable_segment(rel_path);

    let mut leaks: Vec<LocalLeak> = Vec::new();
    let source = crate::walk::lex(content).expect("foreign-type audit source must lex");
    let code_lines: Vec<_> = source.code().lines().collect();
    for (idx, masked) in code_lines.iter().copied().enumerate() {
        let raw = lines[idx];
        let line_no = (idx + 1) as u32;

        // Must look like a `pub` item on the (masked) line.
        if !masked_line_is_pub_item(masked) {
            continue;
        }

        // Must reference a forbidden prefix on the MASKED text (so a
        // prefix that survives only inside a string/comment is ignored).
        let audited = without_restricted_tuple_fields(masked);
        let Some(prefix) = first_forbidden_prefix(&audited) else {
            continue;
        };

        if is_exempt(
            &lines,
            idx,
            rel_path,
            file_head_nonportable_cfg,
            path_nonportable,
            policy,
        ) {
            continue;
        }

        leaks.push(LocalLeak {
            line: line_no,
            prefix: prefix.to_string(),
            raw_line: raw.to_string(),
        });
    }

    leaks
}

/// Return the first [`FORBIDDEN_PREFIXES`] entry that appears in `s`, if
/// any. Guards the `metal::` prefix against the local `openapp-paint`
/// `metal` module (`pub use metal::{…}` at lib.rs) by requiring the
/// `metal::` occurrence to be immediately followed by an uppercase-led
/// external type token (`MetalLayer` / `DeviceRef` / `CommandQueueRef` /
/// …) rather than the local module's lowercase items
/// (`metal_drawable_dims` / `metal_contents_scale`). The local module's
/// `pub use metal::{metal_contents_scale, metal_drawable_dims, Size};`
/// re-exports lowercase fn names + the local `Size` type; requiring an
/// UPPERCASE type after `metal::` avoids that false positive while still
/// catching real external `metal::MetalLayer` handles. All other
/// prefixes are unambiguous external crates.
fn first_forbidden_prefix(s: &str) -> Option<&'static str> {
    let mut best: Option<(usize, &'static str)> = None;
    for &p in FORBIDDEN_PREFIXES {
        if let Some(pos) = s.find(p) {
            if p == "metal::" {
                // Require an uppercase-led type token right after `metal::`
                // to distinguish the EXTERNAL `metal` crate
                // (`metal::MetalLayer`) from the LOCAL `openapp-paint`
                // `metal` module (`metal::metal_drawable_dims` / a `{`
                // group re-export).
                let after = &s[pos + p.len()..];
                let is_external_type = after
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_uppercase())
                    .unwrap_or(false);
                if !is_external_type {
                    continue;
                }
            }
            match best {
                Some((bp, _)) if bp <= pos => {}
                _ => best = Some((pos, p)),
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Does the (masked) line open a `pub` item whose signature we audit?
///
/// Recognizes `pub fn` / `pub struct` / `pub enum` / `pub trait` /
/// `pub type` / `pub use` / `pub const` / `pub static` / a `pub`-prefixed
/// struct field (`pub name: Type`). Requires the bare `pub ` keyword — a
/// restricted-visibility `pub(crate)` / `pub(super)` / `pub(in …)` is
/// NOT a public item and is filtered here (see [`is_exempt`] rule 4 for
/// the belt-and-suspenders check on the raw text).
fn masked_line_is_pub_item(masked: &str) -> bool {
    let t = masked.trim_start();
    // Restricted visibility is not public.
    if t.starts_with("pub(") {
        return false;
    }
    if let Some(rest) = t.strip_prefix("pub ") {
        let rest = rest.trim_start();
        // A `pub use` / `pub fn` / … keyword, or a struct field
        // (`pub name: Type`). Any of these that references a forbidden
        // prefix is auditable. We accept broadly here; the forbidden-
        // prefix + exemption gates do the real filtering.
        let _ = rest;
        return true;
    }
    false
}

/// A one-line tuple struct (`pub struct Name(pub(crate) T);`) without its
/// restricted-visibility fields: rule 4 applied per field, as it applies to
/// a field on its own line. Any other line is returned as it is.
fn without_restricted_tuple_fields(masked: &str) -> String {
    let t = masked.trim_start();
    let Some(open) = t
        .find('(')
        .filter(|&at| t.starts_with("pub struct ") && !t[..at].contains('{'))
    else {
        return masked.to_string();
    };
    let (mut depth, mut close, mut fields, mut start) = (0i32, None, Vec::new(), open + 1);
    for (at, ch) in t.char_indices().skip(open) {
        match ch {
            // The `>` of a `->` closes nothing.
            '>' if t[..at].ends_with('-') => {}
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => {
                depth -= 1;
                if depth == 0 {
                    fields.push(&t[start..at]);
                    close = Some(at);
                    break;
                }
            }
            ',' if depth == 1 => {
                fields.push(&t[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        return masked.to_string();
    };
    let public: Vec<&str> = fields
        .into_iter()
        .filter(|field| !field.trim_start().starts_with("pub("))
        .collect();
    format!("{}({}){}", &t[..open], public.join(","), &t[close + 1..])
}

/// Is a matching hit at `lines[idx]` exempt from the audit?
///
/// See the module rustdoc "Sanctioned exemptions" list for the rules
/// and their rationale.
fn is_exempt(
    lines: &[&str],
    idx: usize,
    rel_path: &str,
    file_head_nonportable_cfg: bool,
    path_nonportable: bool,
    policy: &Policy,
) -> bool {
    let raw_line = lines[idx];

    // Rule 4 — restricted visibility (belt-and-suspenders on the raw
    // text; `masked_line_is_pub_item` already filters `pub(`).
    if raw_line.trim_start().starts_with("pub(") {
        return true;
    }

    // Rule 5(path) — a backend / platform module directory.
    if path_nonportable {
        return true;
    }
    // Rule 2(path) — a `test_support/` module directory.
    if rel_path.contains("/test_support/") || rel_path.contains("test_support.rs") {
        return true;
    }
    // Rule 7(path) — a `__private/` plumbing module directory.
    if rel_path.contains("/__private/") || rel_path.ends_with("/__private.rs") {
        return true;
    }
    // Rule 5(file) — a file-head `#![cfg(non-portable)]`.
    if file_head_nonportable_cfg {
        return true;
    }

    // A `_for_test` naming convention (test-only accessor) — belt-and-
    // suspenders for the __test-support gate.
    if raw_line.contains("_for_test") {
        return true;
    }

    // Scan the preceding attribute / doc block AND the nearest enclosing
    // `impl` / `mod` block header for a __test-support cfg or a non-portable
    // cfg.
    scan_context_for_exemption(lines, idx, policy)
}

/// Walk backward from the item at `idx` through its own preceding
/// attribute / doc lines, then continue to the nearest enclosing
/// `impl` / `mod` block opener and inspect ITS preceding attributes.
/// Returns true if any of them grants an exemption.
fn scan_context_for_exemption(lines: &[&str], idx: usize, policy: &Policy) -> bool {
    // (a) The item's own preceding attribute / doc block.
    if attr_block_grants_exemption(lines, idx, policy) {
        return true;
    }

    // (b) The nearest enclosing `impl` / `mod` opener above `idx`, and
    // ITS preceding attribute block (covers e.g. an `impl` block gated
    // `#[cfg(all(target_os = "macos", feature = "spellcheck"))]` whose
    // inner `pub fn` carries only `#[must_use]`).
    let mut item_indent = indent_of(lines[idx]);
    let mut i = idx;
    while i > 0 {
        i -= 1;
        let l = lines[i];
        let t = l.trim_start();
        if t.is_empty() {
            continue;
        }
        let ind = indent_of(l);
        // Only consider a lesser-indented structural opener as the
        // enclosing block (a sibling item at equal indent is not our
        // encloser).
        if ind < item_indent
            && (t.starts_with("impl ")
                || t.starts_with("impl<")
                || t.starts_with("mod ")
                || t.starts_with("pub mod ")
                || t.starts_with("pub(crate) mod ")
                || t.starts_with("trait ")
                || t.starts_with("pub trait "))
        {
            // Rule 7(block) — the enclosing module is the workspace
            // plumbing seam.
            if t.starts_with("pub mod __private") || t.starts_with("mod __private") {
                return true;
            }
            if attr_block_grants_exemption(lines, i, policy) {
                return true;
            }
            // Keep walking outward: a `mod` may itself be gated at a
            // still-lesser indent (an `impl` inside a __test-support `mod`).
            item_indent = ind;
        }
    }
    false
}

/// Inspect the contiguous run of attribute (`#[…]` / `#![…]`) and doc
/// (`///` / `//!`) and `//`-comment lines immediately preceding
/// `lines[idx]` for a `#[cfg(…)]` that cannot hold in a production,
/// portable-default world (__test-support gate or non-portable gate).
fn attr_block_grants_exemption(lines: &[&str], idx: usize, policy: &Policy) -> bool {
    let mut i = idx;
    while i > 0 {
        i -= 1;
        let t = lines[i].trim_start();
        if t.is_empty() {
            // A blank line ends the contiguous attribute/doc block.
            break;
        }
        // Only attribute / doc / comment lines continue the block. Any
        // other code line ends it.
        let is_attr_or_doc = t.starts_with("#[")
            || t.starts_with("#![")
            || t.starts_with("///")
            || t.starts_with("//!")
            || t.starts_with("//");
        if !is_attr_or_doc {
            break;
        }
        if cfg_line_grants_exemption(t, policy) {
            return true; // rule 2 or rule 5(attr)
        }
    }
    false
}

/// One `#[cfg(…)]` / `#![cfg(…)]` line grants an exemption when its
/// predicate is impossible in a test-free world (rule 2) or impossible in
/// the portable default world (rule 5). A `#[cfg_attr(…)]` is not a gate.
fn cfg_line_grants_exemption(attr_line: &str, policy: &Policy) -> bool {
    let Some(cfg) = parse_cfg_attr(attr_line) else {
        return false;
    };
    cfg.eval(&test_world_leaf) == Some(false)
        || cfg.eval(&|k, v| portable_default_leaf(k, v, policy)) == Some(false)
}

/// What the audit knows about the workspace's feature worlds (module
/// rustdoc §"Feature policy").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    /// Every feature name some crate's `default` set reaches, transitively
    /// through `dep/feature` forwards. `feature = "X"` with `X` in here is
    /// TRUE in the portable default world, so it exempts nothing.
    pub default_features: BTreeSet<String>,
}

impl Policy {
    /// Expand every member's `default` set over the metadata feature
    /// tables: a local feature name recurses into the same crate, a
    /// `dep/feat` / `dep?/feat` forward recurses into `dep`'s table (when
    /// `dep` is a workspace member) and records `feat` by name either way.
    /// A dependency LINE's `features = [...]` counts too when the line is
    /// unconditional (normal kind, no `target` table, and either
    /// non-optional or switched on by a default-reached `dep:`) — e.g.
    /// `openapp-layout`'s `openapp-widget = { features = ["layout-internals"] }`
    /// made that feature always-on for every consumer of the layout crate.
    pub fn from_roster(roster: &crate::roster::Workspace) -> Self {
        let tables: BTreeMap<String, serde_json::Value> = roster
            .members
            .iter()
            .map(|m| (m.name.clone(), m.features.clone()))
            .collect();
        // Unconditional dependency lines per member: (dep name, optional, features).
        let member_ids: BTreeSet<&str> = roster.members.iter().map(|m| m.id.as_str()).collect();
        let mut dep_lines: BTreeMap<String, Vec<(String, bool, Vec<String>)>> = BTreeMap::new();
        if let Some(packages) = roster.metadata.get("packages").and_then(|p| p.as_array()) {
            for package in packages {
                let Some(id) = package.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !member_ids.contains(id) {
                    continue;
                }
                let Some(name) = package.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(deps) = package.get("dependencies").and_then(|d| d.as_array()) else {
                    continue;
                };
                for dep in deps {
                    let normal = dep.get("kind").is_none_or(|k| k.is_null());
                    let unconditional = dep.get("target").is_none_or(|t| t.is_null());
                    if !normal || !unconditional {
                        continue;
                    }
                    let Some(dep_name) = dep.get("name").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let optional = dep
                        .get("optional")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let feats = dep
                        .get("features")
                        .and_then(|f| f.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    dep_lines.entry(name.to_string()).or_default().push((
                        dep_name.to_string(),
                        optional,
                        feats,
                    ));
                }
            }
        }
        let mut default_features = BTreeSet::new();
        let mut todo: Vec<(String, String)> = tables
            .keys()
            .map(|k| (k.clone(), "default".to_string()))
            .collect();
        // A dependency line becomes active for member M either because it is
        // non-optional or because M's default world names `dep:<it>`.
        let activate = |krate: &str,
                        dep: &str,
                        todo: &mut Vec<(String, String)>,
                        out: &mut BTreeSet<String>| {
            for (dep_name, _, feats) in dep_lines
                .get(krate)
                .into_iter()
                .flatten()
                .filter(|(n, _, _)| n == dep)
            {
                for feat in feats {
                    out.insert(feat.clone());
                    if tables.contains_key(dep_name) {
                        todo.push((dep_name.clone(), feat.clone()));
                    }
                }
            }
        };
        for (krate, lines) in &dep_lines {
            for (dep_name, optional, _) in lines {
                if !optional && tables.contains_key(krate) {
                    activate(krate, dep_name, &mut todo, &mut default_features);
                }
            }
        }
        let mut seen = BTreeSet::new();
        while let Some((krate, feature)) = todo.pop() {
            if !seen.insert((krate.clone(), feature.clone())) {
                continue;
            }
            if feature != "default" {
                default_features.insert(feature.clone());
            }
            let Some(list) = tables
                .get(&krate)
                .and_then(|t| t.get(&feature))
                .and_then(|v| v.as_array())
            else {
                continue;
            };
            for entry in list.iter().filter_map(|v| v.as_str()) {
                if let Some(dep) = entry.strip_prefix("dep:") {
                    activate(&krate, dep, &mut todo, &mut default_features);
                    continue;
                }
                match entry.split_once('/') {
                    Some((dep, feat)) => {
                        let dep = dep.trim_end_matches('?');
                        default_features.insert(feat.to_string());
                        activate(&krate, dep, &mut todo, &mut default_features);
                        if tables.contains_key(dep) {
                            todo.push((dep.to_string(), feat.to_string()));
                        }
                    }
                    None => todo.push((krate.clone(), entry.to_string())),
                }
            }
        }
        Self { default_features }
    }
}

/// A parsed `cfg` predicate — the subset rustc accepts: bare identifiers,
/// `key = "value"`, and `all` / `any` / `not` combinators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfgPredicate {
    /// `test`, `unix`, `feature = "x"`, `target_os = "macos"`, …
    Leaf(String, Option<String>),
    /// `all(…)`
    All(Vec<CfgPredicate>),
    /// `any(…)`
    Any(Vec<CfgPredicate>),
    /// `not(…)`
    Not(Box<CfgPredicate>),
}

impl CfgPredicate {
    /// Three-valued evaluation: `Some(true)` / `Some(false)` when every leaf
    /// the verdict depends on is decided by `leaf`, `None` otherwise.
    pub fn eval(&self, leaf: &dyn Fn(&str, Option<&str>) -> Option<bool>) -> Option<bool> {
        match self {
            CfgPredicate::Leaf(k, v) => leaf(k, v.as_deref()),
            CfgPredicate::Not(inner) => inner.eval(leaf).map(|b| !b),
            CfgPredicate::All(items) => {
                let values: Vec<_> = items.iter().map(|i| i.eval(leaf)).collect();
                if values.contains(&Some(false)) {
                    Some(false)
                } else if values.iter().all(|v| *v == Some(true)) {
                    Some(true)
                } else {
                    None
                }
            }
            CfgPredicate::Any(items) => {
                let values: Vec<_> = items.iter().map(|i| i.eval(leaf)).collect();
                if values.contains(&Some(true)) {
                    Some(true)
                } else if values.iter().all(|v| *v == Some(false)) {
                    Some(false)
                } else {
                    None
                }
            }
        }
    }
}

/// Rule 2 world: a leaf that is FALSE in every production build.
/// `__runtime-internal` is the private framework command bridge the w6-10
/// census also keeps outside the app API.
fn test_world_leaf(key: &str, value: Option<&str>) -> Option<bool> {
    match (key, value) {
        ("test", None) => Some(false),
        ("feature", Some("__test-support" | "__runtime-internal")) => Some(false),
        _ => None,
    }
}

/// Rule 5 world: the portable DEFAULT build. A platform predicate is
/// FALSE (the portable API is what every host shares); a feature is TRUE
/// iff some crate's `default` set reaches it, FALSE otherwise; `test` is
/// FALSE; anything else (`docsrs`, `debug_assertions`, …) is unknown.
fn portable_default_leaf(key: &str, value: Option<&str>, policy: &Policy) -> Option<bool> {
    match (key, value) {
        ("test", None) => Some(false),
        ("feature", Some(f)) => Some(policy.default_features.contains(f)),
        ("windows" | "unix", None) => Some(false),
        (
            "target_os"
            | "target_family"
            | "target_arch"
            | "target_env"
            | "target_vendor"
            | "target_pointer_width"
            | "target_endian",
            Some(_),
        ) => Some(false),
        _ => None,
    }
}

/// Parse the predicate out of a `#[cfg(…)]` / `#![cfg(…)]` line. Returns
/// `None` for any other attribute (`#[cfg_attr(…)]` included — it is a
/// conditional attribute, not a compilation gate) or a malformed body.
pub fn parse_cfg_attr(attr_line: &str) -> Option<CfgPredicate> {
    let t = attr_line.trim();
    let body = t
        .strip_prefix("#[cfg(")
        .or_else(|| t.strip_prefix("#![cfg("))?;
    // The attribute may carry a trailing comment; cut at the closing `)]`.
    let end = body.rfind(")]")?;
    let (pred, rest) = parse_cfg_predicate(body[..end].trim())?;
    if !rest.trim().is_empty() {
        return None;
    }
    Some(pred)
}

/// Recursive-descent parser over one predicate; returns the predicate and
/// the unconsumed remainder.
fn parse_cfg_predicate(input: &str) -> Option<(CfgPredicate, &str)> {
    let input = input.trim_start();
    let ident_len = input
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
        .map(|(i, _)| i)
        .unwrap_or(input.len());
    if ident_len == 0 {
        return None;
    }
    let (ident, rest) = input.split_at(ident_len);
    let rest_trim = rest.trim_start();
    if let Some(after) = rest_trim.strip_prefix('(') {
        let mut items = Vec::new();
        let mut cursor = after;
        loop {
            cursor = cursor.trim_start();
            if let Some(after_close) = cursor.strip_prefix(')') {
                let pred = match ident {
                    "all" => CfgPredicate::All(items),
                    "any" => CfgPredicate::Any(items),
                    "not" if items.len() == 1 => CfgPredicate::Not(Box::new(items.remove(0))),
                    _ => return None,
                };
                return Some((pred, after_close));
            }
            let (item, next) = parse_cfg_predicate(cursor)?;
            items.push(item);
            cursor = next.trim_start();
            if let Some(after_comma) = cursor.strip_prefix(',') {
                cursor = after_comma;
            } else if !cursor.starts_with(')') {
                return None;
            }
        }
    }
    if let Some(after_eq) = rest_trim.strip_prefix('=') {
        let after_eq = after_eq.trim_start();
        let quoted = after_eq.strip_prefix('"')?;
        let close = quoted.find('"')?;
        return Some((
            CfgPredicate::Leaf(ident.to_string(), Some(quoted[..close].to_string())),
            &quoted[close + 1..],
        ));
    }
    Some((CfgPredicate::Leaf(ident.to_string(), None), rest))
}

/// Does the workspace-relative path contain a backend / platform module
/// directory segment?
fn path_has_nonportable_segment(rel_path: &str) -> bool {
    rel_path.contains("/skia/")
        || rel_path.contains("/macos/")
        || rel_path.contains("/windows/")
        || rel_path.contains("/linux/")
        || rel_path.contains("/unix/")
}

/// Count leading ASCII-space / tab indentation of a line.
fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// True when a manifest's text carries a top-level `publish = false`.
/// Whitespace-tolerant; ignores the value inside a comment.
pub fn manifest_is_unpublished(manifest: &str) -> bool {
    manifest.lines().any(|l| {
        let t = l.trim();
        if t.starts_with('#') {
            return false;
        }
        let Some(rest) = t.strip_prefix("publish") else {
            return false;
        };
        rest.trim_start()
            .strip_prefix('=')
            .map(|v| v.trim() == "false")
            .unwrap_or(false)
    })
}

/// Enumerate every `.rs` file tracked by git under `crates/openapp-*/src/`
/// — the framework source surface this audit guards. Excludes `xtask/`
/// (test-runner exemption), `examples/`, `tests/`, `fuzz/`, and every
/// `publish = false` crate (module rustdoc §"Crate-level exemption").
fn list_framework_rs_files(roster: &crate::roster::Workspace) -> Result<Vec<String>, String> {
    let paths = roster
        .member_sources(|member| member.published && member.name.starts_with("openapp-"))
        .map_err(|error| error.to_string())?;
    Ok(paths
        .iter()
        .map(|path| crate::rel_posix(path.strip_prefix(&roster.root).expect("member source")))
        .collect())
}

/// Walk parents of CWD until we find a `Cargo.toml` that lists
/// `[workspace]`. Mirrors the sibling audits' resolver.
fn find_repo_root() -> Option<PathBuf> {
    Some(crate::walk::resolve_workspace_root())
}

/// Resolve the workspace root the same way the sibling audits do
/// (delegates to `audit_sketches::resolve_workspace_root`). Used by the
/// binary's subcommand banner + by `audit_all`.
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The portable default world the real tree has: `skia` / `spellcheck`
    /// / `ureq` are default features somewhere; `gpu-metal` / `wgpu` are
    /// not in any `default` set.
    fn policy() -> Policy {
        Policy {
            default_features: ["skia", "spellcheck", "ureq", "net-ureq", "layout-internals"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }
    fn scan(src: &str, path: &str) -> Vec<LocalLeak> {
        scan_file_content(src, path, &policy())
    }

    #[test]
    fn flags_bare_pub_fn_returning_skia_type() {
        let src = "pub fn foo() -> skia_safe::Color { unimplemented!() }\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(leaks.len(), 1, "expected 1 leak, got: {leaks:?}");
        assert_eq!(leaks[0].prefix, "skia_safe::");
        assert_eq!(leaks[0].line, 1);
    }

    #[test]
    fn flags_pub_struct_field_with_taffy_type() {
        let src = "\
pub struct Ctx {
    pub tree: taffy::TaffyTree,
}
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(leaks.len(), 1, "expected 1 leak, got: {leaks:?}");
        assert_eq!(leaks[0].prefix, "taffy::");
        assert_eq!(leaks[0].line, 2);
    }

    #[test]
    fn pub_crate_is_not_a_public_leak() {
        let src = "    pub(crate) taffy: &'a mut taffy::TaffyTree,\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert!(leaks.is_empty(), "pub(crate) must be exempt: {leaks:?}");
    }

    // A one-line tuple struct names a foreign type only in a `pub(crate)`
    // field; a `pub` field still leaks.
    #[test]
    fn a_restricted_tuple_field_is_not_a_public_leak() {
        let src = "pub struct AxTreeUpdate(pub(crate) accesskit::TreeUpdate);\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "a pub(crate) tuple field must be exempt: {leaks:?}"
        );
        let src = "pub struct Leak(pub(crate) u8, pub accesskit::TreeUpdate);\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(leaks.len(), 1, "a pub tuple field still leaks: {leaks:?}");
        assert_eq!(leaks[0].prefix, "accesskit::");
    }

    // A doc-hidden `pub fn` is still app-callable, so the marker exempts
    // nothing.
    #[test]
    fn doc_hidden_alone_does_not_exempt() {
        let src = "\
    #[doc(hidden)]
    pub fn __internals(&mut self) -> &mut taffy::TaffyTree { self.t }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(leaks.len(), 1, "#[doc(hidden)] must not exempt: {leaks:?}");
    }

    #[test]
    fn test_support_cfg_item_is_exempt() {
        let src = "\
    #[cfg(any(test, feature = \"__test-support\"))]
    #[doc(hidden)]
    pub fn __layout_internals(&mut self) -> &mut taffy::TaffyTree { self.t }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "__test-support gate must be exempt: {leaks:?}"
        );
    }

    /// The `any(…)` hole: a production feature inside the same `any` as
    /// `__test-support` makes the item reachable in production, so it is a
    /// leak.
    #[test]
    fn any_with_a_production_feature_is_not_exempt() {
        let src = "\
    #[cfg(any(test, feature = \"__test-support\", feature = \"layout-internals\"))]
    pub fn __layout_internals(&mut self) -> &mut taffy::TaffyTree { self.t }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(
            leaks.len(),
            1,
            "any(__test-support, production) must leak: {leaks:?}"
        );
        // Discriminator control: the same shape under `all(…)` can only
        // compile in a test world and stays exempt.
        let src = "\
    #[cfg(all(feature = \"ureq\", any(test, feature = \"__test-support\")))]
    pub fn resolver() -> ureq::unversioned::resolver::DefaultResolver { todo!() }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "all(prod, __test-support) is test-only: {leaks:?}"
        );
    }

    /// A `cfg_attr(docsrs, doc(cfg(feature = "__test-support")))` is a doc
    /// decoration, not a gate.
    #[test]
    fn cfg_attr_mentioning_test_support_is_not_a_gate() {
        let src = "\
    #[cfg_attr(docsrs, doc(cfg(feature = \"__test-support\")))]
    pub fn leak() -> skia_safe::Image { todo!() }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(leaks.len(), 1, "cfg_attr must not exempt: {leaks:?}");
    }

    // `skia` is a DEFAULT feature of the umbrella and of openapp-widget, so
    // a stock app can name the item: exemption 5 does not apply to a
    // default-reached feature.
    #[test]
    fn default_feature_gate_does_not_exempt() {
        let src = "\
    #[cfg(feature = \"skia\")]
    pub fn from_skia_image(image: skia_safe::Image) -> Self { Self }
";
        let leaks = scan(src, "crates/openapp-paint/src/image.rs");
        assert_eq!(
            leaks.len(),
            1,
            "a default `skia` gate must not exempt: {leaks:?}"
        );
    }

    #[test]
    fn non_default_feature_gate_is_exempt() {
        let src = "\
    #[cfg(feature = \"gpu-metal\")]
    pub fn device(&self) -> Option<&metal::DeviceRef> { None }
";
        let leaks = scan(src, "crates/openapp-paint/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "a non-default feature gate is exempt: {leaks:?}"
        );
        // Discriminator: the same item under `any(default, non-default)`
        // is reachable in the default world.
        let src = "\
    #[cfg(any(feature = \"skia\", feature = \"gpu-metal\"))]
    pub fn device(&self) -> Option<&metal::DeviceRef> { None }
";
        let leaks = scan(src, "crates/openapp-paint/src/lib.rs");
        assert_eq!(
            leaks.len(),
            1,
            "any(default, non-default) is default-reachable: {leaks:?}"
        );
    }

    #[test]
    fn enclosing_impl_cfg_gate_exempts_inner_pub_fn() {
        // The doc_tag pattern: the `impl` is platform-gated; the inner
        // `pub fn` carries only `#[must_use]`.
        let src = "\
#[cfg(all(target_os = \"macos\", feature = \"spellcheck\"))]
impl NSSpellCheckerProvider {
    #[must_use]
    pub fn doc_tag(&self) -> objc2_foundation::NSInteger { self.doc_tag }
}
";
        let leaks = scan(src, "crates/openapp-text/src/spellcheck.rs");
        assert!(
            leaks.is_empty(),
            "enclosing impl platform gate must exempt the inner pub fn: {leaks:?}"
        );
    }

    #[test]
    fn an_outer_gated_module_exempts_a_nested_impl_but_an_ungated_one_does_not() {
        let gated = "\
#[cfg(any(test, feature = \"__test-support\"))]
mod test_support {
    impl Wire {
        pub fn into_accesskit(self) -> accesskit::TreeUpdate { self.0 }
    }
}
";
        assert!(scan(gated, "crates/openapp-widget/src/ax_wire.rs").is_empty());
        // Discriminator: the same nesting under a production module leaks.
        let open = gated.replace("#[cfg(any(test, feature = \"__test-support\"))]\n", "");
        assert_eq!(scan(&open, "crates/openapp-widget/src/ax_wire.rs").len(), 1);
    }

    #[test]
    fn negated_platform_gate_is_portable_and_leaks() {
        let src = "\
    #[cfg(not(target_os = \"macos\"))]
    pub fn marker() -> objc2_foundation::MainThreadMarker { todo!() }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(
            leaks.len(),
            1,
            "not(platform) holds on the other hosts: {leaks:?}"
        );
    }

    #[test]
    fn file_head_non_default_cfg_exempts_the_file() {
        let src = "#![cfg(feature = \"gpu-metal\")]\npub fn layer(&self) -> &metal::MetalLayerRef { todo!() }\n";
        assert!(scan(src, "crates/openapp-paint/src/metal_painter.rs").is_empty());
        let src =
            "#![cfg(feature = \"skia\")]\npub fn layer(&self) -> &skia_safe::Canvas { todo!() }\n";
        assert_eq!(
            scan(src, "crates/openapp-paint/src/painter.rs").len(),
            1,
            "a default-feature file head is portable"
        );
    }

    #[test]
    fn macos_path_segment_is_exempt() {
        let src = "    pub fn new_on_main_thread(_mtm: objc2_foundation::MainThreadMarker) -> Self { Self::new() }\n";
        let leaks = scan(
            src,
            "crates/openapp-platform-services/src/macos/filesystem.rs",
        );
        assert!(
            leaks.is_empty(),
            "a /macos/ path segment must be exempt: {leaks:?}"
        );
    }

    #[test]
    fn skia_path_segment_is_exempt() {
        let src = "    pub fn device(&self) -> Option<&metal::DeviceRef> { None }\n";
        let leaks = scan(src, "crates/openapp-paint/src/skia/metal_painter.rs");
        assert!(
            leaks.is_empty(),
            "a /skia/ path segment must be exempt: {leaks:?}"
        );
    }

    // The recorder's input has no special case: it is flagged like any
    // other.
    #[test]
    fn the_recording_input_has_no_special_case() {
        let path = "crates/openapp-paint/src/recorded_paragraph.rs";
        let src = "impl ParagraphRecorder {\n    pub fn native_text(&mut self,paragraph:&skia_safe::textlayout::Paragraph,origin:Point<Local>) { }\n}\n";
        assert_eq!(
            scan(src, path).len(),
            1,
            "native_text must be flagged like any other pub fn"
        );
        assert_eq!(
            scan(
                "pub fn skia_scope() -> &skia_safe::Canvas { todo!() }\n",
                "crates/openapp-paint/src/skia_scope.rs"
            )
            .len(),
            1
        );
        // The real door: the same input inside the workspace plumbing module.
        let src = "pub mod __private {\n    pub fn record_native_text(r:&mut ParagraphRecorder,paragraph:&skia_safe::textlayout::Paragraph,origin:Point<Local>) { }\n}\n";
        assert!(scan(src, "crates/openapp-paint/src/lib.rs").is_empty());
    }

    #[test]
    fn test_support_module_path_is_exempt() {
        let src =
            "pub fn build_test_painter(surface: skia_safe::Surface) -> SkiaPainter { todo!() }\n";
        let leaks = scan(src, "crates/openapp-paint/src/test_support/mod.rs");
        assert!(
            leaks.is_empty(),
            "a test_support/ module path must be exempt: {leaks:?}"
        );
    }

    #[test]
    fn for_test_naming_is_exempt() {
        let src = "    pub fn surface_mut_for_test(&mut self) -> Option<&mut skia_safe::Surface> { None }\n";
        let leaks = scan(src, "crates/openapp-paint/src/skia/painter.rs");
        assert!(
            leaks.is_empty(),
            "_for_test naming must be exempt: {leaks:?}"
        );
    }

    // There is no self-serve waiver: the comment below documents nothing
    // the audit honors.
    #[test]
    fn allow_list_comment_no_longer_exempts() {
        let src = "\
    // foreign-type-ok: sanctioned back-end handoff, see ARCH §7.6
    pub fn raw(&self) -> &winit::window::Window { &self.w }
";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(
            leaks.len(),
            1,
            "// foreign-type-ok: must not exempt: {leaks:?}"
        );
    }

    // No dependency crate is vocabulary.
    #[test]
    fn accesskit_ureq_and_raw_window_handle_are_forbidden() {
        for (src, prefix) in [
            (
                "pub fn publish() -> accesskit::TreeUpdate { todo!() }\n",
                "accesskit::",
            ),
            ("pub use ureq::unversioned::resolver::Resolver;\n", "ureq::"),
            (
                "pub fn handle(&self) -> raw_window_handle::RawWindowHandle { todo!() }\n",
                "raw_window_handle::",
            ),
        ] {
            let leaks = scan(src, "crates/openapp-widget/src/lib.rs");
            assert_eq!(leaks.len(), 1, "{prefix} must be flagged: {leaks:?}");
            assert_eq!(leaks[0].prefix, prefix);
        }
    }

    #[test]
    fn foreign_prefix_inside_string_is_not_flagged() {
        let src = "pub const MSG: &str = \"do not use skia_safe::Color here\";\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "a forbidden prefix inside a string body must not be flagged: {leaks:?}"
        );
    }

    #[test]
    fn foreign_prefix_inside_line_comment_is_not_flagged() {
        let src = "pub fn ok() -> u32 { 0 } // returns nothing like skia_safe::Color\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "a forbidden prefix inside a line comment must not be flagged: {leaks:?}"
        );
    }

    #[test]
    fn local_metal_module_reexport_is_not_flagged() {
        let src = "pub use metal::{metal_contents_scale, metal_drawable_dims, Size};\n";
        let leaks = scan(src, "crates/openapp-paint/src/lib.rs");
        assert!(
            leaks.is_empty(),
            "the local `metal` module re-export must not be flagged: {leaks:?}"
        );
    }

    #[test]
    fn external_metal_type_is_flagged_when_unexempted() {
        let src = "pub fn make(l: metal::MetalLayer) -> Self { Self }\n";
        let leaks = scan(src, "crates/openapp-foo/src/lib.rs");
        assert_eq!(
            leaks.len(),
            1,
            "external metal::MetalLayer in a portable path must be flagged: {leaks:?}"
        );
        assert_eq!(leaks[0].prefix, "metal::");
    }

    #[test]
    fn private_plumbing_module_is_exempt_but_a_sibling_is_not() {
        let src = "\
#[doc(hidden)]
pub mod __private {
    pub fn begin_frame(surface: &mut skia_safe::Surface) {}
}
pub mod public {
    pub fn begin_frame(surface: &mut skia_safe::Surface) {}
}
";
        let leaks = scan(src, "crates/openapp-paint/src/lib.rs");
        assert_eq!(leaks.len(), 1, "only the sibling module leaks: {leaks:?}");
        assert_eq!(leaks[0].line, 6);
        let src = "pub fn present(buffer: softbuffer::Buffer<'_, A, B>) {}\n";
        assert!(scan(src, "crates/openapp-paint/src/__private/present.rs").is_empty());
        assert!(scan(src, "crates/openapp-paint/src/__private.rs").is_empty());
    }

    #[test]
    fn cfg_parser_handles_nesting_values_and_rejects_garbage() {
        let parsed =
            parse_cfg_attr("#[cfg(all(target_os = \"macos\", not(any(test, feature = \"x\"))))]")
                .unwrap();
        assert_eq!(
            parsed,
            CfgPredicate::All(vec![
                CfgPredicate::Leaf("target_os".into(), Some("macos".into())),
                CfgPredicate::Not(Box::new(CfgPredicate::Any(vec![
                    CfgPredicate::Leaf("test".into(), None),
                    CfgPredicate::Leaf("feature".into(), Some("x".into())),
                ]))),
            ])
        );
        assert!(
            parse_cfg_attr("#[cfg_attr(docsrs, doc(cfg(feature = \"__test-support\")))]").is_none()
        );
        assert!(parse_cfg_attr("#[cfg(all(test,)]").is_none(), "unbalanced");
        assert!(parse_cfg_attr("#[cfg(test)] // trailing comment").is_some());
    }

    #[test]
    fn policy_expands_defaults_through_forwards_and_dependency_lines() {
        let metadata = serde_json::json!({
            "workspace_root": ".", "workspace_members": [],
            "packages": [
                {"id": "umbrella 0.1.0", "name": "umbrella", "dependencies": [
                    {"name": "leaf", "kind": null, "target": null, "optional": false, "features": ["always-on"]},
                    {"name": "leaf", "kind": null, "target": "cfg(target_os = \"macos\")", "optional": false, "features": ["gpu-metal"]},
                    {"name": "opt", "kind": null, "target": null, "optional": true, "features": ["via-opt"]},
                    {"name": "never", "kind": null, "target": null, "optional": true, "features": ["unreached"]}
                ]},
                {"id": "leaf 0.1.0", "name": "leaf", "dependencies": []},
                {"id": "opt 0.1.0", "name": "opt", "dependencies": []}
            ]
        });
        let members = vec![
            crate::roster::Member {
                id: "umbrella 0.1.0".into(),
                name: "umbrella".into(),
                directory: PathBuf::new(),
                targets: vec![],
                features: serde_json::json!({"default": ["skia", "json"], "skia": ["leaf/skia"], "json": ["dep:opt"], "gpu-metal": ["leaf/gpu-metal"]}),
                published: true,
            },
            crate::roster::Member {
                id: "leaf 0.1.0".into(),
                name: "leaf".into(),
                directory: PathBuf::new(),
                targets: vec![],
                features: serde_json::json!({"default": [], "skia": ["raster"], "raster": [], "gpu-metal": [], "always-on": []}),
                published: true,
            },
            crate::roster::Member {
                id: "opt 0.1.0".into(),
                name: "opt".into(),
                directory: PathBuf::new(),
                targets: vec![],
                features: serde_json::json!({"default": [], "via-opt": [], "unreached": []}),
                published: true,
            },
        ];
        let roster = crate::roster::Workspace {
            root: PathBuf::new(),
            members,
            metadata,
        };
        let policy = Policy::from_roster(&roster);
        let expect: BTreeSet<String> = ["skia", "json", "raster", "always-on", "via-opt"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(policy.default_features, expect, "{policy:?}");
        assert!(
            !policy.default_features.contains("gpu-metal"),
            "a target-table line is not a default set"
        );
    }

    #[test]
    fn manifest_publish_false_is_recognized() {
        assert!(manifest_is_unpublished("[package]\npublish = false\n"));
        assert!(manifest_is_unpublished("[package]\npublish=false\n"));
        assert!(manifest_is_unpublished(
            "[package]\n  publish  =  false  \n"
        ));
    }

    #[test]
    fn manifest_without_publish_false_is_not_exempt() {
        assert!(!manifest_is_unpublished(
            "[package]\nname = \"openapp-paint\"\n"
        ));
        assert!(!manifest_is_unpublished("[package]\n# publish = false\n"));
        assert!(!manifest_is_unpublished(
            "[package]\npublish = [\"my-registry\"]\n"
        ));
        assert!(!manifest_is_unpublished("[package]\npublish = true\n"));
    }
}
