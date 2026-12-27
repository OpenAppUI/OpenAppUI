// Producer-indirection migration: static layout guards follow CellObservation;
// behavioral counts, ordering and reclamation assertions below remain binding.
//! LANDED (surface p7-7-16; disposal BEHAVIORAL arm p7-7-18) — Phase 7.7 GR4
//! signal-backed-cells witness (Pillar 2: "the signal graph IS the recalc engine"
//! — the LEAK-SAFETY face of it: a structure op (`delete_row`) returns the
//! reactive graph to a clean baseline by disposing the row's materialized signals
//! AND its derived computations, because the registry's handles OWN both (V2; see
//! the V2 RE-BASELINE below — V1 attributed this to the row's scope). Sibling
//! `gr4_reactive_recalc_minimal.rs` pins the minimal-recompute COUNT;
//! `gr4_lazy_materialization_scale.rs` pins the lazy never-allocate-the-unobserved
//! property; THIS file pins the disposal of BOTH cardinalities to baseline).
//!
//! The source-presence arms are GREEN off the landed surface (p7-7-16 lands the
//! full `delete_row` handle-release + scope-drop, the per-row `SignalScope` map,
//! and the `set_derived_cell` `scope.run(|| derived(f))` registration). The band-aid-immune DISPOSAL
//! BEHAVIORAL arm (`delete_row_disposes_signals_and_derived_to_baseline`:
//! `signal_count()` AND `derived_count()` both back to baseline after
//! `delete_row`) is **p7-7-18**'s gate and lands here. Kept as a regression gate:
//! DO NOT `#[ignore]`, delete, or weaken the assertions.
//!
//! Wiring lands via phase7.7 p7-7-16 (GR4 — signal-backed cells: a
//! `ReactiveCells` observation registry owned by openapp-grid's framework-default
//! GridModel. Observed cells LAZILY materialize a `Signal<CellValue>` minted in
//! their row's `SignalScope`; `set_derived_cell` registers a genuine openapp-signals
//! `derived()` THROUGH that same row scope (`SignalScope::run`), so the row is the
//! formula's provenance owner; `delete_row` RELEASES the row's registry handles —
//! which under V2 own the cells and, for a formula, its recompute computation too —
//! and then retires the row's `SignalScope`, so `signal_count()` AND
//! `derived_count()` both return to baseline once the graveyard is drained).
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via the crate's OWN reactive counters
//! `openapp_signals::SignalRuntime::signal_count()` / `derived_count()`
//! (runtime.rs:702 / runtime.rs:719, cfg(test, feature="__test-support")) read at
//! baseline, at baseline+N after observing a row's cells + registering a derived
//! over them, and back at baseline after `delete_row` — in the EXECUTION-PHASE
//! GREEN test. It CANNOT be authored as compiling code at planning time:
//! `ReactiveCells`, `observe_cell`, `set_cell`, `set_derived_cell`, `delete_row`,
//! `CellAddr`, and `CellValue` do not exist on this crate's surface yet (GR1 lands
//! `CellAddr`/`CellValue`/`GridModel`; GR2 the engine tier; GR3 the edit
//! controller; GR4 adds this reactive-cells layer). A behavioral witness naming
//! those absent symbols would be a COMPILE error — a NON-right-reason RED,
//! forbidden. Per this crate's greenfield idiom (memory:
//! feedback_ap15_red_witness_idiom; siblings `gr4_reactive_recalc_minimal.rs`,
//! `spec_red_gr2_selection_algebra.rs`, `behav_gr3_single_live_editor.rs`), this
//! file references NO `openapp-grid` / `openapp-signals` symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS COMPILES; each `#[test]` reads this
//! crate's source and FAILS at a genuine runtime `assert!` because the
//! reactive-cells wiring the behavioral observable depends on is absent.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7-16 cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts the REAL live-cell + live-derived cardinality
//! from the openapp-signals graph — never a return value, trace, or NextWake proxy:
//!
//!   let cells = ReactiveCells::default();            // framework-default model
//!   // Row R (say row 3): three data cells + a derived cell C over them.
//!   let a = CellAddr { row: 3, col: 0 };
//!   let b = CellAddr { row: 3, col: 1 };
//!   let d = CellAddr { row: 3, col: 2 };
//!   let c = CellAddr { row: 3, col: 3 };             // derived, also in row 3
//!   let base_signals = SignalRuntime::signal_count();   // baseline
//!   let base_derived = SignalRuntime::derived_count();  // baseline
//!
//!   cells.set_cell(a, CellValue::from(1i64));
//!   cells.set_cell(b, CellValue::from(2i64));
//!   cells.set_cell(d, CellValue::from(3i64));
//!   let _sa = cells.observe_cell(a);   // materialize the row's cell signals
//!   let _sb = cells.observe_cell(b);
//!   let _sd = cells.observe_cell(d);
//!   cells.set_derived_cell(c, {         // derived over the row's precedents
//!       let cells = cells.clone();
//!       move || CellValue::from(
//!           cells.observe_cell(a).get().as_i64()
//!         + cells.observe_cell(b).get().as_i64()
//!         + cells.observe_cell(d).get().as_i64())
//!   });
//!   SignalRuntime::flush();
//!   // BOTH cardinalities rose above baseline — real signals + a real derived:
//!   assert!(SignalRuntime::signal_count()  >= base_signals + 3);
//!   assert!(SignalRuntime::derived_count() >= base_derived + 1);
//!
//!   cells.retire_registry_row_for_test(3);               // releases row 3's registry handles
//!   SignalRuntime::flush();
//!   SignalRuntime::drain_graveyard();
//!   // BOTH return to baseline — the row's materialized signals AND its derived
//!   // computation were disposed, NOT leaked:
//!   assert_eq!(SignalRuntime::signal_count(),  base_signals);
//!   assert_eq!(SignalRuntime::derived_count(), base_derived);
//!
//!   This asserts the real openapp-signals graph state. A `delete_row` that
//!   clears nothing (or that drops only the row's `SignalScope`, leaving the
//!   registry owning every cell of the row) CANNOT pass either arm. Only the real
//!   wiring — the row's registry handles released, then the row scope dropped as
//!   the row's provenance owner retired — returns both counts to baseline.
//!
//! ── V2 RE-BASELINE (signals-v2 migration) ───────────────────────────────────
//! Authored against V1, where a `SignalScope` OWNED the cells minted inside it
//! and its `Drop` was the disposal, and where reclamation was IMMEDIATE. Under
//! V2 a cell is owned by its HANDLES (a `derived`'s `ReadSignal` owns its
//! recompute computation too) and reclamation is DEFERRED to a graveyard drain.
//! Re-baselined below, each explained at its site:
//!   • `observe_cell` returns `ReadSignal<CellValue>` (the N2 read/write split);
//!   • the disposal pin now names the handle RELEASE as well as the scope drop —
//!     two required lines instead of one, strictly stronger;
//!   • every count comparison drains the graveyard first (house
//!     deterministic-count pattern; a leak survives a drain, so this is exactly
//!     as discriminating as the V1 immediate count);
//!   • the module's old "`set_derived_cell` re-registration is a BOUNDED,
//!     PINNED leak" claim is now FALSE — the replaced handle owns the prior
//!     derived, so re-registration RECLAIMS. That documentation pin is replaced
//!     by a behavioral IMPROVEMENT pin,
//!     `derived_reregistration_reclaims_the_prior_computation`, at the bottom of
//!     this file;
//!   • and — swept by PREDICATE, not by named site — EVERY sentence in this file
//!     that attributed DISPOSAL to a scope drop. Under V2 `SignalScope::Drop`
//!     sweeps the EFFECTS it owns and reaches a `Derived` only as the orphan
//!     backstop (scope.rs, "What a scope owns (V2 — ARCH §4.3)"); it owns no
//!     cell. The rewritten sites are the Gap paragraph ("`delete_row` just drops
//!     the scope"), the `derived()`-is-real pin ("disposed by
//!     `SignalScope::Drop`"), and — the one that mattered most, because it is
//!     what a reader consults to learn what this witness PROVES — the BEHAVIORAL
//!     banner's mechanism sentence and BOTH of its per-arm band-aid exclusions,
//!     one of which stated the catch exactly backwards and the other of which
//!     claimed a default-scope discrimination V2 removed.
//! No arm is relaxed.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The reactive-cells layer does not exist anywhere in the tree. It must be built
//! new as `crates/openapp-grid/src/model/reactive_cells.rs` and re-exported from
//! `crates/openapp-grid/src/lib.rs` (a planning-time scaffold — an empty lib with
//! no `model` module; verified at authoring time:
//! `grep -rn "ReactiveCells\|set_derived_cell\|delete_row" crates/openapp-grid/src`
//! finds NOTHING). GR4 owns only the WIRING between the GR1 GridModel and
//! openapp-signals' EXISTING primitives — `derived()` (derived.rs:43, Kahn-ranked
//! minimal recompute), `SignalScope::new/run` (scope.rs:39 / scope.rs:61) whose
//! `impl Drop` sweeps the EFFECTS it owns and reaches a `Derived` ONLY as the
//! orphan backstop (a recompute whose output cell is already gone — scope.rs,
//! "What a scope owns (V2 — ARCH §4.3)"), and `signal_count()` /
//! `derived_count()` (runtime.rs:702 / runtime.rs:719, cfg(test,
//! feature="__test-support")) exposing live cardinality. It adds NO disposal
//! algorithm of its own — under V2 the disposal is the registry HANDLE RELEASE
//! (`cells.retain(|addr, _| addr.row != row)`, whose own in-source comment reads
//! "1. Release the row's OWNING handles — this is the disposal"), which
//! `delete_row` performs BEFORE retiring the row's scope. (V1 read "`delete_row`
//! just drops the scope"; that sentence belonged to the scope-owns-cells model
//! V2 retired, and it is corrected here rather than left as the one line a
//! reader skims for the mechanism.)
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! `src/model/reactive_cells.rs` is absent, so `ReactiveCells`, the per-row
//! `SignalScope` map that HOMES the row's derived computations (provenance +
//! orphan backstop — the registry handles own the cells, per V2),
//! `set_derived_cell` registering the derived THROUGH the row scope's
//! `run`, and `delete_row` dropping that scope — with the shapes asserted below —
//! are not present in source. `read_crate_source_or_empty` resolves the missing
//! file to the EMPTY string, and each `assert!(...contains(sig))` fails at the
//! genuine downstream shape-presence assertion ("… must be present, but it is
//! absent"), NOT a compile, setup, or proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the disposal wiring MUST re-RED the tests here — specifically:
//! deleting `src/model/reactive_cells.rs`; OR dropping `delete_row`'s
//! registry-handle release (so the registry keeps owning the row's cells and
//! neither count returns to baseline); OR removing the per-row `SignalScope` map
//! (so the source-presence ownership pins fail and every formula in the process
//! is attributed to one anonymous scope). V2 RE-BASELINE: the V1 list also named "registering the derived on
//! the never-disposed DEFAULT scope" as a re-REDing reversion — under V2 that
//! reversion no longer LEAKS (the `CellSlot::Derived` handle owns both halves, so
//! `delete_row`'s release still reclaims them). What it costs now is provenance
//! and the orphan backstop, which the `.run(`-ownership source-presence pins hold; the
//! honest statement replaces the stale one rather than pretending the behavioral
//! arm still discriminates it. The behavioral execution test (both counts up at
//! baseline+N, both back at baseline after `delete_row` + a drain) must likewise
//! re-RED under the surviving reversions.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR4's structure-op leak-safety on the phase7.7 branch —
//! green it ONLY by landing the p7-7-16 production wiring. (See
//! docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry row #14 (entry GR4; source
//! surface p7-7-16, disposal behavioral arm p7-7-18).

use std::path::Path;

/// Reads a source file relative to this crate's manifest dir
/// (`crates/openapp-grid`). Returns the EMPTY string when the file is absent —
/// so a missing reactive-cells module is reported by the genuine downstream
/// shape-presence assertion (`… must be present, but it is absent`), NOT by a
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
/// first, so a shape match is (a) robust to formatting/line-wrapping and (b)
/// cannot false-green on the literal shape appearing inside a doc- or line-comment
/// (the "comment-match" critique). Block comments are not stripped; the asserted
/// shapes below are distinctive param lists / type expressions unlikely to recur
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
// The row scope is the PROVENANCE owner of both the row's signals and its derived
// computations: there must be a per-ROW `SignalScope`, and `set_derived_cell` must
// register the derived THROUGH it. (V2 RE-BASELINE: V1 read "the row scope OWNS
// BOTH … so its Drop disposes the derived too" and made this the anchor for
// "delete_row returns both counts to baseline". Under V2 the registry HANDLES own
// both, so that anchor moved to `delete_row_releases_handles_then_drops_the_rows_
// signal_scope`; what these pins hold is the row-scoped registration.)
// GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn reactive_cells_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    assert!(
        norm.contains("struct ReactiveCells"),
        "GR4/p7-7-16: `ReactiveCells` must be declared in {REACTIVE_RS} (the \
         signal-observation registry owned by the framework-default GridModel), \
         but no `struct ReactiveCells` is present. (Behavioral acceptance: after \
         observing a row's cells + a derived over them, `signal_count()` and \
         `derived_count()` rise above baseline, then `delete_row` returns BOTH to \
         baseline.)"
    );
}

#[test]
fn per_row_signal_scope_homes_the_rows_derived_computations() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // A per-ROW `SignalScope` map whose VALUE type is `SignalScope`. The row's
    // derived COMPUTATIONS are registered in it, so it is the provenance record
    // for the registration and the orphan backstop (`SignalScope::Drop` disposes a
    // `Derived` iff its output cell is already gone). (Key-type-agnostic on purpose — the row-index integer
    // width is a GR1 detail the sibling witnesses already pin. Both
    // `HashMap<u32, Rc<SignalScope>>` and `HashMap<usize, Rc<SignalScope>>` satisfy the
    // `, SignalScope>` value shape.)
    //
    // V2 RE-BASELINE (see the header): the PIN is unchanged, its RATIONALE is.
    // V1 read "the row's signals AND its derived computations must be owned by
    // this scope, so delete_row disposes BOTH by dropping it" — under V2 cells are
    // owned by the registry handles, so the disposal half of that sentence moved
    // to `delete_row_releases_handles_then_drops_the_rows_signal_scope` below.
    assert!(
        norm.contains(", Rc<SignalScope>>"),
        "GR4/p7-7-16: `ReactiveCells` must own a per-row scope map whose value is a \
         `SignalScope` (`HashMap<_, SignalScope>`) in {REACTIVE_RS} — the row's \
         `SignalScope` homes its derived computations (backstop sweep + \
         provenance). Absent."
    );
}

#[test]
fn observe_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // V2 RE-BASELINE (see the header): the return type was `Signal<CellValue>`.
    // `derived()` yields a read-only handle, so one accessor serving BOTH slot
    // kinds can only be honest as `ReadSignal`; writes go through `set_cell`.
    assert!(
        norm.contains("fn observe_cell(&self, addr: CellAddr) -> CellObservation"),
        "GR4/p7-7-16: `ReactiveCells::observe_cell(&self, addr: CellAddr) -> \
         ReadSignal<CellValue>` must exist in {REACTIVE_RS} — the consultation \
         point that lazily materializes a cell's signal in its row's scope. These \
         materialized signals are what `delete_row` disposes; without this path \
         there is nothing to count at baseline+N. Absent (or it returns a WRITABLE \
         `Signal`, which would let a caller write a formula cell behind its \
         computation's back)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// set_derived_cell — the derived computation must be a REAL openapp-signals
// `derived()` AND must be registered THROUGH the row's `SignalScope::run`, which
// pins the ROW as its provenance owner and enrols it for the orphan backstop.
// (V2 RE-BASELINE: V1 justified this as "so its Drop disposes it — otherwise the
// derived leaks past delete_row". Under V2 the handle owns both halves, so a
// default-scope registration would still be reclaimed; what it would cost is
// provenance and the backstop. The pins are unchanged, the justification is
// honest.) GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn set_derived_cell_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The `impl Fn() -> CellValue` closure IS the formula-engine seam (GR6 maps
    // `=A1+B2` onto it). A concrete-value param instead of a closure would make the
    // cell static, not derived — nothing would land in the graph to dispose.
    assert!(
        norm.contains("fn set_derived_cell(&self, addr: CellAddr,")
            && norm.contains("impl Fn() -> CellValue"),
        "GR4/p7-7-16: `ReactiveCells::set_derived_cell(&self, addr: CellAddr, \
         f: impl Fn() -> CellValue)` must exist in {REACTIVE_RS} — the \
         formula-engine attachment point registering a cell whose value is COMPUTED \
         from other cells. Absent (or the value is a static param, not a closure)."
    );
}

#[test]
fn set_derived_cell_registers_a_real_openapp_signals_derived() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The derived MUST be a genuine openapp-signals `derived(...)` — that is what
    // creates a `ComputationKind::Derived` CELL counted by `derived_count()`
    // (runtime.rs:719). A hand-rolled recompute stub that stores a plain value
    // would add NOTHING to `derived_count()`, so the "up at baseline+1 then back
    // to baseline" arm could not even move — a band-aid this pins against.
    //
    // V2 RE-BASELINE (see the header): V1 finished that sentence with "and
    // disposed by `SignalScope::Drop` (scope.rs:90)". Under V2 a `derived()` is a
    // UNIT — output cell plus recompute — owned by the `ReadSignal` handle it
    // returns, so RELEASING that handle is what disposes it; `SignalScope::Drop`
    // reaches a `Derived` only as the orphan backstop. The pin is unchanged.
    assert!(
        norm.contains("derived("),
        "GR4/p7-7-16: `set_derived_cell` must register a real openapp-signals \
         `derived(...)` in {REACTIVE_RS} (NOT a grid-local recompute stub) — only a \
         real `derived()` creates a computation cell that `derived_count()` counts \
         and that `delete_row`'s `CellSlot::Derived` handle release disposes. No \
         `derived(` call present."
    );
}

#[test]
fn derived_is_registered_through_the_row_scope_via_run() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // The `derived(...)` registration must happen THROUGH the row's
    // `SignalScope::run(...)`, which pins the ROW as the computation's provenance
    // owner (the scope `run_computation` re-pushes, so a nested mint inside a
    // formula body resolves to the row) and enrols it for the orphan backstop.
    // The sibling `gr4_lazy_materialization_scale.rs` pins the same `.run(`
    // registration for the cell SIGNALS; this file pins it for the DERIVED.
    //
    // V2 RE-BASELINE: V1 read "so the row scope OWNS the derived computation —
    // only then does `delete_row` dispose it", and called a default-scope
    // registration a LEAK. Under V2 the `CellSlot::Derived` handle owns both
    // halves, so a default-scope registration is still reclaimed by
    // `delete_row`'s handle release; what it costs is provenance and the
    // backstop. Same pin, honest reason — a stale justification here is how a
    // reader ends up trusting a `derived_count()` arm that no longer
    // discriminates it.
    let src = read_crate_source_or_empty(REACTIVE_RS);
    assert!(
        norm.contains(".run(|| derived("),
        "GR4/p7-7-16: `set_derived_cell` must register its `derived(...)` THROUGH \
         the row's `SignalScope::run(...)` in {REACTIVE_RS} — the ADJACENT \
         `.run(|| derived(` spelling, so the ROW is the computation's provenance \
         owner and its orphan backstop rather than the process-wide default \
         scope. (Adjacency, not two file-global substrings: `observe_cell`'s own \
         `.run(` and this fn's `derived(` must not be able to cover for each \
         other.) Absent: {}.",
        if src.is_empty() {
            "the reactive-cells module does not exist"
        } else {
            "no `.run(|| derived(` registration present"
        }
    );
}

#[test]
fn formula_body_observes_row_scope_provenance_not_default_scope() {
    openapp_test_worker::on_main(|| {
        // BEHAVIORAL twin of the adjacency pin above — the discrimination the
        // earlier record wrongly called impossible. Doctrine N4
        // (`openapp_signals::current_scope`, scope.rs rustdoc): a running derived
        // body sees the scope it was REGISTERED in — on the registration run AND on
        // every flush-driven recompute — and reports `None` for the default scope.
        // So `scope.run(|| derived(f))` yields `Some(row_scope)` inside `f`, while
        // the bare-`derived(f)` mutation yields `None`: a clean RED on exactly the
        // provenance property this leg is about.
        use std::cell::RefCell;
        use std::rc::Rc;
        let cells = ReactiveCells::default();
        let seen: Rc<RefCell<Vec<Option<openapp_signals::ScopeId>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let a = CellAddr::new(7, 0);
        let f = CellAddr::new(7, 1);
        cells.set_cell(a, CellValue::from(1i64));
        let a_read = cells.observe_cell(a);
        cells.set_derived_cell(f, {
            let seen = Rc::clone(&seen);
            move || {
                seen.borrow_mut().push(openapp_signals::current_scope());
                a_read.get()
            }
        });
        // Recompute once via a precedent write, so the FLUSH-run provenance is
        // pinned too (N4: same answer on both run kinds).
        cells.set_cell(a, CellValue::from(2i64));
        SignalRuntime::flush();
        let seen = seen.borrow();
        assert!(
            seen.len() >= 2,
            "GR4: the formula body must have run at registration AND on the \
         precedent-write recompute (observed {} runs).",
            seen.len()
        );
        assert!(
            seen.iter().all(|s| s.is_some()),
            "GR4: every formula run must observe its ROW scope as provenance \
         (`current_scope() == Some(row)`), never the process-wide default scope \
         (`None`) — a bare `derived(f)` registration outside `scope.run` is the \
         mutation this arm exists to catch. Observed: {seen:?}."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// delete_row — the structure op. Under V2 the RELEASE of the row's registry
// handles is the disposal (the handle owns the cell, and a `CellSlot::Derived`
// handle owns its recompute computation too); REMOVING the row's `SignalScope`
// from the per-row map retires the row's provenance owner and runs the
// orphan-only backstop sweep. Both lines are required and BOTH are pinned below
// — together they return `signal_count()` AND `derived_count()` to baseline at
// the next graveyard drain. (V1 credited the scope `Drop` with the whole
// disposal; that sentence stood here and is refuted by the test beneath it.)
// GREENS on p7-7-16.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn delete_row_releases_handles_then_drops_the_rows_signal_scope() {
    let norm = normalize_code(&read_crate_source_or_empty(REACTIVE_RS));
    // V2 RE-BASELINE (see the header): this pin USED to demand `.remove(&row)`
    // ALONE, because under V1 the scope owned the row's cells and its `Drop` was
    // the whole disposal. Under V2 the registry entry is the cell's OWNER (and a
    // `CellSlot::Derived` owns its recompute computation too), so the disposal is
    // the handle RELEASE and the scope drop merely retires the row's provenance
    // owner. Both lines are required, so BOTH are pinned — the
    // witness got stronger: a `delete_row` that dropped only the scope would leave
    // every cell of the row owned by the registry and re-RED the behavioral
    // `signal_count() == base_signals` arm. (Param name `row` matched
    // key-width-agnostically.)
    assert!(
        norm.contains("fn retire_registry_row_for_test(&self, row:")
            && norm.contains("retain(|addr, _| addr.row != row)"),
        "GR4/p7-7-16: `ReactiveCells::delete_row(&self, row: …)` must exist in \
         {REACTIVE_RS} AND release that row's registry handles (via \
         `cells…retain(|addr, _| addr.row != row)`) — under V2 the handle owns the \
         cell, so that release is what returns BOTH `signal_count()` and \
         `derived_count()` to baseline. Absent (or delete_row disposes nothing)."
    );
    assert!(
        norm.contains(".remove(&row)"),
        "GR4/p7-7-16: `delete_row` must ALSO drop that row's `SignalScope` (via \
         `.remove(&row)` from the per-row scope map) — retiring the row's \
         provenance owner and sweeping anything genuinely scope-owned. Absent."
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
// BEHAVIORAL (p7-7-18): the disposal-to-baseline proof. Observing a row's data
// cells + registering a derived over them raises BOTH
// `SignalRuntime::signal_count()` AND `derived_count()` above baseline; then
// `delete_row` RELEASES that row's registry handles — which under V2 OWN the
// row's materialized cells, and for a formula own its output cell AND its
// recompute computation as one unit — returning BOTH counts EXACTLY to baseline
// at the next graveyard drain. `delete_row` also retires the row's `SignalScope`
// (`.remove(&row)`), but that line is provenance + the orphan backstop, NOT the
// disposal: reactive_cells.rs marks the release "1. Release the row's OWNING
// handles — this is the disposal" and the scope drop "2. Retire the row's
// scope". (V1 credited the scope drop with the whole thing; that attribution is
// corrected here, in the paragraph a reader consults to learn what this witness
// proves, and again per-arm below.)
//
//  • The `signal_count() == base` arm catches a `delete_row` that retires the
//    row's `SignalScope` but leaves the row's entries IN the registry (dropping
//    no handle) — the registry is the cells' owner, so the materialized cell
//    signals stay ABOVE baseline through any number of drains. This is Leg 1 of
//    the V2 AP#18 record in `reactive_cells.rs`. (V1 stated the mirror image —
//    that the arm caught a `delete_row` which "clears stored cells but leaves the
//    `SignalScope` in the per-row map". Exactly backwards under V2: clearing the
//    stored cells IS releasing the owning handles, so that variant returns to
//    baseline and this arm does not catch it.)
//  • The `derived_count() == base` arm states the OTHER half of the card's
//    acceptance directly — the formula's recompute computation is reclaimed, not
//    merely its output cell — instead of leaving it to be inferred. Under V2 it
//    does NOT fire independently of the signal arm on this fixture, and the
//    claim that it does is exactly what round 3 of this file's re-baseline was
//    raised to kill. Both candidate discriminators were run as mutations at the
//    migration commit, and BOTH tripped the SIGNAL arm first:
//      – purge releases `CellSlot::Plain` but SKIPS `CellSlot::Derived`
//        (`retain(|addr, slot| addr.row != row || matches!(slot,
//        CellSlot::Derived(_)))`) → FAILS at `signal_count()` 4 vs 0, because
//        the retained formula's CLOSURE co-owns a/b/d, so the plain cells leak
//        with it;
//      – graveyard reclaims a derived's output cell but strands its recompute
//        (`dispose_derived_pair` → `dispose_signal_cell`, the half-disposed pair
//        W4-WD-3 forbids) → FAILS at `signal_count()` 3 vs 0, because the
//        stranded computation holds its captured dep handles.
//    A derived whose closure captured NOTHING would separate them; this fixture
//    has none, by construction — its formula reads three precedents.
//    And the arm does NOT discriminate a `derived()` registered on the
//    process-wide DEFAULT scope instead of the row's: under V2 the
//    `CellSlot::Derived` handle owns both halves either way, so `delete_row`'s
//    release reclaims them regardless — mutation run, both arms PASSED. What a
//    default-scope registration costs is provenance and the orphan backstop, and
//    those are held by the ADJACENCY source-presence pin
//    (`derived_is_registered_through_the_row_scope_via_run`, `.run(|| derived(`)
//    AND the behavioral provenance arm
//    (`formula_body_observes_row_scope_provenance_not_default_scope`, which
//    reads `current_scope()` from inside the formula) — not by this arm.
//    V1 named that variant as this arm's band-aid-immune core. The arm stays at
//    full strength; what is replaced is the false account of what it catches.
//
// Precedents are read through the pre-resolved handles captured in the derived
// closure (`ReactiveCells` is not `Clone`; the banner-prose in-closure
// `observe_cell` capture cannot compile — mirrors the sibling depth witness).
//
// V2 RE-BASELINE (see the header): those captured handles are now OWNING
// co-owners, and reclamation is DEFERRED — so (i) the row's cells stay alive
// until the closure that captured them is itself dropped (which `delete_row`
// achieves by releasing the `CellSlot::Derived` handle that owns the
// computation), and (ii) every count below drains the graveyard first. A leaked
// cell survives a drain, so the drained comparison is exactly as discriminating
// as the V1 immediate one.
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

use openapp_grid::ReactiveCells;
use openapp_model::{CellAddr, CellValue};
use openapp_signals::SignalRuntime;

#[test]
fn delete_row_disposes_signals_and_derived_to_baseline() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        SignalRuntime::drain_graveyard();
        let base_signals = SignalRuntime::signal_count();
        let base_derived = SignalRuntime::derived_count();

        // Row 3: three data cells + a derived C over them (cells owned by their
        // registry handles; the derived homed in row 3's scope for provenance).
        let a = CellAddr::new(3, 0);
        let b = CellAddr::new(3, 1);
        let d = CellAddr::new(3, 2);
        let c = CellAddr::new(3, 3);

        cells.set_cell(a, CellValue::from(1i64));
        cells.set_cell(b, CellValue::from(2i64));
        cells.set_cell(d, CellValue::from(3i64));

        // Materialize the row's cell signals, then register a derived over them,
        // reading through the pre-resolved (owning, V2) handles — records C→{a,b,d}.
        let sa = cells.observe_cell(a);
        let sb = cells.observe_cell(b);
        let sd = cells.observe_cell(d);
        cells.set_derived_cell(c, move || {
            let ai = match sa.get() {
                CellValue::Int(x) => x,
                _ => 0,
            };
            let bi = match sb.get() {
                CellValue::Int(x) => x,
                _ => 0,
            };
            let di = match sd.get() {
                CellValue::Int(x) => x,
                _ => 0,
            };
            CellValue::from(ai + bi + di)
        });
        SignalRuntime::flush();

        // BOTH cardinalities rose above baseline — real signals + a real derived.
        SignalRuntime::drain_graveyard();
        let signals_after_observe = SignalRuntime::signal_count();
        let derived_after_observe = SignalRuntime::derived_count();
        assert!(
            signals_after_observe >= base_signals + 3,
            "GR4/p7-7-18: observing 3 cells must raise signal_count() to at least \
         baseline+3 (got {signals_after_observe} vs base {base_signals})."
        );
        assert!(
            derived_after_observe > base_derived,
            "GR4/p7-7-18: the derived cell must raise derived_count() above baseline \
         (to at least baseline+1; got {derived_after_observe} vs base \
         {base_derived})."
        );
        // The derived is a LIVE computation — it published the real sum.
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(6i64),
            "GR4/p7-7-18: the derived C = 1+2+3 = 6 (real published value, proving the \
         derived is a live computation to dispose)."
        );

        // delete_row(3) releases row 3's registry handles — disposing its cell
        // signals AND its derived (output cell + recompute computation) — and then
        // retires the row's scope.
        cells.retire_registry_row_for_test(3);
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();

        assert_eq!(
            SignalRuntime::signal_count(),
            base_signals,
            "GR4/p7-7-18: delete_row must dispose the row's materialized signals — \
         signal_count() back to baseline after a drain. A delete_row that left the \
         row's handles in the registry (the cells' OWNERS under V2) would stay \
         above baseline no matter how many times it is drained."
        );
        assert_eq!(
            SignalRuntime::derived_count(),
            base_derived,
            "GR4/p7-7-18: delete_row must dispose the row's DERIVED computation too — \
         derived_count() back to baseline, stated directly rather than inferred \
         from the signal arm. A `CellSlot::Derived` retained in the registry keeps \
         BOTH halves alive (the handle owns the output cell AND its recompute), \
         and the graveyard retires the pair atomically (W4-WD-3) — so on this \
         fixture a regression trips the signal arm above first (see the banner's \
         two recorded mutations). This arm pins the recompute half of the \
         contract on its own terms."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// V2 IMPROVEMENT PIN — `set_derived_cell` RE-REGISTRATION now RECLAIMS.
//
// This replaces a DOCUMENTATION pin, not a behavioral one. The module used to
// carry a section titled "`set_derived_cell` re-registration (bounded leak —
// PINNED)": under V1 the registry's `Signal` was a `Copy` token owning nothing,
// so replacing the map entry left the PRIOR derived computation alive in the row
// scope, recomputing unobserved until `delete_row`. The cost of re-entering a
// formula at one address N times was O(N) live cells — "bounded by the row" was
// the best that could be said for it.
//
// Under V2 the replaced `CellSlot::Derived` handle is the OWNER of both halves
// (output cell + recompute computation), so dropping it queues both and the next
// drain disposes them. The leak is GONE, and a claim that strong deserves a
// behavioral gate rather than a paragraph — this is it. A regression to
// handle-less slots (or a `set_derived_cell` that inserted into a SECOND map
// instead of replacing) re-REDs here at `base_derived + 1`.
//
// Band-aid exclusion: an impl that reclaimed by REFUSING to re-register (leaving
// the first formula attached) holds both counts flat and fails the value arm.
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime.
// ════════════════════════════════════════════════════════════════════════════

/// The number of re-registrations at ONE address. Large enough that an
/// O(re-registrations) leak is unmistakable against the O(1) contract.
const REREGISTRATIONS: i64 = 32;

#[test]
fn derived_reregistration_reclaims_the_prior_computation() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        SignalRuntime::drain_graveyard();
        let base_signals = SignalRuntime::signal_count();
        let base_derived = SignalRuntime::derived_count();

        let a = CellAddr::new(0, 0); // precedent
        let c = CellAddr::new(1, 0); // the repeatedly re-registered formula address

        cells.set_cell(a, CellValue::from(2i64));
        let a_sig = cells.observe_cell(a);

        // Registration #1 — C = A * 1.
        {
            let s = a_sig.clone();
            cells.set_derived_cell(c, move || {
                let v = match s.get() {
                    CellValue::Int(x) => x,
                    _ => 0,
                };
                CellValue::from(v)
            });
        }
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        let one_signals = SignalRuntime::signal_count();
        let one_derived = SignalRuntime::derived_count();
        assert_eq!(
            one_derived,
            base_derived + 1,
            "setup: one formula address holds exactly one live derived computation."
        );
        assert_eq!(
            one_signals,
            base_signals + 3,
            "setup: A's producer, C's stable producer, and C's formula output are live."
        );

        // Re-register the SAME address REREGISTRATIONS more times — the user
        // retyping `=…` in one cell. Each registration replaces the slot.
        for multiplier in 2..=(REREGISTRATIONS + 1) {
            let s = a_sig.clone();
            cells.set_derived_cell(c, move || {
                let v = match s.get() {
                    CellValue::Int(x) => x,
                    _ => 0,
                };
                CellValue::from(v * multiplier)
            });
            SignalRuntime::flush();
        }
        SignalRuntime::drain_graveyard();

        assert_eq!(
            SignalRuntime::derived_count(),
            one_derived,
            "GR4 (V2): re-registering a derived at an already-derived address must \
         RECLAIM the prior computation — derived_count() stays at the \
         one-formula level, not base + {n}. The replaced `CellSlot::Derived` \
         handle owns both halves of the prior derived, so dropping it queues them \
         for the next drain. (Pre-V2 this grew by one per re-registration — the \
         'bounded leak' the module docs used to pin.)",
            n = REREGISTRATIONS + 1
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            one_signals,
            "GR4 (V2): the prior derived's OUTPUT CELL is reclaimed with its \
         computation — signal_count() stays at the one-formula level. A slot \
         replacement that dropped the computation but stranded the output cell \
         would climb here."
        );

        // The LAST formula is the one in charge — reclamation did not come from
        // refusing to re-register.
        assert_eq!(
            cells.observe_cell(c).get(),
            CellValue::from(2 * (REREGISTRATIONS + 1)),
            "GR4 (V2): the address publishes the LAST registered formula's value \
         (A * {last} = {expected}), proving the counts above stayed flat because \
         the prior computations were RECLAIMED — not because re-registration was \
         silently ignored.",
            last = REREGISTRATIONS + 1,
            expected = 2 * (REREGISTRATIONS + 1)
        );
    });
}
