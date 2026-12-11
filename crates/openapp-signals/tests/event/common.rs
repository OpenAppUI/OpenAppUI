//! Shared harness for the `event` family.
//!
//! Every body routes through a singleton worker thread: the signals runtime is
//! main-thread-pinned (a per-process `OnceLock<ThreadId>`), and `cargo test`
//! spawns a fresh OS thread per `#[test]`, so all bodies must run on ONE
//! thread. This is the canonical `on_main` pattern reproduced across the crate
//! (`misc/auto_scope.rs`, the `spec_*` panic witnesses).

/// Run `f` on the family's singleton worker thread, re-propagating a panic to
/// the caller (so `#[should_panic]` and `catch_unwind`-based witnesses behave).
pub use openapp_test_worker::on_main;

/// The workspace soak divisor (`OPENAPP_STRESS_DIVISOR`, default 10; `--full`
/// sets 1). Counts in a soak are divided by this (floor 1).
pub fn stress_divisor() -> usize {
    std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|d| *d > 0)
        .unwrap_or(10)
}

/// Scale a soak iteration count by the stress divisor (floor 1).
pub fn scaled(base: usize) -> usize {
    (base / stress_divisor()).max(1)
}
