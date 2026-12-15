//! Windows-port Wave 2 (svc-04): COM apartment ownership. The cross-platform
//! arm pins the ORDER in `run_app` — the Windows main-thread init (message
//! window + `ensure_main_sta`) sits after the event loop is built and before
//! the loop is entered (where the first window is created) — by reading the
//! real source (AP#15 source-presence idiom; the order is unobservable from a
//! running stack off-Windows). The `cfg(windows)` live arm proves the STA is
//! pinned (a later MTA request on the same thread is refused with
//! `RPC_E_CHANGED_MODE`) and that a worker's RAII guard yields an MTA.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-04).

use std::path::PathBuf;

fn app_rs() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/app.rs");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// The body of a top-level `fn` in app.rs (from its signature line to the
/// first line that is exactly `}`).
fn fn_body(src: &str, signature_start: &str) -> String {
    let start = src
        .find(signature_start)
        .unwrap_or_else(|| panic!("app.rs declares `{signature_start}`"));
    let rest = &src[start..];
    let end = rest.find("\n}\n").expect("fn body closes");
    rest[..end].to_string()
}

fn assert_init_between_build_and_loop_entry(body: &str, loop_entry: &str, which: &str) {
    let built = body
        .find(".build()")
        .unwrap_or_else(|| panic!("{which}: the event loop is built"));
    let init = body
        .find("windows_main_thread_init()?;")
        .unwrap_or_else(|| panic!("{which}: calls `windows_main_thread_init()?` (svc-03/04)"));
    let entry = body
        .find(loop_entry)
        .unwrap_or_else(|| panic!("{which}: enters the loop via `{loop_entry}`"));
    assert!(
        built < init,
        "{which}: the Windows init must run AFTER the event loop is built"
    );
    assert!(
        init < entry,
        "{which}: the Windows init must run BEFORE the loop is entered (first window)"
    );
    let gate = body[..init].trim_end();
    assert!(
        gate.ends_with("#[cfg(windows)]"),
        "{which}: the init call is gated `#[cfg(windows)]` on the line above"
    );
}

#[test]
fn run_app_initialises_com_sta_after_loop_build_and_before_first_window() {
    let src = app_rs();
    let body = fn_body(&src, "pub fn run_app<A: App>(");
    assert_init_between_build_and_loop_entry(&body, ".run_app(&mut handler)", "run_app");
}

#[test]
fn run_app_pumped_mirrors_the_same_init_order() {
    let src = app_rs();
    let wrapper = fn_body(&src, "pub fn run_app_pumped<A: App>(");
    let forwarding = wrapper
        .split_once("-> Result<A, PlatformError> {")
        .expect("pumped signature")
        .1;
    assert_eq!(
        forwarding.trim(),
        "run_app_pumped_with_hook(config, app, max_ticks, tick_timeout, || {})",
        "the public wrapper forwards all inputs to the canonical pumped loop"
    );
    let body = fn_body(&src, "pub fn run_app_pumped_with_hook<A: App>(");
    assert_init_between_build_and_loop_entry(&body, "pump_app_events(", "run_app_pumped_with_hook");
}

#[test]
fn the_init_helper_calls_ensure_main_sta_after_the_message_window() {
    let src = app_rs();
    let body = fn_body(&src, "fn windows_main_thread_init()");
    let msgwin = body
        .find("message_window::install()")
        .expect("helper installs the message window (svc-03)");
    let sta = body
        .find("com::ensure_main_sta()")
        .expect("helper calls com::ensure_main_sta (svc-04)");
    assert!(msgwin < sta, "message window first, then the STA");
    assert!(
        !body.contains("CoUninitialize"),
        "the main STA is never uninitialised"
    );
}

#[cfg(windows)]
mod live {
    use openapp_platform::windows::com::{
        current_apartment, ensure_main_sta, ApartmentKind, ComApartment,
    };
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    #[test]
    fn main_sta_is_idempotent_and_pins_the_mode() {
        ensure_main_sta().expect("first ensure_main_sta");
        ensure_main_sta().expect("second ensure_main_sta is a no-op");
        assert_eq!(current_apartment(), Some(ApartmentKind::Sta));
        // SAFETY: a mode-mismatched CoInitializeEx returns RPC_E_CHANGED_MODE
        // and initialises nothing, so no CoUninitialize is owed.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        assert_eq!(hr, RPC_E_CHANGED_MODE, "the STA is pinned on this thread");
    }

    #[test]
    fn worker_guard_owns_an_mta() {
        let kind = std::thread::spawn(|| {
            assert_eq!(current_apartment(), None, "fresh thread: no apartment");
            let guard = ComApartment::mta().expect("MTA on a worker");
            let inside = current_apartment();
            drop(guard);
            (inside, current_apartment())
        })
        .join()
        .unwrap();
        assert_eq!(kind, (Some(ApartmentKind::Mta), None));
    }
}
