//! ASYNC-AUDIT-FIX WITNESS (finding A2, docs/openapp-async-deficiency.md) —
//! the umbrella re-exports the `openapp-async` user surface, so every
//! spelling ARCH §13.2/§13.3 uses (`openapp::executor::spawn_local`,
//! `openapp::tokio_spawner()`, `openapp::main_thread_post`, …) exists and
//! IS the openapp-async item, and `openapp::WidgetApp` carries the §13.2
//! `with_spawner` builder.
//!
//! RED STATE (verified by inspection 2026-06-10 against commit 6127d37):
//! this file did NOT COMPILE against the unwired tree — `crates/openapp/
//! src/lib.rs` never named `openapp_async` (the `Cargo.toml:16` dependency
//! edge was dead), so every `openapp::`-path below was E0425/E0432, and
//! `WidgetApp::with_spawner` was E0599. That API-absence IS the umbrella
//! half of finding A2. NOTE: the authoring sandbox cannot build this crate
//! (winit macOS pin + skia prebuilt fetch); the red/green flip is validated
//! by the macOS CI run, not by an in-sandbox execution.
//!
//! ## Compilation IS the assertion (house style:
//! `seam_api_stability_reexport_surface.rs`)
//!
//! Each named symbol resolves through the umbrella's `pub use` chain; the
//! type-identity lines additionally pin that the umbrella items are the
//! `openapp_async` items (not parallel shims) by naming BOTH crate paths
//! in one coercion. A small runtime check exercises `noop_spawner`'s
//! documented synchronous `spawn_blocking` through the umbrella path.
//!
//! NO INSTALL IN THIS FILE: the openapp-async proxy global is a
//! first-install-wins `OnceLock`, and `openapp::WidgetApp::new` performs
//! the production default install. This surface witness deliberately stays
//! install-free so it cannot order-couple with the behavioral sibling
//! (`seam_async_frame_loop_drain.rs`, its own process/binary).

#![forbid(unsafe_code)]

use std::sync::Arc;

/// §13.2 trait + concrete-type surface: the umbrella names are the
/// openapp-async items. Each `fn` body is a compile-time identity pin.
#[test]
fn umbrella_async_types_are_the_openapp_async_items() {
    // `openapp::Spawner` IS `openapp_async::Spawner` — one Arc, both paths.
    fn _spawner_identity(s: Arc<dyn openapp_async::Spawner>) -> Arc<dyn openapp::Spawner> {
        s
    }
    // `openapp::MainThreadProxy` IS `openapp_async::MainThreadProxy`.
    fn _proxy_identity(p: openapp_async::MainThreadProxy) -> openapp::MainThreadProxy {
        p
    }
    // `openapp::LocalBoxFuture` IS the settled non-Send alias (A4 fold).
    fn _local_box_future_identity(
        f: openapp_async::LocalBoxFuture<'static, ()>,
    ) -> openapp::LocalBoxFuture<'static, ()> {
        f
    }
}

/// §13.2/§13.3 free-fn + factory surface reaches via the umbrella alone,
/// with the openapp-async signatures.
#[test]
fn umbrella_async_free_fns_and_factories_reachable() {
    // Factories return the trait object the install fns accept.
    let _: fn() -> Arc<dyn openapp::Spawner> = openapp::noop_spawner;
    let _: fn() -> Arc<dyn openapp::Spawner> = openapp::tokio_spawner;
    #[cfg(feature = "async-smol")]
    let _: fn() -> Arc<dyn openapp::Spawner> = openapp::smol_spawner;

    // Install variants (the A3 public waker seam included).
    let _: fn(Arc<dyn openapp::Spawner>) = openapp::install_spawner;
    fn _takes_install_with_waker() {
        // Name-resolution + bound pin: the waker parameter is
        // `impl Fn() + Send + Sync + 'static` (generic — pinned by this
        // well-typed call shape rather than a fn-pointer coercion).
        if false {
            openapp::install_spawner_with_waker(openapp::noop_spawner(), || {});
        }
    }

    // Spawn + post free fns (generic — pinned by well-typed call shapes
    // behind `if false`, never executed: no spawner/proxy needed).
    if false {
        drop(openapp::executor::spawn_local(async {}));
        openapp::executor::spawn_blocking(|| {});
        openapp::main_thread_post(|| {});
    }

    // Frame-loop seams (§13.3 drain + the A2 non-panicking variants).
    let _: fn() = openapp::drain_main_thread_queue;
    let _: fn() -> bool = openapp::try_drain_main_thread_queue;
    let _: fn() -> bool = openapp::has_queued_main_thread_work;

    // The application prelude carries scope-owned operations. Raw spawn
    // functions require the explicit executor module above.
    {
        use openapp::prelude::*;
        fn _prelude_spawner(s: Arc<dyn Spawner>) -> Arc<dyn openapp_async::Spawner> {
            s
        }
        if false {
            let owner = SignalScope::new();
            let _read = owner.resource(|| (), |()| async { Ok::<_, String>(()) });
            let save = owner.mutation(|()| async { Ok::<_, String>(()) });
            save.submit(());
            let task = owner.task(
                ProgressDelivery::Latest,
                |(), _: ProgressSender<()>| async { Ok::<_, String>(()) },
                |_| {},
            );
            task.submit(());
            main_thread_post(|| {});
        }
    }
}

/// `WidgetApp::with_spawner` — the §13.2 builder — exists on the umbrella
/// `WidgetApp` newtype with the chainable shape. Compile-only (`if false`):
/// constructing a `WidgetApp` requires the signal runtime's singleton
/// thread and performs the production default install, both of which
/// belong to the behavioral sibling test, not this surface pin.
#[test]
fn widget_app_with_spawner_builder_exists() {
    fn _chain_shape() {
        if false {
            let _app: openapp::WidgetApp =
                openapp::WidgetApp::new(|| openapp::WidgetApp::root(openapp::text("surface pin")))
                    .with_spawner(openapp::tokio_spawner());
        }
    }
}

/// Runtime smoke through the umbrella path only: `noop_spawner`'s
/// documented `spawn_blocking` runs synchronously on the caller (§13.2
/// reference-impl contract). Calls the Spawner TRAIT method directly on
/// the factory's return — no global install, no free-fn dispatch.
#[test]
fn umbrella_noop_spawner_spawn_blocking_is_synchronous() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let sp = openapp::noop_spawner();
    static RAN: AtomicBool = AtomicBool::new(false);
    sp.spawn_blocking(Box::new(|| {
        RAN.store(true, Ordering::SeqCst);
    }));
    assert!(
        RAN.load(Ordering::SeqCst),
        "noop_spawner.spawn_blocking must run the closure synchronously on \
         the caller (§13.2 reference-impl contract), reached via the \
         umbrella re-export alone"
    );
}

/// Reachability-sweep fold: the async surface additions that post-dated the
/// original A2 witness reach via the umbrella alone with the openapp-async
/// signatures — the non-panicking capability probe `spawner_installed`, the
/// cooperative-cancel `spawn_blocking_cancellable` (returns the umbrella-
/// reexported `CancelFlag`), and the §13.3 awaitable worker-offload bridge
/// `unblock` / `unblock_cancellable`. Compile-only pins: `if false` bodies
/// (the offload fns are generic on the worker output `T`, pinned by a
/// well-typed call shape) plus the direct fn-pointer coercion for the
/// non-generic probe. No spawner is installed in this file (see the module
/// header) — nothing here executes a spawn.
#[test]
fn umbrella_async_offload_and_probe_surface_reachable() {
    // Non-panicking capability probe (§13.2) — direct fn-pointer coercion.
    let _: fn() -> bool = openapp::spawner_installed;

    // Type-identity pin: `openapp::CancelFlag` IS `openapp_async::CancelFlag`
    // (one value, both paths) — the type the cancellable spawn/offload hand back.
    fn _cancel_flag_identity(f: openapp_async::CancelFlag) -> openapp::CancelFlag {
        f
    }

    if false {
        // `spawn_blocking_cancellable<F: FnOnce(CancelFlag) + Send>` returns the
        // cooperative-cancel flag, reached via the umbrella path alone.
        let _flag: openapp::CancelFlag =
            openapp::executor::spawn_blocking_cancellable(|_f: openapp::CancelFlag| {});

        // §13.3 awaitable bridge (generic on worker output `T`): `unblock` for
        // the plain form, `unblock_cancellable` for the `CancelFlag`-cooperative
        // form. Well-typed call shapes pin name-resolution + bounds.
        let _fut = openapp::unblock(|| 6_u8 * 7);
        let _fut_c = openapp::unblock_cancellable(|_f: openapp::CancelFlag| 6_u8 * 7);
    }

    // Prelude carries the §13.3 offload bridge beside the §13.2 spawn surface.
    {
        use openapp::prelude::*;
        if false {
            let _fut = unblock(|| 6_u8 * 7);
            let _fut_c = unblock_cancellable(|_f: openapp::CancelFlag| 6_u8 * 7);
        }
    }
}

#[cfg(feature = "async-tokio")]
#[test]
fn scope_owned_worker_progress_runs_on_tokio_without_a_timer() {
    scope_owned_worker_progress(openapp::tokio_spawner);
}

#[cfg(feature = "async-smol")]
#[test]
fn scope_owned_worker_progress_runs_on_smol_without_a_timer() {
    scope_owned_worker_progress(openapp::smol_spawner);
}

/// Both runtimes exercise the same bounded worker delivery and retirement contract.
#[cfg(any(feature = "async-tokio", feature = "async-smol"))]
fn scope_owned_worker_progress(spawner: fn() -> std::sync::Arc<dyn openapp::Spawner>) {
    openapp_test_worker::on_main(move || {
        use openapp::prelude::*;
        use std::{cell::RefCell, rc::Rc};
        openapp::install_spawner(spawner());
        let owner = SignalScope::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let task = owner.task(
            ProgressDelivery::Ordered(2),
            |(), progress: ProgressSender<u32>| async move {
                openapp::unblock(move || {
                    for n in 0..128 {
                        progress.send_blocking(n).unwrap();
                    }
                })
                .await;
                Ok::<_, String>(())
            },
            {
                let seen = seen.clone();
                move |n| seen.borrow_mut().push(n)
            },
        );
        assert!(task.submit(()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while task.pending_signal().get() && std::time::Instant::now() < deadline {
            openapp::drain_main_thread_queue();
            std::thread::yield_now();
        }
        assert_eq!(task.state_signal().get(), TaskState::Succeeded(()));
        assert_eq!(*seen.borrow(), (0..128).collect::<Vec<_>>());
        drop(owner);
        assert_eq!(task.phase_signal().get(), TaskPhase::Retired);
        assert!(!task.submit(()));
    });
}
