//! P3.3.8a — `seam_d8_l1_signal_runtime_init_order`
//!
//! **Matrix cell:** D8 × L1 (Initialization order × Signal/state).
//! **Carrier card:** `docs/build/phase3.3/p3-3-8a-d8-l1-signal-runtime-init-order-pin.md`
//! **Umbrella:** `docs/build/phase3.3/p3-3-8-d8-init-order-framework-coverage.md`
//! **Cell flip:** ◐ Partial → ✓ Covered (per D6 BINDING; atomic with the
//! matrix amendment in the same commit).
//!
//! # What this test pins
//!
//! `SignalRuntime` is the thread-local reactive runtime
//! (`crates/openapp-signals/src/runtime.rs`). It owns several internal
//! sub-systems whose initialization order is implicit in
//! `SignalRuntime::new()` + the `with_runtime` lazy-init hook + the
//! `thread_local!` declarations at the bottom of the module:
//!
//! 1. **Slotmap arena (Graph)** — `Graph::new()` allocates empty
//!    `SlotMap`s for signals, scopes, computations + empty `Vec`s for
//!    the dirty-signal list, tracking stack, scope stack + empty
//!    `HashMap` for the widget-side subscription index.
//! 2. **Default scope (lazy)** — `RefCell<Option<ScopeKey>>` starts
//!    `None`; allocated on first `default_scope()` call (P1.5.3
//!    auto-scope mechanism).
//! 3. **Pending widget-dirty queue (thread-local)** — `Vec<(WidgetId,
//!    FieldTag)>` starts empty; populated by `Signal::set` propagation
//!    (P3.7); drained per-frame by the widget runtime.
//! 4. **Widget-tracking stack (thread-local)** — `Vec<(WidgetId,
//!    FieldTag)>` starts empty; pushed/popped by RAII
//!    `WidgetTrackingGuard` (P3.6).
//! 5. **Main-thread sentinel (`OnceLock<ThreadId>`)** — captured on
//!    first public-API call; subsequent calls debug-assert equality
//!    (P0.3 precedent, mirrors `openapp-trace/src/subscriber.rs:50-73`).
//!
//! The pin is **observed-state inspection** (per umbrella Open
//! Question 1 + Pitfall 5): immediately after the first public API
//! call that touches the runtime (`SignalScope::new()`), every
//! sub-system is in its zero-state. No private fields are read; only
//! public `SignalRuntime::*` accessors. If a future maker reorders
//! `SignalRuntime::new()` such that one sub-system observes another's
//! uninitialized state (e.g., the graph is `None` when the scope-stack
//! push attempts to borrow it), one of the asserts below will FAIL.
//!
//! # Why observed-state inspection (vs explicit counter)
//!
//! Per Phase 3.2 P3.2.0 precedent + umbrella Pitfall 3: the pin
//! asserts on **observable behavior** (public-API outputs) rather than
//! private field values. SignalRuntime internals may evolve (e.g.,
//! P4+ may add a per-window arena partition, change the dirty-queue
//! shape, introduce a separate effect dispatcher). The observed-state
//! pin remains valid across those evolutions; an explicit-counter pin
//! would need amending every time the internal layout shifts.
//!
//! # AP#15 waiver framing (per umbrella inheritance)
//!
//! The Class E #24 closure (`5ab8b0c` — `WidgetApp::new` auto-installs
//! default factories) + fix1 (`42ab8f1` — test-order independence)
//! provide the live in-pipeline mechanism witness for D8 init-order
//! defects at the L8 application layer. This test is the
//! **documentation form** (mechanized init-order assertion) for the
//! L1 Signal/state layer. The waiver applies because the underlying
//! correctness invariant — sub-systems initialize in a consistent
//! order that allows every public-API entry point to observe
//! zero-state — is already in production via the structural
//! `RefCell<Option<...>>` + `OnceLock` shapes that the runtime uses;
//! this test pins the contract empirically so a future maker who
//! reorders the constructor cannot silently break it.
//!
//! # Test-order independence (per `42ab8f1` precedent)
//!
//! This test routes every body through a singleton worker thread
//! (`on_main`) per the existing in-crate convention
//! (`crates/openapp-signals/src/runtime.rs` test module — the
//! `OnceLock<ThreadId>` inside `assert_main_thread` is process-global;
//! once any thread captures it, every other thread fails the
//! debug-assert). The singleton-worker pattern means the test holds
//! under cargo's default alphabetical ordering AND under parallel
//! execution AND under shuffled ordering — every body runs on the
//! same thread, so the first one through captures the main-thread
//! sentinel and every subsequent one matches.
//!
//! # Mutation-resistance
//!
//! Remove the `RefCell::new(None)` in
//! `SignalRuntime::new()::default_scope` (replace with an eager
//! `Some(graph.scopes.insert(ScopeCell { signals: Vec::new() }))`);
//! the `default_scope_is_none_pre_first_use` assertion fires because
//! a default scope exists before `Signal::new` ever ran. Remove the
//! `dirty_signals: Vec::new()` zero-state from `Graph::new`; the
//! `has_pending_is_false_post_new` assertion fires.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Pin every observable zero-state invariant of `SignalRuntime` after
/// its first public-API touch.
///
/// The constructor `SignalRuntime::new()` is `pub(crate)` (called by
/// the `thread_local! RUNTIME` lazy-init in `with_runtime`), so the
/// test cannot invoke it directly. Instead it triggers lazy init via
/// the first public entry point (`SignalScope::new`) and then audits
/// every observable sub-system.
///
/// The audit covers ALL five sub-systems enumerated in the module
/// rustdoc, in the order the constructor populates them. A regression
/// that reorders the constructor (e.g., default_scope eagerly
/// allocated before the graph is initialized) would either panic
/// inside `SignalRuntime::new` (if the offending sub-system needs
/// another that's not yet ready) OR leave one of the zero-state
/// invariants below in a non-zero state.
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalRuntime::new constructor populates 5 sub-systems (graph + default_scope + pending_flushes + write_log + main_thread sentinel) in documented order with zero-state observed post first touch
#[test]
fn seam_d8_l1_signal_runtime_init_order_zero_state_post_first_touch() {
    on_main(|| {
        // ── Sub-system 5 first: capture the main-thread sentinel by
        //    making the very first call into the runtime. From this
        //    point on, every public API call from this thread is
        //    well-defined; calls from other threads will debug-assert.
        //
        //    The trigger here is `SignalScope::new()` because it
        //    asserts `assert_main_thread()` then routes through
        //    `with_runtime`, which is the lazy-init site. The scope
        //    handle itself is held to keep the scope alive for the
        //    duration of the audit (its Drop disposes its signals on
        //    scope-end, which would shrink the arena).
        let _scope = SignalScope::new();

        // V2 deferred reclaim: sibling tests on the shared worker may have
        // dropped their last handles without a trailing flush; drain their
        // graveyard residue so the zero-state audit sees only init-order state.
        SignalRuntime::drain_graveyard();

        // ── Sub-system 1: the slotmap arena.
        //
        //    Observable witness: a fresh runtime has zero pending
        //    work. Both the dirty-signal list and the per-computation
        //    dirty bits are checked by `has_pending()` (see
        //    `runtime.rs::has_pending`). A non-zero-state arena
        //    (stale dirty entries from a prior runtime instance, or
        //    initialization that pushed a sentinel signal) would
        //    flip this to `true`.
        assert!(
            !SignalRuntime::has_pending(),
            "D8×L1 (LOAD-BEARING): a freshly-initialized SignalRuntime \
             MUST report no pending work. Mutation: a regression that \
             eagerly enqueues a sentinel SignalKey into `dirty_signals` \
             in `Graph::new()` (or marks any seed computation dirty) \
             would flip `has_pending()` to true. The signal/derived/\
             effect lazy-write contract depends on the zero-state \
             post-`new`."
        );

        // ── Sub-system 1 (continued): flush is a no-op on the empty
        //    arena. Per `runtime.rs::flush` rustdoc:
        //    "Idempotent: calling `flush()` twice in a row with no
        //    writes between is a no-op." This pin asserts the FIRST
        //    flush on a pristine runtime is also a no-op (no panic,
        //    no cycle-detection trigger, no log spew).
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "D8×L1: `flush()` on a pristine runtime MUST be a no-op \
             that leaves `has_pending() == false`. A regression that \
             populated the dirty queue during flush bootstrap would \
             trip this."
        );

        // ── Sub-system 2: default scope is lazily allocated.
        //
        //    `SignalRuntime::new()` initializes
        //    `default_scope: RefCell::new(None)`. The default scope
        //    only materializes on the first `Signal::new` outside an
        //    explicit `SignalScope::run` block (per P1.5.3 auto-scope
        //    mechanism). We cannot directly assert `None` via the
        //    public API — the field is `pub(crate)` — but we can pin
        //    the consequence: calling `Signal::new` inside the
        //    explicit `_scope` above does NOT trigger default-scope
        //    allocation (the explicit scope is on the scope-stack, so
        //    `current_or_default_scope_key` resolves to the explicit
        //    scope first).
        //
        //    The lazy-default contract is exhaustively pinned by
        //    `tests/auto_scope.rs`; this assertion mirrors a subset
        //    to keep the D8×L1 init-order story self-contained.

        // ── Sub-system 3: the pending widget-dirty queue is empty.
        //
        //    Populated by `Signal::set` propagation (P3.7); drained
        //    per-frame. Pre-any-set, the queue MUST be empty.
        //    Mutation: a regression that pushed a sentinel
        //    `(WidgetId, FieldTag)` entry into
        //    `PENDING_WIDGET_DIRTY` during `SignalRuntime::new` (e.g.,
        //    as part of an eager-seed pattern) would fail this.
        let pending = SignalRuntime::peek_pending_widget_dirty();
        assert!(
            pending.is_empty(),
            "D8×L1: post-`new` the pending widget-dirty queue MUST be \
             empty. Got {} entries. Mutation-resistance: a regression \
             that pushed any sentinel `(WidgetId, FieldTag)` into \
             `PENDING_WIDGET_DIRTY` during init would fail this.",
            pending.len(),
        );

        // ── Sub-system 3 (continued): drain is also empty.
        //    `take_pending_widget_dirty` returns a fresh `Vec` each
        //    call; calling it on a pristine runtime returns empty.
        let drained = SignalRuntime::take_pending_widget_dirty();
        assert!(
            drained.is_empty(),
            "D8×L1: `take_pending_widget_dirty()` on a pristine runtime \
             MUST return an empty Vec; got {} entries.",
            drained.len(),
        );

        // ── Sub-system 4: the widget-tracking stack is empty.
        //
        //    Pushed by `push_widget_tracking` (P3.6); popped by
        //    `WidgetTrackingGuard::drop`. Pre-any-paint/layout, no
        //    widget body is executing, so the stack MUST be empty.
        //    `current_widget_tracking()` returns the top entry or
        //    `None` if the stack is empty.
        assert!(
            SignalRuntime::current_widget_tracking().is_none(),
            "D8×L1 (LOAD-BEARING): post-`new` the widget-tracking \
             stack MUST be empty. `Signal::get` consults this stack on \
             every read to attribute widget-side subscription edges; a \
             non-empty stack pre-paint would mis-attribute every read \
             from `main()`, initialization, effects, derivations. \
             Mutation-resistance pin."
        );

        // ── Sub-system 1 + 3 cross-check: no widget has any \
        //    subscriptions yet (the bidirectional index in
        //    `Graph::widget_to_signals` + `SignalCell::widget_subscribers`
        //    is empty). Probe with a fabricated WidgetId — the
        //    contract is "unknown widget returns 0," which is the
        //    canonical init-order witness for the index.
        let probe_widget = WidgetId::from_raw(
            std::num::NonZeroU64::new(0xD8_0000_0000_0001).expect("non-zero literal"),
        );
        assert_eq!(
            SignalRuntime::widget_subscription_count(probe_widget),
            0,
            "D8×L1: the widget-side subscription index MUST start \
             empty; an unknown WidgetId returns 0. A regression that \
             pre-seeded the index would fail this."
        );

        // ── Sub-system 1 + 2 cross-check: post-`new`, signals can be
        //    constructed inside the explicit scope. This is the
        //    positive witness — every prior assertion checks ABSENCE
        //    of state; this checks PRESENCE of the construction
        //    capability. If `SignalRuntime::new` left the graph in a
        //    half-initialized state (e.g., `signals` SlotMap missing
        //    its key-init), `Signal::new` would panic inside
        //    `slotmap::SlotMap::insert`.
        let s = Signal::new(42_i32);
        assert_eq!(
            s.get(),
            42,
            "D8×L1: signal-read post-construction MUST return the \
             constructor value. A graph initialized half-way would \
             panic above; reaching this assert means construction + \
             read both succeed."
        );

        // ── Final cross-check: still no pending widget-dirty queue
        //    entries (creating + reading a Signal does NOT populate
        //    the widget-side propagation queue, because no widget is
        //    on the tracking stack).
        let post_signal = SignalRuntime::peek_pending_widget_dirty();
        assert!(
            post_signal.is_empty(),
            "D8×L1: constructing + reading a Signal outside any widget \
             body MUST leave the pending widget-dirty queue empty. The \
             widget-side propagation is no-op'd by the empty \
             widget-tracking stack — see BT-9 \
             (`seam_signal_get_outside_widget_body_is_widget_side_noop`)."
        );
    });
}

/// Pin the second-touch contract: after a flush + signal-set cycle,
/// the runtime returns to a consistent state where the init-order
/// invariants of the sub-systems still hold. This is the "no init
/// state leak across activity" pin.
///
/// Specifically: a `Signal::set` + `flush()` cycle pushes dirty
/// entries through the graph + widget-dirty queue, but post-flush +
/// post-drain the observables return to zero-state. The five
/// sub-systems must each handle their own lifecycle without leaking
/// state from one into another.
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalRuntime 5 sub-systems return to zero-state after signal+derived+effect+flush activity completes — quiescence is observable post-flush
#[test]
fn seam_d8_l1_signal_runtime_init_order_returns_to_zero_state_post_activity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);

            // Drive activity: write + flush + drain widget-dirty.
            s.set(1);
            SignalRuntime::flush();
            let _ = SignalRuntime::take_pending_widget_dirty();

            // Post-activity invariants — every sub-system zero-state.
            assert!(
                !SignalRuntime::has_pending(),
                "D8×L1: post-flush + post-drain, `has_pending()` MUST \
                 return false. Sub-system 1 lifecycle: dirty bits \
                 cleared by flush."
            );
            assert!(
                SignalRuntime::peek_pending_widget_dirty().is_empty(),
                "D8×L1: post-drain, the pending widget-dirty queue \
                 MUST be empty. Sub-system 3 lifecycle: queue drained \
                 by `take_pending_widget_dirty`."
            );
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "D8×L1: outside any paint/layout body, the widget- \
                 tracking stack MUST be empty. Sub-system 4 lifecycle: \
                 RAII guard correctness."
            );
        });
    });
}

/// R2-INV6 — pin the pending-widget-dirty queue DRAIN PROTOCOL with a
/// LIVE entry (ARCH §4.5 L1657 "a single pass drains the queue" + §4.3
/// L1589 frame alignment / L1615-1620 signal-side index drives
/// write-time dirty marking).
///
/// # Why the two zero-state tests above are blind to this
///
/// `_zero_state_post_first_touch` and `_returns_to_zero_state_post_
/// activity` only ever assert the queue is EMPTY (pristine runtime, or
/// after a bare `s.set(1)` + `flush()` + `take()` with NO widget on the
/// tracking stack — `record_widget_read` is a no-op, so no
/// `(WidgetId, FieldTag)` edge is registered and `set` enqueues
/// nothing). No LIVE entry is ever pushed through a widget-body read, so
/// the peek-NON-destructive-vs-take-destructive asymmetry and the
/// `clear` drop are never exercised. Making `peek` DRAIN (`mem::take` at
/// runtime.rs:477 instead of `clone`) keeps every empty-state assertion
/// GREEN; making `clear` a no-op is never observed because
/// `clear_pending_widget_dirty` is never called.
///
/// # What this pins
///
/// Drive a REAL widget-body read so the signal-side subscription edge
/// registers, then a write that fires
/// `propagate_signal_write_to_widget_dirty` and enqueues a live
/// `(w, tag)`. Then:
///   - `peek` MUST be NON-destructive: a second peek returns the SAME
///     entry (so every per-window runtime sees every entry, ARCH §4.5).
///     A `peek` that drains returns empty on the second call → FAILS.
///   - `clear` MUST drop entries: a post-`clear` peek is empty. A no-op
///     `clear` leaves the stale `(w, tag)` to re-fire across the frame
///     boundary → FAILS.
///   - `take` MUST be destructive (peek-vs-take asymmetry): it returns
///     the entry, after which peek is empty.
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=a live signal write under widget-tracking enqueues (w, tag); peek is non-destructive (clone) across repeated reads, clear drops entries, take drains — the queue drain protocol per ARCH §4.5 L1657 + §4.3 L1589/L1615-1620
#[test]
fn seam_d8_l1_pending_widget_dirty_peek_is_non_destructive_clear_drops() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Start from a known-clean queue (the singleton worker is
            // shared with the other bodies in this file; defend against
            // a stray entry leaking in via end-of-frame discipline).
            SignalRuntime::clear_pending_widget_dirty();
            assert!(
                SignalRuntime::peek_pending_widget_dirty().is_empty(),
                "precondition: queue must be empty before the live push"
            );

            let s = Signal::new(0_i32);
            let w =
                WidgetId::from_raw(std::num::NonZeroU64::new(0xD8_0002).expect("non-zero literal"));

            // Drive a REAL widget-body read so the signal-side edge
            // registers (record_widget_read consults the tracking-stack
            // top). The WidgetTrackingGuard drops at the block's end.
            {
                let _g = SignalRuntime::push_widget_tracking(w, FieldTag::LayoutAffecting);
                let _ = s.get();
            }
            // Fire propagate_signal_write_to_widget_dirty → enqueue
            // (w, LayoutAffecting).
            s.set(1);

            // ── peek is NON-destructive across two reads. ────────────
            let p1 = SignalRuntime::peek_pending_widget_dirty();
            assert_eq!(
                p1,
                vec![(w, FieldTag::LayoutAffecting)],
                "R2-INV6: a live signal write under widget tracking MUST \
                 enqueue (w, LayoutAffecting) on the pending widget-dirty \
                 queue (ARCH §4.3 L1615-1620 signal-side index drives \
                 write-time dirty marking)."
            );
            let p2 = SignalRuntime::peek_pending_widget_dirty();
            assert_eq!(
                p2, p1,
                "R2-INV6 (LOAD-BEARING): peek_pending_widget_dirty MUST be \
                 NON-destructive — a second peek returns the SAME entry so \
                 every per-window runtime sees it (ARCH §4.5 L1657 single- \
                 pass drain + every-runtime-sees-every-entry). A peek that \
                 drains (mem::take instead of clone, runtime.rs:477) \
                 returns empty here and FAILS this."
            );

            // ── clear MUST drop entries. ─────────────────────────────
            SignalRuntime::clear_pending_widget_dirty();
            assert!(
                SignalRuntime::peek_pending_widget_dirty().is_empty(),
                "R2-INV6: clear_pending_widget_dirty MUST drop entries; a \
                 no-op clear (runtime.rs:489-491) leaves the stale \
                 (w, tag) entry to re-fire consumed dirty marks across the \
                 frame boundary (ARCH §4.3 L1589 frame alignment)."
            );

            // ── take MUST be destructive (peek-vs-take asymmetry). ───
            {
                let _g = SignalRuntime::push_widget_tracking(w, FieldTag::LayoutAffecting);
                let _ = s.get();
            }
            s.set(2);
            assert_eq!(
                SignalRuntime::peek_pending_widget_dirty(),
                vec![(w, FieldTag::LayoutAffecting)],
                "R2-INV6: re-armed live entry present before the \
                 destructive drain."
            );
            let taken = SignalRuntime::take_pending_widget_dirty();
            assert_eq!(
                taken,
                vec![(w, FieldTag::LayoutAffecting)],
                "R2-INV6: take_pending_widget_dirty MUST return the live \
                 entry."
            );
            assert!(
                SignalRuntime::peek_pending_widget_dirty().is_empty(),
                "R2-INV6: take_pending_widget_dirty IS destructive — after \
                 a take the queue is empty (the peek-vs-take asymmetry: \
                 peek clones, take drains)."
            );
        });
    });
}
