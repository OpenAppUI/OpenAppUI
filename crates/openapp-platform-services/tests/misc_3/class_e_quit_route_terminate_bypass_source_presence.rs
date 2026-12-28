//! **CLASS E (lifecycle sweep) — QUIT concept: every OS quit-shaped route must
//! feed the ONE `MenuRole::Quit` / `request_quit` drain; the synthesized macOS
//! app-menu route does NOT.**
//!
//! # The class
//!
//! QUIT is one concept reached by N OS routes. The framework has exactly one
//! graceful-quit drain: a queued `MenuRole::Quit` is drained by
//! `WidgetApp::about_to_wait`, which consults the app's `on_before_quit` hook
//! and then calls `openapp_platform::request_quit()` (which runs per-window
//! teardown, returns from `run_app`, and lets the after-`run_app`
//! `run_quit_teardown` run). See the behavioural witness at
//! `openapp-widget/tests/seam_8/classE_quit_drain_runtime.rs` and the consumer
//! ledger G81 (CONSUMED) + G79 (the SIGABRT-on-non-graceful-quit class).
//!
//! # The instance this pins (G98)
//!
//! Under `MenuPolicy::Native`, `set_app_global_menu` ALWAYS prepends the
//! synthesized application menu (`build_app_menu_item`, the reserved bold
//! app-name slot AppKit requires). Its "Quit <App>" item (⌘Q) is hardwired to
//! the stock AppKit selector `sel!(terminate:)`
//! (`src/macos/menu.rs:256`) — an OS-level process termination that runs
//! NEITHER `on_before_quit` NOR `request_quit`'s graceful teardown. This is
//! UNCONDITIONAL: even an app that also supplies its own
//! `MenuItem::predefined(MenuRole::Quit)` (which routes correctly, see the
//! contrast witness below) still gets this second, drain-bypassing ⌘Q, and its
//! key-equivalent claims the shortcut.
//!
//! Consumer G81 status states this exactly: "The after-`run_app` teardown stays
//! as belt-and-braces and as the only cover for the macOS app-menu `terminate:`
//! the hook's own scope note excludes." `terminate:` is outside the pre-quit
//! flush that must run WITH THE WINDOW ALIVE.
//!
//! # RED means
//!
//! `synthesized_app_menu_quit_must_route_through_the_drain_not_terminate` is RED
//! at HEAD: the synthesized Quit item still uses `sel!(terminate:)` and does NOT
//! route through `dispatch_menu_role`, so ⌘Q under `Native` bypasses the
//! `on_before_quit` / `request_quit` drain. It GREENS only when
//! `build_app_menu_item`'s Quit is rebuilt to queue `MenuRole::Quit` through the
//! drain (the exact seam the `MenuItem::Predefined(Quit)` arm already uses,
//! `menu.rs:507`) — the general fix. G98 is being fixed on a parallel branch;
//! this structural witness stays as the anchor.
//!
//! # Why source-presence (AP#15), not a live NSMenu pop
//!
//! Exercising ⌘Q end-to-end needs the AppKit main thread + a live NSMenu
//! tracking loop; `MainThreadMarker::new()` returns `None` on libtest worker
//! threads (the sibling `seam_p4_8_fix2_nsnapp_mainmenu_introspection` is the
//! `#[ignore]`'d manual desktop test). The load-bearing routing fact is read
//! from the production source on every OS. What remains untestable headlessly:
//! an actual ⌘Q keystroke firing `terminate:` — an AppKit-level smoke on a real
//! bundle (observe a pre-quit-flush sidecar is NOT written on ⌘Q, exactly the
//! G61/G79 sidecar-probe shape) is the only thing that proves the live miss.
//!
//! Dependency-free (std-only), ungated — reads the source on every OS. DO NOT
//! `#[ignore]`.

use std::fs;
use std::path::{Path, PathBuf};

/// Read a `src/`-relative file of THIS crate (openapp-platform-services).
fn ps_src(rel: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Read a `src/`-relative file of the SIBLING `openapp-platform` crate. The OS
/// quit-shaped routes (`applicationShouldTerminate:`, Dock▸Quit, logout) are
/// delegate-level concerns owned by `openapp-platform/src/app.rs`; a moved file
/// panics loudly.
fn platform_src(rel: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-platform/src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "../openapp-platform/src/{rel} must be readable at {}: {e}",
            path.display()
        )
    })
}

/// Drop line-comment lines so PROSE cannot green a code-structure assertion.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Extract the body of `fn <name>` up to the start of the next top-level `fn `
/// at the same-or-lesser indent — enough to scope an assertion to one function.
fn fn_body(code: &str, name: &str) -> String {
    let needle = format!("fn {name}");
    let start = code
        .find(&needle)
        .unwrap_or_else(|| panic!("fn {name} not found (moved/renamed?)"));
    let after = &code[start + needle.len()..];
    // End at the next `\n    fn ` / `\n fn ` / `\nfn ` (a sibling item).
    let end_rel = after
        .match_indices("fn ")
        .map(|(i, _)| i)
        .find(|&i| {
            // preceded by a newline + only whitespace
            let pre = &after[..i];
            pre.rfind('\n')
                .map(|nl| after[nl + 1..i].chars().all(|c| c == ' ' || c == '\t'))
                .unwrap_or(false)
        })
        .unwrap_or(after.len());
    after[..end_rel].to_string()
}

// ═════════════════════════════════════════════════════════════════════════
// RED — G98: the synthesized app-menu Quit bypasses the graceful-quit drain.
// ═════════════════════════════════════════════════════════════════════════

/// The synthesized application menu's Quit item must route through the ONE
/// graceful-quit drain (`dispatch_menu_role(MenuRole::Quit)`), NOT the stock
/// `sel!(terminate:)` — otherwise ⌘Q under `MenuPolicy::Native` skips
/// `on_before_quit` (no window-alive flush/prompt) and `request_quit`'s
/// teardown (the G79 SIGABRT / stale-recovery-sidecar class).
///
/// RED at HEAD: `build_app_menu_item` emits `sel!(terminate:)` for Quit and
/// contains no `dispatch_menu_role`. GREEN only when the item is rebuilt onto
/// the drain seam.
#[test]
fn synthesized_app_menu_quit_must_route_through_the_drain_not_terminate() {
    // The application menu's rows are specs (`menu_spec::app_menu_specs`): Quit
    // is the predefined `Quit` role's row, whose action the ONE realizer queues
    // through `dispatch_menu_role` (the realizer half is pinned below).
    let code = strip_comment_lines(&ps_src("menu_spec.rs"));
    let body = fn_body(&code, "app_menu_specs");
    let realizer = strip_comment_lines(&ps_src("macos/menu_realize.rs"));

    // Fixture guard on a STABLE anchor: the synthesized Quit item is built here
    // (the fn was found, so the shape this witness pins still exists) and it
    // still names the Quit role. The retired anchor `terminate:` is the very
    // string the fix removes — pinning it made the witness self-contradictory
    // (RED before AND after the fix; council BLOCK on the lifecycle fix wave).
    assert!(
        !body.trim().is_empty() && body.contains("Quit"),
        "fixture guard: app_menu_specs is expected to build the Quit item \
         (the code shape this witness pins moved — re-derive)."
    );

    // The invariant: the synthesized Quit must feed the graceful-quit drain.
    assert!(
        body.contains("predefined_spec(MenuRole::Quit)")
            && !body.contains("terminate:")
            && !code.contains("terminate:")
            && realizer.contains("NativeAction::Role(role)")
            && realizer.contains("dispatch_menu_role(role)")
            && !realizer.contains("terminate:"),
        "CLASS E / G98: the synthesized macOS app-menu Quit item is hardwired to \
         `sel!(terminate:)` in build_app_menu_item (src/macos/menu.rs:256), so ⌘Q \
         under MenuPolicy::Native is an OS-level process termination that runs \
         NEITHER on_before_quit (the window-alive flush/veto, G81) NOR \
         request_quit()'s graceful teardown (the G79 SIGABRT / stale-sidecar \
         class). Every quit-shaped route must feed the ONE MenuRole::Quit drain: \
         this item must queue `dispatch_menu_role(MenuRole::Quit)` exactly as the \
         MenuItem::Predefined(Quit) arm already does (menu.rs:507), not terminate:."
    );
}

/// CONTRAST (band-aid-immunity + fix-target proof): the developer-supplied
/// `MenuItem::Predefined(MenuRole::Quit)` arm DOES route through the drain. This
/// is the seam the synthesized item must be rebuilt onto — proving the fix has a
/// precedent in the same file, and that G98 is specific to the SYNTHESIZED item.
#[test]
fn custom_predefined_quit_item_correctly_routes_through_the_drain() {
    // Every native row realizes through `macos/menu_realize.rs`, whose Role arm
    // queues the role (Quit included — `menu_spec::predefined_spec`).
    let code = strip_comment_lines(&ps_src("macos/menu_realize.rs"));
    // The Predefined arm attaches `dispatch_menu_role(role)` for Quit + edit roles.
    assert!(
        code.contains("dispatch_menu_role(role)"),
        "the MenuItem::Predefined arm must queue the role through the drain via \
         `dispatch_menu_role(role)` (menu.rs:507) — this is the correct seam and \
         the fix-target for the synthesized app-menu Quit. If this is RED the \
         whole menu-role routing regressed, not just G98."
    );
}

// ═════════════════════════════════════════════════════════════════════════
// RED — the OS-initiated quit routes (Dock▸Quit, logout/shutdown, Apple-Event
// 'quit') reach `terminate:` / `applicationShouldTerminate:` with NO delegate
// interception, so they bypass the drain exactly like the synthesized ⌘Q.
// ═════════════════════════════════════════════════════════════════════════

/// PREDICTED-HIGH-VALUE (owner): Dock▸Quit and OS logout/shutdown deliver
/// `terminate:` → `applicationShouldTerminate:` to the NSApp delegate. OpenApp
/// installs NO `applicationShouldTerminate:` override (winit owns the delegate
/// slot and does not consult app hooks), so these routes bypass `on_before_quit`
/// AND `request_quit`'s teardown — identical to G98's ⌘Q. A logout with a
/// one-second-old unflushed edit reads as an unclean shutdown to the next launch
/// (a false crash-recovery sidecar; consumer G79 §"Crash-recovery consequence").
///
/// RED at HEAD: `openapp-platform/src/app.rs` mentions `applicationShouldTerminate`
/// only in `request_quit`'s prose, never as an installed delegate method routing
/// the OS quit through the drain. GREEN only when a delegate method intercepts
/// `applicationShouldTerminate:` and routes it through `request_quit()` /
/// `on_before_quit` (or documents at the seam why it structurally cannot, e.g.
/// winit's delegate ownership — in which case an AppKit smoke is the only cover).
#[test]
fn os_quit_routes_must_be_intercepted_by_an_application_should_terminate_delegate() {
    let raw = platform_src("app.rs");
    let code = strip_comment_lines(&raw);

    // Prose in request_quit's rustdoc names the selector; code must INSTALL a
    // delegate method that routes it. The declare_class!'d selector method or a
    // `#[method(applicationShouldTerminate:)]` is what would appear in code.
    let installs_delegate = code.contains("applicationShouldTerminate")
        && (code.contains("#[method(applicationShouldTerminate")
            || code.contains("sel!(applicationShouldTerminate"));

    assert!(
        installs_delegate,
        "CLASS E (predicted-high-value): no `applicationShouldTerminate:` delegate \
         method is installed in openapp-platform/src/app.rs — the token appears \
         only in request_quit()'s rustdoc prose. So Dock▸Quit, OS logout/shutdown, \
         and an Apple-Event 'quit' all reach AppKit `terminate:` with no \
         interception and bypass BOTH on_before_quit (window-alive flush) and \
         request_quit()'s graceful teardown, exactly like the synthesized ⌘Q \
         (G98). Every quit-shaped OS route must be routed through the ONE drain \
         (request_quit), or the seam must document why it cannot and an \
         AppKit-level smoke must cover it. What remains untestable headlessly: a \
         real logout/Dock-quit — only an AppKit smoke on a bundle can post it."
    );
}
