//! A handle's signal accessors are safe and cheap to call anywhere, including
//! inside a reactive closure: every call returns the SAME signal. Minting a
//! fresh derived per call let a computed label that reads
//! `handle.x_signal().get()` drop that derived right after the read, and its
//! reclaim dirtied the label every frame: the print-preview zoom label never
//! settled (`print-preview` misc
//! `framedump_inspection_sizes_and_accessible_source_text` is the integration
//! witness). The identity test below is the unit witness (red on the minting
//! accessors); the settle test is a cross-family guard: it did not reproduce
//! the print-preview loop on its own.

use openapp_geo::space::{Local, Rect};
use openapp_geo::Size;
use openapp_scene::{scene_view, SceneViewHandle};
use openapp_signals::MaybeSignal;
use openapp_text::{GapBuffer, SharedTextModel};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    code_area, column, container, diff_view, scene_toolbar, text, CodeAreaHandle, DiffViewHandle,
};

#[test]
fn every_handle_signal_accessor_returns_the_same_signal() {
    openapp_test_worker::on_main(|| {
        let scene = SceneViewHandle::new();
        assert_eq!(scene.viewport_signal().id(), scene.viewport_signal().id());
        assert_eq!(scene.view_mode_signal().id(), scene.view_mode_signal().id());
        assert_eq!(
            scene.device_scale_signal().id(),
            scene.clone().device_scale_signal().id(),
            "clones are the same handle, so the same signal"
        );

        let code: CodeAreaHandle<GapBuffer> = CodeAreaHandle::new();
        assert_eq!(code.caret_signal().id(), code.caret_signal().id());
        assert_eq!(code.selection_signal().id(), code.selection_signal().id());
        assert_eq!(code.has_focus_signal().id(), code.has_focus_signal().id());
        assert_eq!(code.text_signal().id(), code.text_signal().id());
        assert_eq!(code.length_signal().id(), code.length_signal().id());

        let diff: DiffViewHandle<GapBuffer, GapBuffer> = DiffViewHandle::new();
        assert_eq!(diff.state_signal().id(), diff.state_signal().id());
        assert_eq!(
            diff.active_hunk_signal().id(),
            diff.active_hunk_signal().id()
        );

        // Attached (a getter handle): the widget's own signals, still the same
        // signal on every call.
        let view = scene_view(text("scene"), Rect::<Local>::new(0., 0., 10., 10.));
        let attached = view.view_handle();
        assert_eq!(
            attached.viewport_signal().id(),
            attached.viewport_signal().id()
        );
        assert_eq!(
            attached.view_mode_signal().id(),
            view.view_handle().view_mode_signal().id(),
            "two getter handles of one view share its signals"
        );
        let editor = code_area(GapBuffer::from("x".to_string()));
        let attached = editor.handle();
        assert_eq!(attached.caret_signal().id(), attached.caret_signal().id());
        assert_eq!(attached.text_signal().id(), attached.text_signal().id());
    });
}

#[test]
fn labels_that_read_handle_signals_in_their_closure_settle() {
    openapp_test_worker::on_main(|| {
        let scene = SceneViewHandle::new();
        let code: CodeAreaHandle<GapBuffer> = CodeAreaHandle::new();
        let diff: DiffViewHandle<GapBuffer, GapBuffer> = DiffViewHandle::new();
        let app = {
            let (scene, code, diff) = (scene.clone(), code.clone(), diff.clone());
            WidgetApp::new(move || {
                let (s, c, d) = (scene.clone(), code.clone(), diff.clone());
                // Each accessor is called INSIDE the computed closure, as the
                // scene toolbar and the print preview's zoom label do.
                let status = text(MaybeSignal::computed(move || {
                    format!(
                        "{} {:?} {} {} {} {:?} {:?}",
                        s.viewport_signal().get().zoom().get(),
                        s.view_mode_signal().get(),
                        s.device_scale_signal().get(),
                        c.caret_signal().get(),
                        c.length_signal().get(),
                        c.selection_signal().get(),
                        d.active_hunk_signal().get(),
                    )
                }));
                let left = SharedTextModel::new(GapBuffer::from("a\nb\n".to_string()));
                let right = SharedTextModel::new(GapBuffer::from("a\nc\n".to_string()));
                WidgetApp::root(
                    column()
                        .fill()
                        .child(status)
                        .child(scene_toolbar(scene.clone()))
                        .child(
                            container().height(150.).body(
                                scene_view(text("scene"), Rect::<Local>::new(0., 0., 200., 100.))
                                    .with_handle(&scene),
                            ),
                        )
                        .child(container().height(120.).body(
                            code_area(GapBuffer::from("hello".to_string())).with_handle(&code),
                        ))
                        .child(
                            container()
                                .height(200.)
                                .body(diff_view(left, right).with_handle(&diff)),
                        ),
                )
            })
        };
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 600.0,
        })
        .install(app);
        // Panics ("still owes a frame … repaints every frame") when an accessor
        // mints a new signal on every run of the label's closure.
        let _ = h.tick_until_idle();
        assert_eq!(code.length(), 5, "precondition: the editor attached");
        // Changes after mount re-run the label's closure; it must settle again:
        // edits, a narrow window (the toolbar overflows and re-measures), a
        // larger text scale and the dark theme.
        for step in 1..4 {
            scene.pan_by(10., 0.);
            code.set_caret(step);
            let _ = diff.next_hunk();
            let _ = h.tick_until_idle();
        }
        h.resize(Size {
            width: 260.0,
            height: 600.0,
        });
        let _ = h.tick_until_idle();
        let mut prefs = openapp_style::AccessibilityPreferences::default();
        prefs.text_scale = 2.;
        h.env().set_accessibility_prefs(prefs);
        h.env().set_system_theme(openapp_style::Theme::dark());
        let _ = h.tick_until_idle();
        h.resize(Size {
            width: 900.0,
            height: 700.0,
        });
        let _ = h.tick_until_idle();
    });
}
