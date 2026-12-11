//! Private controls for the one signal-popup controller; no public test hooks.
use super::*;
use crate::WidgetInternals;
use crate::{
    AlignItems, FlexDirection, JustifyContent, TaffyStyleContribution, WidgetApp, WidgetArena,
};
use openapp_geo::Insets;
use openapp_paint::{Color, Paint};
use openapp_platform::{App, NextWake, WindowId};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, ScopedTheme, Theme, ThemeSpec};
use openapp_test_worker::on_main;
use std::{
    num::NonZeroU64,
    sync::{Arc, Mutex},
};
const VIEW: Size = Size {
    width: 320.0,
    height: 200.0,
};
fn setup() {
    openapp_text::install_default_text_model_registry_factory();
}
fn draw(app: &mut WidgetApp, id: WindowId) {
    app.draw(
        id,
        &mut openapp_paint::test_support::MockPainter::new(),
        VIEW,
    );
}
fn tick(runtime: &mut Runtime) {
    runtime.tick(
        &[],
        VIEW,
        &mut openapp_paint::test_support::MockPainter::new(),
    );
}
struct PaintProbe(Rc<RefCell<Vec<Color>>>);
impl Renderable for PaintProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert!(
            rect.size.width > 0.0 && rect.size.height > 0.0,
            "actual popup paint is nonempty"
        );
        let color = ctx.app_theme().primary;
        self.0.borrow_mut().push(color);
        ctx.painter.fill_rect(rect, &Paint::Solid(color));
    }
}
impl Widget for PaintProbe {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}
struct Pane {
    pending: Option<Box<dyn Widget>>,
    child: Option<WidgetId>,
    theme: Option<Rc<ScopedTheme>>,
}
impl Pane {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            pending: Some(Box::new(child)),
            child: None,
            theme: None,
        }
    }
    fn themed(child: impl Widget + 'static, color: Color) -> Self {
        let mut pane = Self::new(child);
        let mut theme = Theme::light();
        theme.primary = color;
        pane.theme = Some(Rc::new(ScopedTheme::resolve(
            ThemeSpec::from(theme),
            &AccessibilityPreferences::default(),
        )));
        pane
    }
}
impl Renderable for Pane {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Pane {
    fn mount(&self, _mount: &crate::MountCtx<'_>) {
        crate::widget_internals::register_widget_probes::<Self>();
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.pending.take() {
            self.child = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::FlexContainer {
            axis: FlexDirection::Column,
            gap: 0.0,
            padding: Insets::ZERO,
            align: AlignItems::Start,
            justify: JustifyContent::Start,
        })
    }
}

impl crate::widget_internals::WidgetProbes for Pane {
    fn theme_scope(&self) -> Option<Rc<ScopedTheme>> {
        self.theme.clone()
    }
}
struct RepeatedHost {
    inner: PopupWhen,
    builds: Rc<Cell<usize>>,
    observations: Rc<RefCell<Vec<(bool, usize)>>>,
    pulse: Signal<u32>,
}
impl Renderable for RepeatedHost {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RepeatedHost {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    // The fixture submits the host three times from INSIDE the layout bracket
    // (before the commit step drains the deferred work) — the shape this test
    // pins. The size door is the layout pass's one per-leaf call.
    // A production widget never does this: a size door has no side effects.
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        let _ = self.pulse.get();
        let capture = self.observations.borrow().is_empty();
        for _ in 0..3 {
            self.inner.host.reconcile();
            if capture {
                self.observations
                    .borrow_mut()
                    .push((self.inner.host.queued.get(), self.builds.get()));
            }
        }
        Some(crate::IntrinsicSize::new(Size::default()))
    }

    fn mount(&self, mount: &MountCtx<'_>) {
        self.inner.mount(mount);
    }
}
fn counting_host(
    open: Signal<bool>,
    count: Rc<Cell<usize>>,
    paints: Rc<RefCell<Vec<Color>>>,
) -> PopupWhen {
    popup_when(open, move || {
        count.set(count.get() + 1);
        PaintProbe(paints.clone())
    })
}
#[test]
fn repeated_host_submit_before_the_deferred_drain_builds_once() {
    on_main(|| {
        setup();
        let builds = Rc::new(Cell::new(0));
        let observations = Rc::new(RefCell::new(Vec::new()));
        let host = counting_host(
            Signal::new(true),
            builds.clone(),
            Rc::new(RefCell::new(Vec::new())),
        );
        let token = host.host.clone();
        let repeated = RepeatedHost {
            inner: host,
            builds: builds.clone(),
            observations: observations.clone(),
            pulse: Signal::new(0),
        };
        let mut app = WidgetApp::new_once(move || WidgetApp::root(Pane::new(repeated)));
        let id = app.primary_window();
        draw(&mut app, id);
        assert_eq!(
            &*observations.borrow(),
            &[(true, 0), (true, 0), (true, 0)],
            "three real host submits enqueue before any factory body runs"
        );
        assert_eq!(builds.get(), 1);
        assert_eq!(app.runtime(id).unwrap().popup_stack_depth(), 1);
        assert!(!token.queued.get());
        draw(&mut app, id);
        assert_eq!(
            builds.get(),
            1,
            "a later unchanged frame does not rebuild the popup"
        );
    });
}
#[test]
fn refused_out_of_bracket_submit_does_not_strand_the_host_latch() {
    on_main(|| {
        setup();
        let builds = Rc::new(Cell::new(0));
        let host = counting_host(
            Signal::new(true),
            builds.clone(),
            Rc::new(RefCell::new(Vec::new())),
        );
        let token = host.host.clone();
        SignalMountedPopup::submit(
            token.clone(),
            host.open.clone(),
            host.build.clone(),
            host.overrides.clone(),
            host.dismissed.clone(),
        );
        assert!(
            !token.queued.get(),
            "refusal resets the actual queued latch"
        );
        assert_eq!(builds.get(), 0);
        assert!(token.slot.borrow().upgrade().is_none());
        let mut app = WidgetApp::new_once(move || WidgetApp::root(Pane::new(host)));
        let id = app.primary_window();
        draw(&mut app, id);
        assert_eq!(
            builds.get(),
            1,
            "the same formerly refused host really mounts later"
        );
        assert_eq!(app.runtime(id).unwrap().popup_stack_depth(), 1);
        assert!(token.is_mounted());
    });
}
#[test]
fn runtime_drop_retires_observer_slots_and_weak_work_before_window_id_reuse() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let builds = Rc::new(Cell::new(0));
        let window = WindowId::from_raw(NonZeroU64::new(40111).unwrap());
        let _ = Theme::system_signal();
        let _ = AccessibilityPreferences::signal();
        let baseline_effects = SignalRuntime::effect_count();
        let mut runtime = Runtime::new(window);
        let runtime_effects = SignalRuntime::effect_count();
        let host = counting_host(
            open.clone(),
            builds.clone(),
            Rc::new(RefCell::new(Vec::new())),
        );
        let token = host.host.clone();
        let root = runtime.insert_dyn_scoped(Box::new(Pane::new(host))).0;
        runtime.set_root(root);
        tick(&mut runtime);
        let slot = token
            .slot
            .borrow()
            .upgrade()
            .expect("real receiver bound this host");
        assert!(slot.close_effect.borrow().is_some());
        assert!(
            SignalRuntime::effect_count() > runtime_effects,
            "the close observer is live"
        );
        let weak_slot = Rc::downgrade(&slot);
        let weak_queue = Rc::downgrade(&runtime.signal_popups.pending);
        let weak_controller = Rc::downgrade(&runtime.signal_popups);
        drop(slot);
        open.set(false);
        SignalRuntime::flush();
        assert!(
            runtime.signal_popups.has_pending(),
            "real binding invalidation queued weak work"
        );
        drop(runtime);
        assert!(weak_slot.upgrade().is_none());
        assert!(weak_queue.upgrade().is_none());
        assert!(weak_controller.upgrade().is_none());
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline_effects,
            "all Runtime and controller observers return to the pre-runtime baseline"
        );
        open.set(true);
        let mut replacement = Runtime::new(window);
        assert!(replacement.signal_popups.slots.borrow().is_empty());
        assert!(!replacement.signal_popups.has_pending());
        let host = counting_host(open, builds.clone(), Rc::new(RefCell::new(Vec::new())));
        let new_token = host.host.clone();
        let root = replacement.insert_dyn_scoped(Box::new(Pane::new(host))).0;
        replacement.set_root(root);
        tick(&mut replacement);
        assert_eq!(replacement.popup_stack_depth(), 1);
        assert_eq!(
            builds.get(),
            2,
            "same numeric WindowId builds in the new receiving instance"
        );
        assert!(new_token.slot.borrow().upgrade().is_some());
        assert!(
            weak_slot.upgrade().is_none(),
            "the previous slot is never resurrected"
        );
    });
}
#[test]
fn host_gone_rootless_close_survives_the_live_clear_color_flush_and_returns_idle() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let builds = Rc::new(Cell::new(0));
        let host = counting_host(
            open.clone(),
            builds.clone(),
            Rc::new(RefCell::new(Vec::new())),
        );
        let mut app = WidgetApp::new_once(move || WidgetApp::root(Pane::new(host)));
        let id = app.primary_window();
        draw(&mut app, id);
        draw(&mut app, id);
        let root = app.runtime(id).unwrap().root().unwrap();
        let popup = app
            .runtime(id)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("popup is actually open");
        app.runtime_mut(id).unwrap().remove_widget(root);
        draw(&mut app, id);
        assert!(app.runtime(id).unwrap().root().is_none());
        assert!(app.runtime(id).unwrap().arena().get(root).is_none());
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_topmost_id(),
            Some(popup),
            "optional host origin does not sever the popup"
        );
        open.set(false);
        assert!(
            matches!(app.about_to_wait(), NextWake::Soon),
            "binding invalidation schedules a real frame"
        );
        let _ = app.clear_color(id); // the platform calls this BEFORE draw
        assert!(
            app.window_needs_redraw(id),
            "flushing before draw cannot erase the receiving queue's wake"
        );
        draw(&mut app, id);
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_depth(),
            0,
            "the first scheduled rootless frame closes the popup"
        );
        for _ in 0..3 {
            if matches!(app.about_to_wait(), NextWake::Idle) {
                break;
            }
            let _ = app.clear_color(id);
            draw(&mut app, id);
        }
        assert!(
            matches!(app.about_to_wait(), NextWake::Idle),
            "closed orphan work reaches quiescence"
        );
        assert!(!app.window_needs_redraw(id), "rootless redraw debt: arena={}, popup={}, animation={}, caret={}, pending_paint={}, pending_widgets={}",
            app.runtime(id).unwrap().arena().has_dirty_widgets(), app.runtime(id).unwrap().signal_popups.has_pending(),
            app.runtime(id).unwrap().has_active_animations(), app.runtime(id).unwrap().owes_caret_repaint(),
            SignalRuntime::owner_has_pending_paint(id.raw().get()), SignalRuntime::owner_has_pending_widget_dirty(id.raw().get()));
        assert!(app
            .runtime(id)
            .unwrap()
            .signal_popups
            .slots
            .borrow()
            .is_empty());
        assert_eq!(builds.get(), 1);
    });
}
#[derive(Clone, Debug)]
struct Warning {
    first: Option<u64>,
    later: Option<u64>,
    window: Option<u64>,
    level: Option<String>,
}
struct Warnings(Arc<Mutex<Vec<Warning>>>);
impl openapp_trace::Subscriber for Warnings {
    fn on_trace(&mut self, trace: openapp_trace::Trace<'_>) {
        if let openapp_trace::Trace::Event {
            name: "popup::duplicate_signal_host",
            fields,
            ..
        } = trace
        {
            let mut warning = Warning {
                first: None,
                later: None,
                window: None,
                level: None,
            };
            for (name, value) in fields {
                match (*name, value) {
                    ("first_host", openapp_trace::FieldValue::U64(value)) => {
                        warning.first = Some(*value)
                    }
                    ("later_host", openapp_trace::FieldValue::U64(value)) => {
                        warning.later = Some(*value)
                    }
                    ("window_id", openapp_trace::FieldValue::U64(value)) => {
                        warning.window = Some(*value)
                    }
                    ("level", openapp_trace::FieldValue::Str(value)) => {
                        warning.level = Some((*value).to_owned())
                    }
                    _ => {}
                }
            }
            self.0.lock().unwrap().push(warning);
        }
    }
}
#[test]
fn two_live_hosts_warn_once_without_rebuilding_or_overwriting_the_first_origin() {
    on_main(|| {
        setup();
        let records = Arc::new(Mutex::new(Vec::new()));
        struct Restore(Option<Box<dyn openapp_trace::Subscriber + Send>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = openapp_trace::clear_subscriber();
                if let Some(previous) = self.0.take() {
                    let _ = openapp_trace::set_subscriber(previous);
                }
            }
        }
        let _restore = Restore(openapp_trace::set_subscriber(Box::new(Warnings(
            records.clone(),
        ))));
        let open = Signal::new(true);
        let first_builds = Rc::new(Cell::new(0));
        let later_builds = Rc::new(Cell::new(0));
        let paints = Rc::new(RefCell::new(Vec::new()));
        let first_color = Color::rgb(23, 91, 153);
        let later_color = Color::rgb(173, 31, 47);
        let first = counting_host(open.clone(), first_builds.clone(), paints.clone());
        let first_token = first.host.clone();
        let mut app =
            WidgetApp::new_once(move || WidgetApp::root(Pane::themed(first, first_color)));
        let id = app.primary_window();
        draw(&mut app, id);
        let popup = app
            .runtime(id)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("first host opened");
        assert_eq!(paints.borrow().last(), Some(&first_color));
        paints.borrow_mut().clear();
        let second = counting_host(open, later_builds.clone(), paints.clone());
        let second_token = second.host.clone();
        let pulse = Signal::new(0);
        let repeated = RepeatedHost {
            inner: second,
            builds: later_builds.clone(),
            observations: Rc::new(RefCell::new(Vec::new())),
            pulse: pulse.clone(),
        };
        app.install_detached(id, crate::OverlayOrigin::Window, move || {
            Pane::themed(repeated, later_color)
        });
        for value in 1..=3 {
            pulse.set(value);
            draw(&mut app, id);
        }
        let first_id = first_token.id.read_only().peek().unwrap();
        let later_id = second_token.id.read_only().peek().unwrap();
        assert_ne!(first_id, later_id);
        assert!(app.runtime(id).unwrap().arena().get(first_id).is_some());
        assert!(
            app.runtime(id).unwrap().arena().get(later_id).is_some(),
            "both competing hosts remain live"
        );
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_topmost_id(),
            Some(popup)
        );
        assert_eq!(app.runtime(id).unwrap().popup_stack_depth(), 1);
        assert_eq!((first_builds.get(), later_builds.get()), (1, 0));
        assert!(
            !paints.borrow().is_empty(),
            "the retained popup is actually painted after the competing claim"
        );
        assert!(
            paints.borrow().iter().all(|color| *color == first_color),
            "actual cascade origin stays with the first host"
        );
        let warnings = records.lock().unwrap();
        assert_eq!(
            warnings.len(),
            1,
            "repeated real layout claims emit one warning"
        );
        assert_eq!(
            (warnings[0].first, warnings[0].later, warnings[0].window),
            (
                Some(first_id.raw().get()),
                Some(later_id.raw().get()),
                Some(id.raw().get())
            )
        );
        assert_eq!(warnings[0].level.as_deref(), Some("warn"));
    });
}

/// A focusable ordinary host makes the configured accessory role observable:
/// its focus must survive popup mount and the next real tab-ring rebuild.
struct FocusedFactoryHost(PopupWhen);
impl Renderable for FocusedFactoryHost {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusedFactoryHost {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    // A fixed 40 × 20.
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }

    fn mount(&self, mount: &MountCtx<'_>) {
        self.0.mount(mount);
    }
    fn is_focusable(&self) -> bool {
        true
    }
}
#[test]
fn configured_factory_preserves_policy_resets_and_existing_dismiss_observers() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let reset = Signal::new(3_u32);
        let builds = Rc::new(Cell::new(0));
        let observations = Rc::new(RefCell::new(Vec::new()));
        let anchor = PopupAnchor::at_point(openapp_geo::Point::new(70.0, 55.0));
        let host = PopupWhen::from_popup(open.clone(), {
            let open = open.clone();
            let reset = reset.clone();
            let builds = builds.clone();
            let observations = observations.clone();
            move || {
                builds.set(builds.get() + 1);
                let mut popup = Popup::new(PaintProbe(Rc::new(RefCell::new(Vec::new()))))
                    .anchor(anchor)
                    .focus_role(PopupFocus::Accessory)
                    .dismiss_on_escape(false)
                    .dismiss_on_outside_click(false)
                    .outside_click_delivery(crate::OutsideClickDelivery::Anywhere)
                    .reset_on_dismiss(reset.clone(), 7_u32)
                    .reset_on_dismiss(reset.clone(), 11_u32);
                let prior = observations.clone();
                let visibility = open.clone();
                let state = reset.clone();
                popup.on_dismiss = Rc::new(move |reason| {
                    prior
                        .borrow_mut()
                        .push(("prior", reason, visibility.peek(), state.peek()));
                });
                let events = observations.clone();
                let visibility = open.clone();
                let state = reset.clone();
                popup.dismissed().listen(move |reason| {
                    events.borrow_mut().push((
                        "factory event",
                        *reason,
                        visibility.peek(),
                        state.peek(),
                    ));
                });
                popup
            }
        });
        let events = observations.clone();
        let visibility = open.clone();
        let state = reset.clone();
        let _host_subscription = host.dismissed().subscribe(move |reason| {
            events
                .borrow_mut()
                .push(("host event", *reason, visibility.peek(), state.peek()));
        });
        let token = host.host.clone();
        let mut app =
            WidgetApp::new_once(move || WidgetApp::root(Pane::new(FocusedFactoryHost(host))));
        let window = app.primary_window();
        draw(&mut app, window);
        let root = token
            .id
            .read_only()
            .peek()
            .expect("the focusable host is actually mounted");
        app.runtime_mut(window).unwrap().set_focus(Some(root));
        assert_eq!(app.focused_widget(window), Some(root));
        open.set(true);
        draw(&mut app, window);
        draw(&mut app, window);
        let id = app
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("configured factory opened");
        assert_eq!(builds.get(), 1);
        assert_eq!(
            app.focused_widget(window),
            Some(root),
            "factory accessory policy preserves underlay focus"
        );
        assert_eq!(app.runtime(window).unwrap().focus().scope_stack_depth(), 1);
        {
            let popup = app
                .runtime(window)
                .unwrap()
                .widget::<Popup>(id.widget_id())
                .unwrap();
            assert_eq!(popup.focus_role, PopupFocus::Accessory);
            assert_eq!(popup.anchor_source().peek(), anchor);
            assert_eq!(
                popup.outside_click_delivery,
                crate::OutsideClickDelivery::Anywhere
            );
            assert!(!popup.dismiss_on_escape);
            assert!(!popup.dismiss_on_outside_click);
        }
        let bounds = app
            .runtime(window)
            .unwrap()
            .bounds_for_test_support()
            .get(id.widget_id())
            .expect("actual configured popup bounds");
        let outside = openapp_geo::Point::new(VIEW.width - 1.0, VIEW.height - 1.0);
        let window_bounds = app
            .runtime(window)
            .unwrap()
            .map_content_rect_to_window(id.widget_id(), bounds);
        assert!(
            !window_bounds.contains(outside),
            "the policy probe really is outside the popup"
        );
        let _ = app.on_event(
            window,
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = app.on_event(
            window,
            &openapp_platform::input_recipe::MouseDown {
                pos: outside,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(id),
            "the configured factory's Escape/outside refusal survives composition"
        );
        assert!(open.peek());
        assert_eq!(reset.peek(), 3);
        assert!(observations.borrow().is_empty());
        assert!(app
            .runtime_mut(window)
            .unwrap()
            .dismiss_popup(id, PopupDismissReason::Programmatic));
        assert!(
            !open.peek(),
            "the controller resets its binding even without a factory open-binding declaration"
        );
        assert_eq!(
            reset.peek(),
            11,
            "factory resets retain their declaration order"
        );
        assert_eq!(
            &*observations.borrow(),
            &[("prior", PopupDismissReason::Programmatic, false, 11)],
            "the pre-existing relay runs once, synchronously after binding and declared resets"
        );
        SignalRuntime::flush();
        let observed = observations.borrow();
        assert_eq!(
            observed.len(),
            3,
            "the prior relay and both distinct events are retained exactly once"
        );
        for label in ["prior", "factory event", "host event"] {
            assert_eq!(observed.iter().filter(|entry| entry.0 == label).count(), 1);
            assert!(observed.contains(&(label, PopupDismissReason::Programmatic, false, 11)));
        }
        assert_eq!(app.runtime(window).unwrap().popup_stack_depth(), 0);
        assert_eq!(app.runtime(window).unwrap().focus().scope_stack_depth(), 0);
    });
}

// Owner-region controls run actual popup mount, paint, AX and focus teardown.
struct RegionBody(Rc<RefCell<Vec<Color>>>);
impl Renderable for RegionBody {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        PaintProbe(self.0.clone()).paint(ctx, r);
    }
}
impl Widget for RegionBody {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn intrinsic_size(&self, ctx: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        PaintProbe(self.0.clone()).intrinsic_size(ctx)
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<crate::AccessibilityNode> {
        Some(
            crate::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(Some("owner region popup body".into())),
        )
    }
}
struct RegionOwner {
    host: PopupWhen,
    bounds: crate::GeometryBounds,
}
impl Renderable for RegionOwner {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RegionOwner {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn mount(&self, mount: &MountCtx<'_>) {
        self.host.mount(mount);
    }
    fn geometry(&self) -> Option<crate::GeometryMount> {
        Some(crate::GeometryMount::bounds(&self.bounds))
    }
    fn is_focusable(&self) -> bool {
        true
    }
    // A fixed 40 × 20.
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}
struct RegionParent {
    pane: Pane,
    transform: Signal<openapp_geo::Affine>,
}
impl Renderable for RegionParent {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RegionParent {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.pane.children(out);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.pane.register_children(arena);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        self.pane.taffy_style_contribution()
    }
    fn mapping(&self) -> crate::Mapping {
        crate::Mapping::new().transform(self.transform.clone())
    }
}
fn region_body_visible(runtime: &Runtime) -> bool {
    runtime
        .ax_hits()
        .iter()
        .any(|hit| hit.node.name.as_deref() == Some("owner region popup body"))
}
#[test]
fn live_region_popup_retargets_without_rebuild_then_singular_owner_tears_down_paint_ax_and_focus() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let bounds = crate::GeometryBounds::default();
        let region = crate::PopupRegion::new(bounds.clone(), Some).trailing_point();
        let source = Signal::new_shared_payload(region.clone());
        let paints = Rc::new(RefCell::new(Vec::new()));
        let builds = Rc::new(Cell::new(0));
        let count = builds.clone();
        let paint = paints.clone();
        let host = popup_when(open.clone(), move || {
            count.set(count.get() + 1);
            RegionBody(paint.clone())
        })
        .anchor_region(source.clone())
        .autofocus();
        let token = host.host.clone();
        let transform = Signal::new(openapp_geo::Affine::IDENTITY);
        let tree = RegionParent {
            pane: Pane::new(RegionOwner {
                host,
                bounds: bounds.clone(),
            }),
            transform: transform.clone(),
        };
        let mut app = WidgetApp::new_once(move || WidgetApp::root(tree));
        let window = app.primary_window();
        draw(&mut app, window);
        let owner = token.id.read_only().peek().expect("real mounted owner");
        app.runtime_mut(window).unwrap().set_focus(Some(owner));
        open.set(true);
        draw(&mut app, window);
        draw(&mut app, window);
        let popup = app
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("visible popup");
        assert!(region_body_visible(app.runtime(window).unwrap()));
        assert!(!paints.borrow().is_empty());
        assert_eq!(app.runtime(window).unwrap().focus().scope_stack_depth(), 1);
        assert_ne!(
            app.focused_widget(window),
            Some(owner),
            "popup autofocus actually entered the scope"
        );
        let baseline = app
            .runtime(window)
            .unwrap()
            .resolve_popup_region_for_test(&region)
            .unwrap();
        source.set(
            crate::PopupRegion::new(bounds.clone(), |local| {
                Some(openapp_geo::space::Rect::new(
                    local.origin.x + 13.0,
                    local.origin.y + 7.0,
                    local.size.width,
                    local.size.height,
                ))
            })
            .trailing_point(),
        );
        assert!(
            matches!(app.about_to_wait(), NextWake::Soon),
            "descriptor source wakes its existing observer"
        );
        draw(&mut app, window);
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(popup)
        );
        assert_eq!(
            builds.get(),
            1,
            "descriptor replacement must not remount content"
        );
        let runtime = app.runtime(window).unwrap();
        let arena = runtime.arena();
        let installed = arena
            .get(popup.widget_id())
            .unwrap()
            .popup_anchor_region_for_overlay()
            .unwrap();
        let moved = runtime.resolve_popup_region_for_test(&installed).unwrap();
        assert_eq!(moved.origin.x - baseline.origin.x, 13.0);
        assert_eq!(moved.origin.y - baseline.origin.y, 7.0);
        drop(arena);
        paints.borrow_mut().clear();
        transform.set(openapp_geo::Affine::scale(0.0, 1.0));
        draw(&mut app, window);
        assert!(!open.peek(), "invalid owner resets the two-way binding");
        assert_eq!(app.runtime(window).unwrap().popup_stack_depth(), 0);
        assert_eq!(app.runtime(window).unwrap().focus().scope_stack_depth(), 0);
        assert_eq!(
            app.focused_widget(window),
            Some(owner),
            "prior focus restores after scope teardown"
        );
        assert!(
            !region_body_visible(app.runtime(window).unwrap()),
            "AX must evict the stale body in this frame"
        );
        assert!(
            paints.borrow().is_empty(),
            "stale last-frame geometry must never repaint the body"
        );
        assert!(
            app.runtime(window)
                .unwrap()
                .arena()
                .get(popup.widget_id())
                .is_none(),
            "runtime-owned popup reclaimed in same frame"
        );
        transform.set(openapp_geo::Affine::IDENTITY);
        draw(&mut app, window);
        open.set(true);
        draw(&mut app, window);
        draw(&mut app, window);
        assert!(region_body_visible(app.runtime(window).unwrap()));
        paints.borrow_mut().clear();
        app.runtime_mut(window).unwrap().remove_widget(owner);
        draw(&mut app, window);
        assert!(!open.peek());
        assert_eq!(app.runtime(window).unwrap().popup_stack_depth(), 0);
        assert_eq!(app.runtime(window).unwrap().focus().scope_stack_depth(), 0);
        assert!(!region_body_visible(app.runtime(window).unwrap()));
        assert!(
            paints.borrow().is_empty(),
            "removed owner has no stale popup paint"
        );
    });
}
#[test]
fn popup_region_refuses_another_receiving_runtime_by_owner_not_widget_id() {
    on_main(|| {
        setup();
        let window = WindowId::from_raw(NonZeroU64::new(60188).unwrap());
        let bounds = crate::GeometryBounds::default();
        let region = crate::PopupRegion::new(bounds.clone(), Some);
        let mut owner_runtime = Runtime::new(window);
        let owner_host = popup_when(Signal::new(false), || {
            PaintProbe(Rc::new(RefCell::new(Vec::new())))
        });
        let owner_token = owner_host.host.clone();
        // Window roots are pinned. Put the lifecycle host under a real measured
        // parent, as the other PopupWhen controls do, so its layout runs.
        let root = owner_runtime
            .insert_dyn_scoped(Box::new(Pane::new(RegionOwner {
                host: owner_host,
                bounds,
            })))
            .0;
        owner_runtime.set_root(root);
        tick(&mut owner_runtime);
        let owner = owner_token
            .id
            .read_only()
            .peek()
            .expect("owner host mounted");
        assert!(owner_runtime
            .resolve_popup_region_for_test(&region)
            .is_some());
        let check_recipient = |raw| {
            let mut recipient = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
            let open = Signal::new(true);
            let paints = Rc::new(RefCell::new(Vec::new()));
            let paint = paints.clone();
            let builds = Rc::new(Cell::new(0));
            let count = builds.clone();
            let host = popup_when(open.clone(), move || {
                count.set(count.get() + 1);
                RegionBody(paint.clone())
            })
            .anchor_region(region.clone())
            .autofocus();
            let token = host.host.clone();
            let root = recipient
                .insert_dyn_scoped(Box::new(Pane::new(RegionOwner {
                    host,
                    bounds: crate::GeometryBounds::default(),
                })))
                .0;
            recipient.set_root(root);
            tick(&mut recipient);
            assert_ne!(
                token.id.read_only().peek().unwrap().raw(),
                owner.raw(),
                "live arenas mint process-unique ids; the refusal keys on the owner, not the id"
            );
            assert_eq!(
                builds.get(),
                1,
                "the actual host attempted installation before owner refusal"
            );
            assert!(
                !open.peek(),
                "recipient window {raw}: the foreign region popup must be refused"
            );
            assert_eq!(recipient.popup_stack_depth(), 0);
            assert_eq!(recipient.focus().scope_stack_depth(), 0);
            assert!(!region_body_visible(&recipient));
            assert!(paints.borrow().is_empty());
        };
        check_recipient(window.raw().get() + 1); // live owner, wrong native window
        drop(owner_runtime);
        // A native WindowId may be reused after teardown, not concurrently by
        // two Runtime instances registered in the same per-window services.
        check_recipient(window.raw().get()); // withdrawn owner, reused window/id
    });
}

#[test]
fn direct_and_caller_owned_static_region_popups_drop_stale_surfaces() {
    on_main(|| {
        setup();
        for runtime_owned in [true, false] {
            let window = WindowId::from_raw(
                NonZeroU64::new(if runtime_owned { 60190 } else { 60191 }).unwrap(),
            );
            let mut runtime = Runtime::new(window);
            let bounds = crate::GeometryBounds::default();
            let region = crate::PopupRegion::new(bounds.clone(), Some).trailing_point();
            let host = popup_when(Signal::new(false), || {
                PaintProbe(Rc::new(RefCell::new(Vec::new())))
            });
            let token = host.host.clone();
            let transform = Signal::new(openapp_geo::Affine::IDENTITY);
            let root = runtime
                .insert_dyn_scoped(Box::new(RegionParent {
                    pane: Pane::new(RegionOwner { host, bounds }),
                    transform: transform.clone(),
                }))
                .0;
            runtime.set_root(root);
            tick(&mut runtime);
            let owner = token.id.read_only().peek().unwrap();
            runtime.set_focus(Some(owner));
            let paints = Rc::new(RefCell::new(Vec::new()));
            let dismissed = Rc::new(Cell::new(0));
            let count = dismissed.clone();
            let popup = Popup::new(RegionBody(paints.clone()))
                .anchor_region(region)
                .autofocus();
            let id = if runtime_owned {
                // Direct public installation, with no PopupWhen binding/reset.
                runtime.push_popup(popup, crate::OverlayOrigin::Node(owner))
            } else {
                // Existing caller-owned entry route: the runtime must hide it
                // without reclaiming storage belonging to its caller.
                let widget = runtime.insert_dyn_scoped(Box::new(popup)).0;
                runtime.push_popup_entry(
                    widget,
                    crate::runtime::PopupLayoutOwner::WrapperContent,
                    crate::OverlayDismissPolicy::default(),
                    None,
                    Box::new(move |reason| {
                        assert_eq!(reason, PopupDismissReason::AnchorUnmounted);
                        count.set(count.get() + 1);
                    }),
                    crate::OverlayOrigin::Node(owner),
                )
            };
            tick(&mut runtime);
            assert!(region_body_visible(&runtime));
            assert!(!paints.borrow().is_empty());
            assert_eq!(
                runtime.focus().scope_stack_depth(),
                usize::from(runtime_owned)
            );
            paints.borrow_mut().clear();
            transform.set(openapp_geo::Affine::scale(0.0, 1.0));
            tick(&mut runtime);
            assert_eq!(runtime.popup_stack_depth(), 0);
            assert_eq!(runtime.focus().scope_stack_depth(), 0);
            assert_eq!(
                runtime.focus().focused().map(|handle| handle.id()),
                Some(owner)
            );
            assert!(
                !region_body_visible(&runtime),
                "static popup has no stale AX surface"
            );
            assert!(
                paints.borrow().is_empty(),
                "static popup has no stale paint"
            );
            assert_eq!(
                runtime.arena().get(id.widget_id()).is_some(),
                !runtime_owned,
                "only runtime-owned storage is reclaimed"
            );
            if !runtime_owned {
                assert_eq!(dismissed.get(), 1);
            }
            tick(&mut runtime);
            assert!(!region_body_visible(&runtime));
            assert!(paints.borrow().is_empty());
        }
    });
}

#[test]
fn lower_e_shared_popup_options_preserve_offset_delivery_focus_and_resets() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let reset = Signal::new(0_u32);
        let target = WidgetId::from_raw(NonZeroU64::new(777).unwrap());
        let options = crate::PopupOptions::new()
            .anchor(PopupAnchor::AtPoint(openapp_geo::Point::new(30.0, 40.0)))
            .offset(openapp_geo::Point::new(7.0, 9.0))
            .outside_click_delivery(crate::OutsideClickDelivery::Anywhere)
            .restore_focus_to(crate::WidgetHandle::<dyn Widget>::from_id(target))
            .reset_on_dismiss(reset.clone(), 42_u32)
            .dismiss_on_escape(false);
        let direct =
            Popup::new(PaintProbe(Rc::new(RefCell::new(Vec::new())))).options(options.clone());
        let expected = direct.anchor_source().peek();
        assert_eq!(
            expected,
            PopupAnchor::AtPoint(openapp_geo::Point::new(37.0, 49.0))
        );
        let host = popup_when(open.clone(), || {
            PaintProbe(Rc::new(RefCell::new(Vec::new())))
        })
        .options(
            crate::PopupOptions::new()
                .anchor(PopupAnchor::AtPoint(openapp_geo::Point::new(30.0, 40.0))),
        )
        .offset(openapp_geo::Point::new(7.0, 9.0))
        .outside_click_delivery(crate::OutsideClickDelivery::Anywhere)
        .restore_focus_to(crate::WidgetHandle::<dyn Widget>::from_id(target))
        .reset_on_dismiss(reset.clone(), 42_u32)
        .dismiss_on_escape(false);
        let mut app = WidgetApp::new_once(move || WidgetApp::root(Pane::new(host)));
        let window = app.primary_window();
        draw(&mut app, window);
        draw(&mut app, window);
        let id = app
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("host mounted");
        let mounted = app
            .runtime(window)
            .unwrap()
            .widget::<Popup>(id.widget_id())
            .unwrap();
        assert_eq!(mounted.anchor_source().peek(), expected);
        assert_eq!(
            mounted.outside_click_delivery,
            direct.outside_click_delivery
        );
        assert_eq!(mounted.restore_focus_target, direct.restore_focus_target);
        assert_eq!(mounted.dismiss_on_escape, direct.dismiss_on_escape);
        drop(mounted);
        assert!(app
            .runtime_mut(window)
            .unwrap()
            .dismiss_popup(id, PopupDismissReason::Programmatic));
        assert_eq!(reset.peek(), 42);
        assert!(!open.peek());
    });
}
