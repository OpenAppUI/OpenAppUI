//! Process identity shared by native workers, services and the UI runtime.
use std::sync::{Arc, RwLock};
static CURRENT: RwLock<Option<Arc<str>>> = RwLock::new(None);
/// Read the current embedding application's identity, including from service workers.
pub fn current() -> Option<Arc<str>> {
    CURRENT.read().unwrap_or_else(|p| p.into_inner()).clone()
}
/// Install an identity, returning the previous value for scoped restoration.
///
/// # Errors
/// An identity outside the portable application-id grammar is refused before
/// native dispatch; the current identity stays installed.
pub fn replace(id: Option<Arc<str>>) -> Result<Option<Arc<str>>, openapp_platform::PlatformError> {
    if let Some(id) = &id {
        openapp_platform::identity::validate_app_id(id)?;
    }
    Ok(std::mem::replace(
        &mut *CURRENT.write().unwrap_or_else(|p| p.into_inner()),
        id,
    ))
}
