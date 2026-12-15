//! SIGTERM/SIGINT/SIGHUP use the ordinary vetoable shutdown drain.

use smol::stream::StreamExt;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

static PENDING: AtomicBool = AtomicBool::new(false);

pub(crate) struct TerminateGuard {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl TerminateGuard {
    pub(crate) fn install() -> std::io::Result<Self> {
        let mut signals = async_signal::Signals::new([
            async_signal::Signal::Term,
            async_signal::Signal::Int,
            async_signal::Signal::Hup,
        ])?;
        PENDING.store(false, Ordering::Release);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            while !worker_stop.load(Ordering::Acquire) {
                let signal =
                    smol::block_on(smol::future::or(async { signals.next().await }, async {
                        smol::Timer::after(Duration::from_millis(50)).await;
                        None
                    }));
                if let Some(Ok(_)) = signal {
                    PENDING.store(true, Ordering::Release);
                    crate::wake_event_loop();
                }
            }
        });
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for TerminateGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        PENDING.store(false, Ordering::Release);
    }
}

pub(crate) fn pump() {
    if PENDING.swap(false, Ordering::AcqRel) {
        crate::app::request_os_quit();
    }
}
