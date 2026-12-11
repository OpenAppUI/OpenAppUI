//! Registered xtask test functions.
//!
//! These are NOT `#[test]` tests — they're function pointers in a
//! registration table consumed by `xtask::main::run_test_real_winit`.
//! Path A from the card (Pitfall 9): the `tests/` Cargo-auto-discovery
//! directory is intentionally NOT used; this is a regular module so
//! `cargo test --workspace` does not pick up any `#[test]` items.

pub mod ime;
pub mod pumped_action_wake;
pub mod pumped_appearance;
pub mod pumped_ax_activation;
pub mod pumped_close;
pub mod pumped_close_veto;
pub mod pumped_common;
pub mod pumped_keyboard;
pub mod pumped_ledger1;
pub mod pumped_open_failure;
pub mod pumped_replacement;
pub mod pumped_startup_failure;
pub mod pumped_window_handle;
pub mod sanity;
