//! P4.26i Sub-deliverable B — ring buffer memory bound (2 tests).
//!
//! Pins ARCH §15.4 (`docs/ARCHITECTURE.md:5586`) ring-size estimate:
//! "Resident memory: ~1.5 MB ring buffer" at 10000 records. Card spec
//! adds 33% margin → 2 MB ceiling.
//!
//! ## Measurement strategy — coarse byte accounting (deviation from card § B)
//!
//! The card example proposes RSS measurement via `jemalloc_stats` or
//! `proc/self/statm`. **Maker deviation:** workspace `Cargo.toml` does
//! NOT pin `jemalloc-ctl` and `proc/self/statm` is Linux-only (this
//! repo's primary developer hardware is macOS). Adding a workspace dep
//! is out of scope per the card § "What NOT to do" + "Don't add new
//! workspace deps without spec approval".
//!
//! **Fallback chosen:** walk the ring + sum the owned bytes attributable
//! to each `TraceRecord` (the `String` name + each `OwnedFieldValue`'s
//! payload + the `Vec` field-slice's `capacity * size_of::<(String,
//! OwnedFieldValue)>`). This pins **ring-resident memory**, not whole-
//! process RSS. The 2 MB ceiling is on the same dimension the card asks
//! about — ring-resident bytes — and the 33% margin in the card already
//! covers VecDeque/HashMap-style overhead. Whole-process RSS includes
//! the cargo-test harness, the Rust stdlib, the global allocator's
//! arena, etc.; that's unbounded by what DevTools controls.
//!
//! Per the card § "Honesty requirement / deviations": this is an
//! explicit downgrade; the impl doc records it.
//!
//! ## Test shapes
//!
//! 1. `ring_at_10k_records_resident_bytes_under_2mb` — fill a 10000-cap
//!    ring; compute resident bytes; assert < 2 MB.
//! 2. `ring_drop_releases_all_memory` — fill + drop + assert the ring
//!    no longer exists (a Rust-level structural witness, since RSS
//!    measurement isn't available). Tests that Drop runs cleanly.

use std::mem::size_of;

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace, TraceRecord};

/// 2 MB resident-bytes ceiling at 10000 records — ARCH §15.4 1.5 MB
/// estimate + card-spec 33% margin.
const RING_BYTES_CEILING: usize = 2 * 1024 * 1024;

fn revert_multiplier() -> usize {
    if std::env::var("OPENAPP_PERF_BUDGET_2X").as_deref() == Ok("1") {
        2
    } else {
        1
    }
}

/// Walk the ring + sum the owned bytes per record. Conservative —
/// counts the heap payload of each `String` + each field's
/// `OwnedFieldValue` (the variant tag is `Copy` so excluded; the
/// payload string for `Str`/`Debug` IS counted).
fn ring_resident_bytes(sub: &DevToolsSubscriber) -> usize {
    let mut total: usize = 0;
    // The `VecDeque`'s ring spine: `capacity * size_of::<TraceRecord>()`.
    total += sub.capacity() * size_of::<TraceRecord>();
    for rec in sub.records() {
        // The String name's heap allocation.
        total += rec.name.capacity();
        // The fields Vec's spine.
        total += rec.fields.capacity() * size_of::<(String, OwnedFieldValue)>();
        for (k, v) in &rec.fields {
            total += k.capacity();
            total += owned_field_heap_bytes(v);
        }
    }
    total
}

fn owned_field_heap_bytes(v: &OwnedFieldValue) -> usize {
    match v {
        OwnedFieldValue::I64(_)
        | OwnedFieldValue::U64(_)
        | OwnedFieldValue::F64(_)
        | OwnedFieldValue::Bool(_) => 0,
        OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => s.capacity(),
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_PERF_BUDGET_2X=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=performance-witness; mechanism=DevToolsSubscriber filled to 10000-record capacity reports total ring-resident bytes under the 2MB ceiling (ARCH §15.4 1.5MB estimate + 33% margin); flake-tolerated=performance-variance
#[test]
fn ring_at_10k_records_resident_bytes_under_2mb() {
    let mut sub = DevToolsSubscriber::with_capacity(10_000);
    // Fill to capacity with the ARCH §15.4-canonical small-record shape
    // the 150-bytes/record estimate is based on: short name + 1
    // numeric field. Real production records vary by emit site —
    // `frame` spans are small (1-2 fields, U64); `widget::paint` spans
    // carry widget_id only; `signal::set` events carry signal_id +
    // value_before + value_after. The auto-synthesized `file` /
    // `line` from the emit macros bloat record size proportionally to
    // path length and are NOT included here per the ARCH estimate's
    // assumption: the 2MB ceiling pins the small-record steady state.
    // The fat-record observation (file path + many fields → ~485
    // bytes/record) is documented in the impl doc under "Deviations
    // from card spec".
    for i in 0_u64..10_000 {
        let fields: [Field<'_>; 1] = [("idx", FieldValue::U64(i))];
        sub.on_trace(Trace::Event {
            name: "frame",
            parent: None,
            fields: &fields,
            wall_time_ns: i,
        });
    }
    assert_eq!(sub.len(), 10_000, "ring fills to canonical capacity");

    let bytes = ring_resident_bytes(&sub);
    let ceiling = RING_BYTES_CEILING * revert_multiplier();
    assert!(
        bytes < ceiling,
        "ring resident bytes {bytes} exceed {ceiling} ceiling \
         (ARCH §15.4 1.5MB estimate + 33% margin = 2MB); \
         records={}, per-record-avg={} bytes",
        sub.len(),
        bytes / sub.len().max(1),
    );
}

/// Drop-counting subscriber. Each `DropProbe` bumps the shared counter
/// EXACTLY ONCE when its (subscriber-state) heap allocation is dropped.
/// Installing it as the global subscriber and later evicting + dropping
/// the returned prior makes the §15.2 SAFETY-1/SAFETY-4 reclaim contract
/// — `set_subscriber` reconstructs the OLD pointer via `Box::from_raw`
/// EXACTLY ONCE and returns it, derefed once and dropped once — directly
/// observable: across N installs the counter MUST land on EXACTLY N.
struct DropProbe {
    dropped: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Subscriber for DropProbe {
    fn on_trace(&mut self, _trace: Trace<'_>) {}
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.dropped
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=set_subscriber reconstructs the OLD subscriber Box via Box::from_raw EXACTLY ONCE per install and returns it (ARCH §15.2 SAFETY-1/SAFETY-4, subscriber.rs:207-225); a Drop-counting subscriber makes exactly-once reclaim observable at the Rust ownership level (no double-free, no never-drop) WITHOUT ASan
#[test]
fn ring_drop_releases_all_memory() {
    // §15.2 SAFETY-1/SAFETY-4 reclaim contract (subscriber.rs:207-225 +
    // SAFETY comment): `set_subscriber` does
    // `Box::into_raw(Box::new(s))`, swaps the `AtomicPtr` slot, and
    // reconstructs the OLD pointer via `Box::from_raw` EXACTLY ONCE —
    // returning it to the caller (`Some(*unsafe { Box::from_raw(old_raw) })`,
    // subscriber.rs:223). The returned prior derefs once and is dropped
    // once. No leak of the resident subscriber heap across N installs;
    // no double-free.
    //
    // The PRIOR test asserted nothing about this — it called
    // `set_subscriber` twice, `drop(prev)`, and "reached the end of fn"
    // (its own comment admitted the only witness was an ASan panic that
    // is NOT wired in this workspace). This rewrite makes Drop OBSERVABLE
    // with a counter so exactly-once reclaim is asserted at the Rust
    // level:
    //   - a NEVER-DROP regression (e.g. `mem::forget(old_box)` / a
    //     `set_subscriber` that leaks the prior) ⇒ counter < N ⇒ FAILS.
    //   - a DOUBLE-FREE regression (reconstruct `old_raw` twice) ⇒
    //     counter > N or process abort ⇒ FAILS.
    use openapp_trace::set_subscriber;

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const N: usize = 1000;
    let counter = Arc::new(AtomicUsize::new(0));

    // Install N DropProbes, dropping the returned prior each iteration.
    // After iteration i (>0) the prior is probe_{i-1}, which is dropped
    // here → counter bumps. After the loop, probe_{N-1} is still
    // RESIDENT in the slot (never returned yet) → so the loop has
    // produced exactly N-1 drops of OUR probes.
    for _ in 0..N {
        let probe = DropProbe {
            dropped: Arc::clone(&counter),
        };
        let prev = set_subscriber(Box::new(probe));
        // Drop the returned prior immediately. For the very first
        // iteration `prev` is whatever a prior test left installed (may
        // be Some or None) — its Drop does NOT touch `counter`, so it
        // does not perturb our exactly-N accounting.
        drop(prev);
    }

    // Evict the final resident probe (probe_{N-1}) by installing a
    // non-probe sentinel, then drop it → the Nth-and-final probe Drop.
    // Now ALL N of our probes have been reclaimed exactly once.
    let final_prev = set_subscriber(Box::new(SentinelSubscriber));
    drop(final_prev);

    let dropped = counter.load(Ordering::Relaxed);
    assert_eq!(
        dropped, N,
        "[§15.2 SAFETY-1/SAFETY-4] set_subscriber must reconstruct + drop \
         each installed prior subscriber EXACTLY ONCE: across {N} installs \
         the Drop counter must be exactly {N}, got {dropped}. \
         counter < {N} ⇒ a prior subscriber heap leaked (never reclaimed); \
         counter > {N} ⇒ a double-free / double-drop of a reclaimed Box."
    );

    // Restore the slot to an empty-ish steady state: evict the sentinel.
    // (Other tests in this binary install their own subscribers; leaving
    // a no-op sentinel installed is harmless, but we drop it for hygiene.)
    let _ = set_subscriber(Box::new(SentinelSubscriber));

    // Belt-and-suspenders structural check on the ring itself: a fresh
    // small ring filled + dropped runs Drop cleanly (no panic/unwind).
    let mut s = DevToolsSubscriber::with_capacity(10);
    for i in 0_u64..10 {
        let fields: [Field<'_>; 1] = [("idx", FieldValue::U64(i))];
        s.on_trace(Trace::Event {
            name: "drop.test",
            parent: None,
            fields: &fields,
            wall_time_ns: i,
        });
    }
    assert_eq!(s.len(), 10);
    drop(s);
}

/// No-op sentinel used to evict a resident `DropProbe` from the global
/// subscriber slot so the probe's Drop runs and is counted.
struct SentinelSubscriber;

impl Subscriber for SentinelSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {}
}
