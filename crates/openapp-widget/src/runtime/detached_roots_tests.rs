//! Real detached Widgets must join the existing disabled/focus lifetime paths.
use super::{tests_support::on_main, Runtime};
use crate::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, TaffyStyleContribution, Widget,
    WidgetArena,
};
use openapp_geo::{CursorIcon, Insets, Point, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, PointerFacts, UiEvent, WindowId};
use openapp_signals::Signal;
use std::{cell::Cell, rc::Rc};
const VIEW: Size = Size {
    width: 200.0,
    height: 100.0,
};
struct Node {
    disabled: Option<MaybeSignal<bool>>,
    focusable: bool,
    keys: Rc<Cell<usize>>,
    pending: Vec<Box<dyn Widget>>,
    children: Vec<WidgetId>,
}
impl Node {
    fn leaf() -> Self {
        Self {
            disabled: None,
            focusable: true,
            keys: Rc::new(Cell::new(0)),
            pending: Vec::new(),
            children: Vec::new(),
        }
    }
}
impl Renderable for Node {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        self.disabled.clone()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for widget in self.pending.drain(..) {
            self.children.push(arena.insert_dyn(widget).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        (!self.children.is_empty()).then_some(TaffyStyleContribution::FlexContainer {
            axis: crate::FlexDirection::Column,
            gap: 0.0,
            padding: Insets::ZERO,
            align: crate::AlignItems::Start,
            justify: crate::JustifyContent::Start,
        })
    }
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        self.children.is_empty().then(|| {
            crate::IntrinsicSize::rigid(Size {
                width: 40.0,
                height: 20.0,
            })
        })
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::KeyDown { .. } => {
                self.keys.set(self.keys.get() + 1);
                EventResult::Handled
            }
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                ctx.hold_cursor_until_release(CursorIcon::EwResize);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
}
fn fixture() -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::MAIN);
    let (root, _) = runtime.insert_dyn_scoped(Box::new(Node::leaf()));
    runtime.set_root(root);
    runtime.layout(VIEW);
    (runtime, root)
}
fn installed(runtime: &Runtime) -> WidgetId {
    runtime.detached_mounts.last().unwrap().root
}
fn bits(runtime: &Runtime, id: WidgetId) -> (bool, bool) {
    let bits = runtime.arena().pseudo_state_bits(id);
    (
        bits & super::pseudo::DISABLED != 0,
        bits & super::pseudo::DISABLED_INHERITED != 0,
    )
}
#[test]
fn detached_own_disabled_source_and_descendant_inheritance_follow_the_normal_producer() {
    on_main(|| {
        let (mut runtime, _) = fixture();
        let disabled = runtime.scope_run(|| Signal::new(true));
        let source = disabled.clone();
        runtime.install_detached(crate::OverlayOrigin::Window, move || Node {
            disabled: Some(source.into()),
            focusable: false,
            keys: Rc::new(Cell::new(0)),
            pending: vec![Box::new(Node::leaf())],
            children: Vec::new(),
        });
        let root = installed(&runtime);
        let mut children = Vec::new();
        runtime.arena().get(root).unwrap().children(&mut children);
        assert_eq!(children.len(), 1);
        let child = children[0];
        runtime.layout(VIEW);
        assert_eq!(bits(&runtime, root), (true, false));
        assert_eq!(bits(&runtime, child), (true, true));
        runtime.set_focus(Some(child));
        assert_ne!(
            runtime.focus.focused().map(|handle| handle.id()),
            Some(child)
        );
        disabled.set(false);
        let _ = runtime.flush_signals();
        runtime.layout(VIEW);
        assert_eq!(bits(&runtime, root), (false, false));
        assert_eq!(bits(&runtime, child), (false, false));
        runtime.set_focus(Some(child));
        runtime.layout(VIEW);
        assert_eq!(
            runtime.focus.focused().map(|handle| handle.id()),
            Some(child)
        );
    });
}
#[test]
fn detached_focus_survives_layout_and_the_existing_trap_remains_exclusive() {
    on_main(|| {
        let (mut runtime, main) = fixture();
        runtime.install_detached(crate::OverlayOrigin::Window, Node::leaf);
        let extra = installed(&runtime);
        runtime.layout(VIEW);
        assert_eq!(runtime.tab_order(), vec![main, extra]);
        runtime.set_focus(Some(extra));
        runtime.layout(VIEW);
        assert_eq!(
            runtime.focus.focused().map(|handle| handle.id()),
            Some(extra)
        );
        let scope = runtime.focus.push_scope(main);
        runtime.layout(VIEW);
        assert_eq!(
            runtime.tab_order(),
            vec![main],
            "detached roots cannot escape an existing modal trap"
        );
        assert!(runtime.focus.focused().is_none());
        runtime.focus.focus_next();
        assert_eq!(
            runtime.focus.focused().map(|handle| handle.id()),
            Some(main)
        );
        assert!(runtime.focus.pop_scope(scope));
        runtime.layout(VIEW);
        assert_eq!(runtime.tab_order(), vec![main, extra]);
        let scope = runtime.focus.push_scope_non_trapping(extra);
        runtime.layout(VIEW);
        assert_eq!(
            runtime.tab_order(),
            vec![main, extra],
            "non-trapping scope and extra root must not duplicate a stop"
        );
        assert!(runtime.focus.pop_scope(scope));
    });
}
#[test]
fn an_inactive_node_origin_releases_focus_and_capture_before_deferred_drop() {
    on_main(|| {
        let (mut runtime, owner) = fixture();
        let keys = Rc::new(Cell::new(0));
        let calls = keys.clone();
        runtime.install_detached(crate::OverlayOrigin::Node(owner), move || Node {
            keys: calls,
            ..Node::leaf()
        });
        let extra = installed(&runtime);
        runtime.layout(VIEW);
        runtime.set_focus(Some(extra));
        runtime.pointer_facts_changed(
            PointerFacts::default()
                .with_position(Some(Point::new(10.0, 10.0)))
                .with_present(true)
                .with_authority(true)
                .with_generation(1),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            runtime.pointer.hold.get().map(|hold| hold.owner),
            Some(extra)
        );
        assert_eq!(runtime.mouse_down_target.get(), Some(extra));
        let key = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("q".to_owned()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        runtime.dispatch_event(&key);
        assert_eq!(
            keys.get(),
            1,
            "positive ordinary detached keyboard delivery"
        );
        runtime.remove_widget(owner); // only queue; slots must still exist
        assert!(runtime.arena().get(extra).is_some());
        runtime.dispatch_event(&key);
        assert_eq!(
            keys.get(),
            1,
            "normal focused dispatch must not bypass inactive interceptor eligibility"
        );
        assert!(runtime.focus.focused().is_none());
        assert!(runtime.pointer.hold.get().is_none());
        assert!(runtime.mouse_down_target.get().is_none());
        assert_eq!(
            runtime.arena().pseudo_state_bits(extra) & super::pseudo::ACTIVE,
            0
        );
        assert!(
            runtime.arena().get(extra).is_some(),
            "eligibility cleanup is not premature arena teardown"
        );
    });
}

fn detached_chain() -> (
    Runtime,
    WidgetId,
    WidgetId,
    WidgetId,
    WidgetId,
    Rc<Cell<usize>>,
) {
    let window = WindowId::from_raw(std::num::NonZeroU64::new(40709).unwrap());
    let mut runtime = Runtime::new(window);
    let (owner, _) = runtime.insert_dyn_scoped(Box::new(Node::leaf()));
    runtime.set_root(owner);
    runtime.install_detached(crate::OverlayOrigin::Node(owner), || Node {
        pending: vec![Box::new(Node::leaf())],
        ..Node::leaf()
    });
    let middle = installed(&runtime);
    let mut children = Vec::new();
    runtime.arena().get(middle).unwrap().children(&mut children);
    assert_eq!(
        children.len(),
        1,
        "the next origin is an actual arena child"
    );
    let middle_child = children[0];
    let calls = Rc::new(Cell::new(0));
    let keys = calls.clone();
    runtime.install_detached(crate::OverlayOrigin::Node(middle_child), move || Node {
        keys,
        ..Node::leaf()
    });
    let last = installed(&runtime);
    runtime.layout(VIEW);
    assert_eq!(runtime.active_detached_roots(), vec![middle, last]);
    assert_eq!(runtime.arena().parent_of(middle_child), Some(middle));
    assert_eq!(
        runtime.arena().parent_of(middle),
        None,
        "the detached origin edge is distinct from arena parentage"
    );
    (runtime, owner, middle, middle_child, last, calls)
}

#[test]
fn a_pending_origin_deactivates_the_entire_detached_chain_before_physical_drop() {
    on_main(|| {
        let (mut runtime, owner, middle, middle_child, last, calls) = detached_chain();
        let key = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("q".to_owned()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        runtime.set_focus(Some(last));
        runtime.dispatch_event(&key);
        assert_eq!(
            calls.get(),
            1,
            "the last detached root receives ordinary keyboard dispatch"
        );
        runtime.remove_widget(owner);
        for id in [owner, middle, middle_child, last] {
            assert!(
                runtime.arena().get(id).is_some(),
                "removal is still deferred for {id:?}"
            );
        }
        assert!(
            runtime.active_detached_roots().is_empty(),
            "logical removal propagates through every detached origin edge immediately"
        );
        runtime.dispatch_event(&key);
        assert_eq!(
            calls.get(),
            1,
            "a transitive inactive root cannot intercept or handle keys"
        );
        assert!(runtime.focus.focused().is_none());
        for id in [owner, middle, middle_child, last] {
            assert!(
                runtime.arena().get(id).is_some(),
                "eligibility must not drain physical removal"
            );
        }
        runtime.tick(
            &[],
            VIEW,
            &mut openapp_paint::test_support::MockPainter::new(),
        );
        for id in [owner, middle, middle_child, last] {
            assert!(
                runtime.arena().get(id).is_none(),
                "the ordinary next tick retires {id:?}"
            );
        }
        assert!(runtime.detached_mounts.is_empty());
    });
}

#[test]
fn install_rejects_a_child_of_an_inactive_detached_origin_before_the_factory_runs() {
    on_main(|| {
        let (mut runtime, owner, middle, middle_child, last, _) = detached_chain();
        runtime.remove_widget(owner);
        assert!(
            runtime.arena().get(middle_child).is_some(),
            "the rejected origin still has a slot"
        );
        assert!(
            !runtime.id_in_pending_drop_subtree(middle_child),
            "this control specifically needs detached-origin liveness beyond arena ancestry"
        );
        let before_nodes = runtime.arena().len();
        let before_interceptors = runtime.interception_len_for_test();
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.install_detached(crate::OverlayOrigin::Node(middle_child), move || {
                observed.set(observed.get() + 1);
                Node::leaf()
            });
        }));
        assert!(
            result.is_err(),
            "an origin under an inactive detached root must be refused"
        );
        let panic = result.unwrap_err();
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .expect("text diagnostic");
        assert_eq!(
            message,
            format!(
                "WidgetApp::install_detached: Node origin {} is not live in receiving window 40709",
                middle_child.raw().get()
            )
        );
        assert_eq!(calls.get(), 0, "refusal precedes user code");
        assert_eq!(
            runtime.arena().len(),
            before_nodes,
            "refusal creates no arena nodes"
        );
        assert_eq!(runtime.interception_len_for_test(), before_interceptors);
        assert_eq!(
            runtime
                .detached_mounts
                .iter()
                .map(|mount| mount.root)
                .collect::<Vec<_>>(),
            vec![middle, last],
            "refusal adds no detached lifetime record"
        );
    });
}

fn observe_tooltip_target_drop(initially_present: bool) {
    let (runtime, owner) = fixture();
    let retained = runtime.tooltip_target.clone();
    if initially_present {
        retained.set(Some((
            crate::TooltipTarget {
                window: WindowId::MAIN,
                owner,
                bounds: openapp_geo::Rect::new(0.0, 0.0, 40.0, 20.0),
                text: crate::MaybeSignal::value("drop target".to_owned()),
                anchor: None,
                style: None,
            },
            std::time::Instant::now(),
        )));
    }
    let evaluations = Rc::new(Cell::new(0usize));
    let observed_present = Rc::new(Cell::new(false));
    // Root-scoped observer and owning Signal handle survive Runtime teardown.
    // This measures genuine publication, not Runtime's retired internal effects.
    let signal = retained.clone();
    let seen = observed_present.clone();
    let work = evaluations.clone();
    let observer = openapp_signals::guarded_root_effect(move || {
        seen.set(signal.get().is_some());
        work.set(work.get() + 1);
    });
    openapp_signals::SignalRuntime::flush();
    assert_eq!(observed_present.get(), initially_present);
    let before = evaluations.get();
    assert!(before > 0, "the retained observer actually subscribed");
    drop(runtime);
    openapp_signals::SignalRuntime::flush();
    assert!(
        retained.peek().is_none(),
        "a live tooltip is cleared on owner teardown"
    );
    assert!(
        !observed_present.get(),
        "the external consumer observes the cleared target"
    );
    assert_eq!(
        evaluations.get(),
        before + usize::from(initially_present),
        "None→None publishes nothing; Some→None publishes exactly one real retirement change"
    );
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        evaluations.get(),
        before + usize::from(initially_present),
        "no duplicate cleanup publication"
    );
    drop(observer);
}

#[test]
fn dropping_runtime_with_no_tooltip_publishes_no_target_change() {
    on_main(|| observe_tooltip_target_drop(false));
}

#[test]
fn dropping_runtime_with_tooltip_notifies_retained_consumer_once() {
    on_main(|| observe_tooltip_target_drop(true));
}

/// Roster witness for the initial-focus grant: `Runtime::layout`
/// grants an initial-focus request TWICE in source — before geometry, and
/// again after the ring rebuild for a mount that the layout itself DEFERRED
/// (a signal-mounted popup commits after the first drain). This fixture's
/// request exists only from that deferred mount, so the second drain is the
/// one that grants it: exactly once, through the programmatic door, with ONE
/// focus-gained event, and a later layout grants nothing again.
struct FocusOnMount;
impl Renderable for FocusOnMount {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusOnMount {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn mount(&self, mount: &crate::MountCtx<'_>) {
        mount.initial_focus();
    }
}
#[test]
fn a_deferred_mounts_initial_focus_is_granted_once_by_the_second_drain() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let open = runtime.scope_run(|| Signal::new(false));
        let gate = open.clone();
        // Window roots are pinned: the popup host sits under a real measured
        // parent, as the PopupWhen controls do, so its layout runs.
        let host: Box<dyn Widget> =
            Box::new(runtime.scope_run(|| crate::popup_when(gate, || FocusOnMount)));
        let (root, _) = runtime.insert_dyn_scoped(Box::new(Node {
            focusable: false,
            pending: vec![host],
            ..Node::leaf()
        }));
        runtime.set_root(root);
        runtime.layout(VIEW);
        assert!(
            runtime.focus.focused().is_none(),
            "nothing requested focus before the popup opens"
        );
        let _ = runtime.focus.drain_focus_events();
        open.set(true);
        let _ = runtime.flush_signals();
        runtime.layout(VIEW);
        let focused = runtime.focus.focused().map(|handle| handle.id());
        let target =
            focused.and_then(|id| runtime.arena().get(id).map(|widget| widget.type_name()));
        assert!(
            target.is_some_and(|name| name.ends_with("FocusOnMount")),
            "the deferred mount's initial focus must be granted in the same layout, got {target:?}"
        );
        let gained = runtime
            .focus
            .drain_focus_events()
            .into_iter()
            .filter(|(handle, event, _)| {
                matches!(event, UiEvent::FocusGained) && Some(handle.id()) == focused
            })
            .count();
        assert_eq!(gained, 1, "one focus-gained event for one grant");
        runtime.layout(VIEW);
        assert!(
            runtime.focus.drain_focus_events().is_empty(),
            "a later layout grants nothing again"
        );
    });
}

#[test]
fn owned_cut_transitions_refresh_geometry_without_replaying_foreign_cuts() {
    on_main(|| {
        use super::{RootLayout, RootSolve, RootStamp};
        use openapp_style::{ComputedStyle, Theme};
        use std::collections::HashSet;
        let mut runtime = Runtime::new(WindowId::MAIN);
        let middle = Node {
            pending: vec![Box::new(Node::leaf())],
            ..Node::leaf()
        };
        let (root, _) = runtime.insert_dyn_scoped(Box::new(Node {
            pending: vec![Box::new(middle)],
            ..Node::leaf()
        }));
        let (foreign, _) = runtime.insert_dyn_scoped(Box::new(Node::leaf()));
        runtime.set_root(root);
        let arena = runtime.arena.borrow();
        let mut children = Vec::new();
        arena.get(root).unwrap().children(&mut children);
        assert_eq!(children.len(), 1);
        let middle = children[0];
        children.clear();
        arena.get(middle).unwrap().children(&mut children);
        assert_eq!(children.len(), 1);
        let leaf = children[0];
        let theme = ComputedStyle::from_theme(&Theme::light());
        let mut owner = RootLayout::new();
        let empty = HashSet::new();
        let request = RootSolve {
            id: root,
            stamp: RootStamp::Window {
                rect: super::Rect::new(0.0, 0.0, VIEW.width, VIEW.height),
            },
            arena: &arena,
            theme: &theme,
            direction: openapp_geo::LayoutDirection::Ltr,
            scale_factor: 1.0,
            memo_pass: 1,
            restamp_pass: 1,
            restamp: &empty,
            detached: &empty,
        };
        let (_, first, _) = owner.solve_root(request);
        assert!(first.contains_key(&leaf));
        let count = owner.solve_count;
        let cuts = HashSet::from([middle]);
        let (_, cut, _) = owner.solve_root(RootSolve {
            detached: &cuts,
            memo_pass: 2,
            restamp_pass: 2,
            ..request
        });
        assert!(cut.contains_key(&middle));
        assert!(
            !cut.contains_key(&leaf),
            "equal dimensions/revisions cannot retain a now-foreign descendant"
        );
        assert_eq!(owner.solve_count, count + 1);
        let foreign_cuts = HashSet::from([middle, foreign]);
        let (_, unchanged, _) = owner.solve_root(RootSolve {
            detached: &foreign_cuts,
            memo_pass: 3,
            restamp_pass: 3,
            ..request
        });
        assert_eq!(unchanged, cut);
        assert_eq!(
            owner.solve_count,
            count + 1,
            "unrelated root cuts must not force this owner to solve"
        );
        let (_, restored, _) = owner.solve_root(RootSolve {
            memo_pass: 4,
            restamp_pass: 4,
            ..request
        });
        assert_eq!(restored[&leaf], first[&leaf]);
        assert_eq!(
            owner.solve_count,
            count + 2,
            "retired cut restores the real descendant exactly once"
        );
        owner.solve_root(RootSolve {
            memo_pass: 5,
            restamp_pass: 5,
            ..request
        });
        assert_eq!(
            owner.solve_count,
            count + 2,
            "an unchanged geometry query remains quiet"
        );
    });
}
