//! Seam witness — the live accessibility-preferences change observer
//! (SA72 live-update half), exercised end-to-end through the
//! cross-platform facade with NO test-only delivery escape hatch.
//!
//! # Why `harness = false`
//!
//! libtest dispatches `#[test]` fns to worker threads, but the
//! observer's delivery contract is main-thread-anchored: inline when
//! the trigger fires on the main thread, `performSelectorOnMainThread:`
//! re-post otherwise. A custom `main()` runs on the REAL process main
//! thread (the `macos_dialog_panel_config` precedent), so this witness
//! drives BOTH production arms:
//!
//! - **Arm A (inline):** a defaults write on the main thread fires KVO
//!   synchronously → the callback runs inline, on main.
//! - **Arm B (workspace notification):** a posted
//!   `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`
//!   delivers synchronously on the posting (main) thread.
//! - **Arm C (off-main marshal):** a defaults write from a spawned
//!   thread fires KVO on that thread → the observer re-posts itself to
//!   the main runloop; the witness then PUMPS the main runloop and
//!   asserts the delivery arrives — on the main thread, with the fresh
//!   value. This is the arm that guarantees an accessibility update is
//!   never silently dropped in production.
//! - **Arm D (teardown):** after `uninstall_change_observers()`,
//!   neither trigger delivers (no zombie observer).
//! - **Arm E (replace):** a re-install REPLACES the prior observer
//!   (last-write-wins) — a change reaches only the new callback,
//!   exactly once (no accumulate-and-double-fire).
//! - **Arm F (pending-marshal teardown):** a marshal QUEUED before
//!   uninstall must not deliver after it — the perform-queue retain
//!   outlives the guard, so the detach flag suppresses the zombie
//!   delivery.
//! - **Arm G (burst):** several changes in one runloop turn deliver
//!   one in-order callback each (no coalescing, no reordering).
//!
//! # Cross-binary serialization
//!
//! Mutates the same real `AppleAccessibilityFontSizeScale` defaults
//! key as `seam_a11y_text_scale_userdefaults_live.rs`; the two binaries
//! serialize on the `$TMPDIR/openapp-a11y-defaults-test-cross-process.lock`
//! fs2 advisory file lock (the d10-L7 cross-process idiom).

fn main() {
    // nextest / libtest `--list` protocol (REQUIRED for `harness = false`;
    // the `macos_dialog_panel_config` precedent): nextest enumerates a
    // binary's tests by invoking `<binary> --list [--format terse]
    // [--ignored]` and parsing `name: test` lines. Expose the whole
    // observer band as ONE logical test so nextest lists it, runs this
    // `main` on the real process main thread, and attributes pass/fail
    // by exit code.
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--list") {
        // `--ignored` requests ONLY ignored tests; this binary has none.
        if !args.iter().any(|a| a == "--ignored") {
            println!("a11y_change_observer_band: test");
        }
        return;
    }

    #[cfg(target_os = "macos")]
    macos::run();
    #[cfg(not(target_os = "macos"))]
    eprintln!("seam_a11y_change_observer_live: macOS-only witness; skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use fs2::FileExt;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    use objc2_foundation::{
        NSDate, NSDefaultRunLoopMode, NSRunLoop, NSString, NSThread, NSUserDefaults,
    };

    use openapp_platform::accessibility::{
        install_change_observer, read_current_snapshot, uninstall_change_observers,
    };

    const KEY: &str = "AppleAccessibilityFontSizeScale";

    fn cross_process_defaults_lock() -> std::fs::File {
        let path = std::env::temp_dir().join("openapp-a11y-defaults-test-cross-process.lock");
        let f = std::fs::File::create(&path)
            .expect("create cross-process a11y defaults test lock file");
        FileExt::lock_exclusive(&f).expect("acquire cross-process a11y defaults test lock");
        f
    }

    fn set_key(v: f64) {
        // SAFETY: documented thread-safe write on the shared defaults.
        unsafe {
            NSUserDefaults::standardUserDefaults().setDouble_forKey(v, &NSString::from_str(KEY));
        }
    }

    fn remove_key() {
        // SAFETY: documented thread-safe removal on the shared defaults.
        unsafe {
            NSUserDefaults::standardUserDefaults().removeObjectForKey(&NSString::from_str(KEY));
        }
    }

    /// Remove-on-drop guard: pre-cleans at construction, removes on
    /// drop even when an assertion panics mid-run.
    struct DefaultsKeyGuard;
    impl DefaultsKeyGuard {
        fn new() -> Self {
            remove_key();
            DefaultsKeyGuard
        }
    }
    impl Drop for DefaultsKeyGuard {
        fn drop(&mut self) {
            remove_key();
        }
    }

    /// One captured delivery: the snapshot's text_scale + whether the
    /// callback ran on the main thread (the delivery-thread contract).
    type Captures = Arc<Mutex<Vec<(f32, bool)>>>;

    fn capture_count(captures: &Captures) -> usize {
        captures.lock().unwrap().len()
    }

    /// Pump the main runloop in short slices until `captures` reaches
    /// `want` entries or `timeout` elapses. Returns the final count.
    fn pump_main_runloop_until(captures: &Captures, want: usize, timeout: Duration) -> usize {
        assert!(
            NSThread::isMainThread_class(),
            "runloop pump must run on the main thread"
        );
        let deadline = Instant::now() + timeout;
        while capture_count(captures) < want && Instant::now() < deadline {
            // SAFETY: `mainRunLoop` always returns the main runloop;
            // `runMode:beforeDate:` with the default mode + a short
            // deadline services queued main-thread perform sources
            // (the `performSelectorOnMainThread:` marshal target) —
            // the documented pumping idiom. `NSDefaultRunLoopMode` is
            // an Apple-exported extern static.
            unsafe {
                let until = NSDate::dateWithTimeIntervalSinceNow(0.05);
                NSRunLoop::mainRunLoop().runMode_beforeDate(NSDefaultRunLoopMode, &until);
            }
        }
        capture_count(captures)
    }

    pub(super) fn run() {
        assert!(
            NSThread::isMainThread_class(),
            "harness=false main() must run on the process main thread \
             (the whole point of this witness binary)"
        );

        let _lock = cross_process_defaults_lock();
        let _guard = DefaultsKeyGuard::new();

        let captures: Captures = Arc::new(Mutex::new(Vec::new()));
        let captures_for_cb = Arc::clone(&captures);
        install_change_observer(Box::new(move |snapshot| {
            captures_for_cb
                .lock()
                .unwrap()
                .push((snapshot.text_scale, NSThread::isMainThread_class()));
        }));

        // ── Arm A — inline main-thread KVO delivery ────────────────
        set_key(1.75);
        {
            let caps = captures.lock().unwrap();
            assert_eq!(
                caps.len(),
                1,
                "a main-thread defaults write must deliver exactly one \
                 change synchronously (KVO inline arm); got {caps:?}"
            );
            assert_eq!(
                caps[0],
                (1.75, true),
                "inline delivery must carry the FRESH re-read text_scale \
                 and run on the main thread; got {caps:?}"
            );
        }

        // ── Arm B — workspace display-options notification ─────────
        // SAFETY: `sharedWorkspace` never returns null; its
        // `notificationCenter` is the center the observer registered
        // on; posting the Apple-exported notification name (reading
        // the extern static is the unsafe op) with a nil object
        // matches the observer's (name, nil-object) registration and
        // delivers synchronously on this (main) thread.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .postNotificationName_object(
                    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                    None,
                );
        }
        {
            let caps = captures.lock().unwrap();
            assert_eq!(
                caps.len(),
                2,
                "the workspace display-options notification must deliver \
                 exactly one change; got {caps:?}"
            );
            assert_eq!(
                caps[1],
                (1.75, true),
                "notification delivery must re-read the full current \
                 snapshot (text_scale still 1.75) on the main thread; \
                 got {caps:?}"
            );
        }

        // ── Arm C — off-main trigger marshals to the main runloop ──
        std::thread::spawn(|| set_key(2.5))
            .join()
            .expect("off-main defaults-write thread must not panic");
        assert_eq!(
            capture_count(&captures),
            2,
            "an off-main KVO trigger must NOT deliver on the firing \
             thread (that would hand the !Send signal path a foreign \
             thread) — it re-posts to the main runloop"
        );
        let n = pump_main_runloop_until(&captures, 3, Duration::from_secs(5));
        {
            let caps = captures.lock().unwrap();
            assert_eq!(
                n, 3,
                "the marshaled delivery must arrive once the main \
                 runloop pumps (an accessibility update is NEVER \
                 dropped); got {caps:?}"
            );
            assert_eq!(
                caps[2],
                (2.5, true),
                "marshaled delivery must carry the fresh off-main-written \
                 value and run ON THE MAIN THREAD; got {caps:?}"
            );
        }

        // Sanity: the synchronous read facade agrees with the last
        // delivered value (one source of truth).
        assert_eq!(read_current_snapshot().text_scale, 2.5);

        // ── Arm D — uninstall genuinely detaches ───────────────────
        uninstall_change_observers();
        set_key(3.0);
        // SAFETY: identical to the Arm B post above.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .postNotificationName_object(
                    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                    None,
                );
        }
        // Brief pump so a zombie marshal (the failure mode) would land.
        let final_count = pump_main_runloop_until(&captures, 4, Duration::from_millis(300));
        assert_eq!(
            final_count, 3,
            "after uninstall_change_observers() neither trigger may \
             deliver (no zombie observer)"
        );

        // ── Arm E — re-install REPLACES (last-write-wins, no
        //    double-fire) ─────────────────────────────────────────────
        // The style install path re-invokes install_change_callback on
        // every backend (re)install; if the platform accumulated
        // observers instead of replacing, one OS toggle would fan out
        // N duplicate signal writes. Install cb1 then cb2; a change
        // must reach ONLY cb2, exactly once.
        let stale: Captures = Arc::new(Mutex::new(Vec::new()));
        let stale_for_cb = Arc::clone(&stale);
        install_change_observer(Box::new(move |snapshot| {
            stale_for_cb
                .lock()
                .unwrap()
                .push((snapshot.text_scale, NSThread::isMainThread_class()));
        }));
        let live: Captures = Arc::new(Mutex::new(Vec::new()));
        let live_for_cb = Arc::clone(&live);
        install_change_observer(Box::new(move |snapshot| {
            live_for_cb
                .lock()
                .unwrap()
                .push((snapshot.text_scale, NSThread::isMainThread_class()));
        }));
        set_key(1.25);
        assert_eq!(
            capture_count(&stale),
            0,
            "REPLACE SEMANTICS: the superseded observer must be \
             deregistered by the re-install — a change reaching it \
             means installs ACCUMULATE and every toggle double-fires"
        );
        {
            let caps = live.lock().unwrap();
            assert_eq!(
                caps.as_slice(),
                &[(1.25, true)],
                "the replacing observer must receive the change exactly \
                 once; got {caps:?}"
            );
        }

        // ── Arm G — a burst of changes delivers each, in order ───────
        // KVO fires synchronously per set on the setting (main) thread,
        // so a rapid System-Settings-style slider drag (several writes
        // in one runloop turn) must surface every intermediate value in
        // write order — no coalescing that could strand the LAST value,
        // no reordering.
        set_key(1.5);
        set_key(1.75);
        set_key(2.0);
        {
            let caps = live.lock().unwrap();
            assert_eq!(
                caps.as_slice(),
                &[(1.25, true), (1.5, true), (1.75, true), (2.0, true)],
                "a burst of main-thread changes must deliver one \
                 in-order callback per change; got {caps:?}"
            );
        }

        // ── Arm F — a QUEUED off-main marshal must NOT deliver after
        //    uninstall (the pending-marshal teardown window) ──────────
        // An off-main trigger re-posts the observer to the main runloop
        // (Arm C). If uninstall_change_observers() runs while that
        // perform is still queued, the perform queue's own retain keeps
        // the observer alive — the delivery MUST be suppressed by the
        // guard's detach flag, or teardown would fire the callback into
        // a world that already tore it down (post-shutdown Signal
        // writes).
        std::thread::spawn(|| set_key(5.0))
            .join()
            .expect("off-main defaults-write thread must not panic");
        assert_eq!(
            capture_count(&live),
            4,
            "the off-main trigger must still be queued (not delivered) \
             at this point"
        );
        uninstall_change_observers();
        let after_teardown = pump_main_runloop_until(&live, 5, Duration::from_millis(300));
        assert_eq!(
            after_teardown, 4,
            "PENDING-MARSHAL TEARDOWN PIN: a marshal queued BEFORE \
             uninstall_change_observers() must NOT deliver after it — \
             the perform-queue retain outlives the guard, so the \
             detach flag is the load-bearing suppression"
        );

        eprintln!("seam_a11y_change_observer_live: all 7 arms passed");
    }
}
