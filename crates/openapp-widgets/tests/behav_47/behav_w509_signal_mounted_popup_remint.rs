//! Card `w5-09` (RED-first) — the CommandPalette composes the ONE signal-mounted
//! popup (`PopupWhen` / `SignalMountedPopup`) instead of forking its reconcile.
//!
//! The forked reconcile (per-instance `mount` / `mount_in_flight` cells) lost
//! PopupWhen's L3 re-mint fix: bookkeeping keyed on the bound `open` signal's
//! identity, so a host re-minted by a reactive node (dynamic / for_each /
//! crossfade) finds the popup its predecessor mounted instead of mounting a
//! second one. The witnesses:
//!
//! 1. a palette re-minted inside `dynamic`, `for_each` and
//!    `crossfade_from` keeps exactly ONE popup on the stack, and its visibility
//!    signal still closes and reopens it after the re-mint;
//! 2. the same for a bare `popup_when` (the L3 fix itself);
//! 3. (the card's addendum) a `popup_when` nested under containers that are
//!    not leaves still mounts and unmounts with its signal — PopupWhen's
//!    reconcile rides its `Renderable::layout`, so the runtime must keep
//!    laying it out wherever it sits.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Size;
use openapp_platform::App as _;
use openapp_signals::Signal;
use openapp_widget::Sizable as _;
use openapp_widget::{crossfade_from, dynamic, for_each, popup_when, Widget, WidgetApp};
use openapp_widgets::{column, command_palette, container, row, scroll_area, text, Styled};
use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};

fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
}

/// Mount `root` in a fresh app and return it after eight declared draws.
fn app<W: Widget + 'static>(root: impl Fn() -> W + 'static) -> WidgetApp {
    let mut app = WidgetApp::new(move || WidgetApp::root(root()));
    {
        let __w606_input_0 = &mut app;
        let app: &mut WidgetApp = __w606_input_0;

        for _ in 0..8 {
            app.draw(
                openapp_platform::WindowId::MAIN,
                &mut openapp_paint::test_support::MockPainter::new(),
                VIEW,
            );
        }
    };
    app
}

fn depth(app: &WidgetApp) -> usize {
    app.runtime(openapp_platform::WindowId::MAIN)
        .expect("main runtime")
        .popup_stack_depth()
}

/// Drive `remint` twice and the host's open signal off and on, asserting one
/// popup throughout (`what` names the host + reactive node).
fn one_popup_across_remints(
    what: &str,
    mut app: WidgetApp,
    open: &Signal<bool>,
    remint: impl Fn(u32),
) {
    assert_eq!(depth(&app), 1, "{what}: the open host mounts its popup");
    for key in [1, 2] {
        remint(key);
        {
            let __w606_input_0 = &mut app;
            let app: &mut WidgetApp = __w606_input_0;

            for _ in 0..8 {
                app.draw(
                    openapp_platform::WindowId::MAIN,
                    &mut openapp_paint::test_support::MockPainter::new(),
                    VIEW,
                );
            }
        };
        assert_eq!(
            depth(&app),
            1,
            "{what}: re-minted host #{key} must find its predecessor's popup — two on the \
             stack is the class-B double mount (no L3 re-mint fix)"
        );
    }
    open.set(false);
    {
        let __w606_input_0 = &mut app;
        let app: &mut WidgetApp = __w606_input_0;

        for _ in 0..8 {
            app.draw(
                openapp_platform::WindowId::MAIN,
                &mut openapp_paint::test_support::MockPainter::new(),
                VIEW,
            );
        }
    };
    assert_eq!(
        depth(&app),
        0,
        "{what}: closing the signal after a re-mint unmounts the popup"
    );
    open.set(true);
    {
        let __w606_input_0 = &mut app;
        let app: &mut WidgetApp = __w606_input_0;

        for _ in 0..8 {
            app.draw(
                openapp_platform::WindowId::MAIN,
                &mut openapp_paint::test_support::MockPainter::new(),
                VIEW,
            );
        }
    };
    assert_eq!(depth(&app), 1, "{what}: reopening mounts exactly one popup");
}

// ── 1. The palette, re-minted ───────────────────────────────────────────────

#[test]
fn a_palette_reminted_inside_dynamic_mounts_once() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let key = Signal::new(0u32);
        let (o, k) = (open.clone(), key.clone());
        let app = app(move || {
            let o = o.clone();
            column().child(dynamic(k.clone(), (), move |_, _| {
                command_palette::<String>(o.clone())
            }))
        });
        one_popup_across_remints("palette in dynamic", app, &open, |n| key.set(n));
    });
}

#[test]
fn a_palette_reminted_inside_for_each_mounts_once() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let key = Signal::new(0u32);
        let (o, k) = (open.clone(), key.clone());
        let app = app(move || {
            let (o, k) = (o.clone(), k.clone());
            column().child(for_each(
                move || vec![k.get()],
                |n: &u32| *n,
                move |_| command_palette::<String>(o.clone()),
            ))
        });
        one_popup_across_remints("palette in for_each", app, &open, |n| key.set(n));
    });
}

#[test]
fn a_palette_reminted_inside_crossfade_mounts_once() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let key = Signal::new(0u32);
        let (o, k) = (open.clone(), key.clone());
        let app = app(move || {
            let o = o.clone();
            column().child(crossfade_from(k.clone(), move |_| {
                command_palette::<String>(o.clone())
            }))
        });
        one_popup_across_remints("palette in crossfade_from", app, &open, |n| key.set(n));
    });
}

// ── 2. The L3 re-mint fix itself, on a bare popup_when ──────────────────────

#[test]
fn a_popup_when_reminted_inside_dynamic_mounts_once() {
    on_main(|| {
        setup();
        let open = Signal::new(true);
        let key = Signal::new(0u32);
        let (o, k) = (open.clone(), key.clone());
        let app = app(move || {
            let o = o.clone();
            column().child(dynamic(k.clone(), (), move |_, _| {
                popup_when(o.clone(), || text("one"))
            }))
        });
        one_popup_across_remints("popup_when in dynamic", app, &open, |n| key.set(n));
    });
}

// ── 3. The addendum: popup_when under containers that are not leaves ────────

#[test]
fn a_popup_when_under_non_leaf_containers_mounts_and_unmounts() {
    on_main(|| {
        setup();
        let open = Signal::new(false);
        let o = open.clone();
        let mut app = app(move || {
            let host = popup_when(o.clone(), || text("nested"));
            column().child(
                scroll_area(
                    container().padding(8.0).body(
                        row()
                            .gap(4.0)
                            .child(text("left"))
                            .child(container().width(120.0).body(host)),
                    ),
                )
                .height(200.0),
            )
        });
        assert_eq!(depth(&app), 0, "closed: nothing mounted");
        for round in 0..2 {
            open.set(true);
            {
                let __w606_input_0 = &mut app;
                let app: &mut WidgetApp = __w606_input_0;

                for _ in 0..8 {
                    app.draw(
                        openapp_platform::WindowId::MAIN,
                        &mut openapp_paint::test_support::MockPainter::new(),
                        VIEW,
                    );
                }
            };
            assert_eq!(
                depth(&app),
                1,
                "round {round}: a nested popup_when mounts with its signal"
            );
            open.set(false);
            {
                let __w606_input_0 = &mut app;
                let app: &mut WidgetApp = __w606_input_0;

                for _ in 0..8 {
                    app.draw(
                        openapp_platform::WindowId::MAIN,
                        &mut openapp_paint::test_support::MockPainter::new(),
                        VIEW,
                    );
                }
            };
            assert_eq!(depth(&app), 0, "round {round}: and unmounts with it");
        }
    });
}
