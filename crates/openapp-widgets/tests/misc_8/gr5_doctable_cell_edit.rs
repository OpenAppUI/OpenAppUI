//! ══════════════════════════════════════════════════════════════════════════
//! ✅ LANDED — REGRESSION GATE. GREEN as of phase7.7 p7-7-27 (GR5 — DocTable),
//!    fix-tail FT-1/FT-2 regression-hardened. Authored INTENTIONAL RED at
//!    planning time and greened by the production wiring, NEVER by editing the
//!    assertions. Do not `#[ignore]`, delete, or weaken it.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR5 — DocTable: the doc-tier consumer of the grid substrate
//! (`docs/build/phase7.7/ENTRIES.md` §GR5). A table BLOCK in `RichDocModel`
//! hosting a GR1 `GridModel` of styled-paragraph cells, edited INLINE through
//! the GR3 in-cell editor with a CELL-vs-TEXT selection-mode switch. This
//! witness is a house **AP#15 SOURCE-PRESENCE** diagnostic: it references NO
//! crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS
//! COMPILES, and each `#[test]` reads a SIBLING crate's source and asserts the
//! exact spec'd signature is present — FAILING today at a genuine runtime
//! `assert!` because the production source is absent, NOT at a compile / setup /
//! read-error / return-value proxy.
//!
//! ══════════════════════════════════════════════════════════════════════════
//! ✅ DEFERRED-AUTHORING RESOLVED — PHASE 8 HAS LANDED
//! ══════════════════════════════════════════════════════════════════════════
//! GR5's OWN distinctive surface — the `DocBlock::Table(DocTable)` model arm,
//! the `BlockLayoutKind::Table` layout arm, and the in-cell edit routing +
//! cell-vs-text mode switch in the host widget — lived inside files the
//! CONCURRENT phase (phase8, inline run-content embeds, branch
//! `phase8-inline-embeds`) owned and rewrote during planning. Phase 8 has since
//! LANDED and handed off ownership, and p7-7-27 wired that surface. At planning
//! time, per the §GR5 escrow clause ("if planning-time witnesses cannot land
//! without touching phase8's blast files, mark them deferred-authoring with the
//! EXACT FILE LIST and rationale — the council checks this honestly"), this
//! witness did NOT read, assert against, or couple to any phase8 blast file; the
//! post-phase8 behavioral module below was authored in-file once phase8 merged.
//! The EXACT phase8-owned files GR5's own wiring must edit — and which this
//! witness is forbidden to touch — are:
//!   • crates/openapp-text/src/rich_doc.rs        (MODEL: add `DocBlock::Table`)
//!   • crates/openapp-text/src/doc_layout.rs      (LAYOUT: add `BlockLayoutKind::Table`)
//!   • crates/openapp-text/src/styled_string.rs   (styled-paragraph cell payload)
//!   • crates/openapp-text/src/styled_model.rs    (styled-paragraph cell payload)
//!   • crates/openapp-text/src/layout.rs          (doc layout seam)
//!   • crates/openapp-widgets/src/rich_doc_area.rs (WIDGET: in-cell edit routing
//!                                                   + cell/text mode + a11y)
//! GR5 ALSO consumes GR1's `GridModel`, GR2's selection engine, GR3's edit
//! lifecycle and GR4's signal cells — all now LANDED production (`openapp-model`
//! grew its `grid` module; `openapp-grid` ships the engine + `ReactiveCells`).
//! At planning time these were scaffold-only, so GR5 was fully specifiable but
//! UN-WIRABLE then; the behavioral module below is now wired against the landed
//! stack.
//!
//! WHAT THIS WITNESS GATES:
//! it pins the four phase8-free SSOTs the GR5 doc-table cell-edit behavioral
//! observable DECOMPOSES INTO, all homed in the GR-owned crates (`openapp-model`
//! GR1 + `openapp-grid` GR2/GR3) — NONE in a phase8 file. They were GR5's
//! landing PRECONDITIONS; all four are now GREEN (GR1/GR2/GR3 landed). With them
//! green, the paired POST-PHASE8 behavioral module (below) is now authored
//! in-file against the real `rich_doc_area.rs` doc-table wiring and asserts the
//! genuine downstream behavior (GREEN via p7-7-27; FT-1/FT-2 regression-hardened).
//!
//! ── The paired POST-PHASE8 behavioral acceptance (now AUTHORED IN-FILE &
//!    GREEN; a stub cannot green it; landed by p7-7-27, hardened by FT-1/FT-2) ──
//! Drive a `RichDocArea` hosting a `DocBlock::Table` through a `HeadlessHarness`:
//!   (1) TYPE-INTO-CELL: click into cell (r,c), type "hi" → the cell's stored
//!       styled paragraph (real `GridModel` cell content — read it back, NOT a
//!       fired callback) gained the text "hi"; AND the mode is TEXT — the GR3
//!       `editing_cell` SSOT == `Some(<addr of (r,c)>)` (a live in-cell editor
//!       is mounted, caret published, `accepts_text_input` true for it).
//!   (2) ESC-TO-CELL-MODE: press Esc → mode flips to CELL — `editing_cell`
//!       clears to `None` (the editor unmounts, no further model write) AND a
//!       GR2 cell-rect `Selection2D` now `contains()` the clicked cell (r,c)
//!       (the CELL-mode selection covers exactly the just-edited cell).
//! Both are asserted on REAL model text + REAL mode/selection state (a spied
//! `Signal`/`&[CellRect]`/stored `CellContent`), never a callback-fired bit.
//!
//! ── Why the surface legs are SOURCE-PRESENCE (they were is_red at planning
//!    time, now GREEN) ──────────────────────────────────────────────────────────
//! At planning time you could not call a nonexistent symbol in compiling code, so
//! a behavioral witness against the (then-absent) GR1/GR2/GR3 tiers would be a
//! COMPILE error (a non-right-reason RED), not a runtime assertion failure
//! (memory: feedback_ap15_red_witness_idiom). A signature-only stub greens the
//! surface legs — that was BY DESIGN: they pin the PUBLIC-SURFACE SHAPE GR5 rides;
//! the genuine downstream BEHAVIOR is pinned by the paired behavioral module
//! above (which a stub CANNOT green), now authored in-file and GREEN.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GR5 own-surface gaps (phase8 files — DECLARED, NOT asserted here):
//!   • crates/openapp-text/src/rich_doc.rs:284 — `pub enum DocBlock` is the
//!     closed set `Paragraph(DocParagraph) | Rule(DocRule) | Embed(DocEmbed)`;
//!     the `Table(DocTable)` arm is ABSENT.
//!   • crates/openapp-text/src/doc_layout.rs:167 — `pub enum BlockLayoutKind` is
//!     `Paragraph(Rc<LaidOutParagraph>) | Rule | Embed`; the `Table` arm (and
//!     its content-sized row-height resolution across the doc wrap width, and
//!     the `shaped()` match arm at doc_layout.rs:207) is ABSENT.
//!   • crates/openapp-widgets/src/rich_doc_area.rs — no cell-vs-text mode switch
//!     nor in-cell GR3 editor mount for a table block.
//! GR5 phase8-FREE preconditions (what THIS file's surface legs assert — now all
//! GREEN; each was an ABSENT gap at planning time, provided by the named tier):
//!   • crates/openapp-model/src/grid.rs — GR1 landed `enum CellContent` with its
//!     GR5 styled-paragraph fast-path arm `Paragraph(ContentId)` and
//!     `struct CellAddr`.
//!   • crates/openapp-grid/src/engine/edit.rs — GR3 landed the
//!     `editing_cell(&self) -> Signal<Option<CellAddr>>` TEXT-mode SSOT.
//!   • crates/openapp-grid/src/engine/selection.rs — GR2 landed
//!     `struct Selection2D` + `contains(&self, cell: CellAddr) -> bool` (the CELL-mode
//!     cell-rect query).
//!
//! ── Why these were RED at planning time (now GREEN) ─────────────────────────
//! Before the tiers landed, every candidate source path above resolved to the
//! EMPTY string (absent file), so each `assert!(normalized.contains(sig))` failed
//! at the genuine downstream signature-presence assertion (`… must be present,
//! but it is absent`), NOT a compile / setup / read-error / return-value proxy.
//! GR1/GR2/GR3 landed the surfaces, so the legs are GREEN.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! GR1/GR2/GR3 greened these preconditions; reverting that wiring (deleting
//! `openapp-model/src/grid.rs`'s `CellContent`/`Paragraph(ContentId)`/`CellAddr`,
//! or the grid-engine `editing_cell`/`Selection2D`/`contains` signatures) MUST
//! re-RED every surface assertion here — the source substrings vanish. (The
//! post-phase8 behavioral module carries the AP#18 replay for the runtime
//! doc-table behavior; FT-1/FT-2 added their own revert-replay regression gates.)
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its GREEN status is the executable
//! acceptance gate for GR5 cell editing on the `phase7.7-grid-plan` branch — it
//! is KEPT as a standing regression gate. Any future RED means the GR1/GR2/GR3
//! preconditions or the p7-7-27 doc-table cell-edit behavior regressed — fix the
//! production code, not the test. (See
//! docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR5 (p7-7-27).
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence harness (references NO crate symbols → always COMPILES) ──
//
// This witness lives in `openapp-widgets` (the host-widget tier that mounts the
// in-cell editor) but READS the sibling GR-owned crates' source via paths
// relative to THIS crate's manifest dir (`crates/openapp-widgets`): the model
// tier is `../openapp-model`, the grid engine is `../openapp-grid`. It links
// against neither — it only reads their `.rs` files off disk — so it compiles
// today. It reads NO phase8 blast file (see the DEFERRED-AUTHORING block above).

use crate::rda_source;
use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream signature-presence assertion, NOT by a
/// panic on a read error (a setup-error proxy, forbidden). A genuine read error
/// on a file that DOES exist still panics loudly (that is a real setup fault, not
/// the RED being measured).
fn read_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        rda_source::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Read + concatenate every candidate file that exists, so the greening card
/// keeps FILE-LAYOUT freedom (submodule vs single file vs re-export in
/// `lib.rs`): the surface only has to be present in SOME candidate. Returns the
/// concatenation already comment-stripped + whitespace-normalized.
fn read_candidates_normalized(candidates: &[&str]) -> String {
    let joined = candidates
        .iter()
        .map(|rel| read_source_or_empty(rel))
        .collect::<Vec<_>>()
        .join("\n");
    normalize_code(&joined)
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (which includes `///` and `//!` doc comments) FIRST, so a signature
/// match is (a) robust to formatting/line-wrapping and (b) cannot false-green on
/// the literal signature appearing inside a doc- or line-comment (the
/// "comment-match" critique). Block comments (`/* … */`) are not stripped; the
/// asserted signatures below are distinctive `fn`/arm forms unlikely to recur
/// verbatim in block-comment prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Candidate homes for the GR1 model tier carrying `CellContent` + `CellAddr`
// (the doc-table cell's styled-paragraph content + the clicked-cell address).
const MODEL_GRID_CANDIDATES: &[&str] = &[
    "../openapp-model/src/grid.rs",
    "../openapp-model/src/grid/mod.rs",
    "../openapp-model/src/grid/content.rs",
    "../openapp-model/src/grid/model.rs",
];

// Candidate homes for the GR3 edit-controller surface in the grid-engine crate
// (the `editing_cell` SSOT = the TEXT-mode observable). GR2 homes the engine
// under `src/engine/…`; the edit lifecycle is its sibling; `lib.rs` re-export
// is also covered.
const EDIT_CONTROLLER_CANDIDATES: &[&str] = &[
    "../openapp-grid/src/engine/edit.rs",
    "../openapp-grid/src/engine/edit_controller.rs",
    "../openapp-grid/src/engine/controller.rs",
    "../openapp-grid/src/engine/mod.rs",
    "../openapp-grid/src/edit.rs",
    "../openapp-grid/src/edit_controller.rs",
    "../openapp-grid/src/lib.rs",
];

// Candidate homes for the GR2 selection algebra in the grid-engine crate (the
// `Selection2D` cell-rect + `contains` query = the CELL-mode observable).
const SELECTION_CANDIDATES: &[&str] = &[
    "../openapp-grid/src/engine/selection.rs",
    "../openapp-grid/src/engine/mod.rs",
    "../openapp-grid/src/selection.rs",
    "../openapp-grid/src/lib.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// GR5 precondition #1 — the doc-table cell is a STYLED-PARAGRAPH cell (GR1
// pillar-1 fast path). This is the cell whose stored styled paragraph "gains
// the text" in the paired behavioral witness. GREENS on GR1 (openapp-model
// `src/grid.rs`). Phase8-INDEPENDENT.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn doctable_cell_content_enum_present() {
    let norm = read_candidates_normalized(MODEL_GRID_CANDIDATES);
    assert!(
        norm.contains("enum CellContent"),
        "GR5/p7-7-27 precondition (GR1): `enum CellContent` must be present in the \
         model tier (`crates/openapp-model/src/grid.rs`) — the pillar-1 cell \
         content abstraction a DocTable cell holds. Absent (src/grid.rs does not \
         exist)."
    );
}

#[test]
fn doctable_cell_styled_paragraph_fast_path_present() {
    let norm = read_candidates_normalized(MODEL_GRID_CANDIDATES);
    // GR5's doc-table cells are STYLED PARAGRAPHS — the `CellContent::Paragraph`
    // fast path (distinct from GR3's `Widget` escape-hatch arm), carrying a
    // model-minted `ContentId` INLINE for stable identity (GR1 pillar 1).
    assert!(
        norm.contains("Paragraph(ContentId)"),
        "GR5/p7-7-27 precondition (GR1): the `CellContent::Paragraph(ContentId)` \
         arm — the styled-paragraph fast path — must be present in the model tier. \
         A DocTable cell IS this arm (its stored styled paragraph is what gains \
         the typed text in the paired behavioral witness). Absent."
    );
}

#[test]
fn doctable_cell_address_type_present() {
    let norm = read_candidates_normalized(MODEL_GRID_CANDIDATES);
    // The (row, col) address of the clicked/edited cell — the payload of the
    // TEXT-mode `editing_cell` SSOT and the argument the CELL-mode selection
    // `contains()` is queried with.
    assert!(
        norm.contains("struct CellAddr"),
        "GR5/p7-7-27 precondition (GR1): `struct CellAddr` (the 2D (row, col) cell \
         address) must be present in the model tier — it is the address the \
         clicked cell resolves to, the payload of `editing_cell`, and the query \
         to the CELL-mode selection. Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR5 precondition #2 — TEXT MODE observable: the GR3 `editing_cell` SSOT.
// `editing_cell == Some(<clicked addr>)` IS "mode is TEXT / a live in-cell
// editor is mounted at that cell". GREENS on GR3 (openapp-grid engine).
// Phase8-INDEPENDENT.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn doctable_text_mode_editing_cell_ssot_present() {
    let norm = read_candidates_normalized(EDIT_CONTROLLER_CANDIDATES);
    assert!(
        norm.contains("fn editing_cell(&self) -> ReadSignal<Option<CellAddr>>"),
        "GR5/p7-7-27 precondition (GR3): `fn editing_cell(&self) -> \
         ReadSignal<Option<CellAddr>>` must be present in the grid-engine crate — the \
         reactive single-source-of-truth for WHICH cell hosts the live in-cell \
         editor. `Some(<clicked addr>)` is exactly the TEXT-mode state GR5 asserts \
         after clicking into a table cell and typing; `None` is CELL mode. A bare \
         `Option<CellAddr>` snapshot does NOT satisfy this (it severs reactivity). \
         Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR5 precondition #3 — CELL MODE observable: the GR2 cell-rect `Selection2D`.
// After Esc, `editing_cell` clears to None and a `Selection2D` cell-rect
// `contains()` the just-edited cell — that is "mode is CELL, the selection
// covers the clicked cell". GREENS on GR2 (openapp-grid engine).
// Phase8-INDEPENDENT.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn doctable_cell_mode_selection_type_present() {
    let norm = read_candidates_normalized(SELECTION_CANDIDATES);
    assert!(
        norm.contains("struct Selection2D"),
        "GR5/p7-7-27 precondition (GR2): `struct Selection2D` — the pure, \
         widget-independent cell-rect selection state machine — must be present in \
         the grid-engine crate. It is the CELL-mode selection GR5 flips to on Esc \
         (its rects cover the just-edited cell). Absent."
    );
}

#[test]
fn doctable_cell_mode_contains_query_present() {
    let norm = read_candidates_normalized(SELECTION_CANDIDATES);
    // The observable the CELL-mode assertion rides: after Esc, the selection
    // `contains()` the clicked cell. Matches the GR2 selection-algebra signature
    // (`CellAddr` coordinate, `bool` result) so a stub cannot diverge it.
    assert!(
        norm.contains("fn contains(&self, cell: CellAddr) -> bool"),
        "GR5/p7-7-27 precondition (GR2): `Selection2D::contains(&self, cell: CellAddr) \
         -> bool` must be present in the grid-engine crate — the CELL-mode query \
         GR5 asserts after Esc (the cell-rect selection covers the clicked cell). \
         Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR5 POST-PHASE8 BEHAVIORAL ACCEPTANCE (p7-7-27, D11 upgrade — authored
// RED-FIRST against the real `rich_doc_area.rs`).
//
// With the six source-presence preconditions above GREEN (GR1/GR2/GR3 landed)
// and phase8 merged, these two arms pin the card's DISTINCTIVE surface — the
// in-cell edit routing + the CELL-vs-TEXT mode switch — on REAL widget + model
// state driven through a `HeadlessHarness`, exactly the prose acceptance the
// banner records. A signature-only stub CANNOT green them (they assert the
// stored `StyledParagraphCell` text + the live `editing_cell`/`Selection2D`
// state), which is why the source-presence arms are explicitly NOT
// band-aid-immune and these are.
//
// AP#18 (the production reverts that re-RED each arm):
//   • TYPE-INTO-CELL re-REDs if the click→`begin_edit(addr)` route in the
//     `MouseDown` table-cell branch is reverted (`editing_cell` stays `None`)
//     OR if typed text is routed to a scratch buffer instead of the cell's
//     `StyledParagraphCell` grid storage (the model readback loses "hi").
//   • ESC-TO-CELL-MODE re-REDs if the `Esc`→`cancel_edit()`+`Selection2D::click`
//     transition is reverted (`editing_cell` stays `Some`, or the CELL-mode
//     selection never covers the cell).
//
// macOS-gated: the drive needs the real text-layout + headless windowing stack
// (the sibling `rich_doc_area_inline_object_interaction.rs` gates identically);
// on the darwin gate host these run and are visible.
// ════════════════════════════════════════════════════════════════════════════

#[cfg(target_os = "macos")]
mod behavioral_post_phase8 {

    use openapp_widget::Styled as _;

    use openapp_geo::{Point, Size, WidgetId};
    use openapp_model::CellAddr;
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
    use openapp_text::{DocCaret, RichDocModel};
    use openapp_widget::WidgetApp;
    use openapp_widgets::{rich_doc_area_shared, RichDocArea};

    const WIN: Size = Size {
        width: 700.0,
        height: 500.0,
    };
    /// The table block index: `RichDocModel::new` seeds one paragraph (block 0),
    /// `insert_table_block` splices the table after it (block 1) plus a trailing
    /// paragraph (block 2).
    const TABLE_BLOCK: usize = 1;

    /// A model with a `rows`×`cols` `DocBlock::Table` at block 1.
    fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
        let mut m = RichDocModel::new();
        m.insert_table_block(DocCaret::start(), rows, cols);
        openapp_text::SharedRichDocModel::new(m)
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

    /// The center of table cell (row, col) in window space.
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

    /// Read a table cell's stored styled-paragraph text back from the REAL GR1
    /// grid (not a fired callback).
    fn cell_text(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> String {
        model
            .borrow()
            .block(TABLE_BLOCK)
            .as_table()
            .expect("block 1 is a table")
            .cell(CellAddr::new(row, col))
            .map(|c| c.flat_text())
            .unwrap_or_default()
    }

    #[test]
    fn type_into_cell_enters_text_mode_and_lands_in_model() {
        // Click into cell (1,1), type "hi" (two keystrokes) → the cell's stored
        // styled paragraph gained "hi" AND the GR3 `editing_cell` SSOT holds
        // Some(addr of (1,1)) — a live in-cell editor is mounted (TEXT mode).
        let model = model_with_table(3, 2);
        let (mut h, root) = harness(model.clone());
        assert_eq!(cell_text(&model, 1, 1), "", "cell starts empty");

        let target = cell_center(&h, root, 1, 1);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
                        pos,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "h";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "i";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };

        assert_eq!(
            cell_text(&model, 1, 1),
            "hi",
            "typed text landed in the REAL cell's styled paragraph"
        );
        let editing = with_area(&h, root, |a| a.editing_cell_for_test().peek());
        assert_eq!(
            editing,
            Some(CellAddr::new(1, 1)),
            "TEXT mode: editing_cell SSOT holds the clicked cell address, got {editing:?}"
        );
    }

    #[test]
    fn esc_leaves_text_mode_for_cell_mode_selection() {
        // After editing cell (2,0), Esc clears editing_cell to None (no further
        // model write) and the CELL-mode Selection2D covers exactly that cell.
        let model = model_with_table(3, 2);
        let (mut h, root) = harness(model.clone());

        let target = cell_center(&h, root, 2, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
                        pos,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "x";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        assert_eq!(cell_text(&model, 2, 0), "x", "edit landed before Esc");
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            Some(CellAddr::new(2, 0)),
            "in TEXT mode before Esc"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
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
        };

        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            None,
            "Esc cleared editing_cell → CELL mode"
        );
        assert!(
            with_area(&h, root, |a| a
                .cell_selection_for_test()
                .contains(CellAddr { row: 2, col: 0 })),
            "CELL-mode selection covers exactly the just-edited cell"
        );
        // No further model write on Esc.
        assert_eq!(cell_text(&model, 2, 0), "x", "Esc performed no model write");
    }

    /// The per-paragraph texts of a stored cell (K1 multi-paragraph readback).
    fn cell_paras(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> Vec<String> {
        model
            .borrow()
            .block(TABLE_BLOCK)
            .as_table()
            .expect("block 1 is a table")
            .cell(CellAddr::new(row, col))
            .map(|c| {
                c.paras
                    .iter()
                    .map(|p| p.text.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn k1_return_in_cell_starts_a_paragraph_typing_lands_in_it_backspace_merges() {
        // (d) Click into cell (1,1), type "a", press Enter (new paragraph),
        // type "b" → the cell is a TWO-paragraph mini-document ["a","b"] whose
        // JOINED flat text is "a\nb", the second paragraph holding the post-Enter
        // typing. Then Backspace deletes "b" (→ ["a",""]) and a second Backspace
        // MERGES the empty trailing paragraph away (→ ["a"], flat "a").
        let model = model_with_table(3, 2);
        let (mut h, root) = harness(model.clone());

        let target = cell_center(&h, root, 1, 1);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
                        pos,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        assert_eq!(
            cell_paras(&model, 1, 1),
            vec!["a"],
            "one paragraph before Enter"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Enter;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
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
        };
        assert_eq!(
            cell_paras(&model, 1, 1),
            vec!["a", ""],
            "Enter appended a second, empty paragraph"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "b";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        assert_eq!(
            cell_paras(&model, 1, 1),
            vec!["a", "b"],
            "post-Enter typing landed in the NEW (second) paragraph"
        );
        assert_eq!(
            cell_text(&model, 1, 1),
            "a\nb",
            "K1: the cell's joined flat text is the two paragraphs `\\n`-joined"
        );
        // Still TEXT mode on the same cell (the edit never left the cell).
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            Some(CellAddr::new(1, 1)),
            "still editing the same cell"
        );

        // Backspace removes the last char of the last paragraph.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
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
        };
        assert_eq!(
            cell_paras(&model, 1, 1),
            vec!["a", ""],
            "Backspace emptied the second paragraph"
        );
        // Backspace on the now-empty trailing paragraph MERGES it away.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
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
        };
        assert_eq!(
            cell_paras(&model, 1, 1),
            vec!["a"],
            "K1: Backspace on the empty trailing paragraph merged it back to one"
        );
        assert_eq!(
            cell_text(&model, 1, 1),
            "a",
            "flat text back to the single paragraph"
        );
    }

    #[test]
    fn k1_single_paragraph_cell_typing_unchanged() {
        // (e) A cell never given an Enter stays single-paragraph and its flat
        // text is exactly the typed run — the pre-K1 behavior, unregressed.
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model.clone());
        let target = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
                        pos,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "h";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "i";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        assert_eq!(
            cell_paras(&model, 0, 0),
            vec!["hi"],
            "single paragraph, no split"
        );
        assert_eq!(cell_text(&model, 0, 0), "hi", "flat text is the typed run");
    }

    /// The undo-step count the widget currently holds.
    fn undo_len(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> usize {
        with_area(h, root, |a| a.undo_len_for_test())
    }

    #[test]
    fn k2_cell_edit_session_is_one_undo_step_and_undo_restores_pre_edit() {
        // K2: a committed cell-edit session is EXACTLY ONE undo step, and undo
        // restores the cell to its pre-edit text. Type two keystrokes into an
        // empty cell, Esc-commit, ⌘Z → the cell is empty again.
        let model = model_with_table(3, 2);
        let (mut h, root) = harness(model.clone());
        assert_eq!(undo_len(&h, root), 0, "no history before editing");

        let target = cell_center(&h, root, 1, 1);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
                        pos,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "h";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "i";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        };
        assert_eq!(cell_text(&model, 1, 1), "hi", "edit landed");
        assert_eq!(
            undo_len(&h, root),
            1,
            "the whole multi-keystroke cell-edit session is ONE undo step"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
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
        }; // commit to CELL mode (cell edit no longer active)
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            None,
            "cell edit committed → undo is no longer FT-9-refused"
        );

        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character("z".into()),
                        modifiers: Modifiers::NONE.with_cmd(true),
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
        };
        assert_eq!(
            cell_text(&model, 1, 1),
            "",
            "⌘Z restored the cell to its pre-edit (empty) text"
        );
        assert_eq!(undo_len(&h, root), 0, "the one step was consumed");
    }

    #[test]
    fn k2_cell_edit_session_with_no_mutation_adds_no_undo_step() {
        // K2: entering a cell and leaving it WITHOUT typing records no undo
        // step — no empty step on a no-mutation session.
        let model = model_with_table(3, 2);
        let (mut h, root) = harness(model.clone());
        assert_eq!(undo_len(&h, root), 0);

        let target = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
                        pos,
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
        }; // begin_cell_edit — no mutation yet
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            Some(CellAddr::new(0, 0)),
            "in TEXT mode after the click"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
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
        }; // commit with no edit

        assert_eq!(
            undo_len(&h, root),
            0,
            "a no-typing cell-edit session adds no undo step"
        );
    }
}
