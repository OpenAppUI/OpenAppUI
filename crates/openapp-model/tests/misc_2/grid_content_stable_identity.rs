//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 GR1
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR1 — GridModel: the sparse 2D cell model tier. This witness pins the
//! **stable cell-content identity** observable (`docs/build/phase7.7/ENTRIES.md`
//! §GR1, pillar 1): a Paragraph/Widget cell carries a `ContentId(u64)` minted
//! **once** and stored **inline** in `CellContent`, so it is DISTINCT from a
//! second cell's id and STABLE across an unrelated cell's mutation — the
//! `maptree_nodeid_stable_across_unrelated_mutation.rs` stability pattern applied
//! to cell content identity.
//!
//! GAP (file:line): `crates/openapp-model/src/grid.rs` — DOES NOT EXIST. GR1 is a
//! genuine GREENFIELD tier: no `GridModel` / `SparseGridModel` / `CellContent` /
//! `ContentId` / `CellAddr` / `GridChange` / `next_content_id` symbol exists
//! anywhere under `crates/` (verified `grep -rn` at authoring time — only the
//! `ENTRIES.md` prose). The existing `openapp-model::TableModel`
//! (`crates/openapp-model/src/table.rs:189`) is the ROW-oriented
//! `QAbstractTableModel` analogue — NOT a sparse `(row,col)`-addressed 2D cell
//! model with per-cell content identity. GR1's `GridModel` is its declared 2D
//! sibling, not a retrofit.
//!
//! WHY RED (and why SOURCE-PRESENCE, not behavioral): the AP#15 house idiom for a
//! DOCUMENTED-but-ABSENT symbol is a source-presence diagnostic — you cannot call
//! a nonexistent symbol in compiling code, so a behavioral witness against these
//! greenfield types would be a COMPILE error (a non-right-reason RED), not a
//! runtime assertion failure. This file therefore references NO crate symbols
//! (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today and each
//! test FAILS at a genuine runtime `assert!` because the production source is
//! absent. Each assertion pins the EXACT mechanism the behavioral observable
//! depends on (the precedent for this repo's greenfield-tier RED form is
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`):
//!   • `ContentId(u64)` — the stable identity token (not a position/path).
//!   • `next_content_id` monotone counter → DISTINCTNESS (two mints differ).
//!   • `CellContent::{Paragraph,Widget}(ContentId)` inline arm → STABILITY
//!     (the id is STORED on the cell, never recomputed from its address, so an
//!     unrelated cell's mutation cannot perturb it).
//!   • `SparseGridModel` storing `HashMap<CellAddr, ..>` keyed by address → a
//!     write at `(9,9)` touches a DIFFERENT key, leaving `(0,0)`'s stored id
//!     byte-for-byte untouched.
//! When GR1 lands `src/grid.rs` + the `lib.rs` re-exports, every assertion greens
//! and the execution phase replaces this source-presence gate with the behavioral
//! stable-identity test (real `set_cell` + captured `ContentId`).
//!
//! AP#18 revert-replay: reverting the GR1 wiring (deleting `src/grid.rs` and the
//! `lib.rs` `pub use grid::{…}` line) re-REDs every assertion in this file — the
//! source substrings vanish. The RED is caused by, and only by, the absent
//! production.
//!
//! DO-NOT-delete / DO-NOT-`#[ignore]` / DO-NOT-weaken: this witness is a
//! falsifiable, executable acceptance gate for GR1. It lands un-`#[ignore]`'d and
//! STAYS RED on branch `phase7.7-grid-plan` until the GR1 production wiring greens
//! it (the merge-to-`main` gate). Do not "fix" its RED status by editing the test;
//! green it only by landing `src/grid.rs`.
//!
//! Registry: `docs/build/phase7.7/INDEX.md` (the phase 7.7 RED-witness registry).
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence harness (references NO crate symbols → always COMPILES) ──

/// Read a file relative to this crate's manifest dir (`crates/openapp-model`).
/// Returns `None` when the file does not exist (a greenfield module the GR1 card
/// has not created yet) so a test can assert its ABSENCE as the RED.
fn read_crate_source_opt(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Read the grid module source, tolerating either the single-file (`src/grid.rs`)
/// or submodule (`src/grid/mod.rs`) layout the GR1 card may pick. Returns the
/// concatenation of whatever grid source exists (empty string if none) so the
/// signature scans see the full production regardless of file split.
fn read_grid_source() -> String {
    let mut out = String::new();
    for rel in [
        "src/grid.rs",
        "src/grid/mod.rs",
        "src/grid/model.rs",
        "src/grid/content.rs",
        "src/grid/addr.rs",
        "src/grid/change.rs",
    ] {
        if let Some(s) = read_crate_source_opt(rel) {
            out.push_str(&s);
            out.push('\n');
        }
    }
    out
}

/// Collapse ASCII whitespace runs to single spaces so signature matching is
/// robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strip `//`-line comments BEFORE scanning so a doc-comment that merely NAMES a
/// symbol cannot false-green a source-presence assertion (the conformance
/// "comment-match" hardening). Block comments are not used for signatures here.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Normalized, comment-stripped grid source — the scan surface every test uses.
fn grid_code() -> String {
    normalize_ws(&strip_line_comments(&read_grid_source()))
}

/// Assert that `haystack` contains AT LEAST ONE of `needles` (tolerates the
/// `pub`/`Cell<>`/spacing variants of an otherwise-pinned form). Panics with the
/// spec citation when none match — the genuine downstream RED.
fn assert_contains_any(haystack: &str, needles: &[&str], msg: &str) {
    assert!(
        needles.iter().any(|n| haystack.contains(n)),
        "{msg}\n  (looked for any of: {needles:?})",
    );
}

// ─────────────────────────────── the RED tests ──────────────────────────────

/// Precondition + RED anchor: the GR1 grid module must exist. Fails today
/// because `src/grid.rs` (and every submodule variant) is absent — the whole
/// greenfield tier has not been created.
#[test]
fn gr1_grid_module_exists() {
    let src = read_grid_source();
    assert!(
        !src.trim().is_empty(),
        "GR1 gap: crates/openapp-model/src/grid.rs does not exist — the sparse 2D \
         cell model tier is unbuilt. Greens when the GR1 card creates src/grid.rs \
         (or src/grid/mod.rs) with the GridModel tier."
    );
}

/// STABILITY-mechanism pin #1: `ContentId` is a `u64` newtype — the stable
/// identity token stored ON the cell (like `MapTreeModel`'s stable key), never a
/// derived position/path. A `u64` newtype is what makes an id comparable +
/// copyable + monotone-mintable.
#[test]
fn gr1_content_id_is_a_u64_newtype() {
    let code = grid_code();
    assert!(
        code.contains("struct ContentId"),
        "GR1 gap: `ContentId` newtype absent from src/grid.rs. The Paragraph/Widget \
         cell identity token must be a distinct `u64` newtype (ENTRIES.md §GR1 \
         pillar 1). Greens when GR1 defines `pub struct ContentId(u64)`."
    );
    assert_contains_any(
        &code,
        &["struct ContentId(u64)", "struct ContentId(pub u64)"],
        "GR1 gap: `ContentId` must be a `u64` newtype `struct ContentId(u64)` — a \
         copyable, monotone-mintable stable token. It must NOT wrap a position, \
         path, or address.",
    );
}

/// DISTINCTNESS-mechanism pin: the model carries a `next_content_id` monotone
/// `u64` counter that mints a FRESH id per Paragraph/Widget cell (the
/// `RichDocModel::mint_id` one-monotone-counter discipline). This is what makes
/// the cell at (0,0) and the cell at (5,5) receive DISTINCT ids. `&self` mutators
/// (the VecModel synchronous-emit shape) imply interior mutability, so the
/// counter is a `Cell<u64>`/`u64` — both forms are accepted.
#[test]
fn gr1_model_mints_content_id_via_monotone_counter() {
    let code = grid_code();
    assert!(
        code.contains("next_content_id"),
        "GR1 gap: `next_content_id` monotone mint counter absent. Two Paragraph \
         cells must receive DISTINCT ContentIds; that requires a per-model \
         monotone counter (the RichDocModel mint_id discipline), not a \
         position-derived id. Greens when SparseGridModel gains `next_content_id`."
    );
    assert_contains_any(
        &code,
        &[
            "next_content_id: u64",
            "next_content_id: Cell<u64>",
            "next_content_id: std::cell::Cell<u64>",
            "next_content_id : Cell < u64 >",
        ],
        "GR1 gap: `next_content_id` must be a `u64` monotone counter (or \
         `Cell<u64>` for the `set_cell(&self, …)` interior-mutability shape) that \
         increments once per minted Paragraph/Widget cell — guaranteeing \
         DISTINCT ids for distinct cells.",
    );
}

/// STABILITY-mechanism pin #2 (the load-bearing one): `CellContent` is an enum
/// whose Paragraph/Widget arms carry the `ContentId` INLINE. Storing the id ON
/// the cell (rather than recomputing it from the cell's address) is precisely
/// what makes `(0,0)`'s id UNCHANGED when an unrelated cell `(9,9)` is mutated.
/// The `Value(CellValue)` arm reuses the existing typed `CellValue`
/// (`src/cell_value.rs:48`), and `Empty` is the sparse-hole arm.
#[test]
fn gr1_cell_content_arms_carry_inline_content_id() {
    let code = grid_code();
    assert!(
        code.contains("enum CellContent"),
        "GR1 gap: `CellContent` enum absent. Cell content is the pillar-1 \
         abstraction: Empty | Value(CellValue) | Paragraph(ContentId) | \
         Widget(ContentId). Greens when GR1 defines `enum CellContent`."
    );
    assert!(
        code.contains("Paragraph(ContentId)"),
        "GR1 gap: `CellContent::Paragraph(ContentId)` arm absent/divergent. The \
         styled-paragraph fast path must carry a model-minted ContentId INLINE — \
         storing the id ON the cell is what keeps it STABLE across an unrelated \
         cell's mutation. A `Paragraph` arm that recomputed identity from the \
         address would fail the stability observable."
    );
    assert!(
        code.contains("Widget(ContentId)"),
        "GR1 gap: `CellContent::Widget(ContentId)` arm absent/divergent. The \
         any-widget escape hatch must also carry an inline model-minted \
         ContentId (the heavy widget instance lives in the CONSUMER tier keyed by \
         this id, so openapp-model gains no upward dep on openapp-widget)."
    );
    assert!(
        code.contains("Value(CellValue)"),
        "GR1 gap: `CellContent::Value(CellValue)` arm absent. The typed-value fast \
         path must reuse the existing `CellValue` (src/cell_value.rs:48) inline, \
         not a fork."
    );
    assert!(
        code.contains("Empty"),
        "GR1 gap: `CellContent::Empty` arm absent — the sparse-hole arm for an \
         un-set cell."
    );
}

/// SPARSE-STORAGE + ADDRESS-KEY pin: cells are addressed by a `CellAddr { row:
/// u32, col: u32 }` and stored in a `HashMap<CellAddr, …>`. Address-keyed sparse
/// storage is what isolates cells: writing `(9,9)` inserts/updates a DIFFERENT
/// key, so `(0,0)`'s stored `CellContent` (and its inline ContentId) is never
/// touched. `u32` row/col reaches the million-address-space-without-proportional-
/// allocation requirement.
#[test]
fn gr1_cells_are_addressed_by_row_col_and_stored_sparse() {
    let code = grid_code();
    assert!(
        code.contains("struct CellAddr"),
        "GR1 gap: `CellAddr` absent. Cells must be addressed by (row, col). \
         Greens when GR1 defines `struct CellAddr {{ row: u32, col: u32 }}`."
    );
    assert!(
        code.contains("row: u32") && code.contains("col: u32"),
        "GR1 gap: `CellAddr` must carry `row: u32, col: u32` — a `u32` address \
         space (million-row/col) that a HashMap stores sparsely without \
         proportional allocation."
    );
    assert_contains_any(
        &code,
        &[
            "HashMap<CellAddr",
            "HashMap < CellAddr",
            "HashMap<CellAddr,",
        ],
        "GR1 gap: SparseGridModel must store cells in a `HashMap<CellAddr, …>` \
         (only OCCUPIED addresses stored). Address-keyed sparse storage isolates \
         cells: a write at (9,9) touches a different key, leaving (0,0)'s stored \
         ContentId byte-for-byte untouched — the stable-identity observable.",
    );
}

/// SET mutator pin: the framework-default `SparseGridModel` exists and exposes a
/// `set_cell(&self, addr, content)` mutator (the VecModel synchronous-emit shape,
/// `&self` interior mutability). This is the production entry point the
/// behavioral observable drives ("set a Paragraph cell at (0,0) …").
#[test]
fn gr1_sparse_grid_model_exposes_set_cell() {
    let code = grid_code();
    assert!(
        code.contains("struct SparseGridModel"),
        "GR1 gap: `SparseGridModel` (the framework-default, VecModel sibling) \
         absent. Greens when GR1 defines `pub struct SparseGridModel<C = \
         CellContent>`."
    );
    assert!(
        code.contains("fn set_cell"),
        "GR1 gap: `SparseGridModel::set_cell` mutator absent. The stable-identity \
         observable drives `set_cell(addr, CellContent::Paragraph(..))`; without \
         it the behavior is un-reachable."
    );
    assert_contains_any(
        &code,
        &[
            "fn set_cell(&self, addr: CellAddr",
            "fn set_cell(&self, addr : CellAddr",
        ],
        "GR1 gap: `set_cell` must be `fn set_cell(&self, addr: CellAddr, …)` — the \
         `&self` synchronous-emit mutator shape (mirrors VecModel::push at \
         src/vec_model.rs:89) that stores content inline at the address key.",
    );
}

/// ONE grid model pin: `SparseGridModel` is the grid tier's model, generic
/// over its content (`C = CellContent`); a method-less `GridModel` trait beside
/// it gave an implementer nothing to provide, so no surface could ride it.
#[test]
fn gr1_sparse_grid_model_is_the_one_grid_model() {
    let code = grid_code();
    assert!(
        !code.contains("trait GridModel"),
        "the grid tier has one model type; a method-less `trait GridModel` is back."
    );
    assert_contains_any(
        &code,
        &[
            "struct SparseGridModel<C = CellContent>",
            "struct SparseGridModel<C=CellContent>",
        ],
        "`SparseGridModel` must stay content-generic with `CellContent` as the default.",
    );
}

/// PUBLIC-SURFACE pin: the GR1 tier is re-exported from `lib.rs` (parallel to the
/// `pub use table::{… TableModel}` line at lib.rs:77) so the `tests/` crate — and
/// real consumers — reach the tier. Fails today because `lib.rs` has no `grid`
/// module or its re-exports.
#[test]
fn gr1_tier_is_reexported_from_lib() {
    let lib = read_crate_source_opt("src/lib.rs").expect("src/lib.rs must exist");
    let lib = normalize_ws(&strip_line_comments(&lib));
    assert!(
        lib.contains("mod grid"),
        "GR1 gap: `mod grid;` absent from src/lib.rs — the grid module is not \
         wired into the crate. Greens when GR1 adds the module declaration."
    );
    assert!(
        lib.contains("pub use grid"),
        "GR1 gap: no `pub use grid::{{…}}` re-export in src/lib.rs (parallel to the \
         `pub use table::{{…, TableModel}}` line at lib.rs:77). The GR1 tier must be \
         public surface."
    );
    for sym in ["SparseGridModel", "CellContent", "ContentId", "CellAddr"] {
        assert!(
            lib.contains(sym),
            "GR1 gap: `{sym}` is not re-exported from src/lib.rs. The stable-\
             identity observable (and every GR1 consumer) needs `{sym}` on the \
             public surface. Greens when GR1's `pub use grid::{{…}}` names it."
        );
    }
}

// ────────────────────── behavioral upgrade (D11 / AP#18) ─────────────────────
//
// Now that the GR1 production wiring compiles (p7-7-01 skeleton + this card's
// `CellContent` / `ContentId` / `next_content_id` mint), the source-presence
// pins above are JOINED (not replaced — the DO-NOT-weaken banner holds) by the
// REAL behavioral stable-identity test. It drives the production path
// (`new_paragraph_cell` → `set_cell` → `cell`), captures the minted `ContentId`,
// and asserts the two observables the whole mechanism exists for:
//
//   • DISTINCTNESS — two Paragraph cells receive different ids (← the monotone
//     `next_content_id` counter). Reverting the counter collapses the two mints
//     to an equal id, re-REDing `assert_ne!`.
//   • STABILITY — cell (0,0)'s id survives an unrelated (9,9) write (← the id is
//     stored INLINE on the address-keyed cell). Reverting the inline-id storage
//     re-derives identity from the address, so a (9,9) write perturbs (0,0)'s
//     id, re-REDing `assert_eq!`.

use openapp_model::{CellAddr, CellContent, SparseGridModel};

/// Extract the `u64` inside a `Paragraph` cell's `ContentId`. Panics on any
/// other arm — this test stores only `Paragraph` cells, so a different arm is a
/// genuine wiring failure, not an expected input.
fn paragraph_id(content: &CellContent) -> u64 {
    match content {
        CellContent::Paragraph(id) => id.raw(),
        other => panic!("expected a Paragraph cell, got {other:?}"),
    }
}

/// The load-bearing behavioral observable: a Paragraph cell's `ContentId` is
/// DISTINCT from a second cell's and STABLE across an unrelated cell's mutation.
#[test]
fn gr1_behavioral_content_id_distinct_and_stable() {
    // `SparseGridModel` with its blessed default `Cell = CellContent`.
    let model: SparseGridModel = SparseGridModel::new();

    // Set a Paragraph cell at (0,0); capture its minted ContentId.
    let first = model.new_paragraph_cell();
    let first_id = paragraph_id(&first);
    model.set_cell(CellAddr::new(0, 0), first);

    // Set a SECOND Paragraph cell at (5,5); capture its ContentId.
    let second = model.new_paragraph_cell();
    let second_id = paragraph_id(&second);
    model.set_cell(CellAddr::new(5, 5), second);

    // DISTINCTNESS — two independently-minted ids differ (← next_content_id).
    assert_ne!(
        first_id, second_id,
        "two Paragraph cells must receive DISTINCT ContentIds — the monotone \
         next_content_id counter must mint a fresh id per cell"
    );

    // Mutate an UNRELATED cell at (9,9).
    let unrelated = model.new_paragraph_cell();
    model.set_cell(CellAddr::new(9, 9), unrelated);

    // STABILITY — (0,0)'s stored ContentId is byte-for-byte unchanged.
    let reread = model
        .cell(CellAddr::new(0, 0))
        .expect("cell (0,0) must still be occupied");
    assert_eq!(
        paragraph_id(&reread),
        first_id,
        "cell (0,0)'s ContentId must be UNCHANGED after an unrelated (9,9) \
         write — the id is stored INLINE on the address-keyed cell, never \
         recomputed from the address"
    );
}
