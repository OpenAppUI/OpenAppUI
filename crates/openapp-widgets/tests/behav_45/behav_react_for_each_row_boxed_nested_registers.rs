//! Hook-removal regression witness (LATENT-instance, `for_each` row builder) —
//! a `for_each` whose row `view` closure is typed `-> Box<dyn Widget>` and wraps
//! a NESTED container must register that container's children.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune; reactive double-box flatten)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The `for_each` per-item builder thunk erases the row `view` result `W` into a
//! `Box<dyn Widget>` (reactive.rs make_rows). When `W` is ITSELF `Box<dyn
//! Widget>` (the common `for_each(.., .., |item| -> Box<dyn Widget> {..})`
//! shape), a naive `Box::new(view(&item))` produces a `Box<Box<dyn Widget>>`.
//! The arena's single `insert_dyn` deref unwraps just the OUTER box, leaving the
//! INNER `Box<dyn Widget>` whose FIRST-CLASS `register_children` (NOT forwarded
//! through `impl Widget for Box<dyn Widget>` after the hook-removal) binds the
//! trait's no-op DEFAULT — so a wrapped container row's children are SILENTLY
//! un-registered and unreachable through `Widget::children`.
//!
//! The fix flattens the double-box AT THE SOURCE: the row thunk boxes the view
//! result through `Widget::into_boxed_widget()`, whose `impl Widget for Box<dyn
//! Widget>` override returns `self` (no re-wrap). The arena then stores the REAL
//! container row and its child registers normally.
//!
//! Structure (the realistic production nesting — each row's leaf is a CHILD of a
//! container, so the container's `register_children` is the load-bearing
//! override; the whole row is pre-boxed to `Box<dyn Widget>` by the user `view`
//! closure, the exact double-box trigger):
//!   `for_each(items, key, |item| -> Box<dyn Widget> {
//!        Box::new(container().child(text("row-leaf")))
//!    })`
//!
//! # The observable (band-aid-immune)
//!
//! The REAL set of `WidgetId`s reachable from the live `ForEach` node through
//! recursive `Widget::children` after a real `HeadlessHarness` mount. For BOTH
//! rows the wrapped container AND its text leaf MUST be present. This is not a
//! return value or a "the builder ran" proxy — it reads the arena the runtime
//! built.
//!
//! # AP#18 revert-replay
//!
//! Revert the `for_each` row-builder erasure site's `.into_boxed_widget()` back
//! to `Box::new(view(&item))` (re-introducing the double-box), OR drop the
//! `impl Widget for Box<dyn Widget> { fn into_boxed_widget(self) -> .. { self } }`
//! override (so the default re-wraps): each wrapped container row binds the no-op
//! `register_children` DEFAULT, its text leaf vanishes from the reachable set,
//! and the leaf-count assertion goes RED. DO NOT delete / `#[ignore]` / weaken /
//! invert.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{for_each, ForEach, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical template). ──────────────────

use openapp_widgets_testkit::on_main;

/// Tally every reachable widget's `type_name()` from `root` through recursive
/// `Widget::children` (depth-first), counting Container + Text occurrences.
fn count_types(rt: &Runtime, root: WidgetId, containers: &mut usize, texts: &mut usize) {
    let arena_ref = rt.arena();
    let Some(w) = arena_ref.get(root) else {
        return;
    };
    match w.type_name() {
        "Container" => *containers += 1,
        "Text" => *texts += 1,
        _ => {}
    }
    let mut kids = Vec::new();
    w.children(&mut kids);
    for k in kids {
        count_types(rt, k, containers, texts);
    }
}

#[test]
fn behav_react_for_each_row_boxed_nested_registers() {
    let (row_count, containers, texts) = on_main(|| {
        // Two rows (keys 0, 1). Each row's `view` is typed `-> Box<dyn Widget>`
        // (the double-box trigger) and pre-boxes a nested
        // `container().child(text(..))`. The container's `register_children`
        // override is the load-bearing read for each row.
        let keys = Signal::new(vec![0usize, 1usize]);

        let body = || {
            WidgetApp::root(for_each(
                move || keys.get(),
                |k: &usize| *k,
                |_k: &usize| -> Box<dyn Widget> { Box::new(container().body(text("row-leaf"))) },
            ))
        };

        let app = WidgetApp::new_once(body);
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
        let root_id = rt.root().expect("root mounted");
        let fe_id = {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<ForEach<usize>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .expect("ForEach node mounted");

        // The ForEach's direct children are the two row widgets.
        let row_count = {
            let mut rows = Vec::new();
            rt.arena()
                .get(fe_id)
                .expect("ForEach resident")
                .children(&mut rows);
            rows.len()
        };

        let mut containers = 0usize;
        let mut texts = 0usize;
        count_types(rt, fe_id, &mut containers, &mut texts);
        (row_count, containers, texts)
    });

    assert_eq!(
        row_count, 2,
        "the ForEach must mount both rows as direct children (got {row_count})"
    );
    // Each of the two rows is a Container holding one Text leaf. All FOUR
    // (2 containers + 2 texts) must register + be reachable.
    assert_eq!(
        containers, 2,
        "both wrapped container rows must register (got {containers})"
    );
    assert_eq!(
        texts, 2,
        "FOR_EACH ROW DOUBLE-BOX (latent instance): each nested container row's \
         `text` leaf must register + be reachable. Got {texts} (expected 2) — the \
         `for_each` row `view` returned `Box<dyn Widget>`, and the row builder \
         thunk re-wrapped it into a `Box<Box<dyn Widget>>`; the arena's single \
         `insert_dyn` deref left the inner `Box<dyn Widget>` whose \
         `register_children` bound the no-op DEFAULT, so each container row's child \
         was never minted. FIX: box the view result through \
         `Widget::into_boxed_widget()` (whose `Box<dyn Widget>` override returns \
         `self`) at the `for_each` row-builder erasure site."
    );
}
