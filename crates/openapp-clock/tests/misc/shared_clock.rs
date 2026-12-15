use openapp_clock::{clock_scope::ClockOwner, now, override_now, Instant};
use std::time::Duration;
#[test]
fn now_is_wall_clock_without_an_owner() {
    assert_eq!(override_now(), None);
    let before = Instant::now();
    let observed = now();
    assert!(observed >= before && observed <= Instant::now());
}
#[test]
fn an_owner_installs_verbatim_and_restores_production_time() {
    let future = Instant::now() + Duration::from_secs(3600);
    {
        let owner = ClockOwner::new();
        owner.set(future);
        assert_eq!(now(), future);
        assert_eq!(override_now(), Some(future));
    }
    assert_eq!(override_now(), None);
    assert!(now() < future);
}
#[test]
fn the_installed_owner_is_thread_local() {
    let owner = ClockOwner::new();
    let future = Instant::now() + Duration::from_secs(3600);
    owner.set(future);
    assert!(std::thread::spawn(now).join().unwrap() < future);
    assert_eq!(now(), future);
}

struct ReadClockOnDrop(openapp_clock::Clock);
impl std::task::Wake for ReadClockOnDrop {
    fn wake(self: std::sync::Arc<Self>) {
        let _ = self.0.now();
    }
}
impl Drop for ReadClockOnDrop {
    fn drop(&mut self) {
        let clock = self.0.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let now = clock.now();
            let _ = tx.send(now);
        });
        rx.recv_timeout(Duration::from_secs(2))
            .expect("dropping a user waker must release the clock lock first");
        thread.join().unwrap();
    }
}
#[test]
fn cancelling_a_deadline_drops_its_user_waker_outside_the_clock_lock() {
    let owner = ClockOwner::new();
    let clock = openapp_clock::Clock::capture();
    let waker = std::task::Waker::from(std::sync::Arc::new(ReadClockOnDrop(clock.clone())));
    let mut registration = None;
    assert_eq!(
        clock.poll_deadline(
            owner.now() + Duration::from_secs(30),
            &waker,
            &mut registration
        ),
        Some(std::task::Poll::Pending)
    );
    drop(waker);
    drop(registration);
}
#[test]
fn replacing_a_deadlines_waker_drops_the_old_task_outside_the_clock_lock() {
    let owner = ClockOwner::new();
    let clock = openapp_clock::Clock::capture();
    let waker = std::task::Waker::from(std::sync::Arc::new(ReadClockOnDrop(clock.clone())));
    let mut registration = None;
    let deadline = owner.now() + Duration::from_secs(30);
    assert_eq!(
        clock.poll_deadline(deadline, &waker, &mut registration),
        Some(std::task::Poll::Pending)
    );
    drop(waker);
    assert_eq!(
        clock.poll_deadline(deadline, std::task::Waker::noop(), &mut registration),
        Some(std::task::Poll::Pending)
    );
}
