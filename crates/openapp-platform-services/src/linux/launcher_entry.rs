//! Unity LauncherEntry badge/progress signals, also consumed by compatible KDE docks.

#![allow(missing_docs)] // zbus-generated signal helpers.

use openapp_platform::{linux::bus, PlatformError};
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

const PATH: &str = "/com/openapp/LauncherEntry";
const IFACE: &str = "com.canonical.Unity.LauncherEntry";
struct Export;
#[zbus::interface(name = "com.canonical.Unity.LauncherEntry")]
impl Export {
    #[zbus(signal)]
    async fn update(
        context: &zbus::object_server::SignalEmitter<'_>,
        app_uri: &str,
        properties: HashMap<&str, OwnedValue>,
    ) -> zbus::Result<()>;
}

/// Owned launcher badge/progress publisher, keyed by the application's desktop id.
/// Compatible Ubuntu/KDE docks consume [`Self::update`]; other desktops ignore
/// the signals. Dropping it only releases its connection: the public
/// [`crate::launcher_entry::LauncherEntry`] that owns it publishes the cleared
/// count, progress and urgency first.
pub struct LauncherEntry {
    connection: zbus::blocking::Connection,
    uri: String,
}
impl LauncherEntry {
    /// Export a publisher. A desktop without a compatible dock ignores its signals.
    pub fn new(app_id: &str) -> Result<Self, PlatformError> {
        crate::app_dir::validate_app_id(app_id, "launcher_entry")?;
        if !app_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return Err(failure("invalid desktop id"));
        }
        let connection =
            bus::dedicated_session().ok_or_else(|| failure("session bus unavailable"))?;
        connection
            .object_server()
            .at(PATH, Export)
            .map_err(failure)?;
        Ok(Self {
            connection,
            uri: format!("application://{app_id}.desktop"),
        })
    }

    /// Publish badge count, progress in 0..=1, and urgency. None hides that indicator.
    pub fn update(
        &self,
        count: Option<i64>,
        progress: Option<f64>,
        urgent: bool,
    ) -> Result<(), PlatformError> {
        if count.is_some_and(|count| count < 0)
            || progress
                .is_some_and(|progress| !progress.is_finite() || !(0.0..=1.0).contains(&progress))
        {
            return Err(failure("invalid badge count or progress"));
        }
        let properties = HashMap::from([
            ("count", OwnedValue::from(count.unwrap_or(0))),
            ("count-visible", OwnedValue::from(count.is_some())),
            ("progress", OwnedValue::from(progress.unwrap_or(0.0))),
            ("progress-visible", OwnedValue::from(progress.is_some())),
            ("urgent", OwnedValue::from(urgent)),
        ]);
        self.connection
            .emit_signal(
                None::<&str>,
                PATH,
                IFACE,
                "Update",
                &(&self.uri, properties),
            )
            .map_err(failure)
    }
}
impl Drop for LauncherEntry {
    fn drop(&mut self) {
        // The facade's drop already cleared the badge; release the bus name.
        let _ = self.connection.clone().close();
    }
}
fn failure(error: impl ToString) -> PlatformError {
    log::debug!("Linux launcher entry: {}", error.to_string());
    PlatformError::Unsupported {
        capability: "launcher-entry",
        backend: "linux-dbus",
    }
}
