//! §3.1 CONFORMANCE — `BoxConstraints` struct surface.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 lines 122-123:
//!
//! ```text
//! #[derive(Clone, Copy, Debug, PartialEq)]
//! pub struct BoxConstraints { pub min: Size, pub max: Size }
//! ```
//!
//! Note the derive set OMITS `Default` — and the constraints-type doc
//! (`crates/openapp-geo/src/constraints.rs:14-17`) states this is INTENTIONAL:
//!
//! > Unlike the other types in this crate, `BoxConstraints` does not derive
//! > `Default` because there is no obvious sensible default ...
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/constraints.rs:30-36`). GREEN
//! tests. The "no `Default`" assertion is verified by a SOURCE-PRESENCE guard
//! (the `BoxConstraints` `#[derive(...)]` line must NOT list `Default`, and no
//! explicit `impl Default for BoxConstraints` may exist) — copying the shipped
//! `spec_red_*` source-presence idiom so the check has real teeth and catches a
//! future accidental `Default` derive on disk, rather than relying on an unrun
//! doctest — see `conf_boxconstraints_does_not_impl_default`.
//!
//! ════════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED (un-`#[ignore]`'d): the documented RE-EXPORT contract.
//! ════════════════════════════════════════════════════════════════════════════
//! ARCH §3.1 (`docs/ARCHITECTURE.md` L94 + L122-123) states `BoxConstraints` is
//! "re-exported from openapp-platform" alongside the other §3.1 geometry types.
//! But `crates/openapp-platform/src/lib.rs:132` re-exports ONLY
//! `pub use openapp_geo::{Insets, Point, Rect, Size};` — `BoxConstraints` is
//! conspicuously ABSENT, so the doc-asserted re-export contract is NOT met.
//! `conf_boxconstraints_reexported_from_platform` pins this RED via the same
//! SOURCE-PRESENCE idiom as `conf_boxconstraints_does_not_impl_default`: it
//! reads `openapp-platform/src/lib.rs`, strips line-comments, normalizes
//! whitespace, and asserts a `pub use openapp_geo::...BoxConstraints...`
//! re-export is present. It FAILS today and GREENS the moment platform's lib.rs
//! re-exports `BoxConstraints` per the doc.

use openapp_geo::{BoxConstraints, Size};

/// Reads a file relative to this crate's manifest dir (crates/openapp-geo).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// §3.1: `BoxConstraints` has public `min: Size` and `max: Size` fields,
/// constructible by the documented struct literal.
#[test]
fn conf_boxconstraints_public_size_fields() {
    let min = Size {
        width: 10.0,
        height: 10.0,
    };
    let max = Size {
        width: 100.0,
        height: 100.0,
    };
    let c = BoxConstraints { min, max };
    assert_eq!(
        c.min,
        Size {
            width: 10.0,
            height: 10.0
        }
    );
    assert_eq!(
        c.max,
        Size {
            width: 100.0,
            height: 100.0
        }
    );
}

/// §3.1 derive: `Copy`.
#[test]
fn conf_boxconstraints_derives_copy() {
    let c = BoxConstraints {
        min: Size {
            width: 1.0,
            height: 2.0,
        },
        max: Size {
            width: 3.0,
            height: 4.0,
        },
    };
    let d = c; // copy
    assert_eq!(c, d);
    assert_eq!(c.min.width, 1.0);
}

/// §3.1 derive: `Clone`.
#[test]
fn conf_boxconstraints_derives_clone() {
    let c = BoxConstraints {
        min: Size {
            width: 5.0,
            height: 6.0,
        },
        max: Size {
            width: 7.0,
            height: 8.0,
        },
    };
    assert_eq!(c, c.clone());
}

/// §3.1 derive: `Debug` — names the type and both fields.
#[test]
fn conf_boxconstraints_derives_debug() {
    let out = format!(
        "{:?}",
        BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0
            },
            max: Size {
                width: 1.0,
                height: 1.0
            },
        }
    );
    assert!(
        out.contains("BoxConstraints"),
        "Debug must name the type: {out}"
    );
    assert!(out.contains("min"), "Debug must show min: {out}");
    assert!(out.contains("max"), "Debug must show max: {out}");
}

/// §3.1 derive: `PartialEq`.
#[test]
fn conf_boxconstraints_derives_partialeq() {
    let a = BoxConstraints {
        min: Size {
            width: 1.0,
            height: 1.0,
        },
        max: Size {
            width: 2.0,
            height: 2.0,
        },
    };
    let b = a;
    let c = BoxConstraints {
        min: Size {
            width: 1.0,
            height: 1.0,
        },
        max: Size {
            width: 9.0,
            height: 2.0,
        },
    };
    assert_eq!(a, b);
    assert_ne!(a, c);
}

/// §3.1: `BoxConstraints` does NOT derive `Default` — verified by SOURCE-PRESENCE.
///
/// ARCH §3.1 L122-123 spells the derive set as `#[derive(Clone, Copy, Debug,
/// PartialEq)]` — `Default` is deliberately OMITTED (src/constraints.rs:14-16: a
/// zero-min / zero-max default "would silently swallow bugs in callers that
/// forgot to set max").
///
/// A *negative* trait bound (`BoxConstraints: !Default`) cannot be asserted at
/// the type level without `static_assertions` (not a workspace dep), and writing
/// `BoxConstraints::default()` directly would be a missing-method compile error
/// that breaks the WHOLE binary (a false red). So this is a source-presence guard
/// matching the shipped `spec_red_*` idiom: it reads `src/constraints.rs`, strips
/// line-comments (so the module doc's literal `Default` words can't false-green
/// it), isolates the `#[derive(...)]` line that precedes `pub struct
/// BoxConstraints`, and asserts neither that derive line nor any explicit
/// `impl Default for BoxConstraints` introduces `Default`.
///
/// GREEN today (no `Default` on disk); flips RED the moment a `Default` derive or
/// impl is wrongly added.
#[test]
fn conf_boxconstraints_does_not_impl_default() {
    let raw = read_crate_source("src/constraints.rs");

    // Blank comments (the one lexer) so a doc-comment containing the literal word
    // `Default` (the module doc explains WHY it is omitted) cannot false-green the scan.
    let code: String = openapp_test_source::walk::lex(&raw)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned();

    // Precondition: the owning struct exists in the scanned source.
    let struct_marker = "pub struct BoxConstraints";
    let struct_pos = code.find(struct_marker).unwrap_or_else(|| {
        panic!("precondition: `{struct_marker}` should exist in src/constraints.rs (ARCH §3.1 L122-123)")
    });

    // 1) No explicit `impl Default for BoxConstraints`.
    let normalized: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        !normalized.contains("impl Default for BoxConstraints"),
        "ARCH §3.1 L122-123 / src/constraints.rs:14-16: BoxConstraints must NOT \
         impl Default — a zero-min/zero-max default silently swallows caller bugs."
    );

    // 2) The `#[derive(...)]` line immediately preceding `pub struct
    //    BoxConstraints` must NOT list `Default`. Isolate exactly that derive so
    //    other derives elsewhere in the file can't false-green or false-red it.
    let preamble = &code[..struct_pos];
    let derive_pos = preamble.rfind("#[derive(").unwrap_or_else(|| {
        panic!("no #[derive(...)] precedes {struct_marker} in src/constraints.rs")
    });
    let derive_close = preamble[derive_pos..]
        .find(')')
        .map(|off| derive_pos + off)
        .unwrap_or_else(|| {
            panic!("unterminated #[derive( before {struct_marker} in src/constraints.rs")
        });
    let derive_line = &preamble[derive_pos..=derive_close];
    assert!(
        !derive_line.contains("Default"),
        "ARCH §3.1 L122-123: BoxConstraints derive line `{derive_line}` must NOT \
         include `Default` (intentional omission, src/constraints.rs:14-16)."
    );

    // Positive companion fact (behavioral anchor that the `T: Default` probe is
    // real): the sibling §3.1 types DO default to their zero value, isolating
    // BoxConstraints as the single intentional omission.
    fn requires_default<T: Default>() -> T {
        T::default()
    }
    let s: Size = requires_default::<Size>();
    assert_eq!(
        s,
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    assert_eq!(
        <openapp_geo::Point>::default(),
        openapp_geo::Point::new(0.0, 0.0)
    );
    assert_eq!(<openapp_geo::Insets>::default().top, 0.0);
}

// ════════════════════════════════════════════════════════════════════════════
// INTENTIONAL RED — §3.1 re-export contract (BoxConstraints from openapp-platform)
// ════════════════════════════════════════════════════════════════════════════
//
// DOC FEATURE: ARCH §3.1 (docs/ARCHITECTURE.md L94 + L122-123) lists
//   `BoxConstraints` among the §3.1 geometry types "re-exported from
//   openapp-platform". A doc reader who depends on `openapp-platform` should be
//   able to name `openapp_platform::BoxConstraints`.
//
// CODE GAP: `crates/openapp-platform/src/lib.rs:132` declares
//   `pub use openapp_geo::{Insets, Point, Rect, Size};` — it re-exports the
//   FOUR siblings but OMITS `BoxConstraints`. So the doc-asserted re-export is
//   not on the public surface; the doc and code DIVERGE.
//
// RED FORM (AP#15 canonical SOURCE-PRESENCE for an ABSENT symbol, per precedent
//   crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs): we
//   read `openapp-platform/src/lib.rs` from disk (this test crate is
//   `openapp-geo`, so we walk up one dir from CARGO_MANIFEST_DIR to the
//   `crates/` root, then into `openapp-platform`), strip line-comments (so a
//   doc-comment mentioning `BoxConstraints` cannot false-green it), normalize
//   whitespace, and assert a `pub use openapp_geo::` re-export naming
//   `BoxConstraints` is present. Source-presence references no platform symbols,
//   so this file always COMPILES and stays feature-independent (we deliberately
//   do NOT add `openapp-platform` as a dev-dependency — naming
//   `openapp_platform::BoxConstraints` in compiling code would be a missing-item
//   error that breaks the whole binary, a false red).
//
// GREENS WHEN: `openapp-platform/src/lib.rs` re-exports `BoxConstraints` from
//   `openapp_geo` (e.g. `pub use openapp_geo::{BoxConstraints, Insets, Point,
//   Rect, Size};`) so the documented §3.1 re-export contract is honored.

/// Reads `crates/openapp-platform/src/<relative_path>` from disk by walking up
/// from this crate's manifest dir (`crates/openapp-geo`) to the `crates/` root.
fn read_platform_source(relative_path: &str) -> String {
    // CARGO_MANIFEST_DIR = <repo>/crates/openapp-geo → parent = <repo>/crates.
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let crates_root = manifest
        .parent()
        .expect("openapp-geo manifest dir should have a `crates/` parent");
    let abs = crates_root.join("openapp-platform").join(relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read platform source {}: {e}", abs.display()))
}

/// **§3.1 (ARCH L94 + L122-123) — `BoxConstraints` is re-exported from
/// `openapp-platform`.** SOURCE-PRESENCE RED today: `openapp-platform/src/lib.rs:132`
/// re-exports only `{Insets, Point, Rect, Size}` from `openapp_geo`, so the
/// comment-stripped, whitespace-normalized platform source contains no
/// `pub use openapp_geo::...BoxConstraints...` re-export. GREENS when platform
/// re-exports `BoxConstraints` per the doc. Not faked: asserts a `pub use
/// openapp_geo::` line that NAMES `BoxConstraints`, not a bare
/// `contains("BoxConstraints")` (which a doc-comment could satisfy — defeated by
/// `strip_line_comments`).
#[test]
fn conf_boxconstraints_reexported_from_platform() {
    let raw = read_platform_source("src/lib.rs");

    // Strip line-comments (// , /// , //!) so a doc-comment naming
    // `BoxConstraints` cannot false-green the scan.
    let lexed = openapp_test_source::walk::lex(&raw).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let norm: String = code.split_whitespace().collect::<Vec<_>>().join(" ");

    // Precondition: the platform lib DOES re-export the sibling §3.1 geometry
    // types from openapp_geo — proving the scan targets the right surface and
    // that a real re-export line exists for BoxConstraints to join.
    assert!(
        norm.contains("pub use openapp_geo :: { Insets , Point , Rect , Size }")
            || norm.contains("pub use openapp_geo::{Insets, Point, Rect, Size}")
            || (norm.contains("pub use openapp_geo")
                && norm.contains("Size")
                && norm.contains("Point")),
        "precondition: openapp-platform/src/lib.rs should re-export the §3.1 \
         geometry siblings from openapp_geo (ARCH §3.1 L122-123); scanned source \
         did not contain a `pub use openapp_geo::{{...}}` re-export"
    );

    // The contract: that re-export set must NAME `BoxConstraints`. Isolate each
    // `pub use openapp_geo` statement and require one of them to mention
    // `BoxConstraints` so an unrelated `pub use openapp_geo::Foo` elsewhere
    // cannot false-green it.
    let reexports_box = code
        .lines()
        .filter(|l| {
            let n = l.split_whitespace().collect::<Vec<_>>().join(" ");
            n.contains("pub use openapp_geo")
        })
        .any(|l| l.contains("BoxConstraints"));

    assert!(
        reexports_box,
        "ARCH §3.1 (docs/ARCHITECTURE.md L94 + L122-123): `BoxConstraints` must \
         be re-exported from `openapp-platform`, but openapp-platform/src/lib.rs:132 \
         re-exports only `{{Insets, Point, Rect, Size}}` from openapp_geo — \
         `BoxConstraints` is ABSENT from every `pub use openapp_geo::...` line. \
         Greens when platform adds `BoxConstraints` to its openapp_geo re-export."
    );
}
