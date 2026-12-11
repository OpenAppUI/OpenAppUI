//! `WindowHandle::open` holds a window's `app_id` to the portable app-id rule,
//! the one `WidgetApp::with_app_id` applies: a window and its app carry one
//! identity, so one rule decides what that identity may be.

use openapp_platform::identity::IdentityKind;
use openapp_platform::{PlatformError, WindowConfig, WindowHandle};

#[test]
fn open_refuses_an_app_id_that_is_not_one_portable_component() {
    for id in ["a/b", "a\\b", "com.example:notes", "..", "notes.", "nötes"] {
        let refusal = WindowHandle::open(WindowConfig::default().app_id(id)).err();
        assert!(
            matches!(
                refusal,
                Some(PlatformError::InvalidIdentity {
                    kind: IdentityKind::AppId,
                    ..
                })
            ),
            "app id {id:?} must be refused as an invalid app id before anything is queued, \
             got {refusal:?}"
        );
    }
}

#[test]
fn open_lets_a_portable_app_id_through_to_the_runtime_check() {
    // No runtime is bound on this thread, so a config that passes validation
    // is refused for that reason and no other.
    let refusal = WindowHandle::open(WindowConfig::default().app_id("com.example.Notes")).err();
    assert!(
        matches!(refusal, Some(PlatformError::RuntimeNotStarted { .. })),
        "a valid app id is not an identity error: {refusal:?}"
    );
}
