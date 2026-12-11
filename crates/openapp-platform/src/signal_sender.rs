//! [`SignalSender`]: a typed `Send` handle a worker thread writes a
//! main-thread [`Signal`](openapp_signals::Signal) through.
//!
//! A `Signal` is main-thread-only (`!Send`), and
//! [`MainThreadProxy::post`](openapp_async::MainThreadProxy::post) takes a
//! `Send` closure, so a worker cannot carry the signal itself. The sender
//! carries a key instead: the main thread keeps a type-erased writer for the
//! signal under that key, and each [`SignalSender::send`] posts the value
//! home, where it resolves the key and sets the signal.
//!
//! The writer table is a thread-local. Every access to it sits in a
//! non-generic, never-inlined function of this crate, so a hot-patched app
//! (which gets its own copy of every thread-local the PATCH names) still
//! reaches the framework's one table.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::ThreadId;

use openapp_async::MainThreadProxy;
use openapp_signals::{Signal, WeakSignal};

/// A type-erased value on its way home.
type Value = Box<dyn Any + Send>;

/// `Err` when the calling thread is not one the runtime runs on (no spawner
/// installed here), so a sender built on it could never reach its signal.
#[cfg_attr(debug_assertions, inline(never))]
fn refuse_off_runtime_thread() -> Result<(), crate::PlatformError> {
    if openapp_async::spawner_installed() {
        return Ok(());
    }
    let message = format!(
        "the runtime does not run on thread {:?} (no spawner installed here); build the \
         sender on the main thread, where its signal lives",
        std::thread::current().id()
    );
    #[cfg(debug_assertions)]
    eprintln!("[openapp] SignalSender::new: {message}");
    Err(crate::PlatformError::RuntimeNotStarted {
        message: format!("SignalSender::new: {message}"),
    })
}

/// A type-erased writer: sets its signal from a [`Value`]; `false` once the
/// signal is gone.
type Writer = Rc<dyn Fn(Value) -> bool>;

thread_local! {
    /// Main-thread writers by key: one per sender, each over a weak signal.
    static TARGETS: RefCell<HashMap<u64, Writer>> = RefCell::new(HashMap::new());
}

/// Register `writer` under `key` on this thread.
#[cfg_attr(debug_assertions, inline(never))]
fn register_target(key: u64, writer: Writer) {
    TARGETS.with(|targets| targets.borrow_mut().insert(key, writer));
}

/// Remove the writer under `key` (a no-op after thread-local teardown).
#[cfg_attr(debug_assertions, inline(never))]
fn remove_target(key: u64) {
    let _ = TARGETS.try_with(|targets| targets.borrow_mut().remove(&key));
}

/// The writer under `key`, cloned out so the table is not borrowed while the
/// signal's subscribers run (they may build senders of their own).
#[cfg_attr(debug_assertions, inline(never))]
fn target(key: u64) -> Option<Writer> {
    TARGETS.with(|targets| targets.borrow().get(&key).map(Rc::clone))
}

/// Deliver `value` to the writer under `key`. Runs on the thread that drains
/// the proxy; the writer lives on `home`, the thread that built the sender.
/// A delivery on another thread cannot reach the signal and says so.
#[cfg_attr(debug_assertions, inline(never))]
fn deliver(key: u64, home: ThreadId, value: Value) {
    let here = std::thread::current().id();
    if here != home {
        log::error!(
            "SignalSender: a write was drained on {here:?}, but the sender was built on \
             {home:?}; build the sender on the thread that drains the main-thread proxy"
        );
        #[cfg(debug_assertions)]
        eprintln!(
            "[openapp] SignalSender: a write was drained on {here:?}, but the sender was \
             built on {home:?}; the write is dropped"
        );
        return;
    }
    if target(key).is_some_and(|writer| !writer(value)) {
        remove_target(key);
    }
}

/// Key mint shared by every sender.
static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// The shared part of every clone of one sender: its key, the thread its
/// writer lives on, and the proxy that carries writes home. The last clone's
/// drop removes the writer.
struct Target {
    key: u64,
    home: ThreadId,
    proxy: MainThreadProxy,
}

impl Drop for Target {
    fn drop(&mut self) {
        let key = self.key;
        self.proxy.post(Box::new(move || remove_target(key)));
    }
}

/// A `Send + Clone` handle that writes one main-thread [`Signal<T>`] from any
/// thread.
///
/// Built on the main thread (the thread that drains the proxy, where the
/// signal lives) from the signal and the app's [`MainThreadProxy`]
/// (`openapp::main_thread_proxy()` in an app; the function lives in
/// `openapp-async`); moved into a worker.
/// [`send`](Self::send) posts the write: the signal reads the value after the
/// next main-thread drain, writes from one thread arrive in send order, and a
/// send after the signal was dropped does nothing. The sender holds the
/// signal weakly, so it never keeps a closed window's state alive. A sender
/// [`new`](Self::new) refuses a thread the runtime does not run on (one
/// with no spawner installed): it returns
/// [`PlatformError::RuntimeNotStarted`](crate::PlatformError::RuntimeNotStarted)
/// and writes a stderr line in debug builds. A write drained on a thread other
/// than the sender's own is reported (an error log, and a stderr line in debug
/// builds) and dropped.
///
/// (The example needs the `openapp` umbrella crate, which this crate cannot
/// depend on; it compiles as a doctest there, on `openapp::SignalSender`.)
/// ```ignore
/// use openapp::prelude::*;
/// use openapp::{main_thread_proxy, SignalSender};
///
/// fn report_progress(progress: &Signal<u32>) -> Result<(), openapp::PlatformError> {
///     let proxy = main_thread_proxy().expect("the app is running");
///     let sender = SignalSender::new(&proxy, progress)?;
///     std::thread::spawn(move || {
///         for percent in [25, 50, 100] {
///             sender.send(percent); // read on the main thread after its next drain
///         }
///     });
///     Ok(())
/// }
/// ```
pub struct SignalSender<T> {
    target: Arc<Target>,
    _value: PhantomData<fn(T)>,
}

impl<T> Clone for SignalSender<T> {
    fn clone(&self) -> Self {
        Self {
            target: Arc::clone(&self.target),
            _value: PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for SignalSender<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignalSender")
            .field("key", &self.target.key)
            .finish_non_exhaustive()
    }
}

impl<T: Send + std::fmt::Debug + 'static> SignalSender<T> {
    /// A sender for `signal` whose writes `proxy` carries to the main thread.
    ///
    /// Call it on the main (runtime) thread, where `signal` lives. On a thread
    /// with no spawner installed it returns
    /// [`PlatformError::RuntimeNotStarted`](crate::PlatformError::RuntimeNotStarted)
    /// (and writes a stderr line in debug builds): a sender built there could
    /// never reach its signal.
    pub fn new(proxy: &MainThreadProxy, signal: &Signal<T>) -> Result<Self, crate::PlatformError> {
        refuse_off_runtime_thread()?;
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        let weak: WeakSignal<T> = signal.downgrade();
        let writer: Writer = Rc::new(move |value: Value| match weak.upgrade() {
            Some(signal) => {
                if let Ok(value) = value.downcast::<T>() {
                    signal.set(*value);
                }
                true
            }
            None => false,
        });
        register_target(key, writer);
        Ok(Self {
            target: Arc::new(Target {
                key,
                home: std::thread::current().id(),
                proxy: proxy.clone(),
            }),
            _value: PhantomData,
        })
    }

    /// Write `value` into the signal on the main thread at its next drain.
    /// Callable from any thread. A no-op once the signal is dropped.
    pub fn send(&self, value: T) {
        let (key, home) = (self.target.key, self.target.home);
        let value: Value = Box::new(value);
        self.target
            .proxy
            .post(Box::new(move || deliver(key, home, value)));
    }
}
