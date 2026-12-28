//! **Three app-facing doors a widget or an app reaches without a custom
//! runtime hook.**
//!
//! 1. `EventCtx::push_self_interceptor` — a widget registers ITSELF as an
//!    interceptor from its own handler; a later matching event outside its
//!    bounds reaches it, and `pop_interceptor` stops that.
//! 2. `Accessible::publish_id` — any widget an app declares on publishes its
//!    id into a slot (`Some` while mounted, `None` once removed), so a
//!    `FocusRequester` can name it.
//! 3. `EventCtx::window_handle` — a widget in a widget app's MAIN window gets
//!    that window's `WindowHandle` from an event.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{EventResult, Point, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_test_worker::on_main;
use openapp_widget::{
    focus_requester, Accessible, AlignItems, AxDecl, EventCtx, EventFilter, FlexDirection,
    InterceptorHandle, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetApp,
    WidgetArena,
};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn tick(rt: &mut Runtime) {
    rt.tick(&[], VIEWPORT, &mut MockPainter::new());
}

fn sized() -> Option<openapp_widget::IntrinsicSize> {
    Some(openapp_widget::IntrinsicSize::rigid(Size {
        width: 100.0,
        height: 40.0,
    }))
}

struct Column {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    ids: Rc<RefCell<Vec<WidgetId>>>,
}
impl Renderable for Column {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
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
}

fn column(children: Vec<Box<dyn Widget>>) -> (Column, Rc<RefCell<Vec<WidgetId>>>) {
    let ids = Rc::new(RefCell::new(Vec::new()));
    (
        Column {
            inline: RefCell::new(children),
            ids: Rc::clone(&ids),
        },
        ids,
    )
}

struct Plain;
impl Renderable for Plain {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Plain {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        sized()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn press(at: Point) -> UiEvent {
    openapp_platform::input_recipe::MouseDown::new(at).build()
}

// ── 1. a widget intercepts for itself ──────────────────────────────────────

struct SelfInterceptor {
    presses: Rc<Cell<u32>>,
    handle: Cell<Option<InterceptorHandle>>,
}
impl Renderable for SelfInterceptor {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for SelfInterceptor {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        sized()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if !matches!(event, UiEvent::MouseDown { .. }) {
            return EventResult::Ignored;
        }
        self.presses.set(self.presses.get() + 1);
        match self.handle.take() {
            // First press (inside): register myself.
            None if self.presses.get() == 1 => {
                self.handle
                    .set(Some(ctx.push_self_interceptor(EventFilter::MouseOnly)));
            }
            // Second press (outside, through the interceptor): stop.
            Some(handle) => ctx.pop_interceptor(handle),
            None => {}
        }
        EventResult::Handled
    }
}

#[test]
fn a_widget_registers_itself_as_an_interceptor() {
    on_main(|| {
        let presses = Rc::new(Cell::new(0));
        let (root, ids) = column(vec![
            Box::new(SelfInterceptor {
                presses: Rc::clone(&presses),
                handle: Cell::new(None),
            }),
            Box::new(Plain),
        ]);
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(root);
        tick(&mut rt);
        let (me, other) = (ids.borrow()[0], ids.borrow()[1]);
        let mine = rt.bounds_for_test_support().get(me).expect("laid out");
        let theirs = rt.bounds_for_test_support().get(other).expect("laid out");
        let inside = Point::new(mine.origin.x + 5.0, mine.origin.y + 5.0);
        let outside = Point::new(theirs.origin.x + 5.0, theirs.origin.y + 5.0);

        let _ = rt.dispatch_event(&press(inside));
        assert_eq!(
            presses.get(),
            1,
            "fixture: the first press lands on the widget"
        );
        assert_eq!(
            rt.interception_len_for_test(),
            1,
            "the widget registered itself"
        );
        let _ = rt.dispatch_event(&press(outside));
        assert_eq!(
            presses.get(),
            2,
            "a press outside the widget reaches it through its own interceptor"
        );
        assert_eq!(
            rt.interception_len_for_test(),
            0,
            "pop_interceptor removed it"
        );
        let _ = rt.dispatch_event(&press(outside));
        assert_eq!(
            presses.get(),
            2,
            "after the pop the widget no longer intercepts"
        );
    });
}

// ── 2. publish_id ──────────────────────────────────────────────────────────

struct Field {
    ax: AxDecl,
}
impl Accessible for Field {
    fn ax_decl_mut(&mut self) -> &mut AxDecl {
        &mut self.ax
    }
}
impl Renderable for Field {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Field {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        sized()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn ax_decl(&self) -> AxDecl {
        self.ax.clone()
    }
}

#[test]
fn a_published_id_names_the_widget_while_mounted() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let slot = rt.scope_run(|| Signal::new(None));
        let field = Field {
            ax: AxDecl::default(),
        }
        .publish_id(&slot);
        let (root, ids) = column(vec![Box::new(Plain), Box::new(field)]);
        let (root, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(root);
        tick(&mut rt);
        let field_id = ids.borrow()[1];
        assert_eq!(
            slot.peek(),
            Some(field_id),
            "the slot names the mounted widget"
        );

        let focus = rt.scope_run(focus_requester);
        focus.request(slot.peek().expect("published"));
        tick(&mut rt);
        assert_eq!(
            rt.focus().focused().map(|h| h.id()),
            Some(field_id),
            "a FocusRequester reaches the widget through its published id"
        );

        rt.remove_widget(field_id);
        tick(&mut rt);
        assert_eq!(slot.peek(), None, "a removed widget's slot reads None");
    });
}

// ── 3. the main window's handle from an event ──────────────────────────────

struct WindowProbe {
    seen: Rc<RefCell<Option<(WindowId, bool)>>>,
}
impl Renderable for WindowProbe {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for WindowProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        sized()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            let handle = ctx.window_handle();
            *self.seen.borrow_mut() = handle.map(|h| (h.id(), h.file_drop_supported()));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

#[test]
fn a_widget_in_the_main_window_gets_its_window_handle() {
    on_main(|| {
        let seen = Rc::new(RefCell::new(None));
        let probe_seen = Rc::clone(&seen);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column(vec![Box::new(WindowProbe {
                    seen: Rc::clone(&probe_seen),
                })])
                .0,
            )
        });
        let mut h = openapp_widget::test_support::MountSpec::new(DEFAULT_SIZE).install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let _ = h.click_at(Point::new(10.0, 10.0));
        let host = openapp_platform::__private::window_handle(WindowId::MAIN)
            .expect("the main window is live")
            .file_drop_supported();
        assert_eq!(
            *seen.borrow(),
            Some((WindowId::MAIN, host)),
            "the widget's event reaches the main window's WindowHandle"
        );
    });
}
