//! SA72 E2E seam witness — a live OS accessibility change reaches
//! `AccessibilityPreferences::signal()` through the WHOLE
//! production chain, driven exclusively through public API:
//!
//! ```text
//!   WidgetApp::new(body)   (follows the OS by default)
//!       └─ SnapshotAccessibilityBackend  (seed + change-callback install)
//!            └─ openapp_platform::accessibility::install_change_observer
//!                 └─ NSUserDefaults AppleAccessibilityFontSizeScale KVO
//!   [this witness writes the real defaults key]
//!       └─ KVO fires (main thread → inline delivery)
//!            └─ Send+Sync trampoline → A11Y_CHANGE_FORWARD slot
//!                 └─ style sanitizing callback → Signal::set
//!   AccessibilityPreferences::signal().peek()  ⇒ fresh value
//! ```
//!
//! RED at pre-fix HEAD for two independent reasons: (a) the backend's
//! `install_change_callback` was a documented no-op (no observer, so a
//! defaults write never reached the signal), and (b) `read_current`'s
//! `text_scale` was the hardcoded `1.0` constant (even the seed could
//! not carry a non-default scale).
//!
//! # Why `harness = false`
//!
//! `main()` must run on the REAL process main thread: `Signal<T>` pins
//! to its first-touch thread, and the platform observer's inline
//! delivery arm requires the KVO write to happen on the main thread
//! (which is also production's delivery thread). libtest worker
//! threads satisfy neither.
//!
//! # Cross-binary serialization
//!
//! Mutates the same real defaults key as the openapp-platform a11y
//! witnesses; serializes on the shared
//! `$TMPDIR/openapp-a11y-defaults-test-cross-process.lock` fs2 lock.

fn main() {
    // nextest / libtest `--list` protocol (REQUIRED for `harness = false`;
    // the `macos_dialog_panel_config` precedent).
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            println!("a11y_live_prefs_end_to_end: test");
        }
        return;
    }

    #[cfg(target_os = "macos")]
    macos::run();
    #[cfg(not(target_os = "macos"))]
    eprintln!("seam_a11y_live_prefs_end_to_end: macOS-only witness; skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use fs2::FileExt;
    use objc2_foundation::{NSString, NSUserDefaults};

    use openapp_style::AccessibilityPreferences;
    use openapp_widget::WidgetApp;
    use openapp_widgets::container;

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

    pub(super) fn run() {
        let _lock = cross_process_defaults_lock();
        let _guard = DefaultsKeyGuard::new();

        // ── The production default, verbatim ──────────────────────
        // Seeds the backend with the current OS snapshot AND wires the
        // live platform observer through `install_change_callback`.
        let _app = WidgetApp::new(|| WidgetApp::root(container()));

        // First `signal()` read constructs + seeds the
        // process-global signal from the installed backend and installs
        // the backend's change callback (which installs the observer).
        let signal = AccessibilityPreferences::signal();
        let seeded = signal.peek();
        assert!(
            seeded.text_scale.is_finite() && seeded.text_scale > 0.0,
            "seed must be a sanitized live snapshot; got {seeded:?}"
        );

        // ── Live change #1: the OS text scale flips to 1.5 ─────────
        // KVO fires synchronously on this (main) thread → inline
        // delivery → trampoline → style callback → Signal::set. No
        // pumping, no flushing: the value is visible immediately.
        set_key(1.5);
        assert_eq!(
            signal.peek().text_scale,
            1.5,
            "a live AppleAccessibilityFontSizeScale change must reach \
             AccessibilityPreferences::signal() through the full \
             production chain (SA72 live-update contract)"
        );

        // ── Live change #2: proves it's a LIVE subscription, not a
        //    one-shot re-seed ──────────────────────────────────────
        set_key(2.0);
        assert_eq!(
            signal.peek().text_scale,
            2.0,
            "a SECOND live change must also arrive (the observer is a \
             standing subscription, not a one-shot)"
        );

        // ── Defensive boundary: a hostile external write is sanitized
        //    before it reaches the signal ───────────────────────────
        set_key(-4.0);
        assert_eq!(
            signal.peek().text_scale,
            1.0,
            "a hostile (negative) stored scale must be sanitized to the \
             OS default before entering the signal"
        );

        // Teardown: detach the observer so later main-thread tests in
        // other binaries can't be surprised by a zombie registration
        // (the guard also removes the key).
        openapp_platform::accessibility::uninstall_change_observers();

        eprintln!("seam_a11y_live_prefs_end_to_end: full-chain live update verified");
    }
}
