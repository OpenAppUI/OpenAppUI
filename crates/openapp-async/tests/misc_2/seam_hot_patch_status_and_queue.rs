//! Hot reload tier 3 — the patch status an app shows follows the patch
//! client's events, and the queue hands them to the main thread in order.

use openapp_async::hot_patch::{post, take_events, HotPatchEvent as E, HotPatchStatus as S};

#[test]
fn the_status_follows_the_dev_server_through_a_session() {
    let script = [
        (E::Connected, S::Ready { patches: 0 }),
        (E::BuildStarted, S::Building { patches: 0 }),
        (E::PatchApplied, S::Ready { patches: 1 }),
        (E::BuildStarted, S::Building { patches: 1 }),
        (E::BuildFailed, S::BuildFailed { patches: 1 }),
        (E::BuildStarted, S::Building { patches: 1 }),
        (E::PatchApplied, S::Ready { patches: 2 }),
        (E::BodyNotPatched, S::RestartNeeded { patches: 2 }),
        (E::BuildStarted, S::Building { patches: 2 }),
        (E::PatchApplied, S::Ready { patches: 3 }),
        (E::Disconnected, S::Disconnected { patches: 3 }),
        (E::FullRebuildStarted, S::Restarting),
    ];
    let mut status = S::Off;
    assert_eq!(status.patches(), 0, "a plain run has applied nothing");
    for (event, expected) in script {
        status = status.after(&event);
        assert_eq!(status, expected, "after {event:?}");
    }
}

#[test]
fn queued_events_reach_the_main_thread_once_in_order() {
    let _ = take_events();
    let from = std::thread::spawn(|| {
        post(E::Connected);
        post(E::BuildStarted);
        post(E::PatchApplied);
    });
    from.join().expect("posting thread");
    let mut taken = take_events().into_iter();
    for expected in [E::Connected, E::BuildStarted, E::PatchApplied] {
        assert_eq!(
            taken.next(),
            Some(expected),
            "posted from another thread, taken in order"
        );
    }
    assert_eq!(taken.next(), None, "nothing else was queued");
    assert!(take_events().is_empty(), "taken once");
}
