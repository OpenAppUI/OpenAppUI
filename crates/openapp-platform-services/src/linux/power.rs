//! logind sleep/wake notifications.

use crate::{PowerService, PowerState};
use openapp_platform::linux::bus::{self, SignalSubscription};
use openapp_signals::Signal;

/// Linux power source. Absent when logind or the system bus is unavailable.
pub struct LinuxPowerService {
    state: Signal<PowerState>,
    _subscription: SignalSubscription,
}

/// Decode logind's PrepareForSleep boolean.
pub fn state_from_prepare_for_sleep(sleeping: bool) -> PowerState {
    if sleeping {
        PowerState::WillSleep
    } else {
        PowerState::DidWake
    }
}

impl LinuxPowerService {
    /// Subscribe to logind on the bounded shared system connection.
    pub fn new() -> Option<Self> {
        let connection = bus::system()?;
        let owner: bool = connection
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &("org.freedesktop.login1",),
            )
            .ok()?
            .body()
            .deserialize()
            .ok()?;
        if !owner {
            return None;
        }
        let state = Signal::new(PowerState::Active);
        let sink = state.clone();
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.login1")
            .ok()?
            .path("/org/freedesktop/login1")
            .ok()?
            .interface("org.freedesktop.login1.Manager")
            .ok()?
            .member("PrepareForSleep")
            .ok()?
            .build();
        let subscription = bus::subscribe_signal(
            &connection,
            rule.into(),
            |message| {
                message
                    .body()
                    .deserialize::<bool>()
                    .ok()
                    .map(state_from_prepare_for_sleep)
            },
            move |value| sink.set(value),
        )
        .ok()?;
        Some(Self {
            state,
            _subscription: subscription,
        })
    }
}

impl crate::service_sealed::Sealed for LinuxPowerService {}
impl PowerService for LinuxPowerService {
    fn state_signal(&self) -> openapp_signals::ReadSignal<PowerState> {
        self.state.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::LinuxPower
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_wake_polarity() {
        assert_eq!(state_from_prepare_for_sleep(true), PowerState::WillSleep);
        assert_eq!(state_from_prepare_for_sleep(false), PowerState::DidWake);
    }
}
