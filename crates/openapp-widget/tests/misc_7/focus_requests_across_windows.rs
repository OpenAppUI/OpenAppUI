//! **App focus requests and interceptor handles across windows.**
//!
//! A `FocusRequester` is bound to one window, and an `InterceptorHandle` to
//! one window's interception stack. Both name things by number. These pin:
//!
//! 1. a widget id taken from window B, handed to window A's requester, does
//!    not move A's focus (ids are unique across windows), and the refusal is
//!    reported;
//! 2. a requester kept after its window closed queues nothing and wakes
//!    nothing — a later window that reuses the raw window id inherits no
//!    stale request;
//! 3. every refusal reason (gone, disabled, not focusable, hidden, outside the
//!    active focus trap) is reported with that reason;
//! 4. a handle minted by window A's stack, popped in window B, leaves B's
//!    interceptor in place.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_test_worker::on_main;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{
    focus_requester, AlignItems, EventFilter, FlexDirection, FocusRequester, Mapping, PaintCtx,
    Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena, WidgetHandle,
};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn fresh_window() -> WindowId {
    static NEXT: AtomicU64 = AtomicU64::new(0xF0C5_0000);
    WindowId::from_raw(NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).unwrap())
}

struct Leaf {
    focusable: bool,
    disabled: bool,
}
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.disabled.then(|| true.into())
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

fn leaf() -> Box<dyn Widget> {
    Box::new(Leaf {
        focusable: true,
        disabled: false,
    })
}

struct Column {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    ids: Rc<RefCell<Vec<WidgetId>>>,
    visible: bool,
}
impl Renderable for Column {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Column {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        for child in drained {
            let (id, _) = arena.insert_dyn(child);
            self.ids.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.ids.borrow_mut().retain(|&c| c != id);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn mapping(&self) -> Mapping {
        if self.visible {
            Mapping::new()
        } else {
            Mapping::new().visible(false)
        }
    }
    fn type_name(&self) -> &'static str {
        "Column"
    }
}

fn column(children: Vec<Box<dyn Widget>>) -> (Box<dyn Widget>, Rc<RefCell<Vec<WidgetId>>>) {
    let ids = Rc::new(RefCell::new(Vec::new()));
    (
        Box::new(Column {
            inline: RefCell::new(children),
            ids: Rc::clone(&ids),
            visible: true,
        }),
        ids,
    )
}

/// A runtime for `window` rooted on `root`, laid out once.
fn mount(window: WindowId, root: Box<dyn Widget>) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(window);
    let (root_id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(root_id);
    tick(&mut rt);
    (rt, root_id)
}

fn tick(rt: &mut Runtime) {
    rt.tick(&[], VIEWPORT, &mut MockPainter::new());
}

fn focused(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

fn requester(rt: &Runtime) -> FocusRequester {
    rt.scope_run(focus_requester)
}

fn refusals(sub: &TestSubscriber, reason: &str) -> usize {
    sub.find(
        "focus::refused_app_request",
        &[("reason", OwnedFieldValue::Str(reason.to_string()))],
    )
    .len()
}

#[test]
fn a_focus_request_with_another_windows_widget_id_is_refused() {
    on_main(|| {
        let trace = TestSubscriber::install();
        let (a_root, a_kids) = column(vec![leaf()]);
        let (mut a, _) = mount(fresh_window(), a_root);
        let (b_root, b_kids) = column(vec![leaf()]);
        let (_b, _) = mount(fresh_window(), b_root);
        let a_leaf = a_kids.borrow()[0];
        let b_leaf = b_kids.borrow()[0];
        assert_ne!(
            a_leaf, b_leaf,
            "widget ids must be unique across windows: window A's leaf and window B's leaf \
             share {a_leaf:?}, so an id from B names A's widget"
        );

        let focus = requester(&a);
        focus.request(b_leaf);
        tick(&mut a);
        assert_eq!(
            focused(&a),
            None,
            "window A's requester given window B's widget id must leave A's focus unchanged"
        );
        assert_eq!(
            trace
                .subscriber()
                .count_events_named("focus::refused_app_request"),
            1,
            "the refused request is reported"
        );
    });
}

#[test]
fn a_requester_kept_after_its_window_closed_queues_and_wakes_nothing() {
    on_main(|| {
        let window = fresh_window();
        let (root, kids) = column(vec![leaf()]);
        let (rt, _) = mount(window, root);
        let focus = requester(&rt);
        let target = kids.borrow()[0];
        drop(rt);
        SignalRuntime::flush_for(window.raw().get());
        assert!(
            !SignalRuntime::owner_has_pending_paint(window.raw().get()),
            "fixture: the closed window owes no paint"
        );

        let queued = Runtime::queued_app_focus_requests_for_test();
        for _ in 0..100 {
            focus.request(target);
        }
        assert_eq!(
            Runtime::queued_app_focus_requests_for_test(),
            queued,
            "requests for a closed window must not be queued"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(window.raw().get()),
            "a request for a closed window must not mark paint for the dead window id"
        );

        // A later window reusing the raw id must inherit no stale request.
        let (again_root, again_kids) = column(vec![leaf()]);
        let (mut again, _) = mount(window, again_root);
        tick(&mut again);
        assert_eq!(
            focused(&again),
            None,
            "requests made for a closed window stayed queued and were applied to the next \
             window with the same id (its widget {:?})",
            again_kids.borrow()[0]
        );
    });
}

#[test]
fn every_refusal_reason_is_reported() {
    on_main(|| {
        let trace = TestSubscriber::install();
        let disabled = Box::new(Leaf {
            focusable: true,
            disabled: true,
        });
        let inert = Box::new(Leaf {
            focusable: false,
            disabled: false,
        });
        let hidden_ids = Rc::new(RefCell::new(Vec::new()));
        let hidden = Box::new(Column {
            inline: RefCell::new(vec![leaf()]),
            ids: Rc::clone(&hidden_ids),
            visible: false,
        });
        let (trap, trap_kids) = column(vec![leaf()]);
        let (root, kids) = column(vec![leaf(), disabled, inert, hidden, trap, leaf()]);
        let (mut rt, _) = mount(fresh_window(), root);
        let ids = kids.borrow().clone();
        let focus = requester(&rt);

        // Gone: a removed widget.
        let gone = ids[5];
        rt.remove_widget(gone);
        tick(&mut rt);
        focus.request(gone);
        tick(&mut rt);
        assert_eq!(refusals(trace.subscriber(), "gone"), 1, "a gone target");

        focus.request(ids[1]);
        tick(&mut rt);
        assert_eq!(
            refusals(trace.subscriber(), "disabled"),
            1,
            "a disabled target"
        );

        focus.request(ids[2]);
        tick(&mut rt);
        assert_eq!(
            refusals(trace.subscriber(), "not focusable"),
            1,
            "a target that takes no focus"
        );

        let hidden_leaf = hidden_ids.borrow()[0];
        focus.request(hidden_leaf);
        tick(&mut rt);
        assert_eq!(
            focused(&rt),
            None,
            "a hidden target takes no keyboard focus"
        );
        assert_eq!(refusals(trace.subscriber(), "hidden"), 1, "a hidden target");

        // Outside the active focus trap.
        let trap_root = ids[4];
        let _scope = rt.focus_mut().push_scope(trap_root);
        focus.request(ids[0]);
        tick(&mut rt);
        assert_eq!(
            refusals(trace.subscriber(), "outside the active focus trap"),
            1,
            "a target outside the innermost focus trap"
        );
        // Inside the trap is accepted.
        focus.request(trap_kids.borrow()[0]);
        tick(&mut rt);
        assert_eq!(focused(&rt), Some(trap_kids.borrow()[0]));
    });
}

#[test]
fn an_interceptor_handle_from_another_window_pops_nothing() {
    on_main(|| {
        let (a_root, _) = column(vec![leaf()]);
        let (mut a, a_root_id) = mount(fresh_window(), a_root);
        let (b_root, _) = column(vec![leaf()]);
        let (mut b, b_root_id) = mount(fresh_window(), b_root);
        let from_a = a.register_interceptor(
            WidgetHandle::<dyn Widget>::from_id(a_root_id),
            EventFilter::All,
        );
        let _in_b = b.register_interceptor(
            WidgetHandle::<dyn Widget>::from_id(b_root_id),
            EventFilter::All,
        );
        b.unregister_interceptor(from_a);
        assert_eq!(
            b.interception_len_for_test(),
            1,
            "popping window A's handle in window B removed B's unrelated interceptor"
        );
        assert_eq!(a.interception_len_for_test(), 1);
    });
}
