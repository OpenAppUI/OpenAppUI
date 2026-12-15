//! CARD REPRESS-ACTIVE (bug #8, MED) — band-aid-immune RED witness for the
//! re-press `:active` pseudo-bit leak + stale pointer-capture target in the T2
//! MouseDown-Left arm of `Runtime::dispatch_event_inner`.
//!
//! ════════════════════════════════════════════════════════════════════════════
//! THE BUG. The T2 MouseDown-Left arm (`runtime.rs` ~5149-5155) SETS
//! [`openapp_widget::pseudo::ACTIVE`] on the freshly hit-tested press target and
//! overwrites `mouse_down_target`, but it NEVER clears ACTIVE on the
//! PREVIOUSLY-tracked press target. The matching MouseUp arm (~5161-5167) only
//! clears ACTIVE on the CURRENT `mouse_down_target`. So:
//!
//!   MouseDown@A  → A.ACTIVE = 1, mouse_down_target = A
//!   MouseDown@B  → B.ACTIVE = 1, mouse_down_target = B   (A.ACTIVE STAYS 1 — leak)
//!   MouseUp @B   → B.ACTIVE = 0, mouse_down_target = None (A.ACTIVE STILL 1 — stuck)
//!
//! A's `:active` (stuck-depressed) bit is now leaked forever. The contract is
//! the HOVER enter/leave transition at `runtime.rs` ~4936-4951: when the tracked
//! target changes, the OLD target's bit is cleared before the NEW target's is set.
//!
//! Second defect (same arm): when a MouseDown resolves to NO widget (empty
//! space), the arm — being guarded by `if let Some(id) = target` — leaves
//! `mouse_down_target` UNCHANGED at the previous press target. That stale slot is
//! exactly what `pointer_capture_target` reads (`runtime.rs` ~5123-5130), so a
//! subsequent MouseMove/MouseUp is SPURIOUSLY captured to a widget that is no
//! longer pressed. The fix must ALWAYS overwrite `mouse_down_target` to
//! `Some(new)` or `None` (when the press hit nothing).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! WITNESS. A self-contained `Root` places two leaves A and B at KNOWN, disjoint
//! rects, with a large empty region below them (so a MouseDown can resolve to NO
//! widget). The real `Runtime::dispatch_event` is driven; assertions read the
//! production observables: the per-widget `pseudo_state_bits(id) & ACTIVE`, and —
//! for the pointer-capture target — the BEHAVIORAL routing of an in-flight
//! MouseMove (each leaf records into a shared log when its `handle` is reached,
//! so the leaf that appears in the captured dispatch path is observable).
//!
//! Tested to the hilt:
//!   • test 1  re-press A→B leaks A's ACTIVE (the headline) + B clears on MouseUp.
//!   • test 2  re-press on the SAME widget must NOT spuriously clear (dedup gate).
//!   • test 3  MouseDown on EMPTY space resets the press slot → no stale capture,
//!             and clears the prior press target's ACTIVE.
//!   • test 4  re-press composes with the existing FocusLost machinery without
//!             resurrecting the leaked A bit (FocusLost retires the whole press:
//!             PRESSED, the drag AND mouse ACTIVE — the release may go to
//!             another application).
//!   • test 5  proptest: across an arbitrary re-press chain over {A, B, empty},
//!             at most ONE widget is left ACTIVE and it is the LAST widget pressed
//!             (None if the last press hit empty space).
//!
//! Band-aid immunity. Every assertion reads a PRODUCTION observable through the
//! REAL dispatch entry (`Runtime::dispatch_event`). The capture-target check is
//! behavioral (routing of a real MouseMove), not a peek at a test-only field, so
//! a band-aid that fixes the ACTIVE bit but leaves the stale slot still REDs.
//!
//! AP#18 revert-replay: revert the T2 MouseDown-arm fix → the prev-target ACTIVE
//! clear vanishes (test 1 re-REDs) AND the unconditional `mouse_down_target`
//! overwrite vanishes (test 3 re-REDs).
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    pseudo, EventCtx, LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};
use proptest::prelude::*;

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire.

use openapp_test_worker::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 400.0,
};

// Two DISJOINT leaf rects, stacked vertically near the top. The lower half of
// the 400px-tall window (y > 220) is EMPTY — no widget there — so a MouseDown
// into that band resolves to NO widget (the stale-capture edge case).
const A_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 20.0),
    size: Size {
        width: 160.0,
        height: 80.0,
    },
};
const B_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 120.0),
    size: Size {
        width: 160.0,
        height: 80.0,
    },
};

// Native event probes in this identity, origin-zero root fixture.
fn center(r: openapp_geo::space::Rect<openapp_geo::space::Local>) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// A point OUTSIDE the root's bounds entirely — `hit_test` from the root returns
// an EMPTY path, so a MouseDown here resolves to NO widget (`target == None`).
// (The `Root` widget fills the whole VIEWPORT, so "empty space" must be off the
// root rectangle, not merely between the two leaves.)
fn empty_point() -> Point {
    openapp_geo::space::Point::new(VIEWPORT.width + 500.0, VIEWPORT.height + 500.0)
}

// ── A recording leaf — logs its label whenever its `handle` is reached, and
//    tags itself with a per-widget MOVE-recording flag so the dispatch path is
//    observable. Returns `Ignored` so the event keeps bubbling through the WHOLE
//    captured path (every widget on the path is recorded), which is exactly what
//    lets us observe which press target the runtime captured to. ───────────────

type MoveLog = Rc<RefCell<Vec<&'static str>>>;

struct Recorder {
    label: &'static str,
    moves: MoveLog,
}

impl Renderable for Recorder {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Recorder {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 160.0,
            height: 80.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::MouseMove { .. }) {
            self.moves.borrow_mut().push(self.label);
        }
        // Ignored → the dispatcher keeps walking the path (capture→target→bubble)
        // so the move reaches every widget on the CAPTURED path, not just a leaf.
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "Recorder"
    }
}

// ── Root that places its two Recorder children at A_RECT / B_RECT ─────────────

struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(
        children: Vec<(
            Box<dyn Widget>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )>,
    ) -> Self {
        let (inline, rects): (Vec<_>, Vec<_>) = children.into_iter().unzip();
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline,
            rects,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

// ── Mount + settle. Returns (runtime, painter, a_id, b_id, move_log). ─────────

fn mount() -> (Runtime, MockPainter, WidgetId, WidgetId, MoveLog) {
    let moves: MoveLog = Rc::new(RefCell::new(Vec::new()));
    let a = Recorder {
        label: "A",
        moves: Rc::clone(&moves),
    };
    let b = Recorder {
        label: "B",
        moves: Rc::clone(&moves),
    };
    let root = Root::new(vec![
        (Box::new(a) as Box<dyn Widget>, A_RECT),
        (Box::new(b) as Box<dyn Widget>, B_RECT),
    ]);

    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(81).expect("nz")));
    let (root_id, _) = rt.arena_mut().insert_dyn(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);

    let mut painter = MockPainter::new();
    // Settle the layout/paint so bounds are published.
    for _ in 0..2 {
        rt.tick(&[], VIEWPORT, &mut painter);
    }

    let mut child_ids: Vec<WidgetId> = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root present")
        .children(&mut child_ids);
    assert_eq!(child_ids.len(), 2, "root registered two leaves");
    let a_id = child_ids[0];
    let b_id = child_ids[1];

    // Sanity: the resolved bounds match the placements (load-bearing for the
    // press/release distinctness + the empty-space hit-miss below).
    let a_rect = rt.bounds_for_test_support().get(a_id).expect("A bounded");
    let b_rect = rt.bounds_for_test_support().get(b_id).expect("B bounded");
    let root_bounds = rt
        .bounds_for_test_support()
        .get(root_id)
        .expect("root bounded");
    assert_eq!(
        root_bounds.origin,
        openapp_geo::space::Point::ZERO,
        "fixture requires origin-zero root"
    );
    let placed =
        |local: openapp_geo::space::Rect<openapp_geo::space::Local>| openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                root_bounds.origin.x + local.origin.x,
                root_bounds.origin.y + local.origin.y,
            ),
            size: local.size,
        };
    assert_eq!(a_rect, placed(A_RECT), "leaf A placed at A_RECT");
    assert_eq!(b_rect, placed(B_RECT), "leaf B placed at B_RECT");

    (rt, painter, a_id, b_id, moves)
}

fn active(rt: &Runtime, id: WidgetId) -> openapp_widget::PseudoBits {
    rt.arena().pseudo_state_bits(id) & pseudo::ACTIVE
}

// ═════════════════════════════════════════════════════════════════════════════
//  TEST 1 — the headline: re-press A→B (no intervening MouseUp) must clear A's
//  ACTIVE on the second MouseDown; the trailing MouseUp@B clears B; both end 0.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn repress_a_then_b_clears_a_active() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, _painter, a_id, b_id, _moves) = mount();

            assert_eq!(active(&rt, a_id), 0, "pre: A clear");
            assert_eq!(active(&rt, b_id), 0, "pre: B clear");

            // (1) MouseDown@A → A active.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(A_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                active(&rt, a_id),
                pseudo::ACTIVE,
                "MouseDown@A must set A's ACTIVE bit"
            );

            // (2) MouseDown@B with NO intervening MouseUp. This is the repro: A's
            // ACTIVE must be CLEARED (it is no longer the press target) and B's set.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(B_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                active(&rt, a_id),
                0,
                "BUG #8 (re-press leak): MouseDown@B (with NO intervening MouseUp) \
                 MUST clear A's ACTIVE bit — A is no longer the press target. The T2 \
                 MouseDown-Left arm (runtime.rs ~5149) sets ACTIVE on the new target \
                 but never clears it on the PREVIOUS `mouse_down_target`, so A's \
                 `:active` bit leaks STUCK SET. FIX: mirror the HOVER enter/leave \
                 transition (runtime.rs ~4936-4951) — clear ACTIVE on the prev press \
                 target before setting it on the new one."
            );
            assert_eq!(
                active(&rt, b_id),
                pseudo::ACTIVE,
                "MouseDown@B must set B's ACTIVE bit"
            );

            // (3) MouseUp@B → B clears. A was already cleared at step 2.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(B_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(active(&rt, a_id), 0, "post: A ends clear (no leak)");
            assert_eq!(active(&rt, b_id), 0, "post: MouseUp@B clears B");
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  TEST 2 — re-press on the SAME widget must NOT spuriously clear (dedup gate):
//  MouseDown@A, MouseDown@A → A stays ACTIVE (the prev==new no-op path).
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn repress_same_widget_does_not_clear() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, _painter, a_id, b_id, _moves) = mount();

            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(A_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(active(&rt, a_id), pseudo::ACTIVE, "first press sets A");

            // Second press on the SAME widget (e.g. a fast double press). A must
            // stay ACTIVE — a fix that BLINDLY cleared the prev target would here
            // clear A (prev) then re-set A (new), a wasteful no-op churn; but more
            // importantly the bit must remain set the whole time.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(A_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                active(&rt, a_id),
                pseudo::ACTIVE,
                "re-press on the SAME widget A must leave A's ACTIVE bit SET — the \
                 prev-target clear must guard on `prev != new` (mirroring the HOVER \
                 transition's `prev != new_hover` gate), not blindly clear."
            );
            assert_eq!(active(&rt, b_id), 0, "B untouched throughout");

            // MouseUp@A clears it cleanly.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(A_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(active(&rt, a_id), 0, "MouseUp@A clears A");
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  TEST 3 — MouseDown on EMPTY space resets the press slot → no stale capture +
//  the prior press target's ACTIVE is cleared. The capture check is BEHAVIORAL:
//  an in-flight MouseMove must NOT route to A after the empty re-press.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn repress_on_empty_space_resets_capture_and_clears_active() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, _painter, a_id, _b_id, moves) = mount();

            // CONTROL — sanity that a plain MouseMove over B routes to B (proves
            // the routing observable is wired before we use its ABSENCE below).
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(B_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert!(
                moves.borrow().contains(&"B"),
                "setup sanity: a plain MouseMove over B must route to B"
            );

            // Press A → A active, capture = A.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(A_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(active(&rt, a_id), pseudo::ACTIVE, "press A");

            // Press EMPTY space (no widget). This MUST:
            //   (i)  clear A's ACTIVE (A is no longer pressed), and
            //   (ii) reset `mouse_down_target` to None (the press hit nothing) so
            //        the subsequent MouseMove is NOT spuriously captured to A.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = empty_point();
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                active(&rt, a_id),
                0,
                "MouseDown on empty space must clear A's ACTIVE (A is no longer the \
                 press target)."
            );

            // BEHAVIORAL capture check. Move the pointer over B. If the slot is
            // STALE-bound to A, pointer capture routes this move through A's chain
            // and A records it; with the slot correctly reset to None, the move
            // hit-tests fresh and lands on B (whose center it is over).
            moves.borrow_mut().clear();
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(B_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            let log = moves.borrow().clone();
            assert!(
                !log.contains(&"A"),
                "BUG #8 (stale pointer-capture): after a MouseDown on EMPTY space the \
                 press slot `mouse_down_target` must be reset to None, but the T2 \
                 MouseDown arm (runtime.rs ~5149) only overwrites it inside \
                 `if let Some(id) = target`, so an empty-space press leaves the slot \
                 STALE at A. A subsequent MouseMove is then SPURIOUSLY captured to A \
                 (it routed to A's chain — recorded labels were {log:?}). FIX: ALWAYS \
                 overwrite `mouse_down_target` (Some(new) or None when the press hit \
                 no widget)."
            );
            assert!(
                log.contains(&"B"),
                "with the slot correctly reset, the MouseMove over B must hit-test \
                 fresh and route to B (recorded labels were {log:?})."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  TEST 4 — re-press composes with the existing FocusLost machinery WITHOUT
//  resurrecting the leaked A bit. The contract (RC review 2026-10-29,
//  `Runtime::cancel_pointer_interaction`): a window blur may send the eventual
//  MouseUp to another application, so `FocusLost` retires the WHOLE press —
//  the keyboard `PRESSED` bit, an in-flight drag, the capture AND the mouse
//  `:active` bit. So after A→B re-press + FocusLost: A stays cleared (the fix),
//  B is released too, and a late MouseUp@B is a no-op. A regression that
//  re-leaked A on FocusLost (or that the re-press never cleared A) goes RED here.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn repress_then_focus_lost_does_not_resurrect_leak() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, _painter, a_id, b_id, _moves) = mount();

            // A→B re-press (no MouseUp). A must already be cleared; B active.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(A_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(B_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(active(&rt, a_id), 0, "A cleared by the re-press");
            assert_eq!(active(&rt, b_id), pseudo::ACTIVE, "B active");

            // Window focus lost mid-press. FocusLost retires the whole press —
            // B's ACTIVE goes too — and (critically) must not resurrect A's
            // cleared bit.
            let _ = rt.dispatch_event(&UiEvent::FocusLost);
            assert_eq!(
                active(&rt, a_id),
                0,
                "after re-press + FocusLost, A must NOT carry a (re)leaked ACTIVE bit"
            );
            assert_eq!(
                active(&rt, b_id),
                0,
                "FocusLost retires the press: the release may go to another \
                 application, so B's mouse ACTIVE is cleared with the capture"
            );

            // A late MouseUp@B after the blur is a no-op: nothing is pressed.
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = center(B_RECT);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(active(&rt, a_id), 0, "A still clear");
            assert_eq!(
                active(&rt, b_id),
                0,
                "B stays released after the late MouseUp"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  TEST 5 — proptest: across an arbitrary re-press chain over {A, B, empty}, at
//  most ONE widget is left ACTIVE, and it is the LAST press target (None if the
//  last press hit empty space). This is the invariant the fix must establish for
//  every sequencing, not just the single repro.
// ═════════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Copy)]
enum Press {
    A,
    B,
    Empty,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    #[test]
    fn repress_chain_leaves_at_most_last_target_active(
        seq in proptest::collection::vec(
            prop_oneof![Just(Press::A), Just(Press::B), Just(Press::Empty)],
            1..8usize,
        )
    ) {
        // Each property case runs on the pinned main worker (single Runtime).
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let (mut rt, _painter, a_id, b_id, _moves) = mount();

                let mut last: Option<&'static str> = None;
                for p in &seq {
                    let pos = match p {
                        Press::A => center(A_RECT),
                        Press::B => center(B_RECT),
                        Press::Empty => empty_point(),
                    };
                    let _ = rt.dispatch_event(&{

    openapp_platform::input_recipe::MouseDown { pos, button: MouseButton::Left, modifiers: Modifiers::NONE, click_count: 1, }.build()
});
                    last = match p {
                        Press::A => Some("A"),
                        Press::B => Some("B"),
                        Press::Empty => None,
                    };
                }

                let a_on = active(&rt, a_id) != 0;
                let b_on = active(&rt, b_id) != 0;

                // At most one ACTIVE at a time (no two press targets depressed).
                prop_assert!(
                    !(a_on && b_on),
                    "re-press chain {seq:?} left BOTH A and B ACTIVE — a re-press \
                     must clear the previous press target's ACTIVE bit"
                );
                // The ACTIVE widget (if any) is exactly the LAST press target.
                match last {
                    Some("A") => {
                        prop_assert!(a_on && !b_on, "last press A → only A active (seq {seq:?})");
                    }
                    Some("B") => {
                        prop_assert!(b_on && !a_on, "last press B → only B active (seq {seq:?})");
                    }
                    _ => {
                        prop_assert!(
                            !a_on && !b_on,
                            "last press hit EMPTY space → NO widget active (seq {seq:?})"
                        );
                    }
                }
                Ok(())
            })
        })?;
    }
}
