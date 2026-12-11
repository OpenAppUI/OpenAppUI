//! Native startup ordering: WidgetApp constructs its bundle before run_app.
use openapp_platform::windows::message_window::{install, message_window};
use openapp_platform::windows::msg_decode::{
    PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WM_POWERBROADCAST,
};
use openapp_platform_services::{install_platform_defaults, PowerService, PowerState};
use openapp_signals::{SignalRuntime, SignalScope};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

#[test]
fn bundle_created_before_message_window_keeps_live_power_service() {
    let scope = SignalScope::new();
    scope.run(|| {
        assert!(
            message_window().is_none(),
            "fresh startup has no message window"
        );
        let bundle = install_platform_defaults();
        let power = bundle
            .power
            .as_ref()
            .expect("startup bundle must retain live power");
        let state = power.state_signal();
        assert_eq!(state.get(), PowerState::Active);
        let window = install().expect("install after the service bundle");
        for (message, expected) in [
            (PBT_APMSUSPEND, PowerState::WillSleep),
            (PBT_APMRESUMEAUTOMATIC, PowerState::DidWake),
        ] {
            // SAFETY: same-thread synchronous dispatch to the live test HWND;
            // power messages carry scalar parameters and no borrowed pointers.
            unsafe {
                SendMessageW(
                    HWND(window.hwnd() as *mut core::ffi::c_void),
                    WM_POWERBROADCAST,
                    Some(WPARAM(message)),
                    Some(LPARAM(0)),
                );
            }
            SignalRuntime::flush();
            assert_eq!(state.get(), expected);
        }
    });
}

#[test]
fn retained_power_provider_survives_disposed_construction_scope() {
    use openapp_platform::windows::message_window::power_signal;
    use openapp_platform::windows::msg_decode::PowerPhase;
    use openapp_platform_services::windows::power::WindowsPowerService;

    let phase = power_signal();
    let window = install().expect("owned native message window");
    SignalRuntime::flush();
    // Initialize persistent native channels before counting the provider's mirror.
    let effects = SignalRuntime::effect_count();
    let computations = SignalRuntime::computation_count();
    let caller = SignalScope::new();
    let service = caller
        .run(WindowsPowerService::new)
        .expect("live power provider");
    let state = service.state_signal(); // Keep the output cell owned across both disposals.
    SignalRuntime::flush();
    assert_eq!(state.get(), PowerState::Active);
    assert_eq!(SignalRuntime::effect_count(), effects + 1);
    assert_eq!(SignalRuntime::computation_count(), computations + 1);

    drop(caller); // Only construction scope ends; the provider and state remain live.
    let send = |message| {
        // SAFETY: same-thread synchronous scalar dispatch to this test-owned HWND;
        // this exercises its decoder without changing system sleep/wake state.
        unsafe {
            SendMessageW(
                HWND(window.hwnd() as *mut _),
                WM_POWERBROADCAST,
                Some(WPARAM(message)),
                Some(LPARAM(0)),
            );
        }
        SignalRuntime::flush();
    };
    for (message, native, expected) in [
        (PBT_APMSUSPEND, PowerPhase::WillSleep, PowerState::WillSleep),
        (
            PBT_APMRESUMEAUTOMATIC,
            PowerPhase::DidWake,
            PowerState::DidWake,
        ),
    ] {
        send(message);
        assert_eq!(
            phase.get(),
            native,
            "owned HWND must receive the native phase"
        );
        assert_eq!(
            state.get(),
            expected,
            "retained provider must mirror native power after construction scope disposal"
        );
    }
    assert_eq!(SignalRuntime::effect_count(), effects + 1);
    assert_eq!(SignalRuntime::computation_count(), computations + 1);

    drop(service); // The retained state clone must not retain the provider's registration.
    assert_eq!(SignalRuntime::effect_count(), effects);
    assert_eq!(SignalRuntime::computation_count(), computations);
    send(PBT_APMSUSPEND);
    assert_eq!(phase.get(), PowerPhase::WillSleep);
    assert_eq!(
        state.get(),
        PowerState::DidWake,
        "provider drop detaches its mirror while the output snapshot stays readable"
    );
    assert_eq!(SignalRuntime::effect_count(), effects);
    assert_eq!(SignalRuntime::computation_count(), computations);
}
