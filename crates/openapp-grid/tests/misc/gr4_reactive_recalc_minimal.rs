// Producer-indirection migration: static layout guards follow CellObservation;
// behavioral counts, ordering and reclamation assertions below remain binding.
//! LANDED (p7-7-16 surface + write-propagation; p7-7-17 derived-recompute) —
//! Phase 7.7 GR4 signal-backed-cells witness (Pillar 2: "the signal graph IS
//! the recalc engine" — a derived cell recomputes EXACTLY ONCE, and only when a
//! precedent changes, by riding openapp-signals' existing reactive graph rather
//! than any grid-local recompute algorithm). The module-surface guards + the
//! write-propagation behavioral arm (`set_cell_write_reaches_the_materialized_
//! signal`) are GREEN at p7-7-16; the derived-recompute BEHAVIORAL arm
//! (`derived_cell_recomputes_exactly_once_and_only_on_precedent_change` — a REAL
//! `AtomicUsize` recompute counter + the REAL recomputed `CellValue`) landed at
//! **p7-7-17**. Kept as a regression gate: DO NOT `#[ignore]`, delete, or weaken
//! the assertions.
//!
//! GREENED (surface + write-propagation) by phase7.7 p7-7-16 (GR4 — signal-backed cells: a
//! `ReactiveCells` observation registry owned by openapp-grid's framework-default
//! GridModel. Observed cells LAZILY materialize a `Signal<CellValue>` minted in
//! their row's `SignalScope`; `set_cell` pushes the write into the graph via
//! `signal.set(value)` iff a signal is materialized; `set_derived_cell` registers
//! a genuine openapp-signals `derived()` whose closure reads precedents via
//! `observe_cell(p).get()`, so invalidation / ordering / minimal-recompute are
//! openapp-signals' job — GR4 adds NO recompute or cycle detector of its own; and
//! `delete_row` RELEASES that row's registry handles — which under V2 own the
//! cells, and for a formula its recompute computation too — and then retires the
//! row's `SignalScope`, for leak-safety).
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via an `AtomicUsize` recompute counter
//! bumped INSIDE the derived-cell closure plus the REAL recomputed `CellValue`
//! read back through `observe_cell(C).get()` — in the EXECUTION-PHASE GREEN test.
//! It CANNOT be authored as compiling code at planning time: `ReactiveCells`,
//! `observe_cell`, `set_cell`, `set_derived_cell`, `delete_row`, `CellAddr`, and
//! `CellValue` do not exist on this crate's surface yet (GR1 lands
//! `CellAddr`/`CellValue`/`GridModel` in `openapp-model`; GR2 lands the engine
//! tier; GR3 lands the edit controller; GR4 adds this reactive-cells layer). A
//! behavioral witness naming those absent symbols would be a COMPILE error — a
//! NON-right-reason RED, forbidden. Per this crate's greenfield idiom (memory:
//! feedback_ap15_red_witness_idiom; siblings `spec_red_gr2_selection_algebra.rs`,
//! `behav_gr3_single_live_editor.rs`), this file references NO `openapp-grid` /
//! `openapp-signals` symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so
//! it ALWAYS COMPILES; each `#[test]` reads this crate's source and FAILS at a
//! genuine runtime `assert!` because the reactive-cells wiring the behavioral
//! observable depends on is absent.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7-16 cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts a REAL recompute counter + the REAL
//! recomputed value — never a return value, trace, or NextWake proxy:
//!
//!   let cells = ReactiveCells::default();           // framework-default model
//!   let recomputes = Arc::new(AtomicUsize::new(0)); // REAL counter, not a trace
//!   // A and B are independent precedents; C = f(A) reads ONLY A.
//!   cells.set_cell(A, CellValue::from(2i64));
//!   cells.set_cell(B, CellValue::from(9i64));       // unrelated to C
//!   {
//!       let n = recomputes.clone();
//!       cells.set_derived_cell(C, move || {
//!           n.fetch_add(1, Ordering::SeqCst);        // bumped INSIDE the closure
//!           CellValue::from(cells.observe_cell(A).get().as_i64() * 10)
//!       });
//!   }
//!   SignalRuntime::flush();                          // initial compute
//!   let base = recomputes.load(Ordering::SeqCst);    // == 1
//!
//!   cells.set_cell(B, CellValue::from(1000i64));      // UNRELATED write
//!   SignalRuntime::flush();
//!   ASSERT recomputes.load() == base;                 // UNCHANGED — B is not a
//!                                                      // precedent of C
//!   cells.set_cell(A, CellValue::from(5i64));          // PRECEDENT write
//!   SignalRuntime::flush();
//!   ASSERT recomputes.load() == base + 1;             // EXACTLY +1 (minimal
//!                                                      // recompute — Kahn-ranked
//!                                                      // once, S4-G4, not 0 and
//!                                                      // not 2+)
//!   ASSERT cells.observe_cell(C).get() == CellValue::from(50i64); // the REAL
//!                                                      // recomputed value is
//!                                                      // published, not stale
//!
//!   // Leak-safety across structure ops (the registry-handle release):
//!   let base_signals = openapp_signals::SignalRuntime::signal_count(); // baseline
//!   let _ = cells.observe_cell(A);   // materializes A's signal in its row scope
//!   assert!(SignalRuntime::signal_count() > base_signals);
//!   cells.retire_registry_row_for_test(A.row);         // releases the row's registry handles
//!   SignalRuntime::drain_graveyard();
//!   assert_eq!(SignalRuntime::signal_count(), base_signals); // returned to base
//!
//!   This asserts the real openapp-signals graph state. A band-aid that recomputes
//!   C on EVERY flush (counter jumps on the unrelated B write) CANNOT pass the
//!   "== base" arm; a band-aid that returns a fresh value from a getter WITHOUT
//!   registering a real `derived()` (so `signal_count` never moves and `delete_row`
//!   disposes nothing) CANNOT pass the leak-safety arm.
//!
//! ── V2 RE-BASELINE (signals-v2 migration) ───────────────────────────────
//! Authored against V1, where a `SignalScope` owned the cells minted inside it,
//! `Signal<T>` was a `Copy` token owning nothing, and reclamation was immediate.
//! V2 moved cell ownership onto the HANDLES (a `derived`'s handle owns its
//! recompute computation too) and DEFERRED reclamation to a graveyard drain.
//! Re-baselined below, each explained at its site:
//!   • the registry's value type is `CellSlot` (Plain/Derived), not
//!     `Signal<CellValue>` — pin STRENGTHENED to demand the discrimination;
//!   • `observe_cell` returns `ReadSignal<CellValue>` (the N2 read/write split);
//!   • counts drain first (house deterministic-count pattern);
//!   • NEW arm `set_cell_on_a_formula_address_replaces_the_formula` pins the
//!     contract the split creates: a literal written at a formula address is
//!     committed AND detaches + disposes the formula, so the address displays
//!     what was written and is an ordinary data cell again (spreadsheet
//!     semantics). Its first form pinned the SHADOW rule instead — commit and
//!     leave the formula defining the display — which is a silent partial write
//!     and left `sheet-demo`'s literal-over-formula edit publishing nothing; the
//!     arm was INVERTED with the production seam, and gained a `derived_count()`
//!     reclamation arm the shadow form had no need of;
//!   • and — swept by PREDICATE, not by named site — every sentence attributing
//!     DISPOSAL to a scope drop, or claiming a delete+reinsert `move_row` would
//!     DISPOSE the row's signals. `SignalScope::Drop` sweeps EFFECTS and reaches
//!     a `Derived` only as the orphan backstop; the disposal is the registry
//!     handle release, and a delete+reinsert's harm is address REBINDING (the
//!     dependent closure owns a handle to the precedent's cell, so nothing dies).
//! No arm is relaxed.
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The reactive-cells layer does not exist anywhere in the tree. It must be built
//! new as `crates/openapp-grid/src/model/reactive_cells.rs` and re-exported from
//! `crates/openapp-grid/src/lib.rs` (whose lib is a planning-time scaffold — an
//! empty lib with no `model` module; verified at authoring time:
//! `grep -rn "ReactiveCells\|observe_cell\|set_derived_cell" crates/` finds
//! NOTHING outside `tests/`). GR4 owns only the WIRING between the GR1 GridModel
//! and openapp-signals' EXISTING primitives — `derived()` (Kahn-ranked minimal
//! recompute, lib.rs §4.3 flush contract), `SignalScope::new/run/Drop` (under V2
//! its drop sweeps the EFFECTS it owns and reaches a `Derived` only as the ORPHAN
//! backstop — it owns no cell; the V1 phrasing "sweeps the computations it owns"
//! stood here), and `signal_count()`/`derived_count()` (cfg(test,__test-support)
//! live-cell cardinality). It adds NO recompute or disposal algorithm of its own
//! — the disposal is the registry HANDLE RELEASE the structure ops perform.
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! `src/model/reactive_cells.rs` is absent, so `ReactiveCells`, the
//! `HashMap<CellAddr, CellObservation>` materialized-cell registry, the
//! per-row `HashMap<u32, Rc<SignalScope>>`, and the `observe_cell` / `set_cell` /
//! `set_derived_cell` / `delete_row` / `move_row` surface — with the signatures
//! asserted below — are not present in source. `read_crate_source_or_empty`
//! resolves the missing file to the EMPTY string, and each
//! `assert!(...contains(sig))` fails at the genuine downstream signature-presence
//! assertion ("… must be present, but it is absent"), NOT a compile, setup, or
//! proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7-16 greens this, reverting that wiring — deleting
//! `src/model/reactive_cells.rs`, OR replacing the real `derived(` registration
//! in `set_derived_cell` with an eager recompute-on-every-flush stub, OR dropping
//! the `signal.set(value)` push from `set_cell` (so writes never enter the graph),
//! OR dropping `delete_row`'s registry-handle release so it disposes nothing — MUST
//! re-RED the tests here. The behavioral execution test (counter unchanged on the
//! unrelated write, exactly +1 on the precedent write, C's value == 50,
//! signal_count back to baseline after delete_row) must likewise re-RED if any of
//! those reversions land.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR4 on the phase7.7 branch — green it ONLY by landing the
//! p7-7-16 production wiring. (See docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED
//! tests are the point".)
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

const REACTIVE_RS: &str = "src/model/reactive_cells.rs";
const LIB_RS: &str = "src/lib.rs";

// ════════════════════════════════════════════════════════════════════════════
// ReactiveCells — the observation registry owned by the framework-default
// GridModel. Sparse materialized-signal map + per-row SignalScope. GREENS on
// p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("struct ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be declared in {REACTIVE_RS} (the \
         signal-observation registry owned by the framework-default GridModel), \
         but no `struct ReactiveCells` is present. (Behavioral acceptance: a \
         derived cell C=f(A) recomputes EXACTLY once, and only when precedent A \
         changes — proven via an AtomicUsize recompute counter + the real \
         recomputed CellValue.)"
    );
}

#[test]
fn materialized_signal_registry_is_sparse_slot_of_cellvalue() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The load-bearing shape for LAZY mass-scale materialization: a SPARSE
    // `HashMap<CellAddr, CellObservation>`. Only OBSERVED cells get an entry, so
    // a million unobserved cells allocate ZERO signals (proven behaviorally via
    // signal_count() staying at baseline). A dense/eager Vec<CellSlot> keyed by
    // address would allocate proportionally and re-RED the mass-scale acceptance —
    // so this exact sparse map is the band-aid-immune anchor.
    //
    // V2 RE-BASELINE (see the header): the value type was `Signal<CellValue>` —
    // ONE writable handle serving both data and formula cells. Under V2
    // `derived()` yields a `ReadSignal`, so that shape is untypeable; it was also
    // dishonest before (a formula cell handed out as writable can be `.set()` by
    // anyone and silently reverted by the next recompute). The pin therefore
    // GAINS a second arm demanding the Plain/Derived discrimination — strictly
    // stronger than what it replaced.
    assert!(
        norm.contains("HashMap<CellAddr, CellObservation>"),
        "GR4/p7-7-16: `ReactiveCells` must hold the materialized-cell registry \
         as `HashMap<CellAddr, CellObservation>` in {REACTIVE_RS} — sparse, so \
         only OBSERVED cells cost a signal (a million unobserved cells allocate \
         none). Absent."
    );
    assert!(
        norm.contains("Plain(CellValue)") && norm.contains("Derived(ReadSignal<CellValue>)"),
        "GR4/p7-7-16 (V2 read/write split): the registry's `CellSlot` must \
         discriminate `Plain(CellValue)` from \
         `Derived(ReadSignal<CellValue>)` in {REACTIVE_RS} — the write handle \
         exists for DATA cells only, because a formula cell's value is defined by \
         its computation. Absent."
    );
}

#[test]
fn per_row_signal_scope_homes_the_rows_computations() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // A per-ROW `SignalScope` homes that row's derived computations: it is the
    // provenance record that attributes a formula to its row rather than to the
    // process-wide default scope, plus the orphan backstop (`SignalScope::Drop`
    // disposes a `Derived` iff its output cell is already gone).
    //
    // V2 RE-BASELINE (see the header): the PIN is unchanged, its RATIONALE is.
    // Under V1 this map owned the row's CELLS and its Drop was `delete_row`'s
    // disposal; under V2 the registry handles own the cells, so the leak-safety
    // arm is held by `delete_row_releases_the_rows_registry_handles`
    // (`gr4_lazy_materialization_scale.rs`) and this pin holds the row-scoped
    // registration.
    assert!(
        norm.contains("HashMap<u32, Rc<SignalScope>>"),
        "GR4/p7-7-16: `ReactiveCells` must own a per-row scope map \
         `HashMap<u32, Rc<SignalScope>>` in {REACTIVE_RS} — the row's `SignalScope` \
         homes its derived computations (backstop sweep + provenance). Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// observe_cell — the consultation point. FIRST call materializes the signal
// (lazily, in the row's scope); later calls return the SAME handle. GREENS on
// p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn observe_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // V2 RE-BASELINE (see the header): the return type was `Signal<CellValue>`.
    // One accessor serves BOTH slot kinds, and `derived()` yields a read-only
    // handle, so `ReadSignal` is the only honest uniform return type; writes go
    // through `set_cell`, where the Plain/Derived distinction is adjudicated. The
    // pin now additionally excludes handing a write surface to a formula cell.
    assert!(
        norm.contains("fn observe_cell(&self, addr: CellAddr) -> CellObservation"),
        "GR4/p7-7-16: `ReactiveCells::observe_cell(&self, addr: CellAddr) -> \
         ReadSignal<CellValue>` must exist in {REACTIVE_RS} — the consultation \
         point that lazily materializes a cell's signal on FIRST call (seeded from \
         the stored value) and returns a read view of the SAME cell thereafter. It \
         is the ONLY materialization path, so an unobserved cell has no signal. \
         Absent (or it returns a WRITABLE `Signal`, which would let a caller write \
         a formula cell behind its computation's back)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_cell — writes stored state + bumps GR1 version counters, THEN pushes the
// write into the graph via `signal.set(value)` IFF a signal is materialized.
// GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("fn set_cell(&self, addr: CellAddr, value: CellValue)"),
        "GR4/p7-7-16: `ReactiveCells::set_cell(&self, addr: CellAddr, value: \
         CellValue)` must exist in {REACTIVE_RS} — it writes stored state + bumps \
         GR1 version counters, THEN pushes the write into the signal graph. Absent."
    );
}

#[test]
fn set_cell_pushes_the_write_into_the_signal_graph() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The write MUST reach the materialized signal via `.set(value)` — that is the
    // ONLY path by which a precedent write invalidates the derived cells that read
    // it. If set_cell only mutated stored state and never called `.set(value)`,
    // the derived cell's closure would never re-run (recompute counter stuck at
    // base, C's published value stale) — the exact failure this pins against.
    // openapp-signals then does the invalidation/ordering/minimal-recompute; GR4
    // only pushes the write in.
    assert!(
        norm.contains(".set(CellProducer::Plain(value))"),
        "GR4/p7-7-16: `set_cell` must push the write into the graph via \
         `signal.set(value)` (for the materialized signal) in {REACTIVE_RS} — \
         without it, precedent writes never invalidate derived cells and the \
         recompute counter never advances. No `.set(value)` present."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_derived_cell — the formula-engine attachment point. Registers a REAL
// openapp-signals `derived()` whose closure reads precedents via
// `observe_cell(p).get()`, so minimal recompute + ordering + cycle handling are
// openapp-signals' job. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_derived_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The `impl Fn() -> CellValue` closure IS the formula-engine seam (GR6 maps
    // `=A1+B2` onto it). A concrete-value param (`value: CellValue`) instead of a
    // closure would make the cell static, not derived — re-REDing the "recomputes
    // when precedent changes" acceptance.
    assert!(
        norm.contains("fn set_derived_cell(&self, addr: CellAddr,")
            && norm.contains("impl Fn() -> CellValue"),
        "GR4/p7-7-16: `ReactiveCells::set_derived_cell(&self, addr: CellAddr, \
         f: impl Fn() -> CellValue)` must exist in {REACTIVE_RS} — the \
         formula-engine attachment point registering a cell whose value is COMPUTED \
         from other cells. The `impl Fn() -> CellValue` closure param is the seam \
         GR6's `=A1+B2` maps onto. Absent (or the value is a static param, not a \
         closure)."
    );
}

#[test]
fn set_derived_cell_registers_a_real_openapp_signals_derived() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The band-aid-immune core of Pillar 2: `set_derived_cell` must register a
    // GENUINE openapp-signals `derived(...)`. That is what gives Kahn-ranked
    // MINIMAL recompute (S4-G4: run once per changed subgraph, skip when deps are
    // untouched) — the property behind "counter unchanged on the unrelated write,
    // exactly +1 on the precedent write". A hand-rolled recompute-on-every-flush
    // loop would bump the counter on the UNRELATED B write and re-RED the "== base"
    // arm; GR4 must delegate to openapp-signals, adding no recompute engine of its
    // own.
    assert!(
        norm.contains("derived("),
        "GR4/p7-7-16: `set_derived_cell` must register a real openapp-signals \
         `derived(...)` in {REACTIVE_RS} (NOT a grid-local recompute loop) — that \
         is what makes the derived cell recompute EXACTLY once and ONLY when a \
         precedent changes. No `derived(` call present."
    );
}

#[test]
fn derived_closure_reads_precedents_through_observe_cell() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The derived closure must read its precedents via `observe_cell(...)` (whose
    // `.get()` subscribes the active computation). Reading a precedent through the
    // OBSERVED signal is what makes openapp-signals track the dependency — so a
    // write to A (via set_cell -> signal.set) invalidates C, while a write to the
    // un-read B does not. Reading stored state directly (bypassing observe_cell)
    // would record NO dependency, and C would never recompute — the failure this
    // pins against.
    assert!(
        norm.contains("observe_cell("),
        "GR4/p7-7-16: the `set_derived_cell` recompute path must read precedents \
         via `observe_cell(...)` in {REACTIVE_RS} — subscribing through the \
         observed signal is what lets openapp-signals track deps so only genuine \
         precedent writes invalidate the derived cell. No `observe_cell(` read \
         present in the reactive-cells module."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Structure-op leak-safety: delete_row DISPOSES the row's cells by RELEASING its
// registry handles (they are the owners under V2; the scope drop that follows is
// provenance + the orphan backstop — V1 credited it with the disposal, and that
// sentence stood here); move_row CARRIES those handles over instead, disposing
// nothing, so cross-row deps survive. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn delete_row_disposes_the_rows_cells_and_scope() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Leak-safety. V2 RE-BASELINE (see the header): under V1 the scope owned the
    // row's cells, so `.remove(&row)` alone was the disposal and this pin named
    // only that. Under V2 the registry entry is the cell's owner, so the disposal
    // is the handle RELEASE and the scope drop is the computation BACKSTOP. BOTH
    // lines are now pinned — strictly stronger: a `delete_row` that dropped only
    // the scope leaves every cell of the row owned by the registry and re-REDs the
    // behavioral `signal_count() == base_signals` arm.
    assert!(
        norm.contains("fn retire_registry_row_for_test(&self, row: u32)")
            && norm.contains("retain(|addr, _| addr.row != row)"),
        "GR4/p7-7-16: `ReactiveCells::delete_row(&self, row: u32)` must exist in \
         {REACTIVE_RS} AND release that row's registry handles (via \
         `cells…retain(|addr, _| addr.row != row)`) — the handle owns the cell \
         under V2, so releasing it is the disposal. Absent (or delete_row disposes \
         nothing)."
    );
    assert!(
        norm.contains(".remove(&row)"),
        "GR4/p7-7-16: `delete_row` must ALSO drop that row's `SignalScope` (via \
         `.remove(&row)` from the per-row scope map) — retiring the row's \
         provenance owner and sweeping anything genuinely scope-owned. Absent."
    );
}

#[test]
fn move_row_rekeys_without_disposal() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // `move_row` must CARRY the row's registry handles over to the new index (and
    // re-key its scope) WITHOUT disposing anything, so a derived cell in ANOTHER
    // row that depends on this row's cells keeps its live signals + subscriptions
    // across the move. A move implemented as delete+reinsert would RE-MATERIALIZE
    // the row's addresses onto fresh, distinct cells — the failure this
    // distinguishes from delete_row.
    //
    // V2 RE-BASELINE (see the header): V1 read "would dispose and re-materialize
    // (severing cross-row dependencies)". The DISPOSE half is dead: a dependent
    // closure holds an OWNING handle to the precedent's cell, so nothing dies —
    // the whole harm is the re-materialization, i.e. address REBINDING, and a
    // later write reaches the fresh cell only. (V1 also had a severed dependency
    // announce itself with a torn-down-scope panic; under V2 it goes SILENT — the
    // captured handle keeps its cell readable and `has_pending()` reports nothing
    // due. That is why the behavioral arm in
    // `gr4_recompute_depth_under_row_move.rs` counts recomputes rather than
    // expecting a panic.)
    assert!(
        norm.contains("fn replace_registry_row_for_test(&self"),
        "GR4/p7-7-16: `ReactiveCells::move_row(&self, …)` must exist in \
         {REACTIVE_RS} — it carries the row's registry handles to the new index \
         and re-keys its scope, disposing NOTHING, so cross-row dependencies \
         survive the move (distinct from delete_row, which releases those handles \
         and so disposes). Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Public surface — the reactive-cells layer must be reachable from consumers
// (GR6 SheetView's formula engine + third-party grid apps). GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_is_reexported_from_lib() {
    let norm = normalize_code(&read_crate_source_or_empty(LIB_RS));
    assert!(
        norm.contains("ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be re-exported from {LIB_RS} (the \
         signal-backed-cell layer is public surface GR6's formula engine + \
         third-party grid apps observe/derive against). No `ReactiveCells` name is \
         present on the crate's public surface. Greens when p7-7-16 wires \
         `pub use model::reactive_cells::…`."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL: the WRITE-PROPAGATION half (the arm p7-7-16 owns; the
// derived-recompute depth is p7-7-17). After `observe_cell(A)` materializes A's
// signal, a `set_cell(A, v)` must REACH that signal via the presence-guarded
// `sig.set(value)` push — the value read back through `observe_cell(A).get()`
// reflects `v`. This is the ONLY path by which a precedent write later
// invalidates the derived cells that read it (p7-7-17's recompute proof rides
// it). Dropping the guard / the `.set(value)` push re-REDs this (AP#18).
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_grid::ReactiveCells;
use openapp_model::{CellAddr, CellValue};
use openapp_signals::SignalRuntime;

#[test]
fn set_cell_write_reaches_the_materialized_signal() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        let a = CellAddr::new(2, 3);

        // Materialize A's signal, then write A — the guarded push must reach it.
        let _sig = cells.observe_cell(a);
        cells.set_cell(a, CellValue::from(42i64));

        assert_eq!(
            cells.observe_cell(a).get(),
            CellValue::from(42i64),
            "GR4/p7-7-16 (write-propagation): after observe_cell(A), set_cell(A, v) \
         must push v into the materialized signal (via the guarded sig.set(v)), \
         so observe_cell(A).get() reflects v — not the stale seed. Dropping the \
         .set(value) push leaves this stale."
        );

        // A subsequent write is likewise published through the SAME live handle.
        cells.set_cell(a, CellValue::from("hello"));
        assert_eq!(
            cells.observe_cell(a).get(),
            CellValue::from("hello"),
            "GR4/p7-7-16 (write-propagation): a second set_cell(A, w) must also reach \
         the live signal — observe_cell(A).get() reflects the latest write."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (p7-7-17): the MINIMAL-RECOMPUTE arm — the derived cell recomputes
// EXACTLY once, and ONLY when a precedent changes. Drives the REAL production
// seam (`set_derived_cell` → openapp-signals `derived()`), counting recomputes
// with a genuine `AtomicUsize` bumped INSIDE the closure and reading back the
// REAL published `CellValue` (never a return value / trace / NextWake proxy).
//
// `C = f(A)` reads ONLY A (through the observed signal handle). `B` is an
// unrelated precedent that is ALSO materialized, so its write genuinely enters
// the reactive graph — proving C is skipped by DEPENDENCY TRACKING (openapp-
// signals' Kahn-ranked minimal recompute, S4-G4), not because the unrelated
// write never reached a signal. `base` is captured dynamically (the absolute
// count is an openapp-signals registration detail — `derived()` runs its closure
// twice at registration to capture the initial value + dep set); the band-aid-
// immune observable is the DELTA: unchanged on the unrelated write, EXACTLY +1
// on the precedent write.
//
// Band-aid exclusion: a recompute-on-every-flush stub bumps the counter on the
// UNRELATED B write (fails `== base`); a fresh-getter stub that never registers
// a real `derived()` records no dependency edge, so the precedent write never
// advances the counter (fails `== base + 1`) and C's value stays stale.
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn derived_cell_recomputes_exactly_once_and_only_on_precedent_change() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        let a = CellAddr::new(0, 0); // precedent of C
        let b = CellAddr::new(0, 1); // unrelated precedent (materialized, but C never reads it)
        let c = CellAddr::new(1, 0); // derived: C = A * 10

        let recomputes = Arc::new(AtomicUsize::new(0));

        cells.set_cell(a, CellValue::from(2i64));
        cells.set_cell(b, CellValue::from(9i64));

        // Resolve the precedent handle ONCE and capture it in the closure (a `Signal`
        // is an owning handle under V2, moved into the closure). Reading A THROUGH
        // its observed signal is what
        // records the dependency edge, so only a write to A — never to B — invalidates
        // C. Also materialize B so its "unrelated" write genuinely enters the graph.
        let a_sig = cells.observe_cell(a);
        let _b_sig = cells.observe_cell(b);

        {
            let n = recomputes.clone();
            cells.set_derived_cell(c, move || {
                n.fetch_add(1, Ordering::SeqCst); // bumped INSIDE the derived closure
                let a_val = match a_sig.get() {
                    CellValue::Int(x) => x,
                    _ => 0,
                };
                CellValue::from(a_val * 10)
            });
        }

        SignalRuntime::flush(); // initial compute
        let base = recomputes.load(Ordering::SeqCst);
        assert!(
            base >= 1,
            "GR4/p7-7-17 (minimal recompute): the derived cell must compute at least \
         once via the real `derived()` — got {base} recomputes. A signature-only \
         stub that never registers a `derived()` never runs the closure."
        );
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(20i64),
            "GR4/p7-7-17 (minimal recompute): initial C = A*10 = 20 — the REAL \
         recomputed value published through the derived signal, not a stale seed."
        );

        // UNRELATED write: B is not a precedent of C → the counter is UNCHANGED.
        cells.set_cell(b, CellValue::from(1000i64));
        SignalRuntime::flush();
        assert_eq!(
            recomputes.load(Ordering::SeqCst),
            base,
            "GR4/p7-7-17 (minimal recompute): a write to the UNRELATED precedent B \
         must NOT recompute C (C reads only A) — openapp-signals' minimal \
         recompute skips the untouched subgraph. A recompute-on-every-flush \
         band-aid bumps the counter here."
        );
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(20i64),
            "GR4/p7-7-17 (minimal recompute): C's published value is unchanged by the \
         unrelated write."
        );

        // PRECEDENT write: A changes → C recomputes EXACTLY once (Kahn-ranked, S4-G4).
        cells.set_cell(a, CellValue::from(5i64));
        SignalRuntime::flush();
        assert_eq!(
            recomputes.load(Ordering::SeqCst),
            base + 1,
            "GR4/p7-7-17 (minimal recompute): a write to the PRECEDENT A must \
         recompute C EXACTLY once (not 0 = stale, not 2+ = over-recompute). A \
         stub that bypasses `observe_cell` records no dep edge and never advances \
         the counter."
        );
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(50i64),
            "GR4/p7-7-17 (minimal recompute): the REAL recomputed value C = A*10 = 50 \
         is published — proving the precedent write flowed through the real \
         derived graph, not a stale cache."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (V2 read/write split): a `set_cell` at an address that carries a
// FORMULA REPLACES the formula with the literal — real spreadsheet semantics.
//
// Three behaviours are possible at this seam and exactly one is coherent. Two of
// them have stood in this crate, so all three are named:
//
//   • PUSH (V1) — the registry stored one writable `Signal<CellValue>` per
//     address, formula addresses included, so the write was pushed into the
//     derived's OUTPUT cell and the very next recompute silently reverted it.
//     Untypeable under V2 (`derived()` yields a `ReadSignal`), and never right.
//   • SHADOW — commit the literal to the model, leave the formula defining the
//     display. A silent PARTIAL write: model and display disagree indefinitely
//     with nothing announcing it, and the divergence resolves itself at some
//     unrelated later purge. `sheet-demo`'s `set_formula(addr, "7")` over a
//     formula cell publishes NOTHING under this rule.
//   • REPLACE (this contract) — the literal is committed AND the formula is
//     detached + disposed, so the address displays what was written and becomes
//     an ordinary data cell again. This is what Excel/Sheets do when a user
//     types a literal over a formula.
//
// The four arms and what each excludes:
//   (1) the display follows the literal IMMEDIATELY, and a flush does not take
//       it back — excludes SHADOW outright, and excludes PUSH at the flush;
//   (2) the formula is GONE, not merely out-ranked — a later PRECEDENT write
//       leaves the literal standing (excludes SHADOW, and any impl that only
//       re-orders which value wins while leaving the computation attached);
//   (3) the detached formula is RECLAIMED — `derived_count()` returns to the
//       pre-formula baseline after a drain (excludes an impl that unlinks the
//       display but strands a computation recomputing unobserved for the life
//       of the row, which is also what the pre-V2 workaround
//       `set_derived_cell(addr, || literal)` amounted to: a live computation
//       held for a constant);
//   (4) the address is a live PLAIN cell again — a second literal write reaches
//       it and reads back (excludes an impl that leaves a hole).
//
// V2 count discipline: `drain_graveyard()` before EVERY count comparison —
// reclamation is deferred, and a genuinely leaked computation survives a drain,
// so the drained comparison is exactly as discriminating as an immediate one.
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_cell_on_a_formula_address_replaces_the_formula() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        let a = CellAddr::new(0, 0); // precedent
        let c = CellAddr::new(1, 0); // derived: C = A * 10

        cells.set_cell(a, CellValue::from(2i64));
        let a_sig = cells.observe_cell(a);
        SignalRuntime::drain_graveyard();
        let base_derived = SignalRuntime::derived_count();

        cells.set_derived_cell(c, move || {
            let a_val = match a_sig.get() {
                CellValue::Int(x) => x,
                _ => 0,
            };
            CellValue::from(a_val * 10)
        });
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(20i64),
            "setup: C = A*10 = 20 through the real derived."
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::derived_count(),
            base_derived + 1,
            "setup: the formula is a REAL derived COMPUTATION — derived_count() is up \
         by exactly one over the pre-formula baseline, which is what makes arm \
         (3)'s return to that baseline mean something."
        );

        // ── arm (1): the literal is what the address displays, immediately ────────
        cells.set_cell(c, CellValue::from(999i64));
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(999i64),
            "GR4 (V2 read/write split): a `set_cell` at a FORMULA address REPLACES \
         the formula — the slot is dropped and the address re-materializes as a \
         plain cell seeded from the value just committed, so what was written is \
         what the cell shows. A SHADOW impl (commit to the model, leave the \
         formula defining the display) reads the formula's 20 here and never \
         publishes the write at all."
        );
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(999i64),
            "GR4 (V2 read/write split): and a flush does not take it back — the V1 \
         impl pushed the literal into the derived's OUTPUT cell, where the next \
         recompute silently reverted it."
        );

        // ── arm (2): the formula is DETACHED, so a precedent write no longer ──────
        //            moves this address.
        cells.set_cell(a, CellValue::from(5i64));
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(999i64),
            "GR4 (V2 read/write split): the formula is GONE, not merely out-ranked — \
         a PRECEDENT write leaves the literal standing. An impl that kept the \
         computation attached (SHADOW, or a display-only override) publishes \
         A*10 = 50 here."
        );

        // ── arm (3): the detached formula was DISPOSED, not stranded ──────────────
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::derived_count(),
            base_derived,
            "GR4 (V2 read/write split): replacing a formula RECLAIMS it — the \
         registry entry is the OWNER of both the derived's output cell and its \
         recompute computation, so dropping the slot queues both and the next \
         drain disposes them. An impl that only unlinked the display would leave \
         the computation recomputing unobserved until the row is deleted, and \
         this count would sit at {up}.",
            up = base_derived + 1
        );

        // ── arm (4): the address is a live PLAIN cell again, not a hole ───────────
        cells.set_cell(c, CellValue::from(1234i64));
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(1234i64),
            "GR4 (V2 read/write split): the replaced address is an ordinary writable \
         data cell — a second literal write reaches its materialized signal and \
         reads back (the guarded `sig.set` path), so replacement leaves a live \
         cell rather than an address that swallows writes."
        );
    });
}
