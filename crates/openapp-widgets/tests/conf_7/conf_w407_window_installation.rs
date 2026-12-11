//! Explicit receiving-window refusal, construction-scope and mutable-install witnesses.
use openapp_geo::Size;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::{current_scope, Signal, SignalScope};
use openapp_widget::{
    timeout, OverlayOrigin, PaintCtx, Renderable, TimerHandle, Widget, WidgetApp,
};
use openapp_widgets_testkit::{on_main, MockPainter};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
struct Plain;
impl Renderable for Plain {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Plain {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
fn panic_text(result: Result<(), Box<dyn std::any::Any + Send>>) -> String {
    let error = result.expect_err("a refused installation must panic in every build");
    error
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            error
                .downcast_ref::<&str>()
                .map(|value| (*value).to_owned())
        })
        .expect("installation refusal has a textual diagnostic")
}
#[test]
fn missing_receiving_window_refuses_before_running_the_factory() {
    on_main(|| {
        let mut app = WidgetApp::new(|| WidgetApp::root(Plain));
        let receiving_window = app.primary_window();
        app.on_window_close(receiving_window);
        assert!(!app.has_runtime(receiving_window));
        let ran = Rc::new(Cell::new(false));
        let witness = ran.clone();
        let message = panic_text(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || {
                let _ = app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                    witness.set(true);
                    Plain
                });
            },
        )));
        assert!(
            !ran.get(),
            "the missing receiver must be rejected before construction"
        );
        assert!(
            message.contains(&format!(
                "receiving window {}",
                receiving_window.raw().get()
            )) && message.contains("not live"),
            "refusal must name the missing receiving window: {message}"
        );
    });
}
#[test]
fn wrong_window_node_refusal_names_the_receiving_window() {
    on_main(|| {
        let mut app = WidgetApp::new(|| WidgetApp::root(Plain));
        let receiving_window = app.primary_window();
        let foreign = app.create_window(openapp_platform::WindowConfig::default());
        let runtime = app.runtime_mut(foreign).unwrap();
        let mut owner = None;
        for _ in 0..3 {
            owner = Some(runtime.insert_dyn_scoped(Box::new(Plain)).0);
        }
        let owner = owner.unwrap();
        assert!(app.runtime(foreign).unwrap().arena().get(owner).is_some());
        assert!(app
            .runtime(receiving_window)
            .unwrap()
            .arena()
            .get(owner)
            .is_none());
        let ran = Rc::new(Cell::new(false));
        let witness = ran.clone();
        let message = panic_text(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || {
                let _ =
                    app.with_detached(receiving_window, OverlayOrigin::Node(owner), move || {
                        witness.set(true);
                        Plain
                    });
            },
        )));
        assert!(
            !ran.get(),
            "wrong-window Node origin must be rejected before construction"
        );
        assert!(
            message.contains(&format!(
                "receiving window {}",
                receiving_window.raw().get()
            )) && message.contains("Node origin"),
            "refusal must identify both the origin and receiving window: {message}"
        );
    });
}

const VIEW: Size = Size {
    width: 240.0,
    height: 160.0,
};
const DELAY: Duration = Duration::from_millis(25);
struct ClockOverride(openapp_platform::clock_scope::ClockOwner);
impl ClockOverride {
    fn at(now: Instant) -> Self {
        let owner = openapp_platform::clock_scope::ClockOwner::new();
        owner.set(now);
        Self(owner)
    }
}

struct Probe {
    value: Signal<u32>,
    observed: Rc<Cell<u32>>,
    paints: Rc<Cell<u32>>,
    mounts: Rc<Cell<u32>>,
    _timer: Option<TimerHandle>,
}
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert!(
            bounds.size.width > 0.0 && bounds.size.height > 0.0,
            "the ordinary presenter must have actual committed geometry"
        );
        self.observed.set(self.value.get());
        self.paints.set(self.paints.get() + 1);
    }
}
impl Widget for Probe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ExplicitWindowInstallProbe"
    }
    fn mount(&self, _: &openapp_widget::MountCtx<'_>) {
        self.mounts.set(self.mounts.get() + 1);
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(40.0))
            .with_height(openapp_widget::Dimension::Px(20.0))
    }
}
fn mounted_probes(app: &WidgetApp, window: WindowId) -> usize {
    let runtime = app.runtime(window).expect("live receiver");
    let arena = runtime.arena();
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter(|(id, bounds)| {
            let matches = arena
                .get(*id)
                .is_some_and(|widget| widget.type_name() == "ExplicitWindowInstallProbe");
            if matches {
                assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
            }
            matches
        })
        .count()
}

#[test]
fn explicit_receiver_owns_factory_signal_scope_and_timeout() {
    on_main(|| {
        let now = Instant::now();
        let _clock = ClockOverride::at(now);
        let mut app = WidgetApp::new(|| WidgetApp::root(Plain));
        let primary = app.primary_window();
        let receiver = app.create_window(WindowConfig::default());
        assert_ne!(receiver, primary);
        app.set_body(receiver, || WidgetApp::root(Plain));
        app.draw(receiver, &mut MockPainter::new(), VIEW);
        let expected_scope = app.runtime(receiver).unwrap().scope_run(current_scope);
        let primary_scope = app.runtime(primary).unwrap().scope_run(current_scope);
        assert!(expected_scope.is_some());
        assert_ne!(
            expected_scope, primary_scope,
            "distinct runtime signal scopes are the premise"
        );
        let built = Rc::new(Cell::new(0));
        let mounts = Rc::new(Cell::new(0));
        let observed = Rc::new(Cell::new(u32::MAX));
        let paints = Rc::new(Cell::new(0));
        let fired = Rc::new(Cell::new(0));
        let captured_scope = Rc::new(Cell::new(None));
        let build_count = built.clone();
        let mount_count = mounts.clone();
        let output = observed.clone();
        let paint_count = paints.clone();
        let fired_count = fired.clone();
        let scope = captured_scope.clone();
        // Deliberately install while another signal scope is ambient. The
        // receiving Runtime must replace it for the complete factory call.
        let unrelated = SignalScope::new();
        let unrelated_scope = unrelated.run(current_scope);
        assert_ne!(unrelated_scope, expected_scope);
        let mut app = unrelated.run(|| {
            app.with_detached(receiver, OverlayOrigin::Window, move || {
                build_count.set(build_count.get() + 1);
                scope.set(current_scope());
                let value = Signal::new(0u32);
                let next = value.clone();
                let timer = timeout(DELAY, move || {
                    fired_count.set(fired_count.get() + 1);
                    next.set(7);
                });
                Probe {
                    value,
                    observed: output,
                    paints: paint_count,
                    mounts: mount_count,
                    _timer: Some(timer),
                }
            })
        });
        assert_eq!(captured_scope.get(), expected_scope);
        assert_eq!(built.get(), 1);
        app.draw(primary, &mut MockPainter::new(), VIEW);
        assert_eq!(
            observed.get(),
            u32::MAX,
            "drawing the other window cannot paint this presenter"
        );
        app.draw(receiver, &mut MockPainter::new(), VIEW);
        assert_eq!(observed.get(), 0);
        assert!(paints.get() > 0);
        assert_eq!(mounts.get(), 1);
        assert_eq!(mounted_probes(&app, primary), 0);
        assert_eq!(mounted_probes(&app, receiver), 1);
        assert_eq!(
            app.runtime(receiver).unwrap().advance_intervals_at(now),
            (false, Some(now + DELAY))
        );
        // Advance the ambient clock with the supplied registry tick, so the
        // subsequent normal draws observe the same monotonic time.
        _clock.0.set(now + DELAY);
        assert_eq!(
            app.runtime(primary)
                .unwrap()
                .advance_intervals_at(now + DELAY),
            (false, None)
        );
        assert_eq!(
            fired.get(),
            0,
            "advancing the wrong window cannot fire the factory timer"
        );
        assert_eq!(
            app.runtime(receiver)
                .unwrap()
                .advance_intervals_at(now + DELAY),
            (true, None)
        );
        assert_eq!(fired.get(), 1);
        let before = paints.get();
        app.draw(primary, &mut MockPainter::new(), VIEW);
        assert_eq!(
            paints.get(),
            before,
            "receiver signal invalidation must not paint in the primary window"
        );
        app.draw(receiver, &mut MockPainter::new(), VIEW);
        assert_eq!(
            observed.get(),
            7,
            "the timer's live signal reaches the ordinary receiver paint path"
        );
        assert!(paints.get() > before);
        assert_eq!(
            app.runtime(receiver)
                .unwrap()
                .advance_intervals_at(now + DELAY),
            (false, None)
        );
        assert_eq!(fired.get(), 1);
        assert_eq!(
            built.get(),
            1,
            "drawing and updating do not rerun the factory"
        );
        assert_eq!(mounts.get(), 1);
    });
}

#[test]
fn mutable_install_mounts_into_a_secondary_window_after_startup() {
    on_main(|| {
        let mut app = WidgetApp::new(|| WidgetApp::root(Plain));
        let primary = app.primary_window();
        app.draw(primary, &mut MockPainter::new(), VIEW);
        assert!(app.runtime(primary).unwrap().root().is_some());
        let receiver = app.create_window(WindowConfig::default());
        app.set_body(receiver, || WidgetApp::root(Plain));
        app.draw(receiver, &mut MockPainter::new(), VIEW);
        let root = app
            .runtime(receiver)
            .unwrap()
            .root()
            .expect("secondary body painted before installation");
        assert_eq!(mounted_probes(&app, receiver), 0);
        let built = Rc::new(Cell::new(0));
        let mounts = Rc::new(Cell::new(0));
        let observed = Rc::new(Cell::new(u32::MAX));
        let paints = Rc::new(Cell::new(0));
        let build_count = built.clone();
        let mount_count = mounts.clone();
        let output = observed.clone();
        let paint_count = paints.clone();
        // This is an imperative call on the already-running app, with a live
        // receiver-local Node origin. No consuming builder or rebuilt app.
        app.install_detached(receiver, OverlayOrigin::Node(root), move || {
            build_count.set(build_count.get() + 1);
            Probe {
                value: Signal::new(17),
                observed: output,
                paints: paint_count,
                mounts: mount_count,
                _timer: None,
            }
        });
        assert_eq!(built.get(), 1);
        app.draw(primary, &mut MockPainter::new(), VIEW);
        assert_eq!(observed.get(), u32::MAX);
        app.draw(receiver, &mut MockPainter::new(), VIEW);
        assert_eq!(observed.get(), 17);
        assert!(paints.get() > 0);
        assert_eq!(mounted_probes(&app, primary), 0);
        assert_eq!(mounted_probes(&app, receiver), 1);
        assert_eq!(
            app.runtime(receiver).unwrap().root(),
            Some(root),
            "installation preserves the existing body"
        );
        app.draw(receiver, &mut MockPainter::new(), VIEW);
        assert_eq!(built.get(), 1);
        assert_eq!(mounts.get(), 1);
    });
}
