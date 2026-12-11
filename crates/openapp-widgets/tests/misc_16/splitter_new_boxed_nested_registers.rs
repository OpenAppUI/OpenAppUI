//! Hook-removal regression witness — `Splitter::new_boxed` registers the
//! children of an ALREADY-BOXED nested container child.
//!
//! # The bug this pins (silent no-op default at a double-box)
//!
//! After the `Widget::register_children` hook-removal (first-classing the
//! former doc-hidden insert-time hook), the `impl Widget for Box<dyn Widget>`
//! blanket impl NO LONGER
//! forwards `register_children` (the arena driver reads it directly on the
//! concrete inner widget after a SINGLE deref). A consequence: a
//! `Box<dyn Widget>` receiver binds the trait's no-op DEFAULT, not the inner
//! container's override.
//!
//! `Splitter::new(Vec<impl Widget>)` `Box::new`s each pane. Fed an already-
//! erased `Box<dyn Widget>` (the genuinely-heterogeneous case — e.g. DevTools'
//! `build_core_split_view`, which nests a pane beside an inner `Splitter`),
//! that produces a `Box<Box<dyn Widget>>`. `WidgetArena::insert_dyn` derefs ONE
//! level to the INNER `Box<dyn Widget>`, whose `register_children` is the no-op
//! default — so a boxed nested container's children are SILENTLY un-registered
//! and unreachable through `Widget::children`. This shipped as a live DevTools
//! defect (the DirtyDiff/RepaintChain/SignalBacktrace panes nested under an
//! inner `Splitter` became unreachable from the DevTools root).
//!
//! [`Splitter::new_boxed`] pushes each box DIRECTLY (no re-wrap), so the inner
//! container is a SINGLE box, the driver's deref reaches its concrete override,
//! and its children register normally.
//!
//! # The observable (band-aid-immune)
//!
//! The REAL set of `WidgetId`s reachable from the root through the live arena
//! via recursive `Widget::children` after the connected production solve. The
//! nested inner `Splitter`'s three leaves MUST be present. This is not a return
//! value or a "the builder ran" proxy — it reads the arena the runtime built.
//!
//! # AP#18 revert-replay
//!
//! Switch the `Splitter::new_boxed(...)` under test back to `Splitter::new(...)`
//! (re-introducing the double-box), OR re-add a `register_children` forwarder to
//! `impl Widget for Box<dyn Widget>`: the inner Splitter binds the no-op default
//! and its three leaves vanish from the reachable set → the grandchild-count
//! assertion goes RED. DO NOT weaken or `#[ignore]` this witness.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Recursively collect every `WidgetId` reachable from `root` through the live
/// arena via `Widget::children` (depth-first, the same walk the runtime paint /
/// hit-test passes use).
fn reachable_ids(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        reachable_ids(arena, k, out);
    }
}

/// A `Splitter::new_boxed` whose trailing child is an already-erased nested
/// `Splitter` registers that inner Splitter's THREE leaves into the arena, so
/// all three are reachable from the root through `Widget::children`.
///
/// With the buggy `Splitter::new` (double-box) — or a re-added blanket-impl
/// forwarder — the inner Splitter binds the no-op default, its three leaves are
/// never minted, and the reachable set is short by three.
#[test]
fn new_boxed_registers_nested_boxed_splitter_grandchildren() {
    let reachable = on_main(|| {
        use openapp_platform::WindowId;

        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        // INNER: three distinct leaves under a nested Splitter, erased.
        let inner: Splitter = runtime.scope_run(|| {
            Splitter::new_boxed(vec![
                Box::new(test_box(10.0, 10.0)) as Box<dyn Widget>,
                Box::new(test_box(10.0, 10.0)) as Box<dyn Widget>,
                Box::new(test_box(10.0, 10.0)) as Box<dyn Widget>,
            ])
            .orientation(Orientation::Vertical)
        });

        // OUTER: one leaf beside the nested (boxed) inner Splitter — the exact
        // shape DevTools' `build_core_split_view` mounts.
        let outer: Splitter = runtime.scope_run(|| {
            Splitter::new_boxed(vec![
                Box::new(test_box(10.0, 10.0)) as Box<dyn Widget>,
                Box::new(inner) as Box<dyn Widget>,
            ])
            .orientation(Orientation::Horizontal)
        });

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(outer));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });

        let mut ids: Vec<WidgetId> = Vec::new();
        reachable_ids(&runtime.arena(), root_id, &mut ids);
        ids.len()
    });

    // Expected node total reachable from root:
    //   1 outer Splitter
    // + 1 outer leaf
    // + 1 inner Splitter
    // + 3 inner leaves
    // = 6.
    // The bug (inner Splitter no-op default) drops the 3 inner leaves → 3.
    assert_eq!(
        reachable, 6,
        "Splitter::new_boxed must register the grandchildren of an already-boxed \
         nested Splitter child. Got {reachable} reachable nodes (expected 6); a \
         count of 3 means the nested boxed Splitter bound the no-op `register_children` \
         DEFAULT (double-box / re-added blanket-impl forwarder) and its three leaves \
         were never registered."
    );
}
