//! Tear-off (WIDGETS.md §A.1.7) — widget-level BEHAVIORAL witnesses for the
//! `TabPanel` `.detachable(true)` semantics that sit UNDER the full-runtime
//! drag witness (`behav_tab_panel_tear_off_float.rs`): the MouseDown
//! header-arming state convention, the shared `perform_detach` mutation
//! (selection auto-move + `on_detach` + idempotence), the off-bar strip
//! discipline for detached headers, and the `DropTarget::can_accept`
//! tear-zone / panel-identity / armed-value gates.
//!
//! Idiom: the `behav_p62_tab_panel_closed_tab_selection.rs` harness — build
//! detached (`paint_build`), paint into the `MockPainter` (which
//! populates the paint-cached header rects + the tear frame cell), dispatch
//! real `UiEvent`s through a bare `EventCtx`, and read back through the
//! production accessors (`active_tab_index_for_test`,
//! `detached_values_for_test`, `armed_tear_value_for_test`) plus the typed
//! `DragSource`/`DropTarget` trait surface.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `handle` MouseDown tear-arm re-REDs the arming witnesses;
//! reverting `perform_detach`'s selection auto-move re-REDs the auto-move
//! witness; reverting the `can_accept` bar-band / token / `None`-value gates
//! re-REDs the gate witness; reverting the paint off-bar skip for detached
//! headers re-REDs the strip witness.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod tear_semantics {
    use std::cell::RefCell;
    use std::rc::Rc;

    use openapp_geo::Size;
    type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
    type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
    use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
    use openapp_signals::{EventSubscription, Signal, SignalScope};

    use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
    use openapp_widgets::{container, tab_panel, TabPanel, TabPosition};

    use crate::common::{on_main, paint_into_mock, MockPainter, PaintCall};

    /// The panel bounds the witnesses paint into (the p62 constant): wide
    /// enough that several `Top`-bar headers lay out side-by-side.
    const BOUNDS: Rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 400.0,
            height: 200.0,
        },
    };

    /// The bar thickness (WIDGETS.md §27 visual constant).
    const BAR: f32 = 32.0;

    /// Dispatch a synthetic event into a widget's `Widget::handle` via a
    /// bare `EventCtx` (the established crate idiom).
    fn dispatch<W: Widget>(
        scope: &SignalScope,
        w: &W,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let mut interception = InterceptionStack::default();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        w.handle(&mut ctx, e)
    }

    fn key_down(key: Key) -> UiEvent<openapp_geo::space::Committed> {
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    }

    /// Build a detachable 3-tab `Top` panel bound to `selected`, recording
    /// every `detached()` value into `spy`. Values are `usize` indices 0/1/2.
    fn three_tab_detachable(
        selected: Signal<usize>,
        spy: Rc<RefCell<Vec<usize>>>,
    ) -> (TabPanel<usize>, EventSubscription) {
        let tp = openapp_widget::build_arena::paint_build(|| {
            tab_panel(selected)
                .position(TabPosition::Top)
                .detachable(true)
                .tab(0_usize, "Alpha", container())
                .tab(1_usize, "Bravo", container())
                .tab(2_usize, "Charlie", container())
        });
        // Owner ruling #1: the detach is the `detached()` one-shot; the caller
        // binds the returned `EventSubscription` for the spy's lifetime.
        let sub = tp.detached().subscribe(move |v| spy.borrow_mut().push(*v));
        (tp, sub)
    }

    /// The spy's contents AFTER a flush — one-shots deliver in the flush's
    /// effect phase, not synchronously at the dispatch.
    fn spy_now(spy: &Rc<RefCell<Vec<usize>>>) -> Vec<usize> {
        openapp_signals::SignalRuntime::flush();
        spy.borrow().clone()
    }

    /// The label paragraphs drawn by a paint pass, in paint order.
    fn paragraphs(mock: &MockPainter) -> Vec<(Point, Size)> {
        mock.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((*origin, *intrinsic_size)),
                _ => None,
            })
            .collect()
    }

    /// A point just inside the `which`-th LIVE header (derived from the
    /// drawn label origin — labels paint at `header + TAB_H_PADDING`, so a
    /// point 1px up-left of the label origin is inside the header band).
    fn header_point(mock: &MockPainter, which: usize) -> Point {
        let labels = paragraphs(mock);
        let (origin, _) = labels
            .get(which)
            .copied()
            .expect("requested live header label must have painted");
        openapp_geo::space::Point::new(origin.x + 1.0, BAR * 0.5)
    }

    // ── MouseDown tear-arming (the DragSource state convention) ────────────

    #[test]
    fn mouse_down_on_live_header_arms_tear_cell_and_click_still_selects() {
        on_main(|| {
            let selected = Signal::new(0_usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _detached_sub) = three_tab_detachable(selected.clone(), Rc::clone(&spy));
            let tp = crate::common::strip_fixture::MountedStrip::new(tp);
            let mock = tp.paint(BOUNDS);

            // Press on tab 1's live header → the tear cell arms with its
            // value (what the drag payload snapshot would carry).
            let p1 = header_point(&mock, 1);
            let _ = tp.dispatch(&{
                let __w606_input_0 = p1;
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
                tp.inspect(|view| view.armed_tear_value_for_test()),
                Some(1_usize),
                "a live-header press must arm the tear cell with that tab's value"
            );

            // The matching release is still a plain click-select: the
            // selection moves to tab 1 AND the tear cell disarms.
            let _ = tp.dispatch(&{
                let __w606_input_0 = p1;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(selected.peek(), 1_usize, "click-select must still work");
            assert_eq!(
                tp.inspect(|view| view.armed_tear_value_for_test()),
                None,
                "MouseUp must disarm the tear cell (no stale armed value)"
            );

            // A press on the CONTENT region (below the bar) arms nothing.
            let _ = tp.dispatch(&{
                let __w606_input_0 = openapp_geo::space::Point::new(200.0, 150.0);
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
                tp.inspect(|view| view.armed_tear_value_for_test()),
                None,
                "a content-region press lands on no header — nothing arms"
            );
        });
    }

    #[test]
    fn mouse_down_arming_is_gated_on_detachable() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected = Signal::new(0_usize);
            let mut tp = openapp_widget::build_arena::paint_build(|| {
                tab_panel(selected)
                    .position(TabPosition::Top)
                    .tab(0_usize, "Alpha", container())
                    .tab(1_usize, "Bravo", container())
            });
            let _geometry_tp_0 = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            let _ = dispatch(&scope, &tp, &{
                let __w606_input_0 = header_point(&mock, 0);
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
                tp.armed_tear_value_for_test(),
                None,
                "a non-detachable panel must never arm the tear cell"
            );
            // And the typed allowance seam refuses drag origination outright.
            assert!(
                {
                    let mut arena = openapp_widget::WidgetArena::new();
                    let (id, _) = arena.insert_dyn(Box::new(tp));
                    !arena.has_drag_source(id)
                },
                "DragSource::drag_allowed must be false without .detachable(true)"
            );
            drop(scope);
        });
    }

    // ── The shared detach mutation ─────────────────────────────────────────

    #[test]
    fn detach_moves_selection_to_first_live_and_fires_on_detach() {
        on_main(|| {
            let _scope = SignalScope::new();
            let selected = Signal::new(0_usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _detached_sub) = three_tab_detachable(selected.clone(), Rc::clone(&spy));
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            tp.detach_for_test(0);

            assert_eq!(
                tp.detached_values_for_test(),
                vec![0_usize],
                "the torn value joins the detached set"
            );
            assert_eq!(
                selected.peek(),
                1_usize,
                "tearing the SELECTED tab auto-moves the selection to the \
                 first live tab"
            );
            assert_eq!(
                tp.active_tab_index_for_test(),
                Some(1),
                "the content pane resolves the first live tab (never blanks \
                 while a live tab remains)"
            );
            assert_eq!(spy_now(&spy), vec![0_usize], "`detached` fired once");
        });
    }

    #[test]
    fn detach_is_idempotent() {
        on_main(|| {
            let _scope = SignalScope::new();
            let selected = Signal::new(0_usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _detached_sub) = three_tab_detachable(selected, Rc::clone(&spy));
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            tp.detach_for_test(2);
            tp.detach_for_test(2);

            assert_eq!(
                tp.detached_values_for_test(),
                vec![2_usize],
                "a duplicate detach is a no-op (no double push)"
            );
            assert_eq!(
                spy_now(&spy),
                vec![2_usize],
                "`detached` fires once per genuine detach"
            );
        });
    }

    #[test]
    fn detach_last_live_tab_blanks_content_without_signal_write() {
        on_main(|| {
            let _scope = SignalScope::new();
            let selected = Signal::new(0_usize);
            let tp = openapp_widget::build_arena::paint_build(|| {
                tab_panel(selected.clone())
                    .detachable(true)
                    .tab(0_usize, "Only", container())
            });

            tp.detach_for_test(0);

            assert_eq!(tp.detached_values_for_test(), vec![0_usize]);
            assert_eq!(
                tp.active_tab_index_for_test(),
                None,
                "no live tab remains — the content pane shows the documented \
                 blank all-off-bar state"
            );
            assert_eq!(
                selected.peek(),
                0_usize,
                "with no live tab to move to, the bound value is left alone"
            );
        });
    }

    // ── Off-bar discipline: strip + selection paths skip detached tabs ─────

    #[test]
    fn detached_header_leaves_the_strip_and_selection_paths_skip_it() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected = Signal::new(0_usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _detached_sub) = three_tab_detachable(selected.clone(), Rc::clone(&spy));
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            let before = paragraphs(&paint_into_mock(&tp, BOUNDS));
            assert_eq!(before.len(), 3, "premise: three live labels paint");

            tp.detach_for_test(1);

            // The detached header leaves the strip (2 labels), and the float
            // chrome backdrop paints at the deterministic float rect
            // (frame 400×200 → inset 72,36, size 200×100).
            let mock = paint_into_mock(&tp, BOUNDS);
            assert_eq!(
                paragraphs(&mock).len(),
                2,
                "the detached tab's header must leave the strip"
            );
            let has_float_backdrop = mock.calls.iter().any(|c| match c {
                PaintCall::FillRect { rect, .. } => {
                    (rect.origin.x - 72.0).abs() < 0.5
                        && (rect.origin.y - 36.0).abs() < 0.5
                        && (rect.size.width - 200.0).abs() < 0.5
                        && (rect.size.height - 100.0).abs() < 0.5
                }
                _ => false,
            });
            assert!(
                has_float_backdrop,
                "the float chrome backdrop must fill the deterministic \
                 tear_float_rect for the torn tab"
            );

            // Selection paths treat the detached tab as off-bar: direct
            // select no-ops; arrow-nav and End skip over it.
            tp.select_for_test(1);
            assert_eq!(selected.peek(), 0_usize, "selecting a detached tab no-ops");
            tp.arrow_move_for_test(1);
            assert_eq!(
                selected.peek(),
                2_usize,
                "arrow-next must skip the detached middle tab"
            );
            let _ = dispatch(&scope, &tp, &key_down(Key::Home));
            assert_eq!(selected.peek(), 0_usize, "Home lands on the first live tab");
            let _ = dispatch(&scope, &tp, &key_down(Key::End));
            assert_eq!(selected.peek(), 2_usize, "End lands on the last live tab");
            drop(scope);
        });
    }

    // ── The typed DropTarget gates ─────────────────────────────────────────

    #[test]
    fn can_accept_gates_tear_zone_armed_value_and_panel_identity() {
        on_main(|| {
            let _scope = SignalScope::new();
            let selected_a = Signal::new(0_usize);
            let selected_b = Signal::new(0_usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut panel_a, _sub_a) = three_tab_detachable(selected_a, Rc::clone(&spy));
            let _panel_a_geo = crate::common::prepare_widget_geometry(&mut panel_a, BOUNDS);
            let (mut panel_b, _sub_b) = three_tab_detachable(selected_b, Rc::clone(&spy));
            let _panel_b_geo = crate::common::prepare_widget_geometry(&mut panel_b, BOUNDS);
            // Paint both so their tear frame cells hold the real geometry.
            let _ = paint_into_mock(&panel_a, BOUNDS);
            let _ = paint_into_mock(&panel_b, BOUNDS);

            let mut arena = openapp_widget::WidgetArena::new();
            let (aid, _) = arena.insert_dyn(Box::new(panel_a));
            let (bid, _) = arena.insert_dyn(Box::new(panel_b));
            let panel_a = (arena.get(aid).unwrap() as &dyn std::any::Any)
                .downcast_ref::<TabPanel<usize>>()
                .unwrap();
            let panel_b = (arena.get(bid).unwrap() as &dyn std::any::Any)
                .downcast_ref::<TabPanel<usize>>()
                .unwrap();
            let content = openapp_geo::space::Point::new(200.0, 150.0);
            let bar = openapp_geo::space::Point::new(200.0, 10.0);

            // Own armed payload over the content region → accepted.
            panel_a.arm_tear_for_test(0);
            let own = arena
                .drag_snapshot_for_test::<openapp_widgets::TabTearPayload<usize>>(
                    aid,
                    openapp_geo::space::Point::ZERO,
                )
                .unwrap();
            assert!(
                arena.can_accept_drop_target(aid, &own, content),
                "own armed payload over the tear zone must be accepted"
            );
            // …but over the bar band → rejected (not the tear zone).
            assert!(
                !arena.can_accept_drop_target(aid, &own, bar),
                "a bar-band release is not a tear"
            );

            // A FOREIGN panel's payload (same T, different token) → rejected.
            panel_b.arm_tear_for_test(1);
            let foreign = arena
                .drag_snapshot_for_test::<openapp_widgets::TabTearPayload<usize>>(
                    bid,
                    openapp_geo::space::Point::ZERO,
                )
                .unwrap();
            assert!(
                !arena.can_accept_drop_target(aid, &foreign, content),
                "a foreign panel's tear payload must be rejected (v0.1 scopes \
                 the tear channel per-panel; transfer is v0.2)"
            );

            // A header-miss (`value: None`) payload → rejected everywhere.
            panel_a.arm_tear_for_test(usize::MAX); // out of range ⇒ disarms
            let disarmed = arena
                .drag_snapshot_for_test::<openapp_widgets::TabTearPayload<usize>>(
                    aid,
                    openapp_geo::space::Point::ZERO,
                )
                .unwrap();
            assert!(disarmed.value.is_none(), "out-of-range arm disarms");
            assert!(
                !arena.can_accept_drop_target(aid, &disarmed, content),
                "a value-less (header-miss) payload must be rejected"
            );
        });
    }
}
