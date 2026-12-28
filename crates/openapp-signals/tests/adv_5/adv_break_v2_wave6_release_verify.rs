//! SKEPTICAL VERIFICATION of the wave-6 "release-profile differential" audit
//! (`tests/adv_break_v2_wave6_release.rs`, findings W6R-1 / W6R-2 / W6R-3).
//!
//! Everything here was measured on branch `sv2-wave6` in the worktree
//! `$WORKTREE`, in BOTH profiles.
//!
//! # What I reproduced
//!
//! The auditor's file behaves exactly as reported: `8 passed, 3 failed` under
//! `cargo nextest run -p openapp-signals --test adv_break_v2_wave6_release` and
//! the identical `8 passed, 3 failed` with `--release`, the same three `w*` RED
//! in both. The release build really is broken:
//!
//! ```text
//! $ cargo build -p openapp-signals --release --tests --keep-going
//! error: could not compile `openapp-signals`
//!        (test "spec_flush-cycles_three_node_derived_only_cycle_caps_bounded")
//!        due to 2 previous errors
//! error: could not compile `openapp-signals`
//!        (test "harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted")
//!        due to 3 previous errors
//! error: could not compile `openapp-signals`
//!        (test "spec_runaway_acyclic_effect_chain_classified_as_cycle")
//!        due to 2 previous errors
//! ```
//!
//! # What the audit got wrong
//!
//! * `w1` (mine) — **THREE** targets fail the release build, not two. The
//!   third, `spec_runaway_acyclic_effect_chain_classified_as_cycle.rs`, fails
//!   with a DIFFERENT error class (`E0507: cannot move out of index of
//!   Vec<Signal<i64>>`, lines 314-315) and is NOT in the auditor's `unmigrated`
//!   predicate — it appears only in that witness's prose. A maker who does
//!   exactly what W6R-1's `suggested_fix` says ("apply the V2 clone idiom to
//!   the two release-only bodies") greens `w3` while
//!   `cargo build -p openapp-signals --release --tests` STILL FAILS. That is
//!   the wave-5 "assertion measures something weaker than the claim" shape.
//! * `w2` (mine) — W6R-2's witness asserts
//!   `cycle_arm.contains("openapp_trace::")` over the region
//!   `FlushOutcome::CycleHit .. crate::signal::drain_graveyard();`. Step 1 of
//!   its OWN suggested fix ("move the outcome match ABOVE `span_exit!(span)`")
//!   drops the pre-existing `openapp_trace::span_exit!(span);` into that
//!   region. A pure reordering — which adds no cycle information anywhere —
//!   therefore greens the witness with the reported gap fully intact.
//!
//! # What the audit UNDER-claimed
//!
//! * `w3` (mine, release-only) — W6R-3's witness proves only that the
//!   precondition was false. It does not show a leak actually escaping. It
//!   does: a pre-registered effect whose body retains a `Signal` is a leak the
//!   harness catches on a healthy graph and MISSES over an unsettled settle.
//!
//! # Green pins — attacks on the audit that FAILED
//!
//! `g1` the migration really did run on every debug twin (the cfg gate is the
//! discriminator); `g2` the rustdoc strip in W6R-3's source arm is genuinely
//! load-bearing, as its AP#18 self-check claims; `g3` a `log`-only diagnostic
//! is this crate's ESTABLISHED pattern, not a one-off omission at the cycle
//! site (`leak_sentinel` warns the same way), which refutes W6R-2's "the ONE
//! diagnostic ... that is NOT on the framework's own observability channel";
//! `g4` `SignalRuntime::last_flush_report()` is a public, in-process report
//! that a flush did not converge, which refutes W6R-2's "the ONLY thing in the
//! process that says so is [the `log::error!`]".

#![forbid(unsafe_code)]

use std::panic::AssertUnwindSafe;

use openapp_signals::{derived, guarded_effect, ReadSignal, Signal, SignalRuntime};

#[cfg(not(debug_assertions))]
use openapp_signals::{leak_check::LeakCheck, EffectHandle};
#[cfg(not(debug_assertions))]
use std::cell::RefCell;
#[cfg(not(debug_assertions))]
use std::rc::Rc;

// =========================================================================
// Singleton `on_main` worker — the house idiom, verbatim.
// =========================================================================

use openapp_test_worker::on_main;

/// Run `f` with the panic hook muted; return the panic message if it panicked.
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
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

const PROFILE: &str = if cfg!(debug_assertions) {
    "DEBUG (debug_assertions ON)"
} else {
    "RELEASE (debug_assertions OFF)"
};

fn read_src(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

fn read_test(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// The three test targets that `cargo build -p openapp-signals --release
/// --tests --keep-going` reported as failing on this tree, paired with the
/// verbatim pre-V2 `Copy`-era construct that is the compile error's site.
const THREE_NODE: &str = "spec_1/spec_flush-cycles_three_node_derived_only_cycle_caps_bounded.rs";
const CAP_COUNTED: &str =
    "harden/harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs";
const RUNAWAY: &str = "spec_2/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs";
const AUDIT_FILE: &str = "adv_5/adv_break_v2_wave6_release.rs";

/// A 24-link acyclic derived pipeline plus a summary reader — wave-4
/// scheduling W2's shape. It used to be a reproducible "flush that does not
/// converge"; since that finding was fixed at the root (the Kahn rank covers
/// the transitive dirty closure, so the whole chain settles in one pass) it
/// serves the opposite role here: `g4`'s CONTROL that an acyclic, effect-free
/// graph reports no runaway at any depth.
fn acyclic_over_cap() -> (Signal<i64>, Vec<ReadSignal<i64>>, ReadSignal<i64>) {
    const LINKS: usize = 24;
    let src = Signal::new(0_i64);
    let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(LINKS);
    {
        let s = src.clone();
        chain.push(derived(move || s.get() + 1));
    }
    for i in 1..LINKS {
        let prev = chain[i - 1].clone();
        chain.push(derived(move || prev.get() + 1));
    }
    let summary = {
        let c = chain.clone();
        derived(move || c.iter().map(|d| d.get()).sum::<i64>())
    };
    (src, chain, summary)
}

// =========================================================================
// w1 — EVERY release-only arm that fails the build must be flagged, not two
//      of the three.
// =========================================================================
//
// W6R-1's claim ("two test targets fail to compile under `--release`") is
// short by one. Measured on this tree with `--keep-going` so cargo does not
// stop at the first broken target:
//
//   error: could not compile `openapp-signals`
//          (test "spec_flush-cycles_three_node_derived_only_cycle_caps_bounded")
//   error: could not compile `openapp-signals`
//          (test "harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted")
//   error: could not compile `openapp-signals`
//          (test "spec_runaway_acyclic_effect_chain_classified_as_cycle")
//
// The third is a DIFFERENT error class — E0507 rather than E0382 — because its
// V1-era construct is an indexing move out of a `Vec<Signal<i64>>` rather than
// a `move ||` capture:
//
//   error[E0507]: cannot move out of index of `Vec<openapp_signals::Signal<i64>>`
//      --> tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs:314:28
//   error[E0507]: cannot move out of index of `Vec<openapp_signals::Signal<i64>>`
//      --> tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs:315:29
//
// The auditor's `w3` predicate is exactly two conditions — the three-node
// release twin must carry `a.clone()`, and the cap-counted file must no longer
// carry `let b = derived(move || a.get() + 1);`. Neither mentions the third
// file, which appears in that witness only as prose in the CONSEQUENCE list.
// So a maker who does precisely what W6R-1's `suggested_fix` instructs greens
// `w3` while the build it names is still red.
//
// This witness asserts the property the audit was reaching for and covers all
// three sites, so it greens if and only if the release suite actually builds.
// CONTROL: the third file's broken body really is release-gated and really is
// indexing a `Vec<Signal<_>>` (i.e. E0507 is not an artefact of my reading).
#[test]
fn w1_no_release_gated_test_body_may_still_carry_a_pre_v2_copy_construct() {
    let three_node = read_test(THREE_NODE);
    let cap_counted = read_test(CAP_COUNTED);
    let runaway = read_test(RUNAWAY);
    let audit = read_test(AUDIT_FILE);

    // CONTROL — the third file's failing body is genuinely a
    // `#[cfg(not(debug_assertions))]` arm holding a `Vec<Signal<i64>>` that it
    // indexes by value, which is precisely what E0507 reports.
    let rel_at = runaway
        .find("fn cross_round_acyclic_effect_chain_trips_runaway_guard_release")
        .expect("CONTROL BROKEN — the runaway file's release twin is gone");
    let rel_body = &runaway[rel_at..];
    assert!(
        runaway.contains("#[cfg(not(debug_assertions))]"),
        "CONTROL BROKEN — {RUNAWAY} is no longer profile-split. [{PROFILE}]"
    );
    assert!(
        rel_body.contains("let sigs: Vec<Signal<i64>>"),
        "CONTROL BROKEN — the runaway release twin no longer holds a \
         `Vec<Signal<i64>>`, so the E0507 site this witness tracks is gone. \
         [{PROFILE}]"
    );

    // The three verbatim pre-V2 constructs, one per broken target.
    let three_node_rel = three_node
        .find("fn three_node_cycle_release_terminates_bounded")
        .map(|at| &three_node[at..])
        .expect("CONTROL BROKEN — the three-node release twin is gone");
    let mut still_broken: Vec<&str> = Vec::new();
    if !three_node_rel.contains("a.clone()") {
        still_broken.push(THREE_NODE);
    }
    if cap_counted.contains("let b = derived(move || a.get() + 1);") {
        still_broken.push(CAP_COUNTED);
    }
    if rel_body.contains("let read = sigs[i - 1];") || rel_body.contains("let write = sigs[i];") {
        still_broken.push(RUNAWAY);
    }

    // Does the audit's own predicate cover the third one? Its two conditions
    // are keyed on two `const`s; the third filename occurs only in prose.
    let audit_predicate_covers_runaway = audit.contains("unmigrated.push(RUNAWAY)")
        || audit.contains("let read = sigs[i - 1];")
        || audit.contains("let write = sigs[i];");

    assert!(
        still_broken.is_empty(),
        "THE RELEASE BUILD OF THIS CRATE'S TESTS IS BROKEN IN {n} TARGETS, AND \
         THE WAVE-6 WITNESS FOR IT FLAGS ONLY TWO.\n\
         \n\
         Still carrying a pre-V2 `Copy`-era construct: {still_broken:?}\n\
         Does `{AUDIT_FILE}`'s `unmigrated` predicate cover \
         `{RUNAWAY}`? {audit_predicate_covers_runaway}\n\
         \n\
         MEASURED, verbatim, on this tree:\n\
         \n\
           $ cargo build -p openapp-signals --release --tests --keep-going\n\
           error: could not compile `openapp-signals` (test \
             \"spec_flush-cycles_three_node_derived_only_cycle_caps_bounded\") \
             due to 2 previous errors\n\
           error: could not compile `openapp-signals` (test \
             \"harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted\") \
             due to 3 previous errors\n\
           error: could not compile `openapp-signals` (test \
             \"spec_runaway_acyclic_effect_chain_classified_as_cycle\") \
             due to 2 previous errors\n\
           error[E0507]: cannot move out of index of \
             `Vec<openapp_signals::Signal<i64>>`\n\
              --> tests/{RUNAWAY}:314:28\n\
           error[E0507]: cannot move out of index of \
             `Vec<openapp_signals::Signal<i64>>`\n\
              --> tests/{RUNAWAY}:315:29\n\
         \n\
         WHY THE EXISTING WITNESS IS NOT ENOUGH (AP#18). \
         `{AUDIT_FILE}`'s `w3` asserts exactly two conditions: the three-node \
         release twin must contain `a.clone()`, and `{CAP_COUNTED}` must no \
         longer contain `let b = derived(move || a.get() + 1);`. Its \
         `suggested_fix` says \"apply the V2 clone idiom to the TWO \
         release-only bodies\". A maker who does exactly that turns `w3` \
         GREEN while `cargo build -p openapp-signals --release --tests` is \
         still RED on `{RUNAWAY}` — the witness can be satisfied with the \
         defect it reports still present. `{RUNAWAY}` is named in that \
         witness's CONSEQUENCE prose but is absent from its predicate, so the \
         panic message is where the load-bearing information lives instead of \
         the assertion.\n\
         \n\
         MECHANISM. Two distinct V1-era idioms rotted behind the same \
         `cfg` gate, and they need different repairs. E0382 (the two files \
         the audit found): a non-`Copy` `Signal` captured by `move ||` and \
         then used again — fix by cloning at the capture site. E0507 (the \
         file it missed): `let read = sigs[i - 1];` moves out of a \
         `Vec<Signal<i64>>` index, which was free while `Signal` was `Copy` \
         — fix with `sigs[i - 1].clone()`. Both are invisible to the default \
         dev-profile gate because `#[cfg(not(debug_assertions))]` bodies \
         compile to nothing there.\n\
         \n\
         FIX. Migrate all three release-only bodies, and make \
         `cargo build -p openapp-signals --release --tests` a standing gate — \
         which is the only check that cannot be short by one file. This \
         witness greens when the last of the three constructs is gone.",
        n = still_broken.len(),
    );
}

// =========================================================================
// w2 — the trace-channel witness must not be greenable by a pure reordering.
// =========================================================================
//
// W6R-2's witness computes `cycle_arm` as the source region from
// `"FlushOutcome::CycleHit"` to `"crate::signal::drain_graveyard();"` and
// asserts `cycle_arm.contains("openapp_trace::")`. Its own AP#18 note calls
// that "deliberately tolerant of spelling: any `openapp_trace::` emit greens
// it".
//
// It is too tolerant. `runtime.rs` ALREADY contains
// `openapp_trace::span_exit!(span);` — today at runtime.rs:326, one line ABOVE
// the outcome match, hence just outside the region. Step 1 of that witness's
// OWN suggested fix is "move the outcome match ABOVE `span_exit!(span)`".
// Perform only step 1 — a pure reordering that emits nothing new and tells no
// consumer anything about a cycle — and `span_exit!` lands inside the region,
// `contains("openapp_trace::")` becomes true, and the witness goes GREEN with
// the reported gap completely intact.
//
// This test performs that reordering on the REAL `runtime.rs` text (in memory
// — no production file is touched) and evaluates the audit's exact predicate
// against it. CONTROL: the reordering must actually flip the predicate, or
// there would be nothing to report.
#[test]
fn w2_the_trace_channel_witness_must_be_stronger_than_any_openapp_trace_token() {
    const BARE_PREDICATE: &str = "cycle_arm.contains(\"openapp_trace::\")";
    const EXIT: &str = "openapp_trace::span_exit!(span);";
    const ARM_START: &str = "FlushOutcome::CycleHit";
    const ARM_END: &str = "crate::signal::drain_graveyard();";

    let src = read_src("runtime.rs");
    let audit = read_test(AUDIT_FILE);

    // CONTROL — the premise: today the region carries no `openapp_trace::`
    // token at all, which is why the audit's predicate is RED at HEAD.
    let region = |text: &str| -> String {
        let start = text
            .find(ARM_START)
            .expect("CONTROL BROKEN — no CycleHit arm");
        let end = start
            + text[start..]
                .find(ARM_END)
                .expect("CONTROL BROKEN — no trailing reclaim call");
        text[start..end].to_string()
    };
    // RE-POINTED (open-ledger card 7). This CONTROL asserted the premise "the
    // region carries no `openapp_trace::` token at HEAD" — i.e. that W6R-2's
    // witness was still RED. The fix has landed: the `CycleHit` arm now emits
    // a `signal::flush.cycle` companion event inside the span, in BOTH
    // profiles, so the premise is legitimately gone and a control demanding it
    // would make this test un-greenable by the very fix it exists to force.
    //
    // What replaces it is the property that outlives the fix and is the whole
    // point of this probe: the region must carry the REAL EMIT, not merely
    // some `openapp_trace::` token — because the audit's bare predicate could
    // be satisfied by relocating `span_exit!`, which is demonstrated below.
    assert!(
        region(&src).contains("\"signal::flush.cycle\""),
        "CONTROL BROKEN — the `CycleHit` region no longer emits the \
         `signal::flush.cycle` companion event, so the fix this probe was \
         written to police has regressed and the reordering argument below is \
         moot. [{PROFILE}]"
    );

    // Step 1 of the audit's own fix, and nothing else: the outcome match moves
    // above `span_exit!`, i.e. `span_exit!` comes to sit between the match and
    // the trailing reclaim call. Reproduced here by relocating that one line,
    // which is the only ordering fact the audit's predicate reads.
    let reordered =
        src.replacen(EXIT, "", 1)
            .replacen(ARM_END, &format!("{EXIT}\n        {ARM_END}"), 1);
    let reorder_greens_the_audit = region(&reordered).contains("openapp_trace::");

    // CONTROL — the reordering must still DEMONSTRATE the weakness of the bare
    // predicate: relocating `span_exit!` alone must put an `openapp_trace::`
    // token in the region. That is what makes "any `openapp_trace::` token"
    // an inadequate test, and it stays true regardless of the real emit now
    // being there — which is why this arm survives the fix while the premise
    // control above did not.
    assert!(
        reorder_greens_the_audit,
        "CONTROL BROKEN — relocating `{EXIT}` below the outcome match did NOT \
         put an `openapp_trace::` token inside the audited region, so the \
         weakness this test reports is not reproducible. [{PROFILE}]"
    );
    // …and the reordering must NOT be able to fake the real emit. This is the
    // positive statement of the same fact, and it is what the audit's
    // strengthened predicate now rests on.
    let reorder_fakes_the_emit = {
        let bare = src.replacen("\"signal::flush.cycle\"", "\"\"", 1);
        region(&bare.replacen(EXIT, "", 1).replacen(
            ARM_END,
            &format!("{EXIT}\n        {ARM_END}"),
            1,
        ))
        .contains("\"signal::flush.cycle\"")
    };
    assert!(
        !reorder_fakes_the_emit,
        "the reordering must not be able to satisfy the NAMED-emit predicate — \
         if it can, the strengthening is cosmetic. [{PROFILE}]"
    );

    assert!(
        !audit.contains(BARE_PREDICATE),
        "THE WAVE-6 TRACE-CHANNEL WITNESS IS BAND-AID GREENABLE BY A PURE \
         REORDERING.\n\
         \n\
         `{AUDIT_FILE}` asserts `{BARE_PREDICATE}` over the source region \
         `{ARM_START} .. {ARM_END}` of `runtime.rs`. Measured this run, \
         {PROFILE}: relocating the single pre-existing line `{EXIT}` from \
         above the outcome match to below it — step 1 of that witness's OWN \
         two-step suggested fix, performed alone — makes the predicate \
         report SATISFIED ({reorder_greens_the_audit}). No event is added, no \
         field is added, nothing on the trace ring distinguishes an abandoned \
         flush from a converged one, and the finding W6R-2 describes is \
         untouched.\n\
         \n\
         WHY THIS MATTERS (AP#18, the inverse direction). A witness must flip \
         GREEN when its defect is FIXED and must NOT flip green when it is \
         not. This one greens on a no-op refactor, so it cannot be trusted as \
         the gate for the fix it asks for — and `span_exit!` is not a \
         hypothetical band-aid: it is the exact line the witness's own fix \
         instruction tells the maker to move.\n\
         \n\
         FIX. Tighten the predicate so it names an EMIT rather than any \
         `openapp_trace::` token — e.g. require \
         `openapp_trace::event!` inside the region, or require the region to \
         name a cycle-specific event such as `\"signal::flush.cycle\"`. Any \
         predicate that a bare `span_exit!` relocation cannot satisfy greens \
         this test. (Independently: g3 and g4 below show the finding itself \
         is narrower than W6R-2 states.)"
    );
}

// =========================================================================
// w3 — an unsettled settle must not let a REAL leak through (release only).
// =========================================================================
//
// W6R-3's witness proves the precondition is violated — `has_pending()` true
// at both edges, the triggered effect never ran — but stops there. Its stated
// consequence, "converts a real leak regression into a green build", is not
// demonstrated by it. A skeptic's first objection is that the three counts are
// read straight off the slotmaps and do not depend on convergence, so an
// ordinary retained-handle leak would still be caught. That objection is
// half-right: a leak committed by the BODY is still caught (that is
// wave-5 `g7`), but a leak whose mint is DEFERRED to the settle's effect phase
// is not — and "first-run effects have landed before a count is read" is
// exactly the clause the harness's rustdoc makes.
//
// Shape: a pre-registered effect whose body retains a fresh `Signal` when its
// dep is positive. The checked body only writes the dep. On a healthy graph
// the after-settle runs the effect, the mint lands, `signals` grows, and
// `LeakCheck` PANICS — the CONTROL arm proves that. Over a permanent
// derived-only self-cycle the derived phase trips the cap and returns before
// the effect phase, so the mint never happens, the counts are flat, and
// `LeakCheck::around` returns a clean pass over a body that leaks.
//
// Release-only, because in debug the settle panics first and the caller is at
// least told something (wave-5 `w4` owns that direction).
//
// ## REWRITTEN AT FULL STRENGTH (open-ledger card 7 fix-tail)
//
// The cyclic arm's premise — "the derived phase trips the cap and returns
// before the effect phase, so the mint never happens" — was retired at the
// root by `fix_rc3_runaway_budget_and_cap_quarantine`: a cap trip now
// QUARANTINES its offender and the round runs on, so every unrelated derived
// and effect still executes and the flush reaches quiescence (`graph.rs`,
// "Termination and quiescence (BINDING)"). Measured on this tree in release,
// the old CONTROL fails on its own terms: `pending=false, minted=1`.
//
// So the DEFERRED-LEAK question this witness was written to settle now has a
// better answer than the one it asked for. It asked that the harness at least
// REFUSE over a cycle; what ships is that the deferred mint LANDS over a
// cycle and is CAUGHT by the ordinary leak path — the cyclic arm and the
// healthy arm produce the same verdict, from the same body, for the same
// reason. That is what it pins now, and it is strictly stronger: a refusal
// tells the caller "ask again", a catch tells them "you leaked". The
// unsettled-settle direction has not been dropped — `wave6_release::w2b`
// pins it on the one release path that still produces a non-quiescent graph.
#[cfg(not(debug_assertions))]
#[test]
fn w3_leakcheck_must_not_pass_a_body_whose_leak_its_own_settle_never_ran() {
    struct Arm {
        verdict: Option<String>,
        minted: usize,
        pending: bool,
    }

    let (control, cyclic) = on_main(|| {
        // ---- CONTROL arm: the identical leak shape on a HEALTHY graph.
        let control = {
            let held: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
            let trigger = Signal::new(0_i32);
            let h: EffectHandle = {
                let (t, held) = (trigger.clone(), Rc::clone(&held));
                guarded_effect(move || {
                    let v = t.get();
                    if v > 0 {
                        held.borrow_mut().push(Signal::new(v));
                    }
                })
            };
            SignalRuntime::flush();
            let verdict = {
                let t = trigger.clone();
                catch_msg(move || {
                    LeakCheck::around(move || {
                        t.set(1);
                    });
                })
            };
            let minted = held.borrow().len();
            let pending = SignalRuntime::has_pending();
            held.borrow_mut().clear();
            drop((trigger, h, held));
            let _ = catch_msg(SignalRuntime::flush);
            SignalRuntime::drain_graveyard();
            Arm {
                verdict,
                minted,
                pending,
            }
        };

        // ---- CYCLIC arm: the same leak shape, plus a permanent derived-only
        // self-cycle that abandons every flush inside the derived phase.
        let cyclic = {
            let held: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
            let trigger = Signal::new(0_i32);
            let h: EffectHandle = {
                let (t, held) = (trigger.clone(), Rc::clone(&held));
                guarded_effect(move || {
                    let v = t.get();
                    if v > 0 {
                        held.borrow_mut().push(Signal::new(v));
                    }
                })
            };
            SignalRuntime::flush();

            let spin = Signal::new(0_i32);
            let cyc = {
                let spin = spin.clone();
                derived(move || {
                    let v = spin.get();
                    spin.set(v + 1);
                    v
                })
            };
            let _ = catch_msg(SignalRuntime::flush);

            let verdict = {
                let t = trigger.clone();
                catch_msg(move || {
                    LeakCheck::around(move || {
                        t.set(1);
                    });
                })
            };
            let minted = held.borrow().len();
            let pending = SignalRuntime::has_pending();
            held.borrow_mut().clear();
            drop((trigger, h, held, spin, cyc));
            for _ in 0..6 {
                let _ = catch_msg(SignalRuntime::flush);
            }
            SignalRuntime::drain_graveyard();
            Arm {
                verdict,
                minted,
                pending,
            }
        };

        (control, cyclic)
    });

    // CONTROL — on a healthy graph this leak shape IS caught, and caught by
    // the leak path (not by some unrelated panic).
    let control_msg = control.verdict.clone().unwrap_or_default();
    assert!(
        control.verdict.is_some() && control_msg.contains("LeakCheck detected leaked"),
        "CONTROL BROKEN — on a healthy graph the deferred mint must be caught \
         by `assert_flat`; `LeakCheck::around` returned {:?} and the effect \
         minted {} cell(s). [{PROFILE}]",
        control.verdict,
        control.minted,
    );
    assert!(
        control.minted == 1 && !control.pending,
        "CONTROL BROKEN — the healthy arm must run the effect exactly once \
         and settle (minted={}, pending={}). [{PROFILE}]",
        control.minted,
        control.pending,
    );
    // CONTROL — the cyclic arm really is measuring the SAME deferred mint: the
    // quarantined cycle no longer starves the effect phase, so the mint lands
    // exactly as it does on a healthy graph and the graph settles.
    assert!(
        !cyclic.pending && cyclic.minted == 1,
        "THE QUARANTINED CYCLE STILL STARVES THE EFFECT PHASE. Measured this \
         run, {PROFILE}: pending={}, minted={} — expected a settled graph with \
         the deferred mint landed. A cap trip must quarantine ONE offender \
         and let every unrelated computation run; if the effect the checked \
         body triggers is skipped, a mint DEFERRED to the settle's effect \
         phase is in neither snapshot and the harness's rustdoc clause \
         (\"first-run effects have landed before a count is read\") is false \
         again — which is exactly the hole this file was opened on.",
        cyclic.pending,
        cyclic.minted,
    );

    let cyclic_msg = cyclic.verdict.clone().unwrap_or_default();
    assert!(
        cyclic.verdict.is_some() && cyclic_msg.contains("LeakCheck detected leaked"),
        "THE LEAK GATE LETS A REAL LEAK THROUGH.\n\
         \n\
         Measured this run, {PROFILE}. The SAME body, the SAME leak: a \
         pre-registered effect retains a freshly minted `Signal` whenever its \
         dep is positive; the checked body writes that dep.\n\
         \n\
           healthy graph : {healthy:?}\n\
           over a cycle  : {cyclic_msg:?} (effect ran {minted} time(s), \
                           has_pending() = {pending})\n\
         \n\
         FIXED CONTRACT. Both arms must produce the leak verdict, for the same \
         reason. `leak_check.rs::settle()` verifies its own precondition — it \
         flushes, then reads `SignalRuntime::has_pending()`, and refuses to \
         publish anything when the graph did not converge (that refusal path \
         is pinned by `wave6_release::w2b`). And the flush it calls CONVERGES \
         over a cycle now: a cap trip quarantines the offending computation \
         and the round runs on, so the mint this body defers to the settle\'s \
         effect phase lands before the after-snapshot is taken and \
         `assert_flat` sees it.\n\
         \n\
         WHAT WOULD RE-OPEN THIS. Restoring the pre-quarantine bail — a cap \
         trip that returns from the middle of the derived loop — starves the \
         effect phase, and this arm goes red with `minted == 0`: the mint is \
         in neither snapshot, the counts are flat, and a body that leaks reads \
         as a clean PASS. Body-committed leaks stay caught either way \
         (wave-5 `g7`), which is why the finding was always narrower than \
         \"any leak regression\".",
        healthy = control.verdict,
        minted = cyclic.minted,
        pending = cyclic.pending,
    );
}

// =========================================================================
// g1 — the V2 migration really did run on every DEBUG twin.
// =========================================================================
//
// The audit's causal story is that the dev-profile compiler drove the V2
// migration, so the `#[cfg(debug_assertions)]` halves were type-checked and
// repaired while their release twins were compiled to nothing and left on the
// V1 idiom. If a debug twin were ALSO un-migrated the story would be something
// else (a partial migration, not a cfg-shaped blind spot).
//
// It holds in BOTH files that carry a same-file twin pair. The three-node file
// migrated its debug twin (`a.clone()`) and not its release twin; the runaway
// file migrated its debug twin at line 211 (`sigs[i - 1].clone()`) and not its
// release twin at line 314 (`let read = sigs[i - 1];`) — the SAME line, twenty
// lines apart, one type-checked and one not. The `cfg` gate is precisely the
// discriminator, and the runaway file is a second, independent instance of the
// pattern the audit demonstrates with only the first.
//
// (`{CAP_COUNTED}` has no same-file twin — it is release-gated end to end, its
// debug counterpart living in the sibling
// `harden_flush-coalesce-cycles_cycle_cap_debug_bounded_reruns.rs`. Pinned
// here so the "twin pair" reading of that file is not assumed.)
#[test]
fn g1_every_debug_gated_twin_of_the_rotted_files_carries_the_v2_idiom() {
    let three_node = read_test(THREE_NODE);
    let cap_counted = read_test(CAP_COUNTED);
    let runaway = read_test(RUNAWAY);

    let dbg_at = three_node
        .find("fn three_node_cycle_debug_panics_bounded")
        .expect("the three-node debug twin is gone");
    let rel_at = three_node
        .find("fn three_node_cycle_release_terminates_bounded")
        .expect("the three-node release twin is gone");
    let three_node_debug = &three_node[dbg_at..rel_at];

    let runaway_dbg_at = runaway
        .find("fn cross_round_acyclic_effect_chain_trips_runaway_guard_debug")
        .expect("the runaway debug twin is gone");
    let runaway_rel_at = runaway
        .find("fn cross_round_acyclic_effect_chain_trips_runaway_guard_release")
        .expect("the runaway release twin is gone");
    let runaway_debug = &runaway[runaway_dbg_at..runaway_rel_at];

    assert!(
        three_node_debug.contains("a.clone()"),
        "the debug twin must carry the V2 clone idiom — without it the audit's \
         same-file, same-commit evidence for a cfg-shaped blind spot collapses. \
         [{PROFILE}]"
    );
    assert!(
        !runaway_debug.contains("let read = sigs[i - 1];")
            && runaway_debug.contains("sigs[i - 1].clone()"),
        "the runaway debug twin must already index-then-clone; the release \
         twin's `let read = sigs[i - 1];` is the un-migrated form of exactly \
         this line. [{PROFILE}]"
    );
    assert!(
        !cap_counted.contains("#[cfg(debug_assertions)]"),
        "`{CAP_COUNTED}` is expected to be release-gated end to end (its debug \
         counterpart is a sibling file); if it grows a debug arm, this pin's \
         reading of the file is stale. [{PROFILE}]"
    );
}

// =========================================================================
// g2 — the rustdoc strip in W6R-3's source arm really is load-bearing.
// =========================================================================
//
// W6R-3's AP#18 self-check claims it caught a false GREEN during development:
// `leak_check.rs` already uses the word "quiescence" in a doc sentence, so the
// source-presence arm had to strip comment lines before searching for its five
// markers. That claim is checkable, and it is true — which is a point in the
// witness's favour and worth pinning, because a later edit that drops the
// strip would silently turn that arm into a permanent false GREEN.
#[test]
fn g2_the_comment_strip_in_the_leakcheck_source_arm_is_load_bearing() {
    const MARKERS: [&str; 5] = [
        "has_pending",
        "FlushOutcome",
        "try_flush",
        "converged",
        "quiesc",
    ];
    let src = read_src("leak_check.rs");
    let lexed = openapp_test_source::walk::lex(&src).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");

    let raw_hits: Vec<&str> = MARKERS
        .iter()
        .copied()
        .filter(|m| src.contains(m))
        .collect();
    let code_hits: Vec<&str> = MARKERS
        .iter()
        .copied()
        .filter(|m| code.contains(m))
        .collect();

    assert!(
        !raw_hits.is_empty(),
        "the strip cannot be load-bearing if the RAW file names no marker at \
         all; raw hits {raw_hits:?}. [{PROFILE}]"
    );
    assert_ne!(
        raw_hits, code_hits,
        "the comment strip must change the answer — raw {raw_hits:?} vs \
         stripped {code_hits:?}. If these ever agree, W6R-3's source arm is \
         measuring prose, not code. [{PROFILE}]"
    );
    // Heat 3 / U5-4: the strip is the one lexer's comment-blanked view.
    assert!(
        read_test(AUDIT_FILE).contains("without_comments()"),
        "W6R-3's source arm must keep reading the source through the one lexer's \
         comment-blanked view (`openapp_test_source::walk::lex(..).without_comments()`); without \
         the strip it is a permanent false GREEN on the doc sentence at \
         leak_check.rs:188. [{PROFILE}]"
    );
}

// =========================================================================
// g3 — a `log`-only diagnostic is this crate's ESTABLISHED pattern.
// =========================================================================
//
// W6R-2 frames the cycle break as "the ONE diagnostic in this crate that is
// NOT on the framework's own observability channel". That framing does not
// survive an inventory of the crate's diagnostic sites. `leak_sentinel`'s
// once-per-site growth warning is also `log`-only — and its own rustdoc calls
// `log` "the framework's production diagnostic channel" — while emitting
// nothing on `openapp_trace`. So there are (at least) two human-readable
// diagnostics on `log` and zero on the trace ring, which makes the cycle site
// consistent with the crate's design rather than a singular omission.
//
// The trace channel in this crate carries STRUCTURED spans/events for the
// hot path (`signal::flush`, `derived::recompute`, `signal::set`,
// `signal::unsubscribe`); the `log` facade carries human-readable warnings.
// `openapp-trace` even ships `LogBridgeSubscriber` — the bridge runs
// trace -> log, i.e. `log` is downstream of the ring by design.
#[test]
fn g3_the_crate_routes_human_readable_diagnostics_through_log_not_trace() {
    let sentinel = read_src("leak_sentinel.rs");
    let runtime = read_src("runtime.rs");

    assert!(
        sentinel.contains("log::warn!"),
        "the leak sentinel must still emit its once-per-site warning through \
         the `log` facade. [{PROFILE}]"
    );
    // The sentinel's test-reset declaration names `openapp_trace::__test_reset`
    // (the std-only reset declaration) — a declaration path, not an emission on
    // the trace channel — so that one path is excluded before the check.
    assert!(
        !sentinel
            .replace("openapp_trace::__test_reset::", "")
            .contains("openapp_trace::"),
        "the leak sentinel emits nothing on `openapp_trace` — if that ever \
         changes, the cycle break becomes the genuine odd one out and W6R-2's \
         'the ONE diagnostic' framing starts to hold. [{PROFILE}]"
    );
    assert!(
        runtime.contains("log::error!"),
        "the release cycle break must still report through the same `log` \
         facade the sentinel uses. [{PROFILE}]"
    );
    assert!(
        runtime.contains("span_enter!(\"signal::flush\")")
            && runtime.contains("\"signal::flush.counts\""),
        "the structured half of the split must still be present: the trace \
         channel carries the flush span and its counts companion. [{PROFILE}]"
    );
}

// =========================================================================
// g4 — a runaway flush is PUBLICLY reportable in-process.
// =========================================================================
//
// W6R-2's panic message states that after an abandoned flush "`flush()`
// returns `()`, and the ONLY thing in the process that says so is [the
// `log::error!`]". This pin is the refutation of that "only" claim.
//
// REWRITTEN 2026-07-28 (open-ledger card 3). The refutation used to rest on
// `has_pending()` staying `true` after an abandoned flush — which was a
// symptom of wave-4's filed defect (the cap trip returned from the middle of
// the derived loop BEFORE clearing the offender's dirty bit), not a designed
// channel: it named nothing, and its cost was a permanently pinned NextWake
// gate. Both halves of that are now fixed, and the observability the pin
// exists to assert is carried by a purpose-built public channel instead. So
// the claim is re-pinned at full strength, and STRONGER than before:
//
//   * a runaway flush is reportable through the public
//     `SignalRuntime::last_flush_report()`, in BOTH profiles, and it names
//     what happened (a quarantine count / a round-budget bail-out) plus a
//     process-monotonic runaway counter a poll cannot miss; and
//   * `has_pending()` is now `false` after a runaway flush AND after a
//     converged one — quiescence is restored on every path — so it is no
//     longer the discriminator, which is exactly why the report exists.
//
// The fixture also changed, and the change is itself a cross-file pin of
// wave-4 scheduling W2: `acyclic_over_cap()` (a 24-link chain plus a summary
// derived over it) used to TRIP the cap, and must not any more — it is
// acyclic, effect-free, and settles in one pass now that the Kahn rank covers
// the transitive dirty closure. The runaway arm therefore uses a genuine
// feedback cycle.
#[test]
fn g4_a_runaway_flush_is_a_public_in_process_report() {
    let (runaway_report, runaway_pending, healthy_report, healthy_pending, acyclic_msg) =
        on_main(|| {
            // CONTROL / cross-file W2 pin: the deep acyclic chain + summary
            // must converge, and must not report a runaway.
            let (src, chain, summary) = acyclic_over_cap();
            let _ = catch_msg(SignalRuntime::flush);
            src.set(100);
            let acyclic_msg = catch_msg(SignalRuntime::flush);
            drop((src, chain, summary));
            SignalRuntime::drain_graveyard();

            // The runaway arm: a genuine feedback cycle (an effect that reads
            // a derived and writes that derived's own source).
            let a = Signal::new(0_i32);
            let b = {
                let a = a.clone();
                derived(move || a.get() + 1)
            };
            let eff = {
                let a = a.clone();
                let b = b.clone();
                guarded_effect(move || {
                    let next = b.get();
                    a.set(next);
                })
            };
            a.set(1);
            let _ = catch_msg(SignalRuntime::flush);
            let runaway_report = SignalRuntime::last_flush_report();
            let runaway_pending = SignalRuntime::has_pending();
            drop((a, b, eff));
            SignalRuntime::drain_graveyard();

            let ok = Signal::new(0_i32);
            let d = {
                let ok = ok.clone();
                derived(move || ok.get() + 1)
            };
            ok.set(3);
            SignalRuntime::flush();
            let healthy_report = SignalRuntime::last_flush_report();
            let healthy_pending = SignalRuntime::has_pending();
            drop((ok, d));
            SignalRuntime::drain_graveyard();
            (
                runaway_report,
                runaway_pending,
                healthy_report,
                healthy_pending,
                acyclic_msg,
            )
        });

    assert!(
        acyclic_msg.is_none(),
        "CONTROL: a 24-link pure-derived chain plus one summary derived over \
         it is acyclic and effect-free, so it must converge without any \
         runaway report (wave-4 scheduling W2). Got {acyclic_msg:?}. \
         [{PROFILE}]"
    );
    assert!(
        runaway_report.is_runaway() && runaway_report.quarantined > 0,
        "a flush that broke a cycle must remain reportable through a PUBLIC \
         in-process channel — otherwise the release build really would have \
         no in-process signal at all, since its debug panic is compiled out \
         and its `log::error!` is a no-op without a sink. Got \
         {runaway_report:?}. [{PROFILE}]"
    );
    assert!(
        runaway_report.runaway_flushes > healthy_report.runaway_flushes
            || runaway_report.runaway_flushes > 0,
        "…and the report must carry a PROCESS-MONOTONIC runaway count, so a \
         host that polls at its own cadence rather than after every single \
         `flush()` cannot miss one. Got {runaway_report:?} then \
         {healthy_report:?}. [{PROFILE}]"
    );
    assert!(
        !healthy_report.is_runaway(),
        "a converged flush must report no runaway, or the report \
         discriminates nothing. Got {healthy_report:?}. [{PROFILE}]"
    );
    assert!(
        !runaway_pending && !healthy_pending,
        "and BOTH flushes must leave the graph quiescent: a break that leaves \
         the work queued is not a break, and `has_pending()` is the host's \
         NextWake gate. Got runaway = {runaway_pending}, healthy = \
         {healthy_pending}. [{PROFILE}]"
    );
}
