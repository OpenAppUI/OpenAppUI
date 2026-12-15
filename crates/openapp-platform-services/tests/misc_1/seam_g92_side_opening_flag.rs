//! **G92 — the `MenuItem::side_opening()` builder + `is_side_opening()`
//! accessor (data-model half).**
//!
//! GAPS G92: a menu row that cascades an app-owned peer surface (a
//! `Popup<W>` anchored via `MenuButton::highlighted_row_anchor_signal`) had no way
//! to TELL the framework it is a cascade, so the drawn row painted no
//! trailing chevron and published no disclosure state — "nothing tells the
//! user a side menu exists". The fix marks the actionable variants
//! (`Action` / `Command`) side-opening; `openapp-widgets`' row painter draws
//! the same stroked chevron a `Submenu` row does, and the AX node publishes
//! the same `expanded` disclosure state.
//!
//! This file pins the DATA-MODEL half through the public API (the paint /
//! AX halves live in `openapp-widgets`' `behav_10` / `misc_8`):
//!
//!   1. `side_opening()` sets the flag on `Action` and on `Command`, and
//!      `is_side_opening()` reads it back; a plain row reads `false`.
//!   2. the flag SURVIVES `Clone` — this is what makes it survive the
//!      per-open menu rebuild a `MenuButton` performs (it clones the
//!      `MenuDef` on every open).
//!   3. the builder is a no-op on the non-actionable variants (it must not
//!      corrupt a `Submenu` / `Separator` / `Disabled` / `Predefined` into a
//!      side-opening row); `is_side_opening()` is `false` for them.
//!   4. the flag rides `Debug` (band-aid-immune readback that does not
//!      depend on the widget layer).
//!
//! # AP#18 revert-replay
//!
//! Revert the `side_opening` field + builder in `src/menu.rs` → this file
//! fails to compile (no `side_opening` method) → RED. Re-apply → GREEN.

#![forbid(unsafe_code)]

use openapp_platform_services::{MenuDef, MenuItem, MenuRole};

#[test]
fn side_opening_sets_and_reads_on_action_and_command() {
    // Plain rows are NOT side-opening.
    assert!(
        !MenuItem::item("Bold", None, "u48.fixture.crates.openapp-platform-services.tests.misc_1.seam_g92_side_opening_flag.rs:40", openapp_signals::Event::new()).is_side_opening(),
        "a plain Action row must not be side-opening"
    );
    assert!(
        !MenuItem::command("insert.table").is_side_opening(),
        "a plain Command row must not be side-opening"
    );

    // The builder flips it on for BOTH actionable variants.
    assert!(
        MenuItem::item("Table size", None, "u48.fixture.crates.openapp-platform-services.tests.misc_1.seam_g92_side_opening_flag.rs:50", openapp_signals::Event::new())
            .side_opening()
            .is_side_opening(),
        "MenuItem::action(..).side_opening() must be side-opening"
    );
    assert!(
        MenuItem::command("insert.table")
            .side_opening()
            .is_side_opening(),
        "MenuItem::command(..).side_opening() must be side-opening"
    );
}

#[test]
fn side_opening_flag_survives_clone() {
    // The `MenuButton` rebuilds a fresh `Menu` from a CLONE of the `MenuDef`
    // on every open; the flag lives in the item data, so it must ride Clone
    // (the "survives the per-open rebuild" invariant, at the data layer).
    let def = MenuDef::new(
        "Insert",
        vec![
            MenuItem::command("insert.table").side_opening(),
            MenuItem::command("insert.image"),
        ],
    );
    let cloned = def.clone();
    assert!(
        cloned.items[0].is_side_opening(),
        "the side-opening flag must survive MenuDef::clone (the per-open rebuild)"
    );
    assert!(
        !cloned.items[1].is_side_opening(),
        "a plain sibling stays plain across the clone"
    );
}

#[test]
fn side_opening_is_a_noop_on_non_actionable_variants() {
    // The builder must not corrupt a non-actionable variant into a
    // side-opening row (debug builds also assert internally; here we only
    // observe the public readback, which must stay `false`).
    for item in [
        MenuItem::separator(),
        MenuItem::disabled("Recent"),
        MenuItem::submenu(MenuDef::new(
            "More",
            vec![MenuItem::item("Deep", None, "u48.fixture.crates.openapp-platform-services.tests.misc_1.seam_g92_side_opening_flag.rs:96", openapp_signals::Event::new())],
        )),
        MenuItem::predefined(MenuRole::Copy),
    ] {
        assert!(
            !item.is_side_opening(),
            "is_side_opening() must be false for a non-actionable variant: {item:?}"
        );
    }
}

#[test]
fn side_opening_rides_debug() {
    // Band-aid-immune readback independent of the widget layer: the flag is
    // rendered by the hand-written Debug impl.
    let dbg = format!("{:?}", MenuItem::command("insert.table").side_opening());
    assert!(
        dbg.contains("side_opening: true"),
        "Debug of a side-opening Command must carry `side_opening: true`, got: {dbg}"
    );
    let plain = format!("{:?}", MenuItem::command("insert.table"));
    assert!(
        plain.contains("side_opening: false"),
        "Debug of a plain Command must carry `side_opening: false`, got: {plain}"
    );
}
