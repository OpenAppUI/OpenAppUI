//! SPEC-RED truth-bombs for the window-LIFECYCLE seam of `src/app.rs` —
//! ledger entries #1, #6, #7 of `docs/openapp-platform-deficiency.md`
//! ("Untestable-band inspection ledger", 2026-06-12).
//!
//! HOUSE POLICY (precedent: commit 4e72d7bb + `tests/spec_red_*.rs`): each
//! test below pins a VERIFIED production defect by asserting the
//! DESIRED/documented contract, and therefore FAILS today. They are left
//! un-`#[ignore]`'d RED on purpose — the only legitimate green is the real
//! fix in the remediation phase. Do NOT weaken, `#[ignore]`, or delete them.
//!
//! The three bugs:
//!
//! * Ledger #1 — **MAIN window never receives `App::window_created`.** The
//!   `resumed` → `create_window` → `create_window_with_id` initial-creation
//!   path has no hook call; the sole call site is `drain_pending_windows`
//!   (`app.rs:685`), which only serves deferred `WindowHandle::open`
//!   windows. Consequence: on the main window of EVERY app, the
//!   openapp-widget installs that live only in `window_created` are dead —
//!   IME cursor-area forwarder (candidate panel anchors at window origin),
//!   OS cursor-icon forwarder, the AccessKit adapter (doubly gated: also
//!   requires `!runtime_was_present`, which MAIN always fails), and the
//!   documented FollowSystem default theme. Ship-blocker class.
//!
//! * Ledger #6 — **last-window close + same-burst deferred open = app
//!   exit.** The `CloseRequested` arm (`app.rs:866-874`) calls
//!   `event_loop.exit()` the moment `owned_windows` is empty, without
//!   consulting `OPEN_DEFERRED_QUEUE` — a replacement window opened via
//!   `WindowHandle::open` in the same event burst flashes and dies.
//!
//! * Ledger #7 — **initial-window creation failure exits 0.** The error arm
//!   in `resumed` (`app.rs:843-846`) only logs + `event_loop.exit()`;
//!   `run_app` maps only winit's `EventLoopError` to `Err` and otherwise
//!   returns `Ok(())`, so the process reports success on a window it never
//!   created. Reachable with a malformed public `WindowChrome::Custom`
//!   initial config (a NaN title-bar height).
//!
//! MECHANISM / why rung 2 (SOURCE-STRUCTURE) and not behavioral: all three
//! defects live in the `&winit::event_loop::ActiveEventLoop`-typed
//! callbacks (`resumed` / `window_event` / the `about_to_wait` drain seam).
//! Those bodies execute only inside a real `EventLoop::run_app` on the main
//! thread: `EventLoop::new` panics off-main-thread, a second in-process run
//! trips winit's permanent recreation latch (ledger "Notable smells"), and
//! the exit-code observation for #7 needs the subprocess real-loop
//! `run_app_pumped` harness that the ledger Disposition records as
//! spec'd-but-unshipped. So each test `fs::read`s `src/app.rs` and asserts
//! the code structure the FIX necessarily creates, with comment lines
//! stripped first so a comment can never band-aid them green. Per house
//! convention the file is dependency-free (std-only) and ungated so it
//! always runs.

use std::fs;
use std::path::Path;

/// Read this crate's `src/app.rs` (the file all three ledger entries cite).
fn app_rs_source() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app.rs");
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/app.rs must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). This makes the structural assertions band-aid
/// immune: writing the required call in a COMMENT cannot green these tests
/// — only real code can.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not
/// including) the next occurrence of `end_marker`; to end-of-input if the
/// end marker never appears. Panics with a re-anchoring hint if the start
/// marker is gone — these witnesses pin TODAY's structural anchors, and a
/// rename must re-anchor the witness, not delete it.
fn slice_between<'a>(src: &'a str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/app.rs — the \
             lifecycle region this SPEC-RED witness pins was renamed or moved. \
             Re-anchor the witness to the new shape (docs/openapp-platform-\
             deficiency.md, Untestable-band inspection ledger); do not delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// The `impl<A: App> OpenAppHandler<A>` private-methods block (holds
/// `create_window` / `create_window_with_id` / `drain_pending_windows`).
fn handler_impl(src: &str) -> &str {
    slice_between(
        src,
        "impl<A: App> OpenAppHandler<A>",
        "impl<A: App> winit::application::ApplicationHandler",
    )
}

/// The `winit::application::ApplicationHandler` impl (holds `resumed` /
/// `window_event` / `about_to_wait`).
fn app_loop_impl(src: &str) -> &str {
    slice_between(
        src,
        "impl<A: App> winit::application::ApplicationHandler",
        "impl<A: App> Drop",
    )
}

// ─────────────────────────────────────────────────────────────────────────
// Ledger #1 — MAIN window never receives App::window_created
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(ledger #1): the resumed → create_window initial-creation path has
// no `App::window_created` call; the sole call site is drain_pending_windows
// (app.rs:685), which only serves deferred WindowHandle::open windows. So on
// EVERY app's MAIN window the window_created-installed machinery is dead:
// IME cursor-area forwarder, OS cursor-icon forwarder, AccessKit adapter
// (doubly gated by !runtime_was_present, which MAIN always fails), and the
// documented FollowSystem default theme.
//
// The witness slices the initial-creation path — the `fn resumed` body plus
// the `fn create_window` / `fn create_window_with_id` bodies it calls —
// strips comment lines, and requires the structure ANY real fix creates:
// either the path itself fires `window_created(` (mirroring the
// drain_pending_windows call: mint a `WindowHandle::new(id,
// &self.runtime_windows)` and call `self.app.window_created(id, &config,
// &handle)` after a successful create), or `resumed` reroutes initial
// creation through the deferred-open machinery (`OPEN_DEFERRED_QUEUE` /
// `WindowHandle::open`) so that drain_pending_windows fires the hook for
// MAIN exactly as it does for every other window.
#[test]
fn initial_main_window_creation_path_fires_window_created_hook() {
    let src = app_rs_source();
    let loop_impl = app_loop_impl(&src);
    let resumed = strip_comment_lines(slice_between(loop_impl, "fn resumed(", "fn window_event("));

    let private_impl = handler_impl(&src);
    let create_window = strip_comment_lines(slice_between(
        private_impl,
        "fn create_window(",
        "fn create_window_with_id(",
    ));
    let create_window_with_id = strip_comment_lines(slice_between(
        private_impl,
        "fn create_window_with_id(",
        "fn drain_pending_windows(",
    ));

    let direct_hook_call = resumed.contains("window_created(")
        || create_window.contains("window_created(")
        || create_window_with_id.contains("window_created(");
    let rerouted_through_deferred_open =
        resumed.contains("OPEN_DEFERRED_QUEUE") || resumed.contains("WindowHandle::open(");

    assert!(
        direct_hook_call || rerouted_through_deferred_open,
        "DESIRED CONTRACT (deficiency ledger #1): the MAIN/initial window must \
         receive `App::window_created` exactly like every deferred window does \
         via drain_pending_windows (app.rs:685). Today the resumed → \
         create_window path (comment lines stripped) contains no \
         `window_created(` call and no reroute through the deferred-open \
         machinery, so the IME cursor-area forwarder, OS cursor-icon \
         forwarder, AccessKit adapter, and FollowSystem default theme that \
         `WidgetApp::window_created` installs are ALL dead on the main window \
         of every app. FIX SHAPE: after the successful initial create in \
         `resumed`, mint `WindowHandle::new(id, &self.runtime_windows)` and \
         call `self.app.window_created(id, &config, &handle)` (mirror \
         drain_pending_windows); or reroute initial creation through \
         OPEN_DEFERRED_QUEUE / WindowHandle::open so the drain path fires the \
         hook for MAIN too. A string/comment mentioning `window_created` does \
         NOT satisfy this — the call expression must be live code on the \
         initial-creation path."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Ledger #6 — last-window close ignores the same-burst deferred-open queue
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(ledger #6): the CloseRequested arm (app.rs:866-874) calls
// `event_loop.exit()` as soon as `owned_windows` is empty WITHOUT consulting
// OPEN_DEFERRED_QUEUE. User code that closes its last window and opens a
// replacement via `WindowHandle::open` in the same event burst (the
// documented deferred-open pattern: the queue drains next about_to_wait)
// loses the race — the app exits, and the replacement window flashes and
// dies (or never appears).
//
// The witness slices the CloseRequested arm, strips comments, and requires:
// IF the arm still contains an `event_loop.exit()` call, THEN the text
// before that call must consult the deferred queue (`OPEN_DEFERRED_QUEUE`
// emptiness check, or a `drain_pending_windows` drain that would materialize
// the pending replacement first). A fix that instead relocates the
// exit-decision out of the arm entirely (e.g. deciding after the
// about_to_wait drain) removes the `event_loop.exit()` from the arm and
// passes vacuously — also correct.
#[test]
fn last_window_close_consults_deferred_open_queue_before_exit() {
    let src = app_rs_source();
    let loop_impl = app_loop_impl(&src);
    let window_event = slice_between(loop_impl, "fn window_event(", "fn about_to_wait(");
    let close_arm = strip_comment_lines(slice_between(
        window_event,
        "WindowEvent::CloseRequested",
        "WindowEvent::RedrawRequested",
    ));

    if let Some(exit_pos) = close_arm.find("event_loop.exit()") {
        let before_exit = &close_arm[..exit_pos];
        assert!(
            before_exit.contains("OPEN_DEFERRED_QUEUE")
                // The queue is read through a non-generic fn (the handler is
                // generic, so a hot patch compiles it into the app crate).
                || before_exit.contains("app_content_open_pending()")
                || before_exit.contains("drain_pending_windows"),
            "DESIRED CONTRACT (deficiency ledger #6): closing the last window \
             must NOT exit the app while OPEN_DEFERRED_QUEUE holds a same-burst \
             deferred `WindowHandle::open` — the replacement window must \
             materialize, not flash and die. Today the CloseRequested arm \
             (comment lines stripped) reaches `event_loop.exit()` on empty \
             `owned_windows` without any deferred-queue consultation before \
             it. FIX SHAPE: gate the exit on the queue too (e.g. \
             `owned_windows.is_empty() && OPEN_DEFERRED_QUEUE.with(|q| \
             q.borrow().is_empty())`), or drain the pending windows first \
             (drain_pending_windows) and re-check, or move the exit decision \
             to the post-drain point in about_to_wait. Merely TOUCHING the \
             queue (a no-op borrow, a `let _ =`) without gating the exit \
             decision on its emptiness is a band-aid, not a fix."
        );
    }
    // No `event_loop.exit()` left in the arm = the exit decision was
    // relocated behind the drain seam; that shape satisfies the contract.
}

// ─────────────────────────────────────────────────────────────────────────
// Ledger #7 — initial-window creation failure exits 0
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(ledger #7): the initial-creation error arm in `resumed`
// (app.rs:843-846) only does `log::error!` + `event_loop.exit()`; `run_app`
// (app.rs:1345) maps ONLY winit's `EventLoopError` to `Err` and then returns
// `Ok(())`. Net: a process whose one-and-only window failed to materialize
// (reachable with a malformed `WindowChrome::Custom` initial config, refused
// by `validate_chrome`) reports SUCCESS — exit code 0, `run_app` = `Ok(())`.
//
// The witness asserts the two halves of the structure any real fix creates,
// comments stripped:
//   (a) the `Err` arm in `resumed` does more than log + exit — it must stash
//       or propagate the typed creation error (e.g. `self.startup_error =
//       Some(e)` on the handler, or an equivalent recording structure);
//   (b) `run_app`, after the event loop returns and before its final
//       `Ok(())`, consults that recorded state and can return `Err` (e.g.
//       `if let Some(e) = handler.startup_error.take() { return Err(e); }`).
#[test]
fn initial_window_creation_failure_propagates_err_from_run_app() {
    let src = app_rs_source();

    // ---- (a) the resumed Err arm records the typed error -----------------
    let loop_impl = app_loop_impl(&src);
    let resumed = strip_comment_lines(slice_between(loop_impl, "fn resumed(", "fn window_event("));
    if let Some(err_arm_start) = resumed.rfind("Err(") {
        let err_arm = &resumed[err_arm_start..];
        let has_recording_statement = err_arm.lines().any(|l| {
            let t = l.trim();
            !(t.is_empty()
                || t == "}"
                || t == "{"
                || t == "};"
                || t == "});"
                || t == ");"
                || t.starts_with("Err(")
                || t.starts_with('"')
                || t.contains("log::")
                || t.contains("event_loop.exit()"))
        });
        assert!(
            has_recording_statement,
            "DESIRED CONTRACT (deficiency ledger #7, producer half): when the \
             INITIAL window fails to materialize, `resumed`'s error arm must \
             record/propagate the typed `PlatformError` — not just \
             `log::error!` + `event_loop.exit()` as it does today. A process \
             that never created its one window must not be able to exit 0. \
             FIX SHAPE: stash the error on the handler (e.g. \
             `self.startup_error = Some(e);`) — or an equivalent recording \
             structure — BEFORE exiting the loop, so `run_app` can surface it \
             as `Err`. (Comment lines are stripped before this check; a \
             comment cannot satisfy it.)"
        );
    }
    // (No `Err(` in resumed at all = the creation result was restructured
    // into a non-match recording shape; half (b) below still binds.)

    // ---- (b) run_app consults the recorded error before returning Ok -----
    let run_app_fn = slice_between(&src, "pub fn run_app", "#[cfg(test)]");
    // Slice strictly AFTER the loop-invocation marker (the marker text itself
    // contains "handler", which must not self-satisfy the check below), up to
    // the fn's closing brace at column 0.
    let call_marker = ".run_app(&mut handler)";
    let call_pos = run_app_fn.find(call_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {call_marker:?} not found inside `pub fn run_app` \
             — the event-loop invocation was renamed/restructured. Re-anchor \
             this SPEC-RED witness (deficiency ledger #7) to the new shape; do \
             not delete it."
        )
    });
    let after_call = &run_app_fn[call_pos + call_marker.len()..];
    let tail = strip_comment_lines(match after_call.find("\n}") {
        Some(end) => &after_call[..end],
        None => after_call,
    });
    assert!(
        tail.contains("handler") || tail.contains("Err("),
        "DESIRED CONTRACT (deficiency ledger #7, consumer half): `run_app` \
         must map an initial-window-creation failure to `Err(PlatformError)` \
         — today only winit's `EventLoopError` maps to `Err`, and the tail \
         after `event_loop.run_app(&mut handler)` returns `Ok(())` \
         unconditionally, so the failure exits 0. FIX SHAPE: after the loop \
         returns, consult the error recorded by `resumed` and return it, e.g. \
         `if let Some(e) = handler.startup_error.take() {{ return Err(e); }}` \
         before the final `Ok(())`. (Comment lines are stripped; the consult \
         must be live code on the return path, not a decorative mention.)"
    );
}
