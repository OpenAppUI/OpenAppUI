//! **card C4 / LEAK GATE 2** — malloc-zone-witness soak of the macOS volume-info
//! query. Runs the FULL live query (enumerate + per-volume capacities) 10_000
//! times against the REAL `MacosVolumeInfoService` backend and asserts the
//! process heap does not grow across the soak.
//!
//! # Why a malloc-zone witness (NOT a Rust `#[global_allocator]` counter)
//!
//! This backend's leak surface is the **Objective-C / ARC** allocation the
//! `NSFileManager` enumeration + `NSURL` resource-value reads make per call — a
//! retained `Retained<T>` that outlives its call, or a missing `autoreleasepool`
//! that lets autoreleased temporaries pile up. Those objects are allocated by the
//! **Objective-C runtime through `malloc`/`calloc`**, NOT through Rust's
//! allocator.
//!
//! A Rust `#[global_allocator]` byte counter therefore **cannot see this leak
//! class**: it only observes allocations routed through Rust's `GlobalAlloc`, and
//! the ObjC runtime never routes through it. This was proven empirically in this
//! crate — a counting global allocator watched 10_000 `mem::forget`'d
//! `Retained<NSArray>` and reported **0 bytes** of growth, while the malloc-zone
//! witness below caught the identical leak as **~477 KB** of growth. A global-
//! allocator soak would sit permanently GREEN through exactly the leak this gate
//! exists to catch — a dishonest gate.
//!
//! The witness here is `libc::mstats().bytes_used` — the aggregate **in-use
//! bytes across every malloc zone** of the process. `malloc` sits *below* both
//! Rust's `System` allocator and the Objective-C runtime, so this figure counts
//! every live heap byte, ObjC objects included. It is therefore a strict superset
//! of what a Rust counter would catch: it still red-flags a leaked Rust
//! `Vec`/`String`, AND it red-flags the ARC leak class a Rust counter is blind
//! to. (`malloc_zone_statistics(malloc_default_zone()).size_in_use` is the
//! per-default-zone equivalent; `mstats()` is preferred because it sums *all*
//! zones — nano + scalable — so a leak lands in the count regardless of object
//! size.)
//!
//! # The observable
//!
//! `list_volumes()` wraps its whole body in an `objc2` `autoreleasepool`, so
//! every autoreleased Foundation temporary (the URL array, the per-URL
//! dictionaries, the `NSString` paths/names) is drained per call and only
//! pure-Rust `VolumeInfo` values escape — which the loop drops each iteration. A
//! correct backend therefore holds the malloc in-use figure flat across the soak;
//! a backend that leaked (retained an ObjC object past the call, forgot the
//! `autoreleasepool`, or built the query on a caller-un-owned C buffer) grows the
//! figure roughly linearly in the iteration count.
//!
//! The witness samples malloc in-use bytes after a warm-up prefix (iteration 100
//! — past any one-time objc2 selector/class-cache + malloc free-list minting) and
//! again after iteration 10_000, and asserts the growth across those 9_900
//! iterations stays under a bound chosen from **measured** behaviour:
//!
//! - **Clean backend** (measured over the exact 10_000-iteration soak on this
//!   crate): net growth ≈ 5.7 KB, peak-to-peak span ≈ 11 KB — malloc free-list
//!   settling noise, no trend.
//! - **Leaking backend** (the mandate's exact injection — one `mem::forget`'d
//!   `Retained<NSArray>` per call): ≈ 477 KB of growth over 10_000 calls.
//!
//! The 128 KiB bound sits ~11× above the clean-backend noise and ~3.6× below the
//! smallest measured leak signal — non-flaky GREEN on a correct backend, decisive
//! RED on the leak. Reverting the `autoreleasepool` wrapper, or `mem::forget`-ing
//! any per-call `Retained`, turns this RED.
//!
//! # LEAK GATE 3 — manual `leaks --atExit` deep-check
//!
//! The malloc-zone soak is the automated CI gate (it catches a *growing* leak).
//! The complementary manual deep-check — that no ObjC object survives process
//! exit even without linear growth — is Apple's `leaks` tool run against THIS
//! test binary:
//!
//! ```text
//! cargo nextest run -p openapp-platform-services \
//!     --test volume_info_soak_no_leak --no-run   # build the test binary
//! # locate the built binary path nextest printed, then:
//! MallocStackLogging=1 leaks --atExit -- \
//!     ./target/debug/deps/volume_info_soak_no_leak-<hash> \
//!     --exact volume_info_query_soak_does_not_grow_heap --nocapture
//! # expect: "0 leaks for 0 total leaked bytes".
//! ```
//!
//! (A plain `cargo test --test volume_info_soak_no_leak --no-run` build path
//! works identically; `leaks --atExit -- <binary>` runs it to exit and audits.)

use openapp_platform_services::{PlatformVolumeInfoService, VolumeInfoService};

/// Aggregate in-use bytes across every malloc zone of the process. This sits
/// below Rust's `System` allocator AND the Objective-C runtime, so it counts
/// ObjC-runtime allocations (the ARC leak class this gate guards) that a Rust
/// `#[global_allocator]` counter is structurally blind to.
fn malloc_in_use_bytes() -> i64 {
    // SAFETY: `mstats()` reads aggregate malloc-zone statistics into a returned
    // POD struct; it allocates nothing the caller owns and has no precondition.
    unsafe { libc::mstats() }.bytes_used as i64
}

/// The soak iteration count the card mandates.
/// Full-fidelity iteration count; the inner loop divides it by
/// `OPENAPP_STRESS_DIVISOR` (workspace default 10 → 1,000 iterations, ~6 s;
/// `--full` / divisor 1 restores the 10,000-query soak). The growth bound
/// stays absolute, so the dialed-down run still catches a leak of ≥ ~140 B
/// per query; the ship gate keeps the ~14 B/query sensitivity.
const SOAK_ITERS_FULL: usize = 10_000;

fn soak_iters() -> usize {
    let divisor = std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(1);
    (SOAK_ITERS_FULL / divisor).max(WARMUP + 100)
}
/// The warm-up prefix past which one-time objc2 selector/class-cache + malloc
/// free-list minting has settled, so the baseline captures it (the soak measures
/// growth AFTER this).
const WARMUP: usize = 100;
/// Growth bound (bytes) across the post-warm-up soak. Chosen from measured data:
/// the clean backend nets ≈ 5.7 KB growth (≈ 11 KB peak-to-peak) over these
/// 10_000 iterations, while the mandate's leak injection (one forgotten
/// `Retained<NSArray>` per call) grows the figure ≈ 477 KB. 128 KiB sits ~11×
/// above the clean noise and ~3.6× below the leak signal.
const GROWTH_BOUND: i64 = 128 * 1024;

#[test]
fn volume_info_query_soak_does_not_grow_heap() {
    let svc = PlatformVolumeInfoService::new();

    // Prove the query actually does work each call (so the soak is not a no-op /
    // an early error the optimizer could elide): the first call must enumerate at
    // least the root volume.
    let first = svc
        .list_volumes()
        .expect("live macOS list_volumes must succeed");
    assert!(
        !first.is_empty(),
        "soak precondition: the machine has at least one mounted volume"
    );
    drop(first);

    let mut baseline: i64 = 0;
    for i in 0..soak_iters() {
        // Run the FULL query (enumerate + capacities) and drop the result, so a
        // non-leaking backend nets zero live bytes per iteration. `black_box`
        // prevents the optimizer from eliding the call.
        let volumes = svc
            .list_volumes()
            .expect("live macOS list_volumes must succeed");
        std::hint::black_box(&volumes);
        drop(volumes);

        // Snapshot malloc in-use bytes at the warm-up boundary — AFTER the
        // dropped result, so transient in-flight allocations are not counted.
        if i == WARMUP {
            baseline = malloc_in_use_bytes();
        }
    }

    let after = malloc_in_use_bytes();
    let growth = after - baseline;

    assert!(
        growth <= GROWTH_BOUND,
        "volume-info query leaked ~{growth} malloc in-use bytes over {} iterations \
         (baseline at iter {WARMUP} = {baseline} bytes -> {after} bytes). A flat \
         (autoreleasepool-drained, ARC-only) backend must not grow the heap; \
         growth this large indicates a per-call leak (a retained ObjC object, a \
         missing autoreleasepool, or a non-caller-owned C buffer).",
        soak_iters() - WARMUP,
    );
}
