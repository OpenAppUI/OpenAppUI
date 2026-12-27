//! INTENTIONAL RED — phase7.7 GR1 witness (GridModel: the sparse 2D cell model tier).
//!
//! EXPECTED TO FAIL until phase7.7 GR1 (`GridModel` / `SparseGridModel` /
//! `GridChange` / `CellAddr` / `CellContent` tier) lands the synchronous-emit
//! `set_cell` mutator in `crates/openapp-model/src/grid.rs`.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GR1 is a genuine GREENFIELD tier: NO `GridModel` / `SparseGridModel` /
//! `GridChange` / `CellAddr` / `CellContent` symbol exists
//! anywhere under `crates/` today (only the ENTRIES.md prose,
//! `docs/build/phase7.7/ENTRIES.md` §"GR1"). The module that must host it —
//! `crates/openapp-model/src/grid.rs` — does not exist. The sibling
//! synchronous-emit precedent GR1 mirrors is `VecModel`:
//!   - `crates/openapp-model/src/vec_model.rs:89`  (`push`  — read live state,
//!     mutate, then `notifier.notify(&change)` INSIDE the call, DD-03a), and
//!   - `crates/openapp-model/src/vec_model.rs:129` (`update` — the in-place cell
//!     analogue: mutate `items[index]`, then synchronous `notify`).
//! The reused notifier substrate is `Notifier<C>` at
//! `crates/openapp-model/src/subscription.rs:176` (already a generic,
//! crate-private registry + DD5 re-entrant guard — reusable verbatim as
//! `Notifier<GridChange>`). The `GridChange` shape mirrors `TableChange` at
//! `crates/openapp-model/src/table.rs:80` (`#[non_exhaustive]` + `#[derive(Debug,
//! PartialEq)]`). The lib.rs re-export slots beside
//! `crates/openapp-model/src/lib.rs:77` (`pub use table::{… TableChange …}`) /
//! `:79` (`pub use vec_model::VecModel;`).
//!
//! ── The band-aid-immune observable this witness gates ───────────────────────
//! The EXECUTION-tier behavioral proof (authored once the tier exists — see the
//! "Greening mechanism" note below) subscribes a spy closure that records every
//! delivered `&GridChange` into a `Vec<GridChange>` buffer THROUGH the genuine
//! `SparseGridModel::subscribe` seam, calls
//!   `model.set_cell(CellAddr { row: 2, col: 3 }, …)`,
//! and asserts the captured buffer EQUALS exactly
//!   `[GridChange::CellUpdated { row: 2, col: 3 }]`
//! and that it was populated SYNCHRONOUSLY — the buffer is non-empty the instant
//! `set_cell` returns, before any tick/flush (mirroring the `VecModel`
//! synchronous-emit contract witnessed in
//! `tests/witness_vecmodel_mutation_emits_exact_change_sequence.rs`). That is a
//! real spy-buffer contents + order + synchronicity observable — never a return
//! value or trace proxy.
//!
//! ── Why THIS witness is SOURCE-PRESENCE (AP#15 idiom), not behavioral ───────
//! For an ABSENT symbol you cannot call it in compiling code, so a behavioral
//! spy-buffer test referencing `openapp_model::SparseGridModel` would fail to
//! COMPILE — a compile error, NOT the genuine downstream assertion. The house
//! AP#15 idiom for a documented-but-absent tier is a SOURCE-PRESENCE diagnostic
//! (precedent:
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`):
//! this file references NO crate symbols (only `std::fs` + `env!`), so it
//! COMPILES today and FAILS at a genuine `assert!` when run — the grid module is
//! absent. It pins the exact wiring chain that MAKES the behavioral observable
//! above true, band-aid-hardened by a body-proximity check that `set_cell`'s
//! body itself performs the synchronous `notify(&GridChange::CellUpdated { … })`
//! (so a stub that satisfies the signatures without emitting cannot green it).
//!
//! ── Greening mechanism (traced end-to-end to the observable) ────────────────
//! GR1 lands `crates/openapp-model/src/grid.rs`:
//!   - `CellAddr { row: u32, col: u32 }`;
//!   - `#[non_exhaustive] #[derive(Debug, PartialEq)] enum GridChange` with a
//!     `CellUpdated { row: u32, col: u32 }` variant (PartialEq is load-bearing:
//!     the behavioral spy asserts `buffer == [CellUpdated{…}]`);
//!   - `SparseGridModel<C = CellContent>` owning a `Notifier<GridChange>`;
//!   - `fn set_cell(&self, addr: CellAddr, content: C)` that inserts the cell,
//!     stamps versions, then `self.notifier.notify(&GridChange::CellUpdated {
//!     row: addr.row, col: addr.col })` INSIDE the call before returning;
//!   - `fn subscribe(&self, listener: impl FnMut(&GridChange)) -> Subscription` delegating
//!     to the reused `Notifier<GridChange>`.
//! Once that lands, every `assert!` below greens AND the execution-tier
//! behavioral spy-buffer witness passes.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! After GR1 greens this: reverting the `set_cell` synchronous `notify` (or the
//! grid module) must RE-RED it. The body-proximity check re-fails the instant
//! the `notify(&GridChange::CellUpdated …)` is removed from `set_cell`'s body,
//! and the module/re-export checks re-fail if `grid.rs` is reverted.
//!
//! ── DO NOT delete. DO NOT #[ignore]. DO NOT weaken/invert the assertions. ────
//! This is an intentional, un-`#[ignore]`'d RED on the phase branch
//! `phase7.7-grid-plan`; greening it BY LANDING the GR1 wiring is the merge gate
//! (docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point"). It is NOT
//! a CI failure to be "fixed" by editing the test.
//!
//! Registry: docs/build/phase7.7/INDEX.md (RED-test registry, entry GR1).

// This file references NO crate symbols — only `std::fs` + `env!` — so it
// COMPILES today (the whole GR1 tier is absent) and FAILS at the assertions
// below when run.

/// Absolute path to a file relative to this crate's manifest dir
/// (`crates/openapp-model`).
fn manifest_path(relative: &str) -> String {
    format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative)
}

/// Read a crate-relative source file, or `None` if it does not exist.
fn read_if_exists(relative: &str) -> Option<String> {
    std::fs::read_to_string(manifest_path(relative)).ok()
}

/// Concatenated raw source of the GR1 grid model module — the flat
/// `src/grid.rs` and/or every `.rs` under a `src/grid/` submodule directory.
///
/// Empty string when neither exists (the greenfield state today). Reading a
/// submodule directory is supported because the GR1 spec allows either a flat
/// `grid.rs` or a `grid/` submodule.
fn read_grid_module() -> String {
    let mut acc = String::new();
    if let Some(s) = read_if_exists("src/grid.rs") {
        acc.push_str(&s);
        acc.push('\n');
    }
    if let Ok(entries) = std::fs::read_dir(manifest_path("src/grid")) {
        let mut files: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "rs").unwrap_or(false))
            .collect();
        files.sort();
        for p in files {
            if let Ok(s) = std::fs::read_to_string(&p) {
                acc.push_str(&s);
                acc.push('\n');
            }
        }
    }
    acc
}

/// Drop whole-line comments (`//`, `///`, `//!`) so a doc-comment / prose
/// mention of a spec'd literal cannot false-green a source-presence assertion
/// (the AP#15 "comment-match" robustness fix). Keeps line structure intact for
/// the body-proximity check.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized grid-module source.
fn grid_norm() -> String {
    normalize_ws(&strip_line_comments(&read_grid_module()))
}

/// True iff `body_needle` appears on one of the `window` lines AT OR AFTER the
/// first line containing `decl_needle` — i.e. inside that declaration's body.
/// Operates on comment-stripped source so a doc-comment cannot satisfy it, and
/// anchors on `decl_needle` so a `notify` emitted from a DIFFERENT method
/// (e.g. `insert_rows`) does not false-green `set_cell`'s synchronous emit.
fn body_contains_after(decl_needle: &str, body_needle: &str, window: usize) -> bool {
    let stripped = strip_line_comments(&read_grid_module());
    let lines: Vec<&str> = stripped.lines().collect();
    let Some(idx) = lines.iter().position(|l| l.contains(decl_needle)) else {
        return false;
    };
    let end = (idx + window).min(lines.len());
    lines[idx..end].iter().any(|l| l.contains(body_needle))
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. The grid module exists and lib.rs re-exports the GR1 tier.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn grid_module_exists_and_lib_reexports_the_tier() {
    let grid = read_grid_module();
    assert!(
        !grid.trim().is_empty(),
        "phase7.7 GR1: the sparse 2D cell model tier must live in \
         crates/openapp-model/src/grid.rs (or a src/grid/ submodule), but no \
         grid module source exists — GR1 is greenfield today (gap: \
         docs/build/phase7.7/ENTRIES.md §GR1; sibling precedent \
         src/vec_model.rs:89)"
    );

    let lib = normalize_ws(&strip_line_comments(
        &read_if_exists("src/lib.rs").expect("openapp-model/src/lib.rs must exist"),
    ));
    for symbol in ["SparseGridModel", "GridChange", "CellAddr"] {
        assert!(
            lib.contains(symbol),
            "phase7.7 GR1: src/lib.rs must re-export `{symbol}` (parallel to the \
             `pub use table::{{… TableChange …}}` / `pub use vec_model::VecModel;` \
             exports at lib.rs:77/:79), but `{symbol}` is absent from lib.rs"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. CellAddr { row: u32, col: u32 } — the sparse (row, col) address.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn cell_addr_is_row_col_u32() {
    let grid = grid_norm();
    assert!(
        grid.contains("struct CellAddr"),
        "phase7.7 GR1: the grid module must define `struct CellAddr` (the sparse \
         (row, col) cell address), but it is absent"
    );
    assert!(
        grid.contains("row: u32") && grid.contains("col: u32"),
        "phase7.7 GR1: `CellAddr` must carry `row: u32` and `col: u32` fields \
         (the million-row/col address space), but the u32 row/col fields are absent"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. GridChange — exhaustive (policy P1) + #[derive(… PartialEq …)] with the
//    CellUpdated { row, col } variant. PartialEq is load-bearing: the
//    behavioral spy asserts `buffer == [GridChange::CellUpdated { … }]`.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn grid_change_is_exhaustive_partialeq_with_cell_updated() {
    let grid = grid_norm();
    assert!(
        grid.contains("enum GridChange"),
        "phase7.7 GR1: the grid module must define `enum GridChange` (the \
         TableChange-shaped change channel, src/table.rs:80), but it is absent"
    );
    assert!(
        !grid.contains("#[non_exhaustive] pub enum GridChange"),
        "phase7.7 GR1: `GridChange` must be exhaustive (policy P1, the TableChange \
         shape), but it carries `#[non_exhaustive]`"
    );
    assert!(
        grid.contains("PartialEq"),
        "phase7.7 GR1: `GridChange` must `#[derive(Debug, PartialEq)]` — PartialEq \
         is LOAD-BEARING: the behavioral spy asserts `buffer == \
         [GridChange::CellUpdated {{ … }}]`. No `PartialEq` derive is present"
    );
    assert!(
        grid.contains("CellUpdated"),
        "phase7.7 GR1: `GridChange` must declare the `CellUpdated {{ row: u32, \
         col: u32 }}` variant that `set_cell` emits, but no `CellUpdated` variant \
         is present"
    );
    assert!(
        grid.contains("CellUpdated { row: u32, col: u32 }"),
        "phase7.7 GR1: the `CellUpdated` variant must carry `{{ row: u32, col: u32 \
         }}` so a listener repaints exactly that cell, but the u32 row/col payload \
         shape is absent"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. SparseGridModel owns a Notifier<GridChange> — the reused substrate
//    (subscription.rs:176), mirroring VecModel's `Notifier<ListChange>`.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn sparse_grid_model_owns_grid_change_notifier() {
    let grid = grid_norm();
    assert!(
        grid.contains("struct SparseGridModel"),
        "phase7.7 GR1: the framework-default `struct SparseGridModel` (the sparse \
         `VecModel` sibling) must exist in the grid module, but it is absent"
    );
    assert!(
        grid.contains("Notifier<GridChange>"),
        "phase7.7 GR1: `SparseGridModel` must own a `Notifier<GridChange>` — the \
         crate-private substrate reused verbatim from src/subscription.rs:176 \
         (the same wiring `VecModel` uses for `Notifier<ListChange>`). No \
         `Notifier<GridChange>` field is present"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. THE CORE: set_cell(&self, addr: CellAddr, …) SYNCHRONOUSLY notifies
//    GridChange::CellUpdated INSIDE its own body. This is the band-aid-immune
//    pin — the body-proximity check binds the `notify(&GridChange::CellUpdated
//    { … })` call to `set_cell`'s body, so a signature-only stub cannot green it.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn set_cell_synchronously_notifies_cell_updated_inside_its_body() {
    let grid = grid_norm();
    assert!(
        grid.contains("fn set_cell(&self, addr: CellAddr"),
        "phase7.7 GR1: `SparseGridModel` must declare `fn set_cell(&self, addr: \
         CellAddr, …)` — a `&self` interior-mutability mutator like \
         `VecModel::update` (src/vec_model.rs:129). The spec'd signature is absent"
    );
    // The band-aid-immune core: the synchronous emit must live INSIDE set_cell's
    // body — not merely somewhere in the module (an `insert_rows` notify must not
    // false-green this). `set_cell` reads/mutates, then notifies before returning.
    assert!(
        body_contains_after("fn set_cell", "notify(&GridChange::CellUpdated", 40),
        "phase7.7 GR1: `set_cell` must SYNCHRONOUSLY emit its change — its body \
         must call `self.notifier.notify(&GridChange::CellUpdated {{ row: \
         addr.row, col: addr.col }})` INSIDE the call, before returning (DD-03a, \
         mirroring VecModel src/vec_model.rs:129-133). No \
         `notify(&GridChange::CellUpdated …)` call is present within set_cell's \
         body — a deferred/queued/tick-based emit or a signature-only stub would \
         fail HERE, which is exactly what makes the behavioral spy-buffer \
         observable (buffer non-empty the instant set_cell returns) reachable"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. subscribe(&self, listener: impl FnMut(&GridChange)) -> Subscription — delegates to
//    the reused Notifier<GridChange>, so the spy in the behavioral witness is
//    registered THROUGH the genuine seam every emit is delivered on.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn subscribe_delegates_to_the_grid_change_notifier() {
    let grid = grid_norm();
    assert!(
        grid.contains("fn notifier(&self) -> Notifier<GridChange>"),
        "phase7.7 GR1 / w6-13a: `SparseGridModel` must hand out its one publisher \
         (`fn notifier(&self) -> Notifier<GridChange>`), from which `subscribe` is \
         provided, so the behavioral spy registers through the genuine seam. The \
         signature is absent"
    );
    assert!(
        body_contains_after(
            "fn notifier(&self) -> Notifier<GridChange>",
            "self.notifier.clone()",
            4
        ),
        "phase7.7 GR1 / w6-13a: `notifier()` must return the reused \
         `Notifier<GridChange>` itself (`self.notifier.clone()`, a handle to the \
         same publisher every emit goes through)"
    );
}
