//! The widget fixture installer, with the text model registry text widgets need.
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Widget, WidgetApp};

pub use openapp_widget::test_support::mount::{Capture, MountSpec};

/// Build inside the real app build session, then use the canonical installer.
/// Passing `Size` preserves the existing convenience spelling and settled default.
pub fn mount<W: Widget + 'static>(
    spec: impl Into<MountSpec>,
    root: impl FnOnce() -> W,
) -> HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    spec.into().install_root(root)
}
