//! # INTENTIONAL RED — SEC-4 SSRF filtering resolver (phase7.4-security)
//!
//! EXPECTED TO FAIL until phase7.4-security card **SEC-4 (ssrf-filtering-resolver)**
//! lands the opt-in, DNS-rebinding-safe filtering resolver.
//!
//! ## What this pins (the band-aid-immune observable)
//!
//! `FilteringResolver::new(<stub inner Resolver>).resolve(uri, &Config::default(),
//! NextTimeout{ after: Duration::NotHappening, reason: Timeout::Global })` must
//! return `Err` when the stub's canned `ResolvedSocketAddrs` contains a blocked
//! IP (loopback `127.0.0.1`, the cloud-metadata link-local `169.254.169.254`, a
//! private `10.0.0.1`), and `Ok(addrs)` — carrying the inner's addresses — when it
//! resolves a public IP (`93.184.216.34`). The assertions are `matches!(_, Err)` /
//! `matches!(_, Ok)` on the REAL `Result` returned by the resolver's `resolve()`.
//!
//! This is deliberately NOT a test of a pure `is_blocked_ip(ip) -> bool` predicate:
//! a predicate can exist and be correct while `resolve()` never consults it. By
//! driving the exact `Resolver::resolve` method that `ureq::Agent::with_parts`
//! installs, the witness proves the classification is APPLIED at the connection /
//! per-redirect-hop injection point — the only place that defeats DNS-rebinding.
//!
//! ## Why it is RED right now
//!
//! Production gap — the SSRF module does not exist yet:
//!   * `crates/openapp-net/src/ssrf.rs` — ABSENT (no `is_blocked_ip`, no
//!     `FilteringResolver`).
//!   * `crates/openapp-net/src/lib.rs:47-60` — no `mod ssrf;` and no
//!     `pub use ssrf::FilteringResolver;`, so `openapp_net::FilteringResolver`
//!     is unresolved and this file fails to COMPILE (a genuine, spec-real
//!     API-gap RED for brand-new public API — see WORKFLOW_PLANNING_GUIDE.md
//!     "RED tests are the point"). The observable above is real and load-bearing
//!     the instant the module lands.
//!   * `crates/openapp-net/src/ureq_client.rs:138` — `Agent::new_with_config(cfg)`
//!     is the current per-call Agent build; SEC-4 branches it to
//!     `Agent::with_parts(cfg, DefaultConnector::default(),
//!     FilteringResolver::with_default())` when `request.blocks_private_hosts()`.
//!
//! ## AP#18 revert-replay (how greening stays honest)
//!
//! Once SEC-4 greens this, reverting the filter — making
//! `FilteringResolver::resolve` merely `self.inner.resolve(uri, config, timeout)`
//! (delegate, drop the `is_blocked_ip` sweep) — flips every blocked-IP case back
//! to `Ok`, re-RED-ing `resolver_rejects_loopback_resolved_ip`,
//! `resolver_rejects_link_local_metadata_ip`, and
//! `resolver_rejects_when_any_resolved_ip_is_blocked`. A green here therefore
//! cannot be faked by adding a predicate that `resolve()` ignores.
//!
//! ## Handling instructions
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or invert the
//! assertions. It is an executable acceptance gate on the phase branch and STAYS
//! RED until the SEC-4 production wiring lands. Green it only by landing that
//! wiring — never by editing the test.
//!
//! Registry: $WORKTREE/docs/build/phase7.4-security/INDEX.md
//!
//! Hermetic: a stub `Resolver` supplies already-resolved addresses — NO real DNS,
//! no sockets, no network. Feature-gated on `ureq` (the resolver seam is a ureq
//! type); the crate's `default = ["ureq"]` means a plain
//! `cargo test -p openapp-net --test sec4_filtering_resolver_rejects` builds it.
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::time::Duration as UreqDuration;
use ureq::unversioned::transport::NextTimeout;
use ureq::Timeout;

// The gap under test: the planned `pub use ssrf::FilteringResolver;` in lib.rs.
// Until SEC-4 lands the `ssrf` module this import is unresolved — the compile-gap
// RED (WORKFLOW_PLANNING_GUIDE.md "RED tests are the point"). The observable below
// is real and load-bearing the instant the type exists.
use openapp_net::FilteringResolver;

/// A hermetic stand-in for `ureq`'s `DefaultResolver`: it does NO DNS lookup — it
/// simply hands back a fixed set of already-resolved socket addresses. This lets
/// the witness inject the exact IPs a hostile DNS answer (or a DNS-rebinding flip)
/// would carry, WITHOUT touching the network, so the assertion is purely about
/// `FilteringResolver`'s classification of the RESOLVED addresses.
#[derive(Debug)]
struct StubResolver {
    ips: Vec<SocketAddr>,
}

impl StubResolver {
    fn resolving_to(ips: Vec<SocketAddr>) -> Self {
        StubResolver { ips }
    }
}

impl Resolver for StubResolver {
    fn resolve(
        &self,
        _uri: &Uri,
        _config: &Config,
        _timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        // Rebuild a fresh `ResolvedSocketAddrs` (ArrayVec) from the canned IPs.
        // `from_fn` seeds the backing array with placeholders (len 0); `push`
        // appends the real entries — the same shape `DefaultResolver` uses.
        let mut out =
            ResolvedSocketAddrs::from_fn(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
        for addr in &self.ips {
            out.push(*addr);
        }
        Ok(out)
    }
}

/// A blocked-IP socket address helper.
fn sockaddr(a: u8, b: u8, c: u8, d: u8, port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(a, b, c, d)), port)
}

/// A representative image URL (only the scheme/authority matter to the resolver;
/// the stub ignores it and returns its canned addresses regardless).
fn image_uri() -> Uri {
    "http://images.example.invalid/logo.png"
        .parse()
        .expect("a valid absolute uri")
}

/// The "no per-transfer deadline" timeout the resolver is consulted with — mirrors
/// ureq's own sync-resolve path (`Duration::NotHappening` => no resolver thread).
fn next_timeout() -> NextTimeout {
    NextTimeout {
        after: UreqDuration::NotHappening,
        reason: Timeout::Global,
    }
}

/// A host resolving to loopback `127.0.0.1` (a local service) must be REJECTED by
/// the filtering resolver's `resolve()` — the exact method `with_parts` installs.
#[test]
fn resolver_rejects_loopback_resolved_ip() {
    let stub = StubResolver::resolving_to(vec![sockaddr(127, 0, 0, 1, 80)]);
    let filtering = FilteringResolver::new(stub);

    let result = filtering.resolve(&image_uri(), &Config::default(), next_timeout());

    assert!(
        result.is_err(),
        "a host resolving to loopback 127.0.0.1 must be rejected by the SSRF \
         filter inside resolve(), got Ok — the classification is not applied"
    );
}

/// The cloud-metadata endpoint `169.254.169.254` (link-local) is the canonical
/// SSRF target — it must be REJECTED.
#[test]
fn resolver_rejects_link_local_metadata_ip() {
    let stub = StubResolver::resolving_to(vec![sockaddr(169, 254, 169, 254, 80)]);
    let filtering = FilteringResolver::new(stub);

    let result = filtering.resolve(&image_uri(), &Config::default(), next_timeout());

    assert!(
        result.is_err(),
        "the cloud-metadata link-local address 169.254.169.254 must be rejected \
         by resolve(), got Ok"
    );
}

/// DNS-rebinding defence: a resolved set that MIXES a public decoy with a private
/// target must be rejected because ANY blocked address in the set is blocked —
/// pins the "reject if any `.ip()` is `is_blocked_ip`" spec, not just "reject a
/// single-element blocked set".
#[test]
fn resolver_rejects_when_any_resolved_ip_is_blocked() {
    let stub = StubResolver::resolving_to(vec![
        sockaddr(93, 184, 216, 34, 80), // a public decoy…
        sockaddr(10, 0, 0, 1, 80),      // …alongside a private 10/8 target
    ]);
    let filtering = FilteringResolver::new(stub);

    let result = filtering.resolve(&image_uri(), &Config::default(), next_timeout());

    assert!(
        result.is_err(),
        "a resolved set containing a private 10.0.0.1 must be rejected even \
         alongside a public decoy (defeats DNS-rebinding), got Ok"
    );
}

/// The permissive half of the contract: a host resolving ONLY to a public IP
/// (`93.184.216.34`) must PASS — and `resolve()` must return the inner resolver's
/// addresses, proving the filter passes them through rather than always-erroring
/// or returning an empty set.
#[test]
fn resolver_admits_public_resolved_ip() {
    let stub = StubResolver::resolving_to(vec![sockaddr(93, 184, 216, 34, 80)]);
    let filtering = FilteringResolver::new(stub);

    let result = filtering.resolve(&image_uri(), &Config::default(), next_timeout());

    let addrs = match result {
        Ok(addrs) => addrs,
        Err(err) => panic!(
            "a host resolving to the public IP 93.184.216.34 must pass the SSRF \
             filter, got Err: {err}"
        ),
    };

    assert!(
        addrs
            .iter()
            .any(|a| a.ip() == IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))),
        "the public resolved address must survive filtering (resolve() must \
         return the inner resolver's addresses, not an empty/synthetic set)"
    );
}
