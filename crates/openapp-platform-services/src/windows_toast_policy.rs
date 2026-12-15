//! Pure representation and activation decisions shared with the Windows backend.
use crate::{Notification, NotificationActionEvent, NotificationId, NotificationSound};
use openapp_platform::PlatformError;
use std::collections::HashMap;

/// Run registration work only on its owner thread with an installed dispatcher.
pub(crate) fn dispatch_if_ready<T>(
    owner: std::thread::ThreadId,
    current: std::thread::ThreadId,
    installed: bool,
    work: impl FnOnce() -> T,
) -> Option<T> {
    (owner == current && installed).then(work)
}

/// Contain Rust unwinding before returning from a foreign callback boundary.
pub(crate) fn callback_boundary(work: impl FnOnce()) -> bool {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(()) => true,
        Err(payload) => {
            // A custom panic payload can itself panic in Drop. Do not run its
            // destructor outside the foreign boundary's unwind containment.
            std::mem::forget(payload);
            false
        }
    }
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
/// Exercise the production owner/dispatcher registration gate without native calls.
pub fn toast_dispatch_for_test<T>(
    owner: std::thread::ThreadId,
    current: std::thread::ThreadId,
    installed: bool,
    work: impl FnOnce() -> T,
) -> Option<T> {
    dispatch_if_ready(owner, current, installed, work)
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
/// Exercise production panic containment with an owned Rust callback body.
pub fn toast_callback_boundary_for_test(work: impl FnOnce()) -> bool {
    callback_boundary(work)
}

fn unsupported(capability: &'static str) -> PlatformError {
    PlatformError::Unsupported {
        capability,
        backend: "windows-toast",
    }
}

fn escape(value: &str) -> Result<String, PlatformError> {
    if value.len() > 16 * 1024 || value.chars().any(|c| !matches!(c as u32, 9 | 10 | 13 | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)) {
        return Err(unsupported("notification-xml-text"));
    }
    let mut result = String::new();
    for c in value.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&apos;"),
            _ => result.push(c),
        }
    }
    Ok(result)
}

pub(crate) fn xml(notification: &Notification, token: u64) -> Result<String, PlatformError> {
    if notification.icon.is_some() {
        return Err(unsupported("notification-icon"));
    }
    if notification.category.is_some() {
        return Err(unsupported("notification-category"));
    }
    crate::notification::validate_actions(
        notification,
        crate::notification::WINDOWS_ACTION_LIMIT,
        "windows-toast",
    )?;
    for action in &notification.actions {
        escape(&action.id)?;
    }
    let mut result = format!("<toast launch=\"openapp:{token}:body\"><visual><binding template=\"ToastGeneric\"><text>{}</text>", escape(&notification.title)?);
    if let Some(body) = &notification.body {
        result.push_str(&format!("<text>{}</text>", escape(body)?));
    }
    result.push_str("</binding></visual>");
    match &notification.sound {
        NotificationSound::Default => {}
        NotificationSound::None => result.push_str("<audio silent=\"true\"/>"),
        NotificationSound::Named(_) => return Err(unsupported("notification-named-sound")),
    }
    if !notification.actions.is_empty() {
        result.push_str("<actions>");
        for (index, action) in notification.actions.iter().enumerate() {
            result.push_str(&format!("<action content=\"{}\" arguments=\"openapp:{token}:{index}\" activationType=\"foreground\"/>", escape(&action.title)?));
        }
        result.push_str("</actions>");
    }
    result.push_str("</toast>");
    Ok(result)
}

#[derive(Clone)]
pub(crate) struct ActionRecord {
    pub(crate) id: NotificationId,
    actions: Vec<String>,
    user_info: HashMap<String, String>,
}

impl ActionRecord {
    pub(crate) fn new(id: NotificationId, notification: &Notification) -> Self {
        Self {
            id,
            actions: notification
                .actions
                .iter()
                .map(|action| action.id.clone())
                .collect(),
            user_info: notification.user_info.clone(),
        }
    }
    pub(crate) fn activation(
        &self,
        token: u64,
        arguments: &str,
    ) -> Option<NotificationActionEvent> {
        let prefix = format!("openapp:{token}:");
        let index = arguments.strip_prefix(&prefix)?;
        // Canonical decimal prevents aliases; default-body activation is not a
        // button event. Arguments never supply trusted user_info or action ID.
        let number: usize = index.parse().ok()?;
        if number.to_string() != index {
            return None;
        }
        Some(NotificationActionEvent::new(
            self.id.clone(),
            self.actions.get(number)?.clone(),
            self.user_info.clone(),
        ))
    }
}

#[derive(Default)]
pub(crate) struct ActionLedger(HashMap<u64, ActionRecord>);

impl ActionLedger {
    pub(crate) fn insert(&mut self, token: u64, id: NotificationId, notification: &Notification) {
        self.0.insert(token, ActionRecord::new(id, notification));
    }
    pub(crate) fn remove(&mut self, token: u64) {
        self.0.remove(&token);
    }
    pub(crate) fn token(&self, id: &NotificationId) -> Option<u64> {
        self.0
            .iter()
            .find_map(|(token, record)| (&record.id == id).then_some(*token))
    }
    pub(crate) fn activate(
        &mut self,
        token: u64,
        arguments: &str,
    ) -> Option<NotificationActionEvent> {
        let event = self.0.get(&token)?.activation(token, arguments)?;
        self.0.remove(&token); // at most once, cancellation/stale DTOs stay inert
        Some(event)
    }
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
#[derive(Default)]
/// Drive the production per-owner action ledger with task-owned requests.
pub struct ToastActionLedgerForTest(ActionLedger);

#[cfg(any(test, feature = "__test-support"))]
impl ToastActionLedgerForTest {
    /// Retain the action IDs and metadata of one task-owned notification.
    pub fn insert(&mut self, token: u64, id: NotificationId, notification: &Notification) {
        self.0.insert(token, id, notification);
    }
    /// Remove an owned ID so queued activation arguments cannot revive it.
    pub fn cancel(&mut self, id: &NotificationId) {
        if let Some(token) = self.0.token(id) {
            self.0.remove(token);
        }
    }
    /// Consume one valid owned button activation and return its trusted metadata.
    pub fn activate(&mut self, token: u64, arguments: &str) -> Option<NotificationActionEvent> {
        self.0.activate(token, arguments)
    }
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
/// Serialize a task-owned notification through the production XML policy.
pub fn toast_xml_for_test(
    notification: &Notification,
    token: u64,
) -> Result<String, PlatformError> {
    xml(notification, token)
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
/// Decode button arguments against a task-owned notification's retained metadata.
pub fn toast_activation_for_test(
    notification: &Notification,
    token: u64,
    arguments: &str,
) -> Option<NotificationActionEvent> {
    ActionRecord::new(NotificationId::new("owned-test-toast"), notification)
        .activation(token, arguments)
}
