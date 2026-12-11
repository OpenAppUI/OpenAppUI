//! Windows notification floor: existing owned tray entry, title/body and guarded latest cancellation.
//! Shell acceptance does not guarantee visibility (quiet time/system settings may suppress it).
//! Installer-provisioned AUMID enables rich text/buttons; icons/category/named sounds remain explicit Unsupported.
//! Foreground WinRT button callbacks carry owned IDs; balloon callbacks never misattribute clicks to that stream.
use super::tray::{first_live_entry, WindowsTrayInner};
use crate::{
    Notification, NotificationActionEvent, NotificationId, NotificationService, PermissionState,
    ServiceBackendKind,
};
use openapp_platform::PlatformError;
use openapp_signals::Signal;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
struct Posted {
    id: NotificationId,
    entry: Weak<WindowsTrayInner>,
}
// IDs are process-wide even if separate UI threads own separate Shell entries.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
thread_local! {
    // The latest ID is shared across service instances, so an old instance cannot cancel a newer post.
    static LATEST: RefCell<HashMap<(isize,u32), Posted>> = RefCell::new(HashMap::new());
}
fn failure(capability: &'static str) -> PlatformError {
    PlatformError::Unsupported {
        capability,
        backend: "windows-balloon-floor",
    }
}
/// Native Windows balloon notification floor. It posts only through an app-owned tray entry.
pub struct WindowsNotificationService {
    action: Signal<Option<NotificationActionEvent>>,
    toast: Option<Rc<super::toast::ToastOwner>>,
}
impl WindowsNotificationService {
    /// Construct the service without posting, provisioning identity or installing an icon.
    pub fn new() -> Self {
        let action = Signal::new(None);
        Self {
            toast: super::toast::ToastOwner::new(action.clone()),
            action,
        }
    }
}
impl Default for WindowsNotificationService {
    fn default() -> Self {
        Self::new()
    }
}
impl crate::service_sealed::Sealed for WindowsNotificationService {}
impl NotificationService for WindowsNotificationService {
    #[cfg_attr(debug_assertions, inline(never))]
    fn post(&self, notification: Notification) -> Result<NotificationId, PlatformError> {
        crate::notification::validate_actions(
            &notification,
            crate::notification::WINDOWS_ACTION_LIMIT,
            "windows",
        )?;
        if let Some(toast) = &self.toast {
            if let Some(id) = toast.post(&notification)? {
                return Ok(id);
            }
        }
        // Disabled/unavailable rich route preserves svc-16's plain owned-tray
        // floor; richer requests are rejected by its representation validator.
        let payload = crate::notification::windows_balloon_payload(&notification)?;
        let entry = first_live_entry().ok_or_else(|| failure("notification-no-tray"))?;
        let number = NEXT_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| failure("notification-id-exhausted"))?;
        entry.balloon(payload.title, payload.body, payload.silent)?;
        let id = NotificationId::new(format!("win-balloon:{}:{number}", std::process::id()));
        LATEST.with(|latest| {
            let mut latest = latest.borrow_mut();
            latest.retain(|_, item| item.entry.upgrade().is_some_and(|entry| entry.is_live()));
            latest.insert(
                entry.notification_key(),
                Posted {
                    id: id.clone(),
                    entry: Rc::downgrade(&entry),
                },
            );
        });
        Ok(id)
    }
    #[cfg_attr(debug_assertions, inline(never))]
    fn cancel(&self, id: NotificationId) {
        if self.toast.as_ref().is_some_and(|toast| toast.cancel(&id)) {
            return;
        }
        let item = LATEST.with(|latest| {
            let mut latest = latest.borrow_mut();
            let key = latest
                .iter()
                .find_map(|(key, item)| (item.id == id).then_some(*key));
            key.and_then(|key| latest.remove(&key))
        });
        if let Some(entry) = item
            .and_then(|item| item.entry.upgrade())
            .filter(|entry| entry.is_live())
        {
            if let Err(e) = entry.balloon([0; 64], [0; 256], true) {
                log::warn!("Windows notification cancellation rejected: {e}");
            }
        }
    }
    fn request_permission(&self) -> impl std::future::Future<Output = PermissionState> {
        // The trait reports availability of this service's effective route.
        // An existing owned tray gives the same Granted floor as svc-16; rich
        // toast denial/unavailability remains explicit when no floor exists.
        let permission = self.toast.as_ref().map_or(
            PermissionState::Unavailable {
                reason: "notification identity owner unavailable",
            },
            |toast| toast.permission(),
        );
        std::future::ready(if first_live_entry().is_some() {
            PermissionState::Granted
        } else {
            permission
        })
    }
    fn action_signal(&self) -> openapp_signals::ReadSignal<Option<NotificationActionEvent>> {
        self.action.read_only()
    }
    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::WindowsNotification
    }
}
/// The last accepted ID for an owned entry, shared across service instances; no native mutation.
#[cfg(any(test, feature = "__test-support"))]
pub fn latest_balloon_for_test(handle: &crate::TrayHandle) -> Option<NotificationId> {
    let entry = handle.windows.as_ref().filter(|e| e.is_live())?;
    LATEST.with(|latest| {
        latest
            .borrow()
            .get(&entry.notification_key())
            .map(|item| item.id.clone())
    })
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
/// Count rich posts that passed the owner dispatcher guard before native query.
pub fn toast_native_post_entries_for_test() -> u64 {
    super::toast::native_post_entries_for_test()
}
