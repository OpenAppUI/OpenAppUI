//! Production inspector pane switching, resize, and minimize/restore behavior.
//! Tests use the real window-open dispatcher and WidgetApp runtime; paint
//! assertions inspect actual drawing, not self-suppressed inspector traces.

#![cfg(all(feature = "devtools", feature = "widget-body"))]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use openapp_devtools::DevToolsRoot;
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Dispatch a plain `Cmd+<digit>` `KeyDown` to `root` through its REAL
/// `Widget::handle` (`handle_key` maps Cmd+N (1..=4) → `set_active_tab(N-1)`).
fn dispatch_cmd_digit(root: &DevToolsRoot, digit: char) {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let event = openapp_platform::input_recipe::KeyDown {
        key: Key::Character(digit.to_string()),
        modifiers: Modifiers::NONE.with_cmd(true),
        repeat: false,
    }
    .build();
    let _ = root.handle(&mut ctx, &event);
}

// dr-02 re-point — pane switching works: ≥2 distinct core panes are reachable by
// the rail/hotkey successor of the removed tab strip (Cmd+1..4 → active_tab).
#[test]
fn devtools_window_supports_tabs_pane_switching() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let root = openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            });
            let mut seen = BTreeSet::new();
            seen.insert(root.active_tab());
            for digit in ['1', '2', '3', '4'] {
                dispatch_cmd_digit(&root, digit);
                seen.insert(root.active_tab());
            }
            assert!(
                seen.len() >= 2,
                "[dr-02, was P4.26m red_until_carrier=P4.27b] the DevTools shell \
                 must support pane switching: cycling Cmd+1..4 must make the \
                 active-pane reactive Signal take ≥2 distinct values. Got \
                 seen={seen:?}. Band-aid immunity: reverting the Cmd+N → \
                 set_active_tab arm collapses this to a single value → re-REDs."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=production inspector runtime resizes and paints at new bounds
#[test]
fn devtools_window_survives_resize() {
    on_main(|| {
        use openapp_platform::App as _;
        let mut inspector = common::lifecycle::Inspector::new();
        let size = openapp_geo::Size {
            width: 800.0,
            height: 500.0,
        };
        inspector
            .app
            .on_event(inspector.window, &UiEvent::Resize { new_size: size });
        assert!(inspector.paint(size) > 0, "resized inspector must paint");
        let root = inspector
            .app
            .runtime(inspector.window)
            .unwrap()
            .root()
            .unwrap();
        let bounds = inspector
            .app
            .bounds_snapshot(inspector.window)
            // D7: `bounds_snapshot` now returns `Option<Vec<..>>` (outer `None`
            // = App does not implement the probe). A `WidgetApp` under
            // `__test-support` always implements it.
            .expect("WidgetApp implements bounds_snapshot under __test-support")
            .into_iter()
            .find(|(id, _)| *id == root)
            .expect("root solved bounds")
            .1;
        assert_eq!(
            bounds.size, size,
            "paint must use the resized window bounds"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=minimize pauses actual inspector paint and restore schedules a frame
#[test]
fn devtools_window_pauses_paint_when_minimized() {
    on_main(|| {
        use openapp_platform::App as _;
        let mut inspector = common::lifecycle::Inspector::new();
        assert!(inspector.paint(common::lifecycle::SIZE) > 0);
        inspector.app.on_window_minimized(inspector.window, true);
        assert_eq!(inspector.paint(common::lifecycle::SIZE), 0);
        assert!(!inspector.app.window_needs_redraw(inspector.window));
        inspector.app.on_window_minimized(inspector.window, false);
        assert!(inspector.app.window_needs_redraw(inspector.window));
        assert!(inspector.paint(common::lifecycle::SIZE) > 0);
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=hidden dirty signals settle without repeated wakes while damage survives reveal
#[test]
fn minimized_dirty_window_parks_and_repaints_latest_signal_on_reveal() {
    use openapp_geo::Size;
    use openapp_paint::test_support::MockPainter;
    use openapp_platform::{App as _, NextWake, WindowId};
    use openapp_signals::Signal;
    use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    struct Probe {
        value: Signal<usize>,
        painted: Rc<Cell<usize>>,
    }
    impl Renderable for Probe {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            self.painted.set(self.value.get());
        }
    }
    impl Widget for Probe {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: self.value.get() as f32 + 1.0,
                height: 10.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    crate::common::on_main(|| {
        let saved = Rc::new(RefCell::new(None));
        let saved_build = saved.clone();
        let painted = Rc::new(Cell::new(usize::MAX));
        let painted_build = painted.clone();
        let mut app = WidgetApp::new_once(move || {
            let value = Signal::new(0usize);
            *saved_build.borrow_mut() = Some(value.clone());
            WidgetApp::root(Probe {
                value,
                painted: painted_build,
            })
        });
        let size = Size {
            width: 100.0,
            height: 100.0,
        };
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        assert_eq!(painted.get(), 0);
        let value = saved.borrow().as_ref().unwrap().clone();
        app.on_window_minimized(WindowId::MAIN, true);
        value.set(42);
        app.runtime(WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        for _ in 0..5 {
            assert!(
                matches!(app.about_to_wait(), NextWake::Idle),
                "hidden damage must not spin Soon"
            );
            assert!(!app.window_needs_redraw(WindowId::MAIN));
        }
        assert_eq!(painted.get(), 0, "hidden window did not paint");
        app.on_window_minimized(WindowId::MAIN, false);
        let wake = app.about_to_wait();
        assert!(matches!(wake, NextWake::Soon), "reveal wake: {wake:?}");
        assert!(app.window_needs_redraw(WindowId::MAIN));
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        assert_eq!(painted.get(), 42, "hidden signal update survives reveal");
        for _ in 0..3 {
            assert!(matches!(app.about_to_wait(), NextWake::Idle));
        }

        // A hidden source can still drive a visible subscriber through an
        // effect. Settling it must schedule that visible window's paint.
        let hidden_saved = Rc::new(RefCell::new(None));
        let hidden_build = hidden_saved.clone();
        let hidden_painted = Rc::new(Cell::new(usize::MAX));
        let hidden_paint_build = hidden_painted.clone();
        app = app.with_per_window_body(move |_| {
            let source = Signal::new(0usize);
            *hidden_build.borrow_mut() = Some(source.clone());
            Box::new(Probe {
                value: source,
                painted: hidden_paint_build.clone(),
            })
        });
        let second = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        app.window_created(
            second,
            &openapp_platform::WindowConfig::default(),
            &openapp_platform::window::empty_window_handle_for_test_support(second),
        );
        app.draw(second, &mut MockPainter::new(), size);
        let source = hidden_saved.borrow().as_ref().unwrap().clone();
        let effect_source = source.clone();
        let output = value.clone();
        let _effect = app
            .runtime(second)
            .unwrap()
            .scope_run(|| openapp_signals::guarded_effect(move || output.set(effect_source.get())));
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        app.on_window_minimized(second, true);
        source.set(7);
        assert!(
            matches!(app.about_to_wait(), NextWake::Soon),
            "hidden effect must wake visible subscriber"
        );
        assert!(app.window_needs_redraw(WindowId::MAIN));
        assert!(!app.window_needs_redraw(second));
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        assert_eq!(painted.get(), 7);
        assert_eq!(hidden_painted.get(), 0);
        for _ in 0..3 {
            assert!(matches!(app.about_to_wait(), NextWake::Idle));
        }
        app.on_window_minimized(second, false);
        assert!(matches!(app.about_to_wait(), NextWake::Soon));
        app.draw(second, &mut MockPainter::new(), size);
        assert_eq!(hidden_painted.get(), 7);
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=frameless hidden-inspector effects retain production trace suppression
#[test]
fn minimized_inspector_effects_do_not_feed_inspected_trace_ring() {
    use openapp_paint::test_support::MockPainter;
    use openapp_platform::{App as _, WindowId};
    use openapp_signals::Signal;
    crate::common::on_main(|| {
        let mut inspector = crate::common::lifecycle::Inspector::new();
        let source = inspector
            .app
            .runtime(inspector.window)
            .unwrap()
            .scope_run(|| Signal::new(0usize));
        let input = source.clone();
        let ran = std::rc::Rc::new(std::cell::Cell::new(usize::MAX));
        let effect_ran = ran.clone();
        let _effect = inspector
            .app
            .runtime(inspector.window)
            .unwrap()
            .scope_run(|| {
                openapp_signals::guarded_effect(move || {
                    let value = input.get();
                    effect_ran.set(value);
                    openapp_trace::event!("app::hidden_inspector_effect", "value" => value as u64);
                })
            });
        inspector.app.draw(
            WindowId::MAIN,
            &mut MockPainter::new(),
            crate::common::lifecycle::SIZE,
        );
        let count = || {
            openapp_devtools::with_current_subscriber(|subscriber| {
                subscriber
                    .records()
                    .filter(|record| record.name == "app::hidden_inspector_effect")
                    .count()
            })
            .unwrap()
        };
        let baseline = count();
        inspector.app.on_window_minimized(inspector.window, true);
        {
            let _guard = openapp_trace::DevToolsScopeGuard::new();
            source.set(1);
        }
        let _ = inspector.app.about_to_wait();
        assert_eq!(ran.get(), 1, "real hidden effect was settled");
        assert_eq!(
            count(),
            baseline,
            "hidden inspector effect must retain DevTools trace suppression"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=queued user Event panic is recovered during hidden frameless settlement, with subsequent delivery and reveal intact
#[test]
fn minimized_queued_event_panic_is_reported_and_next_delivery_survives() {
    use openapp_paint::test_support::MockPainter;
    use openapp_platform::{App as _, WindowId};
    use openapp_signals::Event;
    use openapp_trace::OwnedFieldValue;
    use openapp_widget::WidgetApp;
    use std::{cell::Cell, rc::Rc};
    on_main(|| {
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let mut app = WidgetApp::new_once(|| WidgetApp::root(openapp_widgets::text("Hidden app")));
        let size = common::lifecycle::SIZE;
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        let event = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .scope_run(Event::<bool>::new);
        let delivered = Rc::new(Cell::new(0));
        let observed = delivered.clone();
        let _subscription = app.runtime(WindowId::MAIN).unwrap().scope_run(|| {
            event.subscribe(move |should_panic| {
                if *should_panic {
                    panic!("hidden queued event panic witness");
                }
                observed.set(observed.get() + 1);
            })
        });
        // Finish registration work before hiding; the next delivery can only
        // occur through about_to_wait's frameless flush, never a draw.
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        app.on_window_minimized(WindowId::MAIN, true);
        event.fire(true);
        let _ = app.about_to_wait();
        openapp_devtools::with_current_subscriber(|subscriber| {
            let panics: Vec<_> = subscriber.records()
                .filter(|record| record.name == "signal::effect_panic")
                .collect();
            assert_eq!(panics.len(), 1, "hidden delivery emits exactly one recovered panic");
            let panic = panics[0];
            assert_eq!(panic.origin_window.raw(), WindowId::MAIN.raw().get());
            assert!(panic.fields.iter().any(|(key, value)| key == "panic_msg"
                && matches!(value, OwnedFieldValue::Str(s) if s == "hidden queued event panic witness")));
            assert!(panic.fields.iter().any(|(key, value)| key == "origin"
                && matches!(value, OwnedFieldValue::Str(s) if s == "event")));
            assert!(panic.fields.iter().any(|(key, value)| key == "event_id"
                && matches!(value, OwnedFieldValue::U64(id) if *id == event.id().as_u64())));
        }).expect("installed subscriber");
        event.fire(false);
        let _ = app.about_to_wait();
        assert_eq!(
            delivered.get(),
            1,
            "the next healthy delivery survives the panic"
        );
        assert!(!app.window_needs_redraw(WindowId::MAIN));
        app.on_window_minimized(WindowId::MAIN, false);
        assert!(app.window_needs_redraw(WindowId::MAIN));
        let mut painter = MockPainter::new();
        app.draw(WindowId::MAIN, &mut painter, size);
        assert!(
            painter.paragraph_calls().count() > 0,
            "revealed window paints its text normally"
        );
    });
}
