//! RED witness — **arena-only reactive content is SEVERED as DIRECT `Popup`
//! content** (the residual arena-ownership gap Phase 7.3 did NOT close).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS PINS (severance via a FORWARDING wrapper + arena-resident
//!  `as_rebuildable()` discovery)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `Popup<W>` is a sanctioned *transparent forwarding wrapper*
//! (`crates/openapp-widget/src/popup.rs`): unlike the pre-7.3 `Dialog` (whose
//! `register_children` was a full NO-OP), `Popup::register_children` FORWARDS —
//! `self.content.register_children(arena)` (popup.rs:680) — and `Popup::children`
//! forwards `self.content.children(out)` (popup.rs:673). It is exonerated by the
//! AP#11 static guard's `SANCTIONED_FORWARDING_WRAPPERS` allow-list, which itself
//! notes "The phase has no behav_popup_arena_severance suite." — THIS is that
//! suite.
//!
//! The forwarding closes MOST of the gap: a reactive node hosted INSIDE a
//! container that is the popup content works, because the container's
//! `register_children` drains its inline child through the arena's `insert_dyn`
//! funnel, and THAT node's own `insert_dyn` both mints its subtree and installs
//! its reactive-rebuild trigger (arena.rs:1612, discovered via
//! `as_rebuildable()` off the freshly-inserted CONCRETE node). The GREEN control
//! below pins exactly this.
//!
//! But a reactive node used as the **DIRECT** popup content still severs. Trace
//! `push_popup(Popup::new(dynamic(..)))`:
//!   1. `insert_dyn(Popup)` runs `Popup::register_children` → forwards to
//!      `Dynamic::register_children`, which DOES mint the initial subtree
//!      (so the popup is NOT blank — the initial arm renders), BUT
//!   2. the `Dynamic` node is never itself `insert_dyn`'d — it is held INLINE in
//!      `Popup.content`, so it never becomes a discrete arena node, and
//!   3. the reactive-trigger install at `insert_dyn` (arena.rs:1612) discovers
//!      `as_rebuildable()` on the ARENA-RESIDENT widget — the `Popup` (`self.get(popup_id)`)
//!      — and `Popup` does NOT forward `as_rebuildable()` (defaults to `None`),
//!      so NO trigger is installed for the inline `Dynamic`.
//! ⇒ the direct reactive content renders its initial arm and then **NEVER swaps**
//!   on a signal change — the same *never-updates* failure class as Entry 1,
//!   reached through the documented public composition `popup(dynamic(..))`.
//!
//! (This is a strictly *narrower* symptom than pre-7.3 Dialog's blank-AND-frozen:
//! the forwarding means the INITIAL arm mints, so the popup shows stale content
//! rather than nothing. The `initial_arm_present` sub-assertion documents that
//! frozen-not-blank nuance.)
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS ASSERTS (band-aid-immune, read off the LIVE arena)
//!
//! - `control_container_hosted_reactive_in_popup_swaps` (NON-VACUITY ANCHOR) —
//!   the SAME `dynamic`, wrapped in a `container().child(..)` as the popup
//!   content, IS reachable as a discrete `Dynamic` arena node and swaps
//!   `Container -> Text` on a signal flip. GREEN at HEAD: it proves the popup
//!   mount path (`push_popup` / `insert_dyn_scoped`) installs reactive triggers
//!   correctly WHEN the node goes through its own `insert_dyn`, so a RED in the
//!   subject is attributable to the DIRECT-content severance, not to popups being
//!   broken wholesale or to harness misuse.
//! - `popup_direct_reactive_content_swaps` (SUBJECT) — the same `dynamic`
//!   used as DIRECT `Popup` content mints its initial arm (`Container`, asserted
//!   GREEN) but must ALSO swap to `Text` on the key flip. RED at HEAD: the inline
//!   `Dynamic`'s trigger is never installed (`Popup` doesn't forward
//!   `as_rebuildable()`), so the content is frozen on its initial arm.
//!
//! The swap observable is the popup subtree's reactive leaf TYPE (`Container` vs
//! `Text`) read through the live arena `children()` walk — NOT a return value or
//! trace proxy, and NOT "is the `Dynamic` a discrete arena node" (which would
//! over-constrain the fix to the arena-migrate shape and reject the equally-valid
//! forward-`as_rebuildable()`+`widget_id_sink` shape). Either valid fix greens it.
//!
//! AP#18 revert-replay: a fix that forwards `Popup::as_rebuildable()` (+
//! `widget_id_sink`) to its content, or arena-migrates the popup content slot,
//! greens the subject; reverting it re-REDs. DO NOT weaken / invert / `#[ignore]`.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, Dynamic, Popup, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical crate template; the runtime is
//    main-thread-pinned via `assert_main_thread`, so every body runs on ONE
//    worker thread to avoid the thread-affinity flake task_7cb0d392). ──────────

use openapp_widgets_testkit::on_main;

/// The `type_name()` of a `Dynamic` node's single child (the swapped leaf type).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(rt.arena().get(child)?.type_name())
}

/// DFS from `id` for the first node whose `type_name()` is one of the two
/// reactive arms this witness builds (`Container` or `Text`), returning its id.
///
/// Fix-agnostic: for the DIRECT subject the popup subtree is `Popup -> Container`
/// (the inline `Dynamic` is skipped — it is not a discrete arena node), so this
/// finds the leaf directly; a forward-hooks fix leaves the same shape but swaps
/// the leaf to `Text`; an arena-migrate fix inserts `Popup -> Dynamic -> Text`
/// and the DFS descends through `Dynamic` to the same leaf. It targets the popup
/// subtree ONLY (called with the popup widget id), so the app-root `container()`
/// never collides.
fn find_reactive_leaf(rt: &Runtime, id: WidgetId) -> Option<WidgetId> {
    let matches: std::collections::HashSet<_> = rt
        .find(openapp_platform::query::Query::type_name("Container").in_subtree(id))
        .into_iter()
        .chain(rt.find(openapp_platform::query::Query::type_name("Text").in_subtree(id)))
        .collect();
    // Preserve this composite predicate's declaration order through the runtime's structural observation; eligibility and type selection stay in find.
    rt.descendants(id)
        .into_iter()
        .find(|candidate| matches.contains(candidate))
}

fn type_of(rt: &Runtime, id: WidgetId) -> Option<&'static str> {
    Some(rt.arena().get(id)?.type_name())
}

/// A `dynamic` keyed on a `Signal<i32>` building a STRUCTURALLY DIFFERENT
/// child per key (key 0 = Container, any other = Text). Distinct `type_name()`s
/// let the swap be observed through the live arena. (Identical to the
/// `behav_react_swap_real_mount` / `behav_dialog_reactive_content_severed`
/// reactive-content shape.)
fn reactive_content(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(container()),
            _ => Box::new(text("swapped")),
        }
    })
}

/// A trivial app root so the harness has something to mount; the popup is pushed
/// on top of it via the production `Runtime::push_popup` wrapper.
fn trivial_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(container()))
}

// ────────────────────────────────────────────────────────────────────────────
// CONTROL (GREEN, non-vacuity) — CONTAINER-HOSTED reactive content in a popup
// registers as a discrete `Dynamic` arena node and swaps.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn control_container_hosted_reactive_in_popup_swaps() {
    let (found, type_before, type_after, key_now) = on_main(|| {
        let key = Signal::new(0i32);
        let mut harness = HeadlessHarness::new(trivial_app(), DEFAULT_SIZE);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Popup content = a CONTAINER hosting the reactive node (so the Dynamic
        // is drained through its OWN insert_dyn → trigger installed). Post-7.3
        // construction is session-only: build the nested content inside the
        // target runtime's `scope_run` so `container().child(..)` adopts the
        // reactive node into the REAL arena (build_arena.rs:167 — "for
        // construct-then-MOUNT use the target runtime's `scope_run`").
        let popup = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.scope_run(|| Popup::new(container().body(reactive_content(key.clone()))))
        };
        let popup_wid = harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window)
            .widget_id();
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let node = {
            (rt).find(openapp_platform::query::Query::of::<Dynamic<i32>>().in_subtree(popup_wid))
                .first()
                .copied()
        };
        let found = node.is_some();
        let (tb, ta) = match node {
            Some(nid) => {
                let tb = dynamic_child_type(rt, nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(rt, nid);
                (tb, ta)
            }
            None => (None, None),
        };
        (found, tb, ta, key.get())
    });

    assert_eq!(key_now, 1, "Signal::set(1) must have taken effect");
    assert!(
        found,
        "control: a CONTAINER-hosted `dynamic` inside a popup must be \
         reachable as a discrete `Dynamic` arena node (the container drains it \
         through its own insert_dyn). If this REDs, the popup mount path itself is \
         broken and the subject test is inconclusive."
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "control: initial arm (key=0) must be a Container"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "control: container-hosted reactive-in-popup must swap Container -> Text \
         on the key flip (proves the popup mount path installs reactive triggers)"
    );
}

// ────────────────────────────────────────────────────────────────────────────
// SUBJECT (RED at HEAD) — DIRECT reactive content as popup body mints its
// initial arm but is FROZEN: the inline `Dynamic`'s trigger is never installed
// because `Popup` does not forward `as_rebuildable()`.
// ────────────────────────────────────────────────────────────────────────────

/// Runs LIVE-RED on this branch (the Popup residual Phase 7.3 left as a
/// "candidate future entry" — architectural_debt.md Entry 2). RED at HEAD: the
/// initial arm IS present (`Container`) but it never swaps to `Text`, because
/// `push_popup`'s `insert_dyn` discovers `as_rebuildable()` on the arena-resident
/// `Popup` (which returns `None`), so the inline `Dynamic`'s rebuild trigger is
/// never installed. It greens once the popup forwards `as_rebuildable()` +
/// `widget_id_sink` to its content, or arena-migrates the popup content slot (the
/// Dialog-family migration). DO NOT re-`#[ignore]`, weaken, or invert — this RED
/// is the acceptance gate for closing Entry 2.
#[test]
fn popup_direct_reactive_content_swaps() {
    let (initial_arm_present, type_before, type_after, key_now) = on_main(|| {
        let key = Signal::new(0i32);
        let mut harness = HeadlessHarness::new(trivial_app(), DEFAULT_SIZE);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Popup content = the reactive node DIRECTLY (no container wrapper).
        let popup = Popup::new(reactive_content(key.clone()));
        let popup_wid = harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window)
            .widget_id();
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Observe the popup subtree's reactive leaf BEFORE the flip.
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let leaf_before = find_reactive_leaf(rt, popup_wid);
        let type_before = leaf_before.and_then(|id| type_of(rt, id));

        // Flip the key and pump REAL frames.
        key.set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let leaf_after = find_reactive_leaf(rt, popup_wid);
        let type_after = leaf_after.and_then(|id| type_of(rt, id));

        (leaf_before.is_some(), type_before, type_after, key.get())
    });

    assert_eq!(key_now, 1, "Signal::set(1) must have taken effect");

    // GREEN sub-assertion (frozen-not-blank): the forwarding `register_children`
    // DOES mint the initial arm, so the popup renders a `Container` initially —
    // this severance freezes reactivity, it does not blank the body (a strictly
    // narrower symptom than pre-7.3 Dialog's blank-and-frozen).
    assert!(
        initial_arm_present,
        "the DIRECT popup reactive content must at least mint its initial arm \
         (Popup forwards register_children), i.e. the popup is frozen, not blank"
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "direct popup reactive content initial arm (key=0) must be a Container"
    );

    // THE RED: the direct reactive content must SWAP on the key flip. It does not
    // — the inline Dynamic's trigger was never installed.
    assert_eq!(
        type_after,
        Some("Text"),
        "SEVERANCE BUG: reactive `dynamic` content used as DIRECT `Popup` content \
         is frozen on its initial arm. `Popup::register_children` forwards (so the \
         Container arm mints), but the inline `Dynamic` never becomes a discrete \
         arena node and `Popup` does not forward `as_rebuildable()`, so the \
         reactive-trigger install at insert_dyn (arena.rs:1612 — discovered off \
         the arena-resident `Popup`, which returns None) never fires. Content \
         stays {type_before:?} instead of swapping to Text. FIX: forward \
         `Popup::as_rebuildable()` (+ `widget_id_sink`) to its content, or \
         arena-migrate the popup content slot (the Dialog-family migration)."
    );
}
