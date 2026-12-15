//! Shared single-worker test harness for `openapp-widgets` unit tests.
//!
//! The signal runtime is single-thread-affine: the first
//! thread to touch it wins; subsequent access from a different thread
//! panics. Cargo's default multi-thread test runner spawns each
//! `#[test]` body on its own thread, so every signal-touching test
//! body MUST be routed through a single shared worker thread.
//!
//! `text_field::tests::_on_main` and `text_area::tests::on_main` share
//! this one worker: with a worker each, when both groups run in the same
//! `cargo test` invocation, whichever first touched the signal runtime
//! would win the thread and the other would fail.

/// Run `f` on the singleton openapp-widgets test worker thread and
/// return its result. Panics from `f` propagate back to the calling
/// thread.
pub(crate) use openapp_widgets_testkit::on_main;
