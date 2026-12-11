//! NSEvent construction + posting machinery for the xtask test runner.
//!
//! ## SAFETY
//!
//! This module is the only `unsafe` cluster in `xtask`. Every `unsafe`
//! block has a per-block `// SAFETY:` comment naming the contract that
//! makes it sound. The load-bearing invariants enumerated:
//!
//! 1. **Main-thread residency.** `+[NSEvent keyEventWithType:...:]` and
//!    `-[NSApplication postEvent:atStart:]` MUST be invoked from the
//!    macOS main thread. xtask's `bin` entry-point IS the main thread
//!    (the binary's `main()` runs on the main thread before any other
//!    thread is spawned), but a future caller could drive `post_key`
//!    from a worker (e.g., a tokio runtime spun up inside a test).
//!    The trust-based contract is enforced by a debug-assertions
//!    `#[cfg(debug_assertions)]` runtime check at every entry-point —
//!    see `assert_main_thread`.
//!
//! 2. **NSApplication is running.** `postEvent:atStart:` requires the
//!    AppKit application instance to exist (else `NSApp` is nil and
//!    the runtime crashes). winit's `EventLoop::new()` constructs the
//!    `NSApplication` on macOS, so by the time
//!    `crate::runner::RealWinitHarness::new` returns, `NSApp` is
//!    guaranteed live. Posting before harness init is undefined; we
//!    document this as a precondition on `post_key`.
//!
//! 3. **NSString lifetimes.** `keyEventWithType:...:characters:...`
//!    takes `&NSString` — a borrowed reference. The Rust borrow checker
//!    proves the strings outlive the call, so the constructed NSEvent
//!    keeps an internal copy. (NSEvent retains its `characters`
//!    NSStrings by spec — the Rust borrow ends when the function
//!    returns; the NSEvent's internal copy survives.)
//!
//! 4. **Window number = 0.** Posting an NSEvent with `windowNumber = 0`
//!    means "no specific window — broadcast to the key window." This
//!    is the documented pattern for synthetic input (Apple's HIServices
//!    examples + the rdev / enigo crates' Cocoa backends use it). The
//!    AppKit dispatcher routes to the current key window's
//!    `firstResponder`, which is the path we want for the IME pipeline
//!    in P1.6.3.
//!
//! 5. **`unused_pass_nil: Option<&NSGraphicsContext> = None`.** The
//!    constructor's `context` parameter is documented in Apple's
//!    headers as "deprecated; pass nil." objc2-app-kit's binding
//!    accepts `Option<&NSGraphicsContext>`; passing `None` is the
//!    canonical way to mean nil. No graphics-context resources are
//!    consumed.
//!
//! ## Why not a thin wrapper around objc2-app-kit's auto-generated bindings
//!
//! objc2-app-kit's `keyEventWithType_...` is `unsafe fn` because
//! its preconditions (main-thread, valid NSString refs, valid type)
//! are not type-system-enforced. The wrapper here adds the runtime
//! main-thread check + the documented preconditions; callers get a
//! safe-ish surface with debug-assertions teeth.

use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::{MainThreadMarker, NSPoint, NSString};

use crate::error::TestError;

/// Debug-assertions check that the current thread is the macOS main
/// thread. Trust-based contract enforcement per README §"Unsafe code
/// review" — `+[NSEvent keyEventWithType:...:]` and
/// `-[NSApplication postEvent:atStart:]` are only safe to call from the
/// main thread.
///
/// In release builds this compiles to nothing; in debug builds it
/// panics on contract violation.
#[cfg(debug_assertions)]
#[inline]
pub fn assert_main_thread(call_site: &'static str) {
    if MainThreadMarker::new().is_none() {
        panic!(
            "xtask::event_post::{call_site} called off the main thread; \
             AppKit NSEvent / NSApp APIs require main-thread residency"
        );
    }
}

/// Release build no-op (debug builds enforce the contract above).
#[cfg(not(debug_assertions))]
#[inline]
pub fn assert_main_thread(_call_site: &'static str) {}

/// Whether this is a key-down or key-up post. Mapped to
/// `NSEventTypeKeyDown` / `NSEventTypeKeyUp` inside `post_key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyDirection {
    /// Construct an `NSEventTypeKeyDown`.
    Down,
    /// Construct an `NSEventTypeKeyUp`.
    Up,
}

/// Construct + post a synthetic key event into AppKit's event queue.
///
/// The event flows through the standard dispatcher — i.e., the
/// `keyDown:` / `keyUp:` → `interpretKeyEvents:` → NSTextInput pipeline,
/// which IS the production input path for IME composition.
///
/// ## Preconditions
///
/// - Current thread is the macOS main thread (debug-checked via
///   `assert_main_thread`).
/// - `NSApp` exists (winit's `EventLoop::new()` has been called; the
///   harness's `crate::runner::RealWinitHarness::new` guarantees
///   this).
///
/// ## Parameters
///
/// - `direction`: key-down vs key-up.
/// - `key_code`: raw macOS HID key code (e.g., `0x2D` = 'n').
/// - `characters`: the user-visible characters the keypress would
///   produce. For a US Pinyin layout 'n' would be `"n"`; for an option-
///   modified deadkey it could be `"´"`. The NSTextInput pipeline
///   inspects this string when synthesizing `insertText:` callbacks.
/// - `modifiers`: bitmask of `NSEventModifierFlags` (e.g., shift =
///   `0x20000`).
pub fn post_key(
    direction: KeyDirection,
    key_code: u16,
    characters: &str,
    modifiers: u64,
) -> Result<(), TestError> {
    assert_main_thread("post_key");

    let mtm = MainThreadMarker::new().ok_or_else(|| {
        TestError::PostEventFailed(
            "MainThreadMarker::new() returned None — current thread is not the main thread"
                .to_owned(),
        )
    })?;

    let event_type = match direction {
        KeyDirection::Down => NSEventType::KeyDown,
        KeyDirection::Up => NSEventType::KeyUp,
    };

    let chars: Retained<NSString> = NSString::from_str(characters);
    let chars_ignoring: Retained<NSString> = NSString::from_str(characters);

    let event: Option<Retained<NSEvent>>;
    // ── Precondition rationale (full SAFETY block; `// SAFETY:` line below
    //    is the per-block annotation card AC #18 greps for) ──
    //
    // `+[NSEvent keyEventWithType:location:modifierFlags:timestamp:
    //  windowNumber:context:characters:charactersIgnoringModifiers:
    //  isARepeat:keyCode:]` is documented by Apple as the canonical
    // constructor for synthetic key events. Preconditions:
    //   - main-thread residency: enforced above via `assert_main_thread`
    //     (debug) and `MainThreadMarker::new()` (which we just unwrapped
    //     successfully — the `?` short-circuits otherwise).
    //   - non-null `characters` / `charactersIgnoringModifiers`: both are
    //     `&NSString` (Rust-borrow-checked non-null).
    //   - `context: nil`: documented deprecated; we pass `None` (objc2's
    //     `Option<&NSGraphicsContext>` mapping for nil).
    //   - `windowNumber: 0`: "broadcast to key window" — the canonical
    //     pattern for synthetic input (Apple HID examples; rdev/enigo).
    //   - `timestamp: 0.0`: AppKit treats 0 as "now" for synthesized events.
    //   - `isARepeat: false`: this is a fresh down/up, not auto-repeat.
    // The constructor returns `Option<Retained<NSEvent>>`; `None` indicates
    // an internal allocation failure, which we surface as PostEventFailed.
    //
    // (see precondition rationale immediately above; main-thread,
    // valid &NSString refs, valid NSEventType — every contract upheld.)
    // SAFETY: per-block annotation — precondition rationale immediately above.
    unsafe {
        event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            event_type,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags(modifiers as usize),
            0.0,
            0,
            None,
            &chars,
            &chars_ignoring,
            false,
            key_code,
        );
    }

    let event = event.ok_or_else(|| {
        TestError::PostEventFailed(
            "NSEvent::keyEventWithType_... returned nil (allocation failure?)".to_owned(),
        )
    })?;

    let app: Retained<NSApplication> = NSApplication::sharedApplication(mtm);

    // `postEvent:atStart:` is bound as `pub fn` (not `unsafe fn`) by
    // objc2-app-kit 0.2 — the binding has determined the contract is
    // expressible safely. `atStart = false` (Objective-C `NO`) means
    // "append to end of queue, don't intercept" — the event flows
    // through normal dispatch including `interpretKeyEvents:` and
    // hence the NSTextInput pipeline. This is the IME-test-load-
    // bearing semantic.
    app.postEvent_atStart(&event, false);

    Ok(())
}

/// Simulate the user clicking a window's close button: find the live
/// `NSWindow` whose title is exactly `title` and send it
/// `performClose:`.
///
/// This is the genuine OS close-request path — AppKit synchronously
/// asks the window's delegate `windowShouldClose:`; winit's delegate
/// answers NO and enqueues `WindowEvent::CloseRequested` for the
/// application handler (winit-0.30.13
/// `platform_impl/macos/window_delegate.rs:144-149`), which is the
/// SOLE producer of `openapp_platform::App::on_window_close` asks.
/// Because winit always answers NO, AppKit emits its "window refused
/// to close" beep — harmless and expected while the pumped close
/// probes run.
///
/// Re-entrancy: safe to call from inside an `App` callback. winit's
/// `maybe_queue_event` detects the in-use event handler and defers the
/// `CloseRequested` to the next run-loop iteration
/// (winit-0.30.13 `platform_impl/macos/app_state.rs:306-320`), so the
/// ask arrives on a later pump tick rather than re-entering the
/// handler.
///
/// Returns `Ok(true)` if a window with that title was found and the
/// close request was sent; `Ok(false)` if no such window exists (yet)
/// — the pumped probes retry on a later tick because the deferred
/// window-creation drain may not have materialized the window when the
/// first attempt runs.
pub fn perform_close_window_titled(title: &str) -> Result<bool, TestError> {
    assert_main_thread("perform_close_window_titled");

    let mtm = MainThreadMarker::new().ok_or_else(|| {
        TestError::PostEventFailed(
            "MainThreadMarker::new() returned None — current thread is not the main thread"
                .to_owned(),
        )
    })?;

    let app: Retained<NSApplication> = NSApplication::sharedApplication(mtm);
    // `windows()` is bound as `pub fn` (not `unsafe fn`) by
    // objc2-app-kit 0.2 (feature "NSWindow") — main-thread residency is
    // the only contract, enforced above.
    let windows = app.windows();
    for window in windows.to_vec() {
        if window.title().to_string() != title {
            continue;
        }
        // ── Precondition rationale ──
        //
        // `-[NSWindow performClose:]` simulates the user clicking the
        // close button. Preconditions:
        //   - main-thread residency: enforced above via
        //     `assert_main_thread` (debug) + the `MainThreadMarker`
        //     unwrap (the `?` short-circuits otherwise).
        //   - live receiver: `window` is retained by AppKit's `windows`
        //     array (`to_vec` borrows from the `Retained<NSArray<_>>`
        //     held on this stack frame), so it cannot be deallocated
        //     for the duration of the call.
        //   - `sender: nil`: the documented "programmatic action"
        //     sender; objc2 maps it as `Option<&AnyObject>` = `None`.
        // winit's delegate answers NO to the resulting
        // `windowShouldClose:`, so AppKit neither orders the window out
        // nor deallocates anything here — the close decision stays with
        // the winit handler that owns the window.
        // SAFETY: per-block annotation — precondition rationale
        // immediately above.
        unsafe { window.performClose(None) };
        return Ok(true);
    }
    Ok(false)
}
