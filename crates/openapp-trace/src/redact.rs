//! Trace-pipeline secret redaction — Subscriber-boundary key-name
//! allowlist applied at the borrow → owned conversion.
//!
//! # Binding contract (P4.SECURITY1)
//!
//! 1. Redaction lives at the Subscriber boundary. [`RedactedFieldValue`]
//!    captures through [`redact_owned_value`] before the ring retains a record,
//!    or the Chrome JSON sink serializes or forwards it. Every downstream
//!    consumer sees that redacted view.
//!
//! 2. Key-name allowlist is canonical: [`SENSITIVE_KEYS`] enumerates
//!    deny-listed key names. Match is case-insensitive via
//!    [`is_sensitive_key`].
//!
//! 3. Both leaking variants ([`crate::OwnedFieldValue::Debug`]
//!    and [`crate::OwnedFieldValue::Str`]) get redacted; the
//!    rules differ per the threat-model split below. The field
//!    STAYS PRESENT (not dropped) so structural invariants
//!    downstream don't break; only its value is replaced.
//!
//!    - **`OwnedFieldValue::Debug(_)` whose RENDERING contains a
//!      sensitive-key colon-substring** (e.g., `password:`,
//!      `token=`) — redacted regardless of key name. Rationale:
//!      the `Debug` variant is rendered via
//!      `format!("{:?}", v)` over arbitrary user types whose
//!      `Debug` impl is by convention opaque and unstable. A user
//!      type like `SecretCreds { password: "..." }` leaks its
//!      inner secret verbatim even when emitted under a
//!      non-sensitive key like `auth_attempt`. The
//!      [`debug_rendering_looks_sensitive`] matcher catches this
//!      shape conservatively (colon-suffixed substring match
//!      against [`SENSITIVE_KEYS`]) so a Debug-rendered secret is
//!      redacted while ordinary Debug round-trips (pinned by
//!      `debug_field_survives_ring_insert`
//!      for plain tuples like `(1, 2, 3)`) are preserved.
//!
//!    - **`OwnedFieldValue::Str(_)`** — redacted ONLY when the key
//!      matches [`SENSITIVE_KEYS`]. Rationale: the user explicitly
//!      chose to surface a `&str` value; assuming the developer
//!      knows the contents (not opaque like Debug), key-name
//!      allowlist is the right granularity: a `password`-keyed
//!      `Str` field is caught by the allowlist.
//!
//!    - **Marker shape:** redacted values under a SENSITIVE key
//!      become `Str(REDACTION_EMPTY)` = `Str("")` (empty string);
//!      redacted `Debug` values under a NON-SENSITIVE key become
//!      `Str(REDACTION_MARKER)` = `Str("<redacted>")`. The
//!      empty-string sentinel under a sensitive key is dictated by
//!      the redaction contract (a
//!      password-keyed field with non-empty value is treated as a
//!      leak).
//!
//! 4. Numeric (`I64`, `U64`, `F64`) and `Bool` variants pass through
//!    unredacted — value-shape pattern matching (regex on the
//!    rendered numeric form) is not done. A field with
//!    key `"password"` and value `OwnedFieldValue::U64(3)` is NOT
//!    redacted by this layer; documented as a known gap.
//!
//! 5. No panic surface introduced — redaction is a single allocation
//!    (`REDACTION_MARKER.into()`) on the redaction branch + zero
//!    allocations on the pass-through branch. The build-then-push
//!    panic-atomicity invariant is preserved.

use crate::OwnedFieldValue;

/// Case-insensitive deny-list of field key names whose values are
/// redacted at Subscriber ingestion.
///
/// NOT exhaustive — a defensive minimum of 11
/// entries
/// (`password`, `passwd`, `token`, `secret`, `api_key`, `apikey`,
/// `auth`, `credential`, `credentials`, `private_key`, `privatekey`).
/// The list may grow on a defensible threat-model rationale;
/// it must not shrink.
///
/// Stored lowercase. The [`is_sensitive_key`] matcher
/// case-folds the input via `eq_ignore_ascii_case` so callers may pass
/// any case shape.
pub(crate) const SENSITIVE_KEYS: &[&str] = &[
    "password",
    "passwd",
    "token",
    "secret",
    "api_key",
    "apikey",
    "auth",
    "credential",
    "credentials",
    "private_key",
    "privatekey",
];

/// Canonical opaque marker replacing a redacted `Debug` value under
/// a NON-sensitive key. The Debug rendering itself is structurally
/// opaque (may carry arbitrary inner secret material) so it's
/// replaced regardless of key name — but the key was non-sensitive
/// so the marker is informative (`<redacted>`) rather than empty.
///
/// **Under a SENSITIVE key**, the redacted value is the EMPTY string
/// ([`REDACTION_EMPTY`]) rather than this marker. The split exists
/// because a `password`-keyed field must carry an empty value (not
/// `<redacted>` content).
pub(crate) const REDACTION_MARKER: &str = "<redacted>";

/// Empty-string sentinel for redacted values under a SENSITIVE key.
/// By the redaction contract, a field whose
/// key is in [`SENSITIVE_KEYS`] must have an empty `Str` value (not
/// a `<redacted>` marker). The field STAYS PRESENT (not dropped) so
/// downstream structural iteration is unchanged; the value is
/// `Str("")`.
pub(crate) const REDACTION_EMPTY: &str = "";

/// True iff `key` matches any entry in [`SENSITIVE_KEYS`] under
/// case-insensitive ASCII comparison.
///
/// Linear scan over the 11-entry slice — `O(N_keys)` per field, with
/// `SENSITIVE_KEYS.len() ≤ 16` perf is irrelevant. No `phf` crate is
/// in the dependency tree; a `phf` set would give
/// `O(1)` lookup if one is ever added.
///
/// Strict equality after case-folding — `Pass-Word` (hyphenated
/// variant) does NOT match `password`. Hyphenation / mixed-separator
/// variants are not matched (documented in impl doc); add
/// the explicit variant to [`SENSITIVE_KEYS`] if your threat model
/// requires it.
#[inline]
pub(crate) fn is_sensitive_key(key: &str) -> bool {
    SENSITIVE_KEYS.iter().any(|sk| sk.eq_ignore_ascii_case(key))
}

/// True iff `rendering` (a `format!("{:?}", v)` output) carries a
/// `<sensitive-key>:` or `<sensitive-key>=` substring case-insensitively.
///
/// Rust's `#[derive(Debug)]` macro formats struct fields as
/// `Name { field: value, ... }`; user types like
/// `SecretCreds { password: "..." }` therefore render with
/// `password:` as a literal substring. The matcher uses the
/// colon-suffixed form (with a trailing space and an equals form)
/// to avoid false-positives against incidental substrings like
/// `"auth"` appearing inside ordinary identifiers (`"author"`,
/// `"authentication_token"` outside the key position, etc.).
///
/// **Conservative heuristic, not exhaustive.** Custom Debug impls
/// that elide the field name + colon (e.g., `f.debug_tuple()` or
/// hand-rolled Display-shaped Debug) will NOT trip this matcher.
/// Adding such variants is left to threat-model evolution; this
/// matcher covers the canonical derive-Debug shape
/// (`SecretCreds { password: "..." }`).
#[inline]
pub(crate) fn debug_rendering_looks_sensitive(rendering: &str) -> bool {
    // ASCII-lowercase the rendering once so the case-insensitive
    // substring search is a single pass per probe.
    let lower = rendering.to_ascii_lowercase();
    SENSITIVE_KEYS.iter().any(|sk| {
        // Look for `<key>:` OR `<key> :` (some Debug formatters
        // insert whitespace) OR `<key>=` (alternative struct-shaped
        // rendering used by some hand-rolled impls).
        let probe_colon = format!("{sk}:");
        let probe_colon_space = format!("{sk} :");
        let probe_eq = format!("{sk}=");
        lower.contains(&probe_colon)
            || lower.contains(&probe_colon_space)
            || lower.contains(&probe_eq)
    })
}

/// Apply the redaction rules to an owned field value.
///
/// Rules (per binding contract #3 + threat-model split documented in
/// the module-level rustdoc):
///
/// - Sensitive key + (`Debug` or `Str`) → `Str(REDACTION_EMPTY)`
///   (empty string). Empty-string sentinel preserves field presence
///   while opaque-ifying the value.
///
/// - Non-sensitive key + `Debug(rendering)` whose `rendering`
///   contains a sensitive-key colon-substring (per
///   [`debug_rendering_looks_sensitive`]) → `Str(REDACTION_MARKER)`
///   = `Str("<redacted>")`. Catches the
///   `SecretCreds { password: "..." }` shape while preserving the
///   contract that ordinary Debug values (e.g., tuples) round-trip
///   verbatim.
///
/// - Non-sensitive key + `Str(_)` OR `Debug(rendering)` without a
///   sensitive-key substring → pass through. The developer
///   explicitly chose a string surface; the matcher errs on
///   round-trip fidelity outside the canonical leak shapes.
///
/// - `OwnedFieldValue::I64 | U64 | F64 | Bool` → pass through
///   unredacted regardless of key name. Value-shape redaction
///   (regex on the numeric rendering) is not done.
///
/// This helper is `O(N_keys)` in the matcher + `O(1)` in the variant
/// arm; no allocations on the pass-through path. The single
/// `REDACTION_MARKER.to_string()` allocation on the redaction
/// branch is const-input → no panic surface beyond the OOM-only
/// failure mode that would also poison the rest of the Subscriber
/// pipeline; the panic-atomicity invariant is
/// preserved.
#[inline]
pub(crate) fn redact_owned_value(key: &str, value: OwnedFieldValue) -> OwnedFieldValue {
    let sensitive = is_sensitive_key(key);
    match value {
        // Sensitive key → empty-string sentinel for any string-bearing
        // variant. Per P4.26n-b L#4 the password-keyed field must have
        // empty value (not a `<redacted>` marker); the field stays
        // present (not dropped) so downstream iteration is unchanged.
        OwnedFieldValue::Debug(_) | OwnedFieldValue::Str(_) if sensitive => {
            OwnedFieldValue::Str(REDACTION_EMPTY.to_string())
        }
        // Non-sensitive key + Debug whose RENDERING contains a
        // sensitive-key colon-substring (e.g., `SecretCreds { password: "..." }`)
        // → `<redacted>` marker. This catches the P4.26n-b L#3 RED
        // witness shape (user types like `SecretCreds` rendered via
        // derive-Debug) without breaking the P4.26c GREEN contract
        // that Debug values round-trip verbatim for ordinary values
        // like tuples (`(1, 2, 3)` has no `password:` substring).
        OwnedFieldValue::Debug(ref rendering) if debug_rendering_looks_sensitive(rendering) => {
            OwnedFieldValue::Str(REDACTION_MARKER.to_string())
        }
        // Non-sensitive Str + Debug-without-sensitive-shape + all
        // numeric/boolean variants pass through unredacted per
        // binding contract #4.
        other => other,
    }
}

/// A value captured through the one redactor. The raw payload is private;
/// every sink must construct this view before retaining, rendering or forwarding it.
pub struct RedactedFieldValue(OwnedFieldValue);

impl RedactedFieldValue {
    /// Capture and redact a borrowed trace field before any sink observes it.
    pub fn from_borrowed(key: &str, value: &crate::FieldValue<'_>) -> Self {
        use crate::FieldValue;
        let owned = match value {
            FieldValue::I64(n) => OwnedFieldValue::I64(*n),
            FieldValue::U64(n) => OwnedFieldValue::U64(*n),
            FieldValue::F64(n) => OwnedFieldValue::F64(*n),
            FieldValue::Bool(b) => OwnedFieldValue::Bool(*b),
            FieldValue::Str(s) => OwnedFieldValue::Str((*s).to_string()),
            FieldValue::Debug(d) => OwnedFieldValue::Debug(format!("{d:?}")),
        };
        Self(redact_owned_value(key, owned))
    }

    /// Inspect the already-redacted value.
    pub fn as_owned(&self) -> &OwnedFieldValue {
        &self.0
    }
    /// Consume the redacted view for retention in an owned record.
    pub fn into_owned(self) -> OwnedFieldValue {
        self.0
    }

    /// Reborrow for subscriber composition. Debug renderings are already captured:
    /// forwarding them must neither evaluate user code again nor add string quotes.
    pub fn borrowed(&self) -> crate::FieldValue<'_> {
        use crate::FieldValue;
        match &self.0 {
            OwnedFieldValue::I64(n) => FieldValue::I64(*n),
            OwnedFieldValue::U64(n) => FieldValue::U64(*n),
            OwnedFieldValue::F64(n) => FieldValue::F64(*n),
            OwnedFieldValue::Bool(b) => FieldValue::Bool(*b),
            OwnedFieldValue::Str(s) => FieldValue::Str(s),
            OwnedFieldValue::Debug(_) => FieldValue::Debug(self),
        }
    }
}

impl std::fmt::Debug for RedactedFieldValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            OwnedFieldValue::Debug(rendering) => f.write_str(rendering),
            value => std::fmt::Debug::fmt(value, f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=is_sensitive_key matches lowercase "password" against SENSITIVE_KEYS entry
    #[test]
    fn matcher_lowercase_password_is_sensitive() {
        assert!(is_sensitive_key("password"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=is_sensitive_key matches uppercase "PASSWORD" via case-insensitive ASCII comparison
    #[test]
    fn matcher_uppercase_password_is_sensitive() {
        assert!(is_sensitive_key("PASSWORD"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=is_sensitive_key matches mixed-case "PassWord" via case-insensitive ASCII comparison
    #[test]
    fn matcher_mixed_case_password_is_sensitive() {
        assert!(is_sensitive_key("PassWord"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=is_sensitive_key documents that hyphenated "Pass-Word" does NOT match because SENSITIVE_KEYS contains only "password" not "pass-word" (separator-variants out of scope for v0.1 per binding contract #3)
    #[test]
    fn matcher_hyphenated_pass_word_is_not_sensitive_documented_gap() {
        // Documented out-of-scope gap: hyphenation/mixed-separator
        // variants of canonical key names are NOT covered by v0.1.
        // If your threat model requires it, add the explicit variant
        // to SENSITIVE_KEYS.
        assert!(!is_sensitive_key("Pass-Word"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=is_sensitive_key matches "api_key" (underscore form) against SENSITIVE_KEYS
    #[test]
    fn matcher_api_key_is_sensitive() {
        assert!(is_sensitive_key("api_key"));
        assert!(is_sensitive_key("API_KEY"));
        assert!(is_sensitive_key("apikey"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=is_sensitive_key returns false for non-sensitive key name "username"
    #[test]
    fn matcher_username_is_not_sensitive() {
        assert!(!is_sensitive_key("username"));
        assert!(!is_sensitive_key("user"));
        assert!(!is_sensitive_key("email"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value replaces OwnedFieldValue::Debug under a sensitive key with OwnedFieldValue::Str(REDACTION_EMPTY) — empty-string sentinel per P4.26n-b L#4 assertion shape
    #[test]
    fn redact_replaces_debug_under_sensitive_key_with_empty() {
        let input = OwnedFieldValue::Debug("SecretCreds { password: \"hunter2\" }".to_string());
        let out = redact_owned_value("password", input);
        match out {
            OwnedFieldValue::Str(s) => assert_eq!(s, REDACTION_EMPTY),
            other => panic!("expected Str(\"\"); got {other:?}"),
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value replaces OwnedFieldValue::Debug whose RENDERING contains a sensitive-key colon-substring (e.g. "password:") with REDACTION_MARKER even under a non-sensitive key — matches P4.26n-b L#3 RED witness shape (`SecretCreds { password: "..." }` emitted under key "auth_attempt")
    #[test]
    fn redact_replaces_debug_with_sensitive_rendering_under_non_sensitive_key() {
        let input = OwnedFieldValue::Debug("SecretCreds { password: \"hunter2\" }".to_string());
        let out = redact_owned_value("auth_attempt", input);
        match out {
            OwnedFieldValue::Str(s) => assert_eq!(s, REDACTION_MARKER),
            other => panic!("expected Str(<redacted>); got {other:?}"),
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value passes through OwnedFieldValue::Debug whose RENDERING does NOT contain a sensitive-key colon-substring even when key is non-sensitive — preserves the P4.26c GREEN contract (debug_field_survives_ring_insert) for ordinary Debug values like tuples
    #[test]
    fn redact_passes_through_debug_without_sensitive_rendering() {
        let input = OwnedFieldValue::Debug("(1, 2, 3)".to_string());
        let out = redact_owned_value("dbg", input);
        match out {
            OwnedFieldValue::Debug(s) => assert_eq!(s, "(1, 2, 3)"),
            other => panic!("expected Debug verbatim; got {other:?}"),
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=debug_rendering_looks_sensitive matches "password:" substring case-insensitively
    #[test]
    fn rendering_matcher_password_colon_is_sensitive() {
        assert!(debug_rendering_looks_sensitive(
            "SecretCreds { password: \"x\" }"
        ));
        assert!(debug_rendering_looks_sensitive("Foo { PASSWORD: 0 }"));
        // Equals form without surrounding whitespace (e.g.
        // hand-rolled formatters that elide space around `=`).
        assert!(debug_rendering_looks_sensitive("Foo { token=0 }"));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=debug_rendering_looks_sensitive does NOT match ordinary Debug rendering without a sensitive-key colon-substring
    #[test]
    fn rendering_matcher_ordinary_debug_is_not_sensitive() {
        assert!(!debug_rendering_looks_sensitive("(1, 2, 3)"));
        assert!(!debug_rendering_looks_sensitive("Some(42)"));
        assert!(!debug_rendering_looks_sensitive("\"author\""));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value replaces OwnedFieldValue::Str under a sensitive key with OwnedFieldValue::Str(REDACTION_EMPTY) — empty-string sentinel preserves field presence while opaque-ifying the value
    #[test]
    fn redact_replaces_str_under_sensitive_key_with_empty() {
        let input = OwnedFieldValue::Str("hunter2".to_string());
        let out = redact_owned_value("token", input);
        match out {
            OwnedFieldValue::Str(s) => assert_eq!(s, REDACTION_EMPTY),
            other => panic!("expected Str(\"\"); got {other:?}"),
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value passes through OwnedFieldValue::U64 unchanged even under a sensitive key (numeric/boolean variants out of scope per binding contract #4)
    #[test]
    fn redact_passes_through_u64_under_sensitive_key() {
        let input = OwnedFieldValue::U64(3);
        let out = redact_owned_value("password", input);
        assert_eq!(out, OwnedFieldValue::U64(3));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value passes through OwnedFieldValue::Bool unchanged even under a sensitive key
    #[test]
    fn redact_passes_through_bool_under_sensitive_key() {
        let input = OwnedFieldValue::Bool(true);
        let out = redact_owned_value("secret", input);
        assert_eq!(out, OwnedFieldValue::Bool(true));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=redact_owned_value passes through OwnedFieldValue::Str unchanged when key is NOT in SENSITIVE_KEYS
    #[test]
    fn redact_passes_through_str_under_non_sensitive_key() {
        let input = OwnedFieldValue::Str("alice".to_string());
        let out = redact_owned_value("username", input);
        match out {
            OwnedFieldValue::Str(s) => assert_eq!(s, "alice"),
            other => panic!("expected Str(\"alice\"); got {other:?}"),
        }
    }
}
