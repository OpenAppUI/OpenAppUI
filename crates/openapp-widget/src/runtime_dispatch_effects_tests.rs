//! Behavioral matrix over real runtime delivery paths, before shared completion.
use super::tests_support::on_main;
use super::*;
use crate::{Renderable, Widget};
use openapp_geo::space::{Local, Rect as SpaceRect};

#[derive(Clone, Copy)]
enum Route {
    Generic,
    Popup,
    Drag,
    Native,
    Notification,
}
#[derive(Clone, Copy)]
enum Effect {
    Focus,
    Release,
    Caret,
    Selection,
    Content,
    Popup,
}
type Action = Rc<dyn Fn(&mut EventCtx<'_>)>;
struct Probe(Action);
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(
            event,
            UiEvent::TextInput { .. } | UiEvent::InternalDragOver { .. }
        ) {
            (self.0)(ctx);
        }
        EventResult::Handled
    }
}
struct FocusProbe(Action);
impl Renderable for FocusProbe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusProbe {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::FocusGained | UiEvent::FocusLost) {
            (self.0)(ctx);
        }
        EventResult::Handled
    }
}

fn emit(ctx: &mut EventCtx<'_>, effect: Effect, target: WidgetId) {
    match effect {
        Effect::Focus => ctx.request_focus(crate::WidgetHandle::<dyn Widget>::from_id(target)),
        Effect::Release => ctx.release_focus(),
        Effect::Caret => ctx.damage_caret(),
        Effect::Selection => ctx.damage_selection(),
        Effect::Content => ctx.damage_rect(SpaceRect::<Local>::new(3.0, 4.0, 5.0, 6.0)),
        Effect::Popup => ctx.present_context_popup(crate::ContextPopup::new(
            openapp_geo::Point::new(30.0, 40.0),
            |_| Probe(Rc::new(|_| {})),
        )),
    }
}
fn matrix(route: Route, effect: Effect) {
    on_main(move || {
        let mut rt = Runtime::new(WindowId::MAIN);
        let (other, _) = rt.arena_mut().insert_dyn(Box::new(Probe(Rc::new(|_| {}))));
        let action: Action = Rc::new(move |ctx| emit(ctx, effect, other));
        let receiver: Box<dyn Widget> = if matches!(route, Route::Notification) {
            Box::new(FocusProbe(action.clone()))
        } else {
            Box::new(Probe(action.clone()))
        };
        let (root, _) = rt.arena_mut().insert_dyn(receiver);
        rt.set_root(root);
        rt.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        rt.bounds
            .insert(other, CommittedRect::new(50.0, 0.0, 100.0, 50.0));
        let visible = rt.scope_run(|| openapp_signals::Signal::new(false));
        rt.arena.borrow().register_caret_view(
            root,
            crate::CaretView::new(
                visible.clone(),
                Rc::new(|| Some(LocalRect::new(2.0, 3.0, 1.0, 10.0))),
            )
            .with_selection_rect(Rc::new(|| Some(LocalRect::new(2.0, 3.0, 20.0, 10.0)))),
        );
        rt.set_focus(Some(root));
        rt.caret_activity_pending.set(false);
        *rt.caret_damage_hint.borrow_mut() = None;
        *rt.selection_damage_hint.borrow_mut() = None;
        rt.content_damage_hint.borrow_mut().clear();
        // A damage rect is local to the widget that RAISED it. On the popup
        // route the raiser is the popup body, so it gets committed bounds of
        // its own (offset from the root's) and the hint must follow them.
        let mut raiser = (root, Rect::new(3.0, 4.0, 5.0, 6.0));
        if matches!(route, Route::Popup) {
            rt.push_popup(
                crate::Popup::new(Probe(action.clone())),
                crate::OverlayOrigin::Window,
            );
            let wrapper = rt
                .popup_stack_topmost_id()
                .expect("the popup was pushed")
                .widget_id();
            let mut kids = Vec::new();
            rt.arena.borrow().structural_children(wrapper, &mut kids);
            let body = kids.first().copied().unwrap_or(wrapper);
            rt.bounds
                .insert(body, CommittedRect::new(60.0, 10.0, 40.0, 30.0));
            raiser = (body, Rect::new(63.0, 14.0, 5.0, 6.0));
            rt.set_focus(Some(root));
        }
        let before_popups = rt.popup_stack_depth();
        match route {
            Route::Generic => {
                rt.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
                );
            }
            Route::Popup => {
                rt.dispatch_to_topmost_popup_body(
                    &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
                );
            }
            Route::Drag => rt.dispatch_internal_drag_event_to_path(
                &UiEvent::InternalDragOver {
                    pos: Point::default(),
                    payload_type_id: std::any::TypeId::of::<u32>(),
                },
                &[root],
            ),
            Route::Notification => {
                rt.redispatch_focus_event(
                    crate::WidgetHandle::<dyn Widget>::from_id(root),
                    UiEvent::FocusGained,
                    Some(crate::focus::FocusCause {
                        arrival: crate::FocusArrival::Programmatic,
                        on_press_path: false,
                        pointer_modality: false,
                    }),
                );
            }
            Route::Native => {
                queue_native_context_menu_action(move |ctx| action(ctx));
                rt.drain_native_context_menu_actions();
            }
        }
        match effect {
            Effect::Focus | Effect::Release if matches!(route, Route::Notification) => {
                assert_eq!(rt.focus.focused().map(|h| h.id()), Some(root));
            }
            Effect::Focus => assert_eq!(rt.focus.focused().map(|h| h.id()), Some(other)),
            Effect::Release => assert!(rt.focus.focused().is_none()),
            Effect::Caret => {
                assert!(rt.caret_activity_pending.get());
                assert!(rt.caret_damage_hint.borrow().is_some());
            }
            Effect::Selection => assert!(rt.selection_damage_hint.borrow().is_some()),
            Effect::Content => assert_eq!(
                rt.content_damage_hint.borrow().as_slice(),
                &[(raiser.0, raiser.1, ContentDamageKind::Content)]
            ),
            Effect::Popup => assert_eq!(rt.popup_stack_depth(), before_popups + 1),
        }
    });
}
macro_rules! route_tests {
    ($module:ident, $route:ident) => {
        mod $module {
            use super::*;
            #[test]
            fn focus() {
                matrix(Route::$route, Effect::Focus);
            }
            #[test]
            fn release() {
                matrix(Route::$route, Effect::Release);
            }
            #[test]
            fn caret() {
                matrix(Route::$route, Effect::Caret);
            }
            #[test]
            fn selection() {
                matrix(Route::$route, Effect::Selection);
            }
            #[test]
            fn content() {
                matrix(Route::$route, Effect::Content);
            }
            #[test]
            fn popup() {
                matrix(Route::$route, Effect::Popup);
            }
        }
    };
}
route_tests!(generic, Generic);
route_tests!(popup_key, Popup);
route_tests!(internal_drag, Drag);
route_tests!(native_menu, Native);
route_tests!(focus_notification, Notification);

fn pair() -> (Runtime, WidgetId, WidgetId) {
    let mut rt = Runtime::new(WindowId::MAIN);
    let (a, _) = rt.arena_mut().insert_dyn(Box::new(Probe(Rc::new(|_| {}))));
    let (b, _) = rt.arena_mut().insert_dyn(Box::new(Probe(Rc::new(|_| {}))));
    rt.set_root(a);
    rt.layout(Size {
        width: 200.0,
        height: 100.0,
    });
    rt.bounds
        .insert(b, CommittedRect::new(50.0, 10.0, 100.0, 50.0));
    rt.set_focus(Some(a));
    (rt, a, b)
}
fn collected(rt: &mut Runtime, f: impl FnOnce(&mut EventCtx<'_>)) -> crate::DispatchEffects {
    let mut effects = crate::DispatchEffects::default();
    f(&mut EventCtx::new(
        &rt.scope,
        &mut rt.interception,
        &mut effects,
    ));
    effects
}
#[test]
fn explicit_focus_wins_release_before_request() {
    on_main(|| {
        let (mut rt, _, b) = pair();
        let effects = collected(&mut rt, |ctx| {
            ctx.release_focus();
            emit(ctx, Effect::Focus, b);
        });
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(b));
    });
}
#[test]
fn explicit_focus_wins_release_after_request() {
    on_main(|| {
        let (mut rt, _, b) = pair();
        let effects = collected(&mut rt, |ctx| {
            emit(ctx, Effect::Focus, b);
            ctx.release_focus();
        });
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(b));
    });
}
#[test]
fn repeated_focus_requests_keep_last_writer() {
    on_main(|| {
        let (mut rt, a, b) = pair();
        let effects = collected(&mut rt, |ctx| {
            emit(ctx, Effect::Focus, b);
            emit(ctx, Effect::Focus, a);
        });
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(a));
    });
}
#[test]
fn content_regions_keep_order_and_duplicates() {
    on_main(|| {
        let (mut rt, a, _) = pair();
        let rects = vec![
            SpaceRect::<Local>::new(1.0, 2.0, 3.0, 4.0),
            SpaceRect::<Local>::new(8.0, 2.0, 2.0, 3.0),
            SpaceRect::<Local>::new(1.0, 2.0, 3.0, 4.0),
        ];
        let effects = collected(&mut rt, |ctx| {
            for r in &rects {
                ctx.damage_rect(*r);
            }
        });
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(
            *rt.content_damage_hint.borrow(),
            vec![
                (a, Rect::new(1.0, 2.0, 3.0, 4.0), ContentDamageKind::Content),
                (a, Rect::new(8.0, 2.0, 2.0, 3.0), ContentDamageKind::Content),
                (a, Rect::new(1.0, 2.0, 3.0, 4.0), ContentDamageKind::Content)
            ]
        );
    });
}
#[test]
fn explicit_completion_resolves_focus_before_content_damage() {
    on_main(|| {
        let (mut rt, _, b) = pair();
        let effects = collected(&mut rt, |ctx| {
            ctx.damage_rect(SpaceRect::<Local>::new(1.0, 2.0, 3.0, 4.0));
            emit(ctx, Effect::Focus, b);
        });
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(
            rt.content_damage_hint.borrow().as_slice(),
            &[(
                b,
                Rect::new(51.0, 12.0, 3.0, 4.0),
                ContentDamageKind::Content
            )]
        );
    });
}
#[test]
fn focus_notification_ignores_nested_focus_but_honors_damage() {
    on_main(|| {
        let (mut rt, a, b) = pair();
        let effects = collected(&mut rt, |ctx| {
            emit(ctx, Effect::Focus, b);
            emit(ctx, Effect::Content, b);
        });
        rt.complete_dispatch(effects, DispatchCompletion::FocusNotification);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(a));
        assert_eq!(rt.content_damage_hint.borrow().len(), 1);
    });
}
#[test]
fn focus_notification_ignores_nested_release() {
    on_main(|| {
        let (mut rt, a, _) = pair();
        let effects = collected(&mut rt, |ctx| ctx.release_focus());
        rt.complete_dispatch(effects, DispatchCompletion::FocusNotification);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(a));
    });
}
#[test]
fn native_focus_updates_pseudo_state() {
    on_main(|| {
        let (mut rt, a, b) = pair();
        queue_native_context_menu_action(move |ctx| emit(ctx, Effect::Focus, b));
        rt.drain_native_context_menu_actions();
        assert_eq!(rt.arena.borrow().pseudo_state_bits(a) & pseudo::FOCUS, 0);
        assert_ne!(rt.arena.borrow().pseudo_state_bits(b) & pseudo::FOCUS, 0);
    });
}
#[test]
fn pending_drop_focus_request_is_ignored() {
    on_main(|| {
        let (mut rt, a, b) = pair();
        rt.remove_widget(b);
        let effects = collected(&mut rt, |ctx| emit(ctx, Effect::Focus, b));
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(a));
    });
}
#[test]
fn foreign_window_focus_request_is_ignored() {
    on_main(|| {
        let (mut rt, a, _) = pair();
        let mut foreign = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(989).unwrap()));
        let (b, _) = foreign
            .arena_mut()
            .insert_dyn(Box::new(Probe(Rc::new(|_| {}))));
        let effects = collected(&mut rt, |ctx| emit(ctx, Effect::Focus, b));
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(a));
    });
}
#[test]
fn content_damage_stays_in_completing_window() {
    on_main(|| {
        let (mut rt, a, _) = pair();
        let foreign = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(989).unwrap()));
        let effects = collected(&mut rt, |ctx| emit(ctx, Effect::Content, a));
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.content_damage_hint.borrow().len(), 1);
        assert!(foreign.content_damage_hint.borrow().is_empty());
        assert!(!foreign.caret_needs_redraw.get());
    });
}
#[test]
fn deferred_popup_operations_are_fifo_and_consumed_once() {
    on_main(|| {
        let (mut rt, _, _) = pair();
        let log = Rc::new(RefCell::new(vec![]));
        let mut effects = crate::DispatchEffects::default();
        for n in [1, 2, 3] {
            let log = log.clone();
            effects.popup_actions.push(PopupAction::Context {
                request: crate::ContextPopup::new(openapp_geo::Point::new(30.0, 40.0), move |_| {
                    log.borrow_mut().push(n);
                    Probe(Rc::new(|_| {}))
                }),
                origin: crate::OverlayOrigin::Window,
            });
        }
        assert!(log.borrow().is_empty());
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        rt.complete_dispatch(
            crate::DispatchEffects::default(),
            DispatchCompletion::Explicit,
        );
        assert_eq!(*log.borrow(), vec![1, 2, 3]);
    });
}
#[test]
fn direct_context_preserves_popup_until_completion() {
    on_main(|| {
        let (mut rt, a, _) = pair();
        let before = rt.popup_stack_depth();
        let effects = collected(&mut rt, |ctx| emit(ctx, Effect::Popup, a));
        assert_eq!(effects.popup_actions.len(), 1);
        assert_eq!(rt.popup_stack_depth(), before);
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert_eq!(rt.popup_stack_depth(), before + 1);
    });
}
#[test]
fn release_discards_focus_relative_damage_without_global_wake() {
    on_main(|| {
        let (mut rt, a, _) = pair();
        rt.caret_needs_redraw.set(false);
        let effects = collected(&mut rt, |ctx| {
            emit(ctx, Effect::Content, a);
            ctx.release_focus();
        });
        rt.complete_dispatch(effects, DispatchCompletion::Explicit);
        assert!(rt.focus.focused().is_none());
        assert!(rt.content_damage_hint.borrow().is_empty());
    });
}

#[test]
fn scrollbar_strip_difference_preserves_l_shaped_union_without_full_window() {
    let text = Rect::new(0.0, 350.0, 900.0, 250.0);
    let bar = Rect::new(888.0, 0.0, 12.0, 600.0);
    let mut damage = openapp_paint::DamageSet::new((900, 600));
    damage.add(text);
    for piece in subtract_damage_rect(bar, text) {
        damage.add(piece);
    }
    let rects: Vec<_> = damage.rects().collect();
    assert_eq!(rects.len(), 2);
    assert!(!damage.is_full_repaint());
    // Independent exhaustive integer-pixel oracle for this integer fixture.
    for y in 0..600 {
        for x in 0..900 {
            let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            assert_eq!(
                rects.iter().any(|r| r.contains(p)),
                text.contains(p) || bar.contains(p)
            );
        }
    }
    assert!(subtract_damage_rect(bar, Rect::new(0.0, 0.0, 900.0, 600.0)).is_empty());
    assert_eq!(
        subtract_damage_rect(bar, Rect::new(0.0, 0.0, 10.0, 10.0)),
        vec![bar]
    );
}

// These deliberate direct writes exercise the public Signal boundary; they are
// unit-test input, never a second production viewport extent producer.
#[cfg(test)]
#[test]
fn direct_extent_writes_damage_each_mounted_controller_owner_even_after_overflow_disappears() {
    on_main(|| {
        use crate::scrollbar::{Scrollbar, ScrollbarKind, ScrollbarMode};
        use crate::{ScrollAxes, ScrollController};
        let (rt, a, b) = pair();
        let controller = ScrollController::new();
        controller.set_content_size_for_test(Size {
            width: 500.0,
            height: 1000.0,
        });
        controller.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
        let first = Scrollbar::new(ScrollbarKind::Interactive, ScrollbarMode::Always);
        let second = Scrollbar::new(ScrollbarKind::Interactive, ScrollbarMode::Always);
        let first_body = Rc::new(Cell::new(None));
        let second_body = Rc::new(Cell::new(None));
        let first_bounds = Rc::new(Cell::new(None));
        let second_bounds = Rc::new(Cell::new(None));
        let _ = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        first.watch(
            rt.arena.borrow().mounted_node(a),
            &controller,
            ScrollAxes::Vertical,
            first_body.clone(),
            first_bounds.clone(),
        );
        second.watch(
            rt.arena.borrow().mounted_node(b),
            &controller,
            ScrollAxes::Vertical,
            second_body.clone(),
            second_bounds.clone(),
        );
        assert!(
            take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty(),
            "registration before commit must not queue damage"
        );
        for (body, bounds, x) in [
            (first_body, first_bounds, 20.0),
            (second_body, second_bounds, 220.0),
        ] {
            let rect = CommittedRect::new(x, 30.0, 100.0, 100.0);
            body.set(Some(rect));
            bounds.set(Some(rect));
        }
        for size in [
            Size {
                width: 500.0,
                height: 1600.0,
            },
            Size {
                width: 10.0,
                height: 10.0,
            },
        ] {
            controller.set_content_size_for_test(size);
            SignalRuntime::flush();
            let queued = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
            assert_eq!(
                queued.len(),
                2,
                "each actual owner must receive direct shared-source damage"
            );
            for id in [a, b] {
                let (_, (strip, kind)) = queued.iter().find(|(owner, _)| *owner == id).unwrap();
                assert_eq!(*kind, ContentDamageKind::Scrollbar);
                assert_eq!(strip.origin.y, 0.0);
                assert_eq!(
                    strip.size.height, 100.0,
                    "vanishing overflow still erases the former full track"
                );
                assert!(strip.origin.x > 0.0 && strip.size.width < 100.0);
            }
            SignalRuntime::flush();
            assert!(
                take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty(),
                "clean idle does not request strips"
            );
        }
        // Both contents now fit: no old or new ink exists at 90x90.
        controller.set_viewport_size_for_test(Size {
            width: 90.0,
            height: 90.0,
        });
        SignalRuntime::flush();
        assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
        controller.set_viewport_size_for_test(Size {
            width: 5.0,
            height: 5.0,
        });
        SignalRuntime::flush();
        assert_eq!(
            take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).len(),
            2,
            "direct viewport writes that introduce overflow reach both owners too"
        );
        drop(first);
        controller.set_content_size_for_test(Size {
            width: 10.0,
            height: 2000.0,
        });
        SignalRuntime::flush();
        let queued = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        assert_eq!(queued.len(), 1);
        assert_eq!(
            queued[0].0, b,
            "retiring one declaration preserves the other controller consumer"
        );
    });
}

#[cfg(test)]
#[test]
fn direct_extent_disappearance_keeps_both_declared_axis_damage_distinct_from_visibility() {
    on_main(|| {
        use crate::scrollbar::{Scrollbar, ScrollbarKind, ScrollbarMode};
        use crate::{ScrollAxes, ScrollController};
        let (rt, id, _) = pair();
        let controller = ScrollController::new();
        controller.set_content_size_for_test(Size {
            width: 1000.0,
            height: 1000.0,
        });
        controller.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
        let bar = Scrollbar::new(ScrollbarKind::Interactive, ScrollbarMode::Always);
        let body = Rc::new(Cell::new(None));
        let bounds = Rc::new(Cell::new(None));
        let _ = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        bar.watch(
            rt.arena.borrow().mounted_node(id),
            &controller,
            ScrollAxes::Both,
            body.clone(),
            bounds.clone(),
        );
        assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
        let rect = CommittedRect::new(20.0, 30.0, 100.0, 100.0);
        body.set(Some(rect));
        bounds.set(Some(rect));
        controller.set_content_size_for_test(Size {
            width: 10.0,
            height: 10.0,
        });
        SignalRuntime::flush();
        let damage = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        assert_eq!(
            damage.len(),
            2,
            "extent disappearance must erase both former tracks even though neither exists now"
        );
        assert!(damage
            .iter()
            .all(|(owner, (_, kind))| *owner == id && *kind == ContentDamageKind::Scrollbar));
        assert!(damage
            .iter()
            .any(|(_, (rect, _))| rect.size.height == 100.0 && rect.size.width < 100.0));
        assert!(damage
            .iter()
            .any(|(_, (rect, _))| rect.size.width == 100.0 && rect.size.height < 100.0));
        SignalRuntime::flush();
        assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
    });
}

#[cfg(test)]
#[test]
fn auto_expiry_and_extent_disappearance_in_one_flush_erase_former_tracks() {
    on_main(|| {
        use crate::scrollbar::{Scrollbar, ScrollbarKind, ScrollbarMode};
        use crate::{ScrollAxes, ScrollController};
        let (rt, id, _) = pair();
        let controller = ScrollController::new();
        controller.set_content_size_for_test(Size {
            width: 1000.0,
            height: 1000.0,
        });
        controller.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
        let bar = rt.scope_run(|| Scrollbar::new(ScrollbarKind::Interactive, ScrollbarMode::Auto));
        let body = Rc::new(Cell::new(None));
        let bounds = Rc::new(Cell::new(None));
        let _ = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        bar.watch(
            rt.arena.borrow().mounted_node(id),
            &controller,
            ScrollAxes::Both,
            body.clone(),
            bounds.clone(),
        );
        assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
        let rect = CommittedRect::new(20.0, 30.0, 100.0, 100.0);
        body.set(Some(rect));
        bounds.set(Some(rect));
        rt.scope_run(|| bar.rearm());
        rt.drain_pending_timers_and_animations();
        SignalRuntime::flush();
        assert!(bar.visible_now());
        assert!(bar
            .bars(
                LayoutDirection::Ltr,
                LayoutDirection::Ltr,
                rect,
                ScrollAxes::Both,
                &controller
            )
            .iter()
            .all(Option::is_some));
        let shown = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        assert_eq!(shown.len(), 2);
        // Both source writes precede the one effect flush inside the timer
        // driver's completion. There are no current bars by the time either
        // watch runs, but the previously shown tracks still need erasure.
        controller.set_content_size_for_test(Size {
            width: 10.0,
            height: 10.0,
        });
        // Past the auto scrollbar's visibility dwell (the named AUTOHIDE, w3-25
        // census: a dwell is read from its owner, never re-typed).
        let fired = rt.advance_intervals_at(
            openapp_platform::clock::now()
                + crate::scrollbar::AUTOHIDE
                + crate::scrollbar::AUTOHIDE / 2,
        );
        assert!(fired.0, "the actual registered Auto timer must expire");
        SignalRuntime::flush();
        assert!(!bar.visible_now());
        assert!(bar
            .bars(
                LayoutDirection::Ltr,
                LayoutDirection::Ltr,
                rect,
                ScrollAxes::Both,
                &controller
            )
            .iter()
            .all(Option::is_none));
        let erased = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        assert_eq!(
            erased.len(),
            2,
            "both former tracks must be damaged despite now-hidden, fitting content"
        );
        assert!(erased
            .iter()
            .all(|(owner, (_, kind))| *owner == id && *kind == ContentDamageKind::Scrollbar));
        assert!(erased
            .iter()
            .any(|(_, (rect, _))| rect.size.height == 100.0 && rect.size.width < 100.0));
        assert!(erased
            .iter()
            .any(|(_, (rect, _))| rect.size.width == 100.0 && rect.size.height < 100.0));
        SignalRuntime::flush();
        assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
    });
}

#[test]
fn same_holder_pointer_and_keyboard_focus_refresh_modality_without_identity_events() {
    on_main(|| {
        use openapp_platform::Modifiers;
        struct Host(WidgetId);
        impl Renderable for Host {
            fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
        }
        impl Widget for Host {
            fn style_properties(&self) -> Option<&crate::StyleProps> {
                None
            }
            fn children(&self, out: &mut Vec<WidgetId>) {
                out.push(self.0);
            }
        }
        let mut rt = Runtime::new(WindowId::MAIN);
        let (id, _) = rt.arena_mut().insert_dyn(Box::new(Probe(Rc::new(|_| {}))));
        let (parent, _) = rt.arena_mut().insert_dyn(Box::new(Host(id)));
        rt.set_root(parent);
        rt.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        rt.prepare_geometry();
        rt.arena.borrow().register_caret_view(
            id,
            crate::CaretView::new(Signal::new(true), Rc::new(|| None)),
        );
        rt.tick(
            &[],
            Size {
                width: 200.0,
                height: 100.0,
            },
            &mut openapp_paint::test_support::mock::MockPainter::new(),
        );
        // The keyboard ring stays until focus moves.
        // Establish pointer focus through a real blur and native acquisition;
        // only subsequent same-holder operations enter the no-event aperture.
        rt.set_focus(Some(id));
        rt.set_focus(None);
        let rect = rt
            .native_allocation_for_test(id)
            .expect("actual focused recipient allocation");
        assert!(
            rect.size.width > 0.0 && rect.size.height > 0.0,
            "actual focus recipient must have a hittable allocation"
        );
        let point = Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(id));
        assert_eq!(
            rt.focus.cause().unwrap().arrival,
            crate::FocusArrival::Pointer
        );
        assert_ne!(
            rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
            0,
            "real pointer acquisition has no keyboard ring"
        );
        rt.drain_pending_timers_and_animations();
        let _ = rt.focus.drain_focus_events();
        let now = openapp_platform::clock::now();
        let deadline = rt.advance_intervals_at(now).1;
        assert!(deadline.is_some(), "real caret blink owner is armed");
        rt.ax_state.borrow_mut().focus_changed_this_frame = false;
        rt.ax_state.borrow_mut().ax_dirty_set.clear();
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(id));
        assert_ne!(rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS, 0);
        assert_ne!(
            rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
            0,
            "same-holder click preserves its actual pointer acquisition"
        );
        assert_ne!(
            rt.arena.borrow().pseudo_state_bits(parent) & pseudo::FOCUS_WITHIN,
            0
        );
        assert_ne!(
            rt.arena.borrow().pseudo_state_bits(parent) & pseudo::FOCUS_POINTER,
            0,
            "ancestor preserves the actual pointer acquisition axis"
        );
        assert!(rt.focus.drain_focus_events().is_empty());
        assert!(!rt.ax_state.borrow().focus_changed_this_frame);
        assert_eq!(
            rt.advance_intervals_at(now).1,
            deadline,
            "modality refresh cannot restart caret blink"
        );
        for shift in [false, true] {
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE.with_shift(shift),
                    repeat: false,
                }
                .build(),
            );
            assert_eq!(rt.focus.focused().map(|h| h.id()), Some(id));
            assert_eq!(
                rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
                0,
                "same-holder Tab/ShiftTab restores keyboard ring"
            );
            assert_eq!(
                rt.arena.borrow().pseudo_state_bits(parent) & pseudo::FOCUS_POINTER,
                0
            );
            assert!(rt.focus.drain_focus_events().is_empty());
            assert!(!rt.ax_state.borrow().focus_changed_this_frame);
            assert_eq!(rt.advance_intervals_at(now).1, deadline);
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
                0,
                "same-holder click after a key keeps the keyboard ring"
            );
            assert_eq!(
                rt.arena.borrow().pseudo_state_bits(parent) & pseudo::FOCUS_POINTER,
                0,
                "ancestor follows the retained keyboard modality"
            );
            assert!(rt.focus.drain_focus_events().is_empty());
            assert!(!rt.ax_state.borrow().focus_changed_this_frame);
            assert_eq!(
                rt.advance_intervals_at(now).1,
                deadline,
                "same-holder click cannot restart caret blink"
            );
        }
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
            0,
            "a real key delivered to the holder restores keyboard modality"
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(300.0, 200.0),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(rt.focus.focused().map(|h| h.id()), Some(id));
        assert_eq!(
            rt.arena.borrow().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
            0,
            "unrelated background press cannot retag existing focus"
        );
        assert_eq!(
            rt.arena.borrow().pseudo_state_bits(parent) & pseudo::FOCUS_POINTER,
            0
        );
        assert!(rt.focus.drain_focus_events().is_empty());
        assert!(!rt.ax_state.borrow().focus_changed_this_frame);
        assert_eq!(rt.advance_intervals_at(now).1, deadline);
    });
}

#[cfg(test)]
#[test]
fn fitting_extent_changes_queue_no_nonexistent_scrollbar_ink() {
    on_main(|| {
        use crate::scrollbar::{Scrollbar, ScrollbarKind, ScrollbarMode};
        use crate::{ScrollAxes, ScrollController};
        let (rt, id, _) = pair();
        for axes in [ScrollAxes::Vertical, ScrollAxes::Both] {
            let controller = ScrollController::new();
            controller.set_content_size_for_test(Size {
                width: 10.0,
                height: 10.0,
            });
            controller.set_viewport_size_for_test(Size {
                width: 100.0,
                height: 100.0,
            });
            let bar = Scrollbar::new(ScrollbarKind::Interactive, ScrollbarMode::Always);
            let body = Rc::new(Cell::new(None));
            let bounds = Rc::new(Cell::new(None));
            let _ = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
            bar.watch(
                rt.arena.borrow().mounted_node(id),
                &controller,
                axes,
                body.clone(),
                bounds.clone(),
            );
            assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
            let rect = CommittedRect::new(20.0, 30.0, 100.0, 100.0);
            body.set(Some(rect));
            bounds.set(Some(rect));
            for content in [
                Size {
                    width: 20.0,
                    height: 30.0,
                },
                Size {
                    width: 80.0,
                    height: 90.0,
                },
            ] {
                controller.set_content_size_for_test(content);
                SignalRuntime::flush();
                assert!(bar
                    .bars(
                        LayoutDirection::Ltr,
                        LayoutDirection::Ltr,
                        rect,
                        axes,
                        &controller
                    )
                    .iter()
                    .all(Option::is_none));
                assert!(
                    take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty(),
                    "fitting-to-fitting content has no old or new scrollbar ink"
                );
            }
            controller.set_viewport_size_for_test(Size {
                width: 95.0,
                height: 95.0,
            });
            SignalRuntime::flush();
            assert!(
                take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty(),
                "fitting-to-fitting viewport changes have no scrollbar ink either"
            );
            controller.set_content_size_for_test(Size {
                width: 200.0,
                height: 90.0,
            });
            SignalRuntime::flush();
            let horizontal = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
            assert_eq!(horizontal.len(), if axes == ScrollAxes::Both { 2 } else { 0 }, "only declared overflowing axes activate the memo; an activated extent conservatively erases all declared tracks");
            controller.set_content_size_for_test(Size {
                width: 80.0,
                height: 90.0,
            });
            SignalRuntime::flush();
            assert_eq!(
                take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).len(),
                if axes == ScrollAxes::Both { 2 } else { 0 },
                "Some-to-None must still erase former ink"
            );
            SignalRuntime::flush();
            assert!(take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty());
        }
    });
}

#[cfg(test)]
#[test]
fn settled_extent_memo_services_only_its_framework_watch_before_paint() {
    on_main(|| {
        use crate::scrollbar::{Scrollbar, ScrollbarKind, ScrollbarMode};
        use crate::{ScrollAxes, ScrollController};
        let (rt, id, _) = pair();
        let controller = ScrollController::new();
        controller.set_content_size_for_test(Size {
            width: 10.0,
            height: 10.0,
        });
        controller.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
        let bar = Scrollbar::new(ScrollbarKind::Interactive, ScrollbarMode::Always);
        let body = Rc::new(Cell::new(None));
        let bounds = Rc::new(Cell::new(None));
        bar.watch(
            rt.arena.borrow().mounted_node(id),
            &controller,
            ScrollAxes::Vertical,
            body.clone(),
            bounds.clone(),
        );
        let rect = CommittedRect::new(20.0, 30.0, 100.0, 100.0);
        body.set(Some(rect));
        bounds.set(Some(rect));
        let noise = openapp_signals::Signal::new(0u32);
        let user_runs = Rc::new(Cell::new(0));
        let _user = openapp_signals::guarded_root_effect({
            let noise = noise.clone();
            let runs = Rc::clone(&user_runs);
            move || {
                let _ = noise.get();
                runs.set(runs.get() + 1);
            }
        });
        noise.set(1);
        let _ = take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id);
        for (height, expected) in [(20.0, 0), (200.0, 1), (10.0, 1), (30.0, 0)] {
            controller.set_content_size_for_test(Size {
                width: 10.0,
                height,
            });
            SignalRuntime::settle_derived();
            bar.settle_extent_damage();
            assert_eq!(
                take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).len(),
                expected
            );
            assert_eq!(
                user_runs.get(),
                1,
                "only the framework extent watch may run at this boundary"
            );
            bar.settle_extent_damage();
            assert!(
                take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty(),
                "clean service is a no-op"
            );
        }
        SignalRuntime::flush();
        assert_eq!(user_runs.get(), 2);
        assert!(
            take_for_window(&ASYNC_CONTENT_DAMAGE, rt.window_id).is_empty(),
            "normal later flush must not repeat already served strip damage"
        );
    });
}

#[test]
fn point_context_activation_is_minted_per_presentation_and_owned_by_receiving_runtime() {
    on_main(|| {
        fn request(output: Rc<RefCell<Option<Signal<bool>>>>) -> crate::ContextPopup {
            crate::ContextPopup::new(Point::new(30.0, 40.0), move |guard| {
                assert!(guard.peek());
                *output.borrow_mut() = Some(guard);
                Probe(Rc::new(|_| {}))
            })
        }
        let (mut rt, _, _) = pair();
        let mut foreign = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(990).unwrap()));
        let first = Rc::new(RefCell::new(None));
        let second = Rc::new(RefCell::new(None));
        let other = Rc::new(RefCell::new(None));
        let a = rt.present_context_popup(request(first.clone()), crate::OverlayOrigin::Window);
        let b = rt.present_context_popup(request(second.clone()), crate::OverlayOrigin::Window);
        let c = foreign.present_context_popup(request(other.clone()), crate::OverlayOrigin::Window);
        let first = first.borrow().clone().unwrap();
        let second = second.borrow().clone().unwrap();
        let other = other.borrow().clone().unwrap();
        assert_ne!(first.id(), second.id());
        assert_ne!(first.id(), other.id());
        first.set(false);
        SignalRuntime::flush();
        assert_eq!(&*rt.context_popup_closes.borrow(), &[a]);
        assert!(foreign.context_popup_closes.borrow().is_empty());
        assert!(rt.drain_context_popup_closes());
        assert_eq!(rt.popup_stack_depth(), 1);
        assert_eq!(rt.popup_stack_topmost_id(), Some(b));
        assert_eq!(foreign.popup_stack_topmost_id(), Some(c));
        assert!(second.peek());
        assert!(other.peek());
        assert!(rt.dismiss_popup(b, crate::PopupDismissReason::Escape));
        assert!(!second.peek());
        SignalRuntime::flush();
        assert!(rt.context_popup_closes.borrow().is_empty());
        first.set(true);
        second.set(true);
        SignalRuntime::flush();
        first.set(false);
        second.set(false);
        SignalRuntime::flush();
        assert!(
            rt.context_popup_closes.borrow().is_empty(),
            "disposed context observers cannot queue stale ids or wake later presentations"
        );
        assert!(foreign.dismiss_popup(c, crate::PopupDismissReason::OutsideClick));
        assert!(!other.peek());
    });
}
