//! RED witness — **arena-only reactive content is SEVERED inside a `Dialog`.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS PINS (severance via a no-op `register_children`)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `Dialog::register_children` is a deliberate NO-OP and `Dialog::children`
//! returns nothing (`crates/openapp-widgets/src/dialog.rs` — "v0.1: Dialog holds
//! content + actions inline"). `Dialog::paint` renders the body by calling
//! `self.content.paint(ctx, inner_rect)` directly.
//!
//! That inline-paint path works for LEAF and dual-mode container widgets
//! (`Text`, `Container`/`Column` keep a pre-registration inline paint path). But
//! the reactive-swap primitives (`dynamic` / `for_each`) render
//! PURELY through the arena: their own `paint` is an unconditional no-op, and
//! they mint their initial child subtree — AND install their reactive-rebuild
//! trigger — ONLY inside `register_children`. Because `Dialog` never registers
//! its content, a reactive node used as dialog body:
//!   1. never enters the arena (its `register_children` never fires),
//!   2. never mints its initial subtree → paints NOTHING (blank dialog), and
//!   3. never installs its trigger → never swaps on a signal change.
//!
//! This is the same bug CLASS as the SceneView programmatic-pan freeze (a
//! non-registering wrapper severing a child's arena-keyed hooks), reached here
//! through the public `dialog(dynamic(..))` composition.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS ASSERTS (band-aid-immune, read off the LIVE arena)
//!
//! - `control_bare_dynamic_registers_and_swaps` (NON-VACUITY ANCHOR) — the SAME
//!   `dynamic` mounted DIRECTLY as the app root registers into the arena and
//!   swaps its child leaf type on a signal flip. This is GREEN at HEAD, proving
//!   the harness + reactive path work, so a RED in the subject is attributable to
//!   the Dialog severance, not harness misuse.
//! - `dialog_reactive_content_registers_and_swaps` (SUBJECT) — the same
//!   `dynamic` as `Dialog` CONTENT must be reachable in the live arena and
//!   swap Container -> Text. RED at HEAD: the Dynamic node is not reachable (the
//!   dialog never registered it) so it renders nothing and never swaps.
//!
//! AP#18 revert-replay: a fix that registers the dialog body into the arena
//! greens the subject; reverting it re-REDs. DO NOT weaken / invert / `#[ignore]`.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, Dynamic, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text, Dialog};

// ── `on_main` single-worker serializer (canonical crate template; the runtime is
//    main-thread-pinned via `assert_main_thread`, so every body runs on ONE
//    worker thread to avoid the thread-affinity flake task_7cb0d392). ──────────

use openapp_widgets_testkit::on_main;

/// The single child WidgetId currently held by the `Dynamic` node.
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    kids.first().copied()
}

/// The `type_name()` of the Dynamic node's single child (the swapped leaf type).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let child = dynamic_child_id(rt, node_id)?;
    Some(rt.arena().get(child)?.type_name())
}

/// A `dynamic` keyed on a `Signal<i32>` building a STRUCTURALLY DIFFERENT
/// child per key (key 0 = Container, any other = Text). Distinct `type_name()`s
/// let the swap be observed through the live arena.
fn reactive_content(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(container()),
            _ => Box::new(text("swapped")),
        }
    })
}

/// NON-VACUITY ANCHOR — the same reactive content mounted DIRECTLY as the app
/// root registers + swaps. GREEN at HEAD (this is `behav_react_swap_real_mount`'s
/// contract); if this ever REDs the subject test below is inconclusive.
#[test]
fn control_bare_dynamic_registers_and_swaps() {
    let (found, type_before, type_after) = on_main(|| {
        let key = Signal::new(0i32);
        let app = WidgetApp::new({
            let key = key.clone();
            move || WidgetApp::root(reactive_content(key.clone()))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let node = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .into_iter()
            .next();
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
        (found, tb, ta)
    });

    assert!(
        found,
        "control: a bare `dynamic` mounted as root must be reachable in the \
         arena (harness sanity)"
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "control: initial arm (key=0)"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "control: bare dynamic must swap Container -> Text on key flip (harness sanity)"
    );
}

/// SUBJECT — the same reactive content as `Dialog` body.
///
/// Runs LIVE-RED on this branch (the `#[ignore]` was removed for the Entry 1
/// severance-characterization pass — architectural_debt.md Entry 1): it is RED
/// at HEAD, failing at the `found` assertion because `Dialog::register_children`
/// is a no-op so the reactive node is severed from the arena. It greens once the
/// Dialog body is arena-migrated (`register_children` drains content/actions
/// into the arena + a Taffy contribution positions them at the inner content
/// rect + `paint`/`layout` stop handling content inline). DO NOT re-`#[ignore]`,
/// weaken, or invert — this RED is the acceptance gate for that migration.
#[test]
fn dialog_reactive_content_registers_and_swaps() {
    let (found, type_before, type_after) = on_main(|| {
        let key = Signal::new(0i32);
        // `A` (the actions type) is unconstrained with no actions configured;
        // pin it to `Spacer`.
        let dlg = {
            let key = key.clone();
            move || WidgetApp::root(Dialog::new(reactive_content(key.clone())))
        };
        let app = WidgetApp::new(dlg);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let node = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .into_iter()
            .next();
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
        (found, tb, ta)
    });

    assert!(
        found,
        "SEVERANCE BUG: reactive `dynamic` content inside a `Dialog` is not \
         reachable in the live arena. `Dialog::register_children` is a no-op, so \
         the reactive node never registers → never mints its initial subtree \
         (blank dialog) → never installs its rebuild trigger (never swaps). FIX: \
         register the dialog body into the arena (and stop inline-painting it)."
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "dialog reactive content initial arm (key=0) must be a Container"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "dialog reactive content must swap Container -> Text on key flip"
    );
}
