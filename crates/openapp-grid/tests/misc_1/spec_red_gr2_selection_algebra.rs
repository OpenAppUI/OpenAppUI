//! INTENTIONAL RED — Phase 7.7 GR2 grid-engine witness (Selection2D algebra).
//!
//! EXPECTED TO FAIL until phase7.7 p7-7-13a + p7-7-13b (GR2 — the grid engine's
//! SELECTION ALGEBRA: a PURE, widget-independent, GridModel-INDEPENDENT state
//! machine over `Cell { row, col }` whose state is a `Vec<CellRect>` of rect
//! unions + `anchor`/`active`/mode, with the Excel grammar — click / anchor-
//! extend / ctrl-multi-rects / whole row-col-all / keyboard `move_active`). This
//! file is a house **AP#15 SOURCE-PRESENCE** witness: it references NO
//! `openapp-grid` symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it
//! ALWAYS COMPILES; each `#[test]` reads this crate's source and asserts the
//! exact spec'd signature is present. Every test FAILS today because the engine
//! tier does not exist — `crates/openapp-grid/src/engine/selection.rs` is absent
//! (the whole crate is a planning-time scaffold with an empty lib) — and GREENS
//! only when p7-7-13a/b land the real `Selection2D`/`CellRect`/`Cell` types with
//! these signatures.
//!
//! ── Why SOURCE-PRESENCE (not behavioral) at planning time ────────────────────
//! You cannot call a nonexistent symbol in compiling code, so the planning-time
//! observable is signature-presence (memory: feedback_ap15_red_witness_idiom).
//! The BEHAVIORAL acceptance targets the greening cards MUST satisfy — asserted
//! as real selection-set (`&[CellRect]`) + `bool` observables in the execution-
//! phase GREEN tests — are pinned here as prose so the cards cannot green with a
//! signature-only stub. All four are GridModel-INDEPENDENT (pure cell-coordinate
//! algebra), so the GREEN tests construct a `Selection2D` directly and assert the
//! returned rects/booleans with NO model, NO widget, and NO painting:
//!
//!   (a) ANCHOR-EXTEND collapses to ONE normalized rect (p7-7-13a):
//!       `sel.click(Cell{row:2,col:3}); sel.extend_to(Cell{row:5,col:6});`
//!       => `sel.rects()` is exactly ONE `CellRect{ r0:2, c0:3, r1:5, c1:6 }`
//!       (the anchor→active rectangle REPLACES the 1-cell rect — extend does NOT
//!       push a second rect), and it is NORMALIZED (r0≤r1, c0≤c1) even if the
//!       drag runs up/left.
//!   (b) CTRL-MULTI pushes a DISJOINT rect (p7-7-13a):
//!       continuing (a), `sel.add_disjoint(Cell{row:0,col:0});`
//!       => `sel.rects().len() == 2` and the two rects are DISJOINT (the (2,3)-
//!       (5,6) block plus a fresh 1-cell rect at (0,0); anchor moves to (0,0)).
//!   (c) WHOLE-COLUMN is O(1), NOT a million-bit set (p7-7-13a):
//!       on a 1_000_000-row grid, `sel.select_col(4);`
//!       => `sel.rects().len() == 1` AND `sel.contains(Cell{row:999_999,col:4})
//!       == true` — a single whole-axis `CellRect` spanning every row, resolved
//!       in O(1); it must NOT allocate or scan a per-row bitset (the divergence
//!       from the 1D `BitSet`-backed `Selection<I>`, see Gap below).
//!   (d) KEYBOARD move_active GROWS the anchor→active rect (p7-7-13b):
//!       `sel.click(Cell{row:1,col:1}); sel.move_active(CellDirection::Down, true);`
//!       => the anchor→active rect GROWS to `CellRect{ r0:1, c0:1, r1:2, c1:1 }`
//!       (extend=true keeps the anchor at (1,1) and advances `active` to (2,1),
//!       re-deriving the last rect from anchor→active — NOT a collapse-then-move).
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The engine tier does not exist anywhere in the tree; the selection algebra
//! must be built new in this crate's `engine` module as
//! `crates/openapp-grid/src/engine/selection.rs`. It is the deliberate
//! DIVERGENCE from the existing 1D selection, which cannot express cell rects or
//! whole-column selection at scale:
//!   • crates/openapp-model/src/selection.rs:64 — `pub struct Selection<I>` is
//!     `BitSet`-backed (`selected: BitSet`, :68), POSITION-indexed and SINGLE-
//!     AXIS; its `click`/`modifier_click`/`shift_click` (`:152`/`:173`/`:196`)
//!     operate on a `usize` position, so a whole-column selection over a million
//!     rows would require a million-bit set — it cannot express a `CellRect` nor
//!     an O(1) whole-axis span. `Selection2D` keeps `Selection<I>`'s PURE-VALUE
//!     discipline (no `Signal`, no `Change`, no subscription — selection.rs:4-16)
//!     but replaces the dense bitset with rect unions over 2D `Cell` coordinates.
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! `src/engine/selection.rs` is absent, so `Selection2D`, `CellRect`, `Cell`,
//! `CellDirection`, and the `click`/`extend_to`/`add_disjoint`/`select_row`/
//! `select_col`/`select_all`/`move_active`/`contains`/`rects` surface — with the
//! signatures asserted below — are not present in source. The reads resolve to
//! empty strings and each `assert!(...contains(sig))` fails at the genuine
//! downstream assertion (signature absent), NOT a compile/setup/proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7-13a/b green this, reverting that wiring (deleting
//! `engine/selection.rs` or any of its spec'd signatures) MUST re-RED every test
//! here. The behavioral execution tests (a)–(d) must likewise re-RED if the
//! rect-union / anchor-extend / whole-axis / `move_active` logic is reverted to a
//! stub (e.g. an anchor-extend that pushes instead of replacing, a `select_col`
//! that materializes a per-row set, or a `move_active(_, true)` that collapses).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR2's selection algebra on the phase7.7 branch — green it
//! ONLY by landing the p7-7-13a/b production wiring. (See
//! docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR2 (p7-7-13a/b).

use std::path::Path;

/// Reads a source file relative to this crate's manifest dir
/// (`crates/openapp-grid`). Returns the EMPTY string when the file is absent —
/// so a missing engine module is reported by the genuine downstream
/// signature-presence assertion (`… must be present, but it is absent`), NOT by
/// a panic on a read error (which would be a setup-error proxy, forbidden).
fn read_crate_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing crate source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//` line comments
/// first, so a signature match is (a) robust to formatting/line-wrapping and
/// (b) cannot false-green on the literal signature appearing inside a doc- or
/// line-comment (the "comment-match" critique). Block comments are not stripped;
/// the asserted signatures below are distinctive param lists unlikely to recur
/// verbatim in prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const SELECTION_RS: &str = "src/engine/selection.rs";

// ════════════════════════════════════════════════════════════════════════════
// Cell + CellRect — the coordinate + rect-union value types the algebra is built
// on. `CellRect { r0, c0, r1, c1 }` is the normalized selection rectangle that
// replaces the 1D `BitSet` membership (openapp-model/selection.rs:68). GREENS on
// p7-7-13a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_type_has_row_and_col() {
    // Audit A36 re-point: the coordinate the pure algebra addresses is
    // openapp-model's ONE cell address, `CellAddr { row: u32, col: u32 }` (the
    // engine declared its own `usize` `Cell` before; a second cell address).
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("use openapp_model::{CellAddr, CellRect};"),
        "GR2/p7-7-13a + A36: {SELECTION_RS} must address cells with openapp-model's \
         `CellAddr` (the one cell address), but it does not import it."
    );
    assert!(
        !norm.contains("struct Cell "),
        "A36: {SELECTION_RS} declares a second cell-address `struct Cell` again."
    );
}

#[test]
fn cell_rect_type_has_r0_c0_r1_c1() {
    // Card `w7-11` re-point: the engine's state is a `Vec<CellRect>` of
    // openapp-model's ONE cell rectangle (it declared its own `usize` copy with
    // a `usize::MAX` whole-axis corner); the open far edge is `None`.
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("use openapp_model::{CellAddr, CellRect};")
            && !norm.contains("struct CellRect"),
        "GR2/w7-11: {SELECTION_RS} must use openapp-model's `CellRect` (the one \
         cell rectangle), not declare its own."
    );
    let model = normalize_code(&read_crate_source_or_empty("../openapp-model/src/grid.rs"));
    for field in [
        "pub r0: u32",
        "pub c0: u32",
        "pub r1: Option<u32>",
        "pub c1: Option<u32>",
    ] {
        assert!(
            model.contains(field),
            "GR2/w7-11: openapp-model's `CellRect` must carry `{field}` (inclusive \
             corners; a `None` far edge is open). Absent."
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Selection2D — the pure state machine. Zero GridModel dependency, zero Signal:
// mirrors Selection<I>'s pure-value discipline (openapp-model/selection.rs:4-16)
// but over 2D rect unions. GREENS on p7-7-13a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn selection2d_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("struct Selection2D"),
        "GR2/p7-7-13a: `Selection2D` must be declared in {SELECTION_RS} (the \
         pure, widget-independent selection state machine), but no \
         `struct Selection2D` is present."
    );
}

// ── Mouse grammar (p7-7-13a) ────────────────────────────────────────────────

#[test]
fn selection2d_click_replaces_with_one_cell_rect() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn click(&mut self, cell: CellAddr)"),
        "GR2/p7-7-13a: `Selection2D::click(&mut self, cell: CellAddr)` must exist in \
         {SELECTION_RS} — REPLACES the selection with a 1-cell rect (sets \
         anchor+active). Absent. (Behavioral: after click((2,3)) the sole rect \
         is CellRect{{2,3,2,3}}.)"
    );
}

#[test]
fn selection2d_extend_to_anchor_extends() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn extend_to(&mut self, cell: CellAddr)"),
        "GR2/p7-7-13a: `Selection2D::extend_to(&mut self, cell: CellAddr)` must exist \
         in {SELECTION_RS} — REPLACES the last rect with the anchor→cell \
         rectangle (shift-click / anchor-extend). Absent. (Behavioral target (a): \
         click((2,3)); extend_to((5,6)) => rects() is ONE normalized \
         CellRect{{2,3,5,6}}.)"
    );
}

#[test]
fn selection2d_add_disjoint_pushes_rect() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn add_disjoint(&mut self, cell: CellAddr)"),
        "GR2/p7-7-13a: `Selection2D::add_disjoint(&mut self, cell: CellAddr)` must \
         exist in {SELECTION_RS} — PUSHES a disjoint 1-cell rect (ctrl-click / \
         ctrl-multi-rects; anchor moves). Absent. (Behavioral target (b): after \
         (a), add_disjoint((0,0)) => rects().len()==2, disjoint.)"
    );
}

// ── Whole-axis grammar — O(1), NOT a bitset (p7-7-13a) ──────────────────────

#[test]
fn selection2d_select_row_whole_axis() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn select_row(&mut self, row: u32)"),
        "GR2/p7-7-13a: `Selection2D::select_row(&mut self, row: u32)` must \
         exist in {SELECTION_RS} — pushes a WHOLE-ROW rect (O(1), a single \
         axis-spanning CellRect, NOT a per-col bitset). Absent."
    );
}

#[test]
fn selection2d_select_col_whole_axis() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn select_col(&mut self, col: u32)"),
        "GR2/p7-7-13a: `Selection2D::select_col(&mut self, col: u32)` must \
         exist in {SELECTION_RS} — pushes a WHOLE-COLUMN rect (O(1), NOT a \
         per-row bitset). Absent. (Behavioral target (c): on a 1_000_000-row \
         grid, select_col(4) => rects().len()==1 AND contains((999_999,4))==true.)"
    );
}

#[test]
fn selection2d_select_all() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn select_all(&mut self)"),
        "GR2/p7-7-13a: `Selection2D::select_all(&mut self)` must exist in \
         {SELECTION_RS} — enters All mode (whole-grid selection, O(1)). Absent."
    );
}

// ── Keyboard grammar (p7-7-13b) ─────────────────────────────────────────────

#[test]
fn direction_enum_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("enum CellDirection"),
        "GR2/p7-7-13b: `CellDirection` must be declared in {SELECTION_RS} (the \
         keyboard move axis for `move_active`), but no `enum CellDirection` is \
         present."
    );
    assert!(
        norm.contains("Down"),
        "GR2/p7-7-13b: `CellDirection` must have a `Down` variant in {SELECTION_RS} \
         (behavioral target (d) moves active Down). Absent."
    );
}

#[test]
fn selection2d_move_active_grows_or_collapses() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn move_active(&mut self, dir: CellDirection, extend: bool)"),
        "GR2/p7-7-13b: `Selection2D::move_active(&mut self, dir: CellDirection, \
         extend: bool)` must exist in {SELECTION_RS} — the keyboard anchor/extend \
         grammar: extend=false collapses-then-moves; extend=true GROWS the \
         anchor→active rect. Absent. (Behavioral target (d): click((1,1)); \
         move_active(Down, true) grows the anchor→active rect to \
         CellRect{{1,1,2,1}}.)"
    );
}

// ── Queries — the real observables the behavioral GREEN tests assert on ──────

#[test]
fn selection2d_contains_query() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn contains(&self, cell: CellAddr) -> bool"),
        "GR2/p7-7-13a: `Selection2D::contains(&self, cell: CellAddr) -> bool` must \
         exist in {SELECTION_RS} — O(rects) membership over the rect unions (the \
         whole-column O(1) proof queries this: contains((999_999,4))==true). \
         Absent."
    );
}

#[test]
fn selection2d_rects_query() {
    let norm = normalize_code(&read_crate_source_or_empty(SELECTION_RS));
    assert!(
        norm.contains("fn rects(&self) -> &[CellRect]"),
        "GR2/p7-7-13a: `Selection2D::rects(&self) -> &[CellRect]` must exist in \
         {SELECTION_RS} — the real selection-set observable every behavioral \
         target asserts against (rects().len(), the normalized corners). Absent."
    );
}
