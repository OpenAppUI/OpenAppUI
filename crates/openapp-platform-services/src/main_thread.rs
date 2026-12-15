//! Host-neutral proof that the caller is on the process main thread.
//!
//! The macOS services (`Macos*Service::new`, which derive the token themselves) install AppKit observers that must be created on
//! the main thread. [`MainThread`] is the same
//! token on every host: `Some` only on the main thread, `!Send` so it cannot
//! be carried elsewhere, and the macOS marker is re-derived crate-privately
//! from it where AppKit wants one.

use std::marker::PhantomData;

/// Proof that the current thread is the process main thread.
///
/// Obtain one with [`MainThread::current`]. The token is `Copy` but `!Send`
/// / `!Sync`, so holding one is holding the proof: every API that takes a
/// `MainThread` is main-thread-only by construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainThread {
    _not_send: PhantomData<*const ()>,
}

impl MainThread {
    /// `Some` when called on the process main thread, `None` elsewhere.
    ///
    /// On macOS this is AppKit's main-thread test
    /// (`objc2_foundation::MainThreadMarker::new()`); on every other host it
    /// is the thread the runtime started on, which Rust names `"main"`.
    #[must_use]
    pub fn current() -> Option<Self> {
        if is_main_thread() {
            Some(Self {
                _not_send: PhantomData,
            })
        } else {
            None
        }
    }

    /// The AppKit marker this token proves. Crate-private: the services'
    /// constructors re-derive it here instead of taking it from callers.
    /// `new()` cannot fail — the token is `!Send`, so it is still on the
    /// thread that minted it.
    #[cfg(target_os = "macos")]
    pub(crate) fn marker(self) -> objc2_foundation::MainThreadMarker {
        objc2_foundation::MainThreadMarker::new()
            .expect("MainThread token is !Send: it is still on the main thread")
    }
}

#[cfg(target_os = "macos")]
fn is_main_thread() -> bool {
    objc2_foundation::MainThreadMarker::new().is_some()
}

#[cfg(not(target_os = "macos"))]
fn is_main_thread() -> bool {
    std::thread::current().name() == Some("main")
}

#[cfg(test)]
mod tests {
    use super::MainThread;

    #[test]
    fn the_token_is_minted_only_on_the_main_thread() {
        // Under the test harness this body runs on a worker thread.
        let off_main = std::thread::spawn(|| MainThread::current().is_some())
            .join()
            .unwrap();
        assert!(!off_main, "a spawned thread must not obtain the token");
        fn assert_not_send<T: Send>() {}
        // Compile-time contract: `MainThread` is `!Send`. (If this ever
        // compiles, the proof can be carried off-thread.)
        // assert_not_send::<MainThread>();
        let _ = assert_not_send::<()>;
    }
}
