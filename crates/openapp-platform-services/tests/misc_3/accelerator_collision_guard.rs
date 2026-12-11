//! Card ACC — the action registry must not let a duplicate accelerator
//! bind SILENTLY.
//!
//! A chord runs the first eligible candidate of the shared resolver
//! (`resolve_shortcut`: menu rows, then window-owned actions, then
//! application actions, each in id order). So two DIFFERENT actions that
//! both claim ⌘S in the same routing scope are a latent bug: only the first
//! of the two in id order ever runs and the other is silently dropped — the
//! exact hazard the consumer (CoWriterOA) now works around by gating
//! uniqueness app-side.
//!
//! [`register_action`] flags that at registration time:
//!
//! - **debug** builds panic loudly (a `debug_assert`) — a same-scope,
//!   different-action, same-accelerator double-bind is a programming
//!   error;
//! - **release** builds emit a `action::register::accelerator_collision`
//!   trace and KEEP the registration (first-match routing preserved —
//!   never a silent drop).
//!
//! Re-registering the same action replaces it, and different receiving windows
//! may use the same chord. Mounted widget shortcuts follow the same rules as
//! application actions; no reserved namespace bypasses collision validation.
//!
//! Also confirms the lifecycle-sweep A6 note: `register_action` against
//! its eager `thread_local` map loses nothing when it is the FIRST
//! registry touch on a fresh thread (no "registry appears later" window).

#![forbid(unsafe_code)]

use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::{action, register_action, registered_actions, ActionDef, ActionId};

fn cmd(ch: &str) -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character(ch.into()))
}

/// A different action on the SAME accelerator in the SAME (global) scope
/// is a same-scope double-bind: debug builds must panic. RED at HEAD
/// (no guard → no panic → `should_panic` fails); GREEN once the guard
/// lands.
#[test]
#[should_panic(expected = "accelerator collision")]
fn duplicate_accelerator_different_action_same_scope_panics_in_debug() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    register_action(ActionDef::new("note.save", "Save").shortcut(cmd("s")));
    // Different id, same chord, same (None/global) scope → collision.
    register_action(ActionDef::new("note.export", "Export").shortcut(cmd("s")));
}

/// Re-registering the SAME action id is replace-by-id, NOT a collision —
/// it must never trip the guard. GREEN both at HEAD and after the fix.
#[test]
fn same_action_reregistered_on_same_chord_does_not_trip() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    register_action(ActionDef::new("note.save", "Save").shortcut(cmd("s")));
    // Same id again (a rebuild re-registers) — last-write-wins, no panic.
    register_action(ActionDef::new("note.save", "Save (v2)").shortcut(cmd("s")));
    let all = registered_actions();
    assert_eq!(
        all.len(),
        1,
        "replace-by-id must leave exactly one action; got {all:?}"
    );
    assert_eq!(
        action(&ActionId::from("note.save")).unwrap().title.peek(),
        "Save (v2)"
    );
}

/// Palette bindings with the same chord belong to distinct receiving windows.
#[test]
fn mounted_palette_instances_in_distinct_windows_do_not_trip() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    register_action(
        ActionDef::new("openapp.shortcut_palette.0", "Toggle Command Palette")
            .shortcut(cmd("k"))
            .owner_window(openapp_platform::WindowId::MAIN),
    );
    register_action(
        ActionDef::new("openapp.shortcut_palette.1", "Toggle Command Palette")
            .shortcut(cmd("k"))
            .owner_window(openapp_platform::WindowId::from_raw(
                std::num::NonZeroU64::new(2).unwrap(),
            )),
    );
    let all = registered_actions();
    assert_eq!(
        all.len(),
        2,
        "both per-instance palette bindings must register; got {all:?}"
    );
}

/// Application and window scopes are distinct; the resolver explains their
/// precedence instead of treating this as a same-scope registration collision.
#[test]
fn application_action_and_window_palette_can_share_a_chord() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    register_action(
        ActionDef::new("openapp.shortcut_palette.0", "Toggle Command Palette")
            .shortcut(cmd("k"))
            .owner_window(openapp_platform::WindowId::MAIN),
    );
    // A genuine app action on ⌘K: the palette binding becomes
    // window-scoped once mounted, so this is not a real routing clash.
    register_action(ActionDef::new("nav.next", "Next").shortcut(cmd("k")));
    assert!(action(&ActionId::from("nav.next")).is_some());
}

/// Distinct scopes (different `owner_window`) never collide: window A's
/// ⌘S and window B's ⌘S are two separate routing scopes.
#[test]
fn same_chord_in_different_window_scopes_does_not_trip() {
    use openapp_platform::WindowId;
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    let wa = WindowId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let wb = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
    register_action(
        ActionDef::new("a.save", "Save")
            .shortcut(cmd("s"))
            .owner_window(wa),
    );
    register_action(
        ActionDef::new("b.save", "Save")
            .shortcut(cmd("s"))
            .owner_window(wb),
    );
    let all = registered_actions();
    assert_eq!(
        all.len(),
        2,
        "distinct window scopes must both register; got {all:?}"
    );
}

/// The release-arm data + logging (pinned even in a debug test run):
/// registering a same-scope duplicate emits the
/// `action::register::accelerator_collision` trace BEFORE it trips.
/// Caught with `catch_unwind` so the debug panic does not fail the test;
/// the trace assertion is what proves the release arm logs. RED at HEAD
/// (no trace, and no panic — `catch_unwind` returns `Ok`); GREEN after.
#[test]
fn collision_is_logged_before_it_trips() {
    use openapp_trace::TestSubscriber;

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    let installed = TestSubscriber::install();

    register_action(ActionDef::new("note.save", "Save").shortcut(cmd("s")));

    // Silence the debug panic's default hook so the expected panic does
    // not spam the test log, then restore it.
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let tripped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        register_action(ActionDef::new("note.export", "Export").shortcut(cmd("s")));
    }))
    .is_err();
    std::panic::set_hook(prev_hook);

    let logged = installed
        .subscriber()
        .count_events_named("action::register::accelerator_collision");
    assert!(
        logged >= 1,
        "a same-scope accelerator collision must emit \
         action::register::accelerator_collision (the release arm's log); got {logged}"
    );
    // In a debug test build the guard also trips (release compiles the
    // assert out and keeps first-match). Pin the debug half here too.
    assert!(
        tripped,
        "debug builds must trip on a same-scope accelerator double-bind"
    );
}

/// Lifecycle-sweep A6: `register_action` writes an eager `thread_local`
/// map that exists for the whole thread — there is no "registry appears
/// later" window, so a build-time call as the FIRST registry touch on a
/// fresh thread loses nothing. Confirmed on a freshly spawned thread
/// (its `ACTIONS` thread-local is pristine): register-then-read
/// round-trips. GREEN at HEAD and after (it pins existing correctness).
#[test]
fn register_action_is_the_first_touch_on_a_fresh_thread_loses_nothing() {
    let ok = std::thread::spawn(|| {
        // First ever touch of ACTIONS on THIS thread is the register:
        register_action(ActionDef::new("boot.first", "Boot").shortcut(cmd("b")));
        action(&ActionId::from("boot.first")).is_some()
    })
    .join()
    .expect("thread panicked");
    assert!(
        ok,
        "a register_action that is the first registry touch on a fresh thread must persist \
         (eager thread_local map; nothing to vanish into — lifecycle-sweep A6)"
    );
}
