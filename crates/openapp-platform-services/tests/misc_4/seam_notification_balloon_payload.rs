//! svc-16 portable bounded payload contract, including explicit unsupported rich fields.
use openapp_platform_services::notification::windows_balloon_payload_for_test;
use openapp_platform_services::{
    Notification, NotificationAction, NotificationIcon, NotificationSound,
};
fn text(buffer: &[u16]) -> String {
    assert_eq!(buffer.last(), Some(&0));
    String::from_utf16(buffer.split(|unit| *unit == 0).next().unwrap()).unwrap()
}
#[test]
fn balloon_unicode_sound_and_title_only_have_positive_payloads() {
    let result = windows_balloon_payload_for_test(
        &Notification::new("Title 空 🦀")
            .with_body("Body 😀")
            .with_sound(NotificationSound::None),
    );
    assert!(result.is_ok());
    let (title, body, silent) = result.unwrap();
    assert_eq!(text(&title), "Title 空 🦀");
    assert_eq!(text(&body), "Body 😀");
    assert!(silent);
    let (title, body, silent) =
        windows_balloon_payload_for_test(&Notification::new("Title only")).unwrap();
    assert_eq!(text(&title), text(&body));
    assert!(!silent);
    let (_, body, _) =
        windows_balloon_payload_for_test(&Notification::new("").with_body("body only")).unwrap();
    assert_eq!(text(&body), "body only");
}
#[test]
fn balloon_bounds_never_split_surrogates_or_turn_empty_into_cancel() {
    let (title, body, _) = windows_balloon_payload_for_test(
        &Notification::new(format!("{}🦀later", "a".repeat(62)))
            .with_body(format!("{}😀later", "b".repeat(254))),
    )
    .unwrap();
    assert_eq!(title.len(), 64);
    assert_eq!(body.len(), 256);
    assert_eq!(text(&title), "a".repeat(62));
    assert_eq!(text(&body), "b".repeat(254));
    let (title, body, _) = windows_balloon_payload_for_test(
        &Notification::new("safe\0ignored").with_body("body\0ignored"),
    )
    .unwrap();
    assert_eq!(text(&title), "safe");
    assert_eq!(text(&body), "body");
    assert!(windows_balloon_payload_for_test(&Notification::new("")).is_err());
    assert!(
        windows_balloon_payload_for_test(&Notification::new("\0hidden").with_body("\0hidden"))
            .is_err()
    );
}
#[test]
fn balloon_rejects_rich_requests_instead_of_silently_discarding_them() {
    for request in [
        Notification::new("rich").with_action(NotificationAction::new("open", "Open")),
        Notification::new("rich").with_icon(NotificationIcon::Bytes(vec![1])),
        Notification::new("rich").with_sound(NotificationSound::Named("custom".into())),
        Notification::new("rich").with_category("group"),
        Notification::new("rich").with_user_info("key", "value"),
    ] {
        assert!(windows_balloon_payload_for_test(&request).is_err());
    }
}
