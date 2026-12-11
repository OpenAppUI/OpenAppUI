//! The shared semantic clock.
//! These are the same items from the leaf crate, with no second selector.
pub use openapp_clock::{now, system_now, Instant, SystemTime};
#[cfg(any(test, feature = "__test-support"))]
pub use openapp_clock::{override_now, HARNESS_WALL_EPOCH_SECS};
