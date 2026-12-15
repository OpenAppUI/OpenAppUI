//! **Hook-removal SOURCE-PRESENCE certificate (workspace-wide) —
//! `Widget::__register_children` → `register_children`.**
//!
//! Option B of the reactive-swap fix, last big holdout. This file is the
//! WORKSPACE-WIDE AP#15 source-presence guard that the dunder token is
//! ERADICATED from every PRODUCTION `crates/*/src/**/*.rs` file (def-lines AND
//! call expressions) and that the trait method has been re-homed as the
//! first-class `fn register_children`, with the `impl Widget for Box<dyn Widget>`
//! forwarder REMOVED. It complements (does not duplicate) the per-file behavioral
//! certificate `seam_hookrm_register_children_first_class_certificate.rs`: THAT
//! file proves the driver still drains a real container's children (the landmine
//! oracle); THIS file proves the rename reached EVERY production override across
//! all four crates that carry one (openapp-widget, openapp-widgets, openapp-scene,
//! openapp-devtools), including the nested-module files `inner/window_widget.rs`
//! and `virtual_list/widget.rs` a non-recursive grep would miss.
//!
//! ## Why a recursive whole-tree walk (not a fixed file list)
//!
//! A trait-method rename is workspace-wide ATOMIC: the instant the trait default
//! is renamed, EVERY `fn __register_children` override across the workspace is an
//! `E0407` "not a member of trait `Widget`". The maker performs this as a single
//! scripted blind sweep `__register_children` → `register_children` over all
//! `*.rs` plus ~4 targeted hand-edits. A missed override anywhere breaks the
//! whole-workspace build, so this certificate refuses to enumerate a brittle
//! hand-list — it WALKS each production crate's `src/` tree recursively and
//! asserts the token is gone from real code everywhere.
//!
//! ## Scope fence (DO NOT WEAKEN)
//!
//! - Asserts on PRODUCTION `crates/*/src/**` ONLY. Test/example/xtask overrides
//!   are covered by the atomic build (they fail E0407 too) and by the sibling
//!   behavioral certificate; scanning them here would couple this guard to churn
//!   in unrelated test files.
//! - Targets the EXACT token `__register_children`. It does NOT touch sibling
//!   dunder methods (`__register_into`, `__lay_out_children`,
//!   `__register_drop_targets`, `__bind_widget_id`, `__ime_*`, …) — those stay
//!   dunder by the card's scope fence, and the token is substring-safe (it is
//!   never a sub-token of another identifier; verified by the planning grep
//!   `grep -hoE '\w*__register_children\w*'` returning only `__register_children`).
//! - Comment-strips before matching so the `# First-class (hook-removal)` doc
//!   prose (which may legitimately reference the OLD name to explain the
//!   migration) does NOT keep this RED after the fix — only REAL CODE counts.
//!
//! ## RED-now / GREEN-on-fix
//!
//! RED at HEAD: every production override + the trait default + the Box forwarder
//! + the four call sites still use `__register_children`. GREEN only once the
//! maker lands the complete rename + the trait-default first-classing + the
//! forwarder removal. Do NOT `#[ignore]`, invert, narrow the walked roots, or
//! delete an assertion to pass — that is a band-aid and defeats the guard.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The workspace root (two levels up from this crate's `CARGO_MANIFEST_DIR`,
/// `crates/openapp-widget`). Used to reach sibling crates' `src/` trees.
fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent() // crates/
        .and_then(Path::parent) // workspace root
        .expect("CARGO_MANIFEST_DIR must be crates/openapp-widget")
        .to_path_buf()
}

/// The four production crates that carry a `register_children` override (or, for
/// openapp-widget, the trait def + Box impl + the driver). Every other crate has
/// no override and is irrelevant to this guard.
const PRODUCTION_SRC_CRATES: &[&str] = &[
    "crates/openapp-widget/src",
    "crates/openapp-widgets/src",
    "crates/openapp-scene/src",
    "crates/openapp-devtools/src",
];

/// Recursively collect every `*.rs` file under `dir`.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("RED (setup): cannot read {} ({e})", dir.display()));
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().map(|x| x == "rs").unwrap_or(false) {
            out.push(path);
        }
    }
}

/// Strip `/* … */` block comments and `// …` line comments so the certificate
/// asserts on REAL CODE, never on rustdoc/`//` prose that mentions the old token.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Gather every production `*.rs` file (comment-stripped code) that still
/// contains the dunder token. Returns `(relative_path, count)` per offender.
fn dunder_offenders() -> Vec<(String, usize)> {
    let root = workspace_root();
    let mut files = Vec::new();
    for rel in PRODUCTION_SRC_CRATES {
        let dir = root.join(rel);
        assert!(
            dir.is_dir(),
            "RED (setup): expected production src dir {} — re-anchor this certificate.",
            dir.display()
        );
        collect_rs(&dir, &mut files);
    }

    let mut offenders = Vec::new();
    for file in files {
        let raw = std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("RED (setup): cannot read {} ({e})", file.display()));
        let code = strip_comments(&raw);
        let n = code.matches("__register_children").count();
        if n > 0 {
            let rel = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .display()
                .to_string();
            offenders.push((rel, n));
        }
    }
    offenders.sort();
    offenders
}

// ───────────────────────────────────────────────────────────────────────────
// SPEC-RED-1 — ZERO `__register_children` CODE tokens survive anywhere in the
//              four production src trees (def-lines, call sites, forwarder).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn no_dunder_register_children_in_any_production_src() {
    let offenders = dunder_offenders();
    assert!(
        offenders.is_empty(),
        "spec_red: the hook-removal rename must eradicate every \
         `__register_children` CODE token from production `crates/*/src/**` — \
         the trait default (widget.rs), all container overrides, the four call \
         sites, and the `impl Widget for Box<dyn Widget>` forwarder. \
         Remaining offenders (comment-stripped count): {offenders:?}"
    );
}

// ───────────────────────────────────────────────────────────────────────────
// SPEC-RED-2 — the renamed first-class trait method IS present + named
//              `register_children` (the positive half — guards against a maker
//              who merely DELETES the dunder without re-homing it).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn register_children_is_the_first_class_trait_method() {
    let root = workspace_root();
    let widget_rs = root.join("crates/openapp-widget/src/widget.rs");
    let raw = std::fs::read_to_string(&widget_rs)
        .unwrap_or_else(|e| panic!("RED (setup): cannot read {} ({e})", widget_rs.display()));
    let code = strip_comments(&raw);
    let normalized: String = code.split_whitespace().collect::<Vec<_>>().join(" ");

    assert!(
        normalized.contains("fn register_children(&mut self, arena: &mut WidgetArena)"),
        "spec_red: widget.rs must declare the renamed first-class trait method \
         `fn register_children(&mut self, arena: &mut WidgetArena)` (was \
         `__register_children`, widget.rs:214). The dunder must be RE-HOMED, \
         not merely deleted."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// SPEC-RED-3 — the `impl Widget for Box<dyn Widget>` forwarder is GONE. After
//              removal a bare `boxed.register_children(arena)` binds the blanket
//              impl's no-op DEFAULT — so there must be NO `register_children`
//              forwarder body in that block (the driver reads it first-class on
//              the inner `&mut dyn Widget` instead). Mirrors `forget_child` /
//              `register_text_model`, which are NOT forwarded.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn box_dyn_widget_has_no_register_children_forwarder() {
    let root = workspace_root();
    let widget_rs = root.join("crates/openapp-widget/src/widget.rs");
    let raw = std::fs::read_to_string(&widget_rs)
        .unwrap_or_else(|e| panic!("RED (setup): cannot read {} ({e})", widget_rs.display()));
    let code = strip_comments(&raw);
    let normalized: String = code.split_whitespace().collect::<Vec<_>>().join(" ");

    // The HEAD forwarder body is `(**self).__register_children(arena)`; the only
    // post-rename shape a careless forwarder could take is
    // `(**self).register_children(arena)`. Neither may survive.
    assert!(
        !normalized.contains("(**self).register_children(arena)")
            && !normalized.contains("(**self).__register_children(arena)"),
        "spec_red: the `impl Widget for Box<dyn Widget>` forwarder for \
         register_children must be REMOVED (replaced by a first-class comment, \
         mirroring `forget_child` / `register_text_model`). A residual \
         `(**self).register_children(arena)` forward re-introduces the no-op trap."
    );
}
