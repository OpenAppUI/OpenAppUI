//! GREENFIELD acceptance witness — Phase 5.0-platform-services card p5ps-04 (Notif).
//!
//! ## is_red classification: `is_red = false` — greenfield / "compile-then-behave".
//!
//! The `MockNotificationService` type (the post/cancel `Vec` spies + the
//! `posted()` / `cancelled_ids()` read-back accessors) did not exist before
//! p5ps-04: p5ps-03 (Wave 1) landed the `NotificationService` trait, the rich
//! structs, and `NoopNotificationService` into `src/notification.rs`, but the
//! test-support-gated mock + its `lib.rs` re-export land with THIS card. This file
//! therefore did not COMPILE before the card landed — the
//! does-not-compile-then-GREEN-seam status IS the greenfield-RED mechanism (per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` Coverage allowance). p5ps-04 greens it
//! by landing the real wiring, NOT by editing the test. It is modeled on the
//! shipped greenfield template `tests/seam_p5i18n_locale_source_mock_to_signal.rs`.
//!
//! ## What it asserts (band-aid-immune AP#15 observable).
//!
//! The genuine downstream observable is the ORDERED contents of the `posts` /
//! `cancelled` spy `Rc<RefCell<Vec<_>>>` buffers the `post` / `cancel` trait
//! methods MUTATE — read through the public `MockNotificationService::posted()` /
//! `cancelled_ids()` views, never a `post` / `cancel` return value, a bool the
//! code-under-test flips, or a trace event. This is the CRATES.md Crate 19 Test #1
//! ordered-sequence contract: post A/B/C, capture the id `post(B)` returned, cancel
//! the MIDDLE one; the backend must have recorded exactly `posts == [A, B, C]` (in
//! order) and `cancelled == [B-id]`.
//!
//! ## The mutation that flips this seam RED (AP#18 revert-replay).
//!
//!   1. **No-op `post`** (drop the `self.posts.borrow_mut().push`): the spy `Vec`
//!      stays empty → the ordered `["A","B","C"]` `assert_eq!` FAILS.
//!   2. **No-op `cancel`** (drop the `self.cancelled.borrow_mut().push`):
//!      `cancelled` stays empty → the `[B-id]` `assert_eq!` FAILS.
//!   3. **Reorder the spy push** (e.g. `push_front` / sort): the exact-order
//!      `assert_eq!` FAILS (Test #1 pins the documented sequence order).
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: `docs/build/phase5.0-platform-services/INDEX.md` §6.B (card p5ps-04).
//! Design authority: `DECISIONS.md` D5 (the `Mock` trio member captures posts in a
//! `Vec`), D1/D3 (the rich `Notification` struct); `docs/CRATES.md` Crate 19 Test
//! Strategy #1 (mock-OS, CI); `docs/PLATFORM_SERVICES.md` §2.

#![forbid(unsafe_code)]

use openapp_platform_services::{MockNotificationService, Notification, NotificationService};

/// The post/cancel call sequence is recorded VERBATIM and IN ORDER in the
/// production spy buffers (CRATES.md Crate 19 Test #1): post A/B/C, capture the id
/// `post(B)` returned, cancel the middle one; the backend recorded exactly
/// `posts == [A, B, C]` and `cancelled == [B-id]`.
///
/// The observable is the spy buffer the trait methods MUTATE, read through the
/// public `posted()` / `cancelled_ids()` views — never a `post` / `cancel` return
/// value.
#[test]
fn mock_post_cancel_records_exact_ordered_sequence() {
    // Drive the production trait surface through `&dyn NotificationService` so the
    // assertion can only reach the spy state via the public mock accessors (the
    // band-aid-immune surface), exactly the CRATES.md Test #1 shape.
    //
    // (`NotificationService` is NOT dyn-compatible — `request_permission`'s RPITIT
    // `impl Future` return bars `dyn` — so the post/cancel calls go through a
    // concrete `&MockNotificationService`, which is the consumer contract per the
    // module rustdoc; the spy read-back accessors are inherent on the concrete
    // type.)
    let svc = MockNotificationService::new();

    // === The documented Test #1 sequence: post 3, cancel the middle one. ===
    let _a_id = svc
        .post(Notification::new("A"))
        .expect("mock post always succeeds");
    let b_id = svc
        .post(Notification::new("B"))
        .expect("mock post always succeeds");
    let _c_id = svc
        .post(Notification::new("C"))
        .expect("mock post always succeeds");

    // The mock hands out deterministic, DISTINCT ids — capture the middle one to
    // feed `cancel` (this is the genuine return-value→input flow Test #1 needs;
    // the assertion below reads the SPY, not this return value).
    svc.cancel(b_id.clone());

    // --- Observable 1: the `posts` spy holds [A, B, C] in EXACT call order. ---
    let posted_titles: Vec<String> = svc.posted().into_iter().map(|n| n.title).collect();
    assert_eq!(
        posted_titles,
        vec!["A".to_string(), "B".to_string(), "C".to_string()],
        "the `posts` spy must record every post(..) IN CALL ORDER (the production \
         buffer post() mutates, read via posted()). A no-op post leaves it empty; a \
         push_front / sort reorders it — either fails this exact-order assertion."
    );

    // --- Observable 2: the `cancelled` spy holds EXACTLY the middle id. ---
    assert_eq!(
        svc.cancelled_ids(),
        vec![b_id],
        "the `cancelled` spy must record exactly the middle id post(B) returned (the \
         production buffer cancel() mutates, read via cancelled_ids()). A no-op \
         cancel leaves it empty; cancelling the wrong id changes it — either fails."
    );
}
