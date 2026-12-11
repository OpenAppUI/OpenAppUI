//! ══════════════════════════════════════════════════════════════════════════
//! ✅ LANDED — REGRESSION GATE. GREEN as of phase7.7 p7-7-28 (GR5 DocTable).
//!    Deferred-authoring RESOLVED: phase8 (inline run-content embeds) has landed
//!    and the behavioral legs are authored in-file. Authored INTENTIONAL RED at
//!    planning time; greened by production wiring, NEVER by editing assertions.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR5 — DocTable: the doc-tier consumer of the grid substrate
//! (`docs/build/phase7.7/ENTRIES.md` §GR5). A table BLOCK in `RichDocModel`
//! hosting a GR1 `GridModel` of styled-paragraph cells: content-sized rows laid
//! out via `DocLayoutIndex` within the doc wrap width, inline cell editing
//! through GR3, cell-vs-text selection modes, structure ops surfaced
//! (insert/delete row/col, col resize), and find / spellcheck / a11y flat-offset
//! conventions threaded THROUGH the cells in ROW-MAJOR order.
//!
//! ── DEFERRED-AUTHORING — why this is a SURFACE pin, not the behavioral witness ─
//! The entry's own escrow clause (§GR5, verbatim): "if planning-time witnesses
//! cannot land without touching phase8's blast files, mark them
//! deferred-authoring with the exact file list and rationale (the council checks
//! this honestly)." That condition holds here, exactly:
//!
//!   The two band-aid-immune BEHAVIORAL observables the entry mandates —
//!     (a) a doc find for a term present in row1/col1 and row2/col0 enumerating
//!         its match ranges ROW-MAJOR with (row,col)-keyed flat offsets, and
//!     (b) `insert_row` via the surfaced structure op emitting a real
//!         `AxRole::Row` node with grid/cell children carrying
//!         position_in_set / size_of_set from the a11y per-item machinery
//!   — both require CALLING production symbols that do not exist yet and that
//!   live in phase8's ACTIVELY-OWNED blast files. A behavioral witness written
//!   now would be a COMPILE error (a non-right-reason RED — the guide forbids
//!   it), and a source-presence pin against those files' find/a11y INTERNALS
//!   would couple to source phase8 is actively rewriting (spurious flips).
//!
//!   Therefore the band-aid-immune behavioral witnesses (real find ranges + real
//!   emitted AX node, driving `RichDocModel::insert_row` and the `rich_doc_area`
//!   doc-find + a11y-publish paths through DocTable cells) are AUTHORED IN THE
//!   GR5 EXECUTION PHASE, against the POST-phase8 tree, when those symbols exist.
//!   THIS file holds the acceptance gate in the interim by pinning the GR5
//!   MODEL/LAYOUT-tier SURFACE the behavioral observables are built on, via the
//!   AP#15 source-presence idiom — READ-ONLY, modifying no phase8 file.
//!
//! ── phase8 blast files (the exact list; §GR5 / ENTRIES.md line 50-52) ────────
//! phase8 (branch `phase8-inline-embeds`) — LANDED here (the `inline_object.rs`
//! landing marker is now present) — owns:
//!     crates/openapp-text/src/styled_string.rs
//!     crates/openapp-text/src/styled_model.rs
//!     crates/openapp-text/src/rich_doc.rs      ← GR5 adds DocBlock::Table here
//!     crates/openapp-text/src/layout.rs
//!     crates/openapp-text/src/inline_object.rs (absent until phase8 lands)
//!     crates/openapp-widgets/src/rich_doc_area.rs ← GR5 threads find + a11y here
//! This witness NEVER modifies any of them. It READS ONLY the openapp-text
//! MODEL/LAYOUT tier (`rich_doc.rs`, `doc_layout.rs`) as test data, and asserts
//! GR5-owned markers phase8's inline-embed work will NOT introduce (phase8 adds
//! inline run embeds; it does not add a table BLOCK kind) — so the coupling is
//! read-only AND churn-stable. It deliberately does NOT read the widget-tier
//! `rich_doc_area.rs` (phase8's hottest file), whose find/a11y wiring is pinned
//! behaviorally in the GR5 execution phase instead.
//!
//! ── Upstream card dependencies (LANDED before GR5 execution) ─────────────────
//!   • p7-7-25..27 — GR1 GridModel / GR2 engine+selection / GR3 edit lifecycle
//!     (openapp-grid + openapp-model; the DocTable's cells ARE a GR1 `GridModel`,
//!     edited via GR3). Landed on THIS branch.
//!   • phase8 — inline run-content embeds; LANDED and handed off ownership of
//!     `rich_doc.rs` + `rich_doc_area.rs`, which p7-7-28 then edited.
//!
//! ── What this file pins (GR5 model/layout SURFACE — source-presence) ─────────
//! In `crates/openapp-text/src/rich_doc.rs` (model tier):
//!   • `struct DocTable` — the table block payload wrapping a GR1 `GridModel<…>`
//!     of styled-paragraph cells (the row-major container the find enumerates).
//!   • `DocBlock::Table(DocTable)` — the arm added (p7-7-25) to the formerly
//!     closed Paragraph / Rule / Embed enum (rich_doc.rs:284) — the doc BLOCK kind.
//!   • `RichDocModel` structure ops — `insert_table_block`, `insert_row`,
//!     `delete_col`, `resize_col` (the surfaced ops; `insert_row` is observable
//!     (b)'s driver), added by p7-7-25 alongside the pre-existing
//!     `insert_rule_after` / `insert_embed_after`.
//! In `crates/openapp-text/src/doc_layout.rs` (layout tier):
//!   • `BlockLayoutKind::Table` — the block-layout kind (doc_layout.rs:167) that
//!     resolves column widths across the doc wrap width and sets the block row
//!     height = Σ content-sized cell-grid row heights. It is the geometry
//!     precondition for BOTH the find hit-rects and the AX cell bounds.
//!
//! ── Why the surface legs were RED at planning time (now GREEN) ──────────────
//! This file references NO crate symbols — only `std::fs` + `CARGO_MANIFEST_DIR`
//! — so it ALWAYS COMPILES. At planning time `rich_doc.rs` had NO `Table` token
//! and `RichDocModel` none of the four structure ops; `doc_layout.rs`'s
//! `BlockLayoutKind` had no `Table` arm — each gap `#[test]` read the real source
//! and failed at a runtime `assert!("… must be present, but it is absent")`.
//! p7-7-28 (post-phase8) landed all of it, so the surface legs are GREEN. The
//! three PRECONDITION tests (enum DocBlock / struct RichDocModel / enum
//! BlockLayoutKind exist) still pass — proving the reads resolve and scoping any
//! future RED precisely to a GR5 regression, not a mis-path.
//!
//! ── The SURFACE legs are not band-aid-immune (by design) — the behavioral
//!    module below IS ──────────────────────────────────────────────────────────
//! A signature-only stub (`struct DocTable;` + `fn insert_row(&self) {}`) greens
//! the surface legs — as with the GR3 `spec_red_gr3_edit_controller_surface`
//! sibling. That is intentional: they pin the PUBLIC-SURFACE SHAPE GR5 presents.
//! The genuine band-aid-immune BEHAVIOR — real row-major (row,col)-keyed find
//! ranges and a real emitted `AxRole::Row` node with position_in_set/size_of_set
//! — is pinned by the behavioral module below (`mod behavioral`), authored in-file
//! against the post-phase8 tree and GREEN, which a stub cannot green. The grid AX
//! vocabulary those emit (`AxRole::Grid/Row/Cell`) is separately pinned by
//! `crates/openapp-a11y/tests/misc/spec_red_gr3_grid_ax_roles.rs` (GR3-e).
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! GR5 (post-phase8) landed `DocBlock::Table` + `DocTable` + the four
//! `RichDocModel` structure ops + `BlockLayoutKind::Table`, greening this.
//! Reverting ANY of that wiring re-REDs the corresponding assertion — the source
//! substrings vanish (and dropping the `Table` arm also hard-fails the crate's
//! own `DocBlock` `match` exhaustiveness, so an arm cannot outlive the variant).
//! The behavioral module carries its own runtime revert-replay.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its GREEN status is the executable
//! acceptance gate for the GR5 DocTable structure/find/a11y surface + behavior on
//! the `phase7.7-grid-plan` branch — it is KEPT as a standing regression gate.
//! Any future RED means the p7-7-28 production wiring (or its post-phase8
//! behavioral contract) regressed — fix the production code, not the test.
//! (See docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR5 (p7-7-28); the
//! behavioral legs were authored post-phase8 and are now GREEN.
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence harness (references NO crate symbols → always COMPILES) ──
//
// This witness lives in `openapp-widgets` (the doc-tier host crate) but READS
// the openapp-text MODEL/LAYOUT tier via paths relative to THIS crate's manifest
// dir (`crates/openapp-widgets`): the sibling text crate is `../openapp-text`.
// It links against neither — it only reads the `.rs` files off disk, never
// modifying them — so it compiles today and does not touch phase8's edits.

use crate::rda_source;
use std::path::Path;

/// `crates/openapp-text/src/rich_doc.rs` — the GR5 model-tier home (phase8 owns
/// it; this witness READS ONLY, never writes).
const RICH_DOC_RS: &str = "../openapp-text/src/rich_doc.rs";
/// `crates/openapp-text/src/doc_layout.rs` — the GR5 layout-tier home.
const DOC_LAYOUT_RS: &str = "../openapp-text/src/doc_layout.rs";

/// Read a source file (relative to `crates/openapp-widgets`), returning the
/// EMPTY string when absent — so a missing file is reported by the genuine
/// downstream presence assertion, NOT by a panic on a read error (a setup-error
/// proxy, forbidden). A genuine read error on a file that DOES exist still
/// panics loudly (a real setup fault, not the RED being measured).
fn read_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        rda_source::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (incl. `///` and `//!`) FIRST, so a match is (a) robust to
/// formatting/line-wrapping and (b) cannot false-green on the literal appearing
/// inside a doc- or line-comment (the "comment-match" critique). There are no
/// `://`-bearing string literals in the enum/impl code regions scanned, so
/// first-`//` cutting is safe here.
fn read_code_normalized(relative_path: &str) -> String {
    xtask::walk::lex(&read_source_or_empty(relative_path))
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// ════════════════════════════════════════════════════════════════════════════
// PRECONDITIONS — these PASS today. They prove the reads resolve to real source
// (correct paths, correct crate) so the RED gap assertions below fail for the
// genuine absence of GR5, not a mis-path returning the empty string.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn precondition_rich_doc_model_and_block_enum_present() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("enum DocBlock"),
        "PRECONDITION: `enum DocBlock` must be present in {RICH_DOC_RS} (the closed \
         block-kind enum GR5 widens with a Table arm). If this fails the read path \
         is wrong, not the GR5 gap."
    );
    assert!(
        rich_doc.contains("struct RichDocModel"),
        "PRECONDITION: `struct RichDocModel` must be present in {RICH_DOC_RS} (the \
         model tier GR5 hangs the structure ops off). If this fails the read path \
         is wrong, not the GR5 gap."
    );
}

#[test]
fn precondition_block_layout_kind_enum_present() {
    let doc_layout = read_code_normalized(DOC_LAYOUT_RS);
    assert!(
        doc_layout.contains("enum BlockLayoutKind"),
        "PRECONDITION: `enum BlockLayoutKind` must be present in {DOC_LAYOUT_RS} \
         (the per-block layout-kind enum GR5 widens with a Table arm). If this \
         fails the read path is wrong, not the GR5 gap."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR5 model tier (rich_doc.rs) — GREEN via p7-7-28 (post-phase8).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn doc_table_struct_present() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("struct DocTable"),
        "GR5 (phase7.7 p7-7-28): `struct DocTable` must be present in {RICH_DOC_RS} \
         — the table block payload wrapping a GR1 `GridModel` of styled-paragraph \
         cells (the row-major container the doc find enumerates and the a11y grid \
         emits over). Absent today (no `Table` token anywhere in rich_doc.rs). \
         DEFERRED-AUTHORING: greens only after phase8 lands + GR5 executes."
    );
}

#[test]
fn doc_block_table_variant_present() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("Table(DocTable)"),
        "GR5 (phase7.7 p7-7-28): the `DocBlock::Table(DocTable)` arm must be added \
         to the (today closed Paragraph/Rule/Embed) `enum DocBlock` at \
         {RICH_DOC_RS}:284 — the doc BLOCK kind that hosts the grid. Absent. \
         (Observables (a) row-major find + (b) AX Row emission both require a table \
         block to exist.)"
    );
}

#[test]
fn doc_table_wraps_gr1_grid_model() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("GridModel<"),
        "GR5 (phase7.7 p7-7-28): `DocTable` must compose a GR1 `GridModel<…>` of \
         styled-paragraph cells in {RICH_DOC_RS} — the 2D cell store whose \
         row-major traversal the doc find flat-offsets over and whose rows/cells \
         the a11y grid/row/cell nodes mirror. Absent (no GridModel referenced in \
         rich_doc.rs). Precondition: GR1 (card p7-7-25) lands `GridModel`."
    );
}

#[test]
fn rich_doc_model_insert_table_block_op_present() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("fn insert_table_block("),
        "GR5 (phase7.7 p7-7-28): `RichDocModel::insert_table_block(…)` must be \
         present in {RICH_DOC_RS} — the surfaced structure op that inserts a \
         Table block (bumping the block version so the doc-tier damage discipline \
         reflows only the table's row). Today RichDocModel (rich_doc.rs:392) \
         surfaces only insert_rule_after / insert_embed_after. Absent."
    );
}

#[test]
fn rich_doc_model_insert_row_op_present() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("fn insert_row("),
        "GR5 (phase7.7 p7-7-28): `RichDocModel::insert_row(…)` must be present in \
         {RICH_DOC_RS} — the surfaced structure op that observable (b) drives: \
         inserting a row must emit an added `AxRole::Row` node with grid/cell \
         children carrying position_in_set/size_of_set. Absent. (Behavioral \
         acceptance is the DEFERRED post-phase8 execution-phase witness.)"
    );
}

#[test]
fn rich_doc_model_delete_col_and_resize_col_ops_present() {
    let rich_doc = read_code_normalized(RICH_DOC_RS);
    assert!(
        rich_doc.contains("fn delete_col("),
        "GR5 (phase7.7 p7-7-28): `RichDocModel::delete_col(…)` must be present in \
         {RICH_DOC_RS} — a surfaced table structure op (ENTRIES §GR5: \
         insert/delete row/col, col resize). Absent."
    );
    assert!(
        rich_doc.contains("fn resize_col("),
        "GR5 (phase7.7 p7-7-28): `RichDocModel::resize_col(…)` must be present in \
         {RICH_DOC_RS} — the surfaced col-resize structure op (ENTRIES §GR5). \
         Resolving column widths across the doc wrap width is the geometry the \
         find hit-rects + AX cell bounds depend on. Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR5 layout tier (doc_layout.rs) — GREEN via p7-7-28.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn block_layout_kind_table_variant_present() {
    let doc_layout = read_code_normalized(DOC_LAYOUT_RS);
    assert!(
        doc_layout.contains("Table"),
        "GR5 (phase7.7 p7-7-28): `BlockLayoutKind` at {DOC_LAYOUT_RS}:167 must gain \
         a `Table` arm — the block-layout kind that resolves column widths across \
         the doc wrap width (GR2 prefix-sum col metadata) and sets the block row \
         height = Σ content-sized cell-grid row heights (each cell measured as a \
         LaidOutParagraph at its resolved column width). It is the geometry \
         precondition for BOTH the row-major find hit-rects AND the AX cell \
         bounds. Absent (no `Table` token in doc_layout.rs)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR5 BEHAVIORAL LEGS (p7-7-28 execution phase, D11) — the band-aid-immune
// contract the banner pins. Authored RED-FIRST against the post-phase8 tree,
// greened by the production wiring (row-major `full_text` cell enumeration +
// `cell_caret_at_flat` inverse; the surfaced structure ops + grid/row/cell AX
// emission). These drive a REAL `RichDocArea` hosting a `DocBlock::Table`
// through a `HeadlessHarness` and assert REAL observables — ordered
// `(row,col)`-keyed find match ranges + a real emitted `AxRole::Row` node with
// `position_in_set`/`size_of_set` stamps — NOT a "found" bool or a callback bit.
// ════════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod behavioral {

    use openapp_widget::Styled as _;

    use openapp_geo::{Point, Size, WidgetId};
    use openapp_model::CellAddr;
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
    use openapp_text::{CellCaret, DocCaret, RichDocModel, RichStyle, StyledParagraphCell};
    use openapp_widget::{AxRole, FindOptions, Findable, WidgetApp};
    use openapp_widgets::{rich_doc_area_shared, RichDocArea};

    const WIN: Size = Size {
        width: 700.0,
        height: 500.0,
    };
    /// `RichDocModel::new` seeds one paragraph (block 0), `insert_table_block`
    /// splices the table (block 1) + a trailing paragraph (block 2).
    const TABLE_BLOCK: usize = 1;

    /// A model with a `rows`×`cols` `DocBlock::Table` at block 1.
    fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
        let mut m = RichDocModel::new();
        m.insert_table_block(DocCaret::start(), rows, cols);
        openapp_text::SharedRichDocModel::new(m)
    }

    /// Seed table cell `(row, col)`'s stored styled-paragraph text through the
    /// K4 write door [`RichDocModel::set_table_cell`].
    fn seed_cell(model: &openapp_text::SharedRichDocModel, row: u32, col: u32, text: &str) {
        assert!(model.borrow_mut().set_table_cell(
            TABLE_BLOCK,
            CellAddr::new(row, col),
            StyledParagraphCell::with_text(text, RichStyle::default()),
        ));
    }

    fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
        let app = WidgetApp::new(move || {
            let area = rich_doc_area_shared(model.clone()).font_size(16.0);
            WidgetApp::root(area)
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let root = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .root()
            .expect("root set");
        (h, root)
    }

    fn with_area<R>(
        h: &HeadlessHarness<WidgetApp>,
        root: WidgetId,
        f: impl FnOnce(&RichDocArea) -> R,
    ) -> R {
        let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .expect("root is a RichDocArea");
        f(area)
    }

    // ── Leg (a): ROW-MAJOR find through table cells ─────────────────────────
    //
    // A ⌘F find for a term present in `row1/col1` and `row2/col0` enumerates its
    // match ranges ROW-MAJOR, and each match's flat offset resolves — via the
    // extended `flat_to_cell_caret` — to its `(row, col)`-keyed cell caret,
    // contiguous with the surrounding blocks' offsets (no new offset space).
    #[test]
    fn find_enumerates_table_cells_row_major_with_cell_caret_keys() {
        let model = model_with_table(3, 2);
        seed_cell(&model, 1, 1, "needle");
        seed_cell(&model, 2, 0, "needle");
        let (h, root) = harness(model.clone());

        // The REAL find pipeline: plaintext = `full_text` (now including cell
        // text row-major); `find_in` returns byte ranges in document order.
        let matches = with_area(&h, root, |a| {
            Findable::find(a, "needle", FindOptions::default())
        });
        assert_eq!(
            matches.len(),
            2,
            "the two cell occurrences must both appear in the flattened find snapshot \
             (row-major `full_text` cell enumeration); got {}",
            matches.len()
        );

        let offsets: Vec<usize> = matches
            .iter()
            .map(|m| m.byte_range().expect("byte anchor").start)
            .collect();
        assert!(
            offsets[0] < offsets[1],
            "row-major: the (1,1) hit's flat offset must PRECEDE the (2,0) hit's \
             (got {offsets:?})"
        );

        let carets: Vec<CellCaret> = offsets
            .iter()
            .map(|&off| {
                with_area(&h, root, |a| a.flat_to_cell_caret(off))
                    .expect("a table-cell match offset must resolve to a CellCaret")
            })
            .collect();
        assert_eq!(
            (carets[0].block, carets[0].row, carets[0].col),
            (TABLE_BLOCK, 1, 1),
            "first (row-major) match keys to cell (1,1) of the table block, got {:?}",
            carets[0]
        );
        assert_eq!(
            (carets[1].block, carets[1].row, carets[1].col),
            (TABLE_BLOCK, 2, 0),
            "second match keys to cell (2,0), got {:?}",
            carets[1]
        );
    }

    /// A find offset in a PARAGRAPH after the table still resolves to a
    /// paragraph (NOT a cell) — the cell resolver is scoped to table spans, and
    /// the flat-offset accounting stays contiguous across the table.
    #[test]
    fn find_after_table_still_resolves_to_paragraph_not_cell() {
        let model = model_with_table(2, 2);
        seed_cell(&model, 0, 0, "alpha");
        // Trailing paragraph (block 2) carries the term too.
        model.borrow_mut().insert_text(
            DocCaret {
                block: 2,
                pos: openapp_text::BytePos(0),
            },
            "beta",
        );
        let (h, root) = harness(model.clone());

        let matches = with_area(&h, root, |a| {
            Findable::find(a, "beta", FindOptions::default())
        });
        assert_eq!(matches.len(), 1, "one paragraph match");
        let off = matches[0].byte_range().unwrap().start;
        assert!(
            with_area(&h, root, |a| a.flat_to_cell_caret(off)).is_none(),
            "a paragraph-after-table match must NOT resolve to a cell caret"
        );
    }

    /// Leg (a) step 4 — the CURRENT-match band resolves INSIDE the cell rect
    /// (p7-7-26 geometry), not clamped to the table-boundary paragraph. A find
    /// whose match lands in a table cell sets the CELL band keyed `(block, row,
    /// col, lo, hi)`; the paint branch fills the cell-local `lo..hi` selection
    /// rects offset by the cell origin (asserted structurally here — the paint
    /// reuses the proven paragraph-band `selection_rects` layering).
    #[test]
    fn find_current_match_band_resolves_inside_the_cell_not_the_boundary() {
        let model = model_with_table(3, 2);
        seed_cell(&model, 1, 1, "needle");
        let (h, root) = harness(model.clone());

        let mut matches = with_area(&h, root, |a| {
            Findable::find(a, "needle", FindOptions::default())
        });
        assert_eq!(matches.len(), 1, "one cell match");
        let m = matches.pop().unwrap();
        with_area(&h, root, |a| Findable::highlight_match(a, m));

        let band = with_area(&h, root, |a| a.find_cell_band_for_test())
            .expect("a table-cell match sets the CELL band (not the paragraph band)");
        assert_eq!(
            (band.0, band.1, band.2),
            (TABLE_BLOCK, 1, 1),
            "the current-match band resolves to cell (1,1), got {band:?}"
        );
        assert_eq!(
            (band.3, band.4),
            (0, "needle".len()),
            "the band covers the matched cell-local byte range [0, 6)"
        );
    }

    // ── Leg (b): surfaced structure op + grid/row/cell AX emission ──────────
    fn table_ax(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> openapp_a11y::AxGrid {
        with_area(h, root, |a| {
            a.table_accessibility(a.handle().block_id_for_test(TABLE_BLOCK))
        })
        .expect("table AX subtree")
    }

    #[test]
    fn insert_row_via_surfaced_op_emits_ax_row_with_stamped_cells() {
        let model = model_with_table(2, 2);
        seed_cell(&model, 0, 0, "a");
        seed_cell(&model, 1, 1, "b");
        let (mut h, root) = harness(model.clone());

        let ax0 = table_ax(&h, root);
        assert_eq!(ax0.grid.role, AxRole::Grid, "container is an AxRole::Grid");
        assert_eq!(
            ax0.grid.state.size_of_set,
            Some(2),
            "grid size_of_set = row count"
        );
        assert_eq!(ax0.rows.len(), 2, "one AxRole::Row per grid row");
        for (r, row_ax) in ax0.rows.iter().enumerate() {
            assert_eq!(row_ax.row.role, AxRole::Row);
            assert_eq!(
                row_ax.row.state.position_in_set,
                Some(r + 1),
                "row position_in_set = row + 1"
            );
            assert_eq!(row_ax.row.state.size_of_set, Some(2));
            assert_eq!(row_ax.cells.total, 2, "row cells total = col count");
            assert_eq!(row_ax.cells.items.len(), 2);
            for (c, item) in row_ax.cells.items.iter().enumerate() {
                assert_eq!(item.node.role, AxRole::Cell, "each cell is AxRole::Cell");
                assert_eq!(item.node.state.row_index, Some(r), "cell carries row_index");
                assert_eq!(item.node.state.col_index, Some(c), "cell carries col_index");
                assert_eq!(item.node.state.position_in_set, Some(c + 1));
                assert_eq!(item.node.state.size_of_set, Some(2));
                assert_eq!(item.position, c, "AxItem.position drives the publish stamp");
            }
        }

        // Surfaced structure op → RichDocModel::insert_row (version bump →
        // republish). Insert a row at index 1.
        with_area(&h, root, |a| {
            a.handle()
                .insert_table_row(a.handle().block_id_for_test(TABLE_BLOCK), 1)
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let ax1 = table_ax(&h, root);
        assert_eq!(
            ax1.rows.len(),
            3,
            "insert_row via the surfaced op emitted a NEW AxRole::Row node"
        );
        assert_eq!(
            ax1.grid.state.size_of_set,
            Some(3),
            "grid size_of_set reflects the new row count"
        );
        assert_eq!(
            ax1.rows[2].row.state.size_of_set,
            Some(3),
            "every row's size_of_set reflects the new count"
        );
        for item in &ax1.rows[2].cells.items {
            assert_eq!(item.node.role, AxRole::Cell);
            assert_eq!(
                item.node.state.size_of_set,
                Some(2),
                "column cardinality is unchanged by a row insert"
            );
        }
    }

    // ── Leg (b) — band-aid-immune: read the REAL PUBLISHED accesskit tree ────
    //
    // The card's binding contract for observable (b) is "a real emitted AX node
    // structure read from the PUBLISHED TREE, NOT a callback or a return value".
    // `table_accessibility` (asserted above) is the SSOT builder; THIS test
    // proves the widget actually EMITS that subtree into the live AccessKit
    // tree via the `Widget::accessibility_grids` publish hook — so a VoiceOver /
    // AccessKit user gets real Grid → Row → Cell navigation. A stub that built
    // `DocTableAx` but wired no publish hook (the pre-fix state) fails here: the
    // published tree would carry only the lone `MultilineTextField` node.

    /// Every `accesskit::Node` of a given role in the freshly-published FULL
    /// activation tree, in emission order.
    fn published_nodes_with_role(
        h: &HeadlessHarness<WidgetApp>,
        role: accesskit::Role,
    ) -> Vec<accesskit::Node> {
        let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        runtime
            .publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .into_iter()
            .filter(|(_, n)| n.role() == role)
            .map(|(_, n)| n)
            .collect()
    }

    #[test]
    fn published_ax_tree_carries_live_grid_row_cell_nodes() {
        let model = model_with_table(2, 3);
        seed_cell(&model, 0, 0, "a");
        seed_cell(&model, 1, 2, "b");
        let (mut h, root) = harness(model.clone());
        let _ = root;

        // The published tree must carry EXACTLY one Grid, two Rows, and six
        // Cells (2×3) — the DocTable emitted as live synthetic descendants, not
        // a return value the tree never saw.
        assert_eq!(
            published_nodes_with_role(&h, accesskit::Role::Grid).len(),
            1,
            "the published AX tree carries a live AxRole::Grid container node"
        );
        assert_eq!(
            published_nodes_with_role(&h, accesskit::Role::Row).len(),
            2,
            "the published AX tree carries one live Row node per grid row"
        );
        let cells = published_nodes_with_role(&h, accesskit::Role::Cell);
        assert_eq!(cells.len(), 6, "one live Cell node per grid cell (2×3)");

        // Each published Cell carries its geometry + set-membership stamps,
        // read back off the REAL translated accesskit node (not a mirror).
        for cell in &cells {
            assert!(
                cell.row_index().is_some() && cell.column_index().is_some(),
                "every published cell carries row_index/col_index"
            );
            assert_eq!(
                cell.size_of_set(),
                Some(3),
                "each published cell announces the column cardinality"
            );
        }
        // The cell at (1,2) must be present with its exact indices.
        assert!(
            cells
                .iter()
                .any(|c| c.row_index() == Some(1) && c.column_index() == Some(2)),
            "the (1,2) cell is a real published node with its (row,col) geometry"
        );

        // Surfaced structure op → the LIVE published tree gains a new Row +
        // its cells (observable (b), read from the published tree).
        with_area(&h, root, |a| {
            a.handle()
                .insert_table_row(a.handle().block_id_for_test(TABLE_BLOCK), 1)
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            published_nodes_with_role(&h, accesskit::Role::Row).len(),
            3,
            "insert_row via the surfaced op emitted a NEW live Row node into the \
             published tree"
        );
        assert_eq!(
            published_nodes_with_role(&h, accesskit::Role::Cell).len(),
            9,
            "the new row's three cells are live published nodes (3×3)"
        );
    }

    // ── Leg 2 (A11Y-2 grid-a11y follow-on) — per-cell AX geometry ────────────
    //
    // The `table_accessibility` builder shipped `rect: None` for every cell
    // (frameless v1, fc09e70ed) because the model-side builder lacked doc-layout
    // access — a macOS AX cursor SKIPS a frameless node, so the DocTable cells
    // were enumerable but not spatially navigable. A11Y-2 threads the REAL
    // per-cell rects (the doc layout's table block geometry + GR2 col
    // resolution) through the SAME `table_cell_rect_for_test` SSOT the paint's
    // `cell_rect` fold uses. Since the root widget's window box origin is (0, 0),
    // `table_cell_rect_for_test` (window-absolute) EQUALS the widget-local
    // `AxItem::rect` the publish engine composes — so this asserts the published
    // cell geometry is byte-identical to the painted cell rect.
    //
    // Why RED at HEAD: `table_accessibility` sets `rect: None`, so the assert
    // `item.rect == Some([painted rect])` fails (it is `None`). AP#18: reverting
    // the rect threading re-REDs this arm.

    #[test]
    fn doc_table_cell_ax_rect_matches_painted_cell_rect() {
        let model = model_with_table(2, 2);
        seed_cell(&model, 0, 0, "alpha");
        // A deliberately taller cell (wraps) so row heights differ — proving the
        // published rect tracks the REAL per-row geometry, not a constant.
        seed_cell(&model, 1, 0, "beta gamma delta epsilon zeta eta theta");
        seed_cell(&model, 1, 1, "b");
        let (h, root) = harness(model);

        let ax = table_ax(&h, root);
        for (r, row_ax) in ax.rows.iter().enumerate() {
            for (c, item) in row_ax.cells.items.iter().enumerate() {
                let painted = with_area(&h, root, |a| {
                    a.table_cell_rect_for_test(TABLE_BLOCK, r as u32, c as u32)
                })
                .expect("painted cell rect");
                assert_eq!(
                    item.rect,
                    Some([
                        painted.origin.x,
                        painted.origin.y,
                        painted.size.width,
                        painted.size.height,
                    ]),
                    "cell ({r},{c}) AX rect must match the painted cell rect (SSOT)"
                );
            }
        }
    }

    #[test]
    fn published_doc_table_cells_carry_nonzero_distinct_bounds() {
        let model = model_with_table(2, 2);
        seed_cell(&model, 0, 0, "a");
        seed_cell(&model, 1, 1, "b");
        let (h, _root) = harness(model);

        let cells = published_nodes_with_role(&h, accesskit::Role::Cell);
        assert_eq!(cells.len(), 4, "2×2 cells published");

        // Every published cell carries a real, non-degenerate bounding box (a
        // frameless node has `None` → the macOS AX cursor skips it).
        let mut boxes: Vec<(usize, usize, accesskit::Rect)> = Vec::new();
        for cell in &cells {
            let bb = cell
                .bounds()
                .expect("every published cell carries composed bounds (not frameless)");
            assert!(
                bb.x1 > bb.x0 && bb.y1 > bb.y0,
                "the cell bounding box is non-degenerate"
            );
            boxes.push((
                cell.row_index().expect("row_index"),
                cell.column_index().expect("col_index"),
                bb,
            ));
        }
        // Distinct cells occupy distinct rects — proves per-cell geometry, not a
        // shared/constant frame. Column 0 vs column 1 differ in x; row 0 vs row 1
        // differ in y.
        let rect_of = |r: usize, c: usize| {
            boxes
                .iter()
                .find(|(br, bc, _)| *br == r && *bc == c)
                .map(|(_, _, bb)| *bb)
                .expect("cell present")
        };
        assert!(
            rect_of(0, 0).x0 != rect_of(0, 1).x0,
            "adjacent columns publish distinct x origins"
        );
        assert!(
            rect_of(0, 0).y0 != rect_of(1, 0).y0,
            "adjacent rows publish distinct y origins"
        );
    }

    // ── SECONDARY — structure ops SURFACED to the user (a real affordance) ───
    //
    // The card's observable-(b) driver ("structure ops surfaced … on a focused
    // DocTable route THROUGH RichDocModel") demands a user-facing affordance,
    // not just a bare `pub fn`. A focused table in CELL mode maps `Alt+Shift+↓`
    // to an insert-row-below; THIS drives the REAL keyboard path through
    // `Widget::handle` → `RichDocAreaHandle::insert_table_row` (the one door since
    // w6-04d; was the widget mirror) → `RichDocModel`, and
    // asserts both the model AND the live published AX tree gained a row. A
    // reverted key handler (no production caller for the op) re-REDs.

    fn table_rows(model: &openapp_text::SharedRichDocModel) -> u32 {
        model
            .borrow()
            .block(TABLE_BLOCK)
            .as_table()
            .expect("block 1 is a table")
            .rows()
    }

    /// Window-space center of table cell `(row, col)`.
    fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
        let rect = with_area(h, root, |a| {
            a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
        })
        .expect("table cell rect published");
        Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        )
    }

    #[test]
    fn focused_table_alt_shift_down_inserts_row_via_surfaced_affordance() {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model.clone());

        // Enter CELL mode on the focused table: click cell (0,0) → TEXT mode,
        // then Esc → CELL mode (the p7-7-27 switch), active cell (0,0).
        let target = cell_center(&h, root, 0, 0);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: target,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: target,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(table_rows(&model), 2, "table starts with two rows");

        // The surfaced affordance: Alt+Shift+↓ inserts a row BELOW the active
        // row, routed through RichDocModel::insert_row.
        let alt_shift = Modifiers::NONE.with_alt(true).with_shift(true);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: alt_shift,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            table_rows(&model),
            3,
            "the focused-table CELL-mode affordance inserted a row THROUGH \
             RichDocModel (surfaced structure op with a real production caller)"
        );
        assert_eq!(
            published_nodes_with_role(&h, accesskit::Role::Row).len(),
            3,
            "the surfaced op re-published the live grid AX subtree with the new row"
        );
    }
}
