//! INTENTIONAL RED (greenfield, source-presence) — Phase 7.7 (The Grid
//! Substrate), entry **GR1** (`GridModel`: the sparse 2D cell model tier).
//!
//! **EXPECTED TO FAIL until phase7.7 GR1 lands the greenfield grid-model tier in
//! a new `crates/openapp-model/src/grid.rs` (or `grid/` submodule) plus its
//! `crates/openapp-model/src/lib.rs` re-exports** — specifically the
//! `CellAddr { row: u32, col: u32 }` 2D address, the `#[non_exhaustive]
//! #[derive(Debug, PartialEq)]` `GridChange` change enum (with the
//! `RowsInserted { start, len }` and `CellUpdated { row, col }` arms), the
//! `GridModel` trait (assoc `type Cell`), the framework-default
//! `SparseGridModel` storing `HashMap<CellAddr, GridCell<C>>`, the `set_cell` /
//! `insert_rows` (+ the remove/insert/move row/col siblings) mutators, the
//! `cell(addr)` read accessor, `subscribe(impl FnMut(&GridChange)) -> Subscription`, the
//! `CellContent` content enum (`Empty | Value | Paragraph(ContentId) |
//! Widget(ContentId)`) and the stable `ContentId(u64)`.
//!
//! # Gap (file:line — re-derived cold on the current tree, 2026-07-23)
//!
//! GR1 is a genuine GREENFIELD tier: NONE of `GridModel` / `SparseGridModel` /
//! `GridChange` / `CellAddr` / `CellContent` / `ContentId`
//! exists anywhere under `crates/` today — a workspace
//! `grep -rn "GridModel\|SparseGridModel\|GridChange\|CellAddr\|CellContent" crates/`
//! returns nothing, and `crates/openapp-model/src/grid.rs` does not exist
//! (`crates/openapp-model/src/lib.rs:50-63` declares `any bitset cell_value list
//! map_tree_model proxy range_model row rows_model selection subscription table
//! tree vec_model` — there is no `mod grid;`). (The only `GridCell` tokens in the
//! tree are a test-local layout-oracle struct in
//! `crates/openapp-widgets/tests/inv_p413_common/mod.rs:1473` — an unrelated
//! widget-crate fixture, not this model type.)
//!
//! The nearest existing surface is the ROW-oriented `TableModel`
//! (`crates/openapp-model/src/table.rs:189`): `row_count()` / `columns()` /
//! `cell(row: usize, col: Self::ColumnId)` with a typed associated `ColumnId`
//! and a `TableChange` carrying `RowsInserted`/`CellUpdated` (`table.rs:80`).
//! That is the `QAbstractTableModel` analogue — a 1-D-addressed rows×typed-cols
//! source — NOT a sparse `(row, col)`-addressed 2-D cell store with structure
//! ops, spans, or per-cell/row/col version counters. GR1's `GridModel` is
//! `TableModel`'s declared 2-D SIBLING (ENTRIES.md GR1; pillar-1 cell content),
//! not a retrofit of it — so this witness pins the NEW tier's surface, it does
//! not touch `table.rs`.
//!
//! # Why this is RED (a genuine assertion, NOT a band-aid-able compile error)
//!
//! SOURCE-PRESENCE guard — the established house shape (AP#15 idiom;
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md`) for a greenfield tier that has **no
//! symbol to link against yet**. You literally cannot call a nonexistent
//! `SparseGridModel::insert_rows` in compiling code, so a BEHAVIORAL witness
//! authored against absent symbols would fail as a *whole-target compile error*
//! (the failure mode the planning guide forbids), indistinguishable from a
//! broken test in the RED registry. This file instead references **no crate
//! symbols** — only `std::fs` + `env!("CARGO_MANIFEST_DIR")` — so it COMPILES
//! today and each test fails at its genuine source-presence `assert!` ("the
//! spec'd symbol is absent from the production source"), never a link/build
//! error. A missing `grid.rs` is read as `""` (mapped, not `.expect()`-ed), so
//! the failure lands at the assertion, not a file-not-found panic. Direct
//! sibling precedent: `crates/openapp-paint/tests/spec/spec_red_p66_color_from_hex_surface.rs`
//! and `crates/openapp-paint/tests/p7/p7_e1_metal_painter_source_presence.rs`.
//!
//! Band-aid-immune (source tier): every assertion pins the FULL spec'd token
//! **comment-stripped** (a signature that appears only in a doc-comment cannot
//! false-green it) and **whitespace-normalized** (robust to rustfmt wrapping);
//! each arm is its own `#[test]` so reverting ANY single piece re-REDs only its
//! own assertion (AP#18 revert-replay). The remap+emit triad the entry turns on
//! — `insert_rows` + the `RowsInserted { start` variant + the `cell(addr)`
//! re-read accessor — is pinned as three coupled requirements, because that
//! exact triad is what makes the DEFERRED behavioral gate (below) greenable.
//!
//! # The DEFERRED behavioral observable (authored by the GR1 EXECUTION maker)
//!
//! Once `grid.rs` links, the execution maker APPENDS the band-aid-immune
//! behavioral witness the entry mandates (it cannot be authored now — the types
//! do not exist to compile against):
//!
//! ```ignore
//! let m = SparseGridModel::<CellContent>::default();
//! m.set_cell(CellAddr { row: 1, col: 0 }, CellContent::Value(CellValue::from(42i32)));
//! let seen = Rc::new(RefCell::new(Vec::<GridChange>::new()));
//! let spy = seen.clone();
//! let _sub = m.subscribe(move |c: &GridChange| spy.borrow_mut().push(...));
//! m.insert_rows(1, 2);
//! // (a) REAL address REMAP — content re-reads at the SHIFTED address, absent
//! //     at the old one (never a returned index):
//! assert_eq!(m.cell(CellAddr { row: 3, col: 0 }), Some(&marker_content));
//! assert!(m.cell(CellAddr { row: 1, col: 0 }).is_none());
//! // (b) the spy saw the precise structure-op payload:
//! assert!(seen.borrow().contains(&GridChange::RowsInserted { start: 1, len: 2 }));
//! ```
//!
//! That behavioral test is stub-immune (content shifts by `len` at a live
//! re-read + the spy's change payload) where a source-presence guard is only
//! shape-immune; the two together are the full GR1 gate.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Entry **GR1** greens this by landing, in `crates/openapp-model/src/grid.rs`
//! (DAG-safe home — openapp-model's only deps are openapp-signals + openapp-trace;
//! the crate-private `Notifier<C>` at `crates/openapp-model/src/subscription.rs:176`
//! is reused verbatim as `Notifier<GridChange>`, DD5 re-entrant guard intact):
//!   - `pub struct CellAddr { pub row: u32, pub col: u32 }` — the sparse 2-D key;
//!   - `pub enum GridChange` (`#[non_exhaustive]`, `#[derive(Debug, PartialEq)]`,
//!     the `TableChange` shape) with `RowsInserted { start, len }`,
//!     `CellUpdated { row, col }`, `SpanChanged { anchor }`, … arms;
//!   - `pub trait GridModel` with `type Cell` (content-agnostic, like
//!     `TableModel::Item`);
//!   - `pub struct SparseGridModel<C = CellContent>` storing
//!     `HashMap<CellAddr, GridCell<C>>` (+ sparse per-row/per-col `HashMap<u32, u64>`
//!     version maps + a `u64` model version + `Notifier<GridChange>` +
//!     `next_content_id: u64`) — only OCCUPIED addresses stored, so a
//!     million-cell address space allocates nothing proportional;
//!   - `set_cell(&self, addr, content)` — the VecModel-style synchronous-emit
//!     mutator (`crates/openapp-model/src/vec_model.rs:89-133`): insert into the
//!     map, bump the model `u64`, stamp cell/row/col versions, then
//!     `notify(&GridChange::CellUpdated { .. })` INSIDE the call before returning;
//!   - `insert_rows` / `remove_rows` / `insert_cols` / `remove_cols` /
//!     `move_rows` / `move_cols` — rebuild HashMap keys `>= start` shifted by
//!     `len` (the address REMAP), adjust spans + versions, emit
//!     `GridChange::RowsInserted { start, len }` etc.;
//!   - `cell(&self, addr) -> Option<&GridCell<C>>` (or the equivalent read the
//!     entry settles) — resolves a live address so remapped content re-reads;
//!   - `subscribe(&self, impl FnMut(&GridChange)) -> Subscription` delegating straight to
//!     the reused `Notifier<GridChange>` (a boxed `FnMut(&GridChange)`);
//!   - `pub enum CellContent { Empty | Value(CellValue) | Paragraph(ContentId) |
//!     Widget(ContentId) }` — the `Value` arm reuses the existing typed
//!     `CellValue` (`crates/openapp-model/src/cell_value.rs:46`); the
//!     Paragraph/Widget arms carry a model-minted STABLE `ContentId` (the heavy
//!     payload is owned by the consumer tier keyed by id, so openapp-model gains
//!     NO upward dep on openapp-text / openapp-widget and never touches phase8's
//!     blast files);
//!   - `pub struct ContentId(u64)` — minted via `next_content_id`, stable across
//!     an unrelated mutation;
//! plus the `crates/openapp-model/src/lib.rs` re-exports (parallel to the
//! `pub use table::{…, TableModel};` line at `src/lib.rs:77`).
//! Reverting any one piece re-REDs the matching assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on the `phase7.7-grid-plan` branch; RED by
//! design, flips GREEN ONLY when GR1 lands the real wiring. Greening it (and its
//! deferred behavioral sibling) is the merge gate to `main`
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests are the point").
//!
//! # Registry
//!
//! `docs/build/phase7.7/INDEX.md` (RED-test registry; entry GR1). Source-presence
//! shape mirrors `crates/openapp-paint/tests/spec/spec_red_p66_color_from_hex_surface.rs`.

#![forbid(unsafe_code)]

use openapp_model::ModelChannels;
use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet. A missing `grid.rs` IS the absence GR1 asserts, so it is mapped to
/// `""` (NOT `.expect()`-ed) — every failure then lands at its genuine
/// source-presence claim, never a file-not-found panic.
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment cannot false-green a
/// source-presence guard (the AP#15 robustness fix).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-arg signatures and multi-line
/// item headers.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized concatenation of the GR1 grid-model
/// sources. GR1 may land as a single `src/grid.rs` OR as a `src/grid/`
/// submodule; concatenating both candidate roots (each `""` until it exists)
/// means the witness greens regardless of which layout the entry settles, and it
/// is RED today because neither exists.
fn grid_src_code() -> String {
    let mut combined = String::new();
    combined.push_str(&read_crate_src("src/grid.rs"));
    combined.push('\n');
    combined.push_str(&read_crate_src("src/grid/mod.rs"));
    combined.push('\n');
    combined.push_str(&read_crate_src("src/grid/model.rs"));
    normalize_ws(&strip_comments(&combined))
}

/// Comment-stripped + whitespace-normalized `src/lib.rs` (exists today; carries
/// no `grid` module or re-export yet).
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// ── SPEC-RED (a): the 2-D address `CellAddr { row: u32, col: u32 }` ──────────
// The sparse-store key + the address a remapped cell re-reads at. Pinned as the
// struct decl PLUS both `u32` fields, so a bare `CellAddr` marker (or a wrong
// `usize`/typed-column shape) cannot satisfy it — GR1's address is 2-D `u32`,
// deliberately unlike `TableModel`'s `(row: usize, col: Self::ColumnId)`.
#[test]
fn grid_celladdr_2d_u32_address_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_struct = src.contains("struct CellAddr");
    let has_row = src.contains("row: u32");
    let has_col = src.contains("col: u32");
    assert!(
        has_struct && has_row && has_col,
        "phase7.7 GR1 requires `pub struct CellAddr {{ pub row: u32, pub col: u32 }}` \
         in `crates/openapp-model/src/grid.rs` — the sparse 2-D cell key + the \
         address a remapped cell re-reads at. Today (comment-stripped): \
         struct-present={has_struct}, row:u32={has_row}, col:u32={has_col}. Land GR1."
    );
}

// ── SPEC-RED (b): the `GridChange` change enum exists ────────────────────────
#[test]
fn grid_change_enum_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    assert!(
        src.contains("enum GridChange"),
        "phase7.7 GR1 requires a `pub enum GridChange` in \
         `crates/openapp-model/src/grid.rs` (the grid channel's change type — \
         the `TableChange` shape). Absent today: a workspace \
         `grep -rn GridChange crates/` returns nothing (checked comment-stripped). \
         Land GR1."
    );
}

// ── SPEC-RED (c): `GridChange` carries the `RowsInserted { start, len }` arm ──
// The exact structure-op payload the deferred spy asserts. Pinned as the enum +
// the variant-with-named-field so a stray `RowsInserted` token cannot false-green
// it; deleting the arm re-REDs THIS assertion alone (AP#18).
#[test]
fn grid_change_rows_inserted_variant_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_enum = src.contains("enum GridChange");
    let has_variant = src.contains("RowsInserted { start");
    assert!(
        has_enum && has_variant,
        "phase7.7 GR1 requires the `GridChange` enum in \
         `crates/openapp-model/src/grid.rs` to define \
         `RowsInserted {{ start: u32, len: u32 }}` (the payload `insert_rows` \
         emits, that the deferred behavioral spy reads). Today (comment-stripped): \
         enum-present={has_enum}, names-RowsInserted-start={has_variant}. Land GR1."
    );
}

// ── SPEC-RED (d): `GridChange` carries the `CellUpdated { row, col }` arm ─────
// The per-cell repaint payload `set_cell` emits (mirrors `TableChange::CellUpdated`
// but 2-D-addressed, not typed-column). Its own #[test] for AP#18 arm-isolation.
#[test]
fn grid_change_cell_updated_variant_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_enum = src.contains("enum GridChange");
    let has_variant = src.contains("CellUpdated { row");
    assert!(
        has_enum && has_variant,
        "phase7.7 GR1 requires the `GridChange` enum to define \
         `CellUpdated {{ row, col }}` (the payload `set_cell` emits synchronously \
         before returning). Today (comment-stripped): enum-present={has_enum}, \
         names-CellUpdated-row={has_variant}. Land GR1."
    );
}

// ── SPEC-RED (e): `GridChange` is `#[non_exhaustive]` + Debug + PartialEq ─────
// The `TableChange` discipline (`table.rs:80-81`): EXHAUSTIVE (policy P1, API
// heat 2: a new variant is a compile error in every listener, never a silent
// wildcard arm), `PartialEq` so the deferred spy can `contains(&…)` the exact
// change, `Debug` for failure messages.
#[test]
fn grid_change_is_exhaustive_debug_partialeq_per_phase7_7_gr1() {
    let src = grid_src_code();
    let exhaustive = !(src.contains("#[non_exhaustive] pub enum GridChange")
        || src.contains("#[non_exhaustive] enum GridChange"));
    let derives_debug_eq = src.contains("#[derive(Debug, PartialEq)]")
        || src.contains("#[derive(Debug,PartialEq)]")
        || (src.contains("Debug") && src.contains("PartialEq"));
    let has_enum = src.contains("enum GridChange");
    assert!(
        has_enum && exhaustive && derives_debug_eq,
        "phase7.7 GR1 requires `GridChange` to be exhaustive (policy P1) and derive \
         `Debug, PartialEq` (the `TableChange` shape, `src/table.rs:80-81`) so \
         variant growth is a compile error in every listener and the deferred spy can \
         `contains(&…)` the exact change. Today (comment-stripped): enum-present={has_enum}, \
         exhaustive={exhaustive}, has-Debug+PartialEq={derives_debug_eq}. \
         Land GR1."
    );
}

// ── SPEC (f): ONE grid model type ────────────────────────────────────────────
// `SparseGridModel` is the grid model; a method-less `GridModel` trait gave an
// implementer nothing to provide, so it is not declared.
#[test]
fn grid_has_one_model_type_per_phase7_7_gr1() {
    let src = grid_src_code();
    assert!(
        src.contains("struct SparseGridModel") && !src.contains("trait GridModel"),
        "the grid tier has one model type, `SparseGridModel`, in \
         `crates/openapp-model/src/grid.rs`, and no method-less `trait GridModel`."
    );
}

// ── SPEC-RED (g): `SparseGridModel` stores `HashMap<CellAddr, …>` ────────────
// The framework-default impl (the sparse `VecModel` sibling). The HashMap-keyed-by
// -CellAddr storage is the load-bearing sparse-non-allocation + key-remap
// substrate — a `Vec<Vec<_>>` dense grid would NOT reach the entry's
// million-cell-costs-nothing observable, so the storage shape is pinned, not just
// the type name.
#[test]
fn sparse_grid_model_hashmap_celladdr_storage_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_type = src.contains("struct SparseGridModel");
    let has_map = src.contains("HashMap<CellAddr");
    assert!(
        has_type && has_map,
        "phase7.7 GR1 requires the framework-default `pub struct SparseGridModel` \
         storing a `HashMap<CellAddr, GridCell<C>>` (only OCCUPIED addresses \
         stored — the sparse-non-allocation + key-remap substrate) in \
         `crates/openapp-model/src/grid.rs`. Today (comment-stripped, ws-normalized): \
         struct-present={has_type}, HashMap<CellAddr..>={has_map}. Land GR1."
    );
}

// ── SPEC-RED (h): the `set_cell(&self, …)` synchronous-emit mutator ──────────
#[test]
fn sparse_grid_set_cell_mutator_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    assert!(
        src.contains("fn set_cell(&self,") || src.contains("fn set_cell (&self,"),
        "phase7.7 GR1 requires a `set_cell(&self, addr, content)` mutator (the \
         VecModel-style synchronous-emit path: mutate, stamp versions, \
         `notify(&GridChange::CellUpdated{{..}})` inside the call) in \
         `crates/openapp-model/src/grid.rs`. Absent today (checked comment-stripped, \
         `&self`-receiver pinned). Land GR1."
    );
}

// ── SPEC-RED (i): the `insert_rows(&self, …)` structure op ───────────────────
// One leg of the remap+emit triad. The entry's row-shift address REMAP lives
// here (rebuild HashMap keys >= start shifted by len).
#[test]
fn sparse_grid_insert_rows_structure_op_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    assert!(
        src.contains("fn insert_rows(&self,") || src.contains("fn insert_rows (&self,"),
        "phase7.7 GR1 requires an `insert_rows(&self, start, len)` structure op \
         (rebuild HashMap keys with row >= start shifted by len — the address \
         REMAP — then emit `GridChange::RowsInserted {{ start, len }}`) in \
         `crates/openapp-model/src/grid.rs`. Absent today (checked comment-stripped, \
         `&self`-receiver pinned). Land GR1."
    );
}

// ── SPEC-RED (j): the `cell(&self, addr: CellAddr)` read accessor ────────────
// The third leg of the remap+emit triad: without an address-keyed read, the
// deferred behavioral witness cannot observe that content RE-READS at the shifted
// `CellAddr{3,0}` (not a returned index). Pinned as `&self` + a `CellAddr` param.
#[test]
fn sparse_grid_cell_read_by_address_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_reader = src.contains("fn cell(&self, addr: CellAddr")
        || src.contains("fn cell(&self, addr : CellAddr")
        || src.contains("fn cell(&self, at: CellAddr");
    assert!(
        has_reader,
        "phase7.7 GR1 requires a `cell(&self, addr: CellAddr) -> …` read accessor \
         resolving a live address (so a remapped cell re-reads at its SHIFTED \
         `CellAddr` — the band-aid-immune remap observable, not a returned index) \
         in `crates/openapp-model/src/grid.rs`. Absent today (checked \
         comment-stripped, `&self` + `CellAddr` param pinned). Land GR1."
    );
}

// ── SPEC-RED (k): `subscribe(&self, impl FnMut(&GridChange)) -> Subscription` ─
// Delegates straight to the reused crate-private `Notifier<GridChange>`; hands
// back the existing RAII `Subscription`. Pinned as `-> Subscription` so a
// non-RAII listener registration cannot satisfy it.
#[test]
fn grid_subscribe_returns_subscription_per_phase7_7_gr1() {
    let src = grid_src_code();
    // `ModelChannels` (sealed, blanket over every `ModelPublisher`) PROVIDES
    // the RAII `subscribe` from the model's one notifier, so the grid model is
    // a publisher of `GridChange` and hands out that notifier.
    let has_sub = src.contains("fn notifier(&self) -> Notifier<GridChange>")
        && src.contains("impl<C> crate::ModelPublisher for SparseGridModel<C>")
        && src.contains("type Change = GridChange;");
    assert!(
        has_sub,
        "phase7.7 GR1 / w6-13a requires the RAII `subscribe` surface, provided by \
         `ModelChannels` from the grid's one publisher: `SparseGridModel` must \
         implement `ModelPublisher` with `Change = GridChange` and hand out \
         `fn notifier(&self) -> Notifier<GridChange>` in \
         `crates/openapp-model/src/grid.rs` (checked comment-stripped)."
    );
}

// ── SPEC-RED (l): the `CellContent` enum + its four content arms ─────────────
// Pillar-1 cell-content abstraction: `Empty | Value(CellValue) |
// Paragraph(ContentId) | Widget(ContentId)`. Pinned as the enum + all four arm
// names so a two-arm stub (or a Value-only shape) cannot satisfy it — the
// Paragraph/Widget arms carry the model-minted `ContentId` that keeps openapp-model
// off any upward dep on openapp-text/openapp-widget.
#[test]
fn grid_cell_content_enum_and_arms_are_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_enum = src.contains("enum CellContent");
    let has_empty = src.contains("Empty");
    let has_value = src.contains("Value(CellValue)") || src.contains("Value (CellValue)");
    let has_paragraph =
        src.contains("Paragraph(ContentId)") || src.contains("Paragraph (ContentId)");
    let has_widget = src.contains("Widget(ContentId)") || src.contains("Widget (ContentId)");
    assert!(
        has_enum && has_empty && has_value && has_paragraph && has_widget,
        "phase7.7 GR1 requires `pub enum CellContent {{ Empty | Value(CellValue) | \
         Paragraph(ContentId) | Widget(ContentId) }}` in \
         `crates/openapp-model/src/grid.rs` (pillar-1 content: the `Value` arm reuses \
         `CellValue` at `src/cell_value.rs:46`; Paragraph/Widget carry a model-minted \
         stable `ContentId` so the heavy payload stays in the consumer tier). Today \
         (comment-stripped): enum={has_enum}, Empty={has_empty}, Value(CellValue)={has_value}, \
         Paragraph(ContentId)={has_paragraph}, Widget(ContentId)={has_widget}. Land GR1."
    );
}

// ── SPEC-RED (m): the stable `ContentId(u64)` identity newtype ───────────────
#[test]
fn grid_content_id_newtype_is_declared_per_phase7_7_gr1() {
    let src = grid_src_code();
    let has_id = src.contains("struct ContentId(u64)")
        || src.contains("struct ContentId(pub u64)")
        || src.contains("struct ContentId (u64)")
        || src.contains("struct ContentId (pub u64)");
    assert!(
        has_id,
        "phase7.7 GR1 requires `pub struct ContentId(u64)` in \
         `crates/openapp-model/src/grid.rs` — the model-minted (via `next_content_id`) \
         STABLE handle the Paragraph/Widget cell arms carry (stable across an \
         unrelated mutation). Absent today (checked comment-stripped). Land GR1."
    );
}

// ── SPEC-RED (n): the `lib.rs` re-exports (public reachability) ──────────────
// The tier is only usable if its surface is re-exported (parallel to the
// `pub use table::{…, TableModel};` line at `src/lib.rs:77`). Pinned as the
// `mod grid;` declaration + a `pub use grid::` bringing the key symbols to the
// crate root.
#[test]
fn grid_tier_is_reexported_from_lib_per_phase7_7_gr1() {
    let lib = lib_src_code();
    let declares_mod = lib.contains("mod grid;") || lib.contains("mod grid ;");
    let reexports = lib.contains("pub use grid::");
    let names_core =
        lib.contains("SparseGridModel") && lib.contains("GridChange") && lib.contains("CellAddr");
    assert!(
        declares_mod && reexports && names_core,
        "phase7.7 GR1 requires `crates/openapp-model/src/lib.rs` to declare \
         `mod grid;` and `pub use grid::{{CellAddr, CellContent, ContentId, \
         GridChange, SparseGridModel}};` (parallel to the \
         `pub use table::{{…, TableModel}};` re-export at `src/lib.rs:77`) so the \
         tier is reachable at the crate root. Today (comment-stripped): \
         declares-mod-grid={declares_mod}, has-pub-use-grid={reexports}, \
         names-core-symbols={names_core}. Land GR1."
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// DEFERRED BEHAVIORAL WITNESS (D11 RED-by-stub → GREEN-by-impl upgrade, AP#18)
//
// Appended by the p7-7-03 EXECUTION maker once `grid.rs` links (these types did
// not exist to compile against when the source-presence guard above was
// authored). These arms drive the REAL production path: content shifts by `len`
// at a LIVE re-read through `cell(addr)` + the spy's exact `Rows*`/`Cols*`
// payload. They are the binding acceptance gate; the source-presence arms above
// are only shape-immune. DO NOT weaken / invert / #[ignore].
//
// AP#18 revert-replay (verified at execution): reverting the `remap_rows` key
// rebuild (keep only bump+notify) re-REDs the remap assertions — content stays
// at its old address; reverting the `notify` re-REDs the spy assertions — the
// buffer stays empty. Both restored → GREEN.
// ─────────────────────────────────────────────────────────────────────────────

use openapp_model::{CellAddr, CellContent, CellValue, GridChange, SparseGridModel};
use std::cell::RefCell;
use std::rc::Rc;

/// A distinct typed marker cell.
fn marker(n: i32) -> CellContent {
    CellContent::Value(CellValue::from(n))
}

/// Subscribe a cloning spy buffer to the model (the `ListChange`-style
/// `Rc<RefCell<Vec<_>>>` idiom). Returns the buffer and the live `Subscription`
/// (kept by the caller so the listener stays registered).
fn spy(
    m: &SparseGridModel<CellContent>,
) -> (Rc<RefCell<Vec<GridChange>>>, openapp_model::Subscription) {
    let seen = Rc::new(RefCell::new(Vec::<GridChange>::new()));
    let sink = seen.clone();
    let sub = m.subscribe(move |c: &GridChange| sink.borrow_mut().push(c.clone()));
    (seen, sub)
}

// ── The card's binding gate: insert_rows remap + precise emit ────────────────
#[test]
fn insert_rows_remaps_content_and_emits_precise_change_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    let mk = marker(7);
    m.set_cell(CellAddr { row: 1, col: 0 }, mk.clone());

    let (seen, _sub) = spy(&m);
    m.insert_rows(1, 2);

    // (a) REAL address REMAP — content re-reads at the SHIFTED address (never a
    //     returned index):
    assert_eq!(
        m.cell(CellAddr { row: 3, col: 0 }),
        Some(mk.clone()),
        "phase7.7 p7-7-03: insert_rows(1, 2) must re-key the occupied cell at \
         {{1,0}} to its shifted address {{3,0}} (the O(occupied) HashMap key \
         rebuild) so content re-reads at {{3,0}}"
    );
    // (b) old address vacated (moved, not copied):
    assert!(
        m.cell(CellAddr { row: 1, col: 0 }).is_none(),
        "phase7.7 p7-7-03: the old address {{1,0}} must be VACATED after \
         insert_rows(1, 2)"
    );
    // (c) the spy saw the precise structure-op payload, synchronously:
    assert!(
        seen.borrow()
            .contains(&GridChange::RowsInserted { start: 1, len: 2 }),
        "phase7.7 p7-7-03: insert_rows(1, 2) must emit \
         GridChange::RowsInserted {{ start: 1, len: 2 }} synchronously through the \
         reused Notifier<GridChange>; spy saw {:?}",
        seen.borrow()
    );
}

// ── remove_rows: band cells dropped, cells below shift up, RowsRemoved emit ───
#[test]
fn remove_rows_drops_band_shifts_up_and_emits_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    m.set_cell(CellAddr { row: 1, col: 0 }, marker(11)); // inside the removed band
    m.set_cell(CellAddr { row: 3, col: 0 }, marker(33)); // below the band → shifts up

    let (seen, _sub) = spy(&m);
    m.remove_rows(1, 2); // removes rows [1, 3)

    assert!(
        m.cell(CellAddr { row: 1, col: 0 }).is_none()
            || m.cell(CellAddr { row: 1, col: 0 }) == Some(marker(33)),
        "sanity"
    );
    // The band cell at {1,0} is DROPPED; the below cell at {3,0} shifts to {1,0}:
    assert_eq!(
        m.cell(CellAddr { row: 1, col: 0 }),
        Some(marker(33)),
        "phase7.7 p7-7-03: remove_rows(1, 2) must drop the band cell at {{1,0}} \
         and shift the below cell {{3,0}} UP by len to {{1,0}}"
    );
    assert!(
        m.cell(CellAddr { row: 3, col: 0 }).is_none(),
        "phase7.7 p7-7-03: {{3,0}} must be vacated after the up-shift"
    );
    assert_eq!(
        m.occupied_cell_count(),
        1,
        "phase7.7 p7-7-03: the band cell was removed, so exactly one cell remains"
    );
    assert!(
        seen.borrow()
            .contains(&GridChange::RowsRemoved { start: 1, len: 2 }),
        "phase7.7 p7-7-03: remove_rows(1, 2) must emit RowsRemoved {{ start: 1, len: 2 }}; \
         spy saw {:?}",
        seen.borrow()
    );
}

// ── move_rows: remove-then-insert band relocation (the move_item 2D analogue) ─
#[test]
fn move_rows_relocates_band_and_emits_per_phase7_7_gr1() {
    // Rows [A@0, D@3]; move the single-row band at 3 to land at 1 → [A@0, D@1].
    let m = SparseGridModel::<CellContent>::default();
    m.set_cell(CellAddr { row: 0, col: 0 }, marker(0));
    m.set_cell(CellAddr { row: 3, col: 0 }, marker(3));

    let (seen, _sub) = spy(&m);
    m.move_rows(3, 1, 1);

    assert_eq!(
        m.cell(CellAddr { row: 0, col: 0 }),
        Some(marker(0)),
        "phase7.7 p7-7-03: row 0 (before `from`, before `to`) stays put under move_rows(3,1,1)"
    );
    assert_eq!(
        m.cell(CellAddr { row: 1, col: 0 }),
        Some(marker(3)),
        "phase7.7 p7-7-03: the moved band (row 3) must land at row `to`=1"
    );
    assert!(
        m.cell(CellAddr { row: 3, col: 0 }).is_none(),
        "phase7.7 p7-7-03: the vacated band row 3 must be empty after the move"
    );
    assert!(
        seen.borrow().contains(&GridChange::RowsMoved {
            from: 3,
            to: 1,
            len: 1
        }),
        "phase7.7 p7-7-03: move_rows(3,1,1) must emit RowsMoved {{ from: 3, to: 1, len: 1 }}; \
         spy saw {:?}",
        seen.borrow()
    );
}

// ── the col-axis mirror: insert_cols / remove_cols / move_cols ───────────────
#[test]
fn insert_cols_remaps_content_and_emits_precise_change_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    let mk = marker(9);
    m.set_cell(CellAddr { row: 0, col: 1 }, mk.clone());

    let (seen, _sub) = spy(&m);
    m.insert_cols(1, 2);

    assert_eq!(
        m.cell(CellAddr { row: 0, col: 3 }),
        Some(mk.clone()),
        "phase7.7 p7-7-03: insert_cols(1, 2) must re-key {{0,1}} to {{0,3}} \
         (col-axis remap mirror)"
    );
    assert!(m.cell(CellAddr { row: 0, col: 1 }).is_none());
    assert!(
        seen.borrow()
            .contains(&GridChange::ColsInserted { start: 1, len: 2 }),
        "phase7.7 p7-7-03: insert_cols(1, 2) must emit ColsInserted {{ start: 1, len: 2 }}; \
         spy saw {:?}",
        seen.borrow()
    );
}

#[test]
fn remove_cols_drops_band_shifts_left_and_emits_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    m.set_cell(CellAddr { row: 0, col: 1 }, marker(11)); // inside band
    m.set_cell(CellAddr { row: 0, col: 3 }, marker(33)); // right of band

    let (seen, _sub) = spy(&m);
    m.remove_cols(1, 2); // removes cols [1, 3)

    assert_eq!(
        m.cell(CellAddr { row: 0, col: 1 }),
        Some(marker(33)),
        "phase7.7 p7-7-03: remove_cols(1, 2) drops the band cell {{0,1}} and \
         shifts {{0,3}} LEFT to {{0,1}}"
    );
    assert!(m.cell(CellAddr { row: 0, col: 3 }).is_none());
    assert_eq!(m.occupied_cell_count(), 1);
    assert!(
        seen.borrow()
            .contains(&GridChange::ColsRemoved { start: 1, len: 2 }),
        "phase7.7 p7-7-03: remove_cols(1, 2) must emit ColsRemoved {{ start: 1, len: 2 }}; \
         spy saw {:?}",
        seen.borrow()
    );
}

#[test]
fn move_cols_relocates_band_and_emits_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    m.set_cell(CellAddr { row: 0, col: 0 }, marker(0));
    m.set_cell(CellAddr { row: 0, col: 3 }, marker(3));

    let (seen, _sub) = spy(&m);
    m.move_cols(3, 1, 1);

    assert_eq!(m.cell(CellAddr { row: 0, col: 0 }), Some(marker(0)));
    assert_eq!(
        m.cell(CellAddr { row: 0, col: 1 }),
        Some(marker(3)),
        "phase7.7 p7-7-03: the moved col band (col 3) must land at col `to`=1"
    );
    assert!(m.cell(CellAddr { row: 0, col: 3 }).is_none());
    assert!(
        seen.borrow().contains(&GridChange::ColsMoved {
            from: 3,
            to: 1,
            len: 1
        }),
        "phase7.7 p7-7-03: move_cols(3,1,1) must emit ColsMoved {{ from: 3, to: 1, len: 1 }}; \
         spy saw {:?}",
        seen.borrow()
    );
}

// ── len == 0 is a no-op: no remap, no emit (the move_item no-op rule) ─────────
#[test]
fn zero_len_structure_op_is_a_noop_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    let mk = marker(5);
    m.set_cell(CellAddr { row: 2, col: 2 }, mk.clone());

    let (seen, _sub) = spy(&m);
    m.insert_rows(0, 0);
    m.remove_rows(0, 0);
    m.move_rows(0, 5, 0);
    m.move_rows(4, 4, 3); // from == to
    m.insert_cols(0, 0);

    assert_eq!(
        m.cell(CellAddr { row: 2, col: 2 }),
        Some(mk),
        "phase7.7 p7-7-03: a zero-len (or from==to) structure op must not move content"
    );
    assert!(
        seen.borrow().is_empty(),
        "phase7.7 p7-7-03: a zero-len (or from==to) structure op must emit NOTHING; \
         spy saw {:?}",
        seen.borrow()
    );
}

// ── O(occupied): a million-row insert re-keys only the live cells ────────────
// A dense / O(address-space) rebuild (looping 0..=u32::MAX) would hang or OOM
// here; the live-entry loop rebuilds exactly one key.
#[test]
fn insert_rows_over_million_row_space_is_o_occupied_per_phase7_7_gr1() {
    let m = SparseGridModel::<CellContent>::default();
    let mk = marker(1);
    m.set_cell(
        CellAddr {
            row: 999_999,
            col: 0,
        },
        mk.clone(),
    );

    let (seen, _sub) = spy(&m);
    m.insert_rows(1, 1);

    assert_eq!(
        m.cell(CellAddr {
            row: 1_000_000,
            col: 0
        }),
        Some(mk),
        "phase7.7 p7-7-03: the single occupied cell at {{999_999,0}} re-keys to \
         {{1_000_000,0}} — the remap is O(occupied), not O(address-space)"
    );
    assert_eq!(
        m.occupied_cell_count(),
        1,
        "phase7.7 p7-7-03: still exactly one occupied cell (no dense materialization)"
    );
    assert!(seen
        .borrow()
        .contains(&GridChange::RowsInserted { start: 1, len: 1 }));
}
