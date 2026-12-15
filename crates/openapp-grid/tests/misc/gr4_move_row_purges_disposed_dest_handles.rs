//! Phase 7.7 GR4 fix-tail FT-3 — `move_row` onto an OCCUPIED destination must
//! PURGE the destination row's stale registry handles, so a later `observe_cell`
//! there re-materializes a LIVE cell instead of serving a severed one.
//!
//! ── V2 RE-BASELINE (signals-v2 migration) — READ THIS FIRST ─────────────────
//! This witness was authored against the V1 signal runtime and it has STOPPED
//! DISCRIMINATING there; the arms below are the V2 replacement, at full strength.
//! Verified by revert-replay during the migration: with the purge reverted to
//! `cells.retain(|a, _| a.row != from)`, the V1 file PASSED — a silently
//! non-discriminating gate, which is worse than no gate.
//!
//! WHY it stopped. Under V1 a `SignalScope` OWNED the cells minted inside it, so
//! replacing row `to`'s scope TORE DOWN its cells and any surviving registry
//! handle was DEAD: `.get()` on it tripped openapp-signals' "signal whose owning
//! scope was already dropped" panic. The purge's job was to keep that dead handle
//! out of the registry, and the panic was the observable.
//!
//! Under V2 a cell is owned by its HANDLES. Replacing row `to`'s scope tears down
//! nothing that a handle still holds, so the un-purged handle is ALIVE and the
//! panic is gone — leaving the old arms (`.get()` must not panic; a write must be
//! readable) satisfied by BOTH the fixed and the broken implementation.
//!
//! WHAT REPLACES IT. Two genuine V2 observables, each strictly discriminating:
//!
//!   1. **REGISTRY/HELD-HANDLE DIVERGENCE (plain cells).** The purge SEVERS the
//!      destination row's cells from the registry. A later `observe_cell` there
//!      must return a FRESH, DISTINCT cell (different `SignalId`) seeded from the
//!      COMMITTED model value, and registry writes must reach that fresh cell
//!      only — the externally held handle keeps reading its own last value,
//!      alive and panic-free. Without the purge, `observe_cell` hands back the
//!      very cell the consumer holds: the ids match and the write is visible
//!      through the held handle. That id/divergence pair is the arm.
//!
//!   2. **THE SURVIVING FORMULA (derived cells) — the sharpest case under V2.**
//!      A `SignalScope`'s treatment of a `Derived` is an ORPHAN BACKSTOP ONLY: it
//!      disposes one *iff its output cell is already gone*, precisely so that
//!      dropping a scope can never tear a live derived in half. So replacing row
//!      `to`'s scope does NOT freeze the formulas registered there — they stay
//!      fully LIVE, recomputing off their own precedents. That is what makes the
//!      purge load-bearing: after the move, row `to`'s registry identity is row
//!      `from`'s, and an un-purged `CellSlot::Derived` would go on answering for
//!      an address that now belongs to the moved row — confident, freshly-computed
//!      answers off the replaced row's precedents, correctable only by a
//!      `set_cell` nobody knows to issue. Arm 3 below pins
//!      both halves: the address must come back as a writable PLAIN cell seeded
//!      from the committed model value, AND the severed formula must still be
//!      alive (proving the harm is mis-attribution, not a frozen orphan — the
//!      story V1's teardown model would have predicted and V2 does not produce).
//!
//! ── The sharp edge (Wave-4 council correctness finding 4) ────────────────────
//! Per the PINNED registry/model coherence contract,
//! `ReactiveCells::move_row(from, to)` onto an occupied destination replaces the
//! destination row's `SignalScope` in the map. Before FT-3, `move_row` re-keyed
//! the SOURCE row's handles and dropped the source-row keys — but it did NOT
//! purge the DESTINATION row's stale handles for columns the moved source row
//! does NOT cover.
//!
//! ── AP#18 revert-replay (re-recorded for V2) ────────────────────────────────
//! Reverting the purge — restoring `move_row`'s `cells.retain(|a, _| a.row !=
//! from)` (dropping only the source row, leaving row `to`'s stale handles) —
//! re-REDs this test on EVERY arm below that names an id or a divergence:
//!   • `resurrected.id() != held.id()` fails (same cell handed back);
//!   • `held.get()` observes the registry write 222 (no severance);
//!   • the formula column keeps the REPLACED row's live formula: same id, its
//!     own computed value instead of the committed 300, and the write at that
//!     address DETACHES the un-purged formula and mints a fresh cell — so the
//!     arm-3 id-STABILITY assertion (the write must land on the very cell the
//!     purge already re-materialized) fails too.
//! Restoring the `a.row != from && a.row != to` purge → GREEN. (Re-run and
//! confirmed at the migration commit; the third bullet was re-stated when
//! `set_cell` took on formula-REPLACEMENT semantics — under the earlier shadow
//! rule it read "`set_cell` there is a silent no-op", and the id-stability
//! assertion was added so this arm keeps discriminating the purge either way.)
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions.
//!
//! Run under nextest (process-per-test) for a fresh thread-local signal runtime.

use openapp_grid::ReactiveCells;
use openapp_model::{CellAddr, CellValue};
use openapp_signals::SignalRuntime;

/// Unwrap an `Int` cell, or fail loudly — the formula arms below are only
/// meaningful over integers.
fn int_of(v: CellValue) -> i64 {
    match v {
        CellValue::Int(x) => x,
        other => panic!("expected an Int cell, got {other:?}"),
    }
}

#[test]
fn move_row_onto_occupied_dest_purges_uncovered_column_handles() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();

        // Source row 0 covers ONLY column 0.
        let src = CellAddr::new(0, 0);
        cells.set_cell(src, CellValue::from(1i64));
        let src_sig = cells.observe_cell(src); // materialize row-0 scope + (0,0)

        // Destination row 5 covers three columns; the source covers only column 0.
        let dst_covered = CellAddr::new(5, 0); // covered by the move
        let dst_uncovered = CellAddr::new(5, 1); // UNCOVERED, plain, externally held
        let dst_formula = CellAddr::new(5, 2); // UNCOVERED, DERIVED — the formula arm
        let precedent = CellAddr::new(7, 0); // lives in ANOTHER row, untouched by the move

        cells.set_cell(dst_covered, CellValue::from(100i64));
        cells.set_cell(dst_uncovered, CellValue::from(200i64));
        // Committed BEFORE the formula is attached: this is the value the address
        // must seed from once the formula slot is purged (the formula shadows the
        // stored value, it does not erase it).
        cells.set_cell(dst_formula, CellValue::from(300i64));
        cells.set_cell(precedent, CellValue::from(4i64));

        let _d0 = cells.observe_cell(dst_covered); // materialize (5,0) in row-5 scope
        let held = cells.observe_cell(dst_uncovered); // EXTERNALLY held handle to (5,1)
        let p_sig = cells.observe_cell(precedent);

        // A formula at an UNCOVERED destination column, registered in row 5's scope
        // but reading a precedent in row 7 — so the move replaces its registration
        // scope while leaving both it and its precedent perfectly alive.
        cells.set_derived_cell(dst_formula, move || {
            CellValue::from(int_of(p_sig.get()) * 10)
        });
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(dst_formula).get(),
            CellValue::from(40i64),
            "setup: the formula at the uncovered destination column publishes \
         precedent*10 = 40 through a real derived."
        );

        let held_id = held.id();
        // Held EXTERNALLY across the move, so arm 3 can prove what actually happens
        // to a formula at a replaced destination row: it survives, LIVE.
        let held_formula = cells.observe_cell(dst_formula);

        // Move source row 0 ONTO occupied destination row 5. Per the pinned contract
        // this REPLACES row 5's scope and PURGES row 5's registry handles; column 0
        // is re-inserted with the moved handle, columns 1 and 2 are simply gone.
        cells.replace_registry_row_for_test(0, 5);

        // ── Arm 1: the uncovered PLAIN column re-materializes a DISTINCT live cell ──
        let resurrected = cells.observe_cell(dst_uncovered);
        assert_ne!(
            resurrected.id(),
            held_id,
            "FT-3 (V2): after move_row onto an occupied destination, the uncovered \
         destination column must be SEVERED from the registry — `observe_cell` \
         re-materializes a FRESH cell, not the one an external consumer still \
         holds. Without the purge the registry hands back the very same cell and \
         these ids match."
        );
        assert_eq!(
            resurrected.get(),
            CellValue::from(200i64),
            "FT-3 (V2): the re-materialized cell is seeded from the COMMITTED GR1 \
         model value (200), so the registry's view of the address is correct \
         rather than blank."
        );

        // ── Arm 2: the divergence is real — registry writes reach the fresh cell only ──
        cells.set_cell(dst_uncovered, CellValue::from(222i64));
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(dst_uncovered).get(),
            CellValue::from(222i64),
            "FT-3 (V2): the re-materialized cell is LIVE — it accepts writes and \
         reads them back."
        );
        assert_eq!(
            held.get(),
            CellValue::from(200i64),
            "FT-3 (V2): the externally held handle is SEVERED, not dead — it still \
         reads its own last value (no torn-down-scope panic, which is what V1 \
         produced here) and does NOT observe the registry's write. That \
         divergence is the honest cost of the purge, and pinning it is what stops \
         a future impl from quietly re-attaching the stale handle."
        );

        // ── Arm 3: the uncovered DERIVED column — the mis-attribution the purge ───
        //           prevents.
        let refreshed = cells.observe_cell(dst_formula);
        assert_ne!(
            refreshed.id(),
            held_formula.id(),
            "FT-3 (V2, band-aid-immune): the uncovered destination column carrying a \
         FORMULA must be purged too. After the move that address belongs to the \
         MOVED row, which covers no such column — leaving the replaced row's \
         formula in the registry makes it go on answering there, off the replaced \
         row's precedents. Without the purge these ids match."
        );
        let refreshed_id = refreshed.id();
        assert_eq!(
            refreshed.get(),
            CellValue::from(300i64),
            "FT-3 (V2): the purged formula address comes back as a PLAIN cell seeded \
         from the committed GR1 model value (300) — not the formula's output \
         (40), which is what an un-purged slot would keep reporting."
        );
        cells.set_cell(dst_formula, CellValue::from(333i64));
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(dst_formula).get(),
            CellValue::from(333i64),
            "FT-3 (V2): and the re-materialized formula address is WRITABLE again — \
         the purge left an ordinary PLAIN data cell there."
        );
        assert_eq!(
            cells.observe_cell(dst_formula).id(),
            refreshed_id,
            "FT-3 (V2, band-aid-immune): the write landed on the very cell the purge \
         re-materialized — `set_cell` pushed into it rather than minting a new \
         one. This is the arm that keeps discriminating the purge now that \
         `set_cell` REPLACES a formula: without the purge the address would still \
         hold the replaced row's `CellSlot::Derived`, the write would DETACH it, \
         and `observe_cell` would hand back a fresh cell with a different id."
        );

        // ── Arm 3b: the severed formula is LIVE, not frozen — the harm the purge ──
        // prevents is MIS-ATTRIBUTION, not a dead computation. Writing its precedent
        // recomputes it; the registry address is untouched by that recompute.
        cells.set_cell(precedent, CellValue::from(5i64));
        SignalRuntime::flush();
        assert_eq!(
            held_formula.get(),
            CellValue::from(50i64),
            "FT-3 (V2): the purged formula is still a LIVE computation — it recomputes \
         to 5*10 = 50 off its own precedent. `SignalScope::Drop` disposes a \
         `Derived` only as an ORPHAN (output cell already gone), so replacing row \
         5's scope never froze it. That is exactly why leaving it in the registry \
         would be harmful rather than merely stale: it would keep publishing \
         confident, freshly-computed answers for an address that is no longer its \
         own."
        );
        assert_eq!(
            cells.observe_cell(dst_formula).get(),
            CellValue::from(333i64),
            "FT-3 (V2): and the registry's address is unmoved by that recompute — the \
         severance is total, in both directions."
        );

        // ── Arm 4: the covered destination column carries the MOVED source cell ────
        assert_eq!(
            cells.observe_cell(dst_covered).id(),
            src_sig.id(),
            "FT-3: the covered destination column carries the very cell the source \
         row held (same `SignalId`), so a subscriber registered against the \
         source address before the move still sees writes at the new address."
        );
        assert_eq!(
            cells.observe_cell(dst_covered).get(),
            CellValue::from(1i64),
            "FT-3: the covered destination column carries the moved source signal \
         (value 1 from source row 0), not the replaced destination signal."
        );

        // ── Arm 5: the severed cell was alive on that handle ALONE, and reclaims ───
        SignalRuntime::drain_graveyard();
        let before_drop = SignalRuntime::signal_count();
        drop(held);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            before_drop - 1,
            "FT-3 (V2): the purged cell survived only because the consumer held it — \
         memory tracks reachability. Dropping that last handle reclaims it at the \
         next drain, so the purge severs without leaking."
        );
    });
}
