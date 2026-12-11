//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 p7-7 GR6-d
//!     (SheetView TSV clipboard round-trip)
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR6 — SheetView + the spreadsheet example (the manifesto). This witness pins
//! the **GR6-d mechanism**: the Excel-baseline TSV clipboard interop that the
//! `SheetView` widget layers over the GR1 `GridModel` + the GR2 `Selection2D`
//! rect algebra + the platform `Clipboard` service. Entry §GR6 of
//! `docs/build/phase7.7/ENTRIES.md`: "TSV copy/paste … copy serializes the GR2
//! selection rect to `\t`/`\n`-delimited text through the platform clipboard
//! service; paste parses TSV at the anchor and writes the block back into
//! GridModel cells (baseline interop)."
//!
//! ── What the GREEN (post-GR6-d) behavioral body asserts (band-aid-immune) ────
//! The load-bearing observable is the REAL clipboard buffer AND the REAL
//! `GridModel` cell buffer — never a return value, trace, or `NextWake` proxy.
//! With the spy `MockClipboardBackend` (`crates/openapp-platform/src/clipboard.rs`)
//! installed so `Clipboard::set_text` / `Clipboard::get_text` route to an
//! in-process buffer the test reads directly:
//!
//!   1. Build a `SparseGridModel` (GR1) with a 2×2 block of typed value cells:
//!        set_cell((0,0), Value("a")); set_cell((0,1), Value("b"));
//!        set_cell((1,0), Value("c")); set_cell((1,1), Value("d"));
//!   2. Build the GR2 selection covering exactly that block — one
//!        `CellRect { r0:0, c0:0, r1:1, c1:1 }` in a `Selection2D`.
//!   3. COPY through `SheetView`: the copy path serializes the selection rect to
//!        TSV and hands it to `Clipboard::set_text`. Read the spy buffer back and
//!        assert it is EXACTLY `"a\tb\nc\td"` — a `\t` between the two columns of
//!        a row, a `\n` between the two rows, NO trailing newline. (A serializer
//!        that emits `,` , or reverses row/col order, or appends a trailing `\n`,
//!        FAILS this exact-string assertion — it cannot be band-aided.)
//!   4. Clear the block (or target a FRESH anchor): overwrite (0,0)..(1,1) with
//!        `CellContent::Empty` so the paste-back is observable against a known-
//!        blank buffer.
//!   5. PASTE through `SheetView` at anchor `(0,0)`: the paste path reads
//!        `Clipboard::get_text()`, splits the TSV on `\n` (rows) then `\t`
//!        (cols), and writes each parsed value back into the model via the GR1
//!        `set_cell` mutator. Then assert on the MODEL's real cell buffer (NOT a
//!        return value): `model.cell((0,0))` carries value `"a"`,
//!        `model.cell((0,1))` `"b"`, `model.cell((1,0))` `"c"`,
//!        `model.cell((1,1))` `"d"` — the four values are genuinely written back
//!        into the `GridModel` cells. (A paste that only returns a parsed
//!        `Vec<Vec<String>>` without calling `set_cell`, or writes the transpose,
//!        FAILS this per-cell buffer assertion.)
//!
//! Round-trip closure: the string that COPY produced, fed back through PASTE,
//! reconstructs the same four cell values in the model — the Excel/Sheets/Numbers
//! interop baseline, asserted end-to-end on two REAL buffers (the clipboard spy
//! and the GridModel).
//!
//! ── Why SOURCE-PRESENCE at planning time (is_red=true, right-reason RED) ──────
//! The whole grid tier — and `SheetView` itself — is GENUINE GREENFIELD
//! (verified at authoring time):
//!   • `crates/openapp-widgets/src/sheet_view.rs` DOES NOT EXIST, and no
//!     `SheetView` symbol exists anywhere under `crates/openapp-widgets/src/`.
//!   • `crates/openapp-model/src/grid.rs` is absent, so `SparseGridModel` /
//!     `GridModel` / `CellAddr` / `CellContent` / `set_cell` do not exist.
//!   • `crates/openapp-grid/src/engine/selection.rs` is absent, so `Selection2D`
//!     / `CellRect` / `CellAddr` do not exist (the crate is an empty scaffold).
//! A behavioral body calling `SheetView` / `SparseGridModel::set_cell` /
//! `Selection2D` / `CellRect` would be a COMPILE error (E0432/E0433 — a
//! NON-right-reason RED), not a runtime assertion failure. Per the house AP#15
//! idiom for a documented-but-absent tier (memory
//! `feedback_ap15_red_witness_idiom`; the paired sibling
//! `behav_gr3_widget_cell_mount_unmount.rs` and
//! `crates/openapp-grid/tests/misc_1/spec_red_gr2_selection_algebra.rs`), the
//! planning-time witness references NO crate symbols — it reads this crate's
//! source off disk and asserts the GR6-d MECHANISM markers are present — so it
//! ALWAYS COMPILES and each `#[test]` FAILS today at a genuine downstream
//! `assert!` (the markers are absent), NOT a compile / setup / read-error /
//! return-value proxy.
//!
//! ── DEFERRED-AUTHORING (post-GR1+GR2, greened by GR6-d) ──────────────────────
//! The BAND-AID-IMMUNE behavioral body specified above (the spy-clipboard
//! `== "a\tb\nc\td"` copy assertion + the per-cell `model.cell(addr)` paste-back
//! assertions) is authored by the GR6-d execution card AGAINST THE POST-GR1+GR2
//! TREE — it must call the real `SheetView` / `SparseGridModel` / `Selection2D`
//! / `Clipboard` symbols this planning-time witness only checks the presence of.
//! Authoring the behavioral body now is IMPOSSIBLE without the absent symbols
//! (it would not compile). GR6-d REPLACES the source-presence bodies below with
//! the behavioral bodies, keeping this file un-`#[ignore]`'d and RED until the
//! TSV clipboard wiring lands. The exact files GR6-d needs (and this witness
//! pins the presence of): the `SheetView` widget + its TSV copy/paste path in
//! `crates/openapp-widgets/src/sheet_view.rs` (or the `sheet_view/` submodule the
//! card picks), consuming GR2's `Selection2D`/`CellRect`, the GR1 `set_cell`
//! mutator, and the `openapp-platform` `Clipboard` service.
//!
//! ── Gap (file:line — re-derived on the current tree @ ee67fb330) ─────────────
//! GENUINE GREENFIELD. No `SheetView` widget or TSV clipboard interop exists:
//!   • `crates/openapp-widgets/src/sheet_view.rs` — absent (verified:
//!     `ls` → No such file; `grep -rn 'SheetView' crates/openapp-widgets/src/`
//!     → empty; `grep -rin 'tsv' crates/openapp-widgets/src/` → empty).
//!   • `crates/openapp-model/src/grid.rs` — absent (the GR1 `SparseGridModel`
//!     + `set_cell(&self, addr: CellAddr, …)` mutator + `CellContent` the paste
//!     writes through).
//!   • `crates/openapp-grid/src/engine/selection.rs` — absent (the GR2
//!     `Selection2D` / `CellRect { r0, c0, r1, c1 }` the copy serializes over).
//!   • `crates/openapp-platform/src/clipboard.rs:57` — `pub struct Clipboard`
//!     with `set_text` / `get_text` DOES exist (the service SheetView routes
//!     through); the gap is that nothing in the widgets tier CALLS it for a grid
//!     selection.
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence of any
//! marker token must NOT false-green a source-presence guard).
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! Every candidate read resolves to the EMPTY string (the files are absent), so
//! each `assert!(normalized.contains(marker))` fails at the genuine downstream
//! marker-presence assertion (`… must be present, but it is absent`), NOT a
//! compile / setup / proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once GR6-d greens this (the source-presence bodies are swapped for the
//! behavioral spy-clipboard + `model.cell(addr)` bodies), reverting the GR6-d
//! wiring — deleting the `SheetView` TSV copy path, or the paste-back
//! `set_cell` loop, or the `Clipboard::set_text`/`get_text` routing — MUST
//! re-RED it: the copy assertion diverges from `"a\tb\nc\td"` (no serializer),
//! and/or the per-cell paste-back assertions find the model cells still
//! `Empty` (no `set_cell` write). The RED is caused by, and only by, the
//! absent/reverted production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR6-d (SheetView TSV clipboard round-trip) on the
//! `phase7.7-grid-plan` branch — green it ONLY by landing the GR6-d production
//! wiring (the merge-to-`main` gate). See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests are the point".
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR6 (p7-7 GR6-d).
//! ══════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

// ── source-presence harness (references NO crate symbols → always COMPILES) ──
//
// This witness lives in `openapp-widgets` (the tier that hosts `SheetView` + its
// TSV clipboard interop) and READS this crate's source via paths relative to the
// crate manifest dir (`crates/openapp-widgets`). It links against none of the
// grid / model / clipboard symbols — it only reads `.rs` files off disk — so it
// compiles today. The DEFERRED-AUTHORING GR6-d card REPLACES these bodies with
// the behavioral spy-clipboard + `model.cell(addr)` bodies (which DO call the
// real symbols).

use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream marker-presence assertion, NOT by a panic
/// on a read error (a setup-error proxy, forbidden). A genuine read error on a
/// file that DOES exist still panics loudly (a real setup fault, not the RED
/// being measured).
fn read_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Read + concatenate every candidate file that exists, so the greening GR6-d
/// card keeps FILE-LAYOUT freedom (single `sheet_view.rs` vs a `sheet_view/`
/// submodule vs a dedicated `tsv.rs`): the marker only has to be present in SOME
/// candidate. Returns the concatenation already comment-stripped +
/// whitespace-normalized.
fn read_candidates_normalized(candidates: &[&str]) -> String {
    let joined = candidates
        .iter()
        .map(|rel| read_source_or_empty(rel))
        .collect::<Vec<_>>()
        .join("\n");
    normalize_code(&joined)
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (which includes `///` and `//!` doc comments) FIRST, so a marker
/// match is (a) robust to formatting/line-wrapping and (b) cannot false-green on
/// the literal marker appearing inside a doc- or line-comment (the
/// "comment-match" critique). Block comments (`/* … */`) are not stripped; the
/// asserted markers below are distinctive call/escape forms unlikely to recur
/// verbatim in block-comment prose.
///
/// NOTE the TSV delimiter markers `\t` / `\n` below are the two-character source
/// escapes (backslash-`t`, backslash-`n`) as they appear inside a Rust string or
/// char literal (`"\t"`, `'\n'`, …) — NOT actual tab/newline whitespace bytes —
/// so whitespace collapse does not eat them, and they only occur where a TSV
/// serializer/parser names them.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Candidate homes for the GR6-d `SheetView` widget + its TSV clipboard interop in
// the widgets tier. The card may home it as a single file, a `sheet_view/`
// submodule, a dedicated `tsv.rs`, or a `lib.rs` re-export — all covered. (The
// TSV interop MUST live in the widgets tier, not the GR2 engine: the engine is
// painting-free / platform-free — "geometry + state only" per ENTRIES §GR2 — so
// it cannot depend on `openapp-platform`'s `Clipboard`.)
const SHEET_VIEW_CANDIDATES: &[&str] = &[
    "src/sheet_view.rs",
    "src/sheet_view/mod.rs",
    "src/sheet_view/tsv.rs",
    "src/sheet_view/clipboard.rs",
    "src/sheet/mod.rs",
    "src/sheet/tsv.rs",
    "src/tsv.rs",
    "src/lib.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// GR6-d marker 1 — the `SheetView` widget exists in the widgets tier.
//
// GREEN behavioral form (post-GR6-d): the copy/paste test constructs a real
// `SheetView` over a `SparseGridModel` + `Selection2D` and drives its clipboard
// copy/paste paths.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn sheet_view_widget_present() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);
    assert!(
        norm.contains("struct SheetView"),
        "GR6-d: the widgets tier must declare the `SheetView` widget (the \
         Excel-class consumer over GR1 `GridModel` + GR2 `Selection2D`), e.g. in \
         `crates/openapp-widgets/src/sheet_view.rs`. No `struct SheetView` exists \
         in the widgets tier today. (GREEN behavioral form: the round-trip test \
         builds a real `SheetView` and drives its TSV copy/paste over a 2×2 \
         selection.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-d marker 2 — TSV COPY serializes the GR2 selection rect to `\t`/`\n`-
// delimited text THROUGH the platform clipboard service.
//
// Band-aid-immune tie to the EXACT observable `"a\tb\nc\td"`: the serializer
// must join columns with a TAB (`\t`) and rows with a NEWLINE (`\n`), read the
// GR2 selection (`Selection2D` / `CellRect`), and hand the result to
// `Clipboard::set_text`.
//
// GREEN behavioral form (post-GR6-d): with a spy `MockClipboardBackend`
// installed, copying the 2×2 selection makes `Clipboard::get_text()` return
// EXACTLY `"a\tb\nc\td"`.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn tsv_copy_serializes_gr2_selection_through_clipboard() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);

    // Reads the GR2 selection rect (the source of the block to serialize).
    assert!(
        norm.contains("Selection2D") || norm.contains("CellRect"),
        "GR6-d: the SheetView TSV copy path must read the GR2 selection (the \
         `Selection2D` / `CellRect` rect union) to know which block to serialize. \
         No `Selection2D`/`CellRect` reference exists in the widgets tier today. \
         (GREEN behavioral form: copy the `CellRect{{0,0,1,1}}` block.)"
    );

    // The EXACT TSV grammar producing "a\tb\nc\td": TAB between columns, NEWLINE
    // between rows. `\t` (backslash-t) and `\n` (backslash-n) are the two-char
    // source escapes as they appear in a `"\t"` / `'\t'` literal — a `,`-delimited
    // or transposed serializer cannot satisfy BOTH.
    assert!(
        norm.contains("\\t"),
        "GR6-d: the SheetView TSV copy path must join row COLUMNS with a TAB \
         delimiter (`\\t`) — the `\\t` in `a\\tb` of the exact observable \
         `\"a\\tb\\nc\\td\"`. No `\\t` tab-delimiter literal exists in the widgets \
         tier today (checked comment-stripped). A `,`-delimited serializer FAILS \
         the exact-string copy assertion."
    );
    assert!(
        norm.contains("\\n"),
        "GR6-d: the SheetView TSV copy path must join ROWS with a NEWLINE \
         delimiter (`\\n`) — the `\\n` between rows in the exact observable \
         `\"a\\tb\\nc\\td\"`. No `\\n` row-delimiter literal exists in the widgets \
         tier today (checked comment-stripped)."
    );

    // THROUGH the platform clipboard service — the spy point.
    assert!(
        norm.contains("Clipboard::set_text") || norm.contains("set_text"),
        "GR6-d: the SheetView TSV copy path must write the serialized TSV THROUGH \
         the platform clipboard service (`openapp_platform::Clipboard::set_text`, \
         `crates/openapp-platform/src/clipboard.rs`) — the spy point the \
         `MockClipboardBackend` observes. No `Clipboard::set_text` call exists in \
         the widgets tier today. (GREEN behavioral form: the spy buffer reads back \
         EXACTLY `\"a\\tb\\nc\\td\"`.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-d marker 3 — TSV PASTE reads the clipboard, parses the `\t`/`\n` TSV, and
// writes the block back into the `GridModel` via the GR1 `set_cell` mutator.
//
// Band-aid-immune tie to the REAL model buffer: paste must call the GR1 mutator
// `set_cell` (writing genuine cell buffer state), splitting the clipboard text on
// the TSV delimiters read via `Clipboard::get_text`.
//
// GREEN behavioral form (post-GR6-d): after paste at anchor (0,0), the model's
// real cells `model.cell((0,0..=1,1))` carry `a,b,c,d` — asserted on the model,
// not a return value.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn tsv_paste_parses_and_writes_back_into_gridmodel() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);

    // Reads THROUGH the clipboard service (the paste source).
    assert!(
        norm.contains("Clipboard::get_text") || norm.contains("get_text"),
        "GR6-d: the SheetView TSV paste path must read the clipboard THROUGH the \
         platform service (`openapp_platform::Clipboard::get_text`, \
         `crates/openapp-platform/src/clipboard.rs`). No `Clipboard::get_text` \
         call exists in the widgets tier today. (GREEN behavioral form: the spy \
         holds `\"a\\tb\\nc\\td\"`; paste reads it.)"
    );

    // Parses on the TSV delimiters (rows on `\n`, cols on `\t`).
    assert!(
        norm.contains("\\n"),
        "GR6-d: the SheetView TSV paste path must split the clipboard text into \
         ROWS on the NEWLINE delimiter (`\\n`) before writing them back. No `\\n` \
         row-delimiter literal exists in the widgets tier today (checked \
         comment-stripped)."
    );
    assert!(
        norm.contains("\\t"),
        "GR6-d: the SheetView TSV paste path must split each row into COLUMNS on \
         the TAB delimiter (`\\t`). No `\\t` column-delimiter literal exists in the \
         widgets tier today (checked comment-stripped)."
    );

    // Writes REAL buffer state back into the GridModel via the GR1 mutator — the
    // observable the GREEN body asserts on (`model.cell(addr)`), NOT a returned
    // `Vec<Vec<String>>`.
    assert!(
        norm.contains("set_cell"),
        "GR6-d: the SheetView TSV paste path must write the parsed block back into \
         the `GridModel` via the GR1 `set_cell` mutator \
         (`crates/openapp-model/src/grid.rs`) — REAL cell buffer state, keyed by \
         `CellAddr` from the paste anchor. No `set_cell` call exists in the widgets \
         tier today. (GREEN behavioral form: after paste at anchor (0,0), \
         `model.cell((0,0))..model.cell((1,1))` carry `a,b,c,d` — asserted on the \
         model buffer, not a return value. A paste that only RETURNS a parsed grid \
         without calling `set_cell` FAILS this per-cell assertion.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-d BEHAVIORAL value gate (D11 in-place upgrade, landed by p7-7-52).
//
// The source-presence `#[test]`s above pin the MECHANISM shape; the tests below
// pin the load-bearing OBSERVABLE against two REAL buffers — the spy clipboard
// (`MockClipboardBackend` via `with_mock_backend`) and the real `SparseGridModel`
// cell buffer — never a return value, trace, or `NextWake` proxy. These call the
// real `SheetView` / `SparseGridModel` / `Selection2D` / `Clipboard` symbols the
// post-GR1+GR2+p7-7-50 tree now provides. Per the house rule the source-presence
// assertions above are NOT weakened or deleted — the behavioral gate is ADDED
// in-place alongside them, so BOTH the shape gates and the value gate are GREEN.
//
// `SheetView::new` mints a `ScrollController` `Signal`, which binds the
// single-threaded signals runtime (ARCH §4.3 thread affinity). Each test body —
// construction, the `with_mock_backend` install, and the `Clipboard` calls —
// runs inside `common::on_main` so it (and the per-thread mock override) all
// execute on the one singleton worker thread, matching the sibling GR6
// behavioral witnesses (`behav_gr6_sheet_view_virtualization.rs`).
// ════════════════════════════════════════════════════════════════════════════

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::Clipboard;
use openapp_widgets::SheetView;

/// Build a `SparseGridModel` with the 2×2 all-Text value block
/// `a b / c d` at `(0,0)..=(1,1)`.
fn model_2x2_abcd() -> SparseGridModel<CellContent> {
    let model = SparseGridModel::new();
    model.set_cell(
        CellAddr::new(0, 0),
        CellContent::Value(CellValue::Text("a".to_string())),
    );
    model.set_cell(
        CellAddr::new(0, 1),
        CellContent::Value(CellValue::Text("b".to_string())),
    );
    model.set_cell(
        CellAddr::new(1, 0),
        CellContent::Value(CellValue::Text("c".to_string())),
    );
    model.set_cell(
        CellAddr::new(1, 1),
        CellContent::Value(CellValue::Text("d".to_string())),
    );
    model
}

/// The GR2 selection covering exactly the 2×2 block — one
/// `CellRect { r0:0, c0:0, r1:1, c1:1 }`.
fn selection_0_0_to_1_1() -> Selection2D {
    let mut sel = Selection2D::default();
    sel.click(CellAddr { row: 0, col: 0 });
    sel.extend_to(CellAddr { row: 1, col: 1 });
    sel
}

/// The text value stored at `addr`, or `None` when the cell is not an occupied
/// `CellContent::Value(CellValue::Text(_))`. The band-aid-immune model-buffer
/// readback (NOT a paste return value).
fn cell_text(model: &SparseGridModel<CellContent>, row: u32, col: u32) -> Option<String> {
    match model.cell(CellAddr::new(row, col)) {
        Some(CellContent::Value(CellValue::Text(s))) => Some(s),
        _ => None,
    }
}

// COPY: the spy clipboard reads back EXACTLY `"a\tb\nc\td"` — TAB between
// columns, NEWLINE between rows, NO trailing newline. A `,`-delimited,
// transposed, or trailing-`\n` serializer FAILS this exact-string assertion.
#[test]
fn behavioral_copy_serializes_gr2_selection_exact_tsv() {
    on_main(|| {
        let view = SheetView::new(model_2x2_abcd());
        view.set_selection_for_test(selection_0_0_to_1_1());
        with_mock_backend(|| {
            view.copy_selection_to_clipboard()
                .expect("copy writes to the mock clipboard");
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("a\tb\nc\td"),
                "TSV copy is TAB-between-cols / NEWLINE-between-rows, no trailing \\n"
            );
        });
    });
}

// PASTE: with `"a\tb\nc\td"` on the clipboard, `paste_at((0,0))` writes the four
// values back into the REAL model buffer — asserted on `model.cell(addr)`, not a
// return value. A paste that only parses-and-returns, or transposes, FAILS.
#[test]
fn behavioral_paste_parses_and_writes_back_per_cell() {
    on_main(|| {
        let view = SheetView::new(SparseGridModel::new());
        with_mock_backend(|| {
            Clipboard::set_text("a\tb\nc\td").expect("seed the spy clipboard");
            view.paste_at(CellAddr::new(0, 0));
            let model = view.model();
            assert_eq!(cell_text(model, 0, 0).as_deref(), Some("a"), "(0,0) → a");
            assert_eq!(cell_text(model, 0, 1).as_deref(), Some("b"), "(0,1) → b");
            assert_eq!(cell_text(model, 1, 0).as_deref(), Some("c"), "(1,0) → c");
            assert_eq!(cell_text(model, 1, 1).as_deref(), Some("d"), "(1,1) → d");
        });
    });
}

// ROUND-TRIP closure over TWO independent real buffers: the string COPY produced,
// fed back through PASTE, reconstructs the same four cell values. Clear the block
// to `Empty` between the copy and the paste so the write-back is observable
// against a known-blank buffer.
#[test]
fn behavioral_tsv_roundtrip_two_buffers() {
    on_main(|| {
        let view = SheetView::new(model_2x2_abcd());
        view.set_selection_for_test(selection_0_0_to_1_1());
        with_mock_backend(|| {
            // COPY → the spy clipboard holds "a\tb\nc\td".
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(Clipboard::get_text().as_deref(), Some("a\tb\nc\td"));

            // Clear the block to Empty so the paste-back is observable.
            let model = view.model();
            for row in 0..=1 {
                for col in 0..=1 {
                    model.set_cell(CellAddr::new(row, col), CellContent::Empty);
                }
            }
            assert_eq!(model.cell(CellAddr::new(0, 0)), Some(CellContent::Empty));

            // PASTE the clipboard back at (0,0) → the four values return.
            view.paste_at(CellAddr::new(0, 0));
            assert_eq!(cell_text(model, 0, 0).as_deref(), Some("a"));
            assert_eq!(cell_text(model, 0, 1).as_deref(), Some("b"));
            assert_eq!(cell_text(model, 1, 0).as_deref(), Some("c"));
            assert_eq!(cell_text(model, 1, 1).as_deref(), Some("d"));
        });
    });
}

// EDGE: paste is a NO-OP when the clipboard holds no text (`get_text() == None`)
// — the model cells stay untouched (not overwritten with an empty field).
#[test]
fn behavioral_paste_none_is_noop() {
    on_main(|| {
        let view = SheetView::new(model_2x2_abcd());
        with_mock_backend(|| {
            // Fresh mock backend: no text written yet, so get_text() is None.
            assert_eq!(Clipboard::get_text(), None);
            view.paste_at(CellAddr::new(0, 0));
            // The original block is untouched — paste did nothing.
            assert_eq!(cell_text(view.model(), 0, 0).as_deref(), Some("a"));
            assert_eq!(cell_text(view.model(), 1, 1).as_deref(), Some("d"));
        });
    });
}

// EDGE: an `Empty`/non-Value cell inside the copy rect renders as an EMPTY field
// (no panic, no `ContentId` handle leak). Copying a 1×2 block whose right cell is
// Empty yields `"a\t"` — the trailing empty field, TAB-joined.
#[test]
fn behavioral_copy_empty_cell_renders_empty_field() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("a".to_string())),
        );
        // (0,1) is left unoccupied (sparse hole → Empty).
        let view = SheetView::new(model);
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 });
        sel.extend_to(CellAddr { row: 0, col: 1 });
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("a\t"),
                "an Empty cell serializes as an empty field, not a handle or a panic"
            );
        });
    });
}

// The declared v1-optional fill-handle seam: `with_fill_handle` stores the opt-in
// flag (default false), read back via `fill_handle_enabled`. No engine.
#[test]
fn behavioral_fill_handle_seam_is_opt_in_flag_only() {
    on_main(|| {
        let default_view = SheetView::new(SparseGridModel::new());
        assert!(
            !default_view.fill_handle_enabled(),
            "fill handle defaults to disabled"
        );
        let opted_in = SheetView::new(SparseGridModel::new()).with_fill_handle(true);
        assert!(
            opted_in.fill_handle_enabled(),
            "with_fill_handle(true) opts in to the declared seam"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// G2 — PER-PIECE TSV for a DISJOINT (Cmd+click) selection.
//
// SANCTIONED CONTRACT SWAP (F1 → G2): the v1 stance (Cmd+C over a disjoint
// selection copies the covering BOUNDING rect, interior included, pinned by
// `cmd_c_over_disjoint_uses_bounding_rect`) is REPLACED by per-piece export —
// each disjoint rect serializes as its OWN TSV block, blocks ordered row-major
// by top-left corner (ties by column), separated by exactly ONE blank line, and
// the old bounding INTERIOR is GONE. The witnesses below pin the replacement
// with STRONGER arms than the swapped pin (interior-absent + ordering + occupied
// clip + degenerate pieces + paste round-trip), never a mere deletion.
// ════════════════════════════════════════════════════════════════════════════

/// A 2×2 all-Text block `A B / C D` at `(0,0)..=(1,1)` — distinct glyphs so an
/// interior cell leaking into the TSV is unambiguous (a `\t`/`\n`-joined
/// bounding block would contain `B` and `C`; the per-piece corners do not).
fn model_2x2_abcd_distinct() -> SparseGridModel<CellContent> {
    let model = SparseGridModel::new();
    for (r, c, s) in [(0, 0, "A"), (0, 1, "B"), (1, 0, "C"), (1, 1, "D")] {
        model.set_cell(
            CellAddr::new(r, c),
            CellContent::Value(CellValue::Text(s.to_string())),
        );
    }
    model
}

// SINGLE-RECT is UNCHANGED by the swap — byte-identical v1 output. A bounded
// single rect over the 2×2 block still serializes the whole covering rect
// (`A\tB\nC\tD`), exactly as v1 did — the per-piece path is a MULTI-rect-only
// divergence, not a rewrite of the ordinary contiguous copy.
#[test]
fn perpiece_single_rect_is_byte_identical_v1() {
    on_main(|| {
        let view = SheetView::new(model_2x2_abcd_distinct());
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 });
        sel.extend_to(CellAddr { row: 1, col: 1 });
        assert_eq!(sel.rects().len(), 1, "one contiguous rect (not disjoint)");
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("A\tB\nC\tD"),
                "a single contiguous rect is byte-identical to v1 (whole covering \
                 block, TAB/NEWLINE-joined) — the swap is multi-rect-only"
            );
        });
    });
}

// TWO-PIECE disjoint: each corner is its OWN block, separated by exactly ONE
// blank line, and the old bounding INTERIOR (`B` at (0,1), `C` at (1,0)) is
// ABSENT. The sharpest arm of the swap — a bounding-rect serializer FAILS both
// the exact string AND the interior-absent asserts.
#[test]
fn perpiece_two_piece_disjoint_blocks_separator_interior_absent() {
    on_main(|| {
        let view = SheetView::new(model_2x2_abcd_distinct());
        // Cmd+click grammar: click (0,0), then add_disjoint (1,1) — two 1×1 rects.
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 });
        sel.add_disjoint(CellAddr { row: 1, col: 1 });
        assert_eq!(sel.rects().len(), 2, "two disjoint rects");
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            let tsv = Clipboard::get_text().expect("copied text");
            assert_eq!(
                tsv, "A\n\nD",
                "each disjoint piece is its own TSV block, joined by exactly ONE \
                 blank line — NOT the bounding 2×2 block"
            );
            assert!(
                !tsv.contains('B') && !tsv.contains('C'),
                "the old bounding INTERIOR cells (0,1)=B and (1,0)=C must NOT \
                 appear in a per-piece export (they lie between the pieces)"
            );
        });
    });
}

// THREE-PIECE ORDERING: pieces are inserted OUT of row-major order (insertion
// order (2,0), (0,3), (0,1)) yet export row-major by top-left corner, TIES by
// column — so the row-0 pieces come first, ordered (0,1) before (0,3), and the
// row-2 piece last. Proves the widget-tier sort (engine `rects()` order is NOT
// relied on).
#[test]
fn perpiece_three_piece_ordering_row_major_ties_by_column() {
    on_main(|| {
        let model = SparseGridModel::new();
        for (r, c, s) in [(2, 0, "R"), (0, 3, "Q"), (0, 1, "P")] {
            model.set_cell(
                CellAddr::new(r, c),
                CellContent::Value(CellValue::Text(s.to_string())),
            );
        }
        let view = SheetView::new(model);
        // Insertion order deliberately NOT row-major: (2,0), then (0,3), (0,1).
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 2, col: 0 });
        sel.add_disjoint(CellAddr { row: 0, col: 3 });
        sel.add_disjoint(CellAddr { row: 0, col: 1 });
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("P\n\nQ\n\nR"),
                "pieces export row-major by top-left corner (row 0 before row 2), \
                 ties by column ((0,1)=P before (0,3)=Q) — independent of \
                 insertion order"
            );
        });
    });
}

// WHOLE-AXIS PIECE clipped to the model's OCCUPIED extent: a `select_col` in a
// disjoint mix materializes ONLY the occupied rows of that column (0..=2 here),
// never the 1M-row address space. The byte-exact assertion is the anti-blowup
// pin — an unclipped whole-axis iterate would hang / OOM, and a skip-the-piece
// implementation would drop `x0/x1/x2`.
#[test]
fn perpiece_whole_axis_piece_clipped_to_occupied_extent() {
    on_main(|| {
        let model = SparseGridModel::new();
        // (0,0)=H (a bounded single-cell piece); col 2 occupied at rows 0..=2.
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("H".to_string())),
        );
        for (r, s) in [(0u32, "x0"), (1, "x1"), (2, "x2")] {
            model.set_cell(
                CellAddr::new(r, 2),
                CellContent::Value(CellValue::Text(s.to_string())),
            );
        }
        // Occupied extent: rows 0..=2, cols 0..=2.
        let view = SheetView::new(model);
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 }); // bounded {0,0}
        sel.select_col(2); // whole-axis {r0:0, c0:2, r1:MAX, c1:2}
        assert_eq!(sel.rects().len(), 2, "one bounded + one whole-column rect");
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("H\n\nx0\nx1\nx2"),
                "the whole-column piece clips to the OCCUPIED rows (0..=2), \
                 materializing x0/x1/x2 only — never the unbounded axis"
            );
        });
    });
}

// DEGENERATE single-cell pieces: an OCCUPIED single-cell piece and an
// UNOCCUPIED single-cell piece each become their own block — the unoccupied one
// an EMPTY field — still separated by exactly one blank line. Pins the
// empty-block edge (no panic, no piece collapse).
#[test]
fn perpiece_degenerate_single_cell_pieces() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("a".to_string())),
        );
        // (5,5) is left UNOCCUPIED (sparse hole → empty field).
        let view = SheetView::new(model);
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 });
        sel.add_disjoint(CellAddr { row: 5, col: 5 });
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("a\n\n"),
                "an occupied 1×1 piece ('a') and an unoccupied 1×1 piece (empty \
                 field) each stay their own block, one blank line between"
            );
        });
    });
}

// PASTE INTERPLAY (documented round-trip semantic): Cmd+V pastes the clipboard
// text LITERALLY, so the per-piece blank SEPARATOR line lands as an EMPTY ROW.
// Copy the two-piece `A\n\nD`, paste at a fresh anchor, and the middle row is a
// single Empty-text cell — the documented "we do strictly more than Excel
// (which refuses multi-range copy outright)" semantic.
#[test]
fn perpiece_paste_interplay_blank_separator_is_empty_row() {
    on_main(|| {
        let view = SheetView::new(model_2x2_abcd_distinct());
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 });
        sel.add_disjoint(CellAddr { row: 1, col: 1 });
        view.set_selection_for_test(sel);
        with_mock_backend(|| {
            view.copy_selection_to_clipboard().expect("copy");
            assert_eq!(Clipboard::get_text().as_deref(), Some("A\n\nD"));

            // Paste literally at a fresh anchor (10,0): the blank line is an empty row.
            view.paste_at(CellAddr::new(10, 0));
            let model = view.model();
            assert_eq!(cell_text(model, 10, 0).as_deref(), Some("A"), "row 0 → A");
            assert_eq!(
                cell_text(model, 11, 0).as_deref(),
                Some(""),
                "the blank separator line pastes as an EMPTY ROW (one empty cell)"
            );
            assert_eq!(cell_text(model, 12, 0).as_deref(), Some("D"), "row 2 → D");
        });
    });
}
