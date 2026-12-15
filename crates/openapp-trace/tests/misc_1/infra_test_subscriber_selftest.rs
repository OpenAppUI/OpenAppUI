//! **trace-airtight T3 (a) — `TestSubscriber` infra self-test.**
//!
//! The openapp-trace analog of openapp-model's `tests/common_infra_selftest.rs`:
//! it pins the 375-LOC `src/test_subscriber.rs` infra that EVERY OTHER witness
//! in this crate trusts. If a later witness goes green, this file is the proof
//! that the green came from the production behavior under test and not from a
//! quietly-broken recorder, RAII guard, or query helper. If THIS file is green,
//! a failure in a sibling witness is a real bug, not an infra artifact.
//!
//! ## What this pins
//!
//! Eight independent properties of the test infra, each its own `#[test]`:
//!
//! 1. **`install()` captures + drop restores the PRIOR subscriber — prior-Some
//!    arm.** A sentinel subscriber is installed; `TestSubscriber::install()`
//!    layers over it; on guard drop the sentinel must be restored (proven by
//!    the sentinel's delivery counter advancing on a post-restore emit) and
//!    `is_active()` must stay true.
//! 2. **prior-None arm (audit-fix 2026-06-10 semantics).** With the slot
//!    genuinely empty before `install()`, the guard's drop must route through
//!    `clear_subscriber()` and leave `is_active() == false` — NOT leak an inert
//!    no-op subscriber (the pre-audit bug, which left `is_active()` true for the
//!    rest of the process and shifted every later emit onto the full dispatch
//!    path).
//! 3. **`drain()` empties vs `records()` preserves.** `drain` takes the buffer
//!    (leaving it empty + returning the contents); `records` clones (leaving the
//!    buffer intact). Length deltas pin the take-vs-clone distinction.
//! 4. **`count_named` / `count_spans_named` / `count_events_named` agree with a
//!    hand-built emission.** A known mix of spans + events is emitted; the three
//!    counters must equal the by-hand tally (and the span/event-specific
//!    counters must NOT double-count the other kind).
//! 5. **`find` matches name + field constraints.** A hand-built emission with
//!    distinguishing field values; `find` returns exactly the records whose name
//!    AND every field constraint match.
//! 6. **`find` / `parent_chain` / `children_of` / `is_ancestor` against a KNOWN
//!    3-deep span tree.** The parent walk, the child lookup, and the ancestry
//!    predicate are checked against a tree whose shape the test built by hand.
//! 7. **`OwnedFieldValue` copy fidelity for every variant — incl. Debug
//!    formatted-AT-CAPTURE-TIME.** Every `FieldValue` variant round-trips into
//!    its `OwnedFieldValue` analog; the `Debug` variant is formatted at capture
//!    time, so MUTATING the source value after emit must NOT change the recorded
//!    rendering (the band-aid-immune property: a lazy/by-reference capture would
//!    pick up the mutation).
//! 8. **`len` / `is_empty`.** Both track the buffer exactly across emits + drain.
//!
//! ## is_red + why
//!
//! **is_red = false** by design. This is a SELF-TEST of trusted infra, the same
//! posture as `common_infra_selftest.rs` in openapp-model — it is GREEN today
//! and stays green; its job is to fail loudly the moment the infra it pins
//! regresses (a recorder that stops cloning fields at capture time, a RAII guard
//! that leaks the no-op subscriber again, a counter that double-counts). It is
//! NOT a production-gap witness, so it carries no `is_red` revert-env; each
//! assertion is nonetheless a genuine downstream observable (recorded
//! `TraceRecord`s, the live `is_active()` slot polarity, the capture-time Debug
//! rendering), never a return-value proxy.
//!
//! ## Observable (band-aid-immune)
//!
//! - Restore arms: the live `is_active()` slot polarity AND a sentinel
//!   subscriber's own delivery counter advancing on a post-restore emit — a
//!   guard that merely "looked restored" but routed events nowhere fails the
//!   counter check; a guard that leaked a no-op subscriber fails the
//!   `is_active() == false` check.
//! - Capture fidelity: the EXACT recorded `OwnedFieldValue` payloads compared
//!   `==` against independently-constructed expected variants, plus the
//!   mutate-after-emit check that proves the Debug rendering was frozen at
//!   capture time (not read lazily through a live reference).
//! - Query helpers: the EXACT returned record sets / counts against a
//!   hand-built emission whose answer is spelled out in the test.
//!
//! ## Anchors (file:line + spec refs)
//!
//! - Infra under test: `crates/openapp-trace/src/test_subscriber.rs` (whole
//!   file; the RAII `Drop` audit-fix at lines 353-375, `OwnedFieldValue` at
//!   40-68, the query helpers at 191-314).
//! - Slot semantics: `crates/openapp-trace/src/subscriber.rs`
//!   (`set_subscriber` / `clear_subscriber` / `is_active`).
//! - Spec: `docs/ARCHITECTURE.md` §15.2.1 ("On drop, restores the previous
//!   subscriber") and the audit-fix 2026-06-10 prior-None semantics.
//! - Sibling analog: `crates/openapp-model/tests/misc_7/common_infra_selftest.rs`.
//!
//! ## Thread-pin
//!
//! `subscriber.rs::assert_main_thread()` pins the FIRST slot-touching thread in
//! a process-global `OnceLock<ThreadId>`. cargo's libtest runs each `#[test]` on
//! its OWN thread, so a multi-`#[test]` binary that touches the slot from each
//! test thread would trip the assert. This file routes ALL slot-touching work
//! through the singleton `on_main` worker (copied verbatim from
//! `p4_26g_set_subscriber_semantics.rs`), so every install / drain / emit / drop
//! runs on the ONE persistent worker thread regardless of which test thread
//! invoked it. `assert_main_thread` is now unconditional (live in debug AND
//! release), so this runs green under both plain `cargo test` and
//! `cargo nextest`.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` any test here. DO NOT weaken an assertion to make it pass
//! — each pins a genuine infra invariant. If a sibling witness wants different
//! infra behavior, fix the infra and update this self-test deliberately, in the
//! same change, with a rationale.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{
    clear_subscriber, event, is_active, set_subscriber, span_enter, span_exit, FieldValue,
    OwnedFieldValue, SpanId, Subscriber, TestSubscriber, Trace, TraceKind,
};

// ─── Singleton-worker harness (verbatim from p4_26g_set_subscriber_semantics) ─
//
// Routes every closure onto ONE persistent worker thread so the process-global
// `assert_main_thread()` ThreadId pin is satisfied for every slot-touch
// regardless of which libtest worker thread called `on_main`.

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ─── A sentinel subscriber that counts deliveries via a shared Arc ───────────
//
// We retain an `Arc<AtomicUsize>` so the test thread keeps observability after
// the subscriber is moved into the global slot — exactly the pattern the
// restore arms need to prove the PRIOR subscriber is the one re-installed.

struct CountingSub {
    count: Arc<AtomicUsize>,
}

impl Subscriber for CountingSub {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }
}

/// Drain the slot to a known-empty state on the worker thread, returning what
/// was there so a caller could restore it. Used by tests that need the
/// prior-None arm to see a genuinely-empty slot. Must run inside `on_main`.
fn drain_slot_to_empty() {
    // Loop in case some sibling left a layered slot (only one layer is
    // possible, but be defensive). `clear_subscriber` returns the prior box;
    // dropping it here is fine — none of these are ours to keep.
    while clear_subscriber().is_some() {}
    assert!(
        !is_active(),
        "slot must be empty after clear_subscriber() (is_active() == false)"
    );
}

// ─── Test 1: prior-Some restore arm ──────────────────────────────────────────

#[test]
fn install_restores_prior_some_subscriber_on_drop() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let sentinel_count = Arc::new(AtomicUsize::new(0));
    let sentinel_count_w = Arc::clone(&sentinel_count);

    // ALL slot-touching work AND the band-aid-immune observable assertions run
    // inside ONE on_main closure: the sentinel's delivery counter must read 0
    // while the TestSubscriber is layered (the layered emit lands on the
    // TestSubscriber) and EXACTLY 1 after a post-restore emit (the restored
    // sentinel is the live, working slot). We read the counter from the worker
    // thread (its writes happen-before our reads on that same thread), so we do
    // not depend on cross-thread visibility of the Relaxed counter.
    on_main(move || {
        // Empty the slot first so the sentinel install's prior is irrelevant,
        // then install the SENTINEL as the "prior" subscriber.
        drain_slot_to_empty();
        let _prior = set_subscriber(Box::new(CountingSub {
            count: sentinel_count_w,
        }));
        assert!(is_active(), "sentinel install makes the slot active");

        {
            // Layer a TestSubscriber over the sentinel. Its `install()` captures
            // the sentinel as the prior.
            let guard = TestSubscriber::install();
            assert!(is_active(), "TestSubscriber install keeps the slot active");

            // Emit while the TestSubscriber is installed: the event lands on
            // the TestSubscriber (recorded), NOT on the sentinel.
            event!("t3::selftest::under_test_subscriber");
            assert_eq!(
                guard
                    .subscriber()
                    .count_named("t3::selftest::under_test_subscriber"),
                1,
                "the emit while TestSubscriber is installed must be recorded by IT"
            );
            // The sentinel must NOT have seen the layered emit — it landed on
            // the TestSubscriber, not the displaced sentinel underneath.
            assert_eq!(
                sentinel_count.load(Ordering::Relaxed),
                0,
                "while the TestSubscriber is layered, the displaced sentinel \
                 receives nothing (the layered emit was recorded by the \
                 TestSubscriber)"
            );
            // guard drops HERE → must restore the sentinel.
        }

        // Post-restore: slot must still be active (the sentinel, not empty).
        assert!(
            is_active(),
            "after the TestSubscriber guard drops, the PRIOR sentinel must be \
             restored — is_active() stays true"
        );

        // THE BAND-AID-IMMUNE OBSERVABLE the header + comment promise: emit ONE
        // event with the (now restored) sentinel in the slot. The restored
        // subscriber must be the LIVE, WORKING sentinel — proven by its own
        // delivery counter advancing from 0 to EXACTLY 1. A guard that "looked
        // restored" but routed events nowhere, or that restored some OTHER
        // non-empty subscriber (the band-aid the prior attempt admitted), would
        // leave this counter at 0 and fail.
        event!("t3::selftest::post_restore");
        assert_eq!(
            sentinel_count.load(Ordering::Relaxed),
            1,
            "the PRIOR sentinel must be the subscriber restored on guard drop: a \
             single post-restore emit must advance ITS delivery counter to \
             exactly 1 (0 = restore routed events nowhere or restored the wrong \
             subscriber; >1 = the layered emit leaked onto it too)"
        );

        // Drain the sentinel ourselves so we leave the slot empty for siblings.
        let _ = clear_subscriber();
        assert!(
            !is_active(),
            "cleanup: slot left empty for sibling tests in this process"
        );
    });
}

// ─── Test 2: prior-None restore arm (audit-fix 2026-06-10) ───────────────────

#[test]
fn install_restores_empty_slot_on_drop_when_prior_was_none() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        // Genuinely empty the slot so `install()`'s captured prior is None.
        drain_slot_to_empty();
        assert!(!is_active(), "precondition: slot empty before install()");

        {
            let guard = TestSubscriber::install();
            assert!(is_active(), "install() makes the slot active");
            event!("t3::selftest::prior_none");
            assert_eq!(
                guard.subscriber().count_named("t3::selftest::prior_none"),
                1,
                "the TestSubscriber records the emit while installed"
            );
            // guard drops HERE. Prior was None → drop must route through
            // clear_subscriber(), returning the slot to EMPTY.
        }

        // AUDIT-FIX 2026-06-10 OBSERVABLE: the slot is genuinely empty again —
        // is_active() is false, NOT true-with-a-leaked-no-op-subscriber.
        assert!(
            !is_active(),
            "audit-fix 2026-06-10: when the prior subscriber was None, the \
             TestSubscriber guard's drop MUST clear_subscriber() and return the \
             slot to EMPTY (is_active() == false), not leak an inert no-op \
             subscriber that keeps is_active() true for the rest of the process"
        );
    });
}

// ─── Test 3: drain() empties vs records() preserves ──────────────────────────

#[test]
fn drain_empties_and_records_preserves() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        drain_slot_to_empty();
        let mut guard = TestSubscriber::install();

        event!("t3::dr::a");
        event!("t3::dr::b");
        event!("t3::dr::c");

        // records() clones — buffer stays intact, repeated calls return the
        // same length.
        let r1 = guard.subscriber().records();
        let r2 = guard.subscriber().records();
        assert_eq!(r1.len(), 3, "records() returns all 3 emitted events");
        assert_eq!(
            r2.len(),
            3,
            "records() does NOT drain — a second call still sees all 3"
        );
        assert_eq!(guard.subscriber().len(), 3, "len() unchanged by records()");

        // drain() takes the buffer — returns the 3, leaves the buffer empty.
        let drained = guard.subscriber_mut().drain();
        assert_eq!(drained.len(), 3, "drain() returns all 3 records");
        assert_eq!(
            guard.subscriber().len(),
            0,
            "drain() empties the buffer (len() == 0 afterward)"
        );
        assert!(guard.subscriber().is_empty(), "buffer is_empty after drain");

        // A subsequent emit lands in the freshly-emptied buffer only.
        event!("t3::dr::d");
        let after = guard.subscriber().records();
        assert_eq!(after.len(), 1, "only the post-drain emit remains");
        assert_eq!(after[0].name, "t3::dr::d");
    });
}

// ─── Test 4: count_named / count_spans_named / count_events_named agree ──────

#[test]
fn counts_agree_with_hand_built_emission() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        drain_slot_to_empty();
        let guard = TestSubscriber::install();

        // Hand-built emission:
        //   - two spans named "shared" (each => 1 SpanEnter + 1 SpanExit named
        //     "shared" on enter; exit records carry an EMPTY name, see
        //     TraceRecord::from_borrowed SpanExit arm).
        //   - one event named "shared".
        //   - one event named "lonely".
        let s1 = span_enter!("shared");
        span_exit!(s1);
        let s2 = span_enter!("shared");
        span_exit!(s2);
        event!("shared");
        event!("lonely");

        let sub = guard.subscriber();

        // count_named counts EVERY record whose name == "shared": the 2
        // SpanEnter records (name "shared") + the 1 Event (name "shared") = 3.
        // The 2 SpanExit records carry an EMPTY name so they do NOT match.
        assert_eq!(
            sub.count_named("shared"),
            3,
            "count_named('shared') = 2 SpanEnter + 1 Event (SpanExit records \
             carry an empty name and don't match)"
        );
        assert_eq!(sub.count_named("lonely"), 1, "one event named 'lonely'");
        assert_eq!(sub.count_named("absent"), 0, "no records named 'absent'");

        // count_spans_named counts only SpanEnter records: 2 spans named
        // "shared", 0 named "lonely" (it was an event).
        assert_eq!(
            sub.count_spans_named("shared"),
            2,
            "count_spans_named counts SpanEnter records only"
        );
        assert_eq!(
            sub.count_spans_named("lonely"),
            0,
            "'lonely' was an EVENT, not a span — count_spans_named must be 0"
        );

        // count_events_named counts only Event records: 1 named "shared", 1
        // named "lonely", 0 named "shared"'s span count.
        assert_eq!(
            sub.count_events_named("shared"),
            1,
            "count_events_named counts Event records only (the 2 spans don't \
             count even though they share the name)"
        );
        assert_eq!(sub.count_events_named("lonely"), 1, "one 'lonely' event");

        // Cross-check totals: 2 SpanEnter + 2 SpanExit + 2 Event = 6 records.
        assert_eq!(sub.len(), 6, "6 records total (2 enter + 2 exit + 2 event)");
        let exits = sub
            .records()
            .into_iter()
            .filter(|r| r.kind == TraceKind::SpanExit)
            .count();
        assert_eq!(exits, 2, "two SpanExit records present");
    });
}

// ─── Test 5: find matches name + field constraints ───────────────────────────

#[test]
fn find_matches_name_and_field_constraints() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        drain_slot_to_empty();
        let guard = TestSubscriber::install();

        // Three events all named "ev" but with distinguishing fields.
        event!("ev", "k" => 1_i64);
        event!("ev", "k" => 2_i64);
        event!("ev", "k" => 1_i64, "tag" => "yes");

        let sub = guard.subscriber();

        // No field constraint: all 3 "ev" records.
        assert_eq!(sub.find("ev", &[]).len(), 3, "name-only find returns all 3");

        // Constraint k == 1: the first and third events.
        let k1 = sub.find("ev", &[("k", OwnedFieldValue::I64(1))]);
        assert_eq!(k1.len(), 2, "find k==1 returns the two matching events");

        // Constraint k == 1 AND tag == "yes": only the third event.
        let k1_yes = sub.find(
            "ev",
            &[
                ("k", OwnedFieldValue::I64(1)),
                ("tag", OwnedFieldValue::Str("yes".to_string())),
            ],
        );
        assert_eq!(
            k1_yes.len(),
            1,
            "find k==1 AND tag=='yes' returns exactly the third event"
        );
        // The matched record really carries both fields.
        let rec = &k1_yes[0];
        assert!(rec
            .fields
            .iter()
            .any(|(k, v)| k == "k" && *v == OwnedFieldValue::I64(1)));
        assert!(rec
            .fields
            .iter()
            .any(|(k, v)| k == "tag" && *v == OwnedFieldValue::Str("yes".to_string())));

        // A constraint no record satisfies: empty.
        assert!(
            sub.find("ev", &[("k", OwnedFieldValue::I64(99))])
                .is_empty(),
            "find with an unsatisfiable constraint returns empty"
        );
        // A name no record carries: empty.
        assert!(
            sub.find("absent", &[]).is_empty(),
            "find on absent name empty"
        );
    });
}

// ─── Test 6: parent walk / children / ancestry against a KNOWN 3-deep tree ──

#[test]
fn parent_chain_children_and_ancestry_against_known_tree() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // We need the SpanIds back out of the worker to assert against. Build the
    // tree and run all queries INSIDE on_main, returning a boolean verdict +
    // the ids for a final assert outside (the ids are Copy + Send).
    let (root, mid, leaf, sibling) = on_main(|| {
        drain_slot_to_empty();
        let guard = TestSubscriber::install();

        // KNOWN 3-deep tree (LIFO):
        //   root
        //    ├── mid
        //    │    └── leaf
        //    └── sibling   (child of root, after mid closed)
        let root = span_enter!("root");
        let mid = span_enter!("mid");
        let leaf = span_enter!("leaf");
        span_exit!(leaf);
        span_exit!(mid);
        let sibling = span_enter!("sibling");
        span_exit!(sibling);
        span_exit!(root);

        let sub = guard.subscriber();

        // parent_chain(leaf) = [leaf, mid, root] (inner-to-outer).
        let chain = sub.parent_chain(leaf);
        assert_eq!(chain.len(), 3, "leaf's parent chain is 3 deep");
        assert_eq!(chain[0].name, "leaf", "chain[0] is the leaf itself");
        assert_eq!(chain[1].name, "mid", "chain[1] is mid");
        assert_eq!(chain[2].name, "root", "chain[2] is root");
        assert_eq!(chain[0].id, Some(leaf));
        assert_eq!(chain[1].id, Some(mid));
        assert_eq!(chain[2].id, Some(root));

        // parent_chain(root) = [root] (root has no parent).
        let root_chain = sub.parent_chain(root);
        assert_eq!(root_chain.len(), 1, "root's chain is just itself");
        assert_eq!(root_chain[0].parent, None, "root has no parent");

        // children_of(root) = [mid, sibling] (both direct children of root).
        let root_kids = sub.children_of(root);
        let mut kid_names: Vec<&str> = root_kids.iter().map(|r| r.name.as_str()).collect();
        kid_names.sort_unstable();
        assert_eq!(
            kid_names,
            vec!["mid", "sibling"],
            "root's direct children are mid and sibling"
        );

        // children_of(mid) = [leaf].
        let mid_kids = sub.children_of(mid);
        assert_eq!(mid_kids.len(), 1, "mid has one child");
        assert_eq!(mid_kids[0].name, "leaf");
        assert_eq!(mid_kids[0].id, Some(leaf));

        // children_of(leaf) = [] (leaf is a leaf).
        assert!(sub.children_of(leaf).is_empty(), "leaf has no children");

        // is_ancestor: root is an ancestor of leaf; mid is an ancestor of leaf;
        // sibling is NOT an ancestor of leaf; leaf is not its own ancestor's...
        assert!(sub.is_ancestor(root, leaf), "root is an ancestor of leaf");
        assert!(sub.is_ancestor(mid, leaf), "mid is an ancestor of leaf");
        assert!(
            sub.is_ancestor(root, sibling),
            "root is an ancestor of sibling"
        );
        assert!(
            !sub.is_ancestor(sibling, leaf),
            "sibling is NOT an ancestor of leaf (different subtree)"
        );
        assert!(
            !sub.is_ancestor(leaf, root),
            "leaf is NOT an ancestor of root (ancestry is one-directional)"
        );
        // A span IS on its own parent_chain (chain[0] is itself), so is_ancestor
        // of self is true by construction — pin that so the helper's
        // self-inclusion is documented behavior, not an accident.
        assert!(
            sub.is_ancestor(leaf, leaf),
            "is_ancestor(x, x) is true — a span is the head of its own chain"
        );

        (root, mid, leaf, sibling)
    });

    // The ids are all distinct (well-formed allocation).
    let ids = [root, mid, leaf, sibling];
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            assert_ne!(a, b, "every span in the tree has a distinct id");
        }
    }
}

// ─── Test 7: OwnedFieldValue copy fidelity for every variant (Debug frozen) ──

#[test]
fn owned_field_value_copy_fidelity_every_variant_debug_frozen_at_capture() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        drain_slot_to_empty();
        let guard = TestSubscriber::install();

        // A mutable Debug source. We emit it via a `&dyn fmt::Debug` coercion
        // (the ONLY producer path into FieldValue::Debug), THEN mutate it, then
        // assert the recorded rendering is the value AT CAPTURE TIME.
        let mut dbg_src: Vec<u32> = vec![1, 2, 3];

        // Emit one event carrying every variant. Numeric/bool/str go through
        // their dedicated From impls; the Vec goes through the &dyn Debug path.
        // Bind the coercion to a typed local first (the macro pastes `$val` as a
        // function argument, so a parenthesized inline cast would warn).
        let dbg_ref: &dyn std::fmt::Debug = &dbg_src;
        event!(
            "t3::variants",
            "i" => -7_i64,
            "u" => 42_u64,
            "f" => 2.5_f64,
            "b" => true,
            "s" => "hello",
            "d" => dbg_ref
        );

        // MUTATE the Debug source AFTER the emit. If the recorder captured a
        // live reference / deferred the formatting, the recorded rendering
        // would now read "[1, 2, 3, 999]". The audit-fix capture-at-emit
        // behavior freezes it at "[1, 2, 3]".
        dbg_src.push(999);

        let sub = guard.subscriber();
        let recs = sub.records();
        let rec = recs
            .iter()
            .find(|r| r.name == "t3::variants")
            .expect("the variants event was recorded");

        // Helper: pull a field's OwnedFieldValue by key.
        let get = |key: &str| -> OwnedFieldValue {
            rec.fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("field {key} present"))
        };

        // Every variant copied with the right payload.
        assert_eq!(get("i"), OwnedFieldValue::I64(-7), "I64 fidelity");
        assert_eq!(get("u"), OwnedFieldValue::U64(42), "U64 fidelity");
        assert_eq!(get("f"), OwnedFieldValue::F64(2.5), "F64 fidelity");
        assert_eq!(get("b"), OwnedFieldValue::Bool(true), "Bool fidelity");
        assert_eq!(
            get("s"),
            OwnedFieldValue::Str("hello".to_string()),
            "Str fidelity (owned copy of the borrowed &str)"
        );

        // THE BAND-AID-IMMUNE CHECK: the Debug rendering is the CAPTURE-TIME
        // value, NOT the post-mutation value.
        assert_eq!(
            get("d"),
            OwnedFieldValue::Debug("[1, 2, 3]".to_string()),
            "Debug variant is formatted AT CAPTURE TIME — mutating the source \
             Vec to [1,2,3,999] AFTER the emit must NOT change the recorded \
             rendering (a lazy/by-reference capture would read [1, 2, 3, 999])"
        );
        // And explicitly: it is NOT the mutated rendering.
        assert_ne!(
            get("d"),
            OwnedFieldValue::Debug("[1, 2, 3, 999]".to_string()),
            "the recorded Debug rendering must not reflect the post-emit mutation"
        );

        // The two auto-synthesized fields (file, line) are also present + owned.
        assert!(
            rec.fields
                .iter()
                .any(|(k, v)| k == "file"
                    && matches!(v, OwnedFieldValue::Str(s) if s.contains(".rs"))),
            "auto-synthesized 'file' field is an owned Str containing a .rs path"
        );
        assert!(
            rec.fields
                .iter()
                .any(|(k, v)| k == "line" && matches!(v, OwnedFieldValue::U64(_))),
            "auto-synthesized 'line' field is an owned U64"
        );
    });
}

// ─── Test 8: len / is_empty track the buffer exactly ─────────────────────────

#[test]
fn len_and_is_empty_track_the_buffer() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        drain_slot_to_empty();
        let mut guard = TestSubscriber::install();

        // Freshly installed: empty.
        assert!(
            guard.subscriber().is_empty(),
            "fresh TestSubscriber is empty"
        );
        assert_eq!(guard.subscriber().len(), 0, "fresh len == 0");

        event!("t3::len::a");
        assert!(!guard.subscriber().is_empty(), "non-empty after one emit");
        assert_eq!(guard.subscriber().len(), 1, "len == 1 after one event");

        let s = span_enter!("t3::len::span");
        span_exit!(s);
        // One SpanEnter + one SpanExit = +2 records.
        assert_eq!(
            guard.subscriber().len(),
            3,
            "len == 3 after enter+exit pair"
        );

        let _ = guard.subscriber_mut().drain();
        assert!(guard.subscriber().is_empty(), "empty again after drain");
        assert_eq!(guard.subscriber().len(), 0, "len == 0 after drain");
    });
}

// Silence the unused-import lint for symbols only referenced inside macros /
// generics on certain feature combos. (FieldValue + SpanId are used in the
// Debug-coercion emit and the tree-id asserts respectively; this binding is a
// no-op guard against an over-eager lint without weakening any check.)
#[allow(dead_code)]
fn _imports_used(_: FieldValue<'_>, _: SpanId) {}
