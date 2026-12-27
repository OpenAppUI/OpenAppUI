//! **CLASS E (lifecycle sweep) — the OS-initiated quit routes are intercepted
//! and fed the ONE graceful drain (E3 delegate + E4 last-window close).**
//!
//! # Why source-presence (AP#15)
//!
//! The load-bearing routing lives on macOS delegate / winit event-loop paths
//! that libtest cannot exercise: `MainThreadMarker::new()` is `None` on worker
//! threads, there is no live NSApp, and the harness does not synthesize a winit
//! `WindowEvent::CloseRequested`. The RUNTIME behaviour of the drain the OS
//! routes feed IS covered headlessly, one layer up, by
//! `openapp-widget/tests/seam_8/class_e_os_quit_drain_runtime.rs` (inject the
//! pre-veto latch → `about_to_wait` → `on_before_quit` → `resolve_os_quit`).
//! What only production source can pin, on every OS, is that the OS routes
//! actually FEED that latch instead of AppKit's raw `terminate:`. That is what
//! this module reads from `src/app.rs`.
//!
//! # The live-only remainder (an AppKit smoke on a real bundle)
//!
//! A genuine ⌘Q / Dock ▸ Quit / logout / shutdown / Apple-Event `quit` can only
//! be posted with a live NSApp on the AppKit main thread, and the
//! `NSApplicationTerminateReply` (CARD AQ: `NSTerminateNow` on allow after the
//! synchronous teardown, `NSTerminateCancel` on veto) is consumed by AppKit's
//! terminate machinery, not reachable under libtest.
//! The manual desktop procedure (mirroring the `#[ignore]`'d
//! `seam_p4_8_fix2_nsnapp_mainmenu_introspection` sibling): bundle a probe with
//! a `CFBundleIdentifier`, an `on_before_quit` that writes a marker, and a
//! registered final teardown (`WidgetApp::on_final_teardown`) that writes a
//! second marker; launch it, then
//! `osascript -e 'tell application id "<id>" to quit'`. Assert: `osascript`
//! reports exit 0 (AQ: the Apple-Event reply is now `noErr`/0 on allow, not the
//! -128 `userCanceledErr` the Cancel-and-convert path returned), the process
//! exits, BOTH markers exist — the second is the proof the final teardown ran
//! before the OS exit — and no `.recovery` sidecar survives. Repeat with a
//! vetoing `on_before_quit`: `osascript` reports -128, the process stays alive
//! with its window up and no teardown marker. A **real logout / shutdown**
//! additionally cannot be scripted at all (no API posts the global session-end),
//! so its only cover is that it funnels through the same
//! `applicationShouldTerminate:` choke point these witnesses pin — and, because
//! AQ replies `NSTerminateNow` on allow, the session-end now completes on the
//! FIRST attempt (the G121 residual is closed; see the CLASS E banner in
//! `src/app.rs`).
//!
//! Dependency-free (std-only), ungated — reads the source on every OS. DO NOT
//! `#[ignore]`.

use std::fs;
use std::path::Path;

fn app_rs_source() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app.rs");
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/app.rs must be readable at {}: {e}", path.display()))
}

/// Drop line-comment lines so PROSE cannot green a code-structure assertion.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from `start_marker` up to (not including) `end_marker`; panics
/// with a re-anchor hint if the start marker is gone.
fn slice_between<'a>(src: &'a str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/app.rs — the \
             CLASS E lifecycle region moved or was renamed. Re-anchor this \
             witness to the new shape; do not delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

// ═════════════════════════════════════════════════════════════════════════
// E3 — `applicationShouldTerminate:` is INSTALLED on winit's delegate class
// (not `setDelegate`), and (G121) it CANCELS AppKit's termination and converts
// the request into the framework's own graceful quit.
// ═════════════════════════════════════════════════════════════════════════

/// The interception is added to winit's live delegate CLASS through the
/// Objective-C runtime (`class_addMethod` for `applicationShouldTerminate:`),
/// NOT by replacing the delegate (`setDelegate:` clobbers winit's load-bearing
/// `applicationDidFinishLaunching:`). The whole file must never call
/// `setDelegate` in code.
#[test]
fn should_terminate_is_installed_via_class_addmethod_never_setdelegate() {
    let code = strip_comment_lines(&app_rs_source());
    let installer = slice_between(&code, "fn install_should_terminate_delegate", "\nfn ");

    assert!(
        installer.contains("class_addMethod") && installer.contains("applicationShouldTerminate"),
        "E3: the OS-quit interception must ADD `applicationShouldTerminate:` to \
         winit's delegate class via `class_addMethod` — that is the single choke \
         point every OS quit route (Dock ▸ Quit / terminate: / logout / shutdown \
         / Apple-Event quit) funnels through."
    );
    assert!(
        !code.contains(".setDelegate("),
        "E3 INVARIANT: OpenApp must NEVER call `NSApp.setDelegate` — winit owns \
         the single delegate slot and its `applicationDidFinishLaunching:` is the \
         load-bearing launch bootstrap. The interception ADDS a method to winit's \
         class; it must not replace the delegate."
    );
}

/// **CARD AQ (closes the G121 residual) — the delegate now runs the app's own
/// teardown SYNCHRONOUSLY, then lets AppKit terminate on allow.**
///
/// The G121 fix answered `NSTerminateCancel` on BOTH outcomes and converted the
/// quit into the framework's own graceful quit on the OUTER loop's next turn.
/// That works, but leaves one residual: `loginwindow` reads the Cancel as "this
/// app refused to quit" and ABORTS the first logout/shutdown attempt naming the
/// app. The root cause was that the framework had no way to run the APP's final
/// teardown before an unavoidable OS exit, so it had to refuse the OS exit to
/// protect it.
///
/// AQ removes the refusal on ALLOW. The IMP now calls the widget-installed
/// SYNCHRONOUS resolver ([`run_os_terminate_resolver`]) INSIDE
/// `applicationShouldTerminate:` on the main thread — it runs `on_before_quit`
/// (veto → nothing else), then per-window teardown, then the registered final
/// teardown — and only then replies:
///
/// - allow → `NSTerminateNow`: everything is already flushed, so AppKit
///   terminates the process with no skipped teardown (the G79/G98 class stays
///   closed) and `loginwindow` passes on the FIRST attempt.
/// - veto → `NSTerminateCancel`: nothing ran, the app stays alive to prompt
///   with the window still up (G81).
///
/// It must still NEVER return `NSTerminateLater` — AppKit would spin the nested
/// `_shouldTerminate` run loop `-[NSApplication stop:]` cannot unwind (the G121
/// 99%-CPU hang). Because the teardown ran synchronously BEFORE `NSTerminateNow`,
/// no `run_app` return is needed on this route and no nested wait is entered.
#[test]
fn should_terminate_imp_runs_sync_resolver_now_on_allow_cancel_on_veto() {
    let code = strip_comment_lines(&app_rs_source());
    let imp = slice_between(&code, "fn should_terminate_imp", "\nfn ");

    assert!(
        imp.contains("native_request"),
        "AQ: `applicationShouldTerminate:` must run the widget-installed \
         SYNCHRONOUS resolver (run_os_terminate_resolver) INSIDE the delegate — \
         on_before_quit → per-window teardown → final teardown — so the app's \
         data-safety teardown runs BEFORE AppKit terminates the process. Without \
         it the final teardown (recovery-sidecar removal) never runs on an OS \
         quit and loginwindow aborts the first logout attempt."
    );
    assert!(
        imp.contains("NSTerminateNow"),
        "AQ: on ALLOW the IMP must reply NSTerminateNow — the teardown already \
         ran synchronously, so AppKit terminates cleanly with nothing skipped and \
         loginwindow passes on the first attempt. (The prior G121 shape answered \
         Cancel-on-allow, which caused loginwindow to abort the first attempt.)"
    );
    assert!(
        imp.contains("NSTerminateCancel"),
        "AQ: on VETO the IMP must reply NSTerminateCancel — a false on_before_quit \
         keeps the app alive with its window up (G81); nothing else runs."
    );
    assert!(
        !imp.contains("NSTerminateLater"),
        "G121 INVARIANT (unchanged by AQ): the IMP must NEVER return \
         NSTerminateLater — AppKit then spins a NESTED run loop inside \
         `-[NSApplication _shouldTerminate]` awaiting \
         `replyToApplicationShouldTerminate:`, and `-[NSApplication stop:]` \
         (behind winit's `event_loop.exit()`) only breaks the OUTER \
         `-[NSApplication run]`. AQ runs teardown synchronously and replies Now/ \
         Cancel, so no nested wait is ever entered."
    );
    assert!(
        !imp.contains("request_os_quit"),
        "AQ: the delegate no longer LATCHES the quit for the async about_to_wait \
         drain (that was the Cancel-and-convert path AQ supersedes on this route) \
         — it runs the teardown synchronously and replies. The pre-veto \
         request_os_quit latch is now fed ONLY by the E4 last-window-close arm."
    );
}

/// **G121 INVARIANT, whole-crate scope.** Nothing in `app.rs` may put AppKit
/// into the `NSTerminateLater` wait — not the delegate IMP, not a helper, not a
/// future edit — and nothing may call `replyToApplicationShouldTerminate:`,
/// which only exists to answer that wait. A nested `_shouldTerminate` run loop
/// is unwindable only by that reply, and the framework's own exit path
/// (`event_loop.exit()` → `-[NSApplication stop:]`) cannot reach it. Pinned at
/// FILE scope, not IMP scope, so the hang cannot come back through a second
/// route.
#[test]
fn app_rs_never_enters_the_nested_should_terminate_wait() {
    let code = strip_comment_lines(&app_rs_source());

    assert!(
        !code.contains("NSTerminateLater"),
        "G121 INVARIANT: openapp-platform must NEVER return `NSTerminateLater` \
         anywhere. It makes AppKit spin a nested `_shouldTerminate` run loop \
         waiting for `replyToApplicationShouldTerminate:`; the framework's exit \
         (`event_loop.exit()` → `stop:`) breaks only the OUTER \
         `-[NSApplication run]`, so the nested loop never unwinds — the app burns \
         a core forever and `run_app` never returns. The contract is \
         cancel-and-convert: answer NSTerminateCancel, then quit ourselves."
    );
    assert!(
        !code.contains("replyToApplicationShouldTerminate"),
        "G121 INVARIANT: `replyToApplicationShouldTerminate:` exists only to \
         answer an `NSTerminateLater` wait. Since the delegate never defers, \
         there is no wait to answer — a call here would mean the nested-loop \
         shape is back."
    );

    let drain = slice_between(&code, "fn drain_quit_request", "fn commit_quit");
    assert!(
        drain.contains("handle_quit(crate::quit::NativeRequest::Immediate(reason))")
            && drain.contains("event_loop.exit()"),
        "G121: framework commands must commit teardown before ending the outer event loop"
    );
    let commit = slice_between(&code, "fn commit_quit", "fn next_window_id");
    let close = commit
        .find("self.app.on_window_close")
        .expect("actual app close hook");
    let retire = commit
        .find("self.teardown_window")
        .expect("canonical native retirement");
    let final_cleanup = commit
        .find("self.quit_lifecycle.finish")
        .expect("one-shot app final cleanup");
    assert!(close < retire && retire < final_cleanup,
        "allowed quit must retire app/window state before final cleanup, including synchronous native quit");
}

// ═════════════════════════════════════════════════════════════════════════
// E4 — the OS close of the LAST app-content window feeds the pre-veto drain
// (with the window still alive) instead of tearing down + exiting directly.
// ═════════════════════════════════════════════════════════════════════════

/// The `WindowEvent::CloseRequested` arm routes the last-app-content-window
/// close through `request_os_quit()` (gated by `is_last_app_content_window`),
/// so the app-level `on_before_quit` window-alive flush/veto (G81) runs before
/// any teardown — a veto keeps the window alive; an allow runs the same
/// `request_quit()` graceful teardown as ⌘Q.
#[test]
fn last_app_content_window_close_routes_through_the_pre_veto_drain() {
    let code = strip_comment_lines(&app_rs_source());
    let close_arm = slice_between(
        &code,
        "WindowEvent::CloseRequested",
        "WindowEvent::RedrawRequested",
    );

    assert!(
        close_arm.contains("is_app_ending_close")
            && close_arm.contains("request_quit_reason(crate::QuitReason::LastWindow)"),
        "E4: the last-app-content-window OS close must feed the pre-veto OS-quit \
         drain (request_os_quit, gated by is_last_app_content_window) so \
         on_before_quit runs with the window STILL ALIVE — not the platform \
         tearing the window down + exiting with only the after-run_app teardown."
    );

    // Band-aid guard: the routing must precede the fallback teardown/exit — the
    // `request_os_quit()` branch is taken INSTEAD of `on_window_close` +
    // `teardown_window` for the app-ending close, so on_window_close is not
    // double-fired (it runs once, in the graceful drain).
    let os_quit_pos = close_arm
        .find("request_quit_reason(crate::QuitReason::LastWindow)")
        .expect("checked above");
    let teardown_pos = close_arm.find("teardown_window");
    if let Some(teardown_pos) = teardown_pos {
        assert!(
            os_quit_pos < teardown_pos,
            "E4: the pre-veto drain routing must come BEFORE the fallback \
             teardown_window in the CloseRequested arm — the app-ending close \
             defers teardown to the graceful drain rather than tearing down here."
        );
    }
}
