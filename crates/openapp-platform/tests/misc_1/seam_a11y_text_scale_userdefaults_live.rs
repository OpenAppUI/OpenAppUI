//! Seam witnesses — macOS `AppleAccessibilityFontSizeScale` text-scale
//! production read + live change observer (the SA72 deferral closure).
//!
//! # What these tests pin
//!
//! 1. [`read_current_reflects_userdefaults_text_scale`] — the
//!    `read_current_snapshot()` `text_scale`
//!    field is a REAL `NSUserDefaults` read of the macOS
//!    `AppleAccessibilityFontSizeScale` key, not the former hardcoded
//!    `1.0` constant (SA72). Set the key → the snapshot reflects it;
//!    remove the key → the snapshot reflects the live defaults state
//!    (the OS default `1.0` when no host-level scale is configured).
//! 2. [`hostile_userdefaults_text_scale_sanitized`] — a corrupt /
//!    hostile stored value (zero, negative, absurdly large) NEVER
//!    reaches consumers raw: non-positive collapses to the OS default
//!    `1.0`; a finite positive value is clamped into the documented
//!    defensive bounds. Accessibility is marketed as *working* —
//!    a corrupt plist must not render microscopic or gigascale text,
//!    and a legitimate large scale (e.g. `3.0`) must be honored, not
//!    quietly flattened back to `1.0`.
//!
//! The LIVE-OBSERVER half of the SA72 contract (KVO + workspace
//! notification + main-thread marshal + teardown) is witnessed by the
//! sibling `harness = false` binary
//! `tests/seam_a11y_change_observer_live.rs`, which runs on the real
//! process main thread.
//!
//! # Shared-global-state discipline
//!
//! These tests mutate the SAME real `NSUserDefaults` key in the test
//! process's app domain (which shadows the global domain in the search
//! list), so they serialize on one in-binary `Mutex` PLUS the
//! `$TMPDIR/openapp-a11y-defaults-test-cross-process.lock` fs2 advisory
//! file lock (nextest runs the sibling
//! `seam_a11y_change_observer_live` binary — which mutates the same
//! key — concurrently; the d10-L7 cross-process idiom serializes
//! them). Each test wraps the key in a remove-on-drop guard — the key
//! is pre-cleaned at guard construction (a previously crashed run must
//! not poison this one) and removed on drop even when an assertion
//! panics.
//!
//! # Thread model
//!
//! cargo-test dispatches each `#[test]` to a worker thread (NOT the
//! process main thread — the established empirical pin from
//! `macos/appearance.rs`). That is fine for THIS binary:
//! `NSUserDefaults` is documented thread-safe and the synchronous read
//! path has no thread affinity. The main-thread-anchored observer arms
//! live in the sibling `harness = false` binary instead.

use std::sync::Mutex;

use fs2::FileExt;
use objc2_foundation::{NSString, NSUserDefaults};

use openapp_platform::accessibility::read_current_snapshot;

/// The macOS 14+ NSUserDefaults key carrying the accessibility
/// content-size multiplier. Byte-for-byte the key the production read
/// uses — a drifted key name makes test 1 fail RED (the snapshot would
/// no longer see the value this test plants).
const KEY: &str = "AppleAccessibilityFontSizeScale";

/// Serializes every test in this binary: they all mutate the same real
/// defaults key. `unwrap_or_else(PoisonError::into_inner)` keeps a
/// panicked sibling from cascading spurious failures.
static DEFAULTS_LOCK: Mutex<()> = Mutex::new(());

/// Cross-BINARY serialization: the sibling
/// `seam_a11y_change_observer_live` binary mutates the same real
/// defaults key and runs concurrently under nextest. Same fs2 advisory
/// file-lock idiom as `seam_d10_l7_kvo_coherence_concurrency`.
fn cross_process_defaults_lock() -> std::fs::File {
    let path = std::env::temp_dir().join("openapp-a11y-defaults-test-cross-process.lock");
    let f =
        std::fs::File::create(&path).expect("create cross-process a11y defaults test lock file");
    FileExt::lock_exclusive(&f).expect("acquire cross-process a11y defaults test lock");
    f
}

fn set_key(v: f64) {
    // SAFETY: `standardUserDefaults` is Apple-documented to return a
    // valid shared instance; `setDouble:forKey:` is a documented
    // thread-safe write into the app domain.
    unsafe {
        NSUserDefaults::standardUserDefaults().setDouble_forKey(v, &NSString::from_str(KEY));
    }
}

fn remove_key() {
    // SAFETY: same receiver contract as `set_key`;
    // `removeObjectForKey:` is a documented thread-safe removal (a
    // no-op when the key is absent from the app domain).
    unsafe {
        NSUserDefaults::standardUserDefaults().removeObjectForKey(&NSString::from_str(KEY));
    }
}

/// Remove-on-drop guard for the shared defaults key: pre-cleans at
/// construction (a crashed prior run must not poison this one) and
/// removes on drop even when the test body panics.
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

/// SA72 closure witness (RED at pre-fix HEAD: `read_current` hardcoded
/// `text_scale: 1.0`, so the `1.5` assert failed).
///
/// The snapshot's `text_scale` must reflect a live
/// `AppleAccessibilityFontSizeScale` write — through BOTH the
/// macOS-local snapshot type and the cross-platform facade.
#[test]
fn read_current_reflects_userdefaults_text_scale() {
    let _lock = DEFAULTS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _xlock = cross_process_defaults_lock();
    let _guard = DefaultsKeyGuard::new();

    set_key(1.5);
    let s = read_current_snapshot();
    assert_eq!(
        s.text_scale, 1.5,
        "read_current().text_scale must reflect the live \
         AppleAccessibilityFontSizeScale NSUserDefaults value (SA72 \
         closure) — a 1.0 here means the read is still the hardcoded \
         v0.1 constant"
    );

    // The cross-platform facade must carry the same live value (the
    // field-for-field `From` bridge).
    let f = openapp_platform::accessibility::read_current_snapshot();
    assert_eq!(
        f.text_scale, 1.5,
        "read_current_snapshot() facade must carry the live text_scale"
    );

    // A legitimate LARGE scale is honored, not flattened (the
    // marketing-critical arm: accessibility must actually work for the
    // users who need it most — the big-text end of the range).
    set_key(3.0);
    assert_eq!(
        read_current_snapshot().text_scale,
        3.0,
        "a legitimate large scale (3.0) must be honored verbatim"
    );

    // Key absent → the OS default 1.0 (not a stale cached 1.5).
    remove_key();
    assert_eq!(
        read_current_snapshot().text_scale,
        1.0,
        "absent AppleAccessibilityFontSizeScale must read as the OS \
         default 1.0 (doubleForKey's 0.0-when-absent sentinel must be \
         sanitized to the default, never surfaced raw)"
    );
}

/// Defensive-boundary witness: hostile stored values never reach
/// consumers raw. The numeric bounds are pinned here byte-for-byte
/// against the production sanitizer's documented clamp range
/// (`TEXT_SCALE_MIN = 0.25`, `TEXT_SCALE_MAX = 8.0` in
/// `macos/accessibility.rs`) — drifting either constant fails this
/// test RED so the docs, sanitizer, and witness move in lockstep.
#[test]
fn hostile_userdefaults_text_scale_sanitized() {
    let _lock = DEFAULTS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _xlock = cross_process_defaults_lock();
    let _guard = DefaultsKeyGuard::new();

    // Zero (also doubleForKey's absent-key sentinel) → OS default.
    set_key(0.0);
    assert_eq!(
        read_current_snapshot().text_scale,
        1.0,
        "a stored 0.0 scale is nonsense — must collapse to the OS default 1.0"
    );

    // Negative → OS default (a negative font multiplier is meaningless).
    set_key(-3.0);
    assert_eq!(
        read_current_snapshot().text_scale,
        1.0,
        "a negative scale is nonsense — must collapse to the OS default 1.0"
    );

    // Absurdly large but finite-positive → clamped to the defensive MAX
    // (preserves the user's *direction* of intent — biggest supported
    // text — instead of silently reverting to 1.0).
    set_key(1.0e9);
    assert_eq!(
        read_current_snapshot().text_scale,
        8.0,
        "a finite-positive but absurd scale clamps to TEXT_SCALE_MAX \
         (8.0): bounded, but the big-text intent is preserved"
    );

    // Tiny-positive → clamped to the defensive MIN (bounded below so a
    // corrupt near-zero value cannot render microscopic text).
    set_key(1.0e-9);
    assert_eq!(
        read_current_snapshot().text_scale,
        0.25,
        "a tiny-positive scale clamps to TEXT_SCALE_MIN (0.25)"
    );
}
