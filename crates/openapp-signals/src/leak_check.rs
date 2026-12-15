//! **C-11 (AMENDMENTS A5) — the public `LeakCheck` __test-support harness.**
//!
//! A leak in this framework's cell-lifetime model (census D, the C-6 litmus) is
//! a reactive CELL — a signal, a computation, or a scope — minted on a path that
//! runs more than once but never reclaimed. This module gives tests a single
//! assertion for that class: run a closure and prove the three cell populations
//! did not grow across it.
//!
//! ```ignore
//! # use openapp_signals::leak_check::LeakCheck;
//! # use openapp_signals::{Signal, SignalScope};
//! // Scoped churn nets zero growth — this returns quietly.
//! LeakCheck::around(|| {
//!     let scope = SignalScope::new();
//!     scope.run(|| { let _ = Signal::new(0_i32); });
//!     drop(scope);
//! });
//! ```
//!
//! # What it measures
//!
//! [`LeakCheck`] snapshots [`SignalRuntime::signal_count`],
//! [`SignalRuntime::computation_count`] and [`SignalRuntime::scope_count`]
//! (deriveds + effects live under the one `computations` count) at two edges,
//! [settling](LeakCheck::around) the runtime — a [`SignalRuntime::flush`] — at
//! each so pending write-rounds and first-run effects have landed before a count
//! is read. If ANY of the three indices is higher after the closure than before,
//! it PANICS with a message naming every grown index and its delta. A shrink is
//! never a failure (disposing pre-existing cells is not a leak).
//!
//! # When the settle itself fails
//!
//! The two edges above are `SignalRuntime::flush` calls, and a flush can fail
//! to settle: the runaway guards quarantine (or abandon) work and,
//! in a debug build, panic with a cycle report. A correct application shape is
//! enough to reach that — an acyclic 17-link pure-derived pipeline trips the
//! per-computation cap. So neither edge is assumed to have succeeded:
//!
//! * The flush panic is CAUGHT and re-reported as a `LeakCheck` verdict, with
//!   the counts at that instant, so a cycle report can never silently replace
//!   the leak answer the caller asked for.
//! * A flush that returns is still checked against
//!   [`SignalRuntime::has_pending`], because in a release build a trip merely
//!   logs — without that check the harness published a clean PASS over a graph
//!   in which the write-rounds and first-run effects it names never landed.
//!
//! Either way the verdict is `LeakCheck: INCONCLUSIVE`, never a pass and never
//! an unrelated panic. The reclaim graveyard is drained from a drop guard, so
//! it happens on the unwind path too.
//!
//! # Warm-up — absorbing legitimate first-touch growth
//!
//! Some cells legitimately mint exactly once and live for the process: a
//! first-touch singleton whose [`Signal`](crate::Signal) handle is parked in a
//! `OnceCell` / a `thread_local!`, or a lazily-allocated internal scope. If the
//! FIRST such touch happens inside the checked closure it reads as a +1 leak.
//! Prime it with a warm-up closure, run BEFORE the baseline snapshot so the
//! one-time mint lands in the baseline:
//!
//! ```ignore
//! # use openapp_signals::leak_check::LeakCheck;
//! LeakCheck::new()
//!     .warm_up(|| { let _ = first_touch_singleton(); })
//!     .run(|| {
//!         for _ in 0..100 { let _ = first_touch_singleton(); } // flat
//!     });
//! ```
//!
//! # Snapshot / assert-flat surface
//!
//! For code that cannot wrap its region in a closure, [`LeakSnapshot::settled`]
//! (flush + capture) pairs with [`LeakSnapshot::assert_flat_since`] (flush,
//! re-capture, compare) for the same guarantee across an open span.
//!
//! # Gating — never in the release API
//!
//! The whole module is compiled only under `cfg(any(test, feature =
//! "__test-support"))` (the count accessors it reads are gated the same way), so it
//! never enters the stable public surface — the same discipline as the
//! `*_for_test` hooks and [`crate::leak_sentinel`]'s test surface.
//!
//! # Thread affinity
//!
//! The runtime is thread-local and every count accessor asserts the main thread,
//! so `LeakCheck` must run on the thread that owns the runtime. It flushes that
//! thread's runtime — never another's.

use crate::SignalRuntime;

/// A snapshot of the three reactive-cell population counts at one instant.
///
/// Captured by [`Self::capture`] (raw) or [`Self::settled`] (flush first). The
/// counts are the live-cell cardinalities of the graph's three slotmaps; see the
/// [module docs](self) for what "leak" means against them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeakSnapshot {
    /// Live signal cells ([`SignalRuntime::signal_count`]).
    pub signals: usize,
    /// Live computation cells — deriveds + effects combined
    /// ([`SignalRuntime::computation_count`]).
    pub computations: usize,
    /// Live scope cells ([`SignalRuntime::scope_count`]).
    pub scopes: usize,
}

impl LeakSnapshot {
    /// Capture the current counts WITHOUT settling. Prefer [`Self::settled`]
    /// unless you have already flushed and want the raw instant.
    #[must_use]
    pub fn capture() -> Self {
        Self {
            signals: SignalRuntime::signal_count(),
            computations: SignalRuntime::computation_count(),
            scopes: SignalRuntime::scope_count(),
        }
    }

    /// [Settle](LeakCheck::around) the runtime (a [`SignalRuntime::flush`]), then
    /// capture — so pending write-rounds and first-run effects have landed and
    /// the counts are stable.
    ///
    /// **Panics — named as a `LeakCheck` failure — if the settle could not
    /// complete** (see the [module docs](self), "When the settle itself
    /// fails"). The counts are captured either way and reported with the
    /// diagnosis, so the caller is never handed a snapshot whose stated
    /// precondition is false.
    #[must_use]
    pub fn settled() -> Self {
        settled_or_report(None)
    }

    /// Settle, re-capture, and assert no index has grown since `self`. Panics
    /// naming every grown index and its delta (see [`LeakCheck`]). The pair to
    /// [`Self::settled`] for guarding an open span that cannot be a closure.
    pub fn assert_flat_since(&self) {
        let after = settled_or_report(Some(*self));
        assert_flat(*self, after);
    }
}

/// Settle, capture, and — if the settle did not reach quiescence — PANIC with
/// a `LeakCheck`-named report carrying both the settle diagnosis and the count
/// deltas against `baseline`.
///
/// Splitting this out of [`LeakSnapshot::settled`] is what lets both edges of
/// [`LeakCheck::run`] report the numbers they already have instead of throwing
/// them away with the unwind.
fn settled_or_report(baseline: Option<LeakSnapshot>) -> LeakSnapshot {
    let diagnosis = settle();
    let snapshot = LeakSnapshot::capture();
    let Some(diagnosis) = diagnosis else {
        return snapshot;
    };
    let deltas = match baseline {
        Some(b) => format!(
            "counts at that instant, against the baseline: signals \
             {}->{}, computations {}->{}, scopes {}->{}",
            b.signals,
            snapshot.signals,
            b.computations,
            snapshot.computations,
            b.scopes,
            snapshot.scopes
        ),
        None => format!(
            "counts at that instant: signals={}, computations={}, scopes={}",
            snapshot.signals, snapshot.computations, snapshot.scopes
        ),
    };
    panic!(
        "LeakCheck: INCONCLUSIVE — the runtime could not be settled, so the \
         leak verdict was never computed. {diagnosis}\n\n{deltas}.\n\n\
         WHAT THIS MEANS. `LeakCheck` reads its counts after a \
         `SignalRuntime::flush` so that pending write-rounds and first-run \
         effects have landed. A flush that trips the ARCH §4.3 runaway guards \
         does not land them: it quarantines (or abandons) the offending work \
         and — in a debug build — panics with a cycle report. Reporting THAT \
         as the leak verdict would be a lie in either direction: a clean pass \
         over a graph that never settled, or an unrelated cycle report in \
         place of the leak the caller asked about. Fix the flush first (the \
         diagnosis above names the offender), then re-run the leak check."
    );
}

/// A leak check over a closure: snapshots the three cell counts before and after,
/// settling at each edge, and panics if any grew. See the [module docs](self).
///
/// Two entry points:
/// - [`LeakCheck::around`] — the zero-config form, no warm-up.
/// - [`LeakCheck::new`] + [`warm_up`](Self::warm_up) + [`run`](Self::run) — the
///   builder, for closures that legitimately trigger a one-time first-touch mint.
pub struct LeakCheck {
    warmups: Vec<Box<dyn Fn()>>,
    warmup_rounds: usize,
}

impl Default for LeakCheck {
    fn default() -> Self {
        Self::new()
    }
}

impl LeakCheck {
    /// A leak check with no warm-up closures (one warm-up round, which is a
    /// no-op with an empty warm-up set). Add warm-ups with [`Self::warm_up`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            warmups: Vec::new(),
            warmup_rounds: 1,
        }
    }

    /// Register a warm-up closure, run BEFORE the baseline snapshot so any
    /// one-time first-touch mint it triggers is absorbed into the baseline (see
    /// the [module docs](self)). Warm-ups run in registration order.
    #[must_use]
    pub fn warm_up(mut self, f: impl Fn() + 'static) -> Self {
        self.warmups.push(Box::new(f));
        self
    }

    /// Set how many times the warm-up set runs before the baseline (default 1).
    /// Raise it for a cache that primes over more than one touch.
    #[must_use]
    // AP#11-DEFERRED: C-11 LeakCheck tuning knob shipped with the harness surface; first consumer = a multi-round-priming cache suite (none of the shipped leak suites needs >1 warm-up round yet).
    pub fn warm_up_rounds(mut self, rounds: usize) -> Self {
        self.warmup_rounds = rounds;
        self
    }

    /// Run the warm-ups, snapshot the baseline, run `body`, snapshot again, and
    /// assert no index grew — panicking (naming the index + delta) if one did.
    /// Returns `body`'s value. The builder terminal; [`Self::around`] is the
    /// warm-up-free shortcut.
    pub fn run<R>(self, body: impl FnOnce() -> R) -> R {
        // W5-BH-4: the graveyard drain rides a drop guard, so the cells the
        // body released are reclaimed even when the run leaves by an unwind
        // (a panicking body, or the settle report above). Without it, any
        // count a caller reads after catching the panic is wrong.
        let _drain = DrainOnExit;
        for _ in 0..self.warmup_rounds {
            for w in &self.warmups {
                w();
            }
        }
        let baseline = settled_or_report(None);
        let out = body();
        let after = settled_or_report(Some(baseline));
        assert_flat(baseline, after);
        out
    }

    /// Run `body` under a leak check with NO warm-up. Equivalent to
    /// `LeakCheck::new().run(body)`. Returns `body`'s value.
    pub fn around<R>(body: impl FnOnce() -> R) -> R {
        Self::new().run(body)
    }
}

/// Drains the reclaim graveyard on EVERY exit path from [`LeakCheck::run`],
/// including the unwind one (W5-BH-4).
///
/// The drain itself runs arbitrary user `Drop` code and may panic; on the
/// unwind path that would abort the process (Rust's double-panic rule), so it
/// is caught and discarded here. A diagnostic harness must never turn a
/// reportable failure into an abort.
struct DrainOnExit;

impl Drop for DrainOnExit {
    fn drop(&mut self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            SignalRuntime::drain_graveyard();
        }));
    }
}

/// Settle the runtime so counts are stable: a [`SignalRuntime::flush`] drains
/// pending write-rounds (running dirty deriveds + effects to quiescence).
///
/// Returns `None` when the runtime reached **quiescence**, and `Some(why)`
/// when it did not — the harness's own precondition, which it used to state
/// unconditionally and never check.
///
/// Both failure directions are covered, because they differ by profile:
///
/// * **debug** — `flush()` hard-panics on a cycle-cap trip, BEFORE
///   `assert_flat` and before its own trailing graveyard drain. The panic is
///   caught here so it can be reported as a `LeakCheck` verdict rather than
///   replacing one with an unrelated cycle report.
/// * **release** — `flush()` logs and returns, so the only evidence is that
///   the graph is still non-quiescent afterwards. `has_pending()` is that
///   evidence, and it is what stops a clean PASS being published over a
///   settle that never settled.
///
/// NOT a runaway-guard trip, in either profile. Both flush guards leave the
/// graph QUIESCENT by construction — a cap trip quarantines its offender and
/// the round runs on; a round-budget bail force-quiesces (`graph.rs`,
/// "Termination and quiescence (BINDING)"). What still reaches the
/// `(None, true)` arm is the reclaim graveyard: a metered drain that makes no
/// net progress DEFERS its remainder and deliberately keeps `has_pending()`
/// true so the host schedules another frame (W4-WD-1 / W4-WD-2). That path
/// takes no panic in either profile, which is why the check is unconditional
/// rather than release-only, and it is the path
/// `adv_break_v2_wave6_release.rs::w2b` drives to prove the check is not
/// vacuous.
fn settle() -> Option<String> {
    let flush_panic =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush)) {
            Ok(()) => None,
            Err(payload) => Some(panic_message(payload.as_ref())),
        };
    // Read AFTER the flush attempt: a converged flush leaves this false, a
    // trip does not (the abandoned rounds keep dirty work on the graph).
    let non_quiescent = SignalRuntime::has_pending();
    match (flush_panic, non_quiescent) {
        (None, false) => None,
        (Some(msg), _) => Some(format!(
            "The settling `SignalRuntime::flush` PANICKED, so neither the \
             write-rounds nor the graveyard drain it performs completed. The \
             flush reported:\n\n{msg}"
        )),
        (None, true) => Some(
            "The settling `SignalRuntime::flush` returned, but the graph is \
             still NOT quiescent (`SignalRuntime::has_pending()` is true), so \
             the pending write-rounds and first-run effects this harness \
             depends on did not land. In a release build a flush that trips a \
             runaway guard reports through `log` and returns normally — this \
             is what that looks like from here."
                .to_string(),
        ),
    }
}

/// Best-effort text of a caught panic payload, for the settle report.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

/// Assert `after` did not grow past `baseline` on any of the three indices;
/// panic naming every grown index and its delta. Shrinks are not failures.
fn assert_flat(baseline: LeakSnapshot, after: LeakSnapshot) {
    let mut grown: Vec<String> = Vec::new();
    let mut check = |name: &str, before: usize, now: usize| {
        if now > before {
            grown.push(format!(
                "`{name}` grew by {} (baseline={before}, after={now})",
                now - before
            ));
        }
    };
    check("signals", baseline.signals, after.signals);
    check("computations", baseline.computations, after.computations);
    check("scopes", baseline.scopes, after.scopes);

    if !grown.is_empty() {
        panic!(
            "LeakCheck detected leaked reactive cells: {}. A cell/computation/scope \
             was minted inside the checked closure but never reclaimed — under the V2 \
             token model that means a handle minted inside is still HELD somewhere \
             outside (or a scope minted inside was never dropped). If instead this is \
             a legitimate one-time first-touch mint (a lazy singleton parked in a \
             OnceCell / thread_local), absorb it into the baseline with \
             LeakCheck::new().warm_up(..).run(..).",
            grown.join("; ")
        );
    }
}
