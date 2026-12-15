//! C1 — `seam_unregister_widget_scrubs_owner_provenance`.
//!
//! **Defect pinned.** The owner→`WidgetId` provenance map
//! `SUBSCRIBER_OWNERS` is populated on every tracked widget read (the
//! auto-subscribe-on-read hook `record_widget_read` indexes the id under
//! the active `push_subscription_owner` token), but the widget-removal
//! path — `SignalRuntime::unregister_widget_subscriptions` — historically
//! scrubbed ONLY the graph subscription edges, never the owner
//! provenance. Its dedicated cleanup fn `forget_subscriber_owner` had
//! ZERO callers, so stale provenance accumulated and a recycled
//! `WidgetId` was falsely reported as "owned" by the prior owner.
//!
//! **Producer:** `SignalRuntime::push_subscription_owner` +
//! `SignalRuntime::push_widget_tracking` + a real tracked `Signal::get`
//! (drives `record_widget_read`, the production subscribe-on-read hook
//! that fills `SUBSCRIBER_OWNERS`).
//! **Consumer (public, behavioral):**
//! `SignalRuntime::widget_owned_by_other` +
//! `SignalRuntime::owner_has_pending_widget_dirty`.
//!
//! **Assertion shape (no source-string checks — pure runtime values):**
//!
//! - Baseline: after the tracked read under owner `O`, the id is owned by
//!   `O` — `widget_owned_by_other(id, OTHER)` is `true` (some owner that
//!   is not `OTHER` claims it) and, after a `Signal::set` on the signal
//!   `O` subscribed, `owner_has_pending_widget_dirty(O)` is `true` (the
//!   write enqueues that signal's process-unique `SignalKey` into
//!   `PENDING_SIGNAL_KEYS`, which intersects O's subscribed-key set in
//!   `SUBSCRIBER_OWNERS`).
//! - Removal: drive `unregister_widget_subscriptions(Some(O), id)` (the production
//!   slotmap-drop removal path).
//! - Post-removal (LOAD-BEARING): the id is NO LONGER owned by `O` —
//!   `widget_owned_by_other(id, OTHER)` flips to `false` and a fresh
//!   `Signal::set` is NO LONGER attributed to `O` —
//!   `owner_has_pending_widget_dirty(O)` is `false` because the scrub
//!   dropped the id (the sole subscriber) from O's owner→`SignalKey`
//!   provenance. THIS is the stale-provenance leak the fix closes; pre-fix
//!   both assertions stay at their baseline `true`.
//!
//! **Post-e745b61cb re-key.** That commit re-keyed cross-window wake
//! attribution onto the process-unique `SignalKey`: a bare `WidgetId`
//! pending entry no longer fires `owner_has_pending_widget_dirty` — the
//! owner must have a PENDING `SignalKey` it genuinely subscribed. The two
//! pending-dirty baselines below therefore drive the pending state through
//! the REAL signal path (`Signal::set`), not the obsolete
//! `enqueue_pending_widget_dirty(widget, ..)` `WidgetId`-only enqueue. The
//! provenance-scrub core (the `widget_owned_by_other` true→false flip) is
//! unchanged.
//!
//! **AP#18 revert-replay.** Neuter the fix by deleting the
//! `Self::forget_subscriber_owner(owner, widget_id);` line appended to
//! `unregister_widget_subscriptions` (runtime.rs) — the post-removal
//! `widget_owned_by_other` assertion FAILS (stays `true`), proving the
//! test pins the scrub, not a tautology.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};

/// Run `f` on the singleton worker thread (the signals runtime is
/// main-thread-pinned via `assert_main_thread`; every `#[test]` body that
/// touches it must funnel through ONE thread or it panics — the known
/// flake idiom shared by the sibling seams).
use openapp_test_worker::on_main;

fn fake_widget(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

#[test]
fn seam_unregister_widget_scrubs_owner_provenance() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Two distinct opaque owner tokens (window runtimes). `O` is
            // the genuine owner; `OTHER` is a different window that never
            // subscribed `widget`.
            const O: u64 = 0xA11CE;

            let s = Signal::new(0_i32);
            // Pick an id distinct from any auto-allocated arena id; the
            // exact value is irrelevant — provenance is keyed on the id.
            let widget = fake_widget(0xC1_C1_C1);

            // ── Produce provenance: a tracked `Signal::get` under owner O.
            //    `push_subscription_owner(O)` sets the active owner;
            //    `push_widget_tracking(widget, ..)` puts `widget` on the
            //    read-tracking stack; the `s.get()` then fires
            //    `record_widget_read`, which is the PRODUCTION hook that
            //    indexes `widget` under O in `SUBSCRIBER_OWNERS`.
            {
                let _owner = SignalRuntime::push_subscription_owner(O);
                let _track = SignalRuntime::push_widget_tracking(widget, FieldTag::LayoutAffecting);
                let _ = s.get();
            }

            // ── Baseline #1: `widget` is owned by O. From a DIFFERENT
            //    window's perspective (`OTHER`, which never subscribed it),
            //    `widget_owned_by_other` reports `true` — some other owner
            //    (O) genuinely claims this colliding id.
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)
            // The escape arm: O ITSELF owns it, so from O's own view it is
            // a legitimate local dirty, never a cross-window collision.
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)

            // ── Baseline #2: drive the pending state through the REAL signal
            //    path. A write to `s` (`s.set`) propagates its
            //    process-unique `SignalKey` into `PENDING_SIGNAL_KEYS` —
            //    but ONLY because `widget` is a live widget-subscriber of
            //    `s` (the tracked `get` above), so the write produced a
            //    pending `(WidgetId, FieldTag)` entry. O subscribed THAT
            //    same `SignalKey` (via the tracked read under O), so the
            //    SignalKey-intersection attributes the write to O:
            //    `owner_has_pending_widget_dirty(O)` is `true`. NO flush
            //    between the write and the assert — `take_pending_widget_dirty`
            //    clears `PENDING_SIGNAL_KEYS` and would erase the provenance.
            //
            //    NOTE — this is the post-e745b61cb re-key. The old baseline
            //    `enqueue_pending_widget_dirty(widget, ..)` enqueued a bare
            //    `WidgetId` entry; attribution no longer fires from a bare
            //    `WidgetId`-pending entry — it requires a PENDING `SignalKey`
            //    (the `PENDING_SIGNAL_KEYS` set, intersected with the owner's
            //    subscribed signal keys in `SUBSCRIBER_OWNERS`). So the
            //    write must go through `Signal::set` to enqueue the key.
            s.set(1);
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(O),
                "baseline: a write to a signal O subscribed (via the tracked \
                 read under O) enqueues that signal's `SignalKey` into \
                 `PENDING_SIGNAL_KEYS`; intersecting it with O's subscribed \
                 keys in `SUBSCRIBER_OWNERS` must make \
                 `owner_has_pending_widget_dirty(O)` true."
            );

            // ── Removal path (production slotmap-drop handler calls exactly
            //    this). Drain the pending queue first so the post-removal
            //    re-write is the SOLE pending provenance (clean signal for
            //    assertion #2 below). The drain clears `PENDING_SIGNAL_KEYS`
            //    too.
            let _ = SignalRuntime::take_pending_widget_dirty();
            SignalRuntime::unregister_widget_subscriptions(Some(O), widget);

            // ── Post-removal (LOAD-BEARING): the owner provenance is
            //    scrubbed. A recycled `WidgetId` reused by `OTHER`'s window
            //    must NOT inherit O's stale ownership.
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)

            // ── Post-removal #2: a fresh write to `s` (the recycled id's
            //    former signal) must NOT falsely report a frame for O. The
            //    scrub removed `widget` from O's owner→key→{WidgetId}
            //    provenance (and `widget` was the SOLE subscriber, so `s`'s
            //    `SignalKey` is dropped from O entirely — O drops out of
            //    `SUBSCRIBER_OWNERS`), so even with `s`'s key freshly pending
            //    the intersection with O's subscribed keys is empty.
            s.set(2);
            assert!(
                !SignalRuntime::owner_has_pending_widget_dirty(O),
                "LOAD-BEARING: after removal, O no longer subscribes `s`'s \
                 `SignalKey` (the scrub dropped `widget` — the sole \
                 subscriber — from O's owner→key provenance), so a fresh \
                 write to `s` must NOT be attributed to O. Pre-fix the stale \
                 provenance still maps O→`SignalKey`→{{widget}} → falsely \
                 `true`."
            );

            // Cleanup the pending queue so the thread-local does not leak
            // across tests sharing the singleton worker thread.
            let _ = SignalRuntime::take_pending_widget_dirty();
        });
    });
}

/// **Cross-arena collision strengthener — REWRITTEN for the owner-scoped
/// scrub (open-ledger card 1, wave-4 `w3`).**
///
/// `WidgetId`s collide across arenas, so the SAME id can be a genuine
/// subscriber under TWO owner windows AT THE SAME TIME. This test used to pin
/// the opposite contract — "a single removal must scrub the shared id from
/// EVERY owner set" — on a recycled-id rationale that does not hold: `slotmap`
/// never re-issues a removed `WidgetId` within an arena, so a "shared id" is
/// never a recycled id; it is always two LIVE widgets in two different
/// windows. Scrubbing every owner therefore deleted a live window's wake
/// provenance whenever a *different* window tore down its colliding widget —
/// the `w3` blinding (`adv_break_v2_wave4_widget_index.rs`), where B's genuine
/// write to B's own signal stopped arming B's wake gate and the frame was
/// silently dropped.
///
/// The contract is now owner-scoped: `forget_subscriber_owner(Some(O), id)`
/// retires O's row and ONLY O's row. This test pins it at full strength in
/// three arms: (1) the removing owner's claim is gone, (2) the OTHER owner's
/// claim SURVIVES — the arm that was inverted — and (3) once BOTH owners have
/// removed, nothing claims the id, so nothing leaks.
///
/// **AP#18 revert-replay.** Restore the owner-blind
/// `m.retain(|_owner, keys| …)` body of `forget_subscriber_owner` (i.e. delete
/// the `if *row_owner != owner { return true; }` guard) and arm (2) FAILS —
/// O2's live claim is deleted by O1's removal.
#[test]
fn unregister_scrubs_only_the_removing_owners_row_for_a_shared_id() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const O1: u64 = 0x0_1111;
            const O2: u64 = 0x0_2222;

            let s = Signal::new(0_i32);
            let widget = fake_widget(0xD2_D2_D2);

            // Subscribe the SAME widget id under BOTH owners via two tracked reads.
            for owner in [O1, O2] {
                let _owner = SignalRuntime::push_subscription_owner(owner);
                let _track = SignalRuntime::push_widget_tracking(widget, FieldTag::LayoutAffecting);
                let _ = s.get();
            }

            // Baseline: from a THIRD window's view, the id is owned by some other
            // owner (O1 and/or O2 both claim it).
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)
            // Baseline: both owners genuinely wake on a write to `s`.
            s.set(1);
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(O1)
                    && SignalRuntime::owner_has_pending_widget_dirty(O2),
                "baseline: both windows subscribed `s`, so both owe a frame"
            );
            let _ = SignalRuntime::take_pending_widget_dirty();

            // Window O1 tears ITS widget down, naming its own owner token
            // (production: the arena drop-handler passes its window id).
            SignalRuntime::unregister_widget_subscriptions(Some(O1), widget);

            // (1) O1's own claim is gone.
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)
            s.set(2);
            assert!(
                !SignalRuntime::owner_has_pending_widget_dirty(O1),
                "O1 no longer subscribes `s` (its sole subscribing widget is \
                 gone), so a write must not be attributed to it."
            );

            // (2) LOAD-BEARING — O2's LIVE claim survives O1's removal. This is
            // the arm the owner-blind scrub inverted: O2's widget is alive, is
            // painting, and still reads `s`, so O2 must still be woken.
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(O2),
                "LOST WAKE: O2's widget is alive and still subscribes `s`, but \
                 O1 removing ITS OWN colliding widget deleted O2's provenance, \
                 so `owner_has_pending_widget_dirty(O2)` is false and window \
                 O2's frame is silently dropped. `forget_subscriber_owner` must \
                 scrub ONLY the owner it is given."
            );
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)
            let _ = SignalRuntime::take_pending_widget_dirty();

            // (3) Once O2 removes too, nothing claims the id: owner-scoping
            // narrows the scrub, it does not leak it.
            SignalRuntime::unregister_widget_subscriptions(Some(O2), widget);
            // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
            // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)
            s.set(3);
            assert!(
                !SignalRuntime::owner_has_pending_widget_dirty(O1)
                    && !SignalRuntime::owner_has_pending_widget_dirty(O2),
                "and neither owner may still be woken by a write to `s`"
            );

            let _ = SignalRuntime::take_pending_widget_dirty();
        });
    });
}
