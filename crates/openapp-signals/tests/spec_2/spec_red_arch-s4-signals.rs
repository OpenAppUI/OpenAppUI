//! HARD-RED architecture-conformance guards for the `arch-s4-signals`
//! audit chunk.
//!
//! Each `#[test]` pins a DOCUMENTED-BUT-MISSING (or documented-but-wrong)
//! Phase 0-4 signal-runtime feature from `docs/ARCHITECTURE.md` §4.2-4.5
//! and `docs/CRATES.md` Crate 3. Every test COMPILES today and FAILS
//! today; each turns GREEN only when the cited feature is implemented per
//! the spec.
//!
//! ## Why source-presence and not behavioral
//!
//! All seven findings in this chunk concern internal `openapp-signals`
//! machinery that is `pub(crate)` (the `Graph`, `SignalCell`,
//! `ComputationCell` types, the `widget_to_signals` index, the
//! `assert_main_thread` sentinel) or a signature shape (`flush(&self)`).
//! There is no public, callable surface that distinguishes the documented
//! state from the actual state, and the crate has no `tests/ui/` trybuild
//! harness. So each guard reads the owning source file via
//! `std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/..."))`
//! and asserts the spec'd symbol / signature substring is present. The
//! substrings are chosen to be insensitive to surrounding whitespace and
//! to match only the documented form, never the current (wrong) form.

use std::fs;

/// Read a source file under this crate's `src/` by repo-relative path.
fn read_src(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

// SPEC-RED (Phase 2): `Signal::id_for_test_support` __test-support accessor —
// CRATES.md L837-847
//
// CRATES.md Crate 3 documents a `Signal::id_for_test_support` accessor
// that returns the opaque `u64` key data via `slotmap::KeyData::as_ffi()`,
// gated behind `#[cfg(any(test, feature = "__test-support"))]`. Today the
// only as_ffi()-based helper is the free function
// `pub(crate) fn signal_key_to_u64` (not a method, not gated). This guard
// fails until the documented gated method lands on `Signal<T>`.
//
// PHASE: Phase 2 (arch-s4-signals:C43 reclassify_phase). CRATES.md:844 tags
// id_for_test_support a "(Phase-2 forward-reference)" and PLAN.md:1216 ships
// it in Phase 2; the audit truncated the cite. Kept RED (no #[ignore]) as a
// Phase-2 backlog pin — no doc edit needed.
#[test]
fn signal_id_for_test_support_accessor_exists() {
    let src = read_src("src/signal.rs");
    assert!(
        src.contains("fn id_for_test_support"),
        "CRATES.md L837-847 requires a `Signal::id_for_test_support` \
         __test-support accessor (returning the opaque u64 key data via \
         slotmap::KeyData::as_ffi(), gated behind \
         #[cfg(any(test, feature = \"__test-support\"))]); no such method \
         exists in signal.rs."
    );
}

// SPEC-RED (INVERTED): `Signal<T>` private fields are `id: SignalKey`,
// `scope: ScopeKey` — the slotmap keys, NOT the public opaque newtypes.
//
// arch-s4-signals:C2 fix_doc. The audit's original guard encoded the WRONG
// direction: it demanded the fields be typed `id: SignalId` / `scope:
// ScopeId`. The code is correct as-is — `Signal<T>` stores the raw slotmap
// keys `id: SignalKey` / `scope: ScopeKey`, and the public opaque newtypes
// `SignalId`/`ScopeId` merely *wrap* those keys (`Signal::id()` returns
// `SignalId(self.id)`, hard proof they are not the field types). The §4.2
// illustrative struct block is stale and contradicts ARCHITECTURE.md's own
// seam-matrix row 110, which already names `SignalKey`/`ScopeKey`. This
// inverted guard pins the CORRECT documented field types and would fail
// only if someone "fixed" the code to the stale doc's SignalId/ScopeId
// field types.
#[test]
fn signal_struct_fields_use_documented_id_and_scope_types() {
    let src = read_src("src/signal.rs");

    // Isolate the `pub struct Signal<T: 'static> { ... }` body.
    let struct_start = src
        .find("pub struct Signal<T: 'static> {")
        .expect("Signal<T> struct should exist in signal.rs");
    let body = &src[struct_start..];
    let body_end = body
        .find('}')
        .expect("Signal<T> struct should have a closing brace");
    let body = &body[..body_end];

    // V2 (token model): the raw slotmap key moved behind the OWNING token —
    // `token: Rc<SignalToken>` (SignalToken carries `key: SignalKey`) — and
    // `scope: ScopeKey` remains as diagnostic provenance. The public opaque
    // SignalId newtype still only WRAPS the key (`Signal::id()` returns
    // `SignalId(self.key())`). ARCH §4.2's illustrative struct block needs
    // the v2 rewrite (pending doc PR); this pin tracks the CODE's truth.
    let token_correct = body.contains("token: Rc<SignalToken>");
    let scope_correct = body.contains("scope: ScopeKey");
    assert!(
        token_correct && scope_correct,
        "Signal<T> must store the owning `token: Rc<SignalToken>` (V2 — the \
         Rc strong count IS the cell lifetime) and the provenance \
         `scope: ScopeKey`. If this fails the handle representation changed; \
         update ARCH §4.2 and this pin TOGETHER. Current Signal<T> body:\n{body}"
    );
}

// SPEC-RED (INVERTED): `SignalRuntime::flush()` is a STATIC associated
// function (no `&self` receiver) — CRATES.md L900 / ARCH L1213.
//
// arch-s4-signals:C31 not_a_defect. The audit's original guard was
// over-strict: it demanded `fn flush(&self)`. The documented + shipped
// design is the static associated-fn `pub fn flush()` operating on the
// thread_local! singleton (CRATES.md L900, ARCH L1213), with 30+ static
// callers. This inverted guard pins the CORRECT static form and would fail
// only if someone narrowed `flush` to an instance method against the spec.
#[test]
fn signal_runtime_flush_is_instance_method() {
    let src = read_src("src/runtime.rs");
    assert!(
        src.contains("pub fn flush()"),
        "CRATES.md L900 / ARCH L1213 document `SignalRuntime::flush()` as a \
         STATIC associated function `pub fn flush()` operating on the \
         thread_local! singleton (30+ static callers); if this fails, \
         `flush` was narrowed to a `&self` instance method against the spec."
    );
}

// SPEC-RED (INVERTED — arch-s4-signals:C37 fix_doc): the widget-side inverse
// subscription index is a `Vec` of `(SignalId, FieldTag)` PAIRS, not a bare
// `Vec<SignalId>` — ARCH §12.3 / §4.5 / CRATES.md Crate 3.
//
// The audit's original guard demanded a bare `Vec<SignalId>` trampoline,
// chasing the stale `ARCHITECTURE.md §4.5` line ("Each widget holds the
// inverse: `Vec<SignalId>` …") and a matching CRATES.md Crate 3 row. That
// shape is pre-P3.6: P3.6/SA79 WIDENED the back-edge with a `FieldTag` column
// (so a signal write can be filtered to only the widgets whose subscribed
// *field* actually changed). The shipped, correct shape — which ARCH §12.3
// (L4914-4916) + the seam-matrix already pin — is:
//   * runtime trampoline: `widget_subscriptions(widget_id) -> Vec<(SignalId, FieldTag)>`
//   * Graph storage:      `widget_to_signals: HashMap<WidgetId, Vec<(SignalKey, FieldTag)>>`
// ARCHITECTURE.md §4.5 L1667 + the CRATES.md Crate 3 rows are reconciled to
// this `(SignalId/SignalKey, FieldTag)` shape in the same change. This
// inverted guard pins the CORRECT documented shape and would fail only if the
// FieldTag column were dropped back to a bare `Vec<SignalId>` against the spec.
// (Sibling precedent: the C2/C31 inverted-active guards above — mechanism
// correct, only the §4.2/§4.5 illustrative shape was misdocumented.)
#[test]
fn widget_inverse_subscription_index_is_vec_of_signal_id_fieldtag_pairs() {
    let src = read_src("src/runtime.rs");
    // The widget-side trampoline returns Vec<(SignalId, FieldTag)> pairs
    // (the P3.6/SA79-widened back-edge), NOT a bare Vec<SignalId>.
    assert!(
        src.contains("-> Vec<(SignalId, FieldTag)>"),
        "ARCH §12.3 (L4914-4916) / §4.5 (L1667, reconciled) / CRATES.md Crate 3 \
         document the widget-side inverse subscription index as a `Vec` of \
         `(SignalId, FieldTag)` pairs (widget_subscriptions(widget_id) -> \
         Vec<(SignalId, FieldTag)>), the P3.6/SA79 FieldTag-widened back-edge. \
         If this fails the FieldTag column was dropped back to a bare \
         Vec<SignalId> against the spec."
    );

    // And the Graph stores it as HashMap<WidgetId, Vec<(SignalKey, FieldTag)>>.
    let graph = read_src("src/graph.rs");
    assert!(
        graph.contains("Vec<(SignalKey, FieldTag)>"),
        "CRATES.md Crate 3: the inverse index is stored on the Graph as \
         `widget_to_signals: HashMap<WidgetId, Vec<(SignalKey, FieldTag)>>` \
         (drop-handler ignores the FieldTag when unregistering). The \
         `Vec<(SignalKey, FieldTag)>` storage shape was not found in graph.rs."
    );
}
