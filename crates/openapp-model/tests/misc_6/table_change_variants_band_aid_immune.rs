//! MTB/table SUITE — band-aid-immune witnesses for the `TableChange` variants
//! that no production mutator constructs yet (the five non-`CellUpdated`
//! variants) AND for the `TableSubstrate` table-channel delivery path
//! (`emit` / `listener_count` / re-entrant guard / registration order /
//! multi-listener), pinned on the **`Notifier<TableChange>` monomorphization**
//! that the existing list-channel tests never exercise.
//!
//! Gap-map entries covered (Stage-A audit, subsystem "table"):
//!   * table.rs:80-122 `RowsInserted` variant
//!   * table.rs:91-97  `RowsRemoved` variant
//!   * table.rs:99-105 `RowsUpdated` variant
//!   * table.rs:116-117 `ColumnsChanged` variant
//!   * table.rs:119-122 `Reset` variant
//!   * table.rs:283-285 `TableSubstrate::listener_count`
//!   * table.rs:276-278 `TableSubstrate::emit` — re-entrant guard + registration
//!     order + multi-listener on the TABLE channel
//!
//! Every observable is band-aid-immune (AP#15): a listener-owned capture buffer,
//! a spy `Cell<usize>` fire-counter, an exact `==`/`assert_ne!` on a *constructed*
//! variant, or an exact Debug-string oracle — never a bare bool or a return value
//! the production could fake.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_model::{ColumnIdAny, Notifier, TableChange, TableModel};

/// A minimal column-id type for the `CellUpdated` deliveries below. Only one
/// variant is needed here (the variant-equality / discriminant gaps are pinned
/// directly on `TableChange`, not on the column id).
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// ===========================================================================
// 1. THE FIVE NON-`CellUpdated` VARIANTS — PartialEq / Debug / discriminant
// ===========================================================================
//
// These variants are NEVER constructed by any production mutator (RowsModel has
// no insert/remove/update/reset/columns mutator yet), so their derived
// `PartialEq`/`Debug` bodies and their payloads are 100% dead-coverage. Each
// witness CONSTRUCTS the variant and pins:
//   (a) field-discriminating equality (a per-field-drop mutant in derived
//       `PartialEq` survives without an `assert_ne!` that flips that field), and
//   (b) cross-variant inequality (a discriminant-confusion / unit-variant-
//       equality-collapse mutant survives without `assert_ne!` across same-shape
//       variants), and
//   (c) an exact Debug-string oracle (a Debug mutant survives without it).

/// `RowsInserted { start, len }` — both payload fields discriminate equality,
/// and the Debug rendering is pinned exactly.
#[test]
fn rows_inserted_payload_equality_and_debug() {
    let a = TableChange::RowsInserted { start: 2, len: 3 };
    let b = TableChange::RowsInserted { start: 2, len: 3 };
    let c = TableChange::RowsInserted { start: 2, len: 4 }; // len differs
    let d = TableChange::RowsInserted { start: 9, len: 3 }; // start differs

    assert_eq!(a, b, "structurally-identical RowsInserted compare equal");
    assert_ne!(
        a, c,
        "`len` must discriminate — a PartialEq mutant that ignores `len` dies here"
    );
    assert_ne!(
        a, d,
        "`start` must discriminate — a PartialEq mutant that ignores `start` dies here"
    );
    assert_eq!(
        format!("{a:?}"),
        "RowsInserted { start: 2, len: 3 }",
        "the derived Debug renders both named fields"
    );
}

/// `RowsRemoved { start, len }` — same field-discrimination + Debug, PLUS the
/// discriminant pin against the structurally-identical `RowsInserted`.
#[test]
fn rows_removed_payload_equality_debug_and_discriminant() {
    let a = TableChange::RowsRemoved { start: 0, len: 1 };
    let b = TableChange::RowsRemoved { start: 0, len: 1 };
    let c = TableChange::RowsRemoved { start: 0, len: 2 }; // len differs
    let d = TableChange::RowsRemoved { start: 5, len: 1 }; // start differs

    assert_eq!(a, b);
    assert_ne!(a, c, "`len` discriminates RowsRemoved");
    assert_ne!(a, d, "`start` discriminates RowsRemoved");

    // The DISCRIMINANT: RowsRemoved and RowsInserted are structurally identical
    // (both `{ start, len }`), so ONLY the discriminant distinguishes them. A
    // mutant mapping Removed -> Inserted (or a derived-PartialEq that compared
    // payloads while ignoring the discriminant) survives without this.
    assert_ne!(
        TableChange::RowsRemoved { start: 0, len: 1 },
        TableChange::RowsInserted { start: 0, len: 1 },
        "Removed and Inserted with identical payloads must compare UNEQUAL (discriminant)"
    );

    assert_eq!(
        format!("{a:?}"),
        "RowsRemoved { start: 0, len: 1 }",
        "the derived Debug names the RowsRemoved variant + both fields"
    );
}

/// `RowsUpdated { start, len }` — field-discrimination + Debug + discriminant
/// pin against BOTH other same-shape range variants.
#[test]
fn rows_updated_payload_equality_debug_and_discriminant() {
    let a = TableChange::RowsUpdated { start: 1, len: 2 };
    let b = TableChange::RowsUpdated { start: 1, len: 2 };
    let c = TableChange::RowsUpdated { start: 1, len: 3 }; // len differs
    let d = TableChange::RowsUpdated { start: 4, len: 2 }; // start differs

    assert_eq!(a, b);
    assert_ne!(a, c, "`len` discriminates RowsUpdated");
    assert_ne!(a, d, "`start` discriminates RowsUpdated");

    // Pin the discriminant across ALL THREE identically-shaped range variants.
    assert_ne!(
        TableChange::RowsUpdated { start: 0, len: 1 },
        TableChange::RowsInserted { start: 0, len: 1 },
        "RowsUpdated != RowsInserted with identical payloads"
    );
    assert_ne!(
        TableChange::RowsUpdated { start: 0, len: 1 },
        TableChange::RowsRemoved { start: 0, len: 1 },
        "RowsUpdated != RowsRemoved with identical payloads"
    );

    assert_eq!(
        format!("{a:?}"),
        "RowsUpdated { start: 1, len: 2 }",
        "the derived Debug names the RowsUpdated variant + both fields"
    );
}

/// `ColumnsChanged` (unit) — self-equal, unequal to the OTHER unit variant
/// (`Reset`), and Debug renders the bare variant name. A derived-PartialEq
/// mutant that returns `true` for any two unit variants would make
/// `ColumnsChanged == Reset` — caught here.
#[test]
fn columns_changed_unit_variant_equality_and_debug() {
    assert_eq!(
        TableChange::ColumnsChanged,
        TableChange::ColumnsChanged,
        "a unit variant equals itself"
    );
    assert_ne!(
        TableChange::ColumnsChanged,
        TableChange::Reset,
        "the two unit variants ColumnsChanged and Reset must NOT collapse to equal"
    );
    assert_eq!(
        format!("{:?}", TableChange::ColumnsChanged),
        "ColumnsChanged",
        "a unit variant's Debug is its bare name"
    );
}

/// `Reset` (unit) — self-equal, unequal to `ColumnsChanged`, Debug == "Reset".
/// Note: this is `TableChange::Reset`, a SEPARATE enum from the `ListChange::
/// Reset` that subscription.rs tests exercise; the table variant is untouched
/// elsewhere.
#[test]
fn reset_unit_variant_equality_and_debug() {
    assert_eq!(TableChange::Reset, TableChange::Reset);
    assert_ne!(
        TableChange::Reset,
        TableChange::ColumnsChanged,
        "Reset and ColumnsChanged are distinct unit variants"
    );
    assert_eq!(format!("{:?}", TableChange::Reset), "Reset");
}

// ===========================================================================
// 2. SYNCHRONOUS DELIVERY OF NON-`CellUpdated` VARIANTS THROUGH `emit`
// ===========================================================================
//
// `TableSubstrate::emit` is only ever fired once in the existing suite, with a
// single `CellUpdated`, into a single listener. Here we drive the OTHER variants
// through the real `subscribe` -> `notify` path and capture them in a
// listener-owned buffer — pinning the synchronous-fire path for each variant on
// the `Notifier<TableChange>` monomorphization.

/// A fixture exposing the table channel; mutator stand-ins synchronously emit
/// each `TableChange` variant.
struct Sheet {
    notifier: Notifier<TableChange>,
}

impl Sheet {
    fn new() -> Self {
        Sheet {
            notifier: Notifier::<TableChange>::new(),
        }
    }
    fn emit(&self, change: TableChange) {
        self.notifier.notify(&change);
    }
}

impl TableModel for Sheet {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        0
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<Col>] {
        &[]
    }
    fn cell_untracked(&self, _row: usize, _col: Col) -> Option<String> {
        None
    }
}

impl openapp_model::ModelPublisher for Sheet {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// Each non-`CellUpdated` variant is delivered synchronously and lands in the
/// capture buffer EXACTLY as constructed — `RowsInserted`, `RowsRemoved`,
/// `RowsUpdated`, `ColumnsChanged`, `Reset` — in order. The buffer holds the
/// actual `TableChange` values (compared by derived `PartialEq`), so a notify
/// body that forwarded only `CellUpdated`, dropped a variant, or reordered is
/// caught.
#[test]
fn every_non_cellupdated_variant_is_delivered_synchronously_in_order() {
    let model = Sheet::new();

    let buf: Rc<RefCell<Vec<TableChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub = model.subscribe(move |c: &TableChange| {
        // `TableChange` is not `Clone` (it carries a `ColumnIdAny`), so capture
        // a faithful reconstruction by matching the variant we emit. For the
        // five non-CellUpdated variants this is exact.
        let captured = match c {
            TableChange::RowsInserted { start, len } => TableChange::RowsInserted {
                start: *start,
                len: *len,
            },
            TableChange::RowsRemoved { start, len } => TableChange::RowsRemoved {
                start: *start,
                len: *len,
            },
            TableChange::RowsUpdated { start, len } => TableChange::RowsUpdated {
                start: *start,
                len: *len,
            },
            TableChange::ColumnsChanged => TableChange::ColumnsChanged,
            TableChange::Reset => TableChange::Reset,
            // CellUpdated is exercised by table_columnidany_roundtrip; ignore here.
            _ => return,
        };
        buf_in.borrow_mut().push(captured);
    });

    assert!(buf.borrow().is_empty(), "no change before any emit");

    model.emit(TableChange::RowsInserted { start: 2, len: 3 });
    model.emit(TableChange::RowsRemoved { start: 0, len: 1 });
    model.emit(TableChange::RowsUpdated { start: 1, len: 2 });
    model.emit(TableChange::ColumnsChanged);
    model.emit(TableChange::Reset);

    let got = buf.borrow();
    assert_eq!(
        *got,
        vec![
            TableChange::RowsInserted { start: 2, len: 3 },
            TableChange::RowsRemoved { start: 0, len: 1 },
            TableChange::RowsUpdated { start: 1, len: 2 },
            TableChange::ColumnsChanged,
            TableChange::Reset,
        ],
        "all five variants delivered synchronously, in emit order, each value-exact"
    );
}

/// The two unit variants are delivered DISTINCTLY: a tag buffer proves
/// `ColumnsChanged` and `Reset` are not interchanged by the notify path (which a
/// unit-variant-collapse mutant would do).
#[test]
fn unit_variants_are_delivered_distinctly_through_emit() {
    let model = Sheet::new();

    let tags: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
    let tags_in = tags.clone();
    let _sub = model.subscribe(move |c: &TableChange| match c {
        TableChange::ColumnsChanged => tags_in.borrow_mut().push("ColumnsChanged"),
        TableChange::Reset => tags_in.borrow_mut().push("Reset"),
        _ => {}
    });

    model.emit(TableChange::Reset);
    model.emit(TableChange::ColumnsChanged);
    model.emit(TableChange::Reset);

    assert_eq!(
        *tags.borrow(),
        vec!["Reset", "ColumnsChanged", "Reset"],
        "the two unit variants are delivered as distinct tags, in order"
    );
}

// ===========================================================================
// 3. `TableSubstrate::listener_count` — real cardinality on the TABLE channel
// ===========================================================================
//
// Only `ListSubstrate::listener_count` is exercised elsewhere. `Notifier<
// TableChange>` is a SEPARATE monomorphization; its `listener_count` (and the
// `Subscription`-drop unregister on the table channel) is unpinned. A constant-
// return mutant survives without an actual subscribe/drop cardinality sweep.
#[test]
fn table_substrate_listener_count_tracks_subscribe_and_subscription_drop() {
    let s = Notifier::<TableChange>::new();
    assert_eq!(s.listener_count(), 0, "empty substrate has no listeners");

    let sub1 = s.subscribe(|_| {});
    assert_eq!(s.listener_count(), 1, "one subscribe -> count 1");

    let sub2 = s.subscribe(|_| {});
    assert_eq!(s.listener_count(), 2, "two subscribes -> count 2");

    drop(sub1);
    assert_eq!(
        s.listener_count(),
        1,
        "dropping a Subscription unregisters from the TABLE-channel Notifier"
    );

    drop(sub2);
    assert_eq!(
        s.listener_count(),
        0,
        "dropping the last Subscription returns the count to 0"
    );
}

// ===========================================================================
// 4. `emit` — registration ORDER, multi-listener fan-out, re-entrant guard
// ===========================================================================
//
// The DD5 re-entrant guard, registration-order delivery, and multi-listener
// fan-out are tested ONLY on the ListChange instantiation. `Notifier<
// TableChange>` is a separate monomorphization; its `notify` codegen is unpinned
// in the table subsystem.

/// Three listeners, registered in order, each push their tag into a shared
/// buffer on a single `emit`. The buffer must be `[1, 2, 3]` — a reverse-
/// iteration mutant in the table-channel `notify` is caught.
#[test]
fn emit_delivers_to_listeners_in_registration_order() {
    let s = Notifier::<TableChange>::new();
    let order: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));

    let o1 = order.clone();
    let _s1 = s.subscribe(move |_| o1.borrow_mut().push(1));
    let o2 = order.clone();
    let _s2 = s.subscribe(move |_| o2.borrow_mut().push(2));
    let o3 = order.clone();
    let _s3 = s.subscribe(move |_| o3.borrow_mut().push(3));

    s.notify(&TableChange::CellUpdated {
        row: 0,
        col: ColumnIdAny::new(Col::A),
    });

    assert_eq!(
        *order.borrow(),
        vec![1, 2, 3],
        "listeners fire in registration order on the table channel"
    );
}

/// Two listeners each increment their own spy counter; ONE `emit` bumps BOTH to
/// exactly 1 — a single-listener short-circuit mutant in the table-channel
/// `notify` is caught (band-aid-immune: real fire counts, not a bool).
#[test]
fn emit_fans_out_to_every_listener_exactly_once() {
    let s = Notifier::<TableChange>::new();
    let c1 = Rc::new(Cell::new(0usize));
    let c2 = Rc::new(Cell::new(0usize));

    let c1_in = c1.clone();
    let _s1 = s.subscribe(move |_| c1_in.set(c1_in.get() + 1));
    let c2_in = c2.clone();
    let _s2 = s.subscribe(move |_| c2_in.set(c2_in.get() + 1));

    s.notify(&TableChange::ColumnsChanged);

    assert_eq!(c1.get(), 1, "first listener fired exactly once");
    assert_eq!(c2.get(), 1, "second listener fired exactly once");
}

/// A listener that re-enters `emit` once has its re-entrant change QUEUED on the
/// `Notifier<TableChange>` and delivered after the outer pass (A5-04 / Y8): the
/// ordered change stream carries the outer `ColumnsChanged` then the queued
/// `Reset`. Pins queue-and-deliver on the TABLE channel monomorphization; a
/// later emit still delivers (flag reset). Profile-independent (debug ==
/// release).
#[test]
fn emit_reentrant_is_queued_and_delivered_on_table_channel() {
    let model = Sheet::new();
    let seen: Rc<RefCell<Vec<TableChange>>> = Rc::new(RefCell::new(Vec::new()));
    // Re-enter exactly ONCE (bounded).
    let did = Rc::new(Cell::new(false));

    let inner = model.notifier.clone();
    let seen_in = seen.clone();
    let did_in = did.clone();
    let _sub = model.subscribe(move |change: &TableChange| {
        seen_in.borrow_mut().push(change.clone());
        if !did_in.replace(true) {
            // Re-enter `notify` via a second `emit`; it sees `notifying == true`
            // and QUEUES this change, delivered after the outer pass.
            inner.notify(&TableChange::Reset);
        }
    });

    model.emit(TableChange::ColumnsChanged);
    assert_eq!(
        *seen.borrow(),
        vec![TableChange::ColumnsChanged, TableChange::Reset],
        "the re-entrant table change is delivered after the outer change, in FIFO order (not dropped)"
    );

    let before = seen.borrow().len();
    model.emit(TableChange::ColumnsChanged);
    assert_eq!(
        seen.borrow().len(),
        before + 1,
        "after the outer pass the flag is reset — a later emit still delivers"
    );
}
