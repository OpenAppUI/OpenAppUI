//! SEC-3 · W1 — SOURCE-PRESENCE witness for HTTPS-only redirect hardening.
//! (phase7.4-security, entry SEC-3; sibling behavioral GREEN guard:
//!  `crates/openapp-net/tests/sec3_http_origin_permissive_guard.rs` = W2.)
//!
//! ================= INTENTIONAL RED (is_red = true) ==========================
//! EXPECTED TO FAIL until phase7.4-security **SEC-3** lands the redirect-
//! downgrade hardening in `UreqClient::execute`. This witness is committed to
//! the phase branch (`phase7.4-security-plan`) UN-`#[ignore]`'d and STAYS RED
//! until the production wiring greens it — that is the entire mechanism, per
//! WORKFLOW_PLANNING_GUIDE §"RED tests are the point — branch-housed reds gate
//! the merge". Greening it by execution is the gate for merging the phase
//! branch to `main`; a `#[ignore]` or a hacked green is unacceptable.
//!
//! WHY A SOURCE-PRESENCE DIAGNOSTIC (not a behavioral RED). A genuine behavioral
//! RED for the downgrade is HERMETICALLY INFEASIBLE: the first hop of an
//! `https://` request is a REAL TLS handshake (no loopback `TcpListener` stands
//! in for a trusted cert), and `UreqClient::execute` builds its OWN per-call
//! `Config` + `Agent` internally — there is no seam to inject a fake transport
//! that BOTH speaks https AND 302s to http. The sibling W2 pins the
//! correct-wiring behavioral observable (an http origin stays permissive) as a
//! permanent GREEN guard; THIS witness pins that the scheme-conditioned
//! `https_only` wiring is actually PRESENT in the builder. It references NO
//! crate symbols — it reads the production SOURCE TEXT via `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`, so it compiles under ANY feature set and can
//! never regress into a compile-gap false-RED.
//!
//! THE GAP (RED today). `https_only` / `RequireHttpsOnly` appear NOWHERE in
//! `crates/openapp-net/src` (grep-verified). `UreqClient::execute`'s
//! `Config::builder()` chain at
//!   crates/openapp-net/src/ureq_client.rs:127-137
//! never calls `.https_only(..)`, so ureq's inherited default `https_only=false`
//! stands and an `https://` request that 3xx-redirects DOWN to `http://` is
//! followed transparently (a plaintext downgrade). And `map_ureq_error`
//!   crates/openapp-net/src/ureq_client.rs:84-123
//! has NO `E::RequireHttpsOnly(_)` arm — the error would be silently absorbed by
//! the `_ => NetError::Io` catch-all at line 121.
//!
//! WHAT GREENS IT (the SEC-3 wiring). In `UreqClient::execute`, add
//! `.https_only(is_https)` to the `Config::builder()` chain, where `is_https`
//! comes from a private helper
//!   `fn is_https(url: &str) -> bool {
//!        url::Url::parse(url).map(|u| u.scheme() == "https").unwrap_or(false) }`
//! (`url` is already a direct dep of openapp-net). This flips `https_only`
//! `false → true` ONLY for https-origin requests, so ureq's per-hop guard
//! (run.rs:149, `if config.https_only() && uri.scheme() != HTTPS`) returns
//! `Error::RequireHttpsOnly(uri)` BEFORE `connect()` the instant a 3xx points at
//! an `http://` target — no plaintext hop is followed. http-origin requests keep
//! `https_only=false` (a local `http://localhost` dev server still works — pinned
//! by sibling W2). Plus an explicit `E::RequireHttpsOnly(_)` arm in
//! `map_ureq_error` mapping it to a clear `NetError`.
//!
//! BAND-AID IMMUNITY / MUTATION RESISTANCE (AP#15). Arm 1 does NOT grep for a
//! bare `https_only` token — it extracts the ARGUMENT of the `.https_only(..)`
//! call (balanced-paren) and REJECTS a bare `true`/`false` literal, requiring a
//! scheme-conditioning token (`is_https` / `scheme` / `"https"`). So the single
//! most likely mis-fix — an over-broad UNCONDITIONAL `.https_only(true)` — does
//! NOT green this witness (and independently RE-REDs sibling W2). Arm 2 pins the
//! derivation itself (a `.scheme()` call compared to the `"https"` literal), so a
//! `let is_https = true` stub cannot green it. Every arm runs against the
//! COMMENT-STRIPPED source, so a doc-prose mention of `https_only` can never
//! false-green a check.
//!
//! AP#18 REVERT-REPLAY. Reverting any part of the SEC-3 wiring re-REDs the
//! matching arm: remove the `.https_only(..)` call → Arm 1 RED; remove the
//! `.scheme()`/`"https"` derivation → Arm 2 RED; remove the
//! `E::RequireHttpsOnly(_)` arm → Arm 3 RED.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert its
//! assertions. Its RED status is NOT a CI failure to be "fixed" by editing the
//! test — it is the executable acceptance gate for SEC-3, greened ONLY by
//! landing the production wiring described above.
//!
//! Registry: docs/build/phase7.4-security/INDEX.md
//! ($WORKTREE/docs/build/phase7.4-security/INDEX.md)

use std::fs;
use std::path::PathBuf;

/// The single production file under audit — the `Config::builder()` chain that
/// must gain `.https_only(is_https)` and the `map_ureq_error` catch-all that
/// must gain an explicit `E::RequireHttpsOnly(_)` arm both live here.
fn ureq_client_path() -> PathBuf {
    // CARGO_MANIFEST_DIR == <workspace>/crates/openapp-net
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ureq_client.rs")
}

fn read(path: &PathBuf) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Strip a `//`-line-comment from a single source line, respecting that `//`
/// inside a string/char literal is NOT a comment (tracks `"`/`'` state with
/// backslash escaping). Block comments (`/* */`) are not used in
/// `ureq_client.rs` (verified: zero `/*`), so they are not modeled — stripping
/// more would only ever REMOVE prose, never hide a code token. The point is to
/// remove documentation prose so an identifier merely *mentioned in a
/// doc-comment* (e.g. the module doc that describes ureq's `https_only` knob)
/// cannot false-satisfy a PRESENT check — while a real identifier in CODE is
/// preserved and caught. Mirrors the
/// `openapp-devtools/tests/spec_band_composition_source_presence.rs` idiom.
fn strip_line_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut in_char = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        match c {
            '\\' if in_str || in_char => escaped = true,
            '"' if !in_char => in_str = !in_str,
            '\'' if !in_str => in_char = !in_char,
            '/' if !in_str && !in_char && i + 1 < bytes.len() && bytes[i + 1] as char == '/' => {
                return line[..i].to_string();
            }
            _ => {}
        }
        i += 1;
    }
    line.to_string()
}

/// The comment-stripped source as a single joined string (each original line
/// reduced to its CODE portion). Doc-comment prose can never satisfy a check.
fn code_only(src: &str) -> String {
    src.lines()
        .map(strip_line_comment)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The comment-stripped source with ALL ASCII whitespace removed — a single
/// contiguous token stream. Normalizing whitespace makes the presence + argument
/// checks robust to however rustfmt lays the builder chain out (`.https_only(`
/// on its own line, the argument wrapped across lines, spaces around `==`, …).
fn flatten(code: &str) -> String {
    code.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Extract the argument text of the FIRST `call` (which must end in `(`) from
/// the whitespace-flattened source, matching balanced parens and skipping any
/// `"…"` string literal (so a `)` inside a string is not miscounted). Returns
/// `None` if the call is absent or the parens are unbalanced.
fn extract_call_arg(flat: &str, call: &str) -> Option<String> {
    let start = flat.find(call)? + call.len();
    let bytes = flat.as_bytes();
    let mut depth = 1usize; // positioned just past the call's opening '('
    let mut in_str = false;
    let mut escaped = false;
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_str {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(flat[start..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// =========================================================================
// Arm 1 (load-bearing) — a `.https_only(<scheme-derived>)` call is PRESENT in
// the builder, and its argument is NOT a bare `true`/`false` literal.
// =========================================================================

#[test]
fn https_only_call_is_present_and_scheme_conditioned() {
    let flat = flatten(&code_only(&read(&ureq_client_path())));

    assert!(
        flat.contains(".https_only("),
        "SEC-3 W1 (RED until wiring lands): `UreqClient::execute`'s `Config::builder()` chain \
         (crates/openapp-net/src/ureq_client.rs:127-137) has NO `.https_only(..)` call, so ureq's \
         inherited default `https_only=false` stands and an https→http redirect DOWNGRADE is \
         followed transparently as plaintext. Add `.https_only(is_https)` — `is_https` derived from \
         the request URL scheme — to green this."
    );

    let arg = extract_call_arg(&flat, ".https_only(")
        .expect("SEC-3 W1: unbalanced parens after `.https_only(` in ureq_client.rs");
    let arg = arg.trim().trim_end_matches(',').trim();

    assert!(
        arg != "true" && arg != "false",
        "SEC-3 W1: `.https_only({arg})` passes an UNCONDITIONAL bool literal — the over-broad \
         mis-fix that forces https_only on http origins too (breaking every `http://localhost` dev \
         server, and independently RE-REDing sibling W2 sec3_http_origin_permissive_guard.rs). \
         SEC-3 must condition https_only on the ORIGIN SCHEME: `.https_only(is_https)`."
    );

    let scheme_conditioned =
        arg.contains("is_https") || arg.contains("scheme") || arg.contains("\"https\"");
    assert!(
        scheme_conditioned,
        "SEC-3 W1: `.https_only({arg})` is not scheme-derived — its argument must be conditioned on \
         the request URL scheme (an `is_https` bool / a `.scheme()` comparison / the `\"https\"` \
         literal), so only https-origin requests reject a downgrade while http origins stay \
         permissive."
    );
}

// =========================================================================
// Arm 2 (load-bearing) — the conditioning value is genuinely DERIVED from the
// parsed URL scheme (`.scheme()` compared to the `"https"` literal), defeating a
// `let is_https = true` stub that would green Arm 1 vacuously.
// =========================================================================

#[test]
fn https_only_argument_is_derived_from_url_scheme() {
    let flat = flatten(&code_only(&read(&ureq_client_path())));

    assert!(
        flat.contains(".scheme()"),
        "SEC-3 W1: the `is_https` conditioning must be DERIVED from the parsed URL scheme — \
         ureq_client.rs must call `url::Url::parse(url).map(|u| u.scheme() == \"https\")` (no \
         `.scheme()` call exists in this file today). This defeats a `let is_https = true` stub \
         that would green Arm 1 vacuously."
    );
    assert!(
        flat.contains("\"https\""),
        "SEC-3 W1: the scheme must be compared to the `\"https\"` literal (no `\"https\"` literal \
         exists in ureq_client.rs today). Together with the `.scheme()` call this pins the genuine \
         `u.scheme() == \"https\"` derivation of `is_https`."
    );
}

// =========================================================================
// Arm 3 (secondary) — the resulting `ureq::Error::RequireHttpsOnly` is
// EXPLICITLY matched in `map_ureq_error`, not swallowed by the `_` catch-all.
// =========================================================================

#[test]
fn require_https_only_is_explicitly_mapped_not_swallowed_by_catch_all() {
    // Read the COMMENT-STRIPPED source so a doc mention can't false-green it.
    let code = code_only(&read(&ureq_client_path()));

    assert!(
        code.contains("RequireHttpsOnly"),
        "SEC-3 W1 (secondary): once `https_only(is_https)` is set, a downgrade yields \
         `ureq::Error::RequireHttpsOnly`, which today would fall to the `_ => NetError::Io` \
         catch-all at crates/openapp-net/src/ureq_client.rs:121 — an opaque, misclassified error. \
         `map_ureq_error` must add an EXPLICIT `E::RequireHttpsOnly(_)` arm mapping it to a clear \
         NetError. No `RequireHttpsOnly` reference exists in ureq_client.rs code today."
    );
}
