//! Pure svc-18 representation and activation witnesses, in existing misc_4.
use openapp_platform_services::notification::{toast_activation_for_test, toast_xml_for_test};
use openapp_platform_services::{
    Notification, NotificationAction, NotificationIcon, NotificationSound,
};

#[test]
fn absent_owner_dispatcher_prevents_registration_work_on_a_fresh_thread() {
    use openapp_platform_services::notification::toast_dispatch_for_test;
    std::thread::spawn(|| {
        assert!(!openapp_async::spawner_installed());
        let owner = std::thread::current().id();
        assert!(toast_dispatch_for_test(
            owner,
            owner,
            openapp_async::spawner_installed(),
            || panic!("native registration must not be entered")
        )
        .is_none());
    })
    .join()
    .unwrap();
}

#[test]
fn wrong_owner_is_rejected_and_ready_owner_can_register() {
    use openapp_platform_services::notification::toast_dispatch_for_test;
    let owner = std::thread::current().id();
    let other = std::thread::spawn(|| std::thread::current().id())
        .join()
        .unwrap();
    assert!(toast_dispatch_for_test(owner, other, true, || panic!(
        "wrong thread must not register"
    ))
    .is_none());
    let called = std::cell::Cell::new(0);
    assert_eq!(
        toast_dispatch_for_test(owner, owner, true, || {
            called.set(1);
            42
        }),
        Some(42)
    );
    assert_eq!(called.get(), 1);
}

#[test]
fn callback_boundary_contains_registration_dispatch_panics_and_allows_success() {
    use openapp_platform_services::notification::toast_callback_boundary_for_test;
    assert!(!toast_callback_boundary_for_test(|| panic!(
        "injected missing proxy or custom waker panic"
    )));
    let completed = std::cell::Cell::new(false);
    assert!(toast_callback_boundary_for_test(|| completed.set(true)));
    assert!(completed.get());
}

#[cfg(windows)]
#[test]
fn bare_windows_service_rich_post_refuses_without_spawner_or_native_identity_query() {
    use openapp_platform_services::windows::notification::{
        toast_native_post_entries_for_test, WindowsNotificationService,
    };
    use openapp_platform_services::NotificationService;
    const CHILD: &str = "OPENAPP_TEST_TOAST_BARE_SERVICE_CHILD_V3";
    if std::env::var_os(CHILD).as_deref() == Some(std::ffi::OsStr::new("owned-single-case")) {
        // Exact single-case child gives Signals its own process-global affinity;
        // no second reactive thread is created inside the ordinary misc4 family.
        assert!(!openapp_async::spawner_installed());
        let before = toast_native_post_entries_for_test();
        let service = WindowsNotificationService::new();
        let request = Notification::new("task-owned bare service")
            .with_action(NotificationAction::new("open", "Open"));
        let result = service.post(request);
        assert!(matches!(
            result,
            Err(openapp_platform::PlatformError::Unsupported { .. })
        ));
        assert!(service.action_signal().get().is_none());
        assert_eq!(
            toast_native_post_entries_for_test(),
            before,
            "actual rich post must stop before the native query/registration path"
        );
        println!("OWNED_BARE_SERVICE_GUARD_V3_PASS");
        return;
    }
    use std::os::windows::process::CommandExt;
    let executable = std::env::current_exe().expect("existing misc4 test executable");
    let mut child = std::process::Command::new(executable)
        .args(["--exact", "seam_windows_toast_policy::bare_windows_service_rich_post_refuses_without_spawner_or_native_identity_query",
            "--nocapture", "--test-threads=1"])
        .env(CHILD, "owned-single-case")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW: hidden owned helper only.
        .spawn().expect("owned exact-case subprocess");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            other => {
                // Only the Popen/Child created here is terminated and reaped.
                let _ = child.kill();
                let _ = child.wait();
                panic!("owned bare-service child timeout/poll failure: {other:?}");
            }
        }
    }
    let output = child.wait_with_output().expect("owned child reaped");
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("OWNED_BARE_SERVICE_GUARD_V3_PASS"),
        "exact case must execute rather than selecting zero tests"
    );
}

#[test]
fn toast_xml_escapes_unicode_and_actions_without_embedding_untrusted_metadata() {
    let request = Notification::new("Title <&> 空 🦀")
        .with_body("Body \"quoted\" 'value'")
        .with_action(NotificationAction::new("open<&", "Open <&\""))
        .with_sound(NotificationSound::None)
        .with_user_info("secret", "must stay in owner ledger");
    let xml = toast_xml_for_test(&request, 7).unwrap();
    assert!(xml.contains("Title &lt;&amp;&gt; 空 🦀"));
    assert!(xml.contains("Body &quot;quoted&quot; &apos;value&apos;"));
    assert!(xml.contains("content=\"Open &lt;&amp;&quot;\""));
    assert!(xml.contains("arguments=\"openapp:7:0\" activationType=\"foreground\""));
    assert!(xml.contains("<audio silent=\"true\"/>"));
    assert!(!xml.contains("must stay") && !xml.contains("secret") && !xml.contains("open<&"));
}

#[test]
fn xml_rejects_invalid_text_duplicate_buttons_and_unrepresented_rich_fields() {
    for request in [
        Notification::new("bad\0text"),
        Notification::new("bad\u{000b}text"),
        Notification::new("icon").with_icon(NotificationIcon::SystemTemplate("unknown".into())),
        Notification::new("category").with_category("category"),
        Notification::new("sound").with_sound(NotificationSound::Named("custom".into())),
        Notification::new("duplicate")
            .with_action(NotificationAction::new("same", "one"))
            .with_action(NotificationAction::new("same", "two")),
    ] {
        assert!(toast_xml_for_test(&request, 7).is_err());
    }
    let mut request = Notification::new("many");
    for index in 0..6 {
        request = request.with_action(NotificationAction::new(index.to_string(), "button"));
    }
    assert!(toast_xml_for_test(&request, 7).is_err());
    assert!(toast_xml_for_test(&Notification::new("x".repeat(16385)), 7).is_err());
}

#[test]
fn activation_uses_exact_owned_token_index_action_and_trusted_user_info() {
    let request = Notification::new("title")
        .with_action(NotificationAction::new("first", "one"))
        .with_action(NotificationAction::new("second", "two"))
        .with_user_info("document", "owned-document");
    let event = toast_activation_for_test(&request, 9, "openapp:9:1").unwrap();
    assert_eq!(event.id.as_str(), "owned-test-toast");
    assert_eq!(event.action_id, "second");
    assert_eq!(event.user_info.get("document").unwrap(), "owned-document");
    for arguments in [
        "openapp:8:1",
        "openapp:9:99",
        "openapp:9:01",
        "openapp:9:-1",
        "openapp:9:body",
        "openapp:9:1&document=forged",
        "openapp:9:+1",
    ] {
        assert!(
            toast_activation_for_test(&request, 9, arguments).is_none(),
            "{arguments}"
        );
    }
}

#[test]
fn production_action_ledger_rejects_cancelled_unknown_duplicate_and_cross_owner_ids() {
    use openapp_platform_services::notification::ToastActionLedgerForTest;
    use openapp_platform_services::NotificationId;
    let request = Notification::new("title").with_action(NotificationAction::new("open", "Open"));
    let mut first = ToastActionLedgerForTest::default();
    let mut second = ToastActionLedgerForTest::default();
    let id = NotificationId::new("first");
    first.insert(9, id.clone(), &request);
    second.cancel(&id);
    assert!(second.activate(9, "openapp:9:0").is_none());
    assert!(first.activate(9, "openapp:8:0").is_none());
    assert!(first.activate(9, "openapp:9:99").is_none());
    assert!(first.activate(9, "openapp:9:0").is_some());
    assert!(first.activate(9, "openapp:9:0").is_none());
    first.insert(10, id.clone(), &request);
    first.cancel(&id);
    assert!(first.activate(10, "openapp:10:0").is_none());
}
