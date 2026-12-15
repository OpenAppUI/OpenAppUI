//! mtb/derive — band-aid-immune behavioral witnesses for the `pascal_variant`
//! field→variant mapping and the `columns()` / `cell()` emission that the
//! `#[derive(ModelRow)]` macro produces (`crates/openapp-model-derive/src/lib.rs`).
//!
//! Stage-B gap closure (subsystem: derive). Each test KILLS the named mutant by
//! asserting an **actual stored, derive-produced observable** — the column
//! `label` string, the resolved `{Struct}Column::{Variant}` id (which only
//! *compiles* if the macro emitted that exact variant ident), and the typed
//! `CellValue` read back through that id — never a "did it derive" bool.
//!
//! The load-bearing trick: a generated variant ident is named in *source* here
//! (`ThreeColumn::Z`, `RawColumn::Type`, `SColumn::Field`, …). If the macro
//! emitted a different ident (a dropped split-loop, an ASCII-only uppercase, a
//! missing `Field` fallback, a sorted/reversed variant list), the test file
//! FAILS TO COMPILE — the strongest band-aid-immune signal there is — and where
//! the ident still resolves, the `cell()`/`label` value pins the rest.
//!
//! These fixtures only ever use field types with a real `From<…> for CellValue`
//! (`u32`/`String`), so every struct derives cleanly; the witness is the
//! *shape* of the emission, not a conversion error (that lives in `ui_derive`).
//!
//! NOTE (deferred, NOT touched here): the documented dead/defensive surfaces
//! (SubscriptionId derives; sorted.rs defensive arms) are Stage-C and out of
//! scope for this file.

use openapp_model::{CellValue, ModelRow, RowsModel, TableModel};

// ===========================================================================
// GAP lib.rs:178 — multi-segment snake_case: split('_') + per-segment uppercase
// ===========================================================================
//
// Every prior test used single-segment lowercase fields (`name`, `age`), so the
// split/join loop in `pascal_variant` was never exercised. A multi-segment
// field `last_seen` must become the variant `LastSeen` (split on `_`, uppercase
// each segment's first char, drop the `_`). A three-segment `first_name_x`
// becomes `FirstNameX`.
//
// KILLS:
//   * dropping the `split('_')` loop  → would yield `Last_seen` (invalid ident,
//     fails to compile; here `LastSeen` resolving is the proof the loop ran).
//   * `identity` instead of `first.to_uppercase()` → would yield `lastSeen`
//     (the named `LastSeen` would not resolve → compile error).

/// A struct whose fields are multi-segment snake_case. The label is the verbatim
/// field name (DD-C); the variant is the PascalCased join.
#[derive(ModelRow)]
struct Multi {
    last_seen: u32,
    first_name_x: u32,
}

#[test]
fn multi_segment_snake_case_maps_to_pascal_variant_and_keeps_label() {
    let m = RowsModel::from(vec![Multi {
        last_seen: 7,
        first_name_x: 9,
    }]);

    // Labels are the raw field names (split is a VARIANT-only transform; the
    // label keeps the underscores). This pins the `to_string()` label path.
    let cols = m.columns();
    assert_eq!(cols.len(), 2);
    assert_eq!(cols[0].label, "last_seen");
    assert_eq!(cols[1].label, "first_name_x");

    // Naming `Multi::Column::LastSeen` / `FirstNameX` ONLY compiles because the
    // split-loop produced exactly those idents — a dropped loop (`Last_seen`) or
    // an identity-first-char (`lastSeen`) would not resolve here.
    assert_eq!(cols[0].id, MultiColumn::LastSeen);
    assert_eq!(cols[1].id, MultiColumn::FirstNameX);

    // The cell read back through the PascalCased id returns the ACTUAL stored
    // value — proving the variant maps to the right field (not a misaligned zip).
    assert_eq!(m.cell(0, MultiColumn::LastSeen), Some(CellValue::Int(7)));
    assert_eq!(m.cell(0, MultiColumn::FirstNameX), Some(CellValue::Int(9)));
}

// ===========================================================================
// GAP lib.rs:187 — the `out.is_empty() -> Field` fallback
// ===========================================================================
//
// An all-underscore field (`__`) splits into all-empty segments, so nothing is
// pushed and the variant would be empty (invalid Rust). The macro guards this
// with a `Field` placeholder. The branch is LIVE/reachable but no test ever
// named a `*Column::Field`.
//
// KILLS:
//   * deleting `push_str("Field")` → empty variant → compile error (the macro
//     could never emit; naming `SColumn::Field` is the proof it did).
//   * mutating the `Field` literal (e.g. to `"Col"`) → `SColumn::Field` would
//     not resolve.
//   * flipping the `is_empty()` guard → the placeholder would be appended to a
//     non-empty variant (e.g. `NameField`), so the *non-degenerate* assertions
//     in the other tests (`MultiColumn::LastSeen` etc.) would break.

/// A struct with a single all-underscore field — the degenerate empty-variant
/// case that exercises the `Field` fallback.
#[derive(ModelRow)]
struct AllUnderscore {
    __: u32,
}

#[test]
fn all_underscore_field_falls_back_to_field_variant() {
    let m = RowsModel::from(vec![AllUnderscore { __: 42 }]);

    let cols = m.columns();
    assert_eq!(cols.len(), 1);

    // The label is the verbatim (degenerate) field name; the VARIANT is the
    // `Field` placeholder — naming `AllUnderscoreColumn::Field` only compiles
    // because the `is_empty() -> push_str("Field")` fallback fired.
    assert_eq!(cols[0].label, "__");
    assert_eq!(cols[0].id, AllUnderscoreColumn::Field);

    // The cell read back through the fallback id returns the stored value, so
    // the fallback variant is wired to the real field (not a dead placeholder).
    assert_eq!(
        m.cell(0, AllUnderscoreColumn::Field),
        Some(CellValue::Int(42))
    );
    assert_eq!(m.row_count(), 1);
}

// ===========================================================================
// raw-ident `r#type`: variant AND label both strip `r#` (one normalization)
// ===========================================================================
//
// A raw identifier field `r#type` is normalized ONCE (`normalize` → a single
// `unraw()` at the root): the variant is the plain `Type` and the label is the
// field NAME `type`, never its escaped spelling `r#type`. Previously the two
// sites drifted (label built from `ident.to_string()` kept `r#`); that defect is
// fixed, so this pin now asserts the corrected, symmetric behavior.
//
// KILLS:
//   * dropping the `unraw()` at the label site → label regresses to `"r#type"`,
//     failing the `label == "type"` assertion.
//   * dropping the `unraw()` at the variant site → variant would be `R#type`
//     (invalid ident → compile error; `RawColumn::Type` resolving proves it ran).

/// A struct whose field is a raw identifier (a Rust keyword used as a field
/// name). `String` field so the cell is `Text`.
#[derive(ModelRow)]
struct Raw {
    r#type: String,
}

#[test]
fn raw_ident_strips_prefix_in_both_variant_and_label() {
    let m = RowsModel::from(vec![Raw { r#type: "k".into() }]);

    let cols = m.columns();
    assert_eq!(cols.len(), 1);

    // SYMMETRY: both the label and the variant flow from one `unraw()`, so the
    // label is the field NAME `type` and the variant is the plain `Type`.
    assert_eq!(
        cols[0].label, "type",
        "label is the field name, not its escaped `r#` spelling"
    );
    assert_eq!(
        cols[0].id,
        RawColumn::Type,
        "variant strips r# to a plain ident"
    );

    // The cell read back through the stripped id returns the stored text value.
    assert_eq!(
        m.cell(0, RawColumn::Type),
        Some(CellValue::Text("k".into()))
    );
}

// ===========================================================================
// GAP lib.rs:181 — `first.to_uppercase()` on a non-ASCII first char (Unicode)
// ===========================================================================
//
// A field whose first char is non-ASCII (here a German "u-umlaut" leading
// `ueber_count` written as the real Unicode char) must uppercase to the
// uppercase umlaut. A `to_ascii_uppercase` mutant would leave the lowercase
// umlaut unchanged, surviving every ASCII-only test.
//
// KILLS:
//   * `to_uppercase()` → `to_ascii_uppercase()`: the lowercase umlaut-u stays
//     lowercase, so the macro would emit a variant starting with the LOWERCASE
//     umlaut; naming the UPPERCASE-umlaut variant `UeberCount`-with-umlaut below
//     would then fail to resolve → compile error.

/// A struct whose first field char is a non-ASCII lowercase letter (German
/// u-umlaut). The second segment exercises the split + per-segment uppercase
/// jointly with the Unicode case-fold.
#[derive(ModelRow)]
struct Uni {
    über_count: u32,
}

#[test]
fn unicode_first_char_uses_full_to_uppercase_not_ascii_only() {
    let m = RowsModel::from(vec![Uni { über_count: 5 }]);

    let cols = m.columns();
    assert_eq!(cols.len(), 1);

    // Label keeps the lowercase umlaut (verbatim field name).
    assert_eq!(cols[0].label, "über_count");

    // The variant uppercases the leading umlaut via the full Unicode
    // `to_uppercase` ("ü" -> "Ü"), then PascalCases the `count` segment. Naming
    // `UniColumn::Über­Count` (uppercase-umlaut "Ü") resolves ONLY if the macro
    // used `to_uppercase`, not `to_ascii_uppercase` (which would leave "ü").
    assert_eq!(cols[0].id, UniColumn::ÜberCount);

    // Cell read back through the Unicode-uppercased id returns the stored value.
    assert_eq!(m.cell(0, UniColumn::ÜberCount), Some(CellValue::Int(5)));
}

// ===========================================================================
// GAP lib.rs:155-162 — empty named-field struct `Empty {}`
// ===========================================================================
//
// `struct Empty {}` (named braces, zero fields) yields an empty column-id enum,
// a zero-length `columns()`, and a `match col {}` over an uninhabited enum — all
// of which must still compile and behave. Untested.
//
// KILLS:
//   * a mutant emitting a spurious fallback variant for the zero-field case
//     (the enum would be non-empty → `columns().len()` would be > 0).
//   * a mutant emitting a non-empty `vec!` → `columns().len() != 0`.

/// A struct with named braces but zero fields — the degenerate empty enum case.
#[derive(ModelRow)]
struct Empty {}

#[test]
fn empty_named_struct_has_zero_columns_and_one_row() {
    let m = RowsModel::from(vec![Empty {}, Empty {}]);

    // Zero columns — a spurious fallback variant or non-empty vec! would fail.
    assert_eq!(m.columns().len(), 0, "an empty struct derives zero columns");

    // The rows still exist (row_count tracks the seeded Vec, independent of
    // columns) — so the empty-enum `cell()` body compiled and the model is live.
    assert_eq!(m.row_count(), 2);

    // A default (empty) model is also zero-column, zero-row.
    let d = RowsModel::<Empty>::default();
    assert_eq!(d.columns().len(), 0);
    assert_eq!(d.row_count(), 0);
}

// ===========================================================================
// GAP lib.rs:117,156 — columns() ordering with >2 non-alphabetical fields
// ===========================================================================
//
// `Person` pins only a 2-field order, which cannot kill a rotate/sort mutant in
// general (2 elements: a sort and the identity are indistinguishable for some
// inputs). A 3+-field struct in non-alphabetical declaration order pins the
// EXACT order and the variant<->label<->ident zip alignment.
//
// KILLS:
//   * sorting variants/labels (`a, m, z`) — fails the `[z, a, m]` label order.
//   * reversing (`m, a, z`) — fails the order.
//   * a zip misalignment between variants and labels/idents — the cell read
//     back through `Z`/`A`/`M` would return the wrong stored value.

/// Three single-letter fields in deliberately NON-alphabetical declaration order
/// (`z`, `a`, `m`), each holding a distinct value so a misaligned zip surfaces.
#[derive(ModelRow)]
struct Three {
    z: u32,
    a: u32,
    m: u32,
}

#[test]
fn columns_preserve_declaration_order_for_three_plus_fields() {
    let m = RowsModel::from(vec![Three { z: 1, a: 2, m: 3 }]);

    let cols = m.columns();
    assert_eq!(cols.len(), 3);

    // Labels in DECLARATION order, not alphabetical/sorted/reversed.
    let labels: Vec<&str> = cols.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["z", "a", "m"],
        "columns keep declaration order"
    );

    // Ids in the same order.
    assert_eq!(cols[0].id, ThreeColumn::Z);
    assert_eq!(cols[1].id, ThreeColumn::A);
    assert_eq!(cols[2].id, ThreeColumn::M);

    // The cell read back through each id returns THAT field's stored value
    // (1/2/3) — a variant<->ident zip misalignment would cross these wires.
    assert_eq!(m.cell(0, ThreeColumn::Z), Some(CellValue::Int(1)));
    assert_eq!(m.cell(0, ThreeColumn::A), Some(CellValue::Int(2)));
    assert_eq!(m.cell(0, ThreeColumn::M), Some(CellValue::Int(3)));
}

// ===========================================================================
// GAP lib.rs:147 — `#vis` enum visibility propagation (cross-module)
// ===========================================================================
//
// The emitted column enum carries the STRUCT's own visibility (`#vis`). A `pub`
// struct in an inner module must yield a `pub` enum that is nameable from the
// parent module. Only the private `Person` was ever tested, so the propagation
// was never observed.
//
// KILLS:
//   * dropping `#vis` (enum defaults to private) → `inner::WidgetColumn` would
//     NOT be nameable from this outer scope → compile error here.
//   * hardcoding `pub` would over-expose, but the *negative* (private struct
//     stays private) is covered by every other test in this file living at crate
//     root next to private structs — this test pins the POSITIVE propagation.

mod inner {
    use openapp_model::ModelRow;

    /// A `pub` struct in a child module. Its derived `WidgetColumn` enum must
    /// inherit the `pub` visibility to be nameable from the parent module.
    #[derive(ModelRow)]
    pub struct Widget {
        pub label_text: String,
    }
}

#[test]
fn struct_visibility_propagates_to_the_generated_enum() {
    // `Widget` and its field are `pub`, so the model is built from outside the
    // module directly. The load-bearing line is naming `inner::WidgetColumn`
    // and its `LabelText` variant from OUTSIDE the module — that compiles ONLY
    // if the derive propagated the struct's `pub` to the enum (a dropped `#vis`
    // makes the enum private → this whole file fails to compile).
    let m = RowsModel::from(vec![inner::Widget {
        label_text: "hi".into(),
    }]);
    let cols = m.columns();
    assert_eq!(cols.len(), 1);
    assert_eq!(cols[0].label, "label_text");
    assert_eq!(cols[0].id, inner::WidgetColumn::LabelText);
    assert_eq!(
        m.cell(0, inner::WidgetColumn::LabelText),
        Some(CellValue::Text("hi".into()))
    );
}
