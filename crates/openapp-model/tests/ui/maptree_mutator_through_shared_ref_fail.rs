//! GAP WITNESS 11 (compile-FAIL fixture) — a `MapTreeModel` structural mutator
//! cannot be called through a SHARED `&MapTreeModel`: the mutators take
//! `&mut self` (`src/map_tree_model.rs:197`), so there is NO interior-mutability
//! path a listener could use to re-enter from behind a `&self`.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_maptree_reentrancy.rs`. The
//! band-aid-immune observable is a REAL compiler rejection (captured `.stderr`):
//! `insert_child` on a `&MapTreeModel` fails to borrow `*tree` as mutable. This
//! pins that the tree surface has no `&self` mutator (unlike a `Notifier`,
//! whose `notify` takes `&self`), so the DD5 re-entrant guard is unreachable
//! through the public tree API by construction.
//!
//! A mutant that changed a mutator's receiver to `&self` (adding interior
//! mutability) would turn this `.compile_fail` into an unexpected PASS, which
//! `trybuild` reports as a test failure.

use openapp_model::{MapTreeModel, ModelChannels};

fn main() {
    let tree = MapTreeModel::<u64, String>::new(0, "root".into());

    // Subscribe through the shared `&tree` (read-only) — this is allowed
    // (`subscribe` takes `&self`).
    let _sub = tree.subscribe(|_c| {});

    // But calling a MUTATOR through the shared `&tree` must NOT compile:
    // `insert_child` takes `&mut self`, and `tree` is not declared `mut` and is
    // only held by shared reference here.
    tree.insert_child(0, 1, "child".into());
}
