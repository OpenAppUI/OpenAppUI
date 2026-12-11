//! **BEHAVIORAL WITNESS (GREEN at `p7-3-04d`) — a pre-boxed `Box<dyn Widget>`
//! child adopted through a generic builder is NEVER double-boxed into
//! severance.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS (phase7.3-arena-ownership, T2-4 capstone residual-severer
//!  hunt, card `p7-3-04d`)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The `p7-3-04d` capstone broad runs surfaced a RESIDUAL SEVERER CLASS the
//! Wave 1-3 migrations leaked: every generic child-erasure site that boxed an
//! `impl Widget` argument with a naive `Box::new(child)` DOUBLE-BOXES when the
//! argument is ITSELF a `Box<dyn Widget>` (the blanket
//! `impl Widget for Box<dyn Widget>`). The arena funnel's `(*child)` deref
//! then lands on the blanket impl — whose `register_children` is the
//! NON-forwarded no-op default — so the inner widget's own pending children
//! are NEVER drained: the subtree below depth 1 is severed. Pre-`p7-3-04b`
//! the dual-mode inline-paint fallback MASKED the class (the severed subtree
//! still painted inline); the `04b` re-gate made unregistered composite paint
//! inert, exposing it (8 `behav_text_scale_*` runtime tests regressed
//! GREEN→RED between `50a8342e4` and `fa5b40da6`).
//!
//! The root fix (this card): every generic erasure boundary uses the
//! purpose-built [`WidgetInternals::into_boxed_widget`] (concrete `W` → one box; the
//! blanket `Box<dyn Widget>` override returns `self` — NO re-wrap), exactly
//! as its rustdoc prescribes for this severance class. Swept:
//! `inline_buf::adopt_at_construction` (the shared cx-live primitive) + the
//! pending/drain arms of Container/Row/Column/Stack/Grid/GroupBox/
//! DisclosureGroup/SelectableRow/Sticky/Sidebar/TabPanel/Toolbar/Dock/
//! FormDialog/Badge/Dialog/ModalDialog/ScrollArea/Wizard/Splash/Splitter.
//!
//! Both arms read the LIVE arena `children()` walk at ZERO harness ticks
//! (the phase's canonical severance observable — band-aid-immune):
//!
//!   1. **pending-drain path** (no ambient cx): nested
//!      `Container::child(Box<dyn Widget>)` mounted through the bare
//!      `insert_dyn` funnel — the depth-2 leaf must be arena-reachable.
//!   2. **cx-live path**: the same shape CONSTRUCTED inside
//!      `Runtime::scope_run` (a live ambient build cx), where
//!      `adopt_at_construction` self-inserts at construction.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 REVERT-REPLAY (performed at exec)
//!
//! Reverting the `into_boxed_widget` transform (restoring `Box::new(child)`
//! in `Container::child`'s pending arm / `adopt_at_construction`) re-REDs
//! the PENDING-DRAIN arm: the depth-1 node becomes the blanket
//! `Box<Box<dyn Widget>>` slot, its `register_children` no-ops, and the
//! depth-2 leaf never enters the arena (`kids == 0`). The CX-LIVE arm is a
//! both-worlds CONTROL — under a live cx the leaf already self-inserted at
//! construction (its id is stored in the inner container before the outer
//! adoption runs) and the blanket box FORWARDS the `children()` read, so
//! reachability survives even a double-box there; what the fix buys the
//! cx-live path is the CONCRETE widget in the arena slot (the non-forwarded
//! first-class hooks — `widget_id_sink`, later drains — bind the real
//! widget, not the wrapper box).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  STATUS: GREEN from `p7-3-04d` on. DO NOT delete / weaken / `#[ignore]`.
//!  Registry: docs/build/phase7.3-arena-ownership/INDEX.md (T2-4, `p7-3-04d`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::on_main;

use openapp_platform::WindowId;
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{text, Container};

// ─────────────────────────────────────────────────────────────────────────────
//  HARNESS-THREAD SERIALIZER (task_7cb0d392) — NOT a behavioral change.
//
//  Both arms build a `Runtime`, whose per-window `SignalScope::new()` (and the
//  `scope_run` path) touch the main-thread-pinned `openapp-signals` runtime:
//  `assert_main_thread()` captures the FIRST thread to touch the runtime in a
//  process-static `OnceLock<ThreadId>` and `debug_assert_eq!`s every later call
//  against it. `cargo test` runs the two `#[test]`s in ONE process on SEPARATE
//  spawned threads (true even under `--test-threads=1`, which still spawns a
//  fresh thread per test), so the second arm's `Runtime::new` trips the affinity
//  assert BEFORE it reaches any real logic. (`nextest` process-isolates each
//  test, so it is already green there.)
//
//  Routing every body through the singleton `common::on_main` worker makes all
//  arms observe ONE `ThreadId`. This is a harness-thread detail ONLY: no
//  assertion is altered — the depth-2 severance readbacks below still run and
//  still pass (verified: each arm alone in a fresh process is 20/20 green; the
//  only failure mode without this serializer is the affinity panic, never the
//  severance assertion). Same idiom as the sibling
//  `behav_p73_01c_cx_live_self_insert.rs` and `behav_p73_05a_rebuild_ambient_cx`.
// ─────────────────────────────────────────────────────────────────────────────

/// Build the hazard shape: `Container( Box<dyn Widget>( Container( Box<dyn
/// Widget>( Text ) ) ) )` — every child crosses the generic `Container::child`
/// boundary AS a pre-boxed `Box<dyn Widget>` (instantiating `W = Box<dyn
/// Widget>`, the blanket impl).
fn nested_boxed_tree() -> Box<dyn Widget> {
    let leaf: Box<dyn Widget> = Box::new(text("deep leaf"));
    let inner: Box<dyn Widget> = Box::new(Container::new().body(leaf));
    Box::new(Container::new().body(inner))
}

/// Walk one `children()` hop off the live arena.
fn kids(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    rt.arena()
        .get(id)
        .expect("node is arena-resident")
        .children(&mut out);
    out
}

/// Assert the depth-2 leaf is reachable via the LIVE arena walk at zero ticks
/// (root → inner container → leaf), i.e. NO hop was severed by double-boxing.
fn assert_depth2_reachable(rt: &Runtime, root: WidgetId) {
    let depth1 = kids(rt, root);
    assert_eq!(
        depth1.len(),
        1,
        "root Container must report exactly its adopted inner child id"
    );
    let depth2 = kids(rt, depth1[0]);
    assert_eq!(
        depth2.len(),
        1,
        "the DEPTH-2 leaf must be arena-reachable through the inner \
         Container's children() walk — kids == 0 is the double-box severance \
         signature (the funnel deref landed on the blanket Box<dyn Widget> \
         no-op register_children)"
    );
}

/// Arm 1 — the PENDING-DRAIN path (no ambient cx at construction): the
/// retained `register_children` compat drain realizes the value-boxed
/// children at the parent's own `insert_dyn`. Zero harness ticks.
#[test]
fn boxed_child_depth2_reachable_via_pending_drain() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7304_d001).unwrap()));
        // p7-3-06a re-anchor: constructed under a PENDING-MODE detached session —
        // the cx is present (so the now-active ADR §3.1 outside-a-session panic
        // does not fire) but NOT borrowable, so both children still take the
        // value-box pending arm this pin characterizes; the bare funnel insert
        // drains them (the in-funnel realize hook).
        let tree = openapp_widget::build_arena::paint_build(nested_boxed_tree);
        let (root, _h) = rt.insert_dyn_scoped(tree);
        rt.set_root(root);
        assert_depth2_reachable(&rt, root);
    });
}

/// Arm 2 — the CX-LIVE path: the same shape constructed inside
/// `Runtime::scope_run` (live ambient build cx), where
/// `adopt_at_construction` self-inserts each child at construction through
/// the shared primitive this card fixed. Zero harness ticks.
#[test]
fn boxed_child_depth2_reachable_via_cx_live_adoption() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7304_d002).unwrap()));
        let tree = rt.scope_run(nested_boxed_tree);
        let (root, _h) = rt.insert_dyn_scoped(tree);
        rt.set_root(root);
        assert_depth2_reachable(&rt, root);
    });
}
