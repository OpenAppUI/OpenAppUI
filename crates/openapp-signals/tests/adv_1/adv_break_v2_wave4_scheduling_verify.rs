//! VERIFIER PROBES for the wave-4 "flush-scheduling-and-rank" findings.
//!
//! This is **not** a witness file. Every probe here is GREEN by construction:
//! it *measures* the runtime and reports what it saw via `eprintln!` (run with
//! `--no-capture`). The verdicts live in the reviewer's report, not in these
//! assertions — so this file does not encode any bug and does not block any
//! fix.
//!
//! Each probe re-derives one wave-4 claim from a DIFFERENT construction than
//! the auditor used, and nextest's process-per-test isolation guarantees a
//! virgin runtime for every probe (so no claim can be an artifact of
//! sibling-test residue or slot reuse — which is exactly what `v2*` checks for
//! the W2 "cliff at 17 links").

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, ReadSignal, Signal, SignalRuntime};

use openapp_test_worker::on_main;

/// Run `f` with the panic hook muted; return the panic payload as a String.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".into()),
        ),
    }
}

// =========================================================================
// W1 probe — effect-phase staleness, and whether it is ORDER-dependent.
// =========================================================================
//
// Independent construction: no `tick` fan-in latch, no logging derived. Two
// effects both subscribed to one trigger; the FIRST writes the derived's
// source, the SECOND reads (source, derived). Then the SAME graph is built a
// second time with the registration order swapped, to test whether the tear
// is a property of the phase split or merely of one registration order.
#[test]
fn v1_w1_effect_phase_staleness_and_order_sensitivity() {
    let (writer_first, reader_first) = on_main(|| {
        fn build(writer_first: bool) -> Vec<(i32, i32)> {
            let trigger = Signal::new(0_i32);
            let src = Signal::new(1_i32);
            let doubled = {
                let src = src.clone();
                derived(move || src.get() * 2)
            };
            let log: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));

            let mk_writer = || {
                let (trigger, src) = (trigger.clone(), src.clone());
                guarded_effect(move || {
                    let t = trigger.get();
                    if t > 0 {
                        src.set(t);
                    }
                })
            };
            let mk_reader = || {
                let (trigger, src, doubled) = (trigger.clone(), src.clone(), doubled.clone());
                let log = Rc::clone(&log);
                guarded_effect(move || {
                    let _ = trigger.get();
                    log.borrow_mut().push((src.get(), doubled.get()));
                })
            };
            // Keep both handles alive for the whole flush.
            let (_a, _b) = if writer_first {
                let w = mk_writer();
                let r = mk_reader();
                (w, r)
            } else {
                let r = mk_reader();
                let w = mk_writer();
                (r, w)
            };
            SignalRuntime::flush();
            log.borrow_mut().clear();
            trigger.set(21);
            SignalRuntime::flush();
            log.borrow().clone()
        }
        (build(true), build(false))
    });

    let torn = |v: &[(i32, i32)]| -> Vec<(i32, i32)> {
        v.iter().copied().filter(|(s, d)| *d != *s * 2).collect()
    };
    eprintln!("[v1/W1] writer-registered-first observations: {writer_first:?}");
    eprintln!("[v1/W1]   torn pairs: {:?}", torn(&writer_first));
    eprintln!("[v1/W1] reader-registered-first observations: {reader_first:?}");
    eprintln!("[v1/W1]   torn pairs: {:?}", torn(&reader_first));
    // Sanity only: the flush must have converged and the effect must have run.
    assert!(!writer_first.is_empty() && !reader_first.is_empty());
}

// =========================================================================
// W2 probes — is the "cliff at 17 links" real in a VIRGIN runtime?
// =========================================================================
//
// The auditor scanned lengths 8/12/16/17/20/40 inside ONE test process, with
// `drain_graveyard()` between builds. Slot reuse across those builds is
// exactly the hazard the crate's own S4-G2 tests worry about, so the cliff
// could in principle be residue. These three probes each run in their own
// nextest process with nothing built before them.

/// Build `links` chained deriveds plus one summary that reads every link.
/// Returns (panic message if any, number of summary recomputes, tail value).
fn chain_plus_summary(links: usize) -> (Option<String>, u32, i64) {
    let src = Signal::new(0_i64);
    let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(links);
    {
        let s = src.clone();
        chain.push(derived(move || s.get() + 1));
    }
    for i in 1..links {
        let prev = chain[i - 1].clone();
        chain.push(derived(move || prev.get() + 1));
    }
    let summary_runs = Rc::new(Cell::new(0_u32));
    let summary = {
        let c = chain.clone();
        let runs = Rc::clone(&summary_runs);
        derived(move || {
            runs.set(runs.get() + 1);
            c.iter().map(|d| d.get()).sum::<i64>()
        })
    };
    SignalRuntime::flush();
    summary_runs.set(0);
    src.set(1);
    let msg = catch_msg(SignalRuntime::flush);
    let tail = chain[links - 1].peek();
    drop((chain, summary, src));
    (msg, summary_runs.get(), tail)
}

#[test]
fn v2_w2_sixteen_links_plus_summary_in_a_virgin_runtime() {
    let (msg, runs, tail) = on_main(|| chain_plus_summary(16));
    eprintln!("[v2/W2] L=16  panic={msg:?}  summary_recomputes={runs}  tail={tail}");
}

#[test]
fn v3_w2_seventeen_links_plus_summary_in_a_virgin_runtime() {
    let (msg, runs, tail) = on_main(|| chain_plus_summary(17));
    eprintln!("[v3/W2] L=17  panic={msg:?}  summary_recomputes={runs}  tail={tail}");
    eprintln!(
        "[v3/W2] (in a virgin runtime the chain occupies ComputationKey 1..=17 \
         and the SUMMARY is ComputationKey(18v1) — compare the key named in the \
         report above)"
    );
}

#[test]
fn v4_w2_seventeen_links_without_a_summary_in_a_virgin_runtime() {
    let (msg, tail) = on_main(|| {
        const L: usize = 17;
        let src = Signal::new(0_i64);
        let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(L);
        {
            let s = src.clone();
            chain.push(derived(move || s.get() + 1));
        }
        for i in 1..L {
            let prev = chain[i - 1].clone();
            chain.push(derived(move || prev.get() + 1));
        }
        SignalRuntime::flush();
        src.set(1);
        let msg = catch_msg(SignalRuntime::flush);
        let tail = chain[L - 1].peek();
        drop((chain, src));
        (msg, tail)
    });
    eprintln!("[v4/W2] L=17, NO summary  panic={msg:?}  tail={tail} (want 18)");
}

// =========================================================================
// W3 probe — whole-flush abandonment, using a DIFFERENT cycle shape.
// =========================================================================
//
// The auditor's offender is a derived that reads its own output through an
// `Rc<RefCell<Option<Signal>>>` back-reference. This probe uses the crate's
// OWN canonical derived-arm cycle instead (a derived that reads AND writes a
// plain signal — the exact construction of
// `tests/spec_flush-cycles_pure_derived_chain_no_effect_caps.rs`), so the
// starvation claim cannot be an artefact of the back-reference trick. It also
// measures whether an unrelated DERIVED is starved too, not just an effect.
#[test]
fn v5_w3_cap_trip_abandons_unrelated_work_canonical_cycle_shape() {
    let (ctrl, eff_after, eff_after_retries, der_after, pending, trips, report) = on_main(|| {
        let spin = Signal::new(0_i32);
        let armed = Signal::new(false);
        let _cyclic = {
            let (spin, armed) = (spin.clone(), armed.clone());
            derived(move || {
                let v = spin.get();
                if armed.get() {
                    spin.set(v + 1);
                }
                v
            })
        };

        let unrelated = Signal::new(0_i32);
        let seen = Rc::new(Cell::new(-1_i32));
        let _watch = {
            let (unrelated, seen) = (unrelated.clone(), Rc::clone(&seen));
            guarded_effect(move || seen.set(unrelated.get()))
        };
        let mirror = {
            let unrelated = unrelated.clone();
            derived(move || unrelated.get() * 1000)
        };
        SignalRuntime::flush();

        unrelated.set(7);
        SignalRuntime::flush();
        let ctrl = seen.get();

        armed.set(true);
        unrelated.set(11);
        let report = catch_msg(SignalRuntime::flush);
        let eff_after = seen.get();
        let der_after = mirror.peek();
        let pending = SignalRuntime::has_pending();

        let mut trips = 0;
        for _ in 0..3 {
            if catch_msg(SignalRuntime::flush).is_some() {
                trips += 1;
            }
        }
        (
            ctrl,
            eff_after,
            seen.get(),
            der_after,
            pending,
            trips,
            report,
        )
    });
    eprintln!("[v5/W3] control (cycle disarmed) effect saw {ctrl} (want 7)");
    eprintln!("[v5/W3] after the tripping flush: effect saw {eff_after}, unrelated DERIVED = {der_after} (11*1000 = 11000 would be converged)");
    eprintln!("[v5/W3] after 3 more flushes: effect saw {eff_after_retries}; has_pending={pending}; {trips}/3 recovery flushes also tripped");
    eprintln!("[v5/W3] report: {report:?}");
}

// =========================================================================
// W4 probe — dep-set truncation on a panicking re-run: effect AND derived.
// =========================================================================
//
// Independent construction (three deps, panic between dep #1 and deps #2/#3)
// plus the arm the auditor did not test: the same shape on a DERIVED, to check
// whether the claim generalises from `effect` to `run_computation` as a whole.
#[test]
fn v6_w4_dep_truncation_after_a_panicking_rerun() {
    let (eff_ctrl, eff_b_after, eff_c_after, eff_pending, der_ctrl, der_after) = on_main(|| {
        // --- effect arm -------------------------------------------------
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let c = Signal::new(0_i32);
        let boom = Rc::new(Cell::new(false));
        let sum = Rc::new(Cell::new(-1_i32));
        let _eff = {
            let (a, b, c) = (a.clone(), b.clone(), c.clone());
            let (boom, sum) = (Rc::clone(&boom), Rc::clone(&sum));
            guarded_effect(move || {
                let av = a.get();
                if boom.get() {
                    panic!("transient");
                }
                sum.set(av + b.get() + c.get());
            })
        };
        SignalRuntime::flush();
        b.set(5);
        SignalRuntime::flush();
        let eff_ctrl = sum.get();

        boom.set(true);
        a.set(1);
        let _ = catch_msg(SignalRuntime::flush);
        boom.set(false);

        b.set(50);
        SignalRuntime::flush();
        let eff_b_after = sum.get();
        c.set(700);
        SignalRuntime::flush();
        let eff_c_after = sum.get();
        let eff_pending = SignalRuntime::has_pending();

        // --- derived arm ------------------------------------------------
        let da = Signal::new(0_i32);
        let db = Signal::new(0_i32);
        let dboom = Rc::new(Cell::new(false));
        let out = {
            let (da, db) = (da.clone(), db.clone());
            let dboom = Rc::clone(&dboom);
            derived(move || {
                let x = da.get();
                if dboom.get() {
                    panic!("transient-derived");
                }
                x + db.get()
            })
        };
        SignalRuntime::flush();
        db.set(3);
        SignalRuntime::flush();
        let der_ctrl = out.peek();

        dboom.set(true);
        da.set(1);
        let _ = catch_msg(SignalRuntime::flush);
        dboom.set(false);

        db.set(30);
        SignalRuntime::flush();
        let der_after = out.peek();

        (
            eff_ctrl,
            eff_b_after,
            eff_c_after,
            eff_pending,
            der_ctrl,
            der_after,
        )
    });
    eprintln!("[v6/W4] EFFECT control: b=5 -> sum {eff_ctrl} (want 5)");
    eprintln!("[v6/W4] EFFECT after one caught panic: b=50 -> sum {eff_b_after} (want 51); then c=700 -> sum {eff_c_after} (want 751); has_pending={eff_pending}");
    eprintln!("[v6/W4] DERIVED control: db=3 -> out {der_ctrl} (want 3)");
    eprintln!("[v6/W4] DERIVED after one caught panic: db=30 -> out {der_after} (want 31)");
}

// =========================================================================
// W4 follow-up — is the truncation really PERMANENT?
// =========================================================================
//
// W4's assertion message says the effect is "permanently deaf" and that there
// is "no wake left to repair it". The dep set is only truncated, though — the
// deps read BEFORE the panic point survive, so a later write to one of THOSE
// should re-run the body and re-record everything. This probe measures the
// difference between (a) a panic after one read (a surviving dep remains) and
// (b) a panic before ANY read (nothing survives, so nothing can ever wake it).
#[test]
fn v8_w4_truncation_repairs_itself_on_a_write_to_a_surviving_dep() {
    let (after_truncation, after_writing_surviving_dep) = on_main(|| {
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let boom = Rc::new(Cell::new(false));
        let sum = Rc::new(Cell::new(-1_i32));
        let _eff = {
            let (a, b) = (a.clone(), b.clone());
            let (boom, sum) = (Rc::clone(&boom), Rc::clone(&sum));
            guarded_effect(move || {
                let av = a.get();
                if boom.get() {
                    panic!("transient");
                }
                sum.set(av * 100 + b.get());
            })
        };
        SignalRuntime::flush();

        boom.set(true);
        a.set(1);
        let _ = catch_msg(SignalRuntime::flush);
        boom.set(false);

        b.set(7);
        SignalRuntime::flush();
        let after_truncation = sum.get(); // `b` alone must not reach it

        a.set(2);
        SignalRuntime::flush();
        (after_truncation, sum.get())
    });
    eprintln!(
        "[v8/W4] after panic, b=7 alone -> sum {after_truncation} (a truncated dep set ignores b)"
    );
    eprintln!("[v8/W4] then a=2 (a SURVIVING dep) -> sum {after_writing_surviving_dep} (207 means the dep set self-healed)");
}

#[test]
fn v9_w4_a_panic_before_any_read_orphans_the_computation_forever() {
    let (before, after_a, after_b, pending) = on_main(|| {
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let boom = Rc::new(Cell::new(false));
        let sum = Rc::new(Cell::new(-1_i32));
        let _eff = {
            let (a, b) = (a.clone(), b.clone());
            let (boom, sum) = (Rc::clone(&boom), Rc::clone(&sum));
            guarded_effect(move || {
                // The panic is the FIRST statement: no read is re-recorded.
                if boom.get() {
                    panic!("transient-before-any-read");
                }
                sum.set(a.get() * 100 + b.get());
            })
        };
        SignalRuntime::flush();
        let before = sum.get();

        boom.set(true);
        a.set(1);
        let _ = catch_msg(SignalRuntime::flush);
        boom.set(false);

        a.set(3);
        SignalRuntime::flush();
        let after_a = sum.get();
        b.set(4);
        SignalRuntime::flush();
        (before, after_a, sum.get(), SignalRuntime::has_pending())
    });
    eprintln!("[v9/W4] baseline sum {before}");
    eprintln!("[v9/W4] after a panic taken before ANY read: a=3 -> sum {after_a}; b=4 -> sum {after_b} (304 would mean it recovered); has_pending={pending}");
    eprintln!(
        "[v9/W4] NOTE: `boom` is a plain Rc<Cell>, not a Signal, so the panic \
         path records no dep at all — the computation is left with an EMPTY dep \
         set and nothing in the graph can ever wake it again."
    );
}

// =========================================================================
// W5 probe — what the cycle report actually contains.
// =========================================================================
#[test]
fn v7_w5_cycle_report_text() {
    let msg = on_main(|| {
        let spin = Signal::new(0_i32);
        let _cyclic = {
            let spin = spin.clone();
            derived(move || {
                let v = spin.get();
                spin.set(v + 1);
                v
            })
        };
        catch_msg(SignalRuntime::flush)
    });
    let msg = msg.unwrap_or_else(|| "<no panic>".into());
    eprintln!("[v7/W5] report: {msg}");
    eprintln!(
        "[v7/W5] contains \".rs:\"        = {}",
        msg.contains(".rs:")
    );
    eprintln!(
        "[v7/W5] contains \"cycle detected\" = {}",
        msg.contains("cycle detected")
    );
}
