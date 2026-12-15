//! Public-API adversarial tests for Event<T>; production is deliberately unchanged.
#[path = "../event/common.rs"]
mod common;
mod lifecycle;
mod ordering;
mod panic_recovery;
mod payloads;
mod scheduling;
mod scope;

mod recovery_contract;

// Event::listen: the scope-owned one-call listener.
mod listen;
