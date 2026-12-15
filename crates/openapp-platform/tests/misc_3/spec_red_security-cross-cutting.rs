//! Architecture-**conformance** guards for the `security-cross-cutting`
//! audit chunk. Each test pins a SECURITY.md §4.1 / §2.2 invariant that is
//! NOW SHIPPED in `crates/openapp-platform/src/ime.rs` and asserts the code
//! still carries the spec'd shape. These were originally HARD-RED spec guards
//! (finding C53, status=`missing`); the architect ruled IMPLEMENT on
//! 2026-06-03, the 1 MB IME composition cap + char-boundary truncation +
//! `UiEvent::ImeCompositionTruncated` event landed, and these guards are now
//! GREEN conformance guards — they catch a regression that *removes* the
//! shipped bound, not a missing feature. See `docs/architectural_debt.md`
//! Entry 22 (Closed) + `docs/build/PHASE2_GAP_RESOLUTION.md` security:C53.
//!
//! Mechanism note: the cap / truncation / event live INSIDE `ime.rs` private
//! function bodies and the `UiEvent::ImeCompositionTruncated` constructor, not
//! on a re-exported public API this crate can name from a black-box test, so
//! these are SOURCE-PRESENCE guards: they read the owning source file via
//! `CARGO_MANIFEST_DIR` and assert the shipped symbols are present. The
//! behavioral guards in `ime_composition_cap_c53.rs` drive the real
//! `ImeStateMachine::on_preedit` and assert the stored/truncated state +
//! surfaced event; the end-to-end runtime-dispatch witness lives in
//! `crates/openapp-widget/tests/misc_6/c53_ime_truncation_event_surfaced.rs`. The
//! source-presence guards here pin the *named shape* so a refactor that drops
//! the constant or the truncation helper is caught even if a behavioral test
//! is accidentally weakened.

/// Read `crates/openapp-platform/src/ime.rs` (the IME composition state
/// machine — the owning source for the §4.1 "IME composition string" cap).
/// `CARGO_MANIFEST_DIR` is this crate's root (`crates/openapp-platform`), so
/// the path is just `src/ime.rs`.
fn ime_source() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ime.rs"))
        .expect("crates/openapp-platform/src/ime.rs must be readable")
}

// CONFORMANCE: IME composition 1 MB breach surfaces `UiEvent::ImeCompositionTruncated` — SECURITY.md §4.1 (line 179) + §2.2 Boundary 1 (line 98)
//
// docs/SECURITY.md §4.1 "Bounded inputs" table (post-C53 reconciliation):
//   | IME composition string | 1 MB | Truncate to nearest UTF-8 char boundary ≤ cap …, log warning, fire `UiEvent::ImeCompositionTruncated` event |
// docs/SECURITY.md §2.2 Boundary 1:
//   "...bound IME composition string length (1 MB hard cap, truncate-with-warning per §4.1 …
//    surface `UiEvent::ImeCompositionTruncated`, never an error return)."
//
// The IME state machine in `ime.rs` owns the preedit composition string
// (`on_preedit` builds `ImeState::Composing { preedit_text }`), so the breach
// event is constructed here. The SHIPPED surface is the
// `UiEvent::ImeCompositionTruncated` variant (flat `UiEvent` enum, NOT an
// `IME::`-namespaced event) drained via `take_truncation_event`. This guard
// pins both the event-variant name AND the drain method so a refactor that
// renames or removes either is caught.
#[test]
fn ime_composition_overflow_fires_composition_truncated_event() {
    let src = ime_source();
    // Pin the exact shipped event-variant name (flat `UiEvent` enum), not a
    // bare `CompositionTruncated` substring that an `IME::`-namespaced or
    // commented-out mention could false-green.
    assert!(
        src.contains("UiEvent::ImeCompositionTruncated"),
        "SECURITY.md §4.1 (reconciled by C53) requires the IME composition-\
         string 1 MB breach to surface a `UiEvent::ImeCompositionTruncated` \
         event (flat UiEvent enum). crates/openapp-platform/src/ime.rs must \
         construct that variant; it is absent — a regression dropped the \
         shipped C53 event surface."
    );
    // Pin the drain method the runtime calls to surface the event into the
    // dispatch pipeline (the event-delivery half — Cluster A).
    assert!(
        src.contains("fn take_truncation_event"),
        "the C53 event-delivery half requires `take_truncation_event` so the \
         runtime can drain the pending `UiEvent::ImeCompositionTruncated` and \
         re-inject it into the dispatch pipeline; ime.rs no longer defines it."
    );
}

// CONFORMANCE: IME composition string is bounded at a 1 MB hard cap with char-boundary truncation — SECURITY.md §4.1 (line 179) + §2.2 Boundary 1 (line 98)
//
// The same §4.1 row mandates a 1 MB hard cap and a "Truncate to nearest UTF-8
// char boundary ≤ cap" breach action. The SHIPPED surface is the
// `MAX_IME_COMPOSITION_BYTES = 1_048_576` constant + the
// `char_boundary_truncate_len` helper `on_preedit` calls on breach. This guard
// pins the canonical 1 MiB constant (by name AND literal) and the truncation
// helper so a refactor that drops either is caught — it does NOT merely grep
// for a bare `truncate` substring (which a doc-comment could false-green).
#[test]
fn ime_composition_string_has_1mb_hard_cap_and_truncates() {
    let src = ime_source();

    // Pin the named constant, not just the literal — the literal alone could
    // appear in an unrelated context; the named constant is the load-bearing
    // public cap (`MAX_IME_COMPOSITION_BYTES`).
    assert!(
        src.contains("MAX_IME_COMPOSITION_BYTES"),
        "SECURITY.md §4.1 / §2.2 Boundary 1 require a 1 MB hard cap on the IME \
         composition string; the shipped C53 constant \
         `MAX_IME_COMPOSITION_BYTES` is absent from \
         crates/openapp-platform/src/ime.rs."
    );
    assert!(
        src.contains("1_048_576"),
        "the C53 cap must be exactly 1 MiB (1_048_576 bytes); the literal is \
         absent from crates/openapp-platform/src/ime.rs (a regression changed \
         or removed the canonical SECURITY.md §4.1 value)."
    );

    // Pin the char-boundary truncation helper the breach path calls — this is
    // the "truncate to nearest UTF-8 char boundary ≤ cap, never split a
    // codepoint" action, not a bare `truncate` substring.
    assert!(
        src.contains("char_boundary_truncate_len"),
        "SECURITY.md §4.1 specifies the breach action as char-boundary \
         truncation for the IME composition string; the shipped \
         `char_boundary_truncate_len` helper is absent from \
         crates/openapp-platform/src/ime.rs."
    );
}
