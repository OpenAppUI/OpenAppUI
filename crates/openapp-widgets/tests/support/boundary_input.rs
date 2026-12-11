//! Declare the host gesture for the line/document-boundary fixture intent.
use openapp_platform::{Key, Modifiers, UiEvent};
pub(crate) fn boundary_event(mut key: Key, mut modifiers: Modifiers) -> UiEvent {
    if !cfg!(target_os = "macos")
        && modifiers.accelerator
        && matches!(
            key,
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
        )
    {
        let document = matches!(key, Key::ArrowUp | Key::ArrowDown);
        key = match key {
            Key::ArrowLeft | Key::ArrowUp => Key::Home,
            Key::ArrowRight | Key::ArrowDown => Key::End,
            other => other,
        };
        if matches!(key, Key::Home | Key::End) {
            modifiers.accelerator = document;
        }
    }
    openapp_platform::input_recipe::KeyDown {
        key,
        modifiers,
        repeat: false,
    }
    .build()
}
