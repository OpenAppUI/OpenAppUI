//! A dismissed popup must WAKE its window so the vacated pixels repaint.
//!
//! `Runtime::dismiss_popup` (reached by every generic dismissal route — the
//! outside-click arm, the Escape arm, the programmatic `dismiss_topmost_popup`
//! funnel, and the self-managed reconcile) removes the stack entry and queues
//! the popup subtree for the deferred drop-drain at the top of the next tick.
//! But a frame only happens when something asks for one: live, the platform
//! requests a redraw iff `Runtime::needs_redraw()` (dirty widgets / animations
//! / caret) or a subscribed signal write says the window owes a paint.
//!
//! Pre-fix, teardown marked NOTHING dirty. A trigger whose paint does not
//! subscribe to an open-state signal (the support-desk account chip; any
//! custom `mount_popup` caller whose chrome does not change with the menu)
//! therefore dismissed the popup in runtime state while the window kept
//! showing the previous frame — the menu looked stuck open, and the next
//! click on the trigger mounted a fresh popup in the same place, so it looked
//! like it NEVER closed. The headless harness never showed it because it
//! paints every tick unconditionally.
//!
//! The witness pins the wake predicate, not the pixels: after a mount + a
//! settled tick (`needs_redraw()` false — the baseline is asserted, so the
//! post-dismiss assertion is not vacuous), each dismissal route must leave
//! `needs_redraw()` TRUE before any tick runs.
//!
//! AP#18 revert-replay: dropping the paint-dirty mark from `dismiss_popup`
//! turns every arm RED again — nothing else on these paths touches the dirty
//! bits (the popup body is an inert leaf, no signal is written, no focus
//! changes hands).
//!
//! DO NOT delete, #[ignore], or weaken this test.

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::{PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker (mirror of popup_anchor_and_dismiss.rs) ──

use openapp_test_worker::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

/// An inert leaf: paints nothing, reads no signal, so NOTHING on the
/// dismissal path can dirty the arena except the teardown itself.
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
        let m = COUNTER.get_or_init(|| Mutex::new(7301));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

const POPUP_CONTENT_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

/// Mount an inert popup and settle the frame so the ONLY thing that can
/// dirty the arena afterwards is the dismissal under test. Returns the
/// runtime with `needs_redraw() == false` (asserted — the baseline is
/// load-bearing, a vacuous post-condition would prove nothing).
fn mounted_and_settled(dismiss_on_outside_click: bool, dismiss_on_escape: bool) -> Runtime {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let popup: Popup = Popup::new(EmptyLeaf)
        .dismiss_on_outside_click(dismiss_on_outside_click)
        .dismiss_on_escape(dismiss_on_escape);
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

    // The mount marks the popup paint-dirty (push_popup step 7); a settled
    // tick paints it and clears the bit.
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
    runtime.tick(&[], VIEWPORT, &mut painter);
    assert!(
        !runtime.needs_redraw(),
        "BASELINE: a mounted popup must be settled (no dirty widgets) before \
         the dismissal under test, or the post-dismiss assertion is vacuous"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "BASELINE: exactly the popup under test is mounted"
    );
    runtime
}

/// (1) Outside-click dismissal owes a frame.
fn outside_click_dismiss_wakes() {
    let mut runtime = mounted_and_settled(true, false);
    let outside = openapp_platform::input_recipe::MouseDown {
        pos: Point::new(50.0, 50.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = runtime.dispatch_event(&outside);
    assert_eq!(result, EventResult::Handled, "outside-click is consumed");
    assert_eq!(runtime.popup_stack_depth(), 0, "the popup was dismissed");
    assert!(
        runtime.needs_redraw(),
        "an outside-click dismissal MUST leave the window owing a repaint — \
         otherwise the live platform never requests a frame, the dismissed \
         menu stays painted, and the trigger's next click mounts a fresh one \
         in the same place (the 'menu never closes' report)"
    );
}

/// (2) Escape dismissal owes a frame.
fn escape_dismiss_wakes() {
    let mut runtime = mounted_and_settled(false, true);
    let esc = openapp_platform::input_recipe::KeyDown {
        key: Key::Escape,
        modifiers: Modifiers::default(),
        repeat: false,
    }
    .build();
    let result = runtime.dispatch_event(&esc);
    assert_eq!(result, EventResult::Handled, "Escape is consumed");
    assert_eq!(runtime.popup_stack_depth(), 0, "the popup was dismissed");
    assert!(
        runtime.needs_redraw(),
        "an Escape dismissal MUST leave the window owing a repaint"
    );
}

/// (3) The programmatic funnel owes a frame (this is also the route the
/// self-managed reconcile and the anchor-unmount reconcile take, via
/// `dismiss_popup`).
fn programmatic_dismiss_wakes() {
    let mut runtime = mounted_and_settled(false, false);
    let dismissed = runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic);
    assert!(dismissed, "dismiss_topmost_popup pops the topmost popup");
    assert_eq!(runtime.popup_stack_depth(), 0, "the popup was dismissed");
    assert!(
        runtime.needs_redraw(),
        "a programmatic dismissal MUST leave the window owing a repaint"
    );
}

/// Non-vacuity for the pixels: once the owed frame runs, the popup widget is
/// gone from the arena (the deferred drop-drain ran), so the frame that the
/// wake schedules is the one that erases it.
fn owed_frame_reclaims_the_popup() {
    let mut runtime = mounted_and_settled(true, false);
    let mounted = runtime.mounted_popup_ids();
    assert_eq!(mounted.len(), 1);
    let popup_widget = mounted[0];
    let outside = openapp_platform::input_recipe::MouseDown {
        pos: Point::new(50.0, 50.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let _ = runtime.dispatch_event(&outside);
    assert!(runtime.needs_redraw(), "the dismissal owes a frame");
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
    assert!(
        runtime.arena().get(popup_widget).is_none(),
        "the owed frame's drop-drain reclaims the dismissed popup subtree"
    );
    assert!(
        !runtime.needs_redraw(),
        "and the frame settles — the wake is one-shot, not a spin"
    );
}

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=behavioral; mechanism=Runtime::dismiss_popup paint-dirty mark → Runtime::needs_redraw → platform request_redraw across outside-click + Esc + programmatic dismissal paths
#[test]
fn behav_popup_dismiss_leaves_window_owing_a_repaint_on_every_route() {
    on_main(|| {
        outside_click_dismiss_wakes();
        escape_dismiss_wakes();
        programmatic_dismiss_wakes();
        owed_frame_reclaims_the_popup();
    });
}
