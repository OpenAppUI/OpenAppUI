//! Current-API witnesses for signal-owned popup lifetime and receiving-window identity.
use openapp_geo::{Insets, LayoutDirection, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_widget::WidgetInternals;
use openapp_widget::{
    crossfade_from, dynamic, popup_when, PaintCtx, Renderable, Sizable, Widget, WidgetApp,
};
use openapp_widgets::{column, text, with_theme, Styled};
use openapp_widgets_testkit::on_main;
use std::{
    cell::{Cell, RefCell},
    num::NonZeroU64,
    rc::Rc,
};
const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
}
fn window(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}
fn draw(app: &mut WidgetApp, id: WindowId) {
    app.draw(
        id,
        &mut openapp_paint::test_support::MockPainter::new(),
        VIEW,
    );
}
fn settle(app: &mut WidgetApp, id: WindowId) {
    for _ in 0..3 {
        draw(app, id);
    }
}

#[test]
fn one_open_signal_mounts_independently_in_two_actual_windows() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let builds_a = Rc::new(Cell::new(0));
        let builds_b = Rc::new(Cell::new(0));
        let mut app = WidgetApp::new_once(|| WidgetApp::root(column()));
        let a = window(40101);
        let b = window(40102);
        for (id, label, calls) in [
            (a, "first", builds_a.clone()),
            (b, "second", builds_b.clone()),
        ] {
            let open = open.clone();
            app.set_body(id, move || {
                WidgetApp::root(column().child(popup_when(open, move || {
                    calls.set(calls.get() + 1);
                    text(label)
                })))
            });
            app.window_created(
                id,
                &WindowConfig::default(),
                &openapp_platform::window::empty_window_handle_for_test_support(id),
            );
            settle(&mut app, id);
            assert_eq!(app.runtime(id).unwrap().popup_stack_depth(), 0);
        }
        assert_ne!(
            {
                (app.runtime(a).unwrap())
                    .find(openapp_platform::query::Query::type_name("PopupWhen"))
            },
            {
                (app.runtime(b).unwrap())
                    .find(openapp_platform::query::Query::type_name("PopupWhen"))
            },
            "live arenas mint process-unique ids, so the two hosts never share one"
        );
        open.set(true);
        settle(&mut app, a);
        settle(&mut app, b);
        assert_eq!(
            app.runtime(a).unwrap().popup_stack_depth(),
            1,
            "first receiver mounts once"
        );
        assert_eq!(
            app.runtime(b).unwrap().popup_stack_depth(),
            1,
            "a different Runtime must not reuse the first window's binding slot"
        );
        assert_eq!((builds_a.get(), builds_b.get()), (1, 1));
        for id in [a, b] {
            let runtime = app.runtime(id).unwrap();
            let popup = runtime.popup_stack_topmost_id().unwrap();
            assert!(
                runtime.arena().get(popup.widget_id()).is_some(),
                "each popup resolves in its own arena"
            );
        }
        open.set(false);
        settle(&mut app, a);
        settle(&mut app, b);
        assert_eq!(app.runtime(a).unwrap().popup_stack_depth(), 0);
        assert_eq!(app.runtime(b).unwrap().popup_stack_depth(), 0);
    });
}

#[test]
fn a_surviving_popup_closes_when_open_turns_false_while_its_sole_host_stays_absent() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let show = Signal::new(true);
        let mut app = WidgetApp::new_once({
            let open = open.clone();
            let show = show.clone();
            move || {
                WidgetApp::root(column().child(dynamic(show, (), move |shown, _| {
                    let mut body = column();
                    if *shown {
                        body = body.child(popup_when(open.clone(), || text("survivor")));
                    }
                    body
                })))
            }
        });
        let id = app.primary_window();
        settle(&mut app, id);
        assert_eq!(
            {
                (app.runtime(id).unwrap())
                    .find(openapp_platform::query::Query::type_name("PopupWhen"))
            }
            .len(),
            1
        );
        open.set(true);
        settle(&mut app, id);
        let popup = app
            .runtime(id)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("opened popup");
        show.set(false);
        settle(&mut app, id);
        assert!(
            {
                (app.runtime(id).unwrap())
                    .find(openapp_platform::query::Query::type_name("PopupWhen"))
            }
            .is_empty(),
            "the actual host was physically removed"
        );
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_topmost_id(),
            Some(popup),
            "default-centered popup survival is the existing preserved contract"
        );
        assert!(open.peek());
        open.set(false);
        settle(&mut app, id);
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_depth(),
            0,
            "the binding must close its surviving popup without re-adding a host"
        );
        assert!({
            (app.runtime(id).unwrap()).find(openapp_platform::query::Query::type_name("PopupWhen"))
        }
        .is_empty());
        open.set(true);
        settle(&mut app, id);
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_depth(),
            0,
            "a closed orphan binding must not recreate a presenter without a host"
        );
    });
}

struct ThemeProbe(Rc<RefCell<Vec<Color>>>);
impl Renderable for ThemeProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let color = ctx.app_theme().primary;
        self.0.borrow_mut().push(color);
        ctx.painter.fill_rect(bounds, &Paint::Solid(color));
    }
}
impl Widget for ThemeProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}
#[test]
fn retained_crossfade_replacement_reuses_popup_and_refreshes_its_declaring_host() {
    on_main(|| {
        let _clock = openapp_platform::clock_scope::ClockOwner::new();
        _clock.set(std::time::Instant::now());
        setup();
        let prefs = AccessibilityPreferences::signal();
        struct Restore(AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(prefs.peek());
        let mut options = prefs.peek();
        options.reduce_motion = false;
        AccessibilityPreferences::set_system_for_test(options);
        let open = Signal::new(false);
        let key = Signal::new(0_u32);
        let painted = Rc::new(RefCell::new(Vec::new()));
        let builds = Rc::new(Cell::new(0));
        let before = Color::rgb(11, 71, 137);
        let after = Color::rgb(161, 43, 29);
        let mut app = WidgetApp::new_once({
            let open = open.clone();
            let key = key.clone();
            let painted = painted.clone();
            let builds = builds.clone();
            move || {
                WidgetApp::root(column().child(crossfade_from(key, move |key| {
                    let mut theme = Theme::light();
                    theme.primary = if *key == 0 { before } else { after };
                    let painted = painted.clone();
                    let builds = builds.clone();
                    with_theme(
                        ThemeSpec::from(theme),
                        popup_when(open.clone(), move || {
                            builds.set(builds.get() + 1);
                            ThemeProbe(painted.clone())
                        }),
                    )
                })))
            }
        });
        let id = app.primary_window();
        settle(&mut app, id);
        let old_host = {
            (app.runtime(id).unwrap()).find(openapp_platform::query::Query::type_name("PopupWhen"))
        };
        assert_eq!(old_host.len(), 1);
        open.set(true);
        settle(&mut app, id);
        let popup = app
            .runtime(id)
            .unwrap()
            .popup_stack_topmost_id()
            .expect("opened popup");
        assert_eq!(
            painted.borrow().last(),
            Some(&before),
            "initial real paint inherits its declaring scope"
        );
        painted.borrow_mut().clear();
        key.set(1);
        draw(&mut app, id); // no animation advance: old and incoming trees coexist
        let current = {
            (app.runtime(id).unwrap()).find(openapp_platform::query::Query::type_name("PopupWhen"))
        };
        assert_eq!(
            current.len(),
            2,
            "the outgoing host stays resident during the actual fade"
        );
        assert!(current.contains(&old_host[0]));
        assert!(app.runtime(id).unwrap().has_active_animations());
        assert_eq!(app.runtime(id).unwrap().popup_stack_depth(), 1);
        assert_eq!(
            app.runtime(id).unwrap().popup_stack_topmost_id(),
            Some(popup)
        );
        assert_eq!(
            builds.get(),
            1,
            "replacement must not rebuild live popup content"
        );
        assert_eq!(
            painted.borrow().last(),
            Some(&after),
            "the same live popup must inherit the incoming host, not the retained outgoing host"
        );
    });
}

#[test]
fn directional_remint_keeps_public_and_effective_targets_coherent() {
    on_main(|| {
        setup();

        let _clock = openapp_platform::clock_scope::ClockOwner::new();
        _clock.set(std::time::Instant::now());
        let prefs = AccessibilityPreferences::signal();
        struct Restore(AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(prefs.peek());
        let mut options = prefs.peek();
        options.reduce_motion = false;
        AccessibilityPreferences::set_system_for_test(options);
        for explicit in [false, true] {
            let open = Signal::new(false);
            let key = Signal::new(0_u32);
            let target = Signal::new(None::<WidgetId>);
            let mut app = WidgetApp::new_once({
                let open = open.clone();
                let key = key.clone();
                let target = target.clone();
                move || {
                    WidgetApp::root(column().child(crossfade_from(key, move |_| {
                        let host = popup_when(open.clone(), || text("directional popup"))
                            .anchor(openapp_widget::PopupAnchor::below());
                        if explicit {
                            host.anchor_target(target.clone())
                        } else {
                            host
                        }
                    })))
                }
            });
            let id = app.primary_window();
            let explicit_target = app.runtime(id).unwrap().root().unwrap();
            target.set(Some(explicit_target)); // an actual connected receiving-window node
            settle(&mut app, id);
            let old_host = {
                (app.runtime(id).unwrap())
                    .find(openapp_platform::query::Query::type_name("PopupWhen"))
            }[0];
            open.set(true);
            settle(&mut app, id);
            let popup_id = app.runtime(id).unwrap().popup_stack_topmost_id().unwrap();
            let assert_target = |app: &WidgetApp, expected| {
                let runtime = app.runtime(id).unwrap();
                let arena = runtime.arena();
                let widget = arena.get(popup_id.widget_id()).unwrap();
                let popup = (widget as &dyn std::any::Any)
                    .downcast_ref::<openapp_widget::Popup>()
                    .unwrap();
                assert_eq!(
                    popup.anchor_target_id(),
                    Some(expected),
                    "public target names the actual owner"
                );
                assert_eq!(
                    widget.popup_anchor_target_for_overlay_paint(),
                    Some(expected),
                    "effective placement and the public target agree"
                );
            };
            assert_target(
                &app,
                if explicit {
                    explicit_target
                } else {
                    implicit_owner(&app, id, old_host)
                },
            );
            key.set(1);
            draw(&mut app, id);
            let current = {
                (app.runtime(id).unwrap())
                    .find(openapp_platform::query::Query::type_name("PopupWhen"))
            };
            assert_eq!(
                current.len(),
                2,
                "actual retained outgoing and incoming hosts"
            );
            let incoming = *current
                .iter()
                .find(|candidate| **candidate != old_host)
                .unwrap();
            assert_eq!(
                app.runtime(id).unwrap().popup_stack_topmost_id(),
                Some(popup_id)
            );
            assert_target(
                &app,
                if explicit {
                    explicit_target
                } else {
                    implicit_owner(&app, id, incoming)
                },
            );
        }
    });
}

// Implicit targets follow PopupWhen's live parent.
fn implicit_owner(app: &WidgetApp, window: WindowId, host: WidgetId) -> WidgetId {
    let runtime = app.runtime(window).unwrap();
    let root = runtime.root().unwrap();
    if root == host {
        return host;
    }
    let arena = runtime.arena();
    let mut pending = vec![root];
    while let Some(parent) = pending.pop() {
        let mut children = Vec::new();
        arena.get(parent).unwrap().children(&mut children);
        if children.contains(&host) {
            return parent;
        }
        pending.extend(children);
    }
    panic!("declaring host must be connected to a live parent")
}

fn assert_below_live_target(
    app: &WidgetApp,
    window: WindowId,
    popup_id: openapp_widget::PopupId,
    target_id: WidgetId,
) {
    let runtime = app.runtime(window).unwrap();
    assert_eq!(
        runtime.direction(),
        LayoutDirection::Ltr,
        "explicit LTR geometry premise"
    );
    let arena = runtime.arena();
    let widget = arena.get(popup_id.widget_id()).expect("same live popup");
    let popup = (widget as &dyn std::any::Any)
        .downcast_ref::<openapp_widget::Popup>()
        .unwrap();
    assert_eq!(
        popup.anchor_target_id(),
        Some(target_id),
        "public required owner follows the current directional anchor"
    );
    assert_eq!(
        widget.popup_anchor_target_for_overlay_paint(),
        Some(target_id),
        "effective and public required targets agree"
    );
    assert_eq!(
        widget.popup_anchor_for_overlay_paint(),
        Some(openapp_widget::PopupAnchor::below())
    );
    let target = runtime
        .bounds_for_test_support()
        .get(target_id)
        .expect("committed live target");
    let actual = runtime
        .bounds_for_test_support()
        .get(popup_id.widget_id())
        .expect("committed popup");
    assert!(
        target.origin.x > 0.0 && target.origin.y > 0.0,
        "offset host geometry distinguishes the real owner from the no-target origin"
    );
    assert!(actual.size.width > 0.0 && actual.size.height > 0.0);
    let expected =
        openapp_geo::space::Point::new(target.origin.x, target.origin.y + target.size.height);
    assert!(expected.x + actual.size.width <= VIEW.width && expected.y + actual.size.height <= VIEW.height,
        "below fits without flip or clamp, so the literal committed-target equation is authoritative");
    assert_eq!(
        actual.origin, expected,
        "actual placement follows the committed current host rectangle"
    );
}

#[test]
fn reactive_center_to_directional_anchor_acquires_and_releases_its_implicit_owner() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let shown = Signal::new(true);
        let anchor = Signal::new(openapp_widget::PopupAnchor::window_center());
        let builds = Rc::new(Cell::new(0));
        let mut app = WidgetApp::new_once({
            let open = open.clone();
            let shown = shown.clone();
            let anchor = anchor.clone();
            let builds = builds.clone();
            move || {
                WidgetApp::root(
                    column()
                        .padding(Insets::uniform(40.0))
                        .width(VIEW.width)
                        .height(VIEW.height)
                        .child(dynamic(shown, (), move |shown, _| {
                            let mut body = column();
                            if *shown {
                                let builds = builds.clone();
                                body = body.child(
                                    popup_when(open.clone(), move || {
                                        builds.set(builds.get() + 1);
                                        ThemeProbe(Rc::new(RefCell::new(Vec::new())))
                                    })
                                    .anchor(anchor.clone()),
                                );
                            }
                            body
                        })),
                )
            }
        });
        let window = app.primary_window();
        app.set_layout_direction(window, LayoutDirection::Ltr);
        settle(&mut app, window);
        let host = {
            (app.runtime(window).unwrap())
                .find(openapp_platform::query::Query::type_name("PopupWhen"))
        }[0];
        open.set(true);
        settle(&mut app, window);
        let popup_id = app
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .unwrap();
        assert_eq!(
            app.runtime(window)
                .unwrap()
                .widget::<openapp_widget::Popup>(popup_id.widget_id())
                .unwrap()
                .anchor_target_id(),
            None,
            "centered mount has no implicit required owner"
        );
        anchor.set(openapp_widget::PopupAnchor::below());
        settle(&mut app, window);
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(popup_id)
        );
        assert_eq!(
            builds.get(),
            1,
            "anchor changes preserve the original popup body"
        );
        assert_below_live_target(&app, window, popup_id, implicit_owner(&app, window, host));
        anchor.set(openapp_widget::PopupAnchor::window_center());
        settle(&mut app, window);
        {
            let runtime = app.runtime(window).unwrap();
            let popup = runtime
                .widget::<openapp_widget::Popup>(popup_id.widget_id())
                .unwrap();
            assert_eq!(
                popup.anchor_target_id(),
                None,
                "a centered popup must not retain a dormant implicit severance owner"
            );
            assert_eq!(popup.popup_anchor_target_for_overlay_paint(), None);
        }
        shown.set(false);
        settle(&mut app, window);
        assert!({
            (app.runtime(window).unwrap())
                .find(openapp_platform::query::Query::type_name("PopupWhen"))
        }
        .is_empty());
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(popup_id),
            "returning to center restores the existing host-gone survival contract"
        );
        assert!(open.peek());
        open.set(false);
        settle(&mut app, window);
        assert_eq!(app.runtime(window).unwrap().popup_stack_depth(), 0);
    });
}

#[test]
fn centered_popup_remint_with_directional_anchor_uses_the_committed_incoming_host() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let generation = Signal::new(0u32);
        let builds = Rc::new(Cell::new(0));
        let mut app = WidgetApp::new_once({
            let open = open.clone();
            let generation = generation.clone();
            let builds = builds.clone();
            move || {
                WidgetApp::root(
                    column()
                        .padding(Insets::uniform(40.0))
                        .width(VIEW.width)
                        .height(VIEW.height)
                        .child(dynamic(generation, (), move |generation, _| {
                            let anchor = if *generation == 0 {
                                openapp_widget::PopupAnchor::window_center()
                            } else {
                                openapp_widget::PopupAnchor::below()
                            };
                            let inset = if *generation == 0 { 8.0 } else { 24.0 };
                            let builds = builds.clone();
                            column().padding(Insets::uniform(inset)).child(
                                popup_when(open.clone(), move || {
                                    builds.set(builds.get() + 1);
                                    ThemeProbe(Rc::new(RefCell::new(Vec::new())))
                                })
                                .anchor(anchor),
                            )
                        })),
                )
            }
        });
        let window = app.primary_window();
        app.set_layout_direction(window, LayoutDirection::Ltr);
        settle(&mut app, window);
        let old_host = {
            (app.runtime(window).unwrap())
                .find(openapp_platform::query::Query::type_name("PopupWhen"))
        }[0];
        let old_rect = app
            .runtime(window)
            .unwrap()
            .bounds_for_test_support()
            .get(old_host)
            .unwrap();
        open.set(true);
        settle(&mut app, window);
        let popup_id = app
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .unwrap();
        assert_eq!(
            app.runtime(window)
                .unwrap()
                .widget::<openapp_widget::Popup>(popup_id.widget_id())
                .unwrap()
                .anchor_target_id(),
            None
        );
        generation.set(1);
        settle(&mut app, window);
        let current = {
            (app.runtime(window).unwrap())
                .find(openapp_platform::query::Query::type_name("PopupWhen"))
        };
        assert_eq!(current.len(), 1, "Dynamic physically replaces the old host");
        let incoming = current[0];
        assert_ne!(incoming, old_host);
        assert!(app.runtime(window).unwrap().arena().get(old_host).is_none());
        let incoming_rect = app
            .runtime(window)
            .unwrap()
            .bounds_for_test_support()
            .get(incoming)
            .unwrap();
        assert_ne!(
            incoming_rect.origin, old_rect.origin,
            "replacement has distinct committed placement"
        );
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(popup_id)
        );
        assert_eq!(
            builds.get(),
            1,
            "replacement rebinds without rebuilding the open popup"
        );
        assert_below_live_target(
            &app,
            window,
            popup_id,
            implicit_owner(&app, window, incoming),
        );
    });
}

#[test]
fn explicit_target_stays_authoritative_from_center_through_directional_anchor_changes() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let anchor = Signal::new(openapp_widget::PopupAnchor::window_center());
        let target = Signal::new(None::<WidgetId>);
        let builds = Rc::new(Cell::new(0));
        let mut app = WidgetApp::new_once({
            let open = open.clone();
            let anchor = anchor.clone();
            let target = target.clone();
            let builds = builds.clone();
            move || {
                WidgetApp::root(
                    column()
                        .padding(Insets::uniform(40.0))
                        .width(VIEW.width)
                        .height(VIEW.height)
                        .child(
                            popup_when(open, move || {
                                builds.set(builds.get() + 1);
                                ThemeProbe(Rc::new(RefCell::new(Vec::new())))
                            })
                            .anchor(anchor)
                            .anchor_target(target),
                        )
                        .child(ThemeProbe(Rc::new(RefCell::new(Vec::new())))),
                )
            }
        });
        let window = app.primary_window();
        app.set_layout_direction(window, LayoutDirection::Ltr);
        settle(&mut app, window);
        let host = {
            (app.runtime(window).unwrap())
                .find(openapp_platform::query::Query::type_name("PopupWhen"))
        }[0];
        let declared = {
            let runtime = app.runtime(window).unwrap();
            let root = runtime.root().unwrap();
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena.get(root).unwrap().children(&mut children);
            assert_eq!(
                children.len(),
                2,
                "ordinary popup host plus a separate real target"
            );
            assert_eq!(children[0], host);
            children[1]
        };
        assert_ne!(
            declared, host,
            "the explicit node must differ from the implicit host"
        );
        target.set(Some(declared));
        open.set(true);
        settle(&mut app, window);
        let popup_id = app
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .unwrap();
        let assert_explicit =
            |app: &WidgetApp| {
                let runtime = app.runtime(window).unwrap();
                let popup = runtime
                    .widget::<openapp_widget::Popup>(popup_id.widget_id())
                    .unwrap();
                assert_eq!(popup.anchor_target_id(), Some(declared),
                "an explicitly supplied live target stays the required owner even while centered");
                assert_eq!(
                    popup.popup_anchor_target_for_overlay_paint(),
                    Some(declared)
                );
            };
        assert_explicit(&app);
        anchor.set(openapp_widget::PopupAnchor::below());
        settle(&mut app, window);
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(popup_id)
        );
        assert_eq!(
            builds.get(),
            1,
            "anchor changes retain the existing popup body"
        );
        {
            let bounds = app.runtime(window).unwrap().bounds_for_test_support();
            let explicit = bounds.get(declared).unwrap();
            let implicit = bounds.get(host).unwrap();
            assert!(explicit.size.height > 0.0);
            assert_ne!(
                explicit.origin.y + explicit.size.height,
                implicit.origin.y + implicit.size.height,
                "the explicit target's below placement differs from the implicit zero-slot host"
            );
        }
        assert_below_live_target(&app, window, popup_id, declared);
        anchor.set(openapp_widget::PopupAnchor::window_center());
        settle(&mut app, window);
        assert_eq!(
            app.runtime(window).unwrap().popup_stack_topmost_id(),
            Some(popup_id)
        );
        assert_explicit(&app);
        open.set(false);
        settle(&mut app, window);
        assert_eq!(app.runtime(window).unwrap().popup_stack_depth(), 0);
    });
}

// w5-100: the signal's producer writes the real mounted id, rather than
// handing PopupWhen an informal Cell which is sampled once at open.
struct MountedAnchorHost {
    inner: openapp_widget::PopupWhen,
    target: Signal<Option<WidgetId>>,
}
impl Renderable for MountedAnchorHost {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.inner.paint(ctx, b);
    }
}
impl Widget for MountedAnchorHost {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.inner.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.inner.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.target.set(Some(mount.widget_id()));
        self.inner.mount(mount);
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=both popup target builders resolve a host-written signal before opening and after a real keyed host replacement, retaining one popup body
#[test]
fn ruled_target_signal_follows_real_host_remount_on_both_builders() {
    on_main(|| {
        setup();
        for direct in [false, true] {
            for initially_open in [false, true] {
                let open = Signal::new(initially_open);
                let key = Signal::new(0_u32);
                let target = Signal::new(None::<WidgetId>);
                let builds = Rc::new(Cell::new(0));
                let mut app = WidgetApp::new_once({
                    let open = open.clone();
                    let key = key.clone();
                    let target = target.clone();
                    let builds = builds.clone();
                    move || {
                        WidgetApp::root(
                            column()
                                .padding(Insets::uniform(30.0))
                                .width(VIEW.width)
                                .height(VIEW.height)
                                .child(dynamic(key, (), move |generation, _| {
                                    let host = if direct {
                                        let target = target.clone();
                                        let builds = builds.clone();
                                        openapp_widget::PopupWhen::from_popup(
                                            open.clone(),
                                            move || {
                                                builds.set(builds.get() + 1);
                                                openapp_widget::Popup::new(text("current anchor"))
                                                    .anchor_target(target.clone())
                                                    .anchor(openapp_widget::PopupAnchor::below())
                                            },
                                        )
                                    } else {
                                        let builds = builds.clone();
                                        popup_when(open.clone(), move || {
                                            builds.set(builds.get() + 1);
                                            text("current anchor")
                                        })
                                        .anchor(openapp_widget::PopupAnchor::below())
                                        .anchor_target(target.clone())
                                    };
                                    let inset = if *generation == 0 { 8.0 } else { 24.0 };
                                    column().padding(Insets::uniform(inset)).child(
                                        MountedAnchorHost {
                                            inner: host,
                                            target: target.clone(),
                                        },
                                    )
                                })),
                        )
                    }
                });
                let window = app.primary_window();
                settle(&mut app, window);
                let first = target.peek().expect("real mount writes the id");
                open.set(true);
                settle(&mut app, window);
                let popup = app
                    .runtime(window)
                    .unwrap()
                    .popup_stack_topmost_id()
                    .unwrap();
                let first_bounds = app
                    .runtime(window)
                    .unwrap()
                    .bounds_for_test_support()
                    .get(first)
                    .unwrap();
                assert_below_live_target(&app, window, popup, first);
                key.set(1);
                settle(&mut app, window);
                let current = target.peek().unwrap();
                assert_ne!(current, first, "Dynamic really remints the producer");
                assert_ne!(
                    app.runtime(window)
                        .unwrap()
                        .bounds_for_test_support()
                        .get(current)
                        .unwrap()
                        .origin,
                    first_bounds.origin,
                    "replacement has distinct committed geometry"
                );
                assert!(app.runtime(window).unwrap().arena().get(first).is_none());
                assert_eq!(
                    app.runtime(window).unwrap().popup_stack_topmost_id(),
                    Some(popup),
                    "moving source does not dismiss or rebuild the popup"
                );
                assert_eq!(builds.get(), 1);
                let actual = app
                    .runtime(window)
                    .unwrap()
                    .widget::<openapp_widget::Popup>(popup.widget_id())
                    .unwrap();
                assert_eq!(
                    actual.popup_anchor_target_for_overlay_paint(),
                    Some(current)
                );
                assert_eq!(actual.anchor_target_id(), Some(current));
                drop(actual);
                assert_below_live_target(&app, window, popup, current);
                open.set(false);
                settle(&mut app, window);
                assert_eq!(app.runtime(window).unwrap().popup_stack_depth(), 0);
                open.set(true);
                settle(&mut app, window);
                let reopened = app
                    .runtime(window)
                    .unwrap()
                    .popup_stack_topmost_id()
                    .unwrap();
                assert_ne!(reopened, popup);
                assert_eq!(
                    builds.get(),
                    2,
                    "reopening resolves the current mount-written id"
                );
                assert_below_live_target(&app, window, reopened, current);
            }
        }
    });
}
