//! FreeDesktop notifications and sandbox portal delivery, with UI-thread actions.

use crate::{
    Notification, NotificationActionEvent, NotificationIcon, NotificationId, NotificationService,
    NotificationSound, PermissionState, ServiceBackendKind,
};
use openapp_platform::{linux::bus, PlatformError};
use openapp_signals::Signal;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

const HOST: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.Notification";
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Posted {
    id: NotificationId,
    user_info: HashMap<String, String>,
}
struct HostPosted {
    posted: Posted,
    // A desktop daemon may restart and reuse its numeric ids. Bind both
    // delivery and cancellation to the unique owner that accepted this post.
    owner: String,
}
#[derive(Default)]
struct State {
    host: HashMap<u32, HostPosted>,
    portal: HashMap<String, Posted>,
}

/// Linux notification service. Subscriptions belong to the constructing UI thread.
pub struct LinuxNotificationService {
    action: Signal<Option<NotificationActionEvent>>,
    connection: Option<Connection>,
    state: Rc<RefCell<State>>,
    _subscriptions: Vec<bus::SignalSubscription>,
}

enum Event {
    Action(u32, String, String),
    Closed(u32, String),
    PortalAction(String, String),
}

impl Default for LinuxNotificationService {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxNotificationService {
    /// Create a service; unavailable buses fail explicitly when posting.
    pub fn new() -> Self {
        let action = Signal::new(None);
        let state = Rc::new(RefCell::new(State::default()));
        let connection = bus::session();
        let mut subscriptions = Vec::new();
        if let Some(connection) = &connection {
            for (sender, path, interface) in
                [(HOST, PATH, HOST), (PORTAL, PORTAL_PATH, PORTAL_IFACE)]
            {
                let rule = zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .sender(sender)
                    .expect("constant bus name")
                    .path(path)
                    .expect("constant path")
                    .interface(interface)
                    .expect("constant interface")
                    .build()
                    .into_owned();
                let state = state.clone();
                let action = action.clone();
                match bus::subscribe_signal(connection, rule.into(), decode, move |event| {
                    let notification = {
                        let mut state = state.borrow_mut();
                        match event {
                            Event::Action(native, key, sender) => state
                                .host
                                .get(&native)
                                .filter(|posted| posted.owner == sender)
                                .map(|posted| {
                                    NotificationActionEvent::new(
                                        posted.posted.id.clone(),
                                        key,
                                        posted.posted.user_info.clone(),
                                    )
                                }),
                            Event::Closed(native, sender) => {
                                if state
                                    .host
                                    .get(&native)
                                    .is_some_and(|posted| posted.owner == sender)
                                {
                                    state.host.remove(&native);
                                }
                                None
                            }
                            Event::PortalAction(id, key) => state.portal.get(&id).map(|posted| {
                                NotificationActionEvent::new(
                                    posted.id.clone(),
                                    key,
                                    posted.user_info.clone(),
                                )
                            }),
                        }
                    };
                    if let Some(notification) = notification {
                        action.set(Some(notification));
                    }
                }) {
                    Ok(subscription) => subscriptions.push(subscription),
                    Err(error) => log::warn!("Linux notification subscription: {error}"),
                }
            }
        }
        Self {
            action,
            connection,
            state,
            _subscriptions: subscriptions,
        }
    }
}

fn decode(message: &zbus::Message) -> Option<Event> {
    let header = message.header();
    let sender = header.sender()?.as_str().to_owned();
    match (header.interface()?.as_str(), header.member()?.as_str()) {
        (HOST, "ActionInvoked") => {
            let (id, action) = message.body().deserialize().ok()?;
            Some(Event::Action(id, action, sender))
        }
        (HOST, "NotificationClosed") => {
            let (id, _reason): (u32, u32) = message.body().deserialize().ok()?;
            Some(Event::Closed(id, sender))
        }
        (PORTAL_IFACE, "ActionInvoked") => {
            let (id, action, _parameters): (String, String, Vec<OwnedValue>) =
                message.body().deserialize().ok()?;
            Some(Event::PortalAction(id, action))
        }
        _ => None,
    }
}

fn failure(error: impl std::fmt::Display) -> PlatformError {
    log::warn!("Linux notification: {error}");
    PlatformError::Unsupported {
        capability: "notification",
        backend: "linux-dbus",
    }
}

fn text(value: &str) -> OwnedValue {
    Value::from(value).try_to_owned().expect("string variant")
}

fn escape_markup(body: &str) -> String {
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

type HostPayload = (String, String, Vec<String>, HashMap<String, OwnedValue>);

fn host_payload(
    notification: &Notification,
    capabilities: &[String],
) -> Result<HostPayload, PlatformError> {
    let mut hints = HashMap::new();
    if let Some(app_id) = crate::app_identity::current() {
        hints.insert("desktop-entry".into(), text(&app_id));
    }
    if let Some(category) = &notification.category {
        hints.insert("category".into(), text(category));
    }
    match &notification.sound {
        NotificationSound::None => {
            hints.insert("suppress-sound".into(), OwnedValue::from(true));
        }
        NotificationSound::Named(name) => {
            hints.insert("sound-name".into(), text(name));
        }
        NotificationSound::Default => {}
    }
    let mut icon = String::new();
    match &notification.icon {
        Some(NotificationIcon::SystemTemplate(name)) => icon.clone_from(name),
        Some(NotificationIcon::Bytes(bytes)) => {
            let rgba = super::image::rgba(bytes, 128)?;
            let image = Value::new((128i32, 128i32, 512i32, true, 8i32, 4i32, rgba));
            hints.insert("image-data".into(), image.try_to_owned().map_err(failure)?);
        }
        None => {}
    }
    crate::notification::validate_actions(
        notification,
        if capabilities.iter().any(|cap| cap == "actions") {
            usize::MAX
        } else {
            crate::notification::NO_ACTIONS
        },
        "linux-notifications",
    )?;
    let actions = if capabilities.iter().any(|cap| cap == "actions") {
        notification
            .actions
            .iter()
            .flat_map(|action| [action.id.clone(), action.title.clone()])
            .collect()
    } else {
        Vec::new()
    };
    let body = notification.body.as_deref().unwrap_or("");
    let body = if capabilities.iter().any(|cap| cap == "body-markup") {
        escape_markup(body)
    } else {
        body.into()
    };
    Ok((icon, body, actions, hints))
}

impl crate::service_sealed::Sealed for LinuxNotificationService {}
impl NotificationService for LinuxNotificationService {
    fn post(&self, notification: Notification) -> Result<NotificationId, PlatformError> {
        crate::notification::validate_actions(&notification, usize::MAX, "linux")?;
        let connection = self
            .connection
            .as_ref()
            .ok_or_else(|| failure("session bus unavailable"))?;
        let id = NotificationId::new(format!(
            "openapp-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let posted = Posted {
            id: id.clone(),
            user_info: notification.user_info.clone(),
        };
        if bus::is_sandboxed() {
            let proxy =
                Proxy::new(connection, PORTAL, PORTAL_PATH, PORTAL_IFACE).map_err(failure)?;
            let mut payload: HashMap<String, OwnedValue> = HashMap::new();
            payload.insert("title".into(), text(&notification.title));
            if let Some(body) = &notification.body {
                payload.insert("body".into(), text(body));
            }
            if let Some(icon) = &notification.icon {
                let icon = match icon {
                    NotificationIcon::SystemTemplate(name) => {
                        Value::new(("themed", Value::new(vec![name.as_str()])))
                    }
                    NotificationIcon::Bytes(bytes) => {
                        Value::new(("bytes", Value::new(bytes.clone())))
                    }
                };
                payload.insert("icon".into(), icon.try_to_owned().map_err(failure)?);
            }
            let buttons: Vec<HashMap<String, OwnedValue>> = notification
                .actions
                .iter()
                .map(|action| {
                    HashMap::from([
                        ("label".into(), text(&action.title)),
                        ("action".into(), text(&action.id)),
                    ])
                })
                .collect();
            if !buttons.is_empty() {
                payload.insert(
                    "buttons".into(),
                    Value::new(buttons).try_to_owned().map_err(failure)?,
                );
            }
            proxy
                .call::<_, _, ()>("AddNotification", &(id.as_str(), payload))
                .map_err(failure)?;
            self.state
                .borrow_mut()
                .portal
                .insert(id.as_str().into(), posted);
        } else {
            let proxy = Proxy::new(connection, HOST, PATH, HOST).map_err(failure)?;
            let capabilities: Vec<String> = proxy.call("GetCapabilities", &()).map_err(failure)?;
            let (icon, body, actions, hints) = host_payload(&notification, &capabilities)?;
            let app_name = crate::app_identity::current()
                .map(|id| id.to_string())
                .unwrap_or_else(|| "OpenApp".into());
            let reply = proxy
                .call_method(
                    "Notify",
                    &(
                        app_name,
                        0u32,
                        icon,
                        notification.title,
                        body,
                        actions,
                        hints,
                        -1i32,
                    ),
                )
                .map_err(failure)?;
            let native: u32 = reply.body().deserialize().map_err(failure)?;
            let owner = reply_owner(&reply)?;
            self.state
                .borrow_mut()
                .host
                .insert(native, HostPosted { posted, owner });
        }
        Ok(id)
    }

    fn cancel(&self, id: NotificationId) {
        let Some(connection) = &self.connection else {
            return;
        };
        let native = self
            .state
            .borrow()
            .host
            .iter()
            .find_map(|(native, posted)| {
                (posted.posted.id == id).then(|| (*native, posted.owner.clone()))
            });
        let result = if let Some((native, owner)) = &native {
            Proxy::new(connection, owner.as_str(), PATH, HOST)
                .and_then(|proxy| proxy.call::<_, _, ()>("CloseNotification", &(native,)))
        } else if self.state.borrow().portal.contains_key(id.as_str()) {
            // Portal ids belong to the application, not a daemon generation.
            // Notifications may persist and must remain withdrawable through
            // the current portal even after its unique owner changes.
            Proxy::new(connection, PORTAL, PORTAL_PATH, PORTAL_IFACE)
                .and_then(|proxy| proxy.call::<_, _, ()>("RemoveNotification", &(id.as_str(),)))
        } else {
            return;
        };
        match result {
            Ok(()) => {
                let mut state = self.state.borrow_mut();
                if let Some((native, _)) = native {
                    state.host.remove(&native);
                }
                state.portal.remove(id.as_str());
            }
            Err(error) => {
                failure(error);
            }
        }
    }

    fn request_permission(&self) -> impl std::future::Future<Output = PermissionState> {
        let granted = self
            .connection
            .as_ref()
            .and_then(|connection| zbus::blocking::fdo::DBusProxy::new(connection).ok())
            .is_some_and(|proxy| {
                proxy
                    .name_has_owner(
                        if bus::is_sandboxed() { PORTAL } else { HOST }
                            .try_into()
                            .expect("constant name"),
                    )
                    .unwrap_or(false)
            });
        std::future::ready(if granted {
            PermissionState::Granted
        } else {
            PermissionState::Denied
        })
    }
    fn action_signal(&self) -> openapp_signals::ReadSignal<Option<NotificationActionEvent>> {
        self.action.read_only()
    }
    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::LinuxNotification
    }
}

fn reply_owner(reply: &zbus::Message) -> Result<String, PlatformError> {
    reply
        .header()
        .sender()
        .map(|sender| sender.as_str().to_owned())
        .ok_or_else(|| failure("notification reply has no unique sender"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capability_payload_preserves_plain_text_and_escapes_markup() {
        let notification = Notification::new("title")
            .with_body("<b>a & b</b>")
            .with_action(crate::NotificationAction::new("yes", "Yes"));
        assert!(
            host_payload(&notification, &[]).is_err(),
            "actions must never be silently dropped"
        );
        let mut plain_notification = notification.clone();
        plain_notification.actions.clear();
        let (_, plain, actions, _) = host_payload(&plain_notification, &[]).unwrap();
        assert_eq!(plain, "<b>a & b</b>");
        assert!(actions.is_empty());
        let (_, markup, actions, _) =
            host_payload(&notification, &["actions".into(), "body-markup".into()]).unwrap();
        assert_eq!(markup, "&lt;b&gt;a &amp; b&lt;/b&gt;");
        assert_eq!(actions, ["yes", "Yes"]);
    }
}
