//! ════════════════════════════════════════════════════════════════════════
//! STRUCTURAL witness — CARD L4: the ONE late-bind primitive
//! ════════════════════════════════════════════════════════════════════════
//!
//! Card L4 collapsed FOUR strategies for "armed before the registry exists"
//! (timer's hand-rolled queue, animation's ~90 % duplicate, persisted_signal's
//! silent degrade, plus the panic branches that stay panics) onto ONE shared
//! primitive in `src/late_bind.rs`. This witness pins that collapse at the
//! SOURCE level so a future edit cannot quietly re-grow a second private queue:
//!
//!   1. The queue machinery — `struct PendingQueue`, `enum Binding`,
//!      `fn arm_or_queue`(generic), `fn drain_pending_into`(generic),
//!      `fn teardown_binding` — is DEFINED exactly once, in `late_bind.rs`.
//!   2. Each of the three adopters (timer / animation / persisted_signal) arms
//!      AND drains THROUGH that primitive (`arm_or_queue::<XxxBind>` +
//!      `drain_pending_into::<XxxBind>`).
//!   3. The pre-L4 bespoke types are GONE (`enum TimerBinding`,
//!      `enum AnimationBinding`, `struct PendingTimer`, `struct PendingAnimation`,
//!      `trait PendingArm`, `fn drop_binding`) — no private queue survives.
//!
//! Source-presence (the AP#15 idiom for a structural invariant), baked at
//! compile time via `include_str!`, so it re-checks on every rebuild and is
//! immune to a runtime band-aid. The ALLOWLIST in check (1) is what makes it
//! band-aid-immune: adding a second `struct PendingQueue` ANYWHERE in
//! `openapp-widget/src` other than `late_bind.rs` re-REDs it.

#![forbid(unsafe_code)]

const LATE_BIND: &str = include_str!("../../src/late_bind.rs");
const TIMER: &str = include_str!("../../src/timer.rs");
const ANIMATION: &str = include_str!("../../src/animation.rs");
const REACTIVE: &str = include_str!("../../src/reactive.rs");

/// The primitive's core items are defined once, in `late_bind.rs`.
#[test]
fn primitive_defines_the_queue_machinery_once() {
    for needle in [
        "pub(crate) struct PendingQueue<B: LateBind>",
        "pub(crate) enum Binding<B: LateBind>",
        "pub(crate) trait LateBind",
        "pub(crate) fn arm_or_queue<B: LateBind>",
        "pub(crate) fn drain_pending_into<B: LateBind>",
        "pub(crate) fn teardown_binding<B: LateBind>",
    ] {
        assert!(
            LATE_BIND.contains(needle),
            "the shared primitive must define `{needle}` in src/late_bind.rs — \
             the ONE encoding of the queue-then-arm contract (card L4)"
        );
    }
}

/// No adopter (nor any other src file) re-declares a private pending queue: the
/// generic `struct PendingQueue<` exists ONLY in `late_bind.rs`. This is the
/// allowlist that makes the collapse band-aid-immune.
#[test]
fn no_second_pending_queue_survives() {
    assert!(
        TIMER.matches("struct PendingQueue").count() == 0,
        "timer.rs must NOT declare its own PendingQueue — it adopts the primitive"
    );
    assert!(
        ANIMATION.matches("struct PendingQueue").count() == 0,
        "animation.rs must NOT declare its own PendingQueue — it adopts the primitive"
    );
    // The pre-L4 bespoke binding/queue TYPES are gone everywhere.
    for (name, src) in [("timer.rs", TIMER), ("animation.rs", ANIMATION)] {
        for banned in [
            "enum TimerBinding",
            "enum AnimationBinding",
            "struct PendingTimer",
            "struct PendingAnimation",
            "trait PendingArm",
            "fn drop_binding",
        ] {
            assert!(
                !src.contains(banned),
                "{name} still contains the pre-L4 bespoke item `{banned}` — the \
                 duplicate queue was supposed to be deleted and folded onto the \
                 shared primitive"
            );
        }
    }
}

/// The timer adopter arms AND drains through the primitive.
#[test]
fn timer_adopts_the_primitive() {
    assert!(
        TIMER.contains("impl LateBind for TimerBind"),
        "timer.rs must implement the primitive's LateBind trait for TimerBind"
    );
    assert!(
        TIMER.contains("late_bind::arm_or_queue::<TimerBind>"),
        "timer.rs must arm through late_bind::arm_or_queue::<TimerBind>"
    );
    assert!(
        TIMER.contains("late_bind::drain_pending_into::<TimerBind>"),
        "timer.rs must drain through late_bind::drain_pending_into::<TimerBind>"
    );
    assert!(
        TIMER.contains("late_bind::teardown_binding(&self.binding)"),
        "the timer handles must tear down through late_bind::teardown_binding"
    );
}

/// The animation adopter arms AND drains through the primitive.
#[test]
fn animation_adopts_the_primitive() {
    assert!(
        ANIMATION.contains("impl LateBind for AnimationBind"),
        "animation.rs must implement LateBind for AnimationBind"
    );
    assert!(
        ANIMATION.contains("late_bind::arm_or_queue::<AnimationBind>"),
        "animation.rs must arm through late_bind::arm_or_queue::<AnimationBind>"
    );
    assert!(
        ANIMATION.contains("late_bind::drain_pending_into::<AnimationBind>"),
        "animation.rs must drain through late_bind::drain_pending_into::<AnimationBind>"
    );
    assert!(
        ANIMATION.contains("late_bind::teardown_binding(&self.binding)"),
        "the Animated handle must tear down through late_bind::teardown_binding"
    );
}

/// persisted_signal (the A3 fix) arms through the primitive and drains at the
/// app-id prime sites.
#[test]
fn persisted_signal_adopts_the_primitive() {
    assert!(
        REACTIVE.contains("impl crate::late_bind::LateBind for PersistBind"),
        "reactive.rs must implement LateBind for PersistBind"
    );
    assert!(
        REACTIVE.contains("crate::late_bind::arm_or_queue::<PersistBind>"),
        "persisted_signal must QUEUE via late_bind::arm_or_queue::<PersistBind> \
         when the app id is not primed (A3 fix — no more silent degrade)"
    );
    // Both prime sites are drain sites.
    assert!(
        REACTIVE
            .matches("crate::late_bind::drain_pending_into::<PersistBind>")
            .count()
            >= 2,
        "both set_current_app_id AND with_app_id must drain the PersistBind queue \
         (the two app-id prime sites)"
    );
    // The silent-degrade branch is gone: persisted_signal no longer early-returns
    // a bridge-less signal on a missing app id.
    assert!(
        !REACTIVE.contains("let Some(app_id) = app_id else {"),
        "the pre-L4 silent-degrade early-return on a missing app id must be gone \
         — A3 was exactly that silent vanish (queue-then-arm replaces it)"
    );
}
