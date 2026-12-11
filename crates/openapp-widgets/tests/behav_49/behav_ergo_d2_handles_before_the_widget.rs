//! A handle exists before its widget: created up front, given with
//! `.with_handle(&h)`, inert until the widget mounts, re-attached by a
//! rebuilt widget (signals taken earlier follow), and off the live tree after
//! unmount. Pinned for the three families worker D owns: `SceneViewHandle`,
//! `CodeAreaHandle`, `DiffViewHandle`.

use openapp_geo::space::{Local, Rect};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_scene::{scene_view, SceneViewHandle, Viewport};
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::{GapBuffer, SharedTextModel, TextError};
use openapp_widget::{dynamic, Sizable, Widget, WidgetApp};
use openapp_widgets::{
    code_area, container, diff_view, text, CodeAreaHandle, DiffState, DiffViewHandle,
};

/// A harness whose body is `build(n)` for incarnation `n` (0 = nothing mounted).
fn harness(
    incarnation: &Signal<u32>,
    build: impl Fn(u32) -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    let incarnation = incarnation.clone();
    let build = std::rc::Rc::new(build);
    let app = WidgetApp::new(move || {
        let build = build.clone();
        WidgetApp::root(dynamic(incarnation.clone(), (), move |n: &u32, _| {
            build(*n)
        }))
    });
    openapp_widgets_testkit::MountSpec::new(Size {
        width: 600.0,
        height: 400.0,
    })
    .unpainted()
    .install(app)
}
fn four_frames(h: &mut HeadlessHarness<WidgetApp>) {
    for _ in 0..4 {
        let _ = h.tick();
    }
    SignalRuntime::flush();
}

#[test]
fn a_scene_handle_is_inert_before_mount_follows_a_rebuild_and_refuses_after_unmount() {
    openapp_test_worker::on_main(|| {
        let handle = SceneViewHandle::new();
        let viewport = handle.viewport_signal();
        assert!(!handle.is_live(), "no view yet");
        assert!(!handle.fit_content(16.), "commands refuse before mount");
        handle.set_viewport(Viewport::IDENTITY.panned_by(5., 5.));
        assert_eq!(handle.viewport_peek(), Viewport::IDENTITY);

        let incarnation = Signal::new(1u32);
        let mut h = {
            let handle = handle.clone();
            harness(&incarnation, move |n| -> Box<dyn Widget> {
                if n == 0 {
                    return Box::new(container());
                }
                Box::new(
                    scene_view(text("scene"), Rect::<Local>::new(0., 0., 200., 100.))
                        .with_handle(&handle),
                )
            })
        };
        four_frames(&mut h);
        assert!(handle.is_live(), "the mounted view attached");
        let panned = Viewport::IDENTITY.panned_by(30., 0.);
        handle.set_viewport(panned);
        SignalRuntime::flush();
        assert_eq!(
            viewport.get(),
            panned,
            "the earlier signal follows the view"
        );

        // Rebuild: the new view takes the same handle; the old signal follows it.
        incarnation.set(2);
        four_frames(&mut h);
        assert!(handle.is_live(), "the rebuilt view attached");
        let moved = Viewport::IDENTITY.panned_by(0., 40.);
        handle.set_viewport(moved);
        SignalRuntime::flush();
        assert_eq!(viewport.get(), moved, "the signal follows the rebuilt view");

        // Unmount: commands refuse, the last snapshot stays readable.
        incarnation.set(0);
        four_frames(&mut h);
        assert!(!handle.is_live(), "after unmount the handle is not live");
        handle.set_viewport(Viewport::IDENTITY.panned_by(-9., -9.));
        assert_eq!(
            handle.viewport_peek(),
            moved,
            "a refused command changes nothing"
        );
        assert!(!handle.fit_content(16.));
    });
}

#[test]
fn a_code_area_handle_is_inert_before_mount_and_follows_a_rebuild() {
    openapp_test_worker::on_main(|| {
        let handle: CodeAreaHandle<GapBuffer> = CodeAreaHandle::new();
        let length = handle.length_signal();
        handle.set_text("ignored");
        assert_eq!(handle.length(), 0, "no editor yet: writes do nothing");
        assert_eq!(handle.replace(0..0, "x"), Err(TextError::InvalidByteRange));
        assert!(!handle.copy());
        assert_eq!(handle.widget_id(), None);

        let incarnation = Signal::new(1u32);
        let mut h = {
            let handle = handle.clone();
            harness(&incarnation, move |n| -> Box<dyn Widget> {
                let source = if n == 1 { "hello" } else { "rebuilt!" };
                Box::new(
                    container()
                        .fill()
                        .body(code_area(GapBuffer::from(source.to_string())).with_handle(&handle)),
                )
            })
        };
        four_frames(&mut h);
        assert_eq!(handle.length(), 5, "the mounted editor attached");
        assert_eq!(length.get(), 5, "the earlier signal reads the editor");
        assert!(handle.widget_id().is_some());
        handle.set_caret(2);
        assert_eq!(handle.caret(), 2);

        incarnation.set(2);
        four_frames(&mut h);
        assert_eq!(
            length.get(),
            8,
            "the earlier signal follows the rebuilt editor"
        );
        handle
            .replace(0..0, ">")
            .expect("the rebuilt editor accepts writes");
        assert_eq!(handle.text().snapshot().as_ref(), ">rebuilt!");
    });
}

#[test]
fn a_diff_handle_is_inert_before_mount_and_attaches_on_mount() {
    openapp_test_worker::on_main(|| {
        let handle: DiffViewHandle<GapBuffer, GapBuffer> = DiffViewHandle::new();
        let state = handle.state_signal();
        assert_eq!(state.get(), DiffState::Pending);
        assert!(!handle.next_hunk(), "navigation refuses before mount");
        assert_eq!(handle.original_editor().length(), 0);

        let incarnation = Signal::new(1u32);
        let mut h = {
            let handle = handle.clone();
            harness(&incarnation, move |_| -> Box<dyn Widget> {
                let left = SharedTextModel::new(GapBuffer::from("a\nb\n".to_string()));
                let right = SharedTextModel::new(GapBuffer::from("a\nc\n".to_string()));
                Box::new(
                    container()
                        .fill()
                        .body(diff_view(left, right).with_handle(&handle)),
                )
            })
        };
        four_frames(&mut h);
        assert!(
            matches!(state.get(), DiffState::Ready(_)),
            "the earlier signal reads the mounted comparison, got {:?}",
            state.get()
        );
        assert_eq!(handle.original_editor().length(), 4);
        assert!(handle.next_hunk(), "navigation reaches the mounted view");
    });
}
