//! Windows [`crate::PowerService`]: the message
//! window's `power` signal (`WM_POWERBROADCAST`) mirrored into a
//! `Signal<PowerState>` — one effect, no observers of our own.

use openapp_platform::windows::message_window::power_signal;
use openapp_platform::windows::msg_decode::PowerPhase;
use openapp_signals::{guarded_root_effect, EffectHandle, Signal};

use crate::power::{PowerService, PowerState};

/// The Windows power backend. Its channel exists before run_app installs the
/// message window, so a pre-window service bundle retains live sleep/wake state.
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct WindowsPowerService {
    state: Signal<PowerState>,
    _mirror: EffectHandle,
}

impl WindowsPowerService {
    /// Construct over the thread's persistent power channel.
    pub fn new() -> Option<Self> {
        let phase = power_signal();
        let state = Signal::new(PowerState::Active);
        let sink = state.clone();
        // This provider may outlive its construction scope; its retained handle owns cleanup.
        let mirror = guarded_root_effect(move || {
            let mapped = match phase.get() {
                PowerPhase::WillSleep => PowerState::WillSleep,
                PowerPhase::DidWake => PowerState::DidWake,
                _ => PowerState::Active,
            };
            sink.set(mapped);
        });
        Some(Self {
            state,
            _mirror: mirror,
        })
    }
}

impl crate::service_sealed::Sealed for WindowsPowerService {}
impl PowerService for WindowsPowerService {
    fn state_signal(&self) -> openapp_signals::ReadSignal<PowerState> {
        self.state.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::WindowsPower
    }
}
