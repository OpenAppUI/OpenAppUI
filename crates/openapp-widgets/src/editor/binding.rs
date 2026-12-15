//! Bound-value synchronization with explicit publication timing.
use openapp_signals::SignalBinding;
use openapp_signals::{guarded_root_effect, EffectHandle, ReadSignal};
pub(crate) trait BoundText: 'static {
    fn cancel_composition(&self);
    fn current_text(&self) -> String;
    fn replace_text(&self, text: &str);
}
/// Whole-signal external writes cancel preedit, including same-value writes.
/// Projected bindings observe an equality-filtered field view, so sibling writes
/// never disturb composition; changed field values remain replacement boundaries.
pub(crate) fn external(
    value: impl Into<SignalBinding<String>>,
    handle: impl BoundText,
) -> EffectHandle {
    let value = value.into().read_only();
    guarded_root_effect(move || {
        let text = value.get();
        handle.cancel_composition();
        if handle.current_text() != text {
            handle.replace_text(&text);
        }
    })
}
/// Styled editors publish after their model text publication flush. Plain
/// editors publish synchronously through ModelEditor::publish_change.
pub(crate) fn publication(
    value: SignalBinding<String>,
    text: ReadSignal<openapp_text::TextView>,
) -> EffectHandle {
    guarded_root_effect(move || {
        let text = text.get().with(str::to_owned);
        if value.peek() != text {
            value.set_if_changed(text);
        }
    })
}
