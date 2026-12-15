//! INTENTIONAL RED (greenfield behavioral, compile-gap) — Phase 7.4
//! Security-Hardening, entry **SEC-4** (SSRF filtering resolver — OPT-IN,
//! DNS-rebinding-safe). This file witnesses the PURE, band-aid-immune core of
//! SEC-4: the IP-classification predicate the filtering resolver consults after
//! it resolves host → IPs.
//!
//! **EXPECTED TO FAIL until phase7.4-security card SEC-4 lands the pure
//! predicate `pub fn is_blocked_ip(ip: std::net::IpAddr) -> bool` in a new
//! `crates/openapp-net/src/ssrf.rs` and re-exports it at the crate root
//! (`mod ssrf;` + `pub use ssrf::is_blocked_ip;` in the lib.rs:47-60 module /
//! `pub use` block).**
//!
//! This witness drives the PREDICATE directly — no `ureq` type, no `Resolver`,
//! no live DNS, no socket — so it is fully hermetic. Real DNS + the
//! `FilteringResolver` wiring (the `ureq::…::Resolver` impl, the per-`Request`
//! `block_private_hosts` opt-in, the `Agent::with_parts` construction, and the
//! `NetError::BlockedByPolicy` mapping) are all NON-hermetic / feature-gated and
//! are witnessed elsewhere / gated at exec; the OWNER-blessed band-aid-immune
//! core of SEC-4 is this pure `IpAddr -> bool` range decision, and that is what
//! this file pins.
//!
//! # Gap (file:line — re-derived on the current tree, worktree phase7.4-plan)
//!
//! `crates/openapp-net/src/lib.rs:47-53` declares the module set
//! (`mod client; mod error; mod file_scheme; mod request; mod response;
//! #[cfg(feature = "ureq")] mod ureq_client;`) — there is NO `mod ssrf;`.
//! `lib.rs:55-60` re-exports (`pub use client::…; pub use error::NetError;
//! pub use request::{Method, Request}; pub use response::Response;
//! #[cfg(feature = "ureq")] pub use ureq_client::ureq_client;`) — there is NO
//! `pub use ssrf::is_blocked_ip;`. A workspace grep confirms it:
//! `grep -rn "is_blocked_ip\|src/ssrf.rs" crates/openapp-net` = ZERO. The symbol
//! `openapp_net::is_blocked_ip` does not exist anywhere in production, so the
//! `use openapp_net::is_blocked_ip;` below cannot resolve.
//!
//! # Why this is RED (compile-gap, single-cause, right-reason)
//!
//! Because `openapp_net::is_blocked_ip` is absent, this test target fails to
//! COMPILE with exactly one unresolved-import error (E0432) at the `use` line —
//! nothing else in the file references a missing symbol (only `std::net`
//! constructors + this crate's soon-to-exist predicate). That is the accepted
//! house idiom for a genuinely-new public API: a compile-gap RED is legitimate
//! *when the banner says so and the asserted observable is real once the API
//! lands* (WORKFLOW_PLANNING_GUIDE.md "RED tests are the point"). This is scoped
//! to the NAMED target `--test sec4_ip_classification`, so the gap does not break
//! any other openapp-net test binary. The moment the pure predicate lands and is
//! re-exported, this target compiles and the assertions below — every one a real
//! `bool` returned by the production function over the real range set — become
//! the genuine, non-proxy observable. There is NO structural obstacle to greening
//! (the card's planned mechanism is this exact `pub fn`, called directly here):
//! greenability holds.
//!
//! # Band-aid immunity
//!
//! Every assertion asserts the REAL `bool` the production predicate returns for a
//! concrete `IpAddr` — never a return-value proxy, a trace string, or a
//! source-presence match. A maker cannot green this with a stub that returns a
//! constant or that keys off anything but the address's actual range membership:
//! the file asserts BOTH polarities (blocked ranges → `true`, public addresses →
//! `false`) AND the exact CIDR boundaries (e.g. 172.15/172.32 straddling
//! 172.16/12; 100.63/100.128 straddling 100.64/10), so any single wrong mask,
//! dropped range, or inverted check leaves at least one assertion RED.
//!
//! # AP#18 revert-replay
//!
//! Invert or DROP any one range check in `is_blocked_ip` and a specific case
//! flips RED: drop the 127/8 loopback arm → `sweep_ipv4_loopback_127_8` +
//! `point_table_*`; drop the IPv4-mapped-IPv6 unwrap → `::ffff:127.0.0.1` flips
//! to unblocked (RED) while `::ffff:8.8.8.8` would over-block if the unwrap is
//! replaced by a blanket mapped-block; widen 172.16/12 to 172/8 → the
//! `172.15.255.255` / `172.32.0.0` boundary allow-assertions flip RED; drop the
//! 169.254/16 link-local arm → the 169.254.169.254 cloud-metadata case flips.
//! Each blocked/allowed pair is an independent revert-replay probe.
//!
//! # Proptest note
//!
//! SEC-4's witness brief calls for "proptest over each CIDR block." `proptest` is
//! NOT a dev-dependency of openapp-net, and adding it would (a) be a build-config
//! edit this planning pass forbids and (b) introduce a SECOND compile failure
//! that muddies the single-cause compile-gap RED above. Instead this file encodes
//! the same property — "∀ ip ∈ block, is_blocked_ip(ip); ∄ public ip blocked" —
//! as DETERMINISTIC, dependency-free sweeps: each blocked CIDR is swept with a
//! spread of interior addresses plus its network + last address, and the public
//! set + the just-outside boundary addresses are swept for the `false` polarity.
//! The property coverage is equivalent and hermetic.
//!
//! # DO NOT "fix" this test
//!
//! DO NOT `#[ignore]` it, delete it, comment it out, or weaken/invert any
//! assertion. Its RED status is the executable acceptance gate for SEC-4, not a
//! CI failure to be cleaned up. It flips GREEN only when the real production
//! predicate lands (AP#18: reverting that predicate must re-RED it). Read this
//! banner before assuming the test is broken.
//!
//! # Registry
//!
//! Registry pointer:
//! $WORKTREE/docs/build/phase7.4-security/INDEX.md

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

// The production predicate under test. ABSENT on the current tree — this `use`
// is the single compile-gap that makes the target RED until SEC-4 lands.
use openapp_net::is_blocked_ip;

// ---------------------------------------------------------------------------
// Constructors + polarity asserts (assert the REAL bool, band-aid-immune).
// ---------------------------------------------------------------------------

fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

#[allow(clippy::too_many_arguments)]
fn v6(a: u16, b: u16, c: u16, d: u16, e: u16, f: u16, g: u16, h: u16) -> IpAddr {
    IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h))
}

/// `::ffff:a.b.c.d` — an IPv4-mapped IPv6 address (`to_ipv6_mapped` keeps the
/// V6 form; the predicate must unwrap it to classify the embedded v4).
fn v4_mapped(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V6(Ipv4Addr::new(a, b, c, d).to_ipv6_mapped())
}

/// `::a.b.c.d` — a DEPRECATED IPv4-compatible IPv6 address: the high 96 bits are
/// zero and the embedded v4 sits in the low 32 bits (distinct from the `::ffff:`
/// mapped form). The predicate must re-check the embedded v4.
fn v4_compat(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V6(Ipv6Addr::new(
        0,
        0,
        0,
        0,
        0,
        0,
        u16::from_be_bytes([a, b]),
        u16::from_be_bytes([c, d]),
    ))
}

/// `2002:AABB:CCDD::` — a 6to4 address encapsulating the site v4 `a.b.c.d` in
/// segments 1-2. The predicate must re-check that embedded v4.
fn sixtofour(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V6(Ipv6Addr::new(
        0x2002,
        u16::from_be_bytes([a, b]),
        u16::from_be_bytes([c, d]),
        0,
        0,
        0,
        0,
        0,
    ))
}

/// `2001:0000:…` — a Teredo address whose obfuscated client v4 (the last 32
/// bits, XOR-inverted per RFC 4380 §4) decodes to `a.b.c.d`. Server bits left 0.
fn teredo(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V6(Ipv6Addr::new(
        0x2001,
        0x0000,
        0,
        0,
        0,
        0,
        !u16::from_be_bytes([a, b]),
        !u16::from_be_bytes([c, d]),
    ))
}

#[track_caller]
fn assert_blocked(ip: IpAddr) {
    assert!(
        is_blocked_ip(ip),
        "expected {ip} to be BLOCKED (is_blocked_ip should return true)"
    );
}

#[track_caller]
fn assert_allowed(ip: IpAddr) {
    assert!(
        !is_blocked_ip(ip),
        "expected {ip} to be ALLOWED (is_blocked_ip should return false)"
    );
}

/// Deterministic octet spread, standing in for a proptest generator.
fn spread(i: u32, mul: u32, add: u32) -> u8 {
    (i.wrapping_mul(mul).wrapping_add(add) % 256) as u8
}

// ---------------------------------------------------------------------------
// CORE: the exact SEC-4 point table (the OWNER-enumerated contract).
// ---------------------------------------------------------------------------

#[test]
fn point_table_blocked_and_allowed() {
    // BLOCKED (true) — the enumerated hostile / non-public set.
    assert_blocked(v4(127, 0, 0, 1)); // IPv4 loopback
    assert_blocked("::1".parse().unwrap()); // IPv6 loopback
    assert_blocked(v4(10, 0, 0, 1)); // private 10/8
    assert_blocked(v4(172, 16, 0, 1)); // private 172.16/12 (low)
    assert_blocked(v4(172, 31, 255, 255)); // private 172.16/12 (high)
    assert_blocked(v4(192, 168, 1, 1)); // private 192.168/16
    assert_blocked(v4(169, 254, 169, 254)); // link-local — cloud metadata
    assert_blocked(v4(100, 64, 0, 1)); // CGNAT 100.64/10
    assert_blocked("fc00::1".parse().unwrap()); // ULA fc00::/7 (fc..)
    assert_blocked("fd00::1".parse().unwrap()); // ULA fc00::/7 (fd..)
    assert_blocked("fe80::1".parse().unwrap()); // IPv6 link-local fe80::/10
    assert_blocked(v4(0, 0, 0, 0)); // IPv4 unspecified
    assert_blocked("::".parse().unwrap()); // IPv6 unspecified
    assert_blocked(v4_mapped(127, 0, 0, 1)); // ::ffff:127.0.0.1 (mapped loopback)

    // ALLOWED (false) — real public addresses.
    assert_allowed(v4(93, 184, 216, 34)); // example.com
    assert_allowed(v4(1, 1, 1, 1)); // Cloudflare DNS
    assert_allowed(v4(8, 8, 8, 8)); // Google DNS
    assert_allowed("2606:4700::".parse().unwrap()); // Cloudflare v6 (2000::/3)
}

// ---------------------------------------------------------------------------
// Property sweeps — ∀ ip ∈ block ⇒ blocked  (deterministic, dependency-free).
// ---------------------------------------------------------------------------

#[test]
fn sweep_ipv4_loopback_127_8() {
    assert_blocked(v4(127, 0, 0, 0)); // network
    assert_blocked(v4(127, 255, 255, 255)); // last
    for i in 0u32..96 {
        assert_blocked(v4(
            127,
            spread(i, 37, 11),
            spread(i, 101, 7),
            spread(i, 211, 3),
        ));
    }
    // Just outside 127/8 is public.
    assert_allowed(v4(126, 255, 255, 255));
    assert_allowed(v4(128, 0, 0, 1));
}

#[test]
fn sweep_ipv4_private_10_8() {
    assert_blocked(v4(10, 0, 0, 0)); // network
    assert_blocked(v4(10, 255, 255, 255)); // last
    for i in 0u32..96 {
        assert_blocked(v4(
            10,
            spread(i, 37, 11),
            spread(i, 101, 7),
            spread(i, 211, 3),
        ));
    }
    // Just outside 10/8 is public.
    assert_allowed(v4(9, 255, 255, 255));
    assert_allowed(v4(11, 0, 0, 1));
}

#[test]
fn sweep_ipv4_private_172_16_12() {
    // 172.16.0.0 – 172.31.255.255 (second octet 16..=31).
    assert_blocked(v4(172, 16, 0, 0)); // network
    assert_blocked(v4(172, 31, 255, 255)); // last
    for b in 16u8..=31 {
        for c in [0u8, 1, 127, 200, 255] {
            for d in [0u8, 1, 128, 255] {
                assert_blocked(v4(172, b, c, d));
            }
        }
    }
    // The 12-bit-mask boundaries are PUBLIC (a too-wide 172/8 mask flips these).
    assert_allowed(v4(172, 15, 255, 255));
    assert_allowed(v4(172, 32, 0, 0));
}

#[test]
fn sweep_ipv4_private_192_168_16() {
    assert_blocked(v4(192, 168, 0, 0)); // network
    assert_blocked(v4(192, 168, 255, 255)); // last
    for i in 0u32..96 {
        assert_blocked(v4(192, 168, spread(i, 101, 7), spread(i, 211, 3)));
    }
    assert_allowed(v4(192, 167, 255, 255));
    assert_allowed(v4(192, 169, 0, 0));
}

#[test]
fn sweep_ipv4_link_local_169_254_16() {
    assert_blocked(v4(169, 254, 0, 0)); // network
    assert_blocked(v4(169, 254, 255, 255)); // last
    assert_blocked(v4(169, 254, 169, 254)); // the cloud-metadata endpoint
    for i in 0u32..96 {
        assert_blocked(v4(169, 254, spread(i, 101, 7), spread(i, 211, 3)));
    }
    assert_allowed(v4(169, 253, 255, 255));
    assert_allowed(v4(169, 255, 0, 0));
}

#[test]
fn sweep_ipv4_cgnat_100_64_10() {
    // 100.64.0.0/10 — shared address space (RFC 6598). Second octet 64..=127.
    assert_blocked(v4(100, 64, 0, 0)); // network
    assert_blocked(v4(100, 127, 255, 255)); // last
    for b in 64u8..=127 {
        assert_blocked(v4(
            100,
            b,
            spread(b as u32, 101, 7),
            spread(b as u32, 211, 3),
        ));
    }
    // The /10 boundaries are PUBLIC.
    assert_allowed(v4(100, 63, 255, 255));
    assert_allowed(v4(100, 128, 0, 0));
}

#[test]
fn ipv4_unspecified_and_broadcast_blocked() {
    assert_blocked(v4(0, 0, 0, 0)); // 0.0.0.0 — unspecified / "this host"
    assert_blocked(v4(255, 255, 255, 255)); // limited broadcast
}

#[test]
fn sweep_ipv6_ula_fc00_7() {
    // fc00::/7 — unique-local (fc.. and fd.. high byte).
    assert_blocked(v6(0xfc00, 0, 0, 0, 0, 0, 0, 0)); // network
    for hi in [0xfc00u16, 0xfc01, 0xfcff, 0xfd00, 0xfd80, 0xfdff] {
        for tail in [0x0000u16, 0x0001, 0x1234, 0xabcd, 0xffff] {
            assert_blocked(v6(hi, 0, 0, 0, 0, 0, 0, tail));
        }
    }
    // fb.. is below the /7, fe.. is above it — both public here (fe80::/10 is
    // handled by the link-local arm, not this one).
    assert_allowed(v6(0xfb00, 0, 0, 0, 0, 0, 0, 1));
}

#[test]
fn sweep_ipv6_link_local_fe80_10() {
    // fe80::/10 — link-local unicast (fe80.. through febf..).
    assert_blocked(v6(0xfe80, 0, 0, 0, 0, 0, 0, 1));
    for hi in [0xfe80u16, 0xfe81, 0xfea0, 0xfebf] {
        for tail in [0x0001u16, 0x1234, 0xabcd, 0xffff] {
            assert_blocked(v6(hi, 0, 0, 0, 0, 0, 0, tail));
        }
    }
}

#[test]
fn ipv6_loopback_and_unspecified_blocked() {
    assert_blocked(v6(0, 0, 0, 0, 0, 0, 0, 1)); // ::1 loopback
    assert_blocked(v6(0, 0, 0, 0, 0, 0, 0, 0)); // :: unspecified
}

#[test]
fn ipv4_mapped_ipv6_unwraps_to_embedded_v4() {
    // ::ffff:a.b.c.d must be classified by its EMBEDDED v4, not blanket-blocked
    // and not blanket-allowed.
    assert_blocked(v4_mapped(127, 0, 0, 1)); // mapped loopback
    assert_blocked(v4_mapped(10, 0, 0, 1)); // mapped private
    assert_blocked(v4_mapped(169, 254, 169, 254)); // mapped metadata
    assert_blocked(v4_mapped(192, 168, 1, 1)); // mapped private

    // Mapped PUBLIC v4 stays allowed (a blanket "block all mapped" flips these).
    assert_allowed(v4_mapped(8, 8, 8, 8));
    assert_allowed(v4_mapped(93, 184, 216, 34));
}

#[test]
fn public_addresses_allowed() {
    // A spread of clearly-public IPv4 across unrelated /8s.
    for ip in [
        v4(93, 184, 216, 34),  // example.com
        v4(1, 1, 1, 1),        // Cloudflare
        v4(8, 8, 8, 8),        // Google
        v4(9, 9, 9, 9),        // Quad9
        v4(208, 67, 222, 222), // OpenDNS
        v4(151, 101, 1, 140),  // Fastly
        v4(199, 232, 0, 1),    // public
        v4(23, 45, 67, 89),    // public
        v4(203, 0, 113, 7),    // TEST-NET-3 (public-classified, not private)
    ] {
        assert_allowed(ip);
    }

    // Public IPv6 (global unicast 2000::/3).
    for ip in [
        v6(0x2606, 0x4700, 0, 0, 0, 0, 0, 0),           // Cloudflare
        v6(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888), // Google
        v6(0x2400, 0xcb00, 0, 0, 0, 0, 0, 0),           // Cloudflare APAC
        v6(0x2620, 0, 0x0ccc, 0, 0, 0, 0, 0x0002),      // Quad9 v6
    ] {
        assert_allowed(ip);
    }
}

// ---------------------------------------------------------------------------
// Broadened SSRF ranges (phase7.4 nit): 0.0.0.0/8 + the IPv6 transition
// addresses (IPv4-compatible ::/96, 6to4 2002::/16, Teredo 2001:0::/32).
// ---------------------------------------------------------------------------

#[test]
fn sweep_ipv4_this_network_0_8() {
    // 0.0.0.0/8 "this network" (RFC 1122). 0.0.0.0 was already blocked as
    // unspecified — these INTERIOR addresses witness the /8 addition specifically
    // (drop the `o[0] == 0` arm and they flip to allowed).
    assert_blocked(v4(0, 0, 0, 1));
    assert_blocked(v4(0, 255, 255, 255)); // last
    for i in 0u32..96 {
        assert_blocked(v4(
            0,
            spread(i, 37, 11),
            spread(i, 101, 7),
            spread(i, 211, 3),
        ));
    }
    // Just outside 0/8 is public.
    assert_allowed(v4(1, 0, 0, 1));
}

#[test]
fn ipv6_ipv4_compatible_deprecated_reclassifies_embedded_v4() {
    // `::a.b.c.d` must be classified by its EMBEDDED v4, not blanket-anything.
    assert_blocked(v4_compat(10, 0, 0, 1)); // private embedded
    assert_blocked(v4_compat(169, 254, 169, 254)); // cloud-metadata embedded
    assert_blocked(v4_compat(127, 0, 0, 1)); // loopback embedded
                                             // A PUBLIC embedded v4 stays allowed (a blanket ::/96 block would flip these).
    assert_allowed(v4_compat(8, 8, 8, 8));
    assert_allowed(v4_compat(93, 184, 216, 34));
}

#[test]
fn ipv6_6to4_2002_16_reclassifies_embedded_v4() {
    // 2002::/16 wraps a site v4 in segments 1-2 — re-check it.
    assert_blocked(sixtofour(10, 0, 0, 1)); // 2002:0a00:0001::
    assert_blocked(sixtofour(192, 168, 1, 1));
    assert_blocked(sixtofour(169, 254, 169, 254));
    // A 6to4 wrapping a PUBLIC v4 stays allowed.
    assert_allowed(sixtofour(8, 8, 8, 8)); // 2002:0808:0808::
    assert_allowed(sixtofour(93, 184, 216, 34));
}

#[test]
fn ipv6_teredo_2001_0_32_reclassifies_embedded_client_v4() {
    // 2001:0000::/32 — the obfuscated client v4 (last 32 bits, XOR-inverted)
    // decodes to the endpoint; re-check it.
    assert_blocked(teredo(10, 0, 0, 1));
    assert_blocked(teredo(192, 168, 1, 1));
    assert_blocked(teredo(169, 254, 169, 254));
    // A Teredo wrapping a PUBLIC client stays allowed.
    assert_allowed(teredo(8, 8, 8, 8));
    assert_allowed(teredo(1, 1, 1, 1));
}
