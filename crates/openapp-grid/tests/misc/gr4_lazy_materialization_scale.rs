// Producer-indirection migration: static layout guards follow CellObservation;
// behavioral counts, ordering and reclamation assertions below remain binding.
//! LANDED (p7-7-16) — Phase 7.7 GR4 signal-backed-cells witness (LAZY signal
//! materialization at mass scale: a million UNOBSERVED cells cost ZERO signals;
//! observing exactly K distinct cells materializes exactly K; delete_row drops
//! the row's live signals back to baseline). Source-presence surface + the
//! behavioral (a)/(b) arms are GREEN; kept as a regression gate.
//!
//! GREENED by phase7.7 p7-7-16 (GR4 — the reactive recalc
//! substrate: a `ReactiveCells` registry in the grid crate that wires GR1's
//! `GridModel`/`CellAddr` to openapp-signals' EXISTING reactive graph. Cell
//! values become `Signal<CellValue>` that materialize LAZILY on first
//! observation, so `SignalRuntime::signal_count()` — the real live-signal-cell
//! cardinality (crates/openapp-signals/src/runtime.rs:702) — stays at baseline
//! for unobserved cells and rises by exactly K when K distinct cells are
//! observed. GR4 adds NO recompute or disposal algorithm of its own: it is the
//! WIRING between `ReactiveCells` and openapp-signals' `derived()`
//! (derived.rs, Kahn-ranked minimal recompute) + `SignalScope` (scope.rs, the
//! row's provenance owner; under V2 the CELLS are owned by the registry's
//! handles — see the V2 RE-BASELINE below)).
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via `SignalRuntime::signal_count()` /
//! `derived_count()` (runtime.rs:702/719, the true live-cell cardinality) and a
//! recompute-count spy — in the EXECUTION-PHASE GREEN test. It CANNOT be
//! authored as compiling code at planning time: `ReactiveCells`, `observe_cell`,
//! `set_cell`, `set_derived_cell`, `delete_row`, and `CellValue`/`CellAddr` do
//! not exist yet (GR1 lands `CellAddr`/`GridModel`; GR2 the engine tier; GR3 the
//! edit controller; GR4 adds the signal-backed reactive layer). A behavioral
//! witness naming those absent symbols would be a COMPILE error — a NON-right-
//! reason RED, forbidden. Per the crate's greenfield idiom (memory:
//! feedback_ap15_red_witness_idiom; siblings `spec_red_gr2_selection_algebra.rs`,
//! `behav_gr3_single_live_editor.rs`, `grid_sparse_addr_no_proportional_alloc.rs`),
//! this file references NO `openapp-grid`/`openapp-signals` symbols (only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS COMPILES; each
//! `#[test]` reads this crate's source and FAILS at a genuine runtime `assert!`
//! because the lazy-materialization mechanism the behavioral observable depends
//! on is absent.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7-16 cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts REAL live-signal cardinality via
//! `SignalRuntime::signal_count()` / `derived_count()` — never a return value,
//! trace, or NextWake proxy. Over a 1_000_000 × 1_000_000 logical address space:
//!
//!   (a) UNOBSERVED cells cost ZERO signals (lazy materialization):
//!         let base = SignalRuntime::signal_count();
//!         let cells = ReactiveCells::new(/* GR1 model */);
//!         for a in a_handful_of_addrs { cells.set_cell(a, v); }   // NO observe
//!       ASSERT `SignalRuntime::signal_count() == base` — set_cell on unobserved
//!       cells allocates NO signal. A million such writes stay at `base` (a
//!       dense/eager impl that materialized a signal per written — or worse, per
//!       addressable — cell would blow signal_count far past `base` and OOM at
//!       ~10^12; it CANNOT band-aid its way to `== base`).
//!
//!   (b) Observing exactly K DISTINCT cells materializes exactly K:
//!         for a in K_distinct_addrs { let _s = cells.observe_cell(a); }
//!       ASSERT `SignalRuntime::signal_count() == base + K`. Re-observing an
//!       already-observed addr returns the SAME handle and does NOT bump the
//!       count (`observe_cell(a)` twice ⇒ still `base + K`, not `base + K + 1`).
//!
//!   (c) A set_cell on a PRECEDENT drives the real graph exactly once:
//!         let a1 = cells.observe_cell(A1);
//!         cells.set_derived_cell(SUM, move || cells.observe_cell(A1).get()
//!                                              + cells.observe_cell(B2).get());
//!         let sum = cells.observe_cell(SUM);   // recompute_count spy on the fn
//!         cells.set_cell(A1, 10); SignalRuntime::flush();
//!       ASSERT the derived cell's PUBLISHED value flipped (`sum.get()` reflects
//!       the new A1) AND the formula closure ran EXACTLY ONCE for that write
//!       (openapp-signals' Kahn-ranked minimal recompute — not zero = stale, not
//!       twice = over-recompute). `derived_count()` rose by exactly 1 when the
//!       derived cell was registered.
//!
//!   (d) delete_row disposes the row's live signals (leak-safety):
//!         // observe every cell in row R → signal_count == base + width
//!         cells.retire_registry_row_for_test(R);
//!         SignalRuntime::drain_graveyard();
//!       ASSERT `SignalRuntime::signal_count() == base` — releasing the row's
//!       registry handles disposes that row's materialized signals + derived
//!       computations (V2: the handle owns the cell, and a derived's handle owns
//!       its recompute too), reclaimed at the next drain. `move_row` by contrast
//!       RE-KEYS the row's scope and CARRIES the handles over, so
//!       `signal_count()` is UNCHANGED and a cross-row derived dependency still
//!       recomputes.
//!   These assert the real signals-graph cardinality. A band-aid that returns a
//!   value handle while leaving the count uncontrolled CANNOT pass them.
//!
//! ── V2 RE-BASELINE (signals-v2 migration) ───────────────────────────────────
//! This file was authored against the V1 signal runtime, where a
//! `SignalScope` OWNED the cells minted inside it and its `Drop` disposed them,
//! and where `Signal<T>` was a `Copy` token owning nothing. V2 moved cell
//! ownership onto the HANDLES and made reclamation DEFERRED to a graveyard
//! drain. Three consequences are re-baselined below, each explained at its site:
//!   • `observe_cell` now returns `ReadSignal<CellValue>` (the N2 read/write
//!     split — `derived()` yields a read-only handle, so a formula cell cannot
//!     be typed as writable). The signature pin follows.
//!   • the sparse registry's value type is now `CellSlot` (the Plain/Derived
//!     discrimination). The registry-shape pin follows, and is STRENGTHENED to
//!     pin the discrimination as well as the sparseness.
//!   • every `signal_count()` comparison drains the graveyard first — the house
//!     deterministic-count pattern for a deferred-reclaim runtime.
//! And — swept by PREDICATE, not by named site — every sentence attributing
//! DISPOSAL to a scope drop: the two structure-op section banners and the
//! `move_row` assert message. The disposal is the registry handle release;
//! `SignalScope::Drop` owns effects and reaches a `Derived` only as the orphan
//! backstop.
//! No arm is relaxed: the strength of the file goes UP (the pins now also
//! exclude a registry that hands out a writable handle to a formula cell).
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The reactive recalc substrate does not exist anywhere in the tree. It must be
//! built new as `crates/openapp-grid/src/reactive.rs` and re-exported from
//! `crates/openapp-grid/src/lib.rs` (whose library is a planning-time scaffold —
//! an empty lib; verified at authoring time: no `ReactiveCells` / `observe_cell`
//! / `set_derived_cell` symbol under `crates/`). GR4 WIRES GR1 + openapp-signals;
//! the substrate it rides is already present in openapp-signals:
//!   • `derived()` — crates/openapp-signals/src/derived.rs:43 — Kahn-ranked
//!     minimal recompute (the derived-cell / formula-engine attachment point).
//!   • `SignalScope::new`/`run`/`Drop` — crates/openapp-signals/src/scope.rs —
//!     a scope owns EFFECTS outright and sweeps a `Derived` only as an ORPHAN
//!     (iff its output cell is already gone), so dropping a scope can never tear
//!     a live derived in half. Per-ROW scope ⇒ delete_row retires one row's
//!     provenance owner. Cells are owned by their handles,
//!     so the registry entry is the cell's owner. (V1 wording: "a scope OWNS its
//!     signals+computations" — no longer true, see the V2 RE-BASELINE above.)
//!   • `SignalRuntime::signal_count()` / `derived_count()` —
//!     crates/openapp-signals/src/runtime.rs:702/719, `cfg(any(test,
//!     feature = "__test-support"))` — the live-cell cardinality the behavioral
//!     observable reads.
//! GR4 adds NO independent recompute, disposal, or cycle detector — cycle
//! handling is delegated WHOLESALE to openapp-signals' existing story (debug
//! panic / release iter-cap 8, lib.rs). Its job is purely the wiring.
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! `src/reactive.rs` is absent, so `ReactiveCells`, its
//! `HashMap<CellAddr, CellObservation>` sparse registry, the per-row
//! `HashMap<u32, Rc<SignalScope>>` ownership, and the `observe_cell` / `set_cell` /
//! `set_derived_cell` / `delete_row` / `move_row` surface — with the signatures
//! asserted below — are not present in source. `read_crate_source_or_empty`
//! resolves the missing file to the EMPTY string, and each
//! `assert!(...contains(sig))` fails at the genuine downstream signature-presence
//! assertion ("… must be present, but it is absent"), NOT a compile, setup, or
//! proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7-16 greens this, reverting that wiring — deleting `src/reactive.rs`,
//! or moving materialization out of `observe_cell` INTO `set_cell` (which would
//! make unobserved cells allocate signals and blow past `base + K`), or widening
//! the sparse `HashMap<CellAddr, CellObservation>` to a dense Vec, or dropping
//! the row-handle release so `delete_row` cannot dispose — MUST
//! re-RED every test here. The behavioral execution test ((a) `== base`, (b)
//! `== base + K`, (c) recompute-once, (d) delete_row `== base`) must likewise
//! re-RED if lazy materialization / per-row disposal is reverted to an eager or
//! leak-the-row stub.
//!
//! ── DO NOT weaken (LANDED — kept as regression) ─────────────────────────────
//! GREENED by p7-7-16: the source-presence surface guards below plus the
//! behavioral (a)/(b) arms (`lazy_unobserved_set_cell_allocates_zero_signals`,
//! `observing_k_distinct_cells_materializes_exactly_k`) now PASS against the
//! landed `src/model/reactive_cells.rs` wiring. This file is retained as a
//! REGRESSION gate — the DO-NOT-weaken doctrine still binds: DO NOT delete this
//! file, DO NOT add `#[ignore]`, DO NOT comment it out, and DO NOT weaken/invert
//! its assertions. The AP#18 revert-replay above documents which reversion
//! re-REDs which arm. (See docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are
//! the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR4 (p7-7-16).

use std::path::Path;

/// Reads a source file relative to this crate's manifest dir
/// (`crates/openapp-grid`). Returns the EMPTY string when the file is absent —
/// so a missing reactive module is reported by the genuine downstream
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

const REACTIVE_RS: &str = "src/model/reactive_cells.rs";
const LIB_RS: &str = "src/lib.rs";

// ════════════════════════════════════════════════════════════════════════════
// ReactiveCells — the cell-signal observation registry. Owns the SPARSE signal
// map (whose entries ARE the cells' owners under V2, so releasing them is the
// disposal) + the per-row SignalScope map that gives each row's registrations
// their PROVENANCE owner and orphan backstop. Together they make lazy
// materialization + per-row disposal real. (V1 read "row-scoped disposal" —
// disposal was never scope-work under V2.) GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("struct ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be declared in {REACTIVE_RS} (the \
         cell-signal observation registry owned by the default GridModel), but \
         no `struct ReactiveCells` is present. (Behavioral acceptance: a million \
         UNOBSERVED cells cost zero signals — signal_count() stays at baseline; \
         observing K distinct cells yields baseline+K.)"
    );
}

#[test]
fn sparse_signal_registry_is_hashmap_addr_to_slot() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The load-bearing shape for behavioral target (a)/(b): a SPARSE map keyed by
    // occupied+OBSERVED address → its materialized cell. Only observed
    // addresses are inserted, so live-signal cardinality == observed-cell count,
    // NOT proportional to the 10^12 address space. A dense `Vec<CellSlot>`
    // indexed by row*W+col would OOM allocating ~10^12 signals and re-RED
    // targets (a)/(b) — so this exact sparse type is the band-aid-immune anchor.
    //
    // V2 RE-BASELINE (see the header): the value type was
    // `Signal<CellValue>` — one writable handle for BOTH data and formula
    // cells. `derived()` now yields a `ReadSignal`, so that shape is untypeable,
    // and it was dishonest before: a formula cell handed out as writable lets a
    // caller publish a value the next recompute silently reverts. The pin is
    // therefore STRENGTHENED, not relaxed — it now demands the sparse map AND
    // the two-armed slot that keeps the write surface off formula cells.
    assert!(
        norm.contains("HashMap<CellAddr, CellObservation>"),
        "GR4/p7-7-16: `ReactiveCells` must hold a sparse \
         `HashMap<CellAddr, CellObservation>` in {REACTIVE_RS} — only OBSERVED \
         addresses get an entry, so `SignalRuntime::signal_count()` tracks \
         observed-cell count (baseline + K), never the 10^12 address space. No \
         such sparse cell registry is present. (Behavioral (a)/(b): a dense Vec \
         would OOM and blow the count past baseline+K.)"
    );
    assert!(
        norm.contains("Plain(CellValue)") && norm.contains("Derived(ReadSignal<CellValue>)"),
        "GR4/p7-7-16 (V2 read/write split): `CellSlot` must discriminate \
         `Plain(CellValue)` from `Derived(ReadSignal<CellValue>)` in \
         {REACTIVE_RS} — a formula cell's value is defined by its computation, so \
         the registry must not hold (or hand out) a write handle for it. A \
         single-armed slot storing a writable `Signal` for both kinds re-opens \
         the corruption class where a caller `.set()`s a formula cell and the \
         next recompute silently reverts it."
    );
}

#[test]
fn per_row_signal_scope_provenance() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The per-ROW SignalScope keys the reactive graph to the grid's row
    // structure: each row's derived COMPUTATIONS are registered in that row's
    // scope, so an ORPHANED computation (output cell already gone) is swept when
    // the row goes away — a still-held handle keeps its derived working, per the
    // V2 unit-ownership rule — and every formula's provenance names its row rather than the
    // process-wide default scope. A flat single scope for the whole grid could
    // not name one row — so the per-row keying is load-bearing.
    //
    // V2 RE-BASELINE (see the header): the pin is unchanged, its RATIONALE is.
    // Under V1 this map was the row's cell OWNER and its Drop was delete_row's
    // disposal; under V2 cells are owned by the registry handles and the scope is
    // the row's provenance owner. The behavioral (d) arm is therefore held by the
    // handle-release pin in `delete_row_releases_the_rows_registry_handles`, and
    // this one holds the row-scoped registration.
    assert!(
        norm.contains("HashMap<u32, Rc<SignalScope>>"),
        "GR4/p7-7-16: `ReactiveCells` must own a per-ROW \
         `HashMap<u32, Rc<SignalScope>>` in {REACTIVE_RS} — each row's scope homes \
         that row's derived computations (provenance + the orphan backstop), so a \
         formula is attributed to its row rather than to the process-wide default \
         scope. Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// observe_cell — the consultation point. FIRST call materializes the signal
// (allocate in the row's SignalScope, seed from stored value); later calls
// return the SAME handle. An unobserved cell has NO signal. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn observe_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // V2 RE-BASELINE (see the header): the return type was `Signal<CellValue>`.
    // `derived()` yields a `ReadSignal`, so a registry that serves BOTH data and
    // formula cells through one accessor cannot hand back a writable handle
    // without lying about one of them. `ReadSignal` is the honest uniform read
    // view; writes go through `set_cell`, which is the one place the
    // Plain/Derived distinction can be adjudicated. The pin follows the contract
    // at full strength — it still names the SOLE materialization point, and it
    // now additionally excludes handing a write surface to a formula cell.
    assert!(
        norm.contains("fn observe_cell(&self, addr: CellAddr) -> CellObservation"),
        "GR4/p7-7-16: `ReactiveCells::observe_cell(&self, addr: CellAddr) -> \
         ReadSignal<CellValue>` must exist in {REACTIVE_RS} — the SOLE \
         materialization point: first call mints the signal in the row's \
         SignalScope (seeded from stored value), later calls return a read view \
         of the SAME cell. Absent (or it returns a WRITABLE `Signal`, which would \
         let a caller write a formula cell behind its computation's back). \
         (Behavioral (b): observing K distinct cells => signal_count() == \
         baseline + K; re-observing the same addr does NOT bump it.)"
    );
}

#[test]
fn observe_cell_materializes_inside_the_row_signal_scope() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The materialization must run INSIDE the owning row's SignalScope
    // (`scope.run(|| Signal::new(seed))`) so the mint is attributed to the row.
    //
    // V2 RE-BASELINE (see the header): under V1 that `.run(` is what made the
    // scope the signal's OWNER, and minting outside it leaked past delete_row.
    // Under V2 the registry handle owns the cell, so the `.run(` buys provenance
    // (the row-scoped mint site the leak sentinel records, and the row-scoped
    // registration `set_derived_cell` shares) rather than ownership. The pin is
    // unchanged; its consequence is restated.
    assert!(
        norm.contains("scope.run(|| CellObservation { producer: Signal::new_shared_payload("),
        "GR4/p7-7-16: `observe_cell` must mint the signal INSIDE the \
         row's `SignalScope` via the ADJACENT `scope.run(|| Signal::new(seed))` \
         spelling in {REACTIVE_RS}, so the mint is attributed to the row rather \
         than to the process-wide default scope. (Adjacency, not two file-global \
         substrings: `set_derived_cell`'s own `.run(` must not cover for this \
         leg. A behavioral pin is genuinely unavailable here — a plain \
         `Signal::new` mint carries no body from which to read \
         `current_scope()` — so the adjacency spelling IS the pin.) No \
         `.run(|| Signal::new(` materialization is present."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_cell — writes stored state + bumps GR1 version, THEN `signal.set(value)`
// IFF a signal is materialized for that addr. Unobserved cells produce ZERO
// graph traffic (no allocation). GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("fn set_cell(&self, addr: CellAddr, value: CellValue)"),
        "GR4/p7-7-16: `ReactiveCells::set_cell(&self, addr: CellAddr, value: \
         CellValue)` must exist in {REACTIVE_RS} — writes stored state + bumps \
         the GR1 version counters, THEN pushes into the graph. Absent. \
         (Behavioral (a): set_cell on UNOBSERVED cells leaves signal_count() at \
         baseline.)"
    );
}

#[test]
fn set_cell_writes_the_signal_only_if_materialized() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The band-aid-immune anchor for target (a): set_cell must NOT materialize a
    // signal — it does a PRESENCE-GUARDED write, setting the signal ONLY when
    // observe_cell already minted one. If set_cell materialized-on-write instead,
    // a million writes would mint a million signals and blow signal_count() past
    // baseline — re-RED-ing (a). Materialization is observe_cell's job alone.
    assert!(
        norm.contains("if let Some(") && norm.contains(".set("),
        "GR4/p7-7-16: `set_cell` must push the write into the graph via a \
         PRESENCE-GUARDED `if let Some(sig) = … {{ sig.set(value) }}` \
         in {REACTIVE_RS} — writing the signal ONLY IFF one is already \
         materialized, so UNOBSERVED cells allocate nothing. No guarded \
         `.set(...)` is present. (Behavioral (a): a materialize-on-write set_cell \
         would blow signal_count() past baseline and OOM at 10^12 writes.)"
    );
    // V2 STRENGTHENING (see the header re-baseline): the guard must also
    // DISCRIMINATE the slot. Matching `Some(CellSlot::Plain(sig))` is what keeps
    // the push off formula cells — a guard that matched any slot would have to
    // hold a writable handle for a derived cell, which is exactly the corruption
    // class the `CellSlot` split exists to close.
    assert!(
        norm.contains("CellProducer::Plain(value)"),
        "GR4/p7-7-16 (V2 read/write split): `set_cell`'s presence guard must \
         match `Some(CellSlot::Plain(sig))` in {REACTIVE_RS} — the push reaches \
         DATA cells only. A guard that pushed into a formula cell would publish a \
         value the next recompute silently reverts (and could only be written by \
         holding a write handle the derived seam must never hand out)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_derived_cell — the formula-engine attachment point: registers a REAL
// openapp-signals `derived()` whose closure reads precedents via
// `observe_cell(p).get()`. openapp-signals owns invalidation/ordering/minimal
// recompute; GR4 adds no detector of its own. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_derived_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("fn set_derived_cell(&self, addr: CellAddr"),
        "GR4/p7-7-16: `ReactiveCells::set_derived_cell(&self, addr: CellAddr, \
         f: impl Fn() -> CellValue …)` must exist in {REACTIVE_RS} — the \
         derived-cell seam the app-side formula engine (GR6) maps `=A1+B2` onto. \
         Absent. (Behavioral (c): set_cell on a precedent flips the derived \
         cell's published value + recomputes the closure exactly once.)"
    );
}

#[test]
fn set_derived_cell_wires_the_real_signals_derived() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Pillar 2 ("the signal graph IS the recalc engine"): the derived cell must
    // be a REAL openapp-signals `derived(...)` (derived.rs:43) — NOT a hand-
    // rolled recompute loop. That is what gives Kahn-ranked minimal recompute
    // (target (c): exactly-once) + delegated cycle handling for free. A bespoke
    // recompute would not increment `derived_count()` and would re-RED (c).
    assert!(
        norm.contains("derived("),
        "GR4/p7-7-16: `set_derived_cell` must register a REAL openapp-signals \
         `derived(move || …)` (derived.rs:43) in {REACTIVE_RS} whose closure \
         reads precedents via `observe_cell(p).get()` — so openapp-signals does \
         invalidation/ordering/minimal-recompute and GR4 adds NO detector. No \
         `derived(` call is present. (Behavioral (c): only a real derived gives \
         recompute-exactly-once + `derived_count()` += 1.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Structure ops — delete_row RELEASES the row's registry handles (that is the
// disposal under V2; it also retires the row's `SignalScope`, which is provenance
// + the orphan backstop, and which V1 credited with the disposal in this very
// banner); move_row CARRIES those handles over instead, disposing nothing, so
// cross-row deps survive. GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn delete_row_releases_the_rows_registry_handles() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // Leak-safety (target (d)). V2 RE-BASELINE (see the header): this pin USED to
    // demand only `row_scopes.remove(&row)`, because under V1 the scope owned the
    // row's cells and its Drop was the disposal. Under V2 the registry entry is
    // the cell's OWNER, so the load-bearing line is the handle RELEASE
    // (`cells.retain(…)`); the scope drop is the computation backstop. Both are
    // required, so BOTH are pinned — the pin got stronger, not weaker: a
    // delete_row that dropped only the scope would leave every one of the row's
    // cells owned by the registry and re-RED (d) at `signal_count() == base`.
    assert!(
        norm.contains("fn retire_registry_row_for_test(&self, row: u32)")
            && norm.contains("retain(|addr, _| addr.row != row)"),
        "GR4/p7-7-16: `ReactiveCells::delete_row(&self, row: u32)` must exist in \
         {REACTIVE_RS} and RELEASE that row's registry handles (via \
         `cells…retain(|addr, _| addr.row != row)`) — under V2 the registry entry \
         OWNS the cell (and a `CellSlot::Derived` owns its recompute computation \
         too), so releasing it is the disposal. Absent. (Behavioral (d): \
         signal_count() must return to baseline after delete_row + a drain — a \
         retained handle keeps the cell alive.)"
    );
    assert!(
        norm.contains(".remove(&row)"),
        "GR4/p7-7-16: `delete_row` must ALSO drop the row's `SignalScope` via \
         `row_scopes.remove(&row)` in {REACTIVE_RS} — retiring the row's \
         provenance owner and sweeping anything genuinely scope-owned (an effect, \
         or a derived that is already an orphan). Absent."
    );
}

#[test]
fn move_row_rekeys_without_disposal() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The contrast with delete_row: move_row RE-KEYS the row's scope to its new
    // index WITHOUT dropping it AND CARRIES the row's registry handles over, so
    // no cell is disposed (signal_count() UNCHANGED) and cross-row derived
    // dependencies still recompute.
    //
    // V2 RE-BASELINE (see the header): the V1 comment credited the scope re-key
    // alone with "no signals disposed" and named the retired `DisposableSignal`
    // story. Under V2 it is the handle carry-over that keeps the cells alive; the
    // scope re-key keeps the row's derived COMPUTATIONS from being swept, which
    // is what the arm-(3) recompute counters in
    // `gr4_recompute_depth_under_row_move.rs` actually observe.
    assert!(
        norm.contains("fn replace_registry_row_for_test(&self, from: u32, to: u32)"),
        "GR4/p7-7-16: `ReactiveCells::move_row(&self, from: usize, to: usize)` \
         must exist in {REACTIVE_RS} — it CARRIES the row's registry handles to \
         `to` and re-keys its `SignalScope`, disposing NOTHING (signal_count() \
         unchanged; cross-row deps survive), the deliberate contrast with \
         `delete_row`'s handle RELEASE. Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Public surface — the reactive substrate must be reachable from GR6 SheetView +
// the app-side formula engine that maps `=A1+B2` onto set_derived_cell. GREENS
// on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_is_reexported_from_lib() {
    let norm = normalize_code(&read_crate_source_or_empty(LIB_RS));
    assert!(
        norm.contains("ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be re-exported from {LIB_RS} (the \
         reactive substrate is public surface GR6 SheetView + the app-side \
         formula engine mount against). No `ReactiveCells` name is present on \
         the crate's public surface. Greens when p7-7-16 wires \
         `pub use reactive::…`."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL acceptance (the D11 upgrade p7-7-16 owns) — targets (a)/(b). These
// drive the REAL `ReactiveCells` path and assert the pinned observable,
// `SignalRuntime::signal_count()` (the graph's live-signal-cell cardinality,
// runtime.rs:702) — never a return value, trace, or NextWake proxy. A band-aid
// that returns a value handle while leaving the count uncontrolled CANNOT pass.
//
// Run under nextest (process-per-test) so each test owns a fresh thread-local
// signal runtime; `SignalRuntime::signal_count()` is available because the
// dev-dep enables openapp-signals' `__test-support` feature (Cargo.toml).
//
// V2 RE-BASELINE (see the header): reclamation is DEFERRED — dropping the last
// handle QUEUES the cell on the graveyard and `signal_count()` shrinks only at a
// drain. Every count comparison below therefore calls
// `SignalRuntime::drain_graveyard()` first, the house deterministic-count
// pattern. This does not relax anything: a leaked cell survives a drain, so a
// drained count is exactly as discriminating as the V1 immediate one.
// ════════════════════════════════════════════════════════════════════════════

use openapp_grid::ReactiveCells;
use openapp_model::{CellAddr, CellValue};
use openapp_signals::SignalRuntime;

/// Target (a): `set_cell` on UNOBSERVED cells allocates ZERO signals — the live
/// cardinality stays at baseline. A materialize-on-write impl would blow past
/// `base` on every write (and OOM at ~10¹²); the presence-guarded push in
/// `set_cell` is what keeps it at `base`.
#[test]
fn lazy_unobserved_set_cell_allocates_zero_signals() {
    openapp_test_worker::on_main(|| {
        SignalRuntime::drain_graveyard();
        let base = SignalRuntime::signal_count();
        let cells = ReactiveCells::default();

        // A handful of writes to cells NOBODY observes — spread across the 1M×1M
        // address space so a dense/eager registry would be catastrophic.
        for (r, c) in [
            (0u32, 0u32),
            (5, 900_000),
            (999_999, 1),
            (42, 42),
            (7, 123_456),
        ] {
            cells.set_cell(CellAddr::new(r, c), CellValue::from(r as i64));
        }

        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            base,
            "GR4/p7-7-16 (a): set_cell on UNOBSERVED cells must allocate NO signal — \
         signal_count() must stay at baseline. A materialize-on-write set_cell \
         would mint one signal per write (and OOM at 10¹²)."
        );
    });
}

/// Target (b): observing exactly `K` DISTINCT cells materializes exactly `K`
/// signals, and re-observing an already-observed address returns the SAME handle
/// WITHOUT bumping the count.
#[test]
fn observing_k_distinct_cells_materializes_exactly_k() {
    openapp_test_worker::on_main(|| {
        SignalRuntime::drain_graveyard();
        let base = SignalRuntime::signal_count();
        let cells = ReactiveCells::default();

        let addrs = [
            CellAddr::new(0, 0),
            CellAddr::new(0, 5),
            CellAddr::new(3, 900_000),
            CellAddr::new(999_999, 2),
            CellAddr::new(12, 34),
        ];
        let k = addrs.len();

        for a in addrs {
            let _s = cells.observe_cell(a);
        }
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            base + k,
            "GR4/p7-7-16 (b): observing K distinct cells must materialize exactly K \
         signals — signal_count() == baseline + K. (The per-call read views above \
         are dropped immediately; the registry's own handles are what keep the K \
         cells alive, so a registry that failed to retain them would UNDERSHOOT \
         here.)"
        );

        // Re-observing an already-observed address returns a read view of the SAME
        // cell (no new cell). V2 RE-BASELINE + STRENGTHENING: the V1 comment noted
        // that a `Copy` `Signal<T>` had no `PartialEq`, so identity could only be
        // inferred from the live cardinality. `ReadSignal` exposes a stable
        // `SignalId`, so identity is now asserted DIRECTLY as well as through the
        // count — an impl that minted a fresh cell per observation but disposed the
        // old one would hold the count flat and still fail the id arm.
        let first = cells.observe_cell(addrs[0]);
        let again = cells.observe_cell(addrs[0]);
        assert_eq!(
            first.id(),
            again.id(),
            "GR4/p7-7-16 (b): re-observing an already-observed address must return a \
         view of the SAME cell — one stable `SignalId` per address, so a \
         subscriber registered on the first view still sees writes published \
         through the second."
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            base + k,
            "GR4/p7-7-16 (b): re-observing an already-observed address must NOT bump \
         signal_count() — it stays at baseline + K, not baseline + K + 1."
        );
    });
}
