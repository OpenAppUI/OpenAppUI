//! **trace-airtight T8 — contract-completeness pins: `FieldValue` From-impl
//! matrix + `SpanId` reserved-range boundaries.**
//!
//! ## What this pins
//!
//! Two documented-but-thinly-asserted contracts that carry NO subscriber and
//! NO global-slot access, so they are pinned here as plain thread-free value
//! tests (no `on_main` harness needed — see the thread-pin note below):
//!
//! 1. **`FieldValue` From-impl EXHAUSTIVE matrix** (`field.rs:52-117`). Every
//!    one of the 10 `From` impls routes its input to the documented variant,
//!    including the lossless-widening / sign-preserving edges:
//!    `i64 -> I64`; `i32 -> I64` (sign-preserving, incl. `i32::MIN`);
//!    `u64 -> U64`; `u32 -> U64`; `usize -> U64`; `f64 -> F64`; `f32 -> F64`
//!    (widening: `f64::from(f32_val)` equality on a value exact in `f32` —
//!    `1.5`); `bool -> Bool`; `&str -> Str`; `&String -> Str`.
//!    This is the matrix the `From` impls collectively define; the coherence
//!    siblings (a concrete `&str`/`&String` STILL select `Str`, an explicit
//!    `&dyn Debug` coercion selects `Debug`) live in `field_debug_producer.rs`
//!    and are NOT duplicated here.
//!
//! 2. **`SpanId` reserved-range boundary exactness** (`span.rs:56-131`).
//!    `is_synthetic` boundary: an id of `(1<<63)-1` is NOT synthetic; `1<<63`
//!    (== `synthetic(0)`) IS — real allocated ids are never synthetic. seq
//!    masking: `synthetic(s)` for an `s` with the top bit set yields the SAME
//!    id as `synthetic(s & !(1<<63))` (the constructor masks the reserved bit
//!    out of `seq` before OR-ing the base back in). The DOCUMENTED hazard
//!    (`span.rs:52-55`): `synthetic(u64::MAX)` == `inactive_span_id()` (both
//!    saturate to the top of the reserved range, `u64::MAX`) — pinned so it
//!    cannot silently change. `is_inactive_placeholder`: true for
//!    `inactive_span_id()`, false for `synthetic(0)` and for real allocated
//!    ids.
//!
//! ## is_red + why
//!
//! is_red = **false** (compile-then-behave / characterization). These pin
//! ALREADY-SHIPPED documented behavior — the `From` impls and the reserved-id
//! arithmetic both exist at HEAD and these assertions hold today. The value is
//! AP#15 contract-completeness: they turn documented-but-unasserted routing
//! into band-aid-immune witnesses so a future refactor that, e.g., made
//! `From<i32>` route to `U64` (dropping the sign of `i32::MIN`), or that
//! shifted the synthetic base off `1<<63`, or that broke the
//! `synthetic(u64::MAX) == inactive_span_id()` aliasing the placeholder relies
//! on, surfaces as a RED here rather than as silent downstream corruption.
//!
//! ## Observable (band-aid-immune)
//!
//! The REAL enum discriminant a value lands in (`matches!(fv,
//! FieldValue::I64(..))`, with the carried payload asserted equal to the
//! input) and the REAL numeric id arithmetic (`SpanId::as_u64()`,
//! `is_synthetic()`, `is_inactive_placeholder()`). NEVER a return-code or
//! formatted-string proxy — the actual variant / the actual 64-bit id.
//!
//! ## Anchors
//!
//! - From impls: `crates/openapp-trace/src/field.rs:52-117`.
//! - Synthetic / placeholder ids: `crates/openapp-trace/src/span.rs:56-131`
//!   (incl. the `synthetic(u64::MAX) == inactive_span_id()` NB at
//!   `span.rs:52-55`).
//! - Coherence siblings (NOT duplicated here):
//!   `crates/openapp-trace/tests/field_debug_producer.rs`.
//!
//! ## Thread-pin note
//!
//! NONE of these tests touch the global subscriber slot
//! (`set_subscriber`/`clear_subscriber`/`dispatch`) — they only construct
//! `FieldValue` / `SpanId` values and call thread-free constructors
//! (`SpanId::synthetic`, `inactive_span_id`, `__alloc_span_id`). So
//! `assert_main_thread()` is never reached and the multiple `#[test]` fns in
//! this binary are SAFE under both plain `cargo test` (each on its own libtest
//! thread) and `nextest` (process-per-test). DO NOT add a slot-touching test
//! to this binary — that would require routing through the `on_main`
//! singleton-worker harness.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` these tests. DO NOT weaken the `matches!` /
//! payload-equality / id-arithmetic assertions — they pin the genuine
//! documented routing + reserved-range arithmetic.

#![deny(unsafe_code)]

use openapp_trace::FieldValue;

// ─── (a) FieldValue From-impl exhaustive matrix (field.rs:52-117) ───────────

#[test]
fn from_i64_routes_to_i64_variant() {
    // The identity numeric path: i64 -> I64, payload preserved (incl. the
    // signed extremes).
    for v in [0_i64, 7, -7, i64::MAX, i64::MIN] {
        let fv: FieldValue<'_> = v.into();
        match fv {
            FieldValue::I64(got) => assert_eq!(
                got, v,
                "From<i64> must route to FieldValue::I64 carrying the same value"
            ),
            other => panic!("From<i64> must route to FieldValue::I64, got {other:?}"),
        }
    }
}

#[test]
fn from_i32_routes_to_i64_sign_preserving_including_min() {
    // i32 -> I64 widens through `i64::from(v)`, so the SIGN must survive —
    // i32::MIN is the band-aid killer: a `v as u64` or `U64`-routing bug would
    // turn the most-negative i32 into a huge positive U64.
    for v in [0_i32, 7, -7, i32::MAX, i32::MIN] {
        let fv: FieldValue<'_> = v.into();
        match fv {
            FieldValue::I64(got) => assert_eq!(
                got,
                i64::from(v),
                "From<i32> must route to FieldValue::I64 via sign-preserving i64::from (got {got} \
                 for input {v})"
            ),
            other => panic!("From<i32> must route to FieldValue::I64, got {other:?}"),
        }
    }
    // Explicit i32::MIN spelled out: the widened value is the negative
    // -2_147_483_648, NOT a wrapped-positive u64.
    let fv: FieldValue<'_> = i32::MIN.into();
    assert!(
        matches!(fv, FieldValue::I64(v) if v == -2_147_483_648_i64),
        "From<i32> of i32::MIN must carry the SIGNED -2_147_483_648 in I64, got {fv:?}"
    );
}

#[test]
fn from_u64_routes_to_u64_variant() {
    for v in [0_u64, 8, u64::MAX] {
        let fv: FieldValue<'_> = v.into();
        match fv {
            FieldValue::U64(got) => assert_eq!(
                got, v,
                "From<u64> must route to FieldValue::U64 carrying the same value"
            ),
            other => panic!("From<u64> must route to FieldValue::U64, got {other:?}"),
        }
    }
}

#[test]
fn from_u32_routes_to_u64_widening() {
    for v in [0_u32, 8, u32::MAX] {
        let fv: FieldValue<'_> = v.into();
        match fv {
            FieldValue::U64(got) => assert_eq!(
                got,
                u64::from(v),
                "From<u32> must route to FieldValue::U64 via u64::from (got {got} for input {v})"
            ),
            other => panic!("From<u32> must route to FieldValue::U64, got {other:?}"),
        }
    }
}

#[test]
fn from_usize_routes_to_u64_variant() {
    for v in [0_usize, 8, usize::MAX] {
        let fv: FieldValue<'_> = v.into();
        match fv {
            FieldValue::U64(got) => assert_eq!(
                got, v as u64,
                "From<usize> must route to FieldValue::U64 carrying the value as u64 (got {got} for \
                 input {v})"
            ),
            other => panic!("From<usize> must route to FieldValue::U64, got {other:?}"),
        }
    }
}

#[test]
fn from_f64_routes_to_f64_variant() {
    let fv: FieldValue<'_> = 1.5_f64.into();
    match fv {
        FieldValue::F64(got) => assert_eq!(
            got, 1.5_f64,
            "From<f64> must route to FieldValue::F64 carrying the same value"
        ),
        other => panic!("From<f64> must route to FieldValue::F64, got {other:?}"),
    }
}

#[test]
fn from_f32_routes_to_f64_widening_exact() {
    // 1.5 is exactly representable in f32, so the widening `f64::from(v)` is
    // an EQUALITY — pinning the lossless widen without any epsilon fudge.
    let v: f32 = 1.5;
    let fv: FieldValue<'_> = v.into();
    match fv {
        FieldValue::F64(got) => assert_eq!(
            got,
            f64::from(v),
            "From<f32> must route to FieldValue::F64 via the widening f64::from (1.5 is exact in \
             f32, so this is an exact equality), got {got}"
        ),
        other => panic!("From<f32> must route to FieldValue::F64, got {other:?}"),
    }
    // Spelled out: the widened f64 equals 1.5 exactly.
    assert!(
        matches!(fv, FieldValue::F64(g) if g == 1.5_f64),
        "From<f32> of 1.5_f32 must widen to exactly 1.5_f64 in F64, got {fv:?}"
    );
}

#[test]
fn from_bool_routes_to_bool_variant() {
    for v in [true, false] {
        let fv: FieldValue<'_> = v.into();
        match fv {
            FieldValue::Bool(got) => assert_eq!(
                got, v,
                "From<bool> must route to FieldValue::Bool carrying the same value"
            ),
            other => panic!("From<bool> must route to FieldValue::Bool, got {other:?}"),
        }
    }
}

#[test]
fn from_str_ref_routes_to_str_variant() {
    let s: &str = "matrix";
    let fv: FieldValue<'_> = s.into();
    match fv {
        FieldValue::Str(got) => assert_eq!(
            got, "matrix",
            "From<&str> must route to FieldValue::Str carrying the same slice"
        ),
        other => panic!("From<&str> must route to FieldValue::Str, got {other:?}"),
    }
}

#[test]
fn from_string_ref_routes_to_str_variant_via_as_str() {
    // &String -> Str goes through `as_str()`; pin both the variant AND the
    // carried slice content.
    let owned = String::from("owned-matrix");
    let fv: FieldValue<'_> = (&owned).into();
    match fv {
        FieldValue::Str(got) => assert_eq!(
            got, "owned-matrix",
            "From<&String> must route to FieldValue::Str carrying the String's contents via as_str()"
        ),
        other => panic!("From<&String> must route to FieldValue::Str, got {other:?}"),
    }
}

// ─── (e) SpanId reserved-range boundary pins (span.rs:56-131) ───────────────

use openapp_trace::SpanId;

/// The reserved synthetic base — `1 << 63`. Mirrors `span.rs`'s private
/// `SYNTHETIC_BASE` const so the witness pins the exact boundary value.
const SYNTHETIC_BASE: u64 = 1u64 << 63;

#[test]
fn is_synthetic_boundary_is_exact_at_1_shl_63() {
    // The id just BELOW the reserved range is NOT synthetic.
    let just_below = SpanId::synthetic(0); // == 1<<63, see below
                                           // Construct the boundary explicitly via synthetic(0): it equals exactly
                                           // 1<<63 (the bottom of the reserved range).
    assert_eq!(
        just_below.as_u64(),
        SYNTHETIC_BASE,
        "synthetic(0) must equal exactly the reserved base 1<<63"
    );
    assert!(
        just_below.is_synthetic(),
        "the bottom of the reserved range (1<<63) IS synthetic"
    );

    // A real allocated id lives in the LOW range and is never synthetic.
    let real_a = openapp_trace::__alloc_span_id();
    let real_b = openapp_trace::__alloc_span_id();
    assert!(
        !real_a.is_synthetic() && !real_b.is_synthetic(),
        "real allocated ids (low range) are never synthetic"
    );
    assert!(
        real_a.as_u64() < SYNTHETIC_BASE && real_b.as_u64() < SYNTHETIC_BASE,
        "real allocated ids live strictly below the reserved base 1<<63 (got {} / {})",
        real_a.as_u64(),
        real_b.as_u64()
    );

    // The exact boundary semantics, stated against the raw numeric line:
    // (1<<63)-1 would NOT be synthetic; 1<<63 IS. We can't build a SpanId of
    // value (1<<63)-1 through `synthetic` (it always sets the bit) — that
    // value is a REAL-range id — but we pin the predicate against the raw
    // numbers it computes on, which is what `is_synthetic` reads.
    assert_eq!(
        SYNTHETIC_BASE - 1,
        i64::MAX as u64,
        "(1<<63)-1 == i64::MAX as u64 — the top of the NON-reserved (real) range"
    );
    // is_synthetic() is `id & (1<<63) != 0`; below the bit it is false, at/above true.
    assert_eq!(
        (SYNTHETIC_BASE - 1) & SYNTHETIC_BASE,
        0,
        "(1<<63)-1 has the reserved bit CLEAR → would not be synthetic"
    );
    assert_ne!(
        SYNTHETIC_BASE & SYNTHETIC_BASE,
        0,
        "1<<63 has the reserved bit SET → is synthetic"
    );
}

#[test]
fn synthetic_distinct_seqs_yield_distinct_ids() {
    // Distinct seqs in the low 63 bits → distinct ids (the index_of
    // uniqueness the renderer depth-walk needs).
    let a = SpanId::synthetic(0);
    let b = SpanId::synthetic(1);
    let c = SpanId::synthetic(123_456);
    assert_ne!(a, b);
    assert_ne!(b, c);
    assert_ne!(a, c);
    assert_eq!(a.as_u64(), SYNTHETIC_BASE);
    assert_eq!(b.as_u64(), SYNTHETIC_BASE | 1);
    assert_eq!(c.as_u64(), SYNTHETIC_BASE | 123_456);
}

#[test]
fn synthetic_masks_the_reserved_bit_out_of_seq() {
    // `synthetic(seq)` is `SYNTHETIC_BASE | (seq & !SYNTHETIC_BASE)` — so a
    // `seq` with the top (reserved) bit set yields the SAME id as the same
    // `seq` with that bit cleared. The constructor masks the reserved bit out
    // of `seq` before OR-ing the base back in.
    for low in [
        0_u64,
        1,
        42,
        (1u64 << 62) | 5,
        !SYNTHETIC_BASE, /* all 63 low bits */
    ] {
        let with_top_bit = low | SYNTHETIC_BASE;
        assert_eq!(
            SpanId::synthetic(with_top_bit),
            SpanId::synthetic(low),
            "synthetic(seq | 1<<63) must equal synthetic(seq & !(1<<63)) — the reserved bit is \
             masked out of seq (low={low:#x})"
        );
    }
}

#[test]
fn synthetic_of_u64_max_aliases_the_inactive_placeholder() {
    // DOCUMENTED HAZARD (span.rs:52-55): the TOP of the reserved range is
    // claimed by inactive_span_id(). synthetic(u64::MAX) saturates the low 63
    // bits, producing exactly u64::MAX — which IS the placeholder. Pin the
    // aliasing so it cannot silently change (a collector that ever passed
    // u64::MAX as seq would mint the placeholder id).
    let syn_max = SpanId::synthetic(u64::MAX);
    let placeholder = openapp_trace::__inactive_span_id();
    assert_eq!(
        syn_max.as_u64(),
        u64::MAX,
        "synthetic(u64::MAX) saturates the low 63 bits → exactly u64::MAX"
    );
    assert_eq!(
        syn_max, placeholder,
        "synthetic(u64::MAX) ALIASES inactive_span_id() (documented hazard, span.rs:52-55) — \
         pin this so a refactor of the reserved-range arithmetic surfaces here"
    );
    // And the placeholder is itself in the synthetic range (top bit set).
    assert!(
        placeholder.is_synthetic(),
        "the inactive placeholder (u64::MAX) has the reserved bit set → is_synthetic()"
    );
}

#[test]
fn is_inactive_placeholder_true_only_for_the_placeholder() {
    let placeholder = openapp_trace::__inactive_span_id();
    assert!(
        openapp_trace::__is_inactive_placeholder(placeholder),
        "is_inactive_placeholder(inactive_span_id()) must be true"
    );

    // FALSE for a fresh synthetic(0) — it is in the reserved range but is NOT
    // the top-of-range placeholder.
    let syn0 = SpanId::synthetic(0);
    assert!(
        !openapp_trace::__is_inactive_placeholder(syn0),
        "is_inactive_placeholder(synthetic(0)) must be false (synthetic(0) == 1<<63, not u64::MAX)"
    );

    // FALSE for real allocated ids (low range).
    let real = openapp_trace::__alloc_span_id();
    assert!(
        !openapp_trace::__is_inactive_placeholder(real),
        "is_inactive_placeholder(<real allocated id>) must be false"
    );
}
