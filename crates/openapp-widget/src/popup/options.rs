//! Shared sparse options: absent fields preserve a factory's declaration.
use super::*;
/// Sparse configuration shared by [`Popup`] and [`crate::PopupWhen`].
/// Unspecified fields preserve the popup factory declaration; builders override
/// only their named option and retain the same behavior in both mounting paths.
#[derive(Clone, Default)]
pub struct PopupOptions {
    pub(crate) anchor: Option<crate::MaybeSignal<PopupAnchor>>,
    pub(crate) region: Option<crate::MaybeSignal<PopupRegion>>,
    pub(crate) anchor_target: Option<crate::MaybeSignal<Option<WidgetId>>>,
    pub(crate) within: Option<crate::MaybeSignal<bool>>,
    pub(crate) outside: Option<bool>,
    pub(crate) escape: Option<bool>,
    pub(crate) autofocus: bool,
    pub(crate) focus_role: Option<PopupFocus>,
    pub(crate) delivery: Option<OutsideClickDelivery>,
    pub(crate) offset: Option<Point>,
    pub(crate) restore_focus_target: Option<WidgetId>,
    pub(crate) resets: Vec<Rc<dyn Fn()>>,
}
impl PopupOptions {
    /// Empty options preserve the receiving popup's defaults or factory values.
    pub fn new() -> Self {
        Self::default()
    }
    /// Set a constant or reactive anchor descriptor.
    pub fn anchor(mut self, value: impl Into<crate::MaybeSignal<PopupAnchor>>) -> Self {
        self.anchor = Some(value.into());
        self
    }
    /// Bind live owner-local anchor geometry.
    pub fn anchor_region(mut self, value: impl Into<crate::MaybeSignal<PopupRegion>>) -> Self {
        self.region = Some(value.into());
        self
    }
    /// Bind an explicit optional anchor owner.
    pub fn anchor_target(mut self, value: impl Into<crate::MaybeSignal<Option<WidgetId>>>) -> Self {
        self.anchor_target = Some(value.into());
        self
    }
    /// Choose whether outside clicks dismiss the popup.
    pub fn dismiss_on_outside_click(mut self, value: bool) -> Self {
        self.outside = Some(value);
        self
    }
    /// Choose whether Escape dismisses the popup.
    pub fn dismiss_on_escape(mut self, value: bool) -> Self {
        self.escape = Some(value);
        self
    }
    /// Focus the first focusable descendant on mount.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }
    /// Choose modal or accessory focus behavior.
    pub fn focus_role(mut self, value: PopupFocus) -> Self {
        self.focus_role = Some(value);
        self
    }
    /// Choose how the dismissing outside click is delivered.
    pub fn outside_click_delivery(mut self, value: OutsideClickDelivery) -> Self {
        self.delivery = Some(value);
        self
    }
    /// Deliver outside clicks only to text input controls.
    pub fn deliver_outside_click_to_inputs(self) -> Self {
        self.outside_click_delivery(OutsideClickDelivery::ToInputs)
    }
    /// Offset the effective anchor by logical pixels.
    pub fn offset(mut self, value: Point) -> Self {
        self.offset = Some(value);
        self
    }
    /// Restore focus to this mounted widget after dismissal.
    pub fn restore_focus_to<W: ?Sized>(mut self, value: crate::WidgetHandle<W>) -> Self {
        self.restore_focus_target = Some(value.id());
        self
    }
    /// Declare a signal reset performed on every dismissal.
    pub fn reset_on_dismiss<T: Clone + std::fmt::Debug + 'static>(
        mut self,
        signal: impl Into<openapp_signals::SignalBinding<T>>,
        value: T,
    ) -> Self {
        let signal = signal.into();
        self.resets.push(Rc::new(move || signal.set(value.clone())));
        self
    }
    pub(crate) fn anchor_override(
        &self,
        fallback: Option<crate::MaybeSignal<PopupAnchor>>,
    ) -> Option<crate::MaybeSignal<PopupAnchor>> {
        let source = self.anchor.clone();
        match self.offset {
            Some(offset) => source.or(fallback).map(|source| {
                crate::MaybeSignal::computed(move || source.get().with_offset(offset))
            }),
            None => source,
        }
    }
    pub(crate) fn apply_behavior(&self, popup: &mut Popup) {
        if let Some(value) = self.outside {
            popup.dismiss_on_outside_click = value;
        }
        if let Some(value) = self.escape {
            popup.dismiss_on_escape = value;
        }
        if let Some(value) = self.focus_role {
            popup.focus_role = value;
        }
        if let Some(value) = self.delivery {
            popup.outside_click_delivery = value;
        }
        if self.autofocus {
            popup.autofocus = true;
        }
        if let Some(value) = self.restore_focus_target {
            popup.restore_focus_target = Some(value);
        }
        popup.dismiss_resets.extend(self.resets.iter().cloned());
    }
}
