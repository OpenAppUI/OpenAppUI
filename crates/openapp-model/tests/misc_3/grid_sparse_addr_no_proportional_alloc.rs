//! ══════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — phase7.7 GR1 witness (openapp-model, GridModel tier).
//!
//! EXPECTED TO FAIL until phase7.7 GR1 (GridModel: the sparse 2D cell model
//! tier) lands. This witness is committed to the phase branch UN-`#[ignore]`'d
//! and STAYS RED until the production wiring greens it. That is the mechanism,
//! not a problem to clean up.
//!
//! ── Gap (file:line) ───────────────────────────────────────────────────────
//!   crates/openapp-model/src/grid.rs — ABSENT. No GridModel / SparseGridModel
//!   / CellAddr / GridChange / CellContent / ContentId symbol exists anywhere
//!   in crates/ (verified by grep 2026-07-23; only the ENTRIES.md prose names
//!   them). The declared 2D sibling of the row-oriented `TableModel`
//!   (crates/openapp-model/src/table.rs:189) — NOT a retrofit of it. The tier
//!   re-export site parallels crates/openapp-model/src/lib.rs:77
//!   (`pub use table::{… TableModel}`).
//!
//! ── The observable this pins (band-aid-immune, AP#15) ─────────────────────
//!   The spec observable is BEHAVIORAL: on an empty `SparseGridModel`,
//!   `set_cell(CellAddr { row: 999_999, col: 999_999 }, …)` then
//!   `occupied_cell_count() == 1` — real STORED-CELL CARDINALITY, never the
//!   capacity/len of the address range. It proves storage is SPARSE, not
//!   proportional to the address space (a dense Vec indexed by the address
//!   would OOM allocating ~10^12 slots, so it cannot band-aid its way green).
//!
//!   GR1 is a GENUINE GREENFIELD tier: the symbols do not exist, so a
//!   behavioral test that CALLS `SparseGridModel::set_cell` cannot compile —
//!   it would fail as an E0432 unresolved-import COMPILE error, not at a
//!   downstream assertion. The house AP#15 idiom for an ABSENT symbol is
//!   therefore SOURCE-PRESENCE (user correction 2026-06-14, "reference staff
//!   guide AP#15"; precedent
//!   crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs):
//!   this file references NO crate symbols (it uses only `std::fs` +
//!   `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS COMPILES and FAILS at a
//!   genuine `assert!` on the crate source — not at a compile/setup error.
//!
//!   The behavioral observable is pinned at the source level by its EXACT
//!   mechanism: the storage field must be a `HashMap<CellAddr, GridCell…>`
//!   (only OCCUPIED addresses are inserted → cardinality is `map.len()`, not
//!   proportional to the address space), plus the `occupied_cell_count(&self)
//!   -> usize` cardinality query and the `set_cell(&self, …)` mutator that
//!   feeds it. A dense/proportional impl (a `Vec` indexed by `row * W + col`)
//!   does NOT contain `HashMap<CellAddr` and fails the sparse-storage pin.
//!
//!   GREEN-LANDING COMPANION (execution, GR1): when the tier lands, GR1 also
//!   lands the BEHAVIORAL twin of this pin — an `empty model → set_cell at
//!   (999_999, 999_999) → occupied_cell_count() == 1` test that drives the
//!   real production path. This source-presence witness is the greenfield
//!   acceptance gate that holds until the symbols exist to drive.
//!
//! ── Why RED today ─────────────────────────────────────────────────────────
//!   crates/openapp-model/src/grid.rs does not exist; the grid-module reader
//!   below returns an empty string, so every source-presence `assert!` fails
//!   at its own assertion (a real downstream assertion, NOT a file-not-found
//!   panic — the reader tolerates absence so the GAP surfaces as the content
//!   assertion, per the spec's "not a setup error" requirement).
//!
//! ── AP#18 revert-replay ───────────────────────────────────────────────────
//!   Once GR1 greens this, reverting the src/grid.rs wiring (deleting the
//!   sparse-storage module / the `occupied_cell_count` query / the lib.rs
//!   re-exports) must re-RED every assertion here. If a revert leaves it
//!   green, the pin is band-aidable and must be tightened.
//!
//! ── DO NOT ────────────────────────────────────────────────────────────────
//!   DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken or invert
//!   its assertions. DO NOT treat its RED status as a CI failure to be "fixed"
//!   by editing the test. It flips GREEN only by LANDING the GR1 production
//!   wiring. (WORKFLOW_PLANNING_GUIDE.md — "RED tests are the point".)
//!
//! ── Registry ──────────────────────────────────────────────────────────────
//!   docs/build/phase7.7/INDEX.md (RED-test registry; entry GR1).
//! ══════════════════════════════════════════════════════════════════════════

use std::path::PathBuf;

/// The absolute path to this crate's manifest dir (`crates/openapp-model`).
fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Read the ENTIRE grid module source, whether the execution lands it as a
/// single `src/grid.rs` file OR as a `src/grid/` submodule (both are sanctioned
/// by the GR1 brief: "New module crates/openapp-model/src/grid.rs (or grid/
/// submodule)"). Concatenates every `.rs` under `src/grid/` plus `src/grid.rs`
/// if present.
///
/// Returns `String::new()` when NOTHING grid-shaped exists yet (the greenfield
/// state) — deliberately TOLERANT of absence so the gap surfaces as a failed
/// content `assert!` below (a genuine downstream assertion), not as a
/// file-not-found panic (which the spec forbids as a "setup error").
fn read_grid_module() -> String {
    let base = manifest_dir();
    let mut acc = String::new();

    // Single-file layout: src/grid.rs
    let single = base.join("src/grid.rs");
    if let Ok(s) = std::fs::read_to_string(&single) {
        acc.push_str(&s);
        acc.push('\n');
    }

    // Submodule layout: every *.rs under src/grid/ (mod.rs, storage.rs, …).
    let dir = base.join("src/grid");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "rs").unwrap_or(false))
            .collect();
        paths.sort(); // deterministic concatenation
        for p in paths {
            if let Ok(s) = std::fs::read_to_string(&p) {
                acc.push_str(&s);
                acc.push('\n');
            }
        }
    }

    acc
}

/// Read `crates/openapp-model/src/lib.rs` (the crate root, where the tier
/// re-exports live — parallel to `pub use table::{… TableModel}` at line 77).
/// Tolerant of absence for the same reason as [`read_grid_module`].
fn read_lib_rs() -> String {
    std::fs::read_to_string(manifest_dir().join("src/lib.rs")).unwrap_or_default()
}

/// Strip Rust LINE comments (`//` … end-of-line, incl. `///` doc comments) so a
/// signature quoted in PROSE cannot false-green a source-presence scan (the
/// conformance verifier's "comment-match" critique). Then collapse all ASCII
/// whitespace runs to single spaces so matching is robust to line-wrapping /
/// rustfmt formatting.
fn code_only_ws(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// ══════════════════════════════════════════════════════════════════════════
// PRECONDITION — the GR1 tier exists at all.
// ══════════════════════════════════════════════════════════════════════════

/// The grid module must exist and be non-trivial. RED today: no grid.rs /
/// grid/ submodule exists, so `read_grid_module()` returns empty.
#[test]
fn gr1_grid_module_exists() {
    let src = read_grid_module();
    assert!(
        !code_only_ws(&src).is_empty(),
        "phase7.7 GR1: the GridModel tier is ABSENT — expected \
         crates/openapp-model/src/grid.rs (or a src/grid/ submodule) defining the \
         sparse 2D cell model. Nothing grid-shaped exists yet (greenfield)."
    );
}

// ══════════════════════════════════════════════════════════════════════════
// THE ADDRESS TYPE — `CellAddr { row: u32, col: u32 }`.
// ══════════════════════════════════════════════════════════════════════════

/// `CellAddr` is the (row, col) 2D address, both `u32`. The set_cell observable
/// addresses cell (999_999, 999_999) with it.
#[test]
fn gr1_cell_addr_row_col_u32() {
    let src = read_grid_module();
    let code = code_only_ws(&src);
    assert!(
        code.contains("struct CellAddr"),
        "phase7.7 GR1: expected `struct CellAddr` (the 2D cell address) in the grid module"
    );
    assert!(
        code.contains("row: u32"),
        "phase7.7 GR1: `CellAddr` must carry `row: u32` (the address is (row, col) over a \
         u32 address space — set_cell targets row 999_999)"
    );
    assert!(
        code.contains("col: u32"),
        "phase7.7 GR1: `CellAddr` must carry `col: u32` (the address is (row, col) over a \
         u32 address space — set_cell targets col 999_999)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// THE SPARSE-STORAGE MECHANISM — the band-aid-immune "no proportional alloc"
// pin. Storage keyed by CellAddr in a HashMap ⇒ only OCCUPIED addresses are
// stored ⇒ cardinality is `map.len()`, NOT proportional to the address space.
// A dense `Vec` indexed by `row * W + col` does NOT contain `HashMap<CellAddr`
// and fails here.
// ══════════════════════════════════════════════════════════════════════════

/// `SparseGridModel`'s cell storage is a `HashMap<CellAddr, GridCell…>`. This
/// is the SOURCE-LEVEL proof of the sparse observable: an extreme address such
/// as (999_999, 999_999) inserts exactly ONE map entry, never a proportional
/// allocation.
#[test]
fn gr1_sparse_grid_model_stores_cells_in_hashmap_keyed_by_cell_addr() {
    let src = read_grid_module();
    let code = code_only_ws(&src);
    assert!(
        code.contains("struct SparseGridModel"),
        "phase7.7 GR1: expected the framework-default `struct SparseGridModel` (the sparse \
         VecModel sibling) in the grid module"
    );
    // The load-bearing sparse-storage pin. `HashMap<CellAddr, GridCell` proves
    // the store is keyed by OCCUPIED address (map.len() cardinality), not a
    // dense buffer sized to the address range.
    assert!(
        code.contains("HashMap<CellAddr,"),
        "phase7.7 GR1 (SPARSE-STORAGE observable): `SparseGridModel` must store cells in a \
         `HashMap<CellAddr, GridCell…>` so only OCCUPIED addresses are stored and \
         occupied_cell_count() is the map's cardinality — NOT a dense allocation proportional \
         to the (row, col) address space. No `HashMap<CellAddr,` storage found."
    );
}

// ══════════════════════════════════════════════════════════════════════════
// THE CARDINALITY QUERY — `occupied_cell_count(&self) -> usize`.
// The observable's read side: real stored-cell cardinality (map.len()).
// ══════════════════════════════════════════════════════════════════════════

/// `occupied_cell_count(&self) -> usize` is the cardinality query the observable
/// asserts `== 1` on. Pinned with its FULL normalized signature (per the AP#15
/// robustness fix) so a divergent shape does not false-green.
#[test]
fn gr1_occupied_cell_count_query_signature() {
    let src = read_grid_module();
    let code = code_only_ws(&src);
    assert!(
        code.contains("fn occupied_cell_count(&self) -> usize"),
        "phase7.7 GR1 (CARDINALITY observable): `SparseGridModel` must expose \
         `fn occupied_cell_count(&self) -> usize` returning the count of STORED cells \
         (map.len()) — the read side of the sparse observable (empty model, set one extreme \
         address ⇒ count == 1). No such query signature found."
    );
}

// ══════════════════════════════════════════════════════════════════════════
// THE MUTATOR — `set_cell(&self, …)`.
// The observable's write side: inserts only the OCCUPIED address.
// ══════════════════════════════════════════════════════════════════════════

/// `set_cell(&self, …)` is the synchronous-emit mutator (VecModel-style, shared
/// `&self` interior mutability) that inserts one occupied address into the map.
#[test]
fn gr1_set_cell_mutator_present() {
    let src = read_grid_module();
    let code = code_only_ws(&src);
    assert!(
        code.contains("fn set_cell(&self,"),
        "phase7.7 GR1: `SparseGridModel` must expose a `fn set_cell(&self, …)` mutator \
         (shared-&self interior mutability, VecModel-style synchronous emit) that inserts one \
         OCCUPIED address into the HashMap store — the write side of the sparse observable. \
         No `fn set_cell(&self,` found."
    );
}

// ══════════════════════════════════════════════════════════════════════════
// THE TIER MODEL + RE-EXPORTS — SparseGridModel + lib.rs public surface.
// ══════════════════════════════════════════════════════════════════════════

/// `SparseGridModel` is the grid tier's one model: no method-less `GridModel`
/// trait sits beside it (it gave an implementer nothing to provide).
#[test]
fn gr1_sparse_grid_model_is_the_one_grid_model() {
    let src = read_grid_module();
    let code = code_only_ws(&src);
    assert!(
        code.contains("struct SparseGridModel"),
        "phase7.7 GR1: expected `struct SparseGridModel` in the grid module"
    );
    assert!(
        !code.contains("trait GridModel"),
        "the grid tier has one model type; a method-less `trait GridModel` is back"
    );
}

/// The tier's public surface is re-exported from the crate root, parallel to
/// `pub use table::{… TableModel}` at src/lib.rs:77 — so consumers reach
/// `openapp_model::{SparseGridModel, CellAddr}` (the symbols a
/// behavioral GR1 test would import).
#[test]
fn gr1_lib_reexports_grid_surface() {
    let lib = read_lib_rs();
    let code = code_only_ws(&lib);
    assert!(
        code.contains("mod grid"),
        "phase7.7 GR1: src/lib.rs must declare `mod grid;` (parallel to `mod table;`)"
    );
    for sym in ["SparseGridModel", "CellAddr"] {
        assert!(
            code.contains(sym),
            "phase7.7 GR1: src/lib.rs must re-export `{sym}` from the grid module \
             (parallel to the `pub use table::{{… TableModel}}` re-export at src/lib.rs:77), \
             so `openapp_model::{sym}` resolves for downstream consumers"
        );
    }
}
