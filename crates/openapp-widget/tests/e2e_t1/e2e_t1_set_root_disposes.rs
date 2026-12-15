//! **Card X2 — A1-12: `Runtime::set_root` must dispose the displaced root
//! subtree.** Replacing the root with a different id left the previous tree in
//! the arena — its slots, its subscriptions, its dirty-sidecar entries — a
//! documented footgun (`runtime.rs` set_root rustdoc). This pins the fix: after
//! a `set_root(b)` the outgoing root `a` (and every descendant) is queued for
//! the same deferred teardown `remove_widget` uses, and the next tick's step-1
//! drop drain frees the whole subtree.
//!
//! # Driven through the real stack
//!
//! Two leaves are parented under a real arena root; a second `set_root` swaps
//! in a fresh leaf; a `tick` drains the drop queue. Observables: the production
//! `WidgetArena::get` (slot presence) and `WidgetArena::len` (slot count) read
//! through `Runtime::arena`.
//!
//! # Teeth
//!
//! The pre-fix tree leaves `a`, `k1`, `k2` resident and GROWS the arena (it
//! only added `b`), so both the `is_none` legs and the "len strictly shrank"
//! leg fail. A no-op "fix" that clears only the root pointer without queueing
//! the subtree still leaves the slots — the `get(..).is_none()` legs stay RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use crate::harness::{make_painter, on_main};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// A minimal leaf.
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 20.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// A parent that reports `kids` as its children so the deferred-teardown
/// subtree walk (`remove_widget_now`) recurses into them.
struct Parent {
    kids: Vec<WidgetId>,
}
impl Renderable for Parent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Parent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Parent"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.kids.iter().copied());
    }
}

fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}
fn tick(runtime: &mut Runtime) {
    let mut painter = make_painter();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

#[test]
fn a1_12_set_root_disposes_the_displaced_subtree() {
    on_main(|| {
        let mut runtime = Runtime::new(win(9412));

        // Root A = a parent with two children.
        let k1 = runtime.arena_mut().insert(Box::new(Leaf)).0;
        let k2 = runtime.arena_mut().insert(Box::new(Leaf)).0;
        let a = runtime
            .arena_mut()
            .insert(Box::new(Parent { kids: vec![k1, k2] }))
            .0;
        runtime.set_root(a);
        tick(&mut runtime);

        // Precondition: the whole A-subtree is resident.
        assert!(
            runtime.arena().get(a).is_some()
                && runtime.arena().get(k1).is_some()
                && runtime.arena().get(k2).is_some(),
            "precondition: root A and both children resident before the re-root"
        );
        let len_before = runtime.arena().len();

        // Swap in a fresh root B, then a frame so step-1 of tick drains the
        // deferred drop queue.
        let b = runtime.arena_mut().insert(Box::new(Leaf)).0;
        runtime.set_root(b);
        tick(&mut runtime);

        // BINDING (RED at HEAD): the displaced A-subtree must be gone.
        assert!(
            runtime.arena().get(a).is_none(),
            "A1-12 BINDING: set_root(b) left the displaced root A in the arena. set_root replaced \
             the root without disposing the previous subtree — its arena slots (and subscriptions \
             / dirty-sidecar entries) leaked. The fix queues A onto drop_queue so tick's step-1 \
             drain runs remove_widget_now over it."
        );
        assert!(
            runtime.arena().get(k1).is_none() && runtime.arena().get(k2).is_none(),
            "A1-12 BINDING: the displaced root's CHILDREN (k1/k2) leaked too — the whole subtree \
             must be disposed, not just the root slot"
        );
        assert!(
            runtime.arena().len() < len_before,
            "A1-12 BINDING: the arena did not shrink after the re-root (len {} not < {}). \
             Disposing A + k1 + k2 (3 slots) while adding only B (1 slot) must net-shrink the \
             arena; a leak leaves it the same size or larger",
            runtime.arena().len(),
            len_before
        );
        // B — the new root — survives.
        assert!(
            runtime.arena().get(b).is_some(),
            "the new root B must remain resident"
        );
    });
}
