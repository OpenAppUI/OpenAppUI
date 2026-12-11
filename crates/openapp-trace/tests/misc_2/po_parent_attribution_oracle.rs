//! **trace-airtight T3 (b) — parent-attribution property oracle.**
//!
//! A deterministic property oracle for the emit macros' parent attribution. A
//! seeded LCG generates ~200 random well-formed LIFO interleavings of
//! `span_enter!` / `event!` / `span_exit!` (varying depth 0..6, interleaved
//! events, multiple roots), drives the REAL macros against a `TestSubscriber`,
//! and checks EVERY recorded `TraceRecord` against an INDEPENDENT oracle model —
//! a plain `Vec<SpanId>` parent stack the test maintains itself, with NO call
//! into the production `span.rs` parent stack. A controlled MALFORMED arm drives
//! an out-of-order exit and pins the documented blind-pop + saturating-duration
//! recovery semantics.
//!
//! ## What this pins
//!
//! For every well-formed interleaving:
//!   * `Trace::SpanEnter { parent, .. }` == the oracle stack's top at enter
//!     time (the open span the macro should attribute against), or `None` at a
//!     root.
//!   * `Trace::Event { parent, .. }` == the oracle stack's top at emit time.
//!   * Exit pairing: every `SpanEnter` has a matching `SpanExit` and they nest
//!     LIFO (the exit's id is the one the oracle popped).
//!   * Id uniqueness: every span id in a run is distinct.
//!   * Per-thread monotonic ids: ids are strictly increasing in allocation
//!     order (the `alloc_span_id` AtomicU64 contract).
//!   * Durations finite (saturating): every `SpanExit.duration_ns` is a real
//!     `u64` (the monotonic clock's `saturating_sub` never panics / overflows).
//!
//! For the malformed arm (out-of-order exit):
//!   * `pop_parent_with_start` pops BLINDLY to recover (the stack returns to a
//!     well-formed shape for subsequent spans), AND
//!   * the malformed exit's duration SATURATES to 0 (the `u64::MAX` sentinel
//!     from the mismatch arm, pinned at `span.rs:163-191`) — NOT a duration
//!     equal to the full process uptime (the pre-audit `0`-sentinel bug).
//!
//! ## is_red + why
//!
//! **is_red = false** by design. This is a property ORACLE over the existing,
//! shipped macro behavior (the openapp-model `po_*` posture): it is GREEN today
//! and stays green; its job is to fail — REPRODUCIBLY, printing the failing seed
//! and interleaving — the moment parent attribution, id allocation, exit
//! pairing, or the malformed-recovery saturation regresses. It is not a
//! production-gap witness, so it carries no `is_red` revert-env. Every assertion
//! is a genuine downstream observable: the recorded `TraceRecord.parent`/`id`/
//! `duration_ns` captured by a real subscriber, checked against a model the test
//! computes WITHOUT touching production state.
//!
//! ## Observable (band-aid-immune)
//!
//! The recorded `TraceRecord` stream a real `TestSubscriber` captured from the
//! REAL macros — `parent`, `id`, `kind`, `duration_ns`. The oracle's expected
//! parent is computed from an INDEPENDENT `Vec<SpanId>` the test maintains, so a
//! band-aid that fudged the production parent stack to "look right" for one
//! shape would diverge on the next generated interleaving. The malformed arm's
//! observable is the recorded duration (0, via saturation) plus the recovered
//! attribution of the spans that follow the misuse — a band-aid that swallowed
//! the malformed exit silently (without restoring a well-formed stack) would
//! mis-attribute every subsequent span and fail.
//!
//! ## Anchors (file:line + spec refs)
//!
//! - Macros under test: `crates/openapp-trace/src/lib.rs` (`span_enter!`,
//!   `event!`, `span_exit!` instrumentation forms).
//! - Parent stack: `crates/openapp-trace/src/span.rs:141-191`
//!   (`current_parent` / `push_parent` / `pop_parent_with_start`), the
//!   blind-pop + `u64::MAX` saturation arm at lines 163-191.
//! - Id allocation: `crates/openapp-trace/src/span.rs:78-93` (`alloc_span_id`
//!   monotonic AtomicU64).
//! - Infra: `crates/openapp-trace/src/test_subscriber.rs` (the recorder this
//!   oracle reads — itself self-tested by
//!   `tests/infra_test_subscriber_selftest.rs`).
//! - Sibling analog: openapp-model's `tests/po_*_oracle.rs` family.
//!
//! ## Why a hand-rolled LCG (not proptest)
//!
//! The default per the brief. A seeded LCG keeps this binary dependency-free
//! (the crate's whole posture is zero/near-zero deps) and gives FULL control of
//! the per-seed reproduction: on any assert failure we print the exact seed +
//! the interleaving that produced it, so a red run is replayable by reading the
//! panic message. proptest's shrinker would obscure that with a minimized case
//! and pull a dev-dep into a crate that deliberately avoids them.
//!
//! ## Thread-pin
//!
//! SINGLE `#[test]` for the whole binary — deliberate. `subscriber.rs`'s
//! (now unconditional, debug-AND-release) `assert_main_thread()` captures the
//! FIRST slot-touching caller's `ThreadId` in a process-global
//! `OnceLock<ThreadId>` and asserts every later
//! `set_subscriber` / `clear_subscriber` / `dispatch` runs on that SAME thread.
//! cargo's libtest runs each `#[test]` on its OWN thread (even under
//! `--test-threads=1`), so two slot-touching test fns in one binary would trip
//! the assert. All install/emit/drop work therefore lives in ONE test fn, on the
//! one thread libtest runs it on. (Same rationale as
//! `tests/miri_subscriber_dispatch_aliasing.rs:124-133`.) The check is live in
//! BOTH profiles now, so this runs under both plain `cargo test` and
//! `cargo nextest` (and in `--release`).
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` this test. DO NOT weaken any assertion. The oracle model
//! is the INDEPENDENT reference — if a sibling change makes it diverge, the
//! production behavior changed; investigate that, do not patch the oracle to
//! agree.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{
    clear_subscriber, event, is_active, span_enter, span_exit, SpanId, TestSubscriber, TraceKind,
    TraceRecord,
};

// ─── Seeded LCG (no dev-deps) ────────────────────────────────────────────────
//
// Numerical-Recipes constants for a 64-bit linear-congruential generator.
// Deterministic + reproducible: a given seed yields a fixed stream. We only
// need cheap, well-distributed small integers, not crypto quality.
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        // Avoid a zero state landing in a short cycle; the OR keeps it nonzero
        // and well-mixed without changing the per-seed determinism.
        Lcg(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    /// Advance and return the next 64-bit state.
    fn next_u64(&mut self) -> u64 {
        // x = a*x + c (mod 2^64), then a xorshift output mix so low bits are
        // not trivially periodic (raw LCG low bits have short cycles).
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniformly-ish in `[0, n)` for small `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

// ─── The action model the generator emits ───────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Open a span with the given small name index.
    Enter(u8),
    /// Emit a one-shot event with the given small name index.
    Event(u8),
    /// Close the innermost open span (only generated when the stack is
    /// non-empty, keeping the interleaving WELL-FORMED / LIFO).
    Exit,
}

/// Generate one well-formed interleaving for a seed: a Vec of Actions where
/// every `Exit` has a matching open span (LIFO), depth never exceeds
/// `MAX_DEPTH`, and at the end the stack is fully drained (every span closed),
/// possibly across multiple roots.
fn gen_well_formed(rng: &mut Lcg) -> Vec<Action> {
    const MAX_DEPTH: usize = 6;
    let steps = 4 + rng.below(20) as usize; // 4..=23 raw steps before draining
    let mut actions = Vec::new();
    let mut depth = 0usize;

    for _ in 0..steps {
        // Bias: when shallow, favor entering; when deep, favor exiting; always
        // allow events. The exact distribution doesn't matter for correctness —
        // only that we cover roots (depth 0), nesting, sibling spans, and
        // interleaved events.
        let roll = rng.below(10);
        match roll {
            0..=3 if depth < MAX_DEPTH => {
                actions.push(Action::Enter((rng.below(5)) as u8));
                depth += 1;
            }
            4..=6 if depth > 0 => {
                actions.push(Action::Exit);
                depth -= 1;
            }
            _ => {
                // Event (attributed to whatever is open, possibly nothing).
                actions.push(Action::Event((rng.below(5)) as u8));
            }
        }
    }
    // Drain every still-open span so the run leaves the production parent stack
    // (and our oracle) empty for the next iteration.
    for _ in 0..depth {
        actions.push(Action::Exit);
    }
    actions
}

/// Span name for a small index. Static strings (the macros require a literal,
/// so we map the index to one of a fixed handful).
fn span_name(ix: u8) -> &'static str {
    const NAMES: [&str; 5] = [
        "po::span::a",
        "po::span::b",
        "po::span::c",
        "po::span::d",
        "po::span::e",
    ];
    NAMES[(ix as usize) % NAMES.len()]
}

fn event_name(ix: u8) -> &'static str {
    const NAMES: [&str; 5] = [
        "po::ev::a",
        "po::ev::b",
        "po::ev::c",
        "po::ev::d",
        "po::ev::e",
    ];
    NAMES[(ix as usize) % NAMES.len()]
}

/// One expected record the oracle predicts, to compare against the recorder's
/// stream position-for-position.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Expected {
    Enter { id: SpanId, parent: Option<SpanId> },
    Event { parent: Option<SpanId> },
    Exit { id: SpanId },
}

/// Drive one well-formed interleaving against a fresh `TestSubscriber`, building
/// the expected record stream from an INDEPENDENT oracle stack as we go, then
/// verify the recorder's stream matches. Returns `Err(msg)` on any divergence so
/// the caller can attach the seed + interleaving for a reproducible failure.
fn run_well_formed(actions: &[Action]) -> Result<(), String> {
    let guard = TestSubscriber::install();

    // INDEPENDENT oracle stack — the test's own model of "what span is open".
    // NOTHING in here calls production `current_parent()`; it is recomputed
    // purely from the ids `span_enter!` hands back.
    let mut oracle: Vec<SpanId> = Vec::new();
    let mut expected: Vec<Expected> = Vec::new();
    // For id-monotonicity: the last id we saw allocated.
    let mut last_id: Option<SpanId> = None;

    for (step, act) in actions.iter().enumerate() {
        match act {
            Action::Enter(ix) => {
                // The parent the macro SHOULD attribute is the current oracle
                // top, computed BEFORE we push the new span.
                let want_parent = oracle.last().copied();
                let id = match ix {
                    0 => span_enter!("po::span::a"),
                    1 => span_enter!("po::span::b"),
                    2 => span_enter!("po::span::c"),
                    3 => span_enter!("po::span::d"),
                    _ => span_enter!("po::span::e"),
                };
                // Monotonic id check at allocation time.
                if let Some(prev) = last_id {
                    if id.as_u64() <= prev.as_u64() {
                        return Err(format!(
                            "step {step}: span id {} not strictly greater than the previously \
                             allocated id {} (alloc_span_id must be monotonic)",
                            id.as_u64(),
                            prev.as_u64()
                        ));
                    }
                }
                last_id = Some(id);
                let _ = span_name(*ix); // keep span_name referenced
                oracle.push(id);
                expected.push(Expected::Enter {
                    id,
                    parent: want_parent,
                });
            }
            Action::Event(ix) => {
                let want_parent = oracle.last().copied();
                match ix {
                    0 => event!("po::ev::a"),
                    1 => event!("po::ev::b"),
                    2 => event!("po::ev::c"),
                    3 => event!("po::ev::d"),
                    _ => event!("po::ev::e"),
                }
                let _ = event_name(*ix); // keep event_name referenced
                expected.push(Expected::Event {
                    parent: want_parent,
                });
            }
            Action::Exit => {
                // Well-formed: the generator only emits Exit when a span is
                // open, so the oracle top is the span we close.
                let id = oracle.pop().ok_or_else(|| {
                    format!("step {step}: generator emitted Exit on an empty oracle stack (BUG)")
                })?;
                span_exit!(id);
                expected.push(Expected::Exit { id });
            }
        }
    }

    // The oracle must be drained (the generator appends closing Exits).
    if !oracle.is_empty() {
        return Err(format!(
            "oracle stack not drained at end of run: {} span(s) still open",
            oracle.len()
        ));
    }

    let recs = guard.subscriber().records();
    verify_stream(&recs, &expected)
}

/// Compare the recorder's `TraceRecord` stream against the oracle's expected
/// stream, position-for-position, plus the global invariants (id uniqueness,
/// enter/exit pairing, finite durations). Returns `Err(msg)` on first
/// divergence.
fn verify_stream(recs: &[TraceRecord], expected: &[Expected]) -> Result<(), String> {
    if recs.len() != expected.len() {
        return Err(format!(
            "record count {} != expected count {} (a span/event was dropped or \
             duplicated)",
            recs.len(),
            expected.len()
        ));
    }

    let mut seen_ids: Vec<SpanId> = Vec::new();
    // Pairing model: an independent LIFO stack we maintain over the RECORDED
    // stream (separate from the drive-time oracle) so the pairing check does
    // not lean on the oracle's own bookkeeping.
    let mut pair_stack: Vec<SpanId> = Vec::new();

    for (i, (rec, exp)) in recs.iter().zip(expected.iter()).enumerate() {
        match (exp, &rec.kind) {
            (Expected::Enter { id, parent }, TraceKind::SpanEnter) => {
                if rec.id != Some(*id) {
                    return Err(format!(
                        "record {i}: SpanEnter id {:?} != expected {:?}",
                        rec.id,
                        Some(*id)
                    ));
                }
                if rec.parent != *parent {
                    return Err(format!(
                        "record {i}: SpanEnter parent {:?} != expected oracle-top {:?} \
                         (parent attribution diverged)",
                        rec.parent, parent
                    ));
                }
                // Id uniqueness.
                if seen_ids.contains(id) {
                    return Err(format!("record {i}: duplicate span id {}", id.as_u64()));
                }
                seen_ids.push(*id);
                pair_stack.push(*id);
            }
            (Expected::Event { parent }, TraceKind::Event) => {
                if rec.parent != *parent {
                    return Err(format!(
                        "record {i}: Event parent {:?} != expected oracle-top {:?} \
                         (event attribution diverged)",
                        rec.parent, parent
                    ));
                }
                if rec.id.is_some() {
                    return Err(format!(
                        "record {i}: Event carried a span id {:?} (events have no id)",
                        rec.id
                    ));
                }
            }
            (Expected::Exit { id }, TraceKind::SpanExit) => {
                if rec.id != Some(*id) {
                    return Err(format!(
                        "record {i}: SpanExit id {:?} != expected {:?}",
                        rec.id,
                        Some(*id)
                    ));
                }
                // LIFO pairing: the exit must close the innermost still-open
                // span in the RECORDED stream.
                match pair_stack.pop() {
                    Some(top) if top == *id => {}
                    Some(top) => {
                        return Err(format!(
                            "record {i}: SpanExit id {} does not close the innermost open span \
                             {} (enter/exit not LIFO-paired)",
                            id.as_u64(),
                            top.as_u64()
                        ));
                    }
                    None => {
                        return Err(format!(
                            "record {i}: SpanExit id {} with no matching open SpanEnter",
                            id.as_u64()
                        ));
                    }
                }
                // Finite duration: every SpanExit must carry a real u64
                // duration (the saturating clock never overflows / panics).
                if rec.duration_ns.is_none() {
                    return Err(format!(
                        "record {i}: SpanExit missing a duration_ns (must be Some)"
                    ));
                }
            }
            (exp, kind) => {
                return Err(format!(
                    "record {i}: kind {:?} does not match expected {:?}",
                    kind, exp
                ));
            }
        }
    }

    // Every enter must have been paired with an exit.
    if !pair_stack.is_empty() {
        return Err(format!(
            "{} SpanEnter record(s) left without a matching SpanExit at end of stream",
            pair_stack.len()
        ));
    }

    Ok(())
}

// ─── The single test ─────────────────────────────────────────────────────────

#[test]
fn parent_attribution_oracle_over_random_interleavings_and_malformed_arm() {
    // Start from a known-empty slot so the first install's prior is None and we
    // do not inherit a sibling's subscriber. (We are the only slot-touching
    // test fn in this binary, so this is on the libtest thread that captured the
    // ThreadId pin.)
    while clear_subscriber().is_some() {}
    assert!(!is_active(), "precondition: empty slot at oracle start");

    // ── WELL-FORMED ARM: ~200 random interleavings, each seed reproducible. ──
    const RUNS: u64 = 200;
    for seed in 0..RUNS {
        let mut rng = Lcg::new(seed.wrapping_mul(0x100_0001).wrapping_add(0xABCD));
        let actions = gen_well_formed(&mut rng);

        if let Err(why) = run_well_formed(&actions) {
            // REPRODUCIBLE failure: print the seed + the exact interleaving.
            // After this install dropped (run_well_formed's guard), the slot is
            // back to the prior state; the panic carries everything needed to
            // replay.
            panic!(
                "parent-attribution oracle FAILED.\n  seed = {seed}\n  interleaving = \
                 {actions:?}\n  reason: {why}\n  (re-run with this seed: Lcg::new(seed.wrapping_mul(\
                 0x100_0001).wrapping_add(0xABCD)) then gen_well_formed)"
            );
        }
    }

    // ── MALFORMED ARM: an out-of-order exit must blind-pop to recover AND its
    // duration must saturate to 0 (the span.rs:163-191 u64::MAX sentinel), and
    // spans entered AFTER the misuse must be correctly re-attributed. ──
    {
        let guard = TestSubscriber::install();

        // Open two nested spans: outer then inner.
        let outer = span_enter!("po::mal::outer");
        let inner = span_enter!("po::mal::inner");

        // MALFORMED: exit the OUTER while INNER is still the stack top. The
        // production `pop_parent_with_start(outer)` sees top == inner != outer,
        // so it pops BLINDLY (removing INNER's StackEntry — the actual top, NOT
        // the `outer` id passed in) and returns u64::MAX → the exit's
        // `now.saturating_sub(u64::MAX)` saturates to 0. The stack is left as
        // `[outer]`: the blind pop recovers to a well-formed shape, but the
        // entry it removed is the top, not the requested id.
        span_exit!(outer);

        // After the blind pop the stack is `[outer]` (INNER's entry was the one
        // removed). A span entered now therefore attributes to OUTER — proving
        // the recovery is a single blind pop of the top (well-formed,
        // non-leaking), NOT a search-and-remove of the requested id and NOT a
        // stack-corrupting leak that would push depth ever upward.
        let after = span_enter!("po::mal::after");
        span_exit!(after);

        // Now close `inner`'s id explicitly. INNER's StackEntry was already
        // blind-popped by the malformed `outer` exit; the only remaining entry
        // is `outer`, so `pop_parent_with_start(inner)` again sees top (outer)
        // != inner → another blind pop (removing outer) returning u64::MAX →
        // saturates to 0. After this the stack is empty again.
        span_exit!(inner);

        let recs = guard.subscriber().records();

        // Locate the records by id/name.
        let outer_exit = recs
            .iter()
            .find(|r| r.kind == TraceKind::SpanExit && r.id == Some(outer))
            .expect("the malformed outer SpanExit was recorded");
        // OBSERVABLE 1: the malformed exit's duration SATURATED to 0 — NOT a
        // duration equal to the full process uptime (the pre-audit `0`-sentinel
        // bug would have yielded `now - 0 == now`, a huge value).
        assert_eq!(
            outer_exit.duration_ns,
            Some(0),
            "malformed out-of-order SpanExit must saturate its duration to 0 \
             (span.rs:163-191 u64::MAX sentinel); a non-zero value means the \
             mismatch arm returned the buggy 0-sentinel (now - 0 == now)"
        );

        // OBSERVABLE 2: the span entered AFTER the malformed exit attributes to
        // OUTER — the blind pop removed INNER (the top), recovering a
        // well-formed `[outer]` stack. A SEARCH-and-remove implementation would
        // have removed `outer` (leaving `after.parent == Some(inner)`); a
        // leaking implementation would have left `[outer, inner]` (also
        // `Some(inner)`) and grown the depth unboundedly. Only the documented
        // single-blind-pop-of-the-top yields `Some(outer)`.
        let after_enter = recs
            .iter()
            .find(|r| r.kind == TraceKind::SpanEnter && r.id == Some(after))
            .expect("the post-malformed SpanEnter was recorded");
        assert_eq!(
            after_enter.parent,
            Some(outer),
            "after the malformed exit blind-popped the TOP (inner), the stack is \
             `[outer]`, so the next span entered must attribute to OUTER; got \
             {:?} (Some(inner) would mean a search-and-remove or a leak; None \
             would mean both entries were dropped)",
            after_enter.parent
        );

        // The second out-of-order `inner` exit also saturates to 0 (INNER's
        // StackEntry was already blind-popped, so this exit again sees a
        // mismatched top and pops blindly, returning the u64::MAX sentinel).
        let inner_exit = recs
            .iter()
            .find(|r| r.kind == TraceKind::SpanExit && r.id == Some(inner))
            .expect("the inner SpanExit was recorded");
        assert_eq!(
            inner_exit.duration_ns,
            Some(0),
            "the second out-of-order exit (inner, whose entry was already \
             blind-popped) is itself a mismatched pop and must also saturate to 0"
        );

        // guard drops here → restores the prior (None) slot to empty.
    }

    // Leave the slot empty for any sibling that runs later in this process.
    while clear_subscriber().is_some() {}
    assert!(!is_active(), "postcondition: empty slot at oracle end");
}
