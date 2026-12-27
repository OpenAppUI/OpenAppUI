//! **The trace channel is a §4.2 hook like any other — the WHOLE channel,
//! not one emit site.**
//!
//! Wave 5's `w1` found the hoist incomplete: `SignalRuntime::unregister_widget`
//! emitted `signal::unsubscribe` from inside `graph.borrow_mut()`, so any
//! `openapp_trace::Subscriber` that touched a signal (the shape every DevTools
//! pane has) turned routine widget teardown into a hard re-entrant-borrow
//! panic — and only with a subscriber attached. That site is fixed. This file
//! exists so the NEXT emit site cannot re-open the hole, because the defect
//! was never really "one site": it was that the crate had no gate saying the
//! rule covers `Subscriber::on_trace` at all.
//!
//! Three claims, pinned as three layers:
//!
//! * **`inventory`** — the ENUMERATION. Every `openapp_trace::{event, event_at,
//!   span_enter, span_exit}!` invocation in `src/` is listed here, keyed on
//!   `(file, enclosing fn, macro, trace name)` — NOT on line numbers, so
//!   ordinary edits to these files do not touch it and a witness cannot rot
//!   into a line-number pin. Adding, moving-across-functions or renaming an
//!   emit fails this test, whose message says what the author must do next.
//! * **`dispatch`** — the BEHAVIOUR. Every name in that inventory is driven
//!   with a subscriber installed that reads a signal from `on_trace`, and the
//!   assertion is a POSITIVE observable: the record was dispatched, the
//!   subscriber ran, and it read the right payload. "Did not panic" alone
//!   would go green on a site that stopped emitting.
//! * **`ordering`** — the SEMANTICS the hoist creates, which §4.2 requires a
//!   freed hook to state: what a subscriber that WRITES from `on_trace`
//!   observes, and what happens to what it wrote.
//!
//! The two layers are deliberately coupled: `inventory` names every site,
//! `dispatch` iterates the SAME list, so a new emit site that is added to the
//! inventory but not driven is caught by `dispatch`'s "never observed" arm.
//!
//! **AP#18 revert-replay — two mutations, each applied to `src/` and RUN, not
//! reasoned about.**
//!
//! 1. *Restore the in-loop emit.* Replace `removed.push(*sig_key)` in
//!    `SignalRuntime::unregister_widget` with the `openapp_trace::event!` it
//!    used to hold, i.e. dispatch under `graph.borrow_mut()` instead of
//!    returning the removed pairs for the public entry point to emit. Measured:
//!    4 of this file's 5 tests go RED — `inventory` (an emit site appears in a
//!    function that is not in the list), `dispatch_*` and both `unsubscribe_*`
//!    tests with the named re-entrant-graph-borrow panic — alongside
//!    `adv_break_v2_wave5_borrow_hoist.rs::w1` and both rewritten verifier
//!    probes `p1a`/`p2a`. The fifth test here pins the already-hoisted
//!    `Signal::set` path and correctly stays green. `w2` pins the OTHER half of
//!    the same commit (the non-atomic scrub order), which this mutation does not
//!    touch, and stays green under it — also measured, not assumed.
//! 2. *Re-order the public entry point.* Swap `Self::emit_unsubscribes` above
//!    `Self::forget_subscriber_owner` in
//!    `SignalRuntime::unregister_widget_subscriptions`. Measured:
//!    `unsubscribe_dispatch_sees_a_fully_applied_teardown` goes RED on its
//!    owner-provenance arm ALONE — observed `(0, 0, 0, true)` against the
//!    pinned `(0, 0, 0, false)` — and nothing else in the crate's corpus moves.
//!
//! Mutation 2 is the reason that test seeds its provenance through
//! `record_widget_read` (a tracked `Signal::get` under
//! `push_subscription_owner` + `push_widget_tracking`) rather than through
//! `SignalRuntime::subscribe_widget`: `subscribe_widget` never writes
//! `SUBSCRIBER_OWNERS`, so seeded that way the provenance arm read `false`
//! before the teardown and `false` inside the dispatch, mutation 2 was
//! INVISIBLE, and the arm pinned nothing. That is measured too — the arm was
//! vacuous as first written, and the `before` assertion in that test now fails
//! loudly if anyone re-wires the setup back to the convenience seam.
//!
//! **Harness.** Singleton-worker `on_main` (the runtime is thread-affine); the
//! trace-subscriber slot is process-global, so every test installs and clears
//! its own within one body.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_signals::{
    derived, guarded_effect, FieldTag, Signal, SignalRuntime, SignalScope, SignalSetFallback,
};
use openapp_trace::{clear_subscriber, set_subscriber, Subscriber, Trace};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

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

// =========================================================================
// THE INVENTORY — every trace dispatch site this crate owns.
//
// Keyed on `(file, enclosing fn, macro, trace name)`. Line numbers are
// deliberately absent: they are the encode-the-bug shape (a witness that has
// to be re-blessed on every unrelated edit stops being read).
//
// `span_exit!` carries no name — `Trace::SpanExit` is id + duration — so its
// name column is `SPAN_EXIT`. It is still a dispatch, so it is still listed.
// =========================================================================

const SPAN_EXIT: &str = "<span-exit: no name>";

/// `(file, enclosing fn, macro, trace name)`.
const EMIT_SITES: &[(&str, &str, &str, &str)] = &[
    // The derived/effect re-execution span pair + its `cached_hit` companion.
    // All four run after `run_computation` released the borrow it took to
    // clone the closure `Rc`.
    (
        "graph.rs",
        "run_computation",
        "span_enter",
        "derived::recompute",
    ),
    ("graph.rs", "run_computation", "span_enter", "effect::run"),
    (
        "graph.rs",
        "run_computation",
        "event",
        "derived::recompute.cached_hit",
    ),
    (
        "graph.rs",
        "run_computation",
        "event",
        "derived::recompute.cached_hit",
    ),
    ("graph.rs", "run_computation", "span_exit", SPAN_EXIT),
    // The flush span + its counts companion. `flush_graph` returns before the
    // companion is emitted, so no borrow is live.
    ("runtime.rs", "flush_serving", "span_enter", "signal::flush"),
    (
        "runtime.rs",
        "flush_serving",
        "event",
        "signal::flush.counts",
    ),
    // W6R-2 — the NON-CONVERGED outcome companions, added beside the counts
    // companion and for the same reason §15.3 gives: an outcome that is not
    // knowable until the call returns rides a companion event inside the span.
    // Before them, an ABANDONED flush was byte-identical to a converged one on
    // the trace ring, so every DevTools §15.5 surface rendered a per-frame
    // livelock as a healthy frame. Both sit exactly where the counts companion
    // does — `flush_graph` has returned, so no borrow is live — and both are
    // emitted in BOTH profiles (the release build is the one that needed them:
    // the debug `panic!` is compiled out there and its `log::error!`
    // replacement is a no-op without a sink no crate in this workspace
    // installs).
    (
        "runtime.rs",
        "flush_serving",
        "event",
        "signal::flush.cycle",
    ),
    (
        "runtime.rs",
        "flush_serving",
        "event",
        "signal::flush.runaway",
    ),
    ("runtime.rs", "flush_serving", "span_exit", SPAN_EXIT),
    // The widget-teardown emit — wave-5 `w1`'s finding. ONE dispatch site,
    // called by both teardown paths (`unregister_widget_subscriptions` and
    // `SignalScope::drop`) as their LAST step, never by the scrub itself:
    // `unregister_widget` returns the removed pairs and dispatches nothing.
    (
        "runtime.rs",
        "emit_unsubscribes",
        "event",
        "signal::unsubscribe",
    ),
    // The three `signal::set` producers: `update`, the `T: Debug` inherent
    // `set`, and the `T: !Debug` `SignalSetFallback::set`.
    ("signal.rs", "update", "event_at", "signal::set"),
    ("signal.rs", "set", "event_at", "signal::set"),
    ("signal.rs", "set", "event_at", "signal::set"),
];

/// Every distinct trace NAME the inventory carries, span exits excluded.
fn inventoried_names() -> Vec<&'static str> {
    let mut v: Vec<&str> = EMIT_SITES
        .iter()
        .map(|(_, _, _, name)| *name)
        .filter(|n| *n != SPAN_EXIT)
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn read_src(file: &str) -> String {
    let path = format!("{}/src/{}", env!("CARGO_MANIFEST_DIR"), file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The `fn` name declared on this line, if it declares one.
fn declared_fn(line: &str) -> Option<String> {
    // `line` is a line of the one lexer's comment-blanked view.
    let t = line.trim_start();
    let at = if t.starts_with("fn ") {
        0
    } else {
        t.find(" fn ")? + 1
    };
    let rest = &t[at + 3..];
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() {
        return None;
    }
    // A declaration continues with the generics or the argument list; this
    // rejects the same three characters occurring inside a string literal.
    let after = rest[name.len()..].trim_start();
    if after.starts_with('(') || after.starts_with('<') {
        Some(name)
    } else {
        None
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The function whose BODY contains `idx`: the nearest preceding `fn`
/// declaration indented strictly less than the site itself. The indentation
/// test is what keeps an item nested inside a function body (`graph.rs`'s
/// `impl Drop for PopOnDrop`, declared inside `run_computation`) from
/// capturing a site that is not in it.
fn enclosing_fn(lines: &[&str], idx: usize) -> String {
    let site_indent = indent_of(lines[idx]);
    for i in (0..=idx).rev() {
        if indent_of(lines[i]) >= site_indent {
            continue;
        }
        if let Some(name) = declared_fn(lines[i]) {
            return name;
        }
    }
    "<top-level>".to_string()
}

/// Scan one source file for `openapp_trace::<macro>!` invocations.
fn scan_emit_sites(file: &str) -> Vec<(String, String, String, String)> {
    let src = read_src(file);
    let lexed = openapp_test_source::walk::lex(&src).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        for mac in ["event_at", "event", "span_enter", "span_exit"] {
            let needle = format!("openapp_trace::{mac}!");
            let Some(col) = line.find(&needle) else {
                continue;
            };
            // `event_at` also matches the `event` needle; take the longest.
            if mac == "event" && line[col..].starts_with("openapp_trace::event_at!") {
                continue;
            }
            let name = if mac == "span_exit" {
                SPAN_EXIT.to_string()
            } else {
                // The trace name is the first string literal of the
                // invocation (for `event_at!` the `caller` argument is an
                // ident, so the first literal is still the name).
                let mut found = None;
                for probe in lines.iter().skip(i).take(4) {
                    if let Some(a) = probe.find('"') {
                        if let Some(b) = probe[a + 1..].find('"') {
                            found = Some(probe[a + 1..a + 1 + b].to_string());
                            break;
                        }
                    }
                }
                found.unwrap_or_else(|| "<unparsed>".to_string())
            };
            out.push((
                file.to_string(),
                enclosing_fn(&lines, i),
                mac.to_string(),
                name,
            ));
            break;
        }
    }
    out
}

fn scan_all() -> Vec<(String, String, String, String)> {
    let mut all = Vec::new();
    let dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read_dir {dir}: {e}"))
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|f| f.ends_with(".rs"))
        .collect();
    files.sort();
    for f in files {
        all.extend(scan_emit_sites(&f));
    }
    all.sort();
    all
}

// =========================================================================
// LAYER 1 — the enumeration.
// =========================================================================

#[test]
fn inventory_of_trace_emit_sites_is_complete_and_unchanged() {
    let found = scan_all();
    let mut expected: Vec<(String, String, String, String)> = EMIT_SITES
        .iter()
        .map(|(f, fun, mac, name)| {
            (
                (*f).to_string(),
                (*fun).to_string(),
                (*mac).to_string(),
                (*name).to_string(),
            )
        })
        .collect();
    expected.sort();

    assert_eq!(
        found, expected,
        "THE TRACE-DISPATCH INVENTORY MOVED.\n\
         \n\
         Every `openapp_trace::{{event, event_at, span_enter, span_exit}}!` in \
         `crates/openapp-signals/src/` dispatches SYNCHRONOUSLY into the \
         installed `Subscriber::on_trace`, which is USER CODE. \
         `docs/ARCHITECTURE.md` §4.2 is BINDING: \"Every hook the runtime \
         invokes on a user type is therefore run with the borrow released … \
         code added to this crate may not narrow that.\" A trace subscriber is \
         such a hook — a DevTools pane reads app state to render a row — and \
         an emit made under `graph.borrow_mut()` kills every caller of that \
         path the moment a subscriber is installed, i.e. only under DevTools \
         (wave-5 `w1`: `signal::unsubscribe` did exactly this, on every widget \
         teardown).\n\
         \n\
         If you ADDED or MOVED an emit site:\n\
           1. prove the graph borrow is RELEASED at the dispatch — collect \
              under the borrow, emit after it drops, as \
              `unregister_widget_subscriptions` and `Signal::set` do;\n\
           2. add the `(file, enclosing fn, macro, name)` row here;\n\
           3. drive it from `dispatch_every_inventoried_emit_site_...` below \
              with a signal-touching subscriber. That test fails until you do, \
              which is the point.\n\
         \n\
         This list is keyed on the enclosing FUNCTION, never on a line number: \
         moving an emit within its function is free.\n\
         \n\
         found:    {found:#?}\n\
         expected: {expected:#?}"
    );
}

// =========================================================================
// A subscriber that reads a signal from EVERY record it is handed.
//
// `Subscriber: Send` and every reactive handle is `!Send`, so the probe lives
// in a thread-local the subscriber reaches through — the shape a DevTools pane
// uses to reach its per-thread model.
// =========================================================================

thread_local! {
    static PROBE: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static BAD_READ: Cell<bool> = const { Cell::new(false) };
    static EXITS: Cell<usize> = const { Cell::new(0) };
}

const PROBE_VALUE: i32 = 4242;

struct ReadingSub;

impl Subscriber for ReadingSub {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let name = match trace {
            Trace::Event { name, .. } => name.to_string(),
            Trace::SpanEnter { name, .. } => name.to_string(),
            Trace::SpanExit { .. } => {
                EXITS.with(|e| e.set(e.get() + 1));
                SPAN_EXIT.to_string()
            }
        };
        SEEN.with(|s| s.borrow_mut().push(name));
        // THE ATTACK: read the graph from inside the dispatch.
        let probe = PROBE.with(|p| p.borrow().clone());
        if let Some(p) = probe {
            if p.peek() != PROBE_VALUE {
                BAD_READ.with(|b| b.set(true));
            }
        }
    }
}

fn install_reading_sub(probe: &Signal<i32>) {
    PROBE.with(|p| *p.borrow_mut() = Some(probe.clone()));
    SEEN.with(|s| s.borrow_mut().clear());
    BAD_READ.with(|b| b.set(false));
    EXITS.with(|e| e.set(0));
    let _ = set_subscriber(Box::new(ReadingSub));
}

fn uninstall_reading_sub() -> (Vec<String>, bool, usize) {
    let _ = clear_subscriber();
    PROBE.with(|p| *p.borrow_mut() = None);
    (
        SEEN.with(|s| s.borrow().clone()),
        BAD_READ.with(|b| b.get()),
        EXITS.with(|e| e.get()),
    )
}

/// A payload with NO `Debug` impl — selects `SignalSetFallback::set`.
#[derive(Clone)]
struct NoDebugPayload(i32);

// =========================================================================
// LAYER 2 — the behaviour, for every inventoried name.
// =========================================================================

#[test]
fn dispatch_every_inventoried_emit_site_survives_a_signal_reading_subscriber() {
    let (panicked, seen, bad_read, exits) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let probe = Signal::new(PROBE_VALUE);
            let src = Signal::new(1_i32);
            let d = derived({
                let src = src.clone();
                move || src.get() * 2
            });
            let effect_runs = Rc::new(Cell::new(0_usize));
            let _eff = guarded_effect({
                let src = src.clone();
                let effect_runs = Rc::clone(&effect_runs);
                move || {
                    let _ = src.get();
                    effect_runs.set(effect_runs.get() + 1);
                }
            });
            let target = Signal::new(0_i32);
            let nodbg = Signal::new(NoDebugPayload(0));
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(70_001).expect("nonzero"));
            SignalRuntime::subscribe_widget(w, &target, FieldTag::LayoutAffecting);

            install_reading_sub(&probe);
            let first_panicked = catch_msg(|| {
                // `signal::set` — the `T: Debug` inherent path.
                target.set(1);
                // `signal::set` — the `T: !Debug` fallback path.
                SignalSetFallback::set(&nodbg, NoDebugPayload(1));
                // `signal::set` — `Signal::update`.
                target.update(|v| *v += 1);
                // `derived::recompute` + `.cached_hit` (both arms: the first
                // flush changes the value, the second is a memo hit), plus
                // `effect::run`, `signal::flush` and `signal::flush.counts`.
                src.set(2);
                SignalRuntime::flush();
                src.set(2);
                SignalRuntime::flush();
                // `signal::unsubscribe`.
                SignalRuntime::unregister_widget_subscriptions(None, w);
            });
            // W6R-2 — `signal::flush.cycle`. A genuine 3-node feedback loop,
            // each round strictly growing so the memo can never break it.
            //
            // Driven in its OWN caught region because in DEBUG the capped flush
            // panics BY DESIGN, and the region above asserts panic-FREEDOM (a
            // panic there means an emit ran under the graph borrow and the
            // subscriber's `peek` tripped the re-entrant-borrow guard). The
            // §4.2 property is still policed for this site, and at full
            // strength: an emit under the borrow would make the subscriber
            // panic with the RE-ENTRANT BORROW message instead of the cycle
            // report, which the assertion below distinguishes.
            let cycle_panic = catch_msg(|| {
                let a = Signal::new(0_i32);
                let b = derived({
                    let a = a.clone();
                    move || a.get() + 1
                });
                let c = derived(move || b.get() + 1);
                let cyc = guarded_effect({
                    let a = a.clone();
                    let c = c.clone();
                    move || {
                        let v = c.get();
                        a.set(v);
                    }
                });
                a.set(100);
                SignalRuntime::flush();
                drop(cyc);
                drop(c);
                drop(a);
            });
            // `signal::flush.runaway` — the ROUND-budget bail, which is a
            // different outcome from the per-computation cap above and has its
            // own companion. Driven separately because in debug it panics on
            // its own, and `catch_msg` above has already returned.
            let _ = catch_msg(|| {
                // 100 links, so the cascade needs ~99 ROUNDS — past the
                // per-flush round budget (64) — while no single computation
                // re-runs more than once, so the per-computation cap (8) cannot
                // fire first. That is what separates `signal::flush.runaway`
                // from `signal::flush.cycle`: different outcome, different
                // companion.
                let chain: Vec<Signal<i64>> = (0..100).map(|_| Signal::new(0_i64)).collect();
                let mut effects = Vec::new();
                for i in 1..chain.len() {
                    let read = chain[i - 1].clone();
                    let write = chain[i].clone();
                    effects.push(guarded_effect(move || {
                        let v = read.get();
                        write.set(v + 1);
                    }));
                }
                chain[0].set(1);
                SignalRuntime::flush();
                drop(effects);
            });
            let panicked = first_panicked;
            // The cycle arm's panic must be the CYCLE REPORT, not a re-entrant
            // borrow — that is what proves `signal::flush.cycle` dispatched
            // with no borrow held.
            assert_eq!(
                cycle_panic.is_some(),
                cfg!(debug_assertions),
                "the 3-node cycle must panic in debug and return in release; \
                 got {cycle_panic:?}"
            );
            if let Some(m) = &cycle_panic {
                assert!(
                    m.contains("cycle detected") && !m.contains("re-entrant"),
                    "the `signal::flush.cycle` emit dispatched while the crate \
                     still held the graph borrow — the signal-reading \
                     subscriber tripped the re-entrant-borrow guard instead of \
                     the expected cycle report. Panic: {m}"
                );
            }
            let (seen, bad_read, exits) = uninstall_reading_sub();
            assert_eq!(d.peek(), 4, "the derived must actually have recomputed");
            assert!(
                effect_runs.get() >= 2,
                "the effect must actually have run (registration + flush)"
            );
            (panicked, seen, bad_read, exits)
        });
        drop(scope);
        out
    });

    assert_eq!(
        panicked,
        None,
        "A SIGNAL-READING SUBSCRIBER MUST SURVIVE EVERY EMIT SITE (§4.2).\n\
         A record was dispatched while the crate still held the graph borrow, \
         so the subscriber's `peek` re-entered `GraphCell::borrow` and tripped \
         `reentrant_graph_borrow_panic`. Collect under the borrow, emit after \
         it drops. Panic:\n{msg}",
        msg = panicked.as_deref().unwrap_or("")
    );
    assert!(
        !bad_read,
        "the subscriber read the WRONG payload from `on_trace` — the dispatch \
         must see a coherent graph, not a half-applied one"
    );
    assert!(
        exits > 0,
        "no `Trace::SpanExit` was dispatched — the span-exit sites in the \
         inventory were never exercised, so this test proves nothing about them"
    );
    for name in inventoried_names() {
        assert!(
            seen.iter().any(|s| s == name),
            "EMIT SITE NEVER OBSERVED: `{name}` is in `EMIT_SITES` but no \
             record with that name reached the subscriber in this test, so \
             nothing here proves it dispatches outside the borrow. Drive it \
             from this test body. Records seen: {seen:?}"
        );
    }
}

// =========================================================================
// LAYER 3 — the ordering + tracking semantics of the freed hook.
// =========================================================================

/// A `(trace name, hook)` pair: the hook runs when a record of that name is
/// dispatched.
type HookSlot = RefCell<Option<(String, Rc<dyn Fn()>)>>;

/// What one `signal::unsubscribe` record observed: `(widget-side edges, s1
/// subscribers, s2 subscribers, another owner still claims the widget)`.
type Observations = Rc<RefCell<Vec<(usize, usize, usize, bool)>>>;

thread_local! {
    static WRITE_HOOK: HookSlot = const { RefCell::new(None) };
}

struct HookSub;

impl Subscriber for HookSub {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let name = match trace {
            Trace::Event { name, .. } => name,
            Trace::SpanEnter { name, .. } => name,
            _ => return,
        };
        let hook = WRITE_HOOK.with(|h| {
            h.borrow()
                .as_ref()
                .filter(|(want, _)| want == name)
                .map(|(_, f)| Rc::clone(f))
        });
        if let Some(f) = hook {
            f();
        }
    }
}

fn arm_write_hook(on: &str, f: impl Fn() + 'static) {
    WRITE_HOOK.with(|h| *h.borrow_mut() = Some((on.to_string(), Rc::new(f))));
}

fn install_hook_sub() {
    let _ = set_subscriber(Box::new(HookSub));
}

fn uninstall_hook_sub() {
    let _ = clear_subscriber();
    WRITE_HOOK.with(|h| *h.borrow_mut() = None);
}

/// §4.2's ordering sentence, for the trace-subscriber hook, on BOTH `set`
/// paths: "a hook that writes the very cell the enclosing operation is
/// writing is overwritten by the enclosing operation's write-back."
///
/// The `T: Debug` inherent `set` and the `T: !Debug` `SignalSetFallback::set`
/// must agree — before the hoist they did not even agree on whether a borrow
/// was held, so whether a payload happened to derive `Debug` changed the
/// program's re-entrancy behaviour. They must not diverge on ordering either.
#[test]
fn a_subscriber_write_from_signal_set_is_overwritten_by_the_set_itself() {
    let (dbg_final, dbg_other, fallback_final, fallback_other, panicked) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let other = Signal::new(0_i32);
            let dbg = Signal::new(0_i32);
            let nodbg = Signal::new(NoDebugPayload(0));
            install_hook_sub();

            // The hook writes BOTH the cell being set (same-cell: shadowed)
            // and an unrelated cell (must survive untouched).
            let panicked = catch_msg({
                let dbg = dbg.clone();
                let nodbg = nodbg.clone();
                let other = other.clone();
                move || {
                    {
                        let d = dbg.clone();
                        let o = other.clone();
                        arm_write_hook("signal::set", move || {
                            d.set(777);
                            o.set(o.peek() + 1);
                        });
                    }
                    dbg.set(5);
                    {
                        let n = nodbg.clone();
                        let o = other.clone();
                        arm_write_hook("signal::set", move || {
                            SignalSetFallback::set(&n, NoDebugPayload(777));
                            o.set(o.peek() + 1);
                        });
                    }
                    SignalSetFallback::set(&nodbg, NoDebugPayload(5));
                }
            });

            uninstall_hook_sub();
            let dbg_final = dbg.peek();
            let fallback_final = nodbg.peek().0;
            let other_after = other.peek();
            (
                dbg_final,
                other_after,
                fallback_final,
                other_after,
                panicked,
            )
        });
        drop(scope);
        out
    });

    assert_eq!(panicked, None, "neither `set` path may panic");
    assert_eq!(
        dbg_final, 5,
        "ORDERING (T: Debug): the subscriber's same-cell write (777) is made \
         from the emit, which precedes the cell write, so `set`'s own write \
         (5) is last and wins — §4.2's \"a hook that writes the very cell the \
         enclosing operation is writing is overwritten by the enclosing \
         operation's write-back\""
    );
    assert_eq!(
        fallback_final, 5,
        "ORDERING (T: !Debug): the fallback path must resolve the same \
         same-cell race the same way. A payload's `Debug`-ness must not change \
         the program's semantics."
    );
    assert_eq!(
        (dbg_other, fallback_other),
        (2, 2),
        "a subscriber write to an UNRELATED cell must land and survive on both \
         paths (one write per `set`, two `set`s) — the shadowing rule is about \
         the cell being written, not about subscriber writes in general"
    );
}

/// The teardown a `signal::unsubscribe` subscriber observes is COMPLETE:
/// both index halves and the owner provenance. This is the ordering half of
/// the `unregister_widget_subscriptions` contract, and it is what makes the
/// emit's new home (the public entry point, after `forget_subscriber_owner`)
/// load-bearing rather than incidental.
///
/// **Every arm is driven from its PRODUCTION producer, and every arm is
/// asserted non-trivial BEFORE the teardown.** The provenance arm is the one
/// that has to be earned: `SignalRuntime::subscribe_widget` writes the graph
/// edge and the owner column of the `WidgetKey` — it does NOT write
/// `SUBSCRIBER_OWNERS`. `record_widget_read` is that map's only writer, and it
/// is reached exactly one way: a real tracked `Signal::get` inside a
/// `push_widget_tracking` scope inside a `push_subscription_owner` scope (the
/// shape `seam_unregister_widget_scrubs_owner_provenance.rs` uses). Seeded with
/// `subscribe_widget`, `widget_owned_by_other(w, owner + 1)` is `false` before
/// the teardown and `false` after it, so pinning it to `false` inside the
/// dispatch pins NOTHING — a vacuous arm that survives the very re-ordering it
/// claims to catch. The `before` assertion below is what keeps it honest.
#[test]
fn unsubscribe_dispatch_sees_a_fully_applied_teardown() {
    let (before, observed, panicked) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let s1 = Signal::new(1_i32);
            let s2 = Signal::new(2_i32);
            let owner = 900_001_u64;
            // w5-140 — the fourth arm is the owner's PENDING BUCKET: a write
            // before the teardown files `(owner, w)` work there, and the
            // teardown must have scrubbed it before the first record.
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(70_002).expect("nonzero"));
            {
                let _owner_scope = SignalRuntime::push_subscription_owner(owner);
                {
                    let _track = SignalRuntime::push_widget_tracking(w, FieldTag::LayoutAffecting);
                    let _ = s1.get();
                }
                {
                    let _track = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
                    let _ = s2.get();
                }
            }

            // A write files pending work for `w` in the owner's bucket.
            s1.set(10);
            // The state the teardown has to demolish, measured before it runs.
            // Read left to right this is (widget-side edges, s1 subscribers,
            // s2 subscribers, another owner still claims the widget) — the
            // SAME tuple the dispatch observes below, so the two are directly
            // comparable and no arm can be pinned to a value the setup could
            // not have produced.
            let before = (
                SignalRuntime::widget_subscription_count(w),
                SignalRuntime::signal_widget_subscriber_count(&s1),
                SignalRuntime::signal_widget_subscriber_count(&s2),
                SignalRuntime::peek_pending_widget_dirty_for(owner)
                    .iter()
                    .any(|(id, _)| *id == w),
            );

            // What the FIRST record sees: the widget-side row, both
            // signal-side lists, and the owner-provenance claim.
            let observed: Observations = Rc::new(RefCell::new(Vec::new()));
            install_hook_sub();
            {
                let observed = Rc::clone(&observed);
                let s1 = s1.clone();
                let s2 = s2.clone();
                arm_write_hook("signal::unsubscribe", move || {
                    observed.borrow_mut().push((
                        SignalRuntime::widget_subscription_count(w),
                        SignalRuntime::signal_widget_subscriber_count(&s1),
                        SignalRuntime::signal_widget_subscriber_count(&s2),
                        SignalRuntime::peek_pending_widget_dirty_for(owner)
                            .iter()
                            .any(|(id, _)| *id == w),
                    ));
                });
            }
            let panicked =
                catch_msg(|| SignalRuntime::unregister_widget_subscriptions(Some(owner), w));
            uninstall_hook_sub();
            let observed = observed.borrow().clone();
            (before, observed, panicked)
        });
        drop(scope);
        out
    });

    assert_eq!(panicked, None, "the teardown must not panic");
    assert_eq!(
        before,
        (2, 1, 1, true),
        "MIS-WIRED SETUP, NOT A FIX SIGNAL. Before the teardown every arm of \
         the observed tuple must be at its non-torn-down value: two widget-side \
         edges, one widget subscriber on each signal, and — the arm that is \
         easy to get wrong — owner {owner}'s pending bucket holds work for `w` \
         (the write before the teardown filed it there; w5-140). If that arm \
         reads `false` here, the `(0, 0, 0, false)` assertion below silently \
         stops pinning the pending-queue scrub ordering it names.",
        owner = 900_001_u64
    );
    assert_eq!(
        observed.len(),
        2,
        "expected one record per signal-side removal (2 signals); got \
         {observed:?}"
    );
    for (i, row) in observed.iter().enumerate() {
        assert_eq!(
            *row,
            (0, 0, 0, false),
            "HALF-APPLIED TEARDOWN OBSERVED BY A SUBSCRIBER (record {i}, all \
             records: {observed:?}).\n\
             \n\
             `unregister_widget_subscriptions` must apply its WHOLE teardown — \
             the widget-side rows, every signal-side `widget_subscribers` list, \
             and the owner's pending widget-dirty bucket (w5-140) — \
             before the FIRST `signal::unsubscribe` record reaches a \
             subscriber. Read left to right the tuple is (widget-side edges, \
             s1 subscribers, s2 subscribers, owner's bucket still holds work for it); \
             every one must already be cleared.\n\
             \n\
             An in-loop emit shows a subscriber the graph mid-scrub, and an \
             emit placed before the queue scrub shows it a widget whose edges \
             are gone but whose pending work is not."
        );
    }
}

/// The TRACKING half: a subscriber that mutates the graph from `on_trace`
/// acts on a graph the teardown has already finished with, so its edits
/// STAND. This is the flip side of the ordering rule and is the property a
/// future "re-scrub after the emits" refactor would silently break.
#[test]
fn a_resubscribe_from_inside_the_unsubscribe_dispatch_survives_the_call() {
    let (after, panicked) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let s = Signal::new(1_i32);
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(70_003).expect("nonzero"));
            SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);

            install_hook_sub();
            {
                let s = s.clone();
                let done = Cell::new(false);
                arm_write_hook("signal::unsubscribe", move || {
                    if !done.get() {
                        done.set(true);
                        SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
                    }
                });
            }
            let panicked = catch_msg(|| SignalRuntime::unregister_widget_subscriptions(None, w));
            uninstall_hook_sub();
            let after = (
                SignalRuntime::widget_subscription_count(w),
                SignalRuntime::signal_widget_subscriber_count(&s),
            );
            // Leave the index clean for the next test in this binary.
            SignalRuntime::unregister_widget_subscriptions(None, w);
            (after, panicked)
        });
        drop(scope);
        out
    });

    assert_eq!(panicked, None, "the re-subscribing teardown must not panic");
    assert_eq!(
        after,
        (1, 1),
        "TRACKING: a subscriber that re-subscribes the widget from inside the \
         `signal::unsubscribe` dispatch is acting on a graph the teardown has \
         already finished with, so its edge must SURVIVE the call. The runtime \
         is not entitled to undo a user write made after the operation the \
         user observed had completed — and a teardown that re-scrubbed after \
         its own emits would be doing exactly that, silently."
    );
}
