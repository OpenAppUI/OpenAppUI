//! Typed event declarations share the platform harness defaults.
//! Assembly never dispatches, ticks or changes time; callers retain the protocol.
pub use openapp_platform::input_recipe::{
    KeyDown, KeyUp, MouseDown, MouseMove, MouseUp, TextInput,
};
