//! **P5.0.4 Witness 1 — `From<&'a dyn fmt::Debug>` producer path into `FieldValue::Debug`.**
//!
//! ## What this seam-witness pins
//!
//! The ONLY producer path into `FieldValue::Debug` is the
//! `impl<'a> From<&'a dyn fmt::Debug> for FieldValue<'a>` impl, reached by an
//! EXPLICIT `&dyn fmt::Debug` coercion at the emit site. This witness pins the
//! REAL enum discriminant a value lands in:
//!
//! 1. an explicit `&dyn fmt::Debug` coercion routes into `FieldValue::Debug`;
//! 2. a concrete `&str` STILL selects `From<&'a str>` → `FieldValue::Str`;
//! 3. a concrete `&String` STILL selects `From<&'a String>` → `FieldValue::Str`.
//!
//! Items (2)+(3) are the coherence + redaction-coupling invariant
//! (ARCH §15:5865-5874): string payloads MUST stay `Str` so the redactor does
//! not content-scan them; only structured non-string payloads route through
//! `Debug` (which IS subject to `debug_rendering_looks_sensitive()` rewriting).
//! A blanket `From<&T: Debug>` would swallow `&str`/`&String` into `Debug`,
//! breaking BOTH coherence (overlap with `From<&str>`/`From<&String>`) and the
//! redaction coupling — which is why this card adds a NON-blanket impl over the
//! distinct concrete type `&'a dyn fmt::Debug`.
//!
//! ## is_red
//!
//! **is_red = false** (compile-then-behave seam). The `From<&'a dyn fmt::Debug>`
//! impl was ABSENT at `field.rs:101` before P5.0.4, so the coercion line below
//! did not compile against the prior crate. That is an API-addition gap that
//! manifests only as a compile error — per the task greenfield rule `is_red` is
//! false and the gate is compile-then-behave: once Edit (A) lands, the file
//! compiles AND every `matches!` assertion holds.
//!
//! ## Observable (band-aid-immune)
//!
//! The REAL `FieldValue` enum discriminant the value lands in — `matches!(fv,
//! FieldValue::Debug(_))` / `matches!(fv, FieldValue::Str(_))`. NEVER a return
//! code, a trace event, or a formatted-string proxy: the actual variant the
//! `From` impl routes the value into.
//!
//! ## Anchors
//!
//! - Spec: `docs/ARCHITECTURE.md` §15:5757-5773 (producer-path mandate) +
//!   §15:5865-5874 (redaction coupling: `Str` must stay `Str`).
//! - Gap (pre-card): `crates/openapp-trace/src/field.rs:101` (impl absent).
//! - Registry: `docs/build/phase5.0/INDEX.md` (card P5.0.4).
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` this test. DO NOT edit the `matches!` assertion lines to
//! make it pass — they assert the genuine spec-mandated enum discriminant.

use std::cell::Cell;
use std::fmt;

use openapp_trace::FieldValue;

/// A non-string `Debug` payload — stands in for the structured `panic_any(T)`
/// payloads E3 routes through the `From<&dyn fmt::Debug>` producer path. Its
/// `Debug` rendering is observable so the gate's "Debug renders" arm is real.
#[derive(Debug)]
#[allow(dead_code)] // fields are read via the derived Debug render asserted below
struct Payload {
    code: u32,
    label: &'static str,
}

#[test]
fn explicit_dyn_debug_coercion_routes_into_debug_variant() {
    let p = Payload {
        code: 7,
        label: "boom",
    };

    // The deliberate `&dyn fmt::Debug` coercion at the (simulated) emit site.
    // A concrete `&Payload` would select NO `From` impl (Payload is not one of
    // the numeric/str/String forms); ONLY this explicit coercion reaches the
    // new producer impl.
    let d: &dyn fmt::Debug = &p;
    let fv: FieldValue<'_> = d.into();

    // OBSERVABLE: the real enum discriminant. The coercion landed in `Debug`.
    assert!(
        matches!(fv, FieldValue::Debug(_)),
        "an explicit &dyn fmt::Debug coercion MUST route into FieldValue::Debug \
         (the only producer path, ARCH §15:5757-5773); got {fv:?}"
    );

    // The captured value renders via the `Debug` payload — confirms the
    // variant carries the live trait object, not a swallowed placeholder.
    if let FieldValue::Debug(v) = fv {
        let rendered = format!("{v:?}");
        assert!(
            rendered.contains("Payload") && rendered.contains("boom"),
            "FieldValue::Debug must carry the live &dyn Debug whose render \
             reflects the payload; got {rendered:?}"
        );
    }
}

#[test]
fn dyn_debug_coercion_of_a_cell_lands_in_debug() {
    // A second, distinct `&dyn Debug` shape (a Cell<u32>) — a non-string type
    // with its own Debug impl — to show the producer path is general and not
    // keyed to one struct.
    let c: Cell<u32> = Cell::new(42);
    let d: &dyn fmt::Debug = &c;
    let fv: FieldValue<'_> = d.into();

    assert!(
        matches!(fv, FieldValue::Debug(_)),
        "a &dyn fmt::Debug coercion of Cell<u32> MUST land in FieldValue::Debug; got {fv:?}"
    );
}

#[test]
fn concrete_str_still_selects_str_not_debug() {
    // COHERENCE SIBLING: a concrete `&str` must STILL select `From<&'a str>`
    // → `FieldValue::Str`, NOT the new `Debug` producer. (A blanket
    // `From<&T: Debug>` would have swallowed this into `Debug` — a gate
    // failure and a redaction-coupling break.)
    let s: &str = "hi";
    let fv: FieldValue<'_> = s.into();

    assert!(
        matches!(fv, FieldValue::Str("hi")),
        "a concrete &str MUST still select FieldValue::Str (redaction coupling, \
         ARCH §15:5865-5874 — string payloads stay Str); got {fv:?}"
    );
}

#[test]
fn concrete_string_ref_still_selects_str_not_debug() {
    // COHERENCE SIBLING: a concrete `&String` must STILL select
    // `From<&'a String>` → `FieldValue::Str` (via `as_str()`), NOT the new
    // `Debug` producer.
    let owned = String::from("hi");
    let fv: FieldValue<'_> = (&owned).into();

    assert!(
        matches!(fv, FieldValue::Str(_)),
        "a concrete &String MUST still select FieldValue::Str (redaction coupling, \
         ARCH §15:5865-5874); got {fv:?}"
    );
    // Pin the carried slice content too — the &String path goes through
    // `.as_str()`, so the Str must carry "hi".
    if let FieldValue::Str(carried) = fv {
        assert_eq!(
            carried, "hi",
            "the &String → Str path must carry the string's contents via as_str()"
        );
    }
}
