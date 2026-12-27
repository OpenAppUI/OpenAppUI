//! VERIFIER probes for the wave-6 `stateful-property-fuzzing` audit (branch
//! `sv2-wave6`, frozen at `e9de79d2a` + the wave-5 witnesses). These are NOT
//! witnesses — every test here PASSES and records an independently measured
//! fact used to adjudicate the two reported findings. Nothing here is a
//! deliverable, and nothing here touches `src/**`.
//!
//! * `v1` — W6-1 mechanism, rebuilt from scratch with a THIRD arm the auditor
//!   did not run: the same slot churn, but with the recycled computation slot
//!   REFILLED before the peeker is minted. If arm C returns to the pure value
//!   the divergence really is decided by which computation slot the peeker
//!   lands in, and not by "a ballast existed once".
//! * `v2` — W6-1's load-bearing WORD. The finding says the loser is "cached
//!   FOREVER" and that "no later write to `src` ever repairs it". Both arms of
//!   the auditor's witness read `src` with `get()`, so both DO re-run on a
//!   later write. This measures what the value actually does, and contrasts it
//!   with the nearby shape (a peeker with NO tracked dep) that genuinely is
//!   frozen.
//! * `v3` — W6-1 controls. Peeking a SOURCE from a derived body, and reading
//!   the producer with `get()` instead of `peek()`, are both immune to the
//!   identical churn — so the hazard really is the derived-peeks-derived
//!   pairing the finding names, and the escape it suggests really works.
//! * `v4` — W6-1 AP#18. Re-implements the witness's two source probes and
//!   measures whether suggested fix (a) — one rustdoc sentence — flips the
//!   assertion's predicate, and what fix (b) would have to look like to flip
//!   the other arm.
//! * `v5` — W6-2 mechanism, rebuilt with a different body shape, plus the
//!   variant the auditor's own witness does NOT exercise: a `set` that lands
//!   BEFORE the drop, so the re-settle at graph.rs:1517 is genuinely CLEARING
//!   an owed run rather than merely failing to schedule one.
//! * `v6` — W6-2's word "PERMANENTLY". Measures the same body with one
//!   SURVIVING tracked dep: the derived is stale, but the next write to the
//!   survivor repairs it. The freeze is permanent only when EVERY tracked dep
//!   dies.
//! * `v7` — W6-2 AP#18. Proves, through the public API, that everything
//!   downstream of the suggested one-line `comp.dirty = true` already works:
//!   when the dirty bit SURVIVES the disposal, the flush re-runs the
//!   weak-reading derived and it converges to the dead-target reading. Plus
//!   the two source-presence facts that close the "no dirty signal, only a
//!   dirty computation" gap in that argument.
//! * `v8` — W6-2 breadth. The same freeze with NO weak handle anywhere: a
//!   plain `Rc<RefCell<Option<Signal<_>>>>` registry a body reads through. The
//!   finding is not `WeakSignal`-specific.
//! * `v9` — W6-2 PRIOR ART, and the collateral its suggested fix would cause.
//!   The crate's own adversarial corpus already contains the byte-identical
//!   body shape, with the same `-1` sentinel, pinning the freeze BY NAME as
//!   "the defined downstream behavior" — and asserting that the sentinel is
//!   never surfaced. W6-2's one-line fix would turn that GREEN test RED.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, Signal, SignalRuntime};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// The crate's own `src/` directory, for the AP#15 source-presence probes.
fn read_src(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

// =========================================================================
// v1 — W6-1: is the divergence really decided by the computation SLOT?
// =========================================================================

// v1 — three arms over ONE reactive graph: `producer = src`, and
// `peeker = src*10 + producer.peek()`. Arm A mints them in natural order. Arm
// B frees a computation slot below the producer first, so the peeker recycles
// it. Arm C does the SAME churn as arm B and then REFILLS the freed slot with
// an unrelated derived before minting the peeker, so the peeker again lands
// above the producer. If C returns to the pure value, the deciding factor is
// the peeker's slot index — not the mere fact that a ballast once existed.
#[test]
fn v1_the_peeked_derived_reading_is_decided_by_the_peekers_computation_slot() {
    let (natural, churned, refilled) = on_main(|| {
        // ---- ARM A: natural allocation order. --------------------------
        let natural = {
            let base = settled();
            let src = Signal::new(1_i64);
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            let peeker = derived({
                let src = src.clone();
                let producer = producer.clone();
                move || src.get() * 10 + producer.peek()
            });
            SignalRuntime::flush();
            src.set(2);
            SignalRuntime::flush();
            let v = peeker.peek();
            drop(peeker);
            drop(producer);
            drop(src);
            assert_eq!(settled(), base, "v1 arm A must leave nothing behind");
            v
        };

        // ---- ARM B: a computation slot below the producer is recycled. --
        let churned = {
            let base = settled();
            let src = Signal::new(1_i64);
            let ballast = derived({
                let src = src.clone();
                move || src.get() + 1000
            });
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            drop(ballast);
            SignalRuntime::drain_graveyard();
            let peeker = derived({
                let src = src.clone();
                let producer = producer.clone();
                move || src.get() * 10 + producer.peek()
            });
            SignalRuntime::flush();
            src.set(2);
            SignalRuntime::flush();
            let v = peeker.peek();
            drop(peeker);
            drop(producer);
            drop(src);
            assert_eq!(settled(), base, "v1 arm B must leave nothing behind");
            v
        };

        // ---- ARM C: the SAME churn, then the freed slot is refilled. ----
        let refilled = {
            let base = settled();
            let src = Signal::new(1_i64);
            let ballast = derived({
                let src = src.clone();
                move || src.get() + 1000
            });
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            drop(ballast);
            SignalRuntime::drain_graveyard();
            // The unrelated derived that takes the recycled slot back.
            let filler = derived({
                let src = src.clone();
                move || src.get() + 2000
            });
            let peeker = derived({
                let src = src.clone();
                let producer = producer.clone();
                move || src.get() * 10 + producer.peek()
            });
            SignalRuntime::flush();
            src.set(2);
            SignalRuntime::flush();
            let v = peeker.peek();
            drop(peeker);
            drop(filler);
            drop(producer);
            drop(src);
            assert_eq!(settled(), base, "v1 arm C must leave nothing behind");
            v
        };

        (natural, churned, refilled)
    });

    // The pure reading is `2 * 10 + 2 == 22` in all three arms — the reactive
    // graph is identical and only the allocation history differs.
    assert_eq!(
        (natural, churned, refilled),
        (22, 21, 22),
        "MEASURED (natural, churned, refilled). Arms A and C compute the pure \
         value; arm B — the SAME graph with the peeker on a recycled, lower \
         computation slot — computes the producer's PRE-flush value instead. \
         Refilling the freed slot restores the pure value, so the deciding \
         factor is the peeker's slot index relative to the producer's, exactly \
         as W6-1 claims."
    );
}

// =========================================================================
// v2 — W6-1: is the loser really "cached FOREVER"?
// =========================================================================

// v2 — the finding (and the witness's own panic message) says arm B "caches 21
// ... and caches it FOREVER: the peeker records no dep on the producer, so no
// later write to `src` ever repairs it". But the peeker DOES record a dep on
// `src` (it reads it with `get()`), so a later `src` write re-runs it. This
// measures what the value does across a second write, and contrasts it with
// the nearby shape that genuinely is frozen: a peeker whose ONLY read is the
// untracked one, so it has no deps at all and never runs again.
#[test]
fn v2_the_churned_peeker_is_not_frozen_it_is_permanently_one_round_behind() {
    let (after_first, after_second, after_third, depless_before, depless_after) = on_main(|| {
        // ---- the churned peeker, across THREE source writes. ------------
        let (after_first, after_second, after_third) = {
            let base = settled();
            let src = Signal::new(1_i64);
            let ballast = derived({
                let src = src.clone();
                move || src.get() + 1000
            });
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            drop(ballast);
            SignalRuntime::drain_graveyard();
            let peeker = derived({
                let src = src.clone();
                let producer = producer.clone();
                move || src.get() * 10 + producer.peek()
            });
            SignalRuntime::flush();
            src.set(2);
            SignalRuntime::flush();
            let a = peeker.peek();
            src.set(3);
            SignalRuntime::flush();
            let b = peeker.peek();
            src.set(4);
            SignalRuntime::flush();
            let c = peeker.peek();
            drop(peeker);
            drop(producer);
            drop(src);
            assert_eq!(settled(), base, "v2 churned arm must leave nothing behind");
            (a, b, c)
        };

        // ---- the genuinely frozen shape: NO tracked dep at all. ---------
        let (depless_before, depless_after) = {
            let base = settled();
            let src = Signal::new(1_i64);
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            let peeker = derived({
                let producer = producer.clone();
                move || 100 + producer.peek()
            });
            SignalRuntime::flush();
            let before = peeker.peek();
            src.set(2);
            SignalRuntime::flush();
            SignalRuntime::flush();
            let after = peeker.peek();
            drop(peeker);
            drop(producer);
            drop(src);
            assert_eq!(settled(), base, "v2 depless arm must leave nothing behind");
            (before, after)
        };

        (
            after_first,
            after_second,
            after_third,
            depless_before,
            depless_after,
        )
    });

    assert_eq!(
        (after_first, after_second, after_third),
        (21, 32, 43),
        "MEASURED. The churned peeker is NOT stuck at 21: every later `src` \
         write re-runs it (it holds a tracked dep on `src`), and it lands on \
         22-1, 33-1, 44-1 — permanently ONE ROUND behind on the peeked \
         component, never correct again. W6-1's substance (never repaired) \
         holds; its wording (\"caches it FOREVER\", \"caches 21\") does not."
    );

    assert_eq!(
        (depless_before, depless_after),
        (101, 101),
        "MEASURED. The genuinely frozen shape is the NEIGHBOUR the finding \
         describes but does not measure: a peeker whose only read is the \
         untracked one has an EMPTY dep set, so it never runs again at all — \
         it holds 100 + producer(1) = 101 while the pure reading is 102, \
         forever. This is the arm that would have supported the \"cached \
         FOREVER\" wording."
    );
}

// =========================================================================
// v3 — W6-1 controls: is the pairing really derived-peeks-derived?
// =========================================================================

// v3 — the same churn, twice. (a) the peeker peeks a SOURCE cell instead of a
// derived: source writes land on the cell at `set` time, so no flush-order
// question arises. (b) the peeker reads the producer with `get()` instead of
// `peek()`: the tracked edge feeds the Kahn rank and orders the pair. Both
// must be immune to the churn, or W6-1's "peek a source / use get()" escape
// does not work and the finding's suggested fix (a) would be wrong advice.
#[test]
fn v3_a_source_peek_and_a_tracked_get_are_both_immune_to_the_same_churn() {
    let (source_peek, tracked_get) = on_main(|| {
        // ---- (a) peek a SOURCE from a derived body, under the churn. ----
        let source_peek = {
            let base = settled();
            let src = Signal::new(1_i64);
            let other = Signal::new(1_i64);
            let ballast = derived({
                let src = src.clone();
                move || src.get() + 1000
            });
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            drop(ballast);
            SignalRuntime::drain_graveyard();
            let peeker = derived({
                let src = src.clone();
                let other = other.clone();
                move || src.get() * 10 + other.peek()
            });
            SignalRuntime::flush();
            src.set(2);
            other.set(2);
            SignalRuntime::flush();
            let v = peeker.peek();
            drop(peeker);
            drop(producer);
            drop(other);
            drop(src);
            assert_eq!(settled(), base, "v3 arm (a) must leave nothing behind");
            v
        };

        // ---- (b) the identical churn, but a TRACKED read. ---------------
        let tracked_get = {
            let base = settled();
            let src = Signal::new(1_i64);
            let ballast = derived({
                let src = src.clone();
                move || src.get() + 1000
            });
            let producer = derived({
                let src = src.clone();
                move || src.get()
            });
            drop(ballast);
            SignalRuntime::drain_graveyard();
            let reader = derived({
                let src = src.clone();
                let producer = producer.clone();
                move || src.get() * 10 + producer.get()
            });
            SignalRuntime::flush();
            src.set(2);
            SignalRuntime::flush();
            let v = reader.peek();
            drop(reader);
            drop(producer);
            drop(src);
            assert_eq!(settled(), base, "v3 arm (b) must leave nothing behind");
            v
        };

        (source_peek, tracked_get)
    });

    assert_eq!(
        (source_peek, tracked_get),
        (22, 22),
        "MEASURED. Under the SAME slot churn that makes the derived-peeks-\
         derived arm compute 21, peeking a SOURCE cell computes 22 and reading \
         the producer with `get()` computes 22. W6-1's pairing is correctly \
         narrowed and both escapes it recommends actually work."
    );
}

// =========================================================================
// v4 — W6-1 AP#18: does the witness flip GREEN under its own fix?
// =========================================================================

/// The auditor's rustdoc extractor, re-implemented so this file can measure the
/// predicate without touching their file.
fn peek_rustdoc_from(src: &str) -> String {
    let anchor = src
        .find("pub fn peek(&self) -> T")
        .expect("signal.rs must still declare `pub fn peek`");
    // The doc block rustdoc renders for `peek`, read through the one lexer.
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .doc_before(anchor)
        .iter()
        .map(|c| c.text)
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The auditor's predicate, verbatim in behaviour.
fn names_the_hazard(doc: &str) -> bool {
    doc.contains("derived")
        && (doc.contains("order")
            || doc.contains("schedul")
            || doc.contains("stale")
            || doc.contains("intermediate"))
}

// v4 — the AP#18 question for W6-1: a maker who does exactly what the failure
// message asks must see the test go GREEN. Fix (a) is one rustdoc sentence, so
// this splices a plausible such sentence into a COPY of `signal.rs` and re-runs
// the extractor + predicate over it. It also records the two source facts that
// bear on fix (b): `tracking_stack` does not appear in `signal.rs` at all
// today, but it IS a `pub(crate)` field of `Graph`, so an inline check inside
// `peek` is possible (and would green the witness) while the equally natural
// "add a `Graph` helper method" implementation would not.
#[test]
fn v4_the_w1_doc_fix_flips_the_witness_predicate_and_the_runtime_fix_might_not() {
    let (before, after, tracking_in_signal_rs, field_is_crate_visible) = on_main(|| {
        let src = read_src("signal.rs");
        let before = names_the_hazard(&peek_rustdoc_from(&src));

        // The sentence suggested fix (a) asks for, spliced immediately above
        // `pub fn peek`. Nothing else about the file changes.
        let patched = src.replace(
            "    pub fn peek(&self) -> T",
            "    /// Inside a `derived` body an untracked read of ANOTHER derived\n\
             \x20   /// observes whatever that cell holds at the moment this body happens\n\
             \x20   /// to run in the flush's derived phase — an intermediate, not the\n\
             \x20   /// converged value — and that order is not derivable from the graph.\n\
             \x20   /// Peek a SOURCE cell, do the untracked read in an `effect`, or read\n\
             \x20   /// it with `get()` and accept the dependency.\n\
             \x20   pub fn peek(&self) -> T",
        );
        assert_ne!(patched, src, "the splice must actually apply");
        let after = names_the_hazard(&peek_rustdoc_from(&patched));

        let tracking_in_signal_rs = src.matches("tracking_stack").count();
        let field_is_crate_visible =
            read_src("graph.rs").contains("pub(crate) tracking_stack: Vec<ComputationKey>");

        (before, after, tracking_in_signal_rs, field_is_crate_visible)
    });

    // RE-POINTED (open-ledger card 7). This was the AP#18 discharge for W6-1's
    // fix (a): it spliced the prescribed sentence into `signal.rs` IN MEMORY
    // and showed the witness's predicate flipped `false -> true`, i.e. that a
    // maker who wrote it would see `w1` go green. The doc fix has since LANDED,
    // so `before` is now `true` and the discharge as phrased cannot pass —
    // through the fix succeeding.
    //
    // What it pins instead is the property the discharge was standing in for,
    // and it is strictly stronger than the one-shot flip: the shipped rustdoc
    // satisfies the predicate, AND the predicate is not vacuous — stripping the
    // hazard paragraph back out must flip it `false` again. A predicate that
    // any `peek` rustdoc satisfies would prove nothing about the fix.
    assert!(
        before,
        "the SHIPPED `Signal::peek` rustdoc must satisfy W6-1's predicate — \
         the hazard paragraph landed and must stay. Measured {before}."
    );
    assert!(
        after,
        "…and the splice is idempotent: adding the sentence again cannot make \
         a satisfied predicate unsatisfied. Measured {after}."
    );
    // NON-VACUITY: remove the landed paragraph and the predicate must go dark.
    let predicate_is_load_bearing = on_main(|| {
        let src = read_src("signal.rs");
        // The paragraph is delimited by its own heading; cutting from the
        // heading to the `pub fn peek` line removes exactly it.
        let head = "# DO NOT `peek` another DERIVED from inside a `derived` body";
        let start = src.find(head).expect(
            "CONTROL BROKEN — the landed hazard heading is gone from \
             `Signal::peek`'s rustdoc, so this probe cannot measure whether \
             the predicate is load-bearing",
        );
        let end = src[start..]
            .find("    pub fn peek(&self) -> T")
            .map(|o| start + o)
            .expect("CONTROL BROKEN — no `pub fn peek` after the heading");
        // Cut back to the start of the `///` line carrying the heading.
        let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
        let stripped = format!("{}{}", &src[..line_start], &src[end..]);
        names_the_hazard(&peek_rustdoc_from(&stripped))
    });
    assert!(
        !predicate_is_load_bearing,
        "W6-1's predicate is VACUOUS: it stays true with the hazard paragraph \
         cut back out of `Signal::peek`'s rustdoc, so it is satisfied by \
         something other than the fix and proves nothing."
    );

    assert_eq!(
        (tracking_in_signal_rs, field_is_crate_visible),
        (0, true),
        "AP#18 for W6-1 fix (b): `signal.rs` mentions `tracking_stack` {} times \
         today and `Graph::tracking_stack` is `pub(crate)` ({}). So the \
         witness's second arm (`peek`'s BODY contains \"tracking_stack\") is \
         reachable only if the maker writes the check INLINE in `peek`; the \
         equally natural implementation — a `Graph` helper such as \
         `g.derived_peek_hazard(key)`, which is where the rest of the crate's \
         graph predicates live — would leave that arm false. Fix (b) alone is \
         therefore NOT reliably greenable; fix (a) is.",
        tracking_in_signal_rs,
        field_is_crate_visible
    );
}

// =========================================================================
// v5 — W6-2 mechanism, independently rebuilt, plus the CLEAR variant.
// =========================================================================

// v5 — arm (a) rebuilds the freeze with a different body shape and a different
// sentinel, to be sure it is not an artefact of the auditor's exact code. Arm
// (b) is the case the auditor's own witness does NOT construct: a `set` lands
// BEFORE the drop, so `ComputationCell::dirty` is genuinely TRUE when
// `dispose_signal_cell` reaches the re-settle at graph.rs:1517 and the clause
// really does CLEAR an owed run — which is what W6-2's title and mechanism
// assert, but its witness never exercises (there, the bit was already false
// and the defect is a MISSING set, not a clear).
#[test]
fn v5_a_weak_reading_derived_freezes_and_a_predrop_set_is_discarded_with_it() {
    let (plain, plain_pending, with_predrop_set, predrop_pending) = on_main(|| {
        // ---- (a) the plain freeze, different body shape. ----------------
        let (plain, plain_pending) = {
            let base = settled();
            let target = Signal::new(5_i64);
            let weak = target.downgrade();
            let d = derived(move || weak.upgrade().map(|s| s.get() * 2).unwrap_or(-7));
            SignalRuntime::flush();
            assert_eq!(d.peek(), 10, "v5 (a) setup: the derived tracks the target");
            drop(target);
            SignalRuntime::drain_graveyard();
            let pending = SignalRuntime::has_pending();
            SignalRuntime::flush();
            SignalRuntime::flush();
            let v = d.peek();
            drop(d);
            assert_eq!(settled(), base, "v5 arm (a) must leave nothing behind");
            (v, pending)
        };

        // ---- (b) a `set` that lands BEFORE the drop. --------------------
        let (with_predrop_set, predrop_pending) = {
            let base = settled();
            let target = Signal::new(5_i64);
            let weak = target.downgrade();
            let d = derived(move || weak.upgrade().map(|s| s.get() * 2).unwrap_or(-7));
            SignalRuntime::flush();
            assert_eq!(d.peek(), 10, "v5 (b) setup: the derived tracks the target");
            // This write marks BOTH the signal cell and the subscribing
            // computation dirty. It is a legitimately owed re-run.
            target.set(50);
            drop(target);
            SignalRuntime::drain_graveyard();
            let pending = SignalRuntime::has_pending();
            SignalRuntime::flush();
            SignalRuntime::flush();
            let v = d.peek();
            drop(d);
            assert_eq!(settled(), base, "v5 arm (b) must leave nothing behind");
            (v, pending)
        };

        (plain, plain_pending, with_predrop_set, predrop_pending)
    });

    assert_eq!(
        (plain, plain_pending),
        (10, false),
        "MEASURED. Rebuilt with a different body and a different sentinel, the \
         derived still reports 10 after its only tracked dep is reclaimed, \
         while its own body now evaluates to -7, and `has_pending()` is false \
         so no host wake repairs it. W6-2's behavioural claim reproduces \
         independently."
    );

    assert_eq!(
        (with_predrop_set, predrop_pending),
        (10, false),
        "MEASURED, and this is the arm that vindicates W6-2's MECHANISM \
         sentence. Here `target.set(50)` marked the subscribing computation \
         dirty BEFORE the drop, so a re-run was genuinely owed. \
         `dispose_signal_cell`'s `comp.dirty = has_live_dep && (comp.dirty || \
         still_dirty)` (graph.rs:1517) evaluates `has_live_dep == false` and \
         CLEARS it; `has_pending()` then reports false and the value stays 10. \
         The auditor's own witness does not build this arm — there the bit was \
         already false, so the defect it measures is a MISSING set, not a \
         clear."
    );
}

// =========================================================================
// v6 — W6-2: how permanent is "PERMANENTLY"?
// =========================================================================

// v6 — the same weak-reading body, but with a SECOND, strongly-owned tracked
// dep that survives the reclaim. At disposal `has_live_dep` is now true, so the
// clause preserves whatever the bit was — which is still `false`, so the
// derived is stale immediately after the drain. But the next write to the
// SURVIVING dep re-runs it and it converges to the dead-target reading. The
// freeze is permanent only when EVERY tracked dep dies.
#[test]
fn v6_the_freeze_is_permanent_only_when_every_tracked_dep_dies() {
    let (fresh, after_reclaim, after_survivor_write) = on_main(|| {
        let base = settled();
        let live = Signal::new(1_i64);
        let target = Signal::new(5_i64);
        let weak = target.downgrade();
        let d = derived({
            let live = live.clone();
            move || live.get() + weak.upgrade().map(|s| s.get()).unwrap_or(-100)
        });
        SignalRuntime::flush();
        let fresh = d.peek();

        drop(target);
        SignalRuntime::drain_graveyard();
        SignalRuntime::flush();
        let after_reclaim = d.peek();

        live.set(2);
        SignalRuntime::flush();
        let after_survivor_write = d.peek();

        drop(d);
        drop(live);
        assert_eq!(settled(), base, "v6 must leave nothing behind");
        (fresh, after_reclaim, after_survivor_write)
    });

    assert_eq!(
        (fresh, after_reclaim, after_survivor_write),
        (6, 6, -98),
        "MEASURED. With a surviving tracked dep the derived is STALE after the \
         reclaim (6, when its body now evaluates to 1 + -100 = -99) but not \
         frozen: the next write to the survivor re-runs it and it lands on \
         2 + -100 = -98, the correct reading. So W6-2's \"permanently\" is \
         exact for its own single-dep shape and too strong for the general one \
         — the accurate statement is \"stale until the next write to a \
         SURVIVING tracked dep, and forever when none survives\"."
    );
}

// =========================================================================
// v7 — W6-2 AP#18: does the one-line fix actually green the witness?
// =========================================================================

// v7 — the suggested fix is `comp.dirty = true` inside `dispose_signal_cell`'s
// subscriber loop. Production edits are forbidden here, so this proves the two
// halves of the argument separately. BEHAVIOURAL: drive the graph into the
// state the fix would create — the subscribing computation's dirty bit alive
// across the disposal — using the `has_live_dep == true` branch the current
// code already takes, and show the flush re-runs the weak-reading derived and
// converges it to the dead-target reading. SOURCE-PRESENCE (AP#15): the
// remaining gap in that argument is the fix's scenario in which NO signal is
// dirty, only a computation; both `flush_graph`'s round guard and
// `has_pending()` already key on the computation bit, so a dirty computation
// with an empty dep set is collected and run.
#[test]
fn v7_a_dirty_bit_surviving_the_disposal_does_re_run_and_converge_the_derived() {
    let (converged, flush_guard, pending_guard) = on_main(|| {
        let base = settled();
        let live = Signal::new(1_i64);
        let target = Signal::new(5_i64);
        let weak = target.downgrade();
        let d = derived({
            let live = live.clone();
            move || live.get() + weak.upgrade().map(|s| s.get()).unwrap_or(-100)
        });
        SignalRuntime::flush();
        assert_eq!(d.peek(), 6, "v7 setup: the derived tracks both cells");

        // Mark the computation dirty FIRST, so the bit is true when
        // `dispose_signal_cell` re-settles it — the state the one-line fix
        // would produce unconditionally.
        live.set(2);
        drop(target);
        SignalRuntime::drain_graveyard();
        SignalRuntime::flush();
        let converged = d.peek();

        drop(d);
        drop(live);
        assert_eq!(settled(), base, "v7 must leave nothing behind");

        let graph = read_src("graph.rs");
        let runtime = read_src("runtime.rs");
        let flush_guard = graph.contains("let any_dirty_comp = graph")
            && graph.contains("if dirty.is_empty() && !any_dirty_comp {");
        let pending_guard = runtime.contains("|| g.any_dirty_computation(|_| true)");

        (converged, flush_guard, pending_guard)
    });

    assert_eq!(
        converged, -98,
        "MEASURED. When the subscribing computation's dirty bit SURVIVES the \
         disposal of a tracked dep, the very next flush re-runs the \
         weak-reading body, `upgrade()` returns `None`, the memoized write \
         sees -98 != 6 and lands. Every step downstream of W6-2's suggested \
         `comp.dirty = true` therefore already works today; the fix's only job \
         is to set the bit."
    );

    assert!(
        flush_guard && pending_guard,
        "AP#18 for W6-2, the remaining gap: the fix's own scenario has NO dirty \
         signal, only a dirty computation with an EMPTY dep set. \
         `flush_graph`'s round guard reads `if dirty.is_empty() && \
         !any_dirty_comp {{ return Converged }}` ({flush_guard}) and \
         `has_pending()` ORs in `g.any_dirty_computation(|_| true)` \
         ({pending_guard}), so such a computation is still collected by the \
         derived phase and still wakes the host. The W6-2 witness as originally \
         polarised (`w2_reclaiming_a_tracked_dep_must_re_run_its_subscriber_\
         not_freeze_it`) therefore DID flip green under its own suggested fix — \
         the fix was mechanically sound, which is precisely why the question \
         had to be settled on doctrine rather than on whether it worked.\n\
         \n\
         SINCE ADJUDICATED. The owner ruled for the incumbent reclaim-FREEZE \
         semantics, and that witness was re-baselined onto the ruling as \
         `adv_break_v2_wave6_proptest.rs::w2_reclaiming_a_tracked_dep_freezes_\
         its_subscriber_finally_and_never_reruns_it` (+ a generated property \
         arm). This verify test is UNCHANGED and still GREEN: what it measures \
         is that the fix's machinery would have worked, not that it should be \
         applied — and that fact is exactly what makes `v9` below, and the \
         re-baselined witness, load-bearing rather than accidental."
    );
}

// =========================================================================
// v8 — W6-2 breadth: no `WeakSignal` required.
// =========================================================================

// v8 — W6-2 frames the shape as the `WeakSignal` registry idiom. The hazard is
// broader than that: any body that reaches a signal through indirection it does
// not own reaches the same state. Here the body reads through a plain
// `Rc<RefCell<Option<Signal<i64>>>>` registry and a third party clears the
// slot. No weak handle exists anywhere in this test.
#[test]
fn v8_the_same_freeze_is_reachable_with_no_weak_handle_anywhere() {
    let (before, after, pending) = on_main(|| {
        let base = settled();
        let registry: Rc<RefCell<Option<Signal<i64>>>> =
            Rc::new(RefCell::new(Some(Signal::new(5_i64))));
        let d = derived({
            let registry = Rc::clone(&registry);
            move || {
                let slot = registry.borrow();
                slot.as_ref().map(|s| s.get()).unwrap_or(-3)
            }
        });
        SignalRuntime::flush();
        let before = d.peek();

        // A third party evicts the entry — this drops the LAST owning handle.
        let evicted = registry.borrow_mut().take();
        drop(evicted);
        SignalRuntime::drain_graveyard();
        let pending = SignalRuntime::has_pending();
        SignalRuntime::flush();
        SignalRuntime::flush();
        let after = d.peek();

        drop(d);
        drop(registry);
        assert_eq!(settled(), base, "v8 must leave nothing behind");
        (before, after, pending)
    });

    assert_eq!(
        (before, after, pending),
        (5, 5, false),
        "MEASURED. No `WeakSignal` is involved: the body reads through an \
         `Rc<RefCell<Option<Signal<i64>>>>` registry, and evicting the entry \
         leaves the derived reporting 5 while its own body now evaluates to \
         -3, with `has_pending()` false. W6-2's hazard is the general \
         \"tracked but not owned\" shape, not a `WeakSignal` peculiarity — \
         which makes its \"the crate RECOMMENDS it\" argument unnecessary as \
         well as loose."
    );
}

// =========================================================================
// v9 — W6-2 prior art: the freeze is already pinned as DEFINED behavior.
// =========================================================================

/// The crate's own `tests/` directory, for the AP#15 corpus probe.
fn read_test(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

// v9 — W6-2 presents the freeze as an undiscovered hole ("NOT on the waves 1-5
// known list", "no diagnostic", "invisible until a body reads through a handle
// it does not own"). The crate's own V2 adversarial corpus says otherwise:
// `adv_v2_derived_effect_ownership.rs::a2_middle_derived_cell_reclaimed_downstream_freezes_at_last_value`
// builds the SAME body — `weak.upgrade().map(|s| s.get()).unwrap_or(-1)`, same
// sentinel — and pins the freeze as "the defined downstream behavior", with an
// explicit assertion that the `-1` sentinel is NEVER surfaced. This arm
// rebuilds that shape (a → b → c with the MIDDLE derived reclaimed, which is
// the a2 topology and not the source-signal topology W6-2 uses) so the conflict
// is measured here too, and then pins the corpus text that makes it a
// deliberate design pin rather than an accident.
#[test]
fn v9_the_corpus_already_pins_the_freeze_as_defined_behavior_and_the_fix_breaks_it() {
    let (chain_before, chain_after, pins_defined_behavior, pins_the_sentinel_is_unseen) =
        on_main(|| {
            // ---- the a2 topology: the reclaimed cell is a DERIVED output. --
            let base = settled();
            let a = Signal::new(1_i64);
            let b = derived({
                let a = a.clone();
                move || a.get() * 10
            });
            let weak_b = b.downgrade();
            let c = derived(move || weak_b.upgrade().map(|s| s.get()).unwrap_or(-1));
            SignalRuntime::flush();
            a.set(2);
            SignalRuntime::flush();
            let chain_before = c.peek();

            drop(b);
            SignalRuntime::drain_graveyard();
            a.set(3);
            SignalRuntime::flush();
            let chain_after = c.peek();

            drop(c);
            drop(a);
            assert_eq!(settled(), base, "v9 must leave nothing behind");

            let corpus = read_test("adv_5/adv_v2_derived_effect_ownership.rs");
            let pins_defined_behavior = corpus
                .contains("fn a2_middle_derived_cell_reclaimed_downstream_freezes_at_last_value")
                && corpus.contains("pin the defined")
                && corpus.contains("weak_b.upgrade().map(|s| s.get()).unwrap_or(-1)");
            let pins_the_sentinel_is_unseen = corpus.contains("the -1 sentinel is never observed");

            (
                chain_before,
                chain_after,
                pins_defined_behavior,
                pins_the_sentinel_is_unseen,
            )
        });

    assert_eq!(
        (chain_before, chain_after),
        (20, 20),
        "MEASURED. The a2 topology reproduces W6-2's freeze exactly: after the \
         middle derived is reclaimed, the downstream consumer stays at 20 \
         forever instead of surfacing its -1 sentinel."
    );

    assert!(
        pins_defined_behavior && pins_the_sentinel_is_unseen,
        "PRIOR ART. `tests/adv_v2_derived_effect_ownership.rs` already contains \
         `a2_middle_derived_cell_reclaimed_downstream_freezes_at_last_value`, \
         built on the byte-identical body \
         `weak_b.upgrade().map(|s| s.get()).unwrap_or(-1)`, whose docstring \
         says it exists to \"pin the defined downstream behavior\" and which \
         asserts in so many words that \"the -1 sentinel is never observed\". \
         That test is GREEN in this tree (verified by a named nextest run). So \
         W6-2 is a DESIGN DISAGREEMENT with an existing, argued pin — not an \
         invisible hole — and its suggested one-line `comp.dirty = true` in \
         `dispose_signal_cell` would surface the sentinel and turn that GREEN \
         test RED. W6-2's own AP#18 self-check asserts the opposite (\"For \
         every other call site in-crate the subscriber owns its deps ... no \
         observable change\"); this file is the counterexample."
    );
}
