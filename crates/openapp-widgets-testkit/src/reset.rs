//! One composed reset flow for framework fixtures.
//! Reset after fixture teardown, on the same worker/clock scope. Construction
//! and registration do not clear state; each owner declares its actual slots.
use openapp_test_worker::reset_registry::{Refused, Registry};

/// Compose the active feature world's owners in dependency order.
/// The optional DevTools owner is added only in its test world.
pub fn registry() -> Result<Registry, Refused> {
    let mut registry = Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_trace::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_paint::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_signals::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_style::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())?;
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_i18n::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_widget::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_text::__test_resets())?;
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_widgets::__test_resets())?;
    #[cfg(feature = "devtools")]
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_devtools::__test_resets())?;
    Ok(registry)
}

/// Reset registered process state after every fixture and runtime has dropped.
/// Owners' thread/lifetime refusal is returned by name; no callback is invoked
/// until the entire composed selection has passed preflight.
pub fn reset_process_state() -> Result<(), Refused> {
    openapp_test_worker::reset_registry::reset_process_state(&registry()?)
}

/// Preserve a narrow observation boundary through the same registry flow.
/// Prefer owned read-and-clear observations while the measured runtime is live.
pub fn reset_selected(ids: &[&str]) -> Result<(), Refused> {
    registry()?.reset_selected(ids)
}
