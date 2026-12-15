//! INTENTIONAL RED — phase7.4-security · SEC-4 (SSRF filtering resolver, opt-in default-OFF).
//!
//! EXPECTED TO FAIL until phase7.4-security SEC-4 lands the additive per-`Request`
//! opt-in for the DNS-rebinding-safe filtering resolver. This witness pins the
//! BINDING owner ruling — **SSRF is fully OPT-IN, default OFF (permissive)** —
//! as an executable acceptance gate, not prose. Desktop apps legitimately hit
//! localhost / LAN, so blocking private hosts is NEVER the default; an app must
//! engage it with one explicit call.
//!
//! ## Band-aid-immune observable
//! The real `bool` read off the BUILT `Request` (`blocks_private_hosts()`), not a
//! return-value / trace / source-string proxy:
//!   * `Request::get("http://x.invalid").blocks_private_hosts()` is `false` by
//!     DEFAULT (the opt-in-default-off ruling), and stays false for
//!     `post` / `new` too;
//!   * it flips to `true` after `.block_private_hosts()`;
//!   * the flag SURVIVES a `Clone` and is ORDER-INDEPENDENT — it interleaves with
//!     the other builders without either side clobbering the other.
//! This is the plumbing gate that pins the default-off decision AND the additive,
//! non-cross-contaminating wiring of the new field. It is deliberately the pure
//! predicate half of SEC-4: the RESOLVED-IP rejection is non-hermetic (real DNS),
//! so the filtering-resolver behavior is witnessed elsewhere by the pure
//! `ssrf::is_blocked_ip(ip)` classifier; THIS file witnesses the opt-in surface.
//!
//! ## Why RED right now
//! Genuinely-new API: `request.rs` (struct fields 71-81; builder/accessor pattern
//! mirrored on `redirect_limit` at 128-132 + 172-175) has NO `block_private_hosts`
//! field, NO `block_private_hosts()` builder, NO `blocks_private_hosts()`
//! accessor. The file therefore does not yet COMPILE (E0599: no method
//! `block_private_hosts` / `blocks_private_hosts` on `Request`). Per this repo's
//! idiom a compile-gap RED is the correct RED for genuinely-new API: the observable
//! is a real `bool` read off the built value the moment the field + builder +
//! accessor land — no proxy, no band-aid. Green requires the production wiring, not
//! a test edit.
//!
//! ## AP#18 revert-replay
//! After SEC-4 greens this: flip the `block_private_hosts` field default from
//! `false` to `true` (i.e. re-litigate the opt-in ruling into a default-ON), OR
//! drop the accessor's read of the field (hard-code `blocks_private_hosts()` to
//! `false`/`true`), and this witness goes RED again. It cannot be satisfied by any
//! band-aid that does not carry a genuine per-`Request`, default-off, buildable
//! flag through Clone.
//!
//! ## DO NOT
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, DO NOT
//! weaken/invert the assertions. Its RED status is the SEC-4 acceptance gate; it
//! flips GREEN only when the production opt-in lands. See the RED-test registry:
//! $WORKTREE/docs/build/phase7.4-security/INDEX.md

use std::time::Duration;

use openapp_net::{Method, Request};

const MIB: u64 = 1024 * 1024;

/// The BINDING ruling: private-host blocking is OFF by default on every
/// constructor. A freshly-built `Request` never blocks localhost/LAN — apps that
/// legitimately hit them keep working with no ceremony.
#[test]
fn default_is_off_on_every_constructor() {
    assert!(
        !Request::get("http://x.invalid").blocks_private_hosts(),
        "SSRF blocking must be OPT-IN: a default GET must NOT block private hosts"
    );
    assert!(
        !Request::post("http://x.invalid").blocks_private_hosts(),
        "SSRF blocking must be OPT-IN: a default POST must NOT block private hosts"
    );
    assert!(
        !Request::new(Method::Put, "http://x.invalid").blocks_private_hosts(),
        "SSRF blocking must be OPT-IN: a default PUT must NOT block private hosts"
    );
}

/// The single explicit call engages the policy — the accessor reads the real flip.
#[test]
fn builder_engages_the_policy() {
    let req = Request::get("http://x.invalid").block_private_hosts();
    assert!(
        req.blocks_private_hosts(),
        "`.block_private_hosts()` must set the per-Request opt-in the accessor reads"
    );
}

/// Order-independence + Clone survival + zero cross-contamination. The opt-in is
/// a plain owned field: it rides through `Clone` (the request crosses to a worker
/// with the transfer), it does not care WHERE in the chain it is called, it does
/// not clobber its neighbors, and its neighbors do not clobber it.
#[test]
fn knob_survives_clone_and_is_order_independent() {
    // Opt-in appears MID-chain, bracketed by other builders.
    let mid = Request::get("http://x.invalid")
        .timeout(Duration::from_secs(5))
        .block_private_hosts()
        .max_response_bytes(1234)
        .redirect_limit(3);
    assert!(
        mid.blocks_private_hosts(),
        "the opt-in must survive being set mid-builder-chain"
    );

    // Survives a Clone (the request is owned data that crosses to the worker).
    let cloned = mid.clone();
    assert!(
        cloned.blocks_private_hosts(),
        "the opt-in must survive Clone (Request crosses to the worker by value)"
    );

    // Order-independent: opt-in FIRST, other builders AFTER — still engaged.
    let opt_in_first = Request::get("http://x.invalid")
        .block_private_hosts()
        .timeout(Duration::from_secs(9))
        .user_agent("custom/1.0");
    assert!(
        opt_in_first.blocks_private_hosts(),
        "the opt-in must survive other builders chained AFTER it"
    );

    // `.block_private_hosts()` clobbers NONE of its neighbors.
    assert_eq!(
        mid.timeout_value(),
        Some(Duration::from_secs(5)),
        "block_private_hosts() must not clobber timeout"
    );
    assert_eq!(
        mid.max_response_bytes_value(),
        1234,
        "block_private_hosts() must not clobber max_response_bytes"
    );
    assert_eq!(
        mid.redirect_limit_value(),
        3,
        "block_private_hosts() must not clobber redirect_limit"
    );

    // …and the neighbors clobber NEITHER the flag NOR the default-off: a chain
    // that never calls the opt-in stays OFF regardless of other builders.
    let never_opted = Request::get("http://x.invalid")
        .timeout(Duration::from_secs(5))
        .max_response_bytes(64 * MIB)
        .redirect_limit(7);
    assert!(
        !never_opted.blocks_private_hosts(),
        "other builders must not silently engage the SSRF opt-in — default stays OFF"
    );
}
