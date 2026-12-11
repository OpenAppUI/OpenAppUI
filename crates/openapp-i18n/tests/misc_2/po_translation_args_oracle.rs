//! PROPERTY-ORACLE — `TranslationArgs` is an insertion-order-preserving,
//! overwrite-in-place name→value map whose numeric `set_number` carries each
//! width (`i64`/`u64`/`f64`) to the correct internal variant.
//!
//! GOVERNING SPEC: CRATES.md:3160-3166 (FLUENT-FREE builder surface; ordering
//! observable + deterministic) + translator.rs:90-147 (Vec-of-pairs,
//! overwrite-in-place `insert`, `set_str`/`set_number`) + I18N.md:36 (numeric
//! widths flow to the CLDR plural selector).
//!
//! THE OBSERVABLE PROBLEM: `TranslationArgs::iter()` and the `ArgValue` enum are
//! `pub(crate)` (translator.rs:68,145) — a pure `tests/` integration file CANNOT
//! reach them, and this phase FORBIDS editing `src/` to add an inline harness. So
//! the oracle observes the full (name, value, INSERTION-ORDER) state through the
//! ONLY public window that exposes it: the derived `Debug` of `TranslationArgs`,
//! which renders `args: [("<name>", <Variant>(<value>)), …]` in Vec order
//! (empirically confirmed:
//!   TranslationArgs { args: [("name", Str("Ada2")), ("i", I64(-3)), …] }
//! ), PLUS the derived `PartialEq` (order- and variant- and value-sensitive).
//!
//! The reference is an INDEPENDENT `RefArgs` (a `Vec<(String, RefVal)>` ordered
//! map) re-implementing the documented insert/overwrite-in-place semantics from
//! scratch. After EVERY random `set_str`/`set_number`/overwrite op, the live
//! `TranslationArgs`'s Debug string must EXACTLY equal the Debug string the
//! reference renders for its ordered pairs — proving same order, same variant tag
//! (so `u64` reaching `I64` is caught: `U64(7)` ≠ `I64(7)`), same value.
//!
//! Band-aid-immune: the assertion is a full ordered-state string equality against
//! an independently-maintained reference, never a bare bool. The variant TAG in
//! the Debug rendering is the exact thing that pins width-mapping (BUG-HYP-5).
//!
//! This module does NOT touch the openapp-signals runtime, so it does NOT use the
//! `on_main()` serializer.

use openapp_i18n::TranslationArgs;
use proptest::prelude::*;

// ───────────────────────────────────────────────────────────────────────────
// The independent REFERENCE ordered map. Re-implements translator.rs:130-136
// (find-existing → mutate-in-place; else push) from scratch, and renders each
// value with the SAME inner token the derived `ArgValue: Debug` produces, so the
// reference's assembled Debug string can be compared byte-for-byte against the
// live `format!("{:?}", live)`.
// ───────────────────────────────────────────────────────────────────────────
#[derive(Clone)]
enum RefVal {
    Str(String),
    I64(i64),
    U64(u64),
    F64(f64),
}

impl RefVal {
    /// Render exactly as `ArgValue: Debug` does, e.g. `Str("Ada")`, `I64(-3)`,
    /// `U64(7)`, `F64(2.5)`. We delegate the inner value to the std `Debug` impls
    /// (`String`, `i64`, `u64`, `f64`) which is precisely what the derived
    /// `#[derive(Debug)]` on `ArgValue` does for its fields.
    fn debug_token(&self) -> String {
        match self {
            RefVal::Str(s) => format!("Str({s:?})"),
            RefVal::I64(v) => format!("I64({v:?})"),
            RefVal::U64(v) => format!("U64({v:?})"),
            RefVal::F64(v) => format!("F64({v:?})"),
        }
    }
}

#[derive(Clone, Default)]
struct RefArgs {
    pairs: Vec<(String, RefVal)>,
}

impl RefArgs {
    fn new() -> Self {
        RefArgs::default()
    }

    /// Mirror of translator.rs:130-136: overwrite-in-place if the name exists
    /// (position retained), else push at the tail.
    fn insert(&mut self, name: &str, value: RefVal) {
        if let Some(slot) = self.pairs.iter_mut().find(|(n, _)| n == name) {
            slot.1 = value;
        } else {
            self.pairs.push((name.to_owned(), value));
        }
    }

    fn set_str(&mut self, name: &str, value: &str) {
        self.insert(name, RefVal::Str(value.to_owned()));
    }
    fn set_i64(&mut self, name: &str, v: i64) {
        self.insert(name, RefVal::I64(v));
    }
    fn set_u64(&mut self, name: &str, v: u64) {
        self.insert(name, RefVal::U64(v));
    }
    fn set_f64(&mut self, name: &str, v: f64) {
        self.insert(name, RefVal::F64(v));
    }

    /// Assemble the EXACT Debug string the derived `TranslationArgs: Debug`
    /// renders for these ordered pairs:
    ///   TranslationArgs { args: [("name", Str("Ada")), ("i", I64(-3))] }
    fn expected_debug(&self) -> String {
        let inner = self
            .pairs
            .iter()
            .map(|(n, v)| format!("({n:?}, {})", v.debug_token()))
            .collect::<Vec<_>>()
            .join(", ");
        format!("TranslationArgs {{ args: [{inner}] }}")
    }
}

// A small alphabet of names so overwrites are frequent (forces the
// find-existing/mutate-in-place branch, not just append).
const NAMES: &[&str] = &["alpha", "beta", "gamma", "delta"];

/// One random builder op, applied to BOTH the live SUT and the reference.
#[derive(Clone, Debug)]
enum Op {
    Str(usize, String),
    I64(usize, i64),
    U64(usize, u64),
    F64(usize, f64),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let name_idx = 0usize..NAMES.len();
    prop_oneof![
        (name_idx.clone(), ".*").prop_map(|(i, s)| Op::Str(i, s)),
        (name_idx.clone(), any::<i64>()).prop_map(|(i, v)| Op::I64(i, v)),
        (name_idx.clone(), any::<u64>()).prop_map(|(i, v)| Op::U64(i, v)),
        // Exclude NaN from the order/value oracle: f64 PartialEq is NOT used here
        // (we compare Debug strings), but NaN renders identically so it is fine —
        // include the full f64 range INCLUDING NaN/±inf/subnormal to stress the
        // F64 Debug rendering.
        (name_idx, any::<f64>()).prop_map(|(i, v)| Op::F64(i, v)),
    ]
}

fn apply(op: &Op, live: &mut TranslationArgs, refr: &mut RefArgs) {
    let name = |i: usize| NAMES[i];
    match op {
        Op::Str(i, s) => {
            live.set_str(name(*i), s.clone());
            refr.set_str(name(*i), s);
        }
        Op::I64(i, v) => {
            live.set_number(name(*i), *v);
            refr.set_i64(name(*i), *v);
        }
        Op::U64(i, v) => {
            live.set_number(name(*i), *v);
            refr.set_u64(name(*i), *v);
        }
        Op::F64(i, v) => {
            live.set_number(name(*i), *v);
            refr.set_f64(name(*i), *v);
        }
    }
}

proptest! {
    /// COVERS C-TR-11/12/13/14/16/17 + BUG-HYP-5/6/7/10 — after EVERY random op in
    /// a sequence of set_str/set_number/overwrites (cross-type included), the live
    /// `TranslationArgs` Debug string MUST equal the independently-assembled
    /// reference Debug string (same insertion order, same variant tag, same value).
    /// DOC: CRATES.md:3160-3166 + translator.rs:130-136.
    #[test]
    fn live_matches_ordered_reference_after_every_op(ops in prop::collection::vec(op_strategy(), 0..40)) {
        let mut live = TranslationArgs::new();
        let mut refr = RefArgs::new();
        for op in &ops {
            apply(op, &mut live, &mut refr);
            let got = format!("{live:?}");
            let want = refr.expected_debug();
            prop_assert_eq!(
                &got, &want,
                "live TranslationArgs diverged from the ordered reference after applying {:?}",
                op
            );
        }
    }
}

// ── Explicit, non-random unit oracles for the exact bug hypotheses (so a failing
//    one names the precise defect, not just "a sequence diverged"). ────────────

/// BUG-HYP-5 — `set_number` carries each width to the CORRECT variant tag:
/// `i64` → `I64`, `u64` → `U64`, `f64` → `F64`. A copy-paste sending `u64` → `I64`
/// renders `I64(7)` instead of `U64(7)` and fails. DOC: CRATES.md:3162-3164 +
/// translator.rs:174-194.
#[test]
fn set_number_width_to_variant_tag_exact() {
    let mut live = TranslationArgs::new();
    live.set_number("i", -3i64);
    live.set_number("u", 7u64);
    live.set_number("f", 2.5f64);
    assert_eq!(
        format!("{live:?}"),
        r#"TranslationArgs { args: [("i", I64(-3)), ("u", U64(7)), ("f", F64(2.5))] }"#,
        "each numeric width must reach its OWN ArgValue variant (I64/U64/F64)"
    );
}

/// BUG-HYP-5 (boundary widths) — i64::MIN/MAX, u64::MAX (which does NOT fit i64),
/// and f64 special values carry through with the right variant + exact value.
/// u64::MAX rendering as `U64(18446744073709551615)` (not a truncated/negative
/// I64) is the load-bearing assertion that the width is NOT narrowed.
#[test]
fn set_number_boundary_widths_exact() {
    let mut live = TranslationArgs::new();
    live.set_number("imin", i64::MIN);
    live.set_number("imax", i64::MAX);
    live.set_number("umax", u64::MAX);
    live.set_number("zero", 0u64);
    let mut refr = RefArgs::new();
    refr.set_i64("imin", i64::MIN);
    refr.set_i64("imax", i64::MAX);
    refr.set_u64("umax", u64::MAX);
    refr.set_u64("zero", 0u64);
    assert_eq!(format!("{live:?}"), refr.expected_debug());
    // Spell out the u64::MAX rendering so a silent narrowing to I64(-1) is caught.
    assert!(
        format!("{live:?}").contains("U64(18446744073709551615)"),
        "u64::MAX must carry as U64(18446744073709551615), never a narrowed I64"
    );
}

/// BUG-HYP-5 (f64 specials) — NaN / -0.0 / +inf / -inf / subnormal carry as F64
/// with the exact std Debug rendering (the value is preserved through set_number).
#[test]
fn set_number_f64_special_values_preserved() {
    let mut live = TranslationArgs::new();
    live.set_number("nan", f64::NAN);
    live.set_number("negzero", -0.0f64);
    live.set_number("posinf", f64::INFINITY);
    live.set_number("neginf", f64::NEG_INFINITY);
    live.set_number("sub", f64::from_bits(1)); // smallest positive subnormal
    let mut refr = RefArgs::new();
    refr.set_f64("nan", f64::NAN);
    refr.set_f64("negzero", -0.0f64);
    refr.set_f64("posinf", f64::INFINITY);
    refr.set_f64("neginf", f64::NEG_INFINITY);
    refr.set_f64("sub", f64::from_bits(1));
    // Debug renders NaN as "NaN", -0.0 as "-0.0", inf as "inf"/"-inf" — both sides
    // use the same std f64 Debug so they match exactly.
    assert_eq!(format!("{live:?}"), refr.expected_debug());
    let dbg = format!("{live:?}");
    assert!(dbg.contains("F64(NaN)"), "NaN preserved as F64(NaN): {dbg}");
    assert!(
        dbg.contains("F64(-0.0)"),
        "-0.0 preserved (not folded to 0.0): {dbg}"
    );
}

/// BUG-HYP-6 — overwrite keeps POSITION and length: set a, set b, re-set a → a
/// stays at index 0, length stays 2. A push-duplicate or reorder fails.
/// DOC: CRATES.md:3161-3163 + translator.rs:129-136.
#[test]
fn overwrite_in_place_keeps_position_and_length() {
    let mut live = TranslationArgs::new();
    live.set_str("a", "1");
    live.set_str("b", "2");
    live.set_str("a", "1-updated"); // overwrite a (was first)
    assert_eq!(
        format!("{live:?}"),
        r#"TranslationArgs { args: [("a", Str("1-updated")), ("b", Str("2"))] }"#,
        "re-setting 'a' must mutate it IN PLACE at index 0 (no duplicate, no reorder, length stays 2)"
    );
}

/// BUG-HYP-7 — cross-type overwrite-in-place: a name first set via `set_str` then
/// re-set via `set_number` becomes a SINGLE entry with the numeric variant at its
/// original position (insert matches on name only). DOC: translator.rs:130-136.
#[test]
fn cross_type_overwrite_in_place() {
    let mut live = TranslationArgs::new();
    live.set_str("x", "string-first");
    live.set_str("y", "kept");
    live.set_number("x", 1i64); // re-set x with a DIFFERENT type
    assert_eq!(
        format!("{live:?}"),
        r#"TranslationArgs { args: [("x", I64(1)), ("y", Str("kept"))] }"#,
        "a cross-type re-set replaces x IN PLACE at index 0 (single entry, numeric variant)"
    );
    // And the reverse direction (number → string).
    let mut live2 = TranslationArgs::new();
    live2.set_number("n", 9u64);
    live2.set_str("n", "now-a-string");
    assert_eq!(
        format!("{live2:?}"),
        r#"TranslationArgs { args: [("n", Str("now-a-string"))] }"#,
        "number → string cross-type re-set also replaces in place"
    );
}

/// C-TR-11 (determinism precondition) — two builders driven with the IDENTICAL op
/// sequence produce byte-identical Debug renderings (insertion-order is stable, no
/// hashing nondeterminism). Underpins the conformance witness's determinism claim.
#[test]
fn identical_op_sequences_render_byte_identical() {
    let build = || {
        let mut a = TranslationArgs::new();
        a.set_str("alpha", "A");
        a.set_number("beta", 2i64);
        a.set_number("gamma", 3u64);
        a.set_str("alpha", "A-prime"); // overwrite
        a.set_number("beta", 2.5f64); // cross-type overwrite
        a
    };
    let one = format!("{:?}", build());
    let two = format!("{:?}", build());
    assert_eq!(
        one, two,
        "identical op sequences must render byte-identically"
    );
    assert_eq!(
        one,
        r#"TranslationArgs { args: [("alpha", Str("A-prime")), ("beta", F64(2.5)), ("gamma", U64(3))] }"#,
        "and the exact ordered/typed state is as documented"
    );
}
