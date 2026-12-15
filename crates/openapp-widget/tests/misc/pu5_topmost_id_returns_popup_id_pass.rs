//! **Popup-unification PU-5 — `trybuild` `pass` case: the topmost-id getter
//! returns the STACK-HANDLE type `PopupId`, round-trippable into the
//! stack-handle API.**
//!
//! INTENTIONAL RED on disk now (compile-RED). This `pass` case binds the
//! result of the REAL public getter to the REAL public stack-handle type —
//!
//! ```ignore
//! let id: Option<openapp_widget::PopupId> = runtime.popup_stack_topmost_id();
//! ```
//!
//! — and round-trips the unwrapped value straight back into the stack-handle
//! API `runtime.pop_popup(id.unwrap())` (which takes `PopupId`). Today
//! `Runtime::popup_stack_topmost_id` returns `Option<WidgetId>`
//! (`crates/openapp-widget/src/runtime.rs:2878`), and there is NO public
//! `WidgetId -> PopupId` path (`PopupId::from_widget_id` is `pub(crate)`; no
//! `From<WidgetId>` impl). So the `Option<PopupId>` binding above FAILS to
//! compile — `Some(WidgetId)` is not `Option<PopupId>` — `trybuild` reports
//! this `pass` case as a failure, and the harness `#[test]`
//! (`tests/ui_pu5_topmost_id_returns_popup_id_pass_red.rs`) is **RED**. That
//! is the intended state.
//!
//! **It greens ONLY when PU-5 flips the getter's REAL return type to
//! `Option<PopupId>` AND the value is round-trippable through the stack-handle
//! API.** `trybuild` `pass` cases are compiled AND RUN as isolated
//! subprocesses with their `assert!`s live, so this case does not green
//! merely because the type name appears in some signature — it greens only
//! when the getter genuinely returns the stack handle a mounted popup owns and
//! `pop_popup` accepts exactly that handle back (the pop returns `true`). This
//! is band-aid-immune because it drives the REAL public type (`PopupId`)
//! through the REAL public API (`popup_stack_topmost_id` -> `pop_popup`), not
//! source text.
//!
//! DO NOT make this compile by adding a public `WidgetId -> PopupId` shim
//! (e.g. a `From<WidgetId> for PopupId` or a `pub` forge). PU-5's contract is
//! that the GETTER returns the stack-handle type — leaking the arena key where
//! the popup-stack key belongs is the exact divergence PU-5 closes. A public
//! forge would let arbitrary `WidgetId`s masquerade as `PopupId`s and would be
//! a band-aid, not the conformance. DO NOT `#[ignore]` the harness or delete
//! this file: it is a TRACKED intentional RED.
//! Registry: docs/build/popup-unification/INDEX.md (RED-test registry, PU-5).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx,
    PaintCtx,
    Popup,
    PopupDismissReason,
    // The STACK-HANDLE type PU-5 conforms the getter to. Publicly exported at
    // the crate root (`pub use popup::…PopupId`); its inner `WidgetId` is
    // reachable only through the `pub` reader `PopupId::widget_id()` — there is
    // NO public `WidgetId -> PopupId` constructor, which is exactly why the
    // `Option<PopupId>` binding below cannot be satisfied against today's
    // `Option<WidgetId>` getter.
    PopupId,
    Renderable,
    Runtime,
    Widget,
};

// ── Leaf content for the popup body (canonical no-children shape). ──────────
struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ── A self-managing trigger that mounts a popup via the PRODUCTION route. ────
//
// On a primary `MouseDown` it flips its own `is_open` signal `true` (the
// `combobox.rs` idiom) and mounts a `Popup` through the real
// `EventCtx::mount_popup` queue — the runtime's `dispatch_event` drains that
// queue, minting a fresh popup widget in the arena and pushing the popup-stack
// entry. This is the exact production mount path (no test-only `__p4_3_*`
// hook), so the popup on the stack owns a genuine `PopupId` — the handle the
// conformed getter must return.
struct SelfManagedTrigger {
    popup_children: crate::popup_children::PopupChildren,
    is_open: Signal<bool>,
}
impl Renderable for SelfManagedTrigger {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SelfManagedTrigger {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_children.children(out);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.popup_children.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_children.contribution()
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_children.placement(own)
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.is_open.clone(), || Popup::new(EmptyLeaf)),
        );
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            self.is_open.set_if_changed(true);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "SelfManagedTrigger"
    }
}

const ROOT_SIZE: Size = Size {
    width: 200.0,
    height: 100.0,
};
const HIT: Point = Point::new(40.0, 30.0);

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn pu5_topmost_id_returns_popup_id_compiles_and_runs() {
    // A `trybuild` `pass` fixture runs as its own subprocess: `main()` is on
    // the process main thread and is the FIRST toucher of the signals runtime,
    // so `Runtime::new`'s main-thread affinity contract holds without a
    // singleton worker (the crate's ordinary integration tests need the worker
    // only because cargo runs each `#[test]` on a spawned OS thread).
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(0xB0_0005).expect("non-zero window id"),
    ));

    // Root the runtime on the self-managing trigger, lay it out.
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(SelfManagedTrigger {
        popup_children: Default::default(),
        is_open: Signal::<bool>::new(false),
    }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    runtime.layout(ROOT_SIZE);

    // OPEN via the PRODUCTION mount path: dispatch a MouseDown; the
    // `mount_popup` queue drains inside `dispatch_event`, minting a real popup
    // and pushing the popup-stack entry.
    let dispatched = runtime.dispatch_event(&{
        openapp_platform::input_recipe::MouseDown {
            pos: HIT,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            // Text-selection campaign added the AppKit-`clickCount`-mirroring
            // `click_count` field to `UiEvent::MouseDown`; a synthetic single
            // press uses `1` (the fresh-press sentinel — see the field's rustdoc
            // in openapp-platform `event.rs`). This fixture only needs a primary
            // press to route the mount; the count is irrelevant to PU-5.
            click_count: 1,
        }
        .build()
    });
    assert_eq!(
        dispatched,
        EventResult::Handled,
        "the trigger must claim the MouseDown and mount the popup"
    );
    runtime.layout(ROOT_SIZE);
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "a real popup is on the runtime overlay stack after the production mount"
    );

    // ── The PU-5 round-trip: getter -> stack handle -> dismiss_popup. ───────
    //
    // This binding is the compile-RED driver. TODAY the getter returns
    // `Option<WidgetId>`, so this line fails to compile (no public
    // `WidgetId -> PopupId` path); `trybuild` reports this `pass` case as a
    // failure and the harness `#[test]` is RED. It greens ONLY when PU-5 flips
    // the getter's REAL return type to `Option<PopupId>`.
    let id: Option<PopupId> = runtime.popup_stack_topmost_id();
    let id: PopupId = id.expect("a popup was just mounted, so the stack has a topmost id");

    // Round-trip the SAME stack handle straight back into the by-id teardown
    // API. `dismiss_popup` takes `PopupId` (popup-surface-tier migration — the
    // old bare `pop_popup` is now private find-bar plumbing; the public by-id
    // teardown supersedes it and still returns `true` on a successful pop);
    // feeding the getter's own return value in must tear the topmost entry down
    // and report success. If the getter leaked the arena key (`WidgetId`)
    // instead, this round-trip could not even be expressed at the type level —
    // which is precisely why the plain `Option<PopupId>` binding above is the
    // whole gate.
    let popped = runtime.dismiss_popup(id, PopupDismissReason::Programmatic);
    assert!(
        popped,
        "the stack handle the getter returned must round-trip into dismiss_popup \
         and tear down the topmost popup (the PU-5 stack-handle conformance)"
    );
    runtime.layout(ROOT_SIZE);
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "after popping the round-tripped handle the popup stack is empty"
    );

    // Sanity: the handle still names a real arena widget via its `pub`
    // reader (this is the ONLY legitimate `PopupId -> WidgetId` direction —
    // one-way, by design; the getter must NOT expose the reverse).
    let widget_id: WidgetId = id.widget_id();
    let _ = widget_id;
}
