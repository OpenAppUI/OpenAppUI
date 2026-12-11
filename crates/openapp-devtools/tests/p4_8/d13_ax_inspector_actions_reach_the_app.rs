//! D-13 — the Accessibility inspector's actions reach the inspected app.
//!
//! The owner's live run (Ledger): Focus / Press / Set value… in the Node
//! inspector had no effect on the inspected window. The du-06 witnesses drive
//! two harnesses and TICK the inspected one by hand, which hides how the live
//! event loop schedules frames. These witnesses drive ONE `WidgetApp` holding
//! both windows the way the native loop does: input goes to the DevTools
//! window through `on_event`, and a window draws only when `about_to_wait`
//! schedules a wake and `window_needs_redraw` says it owes a frame.

use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{self, ProductionDispatcherGuard};
use openapp_platform::{
    App as _, Key, Modifiers, MouseButton, NextWake, UiEvent, WindowConfig, WindowId,
};
use openapp_signals::Signal;
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::devtools_bridge;
use openapp_widget::Accessible as _;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, text_field, Slider};

const SIZE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const INSPECTED: Size = Size {
    width: 320.0,
    height: 260.0,
};

fn fresh_dispatcher() -> ProductionDispatcherGuard {
    if let Some(id) = openapp_devtools::devtools_opened_window_id() {
        window::notify_window_close_observers_for_test_support(id);
    }
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
        .expect("register reset owner");
    registry
        .reset_selected(&["openapp_platform::window::deferred_creation"])
        .expect("reset deferred creation");
    window::install_production_dispatcher_for_test_support()
}

/// The live loop's two-window world: the inspected `MAIN` and the DevTools
/// window, one `WidgetApp`.
struct Live {
    app: WidgetApp,
    tool: WindowId,
    count: Signal<u32>,
    volume: Signal<f32>,
    /// Frames each window drew, in order (the schedule, for failure messages).
    drawn: Vec<WindowId>,
}

impl Live {
    fn size(&self, id: WindowId) -> Size {
        if id == self.tool {
            SIZE
        } else {
            INSPECTED
        }
    }

    /// The native `redraw`: clear colour (flushes), then draw.
    fn redraw(&mut self, id: WindowId) {
        let _ = self.app.clear_color(id);
        let mut painter = MockPainter::new();
        let size = self.size(id);
        self.app.draw(id, &mut painter, size);
        self.drawn.push(id);
    }

    /// The native quiescence loop: `about_to_wait`, then redraw exactly the
    /// windows `should_request_redraw` picks, until nothing is scheduled.
    fn run_event_loop(&mut self) {
        for _ in 0..40 {
            let wake = self.app.about_to_wait();
            let scheduled = matches!(wake, NextWake::Soon | NextWake::At(_));
            let owing: Vec<WindowId> = [WindowId::MAIN, self.tool]
                .into_iter()
                .filter(|id| scheduled && self.app.window_needs_redraw(*id))
                .collect();
            if owing.is_empty() {
                return;
            }
            for id in owing {
                self.redraw(id);
            }
        }
    }

    /// One native input event into `id`, then the in-stream service frame the
    /// platform runs when that window owes a paint.
    fn input(&mut self, id: WindowId, event: UiEvent) {
        let _ = self.app.on_event(id, &event);
        if self.app.window_needs_redraw(id) {
            self.redraw(id);
        }
    }

    fn event_loop_click(&mut self, pos: Point) {
        let tool = self.tool;
        self.input(
            tool,
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        self.input(
            tool,
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        self.run_event_loop();
    }

    fn pane_point(
        &self,
        kind: &str,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Point {
        let runtime = self.app.runtime(self.tool).expect("DevTools runtime");
        let ids = runtime.find(openapp_platform::query::Query::type_name(kind));
        assert_eq!(ids.len(), 1, "one mounted {kind}");
        let arena = runtime.arena();
        let widget = arena.get(ids[0]).expect("pane");
        runtime
            .with_geometry_frame_for_test(ids[0], |frame| {
                let any = widget as &dyn std::any::Any;
                if let Some(pane) = any.downcast_ref::<openapp_devtools::AxTreePane>() {
                    pane.native_point_for_test(frame, point)
                } else {
                    any.downcast_ref::<openapp_devtools::AxInspectorPane>()
                        .expect("AX pane")
                        .native_point_for_test(frame, point)
                }
            })
            .flatten()
            .expect("live pane geometry")
    }

    fn with_pane<P: 'static, R>(&self, kind: &str, f: impl FnOnce(&P) -> R) -> R {
        let runtime = self.app.runtime(self.tool).expect("DevTools runtime");
        let id = *runtime
            .find(openapp_platform::query::Query::type_name(kind))
            .first()
            .unwrap_or_else(|| panic!("{kind} mounted"));
        let arena = runtime.arena();
        let w = arena.get(id).expect("pane node");
        f((w as &dyn std::any::Any)
            .downcast_ref::<P>()
            .expect("downcast"))
    }

    /// Select the tree row announced as `label`.
    fn select(&mut self, label: &str) {
        let idx = devtools_bridge::ax_snapshot()
            .iter()
            .position(|h| h.announced_label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("the snapshot lists `{label}`"));
        let local = self
            .with_pane("AxTreePane", |t: &openapp_devtools::AxTreePane| {
                t.row_center_for_test(idx)
            })
            .expect("row laid out");
        let pos = self.pane_point("AxTreePane", local);
        self.event_loop_click(pos);
        assert!(
            self.with_pane(
                "AxInspectorPane",
                |i: &openapp_devtools::AxInspectorPane| { i.selected_view_for_test() }
            )
            .is_some_and(|v| v.name == label),
            "precondition: clicking the `{label}` row selects it in the inspector"
        );
    }

    fn inspected_focus(&self) -> Option<openapp_widget::WidgetId> {
        self.app
            .runtime(WindowId::MAIN)
            .and_then(|r| r.focus().focused().map(|h| h.id()))
    }

    fn inspected(&self, kind: &str) -> openapp_widget::WidgetId {
        *self
            .app
            .runtime(WindowId::MAIN)
            .expect("inspected runtime")
            .find(openapp_platform::query::Query::type_name(kind))
            .first()
            .unwrap_or_else(|| panic!("inspected {kind}"))
    }
}

/// Build the two-window world and open the Accessibility workspace.
fn live() -> (Live, ProductionDispatcherGuard) {
    let dispatcher = fresh_dispatcher();
    install_default_text_model_registry_factory();
    let count: Signal<u32> = Signal::new(0);
    let volume: Signal<f32> = Signal::new(0.5);
    let (c, v) = (count.clone(), volume.clone());
    let mut app = WidgetApp::new(move || {
        let increment = button("Increment");
        let c = c.clone();
        increment.clicked().listen(move |_| c.update(|n| *n += 1));
        WidgetApp::root(
            column()
                .child(increment)
                .child(
                    text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                        .accessibility_label("Name")
                        .build(),
                )
                .child(
                    Slider::new(v.clone())
                        .range(0.0, 1.0)
                        .accessibility_label("Volume"),
                ),
        )
    });
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default(),
        &window::empty_window_handle_for_test_support(WindowId::MAIN),
    );
    let handle = openapp_devtools::install_devtools();
    openapp_devtools::open_devtools_window(handle, WindowId::MAIN).expect("open");
    let tool = openapp_devtools::devtools_opened_window_id().expect("DevTools window id");
    let queued = window::drain_deferred_queue_for_test_support();
    let (_, config) = queued
        .iter()
        .find(|(id, _)| *id == tool)
        .expect("queued DevTools window");
    app.window_created(
        tool,
        config,
        &window::empty_window_handle_for_test_support(tool),
    );
    let mut live = Live {
        app,
        tool,
        count,
        volume,
        drawn: Vec::new(),
    };
    live.redraw(WindowId::MAIN);
    live.redraw(tool);
    live.run_event_loop();
    // The rail's Accessibility workspace (Cmd+Alt+5) with the root focused.
    let root = *live
        .app
        .runtime(tool)
        .expect("DevTools runtime")
        .find(openapp_platform::query::Query::type_name("DevToolsRoot"))
        .first()
        .expect("DevTools root");
    live.app
        .runtime_mut(tool)
        .expect("DevTools runtime")
        .set_focus(Some(root));
    live.input(
        tool,
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("5".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    live.run_event_loop();
    (live, dispatcher)
}

fn close(live: &Live) {
    window::notify_window_close_observers_for_test_support(live.tool);
}

#[test]
fn opening_the_workspace_publishes_an_idle_apps_tree() {
    crate::common::on_main(|| {
        let (live, _d) = live();
        let labels: Vec<_> = devtools_bridge::ax_snapshot()
            .iter()
            .filter_map(|h| h.announced_label.clone())
            .collect();
        assert!(
            labels.iter().any(|l| l == "Increment"),
            "D-13: opening the Accessibility workspace must publish the inspected \
             window's tree even while that window is idle (its demand owes it a \
             frame). Published: {labels:?}; frames drawn: {:?}",
            live.drawn
        );
        close(&live);
    });
}

#[test]
fn a_queued_inspector_request_is_applied_without_waiting_for_a_repaint() {
    crate::common::on_main(|| {
        let (mut live, _d) = live();
        let button = live.inspected("Button");
        // An inspector request queued by input that dirties nothing (no
        // window owes a paint): the event loop must still deliver it.
        devtools_bridge::request(openapp_widget::devtools_bridge::InspectRequest::AxPerform {
            window: WindowId::MAIN,
            target: openapp_platform::AxTarget::Widget(button),
            action: openapp_platform::AxGesture::Press,
        });
        live.drawn.clear();
        live.run_event_loop();
        assert_eq!(
            live.count.peek(),
            1,
            "D-13: a queued inspector action must reach the inspected app at the \
             next event-loop turn, not wait for an unrelated repaint of some \
             window. Frames drawn: {:?}",
            live.drawn
        );
        close(&live);
    });
}

#[test]
fn press_in_the_inspector_activates_the_inspected_button() {
    crate::common::on_main(|| {
        let (mut live, _d) = live();
        live.select("Increment");
        let chip = live
            .with_pane(
                "AxInspectorPane",
                |i: &openapp_devtools::AxInspectorPane| i.press_chip_center_for_test(),
            )
            .expect("Press chip");
        let chip = live.pane_point("AxInspectorPane", chip);
        live.drawn.clear();
        live.event_loop_click(chip);
        assert_eq!(
            live.count.peek(),
            1,
            "D-13: [Press] must activate the inspected button through the live \
             event loop (no hand-ticked inspected frame). Frames drawn after the \
             click: {:?} (MAIN = {:?}, DevTools = {:?})",
            live.drawn,
            WindowId::MAIN,
            live.tool
        );
        close(&live);
    });
}

#[test]
fn focus_in_the_inspector_moves_the_inspected_focus() {
    crate::common::on_main(|| {
        let (mut live, _d) = live();
        let field = live.inspected("TextField");
        assert_ne!(
            live.inspected_focus(),
            Some(field),
            "precondition: the field is not focused"
        );
        live.select("Name");
        let chip = live
            .with_pane(
                "AxInspectorPane",
                |i: &openapp_devtools::AxInspectorPane| i.focus_chip_center_for_test(),
            )
            .expect("Focus chip");
        let chip = live.pane_point("AxInspectorPane", chip);
        live.drawn.clear();
        live.event_loop_click(chip);
        assert_eq!(
            live.inspected_focus(),
            Some(field),
            "D-13: [Focus] must move the inspected window's focus to the selected \
             node through the live event loop. Frames drawn after the click: {:?}",
            live.drawn
        );
        let state = live
            .with_pane(
                "AxInspectorPane",
                |i: &openapp_devtools::AxInspectorPane| i.selected_view_for_test(),
            )
            .map(|v| v.state);
        assert!(
            state.as_deref().is_some_and(|s| s.contains("focused")),
            "D-13: the inspector must show the effect — the node's state reads \
             `focused`; got {state:?}"
        );
        close(&live);
    });
}

#[test]
fn set_value_in_the_inspector_changes_the_inspected_value() {
    crate::common::on_main(|| {
        let (mut live, _d) = live();
        live.select("Volume");
        let chip = live
            .with_pane(
                "AxInspectorPane",
                |i: &openapp_devtools::AxInspectorPane| i.set_value_chip_center_for_test(),
            )
            .expect("Set value chip");
        let chip = live.pane_point("AxInspectorPane", chip);
        live.event_loop_click(chip);
        let tool = live.tool;
        let field = *live
            .app
            .runtime(tool)
            .expect("DevTools runtime")
            .find(openapp_platform::query::Query::type_name("TextField"))
            .first()
            .expect("[Set value…] reveals the inline field");
        assert_eq!(
            live.app
                .runtime(tool)
                .and_then(|r| r.focus().focused().map(|h| h.id())),
            Some(field),
            "D-13: [Set value…] must focus its inline field so the user can type at once"
        );
        for ch in "0.25".chars() {
            live.input(
                tool,
                openapp_platform::input_recipe::TextInput::new(ch.to_string()).build(),
            );
        }
        live.input(
            tool,
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        live.drawn.clear();
        live.run_event_loop();
        assert!(
            (live.volume.peek() - 0.25).abs() < 1e-3,
            "D-13: [Set value…] 0.25 + Return must set the inspected slider through \
             the live event loop; got {}. Frames drawn after Return: {:?}",
            live.volume.peek(),
            live.drawn
        );
        close(&live);
    });
}

fn inspected_with_slider() -> WidgetApp {
    let volume: Signal<f32> = Signal::new(0.5);
    WidgetApp::new(move || {
        WidgetApp::root(
            column().child(
                Slider::new(volume.clone())
                    .range(0.0, 1.0)
                    .accessibility_label("Volume"),
            ),
        )
    })
}

/// Pixels across the inside of each action chip (left and right of centre,
/// a few rows above and below it).
fn chip_faces(ws: &mut super::ax_workspace_fixture::AxWorkspace, chips: &[Point]) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for chip in chips {
        let mut dy = -8.0;
        while dy <= 8.0 {
            let mut dx = -30.0;
            while dx <= 30.0 {
                out.push(ws.hd.pixel_at_logical(chip.x + dx, chip.y + dy));
                dx += 3.0;
            }
            dy += 2.0;
        }
    }
    out
}

#[test]
fn the_set_value_editor_opens_below_the_action_chips() {
    crate::common::on_main(|| {
        use openapp_devtools::AxInspectorPane;
        let mut ws = super::ax_workspace_fixture::AxWorkspace::new(
            inspected_with_slider(),
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );
        ws.select("Volume");
        let chips = [
            ws.chip(AxInspectorPane::focus_chip_center_for_test),
            ws.chip(AxInspectorPane::press_chip_center_for_test),
            ws.chip(AxInspectorPane::set_value_chip_center_for_test),
        ];
        let _ = ws.hd.tick();
        let closed = chip_faces(&mut ws, &chips);
        let _ = ws.hd.click_at(chips[2]);
        let _ = ws.hd.tick();
        let open = chip_faces(&mut ws, &chips);
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-13/set_value_open").expect("dump");
        let field = *ws
            .hd
            .app()
            .runtime(super::ax_workspace_fixture::devtools_window())
            .expect("DevTools runtime")
            .find(openapp_platform::query::Query::type_name("TextField"))
            .first()
            .expect("the inline field");
        let field = ws.hd.widget_bounds(field).expect("field laid out");
        assert_eq!(
            closed, open,
            "D-13: opening Set value… must not draw over the action chips (the \
             `Set value to (Return):` caption sat on the Focus chip)"
        );
        assert!(
            field.origin.y > chips[0].y,
            "D-13: the editor sits below the chips (field top {} vs chip centre {})",
            field.origin.y,
            chips[0].y
        );
    });
}

fn inspected_with_every_kind() -> WidgetApp {
    let volume: Signal<f32> = Signal::new(0.5);
    WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(
                    Slider::new(volume.clone())
                        .range(0.0, 1.0)
                        .accessibility_label("Volume"),
                )
                .child(button("Increment"))
                .child(
                    text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                        .accessibility_label("Name")
                        .build(),
                )
                .child(openapp_widgets::text("Ready")),
        )
    })
}

/// The DevTools inline Set-value field's laid-out bounds (zero-size while
/// closed: the inspector parks it).
fn set_value_field(ws: &super::ax_workspace_fixture::AxWorkspace) -> openapp_geo::Rect {
    let field = *ws
        .hd
        .app()
        .runtime(super::ax_workspace_fixture::devtools_window())
        .expect("DevTools runtime")
        .find(openapp_platform::query::Query::type_name("TextField"))
        .first()
        .expect("the inline field");
    ws.hd.widget_bounds(field).unwrap_or_default()
}

/// Every string the DevTools window paints (its paragraphs' text, read off
/// their cache keys).
fn inspector_texts(ws: &mut super::ax_workspace_fixture::AxWorkspace) -> Vec<String> {
    let mut painter = MockPainter::new();
    crate::mounted_pane::paint(&mut ws.hd, &mut painter);
    painter
        .paragraph_records
        .iter()
        .filter_map(|record| record.cache_key.as_ref())
        .map(|key| {
            let debug = format!("{key:?}");
            let start = debug.find("text: \"").map_or(0, |i| i + 7);
            let rest = &debug[start..];
            rest[..rest.find("\", font_family").unwrap_or(rest.len())].to_string()
        })
        .collect()
}

fn any_contains(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|t| t.contains(needle))
}

/// Verifier V2: "Set value…" on the `text field Name` node took `Ada` and
/// changed nothing (the bridge only carries a number), and every node showed
/// all three chips whether it publishes the action or not — Press on a group,
/// Set value on a button did nothing, silently. A chip acts only when the node
/// publishes its action; on any other node it says so instead of doing
/// nothing.
#[test]
fn an_action_the_node_does_not_publish_is_refused_out_loud() {
    crate::common::on_main(|| {
        use openapp_devtools::AxInspectorPane;
        let mut ws = super::ax_workspace_fixture::AxWorkspace::new(
            inspected_with_every_kind(),
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );

        // A text field publishes no SetValue: the editor does not open.
        ws.select("Name");
        let set_value = ws.chip(AxInspectorPane::set_value_chip_center_for_test);
        let _ = ws.hd.click_at(set_value);
        let _ = ws.hd.tick();
        let field = set_value_field(&ws);
        assert!(
            field.size.width <= 0.0 || field.size.height <= 0.0,
            "D-13: Set value… on a text field (no published SetValue) must not open an editor whose \
             Return changes nothing; the field is laid out at {field:?}"
        );
        let painted = inspector_texts(&mut ws);
        assert!(
            any_contains(&painted, "Set value")
                && any_contains(&painted, "not published by this node"),
            "D-13: the refusal is said, not silent; painted: {}",
            painter_dump(&painted)
        );

        // Static text publishes no Click: Press says so.
        ws.select("Ready");
        let press = ws.chip(AxInspectorPane::press_chip_center_for_test);
        let _ = ws.hd.click_at(press);
        let _ = ws.hd.tick();
        let painted = inspector_texts(&mut ws);
        assert!(
            any_contains(&painted, "Press is not published by this node"),
            "D-13: Press on static text is refused out loud; painted: {}",
            painter_dump(&painted)
        );

        // The slider publishes SetValue: the editor opens, and no refusal shows.
        ws.select("Volume");
        let set_value = ws.chip(AxInspectorPane::set_value_chip_center_for_test);
        let _ = ws.hd.click_at(set_value);
        let _ = ws.hd.tick();
        let field = set_value_field(&ws);
        assert!(
            field.size.width > 0.0 && field.size.height > 0.0,
            "the slider's Set value… opens the editor"
        );
        let painted = inspector_texts(&mut ws);
        assert!(
            !any_contains(&painted, "not published by this node"),
            "a refusal belongs to the node it was made on; painted: {}",
            painter_dump(&painted)
        );
    });
}

fn painter_dump(texts: &[String]) -> String {
    texts.join(" | ")
}

/// Verifier V2: at 600x400 the narrow stack's inspector put the editor below
/// the window — only the field's top border showed, and what the user typed
/// could not be seen. The open editor lies inside the window and the
/// inspector.
#[test]
fn the_set_value_editor_stays_in_view_in_a_small_window() {
    crate::common::on_main(|| {
        use openapp_devtools::AxInspectorPane;
        let size = Size {
            width: 600.0,
            height: 400.0,
        };
        let mut ws = super::ax_workspace_fixture::AxWorkspace::new(inspected_with_slider(), size);
        ws.select("Volume");
        let set_value = ws.chip(AxInspectorPane::set_value_chip_center_for_test);
        let _ = ws.hd.click_at(set_value);
        let _ = ws.hd.tick();
        let _ = ws.hd.tick();
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-13/set_value_open_600x400")
            .expect("dump");
        let field = set_value_field(&ws);
        let inspector = ws.inspector_bounds();
        let inside = |outer: openapp_geo::Rect| {
            field.origin.x >= outer.origin.x - 0.5
                && field.origin.y >= outer.origin.y - 0.5
                && field.origin.x + field.size.width <= outer.origin.x + outer.size.width + 0.5
                && field.origin.y + field.size.height <= outer.origin.y + outer.size.height + 0.5
        };
        assert!(
            field.size.width > 0.0 && field.size.height > 0.0,
            "the editor is open: {field:?}"
        );
        assert!(
            inside(openapp_geo::Rect::new(0.0, 0.0, size.width, size.height)) && inside(inspector),
            "D-13: the open editor {field:?} lies inside the window {size:?} and the inspector {inspector:?}"
        );
    });
}
