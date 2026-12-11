//! Unsafe tests T2 — the macOS notification AppKit sites, executed in a
//! BUNDLED process on the real main thread.
//!
//! # Why a bundled child
//!
//! UserNotifications refuses to run without an app bundle (w5-71: an unbundled
//! process aborts inside `currentNotificationCenter`). A test binary under
//! `target/*/deps` has none, so this binary relaunches ITSELF from a temporary
//! `OpenAppT2Smoke.app` (a copy of the executable plus an `Info.plist` with a
//! bundle identifier) and runs every leg in that child: `NSBundle.mainBundle`
//! then has an identifier, the center comes up, and the delegate installs. The
//! child also gets a temporary `HOME`. The parent deletes the bundle and exits
//! with the child's code.
//!
//! # The authorization boundary
//!
//! The bundle is never AUTHORIZED: granting notifications is the user's answer
//! to the system prompt, and `request_permission` would raise that prompt, so
//! this binary never calls it. Unauthorized, the center refuses every request
//! (`UNErrorDomain` 1, notifications not allowed) and ignores category
//! registration; the legs assert what an unauthorized bundle makes observable:
//! the installed delegate, the center's verdict on each posted request, the
//! delegate's response routing, and the delegate cleared on drop.
//!
//! # Legs (each a fn; `// TESTED-BY:` markers in the source name them)
//!
//! A panic inside the delegate callback aborts the process, so the response
//! legs run late:
//!
//! - [`the_first_post_installs_the_center_and_its_delegate`]
//! - [`the_built_request_carries_every_field`] — `post`'s request half through
//!   the `built_request_for_test` door: every content field, read back
//! - [`a_rejected_post_names_its_request`]
//! - [`the_delegate_routes_a_response_to_the_action_signal`] — the response is
//!   built through UserNotifications' own (private) factories
//!   `+[UNNotification notificationWithRequest:date:]` and
//!   `+[UNNotificationResponse responseWithNotification:actionIdentifier:]`; a
//!   missing selector fails the leg by name.
//! - [`a_response_without_user_info_routes_an_empty_map`]
//! - [`dropping_the_service_clears_its_delegate`]
//!
//! `harness = false` (the `[[test]]` stanza in this crate's `Cargo.toml`): the
//! services are built only on the real main thread, and UserNotifications
//! delivers on its run loop, which `pump` turns.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#[cfg(target_os = "macos")]
mod macos_only {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
    use objc2::{msg_send, msg_send_id, sel};
    use objc2_foundation::{NSArray, NSDictionary, NSString};
    use objc2_user_notifications::{
        UNMutableNotificationContent, UNNotification, UNNotificationRequest, UNNotificationTrigger,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };
    use openapp_platform_services::macos::notification::{
        built_request_for_test, BuiltCategoryReadback, BuiltRequestReadback,
        MacosNotificationService,
    };
    use openapp_platform_services::{
        Notification, NotificationAction, NotificationActionEvent, NotificationIcon,
        NotificationService, NotificationSound,
    };
    use openapp_signals::{SignalRuntime, SignalScope};
    use openapp_trace::{OwnedFieldValue, TestSubscriber};

    const CHILD: &str = "OPENAPP_T2_BUNDLED_CHILD";
    const BUNDLE_ID: &str = "com.openapp.tests.bundled-services-smoke";
    const DELEGATE_CLASS: &str = "OpenAppUNResponseDelegate";

    const INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.openapp.tests.bundled-services-smoke</string>
<key>CFBundleExecutable</key><string>OpenAppT2Smoke</string>
<key>CFBundleName</key><string>OpenAppT2Smoke</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
</dict></plist>"#;

    /// A 1×1 PNG: the notification icon the post leg attaches.
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    type Leg = Result<(), String>;

    /// Turn the main run loop for `d`, draining the main-thread queue and
    /// flushing signals each slice (the frame loop's order).
    fn pump(d: Duration) {
        let end = Instant::now() + d;
        while Instant::now() < end {
            // SAFETY: `+[NSRunLoop currentRunLoop]` / `+[NSDate
            // dateWithTimeIntervalSinceNow:]` / `-runUntilDate:` are documented
            // Foundation calls on the main thread; every object is a live retained
            // value for the duration of the call.
            unsafe {
                let rl: Retained<AnyObject> = msg_send_id![
                    AnyClass::get("NSRunLoop").expect("NSRunLoop"),
                    currentRunLoop
                ];
                let date: Retained<AnyObject> = msg_send_id![AnyClass::get("NSDate").expect("NSDate"), dateWithTimeIntervalSinceNow: 0.02f64];
                let _: () = msg_send![&rl, runUntilDate: &*date];
            }
            openapp_async::drain_main_thread_queue();
            SignalRuntime::flush();
        }
    }

    /// Pump until `done()` holds, at most `limit`.
    fn pump_until(limit: Duration, done: impl Fn() -> bool) -> bool {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if done() {
                return true;
            }
            pump(Duration::from_millis(50));
        }
        done()
    }

    fn center() -> Retained<UNUserNotificationCenter> {
        // SAFETY: the process-singleton accessor; this process is bundled.
        unsafe { UNUserNotificationCenter::currentNotificationCenter() }
    }

    /// The class name of the center's installed delegate, if any.
    fn delegate_class() -> Option<String> {
        // SAFETY: `delegate` is a documented property read on the singleton.
        let delegate = unsafe { center().delegate() }?;
        let object: *const AnyObject = Retained::as_ptr(&delegate).cast();
        // SAFETY: a protocol object IS an object; the pointer is live while
        // `delegate` (a `Retained`) is held.
        Some(unsafe { &*object }.class().name().to_owned())
    }

    // ── Notifications ────────────────────────────────────────────────────

    /// `Live::install` (center, `setDelegate:`, `ResponseDelegate::new`): the
    /// first post brings the center up with OUR delegate installed.
    fn the_first_post_installs_the_center_and_its_delegate(svc: &MacosNotificationService) -> Leg {
        svc.post(Notification::new("T2 install"))
            .map_err(|e| format!("first post failed: {e:?}"))?;
        match delegate_class() {
            Some(class) if class == DELEGATE_CLASS => Ok(()),
            other => Err(format!(
                "the center's delegate after the first post is {other:?}, not {DELEGATE_CLASS}"
            )),
        }
    }

    /// The request half of `post` (`build_request`, via its test door): every
    /// field of the notification lands on the `UNNotificationRequest` the center
    /// would get — title, body, sound (default and named), the icon attachment,
    /// user info, the category id, and the three admitted actions; a bare
    /// notification carries none of the optional ones, and actions without a
    /// category get the request id as their category.
    fn the_built_request_carries_every_field() -> Leg {
        let full = built_request_for_test(
            &Notification::new("T2 built")
                .with_body("every field")
                .with_sound(NotificationSound::Named("Ping".into()))
                .with_icon(NotificationIcon::Bytes(PNG_1X1.to_vec()))
                .with_user_info("k", "v")
                .with_category("t2.category")
                .with_action(NotificationAction::new("a1", "First"))
                .with_action(NotificationAction::new("a2", "Second"))
                .with_action(NotificationAction::new("a3", "Third")),
            "t2.built",
        );
        let actions: Vec<(String, String)> = [("a1", "First"), ("a2", "Second"), ("a3", "Third")]
            .map(|(i, t)| (i.into(), t.into()))
            .into();
        let want = BuiltRequestReadback {
            identifier: "t2.built".into(),
            title: "T2 built".into(),
            body: Some("every field".into()),
            has_sound: true,
            attachment_identifiers: full.attachment_identifiers.clone(),
            user_info: Some([("k".to_owned(), "v".to_owned())].into()),
            category_identifier: Some("t2.category".into()),
            category: Some(BuiltCategoryReadback {
                registered_id: "t2.category".into(),
                identifier: "t2.category".into(),
                actions,
            }),
        };
        if full != want {
            return Err(format!("full request {full:?}, want {want:?}"));
        }
        if full.attachment_identifiers.len() != 1 {
            return Err(format!(
                "the icon gave attachments {:?}, want exactly one",
                full.attachment_identifiers
            ));
        }

        let bare = built_request_for_test(
            &Notification::new("bare").with_sound(NotificationSound::None),
            "t2.bare",
        );
        // Unset optional properties: nil or empty, either way nothing.
        let unset = |v: &Option<String>| v.as_deref().unwrap_or("").is_empty();
        if bare.identifier != "t2.bare"
            || bare.title != "bare"
            || !unset(&bare.body)
            || bare.has_sound
            || !bare.attachment_identifiers.is_empty()
            || !bare.user_info.as_ref().is_none_or(HashMap::is_empty)
            || !unset(&bare.category_identifier)
            || bare.category.is_some()
        {
            return Err(format!(
                "bare request {bare:?}, want title `bare` and nothing else"
            ));
        }

        let uncategorized = built_request_for_test(
            &Notification::new("default sound")
                .with_sound(NotificationSound::Default)
                .with_action(NotificationAction::new("only", "Only")),
            "t2.uncategorized",
        );
        let want_category = Some(BuiltCategoryReadback {
            registered_id: "t2.uncategorized".into(),
            identifier: "t2.uncategorized".into(),
            actions: vec![("only".to_owned(), "Only".to_owned())],
        });
        if !uncategorized.has_sound
            || uncategorized.category_identifier.as_deref() != Some("t2.uncategorized")
            || uncategorized.category != want_category
        {
            return Err(format!(
                "default-sound + uncategorized actions: {uncategorized:?}, want a sound and category t2.uncategorized"
            ));
        }
        Ok(())
    }

    /// `post` builds the content (title, body, sound, icon attachment, user
    /// info, actions + category, request) and submits it. The center's verdict
    /// on THAT request is observable: unauthorized, a `notification::post_rejected`
    /// event names the request id; authorized, the request is delivered.
    fn a_rejected_post_names_its_request(svc: &MacosNotificationService) -> Leg {
        let installed = TestSubscriber::install();
        let id = svc
            .post(
                Notification::new("T2 post")
                    .with_body("every content field")
                    .with_sound(NotificationSound::Named("Ping".into()))
                    .with_icon(NotificationIcon::Bytes(PNG_1X1.to_vec()))
                    .with_user_info("k", "v")
                    .with_category("t2.category")
                    .with_action(NotificationAction::new("a1", "First"))
                    .with_action(NotificationAction::new("a2", "Second")),
            )
            .map_err(|e| format!("post failed: {e:?}"))?;
        let rejected = || {
            !installed
                .subscriber()
                .find(
                    "notification::post_rejected",
                    &[("id", OwnedFieldValue::Str(id.as_str().to_owned()))],
                )
                .is_empty()
        };
        let delivered = Rc::new(Cell::new(false));
        let probe = {
            let delivered = delivered.clone();
            let want = id.as_str().to_owned();
            RcBlock::new(move |list: NonNull<NSArray<UNNotification>>| {
                // SAFETY: the center hands the block a live array for the call.
                let list = unsafe { list.as_ref() };
                // SAFETY: `request` / `identifier` are documented property reads.
                let hit = list
                    .iter()
                    .any(|n| unsafe { n.request().identifier() }.to_string() == want);
                delivered.set(hit);
            })
        };
        let settled = pump_until(Duration::from_secs(5), || {
            // SAFETY: documented center query with a live block.
            unsafe { center().getDeliveredNotificationsWithCompletionHandler(&probe) };
            rejected() || delivered.get()
        });
        if settled {
            Ok(())
        } else {
            Err(format!(
                "no verdict on request {id:?} within 5 s: no notification::post_rejected event names it \
                 and it was not delivered (notification events: {:?})",
                installed
                    .subscriber()
                    .records()
                    .iter()
                    .filter(|r| r.name.starts_with("notification::"))
                    .map(|r| r.name.clone())
                    .collect::<Vec<_>>()
            ))
        }
    }

    /// Hand the installed delegate's `userNotificationCenter:
    /// didReceiveNotificationResponse:withCompletionHandler:` a response with
    /// `action_id` to request `request_id` whose content carries `user_info`
    /// (set as `post` sets it: only when non-empty), as UserNotifications calls
    /// it. Errs when the completion block did not run; else the action signal.
    fn respond(
        svc: &MacosNotificationService,
        request_id: &str,
        action_id: &str,
        user_info: &[(&str, &str)],
    ) -> Result<Option<NotificationActionEvent>, String> {
        let note_class = AnyClass::get("UNNotification").ok_or("no UNNotification class")?;
        let response_class =
            AnyClass::get("UNNotificationResponse").ok_or("no UNNotificationResponse class")?;
        // SAFETY: `respondsToSelector:` is NSObject introspection on live classes.
        let factories = unsafe {
            let a: bool =
                msg_send![note_class, respondsToSelector: sel!(notificationWithRequest:date:)];
            let b: bool = msg_send![response_class, respondsToSelector: sel!(responseWithNotification:actionIdentifier:)];
            a && b
        };
        if !factories {
            return Err("UserNotifications no longer answers +notificationWithRequest:date: / \
                        +responseWithNotification:actionIdentifier: — rebuild the response another way"
                .into());
        }
        // SAFETY: documented UserNotifications factories and setters on live
        // objects; the private factories were verified above; every argument is a
        // live retained object for the duration of its call.
        let response: Retained<AnyObject> = unsafe {
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str("T2 response"));
            // As `post` builds it: `setUserInfo:` only for a non-empty map.
            if !user_info.is_empty() {
                let keys: Vec<Retained<NSString>> = user_info
                    .iter()
                    .map(|(k, _)| NSString::from_str(k))
                    .collect();
                let values: Vec<Retained<NSString>> = user_info
                    .iter()
                    .map(|(_, v)| NSString::from_str(v))
                    .collect();
                let key_refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
                let info: Retained<NSDictionary<NSString, NSString>> =
                    NSDictionary::from_id_slice(&key_refs, &values);
                let info: Retained<NSDictionary> = Retained::cast(info);
                content.setUserInfo(&info);
            }
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &NSString::from_str(request_id),
                &content,
                None::<&UNNotificationTrigger>,
            );
            let now: Retained<AnyObject> =
                msg_send_id![AnyClass::get("NSDate").expect("NSDate"), date];
            let note: Retained<AnyObject> =
                msg_send_id![note_class, notificationWithRequest: &*request, date: &*now];
            msg_send_id![response_class, responseWithNotification: &*note, actionIdentifier: &*NSString::from_str(action_id)]
        };
        // SAFETY: documented property read on the singleton.
        let delegate: Retained<ProtocolObject<dyn UNUserNotificationCenterDelegate>> =
            unsafe { center().delegate() }.ok_or("no delegate installed")?;
        let completed = Rc::new(Cell::new(false));
        let completion = {
            let completed = completed.clone();
            RcBlock::new(move || completed.set(true))
        };
        let signal = svc.action_signal();
        // SAFETY: the delegate's protocol method, called as UserNotifications
        // calls it: on the main thread, with the live center, a live response and
        // a live completion block.
        unsafe {
            let _: () = msg_send![
                &*delegate,
                userNotificationCenter: &*center(),
                didReceiveNotificationResponse: &*response,
                withCompletionHandler: &*completion
            ];
        }
        SignalRuntime::flush();
        if !completed.get() {
            return Err("the delegate did not run the completion block".into());
        }
        Ok(signal.peek())
    }

    /// The delegate's `userNotificationCenter:didReceiveNotificationResponse:
    /// withCompletionHandler:` body (`action_event_from_response`): a response
    /// to request `t2.response` with action `a1` and user info `{k: v}` reaches
    /// `action_signal()` as exactly that event, and the completion block runs.
    fn the_delegate_routes_a_response_to_the_action_signal(svc: &MacosNotificationService) -> Leg {
        let want_info: HashMap<String, String> = [("k".to_owned(), "v".to_owned())].into();
        match respond(svc, "t2.response", "a1", &[("k", "v")])? {
            Some(event)
                if event.id.as_str() == "t2.response"
                    && event.action_id == "a1"
                    && event.user_info == want_info =>
            {
                Ok(())
            }
            other => Err(format!("action_signal after the response is {other:?}")),
        }
    }

    /// A notification posted WITHOUT user info (`post` skips `setUserInfo:`,
    /// so the content's `userInfo` is nil): its response routes with an empty
    /// map. Runs after every leg but the drop — a panic inside the delegate
    /// callback aborts the process.
    fn a_response_without_user_info_routes_an_empty_map(svc: &MacosNotificationService) -> Leg {
        match respond(svc, "t2.no-info", "a2", &[])? {
            Some(event)
                if event.id.as_str() == "t2.no-info"
                    && event.action_id == "a2"
                    && event.user_info.is_empty() =>
            {
                Ok(())
            }
            other => Err(format!("action_signal after the response is {other:?}")),
        }
    }

    /// `Drop for MacosNotificationService`: the center's delegate is ours
    /// before, and cleared after.
    fn dropping_the_service_clears_its_delegate(svc: MacosNotificationService) -> Leg {
        if delegate_class().as_deref() != Some(DELEGATE_CLASS) {
            return Err(format!(
                "precondition: the delegate before drop is {:?}",
                delegate_class()
            ));
        }
        drop(svc);
        match delegate_class() {
            None => Ok(()),
            Some(class) => Err(format!("after drop the center still has delegate {class}")),
        }
    }

    fn check(failures: &mut Vec<String>, name: &str, leg: Leg) {
        match leg {
            Ok(()) => println!("PASS: {name}"),
            Err(why) => {
                println!("FAIL: {name} — {why}");
                failures.push(name.to_owned());
            }
        }
    }

    fn child() -> i32 {
        let mut failures = Vec::new();
        // The app runtime installs a spawner before any frame; without one the
        // main-thread queue has no proxy and `pump`'s drain panics.
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let scope = SignalScope::new();
        scope.run(|| {
            // SAFETY: documented property reads on the main bundle.
            let bundle = unsafe { objc2_foundation::NSBundle::mainBundle().bundleIdentifier() };
            if bundle.map(|b| b.to_string()).as_deref() != Some(BUNDLE_ID) {
                println!("FAIL: precondition — the child is not running from the test bundle");
                failures.push("precondition".to_owned());
                return;
            }
            let svc = MacosNotificationService::new().expect("main thread");
            check(
                &mut failures,
                "the_first_post_installs_the_center_and_its_delegate",
                the_first_post_installs_the_center_and_its_delegate(&svc),
            );
            check(
                &mut failures,
                "the_built_request_carries_every_field",
                the_built_request_carries_every_field(),
            );
            check(
                &mut failures,
                "a_rejected_post_names_its_request",
                a_rejected_post_names_its_request(&svc),
            );
            check(
                &mut failures,
                "the_delegate_routes_a_response_to_the_action_signal",
                the_delegate_routes_a_response_to_the_action_signal(&svc),
            );
            check(
                &mut failures,
                "a_response_without_user_info_routes_an_empty_map",
                a_response_without_user_info_routes_an_empty_map(&svc),
            );
            check(
                &mut failures,
                "dropping_the_service_clears_its_delegate",
                dropping_the_service_clears_its_delegate(svc),
            );
        });
        if failures.is_empty() {
            0
        } else {
            println!("{} leg(s) failed: {failures:?}", failures.len());
            1
        }
    }

    /// Relaunch this executable from a temporary `.app` and return its exit code.
    fn relaunch_bundled() -> i32 {
        let exe = std::env::current_exe().expect("current exe");
        let root = std::env::temp_dir().join(format!("openapp-t2-smoke-{}", std::process::id()));
        let app = root.join("OpenAppT2Smoke.app");
        let bin_dir = app.join("Contents/MacOS");
        let home = root.join("home");
        std::fs::create_dir_all(&bin_dir).expect("bundle dirs");
        std::fs::create_dir_all(&home).expect("temp HOME");
        std::fs::copy(&exe, bin_dir.join("OpenAppT2Smoke"))
            .expect("copy the executable into the bundle");
        std::fs::write(app.join("Contents/Info.plist"), INFO_PLIST).expect("Info.plist");
        let status = std::process::Command::new(bin_dir.join("OpenAppT2Smoke"))
            .env(CHILD, "1")
            .env("HOME", &home)
            .status()
            .expect("spawn the bundled child");
        let _ = std::fs::remove_dir_all(&root);
        status.code().unwrap_or(1)
    }

    pub(super) fn main() {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--list") {
            if !args.iter().any(|a| a == "--ignored") {
                println!("macos_bundled_services_smoke: test");
            }
            return;
        }
        let code = if std::env::var(CHILD).as_deref() == Ok("1") {
            child()
        } else {
            relaunch_bundled()
        };
        std::process::exit(code);
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    macos_only::main();
    #[cfg(not(target_os = "macos"))]
    eprintln!("SKIP: macos_bundled_services_smoke is a macOS-only main-thread binary; nothing to run here");
}
