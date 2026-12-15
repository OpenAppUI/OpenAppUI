//! **Phase 6.6 stream E (card E1) — `PathBuilder` / `PathSegment` feature-
//! INDEPENDENT behavioral coverage.**
//!
//! The sibling `behav_p66_path_builder_fills_expected_pixels.rs` is gated
//! `#![cfg(all(target_os = "macos", feature = "skia", feature = "__test-support"))]`
//! — it proves `build()` lowers segments into a fillable Skia path, but it
//! NEVER runs under the crate's DEFAULT (no-skia) feature set, so it leaves the
//! following reachable branches uncovered:
//!
//!   - the **no-skia `build()` arm** (`src/path.rs:174-178`): under default
//!     features `build()` discards the segments and returns `Path::new()`. This
//!     arm runs on every default-feature build of the workspace and must not
//!     panic for ANY accumulated segment sequence;
//!   - **empty `build()`** (zero segments) and `Path::new()` — the degenerate
//!     construction that ships in Phase 0;
//!   - the **segment IR** (`PathSegment`) accumulation contract that is
//!     feature-independent by design (the doc at `src/path.rs:58-65` promises
//!     `PathBuilder` and `Path` round-trip in BOTH feature sets) — exercised
//!     here via the `Debug`/`Clone`/`PartialEq` observables the enum derives;
//!   - **close-before-move_to** and other malformed orderings, which the
//!     builder must accept WITHOUT panicking (it is a dumb accumulator; geometry
//!     validity is Skia's concern, not the builder's).
//!
//! These are real behavioral observables (a constructed `Path`/`PathBuilder`,
//! the derived `PartialEq` on the IR), NOT source strings — band-aid-immune per
//! AP#15. The file is INTENTIONALLY ungated so it runs under the default
//! (no-skia) feature set, which is exactly the arm the skia-gated sibling cannot
//! reach.
//!
//! Run:
//! ```text
//! cargo test -p openapp-paint --test behav_p66_path_builder_segment_ir_totality
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_paint::{Path, PathBuilder, PathSegment};

const P0: Point = openapp_geo::space::Point::new(10.0, 20.0);
const P1: Point = openapp_geo::space::Point::new(30.0, 40.0);
const P2: Point = openapp_geo::space::Point::new(50.0, 60.0);

// ── (1) Empty construction never panics; default == new. ──────────────────

#[test]
fn empty_builder_and_path_construct() {
    // The Phase-0 degenerate path: no segments at all.
    let _empty_path: Path = PathBuilder::new().build();
    let _new_path: Path = Path::new();
    let _default_path: Path = Path::default();
    // A defaulted builder builds identically (no segments).
    let _from_default: Path = PathBuilder::default().build();
    // Reaching here means none of the four constructions panicked.
}

// ── (2) The no-skia / general build() arm total-izes over ANY ordering. ───
//
// Under the crate's DEFAULT feature set this runs `build()`'s
// `#[cfg(not(feature = "skia"))]` arm; under `--features skia` it runs the
// lowering arm. EITHER way, building must not panic for ANY accumulated
// sequence — including malformed orderings (close before move_to, trailing
// control points) that no valid SVG would emit. The builder is a dumb
// accumulator: it must accept everything and defer validity to the renderer.

#[test]
fn build_does_not_panic_for_any_segment_ordering() {
    // close BEFORE move_to — a malformed ordering the builder must still accept.
    let _ = PathBuilder::new().close().line_to(P1).build();

    // a lone control curve with no starting move_to.
    let _ = PathBuilder::new().quad_to(P0, P1).build();
    let _ = PathBuilder::new().cubic_to(P0, P1, P2).build();

    // a full well-formed triangle.
    let _ = PathBuilder::new()
        .move_to(P0)
        .line_to(P1)
        .line_to(P2)
        .close()
        .build();

    // repeated closes, repeated moves, interleaved curves.
    let _ = PathBuilder::new()
        .move_to(P0)
        .close()
        .close()
        .move_to(P1)
        .quad_to(P2, P0)
        .cubic_to(P1, P2, P0)
        .close()
        .build();

    // NaN / infinite coordinates — the builder stores them verbatim and build()
    // must not panic on them (Skia tolerates them; the no-skia arm ignores them).
    let nan =
        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(f32::NAN, f32::INFINITY);
    let _ = PathBuilder::new().move_to(nan).line_to(nan).close().build();
}

// ── (3) The `rect` convenience expands to the documented 5-segment subpath. ──
//
// `rect` is a pure feature-independent IR transform (`src/path.rs:126-136`):
// move_to TL, three line_to around the corners, close. We cannot read the
// private `segments` field, so reconstruct the SAME sequence by hand via the
// primitive mutators and assert the two builders are `PartialEq`-equal — a
// behavioral proof of the corner math that does NOT touch Skia.

#[test]
fn rect_expands_to_the_documented_corner_walk() {
    let rect = openapp_geo::space::Rect::<openapp_geo::space::Committed> {
        origin: openapp_geo::space::Point::new(5.0, 7.0),
        size: Size {
            width: 40.0,
            height: 25.0,
        },
    };
    let via_helper = PathBuilder::new().rect(rect);

    let x = rect.origin.x;
    let y = rect.origin.y;
    let w = rect.size.width;
    let h = rect.size.height;
    let by_hand = PathBuilder::<openapp_geo::space::Committed>::new()
        .move_to(openapp_geo::space::Point::new(x, y))
        .line_to(openapp_geo::space::Point::new(x + w, y))
        .line_to(openapp_geo::space::Point::new(x + w, y + h))
        .line_to(openapp_geo::space::Point::new(x, y + h))
        .close();

    // PathBuilder derives Clone+Debug; it does NOT derive PartialEq, but its
    // Debug rendering is a faithful, total projection of the accumulated
    // Vec<PathSegment> (PathSegment DOES derive PartialEq + Debug). Comparing
    // the Debug strings proves the helper accumulated the EXACT same IR.
    assert_eq!(
        format!("{via_helper:?}"),
        format!("{by_hand:?}"),
        "PathBuilder::rect must accumulate move_to TL → 3×line_to → close"
    );
}

// ── (4) The PathSegment IR is a feature-independent value type. ───────────
//
// The doc promises the IR round-trips in BOTH feature sets. Exercise the
// derived Clone / Copy / Debug / PartialEq observables directly: equal variants
// compare equal, distinct variants compare unequal, and the curve variants
// carry their named fields.

#[test]
fn path_segment_ir_is_a_value_type() {
    let mv = PathSegment::MoveTo(P0);
    let ln = PathSegment::LineTo(P1);
    let q = PathSegment::QuadTo { ctrl: P0, to: P1 };
    let c = PathSegment::CubicTo {
        c1: P0,
        c2: P1,
        to: P2,
    };
    let close: PathSegment = PathSegment::Close;

    // Copy + Clone + PartialEq: a copy equals its source.
    assert_eq!(mv, mv);
    assert_eq!(q, q.clone());
    assert_eq!(c, c);
    assert_eq!(close, PathSegment::Close);

    // Distinct variants are unequal.
    assert_ne!(mv, ln);
    assert_ne!(q, c);
    assert_ne!(PathSegment::MoveTo(P0), PathSegment::MoveTo(P1));

    // The QuadTo named fields are carried verbatim.
    if let PathSegment::QuadTo { ctrl, to } = q {
        assert_eq!(ctrl, P0);
        assert_eq!(to, P1);
    } else {
        panic!("QuadTo destructure failed");
    }

    // Debug is non-empty (used by the rect-expansion assertion above).
    assert!(!format!("{mv:?}").is_empty());
}

// ── (5) Building twice from a cloned builder is deterministic. ────────────
//
// PathBuilder derives Clone; building a clone and building the original must
// both succeed (the move-by-value `build` consumes `self`, so a clone is the
// only way to build the same accumulation twice). Confirms `build()` has no
// hidden interior-mutability surprise.

#[test]
fn cloned_builder_builds_independently() {
    let base = PathBuilder::new().move_to(P0).line_to(P1).close();
    let a = base.clone();
    let b = base;
    let _path_a: Path = a.build();
    let _path_b: Path = b.build();
    // Both builds completed without panic from the same accumulated IR.
}
