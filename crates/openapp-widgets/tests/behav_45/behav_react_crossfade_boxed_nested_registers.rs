//! Hook-removal regression witness (LATENT-instance, `crossfade`) — a
//! `crossfade` whose build closure is typed `-> Box<dyn Widget>` and wraps a
//! NESTED container must register that container's children.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune; reactive double-box flatten)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The reactive erasure sites are GENERIC over the user's build-closure result
//! `W`. When `W` is ITSELF `Box<dyn Widget>` (the common `crossfade(key, |k| ->
//! Box<dyn Widget> {..})` shape), a naive `Box::new(build(k))` at the erasure
//! site (`crossfade`, reactive.rs) produces a `Box<Box<dyn Widget>>`. The
//! arena's single `insert_dyn` deref unwraps just the OUTER box, leaving the
//! INNER `Box<dyn Widget>` whose FIRST-CLASS `register_children` (NOT forwarded
//! through `impl Widget for Box<dyn Widget>` after the hook-removal) binds the
//! trait's no-op DEFAULT — so a wrapped container's children are SILENTLY
//! un-registered and unreachable through `Widget::children`.
//!
//! The fix flattens the double-box AT THE SOURCE: the erasure site boxes the
//! build result through `Widget::into_boxed_widget()`, whose `impl Widget for
//! Box<dyn Widget>` override returns `self` (no re-wrap). The arena then stores
//! the REAL container and its child registers normally.
//!
//! Structure (the realistic production nesting — the leaf is a CHILD of a
//! container, so the container's `register_children` is the load-bearing
//! override; the whole subtree is pre-boxed to `Box<dyn Widget>` by the user
//! closure, the exact double-box trigger):
//!   `crossfade_from(key, |_k| -> Box<dyn Widget> {
//!        Box::new(container().child(text("leaf")))
//!    })`
//!
//! # The observable (band-aid-immune)
//!
//! The REAL set of `WidgetId`s reachable from the live `CrossFade` node through
//! recursive `Widget::children` after a real `HeadlessHarness` mount. The
//! wrapped container AND its text leaf MUST be present. This is not a return
//! value or a "the builder ran" proxy — it reads the arena the runtime built.
//!
//! # AP#18 revert-replay
//!
//! Revert the `crossfade` erasure site's `.into_boxed_widget()` back to
//! `Box::new(build(k))` (re-introducing the double-box), OR drop the
//! `impl Widget for Box<dyn Widget> { fn into_boxed_widget(self) -> .. { self } }`
//! override (so the default re-wraps): the wrapped container binds the no-op
//! `register_children` DEFAULT, its text leaf vanishes from the reachable set,
//! and the grandchild assertion goes RED. DO NOT delete / `#[ignore]` / weaken
//! / invert.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{crossfade_from, CrossFade, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical template). ──────────────────

use openapp_widgets_testkit::on_main;

/// Every `type_name()` reachable from `root` through recursive `Widget::children`
/// (depth-first), in pre-order — the same walk the runtime paint / hit-test /
/// deferred-teardown passes use.
fn reachable_types(rt: &Runtime, root: WidgetId, out: &mut Vec<&'static str>) {
    let arena_ref = rt.arena();
    let Some(w) = arena_ref.get(root) else {
        return;
    };
    out.push(w.type_name());
    let mut kids = Vec::new();
    w.children(&mut kids);
    for k in kids {
        reachable_types(rt, k, out);
    }
}

#[test]
fn behav_react_crossfade_boxed_nested_registers() {
    let (reachable_from_cf, has_container, has_text) = on_main(|| {
        let key = Signal::new(0i32);

        // The build closure is typed `-> Box<dyn Widget>` (the double-box
        // trigger) and pre-boxes a nested `container().child(text(..))`. The
        // container's `register_children` override is the load-bearing read.
        let root = || {
            WidgetApp::root(crossfade_from(key, |_k: &i32| -> Box<dyn Widget> {
                Box::new(container().body(text("cf-leaf")))
            }))
        };

        let app = WidgetApp::new_once(root);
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
        let cf_id = {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<CrossFade<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .expect("CrossFade node mounted");

        // Walk the subtree under the CrossFade node and collect every reachable
        // widget's type name through the live arena.
        let mut types: Vec<&'static str> = Vec::new();
        reachable_types(rt, cf_id, &mut types);

        let has_container = types.contains(&"Container");
        let has_text = types.contains(&"Text");
        (types.len(), has_container, has_text)
    });

    // The CrossFade node holds the wrapped container as its incoming child; the
    // container in turn holds the text leaf. All three MUST be reachable:
    //   CrossFade + Container + Text = 3.
    // The double-box bug (container binds the no-op `register_children` default)
    // drops the text leaf → the Container has no reachable children.
    assert!(
        has_container,
        "the wrapped Container must be reachable from the CrossFade node through \
         the live arena (reachable types had {reachable_from_cf} nodes)"
    );
    assert!(
        has_text,
        "CROSSFADE DOUBLE-BOX (latent instance): the nested container's `text` \
         leaf must register + be reachable from the CrossFade node. It is missing \
         — the `crossfade` build closure returned `Box<dyn Widget>`, and the \
         erasure site re-wrapped it into a `Box<Box<dyn Widget>>`; the arena's \
         single `insert_dyn` deref left the inner `Box<dyn Widget>` whose \
         `register_children` bound the no-op DEFAULT, so the container's child was \
         never minted. FIX: box the build result through \
         `Widget::into_boxed_widget()` (whose `Box<dyn Widget>` override returns \
         `self`) at the `crossfade` erasure site."
    );
    assert_eq!(
        reachable_from_cf, 3,
        "exactly CrossFade + Container + Text must be reachable from the CrossFade \
         node (got {reachable_from_cf}); a count of 2 means the wrapped container's \
         text leaf was un-registered by the double-box."
    );
}
