//! ===========================================================================
//! **Input lands on the first frame — hit geometry exists WITHOUT a paint.**
//! ===========================================================================
//!
//! w3-01 items 1 + 2. The runtime publishes painter-independent interaction
//! geometry in `prepare_geometry`, which it runs after every layout and before
//! it dispatches anything; paint is a LATER, skippable pass. A widget that
//! records its hit rects while painting therefore dispatches the first click
//! after it appears against the PREVIOUS frame's rects — none at all when it
//! just opened.
//!
//! Each arm lays the widget out, runs ONLY the preparation pass
//! (`refresh_widget_geometry` — no painter is ever created), and clicks:
//!
//! * a `CommandPalette` result row picks THAT row's item;
//! * a `MenuButton` trigger opens the menu;
//! * a `Breadcrumb` segment fires THAT segment.
//!
//! RED before the card: the palette (the user-visible "⌘K, click the second
//! row, nothing happens" defect) and the menu button recorded their rects in
//! `paint`, so the click found nothing. The breadcrumb arm is GREEN — it
//! already prepares its chips; its paint-side write is a DUPLICATE writer of
//! the same rects, which `conf_3::conf_no_input_state_written_in_paint`
//! flags — so this arm guards the prepared path against a regression to the
//! painted one.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{BoxConstraints, Size};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_platform::event::{Modifiers, MouseButton, UiEvent};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::Accessible as _;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Renderable, Widget};
use openapp_widgets::{breadcrumb, command_palette, menu_button};

use crate::common::on_main;

/// The palette's row band (mirrors `command_palette.rs`'s search row + gap).
const ROW_HEIGHT: f32 = 28.0;
const ROWS_TOP: f32 = 48.0;

const ORIGIN: Point = openapp_geo::space::Point::new(0.0, 0.0);

fn solve_layout<W: openapp_widget::Widget + 'static>(w: impl FnOnce() -> W, max: Size) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max,
    })
    .size(w)
}

fn dispatch<W: Widget + ?Sized>(
    w: &W,
    scope: &SignalScope,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus);
    w.handle(&mut ctx, event)
}

/// Inert root so the runtime has a connected tree under the popup.
struct InertRoot;
impl Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 800.0,
            height: 600.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

#[derive(Clone)]
struct It {
    name: String,
}
impl It {
    fn vec(n: usize) -> Vec<It> {
        (0..n)
            .map(|i| It {
                name: format!("Item {i:03}"),
            })
            .collect()
    }
}
impl std::fmt::Display for It {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

#[test]
fn a_palette_row_click_without_a_paint_picks_that_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_text::install_default_text_model_registry_factory();
            let items: Signal<Vec<It>> = Signal::new(It::vec(3));
            let visible = Signal::new(true);
            let palette = command_palette(visible).items(items);
            let picked: Rc<RefCell<Option<String>>> = Rc::default();
            let sink = Rc::clone(&picked);
            let _sub = palette
                .activated()
                .subscribe(move |item: &It| *sink.borrow_mut() = Some(item.name.clone()));
            // Card `w6-05b1` RE-POINT (not a weakening): the palette's rows are
            // an ITEM HOST — the runtime resolves the row under the pointer
            // from the geometry the body PREPARES, before it dispatches. So the
            // arm mounts the palette's real popup on a runtime, runs layout and
            // the preparation pass — still NO painter — and clicks through the
            // runtime.
            let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
                std::num::NonZeroU64::new(94_601).unwrap(),
            ));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let _ = rt.push_popup(
                palette.__into_popup_for_test(),
                openapp_widget::OverlayOrigin::Window,
            );
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };
            rt.layout(viewport);
            rt.prepare_geometry();
            let body = rt.find(openapp_platform::query::Query::type_name("PaletteBody"));
            assert_eq!(body.len(), 1, "precondition: the palette's body is mounted");
            let bounds = rt
                .bounds_for_test_support()
                .get(body[0])
                .expect("precondition: the body has committed bounds without a paint");
            // The SECOND row's band.
            let pos = openapp_geo::space::Point::new(
                bounds.origin.x + 40.0,
                bounds.origin.y + ROWS_TOP + ROW_HEIGHT + ROW_HEIGHT * 0.5,
            );
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            SignalRuntime::flush();

            assert_eq!(
                picked.borrow().as_deref(),
                Some("Item 001"),
                "a click on the second result row must pick that row's item on \
                 the FIRST frame — the palette opens and is clicked before any \
                 paint. `None` means the row rects only exist after a paint \
                 pass (w3-01 item 1)."
            );
        });
    });
}

#[test]
fn a_menu_button_click_without_a_paint_opens_the_menu() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let button_build = || menu_button(MenuDef::new(
                "File",
                vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_46.behav_hit_geometry_without_a_paint.rs:173", openapp_signals::Event::new())],
            ));
            let mut button = button_build();
            let is_open = button.open_signal_for_test();
            assert!(!is_open.peek(), "precondition: the menu starts closed");

            let size = solve_layout(button_build,
                Size {
                    width: 200.0,
                    height: 60.0,
                },
            );
            let bounds = openapp_geo::space::Rect {
                origin: ORIGIN,
                size,
            };
            // Bind the committed-bounds source + run the preparation pass —
            // the two things the runtime does before it dispatches. No paint.
            let _source = common::prepare_widget_geometry(&mut button, bounds);

            { let (__w606_widget,__w606_scope,__w606_point) = (&button,
                &scope,
                openapp_geo::space::Point::new (
                     size.width * 0.5,
                     8.0,
                ));
    let w=__w606_widget; let scope: &SignalScope=__w606_scope; let pos: Point=__w606_point;
    dispatch(
        w,
        scope,
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }.build(),
    );
    dispatch(
        w,
        scope,
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }.build(),
    );

};
            SignalRuntime::flush();

            assert!(
                is_open.peek(),
                "a press inside the trigger must open the menu on the FIRST \
                 frame — the trigger rect comes from preparation, not from a \
                 paint that may not have run (w3-01 item 2)."
            );
        });
    });
}

#[test]
fn a_breadcrumb_segment_click_without_a_paint_fires_that_segment() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let path: Signal<Vec<String>> =
                Signal::new(vec!["Home".into(), "Docs".into(), "Notes".into()]);
            let crumb = breadcrumb(path, |s: &String| s.clone()).accessibility_label("Path");
            let fired: Rc<RefCell<Option<usize>>> = Rc::default();
            let sink = fired.clone();
            let _sub = crumb
                .clicked()
                .subscribe(move |(index, _): &(usize, String)| *sink.borrow_mut() = Some(*index));
            let app =
                openapp_widget::WidgetApp::new_once(move || openapp_widget::WidgetApp::root(crumb));
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.0,
                height: 40.0,
            })
            .unpainted()
            .install(app);
            assert_eq!(h.frame_index(), 0, "no raster frame precedes this input");
            let window = h.window_id();
            {
                let rt = h.app_mut().runtime_mut(window).unwrap();
                rt.layout(Size {
                    width: 400.0,
                    height: 40.0,
                });
                rt.prepare_geometry();
            }
            let hit = h
                .find(openapp_platform::query::Query::label("Home"))
                .unique_ax()
                .unwrap();
            let bounds = hit.bounds.unwrap();
            let pos = openapp_geo::Point::new(
                bounds.origin.x + bounds.size.width * 0.5,
                bounds.origin.y + bounds.size.height * 0.5,
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            SignalRuntime::flush();
            assert_eq!(
                h.frame_index(),
                0,
                "the actual input used prepared geometry without a paint"
            );

            assert_eq!(
                *fired.borrow(),
                Some(0),
                "a click on the first segment must fire segment 0 on the FIRST \
                 frame — the chip rects come from preparation (w3-01 item 2)."
            );
        });
    });
}
