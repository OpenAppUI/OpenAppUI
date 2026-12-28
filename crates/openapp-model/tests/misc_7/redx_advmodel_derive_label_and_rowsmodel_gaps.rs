//! RED witnesses — two gaps on the table/row surface found by the wave-4 sweep.
//!
//! **F-1 (behavioural, `tbl-3`) — a raw-identifier field renders its column
//! header as the literal `"r#type"`.** `openapp-model-derive/src/lib.rs:106`
//! builds the `ColumnSpec::label` with `ident.to_string()`, which keeps the `r#`
//! prefix, while `pascal_variant` strips it for the enum variant. So the two
//! normalizations of one identifier disagree, and the label — which is what a
//! `TableView` paints as the column header — carries Rust syntax into the UI.
//! `docs/MODEL_VIEW.md` §4 and the derive's own docs say the label IS the field
//! name; `r#type` is not the field's name, it is its escaped spelling.
//! Fix: `syn::ext::IdentExt::unraw` at the label site.
//!
//! **F-2 (source-presence, `tbl-5`) — `RowsModel` hands out `Subscription`s that
//! can never fire.** `rows_model.rs` owns a `Notifier<TableChange>` and exposes
//! `subscribe`, but the type has **zero mutators**, so `notify` is never called —
//! it appears only inside a doc comment. Every subscriber is therefore
//! permanently silent, and the module's claim that subscribers "receive
//! `TableChange` notifications synchronously inside any future mutation" is
//! vacuously true. Either the mutators exist or the subscribe surface should not
//! be offered.
//!
//! F-2 uses the house **AP#15 source-presence** idiom (memory:
//! `feedback_ap15_red_witness_idiom`): the absent thing is an API, and you
//! cannot call a symbol that does not exist from compiling code — so the witness
//! reads the crate source and asserts the notifying mutator is present. Per that
//! idiom's robustness note it strips line comments before scanning, so the
//! existing `notify`-in-a-comment cannot false-green it.

use openapp_model::{ModelRow, RowsModel, TableModel};

// ─────────── F-1 — raw-identifier field label (behavioural) ──────────────────

/// A struct with a raw-identifier field. `type` is a Rust keyword, so `r#type`
/// is the only way to name a column called "type" — an entirely ordinary thing
/// to want in a data table (MIME type, record type, account type).
#[derive(ModelRow)]
struct Record {
    r#type: u32,
    name: String,
}

/// **RED (F-1).** The column header must be the field's NAME, not its escaped
/// Rust spelling.
#[test]
fn f1_raw_identifier_field_label_must_not_carry_the_r_hash_prefix() {
    let model = RowsModel::from(vec![Record {
        r#type: 7,
        name: "alpha".into(),
    }]);

    let labels: Vec<&str> = model.columns().iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["type", "name"],
        "a raw-identifier field must render its column header as the field name \
         (`type`), not its escaped spelling (`r#type`) — the label is painted \
         verbatim as the TableView column header, so Rust syntax leaks into the \
         UI. The derive keeps `r#` at the label site (lib.rs:106 \
         `ident.to_string()`) while `pascal_variant` strips it for the enum \
         variant, so the two normalizations of one identifier disagree."
    );
}

/// **CONTROL (must stay GREEN).** Ordinary field names are unaffected, and the
/// derive's cell routing works for the raw-identifier field — the defect is
/// purely the label, so a fix must not disturb either.
#[test]
fn f1_control_ordinary_labels_and_cell_routing_are_correct() {
    let model = RowsModel::from(vec![Record {
        r#type: 7,
        name: "alpha".into(),
    }]);
    assert_eq!(model.row_count(), 1);
    assert_eq!(model.columns().len(), 2, "both fields become columns");
    assert_eq!(
        model.columns()[1].label.as_str(),
        "name",
        "a non-raw field's label is already correct"
    );
}

// ─────────── F-2 — RowsModel's dead notifier (AP#15 source-presence) ──────────

/// Read a file from the crate under test. References no crate symbols, so this
/// witness always compiles regardless of which APIs exist.
fn read_crate_source(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

/// Drop `//` line comments and collapse whitespace, so a mention of the symbol
/// inside a doc comment cannot satisfy the assertions below (the AP#15
/// comment-match robustness fix).
fn code_only(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// **RED (F-2).** `RowsModel` must actually drive its notifier — i.e. it must
/// have at least one mutator that emits a `TableChange` — or it should not
/// expose `subscribe` at all.
#[test]
fn f2_rowsmodel_must_have_a_notifying_mutator() {
    let src = read_crate_source("src/rows_model.rs");
    let code = code_only(&src);

    // Precondition: the file really is the RowsModel module and really does own a
    // notifier + a subscribe surface. If these fail, the test is stale, not the
    // production code.
    assert!(
        code.contains("pub struct RowsModel"),
        "precondition: src/rows_model.rs should define `pub struct RowsModel`"
    );
    assert!(
        code.contains("notifier: Notifier<TableChange>"),
        "precondition: RowsModel should own a `Notifier<TableChange>`"
    );
    assert!(
        code.contains("fn notifier(&self) -> crate::Notifier<crate::TableChange>"),
        "precondition: RowsModel should expose its one publisher (`ModelPublisher::notifier`), \
         from which the TableModel `subscribe` surface is provided"
    );

    // The actual gap: nothing ever notifies, so every Subscription is inert.
    assert!(
        code.contains("self.notifier.notify("),
        "RowsModel exposes `subscribe` and owns a `Notifier<TableChange>`, but no \
         code path ever calls `self.notifier.notify(..)` — outside comments the \
         symbol does not appear — so every Subscription it hands out is \
         permanently silent and its \"subscribers receive TableChange \
         notifications synchronously inside any future mutation\" claim is \
         vacuous. Add the notifying mutators (the `VecModel` shape: push / \
         insert / remove / update / clear, each emitting its precise \
         `TableChange`), or drop the subscribe surface and document the model as \
         construct-once immutable."
    );
}

/// **CONTROL (must stay GREEN).** The sibling `VecModel` — the list-side
/// equivalent — does drive its notifier, which is what makes F-2 a gap rather
/// than a framework-wide convention. Also proves `code_only` does not strip real
/// code.
#[test]
fn f2_control_vecmodel_does_drive_its_notifier() {
    let code = code_only(&read_crate_source("src/vec_model.rs"));
    assert!(
        code.contains("pub struct VecModel"),
        "precondition: src/vec_model.rs defines VecModel"
    );
    assert!(
        code.contains("self.notifier.notify("),
        "VecModel drives its notifier from its mutators — the shape RowsModel is \
         missing (and proof that `code_only` retains real code)"
    );
}
