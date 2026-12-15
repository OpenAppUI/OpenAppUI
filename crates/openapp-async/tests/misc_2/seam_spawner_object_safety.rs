//! E1 OBJECT-SAFETY WITNESS — `Arc<dyn Spawner>` coerces (the `install_spawner`
//! surface rests on it), and the trait is stored in a `thread_local!` (NOT a
//! `Sync`-demanding process-global `static`-of-`Arc`).
//! Card: P5.0.2.  Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! is_red = false — a compile-then-behave seam: the API-shape gap (no trait yet)
//! manifests only as a COMPILE ERROR before P5.0.1 lands; there is no RED runtime
//! state to drive before the trait exists. The witness gates on the compiler
//! ACCEPTING the `Arc<dyn Spawner>` coercion once the trait is object-safe; the
//! storage-shape half (thread-affine, NOT a process-global `static`) is pinned at
//! runtime by the companion guard (b) in `seam_spawner_thread_affinity_guard.rs`.

use openapp_async::Spawner;
use std::sync::Arc;

struct LocalImpl;
impl Spawner for LocalImpl {
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {}
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {}
}

#[test]
fn arc_dyn_spawner_is_object_safe() {
    // Pins object-safety: the two `&self` methods keep the trait object-safe.
    // Adding a generic / `Self: Sized` method to `Spawner` later BREAKS this line
    // (the `dyn Spawner` coercion stops type-checking) — that is the contract this
    // witness guards: the `install_spawner(Arc<dyn Spawner>)` surface only exists
    // because the trait stays object-safe.
    let spawner: Arc<dyn Spawner> = Arc::new(LocalImpl);
    let _ = spawner;
}
