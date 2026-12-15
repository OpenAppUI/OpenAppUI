//! Consolidated test target `event`: the `Event<T>` one-shot reactive event
//! primitive (audit 2026-09 CARD Z0 / OWNER RULING #1). Add new tests as new
//! modules here.
//! Run one file: `cargo nextest run -p openapp-signals -E "test(event_delivery::)"`.

mod common;

mod event_adversary_controls;
mod event_delivery;
mod event_identity;
mod event_isolation;
mod event_leak_soak;
mod event_lifetime;
mod event_order_churn;
mod event_panic;
mod event_reentrancy;

mod event_lifecycle_audit;
