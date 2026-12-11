//! Shared Linux D-Bus stack.
//!
//! Connections use zbus's async-io executor, never a Tokio runtime. Authentication
//! runs on a worker and has a deadline; method calls use the same bounded
//! timeout. Signal consumers keep their `!Send` UI state on the subscribing
//! thread, following the existing filesystem-watch channel/pump pattern.

use smol::stream::StreamExt;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;
use zbus::blocking::Connection;

const TIMEOUT: Duration = Duration::from_millis(500);
static SESSION: OnceLock<Option<Connection>> = OnceLock::new();
static SYSTEM: OnceLock<Option<Connection>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
type Pump = Rc<RefCell<dyn FnMut() -> usize>>;

thread_local! {
    static PUMPS: RefCell<Vec<(u64, Pump)>> = const { RefCell::new(Vec::new()) };
}

fn connect(system_bus: bool) -> Option<Connection> {
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = smol::block_on(smol::future::or(
            async {
                let builder = if system_bus {
                    zbus::connection::Builder::system()
                } else {
                    zbus::connection::Builder::session()
                }?;
                builder.method_timeout(TIMEOUT).max_queued(64).build().await
            },
            async {
                smol::Timer::after(TIMEOUT).await;
                Err(zbus::Error::Failure("D-Bus connection timed out".into()))
            },
        ));
        let _ = sender.send(result.map(Connection::from));
    });
    match receiver.recv_timeout(TIMEOUT + Duration::from_millis(100)) {
        Ok(Ok(connection)) => Some(connection),
        other => {
            log::info!(
                "Linux {} bus unavailable: {other:?}",
                if system_bus { "system" } else { "session" }
            );
            None
        }
    }
}

/// Lazily connect to the session bus. Absence is cached and logged once.
/// Authentication runs off the caller thread and is bounded to 500 ms.
pub fn session() -> Option<Connection> {
    SESSION.get_or_init(|| connect(false)).clone()
}

/// A separately owned, bounded connection for exported objects whose bus name
/// must disappear when their UI handle is dropped.
pub fn dedicated_session() -> Option<Connection> {
    connect(false)
}

/// Bounded producer for callbacks from D-Bus object methods to the UI thread.
pub struct MainThreadSender<T> {
    sender: mpsc::SyncSender<T>,
    cancelled: Arc<AtomicBool>,
    can_post: bool,
}

impl<T> Clone for MainThreadSender<T> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            cancelled: self.cancelled.clone(),
            can_post: self.can_post,
        }
    }
}

impl<T: Send + 'static> MainThreadSender<T> {
    /// Queue without blocking the D-Bus executor. Returns false after teardown
    /// or when the bounded queue is full.
    pub fn send(&self, value: T) -> bool {
        if self.cancelled.load(Ordering::Acquire) {
            return false;
        }
        if self.sender.try_send(value).is_err() {
            return false;
        }
        if self.can_post {
            openapp_async::main_thread_post(|| {
                pump_signals();
            });
        }
        crate::wake_event_loop();
        true
    }
}

/// Register a UI-thread sink. Dropping the guard discards pending callbacks.
pub fn main_thread_channel<T: Send + 'static>(
    sink: impl Fn(T) + 'static,
) -> (MainThreadSender<T>, SignalSubscription) {
    let (sender, receiver) = mpsc::sync_channel(64);
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    let pump: Pump = Rc::new(RefCell::new(move || {
        let mut count = 0;
        while let Ok(value) = receiver.try_recv() {
            if stop.load(Ordering::Acquire) {
                break;
            }
            sink(value);
            count += 1;
        }
        count
    }));
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    push_pump(id, pump);
    (
        MainThreadSender {
            sender,
            cancelled: cancelled.clone(),
            can_post: openapp_async::spawner_installed(),
        },
        SignalSubscription {
            id,
            cancelled,
            worker: None,
            _main_thread: PhantomData,
        },
    )
}

/// Register `pump` under `id`, outside the generic channel constructors (tests/misc_12/conf_tls_outside_hot_patches.rs).
#[cfg_attr(debug_assertions, inline(never))]
fn push_pump(id: u64, pump: Pump) {
    PUMPS.with(|pumps| pumps.borrow_mut().push((id, pump)));
}

/// Lazily connect to the system bus, with the session connection's deadline.
pub fn system() -> Option<Connection> {
    SYSTEM.get_or_init(|| connect(true)).clone()
}

/// Whether desktop access should prefer portals because the app is sandboxed.
pub fn is_sandboxed() -> bool {
    openapp_env::configured("FLATPAK_ID")
        || openapp_env::configured("SNAP")
        || std::path::Path::new("/.flatpak-info").exists()
}

/// Owns a live signal subscription. Drop on the subscribing UI thread stops
/// the reader, removes its match rule and prevents queued late delivery.
pub struct SignalSubscription {
    id: u64,
    cancelled: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    _main_thread: PhantomData<Rc<()>>,
}

impl Drop for SignalSubscription {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        // Appearance subscriptions can be dropped by another TLS destructor
        // after the pump registry has already been destroyed.
        let _ = PUMPS.try_with(|pumps| pumps.borrow_mut().retain(|(id, _)| *id != self.id));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Decode matching signals on an async-io reader and deliver their owned values
/// to `sink` on the subscribing thread. The sink may capture an `Rc` or Signal.
/// With an installed main-thread proxy, delivery wakes and posts to its queue;
/// bare runtimes can explicitly call [`pump_signals`].
pub fn subscribe_signal<T: Send + 'static>(
    connection: &Connection,
    rule: zbus::OwnedMatchRule,
    decode: fn(&zbus::Message) -> Option<T>,
    sink: impl Fn(T) + 'static,
) -> zbus::Result<SignalSubscription> {
    let mut stream = smol::block_on(zbus::MessageStream::for_match_rule(
        rule,
        connection.inner(),
        Some(64),
    ))?;
    let (sender, receiver) = mpsc::sync_channel(64);
    let cancelled = Arc::new(AtomicBool::new(false));
    let alive = cancelled.clone();
    let pump: Pump = Rc::new(RefCell::new(move || {
        let mut count = 0;
        while !alive.load(Ordering::Acquire) {
            let Ok(value) = receiver.try_recv() else {
                break;
            };
            sink(value);
            count += 1;
        }
        count
    }));
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    push_pump(id, pump);
    let stop = cancelled.clone();
    let can_post = openapp_async::spawner_installed();
    let worker = std::thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            let next = smol::block_on(smol::future::or(
                async { Some(stream.next().await) },
                async {
                    smol::Timer::after(Duration::from_millis(100)).await;
                    None
                },
            ));
            match next {
                Some(Some(Ok(message))) => {
                    if let Some(value) = decode(&message) {
                        match sender.try_send(value) {
                            Ok(()) => {
                                if can_post {
                                    openapp_async::main_thread_post(|| {
                                        pump_signals();
                                    });
                                }
                                crate::wake_event_loop();
                            }
                            Err(mpsc::TrySendError::Disconnected(_)) => break,
                            Err(mpsc::TrySendError::Full(_)) => {
                                log::warn!("Linux D-Bus signal queue is full")
                            }
                        }
                    }
                }
                Some(Some(Err(error))) => {
                    log::warn!("Linux D-Bus signal stream ended: {error}");
                    break;
                }
                Some(None) => break,
                None => {}
            }
        }
    });
    Ok(SignalSubscription {
        id,
        cancelled,
        worker: Some(worker),
        _main_thread: PhantomData,
    })
}

/// Drain this thread's subscribed signals. Call on the subscribing UI thread.
/// A snapshot permits sinks to remove subscriptions without borrowing the
/// registry across their callbacks.
#[cfg_attr(debug_assertions, inline(never))]
pub fn pump_signals() -> usize {
    let pumps = PUMPS.with(|pumps| {
        pumps
            .borrow()
            .iter()
            .map(|(_, p)| p.clone())
            .collect::<Vec<_>>()
    });
    pumps.into_iter().map(|pump| (pump.borrow_mut())()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::process::Command;
    use std::time::Instant;

    #[test]
    fn unavailable_bus_is_bounded_and_cached() {
        const CHILD: &str = "OPENAPP_TEST_BUS_ABSENT";
        if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "linux::bus::tests::unavailable_bus_is_bounded_and_cached",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env(
                    "DBUS_SESSION_BUS_ADDRESS",
                    "unix:path=/nonexistent/openapp-bus",
                )
                .env(
                    "DBUS_SYSTEM_BUS_ADDRESS",
                    "unix:path=/nonexistent/openapp-bus",
                )
                .status()
                .unwrap();
            assert!(result.success());
            return;
        }
        let start = Instant::now();
        assert!(session().is_none());
        assert!(system().is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
        let start = Instant::now();
        assert!(session().is_none());
        assert!(start.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn private_bus_delivers_on_subscriber_thread_and_stops_on_drop() {
        const CHILD: &str = "OPENAPP_TEST_PRIVATE_BUS";
        if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
            let result = Command::new("dbus-run-session").arg("--")
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "linux::bus::tests::private_bus_delivers_on_subscriber_thread_and_stops_on_drop", "--nocapture"])
                .env(CHILD, "1").status().unwrap();
            assert!(result.success());
            return;
        }
        let conn = session().expect("private session bus");
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("com.openapp.Test")
            .unwrap()
            .member("Changed")
            .unwrap()
            .build()
            .to_owned();
        let seen = Rc::new(Cell::new(0u32));
        let output = seen.clone();
        let owner = std::thread::current().id();
        let sub = subscribe_signal(
            &conn,
            rule.into(),
            |message| message.body().deserialize::<u32>().ok(),
            move |value| {
                assert_eq!(std::thread::current().id(), owner);
                output.set(value);
            },
        )
        .unwrap();
        conn.emit_signal(
            None::<&str>,
            "/com/openapp/Test",
            "com.openapp.Test",
            "Changed",
            &7u32,
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while seen.get() != 7 && Instant::now() < deadline {
            pump_signals();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(seen.get(), 7);
        let start = Instant::now();
        drop(sub);
        assert!(start.elapsed() < Duration::from_secs(1));
        conn.emit_signal(
            None::<&str>,
            "/com/openapp/Test",
            "com.openapp.Test",
            "Changed",
            &9u32,
        )
        .unwrap();
        assert_eq!(pump_signals(), 0);
        assert_eq!(seen.get(), 7);
    }
}
