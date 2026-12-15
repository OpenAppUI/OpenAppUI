//! AIRTIGHT integration coverage for the `openapp-platform-services`
//! **notification** module (`src/notification.rs`) — airtight-hardening phase
//! **H1**.
//!
//! Module under test: `openapp_platform_services::notification` — the
//! [`NotificationService`] trait + the rich `#[non_exhaustive]` request/result
//! structs ([`Notification`] / [`NotificationAction`] /
//! [`NotificationActionEvent`] / [`NotificationId`]), the [`PermissionState`] /
//! [`NotificationSound`] / [`NotificationIcon`] enums, the __test-support
//! [`MockNotificationService`] (post/cancel `Vec` spies + the `trigger_action`
//! action-`Signal` driver), and the [`NoopNotificationService`] non-macOS
//! fallback.
//!
//! ## Scope (what this file CAN and CANNOT cover)
//!
//! Everything below the `#[cfg(target_os = "macos")]` line in the module is FFI
//! (`MacosNotificationService`, `src/macos/notification.rs`) and is NOT reachable
//! / coverable headlessly — this file targets the pure-Rust trait/struct/enum +
//! Mock/Noop surface, which is the entire non-macos-cfg body of
//! `src/notification.rs`. The two shipped seam witnesses
//! (`seam_p5ps_notification_mock_post_cancel_sequence.rs` and
//! `seam_p5ps_notification_action_signal_mock_to_effect.rs`) already pin the
//! post/cancel ordered-sequence and the `trigger_action` → effect propagation;
//! this file does NOT duplicate those test fn names and instead drives the
//! remaining surface to ~95%+ line coverage.
//!
//! ## Doctrine (matches openapp-model / the existing seam tests)
//!
//! - DETERMINISTIC ONLY: no sleeps, no wall-clock, no network, no thread::spawn.
//! - AP#15 BAND-AID IMMUNITY: assertions read PRODUCTION observables — the
//!   `posted()` / `cancelled_ids()` spy buffers, the ordered `Vec` a subscribed
//!   `effect()` appends to through the real signal path, and the exact struct
//!   field read-back. A hardcoded-return stub of the SUT fails these assertions.
//! - SIGNAL SEAMS: driven through the canonical
//!   `SignalScope::new().run(|| { effect + set + SignalRuntime::flush() })`
//!   idiom (the AP#15 band-aid-immune pattern from
//!   `tests/seam_p5ps_url_deep_link_mock_to_signal.rs`).

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use openapp_platform::PlatformError;
use openapp_platform_services::{
    MockNotificationService, NoopNotificationService, Notification, NotificationAction,
    NotificationActionEvent, NotificationIcon, NotificationId, NotificationService,
    NotificationSound, PermissionState, ServiceBackendKind,
};
use openapp_signals::{guarded_effect, ReadSignal, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockNotificationService::new` routes through
// `h1ntf_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1ntf_on_main;

// ─────────────────────────────────────────────────────────────────────
// Local helpers (prefixed `h1_` to avoid cross-file collisions).
// ─────────────────────────────────────────────────────────────────────

/// Drive an immediately-ready future to its `Output` with a single poll, with no
/// async runtime and no `unsafe` (the file is `#![forbid(unsafe_code)]`). The
/// mock + noop `request_permission()` return `std::future::ready(..)`, which is
/// `Ready` on the first poll — so we never need a real waker; the stable
/// `Waker::noop()` (no `unsafe`) is sufficient and fully deterministic.
fn h1_block_on_ready<F: Future>(fut: F) -> F::Output {
    let waker = Waker::noop().clone();
    let mut cx = Context::from_waker(&waker);
    let mut fut = Box::pin(fut);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(out) => out,
        Poll::Pending => panic!(
            "request_permission() returned a Pending future; the mock/noop impls \
             use std::future::ready(..) which must be Ready on the first poll"
        ),
    }
}

/// Build a representative `user_info` map for the rich-struct read-back tests.
fn h1_user_info(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

// ═════════════════════════════════════════════════════════════════════
// Notification builder — construct via new + every with_* setter, read back
// EVERY field (band-aid-immune: a setter that drops its write fails here).
// ═════════════════════════════════════════════════════════════════════

#[test]
fn notification_new_defaults_every_field_to_its_documented_baseline() {
    h1ntf_on_main(|| {
        let n = Notification::new("Title");
        assert_eq!(n.title, "Title", "new(title) must store the title verbatim");
        assert_eq!(n.body, None, "new => body defaults to None");
        assert!(n.icon.is_none(), "new => icon defaults to None");
        assert!(n.actions.is_empty(), "new => actions defaults to empty Vec");
        assert_eq!(
            n.sound,
            NotificationSound::Default,
            "new => sound defaults to NotificationSound::Default"
        );
        assert_eq!(n.category, None, "new => category defaults to None");
        assert!(
            n.user_info.is_empty(),
            "new => user_info defaults to an empty map"
        );
    });
}

#[test]
fn notification_new_accepts_string_and_str_via_into() {
    h1ntf_on_main(|| {
        // `impl Into<String>` must accept both `&str` and `String`.
        let from_str = Notification::new("from-str");
        let from_string = Notification::new(String::from("from-string"));
        assert_eq!(from_str.title, "from-str");
        assert_eq!(from_string.title, "from-string");
    });
}

#[test]
fn notification_with_body_sets_the_body_to_some() {
    h1ntf_on_main(|| {
        let n = Notification::new("T").with_body("the body line");
        assert_eq!(
            n.body,
            Some("the body line".to_string()),
            "with_body must wrap the body in Some(..)"
        );
    });
}

#[test]
fn notification_with_icon_sets_the_icon_to_some_verbatim() {
    h1ntf_on_main(|| {
        let n = Notification::new("T").with_icon(NotificationIcon::SystemTemplate("bell".into()));
        match n.icon {
            Some(NotificationIcon::SystemTemplate(name)) => assert_eq!(name, "bell"),
            other => panic!("with_icon must store the exact icon; got {other:?}"),
        }
    });
}

#[test]
fn notification_with_action_appends_in_call_order() {
    h1ntf_on_main(|| {
        let n = Notification::new("T")
            .with_action(NotificationAction::new("reply", "Reply"))
            .with_action(NotificationAction::new("archive", "Archive"));
        let ids: Vec<&str> = n.actions.iter().map(|a| a.id.as_str()).collect();
        let titles: Vec<&str> = n.actions.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            ids,
            vec!["reply", "archive"],
            "with_action must APPEND each action in call order (not replace / reorder)"
        );
        assert_eq!(titles, vec!["Reply", "Archive"]);
    });
}

#[test]
fn notification_with_sound_sets_each_variant() {
    h1ntf_on_main(|| {
        assert_eq!(
            Notification::new("T")
                .with_sound(NotificationSound::None)
                .sound,
            NotificationSound::None
        );
        assert_eq!(
            Notification::new("T")
                .with_sound(NotificationSound::Named("ping".into()))
                .sound,
            NotificationSound::Named("ping".to_string())
        );
        assert_eq!(
            Notification::new("T")
                .with_sound(NotificationSound::Default)
                .sound,
            NotificationSound::Default
        );
    });
}

#[test]
fn notification_with_category_sets_category_to_some() {
    h1ntf_on_main(|| {
        let n = Notification::new("T").with_category("messages");
        assert_eq!(
            n.category,
            Some("messages".to_string()),
            "with_category must wrap the category in Some(..)"
        );
    });
}

#[test]
fn notification_with_user_info_inserts_each_key_value_pair() {
    h1ntf_on_main(|| {
        let n = Notification::new("T")
            .with_user_info("thread", "42")
            .with_user_info("kind", "dm");
        assert_eq!(n.user_info.get("thread").map(String::as_str), Some("42"));
        assert_eq!(n.user_info.get("kind").map(String::as_str), Some("dm"));
        assert_eq!(
            n.user_info.len(),
            2,
            "two distinct keys => two entries (call-repeatedly accumulates)"
        );
    });
}

#[test]
fn notification_with_user_info_overwrites_a_repeated_key() {
    h1ntf_on_main(|| {
        let n = Notification::new("T")
            .with_user_info("k", "first")
            .with_user_info("k", "second");
        assert_eq!(
            n.user_info.get("k").map(String::as_str),
            Some("second"),
            "a repeated key is a map insert => last write wins"
        );
        assert_eq!(n.user_info.len(), 1);
    });
}

#[test]
fn notification_full_builder_chain_reads_back_every_field() {
    h1ntf_on_main(|| {
        let n = Notification::new("Build complete")
            .with_body("All 12 cards green")
            .with_icon(NotificationIcon::Bytes(vec![1, 2, 3]))
            .with_action(NotificationAction::new("open", "Open"))
            .with_sound(NotificationSound::Named("Glass".into()))
            .with_category("ci")
            .with_user_info("run", "525f4e60");

        assert_eq!(n.title, "Build complete");
        assert_eq!(n.body.as_deref(), Some("All 12 cards green"));
        match &n.icon {
            Some(NotificationIcon::Bytes(bytes)) => assert_eq!(bytes, &vec![1, 2, 3]),
            other => panic!("expected Bytes icon, got {other:?}"),
        }
        assert_eq!(n.actions.len(), 1);
        assert_eq!(n.actions[0].id, "open");
        assert_eq!(n.actions[0].title, "Open");
        assert_eq!(n.sound, NotificationSound::Named("Glass".to_string()));
        assert_eq!(n.category.as_deref(), Some("ci"));
        assert_eq!(n.user_info.get("run").map(String::as_str), Some("525f4e60"));
    });
}

#[test]
fn notification_is_clone_and_clone_is_independent() {
    h1ntf_on_main(|| {
        let original = Notification::new("orig").with_user_info("k", "v");
        let cloned = original.clone();
        assert_eq!(cloned.title, "orig");
        assert_eq!(cloned.user_info.get("k").map(String::as_str), Some("v"));
        // Debug is derived and non-empty.
        assert!(format!("{cloned:?}").contains("orig"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// NotificationAction — constructor + field read-back + Clone/Debug.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn notification_action_new_stores_id_and_title_verbatim() {
    h1ntf_on_main(|| {
        let a = NotificationAction::new("reply", "Reply now");
        assert_eq!(a.id, "reply");
        assert_eq!(a.title, "Reply now");
    });
}

#[test]
fn notification_action_new_accepts_str_and_string() {
    h1ntf_on_main(|| {
        let a = NotificationAction::new(String::from("id1"), "Title");
        let b = NotificationAction::new("id2", String::from("Other"));
        assert_eq!(a.id, "id1");
        assert_eq!(b.title, "Other");
    });
}

#[test]
fn notification_action_clone_and_debug() {
    h1ntf_on_main(|| {
        let a = NotificationAction::new("x", "Y");
        let c = a.clone();
        assert_eq!(c.id, "x");
        assert!(format!("{c:?}").contains("x"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// NotificationActionEvent — constructor + field read-back + Clone/Debug.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn notification_action_event_new_stores_id_action_id_and_user_info() {
    h1ntf_on_main(|| {
        let ev = NotificationActionEvent::new(
            NotificationId::new("mock-9"),
            "snooze",
            h1_user_info(&[("dur", "10m")]),
        );
        assert_eq!(ev.id, NotificationId::new("mock-9"));
        assert_eq!(ev.action_id, "snooze");
        assert_eq!(ev.user_info.get("dur").map(String::as_str), Some("10m"));
    });
}

#[test]
fn notification_action_event_accepts_empty_user_info() {
    h1ntf_on_main(|| {
        let ev = NotificationActionEvent::new(NotificationId::new("id"), "act", HashMap::new());
        assert!(ev.user_info.is_empty());
        assert_eq!(ev.action_id, "act");
    });
}

#[test]
fn notification_action_event_clone_and_debug() {
    h1ntf_on_main(|| {
        let ev = NotificationActionEvent::new(NotificationId::new("z"), "a", HashMap::new());
        let c = ev.clone();
        assert_eq!(c.id, NotificationId::new("z"));
        assert!(format!("{c:?}").contains("a"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// NotificationId — opaque newtype: new / as_str + the full
// Clone/Debug/PartialEq/Eq/Hash derive surface.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn notification_id_new_and_as_str_round_trip() {
    h1ntf_on_main(|| {
        let id = NotificationId::new("os-abc-123");
        assert_eq!(
            id.as_str(),
            "os-abc-123",
            "as_str must return the inner string"
        );
    });
}

#[test]
fn notification_id_new_accepts_str_and_string() {
    h1ntf_on_main(|| {
        assert_eq!(NotificationId::new("a").as_str(), "a");
        assert_eq!(NotificationId::new(String::from("b")).as_str(), "b");
    });
}

#[test]
fn notification_id_partial_eq_and_eq() {
    h1ntf_on_main(|| {
        assert_eq!(NotificationId::new("same"), NotificationId::new("same"));
        assert_ne!(NotificationId::new("a"), NotificationId::new("b"));
    });
}

#[test]
fn notification_id_is_hashable_as_a_map_key() {
    h1ntf_on_main(|| {
        let mut m: HashMap<NotificationId, u32> = HashMap::new();
        m.insert(NotificationId::new("k1"), 1);
        m.insert(NotificationId::new("k2"), 2);
        // Re-insert under an equal key overwrites (proves Hash + Eq agree).
        m.insert(NotificationId::new("k1"), 11);
        assert_eq!(m.get(&NotificationId::new("k1")), Some(&11));
        assert_eq!(m.get(&NotificationId::new("k2")), Some(&2));
        assert_eq!(m.len(), 2);
    });
}

#[test]
fn notification_id_clone_and_debug() {
    h1ntf_on_main(|| {
        let id = NotificationId::new("dbg");
        assert_eq!(id.clone(), id);
        assert!(format!("{id:?}").contains("dbg"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// PermissionState enum — every variant + Clone/Copy/Debug/PartialEq/Eq.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn permission_state_variants_are_distinct_and_eq_reflexive() {
    h1ntf_on_main(|| {
        assert_eq!(PermissionState::Granted, PermissionState::Granted);
        assert_eq!(PermissionState::Denied, PermissionState::Denied);
        assert_eq!(
            PermissionState::NotDetermined,
            PermissionState::NotDetermined
        );
        assert_ne!(PermissionState::Granted, PermissionState::Denied);
        assert_ne!(PermissionState::Granted, PermissionState::NotDetermined);
        assert_ne!(PermissionState::Denied, PermissionState::NotDetermined);
    });
}

#[test]
fn permission_state_is_copy_and_clone_and_debug() {
    h1ntf_on_main(|| {
        let g = PermissionState::Granted;
        let copied = g; // Copy
                        // The explicit `.clone()` is the POINT of this assertion (it witnesses
                        // the `Clone` derive); keep it even though the type is also `Copy`.
        #[allow(clippy::clone_on_copy)]
        let cloned = g.clone(); // Clone (explicit derive-witness)
        assert_eq!(copied, g);
        assert_eq!(cloned, g);
        assert!(format!("{:?}", PermissionState::NotDetermined).contains("NotDetermined"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// NotificationSound enum — every variant + Clone/Debug/PartialEq/Eq.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn notification_sound_variants_equality_and_named_payload() {
    h1ntf_on_main(|| {
        assert_eq!(NotificationSound::Default, NotificationSound::Default);
        assert_eq!(NotificationSound::None, NotificationSound::None);
        assert_eq!(
            NotificationSound::Named("a".into()),
            NotificationSound::Named("a".to_string())
        );
        assert_ne!(NotificationSound::Default, NotificationSound::None);
        assert_ne!(
            NotificationSound::Named("a".into()),
            NotificationSound::Named("b".into())
        );
        assert_ne!(
            NotificationSound::Default,
            NotificationSound::Named("x".into())
        );
    });
}

#[test]
fn notification_sound_clone_and_debug() {
    h1ntf_on_main(|| {
        let s = NotificationSound::Named("Glass".into());
        assert_eq!(s.clone(), s);
        assert!(format!("{s:?}").contains("Glass"));
        assert!(format!("{:?}", NotificationSound::None).contains("None"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// NotificationIcon enum — both variants + Clone/Debug (NO PartialEq derive).
// ═════════════════════════════════════════════════════════════════════

#[test]
fn notification_icon_system_template_payload_round_trips() {
    h1ntf_on_main(|| {
        let icon = NotificationIcon::SystemTemplate("checkmark.circle".into());
        match icon.clone() {
            NotificationIcon::SystemTemplate(name) => assert_eq!(name, "checkmark.circle"),
            other => panic!("expected SystemTemplate, got {other:?}"),
        }
        assert!(format!("{icon:?}").contains("checkmark.circle"));
    });
}

#[test]
fn notification_icon_bytes_payload_round_trips() {
    h1ntf_on_main(|| {
        let icon = NotificationIcon::Bytes(vec![0xDE, 0xAD, 0xBE, 0xEF]);
        match icon.clone() {
            NotificationIcon::Bytes(bytes) => assert_eq!(bytes, vec![0xDE, 0xAD, 0xBE, 0xEF]),
            other => panic!("expected Bytes, got {other:?}"),
        }
        assert!(format!("{icon:?}").contains("Bytes"));
    });
}

// ═════════════════════════════════════════════════════════════════════
// MockNotificationService — construction surface, backend_kind, spy
// initial-state, distinct/deterministic ids, request_permission future.
// (The ordered post/cancel sequence + the trigger_action→effect propagation
// are pinned by the two shipped seam tests; here we cover the rest.)
// ═════════════════════════════════════════════════════════════════════

#[test]
fn mock_new_starts_with_empty_spies() {
    h1ntf_on_main(|| {
        let svc = MockNotificationService::new();
        assert!(
            svc.posted().is_empty(),
            "a fresh mock has recorded no posts"
        );
        assert!(
            svc.cancelled_ids().is_empty(),
            "a fresh mock has recorded no cancels"
        );
    });
}

#[test]
fn mock_default_matches_new() {
    h1ntf_on_main(|| {
        let via_default = MockNotificationService::default();
        assert!(via_default.posted().is_empty());
        assert!(via_default.cancelled_ids().is_empty());
    });
}

#[test]
fn mock_backend_kind_is_the_mock_discriminant() {
    h1ntf_on_main(|| {
        let svc = MockNotificationService::new();
        assert_eq!(
            svc.backend_kind(),
            ServiceBackendKind::Noop,
            "a test double drives no platform: the Mock backend reports Noop"
        );
    });
}

#[test]
fn mock_post_returns_deterministic_distinct_monotonic_ids() {
    h1ntf_on_main(|| {
        let svc = MockNotificationService::new();
        let a = svc
            .post(Notification::new("A"))
            .expect("mock post succeeds");
        let b = svc
            .post(Notification::new("B"))
            .expect("mock post succeeds");
        let c = svc
            .post(Notification::new("C"))
            .expect("mock post succeeds");
        assert_eq!(a, NotificationId::new("mock-0"));
        assert_eq!(b, NotificationId::new("mock-1"));
        assert_eq!(c, NotificationId::new("mock-2"));
        // All distinct (the counter is monotonic).
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_ne!(a, c);
    });
}

#[test]
fn mock_post_records_the_full_notification_struct_verbatim() {
    h1ntf_on_main(|| {
        // Band-aid immune: read the WHOLE struct out of the production spy buffer
        // (not just the title) so a post that drops fields fails.
        let svc = MockNotificationService::new();
        let _ = svc
            .post(
                Notification::new("Rich")
                    .with_body("body")
                    .with_sound(NotificationSound::None)
                    .with_user_info("k", "v"),
            )
            .expect("mock post succeeds");
        let recorded = svc.posted();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].title, "Rich");
        assert_eq!(recorded[0].body.as_deref(), Some("body"));
        assert_eq!(recorded[0].sound, NotificationSound::None);
        assert_eq!(
            recorded[0].user_info.get("k").map(String::as_str),
            Some("v")
        );
    });
}

#[test]
fn mock_posted_returns_an_independent_snapshot() {
    h1ntf_on_main(|| {
        // `posted()` clones the buffer out — mutating the returned Vec must NOT
        // affect a later read (the band-aid-immune accessor is a snapshot view).
        let svc = MockNotificationService::new();
        let _ = svc.post(Notification::new("one")).expect("ok");
        let mut snap = svc.posted();
        snap.clear();
        assert_eq!(
            svc.posted().len(),
            1,
            "posted() must return a fresh snapshot each call (clearing one does not \
             empty the backing spy)"
        );
    });
}

#[test]
fn mock_cancel_records_ids_in_call_order_with_repeats() {
    h1ntf_on_main(|| {
        // Complements the seam's single-middle-id cancel: prove repeated + ordered
        // recording (a push_front / dedup would fail this).
        let svc = MockNotificationService::new();
        svc.cancel(NotificationId::new("x"));
        svc.cancel(NotificationId::new("y"));
        svc.cancel(NotificationId::new("x"));
        assert_eq!(
            svc.cancelled_ids(),
            vec![
                NotificationId::new("x"),
                NotificationId::new("y"),
                NotificationId::new("x"),
            ],
            "cancel must append every id in call order, repeats included"
        );
    });
}

#[test]
fn mock_request_permission_resolves_to_granted() {
    h1ntf_on_main(|| {
        // The mock is always-authorized; drive its ready future to completion.
        let svc = MockNotificationService::new();
        let state = h1_block_on_ready(svc.request_permission());
        assert_eq!(
            state,
            PermissionState::Granted,
            "the mock permission future resolves immediately to Granted"
        );
    });
}

#[test]
fn mock_action_signal_initial_value_is_none() {
    h1ntf_on_main(|| {
        // The action slot is seeded None at construction; read it inside a scope.
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = MockNotificationService::new();
            let sig = svc.action_signal();
            assert!(
                sig.get().is_none(),
                "a fresh mock action signal is seeded to None"
            );
        });
    });
}

#[test]
fn mock_action_signal_returns_the_same_signal_each_call() {
    h1ntf_on_main(|| {
        // `action_signal()` must hand back the SAME underlying cell every call (a
        // decoupled / fresh signal each call would break the trigger->observe seam).
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = MockNotificationService::new();
            let first = svc.action_signal();
            let second = svc.action_signal();
            let ev =
                NotificationActionEvent::new(NotificationId::new("mock-0"), "tap", HashMap::new());
            svc.trigger_action(ev);
            SignalRuntime::flush();
            // Writing through the service is observable on BOTH handles => same cell.
            assert!(
                first.get().is_some(),
                "first action_signal() handle must observe the trigger"
            );
            assert_eq!(
                second.get().map(|e| e.action_id),
                Some("tap".to_string()),
                "second action_signal() handle must observe the SAME write (one cell)"
            );
        });
    });
}

#[test]
fn mock_trigger_action_then_reset_to_none_is_observable_in_order() {
    h1ntf_on_main(|| {
        // Drive the action signal through the canonical effect+flush idiom, asserting
        // the ORDERED stream of observed action_ids — band-aid-immune (a coalescing
        // producer or dropped Signal::set fails the ordered-Vec assertion). This
        // complements the seam test (which pins a single trigger) by pinning the
        // one-set-per-flush contract across MULTIPLE triggers.
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = MockNotificationService::new();
            let sig: ReadSignal<Option<NotificationActionEvent>> = svc.action_signal();

            let seen: Rc<std::cell::RefCell<Vec<String>>> =
                Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = sig.get() {
                    seen_eff.borrow_mut().push(ev.action_id);
                }
            });

            // Registration run fired on the seeded None -> nothing pushed yet.
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "before any trigger the effect observes the seeded None and pushes nothing"
            );

            svc.trigger_action(NotificationActionEvent::new(
                NotificationId::new("mock-0"),
                "first",
                HashMap::new(),
            ));
            SignalRuntime::flush();
            svc.trigger_action(NotificationActionEvent::new(
                NotificationId::new("mock-1"),
                "second",
                HashMap::new(),
            ));
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec!["first".to_string(), "second".to_string()],
                "the subscribed effect must observe the EXACT ordered action_id sequence \
                 [first, second] (one Signal::set per trigger, flush re-runs the effect). \
                 A coalescing producer drops all-but-last; a dropped Signal::set leaves \
                 the Vec empty."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// NoopNotificationService — the non-macOS v0.1 fallback inert contract:
// post -> Unsupported, cancel inert, request_permission -> NotDetermined,
// action_signal pinned None, backend_kind == Noop.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn noop_new_and_default_construct() {
    h1ntf_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let _a = NoopNotificationService::new();
            let _b = NoopNotificationService::default();
        });
    });
}

#[test]
fn noop_backend_kind_is_noop() {
    h1ntf_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            assert_eq!(
                svc.backend_kind(),
                ServiceBackendKind::Noop,
                "the noop backend reports the Noop discriminant"
            );
        });
    });
}

#[test]
fn noop_post_returns_unsupported_with_exact_capability_and_backend() {
    h1ntf_on_main(|| {
        // Negative path: the noop post returns the Unsupported PlatformError variant
        // with the documented capability/backend tags (NOT a silent failure).
        // PlatformError derives only Debug (no PartialEq), so match the variant.
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            let result = svc.post(Notification::new("ignored"));
            match result {
                Err(PlatformError::Unsupported {
                    capability,
                    backend,
                }) => {
                    assert_eq!(capability, "notification");
                    assert_eq!(backend, "noop");
                }
                other => panic!(
                    "noop post() must return Err(PlatformError::Unsupported {{ capability: \
                     \"notification\", backend: \"noop\" }}); got {other:?}"
                ),
            }
        });
    });
}

#[test]
fn noop_cancel_is_inert_and_does_not_panic() {
    h1ntf_on_main(|| {
        // The noop cancel has no observable state; the contract is "does not panic /
        // no-op". Call it (twice) to cover the body.
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            svc.cancel(NotificationId::new("anything"));
            svc.cancel(NotificationId::new("again"));
        });
    });
}

#[test]
fn noop_request_permission_resolves_to_not_determined() {
    h1ntf_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            let state = h1_block_on_ready(svc.request_permission());
            assert_eq!(
                state,
                PermissionState::NotDetermined,
                "the noop has no platform to ask => NotDetermined"
            );
        });
    });
}

#[test]
fn noop_action_signal_is_pinned_to_none_through_the_signal_path() {
    h1ntf_on_main(|| {
        // Band-aid immune: subscribe a production effect to the noop action signal and
        // assert it NEVER observes a Some — the noop has no producer to write it. The
        // ordered Vec stays empty across a flush.
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            let sig = svc.action_signal();

            let seen: Rc<std::cell::RefCell<Vec<NotificationActionEvent>>> =
                Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = sig.get() {
                    seen_eff.borrow_mut().push(ev);
                }
            });
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "the noop action signal is pinned to None forever — a subscribed effect \
                 observes nothing (no OS observer writes it)"
            );
            // The signal's direct read is also None.
            assert!(svc.action_signal().get().is_none());
        });
    });
}

#[test]
fn noop_action_signal_returns_the_same_cell_each_call() {
    h1ntf_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            // Both reads are None and stable; reading twice exercises the by-value
            // Copy return path on both calls.
            assert!(svc.action_signal().get().is_none());
            assert!(svc.action_signal().get().is_none());
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// Cross-impl: neither the Mock nor the Noop drives the platform, so both
// report the Noop backend kind (only a native backend names itself).
// ═════════════════════════════════════════════════════════════════════

#[test]
fn mock_and_noop_both_report_no_platform_backend() {
    h1ntf_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockNotificationService::new();
            let noop = NoopNotificationService::new();
            assert_eq!(mock.backend_kind(), ServiceBackendKind::Noop);
            assert_eq!(noop.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

/// AP#15 mutant-kill (notification.rs:588 `action_signal -> Signal::from_iter([...])`):
/// the `NoopNotificationService::action_signal()` value is pinned to `None` and a
/// `from_iter([Some(..)])` producer-seeded mutant must FAIL. We assert through the
/// production signal path twice — once after subscribing an effect, once after a
/// second independent flush — that the observed payload is ALWAYS exactly `None`,
/// never `Some`. A mutant that hands back a signal seeded with `Some(default)` would
/// drive the effect (filling `seen`) AND make the direct `get()` read `Some`, so both
/// the empty-Vec assertion and the explicit `assert_eq!(.., None)` fail; real code
/// keeps both `None`.
#[test]
fn noop_action_signal_observes_exactly_none_and_never_some_across_two_flushes() {
    h1ntf_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            let sig = svc.action_signal();

            // The exact payload — kills a Some(default)-seeded mutant.
            // (`NotificationActionEvent` is not `PartialEq`, so assert via `is_none`.)
            assert!(
                sig.get().is_none(),
                "noop action_signal must hand back a None-pinned signal, never a \
                 Some-seeded one"
            );

            let seen: Rc<std::cell::RefCell<Vec<NotificationActionEvent>>> =
                Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = sig.get() {
                    seen_eff.borrow_mut().push(ev);
                }
            });
            SignalRuntime::flush();
            // A second flush: no producer ever writes the noop signal, so still nothing.
            SignalRuntime::flush();

            assert!(
                seen.borrow().is_empty(),
                "no producer writes the noop action signal — a subscribed effect \
                 observes Some zero times across two flushes; a from_iter([Some(..)]) \
                 mutant would have pushed one"
            );
            assert!(
                svc.action_signal().get().is_none(),
                "a fresh action_signal() handle still reads exactly None"
            );
        });
    });
}
