//! The model layer's contracts keep one shape and their documented promises.
//!
//! - **Shift-click without a shown anchor is a plain click.** `Selection::
//!   shift_click` documents that with no anchor, or an anchor the view no
//!   longer shows, it degrades to selecting the clicked key alone and
//!   anchoring there (the desktop convention). The rows a modifier-click left
//!   selected do not survive.
//! - **Derived rows default like hand-written columns.** `#[derive(ModelRow)]`
//!   emits each column as `ColumnSpec::new` does (neither sortable nor
//!   resizable) unless a `#[column(..)]` attribute says otherwise, so a
//!   derived table reaches the header sort through `#[column(sortable)]`.
//! - **One subscribe shape.** `ModelChannels::subscribe` takes a closure, as
//!   `Notifier::subscribe` does; no caller boxes its listener.
//! - **No trap order.** Every `KeyOrder` the crate implements is usable with
//!   `Selection::shift_click`, whose order is stored (`'static`, sized): an
//!   unsized slice order is not offered.
//! - **Shared table and tree models.** `Rc<M>` is a `TableModel` /
//!   `TreeNavigation` / `TreeModel` as it already is a `ListModel`, so an app
//!   keeps a clone of the model it handed to a view and mutates it there.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

use openapp_model::{ColumnSpec, ColumnWidth, ModelRow, Selection, SelectionMode};

fn crate_file(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Source text with comments blanked through the one source lexer
/// (`openapp_test_source::walk`), so a sentence in a comment never satisfies (or trips) a
/// code assertion.
fn code_of(path: &str) -> String {
    openapp_test_source::walk::lex(&crate_file(path))
        .unwrap_or_else(|e| panic!("lex {path}: {e}"))
        .without_comments()
        .to_owned()
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn shift_click_with_an_anchor_the_view_no_longer_shows_is_a_plain_click() {
    let mut selection = Selection::<&'static str>::new(SelectionMode::MultipleWithModifier);
    selection.modifier_click("a");
    selection.modifier_click("b");
    assert_eq!(selection.anchor().copied(), Some("b"));

    // The anchor `b` has left the view (filtered out, removed).
    selection.shift_click("c", vec!["a", "c", "d"]);

    let selected: Vec<&str> = selection.iter().collect();
    assert_eq!(
        selected,
        vec!["c"],
        "a shift-click whose anchor the view no longer shows selects the clicked key \
         ALONE (its documented degrade, a plain click); the modifier-clicked rows must \
         not survive"
    );
    assert_eq!(
        selection.anchor().copied(),
        Some("c"),
        "the anchor moves to the clicked key"
    );
}

#[derive(ModelRow, Clone)]
struct Ticket {
    title: String,
}

#[test]
fn a_derived_column_defaults_like_column_spec_new() {
    let derived = <Ticket as ModelRow>::columns();
    let by_hand = ColumnSpec::new(TicketColumn::Title, "title", ColumnWidth::Auto);
    assert_eq!(derived.len(), 1);
    assert_eq!(derived[0].label, by_hand.label);
    assert_eq!(derived[0].width, by_hand.width);
    assert_eq!(
        (derived[0].sortable, derived[0].resizable),
        (by_hand.sortable, by_hand.resizable),
        "`#[derive(ModelRow)]` must default a column exactly as `ColumnSpec::new` \
         (sortable false, resizable false): one default story"
    );
}

#[test]
fn the_derive_declares_the_column_attribute() {
    let code = squeeze(&code_of("../openapp-model-derive/src/lib.rs"));
    assert!(
        code.contains("#[proc_macro_derive(ModelRow, attributes(column))]"),
        "`#[derive(ModelRow)]` must accept a `#[column(..)]` field attribute \
         (sortable / resizable / label / width)"
    );
    assert!(
        !code.contains(".with_resizable(true) } });"),
        "the derive must not hard-code `resizable = true` for every column (the \
         default is `ColumnSpec::new`'s; `a_derived_column_defaults_like_column_spec_new` \
         pins it at runtime)"
    );
}

#[test]
fn model_channels_subscribe_takes_a_closure() {
    let code = squeeze(&code_of("src/publisher.rs"));
    assert!(
        code.contains(
            "fn subscribe(&self, listener: impl FnMut(&Self::Change) + 'static) -> Subscription"
        ),
        "`ModelChannels::subscribe` must take `impl FnMut(&Self::Change) + 'static`, \
         the shape of `Notifier::subscribe`"
    );
    assert!(
        !code.contains("listener: Listener<Self::Change>"),
        "the boxed-listener shape of `ModelChannels::subscribe` must be gone"
    );
}

#[test]
fn no_key_order_is_offered_that_shift_click_cannot_take() {
    let code = squeeze(&code_of("src/selection.rs"));
    assert!(
        !code.contains("KeyOrder<K> for [K]"),
        "`KeyOrder` for an unsized `[K]` cannot be passed to `Selection::shift_click` \
         (its order is stored: sized and 'static); the impl is a trap and must go"
    );
}

#[test]
fn table_and_tree_models_are_shared_through_rc() {
    let table = squeeze(&code_of("src/table.rs"));
    assert!(
        table.contains("impl<M: TableModel> TableModel for std::rc::Rc<M>"),
        "`Rc<M>` must be a `TableModel`, the twin of `ListModel for Rc<M>`"
    );
    let tree = squeeze(&code_of("src/tree.rs"));
    assert!(
        tree.contains("impl<M: TreeModel> TreeModel for std::rc::Rc<M>"),
        "`Rc<M>` must be a `TreeModel`"
    );
    let navigation = squeeze(&code_of("src/tree_navigation.rs"));
    assert!(
        navigation.contains("impl<M: TreeNavigation> TreeNavigation for std::rc::Rc<M>"),
        "`Rc<M>` must be a `TreeNavigation` (the tree contract's supertrait)"
    );
}

// ── Behaviour arms (they compile only once the fixes are in) ────────────────

#[derive(ModelRow, Clone)]
struct Order {
    #[column(sortable, resizable, label = "Customer", width = Flex(2))]
    customer: String,
    #[column(sortable = true, resizable = false, width = Fixed(64.0))]
    total: i64,
    #[column(width = Auto)]
    note: String,
}

#[test]
fn the_column_attribute_sets_each_emitted_column_spec() {
    let columns = <Order as ModelRow>::columns();
    let shape: Vec<(&str, ColumnWidth, bool, bool)> = columns
        .iter()
        .map(|c| (c.label.as_str(), c.width, c.sortable, c.resizable))
        .collect();
    assert_eq!(
        shape,
        vec![
            ("Customer", ColumnWidth::Flex(2), true, true),
            ("total", ColumnWidth::Fixed(64.0), true, false),
            ("note", ColumnWidth::Auto, false, false),
        ],
        "each `#[column(..)]` key lands in the emitted `ColumnSpec`; an unset key keeps \
         the `ColumnSpec::new` default"
    );
    assert_eq!(columns[0].id, OrderColumn::Customer);
}

#[test]
fn a_model_subscribes_with_a_plain_closure() {
    use openapp_model::{ListChange, ModelChannels, VecModel};
    use std::{cell::Cell, rc::Rc};

    let model = VecModel::from(vec![1]);
    let seen = Rc::new(Cell::new(0));
    let sink = seen.clone();
    // No box, no parameter annotation: the closure's argument is inferred.
    let _subscription = model.subscribe(move |change| {
        if let ListChange::Inserted { len, .. } = change {
            sink.set(sink.get() + len);
        }
    });
    model.push(2);
    assert_eq!(seen.get(), 1);
}

#[test]
fn an_rc_table_model_handed_to_a_view_stays_mutable_through_the_kept_clone() {
    use openapp_model::{RowsModel, TableChange, TableModel};
    use std::{cell::Cell, rc::Rc};

    /// What a view does with the model it is given: own it, observe it.
    struct View<M: TableModel> {
        model: M,
        _subscription: openapp_model::Subscription,
    }
    fn view<M: TableModel>(model: M, inserted: Rc<Cell<usize>>) -> View<M> {
        let subscription = model.subscribe(move |change: &TableChange| {
            if let TableChange::RowsInserted { len, .. } = change {
                inserted.set(inserted.get() + len);
            }
        });
        View {
            model,
            _subscription: subscription,
        }
    }

    let rows = Rc::new(RowsModel::<Ticket>::default());
    let inserted = Rc::new(Cell::new(0));
    let table = view(rows.clone(), inserted.clone());

    rows.push(Ticket {
        title: "printer on fire".into(),
    });

    assert_eq!(
        inserted.get(),
        1,
        "the view's listener saw the push through the kept clone"
    );
    assert_eq!(
        table.model.row_count(),
        1,
        "the view's model reads the pushed row"
    );
    assert_eq!(
        table.model.columns().len(),
        1,
        "the column list reads through the Rc"
    );
}

#[test]
fn an_rc_tree_model_is_a_tree_model() {
    use openapp_model::{MapTreeModel, TreeModel, TreeNavigation};
    use std::rc::Rc;

    fn root_item<M: TreeModel>(model: &M) -> Option<M::Item> {
        model.item(model.root())
    }
    let mut tree = MapTreeModel::new(0u32, "root");
    tree.insert_child(0, 1, "child").expect("insert");
    let shared = Rc::new(tree);
    assert_eq!(root_item(&shared), Some("root"));
    assert_eq!(shared.children(shared.root()), vec![1]);
    assert_eq!(TreeModel::parent(&shared, 1), Some(0));
}
