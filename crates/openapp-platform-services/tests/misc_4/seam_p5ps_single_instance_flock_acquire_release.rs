//! Band-aid-immune GREEN acceptance witness — Phase 5.0-platform-services
//! card **p5ps-17** (SingleInstance service), the std-flock acquire/release seam.
//!
//! ## is_red classification: `is_red = false` — band-aid-immune GREEN seam.
//!
//! This witness is **GREEN today and stays GREEN**. It was committed during
//! planning as a `std::fs`-level de-risk probe (proving the kernel advisory-lock
//! contract `InstanceLock` would wrap); card p5ps-17 has now **ADAPTED it to
//! drive the PRODUCTION `SingleInstanceService::try_acquire` / `InstanceLock`
//! Drop wiring** — keeping the SAME band-aid-immune second-handle observable but
//! routing the acquire/release through the trait so it pins the production path,
//! not just the OS contract. It mirrors the sibling probe
//! `tests/seam_p5ps_fs_watch_notify_roundtrip.rs` in shape and intent.
//!
//! ## What it asserts (band-aid-immune AP#15 observable).
//!
//! The REAL OS lock state on the production lockfile, observed through a SECOND,
//! INDEPENDENTLY-opened `std::fs::File` handle to the SAME path — NOT a
//! return-value mock. The test:
//!
//!   1. Constructs a `MockSingleInstanceService` and calls
//!      `try_acquire(app_id)`, asserting it returns `Some(InstanceLock)` (the
//!      first-launch contract — the production `try_acquire` opened the lockfile
//!      and took a REAL `std::fs` advisory lock).
//!   2. Opens a SECOND, INDEPENDENT `std::fs::File` handle `B` to the SAME
//!      production lockfile path and asserts `B.try_lock()` returns
//!      `Err(TryLockError::WouldBlock)` — the lock is GENUINELY HELD by the
//!      `InstanceLock`'s advisory lock at the kernel level (the "second launch →
//!      `try_acquire` returns `None`" contract, CRATES.md #6).
//!   3. Independently confirms a SECOND `try_acquire(app_id)` returns `None`
//!      while the first `InstanceLock` is held (the production-path mirror of
//!      step 2 — a second instance is refused).
//!   4. Drops the first `InstanceLock` (RAII unlock — the
//!      `impl Drop for InstanceLock` contract).
//!   5. Asserts `B.try_lock() == Ok(())` now SUCCEEDS — the lock was released by
//!      the `InstanceLock`'s drop and `B` can take it (primary exited → a new
//!      instance becomes primary).
//!
//! The load-bearing observable is `B`'s kernel-level `try_lock()` RESULT —
//! WouldBlock while the `InstanceLock` holds, Ok after it drops. `B` is a
//! separate `File` handle to the same inode; nothing in the test forges its
//! result. This is the genuine downstream effect the production `InstanceLock`
//! produces.
//!
//! ## The mutation that flips it RED (greenability / falsifiability).
//!
//! This probe pins the production wiring's failure modes directly:
//!
//! - **AP#18 (the headline) — revert the `impl Drop for InstanceLock`'s
//!   `unlock()`** (or `mem::forget` the file): the `InstanceLock` then NEVER
//!   releases on drop → handle `B` never re-acquires → the final
//!   `B.try_lock() == Ok(())` assertion FAILS. This is the exact AP#18
//!   revert-replay for this card.
//! - **Never take the lock in `try_acquire`** (return a canned `Some` without
//!   `File::try_lock`): then `B.try_lock()` SUCCEEDS at step 2 → the WouldBlock
//!   assertion FAILS, AND the second `try_acquire` would also wrongly return
//!   `Some` at step 3. A stub that returns a canned `Some`/`None` WITHOUT taking
//!   a real OS lock CANNOT make `B` observe WouldBlock — band-aid-immunity.
//! - **Use a per-call (non-shared) lock path**: `B` would not observe the
//!   `InstanceLock`'s lock → WouldBlock assertion FAILS.
//!
//! ## Why this is the genuine downstream observable, not a proxy.
//!
//! `B` is a real, second `std::fs::File` opened independently to the SAME path
//! the production `try_acquire` locked. Its `try_lock()` consults the KERNEL's
//! advisory-lock table for that inode — the only thing connecting the
//! `InstanceLock`'s lock to `B`'s WouldBlock is the real OS lock state. A
//! band-aid that hard-coded a canned return value cannot make a genuinely-
//! separate handle observe WouldBlock-then-succeed across the `InstanceLock`'s
//! drop. There is no return-value / `NextWake` / trace shortcut.
//!
//! ## DO NOT delete. DO NOT weaken/invert the assertions.
//!
//! This is a committed band-aid-immune GREEN acceptance witness on `main` for
//! Phase 5.0-platform-services card p5ps-17. If it ever goes RED, either the
//! production `try_acquire` / `InstanceLock` Drop wiring regressed, or the
//! `std::fs` advisory-lock path it wraps has (toolchain drift dropping
//! `try_lock`/`unlock`, a `TryLockError` API change, an OS/filesystem that does
//! not support advisory locks) — investigate the regression; do NOT "fix" it by
//! editing the assertion. Registry pointer:
//! `docs/build/phase5.0-platform-services/INDEX.md`.

#![forbid(unsafe_code)]

use std::fs::{File, TryLockError};

use openapp_platform_services::{MockSingleInstanceService, SingleInstanceService};
use openapp_signals::SignalScope;

/// The full PRODUCTION acquire → second-handle-WouldBlock → second-`try_acquire`-
/// `None` → release → second-handle-Ok round trip for the `std::fs` advisory lock
/// the single-instance service's `InstanceLock` wraps.
///
/// Band-aid-immune: the asserted observable is a SECOND, independently-opened
/// `std::fs::File` handle's `try_lock()` result, which reflects the real kernel
/// advisory-lock state for the shared inode the production `try_acquire` locked —
/// WouldBlock while the `InstanceLock` holds, Ok after it drops.
#[test]
fn second_handle_observes_production_instance_lock_held_then_released() {
    // `MockSingleInstanceService::new()` constructs an inner `Signal` under the
    // active `SignalScope`, so run inside a scope (the signals runtime is
    // main-thread-pinned; the bare test thread is the default-scope thread).
    let scope = SignalScope::new();
    scope.run(|| {
        // A unique-per-run app_id so concurrent test binaries / reruns do not
        // collide on the shared temp lockfile the mock's `try_acquire` derives
        // from app_id. The mock writes the lockfile under
        // `std::env::temp_dir()/openapp.mock-singleinstance.<app_id>.lock`.
        let app_id = format!(
            "p5ps17.flock.witness.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        // The exact lockfile path the production `MockSingleInstanceService::
        // try_acquire` opens + locks (kept in lockstep with the mock impl).
        let lock_path = std::env::temp_dir().join(format!(
            "openapp.mock-singleinstance.{app_id}.lock"
        ));

        let service = MockSingleInstanceService::new();

        // ── First launch: the PRODUCTION `try_acquire` opens the lockfile and
        //    takes a real `std::fs` advisory lock, returning `Some(InstanceLock)`.
        let lock = service.try_acquire(&app_id).expect(
            "first try_acquire must return Some(InstanceLock) — the first-launch \
             contract (CRATES.md #6). If this is None, the production try_acquire \
             failed to take the std::fs advisory lock; investigate the wiring (do \
             NOT edit this assertion).",
        );

        // ── Handle B: an INDEPENDENT, second open of the SAME production
        //    lockfile path. Its try_lock must observe the InstanceLock's lock at
        //    the KERNEL level and refuse with WouldBlock — the genuine downstream
        //    observable, not a forged return value.
        let b = File::create(&lock_path).expect("open lockfile handle B (second launch)");
        match b.try_lock() {
            Err(TryLockError::WouldBlock) => { /* expected: the InstanceLock genuinely holds the lock */ }
            Ok(()) => panic!(
                "handle B acquired the lock while the production InstanceLock still \
                 holds it — the advisory lock is NOT genuinely held. Band-aid-immune \
                 core: a try_acquire that returns a canned Some WITHOUT taking a real \
                 OS lock CANNOT make B observe WouldBlock. The single-instance \
                 try_acquire MUST take a real std::fs lock so a second launch is \
                 refused (CRATES.md #6)."
            ),
            Err(TryLockError::Error(e)) => panic!(
                "handle B.try_lock() returned an unexpected I/O error rather than \
                 WouldBlock: {e:?}. The advisory-lock path the InstanceLock wraps is \
                 behaving abnormally on this platform/toolchain — investigate; do NOT \
                 edit this assertion."
            ),
        }

        // ── Production-path mirror of B: a SECOND `try_acquire` for the same
        //    app_id while the first InstanceLock is held must return `None` (a
        //    second instance is refused). This pins the trait surface directly,
        //    not just the raw std::fs handle.
        assert!(
            service.try_acquire(&app_id).is_none(),
            "a second try_acquire while the first InstanceLock is held must return \
             None (CRATES.md #6: try_acquire -> None when held). A non-None here \
             means try_acquire did not consult the real held lock."
        );

        // ── Release: drop the production InstanceLock. This is the RAII unlock
        //    the `impl Drop for InstanceLock` performs (AP#18 revert-replay
        //    anchor: removing the Drop unlock means B below never re-acquires).
        drop(lock);

        // ── Handle B can now take the lock — the primary exited, so a new
        //    instance becomes primary. This is the "lock released on primary
        //    exit" half of the contract; the assertion the AP#18 mutation (no
        //    Drop unlock) flips RED.
        b.try_lock().expect(
            "handle B must re-acquire the advisory lock after the production \
             InstanceLock is dropped (RAII unlock). If this fails, the lock was NOT \
             released on the InstanceLock's drop — exactly the failure the \
             `impl Drop for InstanceLock` must avoid (AP#18 revert-replay: revert \
             the Drop unlock -> this assertion goes RED).",
        );

        // Keep B's lock alive until the assertion completes; B drops here,
        // releasing the lock (the same RAII contract InstanceLock owns).
        drop(b);

        // Best-effort cleanup of the temp lockfile (the mock does not auto-remove
        // it; a stale empty lockfile is harmless but we tidy up).
        let _ = std::fs::remove_file(&lock_path);
    });
}
