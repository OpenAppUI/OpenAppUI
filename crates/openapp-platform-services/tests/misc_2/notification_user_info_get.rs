//! A notification action's `user_info` is untrusted input (SECURITY §7.2): the
//! user can click a notification an older version of the app posted, with a
//! schema the current code does not expect. `NotificationActionEvent::
//! user_info_get::<T>(key)` reads one value as `T` and reports a missing key
//! or an unparsable value as a typed `NotificationParseError` instead of
//! leaving each handler to `unwrap` a `parse()`.

use std::collections::HashMap;

use openapp_platform_services::{NotificationActionEvent, NotificationId, NotificationParseError};

fn clicked() -> NotificationActionEvent {
    NotificationActionEvent::new(
        NotificationId::new("ticket-reminder"),
        "open",
        HashMap::from([
            ("ticket".to_owned(), "42".to_owned()),
            ("name".to_owned(), "forty-two".to_owned()),
        ]),
    )
}

#[test]
fn a_present_value_parses_as_the_requested_type() {
    assert_eq!(clicked().user_info_get::<u32>("ticket"), Ok(42));
    assert_eq!(
        clicked().user_info_get::<String>("name"),
        Ok("forty-two".to_owned())
    );
}

#[test]
fn a_missing_key_is_missing() {
    assert_eq!(
        clicked().user_info_get::<u32>("customer"),
        Err(NotificationParseError::Missing {
            key: "customer".to_owned()
        })
    );
}

#[test]
fn a_non_numeric_value_is_invalid_with_its_key_and_value() {
    let reason = "forty-two".parse::<u32>().unwrap_err().to_string();
    assert_eq!(
        clicked().user_info_get::<u32>("name"),
        Err(NotificationParseError::Invalid {
            key: "name".to_owned(),
            value: "forty-two".to_owned(),
            reason,
        })
    );
}

#[test]
fn the_error_text_names_the_key() {
    let missing = clicked().user_info_get::<u32>("customer").unwrap_err();
    assert!(missing.to_string().contains("customer"), "{missing}");
    let invalid = clicked().user_info_get::<u32>("name").unwrap_err();
    let text = invalid.to_string();
    assert!(
        text.contains("name") && text.contains("forty-two"),
        "{text}"
    );
    let source: &dyn std::error::Error = &invalid;
    assert!(source.source().is_none());
}

/// The error type reaches app code through the umbrella, beside the event.
#[test]
fn the_umbrella_exports_the_parse_error_beside_the_event() {
    let baseline = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt"),
    )
    .expect("api/openapp.txt");
    for line in [
        "openapp::NotificationParseError: enum",
        "openapp::NotificationActionEvent::user_info_get: fn",
    ] {
        assert!(
            baseline.lines().any(|l| l.starts_with(line)),
            "api/openapp.txt has no line starting with {line:?}"
        );
    }
}
