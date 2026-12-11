//! svc-13: formatting region is a real OS value and refreshes via the native event.
use openapp_platform_services::{windows::locale::WindowsLocaleSource, LocaleSource};
use openapp_signals::SignalRuntime;
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SISO3166CTRYNAME};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_SETTINGCHANGE};

fn native_country() -> Option<String> {
    let mut buffer = [0u16; 16];
    // SAFETY: null locale name selects the user's format locale; bounded local output.
    let length =
        unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SISO3166CTRYNAME, Some(&mut buffer)) };
    if length > 1 {
        Some(String::from_utf16(&buffer[..length as usize - 1]).unwrap())
    } else {
        None
    }
}
#[test]
fn native_regional_format_seeds_before_window_and_refreshes_on_intl() {
    let source = WindowsLocaleSource::new().expect("native locale source");
    let expected = native_country();
    assert!(
        expected.is_some(),
        "box must expose a regional-format country for this native witness"
    );
    assert_eq!(
        source.region_signal().get(),
        expected,
        "the OS formatting region must not be a None stub"
    );
    assert!(openapp_platform::windows::message_window::message_window().is_none());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = seen.clone();
    let signal = source.region_signal();
    let _effect =
        openapp_signals::guarded_root_effect(move || record.borrow_mut().push(signal.get()));
    SignalRuntime::flush();
    let message_window = openapp_platform::windows::message_window::install().unwrap();
    let send = |section: &str| {
        let section: Vec<u16> = section.encode_utf16().chain(Some(0)).collect();
        // SAFETY: owned thread/window, synchronous dispatch; section remains valid throughout.
        unsafe {
            SendMessageW(
                HWND(message_window.hwnd() as *mut _),
                WM_SETTINGCHANGE,
                Some(WPARAM(0)),
                Some(LPARAM(section.as_ptr() as isize)),
            );
        }
        SignalRuntime::flush();
    };
    send("appearance");
    assert_eq!(
        seen.borrow().len(),
        1,
        "unrelated settings must not publish a region"
    );
    send("InTl");
    assert_eq!(
        seen.borrow().as_slice(),
        [expected.clone(), native_country()]
    );
    assert_eq!(
        source.locales_signal().get(),
        openapp_platform_services::windows::locale::read_preferred_locales()
    );
    drop(source);
    send("intl");
    assert_eq!(
        seen.borrow().len(),
        2,
        "dropping the source detaches its native subscription"
    );
}

#[test]
fn retained_locale_source_survives_disposed_construction_scope_with_shared_window() {
    retained_locale_scope_lifetime(true);
}

#[test]
fn retained_first_locale_source_survives_disposed_construction_scope() {
    retained_locale_scope_lifetime(false);
}

fn retained_locale_scope_lifetime(shared_window: bool) {
    use openapp_platform::windows::message_window::{install, message_window, setting_changes};
    use openapp_signals::{guarded_root_effect, SignalScope};

    assert!(
        message_window().is_none(),
        "fresh native message-window state"
    );
    let existing = shared_window.then(|| install().expect("owned shared message window"));
    let caller = SignalScope::new();
    let source = caller.run(|| {
        let source = WindowsLocaleSource::new().expect("native locale source");
        if !shared_window {
            install().expect("first channels and HWND created in caller scope");
        }
        source
    });
    let window = message_window().unwrap();
    let changes = setting_changes();
    assert_eq!(
        changes.subscriber_count(),
        1,
        "only this source is registered"
    );
    // Persistent native Event dispatchers remain; the provider adds one listener anchor.
    let effects = SignalRuntime::effect_count() - 1;
    let computations = SignalRuntime::computation_count() - 1;
    let regions = source.region_signal();
    let locales = source.locales_signal();
    assert_eq!(regions.get(), native_country());
    assert_eq!(
        locales.get(),
        openapp_platform_services::windows::locale::read_preferred_locales()
    );

    // This independent listener lives outside caller.run and proves native decoder delivery.
    let native_seen = Rc::new(RefCell::new(Vec::new()));
    let record = native_seen.clone();
    let native_listener = changes.subscribe(move |change| {
        record.borrow_mut().push(change.section.clone());
    });
    let regions_seen = Rc::new(RefCell::new(Vec::new()));
    let record = regions_seen.clone();
    let snapshot = regions.clone();
    let region_observer = guarded_root_effect(move || record.borrow_mut().push(snapshot.get()));
    let locales_seen = Rc::new(RefCell::new(Vec::new()));
    let record = locales_seen.clone();
    let snapshot = locales.clone();
    let locale_observer = guarded_root_effect(move || record.borrow_mut().push(snapshot.get()));
    SignalRuntime::flush();
    assert_eq!(regions_seen.borrow().len(), 1);
    assert_eq!(locales_seen.borrow().len(), 1);
    assert_eq!(changes.subscriber_count(), 2);
    assert_eq!(SignalRuntime::effect_count(), effects + 4);
    assert_eq!(SignalRuntime::computation_count(), computations + 4);

    drop(caller); // Retain the source, both output snapshots, and independent observers.
    let send = |section: &str| {
        let section: Vec<u16> = section.encode_utf16().chain(Some(0)).collect();
        // SAFETY: synchronous dispatch to this owned HWND; the terminated wide section
        // remains alive until SendMessageW returns. No OS settings are changed.
        unsafe {
            SendMessageW(
                HWND(window.hwnd() as *mut _),
                WM_SETTINGCHANGE,
                Some(WPARAM(0)),
                Some(LPARAM(section.as_ptr() as isize)),
            );
        }
        SignalRuntime::flush();
    };
    send("appearance");
    assert_eq!(native_seen.borrow().as_slice(), ["appearance"]);
    assert_eq!(regions_seen.borrow().len(), 1);
    assert_eq!(locales_seen.borrow().len(), 1);
    send("InTl");
    assert_eq!(native_seen.borrow().as_slice(), ["appearance", "InTl"]);
    assert_eq!(
        regions_seen.borrow().len(),
        2,
        "retained locale source must refresh native region after construction scope disposal"
    );
    assert_eq!(
        locales_seen.borrow().len(),
        2,
        "retained locale source must refresh native preferences after construction scope disposal"
    );
    assert_eq!(
        regions_seen.borrow().last().cloned().unwrap(),
        native_country()
    );
    assert_eq!(
        locales_seen.borrow().last().cloned().unwrap(),
        openapp_platform_services::windows::locale::read_preferred_locales()
    );
    assert_eq!(changes.subscriber_count(), 2);
    assert_eq!(SignalRuntime::effect_count(), effects + 4);
    assert_eq!(SignalRuntime::computation_count(), computations + 4);
    let live_scopes = SignalRuntime::scope_count();

    drop(source); // Output/observer handles must not keep the provider listener alive.
    assert_eq!(
        changes.subscriber_count(),
        1,
        "only independent native listener remains"
    );
    assert_eq!(SignalRuntime::effect_count(), effects + 3);
    assert_eq!(SignalRuntime::computation_count(), computations + 3);
    assert_eq!(
        SignalRuntime::scope_count(),
        live_scopes - 1,
        "private provider scope is retired"
    );
    let last_region = regions.get();
    let last_locales = locales.get();
    send("intl");
    assert_eq!(
        native_seen.borrow().as_slice(),
        ["appearance", "InTl", "intl"]
    );
    assert_eq!(
        regions_seen.borrow().len(),
        2,
        "dropped source cannot publish region"
    );
    assert_eq!(
        locales_seen.borrow().len(),
        2,
        "dropped source cannot publish preferences"
    );
    assert_eq!(regions.get(), last_region);
    assert_eq!(locales.get(), last_locales);

    drop((region_observer, locale_observer, native_listener));
    assert_eq!(changes.subscriber_count(), 0);
    assert_eq!(SignalRuntime::effect_count(), effects);
    assert_eq!(SignalRuntime::computation_count(), computations);
    drop(existing);
}
