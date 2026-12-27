//! phase7.7 GR1 / p7-7-02 — 2D version-counter damage discipline witness.
//!
//! # p7-7-02 in-file upgrade (sanctioned RED-by-stub → GREEN-by-impl, D11)
//! GR1's greenfield foundation (p7-7-01) now compiles, so the binding gate for
//! p7-7-02 is the BEHAVIORAL arm [`set_cell_bumps_model_cell_row_col_and_leaves_untouched_cell_at_zero`]
//! at the bottom of this file: it constructs a real `SparseGridModel`, records
//! the five baselines, calls `set_cell(CellAddr { row: 2, col: 3 }, ..)`, and
//! asserts the four strict `u64` bumps AND the `(0,0)` non-bump on real reads.
//! The AP#15 **source-presence** diagnostics below are its pre-compile
//! scaffold — kept intact (they still pin the structural surface the behavioral
//! arm rides), never weakened. AP#18 revert-replay: reverting the three stamp
//! lines in `set_cell`/`bump_and_stamp` re-REDs the behavioral arm's
//! strict-increase asserts.
//!
//! EXPECTED TO FAIL until phase7.7 GR1 lands the sparse 2D cell model in
//! `openapp-model`. These are AP#15 **source-presence** diagnostics: GR1 is a
//! genuine GREENFIELD tier — no `GridModel` / `SparseGridModel` / `GridChange` /
//! `CellAddr` symbol exists anywhere in `crates/` yet (only the ENTRIES.md
//! prose). Because the symbols do not exist, a BEHAVIORAL witness that called
//! `SparseGridModel::set_cell(..)` could not COMPILE, and a red that fails to
//! compile is the forbidden red form (it is not a runnable, falsifiable gate).
//! So — exactly as the house precedent
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`
//! states — for an ABSENT symbol the canonical AP#15 idiom is source-presence:
//! this file references NO crate symbols (only `std::fs` + `env!`), so it
//! COMPILES today, reads the crate source, and asserts the exact GR1 surface
//! that produces the version-damage observable is present. Each `assert!` FAILS
//! today (the surface is absent) and turns GREEN the instant the GR1 wiring
//! lands.
//!
//! # Gap (file:line)
//! - `crates/openapp-model/src/grid.rs` — DOES NOT EXIST (to be created by GR1).
//!   The `GridModel` trait, the framework-default `SparseGridModel`, `CellAddr`,
//!   the `set_cell` mutator, and the FOUR version accessors
//!   (`model_version` / `cell_version` / `row_version` / `col_version`) all
//!   live here once GR1 lands.
//! - `crates/openapp-model/src/lib.rs:77` — the `TableModel` re-export
//!   (`pub use table::{… TableModel};`) is the 1D ROW-oriented sibling; GR1's
//!   2D `GridModel` surface must be re-exported in parallel here. Absent today.
//! - Spec source: `docs/build/phase7.7/ENTRIES.md:63` (GR1 heading) / `:69-74`
//!   ("per-cell AND per-row/col version counters (the RichDocModel damage
//!   discipline, 2D)").
//!
//! # Why RED (the version-damage-2D contract these pins rest on)
//! GR1's binding observable (the behavioral witness the GR1 EXECUTION card
//! authors once these symbols exist): record `model_version()` /
//! `cell_version(2,3)` / `row_version(2)` / `col_version(3)` and an untouched
//! `cell_version(0,0)`; call `set_cell(2,3,..)`; then model / cell(2,3) / row(2)
//! / col(3) versions ALL strictly increased AND `cell_version(0,0)` is
//! UNCHANGED — real monotone `u64` version bits, both the bump and the non-bump.
//! That behavior is only possible on top of the surface pinned here: a single
//! monotone model `u64` counter, a sparse per-row `HashMap<u32,u64>`, a sparse
//! per-col `HashMap<u32,u64>`, and the four accessors that read them. That
//! surface does not exist yet, so every assertion below fails. Source-presence
//! pins the STRUCTURE that makes the version-damage discipline possible (three
//! distinct version tiers, four distinct accessors); the GR1 execution card's
//! behavioral follow-on then pins the bump/non-bump BITS.
//!
//! # AP#18 revert-replay
//! Once GR1 greens these, reverting the GR1 wiring (deleting `src/grid.rs` and
//! its lib.rs re-exports) MUST re-RED every test here — they read live crate
//! source, so removing the surface removes the substrings they assert.
//!
//! # DO-NOT-delete / DO-NOT-`#[ignore]`
//! This is an intentional, branch-housed RED acceptance gate (phase branch
//! `phase7.7-grid-plan`, NEVER main). Do NOT add `#[ignore]`, delete it,
//! comment it out, or weaken/invert any assertion. It flips GREEN ONLY by
//! landing the real GR1 production wiring — never by editing this file. Read
//! this banner before assuming a RED here is broken.
//!
//! # Registry
//! `docs/build/phase7.7/INDEX.md` (GR1 row of the RED-test registry).

// ---------------------------------------------------------------------------
// Source-scan helpers — reference NO crate symbols (only std::fs + env!), so
// this file ALWAYS compiles; the ASSERTIONS are what fail today.
// ---------------------------------------------------------------------------

/// Read a file relative to this crate's manifest dir
/// (`crates/openapp-model`), returning `""` if the file does NOT exist.
///
/// Returning empty-on-absent (rather than panicking, the way the precedent's
/// `read_crate_source` does) is deliberate: `src/grid.rs` does not exist yet,
/// so a panicking read would make the RED a file-not-found *setup* failure
/// rather than a genuine downstream ASSERTION. With empty-on-absent, a missing
/// file yields `""` and the `assert!(…contains…)` below is what fires — a
/// right-reason RED at the real assertion.
fn read_crate_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).unwrap_or_default()
}

/// Drop every line whose trimmed text starts with `//` (line comments AND `///`
/// doc comments), THEN collapse all ASCII whitespace runs to a single space.
///
/// Comment-stripping is the house robustness fix (the conformance verifier's
/// "comment-match" critique): a naive `contains("fn model_version")` would
/// false-GREEN on a future `src/grid.rs` doc-comment that merely QUOTES the
/// signature in prose. Scanning comment-free, whitespace-normalized code makes
/// each pin match only a real declaration, and makes it robust to how the
/// signature is line-wrapped or spaced.
fn code_normalized(src: &str) -> String {
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Count non-overlapping occurrences of `needle` in `haystack`.
fn count_occurrences(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut n = 0usize;
    let mut rest = haystack;
    while let Some(i) = rest.find(needle) {
        n += 1;
        rest = &rest[i + needle.len()..];
    }
    n
}

// ---------------------------------------------------------------------------
// Precondition: the greenfield module + trait exist.
// ---------------------------------------------------------------------------

/// The grid tier lives in `src/grid.rs` and has ONE model type,
/// `SparseGridModel`: no method-less `GridModel` trait beside it (a trait with
/// nothing to implement let no third-party model back a grid surface).
#[test]
fn grid_module_has_one_model_type() {
    let code = code_normalized(&read_crate_source_or_empty("src/grid.rs"));
    assert!(
        code.contains("struct SparseGridModel"),
        "phase7.7 GR1: `openapp-model` must declare `SparseGridModel` in src/grid.rs."
    );
    assert!(
        !code.contains("trait GridModel"),
        "the grid tier has one model type; a method-less `trait GridModel` is back."
    );
}

/// GR1's framework-default impl is the sparse, `HashMap`-backed
/// `SparseGridModel` (the `VecModel` sibling, sparse). RED today: absent.
#[test]
fn sparse_grid_model_is_the_framework_default_impl() {
    let code = code_normalized(&read_crate_source_or_empty("src/grid.rs"));
    assert!(
        code.contains("struct SparseGridModel"),
        "phase7.7 GR1: `openapp-model` must provide the framework-default \
         `SparseGridModel` (the sparse, HashMap-backed VecModel sibling; \
         ENTRIES.md:69-72), but no `struct SparseGridModel` is present in \
         src/grid.rs."
    );
    // Sparse (row,col) addressing via a dedicated `CellAddr` newtype: only
    // OCCUPIED addresses are stored (a million-cell address space must not
    // allocate proportionally — ENTRIES.md:72-74).
    assert!(
        code.contains("struct CellAddr"),
        "phase7.7 GR1: cell storage must be addressed by a `CellAddr` \
         (row, col) newtype so occupied cells are stored sparsely; no \
         `struct CellAddr` is present in src/grid.rs."
    );
}

// ---------------------------------------------------------------------------
// THE version-damage-2D contract surface (the load-bearing pins).
// ---------------------------------------------------------------------------

/// The FOUR version accessors — the exact observable the GR1 behavioral witness
/// reads: `model_version()` / `cell_version(row,col)` / `row_version(row)` /
/// `col_version(col)`, each returning a real monotone `u64`. Full signatures
/// are pinned (band-aid-immunity at the surface): four DISTINCT accessors, so a
/// stub cannot collapse the per-cell / per-row / per-col damage tiers into one.
/// RED today: none exist.
#[test]
fn the_four_version_accessors_are_declared_with_u64_bits() {
    let code = code_normalized(&read_crate_source_or_empty("src/grid.rs"));
    assert!(
        code.contains("fn model_version(&self) -> u64"),
        "phase7.7 GR1: `SparseGridModel` must expose `fn model_version(&self) \
         -> u64` — the single monotone model counter (RichDocModel one-counter \
         discipline; ENTRIES.md:69-72). Absent in src/grid.rs."
    );
    assert!(
        code.contains("fn cell_version(&self, row: u32, col: u32) -> u64"),
        "phase7.7 GR1: `SparseGridModel` must expose `fn cell_version(&self, \
         row: u32, col: u32) -> u64` — the PER-CELL damage counter the \
         version-damage witness reads at (2,3) and (0,0). Absent in src/grid.rs."
    );
    assert!(
        code.contains("fn row_version(&self, row: u32) -> u64"),
        "phase7.7 GR1: `SparseGridModel` must expose `fn row_version(&self, \
         row: u32) -> u64` — the PER-ROW damage counter the witness reads at \
         row 2. Absent in src/grid.rs."
    );
    assert!(
        code.contains("fn col_version(&self, col: u32) -> u64"),
        "phase7.7 GR1: `SparseGridModel` must expose `fn col_version(&self, \
         col: u32) -> u64` — the PER-COL damage counter the witness reads at \
         col 3. Absent in src/grid.rs."
    );
}

/// The 2D damage backing store: a single monotone model `u64` PLUS a sparse
/// per-row `HashMap<u32,u64>` AND a sparse per-col `HashMap<u32,u64>`. Pinning
/// `HashMap<u32,u64>` at count >= 2 proves BOTH the per-row and per-col sparse
/// version maps exist (not one map doing double duty) — the structural
/// prerequisite for stamping row(2) and col(3) independently while leaving
/// untouched lines at their sparse-map DEFAULT (the non-bump observable). RED
/// today: absent.
#[test]
fn sparse_per_row_and_per_col_u64_version_maps_back_the_2d_damage() {
    let code = code_normalized(&read_crate_source_or_empty("src/grid.rs"));
    // Idiomatic (rustfmt) form: the `code_normalized` helper only COLLAPSES
    // whitespace runs — it never inserts spaces around `<`/`,`/`>` — so the
    // needle must match how rustfmt writes the type (`HashMap<u32, u64>`), not a
    // hand-spaced `HashMap < u32 , u64 >` form that no formatter produces. The
    // `>= 2` count (both the per-row AND per-col sparse maps) is unchanged.
    let sparse_u64_maps = count_occurrences(&code, "HashMap<u32, u64>");
    assert!(
        sparse_u64_maps >= 2,
        "phase7.7 GR1: the 2D damage discipline needs a SPARSE per-row \
         `HashMap<u32,u64>` AND a SPARSE per-col `HashMap<u32,u64>` version map \
         (untouched lines keep their sparse-map DEFAULT — the non-bump \
         observable; ENTRIES.md:69-72). Found {sparse_u64_maps} `HashMap<u32,u64>` \
         map(s) in src/grid.rs; expected at least 2 (row + col)."
    );
}

/// The producer: `set_cell` is the synchronous mutator that (per GR1's wiring)
/// inserts the OCCUPIED address, bumps the model `u64`, stamps cell/row/col to
/// it, and notifies. Its exact param SHAPE (addr-newtype vs positional
/// row/col) is a GR1 DESIGN decision the investigation settles, so this pins
/// only the mutator's existence — the four accessors above pin the OBSERVABLE
/// its effect must produce. RED today: no `fn set_cell`.
#[test]
fn set_cell_mutator_is_declared() {
    let code = code_normalized(&read_crate_source_or_empty("src/grid.rs"));
    assert!(
        code.contains("fn set_cell"),
        "phase7.7 GR1: `SparseGridModel` must declare the `set_cell` mutator \
         (mirrors VecModel's synchronous-emit mutators; ENTRIES.md:69-74) — it \
         bumps the model version and stamps cell/row/col. No `fn set_cell` is \
         present in src/grid.rs."
    );
}

// ---------------------------------------------------------------------------
// Public surface: the GR1 re-exports parallel the TableModel re-export.
// ---------------------------------------------------------------------------

/// GR1's public surface is re-exported from `lib.rs` in parallel with the
/// `TableModel` sibling (lib.rs:77). RED today: `lib.rs` exists but has no grid
/// re-exports.
#[test]
fn lib_reexports_the_grid_surface_in_parallel_with_tablemodel() {
    let code = code_normalized(&read_crate_source_or_empty("src/lib.rs"));
    // Precondition: the 1D sibling re-export this parallels is present, so a RED
    // here is a genuine "grid surface absent", not a mis-pathed read.
    assert!(
        code.contains("TableModel"),
        "precondition: src/lib.rs should re-export the 1D `TableModel` sibling \
         (lib.rs:77) that GR1's grid re-exports parallel."
    );
    assert!(
        code.contains("SparseGridModel"),
        "phase7.7 GR1: src/lib.rs must re-export the framework-default \
         `SparseGridModel`, but no `SparseGridModel` re-export is present."
    );
    assert!(
        code.contains("CellAddr"),
        "phase7.7 GR1: src/lib.rs must re-export `CellAddr` (the (row,col) \
         addressing newtype), but no `CellAddr` re-export is present."
    );
}

// ---------------------------------------------------------------------------
// THE BINDING BEHAVIORAL GATE (p7-7-02 in-file upgrade, D11).
// The four accessors return real monotone u64 bits: a mutation to (2,3) bumps
// model / cell(2,3) / row(2) / col(3) all by the SAME new version, while the
// untouched cell (0,0) stays at its sparse default 0 (the non-bump). This is
// the arm that gives AP#18 revert-replay its teeth — reverting the stamp lines
// makes the strict-increase asserts fire.
// ---------------------------------------------------------------------------

use openapp_model::{CellAddr, SparseGridModel};

#[test]
fn set_cell_bumps_model_cell_row_col_and_leaves_untouched_cell_at_zero() {
    // Explicit `<()>` content: p7-7-02's damage discipline is content-agnostic,
    // so this witness uses the trivial `()` cell. p7-7-05 changed
    // `SparseGridModel`'s default `C` to `CellContent`, so the content type is
    // named here rather than left to the (now non-`()`) default — the assertion
    // surface below is unchanged.
    let model: SparseGridModel<()> = SparseGridModel::new();

    // Five baselines on the empty model. Everything reads its sparse default 0.
    let model_before = model.model_version();
    let cell_before = model.cell_version(2, 3);
    let row_before = model.row_version(2);
    let col_before = model.col_version(3);
    let untouched_before = model.cell_version(0, 0);
    assert_eq!(
        (
            model_before,
            cell_before,
            row_before,
            col_before,
            untouched_before
        ),
        (0, 0, 0, 0, 0),
        "phase7.7 p7-7-02: an empty SparseGridModel must read every version tier \
         at its sparse default 0 (model + cell(2,3) + row(2) + col(3) + (0,0))"
    );

    // ONE mutation to (2, 3).
    model.set_cell(CellAddr { row: 2, col: 3 }, ());

    let v = model.model_version();

    // The four bumped tiers ALL strictly increased — and to the SAME single
    // new model version (the one-counter discipline).
    assert!(
        v > model_before,
        "phase7.7 p7-7-02: model_version must strictly increase after set_cell \
         (was {model_before}, now {v})"
    );
    assert!(
        model.cell_version(2, 3) > cell_before,
        "phase7.7 p7-7-02: cell_version(2,3) must strictly increase after \
         set_cell(2,3) (was {cell_before}, now {})",
        model.cell_version(2, 3)
    );
    assert!(
        model.row_version(2) > row_before,
        "phase7.7 p7-7-02: row_version(2) must strictly increase after \
         set_cell(2,3) (was {row_before}, now {})",
        model.row_version(2)
    );
    assert!(
        model.col_version(3) > col_before,
        "phase7.7 p7-7-02: col_version(3) must strictly increase after \
         set_cell(2,3) (was {col_before}, now {})",
        model.col_version(3)
    );
    assert_eq!(
        (
            model.cell_version(2, 3),
            model.row_version(2),
            model.col_version(3)
        ),
        (v, v, v),
        "phase7.7 p7-7-02: the touched cell/row/col must all carry the SAME \
         single new model version v={v} (one-counter discipline)"
    );

    // The untouched cell (0,0) is UNCHANGED — the sparse-default non-bump. A
    // dense-stamp band-aid (materializing/stamping every line) would move this.
    assert_eq!(
        model.cell_version(0, 0),
        untouched_before,
        "phase7.7 p7-7-02: the untouched cell (0,0) must stay at its sparse \
         default (was {untouched_before}) — a mutation to (2,3) must NOT bump \
         it (the non-bump invariant; a dense stamp cannot pass)"
    );
    // ... nor its row/col lines.
    assert_eq!(
        (model.row_version(0), model.col_version(0)),
        (0, 0),
        "phase7.7 p7-7-02: untouched row 0 / col 0 must stay at sparse default 0"
    );
}
