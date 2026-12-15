//! **trace-airtight T8 — contract-completeness pins: macro grammar arms +
//! the duplicate-key field contract.**
//!
//! ## What this pins
//!
//! Two documented-but-unasserted contracts of the emit macros, observed
//! through a REAL installed `TestSubscriber` (the genuine downstream
//! `TraceRecord` field slice — never a return-value proxy):
//!
//! 1. **Duplicate-key contract** (documented at `lib.rs:389-395`, the
//!    `event_at!` doc's contrast clause: "unlike passing override fields after
//!    `event!`'s auto-synthesized pair, which would leave both in the field
//!    slice"). `event!("x", "file" => "custom", "line" => 9_u64)` leaves BOTH
//!    the auto-synthesized `file`/`line` pair AND the user pair in the field
//!    slice — the AUTO pair FIRST (the macro emits `("file", file!()),
//!    ("line", line!())` then splices the user `$key => $val` fields after).
//!    This witness pins the slice ORDER and BOTH values. Its CONTRAST is
//!    `event_at!`, which synthesizes EXACTLY ONE `file`/`line` pair (already
//!    doctested in `lib.rs`; pinned here through `TestSubscriber` for
//!    symmetry).
//!
//! 2. **Macro grammar arms** on `event!` / `span_enter!` (and, for the
//!    duplicate/contrast pins, `event_at!`): the zero-field form
//!    (`event!("n")`), the trailing-comma form (`event!("n", "k" => 1_u64,)`),
//!    and a 3+-field form each deliver the right field count — `2` auto
//!    (`file`, `line`) `+ N` user fields.
//!
//! ## is_red + why
//!
//! is_red = **false** (characterization). The macro arms and the
//! auto-then-user field splicing already behave this way at HEAD; these turn
//! the documented grammar + duplicate-key ordering into band-aid-immune
//! witnesses. A refactor that, e.g., dedup'd the field slice (dropping the
//! auto `file`/`line` when the user also passes them), reordered user fields
//! before the auto pair, or dropped trailing-comma support, would RED here.
//!
//! ## Observable (band-aid-immune)
//!
//! A REAL `TestSubscriber` is installed; the assertions read the captured
//! `TraceRecord.fields` slice (its length, its key ORDER, and the carried
//! `OwnedFieldValue`s). That is the genuine recorded effect a subscriber sees,
//! not a macro-expansion shape or a return code. A duplicate-key dedup or a
//! reordering shows up as a different captured slice.
//!
//! ## Anchors
//!
//! - Duplicate-key contrast doc: `crates/openapp-trace/src/lib.rs:389-395`
//!   (`event_at!` "exactly ONE pair … unlike `event!`" clause).
//! - `event!` auto-then-user field splice:
//!   `crates/openapp-trace/src/lib.rs` `event!` instrumentation arm
//!   (`("file", …), ("line", …), $(($key, …)),*`).
//! - `event_at!` single-pair splice: `lib.rs` `event_at!` instrumentation arm.
//! - Field record shape: `crates/openapp-trace/src/test_subscriber.rs`
//!   (`TraceRecord.fields`, `OwnedFieldValue`).
//!
//! ## Thread-pin note (THREAD-PIN HAZARD)
//!
//! `subscriber.rs::assert_main_thread()` pins the FIRST thread to touch the
//! global subscriber slot in a process-global `OnceLock<ThreadId>` and
//! `assert_eq!`s (unconditional — debug AND release) that every later
//! `set_subscriber`/`dispatch` runs on that SAME thread. cargo's libtest runs
//! each `#[test]` fn on its OWN spawned thread, so this binary's MULTIPLE
//! slot-touching `#[test]` fns route ALL slot access (install + emit) through
//! one persistent worker via `on_main(..)`, copying the sanctioned pattern
//! from `tests/p4_26g_set_subscriber_semantics.rs`. (`nextest` masks this with
//! process-per-test isolation, but the standard is GREEN under BOTH.) DO NOT
//! add a slot-touching test outside `on_main`.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` these tests. DO NOT weaken the field-count / slice-order
//! / carried-value assertions — they pin the genuine documented grammar +
//! duplicate-key contract.

// This witness asserts trace DELIVERY (real `event!` / `span_enter!` /
// `event_at!` emits captured by a TestSubscriber), so it requires the emit
// macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{
    event, event_at, span_enter, span_exit, OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord,
};

// ─── Singleton-worker harness (THREAD-PIN HAZARD) ───────────────────────────

use openapp_test_worker::on_main;

// ─── Helpers ────────────────────────────────────────────────────────────────

/// All keys of a record's field slice, in order.
fn keys(rec: &TraceRecord) -> Vec<String> {
    rec.fields.iter().map(|(k, _)| k.clone()).collect()
}

/// Count of fields whose key equals `k`.
fn count_key(rec: &TraceRecord, k: &str) -> usize {
    rec.fields.iter().filter(|(key, _)| key == k).count()
}

/// The single `Event` record captured (panics if not exactly one).
fn the_event(recs: &[TraceRecord]) -> &TraceRecord {
    let events: Vec<&TraceRecord> = recs.iter().filter(|r| r.kind == TraceKind::Event).collect();
    assert_eq!(
        events.len(),
        1,
        "expected exactly one Event record, got {}: {recs:?}",
        events.len()
    );
    events[0]
}

/// The single `SpanEnter` record captured (panics if not exactly one).
fn the_span_enter(recs: &[TraceRecord]) -> &TraceRecord {
    let enters: Vec<&TraceRecord> = recs
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter)
        .collect();
    assert_eq!(
        enters.len(),
        1,
        "expected exactly one SpanEnter record, got {}: {recs:?}",
        enters.len()
    );
    enters[0]
}

// ─── (b) Duplicate-key contract ─────────────────────────────────────────────

#[test]
fn event_with_user_file_line_keeps_both_pairs_auto_first() {
    let recs = on_main(|| {
        let installed = TestSubscriber::install();
        // User passes `file`/`line` keys that COLLIDE with the auto-synthesized
        // pair. The documented contract (lib.rs:389-395): BOTH pairs survive,
        // the AUTO pair FIRST.
        event!("dup::ev", "file" => "custom", "line" => 9_u64);
        installed.subscriber().records()
    });

    let ev = the_event(&recs);

    // Exactly 4 fields: auto (file, line) + user (file, line).
    assert_eq!(
        ev.fields.len(),
        4,
        "event! with a user file/line pair must leave BOTH the auto pair AND the user pair → 4 \
         fields (lib.rs:389-395 contrast clause); got keys {:?}",
        keys(ev)
    );
    // Order: the AUTO pair FIRST, the user pair SECOND.
    assert_eq!(
        keys(ev),
        vec![
            "file".to_string(),
            "line".to_string(),
            "file".to_string(),
            "line".to_string()
        ],
        "the field slice must be [auto file, auto line, user file, user line] — auto pair FIRST"
    );

    // Two `file` keys and two `line` keys.
    assert_eq!(count_key(ev, "file"), 2, "both file keys must be present");
    assert_eq!(count_key(ev, "line"), 2, "both line keys must be present");

    // The AUTO file value is THIS source file's path (.rs); the AUTO line is a
    // nonzero u64. The USER file value is the literal "custom"; the USER line
    // is exactly 9. Index 0/1 = auto, index 2/3 = user.
    match &ev.fields[0] {
        (k, OwnedFieldValue::Str(s)) => {
            assert_eq!(k, "file");
            assert!(
                s.contains(".rs"),
                "the AUTO file (index 0) must be the source path from file!() (.rs), got {s:?}"
            );
        }
        other => panic!("field[0] must be the auto file Str, got {other:?}"),
    }
    match &ev.fields[1] {
        (k, OwnedFieldValue::U64(n)) => {
            assert_eq!(k, "line");
            assert!(
                *n > 0,
                "the AUTO line (index 1) must be a nonzero u64 from line!(), got {n}"
            );
        }
        other => panic!("field[1] must be the auto line U64, got {other:?}"),
    }
    assert_eq!(
        ev.fields[2],
        (
            "file".to_string(),
            OwnedFieldValue::Str("custom".to_string())
        ),
        "field[2] must be the USER file = Str(\"custom\")"
    );
    assert_eq!(
        ev.fields[3],
        ("line".to_string(), OwnedFieldValue::U64(9)),
        "field[3] must be the USER line = U64(9)"
    );
}

#[test]
fn event_at_synthesizes_exactly_one_file_line_pair() {
    // CONTRAST to the duplicate-key event! case: event_at! takes file/line
    // FROM the caller's Location, synthesizing EXACTLY ONE pair (no
    // file!()/line!() auto-splice on top). Pinned through TestSubscriber for
    // symmetry with the duplicate-key witness (also doctested at lib.rs).
    let recs = on_main(|| {
        let installed = TestSubscriber::install();
        let loc = core::panic::Location::caller();
        event_at!(loc, "at::ev", "k" => 1_u64);
        installed.subscriber().records()
    });

    let ev = the_event(&recs);
    // EXACTLY one file and one line key (plus the one user field) → 3 total.
    assert_eq!(
        count_key(ev, "file"),
        1,
        "event_at! must synthesize EXACTLY one `file` field (lib.rs:389-395), got keys {:?}",
        keys(ev)
    );
    assert_eq!(
        count_key(ev, "line"),
        1,
        "event_at! must synthesize EXACTLY one `line` field, got keys {:?}",
        keys(ev)
    );
    assert_eq!(
        ev.fields.len(),
        3,
        "event_at! one auto pair (file, line) + 1 user field = 3, got keys {:?}",
        keys(ev)
    );
}

// ─── (c) Macro grammar arms ─────────────────────────────────────────────────

#[test]
fn event_zero_field_form_delivers_two_auto_fields() {
    let recs = on_main(|| {
        let installed = TestSubscriber::install();
        // Zero-field form: just the name. Only the 2 auto fields remain.
        event!("grammar::zero");
        installed.subscriber().records()
    });

    let ev = the_event(&recs);
    assert_eq!(ev.name, "grammar::zero");
    assert_eq!(
        ev.fields.len(),
        2,
        "event!(\"n\") with no user fields delivers exactly the 2 auto fields (file, line), got keys \
         {:?}",
        keys(ev)
    );
    assert_eq!(keys(ev), vec!["file".to_string(), "line".to_string()]);
}

#[test]
fn event_trailing_comma_form_delivers_two_auto_plus_one_user() {
    let recs = on_main(|| {
        let installed = TestSubscriber::install();
        // Trailing-comma form: `"k" => 1_u64,` with the dangling comma the
        // `$(,)?` arm permits.
        event!("grammar::trailing", "k" => 1_u64,);
        installed.subscriber().records()
    });

    let ev = the_event(&recs);
    assert_eq!(ev.name, "grammar::trailing");
    assert_eq!(
        ev.fields.len(),
        3,
        "event! trailing-comma form: 2 auto + 1 user = 3, got keys {:?}",
        keys(ev)
    );
    assert_eq!(
        keys(ev),
        vec!["file".to_string(), "line".to_string(), "k".to_string()]
    );
    assert_eq!(
        ev.fields[2],
        ("k".to_string(), OwnedFieldValue::U64(1)),
        "the trailing-comma user field must be carried as k => U64(1)"
    );
}

#[test]
fn event_three_field_form_delivers_two_auto_plus_three_user() {
    let recs = on_main(|| {
        let installed = TestSubscriber::install();
        // 3+-field form: three distinct user fields after the name.
        event!(
            "grammar::three",
            "a" => 1_u64,
            "b" => "two",
            "c" => true
        );
        installed.subscriber().records()
    });

    let ev = the_event(&recs);
    assert_eq!(ev.name, "grammar::three");
    assert_eq!(
        ev.fields.len(),
        5,
        "event! 3-field form: 2 auto + 3 user = 5, got keys {:?}",
        keys(ev)
    );
    assert_eq!(
        keys(ev),
        vec![
            "file".to_string(),
            "line".to_string(),
            "a".to_string(),
            "b".to_string(),
            "c".to_string()
        ],
        "user fields must follow the auto pair in source order (a, b, c)"
    );
    assert_eq!(ev.fields[2], ("a".to_string(), OwnedFieldValue::U64(1)));
    assert_eq!(
        ev.fields[3],
        ("b".to_string(), OwnedFieldValue::Str("two".to_string()))
    );
    assert_eq!(ev.fields[4], ("c".to_string(), OwnedFieldValue::Bool(true)));
}

#[test]
fn span_enter_grammar_arms_deliver_right_field_counts() {
    // span_enter! shares the same `$name:literal $(, $key:literal => $val:expr)*
    // $(,)?` grammar. Pin the zero-field, trailing-comma, and 3-field arms each
    // on the SpanEnter record's field slice. Each is its own install/emit so
    // exactly one SpanEnter is captured per arm.

    // Zero-field arm: 2 auto fields.
    let recs0 = on_main(|| {
        let installed = TestSubscriber::install();
        let id = span_enter!("grammar::span_zero");
        span_exit!(id);
        installed.subscriber().records()
    });
    let se0 = the_span_enter(&recs0);
    assert_eq!(se0.name, "grammar::span_zero");
    assert_eq!(
        se0.fields.len(),
        2,
        "span_enter!(\"n\") delivers the 2 auto fields, got keys {:?}",
        keys(se0)
    );

    // Trailing-comma arm: 2 auto + 1 user.
    let recs1 = on_main(|| {
        let installed = TestSubscriber::install();
        let id = span_enter!("grammar::span_trailing", "k" => 1_u64,);
        span_exit!(id);
        installed.subscriber().records()
    });
    let se1 = the_span_enter(&recs1);
    assert_eq!(
        se1.fields.len(),
        3,
        "span_enter! trailing-comma form: 2 auto + 1 user = 3, got keys {:?}",
        keys(se1)
    );
    assert_eq!(se1.fields[2], ("k".to_string(), OwnedFieldValue::U64(1)));

    // 3-field arm: 2 auto + 3 user.
    let recs3 = on_main(|| {
        let installed = TestSubscriber::install();
        let id = span_enter!(
            "grammar::span_three",
            "a" => 1_u64,
            "b" => "two",
            "c" => true
        );
        span_exit!(id);
        installed.subscriber().records()
    });
    let se3 = the_span_enter(&recs3);
    assert_eq!(
        se3.fields.len(),
        5,
        "span_enter! 3-field form: 2 auto + 3 user = 5, got keys {:?}",
        keys(se3)
    );
    assert_eq!(
        keys(se3),
        vec![
            "file".to_string(),
            "line".to_string(),
            "a".to_string(),
            "b".to_string(),
            "c".to_string()
        ]
    );
}
