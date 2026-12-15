//! w5-210: slot borrows end before user callbacks; installation is thread-affine.
use openapp_async::{
    install_spawner, install_spawner_with_waker, spawn_blocking, spawn_local, LocalBoxFuture,
    Spawner,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct Quiet;
impl Spawner for Quiet {
    fn spawn_local(&self, _: LocalBoxFuture<'static, ()>) {}
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send + 'static>) {}
}
struct Reinstall(Arc<AtomicBool>);
impl Reinstall {
    fn reinstall(&self) {
        install_spawner(Arc::new(Quiet));
        self.0.store(true, Ordering::SeqCst);
    }
}
impl Spawner for Reinstall {
    fn spawn_local(&self, _: LocalBoxFuture<'static, ()>) {
        self.reinstall();
    }
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send + 'static>) {
        self.reinstall();
    }
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×SpawnerRead; kind=ship-gate; mechanism=inline spawn_local replaces the slot without BorrowMutError and subsequent resolution reaches replacement
#[test]
fn inline_local_spawner_can_reinstall_the_slot() {
    let reached = Arc::new(AtomicBool::new(false));
    install_spawner(Arc::new(Reinstall(reached.clone())));
    drop(spawn_local(async {}));
    assert!(
        reached.load(Ordering::SeqCst),
        "inline local callback must finish installation"
    );
    drop(spawn_local(async {}));
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×SpawnerRead; kind=ship-gate; mechanism=inline spawn_blocking replaces the slot without holding the registry read across user code
#[test]
fn inline_blocking_spawner_can_reinstall_the_slot() {
    let reached = Arc::new(AtomicBool::new(false));
    install_spawner(Arc::new(Reinstall(reached.clone())));
    spawn_blocking(|| {});
    assert!(
        reached.load(Ordering::SeqCst),
        "inline blocking callback must finish installation"
    );
    drop(spawn_local(async {}));
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×SpawnerInstall; kind=guard; mechanism=both install variants reject a foreign thread before it can create a local slot; same-thread replacement succeeds
#[test]
fn worker_cannot_install_its_own_spawner_in_either_variant() {
    install_spawner(Arc::new(Quiet));
    let (plain, waking, installed) = std::thread::spawn(|| {
        let plain = std::panic::catch_unwind(|| install_spawner(Arc::new(Quiet)));
        let waking =
            std::panic::catch_unwind(|| install_spawner_with_waker(Arc::new(Quiet), || {}));
        (
            plain.is_err(),
            waking.is_err(),
            openapp_async::spawner_installed(),
        )
    })
    .join()
    .unwrap();
    assert!(plain && waking && !installed, "worker installation must be refused before mutation: plain={plain}, waking={waking}, installed={installed}");
    install_spawner_with_waker(Arc::new(Quiet), || {});
    drop(spawn_local(async {}));
}
