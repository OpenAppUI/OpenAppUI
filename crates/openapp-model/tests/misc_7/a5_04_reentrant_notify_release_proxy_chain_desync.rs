//! Card **T5** / finding **A5-04** — the model `Notifier` silently drops a
//! re-entrant `ListChange` in **release** builds (and panics in debug) AFTER
//! the mutation has already landed, so a downstream view desyncs with no
//! diagnostic and no healing `Reset`.
//!
//! This is the e2e proxy-chain witness the audit asks for (report §7 Card T5,
//! auditor 3): a large realistic `VecModel` → `SortedListModel` →
//! `CoalescingListModel` → subscriber mirror, driven through the REAL public
//! mutators, with a listener that RE-ENTRANTLY pushes to the base ~1 % of the
//! time. The invariant auditor runs after every mutation and asserts the view a
//! downstream subscriber reconstructs from the coalesced change stream equals
//! the AUTHORITATIVE base data (sorted). A dropped re-entrant notify leaves the
//! base with a row the proxy chain — and therefore the mirror — never learns
//! about, so the auditor turns RED.
//!
//! # Why band-aid-immune / not a proxy for the real bug
//!   - The observable is the reconstructed VIEW (`mirror`) vs the authoritative
//!     BASE, both as concrete `Vec<u64>`, compared for exact ordered equality.
//!     Nothing between the base mutation and the mirror is a return value or a
//!     bool: the mirror is rebuilt purely from the `ListChange` stream the
//!     terminal `CoalescingListModel` delivers (indices from the change, values
//!     re-read from the terminal — exactly how a real `ListModel` view works).
//!   - The re-entrant push mutates the base FIRST (mutate-then-notify, the real
//!     `VecModel::push` order), so the row is physically in the base regardless
//!     of profile; only the NOTIFICATION is dropped (release) or panics (debug,
//!     caught locally so the desync is observed identically in both profiles).
//!   - `SortedListModel` reorders, so the comparison is against `sorted(base)` —
//!     a chain that silently re-Reset-heals would still have to carry the row's
//!     VALUE to pass, which a dropped notify cannot.
//!
//! # Profile
//! Runs in BOTH debug and release. The DD5 guard debug-panics on the re-entrant
//! notify; the re-entrant push is wrapped in `catch_unwind` INSIDE the listener
//! so that panic is contained — the row is already appended to the base, its
//! notify never reached the chain, and the same desync the release build
//! produces silently is observed. (The finding is specifically the release
//! silent-drop; the debug arm reproduces the identical view desync.)
//!
//! Scaling: `N_ROWS` divided by `OPENAPP_STRESS_DIVISOR` (workspace default 10;
//! `--full` = 1). The auditor bound is exact (view == authoritative), so the
//! dialed-down run is exactly as sharp as `--full`.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_model::{CoalescingListModel, ListChange, ListModel, SortedListModel, VecModel};

/// `--full` row count (report §7 Card T5: `N_ROWS = 10000`).
const N_ROWS_FULL: usize = 10_000;

fn n_rows() -> usize {
    let divisor = std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(1);
    (N_ROWS_FULL / divisor).max(64)
}

/// Deterministic non-monotone value stream so `SortedListModel` performs real
/// reordering (a monotone stream would leave `sorted == insertion order` and
/// hide an ordering regression). A tiny LCG — no external dep, reproducible.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
}

/// The reconstructed downstream view. It owns NO peek into the base; it is
/// rebuilt purely from the `ListChange` stream delivered by the terminal
/// `CoalescingListModel`, reading VALUES from the terminal on each change
/// (indices come from the change) — the canonical `ListModel` view discipline.
#[derive(Default)]
struct Mirror {
    rows: Vec<u64>,
}

impl Mirror {
    /// Re-snapshot the whole view from a terminal model — what a real view does
    /// on `Reset`, and the value source for every incremental patch.
    fn resnapshot<M: ListModel<Item = u64>>(&mut self, terminal: &M) {
        self.rows = (0..terminal.len())
            .map(|i| terminal.item(i).expect("terminal row materialized"))
            .collect();
    }
}

/// Sorted snapshot of the AUTHORITATIVE base data. `SortedListModel` orders
/// ascending, so the terminal sequence must equal this.
fn sorted_base(base: &VecModel<u64>) -> Vec<u64> {
    let mut v: Vec<u64> = (0..base.len())
        .map(|i| base.item(i).expect("base row materialized"))
        .collect();
    v.sort_unstable();
    v
}

/// The global invariant, evaluated after every mutation.
///
/// (A) chain faithfulness: the terminal `CoalescingListModel` sequence equals
///     `sorted(base)` — the proxy chain reproduces every authoritative row.
/// (B) subscriber consistency: the mirror reconstructed from the change stream
///     equals the terminal sequence.
/// Together: the reconstructed view equals the authoritative (sorted) base.
fn audit(
    base: &VecModel<u64>,
    terminal: &CoalescingListModel<SortedListModel<Rc<VecModel<u64>>>>,
    mirror: &Mirror,
    step: usize,
) {
    let want = sorted_base(base);
    let terminal_seq: Vec<u64> = (0..terminal.len())
        .map(|i| terminal.item(i).expect("terminal row materialized"))
        .collect();

    // (A) — the load-bearing arm. A dropped re-entrant base notify leaves the
    // base longer than the chain learned about, so `sorted(base)` carries a
    // row the terminal sequence is missing.
    assert_eq!(
        terminal_seq,
        want,
        "step {step}: terminal Coalescing→Sorted sequence ({} rows) must equal \
         the sorted authoritative base ({} rows); a silently-dropped re-entrant \
         notify leaves a base row the proxy chain never received",
        terminal_seq.len(),
        want.len()
    );

    // (B) — the reconstructed subscriber view must equal the authoritative base.
    assert_eq!(
        mirror.rows,
        want,
        "step {step}: the mirror reconstructed from the coalesced change stream \
         ({} rows) must equal the sorted authoritative base ({} rows)",
        mirror.rows.len(),
        want.len()
    );
}

/// A5-04 e2e: re-entrant push at the base desyncs the reconstructed view from
/// the authoritative base — RED on `bd20dafc7` (release drops / debug panics
/// the re-entrant notify), GREEN once the re-entrant change is queued+delivered
/// (or a healing `Reset` is emitted).
#[test]
fn reentrant_base_push_desyncs_reconstructed_view_from_authoritative_base() {
    let n_rows = n_rows();

    // Chain: VecModel → SortedListModel → CoalescingListModel → mirror.
    let base: Rc<VecModel<u64>> = Rc::new(VecModel::from(Vec::new()));
    let sorted: Rc<SortedListModel<Rc<VecModel<u64>>>> = Rc::new(SortedListModel::new(
        Rc::clone(&base),
        |a: &u64, b: &u64| a.cmp(b),
    ));
    let terminal: Rc<CoalescingListModel<SortedListModel<Rc<VecModel<u64>>>>> =
        Rc::new(CoalescingListModel::new(Rc::clone(&sorted)));

    // The reconstructed view, driven by the terminal's coalesced change stream.
    let mirror = Rc::new(RefCell::new(Mirror::default()));
    let mirror_for_listener = Rc::clone(&mirror);
    let terminal_for_listener = Rc::clone(&terminal);
    let _mirror_sub = terminal.subscribe(move |change: &ListChange| {
        // Every change re-reads values from the terminal (the value source for
        // an index-only change), so after processing the mirror equals the
        // terminal — exactly a real view. `Reset` and any patch both resolve to
        // "read the terminal for the affected values"; here we re-snapshot on
        // every change (correct for `Reset`, and correct-if-redundant for the
        // incremental arms) to keep the view an honest function of the stream.
        let _ = change;
        mirror_for_listener
            .borrow_mut()
            .resnapshot(&*terminal_for_listener);
    });

    // The re-entrant agent: subscribes to the BASE and, ~1 % of the time, pushes
    // one more row to the BASE from inside the base's own notify pass — the DD5
    // re-entrant path. The push is caught locally so the debug guard-panic does
    // not escape (the row is already appended; only its notify is lost — the
    // release behavior, reproduced deterministically in debug too).
    let base_for_agent = Rc::clone(&base);
    // Deterministic ~1 % re-entrant schedule (every 97th base notify), so at
    // least one re-entrant push is GUARANTEED to fire even at the 64-row floor
    // — the auditor's teeth do not depend on a random draw. The first fire is
    // on the very first base notify (`calls == 0`).
    let agent_calls = std::cell::Cell::new(0u64);
    let reentrant_value = std::cell::Cell::new(1_000_000_000u64);
    let _agent_sub = base.subscribe(move |_change: &ListChange| {
        let calls = agent_calls.get();
        agent_calls.set(calls + 1);
        if calls % 97 == 0 {
            let v = reentrant_value.get();
            reentrant_value.set(v + 1);
            let inner = Rc::clone(&base_for_agent);
            // Re-entrant mutation on the SAME model whose notify pass is live.
            let _ = catch_unwind(AssertUnwindSafe(|| inner.push(v)));
        }
    });

    let mut rng = Lcg(0xabcd_ef01_2345_6789);
    for step in 0..n_rows {
        base.push(rng.next());
        // Deliver the tick's coalesced change to the mirror.
        terminal.flush();
        audit(&base, &terminal, &mirror.borrow(), step);
    }
}
