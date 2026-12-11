//! Isolate an editor's targeted damage after a real acquisition-mode change.
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::WidgetApp;

pub(super) fn isolate<T: std::fmt::Debug + PartialEq>(
    h: &mut HeadlessHarness<WidgetApp>,
    snapshot: impl Fn() -> T,
) {
    let id = h.focused_widget().expect("real pointer-focused editor");
    let window = h.window_id();
    let before = snapshot();
    let (allocation, caret, offset) = {
        let rt = h.app().runtime(window).unwrap();
        assert!(rt
            .focus()
            .pointer_modality_for_test_support()
            .expect("pointer acquisition"));
        (
            rt.native_allocation_for_test(id).unwrap(),
            rt.focused_caret_window_rect_for_test(),
            rt.scroll_viewport_offset_for_test(id),
        )
    };
    // Editors can consume Tab as indentation. F1 is a real, nonediting key in
    // these fixtures; assert its result and every caller's model-state snapshot.
    assert_eq!(
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::F1,
                modifiers: openapp_platform::Modifiers::default(),
                repeat: false,
            }
            .build()
        ),
        openapp_platform::EventResult::Ignored,
        "neutral keyboard setup must not execute an editor command"
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.focused_widget(), Some(id));
    assert_eq!(
        snapshot(),
        before,
        "keyboard setup changes no document/caret/selection state"
    );
    let rt = h.app().runtime(window).unwrap();
    assert!(!rt
        .focus()
        .pointer_modality_for_test_support()
        .expect("keyboard acquisition"));
    assert_eq!(rt.native_allocation_for_test(id), Some(allocation));
    assert_eq!(rt.focused_caret_window_rect_for_test(), caret);
    assert_eq!(
        rt.scroll_viewport_offset_for_test(id),
        offset,
        "keyboard setup cannot scroll the editor"
    );
}
