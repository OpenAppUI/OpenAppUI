//! PLAN §8.4 #20 — `ModalDialog` nested-stacking dismissal routes
//! to the topmost dialog (not below).
//!
//! Per `docs/build/phase3/p3-12-dialog-formdialog-family.md` §"Test #20".
//!
//! Setup: a background widget + ModalDialog A mounted; ModalDialog B
//! mounted on top of A (both with `dismiss_on_outside_click = true`
//! and `dismiss_on_escape = true`). Three sub-cases verify the
//! PLAN-line-1194 contract:
//!
//! 1. **Esc dismisses B not A** — Esc routes to the topmost dialog (B);
//!    A stays open.
//! 2. **Outside B but inside A dismisses B** — a MouseDown at a point
//!    inside A's rect but outside B's rect dismisses B (not A).
//! 3. **Outside both dismisses B then A across two events** — only
//!    the topmost dismisses per event tick.
//!
//! **Mutation target.** Revert the `dialog_stack.last()` routing in
//! the Esc handler (e.g., make it dismiss EVERY entry in one event);
//! this test MUST fail because sub-case 1 expects A to stay open
//! after a single Esc.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventResult, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{modal_dialog, ModalDialog};
use openapp_widgets_testkit::{count_falling_edges, FallingEdges};

// ─── Singleton main-thread worker ──────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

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

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// Dialog A spans a large central rect; Dialog B is centered inside A.
const A_RECT: Rect = Rect {
    origin: Point::new(100.0, 100.0),
    size: Size {
        width: 400.0,
        height: 300.0,
    },
};
const B_RECT: Rect = Rect {
    origin: Point::new(200.0, 175.0),
    size: Size {
        width: 200.0,
        height: 150.0,
    },
};

/// Build a nested-stacked rig: Dialog A mounted, then Dialog B mounted
/// on top.
struct NestedRig {
    runtime: Runtime,
    modal_a: ModalDialog,
    modal_b: ModalDialog,
    a_anchor_id: WidgetId,
    b_anchor_id: WidgetId,
    visible_a: Signal<bool>,
    visible_b: Signal<bool>,
    /// Owner ruling #1: each dialog's close notification is its `visible`
    /// Signal's falling edge.
    dismiss_a: FallingEdges,
    dismiss_b: FallingEdges,
}

fn build_nested_rig() -> NestedRig {
    let mut runtime = fresh_runtime();
    let (visible_a, visible_b) =
        runtime.scope_run(|| (Signal::<bool>::new(true), Signal::<bool>::new(true)));

    let (a_anchor_id, _) = runtime.insert_dyn_scoped(Box::new(EmptyLeaf) as Box<dyn Widget>);
    let (b_anchor_id, _) = runtime.insert_dyn_scoped(Box::new(EmptyLeaf) as Box<dyn Widget>);
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let dismiss_a = count_falling_edges(&visible_a);
    let dismiss_b = count_falling_edges(&visible_b);

    let modal_a: ModalDialog = runtime.scope_run(|| {
        modal_dialog(visible_a.clone(), EmptyLeaf)
            .dismiss_on_escape(true)
            .dismiss_on_outside_click(true)
    });

    let modal_b: ModalDialog = runtime.scope_run(|| {
        modal_dialog(visible_b.clone(), EmptyLeaf)
            .dismiss_on_escape(true)
            .dismiss_on_outside_click(true)
    });

    // Mount A then B (B is topmost).
    modal_a.__p3_12_mount(&mut runtime, a_anchor_id);
    modal_a.__p3_12_set_content_bounds(&runtime, A_RECT);
    modal_b.__p3_12_mount(&mut runtime, b_anchor_id);
    modal_b.__p3_12_set_content_bounds(&runtime, B_RECT);

    NestedRig {
        runtime,
        modal_a,
        modal_b,
        a_anchor_id,
        b_anchor_id,
        visible_a,
        visible_b,
        dismiss_a,
        dismiss_b,
    }
}

// ─── Sub-case 1: Esc dismisses B not A ─────────────────────────────────

fn check_esc_dismisses_b_not_a() {
    let mut rig = build_nested_rig();

    // Pre-state.
    assert!(rig.visible_a.peek(), "pre-state: visible_a == true");
    assert!(rig.visible_b.peek(), "pre-state: visible_b == true");
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        2,
        "pre-state: dialog stack has [A, B]"
    );
    assert_eq!(
        rig.runtime.focus().scope_stack_depth(),
        2,
        "pre-state: focus scope stack has [A, B]"
    );

    // Verify the topmost is B's anchor.
    assert_eq!(
        rig.runtime.dialog_stack_topmost_id(),
        Some(rig.b_anchor_id),
        "pre-state: topmost dialog is B"
    );

    // Dispatch Esc.
    let result = rig.runtime.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build()
    });
    assert_eq!(result, EventResult::Handled);

    // Post-state: B dismissed (visible_b fell once); A still open
    // (visible_a = true, no falling edge).
    assert!(
        !rig.visible_b.peek(),
        "post-Esc: visible_b flipped to false (B dismissed)"
    );
    assert!(
        rig.visible_a.peek(),
        "post-Esc: visible_a stays true (A not dismissed)"
    );
    assert_eq!(
        rig.dismiss_b.get(),
        1,
        "post-Esc: B's `visible` fell exactly once"
    );
    assert_eq!(rig.dismiss_a.get(), 0, "post-Esc: A's `visible` never fell");

    // Simulate next-frame observation: B unmounts (pop scope + dialog).
    rig.modal_b.__p3_12_unmount(&mut rig.runtime);
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        1,
        "post-B-unmount: dialog stack has [A] only"
    );
    assert_eq!(
        rig.runtime.dialog_stack_topmost_id(),
        Some(rig.a_anchor_id),
        "post-B-unmount: topmost is now A"
    );

    // Cleanup for next test.
    rig.modal_a.__p3_12_unmount(&mut rig.runtime);
}

// ─── Sub-case 2: outside B but inside A dismisses B ────────────────────

fn check_outside_b_inside_a_dismisses_b() {
    let mut rig = build_nested_rig();

    // A point inside A but outside B.
    let p = Point::new(A_RECT.origin.x + 10.0, A_RECT.origin.y + 10.0);
    // Pre-condition sanity: p inside A, outside B.
    assert!(
        p.x >= A_RECT.origin.x && p.x < A_RECT.origin.x + A_RECT.size.width,
        "test setup: p inside A on x-axis"
    );
    assert!(
        p.x < B_RECT.origin.x || p.x >= B_RECT.origin.x + B_RECT.size.width,
        "test setup: p outside B on x-axis"
    );

    let result = rig.runtime.dispatch_event(&{
        let __w606_input_0 = p;
        let pos: Point = __w606_input_0;

        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    assert_eq!(result, EventResult::Handled);

    assert!(!rig.visible_b.peek(), "post-click: B dismissed");
    assert!(rig.visible_a.peek(), "post-click: A still open");
    assert_eq!(rig.dismiss_b.get(), 1);
    assert_eq!(rig.dismiss_a.get(), 0);

    rig.modal_b.__p3_12_unmount(&mut rig.runtime);
    rig.modal_a.__p3_12_unmount(&mut rig.runtime);
}

// ─── Sub-case 3: outside both — only topmost dismisses per event ───────

fn check_outside_both_dismisses_topmost_per_event() {
    let mut rig = build_nested_rig();

    // A point outside both A and B (top-left corner of window).
    let p = Point::new(10.0, 10.0);
    assert!(
        p.x < A_RECT.origin.x || p.y < A_RECT.origin.y,
        "test setup: p outside A"
    );

    // First click: dismisses B (topmost). A stays open.
    rig.runtime.dispatch_event(&{
        let __w606_input_0 = p;
        let pos: Point = __w606_input_0;

        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    assert!(!rig.visible_b.peek(), "after 1st click: B dismissed");
    assert!(rig.visible_a.peek(), "after 1st click: A still open");
    assert_eq!(rig.dismiss_b.get(), 1);
    assert_eq!(rig.dismiss_a.get(), 0);

    // Unmount B to simulate the next-frame observation.
    rig.modal_b.__p3_12_unmount(&mut rig.runtime);
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        1,
        "post-B-unmount: dialog stack has [A] only"
    );

    // Second click at the same outside-both point: dismisses A.
    rig.runtime.dispatch_event(&{
        let __w606_input_0 = p;
        let pos: Point = __w606_input_0;

        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    assert!(!rig.visible_a.peek(), "after 2nd click: A dismissed");
    assert_eq!(rig.dismiss_a.get(), 1);
    assert_eq!(
        rig.dismiss_b.get(),
        1,
        "B's count unchanged from sub-case-1 first click"
    );

    rig.modal_a.__p3_12_unmount(&mut rig.runtime);
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        0,
        "after both unmounts: dialog stack empty"
    );
    assert_eq!(
        rig.runtime.focus().scope_stack_depth(),
        0,
        "after both unmounts: focus scope stack empty"
    );
}

// ─── Composite test ────────────────────────────────────────────────────

#[test]
fn seam_modal_dialog_nested_stacking_esc_and_outside_click_route_to_topmost() {
    on_main(|| {
        check_esc_dismisses_b_not_a();
        check_outside_b_inside_a_dismisses_b();
        check_outside_both_dismisses_topmost_per_event();
    });
}
