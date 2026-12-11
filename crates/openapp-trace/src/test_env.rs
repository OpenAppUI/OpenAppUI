//! Process-environment mutation for tests — [`set_test_env`] / [`remove_test_env`].
//!
//! Rust 2024 made [`std::env::set_var`] and [`std::env::remove_var`] `unsafe fn`:
//! the C runtime's environment is one process-global table with NO
//! synchronisation against concurrent readers (`getenv` from another thread —
//! std's own `env::var`, libc, Skia, AppKit, `notify`, …), so a concurrent
//! write is a data race on every platform. The workspace's tests mutate the
//! environment in ~50 files (partial-repaint opt-out flags, activation-policy
//! overrides, fixture roots); this module is their SINGLE sanctioned path, and
//! the place the soundness argument lives.
//!
//! # Safety contract (both functions)
//!
//! The caller guarantees that **no other thread reads or writes the process
//! environment while the call runs** — including threads the test itself
//! spawned (a runtime / worker that polls an env-driven flag): mutate BEFORE
//! spawning them, or AFTER joining them.
//!
//! In this workspace the contract holds under the ship gate because the gate
//! is `cargo nextest run`, which executes EVERY test in its own process: the
//! mutating test is the only test in that process, and nothing else is reading
//! the table. It does NOT hold under plain `cargo test`, which runs many tests
//! of one binary concurrently in one process — which is exactly why these are
//! `unsafe fn` and NOT safe wrappers. A safe wrapper would be unsound under
//! `cargo test` (and under any future harness that shares a process), so do not
//! add one; annotate each call site instead:
//!
//! ```ignore
//! // SAFETY: nextest process-per-test; no concurrent env readers
//! unsafe { openapp_trace::test_env::set_test_env("OPENAPP_SOME_FLAG", "1") };
//! ```
//!
//! # Why it lives in `openapp-trace`
//!
//! `openapp-trace` is the root of the workspace dependency graph — every crate
//! that mutates the environment in a test (including `openapp-paint`, which sits
//! BELOW `openapp-platform` and is `forbid(unsafe_code)` on non-Metal builds)
//! already depends on it, and it already owns the other process-global
//! __test-support seams (the [`freeze_for_test`](crate::__freeze_clock_for_test)
//! clock override, the subscriber slot). Gated `__test-support` like those.
//!
//! This is NOT stable public API (Q18 __test-support exemption): depend on it
//! from `[dev-dependencies]` only.

// The crate is `deny(unsafe_code)`; this module is the ONE place the crate
// re-exposes an `unsafe fn` on purpose — the contract above is the reason the
// functions are unsafe, and the lint is what forces every caller to write it.
#![allow(unsafe_code)]

use std::ffi::OsStr;

/// Set the process environment variable `key` to `value` for a test.
///
/// Thin `unsafe` re-export of [`std::env::set_var`]; see the
/// [module docs](self) for the safety contract and the call-site idiom.
///
/// # Safety
///
/// No other thread may read or write the process environment during the
/// call — see the [module docs](self). Under `cargo nextest run` (one process
/// per test) that holds as long as the test has not spawned a thread that
/// reads the environment concurrently.
///
/// # Panics
///
/// Panics for the same inputs [`std::env::set_var`] panics for: an empty
/// `key`, a `key` containing `=` or NUL, or a `value` containing NUL.
// TESTED-BY: openapp-trace::test_env::tests::set_then_remove_round_trips_through_the_process_environment
pub unsafe fn set_test_env<K: AsRef<OsStr>, V: AsRef<OsStr>>(key: K, value: V) {
    // TESTED-BY: openapp-trace::test_env::tests::set_then_remove_round_trips_through_the_process_environment
    // SAFETY: forwarded verbatim — the caller upholds the module contract
    // (no concurrent environment access; nextest process-per-test).
    unsafe { std::env::set_var(key, value) }
}

/// Remove the process environment variable `key` for a test.
///
/// Thin `unsafe` re-export of [`std::env::remove_var`]; see the
/// [module docs](self) for the safety contract and the call-site idiom.
///
/// # Safety
///
/// No other thread may read or write the process environment during the
/// call — see the [module docs](self). Under `cargo nextest run` (one process
/// per test) that holds as long as the test has not spawned a thread that
/// reads the environment concurrently.
///
/// # Panics
///
/// Panics for the same inputs [`std::env::remove_var`] panics for: an empty
/// `key`, or a `key` containing `=` or NUL.
// TESTED-BY: openapp-trace::test_env::tests::set_then_remove_round_trips_through_the_process_environment
pub unsafe fn remove_test_env<K: AsRef<OsStr>>(key: K) {
    // TESTED-BY: openapp-trace::test_env::tests::set_then_remove_round_trips_through_the_process_environment
    // SAFETY: forwarded verbatim — the caller upholds the module contract
    // (no concurrent environment access; nextest process-per-test).
    unsafe { std::env::remove_var(key) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pair round-trips a variable through the real process environment
    /// (set → read back → remove → gone), pinning that the helpers forward to
    /// std rather than to a private shadow table.
    #[test]
    fn set_then_remove_round_trips_through_the_process_environment() {
        const KEY: &str = "OPENAPP_TRACE_TEST_ENV_ROUND_TRIP";
        // TESTED-BY: openapp-trace::test_env::tests::set_then_remove_round_trips_through_the_process_environment
        // SAFETY: nextest process-per-test; no concurrent env readers (this
        // test spawns no thread, and the key is private to this test).
        unsafe { set_test_env(KEY, "on") };
        assert_eq!(std::env::var(KEY).as_deref(), Ok("on"));
        // TESTED-BY: openapp-trace::test_env::tests::set_then_remove_round_trips_through_the_process_environment
        // SAFETY: as above.
        unsafe { remove_test_env(KEY) };
        assert_eq!(std::env::var_os(KEY), None);
    }
}
