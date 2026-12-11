//! A queued redraw is a promise to present, not a reason to spin on a past timer.
use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Wake {
    pending: bool,
    retry: Option<Instant>,
}
impl Wake {
    pub fn started(&mut self) {
        self.pending = false;
        self.retry = None;
    }
    pub fn retry(&mut self, now: Instant) {
        self.pending = false;
        self.retry = Some(now + Duration::from_millis(16));
    }
    pub fn poll(
        &mut self,
        now: Instant,
        producer: Option<Instant>,
        visible: bool,
    ) -> (bool, Option<Instant>) {
        if !visible {
            self.pending = false;
            return (false, None);
        }
        if self.pending {
            return (false, None);
        }
        let deadline = self.retry.or(producer);
        match deadline {
            Some(next) if next <= now => {
                self.pending = true;
                (true, None)
            }
            next => (false, next),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_hidden_resume_and_retry_without_past_deadline_spin() {
        let now = Instant::now();
        let mut wake = Wake::default();
        assert_eq!(wake.poll(now, Some(now), false), (false, None));
        assert_eq!(wake.poll(now, Some(now), true), (true, None));
        for _ in 0..50 {
            assert_eq!(wake.poll(now, Some(now), true), (false, None));
        }
        wake.started();
        wake.retry(now);
        assert_eq!(
            wake.poll(now, Some(now), true),
            (false, Some(now + Duration::from_millis(16)))
        );
        assert_eq!(
            wake.poll(now + Duration::from_millis(16), Some(now), true),
            (true, None)
        );
        wake.started();
        assert_eq!(wake.poll(now, None, true), (false, None));
    }
}
