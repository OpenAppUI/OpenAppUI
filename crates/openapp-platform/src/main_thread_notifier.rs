//! The settle latch a headless fixture waits on for a worker's completion.
//!
//! Every `main_thread_post` (a worker's continuation, or a
//! reference spawner's drive tick; both ride the one main-thread proxy choke
//! point) sets a process-global "work arrived" latch and notifies it. A
//! fixture that offloaded real IO waits ONCE on that latch instead of polling
//! frames, then drains the main thread and settles. The framework `App`
//! supplies the latch through [`App::main_thread_notifier`](crate::App::main_thread_notifier);
//! a custom `App` with no async workers has none (`None`).
//!
//! The newtype owns the representation and offers the one operation a
//! fixture needs.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// A handle on the main-thread settle latch (see the module docs).
///
/// Clone-cheap: every clone is the same process-global latch. Obtained from
/// `App::main_thread_notifier`; never
/// built by an app.
#[derive(Clone)]
pub struct MainThreadNotifier {
    latch: Arc<(Mutex<bool>, Condvar)>,
}

impl MainThreadNotifier {
    /// Wrap the process-global latch (the `__private` door the framework `App`
    /// uses; the latch itself lives in `openapp-async`, which this crate never
    /// depends on).
    pub(crate) fn from_latch(latch: Arc<(Mutex<bool>, Condvar)>) -> Self {
        Self { latch }
    }

    /// Block the calling thread until a main-thread post arrives, or `timeout`
    /// elapses. Consumes the latch (a later wait needs a later post), so one
    /// completion wakes one wait. Returns `true` when a post arrived in time.
    ///
    /// A poisoned latch (a parker panicked mid-wait) is recovered, never
    /// propagated: the wait is a liveness aid, and its timeout still fires.
    pub fn wait_for_post(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.latch;
        let arrived = lock.lock().unwrap_or_else(|e| e.into_inner());
        // The timeout result is implied by the latch: `posted` is false exactly when
        // the wait timed out without a post.
        let (mut arrived, _) = cvar
            .wait_timeout_while(arrived, timeout, |arrived| !*arrived)
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *arrived)
    }

    /// Whether a main-thread post arrived since the last wait, without
    /// blocking. Consumes the latch like [`Self::wait_for_post`].
    pub fn take_posted(&self) -> bool {
        let (lock, _) = &*self.latch;
        let mut arrived = lock.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *arrived)
    }
}

impl std::fmt::Debug for MainThreadNotifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MainThreadNotifier").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latch() -> (Arc<(Mutex<bool>, Condvar)>, MainThreadNotifier) {
        let latch = Arc::new((Mutex::new(false), Condvar::new()));
        (latch.clone(), MainThreadNotifier::from_latch(latch))
    }

    #[test]
    fn a_post_before_the_wait_is_seen_and_consumed() {
        let (latch, notifier) = latch();
        *latch.0.lock().unwrap() = true;
        assert!(notifier.wait_for_post(Duration::from_millis(1)));
        assert!(
            !notifier.wait_for_post(Duration::from_millis(1)),
            "consumed by the first wait"
        );
    }

    #[test]
    fn a_post_during_the_wait_wakes_it() {
        let (latch, notifier) = latch();
        let poster = std::thread::spawn({
            let latch = latch.clone();
            move || {
                std::thread::sleep(Duration::from_millis(20));
                *latch.0.lock().unwrap() = true;
                latch.1.notify_all();
            }
        });
        assert!(notifier.wait_for_post(Duration::from_secs(5)));
        poster.join().unwrap();
    }

    #[test]
    fn no_post_times_out_false_and_take_posted_sees_only_a_post() {
        let (latch, notifier) = latch();
        assert!(!notifier.wait_for_post(Duration::from_millis(1)));
        assert!(!notifier.take_posted());
        *latch.0.lock().unwrap() = true;
        assert!(notifier.take_posted());
        assert!(!notifier.take_posted());
    }
}
