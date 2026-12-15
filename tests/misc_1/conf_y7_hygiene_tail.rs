//! Ship-gate: audit Wave-3 Card Y7 hygiene-tail invariants.
//!
//! Structural witnesses for the mechanical hygiene findings A6-17, A5-24,
//! A6-18 and A5-21. Each reads a tracked repo file (via the workspace-root
//! `CARGO_MANIFEST_DIR`) and pins the invariant the fix establishes — not a
//! derived value — so the gate cannot silently rot back:
//!
//! - **A6-17** — the singleton-worker `on_main` thread-affinity shim had
//!   drifted into 9 byte-distinct `tests/common/on_main.rs` copies. There
//!   remains one workspace-root import module, delegating to the std-only
//!   `openapp-test-worker` leaf. The w4-02 AST census guards the sole worker
//!   implementation across all fixtures. (Debt D11.)
//! - **A5-24** — `openapp-macros` is an empty v0.2+ placeholder crate; it
//!   must NOT sit in the umbrella's `[dependencies]` (where it compiled
//!   into every consumer as dead surface) until the first macro card.
//! - **A6-18** — `.cargo/config.toml` cited `compaction_temp.md §10`, a
//!   section that does not exist. The dangling cite is gone.
//! - **A5-21** — the umbrella tokio comment claimed tokio is "ALREADY
//!   linked unconditionally" via an `openapp-async` `features = ["tokio"]`
//!   pin that does not exist; tokio rides ONLY the default `async-tokio`
//!   feature. The false phrase is gone.

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Recursively collect every `tests/common/on_main.rs` under `root`,
/// skipping build output (`target`, `target-*`) and dotdirs.
fn on_main_copies(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if name != "target" && !name.starts_with('.') && !name.starts_with("target-") {
                on_main_copies(&p, out);
            }
        } else if name == "on_main.rs"
            && p.parent()
                .and_then(|d| d.file_name())
                .and_then(|n| n.to_str())
                == Some("common")
            && p.parent()
                .and_then(|d| d.parent())
                .and_then(|d| d.file_name())
                .and_then(|n| n.to_str())
                == Some("tests")
        {
            out.push(p);
        }
    }
}

/// A6-17 / Debt D11 — one root fixture import, delegating to the shared leaf.
#[test]
fn on_main_helper_has_a_single_ssot_copy() {
    let root = workspace_root();
    let mut copies = Vec::new();
    on_main_copies(&root, &mut copies);
    copies.sort();
    let expected = root.join("tests/common/on_main.rs");
    assert_eq!(
        copies,
        vec![expected.clone()],
        "one root fixture import module; the worker implementation belongs to the leaf"
    );
    let source = fs::read_to_string(expected).expect("read root worker import module");
    let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
        .collect();
    assert_eq!(
        code, "pubuseopenapp_test_worker::on_main;",
        "the root fixture import must delegate directly, without its own queue or worker"
    );
}

/// Non-comment lines of a Cargo manifest (drops `#`-prefixed lines so a
/// tombstone that NAMES the removed crate does not read as a live edge).
fn manifest_code_lines(manifest: &str) -> impl Iterator<Item = &str> {
    manifest
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// A5-24 — the umbrella does not depend on the empty `openapp-macros`
/// placeholder crate.
#[test]
fn umbrella_does_not_link_placeholder_macros_crate() {
    let root = workspace_root();
    let manifest =
        fs::read_to_string(root.join("crates/openapp/Cargo.toml")).expect("read umbrella manifest");
    let live_edge = manifest_code_lines(&manifest).any(|l| {
        // A dependency edge is `openapp-macros = ...` or `openapp-macros.<key> = ...`.
        l.starts_with("openapp-macros ")
            || l.starts_with("openapp-macros=")
            || l.starts_with("openapp-macros.")
            || l == "openapp-macros"
    });
    assert!(
        !live_edge,
        "crates/openapp/Cargo.toml still lists `openapp-macros` as a dependency — \
         the empty v0.2+ placeholder must not compile into every umbrella consumer \
         (A5-24). Remove the edge until the first macro card."
    );
}

/// A6-18 — `.cargo/config.toml` carries no dangling reference to the frozen
/// `compaction_temp.md` snapshot (it cited a non-existent §10).
#[test]
fn cargo_config_has_no_dangling_compaction_temp_reference() {
    let root = workspace_root();
    let config = fs::read_to_string(root.join(".cargo/config.toml")).expect("read cargo config");
    assert!(
        !config.contains("compaction_temp.md"),
        ".cargo/config.toml still cites `compaction_temp.md` (the frozen 2026-06-01 \
         snapshot, whose §10 never existed) — remove the dangling reference (A6-18)."
    );
}

/// A5-21 — the umbrella tokio comment no longer claims tokio is "ALREADY
/// linked unconditionally"; tokio rides ONLY the default `async-tokio`
/// feature (`openapp-async/tokio`), so `--no-default-features` drops it.
#[test]
fn umbrella_tokio_comment_does_not_claim_unconditional_link() {
    let root = workspace_root();
    let manifest =
        fs::read_to_string(root.join("crates/openapp/Cargo.toml")).expect("read umbrella manifest");
    assert!(
        !manifest.contains("ALREADY linked unconditionally"),
        "crates/openapp/Cargo.toml still claims tokio is \"ALREADY linked \
         unconditionally\" via a phantom `openapp-async` `features = [\"tokio\"]` pin \
         — the workspace pin is `default-features = false` and tokio rides ONLY the \
         default `async-tokio` feature (A5-21)."
    );
}
