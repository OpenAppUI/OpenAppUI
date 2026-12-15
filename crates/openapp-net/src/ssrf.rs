//! SSRF filtering (phase7.4-security · SEC-4) — an OPT-IN, DNS-rebinding-safe
//! private-host guard.
//!
//! Two layers, split along the feature line so the classification core is
//! testable without `ureq`:
//!
//! - [`is_blocked_ip`] — a PURE, feature-independent `IpAddr -> bool` predicate
//!   (loopback / RFC1918 private / link-local incl. the `169.254.169.254`
//!   cloud-metadata endpoint / CGNAT `100.64/10` / ULA / unspecified /
//!   `0.0.0.0/8` / broadcast, IPv4 and IPv6, unwrapping IPv4-mapped-IPv6 AND
//!   re-checking the embedded v4 of IPv4-compatible `::/96` / 6to4 `2002::/16` /
//!   Teredo `2001:0::/32` addresses). No DNS, no socket, no `ureq` type — so it
//!   is directly unit-testable and callable by apps.
//! - [`FilteringResolver`] (`#[cfg(feature = "ureq")]`) — a `ureq` [`Resolver`]
//!   that resolves host → IPs through an inner resolver, then REJECTS the whole
//!   resolved set if ANY address is [`is_blocked_ip`]. Because `ureq` consults the
//!   resolver on every connection / redirect hop, validating the RESOLVED IP here
//!   is what defeats DNS-rebinding.
//!
//! The guard is fully OPT-IN, default OFF (a desktop app legitimately reaches
//! `localhost` / LAN): it is installed only when a `Request` opts in via
//! [`Request::block_private_hosts`](crate::Request::block_private_hosts). Nothing
//! is blocked — not even the metadata IP — unless the policy is engaged.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// True iff `ip` is a non-public address an SSRF-filtering fetch must refuse:
/// loopback / RFC1918 private / link-local (incl. the `169.254.169.254` cloud-
/// metadata endpoint) / CGNAT `100.64/10` / ULA / unspecified / `0.0.0.0/8` /
/// broadcast, for IPv4 AND IPv6. An IPv4-mapped-IPv6 address is unwrapped to
/// classify the embedded v4, and an IPv4-compatible `::/96`, 6to4 `2002::/16`, or
/// Teredo `2001:0::/32` address is likewise re-checked by its embedded v4 (so a
/// private target cannot hide inside an IPv6 transition address). Pure `IpAddr`
/// math — no `ureq` type, no DNS, no socket — so it is feature-independent and
/// directly unit-testable.
///
/// This is only ever consulted when a request opts in with
/// [`Request::block_private_hosts`](crate::Request::block_private_hosts); the
/// predicate itself is `pub` so apps can pre-flight a resolved address.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => {
            // `::ffff:a.b.c.d` — classify by the embedded v4, not a blanket block:
            // a mapped PUBLIC v4 (`::ffff:8.8.8.8`) must stay allowed.
            if let Some(v4) = v6.to_ipv4_mapped() {
                is_blocked_v4(v4)
            } else {
                is_blocked_v6(v6)
            }
        }
    }
}

/// IPv4 half of [`is_blocked_ip`]. MSRV-safe hand-rolled masks match the exact
/// CIDR boundaries: `100.64/10` allows `100.63` / `100.128` and blocks
/// `100.64..=100.127`.
fn is_blocked_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    a.is_loopback()                                  // 127/8
        || a.is_private()                            // 10/8, 172.16/12, 192.168/16
        || a.is_link_local()                         // 169.254/16 (incl. metadata)
        || o[0] == 0                                 // 0.0.0.0/8 "this network" (RFC 1122)
        || a.is_broadcast()                          // 255.255.255.255
        || (o[0] == 100 && (o[1] & 0xC0) == 0x40) // CGNAT 100.64/10
}

/// IPv6 half of [`is_blocked_ip`]. The `fc00::/7` mask (`& 0xFE00 == 0xFC00`)
/// covers `fc..`+`fd..`; the `fe80::/10` mask (`& 0xFFC0 == 0xFE80`) covers
/// `fe80..=febf`.
fn is_blocked_v6(a: Ipv6Addr) -> bool {
    let seg = a.segments();
    // Direct classifications: loopback `::1`, unspecified `::`, ULA `fc00::/7`
    // (`& 0xFE00 == 0xFC00` covers `fc..`+`fd..`), link-local `fe80::/10`
    // (`& 0xFFC0 == 0xFE80` covers `fe80..=febf`).
    if a.is_loopback()
        || a.is_unspecified()
        || (seg[0] & 0xFE00) == 0xFC00
        || (seg[0] & 0xFFC0) == 0xFE80
    {
        return true;
    }
    // IPv4-compatible ::/96 (deprecated `::a.b.c.d`): the high 96 bits are zero
    // and the embedded v4 sits in the low 32 bits — classify by that v4 so a
    // `::10.0.0.1` cannot smuggle a private target. (`::`/`::1` are caught above.)
    if seg[..6].iter().all(|&s| s == 0) {
        return is_blocked_v4(embedded_v4(seg[6], seg[7]));
    }
    // 6to4 2002::/16: the encapsulating site's v4 is segments 1-2
    // (`2002:AABB:CCDD::/48`) — re-check it.
    if seg[0] == 0x2002 {
        return is_blocked_v4(embedded_v4(seg[1], seg[2]));
    }
    // Teredo 2001:0000::/32: the client's public v4 is the LAST 32 bits, stored
    // XOR-inverted (RFC 4380 §4) — un-invert and re-check it.
    if seg[0] == 0x2001 && seg[1] == 0x0000 {
        return is_blocked_v4(embedded_v4(!seg[6], !seg[7]));
    }
    false
}

/// Assemble the IPv4 embedded in two consecutive 16-bit segments
/// (`hi:lo` → `a.b.c.d`). Used to re-classify an IPv4-compatible / 6to4 / Teredo
/// IPv6 address by its embedded v4.
fn embedded_v4(hi: u16, lo: u16) -> Ipv4Addr {
    Ipv4Addr::new(
        (hi >> 8) as u8,
        (hi & 0xff) as u8,
        (lo >> 8) as u8,
        (lo & 0xff) as u8,
    )
}

#[cfg(feature = "ureq")]
use ureq::config::Config;
#[cfg(feature = "ureq")]
use ureq::http::Uri;
#[cfg(feature = "ureq")]
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
#[cfg(feature = "ureq")]
use ureq::unversioned::transport::NextTimeout;
#[cfg(feature = "ureq")]
use ureq::Error as UreqError;

/// A per-connection [`Resolver`] that wraps `inner`, resolves host → IPs through
/// it, then REJECTS the whole resolved set if ANY resolved address is
/// [`is_blocked_ip`] (reject-if-any → defeats DNS-rebinding, since an attacker
/// cannot smuggle a loopback into the address list `ureq` iterates by pairing it
/// with a public decoy).
///
/// Default OFF: this is installed via
/// [`Agent::with_parts`](ureq::Agent::with_parts) only when a `Request` opts in
/// with [`Request::block_private_hosts`](crate::Request::block_private_hosts).
/// `ureq`'s `Resolver` supertrait requires `Debug`, so both this wrapper and its
/// inner `R` must be `Debug` (the production [`DefaultResolver`] is).
#[cfg(feature = "ureq")]
#[derive(Debug)]
pub struct FilteringResolver<R = DefaultResolver> {
    inner: R,
}

#[cfg(feature = "ureq")]
impl FilteringResolver<DefaultResolver> {
    /// Production constructor: wrap `ureq`'s [`DefaultResolver`] with the SSRF
    /// filter. This is the resolver installed by the opt-in `execute` branch.
    pub fn with_default() -> Self {
        FilteringResolver {
            inner: DefaultResolver::default(),
        }
    }
}

#[cfg(feature = "ureq")]
impl<R: Resolver> FilteringResolver<R> {
    #[cfg(any(test, feature = "__test-support"))]
    /// Wrap an arbitrary inner [`Resolver`]. Used by the hermetic witness's stub
    /// resolver to drive the filter with canned addresses; the production path
    /// uses [`FilteringResolver::with_default`].
    pub fn new(inner: R) -> Self {
        FilteringResolver { inner }
    }
}

/// The private carrier for a policy rejection, boxed into
/// [`ureq::Error::Other`] so the blocked host survives verbatim through
/// `agent.run`'s `?` up to `map_ureq_error`, where it is downcast to
/// [`NetError::BlockedByPolicy`](crate::NetError::BlockedByPolicy).
#[cfg(feature = "ureq")]
#[derive(Debug)]
pub(crate) struct SsrfBlocked {
    pub(crate) host: String,
}

#[cfg(feature = "ureq")]
impl std::fmt::Display for SsrfBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "blocked by SSRF policy: host `{}` resolves to a private/loopback address",
            self.host
        )
    }
}

#[cfg(feature = "ureq")]
impl std::error::Error for SsrfBlocked {}

#[cfg(feature = "ureq")]
impl<R: Resolver> Resolver for FilteringResolver<R> {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, UreqError> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        if addrs.iter().any(|sa| is_blocked_ip(sa.ip())) {
            let host = uri.host().unwrap_or_default().to_string();
            return Err(UreqError::Other(Box::new(SsrfBlocked { host })));
        }
        Ok(addrs)
    }
}
