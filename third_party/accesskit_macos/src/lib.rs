// Copyright 2022 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

#![deny(unsafe_op_in_unsafe_fn)]
// OpenApp: a macOS adapter; empty on every other host (see Cargo.toml).
#![cfg(target_os = "macos")]

mod context;
mod filters;
mod node;
mod field_description;
mod util;

mod adapter;
pub use adapter::{ActivationState, Adapter};

mod event;
pub use event::QueuedEvents;

mod patch;
pub use patch::add_focus_forwarder_to_window_class;

mod subclass;
pub use subclass::SubclassingAdapter;

pub use objc2_foundation::{NSArray, NSObject, NSPoint};
