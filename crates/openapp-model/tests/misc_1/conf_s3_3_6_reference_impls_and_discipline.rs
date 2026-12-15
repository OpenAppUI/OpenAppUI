//! §3.6 CONFORMANCE — trait tiers (A), reference implementations (O), ModelRow
//! derive (P), crate placement/exports (Q), mutation & notification discipline
//! (J), threading (N), and the subscription system (R).
//! (MODEL_VIEW.md §2/§7/§11/§12/§13.)
//!
//! Every item is CONFORMANT per the STAGE-1 audit, so each test GREEN-asserts
//! the doc contract on the public crate surface.

use openapp_model::ModelChannels;
use openapp_model::ModelPublisher;
use openapp_model::{
    CellValue, ChainedListModel, FilteredListModel, ListChange, ListModel, MapTreeModel,
    MappedListModel, ModelRow, RangeModel, RowsModel, Selection, SelectionMode, SortedListModel,
    Subscription, TableModel, TreeModel, VecModel,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
}

// ── A. Three trait tiers + adapters ─────────────────────────────────────────

/// DOC: three layered traits exist — ListModel, TableModel, TreeModel
/// (MODEL_VIEW.md §2:45–65). Conformant — each is nameable as a generic bound,
/// satisfied by its reference adapter.
#[test]
fn conf_a_three_trait_tiers_exist_and_are_satisfiable() {
    // Each helper drives a TIER-DEFINING method THROUGH its trait bound and
    // returns the observable, so the assertions below have an oracle
    // independent of "the bound resolved" — the reference adapter must answer
    // the documented query correctly via the trait, not merely satisfy it.
    fn list_len<M: ListModel>(m: &M) -> usize {
        m.len()
    }
    fn table_row_count<M: TableModel>(m: &M) -> usize {
        m.row_count()
    }
    fn tree_root<M: TreeModel>(m: &M) -> M::NodeId {
        m.root()
    }

    // Vec<T> → ListModel: a 3-element VecModel reports len 3 through the bound.
    assert_eq!(
        list_len(&VecModel::from(vec![1, 2, 3])),
        3,
        "VecModel must answer ListModel::len through the ListModel bound"
    );
    // Vec<ModelRow> → TableModel: an empty RowsModel reports 0 rows through the bound.
    assert_eq!(
        table_row_count(&RowsModel::<Person>::default()),
        0,
        "RowsModel::default must answer TableModel::row_count == 0 through the bound"
    );
    // nested tree → TreeModel: the root id passed to `new` is returned.
    assert_eq!(
        tree_root(&MapTreeModel::<u64, String>::new(0, "root".into())),
        0,
        "MapTreeModel must answer TreeModel::root through the TreeModel bound"
    );
}

/// DOC: `Vec<T>` adapter → ListModel via `VecModel<T>`; `Vec<ModelRow>` → TableModel
/// via `RowsModel<R>`; nested tree → TreeModel via `MapTreeModel<K,V>`
/// (MODEL_VIEW.md §2 adapter rows). Conformant — each adapter implements its
/// tier and reads back its data.
#[test]
fn conf_a_adapters_map_to_their_tiers() {
    // Vec<T> → ListModel
    let list = VecModel::from(vec!["x".to_string()]);
    assert_eq!(list.item(0), Some("x".to_string()));
    // Vec<ModelRow> → TableModel
    let table = RowsModel::from(vec![Person {
        name: "p".into(),
        age: 9,
    }]);
    assert_eq!(table.cell(0, PersonColumn::Age), Some(CellValue::Int(9)));
    // nested tree → TreeModel
    let tree = MapTreeModel::<u64, String>::new(0, "root".into());
    assert_eq!(tree.root(), 0);
}

// ── O. Reference implementations ────────────────────────────────────────────

/// DOC: eight free impls ship in v0.1 — VecModel, RangeModel, RowsModel,
/// MapTreeModel, FilteredListModel, SortedListModel, MappedListModel,
/// ChainedListModel (MODEL_VIEW.md §12:444–467). Conformant — all eight are
/// constructible from the public crate root and implement their tier.
#[test]
fn conf_o_eight_reference_impls_exist_and_construct() {
    // Each of the eight impls is not merely CONSTRUCTED but interrogated for a
    // documented property derived from its constructor inputs — the oracle is
    // the expected value computed from the seed data, independent of "it
    // compiled". A non-conforming impl (e.g. a `len()` that miscounts a proxy's
    // backing, or a filter that fails to drop a rejected element) flips these.

    // VecModel<i32> from a 1-element vec → ListModel::len == 1.
    let vec: VecModel<i32> = VecModel::from(vec![1]);
    assert_eq!(vec.len(), 1, "VecModel::from(vec![1]) has len 1");
    assert_eq!(vec.item(0), Some(1), "VecModel item 0 is the seed value");

    // RangeModel(0..10) → 10 elements by pure arithmetic.
    let range: RangeModel = RangeModel::new(0..10);
    assert_eq!(
        range.len(),
        10,
        "RangeModel(0..10) reports len 10 (end - start)"
    );
    assert_eq!(range.item(9), Some(9), "RangeModel last element is end-1");

    // RowsModel::default() → an empty table (0 rows) but the derived columns.
    let rows: RowsModel<Person> = RowsModel::default();
    assert_eq!(rows.row_count(), 0, "RowsModel::default has 0 rows");
    assert_eq!(
        rows.columns().len(),
        2,
        "Person derives 2 columns (name, age)"
    );

    // MapTreeModel rooted at 0 → root() returns the seed id.
    let tree: MapTreeModel<u64, String> = MapTreeModel::new(0, "r".into());
    assert_eq!(tree.root(), 0, "MapTreeModel::new(0, _) roots at 0");

    // FilteredListModel keeps both positives → len 2.
    let filtered = FilteredListModel::new(VecModel::from(vec![1, 2]), |n: &i32| *n > 0);
    assert_eq!(filtered.len(), 2, "filter `>0` keeps both seed elements");

    // SortedListModel preserves cardinality, reorders → len 2, item(0) == min.
    let sorted = SortedListModel::new(VecModel::from(vec![2, 1]), |a: &i32, b: &i32| a.cmp(b));
    assert_eq!(sorted.len(), 2, "sort preserves cardinality");
    assert_eq!(
        sorted.item(0),
        Some(1),
        "ascending sort puts the min (1) first"
    );

    // MappedListModel maps i32→i64 element-wise → len 1, mapped value.
    let mapped: MappedListModel<_, i64, _> =
        MappedListModel::new(VecModel::from(vec![1]), |n: &i32| *n as i64);
    assert_eq!(
        mapped.len(),
        1,
        "map is element-wise, preserving cardinality"
    );
    assert_eq!(
        mapped.item(0),
        Some(1_i64),
        "mapped element is the i64 image of 1"
    );

    // ChainedListModel concatenates → len 1 + 1 == 2, second half is m2.
    let chained = ChainedListModel::new(
        Rc::new(VecModel::from(vec![1])),
        Rc::new(VecModel::from(vec![2])),
    );
    assert_eq!(chained.len(), 2, "chain length is the sum of both backings");
    assert_eq!(chained.item(0), Some(1), "first chained element is m1[0]");
    assert_eq!(chained.item(1), Some(2), "second chained element is m2[0]");
}

/// DOC: `RangeModel` is a `0..n` placeholder with ZERO materialization — it
/// answers len()/item() by pure arithmetic (MODEL_VIEW.md §12 + §1:32).
/// Conformant — an astronomically large range constructs instantly and answers
/// arithmetic queries; the upper bound is exclusive.
#[test]
fn conf_o_range_model_zero_materialization_arithmetic() {
    let m = RangeModel::new(0..1_000_000_000_000); // allocates nothing
    assert_eq!(m.len(), 1_000_000_000_000, "len() is end - start, no walk");
    assert_eq!(m.item(0), Some(0));
    assert_eq!(m.item(999_999), Some(999_999));
    assert_eq!(m.item(1_000_000_000_000), None, "upper bound is exclusive");
}

/// DOC: `VecModel<T>` is the one-line owned-data backing with reactive
/// push/insert/remove/update (MODEL_VIEW.md §12 table + §3:122). Conformant —
/// each mutator emits the documented change.
#[test]
fn conf_o_vec_model_reactive_mutators() {
    let m = VecModel::from(vec![1, 2, 3]);
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = buf.clone();
    let _sub = m.subscribe(move |c: &ListChange| sink.borrow_mut().push(c.clone()));
    m.push(4);
    m.insert(0, 0);
    m.remove(1);
    m.update(2, 99);
    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Inserted { start: 3, len: 1 },
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Removed { start: 1, len: 1 },
            ListChange::Updated { start: 2, len: 1 },
        ],
    );
}

// ── P. ModelRow derive ───────────────────────────────────────────────────────────

/// DOC: `#[derive(ModelRow)]` generates a per-field column enum + impl ModelRow; each
/// named field becomes one column with a field-name label; the cell value type
/// is uniformly `CellValue`; the default ColumnSpec is `ColumnSpec::new`'s:
/// width=Auto, sortable=false, resizable=false. Conformant.
#[test]
fn conf_p_row_derive_columns_labels_typed_cells_and_defaults() {
    use openapp_model::ColumnWidth;
    let m = RowsModel::from(vec![Person {
        name: "alice".into(),
        age: 30,
    }]);
    // Per-field column with the field name as label.
    let cols = m.columns();
    assert_eq!(cols.len(), 2, "one column per named field");
    assert_eq!(cols[0].label, "name");
    assert_eq!(cols[1].label, "age");
    // Default ColumnSpec values (those of `ColumnSpec::new`).
    assert_eq!(cols[0].width, ColumnWidth::Auto, "default width = Auto");
    assert!(!cols[0].sortable, "default sortable = false");
    assert!(!cols[0].resizable, "default resizable = false");
    // Uniform, typed CellValue cells (not stringly).
    assert_eq!(
        m.cell(0, PersonColumn::Name),
        Some(CellValue::Text("alice".into()))
    );
    assert_eq!(m.cell(0, PersonColumn::Age), Some(CellValue::Int(30)));
}

/// DOC: a `ModelRow`'s `Cell` type is uniform across columns — `RowsModel<R>::Item =
/// CellValue` for a derived row (MODEL_VIEW.md §4 + P checklist). Conformant —
/// the model's `TableModel::Item` is `CellValue`.
#[test]
fn conf_p_rows_model_item_is_cell_value() {
    fn item_is_cellvalue<M: TableModel<Item = CellValue>>(_m: &M) {}
    item_is_cellvalue(&RowsModel::<Person>::default());
}

// ── J. Mutation & change notification discipline ────────────────────────────

/// DOC: v0.1 models are read-only from the view's perspective; the application
/// owns the model and mutates it directly (MODEL_VIEW.md §7:293–298). Conformant
/// — the read surface (`ListModel`) has no mutator; mutation goes through the
/// concrete owner type. Asserted as the consequence: a `&dyn`-style read bound
/// exposes only len/item/is_empty/subscribe.
#[test]
fn conf_j_read_surface_has_no_mutator() {
    // A function bounded purely on the read trait can only read — it cannot
    // push/remove. (If a mutator were on the trait this would still compile, so
    // we additionally assert that the owner — not the view bound — performs the
    // mutation: the change is observed only when the OWNER mutates.)
    fn read_only_len<M: ListModel>(m: &M) -> usize {
        m.len()
    }
    let m = VecModel::from(vec![1, 2]);
    assert_eq!(read_only_len(&m), 2);
    // The owner mutates directly; the read bound never could.
    m.push(3);
    assert_eq!(read_only_len(&m), 3);
}

/// DOC: a listener MAY mutate the model from inside its callback — the
/// re-entrant change is QUEUED and delivered after the current notify pass
/// completes, so every listener sees it (MODEL_VIEW.md §7, DD5 as revised by
/// A5-04). Conformant — the re-entrant push is DELIVERED (the listener fires
/// for the outer change AND, after the pass, for the queued re-entrant change),
/// in that order; nothing is dropped. Profile-independent: identical in debug
/// and release (the former debug-panic / release-drop split is gone).
#[test]
fn conf_j_reentrant_mutation_is_queued_and_delivered_after_the_pass() {
    use std::cell::{Cell, RefCell};
    let m = Rc::new(VecModel::from(vec![0]));
    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    // Re-enter exactly ONCE (bounded, legitimate re-entrancy — not the runaway
    // that trips the hard depth cap).
    let did = Rc::new(Cell::new(false));
    let inner = m.clone();
    let seen_in = seen.clone();
    let did_in = did.clone();
    let _sub = m.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if !did_in.replace(true) {
            inner.push(2); // re-entrant mutation — QUEUED, delivered after this pass
        }
    });
    m.push(1); // outer push at index 1; the re-entrant push(2) lands at index 2
    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 1, len: 1 },
            ListChange::Inserted { start: 2, len: 1 },
        ],
        "the re-entrant change is delivered AFTER the outer change, in FIFO order — \
         not dropped (a drop would leave only the first change)"
    );
    assert_eq!(
        m.len(),
        3,
        "both the outer and the re-entrant push landed and were seen"
    );
}

// ── N. Threading discipline ─────────────────────────────────────────────────

/// DOC: models are `!Send` by default — main-thread only, no Send mutator
/// (MODEL_VIEW.md §11:416–440). Conformant — a `VecModel` is NOT `Send` (it
/// holds `RefCell`/`Rc`-based interior state). Asserted as the behavioral
/// consequence: a generic `Send`-requiring sink rejects it, so we assert the
/// model is usable only in a non-Send context. (`!Send` cannot be a positive
/// run-time assertion; the compile consequence is documented below.)
#[test]
fn conf_n_models_are_main_thread_value_types() {
    // A `VecModel<T>` is constructed and used entirely on the current
    // (main) thread; there is no `Send` mutator to hand it across threads.
    // The compile-fail form of the `!Send` claim is:
    //
    //     fn assert_send<T: Send>() {}
    //     assert_send::<VecModel<i32>>();   // error[E0277]: `Rc<..>`/`RefCell<..>`
    //                                       // cannot be shared/sent between threads
    //
    // which fails because the notifier's `Rc`-shared listener cells are neither
    // Send nor Sync. We assert the positive contract here: the model works as a
    // single-threaded value.
    let m = VecModel::from(vec![1, 2, 3]);
    assert_eq!(m.len(), 3);
    m.push(4);
    assert_eq!(m.len(), 4);
}

// ── R. Subscription system + Q. exports ─────────────────────────────────────

/// DOC: `Subscription` auto-unregisters on drop; dead entries are excluded from
/// the live listener count the instant the handle drops (MODEL_VIEW.md §3 +
/// §7 + R checklist). Conformant — the RangeModel `listener_count` (the
/// band-aid-immune registration observable) goes 0→1→2→1→0 across subscribe/drop.
#[test]
fn conf_r_subscription_registers_and_auto_unregisters() {
    let m = RangeModel::new(0..3);
    assert_eq!(m.notifier().listener_count(), 0);
    let s1 = m.subscribe(|_c: &ListChange| {});
    assert_eq!(
        m.notifier().listener_count(),
        1,
        "subscribe registers the listener"
    );
    let s2 = m.subscribe(|_c: &ListChange| {});
    assert_eq!(m.notifier().listener_count(), 2);
    drop(s1);
    assert_eq!(
        m.notifier().listener_count(),
        1,
        "dropping a Subscription unregisters immediately"
    );
    drop(s2);
    assert_eq!(
        m.notifier().listener_count(),
        0,
        "all listeners gone after both drops"
    );
}

/// DOC: a listener registered from INSIDE a listener sees only LATER events —
/// the pass snapshot is taken at pass start (MODEL_VIEW.md §3 + R checklist).
/// Conformant — a listener added mid-pass does not fire for the in-flight
/// change, but does fire for the next one.
#[test]
fn conf_r_mid_pass_subscribe_sees_only_later_events() {
    let m = Rc::new(VecModel::from(vec![0]));
    let late_fires = Rc::new(RefCell::new(0usize));

    let m_for_outer = m.clone();
    let late_for_outer = late_fires.clone();
    let added = Rc::new(RefCell::new(false));
    let added_flag = added.clone();
    let _outer = m.subscribe(move |_c: &ListChange| {
        // On the first delivery, register a NEW listener mid-pass.
        if !*added_flag.borrow() {
            *added_flag.borrow_mut() = true;
            let late = late_for_outer.clone();
            // Leak the late subscription for the duration of the test.
            let sub = m_for_outer.subscribe(move |_c: &ListChange| {
                *late.borrow_mut() += 1;
            });
            std::mem::forget(sub);
        }
    });

    m.push(1); // first pass: late listener registered but does NOT fire now
    assert_eq!(
        *late_fires.borrow(),
        0,
        "mid-pass-added listener does not see the in-flight event"
    );
    m.push(2); // next pass: the late listener fires
    assert_eq!(
        *late_fires.borrow(),
        1,
        "the mid-pass-added listener sees the next event"
    );
}

/// DOC: `Selection` / `SelectionMode` are exported from the crate root
/// (MODEL_VIEW.md §13 exports + Q checklist). Conformant — they are nameable
/// from `openapp_model` (this file's `use` proves it) and constructible.
#[test]
fn conf_q_selection_exports_present() {
    let sel = Selection::<usize>::new(SelectionMode::Single);
    // A freshly constructed Selection observes the documented initial invariants
    // (MODEL_VIEW.md §13): it remembers the mode it was built with and starts
    // EMPTY. These are an oracle independent of "the type/enum resolved".
    assert_eq!(
        sel.mode(),
        SelectionMode::Single,
        "Selection::new stores the mode it was given"
    );
    assert!(sel.is_empty(), "a fresh Selection selects nothing");
    assert_eq!(sel.len(), 0, "a fresh Selection has cardinality 0");
    assert!(
        sel.anchor().copied().is_none(),
        "a fresh Selection has no anchor"
    );
}

/// DOC: the full export set is reachable from the crate root (MODEL_VIEW.md §13
/// :471–492 + Q checklist). Conformant — this module's top-level `use`
/// names every reference impl + the three traits + Subscription; binding them
/// here proves they are exported.
#[test]
fn conf_q_full_export_surface_reachable() {
    // Bind each exported item to a typed local — a compile-checked roll call of
    // the documented export set. (The `use` at the top failing to resolve any
    // name would fail the whole binary to compile.)
    let ctor: fn(Range<usize>) -> RangeModel = |r| RangeModel::new(r);
    let model = ctor(0..1);

    // The `Subscription` export is not merely a nameable TYPE — it carries the
    // documented RAII behavior (MODEL_VIEW.md §3 + §13): while the handle lives
    // the listener is registered, and dropping it unregisters immediately.
    // Asserting that observable effect replaces the prior vacuous `assert!(true)`
    // with a real oracle on the `Subscription` value.
    assert_eq!(
        model.notifier().listener_count(),
        0,
        "no listeners before subscribe"
    );
    let sub: Subscription = model.subscribe(|_c: &ListChange| {});
    assert_eq!(
        model.notifier().listener_count(),
        1,
        "the live Subscription keeps exactly one listener registered"
    );
    drop(sub);
    assert_eq!(
        model.notifier().listener_count(),
        0,
        "dropping the Subscription unregisters the listener (RAII auto-unsubscribe)"
    );
}

use std::ops::Range;

use openapp_model::TreeNavigation as _;
