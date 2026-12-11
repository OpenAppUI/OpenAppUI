//! Shared fixture for the D-06 / D-13 pixel witnesses: the DevTools window
//! (`hd`, painted) on its Accessibility workspace beside an inspected app
//! (`hi`), the two-harness recipe of the du-06 witnesses. They share the
//! process thread-local bridge; `hi` is ticked to publish and to apply.

use openapp_devtools::{
    install_devtools_with, AxInspectorPane, AxTreePane, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::WidgetApp;

const DEVTOOLS_RAW: u64 = 7;

pub fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

pub struct AxWorkspace {
    pub hd: HeadlessHarness<WidgetApp>,
    pub hi: HeadlessHarness<WidgetApp>,
}

impl AxWorkspace {
    /// The DevTools window on its Accessibility workspace at `size`, with
    /// `inspected` published.
    pub fn new(inspected: WidgetApp, size: Size) -> Self {
        let _ = install_devtools_with(DevToolsConfig::default());
        openapp_text::install_default_text_model_registry_factory();
        let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
        let mut hi = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 260.0,
        })
        .unpainted()
        .install(inspected);
        let _ = hi.tick();
        let root = openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(WindowId::MAIN, devtools_window())
        });
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(
            devtools_window(),
            || WidgetApp::root(root),
        ));
        let mut hd = openapp_widgets_testkit::MountSpec::new(size)
            .unpainted()
            .install(app);
        let _ = hd.tick();
        let _ = hd.tick();
        let shell = *hd
            .app()
            .runtime(devtools_window())
            .expect("DevTools runtime")
            .find(openapp_platform::query::Query::type_name("DevToolsRoot"))
            .first()
            .expect("DevToolsRoot");
        hd.app_mut()
            .runtime_mut(devtools_window())
            .expect("runtime")
            .set_focus(Some(shell));
        let _ = hd.tick();
        let _ = hd.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("5".into()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_alt(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build(),
        );
        let _ = hd.tick();
        devtools_bridge::request(InspectRequest::AxSnapshot {
            window: WindowId::MAIN,
            enabled: true,
        });
        let _ = hi.tick();
        let _ = hd.tick();
        assert!(
            !devtools_bridge::ax_snapshot().is_empty(),
            "fixture: the inspected app publishes its AX tree"
        );
        Self { hd, hi }
    }

    pub fn with_pane<P: 'static, R>(&self, kind: &str, f: impl FnOnce(&P) -> R) -> R {
        let runtime = self
            .hd
            .app()
            .runtime(devtools_window())
            .expect("DevTools runtime");
        let id = *runtime
            .find(openapp_platform::query::Query::type_name(kind))
            .first()
            .unwrap_or_else(|| panic!("{kind} mounted"));
        let arena = runtime.arena();
        let widget = arena.get(id).expect("pane node");
        f((widget as &dyn std::any::Any)
            .downcast_ref::<P>()
            .expect("downcast"))
    }

    /// A pane-local point of the tree or inspector, in DevTools window space.
    pub fn window_point(
        &self,
        kind: &str,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Point {
        let runtime = self
            .hd
            .app()
            .runtime(devtools_window())
            .expect("DevTools runtime");
        let ids = runtime.find(openapp_platform::query::Query::type_name(kind));
        assert_eq!(ids.len(), 1, "one mounted {kind}");
        let arena = runtime.arena();
        let widget = arena.get(ids[0]).expect("pane");
        runtime
            .with_geometry_frame_for_test(ids[0], |frame| {
                let any = widget as &dyn std::any::Any;
                if let Some(pane) = any.downcast_ref::<AxTreePane>() {
                    pane.native_point_for_test(frame, point)
                } else {
                    any.downcast_ref::<AxInspectorPane>()
                        .expect("AX pane")
                        .native_point_for_test(frame, point)
                }
            })
            .flatten()
            .expect("live pane geometry")
    }

    pub fn inspector_bounds(&self) -> openapp_geo::Rect {
        let runtime = self
            .hd
            .app()
            .runtime(devtools_window())
            .expect("DevTools runtime");
        let id = *runtime
            .find(openapp_platform::query::Query::type_name("AxInspectorPane"))
            .first()
            .expect("inspector");
        runtime
            .native_bounds_for_test(id)
            .expect("inspector laid out")
    }

    /// Click the (first visible) tree row announced as `label`, then settle
    /// both windows.
    pub fn select(&mut self, label: &str) {
        let idx = self
            .with_pane("AxTreePane", |t: &AxTreePane| {
                t.rows().iter().position(|r| r.label == label)
            })
            .unwrap_or_else(|| panic!("the tree shows a `{label}` row"));
        let local = self
            .with_pane("AxTreePane", |t: &AxTreePane| t.row_center_for_test(idx))
            .expect("row laid out");
        let pos = self.window_point("AxTreePane", local);
        let _ = self.hd.click_at(pos);
        let _ = self.hi.tick();
        let _ = self.hd.tick();
    }

    pub fn chip(
        &self,
        which: fn(&AxInspectorPane) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>>,
    ) -> Point {
        let local = self
            .with_pane("AxInspectorPane", which)
            .expect("action chip laid out");
        self.window_point("AxInspectorPane", local)
    }
}
