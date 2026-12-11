use super::support::{quiet, serve, wait, IMAGE};
use openapp_platform::linux::bus;
use openapp_platform_services::{
    linux::notification::LinuxNotificationService, Notification, NotificationAction,
    NotificationIcon, NotificationId, NotificationService, NotificationSound,
};
use openapp_signals::{guarded_root_effect, SignalRuntime};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Value};

const HOST: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.Notification";

#[derive(Default)]
struct Post {
    native: u32,
    icon: String,
    body: String,
    actions: Vec<String>,
    hints: HashMap<String, OwnedValue>,
}
#[derive(Default)]
struct HostState {
    posts: Vec<Post>,
    closed: Vec<u32>,
    capabilities: Vec<String>,
    fail_capabilities: bool,
    fail_post: bool,
    fail_close: bool,
    stall: bool,
}
struct Host(Arc<Mutex<HostState>>);
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Host {
    async fn get_capabilities(&self) -> zbus::fdo::Result<Vec<String>> {
        let stall = self.0.lock().unwrap().stall;
        if stall {
            smol::Timer::after(Duration::from_secs(10)).await;
        }
        let state = self.0.lock().unwrap();
        if state.fail_capabilities {
            return Err(zbus::fdo::Error::Failed("capabilities rejected".into()));
        }
        Ok(state.capabilities.clone())
    }
    #[allow(clippy::too_many_arguments)] // FreeDesktop's fixed wire signature.
    fn notify(
        &self,
        _app: &str,
        replaces: u32,
        icon: String,
        _title: &str,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        timeout: i32,
    ) -> zbus::fdo::Result<u32> {
        assert_eq!((replaces, timeout), (0, -1));
        let mut state = self.0.lock().unwrap();
        if state.fail_post {
            return Err(zbus::fdo::Error::Failed("post rejected".into()));
        }
        let native = 100 + state.posts.len() as u32;
        state.posts.push(Post {
            native,
            icon,
            body,
            actions,
            hints,
        });
        Ok(native)
    }
    fn close_notification(&self, native: u32) -> zbus::fdo::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.fail_close {
            return Err(zbus::fdo::Error::Failed("close rejected".into()));
        }
        state.closed.push(native);
        Ok(())
    }
}
fn host() -> (Connection, Arc<Mutex<HostState>>) {
    let state = Arc::new(Mutex::new(HostState {
        capabilities: vec!["actions".into(), "body-markup".into()],
        ..Default::default()
    }));
    (serve(HOST, PATH, Host(state.clone())), state)
}
fn action(connection: &Connection, id: u32, key: &str) {
    connection
        .emit_signal(None::<&str>, PATH, HOST, "ActionInvoked", &(id, key))
        .unwrap();
}
fn notification(label: &str) -> Notification {
    Notification::new(label)
        .with_action(NotificationAction::new("open", "Open"))
        .with_user_info("document", label)
}

pub fn distinct_ids() {
    let (host, state) = host();
    let service = LinuxNotificationService::new();
    let first = service.post(notification("first")).unwrap();
    let second = service.post(notification("second")).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        state
            .lock()
            .unwrap()
            .posts
            .iter()
            .map(|post| post.native)
            .collect::<Vec<_>>(),
        [100, 101]
    );
    let signal = service.action_signal();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let captured = seen.clone();
    let ui = std::thread::current().id();
    let _effect = guarded_root_effect(move || {
        if let Some(event) = signal.get() {
            assert_eq!(std::thread::current().id(), ui);
            captured.borrow_mut().push(event);
        }
    });
    SignalRuntime::flush();
    for (native, id, document) in [(101, second, "second"), (100, first, "first")] {
        action(&host, native, "open");
        wait(|| seen.borrow().len() == if native == 101 { 1 } else { 2 });
        let event = seen.borrow().last().unwrap().clone();
        assert_eq!(event.id, id);
        assert_eq!(event.action_id, "open");
        assert_eq!(event.user_info["document"], document);
    }
}

pub fn cancel_retry() {
    let (_host, state) = host();
    let service = LinuxNotificationService::new();
    let id = service.post(notification("retry")).unwrap();
    state.lock().unwrap().fail_close = true;
    service.cancel(id.clone());
    assert!(state.lock().unwrap().closed.is_empty());
    state.lock().unwrap().fail_close = false;
    service.cancel(id.clone());
    service.cancel(id);
    service.cancel(NotificationId::new("never posted"));
    assert_eq!(state.lock().unwrap().closed, [100]);
}

pub fn errors_and_capabilities() {
    let (_host, state) = host();
    let service = LinuxNotificationService::new();
    state.lock().unwrap().fail_capabilities = true;
    assert!(service.post(notification("no capabilities")).is_err());
    assert!(state.lock().unwrap().posts.is_empty());
    state.lock().unwrap().fail_capabilities = false;
    state.lock().unwrap().fail_post = true;
    assert!(service.post(notification("post failure")).is_err());
    state.lock().unwrap().fail_post = false;
    state.lock().unwrap().capabilities.clear();
    let plain = notification("plain")
        .with_body("<x>& text")
        .with_icon(NotificationIcon::SystemTemplate(
            "dialog-information".into(),
        ))
        .with_sound(NotificationSound::Named("message-new-instant".into()))
        .with_category("im.received");
    assert!(
        service.post(plain.clone()).is_err(),
        "unsupported actions must refuse before dispatch"
    );
    assert!(state.lock().unwrap().posts.is_empty());
    let mut plain = plain;
    plain.actions.clear();
    service.post(plain).unwrap();
    service
        .post(Notification::new("silent").with_sound(NotificationSound::None))
        .unwrap();
    let state = state.lock().unwrap();
    assert_eq!(state.posts[0].body, "<x>& text");
    assert!(state.posts[0].actions.is_empty());
    assert_eq!(state.posts[0].icon, "dialog-information");
    assert_eq!(
        <&str>::try_from(&state.posts[0].hints["category"]).unwrap(),
        "im.received"
    );
    assert_eq!(
        <&str>::try_from(&state.posts[0].hints["sound-name"]).unwrap(),
        "message-new-instant"
    );
    assert!(bool::try_from(&state.posts[1].hints["suppress-sound"]).unwrap());
}

pub fn filtered_events() {
    let (host, _state) = host();
    let service = LinuxNotificationService::new();
    let retired = service.post(notification("retired")).unwrap();
    service.cancel(retired);
    let live = service.post(notification("barrier")).unwrap();
    let rogue = Connection::session().unwrap();
    action(&rogue, 101, "forged");
    // A synchronous call ensures the bus consumed the rogue signal before the
    // legitimate sender's ordered barrier. No absence assertion uses a sleep.
    zbus::blocking::fdo::DBusProxy::new(&rogue)
        .unwrap()
        .list_names()
        .unwrap();
    host.emit_signal(None::<&str>, PATH, HOST, "ActionInvoked", &("not-an-id",))
        .unwrap();
    action(&host, 100, "late");
    action(&host, 999, "unknown");
    let signal = service.action_signal();
    let events = Rc::new(RefCell::new(Vec::new()));
    let capture = events.clone();
    let _effect = guarded_root_effect(move || {
        if let Some(event) = signal.get() {
            capture.borrow_mut().push(event);
        }
    });
    SignalRuntime::flush();
    quiet(|| events.borrow().is_empty());
    action(&host, 101, "open");
    wait(|| !events.borrow().is_empty());
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].id, live);
    assert_eq!(events.borrow()[0].action_id, "open");
}

pub fn owner_restart() {
    let (old, _old_state) = host();
    let service = LinuxNotificationService::new();
    let stale = service.post(notification("previous server")).unwrap();
    let observed = service.action_signal();
    action(&old, 100, "before-restart");
    wait(|| observed.peek().is_some());
    assert_eq!(observed.peek().unwrap().id, stale);
    old.close().unwrap();
    let (replacement, state) = host();
    let other_service = LinuxNotificationService::new();
    let unrelated = other_service.post(notification("new server")).unwrap();
    // New servers legitimately start their native id counter at 100 again.
    action(&replacement, 100, "open");
    let barrier = other_service.action_signal();
    wait(|| barrier.peek().is_some());
    assert_eq!(barrier.peek().unwrap().id, unrelated);
    quiet(|| observed.peek().unwrap().action_id == "before-restart");
    service.cancel(stale);
    assert!(
        state.lock().unwrap().closed.is_empty(),
        "a stale id must not close another server's notification"
    );
    assert_eq!(
        observed.peek().unwrap().action_id,
        "before-restart",
        "new owner must not dispatch old metadata"
    );
}

pub fn method_deadline() {
    let (_host, state) = host();
    let service = LinuxNotificationService::new();
    state.lock().unwrap().stall = true;
    let start = Instant::now();
    assert!(service.post(notification("stalled server")).is_err());
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "documented method deadline must bound a stalled peer"
    );
}

#[derive(Default)]
struct PortalState {
    posts: Vec<(String, HashMap<String, OwnedValue>)>,
    cancelled: Vec<String>,
    reject: bool,
}
struct Portal(Arc<Mutex<PortalState>>);
#[zbus::interface(name = "org.freedesktop.portal.Notification")]
impl Portal {
    fn add_notification(
        &self,
        id: String,
        payload: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.reject {
            return Err(zbus::fdo::Error::AccessDenied("portal denied".into()));
        }
        state.posts.push((id, payload));
        Ok(())
    }
    fn remove_notification(&self, id: String) {
        self.0.lock().unwrap().cancelled.push(id);
    }
    #[zbus(property)]
    fn version(&self) -> u32 {
        2
    }
}
fn portal() -> (Connection, Arc<Mutex<PortalState>>) {
    let state = Arc::new(Mutex::new(PortalState::default()));
    (serve(PORTAL, PORTAL_PATH, Portal(state.clone())), state)
}
fn portal_action(connection: &Connection, id: &NotificationId) {
    connection
        .emit_signal(
            None::<&str>,
            PORTAL_PATH,
            PORTAL_IFACE,
            "ActionInvoked",
            &(id.as_str(), "open", Vec::<OwnedValue>::new()),
        )
        .unwrap();
}
pub fn portal_payload() {
    assert!(bus::is_sandboxed());
    let (_host, host_state) = host();
    let (_portal, state) = portal();
    let service = LinuxNotificationService::new();
    let id = service
        .post(
            notification("portal")
                .with_body("<raw> & body")
                .with_icon(NotificationIcon::Bytes(IMAGE.to_vec())),
        )
        .unwrap();
    {
        let state = state.lock().unwrap();
        assert_eq!(state.posts[0].0, id.as_str());
        let payload = &state.posts[0].1;
        assert_eq!(<&str>::try_from(&payload["title"]).unwrap(), "portal");
        assert_eq!(<&str>::try_from(&payload["body"]).unwrap(), "<raw> & body");
        let (kind, bytes): (String, OwnedValue) =
            payload["icon"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(kind, "bytes");
        assert_eq!(Value::from(bytes).downcast::<Vec<u8>>().unwrap(), IMAGE);
        let buttons: Vec<HashMap<String, OwnedValue>> =
            payload["buttons"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(buttons.len(), 1);
        assert_eq!(<&str>::try_from(&buttons[0]["action"]).unwrap(), "open");
        assert_eq!(<&str>::try_from(&buttons[0]["label"]).unwrap(), "Open");
    }
    state.lock().unwrap().reject = true;
    assert!(service.post(notification("denied")).is_err());
    assert_eq!(state.lock().unwrap().posts.len(), 1);
    assert!(
        host_state.lock().unwrap().posts.is_empty(),
        "sandbox errors must not fall through to host notifications"
    );
}
pub fn portal_drop() {
    let (portal, state) = portal();
    let service = LinuxNotificationService::new();
    let retired = service.post(notification("cancel")).unwrap();
    service.cancel(retired.clone());
    service.cancel(retired.clone());
    assert_eq!(state.lock().unwrap().cancelled, [retired.as_str()]);
    let signal = service.action_signal();
    let live = service.post(notification("owner drops")).unwrap();
    portal_action(&portal, &live);
    drop(service);
    let other = LinuxNotificationService::new();
    let barrier = other.post(notification("barrier")).unwrap();
    portal_action(&portal, &retired);
    portal_action(&portal, &live);
    portal_action(&portal, &barrier);
    wait(|| other.action_signal().peek().is_some());
    assert_eq!(other.action_signal().peek().unwrap().id, barrier);
    assert!(
        signal.peek().is_none(),
        "dropping a service removes queued and late callbacks even if its Signal is retained"
    );
}

pub fn portal_restart() {
    let (previous, previous_state) = portal();
    let service = LinuxNotificationService::new();
    let stale = service.post(notification("previous portal")).unwrap();
    previous.close().unwrap();
    let (replacement, state) = portal();
    // Portal ids are application-owned; persistent desktop notifications can
    // survive the portal process. Restore the accepted wire payloads in the
    // replacement fixture, then exercise the original client's action/cancel.
    state.lock().unwrap().posts = std::mem::take(&mut previous_state.lock().unwrap().posts);
    let other = LinuxNotificationService::new();
    let live = other.post(notification("new portal")).unwrap();
    portal_action(&replacement, &stale);
    portal_action(&replacement, &live);
    wait(|| other.action_signal().peek().is_some());
    assert_eq!(other.action_signal().peek().unwrap().id, live);
    wait(|| service.action_signal().peek().is_some());
    let event = service.action_signal().peek().unwrap();
    assert_eq!(event.id, stale);
    assert_eq!(event.user_info["document"], "previous portal");
    service.cancel(stale.clone());
    assert_eq!(state.lock().unwrap().cancelled, [stale.as_str()]);
    assert_eq!(other.action_signal().peek().unwrap().id, live);
}
