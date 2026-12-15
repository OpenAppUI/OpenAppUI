//! **CARD W5 / A2-03 — `with_theme` never double-boxes an already-erased child.**
//!
//! `with_theme(spec, child)` erased its child with a naive `Box::new(child)`.
//! When `child` is ITSELF a `Box<dyn Widget>` (the natural shape when the themed
//! subtree comes from a helper returning `Box<dyn Widget>`), that mints a
//! `Box<Box<dyn Widget>>`: the arena slot is the OUTER box, whose blanket
//! `impl Widget for Box<dyn Widget>::register_children` is the NON-forwarded
//! no-op, so the inner container's own children are NEVER drained into the arena
//! — they silently lose committed bounds (the double-box severance every sibling
//! erasure site already avoids). The one-word fix uses `into_boxed_widget()`
//! (its `Box<dyn Widget>` override returns `self`).
//!
//! # Band-aid-immune observable (the phase7.3 severance idiom)
//!
//! Build `with_theme(spec, Box::new(Container::child(text)) as Box<dyn Widget>)`,
//! insert it through the bare `insert_dyn` funnel, and walk the LIVE arena
//! `children()` at zero ticks: `ThemeScope → inner Container → text`. The DEPTH-2
//! `text` must be arena-reachable. Pre-fix `kids == 0` (the double-box severance
//! signature — the inner container's `register_children` never ran).
//!
//! AP#18 revert-replay: restore `vec![Box::new(child)]` in `with_theme` → the
//! depth-2 `text` becomes unreachable (`kids == 0`) → RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_style::ThemeSpec;
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{text, with_theme, Container};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// The hazard shape: `with_theme(spec, Box<dyn Widget>( Container( text ) ))`.
/// The child crosses the `with_theme` erasure boundary AS a pre-boxed
/// `Box<dyn Widget>` (instantiating the blanket `impl Widget for Box<dyn
/// Widget>`).
fn boxed_themed_tree() -> Box<dyn Widget> {
    let inner: Box<dyn Widget> = Box::new(Container::new().body(text("deep leaf")));
    Box::new(with_theme(
        ThemeSpec::for_surface(Color::rgb(0x3f, 0x76, 0xb6)),
        inner,
    ))
}

/// One `children()` hop off the live arena.
fn kids(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    rt.arena()
        .get(id)
        .expect("node is arena-resident")
        .children(&mut out);
    out
}

#[test]
fn with_theme_boxed_child_depth2_reachable() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xA203_0001).unwrap()));
        let tree = openapp_widget::build_arena::paint_build(boxed_themed_tree);
        let (root, _h) = rt.insert_dyn_scoped(tree);
        rt.set_root(root);

        // root = ThemeScope → its single themed child (the inner Container).
        let depth1 = kids(&rt, root);
        assert_eq!(
            depth1.len(),
            1,
            "A2-03: the ThemeScope must report exactly its one themed child id"
        );
        // The inner Container → the depth-2 `text` leaf.
        let depth2 = kids(&rt, depth1[0]);
        assert_eq!(
            depth2.len(),
            1,
            "A2-03: the DEPTH-2 `text` must be arena-reachable through the inner \
             Container's children() walk — kids == 0 is the double-box severance \
             signature (with_theme's `Box::new(child)` re-boxed the already-erased \
             child, so the inner Container's register_children never ran)."
        );
    });
}
