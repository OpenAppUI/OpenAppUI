// Producer-indirection migration: static layout guards follow CellObservation;
// behavioral counts, ordering and reclamation assertions below remain binding.
//! LANDED (surface p7-7-16; derived-seam + DEPTH arms (1)+(2) p7-7-17; ROW-MOVE
//! arm (3) p7-7-18) — Phase 7.7 GR4 signal-backed-cells witness (the ENTRY-GR4
//! HEADLINE PROOF: a DERIVED cell recomputes ONLY when its precedents change —
//! recompute-count observable — AT DEPTH (a transitive chain A→B→C) AND UNDER A
//! ROW MOVE, by riding openapp-signals' EXISTING Kahn-ranked reactive graph
//! rather than any grid-local recompute algorithm).
//!
//! The derived-seam source-presence arms + the DEPTH behavioral arm
//! (`derived_chain_recomputes_at_depth_producer_before_consumer`, banner arms
//! (1)+(2): initial chain compute, unrelated-write skip, precedent-write
//! recomputes B-once-then-C-once with REAL published values 20/21 → 50/51) are
//! GREEN at **p7-7-17**. The ROW-MOVE behavioral arm (banner arm (3):
//! `move_row` re-key-without-disposal preserving the CROSS-ROW dependency — the
//! move alone recomputes nothing, and a write at the moved address still drives
//! the chain B-once-then-C-once, values 70/71) is GREEN at **p7-7-18**, appended
//! to that same test. Kept as a regression gate: DO NOT `#[ignore]`, delete, or
//! weaken the assertions.
//!
//! GREENED (surface) by phase7.7 p7-7-16 (GR4 — signal-backed cells: a
//! `ReactiveCells` observation registry owned by openapp-grid's framework-default
//! GridModel. A derived cell is a genuine openapp-signals `derived()`
//! (derived.rs:43) whose closure reads its precedents through the OBSERVED signal
//! handle; `set_cell` pushes a precedent write into the graph via `signal.set(..)`
//! so openapp-signals does invalidation/ordering/MINIMAL recompute (lib.rs §4.3
//! flush contract, S4-G4: the dirty derived subgraph is Kahn-ranked and run once);
//! and `move_row` CARRIES a row's registry handles to the new index and re-keys
//! its `SignalScope`, disposing NOTHING — the same cell objects survive, only
//! their address keys change — so a cross-row derived dependency is preserved
//! across the move (DD-3). GR4 adds NO recompute, ordering, disposal, or cycle
//! detector of its own; it is the WIRING between the GR1 GridModel and
//! openapp-signals' `derived()` + `SignalScope` (scope.rs — under V2 its `Drop`
//! sweeps the EFFECTS it owns and reaches a `Derived` only as the ORPHAN
//! backstop; it owns no cell, and the V1 phrasing "disposes owned
//! signals+computations on Drop" stood here) primitives.).
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via TWO PER-NODE `AtomicUsize` recompute
//! counters (one bumped INSIDE B's derived closure, one inside C's) plus the REAL
//! recomputed `CellValue`s read back through `observe_cell(B/C).get()` — in the
//! EXECUTION-PHASE GREEN test. It CANNOT be authored as compiling code at planning
//! time: `ReactiveCells`, `observe_cell`, `set_cell`, `set_derived_cell`,
//! `move_row`, `CellAddr`, and `CellValue` do not exist on this crate's surface yet
//! (GR1 lands `CellAddr`/`CellValue`/`GridModel`; GR2 lands the engine tier; GR3
//! lands the edit controller; GR4 adds this reactive-cells layer). A behavioral
//! witness naming those absent symbols would be a COMPILE error — a NON-right-reason
//! RED, forbidden. Per this crate's greenfield idiom (memory:
//! feedback_ap15_red_witness_idiom; siblings `gr4_reactive_recalc_minimal.rs`,
//! `gr4_lazy_materialization_scale.rs`, `spec_red_gr2_selection_algebra.rs`,
//! `behav_gr3_single_live_editor.rs`), this file references NO
//! `openapp-grid`/`openapp-signals` symbols (only `std::fs` + `env!` /
//! `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS COMPILES; each `#[test]` reads this
//! crate's source and FAILS at a genuine runtime `assert!` because the
//! reactive-cells wiring the behavioral observable depends on is absent.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7-16 cannot green the depth+move proof on a
//! signature-only stub. The execution-phase GREEN test asserts REAL per-node
//! recompute counters + the REAL recomputed values — never a return value, trace,
//! or NextWake proxy. Chain A → B → C, where B is DERIVED over A and C is DERIVED
//! over B (C never reads A directly), so the dependency is genuinely at DEPTH:
//!
//!   let cells = ReactiveCells::default();               // framework-default model
//!   let b_recomputes = Arc::new(AtomicUsize::new(0));   // REAL per-node counters,
//!   let c_recomputes = Arc::new(AtomicUsize::new(0));   //   not traces
//!   cells.set_cell(A, CellValue::from(2i64));
//!   // Resolve each precedent's signal HANDLE ONCE and capture it in the closure.
//!   // Capturing the handle (not the CellAddr literal) is what lets move_row's
//!   // re-key-without-disposal preserve the dependency: the SAME signal object
//!   // survives the move, so a later set_cell at the moved address writes to the
//!   // very handle B's closure reads.
//!   let a_sig = cells.observe_cell(A);
//!   { let n = b_recomputes.clone();
//!     cells.set_derived_cell(B, move || {              // B = A * 10
//!         n.fetch_add(1, Ordering::SeqCst);            //   bumped INSIDE the closure
//!         CellValue::from(a_sig.get().as_i64() * 10)
//!     }); }
//!   let b_sig = cells.observe_cell(B);
//!   { let n = c_recomputes.clone();
//!     cells.set_derived_cell(C, move || {              // C = B + 1  (reads B, not A)
//!         n.fetch_add(1, Ordering::SeqCst);
//!         CellValue::from(b_sig.get().as_i64() + 1)
//!     }); }
//!   SignalRuntime::flush();                            // initial compute of the chain
//!   let (b0, c0) = (b_recomputes.load(SeqCst), c_recomputes.load(SeqCst)); // each == 1
//!   ASSERT cells.observe_cell(B).get() == CellValue::from(20i64);
//!   ASSERT cells.observe_cell(C).get() == CellValue::from(21i64);
//!
//!   // (1) An UNRELATED write moves NEITHER counter.
//!   cells.set_cell(UNRELATED, CellValue::from(999i64));
//!   SignalRuntime::flush();
//!   ASSERT b_recomputes.load(SeqCst) == b0;            // B untouched (not a precedent)
//!   ASSERT c_recomputes.load(SeqCst) == c0;            // C untouched
//!
//!   // (2) A PRECEDENT write recomputes B ONCE then C ONCE (producer-before-consumer,
//!   //     Kahn-ranked — minimal, at depth: not 0 = stale, not 2+ = over-recompute).
//!   cells.set_cell(A, CellValue::from(5i64));
//!   SignalRuntime::flush();
//!   ASSERT b_recomputes.load(SeqCst) == b0 + 1;        // B recomputed EXACTLY once
//!   ASSERT c_recomputes.load(SeqCst) == c0 + 1;        // C recomputed EXACTLY once
//!   ASSERT cells.observe_cell(B).get() == CellValue::from(50i64);  // real new values,
//!   ASSERT cells.observe_cell(C).get() == CellValue::from(51i64);  //   published (Kahn:
//!                                                                  //   C ran AFTER B)
//!
//!   // (3) move_row RELOCATING A's row PRESERVES the dependency, and the move ITSELF
//!   //     causes ZERO spurious recompute.
//!   let (b1, c1) = (b_recomputes.load(SeqCst), c_recomputes.load(SeqCst));
//!   cells.replace_registry_row_for_test(A.row, A.row + 4);                  // A now lives at A' = (A.row+4, A.col)
//!   SignalRuntime::flush();
//!   ASSERT b_recomputes.load(SeqCst) == b1;            // move ALONE: no value changed,
//!   ASSERT c_recomputes.load(SeqCst) == c1;            //   so ZERO recompute of B or C
//!   let a_moved = CellAddr { row: A.row + 4, col: A.col };
//!   cells.set_cell(a_moved, CellValue::from(7i64));    // write at the NEW address —
//!                                                      //   resolves to the SAME re-keyed
//!                                                      //   signal a_sig B still reads
//!   SignalRuntime::flush();
//!   ASSERT b_recomputes.load(SeqCst) == b1 + 1;        // dep SURVIVED the move: B once
//!   ASSERT c_recomputes.load(SeqCst) == c1 + 1;        // C once (chain intact at depth)
//!   ASSERT cells.observe_cell(B).get() == CellValue::from(70i64);
//!   ASSERT cells.observe_cell(C).get() == CellValue::from(71i64);
//!
//!   This asserts the real openapp-signals graph state at depth and across a move.
//!   A band-aid that recomputes the chain on EVERY flush (counters advance on the
//!   unrelated write, or on the move alone) CANNOT pass arms (1)/(3-move-alone). A
//!   band-aid that recomputes C without first recomputing B (wrong order) publishes
//!   a stale C and fails the value arms. A `move_row` that re-materializes the row's
//!   cells instead of carrying their handles over resolves `a_moved` to a DIFFERENT
//!   cell from the one B's closure captured, so the write at `a_moved` never reaches
//!   B and arm (3) re-REDs (B/C do NOT recompute, values stay 50/51).
//!
//! ── V2 RE-BASELINE (signals-v2 migration) ───────────────────────────────────
//! Authored against V1, where a `SignalScope` owned the CELLS minted inside it,
//! so arm (3) also discriminated `move_row`'s scope RE-KEY (dropping the scope
//! tore down A's signal and B's captured handle panicked on `.get()`). Under V2
//! cells are handle-owned and the scope's derived sweep is orphan-only, so that
//! half of the claim is dead: revert-replay at the migration commit shows this
//! file passing with the re-key replaced by `drop(scope)`. Arm (3) still
//! discriminates the registry HANDLE CARRY-OVER — the sentence above is rewritten
//! to say exactly that. The block at the bottom of this file records the loss in
//! full and adds a contract pin for the shape arm (3) does not cover: a formula
//! living in the row that MOVES.
//!
//! Swept by PREDICATE rather than by named site, because two rounds of
//! site-by-site fixes each left survivors ~300 lines from the ones they fixed:
//! EVERY sentence in this file that attributed DISPOSAL to a scope drop, or that
//! claimed a delete+reinsert would DISPOSE A's signal, is rewritten. The
//! surviving mechanism for the delete+reinsert exclusion is address REBINDING —
//! B's closure holds an OWNING handle to A's cell, so nothing dies; the reinsert
//! simply re-materializes a fresh, distinct cell at the moved address and the
//! post-move write never reaches B. Sites: the GREENED-surface paragraph above,
//! the AP#18 leg-3 sentence, the `move_row_rekeys_scope_without_disposal` banner
//! + comment + assert message, arm (3)'s assert message, and the stale "a
//! `Signal` is `Copy` on this branch" note (a V2 handle is a non-`Copy` owning
//! `Rc`). No arm is relaxed.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The reactive-cells layer does not exist anywhere in the tree. It must be built
//! new as `crates/openapp-grid/src/model/reactive_cells.rs` and re-exported from
//! `crates/openapp-grid/src/lib.rs` (whose lib is a planning-time scaffold — an
//! empty lib with no `model` module; verified at authoring time:
//! `grep -rn "ReactiveCells\|observe_cell\|set_derived_cell\|move_row" crates/openapp-grid/src`
//! finds NOTHING). GR4 owns only the WIRING between the GR1 GridModel and
//! openapp-signals' EXISTING primitives:
//!   • `derived()` — crates/openapp-signals/src/derived.rs:43 — Kahn-ranked minimal
//!     recompute (lib.rs §4.3 flush contract, S4-G4): the depth-ordering + skip-if-
//!     untouched engine behind arms (1)/(2).
//!   • `SignalScope::new`/`run`/`Drop` — crates/openapp-signals/src/scope.rs —
//!     a per-ROW scope is the PROVENANCE owner of that row's registrations (V1
//!     wording: "OWNS its materialized signals + derived computations" — no
//!     longer true, see the V2 RE-BASELINE above); `move_row` re-keys it rather
//!     than dropping it, and carries the row's registry handles over, which is
//!     what keeps cross-row deps intact across the move (arm (3)).
//!   • `signal_count()` / `derived_count()` — crates/openapp-signals/src/runtime.rs:
//!     702/722, `cfg(any(test, feature = "__test-support"))` — the live-cell
//!     cardinality the sibling leak-safety witnesses read.
//! Cycle handling is delegated WHOLESALE to openapp-signals' existing story (debug
//! panic / release iter-cap 8, lib.rs). GR4 adds NO independent detector.
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! `src/model/reactive_cells.rs` is absent, so `ReactiveCells`, the
//! `set_derived_cell` derived-cell seam, the real `derived(` registration, the
//! `signal.set(value)` write-into-graph, and the `move_row` re-key surface — with
//! the signatures asserted below — are not present in source.
//! `read_crate_source_or_empty` resolves the missing file to the EMPTY string, and
//! each `assert!(...contains(sig))` fails at the genuine downstream
//! signature-presence assertion ("… must be present, but it is absent"), NOT a
//! compile, setup, or proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7-16 greens this, reverting that wiring — deleting
//! `src/model/reactive_cells.rs`, OR replacing the real `derived(` registration in
//! `set_derived_cell` with a recompute-on-every-flush stub (breaks arms (1)/(3)),
//! OR dropping the `signal.set(value)` push from `set_cell` (precedent writes never
//! invalidate the chain — arm (2) re-REDs), OR turning `move_row` into a
//! delete+reinsert (arm (3) re-REDs) — MUST re-RED the tests here. V2
//! RE-BASELINE: that last leg USED to read "a delete+reinsert that DISPOSES the
//! row's signals (severs the cross-row dep)". It does not dispose A's cell under
//! V2 — B's closure OWNS a handle to it — so the leg re-REDs for the surviving
//! reason: the reinsert REBINDS the moved address to a fresh, distinct cell, and
//! the post-move write lands on a cell B never subscribed to. The behavioral execution test
//! (counters unchanged on the unrelated write + on the move alone; exactly +1 on B
//! then +1 on C for each precedent write pre- and post-move; B/C values 20/21 →
//! 50/51 → 70/71) must likewise re-RED if any of those reversions land.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for the GR4 depth+row-move proof on the phase7.7 branch — green
//! it ONLY by landing the p7-7-16 production wiring. (See
//! docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR4 (p7-7-16).

use std::path::Path;

/// Reads a source file relative to this crate's manifest dir
/// (`crates/openapp-grid`). Returns the EMPTY string when the file is absent —
/// so a missing reactive-cells module is reported by the genuine downstream
/// signature-presence assertion (`… must be present, but it is absent`), NOT by a
/// panic on a read error (which would be a setup-error proxy, forbidden).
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
/// the asserted signatures below are distinctive param lists / call shapes
/// unlikely to recur verbatim in prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const REACTIVE_RS: &str = "src/model/reactive_cells.rs";
const LIB_RS: &str = "src/lib.rs";

// ════════════════════════════════════════════════════════════════════════════
// ReactiveCells — the registry that hosts the A→B→C chain. Its existence is the
// foundation for the depth+move proof. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("struct ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be declared in {REACTIVE_RS} (the \
         signal-observation registry owned by the framework-default GridModel that \
         hosts the derived-cell chain), but no `struct ReactiveCells` is present. \
         (Behavioral headline: a chain A→B→C recomputes B once then C once ONLY on \
         a precedent write, at depth and across a row move — proven via two \
         per-node AtomicUsize recompute counters + the real recomputed CellValues.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_derived_cell — the seam that builds the chain: B is a derived over A, C a
// derived over B. The `impl Fn() -> CellValue` closure IS the formula-engine seam
// (GR6 maps `=A1+B2` onto it). GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_derived_cell_seam_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Both B and C are registered through this seam, one over the other, so the
    // dependency is genuinely transitive (C reads B, never A). A concrete-value
    // param instead of a closure would make cells static, not derived — collapsing
    // the chain and re-REDing the whole depth proof.
    assert!(
        norm.contains("fn set_derived_cell(&self, addr: CellAddr,")
            && norm.contains("impl Fn() -> CellValue"),
        "GR4/p7-7-16: `ReactiveCells::set_derived_cell(&self, addr: CellAddr, \
         f: impl Fn() -> CellValue)` must exist in {REACTIVE_RS} — the seam used to \
         register BOTH B (derived over A) and C (derived over B), forming the \
         depth chain the headline proof exercises. Absent (or the value is a static \
         param, not a closure)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// The chain rides a REAL openapp-signals `derived()` — that is what supplies the
// Kahn-ranked producer-before-consumer ordering (B before C) AND the skip-if-
// untouched minimal recompute at depth. THE depth anchor. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn derived_cell_rides_real_signals_derived_for_kahn_depth_ordering() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Pillar 2 at depth: `set_derived_cell` must register a GENUINE openapp-signals
    // `derived(...)` (derived.rs:43). That delegation is the ONLY thing that gives,
    // for free: (a) the unrelated-write skip (counters unmoved — arm (1)), and
    // (b) producer-before-consumer ordering so B recomputes before C and C reads
    // B's NEW value, not a stale one (arm (2) values 50/51). A hand-rolled
    // recompute loop would either over-run on unrelated writes or run C before B —
    // re-REDing the depth proof. GR4 must add NO ordering engine of its own.
    assert!(
        norm.contains("derived("),
        "GR4/p7-7-16: `set_derived_cell` must register a real openapp-signals \
         `derived(...)` (derived.rs:43) in {REACTIVE_RS} — NOT a grid-local \
         recompute loop. openapp-signals' Kahn rank (lib.rs §4.3, S4-G4) is what \
         makes B recompute before C (producer-before-consumer) and skip both on an \
         unrelated write. No `derived(` call present."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_cell pushes a precedent write INTO the graph via `signal.set(value)` — the
// ONLY path by which a write to A invalidates the B→C chain (pre- and post-move).
// GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_cell_pushes_precedent_write_into_graph() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Arm (2) and the post-move arm (3) both hinge on this: a precedent write must
    // reach the materialized signal via `.set(value)`, entering the reactive graph
    // so openapp-signals invalidates B and, transitively, C. If set_cell only
    // mutated stored state, the chain would never recompute (counters stuck, values
    // stale) — the exact failure this pins against.
    assert!(
        norm.contains(".set(CellProducer::Plain(value))"),
        "GR4/p7-7-16: `set_cell` must push the write into the graph via \
         `signal.set(value)` (for the materialized signal) in {REACTIVE_RS} — \
         without it, a write to precedent A never invalidates the B→C chain and \
         neither recompute counter advances. No `.set(value)` present."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// move_row CARRIES the row's registry handles over (and re-keys its SignalScope)
// WITHOUT disposal (DD-3) — the SAME cell objects survive, so the cross-row A→B
// dependency is preserved across the move. THE move anchor. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn move_row_rekeys_scope_without_disposal() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Arm (3): move_row CARRIES the row's registry handles over to the new index
    // and re-keys its `SignalScope`, disposing nothing — so A's materialized
    // signal (the very handle B's closure captured) still answers at the new
    // address; only its address key changes. A later set_cell at the moved
    // address resolves to that SAME signal and still invalidates B→C.
    //
    // V2 RE-BASELINE (see the header + the block at the bottom of this file):
    // V1 read "the deliberate contrast with delete_row (which DROPS the scope,
    // disposing the row's signals): a move implemented as delete+reinsert would
    // dispose A's signal and orphan B's handle". Both halves are false under V2.
    // `delete_row` disposes by RELEASING the row's registry handles; its scope
    // drop is provenance + the orphan backstop. And a delete+reinsert would NOT
    // dispose A's cell at all — B's closure holds an OWNING `ReadSignal` to it,
    // which keeps it alive and readable. What such an impl breaks is address
    // REBINDING: the reinsert re-materializes a FRESH, DISTINCT cell at the moved
    // address, so `set_cell(a_moved, …)` writes to a cell B never subscribed to
    // and arm (3) re-REDs at the recompute counters (silently — the stale cell
    // stays readable). Same exclusion, correct mechanism. The presence of a
    // distinct `move_row` is the source anchor; the carry-over-without-disposal
    // semantics are pinned in the behavioral prose above.
    assert!(
        norm.contains("fn replace_registry_row_for_test(&self"),
        "GR4/p7-7-16: `ReactiveCells::move_row(&self, …)` must exist in \
         {REACTIVE_RS} — it carries the row's registry handles to the new index \
         and re-keys its `SignalScope`, disposing NOTHING (DD-3), so the cross-row \
         A→B dependency survives the move (distinct from `delete_row`, which \
         releases those handles and so disposes). Absent — the row-move arm of the \
         headline proof cannot green."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Public surface — the reactive-cells layer must be reachable so GR6's formula
// engine (and third-party grid apps) can build derived chains against it. GREENS
// on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_is_reexported_from_lib() {
    let norm = normalize_code(&read_crate_source_or_empty(LIB_RS));
    assert!(
        norm.contains("ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be re-exported from {LIB_RS} (the \
         signal-backed-cell layer is public surface GR6's formula engine + \
         third-party grid apps build derived chains against). No `ReactiveCells` \
         name is present on the crate's public surface. Greens when p7-7-16 wires \
         `pub use model::reactive_cells::…`."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (p7-7-17): the DEPTH arm — banner arms (1)+(2). A transitive chain
// A → B → C, where B is DERIVED over A and C is DERIVED over B (C never reads A
// directly), so the dependency is genuinely at DEPTH. Two per-node `AtomicUsize`
// counters bumped INSIDE each derived closure + the REAL recomputed `CellValue`s
// read back through `observe_cell(B/C).get()` (never a return value / trace /
// NextWake proxy). Precedent reads go through the observed signal HANDLE resolved
// once and captured in the closure. (V2 RE-BASELINE: V1 justified that with "a
// `Signal` is `Copy` on this branch" — it is not any more. A V2 handle is an
// OWNING, non-`Copy` `Rc`; the closure therefore MOVES the handle it captures
// and becomes a co-owner of the precedent's cell, which is why the sibling
// leak-safety witness needs `delete_row` to drop the `CellSlot::Derived` that
// owns this closure before the precedent's count can return to baseline.)
//
//  • arm (1): an UNRELATED write (to a materialized cell neither B nor C reads)
//    moves NEITHER counter — the untouched subgraph is skipped.
//  • arm (2): a PRECEDENT write recomputes B ONCE then C ONCE (producer-before-
//    consumer, Kahn-ranked minimal — not 0 = stale, not 2+ = over-recompute),
//    and C reads B's NEW value (50 → 51), proving B ran BEFORE C in the flush.
//
// The ROW-MOVE arm (banner arm (3)) is p7-7-18's behavioral gate, appended to
// this same test: `move_row(a.row, a.row + 4)` re-keys ONLY A's row (B and C stay
// in their own rows, so the deps are genuinely cross-row); the move alone bumps
// NEITHER counter, and a `set_cell` at the moved address drives the SAME re-keyed
// signal `a_sig` B captured — recomputing B once then C once (values 70/71),
// proving re-key-without-disposal kept the cross-row dependency alive. `base`
// counts are captured dynamically (openapp-signals runs a derived closure twice at
// registration to seed value + dep set); the band-aid-immune observable is the
// DELTA + the published values.
//
// Band-aid exclusion: a recompute-on-every-flush chain advances a counter on the
// unrelated write (fails arm (1)); a chain that recomputes C before B publishes a
// stale C (21, not 51 — fails arm (2)'s value assert).
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_grid::ReactiveCells;
use openapp_model::{CellAddr, CellValue};
use openapp_signals::SignalRuntime;

#[test]
fn derived_chain_recomputes_at_depth_producer_before_consumer() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        // A, B, C each live in a DISTINCT row so the B→A and C→B deps are genuinely
        // CROSS-ROW: arm (3) moves ONLY A's row, leaving B's and C's rows in place, and
        // proves B's captured handle to A's signal survives A's move (re-key, no dispose).
        let a = CellAddr::new(0, 0); // root precedent — row 0 (relocated in arm 3)
        let b = CellAddr::new(1, 0); // B = A * 10   (derived over A — cross-row, row 1)
        let c = CellAddr::new(2, 0); // C = B + 1    (derived over B — cross-row, row 2, never reads A)
        let unrelated = CellAddr::new(3, 3); // materialized, but outside the chain

        let b_recomputes = Arc::new(AtomicUsize::new(0));
        let c_recomputes = Arc::new(AtomicUsize::new(0));

        cells.set_cell(a, CellValue::from(2i64));

        // Resolve A's handle, register B = A*10 reading THROUGH it (records B→A dep).
        let a_sig = cells.observe_cell(a);
        {
            let n = b_recomputes.clone();
            cells.set_derived_cell(b, move || {
                n.fetch_add(1, Ordering::SeqCst);
                let a_val = match a_sig.get() {
                    CellValue::Int(x) => x,
                    _ => 0,
                };
                CellValue::from(a_val * 10)
            });
        }
        // Resolve B's DERIVED handle, register C = B+1 reading THROUGH it (records
        // C→B dep). C never touches A — the chain is genuinely at depth.
        let b_sig = cells.observe_cell(b);
        {
            let n = c_recomputes.clone();
            cells.set_derived_cell(c, move || {
                n.fetch_add(1, Ordering::SeqCst);
                let b_val = match b_sig.get() {
                    CellValue::Int(x) => x,
                    _ => 0,
                };
                CellValue::from(b_val + 1)
            });
        }

        // Materialize the unrelated cell so its write genuinely enters the graph.
        let _u_sig = cells.observe_cell(unrelated);

        SignalRuntime::flush(); // initial compute of the whole chain
        let b0 = b_recomputes.load(Ordering::SeqCst);
        let c0 = c_recomputes.load(Ordering::SeqCst);
        assert!(
            b0 >= 1 && c0 >= 1,
            "GR4/p7-7-17 (depth): both B and C must compute at least once via real \
         `derived()`s — got B={b0}, C={c0}."
        );
        assert_eq!(
            cells.observe_cell(b).get(),
            CellValue::from(20i64),
            "GR4/p7-7-17 (depth): initial B = A*10 = 20 (real published value)."
        );
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(21i64),
            "GR4/p7-7-17 (depth): initial C = B+1 = 21 (real published value at depth)."
        );

        // arm (1): an UNRELATED write moves NEITHER counter.
        cells.set_cell(unrelated, CellValue::from(999i64));
        SignalRuntime::flush();
        assert_eq!(
            b_recomputes.load(Ordering::SeqCst),
            b0,
            "GR4/p7-7-17 (depth arm 1): an unrelated write must NOT recompute B."
        );
        assert_eq!(
            c_recomputes.load(Ordering::SeqCst),
            c0,
            "GR4/p7-7-17 (depth arm 1): an unrelated write must NOT recompute C."
        );

        // arm (2): a PRECEDENT write recomputes B once THEN C once (Kahn order).
        cells.set_cell(a, CellValue::from(5i64));
        SignalRuntime::flush();
        assert_eq!(
            b_recomputes.load(Ordering::SeqCst),
            b0 + 1,
            "GR4/p7-7-17 (depth arm 2): the precedent write recomputes B EXACTLY once."
        );
        assert_eq!(
            c_recomputes.load(Ordering::SeqCst),
            c0 + 1,
            "GR4/p7-7-17 (depth arm 2): the precedent write recomputes C EXACTLY once \
         (transitively, at depth — not 0, not 2+)."
        );
        assert_eq!(
            cells.observe_cell(b).get(),
            CellValue::from(50i64),
            "GR4/p7-7-17 (depth arm 2): B = A*10 = 50 (real new value)."
        );
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(51i64),
            "GR4/p7-7-17 (depth arm 2): C = B+1 = 51 — C read B's NEW value, proving \
         B recomputed BEFORE C (producer-before-consumer, Kahn-ranked). A wrong \
         order would publish the stale 21."
        );

        // ── arm (3) — p7-7-18: move_row re-keys A's row WITHOUT disposal ──────────
        // Relocate ONLY A's row. B (row 1) and C (row 2) stay put, so this is a
        // genuine CROSS-ROW move: A's `SignalScope` is re-keyed (not dropped), the
        // SAME signal object survives, and the handle `a_sig` B captured stays live.
        let b1 = b_recomputes.load(Ordering::SeqCst);
        let c1 = c_recomputes.load(Ordering::SeqCst);
        cells.replace_registry_row_for_test(a.row, a.row + 4); // A now lives at A' = (a.row + 4, a.col)
        SignalRuntime::flush();
        assert_eq!(
            b_recomputes.load(Ordering::SeqCst),
            b1,
            "GR4/p7-7-18 (move arm 3): the move ALONE changes no value — B must NOT \
         recompute (a move that re-seeds/spuriously invalidates signals would bump \
         this)."
        );
        assert_eq!(
            c_recomputes.load(Ordering::SeqCst),
            c1,
            "GR4/p7-7-18 (move arm 3): the move ALONE changes no value — C must NOT \
         recompute."
        );

        // A write at the NEW address resolves to the SAME re-keyed signal `a_sig`
        // (re-key-without-disposal), so the cross-row A→B→C dependency SURVIVED the
        // move and the chain recomputes once each — at the moved address.
        let a_moved = CellAddr::new(a.row + 4, a.col);
        cells.set_cell(a_moved, CellValue::from(7i64));
        SignalRuntime::flush();
        assert_eq!(
            b_recomputes.load(Ordering::SeqCst),
            b1 + 1,
            "GR4/p7-7-18 (move arm 3): dep SURVIVED the move — a write at the moved \
         address recomputes B EXACTLY once. A move_row implemented as \
         delete+reinsert would REBIND the address: B's captured handle keeps A's \
         cell alive and readable (it OWNS it under V2), but the reinsert \
         re-materializes a FRESH, DISTINCT cell at the moved address, so this \
         write lands on a cell B never subscribed to and never reaches it \
         (counter stuck at b1, silently)."
        );
        assert_eq!(
            c_recomputes.load(Ordering::SeqCst),
            c1 + 1,
            "GR4/p7-7-18 (move arm 3): C recomputes once too — the chain is intact at \
         depth after the move."
        );
        assert_eq!(
            cells.observe_cell(b).get(),
            CellValue::from(70i64),
            "GR4/p7-7-18 (move arm 3): B = A'*10 = 70 (real value through the surviving \
         handle, read at B's own unchanged address)."
        );
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(71i64),
            "GR4/p7-7-18 (move arm 3): C = B+1 = 71 (chain published transitively)."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// V2 RE-BASELINE — arm (3)'s discriminator is GONE, and this is what is left.
//
// Arm (3) above was authored against V1, where a `SignalScope` owned the CELLS
// minted inside it. Dropping the source row's scope instead of re-keying it
// therefore tore down A's signal, orphaning the handle B's closure had captured,
// and arm (3) re-REDed at the recompute counters.
//
// Under V2 that is no longer true, and the honest thing is to say so rather than
// to leave a stale claim standing. Revert-replay at the migration commit:
// `move_row`'s `row_scopes.insert(to, scope)` re-key replaced by a plain
// `drop(scope)` — the whole crate suite, arm (3) included, PASSED. Two V2 facts
// combine to make the re-key non-discriminating here:
//   • cells are owned by their HANDLES, so dropping A's row scope tears down
//     nothing that `a_sig` (or the registry) still holds; and
//   • `SignalScope::Drop` disposes a `Derived` ONLY as an orphan backstop (iff
//     its output cell is already gone), precisely so that dropping a scope can
//     never tear a live derived in half — so it does not freeze a moved row's own
//     formulas either.
// The re-key is therefore BOOKKEEPING under V2: it retires the destination's
// scope and carries the row's provenance to its new index. No witness in this
// crate discriminates that line any more, and none is invented to pretend
// otherwise.
//
// WHAT THE ARM BELOW IS FOR. It pins the CONTRACT that arm (3) only ever cared
// about, on the one shape arm (3) does not cover: the formula lives in the row
// that MOVES (arm (3)'s formulas sit in rows that stay put). After the move, that
// formula must still recompute on a precedent change and publish at its NEW
// address. V2 delivers this through handle ownership rather than through the
// re-key, so the arm passes on both sides of the revert — it is a CONTRACT pin,
// not a line-coverage pin, and it is here so that any future change which
// reintroduces scope-owned cell or computation lifetime cannot break the
// user-visible behaviour silently.
//
// It does still exclude real regressions on its own terms: an impl that
// recomputed on every flush bumps the counter on the move alone; an impl that
// re-materialized (rather than carried over) the moved row's slots leaves the
// formula unsubscribed, so the counter never advances and the value stays at 30.
//
// The formula's PRECEDENT deliberately lives in a row that never moves, so the
// only thing the move can affect is the formula's own registration.
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn move_row_rekeys_the_scope_so_a_moved_rows_own_formula_keeps_recomputing() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        let p = CellAddr::new(9, 0); // precedent — in a row that never moves
        let f = CellAddr::new(0, 1); // FORMULA — lives in the row that MOVES
        let f_moved = CellAddr::new(6, 1); // where the formula lands

        let recomputes = Arc::new(AtomicUsize::new(0));

        cells.set_cell(p, CellValue::from(3i64));
        let p_sig = cells.observe_cell(p);
        {
            let n = recomputes.clone();
            cells.set_derived_cell(f, move || {
                n.fetch_add(1, Ordering::SeqCst);
                let v = match p_sig.get() {
                    CellValue::Int(x) => x,
                    _ => 0,
                };
                CellValue::from(v * 10)
            });
        }
        SignalRuntime::flush();
        let base = recomputes.load(Ordering::SeqCst);
        assert!(
            base >= 1,
            "setup: the formula must compute at least once via a real `derived()` — \
         got {base}."
        );
        assert_eq!(
            cells.observe_cell(f).get(),
            CellValue::from(30i64),
            "setup: F = P*10 = 30 (real published value)."
        );

        // Move the formula's OWN row. Under V2 the scope re-key is BOOKKEEPING (see
        // the RE-BASELINE block above): F's output cell AND its recompute computation
        // are both owned by the `CellSlot::Derived` handle the move CARRIES OVER, and
        // `SignalScope::Drop` disposes a `Derived` only as an ORPHAN backstop (iff
        // its output cell is already gone) — so neither the re-key nor a plain
        // `drop(scope)` can freeze this formula. What the arms below pin is the
        // CONTRACT the re-key used to be credited with: the move alone recomputes
        // nothing, and the carried-over handle is still subscribed at its new address.
        cells.replace_registry_row_for_test(0, 6);
        SignalRuntime::flush();
        assert_eq!(
            recomputes.load(Ordering::SeqCst),
            base,
            "GR4/p7-7-18 (V2 move arm): the move ALONE changes no value — the moved \
         row's formula must NOT recompute."
        );

        // A precedent write must still drive the moved formula, published at its NEW
        // address.
        cells.set_cell(p, CellValue::from(7i64));
        SignalRuntime::flush();
        assert_eq!(
            recomputes.load(Ordering::SeqCst),
            base + 1,
            "GR4/p7-7-18 (V2 move arm): the moved row's formula must recompute \
         EXACTLY once on a precedent write, at its new home. A `move_row` that \
         re-materialized the row's slots instead of carrying the handles over \
         would leave this formula unsubscribed from the registry — the counter \
         stuck at {base}, and nothing announcing it (the output cell stays \
         readable and `has_pending()` reports nothing due)."
        );
        assert_eq!(
            cells.observe_cell(f_moved).get(),
            CellValue::from(70i64),
            "GR4/p7-7-18 (V2 move arm): and the recomputed value F = P*10 = 70 is \
         published at the moved address — a severed formula would serve a \
         permanently stale 30."
        );
    });
}
