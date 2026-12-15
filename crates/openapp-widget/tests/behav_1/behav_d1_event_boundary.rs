//! **D1 (owner design, option D) — the event boundary + revision-gated
//! geometry.**
//!
//! Two behaviours the option-D dispatch design owns, neither expressible by the
//! three ARCH §4.2 contract witnesses (`behav_adv_c1` / `runtime_observe_next_frame`
//! / `behav_b1`), which pin only the DEFERRAL of a handler's writes:
//!
//! 1. **Same-batch realization.** A press whose handler opens a `popup_when`
//!    popup, followed by a release dispatched in the SAME batch with NO tick
//!    between them. The popup is NOT mounted when the press's `dispatch_event`
//!    returns (the write was only queued). The release's own event boundary —
//!    "a boundary is also a flush boundary when work is pending" — flushes the
//!    queued `open`, lays out, and COMMITS the deferred popup mount, so the
//!    release hit-tests the freshly-mounted popup instead of clicking through
//!    to the widget underneath.
//!
//! 2. **A no-op event costs no flush and no walk.** An event that arrives
//!    against a settled graph over an unchanged tree runs neither the
//!    window-attributed boundary flush (no pending reactive work) nor a
//!    geometry tree-walk (the revision gate matches). Observed through the
//!    runtime's own trace counters, never through wall-clock timing.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{popup_when, EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ─── main-thread worker (the signals runtime is main-thread-pinned) ────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xD1_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn center() -> Point {
    Point::new(SIZE.width * 0.5, SIZE.height * 0.5)
}

// ─── widgets ────────────────────────────────────────────────────────────────

/// A viewport-filling leaf whose FIRST `MouseDown` handler opens a foreign
/// popup. It counts every `MouseDown` it receives — the click-through probe:
/// once the popup is mounted over it, a subsequent press must NOT reach it.
struct PressTarget {
    open: Signal<bool>,
    downs: Rc<Cell<u32>>,
}
impl Renderable for PressTarget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PressTarget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = e {
            self.downs.set(self.downs.get() + 1);
            // Queue the foreign popup open — deferred per ARCH §4.2.
            self.open.set(true);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "PressTarget"
    }
}

/// Viewport-covering popup content that records a press landing on it.
struct Overlay {
    hit: Rc<Cell<bool>>,
}
impl Renderable for Overlay {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Overlay {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(SIZE))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = e {
            self.hit.set(true);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "D1Overlay"
    }
}

/// A viewport-filling leaf with no reactive behaviour that DOES publish
/// interaction geometry (`wants_geometry`), so the runtime's prepared-geometry
/// set is non-empty — the settled tree the no-op-event witness gates against.
struct Inert;
impl Renderable for Inert {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Inert {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn type_name(&self) -> &'static str {
        "Inert"
    }
}

/// Minimal multi-child structural container that parents each child in the
/// arena (mirrors the real container child-registration discipline).
struct Container {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for Container {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Container {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
    fn type_name(&self) -> &'static str {
        "Container"
    }
}

fn build(children: Vec<Box<dyn Widget>>) -> Runtime {
    let mut runtime = fresh_runtime();
    let container = Container {
        inline: Some(children),
        ids: Vec::new(),
    };
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(container));
    runtime.set_root(root_id);
    runtime.layout(SIZE);
    runtime
}

// ═══════════════════════════════════════════════════════════════════════════
// Witness 1 — same-batch realization.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn press_opened_popup_is_realized_by_the_next_press_boundary_in_the_same_batch() {
    on_main(|| {
        let open = Signal::new(false);
        let target_downs = Rc::new(Cell::new(0u32));
        let popup_hit = Rc::new(Cell::new(false));

        let target_downs_c = Rc::clone(&target_downs);
        let popup_hit_c = Rc::clone(&popup_hit);
        let open_for_popup = open.clone();
        let mut runtime = build(vec![
            Box::new(PressTarget {
                open: open.clone(),
                downs: target_downs_c,
            }),
            Box::new(popup_when(open_for_popup, move || Overlay {
                hit: Rc::clone(&popup_hit_c),
            })),
        ]);

        // ── PRESS 1. Its handler queues `open.set(true)` — deferred. ──
        let r = runtime.dispatch_event(&{
            let __w606_input_0 = center();
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "the press target claimed the down");
        assert_eq!(target_downs.get(), 1, "the first press reached the target");
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "the open write is deferred: no popup is mounted when the press's \
             dispatch_event returns (ARCH §4.2 — the write was only queued)"
        );

        // ── PRESS 2, dispatched in the SAME batch — NO tick/frame between. Its
        //    event boundary sees the queued `open` as pending reactive work,
        //    runs the window-attributed flush + layout, and COMMITS the deferred
        //    popup mount BEFORE this press is routed — so this press hit-tests
        //    the freshly-mounted popup, not the widget underneath it. ──
        let flushes_before = runtime.boundary_flush_count_for_test();
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = center();
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        assert!(
            runtime.boundary_flush_count_for_test() > flushes_before,
            "the second press's event boundary ran the window-attributed flush \
             (the queued `open` from press 1 was pending reactive work)"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "the event boundary realized the deferred popup IN THE SAME BATCH — \
             mounted by press 2's flush+layout, with no tick between the presses"
        );
        assert!(
            popup_hit.get(),
            "press 2 hit-tested the freshly-mounted popup (topmost at the point)"
        );
        assert_eq!(
            target_downs.get(),
            1,
            "no click-through: with the popup mounted over it, press 2 did NOT \
             reach the widget underneath — it stayed at one press"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Witness 2 — a no-op event costs no flush and no walk.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn event_with_no_pending_work_costs_no_flush_and_no_geometry_walk() {
    on_main(|| {
        let mut runtime = build(vec![Box::new(Inert)]);
        // Settle: a second layout drives the geometry gate to its fixpoint so
        // the tree is provably unchanged for the no-op event below.
        SignalRuntime::flush();
        runtime.layout(SIZE);

        let walks_before = runtime.geometry_walk_count_for_test();
        let flushes_before = runtime.boundary_flush_count_for_test();
        assert!(
            walks_before >= 1,
            "control: the initial layout ran at least one real geometry walk \
             (so the gate is not merely stuck at zero)"
        );

        // A KeyDown with nothing focused, over an unchanged tree: no handler
        // runs, no signal is written, no pseudo-state flips, the pointer has no
        // position to reconcile. Nothing that feeds geometry moved.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("x".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );

        assert_eq!(
            runtime.boundary_flush_count_for_test(),
            flushes_before,
            "no pending reactive work ⇒ the event boundary ran NO flush (O(1) no-op)"
        );
        assert_eq!(
            runtime.geometry_walk_count_for_test(),
            walks_before,
            "the revision gate matched ⇒ prepare_geometry skipped the tree walk \
             entirely (an unchanged tree costs nothing)"
        );

        // Control: a MouseMove flips the hovered path's HOVER pseudo-state,
        // which bumps a genuine geometry input, so the gate no longer matches
        // and a walk DOES run — proving the gate is not inert.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = center();
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert!(
            runtime.geometry_walk_count_for_test() > walks_before,
            "control: a state-changing event (HOVER pseudo flip) bumps a geometry \
             input, so the gate misses and a real walk runs"
        );
    });
}
