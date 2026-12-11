//! Every trybuild fixture of `openapp-model` in ONE `TestCases` instance, i.e. ONE
//! nested `cargo build` per suite run instead of one per former driver file
//! (5 drivers folded on 2026-09-02; each former driver's rationale
//! is kept as a comment block below, fixture paths verbatim). This binary
//! spawns cargo and therefore stays in nextest's serialized
//! `cargo-subprocess` group (`.config/nextest.toml`).

#[test]
fn ui_fixtures() {
    let t = trybuild::TestCases::new();
    // ---- formerly tests/cell_value_unsupported_type_no_from.rs ----
    // W-22.3 — `trybuild` compile-FAIL driver.
    //
    // Band-aid-immune observable: a type with **no** `From<…> for CellValue` — and,
    // separately, a **lossy** `u64` (DD-C) — must FAIL to build, with the documented
    // "the trait bound `CellValue: From<…>` is not satisfied" error captured in the
    // `.stderr` snapshot. The real compiler rejection IS the proof the cells are
    // TYPED, not stringly/`Any`.
    //
    // `is_red: true`. GREEN against the explicit-`From`-set wiring (DD-B) + the
    // deliberate absence of `u64`/`i128`/`u128` impls (DD-C). Goes RED under the
    // wrong-fix of a blanket `impl<T: Display> From<T> for CellValue` (then
    // `NotConvertible.into()` would silently compile and `compile_fail`
    t.compile_fail("tests/ui/cell_value_unsupported_type_no_from.rs");
    t.compile_fail("tests/ui/cell_value_lossy_u64_no_from.rs");
    // MTB/cell_value — close the DD-C lossy family beyond `u64`: `i128`/`u128`
    // are the other two silently-truncating footguns the module doc forbids.
    t.compile_fail("tests/ui/cell_value_lossy_i128_no_from.rs");
    t.compile_fail("tests/ui/cell_value_lossy_u128_no_from.rs");
    // MTB/cell_value — enumerate the unsupported-foreign-std-type surface beyond
    // a single local struct: `char` and (width-lossy) `usize` are intentionally
    // unconvertible (DD-B), killing a blanket-impl / accidental-`From` wrong-fix.
    t.compile_fail("tests/ui/cell_value_unsupported_char_no_from.rs");
    t.compile_fail("tests/ui/cell_value_unsupported_usize_no_from.rs");
    // ---- formerly tests/ui_derive.rs ----
    // W-21.1 (compile-PASS) + W-21.2 / W-21.3 (compile-FAIL) — `trybuild` driver
    // for the `#[derive(ModelRow)]` compile-outcome witnesses.
    //
    // Card: p5m-21 (docs/build/phase5.0-Model/p5m-21-model-derive-subcrate-row-rowsmodel.md §4/§5).
    //
    // Band-aid-immune observable: REAL compiler outcomes, never a bool the code
    // sets.
    //
    // - **W-21.1 (`t.pass`)** — the canonical `#[derive(ModelRow)] struct Person { name,
    //   age }` + `RowsModel<Person>` use COMPILES as a standalone program, pinning
    //   that the derive's emitted output is valid Rust independently of the
    //   behavioral test.
    // W-21.1 — the derive output compiles as a standalone crate.
    // w5-58: the compile-PASS sibling `derive_row_person_pass` runs in-process now (a family module).
    // W-21.2 — an unsupported field type is rejected (no `From<…> for CellValue`).
    t.compile_fail("tests/ui/derive_row_unsupported_field.rs");
    // W-21.3 — non-named-struct inputs are rejected by the DD-F guard.
    t.compile_fail("tests/ui/derive_row_on_enum.rs");
    t.compile_fail("tests/ui/derive_row_on_tuple_struct.rs");
    // ---- formerly tests/ui_derive_gaps.rs ----
    // mtb/derive — `trybuild` driver for the Stage-B compile-outcome GAP witnesses
    // that the original `ui_derive.rs` did not cover.
    //
    // Each fixture is a REAL compiler outcome captured in a `.stderr` snapshot
    // (band-aid-immune: the snapshot is compiler-emitted, never hand-asserted; set
    // `TRYBUILD=overwrite` to regenerate after a deliberate macro change).
    //
    // Coverage (subsystem: derive):
    //
    // - **UNION compile-fail** — the `Data::Union(_)` half of the DD-F rejection
    //   arm (`lib.rs:84`), previously untested (only enum + tuple-struct existed).
    // - **UNIT-STRUCT compile-fail** — the `Fields::Unit` half of `Fields::Unnamed
    // DD-F input-shape guard — the two arms the original suite missed.
    t.compile_fail("tests/ui/derive_row_on_union.rs");
    t.compile_fail("tests/ui/derive_row_on_unit_struct.rs");
    // `ModelRow: 'static` rejects a borrowing struct (generics threaded; bound holds).
    t.compile_fail("tests/ui/derive_row_lifetime_struct.rs");
    // Generic threading: the correct `CellValue: From<T>` bound compiles …
    // w5-58: the compile-PASS sibling `derive_row_generic_pass` runs in-process now (a family module).
    // … and the symmetric `T: Into<CellValue>` bound does NOT (proves the
    // emitted conversion is `CellValue::from`, not `.into()`).
    t.compile_fail("tests/ui/derive_row_generic_wrong_bound.rs");
    // ---- formerly tests/ui_maptree_reentrancy.rs ----
    // GAP WITNESS 11 (compile-FAIL driver) — `trybuild` proof that a
    // `MapTreeModel` structural mutator cannot be invoked through a shared
    // `&MapTreeModel`.
    //
    // Band-aid-immune observable: a REAL compiler outcome (the captured `.stderr`),
    // never a bool the code sets. The fixture
    // (`tests/ui/maptree_mutator_through_shared_ref_fail.rs`) subscribes through a
    // shared `&tree` (allowed — `subscribe` is `&self`) and then attempts a mutator
    // (`insert_child`, which is `&mut self`) through that same non-`mut` shared
    // binding. It MUST fail to compile, pinning that the tree surface has no `&self`
    // mutator — so a listener (which only ever holds `&TreeChange`, never
    // `&mut self`) cannot re-enter a mutator, and the DD5 re-entrant guard on the
    t.compile_fail("tests/ui/maptree_mutator_through_shared_ref_fail.rs");
    // ---- formerly tests/ui_vecmodel.rs ----
    // MTB/vec_model — `trybuild` compile-PASS driver for the VecModel
    // bound-freedom witness.
    //
    // Band-aid-immune observable: a REAL compiler outcome, never a bool the code
    // sets. The fixture constructs a `VecModel<NoClone>` (a type with NO `Clone`)
    // and runs all five mutators; it must COMPILE and run, proving the struct,
    // constructors, and mutators are NOT gated on `T: Clone` (`vec_model.rs:50-53`
    // — only the `ListModel` read surface is). A mutant that tightens
    // `impl<T> VecModel<T>` to `impl<T: Clone> VecModel<T>` would turn this `.pass`
    // into a COMPILE-FAIL, which `trybuild` reports as a test failure.
    //
    // Set `TRYBUILD=overwrite` to regenerate snapshots after a deliberate change.
    // The mutators are reachable on a non-`Clone` `T`.
    // w5-58: the compile-PASS sibling `vecmodel_non_clone_mutators_pass` runs in-process now (a family module).
    // ---- formerly tests/ui_derive_field_name_collision.rs (w7-19, model break pass) ----
    // RED witness (trybuild compile-fail) — `#[derive(ModelRow)]` must reject two field
    // names that COLLIDE after its PascalCase normalization, with a targeted
    // diagnostic instead of a raw duplicate-variant error out of generated tokens.
    //
    // `pascal_variant` (openapp-model-derive/src/lib.rs:173-191) splits the field
    // ident on `_` and drops empty segments, so `hidden` and `_hidden` — both legal
    // Rust fields — emit the SAME `Hidden` variant. The generated enum then fails to
    // compile with `E0428` (name defined multiple times) plus an `E0004` cascade,
    // anchored on the `#[derive(ModelRow)]` attribute rather than on the offending field,
    // and mentioning a variant name the user never wrote.
    //
    // # Why trybuild here, and why this is not the forbidden `t.pass()` red
    //
    // The observable IS the compiler's diagnostic: the failure mode is entirely
    // compile-time, so there is no runtime value to assert (the AP#15 behavioural
    // form does not apply) and no absent symbol to source-scan (the AP#15
    // source-presence form does not apply either). `compile_fail` + a `.stderr`
    // snapshot is the crate's established idiom for "this input is correctly
    // rejected" — see the sibling `ui_derive_gaps.rs` corpus (enum / union / tuple /
    // unit / lifetime / wrong-bound fixtures). The snapshot here holds the DESIRED
    // targeted error, so the test FAILS today (actual: E0428 + E0004) and greens
    // when `expand()` detects post-normalization collisions and emits a
    // span-targeted `compile_error!` on the second field.
    //
    // Fix direction: one shared normalization helper, plus a collision check over
    // the normalized names before emitting the enum.
    t.compile_fail("tests/ui/derive_row_colliding_field_names.rs");
    // ---- w6-13a ----
    // A model contract carries ONE publisher: an implementor that writes its own
    // `reactivity()` / `subscribe()` (the divergent shape) does not compile — the
    // channels are not contract members any more and the type is no
    // `ModelPublisher`. Re-pointed from the behavioural arm d of misc_8
    // `conf_w613a_one_notifier_per_contract` once the door closed.
    t.compile_fail("tests/ui/model_contract_writes_its_own_reactivity_fail.rs");
    // A malformed `#[column(..)]` field attribute is a targeted `compile_error!`
    // at the offending key, not an "unknown attribute" error.
    t.compile_fail("tests/ui/derive_row_malformed_column_attr.rs");
}
