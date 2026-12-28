//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29),                ║
//! ║  `ReactiveSheetModel::new` PANICS on a second owner.                     ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap: `ReactiveSheetModel::new` asserts that its `ReactiveCells` has no live
//! sheet owner. A second view that builds its own model over the shared cells
//! aborts the process; the documented remedy ("share `Rc<ReactiveSheetModel>`
//! between views") is a rustdoc note, not a refusal the caller can handle.
//!
//! What this pins: a second owner is refused without unwinding, and the
//! constructor publishes a `Result` (AP#15 source-presence) so the refusal is
//! typed.
//!
//! Greens when the constructor is hardened (fix plan: "public API panics").
//! DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_grid::model::reactive_cells::ReactiveCells;
use openapp_grid::ReactiveSheetModel;
use openapp_test_worker::on_main;

#[test]
fn a_second_sheet_owner_is_refused_without_a_panic() {
    on_main(|| {
        let cells = Rc::new(ReactiveCells::default());
        let first = ReactiveSheetModel::new(cells.clone(), |_, _, _| {});
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _ = ReactiveSheetModel::new(cells.clone(), |_, _, _| {});
        }));
        assert!(
            outcome.is_ok(),
            "a second ReactiveSheetModel over live cells must be refused, never a panic (RED at HEAD: `assert!`)"
        );
        drop(first);
    });
}

/// Collapse whitespace and blank every comment (through the house lexer,
/// `openapp_test_source::walk::lex`) so a doc-comment cannot false-green a signature assertion.
fn normalized(source: &str) -> String {
    let lexed = openapp_test_source::walk::lex(source)
        .unwrap_or_else(|e| panic!("lex the crate source: {e}"));
    lexed
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn reactive_sheet_model_new_publishes_a_result_and_asserts_nothing_about_ownership() {
    let path = format!("{}/src/model/reactive_cells.rs", env!("CARGO_MANIFEST_DIR"));
    let source =
        normalized(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}")));
    let body = source
        .split("impl ReactiveSheetModel {")
        .nth(1)
        .expect("precondition: ReactiveSheetModel impl exists");
    let head: String = body
        .split("pub fn new(")
        .nth(1)
        .expect("precondition: ReactiveSheetModel::new exists")
        .chars()
        .take(400)
        .collect();
    assert!(
        head.contains("-> Result<Self,"),
        "ReactiveSheetModel::new publishes `Result<Self, _>` (RED at HEAD: `-> Self`)"
    );
    assert!(
        !head.contains("assert!("),
        "ReactiveSheetModel::new must not assert on a second owner (RED at HEAD)"
    );
}
