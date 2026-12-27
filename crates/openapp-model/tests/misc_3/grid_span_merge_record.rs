//! ===========================================================================
//! INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 GR1.
//! ===========================================================================
//!
//! Witness for **GR1 — GridModel: the sparse 2D cell model tier**
//! (`docs/build/phase7.7/ENTRIES.md` §GR1). This file pins the **span / merge
//! record** slice of GR1: the sparse anchor-keyed span store, the interior→
//! anchor resolution (`span_at`), and the overlap-rejection (`merge -> Result`)
//! contract.
//!
//! ## Why source-presence (not behavioral) — the greenfield rule
//!
//! GR1 is a genuine **GREENFIELD** tier. As of this commit **no** `GridModel`,
//! `SparseGridModel`, `GridChange`, `CellAddr`, `Span`, `MergeError`, `merge`,
//! or `span_at` symbol exists anywhere under `crates/` — verified by
//! `grep -rn 'GridModel\|SparseGridModel\|GridChange\|CellAddr\|span_at' crates`
//! (only `openapp-trace`'s unrelated `SpanId` matches). The existing
//! `openapp-model::TableModel` (`crates/openapp-model/src/table.rs:189`) is the
//! ROW-oriented `QAbstractTableModel` analogue — `row_count()`/`columns()`/
//! `cell(row, col: ColumnId)` — NOT a sparse `(row,col)`-addressed 2D cell model
//! with spans. GR1's `GridModel` is its declared 2D sibling, not a retrofit.
//!
//! Because the symbols do not exist, a behavioral test that *called* them
//! (`SparseGridModel::new().merge(..)`, `span_at(..)`) could not COMPILE — it
//! would fail with `E0432 unresolved import`, i.e. the WRONG reason (a compile
//! error, not the genuine downstream assertion). The house AP#15 idiom for a
//! documented-but-absent symbol is therefore the **source-presence diagnostic**
//! (precedent: `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`):
//! this file references **no** crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it always COMPILES; it reads the crate
//! source and asserts the load-bearing signatures are present, so it FAILS today
//! (they are absent) and GREENS when the GR1 wiring lands. The absent module is
//! read as the empty string (not a read panic), so every failure lands on a
//! genuine `assert!` — never a setup error.
//!
//! ## The band-aid-immune observable this pins (the GR1 span contract)
//!
//! The execution-phase behavioral test (writable only once the symbols exist)
//! asserts: after `merge` over the rect `(1,1)..=(2,2)`,
//!   * `span_at(CellAddr { row: 1, col: 1 })  == Some(Span { anchor: (1,1), rows: 2, cols: 2 })`,
//!   * `span_at(CellAddr { row: 2, col: 2 })` resolves the INTERIOR address to the
//!     SAME anchor `(1,1)` (not `None`, not itself), and
//!   * a second, OVERLAPPING `merge` returns `Err(MergeError)`.
//! That behavior is structurally forced by the shape this file pins in source:
//!   * `Span { anchor: CellAddr, rows, cols }` — `anchor` being a `CellAddr`
//!     field DISTINCT from the query address is exactly what makes `span_at`
//!     resolve an interior cell to its top-left anchor (a stub that returned the
//!     queried address could not satisfy this data model);
//!   * `span_at(..) -> Option<Span>` — the real span-store QUERY, not a bool;
//!   * `merge(..) -> Result<(), MergeError>` — overlap is a typed rejection,
//!     not a silent overwrite;
//!   * the sparse anchor-keyed store `<CellAddr, Span>` — occupied anchors only,
//!     so a million unmerged cells cost nothing (the sparse-non-allocation claim).
//!
//! ## Gap (file:line)
//!
//!   * `crates/openapp-model/src/grid.rs` — DOES NOT EXIST. GR1 creates it (or a
//!     `grid/` submodule) defining `GridModel` / `SparseGridModel` / `CellAddr` /
//!     `Span` / `MergeError` / `GridChange` and the `merge`/`span_at` bodies.
//!   * `crates/openapp-model/src/lib.rs:77` — the `pub use table::{… TableModel}`
//!     re-export line; GR1 adds the parallel `pub use grid::{…}` beside it.
//!   * Reused substrate (NOT re-implemented): the crate-private generic
//!     `Notifier<C>` at `crates/openapp-model/src/subscription.rs:176` (the DD5
//!     re-entrant guard) is reused verbatim as `Notifier<GridChange>`.
//!
//! ## AP#18 revert-replay
//!
//! Once GR1 lands and greens this witness: reverting the GR1 production wiring
//! (deleting `src/grid.rs` + its `lib.rs` re-exports) must re-RED every assertion
//! below. If any assertion stays GREEN after the revert, it is band-aidable and
//! must be tightened — the source-presence match has drifted off the real
//! signature.
//!
//! ## DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken these assertions.
//!
//! This is a falsifiable executable acceptance gate, not a CI failure to "fix".
//! Its RED status proves the GR1 gap is real; it flips GREEN ONLY when the
//! genuine production wiring lands. See the "RED tests are the point" section of
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md`.
//!
//! ## Registry
//!
//! `docs/build/phase7.7/INDEX.md` — phase 7.7 (The Grid Substrate) RED-test
//! registry / card index.
//! ===========================================================================

use openapp_model::ModelChannels;
use std::fs;

/// Read a file relative to this crate's manifest dir (`crates/openapp-model`),
/// returning the empty string if it does not exist yet.
///
/// GR1's module is greenfield: `src/grid.rs` (or `src/grid/mod.rs`) does not
/// exist at witness-authoring time. Returning `""` for an absent file (rather
/// than panicking, as the `spec_red_arch-s3` precedent does for already-existing
/// files) keeps every failure on a genuine `assert!` over the source text — the
/// RED lands at the downstream contract assertion, never at a read setup error.
fn read_crate_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    fs::read_to_string(&abs).unwrap_or_default()
}

/// The GR1 grid-module source: `src/grid.rs` and/or `src/grid/mod.rs`
/// concatenated (whichever form GR1 chooses), with line-comments stripped so a
/// signature quoted inside a doc-comment cannot false-green a `contains` match
/// (the conformance-verifier "comment-match" hardening).
fn grid_module_source() -> String {
    let raw = format!(
        "{}\n{}",
        read_crate_source_or_empty("src/grid.rs"),
        read_crate_source_or_empty("src/grid/mod.rs"),
    );
    strip_line_comments(&raw)
}

/// The crate root, line-comments stripped — used to pin the public re-exports.
fn lib_source() -> String {
    strip_line_comments(&read_crate_source_or_empty("src/lib.rs"))
}

/// Drop every trimmed-`//` line so a signature appearing only inside a doc- or
/// line-comment is not counted as a real declaration.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// SPEC-RED: CellAddr — the sparse 2D cell address (GR1)
// ---------------------------------------------------------------------------
//
// GR1 defines `struct CellAddr { row: u32, col: u32 }` — the (row, col) key of
// the sparse cell/span stores. `u32` addressing is load-bearing: the span store
// keys on `CellAddr`, so the anchor of a merge is a `CellAddr` and `span_at`
// takes a `CellAddr`. Fails today (no `grid` module); greens when GR1 lands.
#[test]
fn cell_addr_is_row_col_u32_struct() {
    let grid = normalize_ws(&grid_module_source());
    assert!(
        grid.contains("struct CellAddr"),
        "GR1 gap (src/grid.rs absent): the grid module must define \
         `struct CellAddr {{ row: u32, col: u32 }}` — the sparse 2D cell address."
    );
    assert!(
        grid.contains("row: u32"),
        "GR1: CellAddr must carry `row: u32` (u32 address space — a million rows \
         must not allocate proportionally)."
    );
    assert!(
        grid.contains("col: u32"),
        "GR1: CellAddr must carry `col: u32`."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED: Span { anchor: CellAddr, rows, cols } — the merge record (GR1)
// ---------------------------------------------------------------------------
//
// The KEY band-aid-immunity anchor. GR1 records a merge as
// `Span { anchor: CellAddr, rows: u32, cols: u32 }`. `anchor` being a `CellAddr`
// field DISTINCT from the queried address is exactly what forces `span_at` to
// RESOLVE an interior cell (2,2) to its top-left anchor (1,1): a stub that
// echoed back the query address could not satisfy this shape. Fails today;
// greens when GR1 lands.
#[test]
fn span_records_anchor_celladdr_plus_rows_cols() {
    let grid = normalize_ws(&grid_module_source());
    assert!(
        grid.contains("struct Span"),
        "GR1 gap (src/grid.rs absent): the grid module must define the merge \
         record `struct Span {{ anchor: CellAddr, rows, cols }}`."
    );
    assert!(
        grid.contains("anchor: CellAddr"),
        "GR1: Span must carry `anchor: CellAddr` — the top-left cell of the merge. \
         A CellAddr `anchor` field DISTINCT from the query address is what makes \
         span_at(interior) resolve to the anchor rather than echo the query."
    );
    assert!(
        grid.contains("rows"),
        "GR1: Span must carry a `rows` extent (the merged block height)."
    );
    assert!(
        grid.contains("cols"),
        "GR1: Span must carry a `cols` extent (the merged block width)."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED: merge(..) -> Result<(), MergeError> — overlap is a typed rejection
// ---------------------------------------------------------------------------
//
// GR1's `merge` records a `Span` in the sparse anchor-keyed store and REJECTS an
// overlapping merge with `Err(MergeError)` — the second, overlapping merge in
// the observable returns `Err`, not a silent overwrite. Pinning the
// `-> Result<(), MergeError>` return type makes the rejection a compiler-checked
// contract. Fails today (`merge` / `MergeError` absent); greens when GR1 lands.
#[test]
fn merge_returns_result_mergeerror_for_overlap_rejection() {
    let grid = normalize_ws(&grid_module_source());
    assert!(
        grid.contains("enum MergeError") || grid.contains("struct MergeError"),
        "GR1 gap (src/grid.rs absent): the grid module must define `MergeError` — \
         the typed rejection an overlapping merge returns."
    );
    assert!(
        grid.contains("fn merge"),
        "GR1: SparseGridModel must expose `fn merge(&self, rect) -> Result<(), MergeError>` \
         (record the span; reject overlap)."
    );
    assert!(
        grid.contains("-> Result<(), MergeError>"),
        "GR1: `merge` must return `Result<(), MergeError>` so an OVERLAPPING merge \
         is a typed `Err(MergeError)` (band-aid-immune: not a silent overwrite / \
         not a bare bool)."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED: span_at(..) -> Option<Span> — interior→anchor resolution (GR1)
// ---------------------------------------------------------------------------
//
// The real span-store QUERY: `span_at(addr)` returns the `Span` covering `addr`
// (`Some` for BOTH the anchor (1,1) and any interior cell (2,2) of the merged
// block — both resolving to the same `anchor: (1,1)`), `None` for an uncovered
// cell. Pinning `-> Option<Span>` (not `-> bool`) makes the returned value carry
// the resolved anchor. Fails today; greens when GR1 lands.
#[test]
fn span_at_returns_option_span_resolving_to_anchor() {
    let grid = normalize_ws(&grid_module_source());
    assert!(
        grid.contains("fn span_at"),
        "GR1 gap (src/grid.rs absent): SparseGridModel must expose \
         `fn span_at(&self, addr: CellAddr) -> Option<Span>` — resolve any covered \
         address to its anchor Span."
    );
    assert!(
        grid.contains("-> Option<Span>"),
        "GR1: `span_at` must return `Option<Span>` so a covered interior cell \
         resolves to `Some(Span {{ anchor, .. }})` (the anchor), and an uncovered \
         cell to `None` (band-aid-immune: the query yields the resolved anchor, \
         not a bare bool)."
    );
    // The sparse anchor-keyed store the query reads over: occupied anchors only,
    // so a million unmerged cells cost nothing (the sparse-non-allocation claim).
    assert!(
        grid.contains("<CellAddr, Span>"),
        "GR1: spans must be recorded in a SPARSE map keyed by anchor \
         (`<CellAddr, Span>`) — occupied anchors only; `span_at` resolves an \
         interior address to its anchor by covering-rect lookup over this store."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED: GridChange::SpanChanged { anchor } — the merge notification (GR1)
// ---------------------------------------------------------------------------
//
// GR1 emits `GridChange::SpanChanged { anchor }` inside `merge`, through the
// reused `Notifier<GridChange>` (subscription.rs:176). `GridChange` mirrors the
// `TableChange` shape (exhaustive per policy P1 + `#[derive(Debug, PartialEq)]`,
// table.rs:80). Fails today; greens when GR1 lands.
#[test]
fn gridchange_is_exhaustive_partialeq_enum_with_spanchanged() {
    let grid = normalize_ws(&grid_module_source());
    assert!(
        grid.contains("enum GridChange"),
        "GR1 gap (src/grid.rs absent): the grid module must define \
         `enum GridChange` — the 2D sibling of `TableChange` (table.rs:80)."
    );
    assert!(
        grid.contains("SpanChanged"),
        "GR1: GridChange must carry a `SpanChanged {{ anchor }}` variant — emitted \
         inside `merge` through the reused `Notifier<GridChange>`."
    );
    assert!(
        !grid.contains("#[non_exhaustive] pub enum GridChange"),
        "GR1: GridChange must be exhaustive (policy P1, the TableChange shape, \
         table.rs:80) so a new structure-op variant is a compile error in every listener."
    );
    assert!(
        grid.contains("#[derive(Debug, PartialEq)]") || grid.contains("PartialEq"),
        "GR1: GridChange must derive `PartialEq` (+ Debug) so a spy listener can \
         assert the exact emitted change (the TableChange shape, table.rs:80)."
    );
}

// ---------------------------------------------------------------------------
// SPEC: SparseGridModel is the grid model (GR1)
// ---------------------------------------------------------------------------
//
// The framework's `SparseGridModel` owns the sparse cell store + span store +
// `Notifier<GridChange>` (the VecModel sibling, vec_model.rs:73). It is the one
// grid model: a method-less `GridModel` trait gave an implementer nothing to
// provide, so no grid surface could ride it, and it is gone.
#[test]
fn sparsegridmodel_is_the_grid_model() {
    let grid = normalize_ws(&grid_module_source());
    assert!(
        !grid.contains("trait GridModel"),
        "the grid tier has one model type; a method-less `trait GridModel` is back."
    );
    assert!(
        grid.contains("struct SparseGridModel"),
        "GR1: the grid module must define the framework-default \
         `struct SparseGridModel` (the sparse VecModel sibling holding the cell \
         store + span store + Notifier<GridChange>)."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED: the public re-exports (GR1) — lib.rs:77 parallel
// ---------------------------------------------------------------------------
//
// GR1 adds a `pub use grid::{…}` line beside the `pub use table::{… TableModel}`
// export at `crates/openapp-model/src/lib.rs:77`, publishing the span/merge
// surface a consumer (and the execution-phase behavioral test) reaches. Fails
// today (no `grid` module to re-export); greens when GR1 lands.
#[test]
fn lib_reexports_grid_span_merge_surface() {
    let lib = normalize_ws(&lib_source());
    assert!(
        lib.contains("grid::"),
        "GR1 gap (src/lib.rs:77): lib.rs must add a `pub use grid::{{…}}` re-export \
         beside `pub use table::{{… TableModel}}`."
    );
    for sym in [
        "SparseGridModel",
        "GridChange",
        "CellAddr",
        "Span",
        "MergeError",
    ] {
        assert!(
            lib.contains(sym),
            "GR1: lib.rs must publicly re-export `{sym}` (the span/merge surface a \
             consumer + the execution-phase behavioral test reach)."
        );
    }
}

// ===========================================================================
// BEHAVIORAL UPGRADE (p7-7-04) — the binding acceptance gate.
// ===========================================================================
//
// The source-presence arms above are shape-immune (they only prove the
// signatures are PRESENT). These behavioral arms drive the real span/merge path
// through the public API and assert the band-aid-immune OBSERVABLE the card is
// accountable for: interior→anchor resolution, typed overlap rejection, the
// synchronous `SpanChanged` emit, and the structure-op span adjustment. They are
// writable now that p7-7-04's symbols exist (the greenfield reason the file was
// authored source-presence). DO NOT weaken / invert / #[ignore].
//
// AP#18 revert-replay (reproduced at execution): reverting `fn span_at` alone
// (return `None`) re-REDs the interior-resolution assert; reverting the
// `SpanChanged` notify re-REDs the spy assert; reverting the
// `remap_span_rows` call in `insert_rows` re-REDs the shifted-anchor assert.
// Restored → GREEN.
// ---------------------------------------------------------------------------

use openapp_model::{CellAddr, CellRect, GridChange, MergeError, Span, SparseGridModel};
use std::cell::RefCell;
use std::rc::Rc;

/// Subscribe a cloning spy buffer to the model (the `ListChange`-style
/// `Rc<RefCell<Vec<_>>>` idiom) so the synchronous emit can be asserted by
/// contents/order the instant `merge` returns. The returned `Subscription` is
/// kept live by the caller.
fn spy(m: &SparseGridModel<()>) -> (Rc<RefCell<Vec<GridChange>>>, openapp_model::Subscription) {
    let seen = Rc::new(RefCell::new(Vec::<GridChange>::new()));
    let sink = seen.clone();
    let sub = m.subscribe(move |c: &GridChange| sink.borrow_mut().push(c.clone()));
    (seen, sub)
}

// ── The card's core observable: interior→anchor resolution ───────────────────
#[test]
fn span_at_resolves_anchor_and_interior_to_the_same_anchor() {
    let m = SparseGridModel::<()>::new();
    m.merge(CellRect {
        r0: 1,
        c0: 1,
        r1: Some(2),
        c1: Some(2),
    })
    .unwrap();

    // The anchor query resolves to the recorded Span.
    assert_eq!(
        m.span_at(CellAddr { row: 1, col: 1 }),
        Some(Span::new(CellAddr { row: 1, col: 1 }, 2, 2)),
        "p7-7-04: span_at(anchor) must return the recorded Span"
    );
    // The INTERIOR query resolves to the SAME anchor — not None, not itself.
    assert_eq!(
        m.span_at(CellAddr { row: 2, col: 2 }).map(|s| s.anchor),
        Some(CellAddr { row: 1, col: 1 }),
        "p7-7-04: span_at(interior (2,2)) must resolve to the top-left anchor \
         (1,1), NOT echo the query and NOT return None"
    );
    // A cell outside every span is uncovered.
    assert_eq!(
        m.span_at(CellAddr { row: 5, col: 5 }),
        None,
        "p7-7-04: span_at over an uncovered address must be None"
    );
}

// ── Overlap is a typed rejection, never a silent overwrite ───────────────────
#[test]
fn overlapping_merge_is_a_typed_err_and_leaves_the_store_intact() {
    let m = SparseGridModel::<()>::new();
    m.merge(CellRect {
        r0: 1,
        c0: 1,
        r1: Some(2),
        c1: Some(2),
    })
    .unwrap();

    // A second merge that covers interior cell (2,2) is rejected.
    assert_eq!(
        m.merge(CellRect {
            r0: 2,
            c0: 2,
            r1: Some(3),
            c1: Some(3),
        }),
        Err(MergeError::Overlap),
        "p7-7-04: an OVERLAPPING merge must return Err(MergeError::Overlap)"
    );
    // The original span is untouched (no silent overwrite / partial mutation).
    assert_eq!(
        m.span_at(CellAddr { row: 1, col: 1 }),
        Some(Span::new(CellAddr { row: 1, col: 1 }, 2, 2)),
        "p7-7-04: a rejected merge must leave the existing span intact"
    );
    // An adjacent, non-overlapping merge is accepted (the rejection is precise).
    assert!(
        m.merge(CellRect {
            r0: 1,
            c0: 3,
            r1: Some(2),
            c1: Some(4),
        })
        .is_ok(),
        "p7-7-04: an adjacent, non-overlapping merge must be accepted"
    );
    // An inverted rect is rejected without recording anything.
    assert_eq!(
        m.merge(CellRect {
            r0: 5,
            c0: 5,
            r1: Some(4),
            c1: Some(4),
        }),
        Err(MergeError::InvalidRect),
        "p7-7-04: an inverted rect must return Err(MergeError::InvalidRect)"
    );
}

// ── SpanChanged is emitted synchronously, before merge returns ───────────────
#[test]
fn merge_emits_spanchanged_synchronously() {
    let m = SparseGridModel::<()>::new();
    let (seen, _sub) = spy(&m);

    m.merge(CellRect {
        r0: 1,
        c0: 1,
        r1: Some(2),
        c1: Some(2),
    })
    .unwrap();

    // The buffer holds exactly the precise SpanChanged{anchor} the instant merge
    // returns — no flush, queue, or tick.
    assert_eq!(
        *seen.borrow(),
        vec![GridChange::SpanChanged {
            anchor: CellAddr { row: 1, col: 1 }
        }],
        "p7-7-04: merge must emit GridChange::SpanChanged {{ anchor: (1,1) }} \
         synchronously through the reused Notifier<GridChange>; spy saw {:?}",
        seen.borrow()
    );

    // A rejected merge emits nothing (no spurious notification).
    let _ = m.merge(CellRect {
        r0: 1,
        c0: 1,
        r1: Some(1),
        c1: Some(1),
    });
    assert_eq!(
        seen.borrow().len(),
        1,
        "p7-7-04: a rejected (overlapping) merge must not emit a SpanChanged"
    );
}

// ── Structure-op span adjustment: insert_rows shifts the anchor ──────────────
#[test]
fn insert_rows_above_a_span_shifts_its_anchor() {
    let m = SparseGridModel::<()>::new();
    m.merge(CellRect {
        r0: 1,
        c0: 1,
        r1: Some(2),
        c1: Some(2),
    })
    .unwrap();

    // Insert one row ABOVE the span: rows >= 0 shift down by 1, so anchor (1,1)
    // moves to (2,1) and interior (2,2) moves to (3,2).
    m.insert_rows(0, 1);

    assert_eq!(
        m.span_at(CellAddr { row: 2, col: 1 }),
        Some(Span::new(CellAddr { row: 2, col: 1 }, 2, 2)),
        "p7-7-04: insert_rows(0,1) must shift the span anchor from (1,1) to (2,1)"
    );
    // The old anchor is no longer covered.
    assert_eq!(
        m.span_at(CellAddr { row: 1, col: 1 }),
        None,
        "p7-7-04: after insert_rows(0,1) the old anchor (1,1) is above the span"
    );
    // The shifted interior still resolves to the shifted anchor.
    assert_eq!(
        m.span_at(CellAddr { row: 3, col: 2 }).map(|s| s.anchor),
        Some(CellAddr { row: 2, col: 1 }),
        "p7-7-04: the shifted interior (3,2) resolves to the shifted anchor (2,1)"
    );
}

// ── Structure-op span adjustment: insert inside grows, remove drops, move tears
#[test]
fn structure_ops_grow_shrink_and_invalidate_spans() {
    // (a) An insert INSIDE a span grows it to cover the inserted rows.
    let grow = SparseGridModel::<()>::new();
    grow.merge(CellRect {
        r0: 1,
        c0: 0,
        r1: Some(3),
        c1: Some(0),
    })
    .unwrap(); // rows 1..=3
    grow.insert_rows(2, 2); // 2 rows inside the span
    assert_eq!(
        grow.span_at(CellAddr { row: 1, col: 0 }),
        Some(Span::new(CellAddr { row: 1, col: 0 }, 5, 1)),
        "p7-7-04: an insert inside a span must GROW it (rows 3 -> 5)"
    );

    // (b) Removing the whole span's rows DROPS it.
    let drop = SparseGridModel::<()>::new();
    drop.merge(CellRect {
        r0: 2,
        c0: 0,
        r1: Some(3),
        c1: Some(0),
    })
    .unwrap();
    drop.remove_rows(2, 2); // removes rows 2 and 3 — the whole span
    assert_eq!(
        drop.span_at(CellAddr { row: 2, col: 0 }),
        None,
        "p7-7-04: removing every row of a span must DROP it"
    );

    // (c) A move that TEARS a span invalidates it. Span covers rows 1..=3; move a
    // single row from the middle far away — the block can no longer be one
    // contiguous rectangle, so it is dropped rather than corrupted.
    let tear = SparseGridModel::<()>::new();
    tear.merge(CellRect {
        r0: 1,
        c0: 0,
        r1: Some(3),
        c1: Some(0),
    })
    .unwrap();
    tear.move_rows(2, 8, 1); // pull row 2 out of the span to row 8
    assert_eq!(
        tear.span_at(CellAddr { row: 1, col: 0 }),
        None,
        "p7-7-04: a move that tears a span must INVALIDATE (drop) it"
    );
}
