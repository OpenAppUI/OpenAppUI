//! GR1 row-height resize-metadata (V02-D, owner live-play round 2) — behavioral
//! witness.
//!
//! The row-axis MIRROR of the col-width resize metadata: `SparseGridModel` carries
//! persistent per-row height RESIZE METADATA
//! ([`set_row_height`](openapp_model::SparseGridModel::set_row_height) /
//! [`row_height`](openapp_model::SparseGridModel::row_height)) with EXACTLY the
//! `set_col_width` discipline — a sparse `HashMap` override (card `w3-24`: an
//! un-resized row has no model height; its view sizes it — was a
//! `DEFAULT_ROW_HEIGHT` 20 px baseline), a `ROW_MIN_HEIGHT` clamp, non-finite coercion,
//! cell-version-silent, with a `GeometryChanged` notification for view preparation.
//! The target of a `SheetView` row-header-divider drag.
//!
//! Every observable is REAL model state (`row_height` reads, `model_version`,
//! a spy-buffer of delivered `GridChange`s) — never a return value or trace proxy.
//!
//! AP#18 revert-replay: reverting the `set_row_height` clamp/coercion body (or the
//! cell-version / geometry-notification discipline) re-REDs the matching arm.

#![forbid(unsafe_code)]

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{CellAddr, CellContent, CellValue, GridChange, SparseGridModel};

/// The production `ROW_MIN_HEIGHT` clamp floor.
const ROW_MIN_HEIGHT: f32 = 8.0;

fn approx(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-4)
}

// An un-resized row has no model height; its view sizes it (a SheetView: the
// cells' content size × the density), so the model answers `None`.
#[test]
fn unresized_row_has_no_model_height() {
    let model: SparseGridModel = SparseGridModel::new();
    assert_eq!(
        model.row_height(0),
        None,
        "a never-resized row has no model height; its view sizes it"
    );
    assert_eq!(
        model.row_height(999_999),
        None,
        "a sparse far row reads no override with zero allocation"
    );
}

// Card `w3-24` — a first override always writes, even at a height a view might
// show for that row (the guard was on the frozen default, so writing 20 to an
// un-resized row was a silent no-op).
#[test]
fn a_first_override_always_writes() {
    let model: SparseGridModel = SparseGridModel::new();
    let seen: Rc<RefCell<Vec<GridChange>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_c = Rc::clone(&seen);
    let _sub = model.subscribe(move |c: &GridChange| {
        seen_c.borrow_mut().push(c.clone());
    });
    model.set_row_height(2, 20.0);
    assert!(
        approx(model.row_height(2), 20.0),
        "the override is written; got {:?}",
        model.row_height(2)
    );
    model.set_row_height(2, 20.0);
    assert_eq!(
        seen.borrow().len(),
        1,
        "only the first (changing) write notifies: {:?}",
        seen.borrow()
    );
}

#[test]
fn set_row_height_overrides_only_that_row() {
    let model: SparseGridModel = SparseGridModel::new();
    model.set_row_height(3, 55.0);
    assert!(
        approx(model.row_height(3), 55.0),
        "the override must be read back verbatim; got {:?}",
        model.row_height(3)
    );
    // No OTHER row moved.
    assert_eq!(
        model.row_height(2),
        None,
        "row 2 must be untouched by a resize of row 3"
    );
    assert_eq!(
        model.row_height(4),
        None,
        "row 4 must be untouched by a resize of row 3"
    );
}

#[test]
fn set_row_height_clamps_to_min_floor() {
    let model: SparseGridModel = SparseGridModel::new();
    // A degenerate collapse drag (below the floor, and negative) clamps UP.
    model.set_row_height(1, 0.0);
    assert!(
        approx(model.row_height(1), ROW_MIN_HEIGHT),
        "0.0 must clamp to ROW_MIN_HEIGHT ({ROW_MIN_HEIGHT}); got {:?}",
        model.row_height(1)
    );
    model.set_row_height(1, -50.0);
    assert!(
        approx(model.row_height(1), ROW_MIN_HEIGHT),
        "a negative height must clamp to ROW_MIN_HEIGHT; got {:?}",
        model.row_height(1)
    );
}

#[test]
fn set_row_height_coerces_non_finite_to_floor() {
    let model: SparseGridModel = SparseGridModel::new();
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        model.set_row_height(7, bad);
        let got = model.row_height(7);
        assert!(
            got.is_some_and(f32::is_finite) && approx(got, ROW_MIN_HEIGHT),
            "a non-finite height ({bad}) must coerce to a finite ROW_MIN_HEIGHT; got {got:?}"
        );
    }
}

#[test]
fn set_row_height_is_cell_version_silent_and_notifies_geometry() {
    let model: SparseGridModel = SparseGridModel::new();
    // A cell write FIRST so there is a live version baseline.
    model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(1)));
    let version_before = model.model_version();

    // Spy on the GridChange channel.
    let seen: Rc<RefCell<Vec<GridChange>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_c = Rc::clone(&seen);
    let _sub = model.subscribe(move |c: &GridChange| {
        seen_c.borrow_mut().push(c.clone());
    });

    model.set_row_height(5, 33.0);

    assert_eq!(
        model.model_version(),
        version_before,
        "a row resize must NOT bump the model version (view-geometry, not cell data)"
    );
    assert!(
        matches!(seen.borrow().as_slice(), [GridChange::GeometryChanged]),
        "row resize must notify geometry without inventing cell damage: {:?}",
        seen.borrow()
    );
    // But the override is real + observable.
    assert!(approx(model.row_height(5), 33.0));
}
