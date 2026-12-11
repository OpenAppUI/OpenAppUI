//! The two window doors the widget runtime builds on: a reactive title on
//! [`WindowConfig`] and the live-id lookup that turns a `WindowId` into a
//! [`WindowHandle`].

const WINDOW_RS: &str = include_str!("../../src/window.rs");
const LIB_RS: &str = include_str!("../../src/lib.rs");

#[test]
fn window_config_carries_a_reactive_title_door() {
    assert!(
        WINDOW_RS.contains("pub fn title_signal(mut self, title: impl Into<MaybeSignal<String>>)"),
        "WindowConfig has no reactive title door: a window config carries only a static title"
    );
}

#[test]
fn a_live_window_id_resolves_to_a_handle() {
    let private = &LIB_RS[LIB_RS.find("pub mod __private").expect("__private module")..];
    assert!(
        private
            .contains("pub fn window_handle(id: crate::WindowId) -> Option<crate::WindowHandle>"),
        "no platform door turns a live WindowId into a WindowHandle"
    );
}

#[test]
fn title_signal_binds_and_seeds_the_first_frame_title() {
    use openapp_platform::WindowConfig;
    use openapp_signals::{MaybeSignal, Signal};
    let title = Signal::new(String::from("Draft"));
    let config = WindowConfig::default().title_signal(title.clone());
    assert_eq!(
        config.title,
        title.get(),
        "the static title is the first frame's"
    );
    let binding = config
        .title_binding()
        .expect("title_signal keeps the binding");
    title.set(String::from("Saved"));
    assert_eq!(binding.get(), "Saved", "the binding follows the signal");
    let plain = WindowConfig::default()
        .title_signal(MaybeSignal::from(String::from("x")))
        .title("Static");
    assert!(
        plain.title_binding().is_none(),
        "a later static title drops the binding"
    );
}

#[test]
fn a_registered_window_resolves_and_a_closed_one_does_not() {
    use openapp_geo::Size;
    use openapp_platform::window_size_registry::{register_window, unregister_window};
    use openapp_platform::WindowId;
    use openapp_signals::Signal;
    let id = WindowId::from_raw(std::num::NonZeroU64::new(9_731).unwrap());
    assert!(
        openapp_platform::__private::window_handle(id).is_none(),
        "not live yet"
    );
    register_window(id, Signal::new(Size::default()));
    let handle = openapp_platform::__private::window_handle(id).expect("live window");
    assert_eq!(handle.id(), id);
    unregister_window(id);
    assert!(
        openapp_platform::__private::window_handle(id).is_none(),
        "a closed window's id resolves to None"
    );
}
