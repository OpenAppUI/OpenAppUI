//! PRIMARY selection capability, inert on hosts without that transport.
#[cfg(target_os = "linux")]
use openapp_platform::Clipboard;
use openapp_platform::PlatformError;

/// Publish the current selected text; unsupported hosts accept the inert call.
pub fn publish(text: &str) -> Result<(), PlatformError> {
    #[cfg(target_os = "linux")]
    {
        Clipboard::set_primary_text(text)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = text;
        Ok(())
    }
}

/// Snapshot the current PRIMARY paste, absent on unsupported hosts.
pub fn take_primary_paste() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        Clipboard::get_primary_text()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Publishes selection after the handler, including its early returns.
#[must_use = "Keep this guard until the handler returns so its selection is published"]
pub struct Publisher<F: FnOnce()>(Option<F>);
/// Run the supplied publication when the handler scope ends.
pub fn on_return<F: FnOnce()>(publish: F) -> Publisher<F> {
    Publisher(Some(publish))
}
impl<F: FnOnce()> Drop for Publisher<F> {
    fn drop(&mut self) {
        if let Some(publish) = self.0.take() {
            publish();
        }
    }
}
