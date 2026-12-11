//! ARCH §6.3 anti-drift guards for arch-s6-layout#2 — `SceneView` ships NO
//! `preferred_size` intrinsic-sizing override in `openapp-scene`.
//!
//! (Filename uses `_2` rather than the `#2` chunk id because `#` is not a legal
//! Rust crate identifier for an integration-test target.)
//!
//! History + polarity. These two guards were authored (2026-05-31) as SPEC-RED
//! source-presence assertions pinning a `SceneView::preferred_size` seam that
//! an early §6.3 "Manual Layout" sketch documented as
//! `self.preferred_size.unwrap_or(constraints.max)`. The full §1–18
//! conformance audit RETRACTED that seam: `docs/ARCHITECTURE.md` §6.3 (commit
//! 83f486a30, "docs(arch): reconcile §6/§7 — conformance audit batch 2") now
//! shows the layout body as `c.constrain(c.max)` with the note *"v0.1 ships no
//! intrinsic-sizing override"*, and ruled the code (which never had the field)
//! CANONICAL. This is not a v0.2 deferral — no `preferred_size` /
//! intrinsic-sizing item is scheduled in `docs/PLAN_V0_2.md` or
//! `docs/FUTURE_FEATURES.md`; the override is permanently out of v0.1 scope.
//!
//! So the guards are INVERTED to GREEN anti-drift absence guards (the "gap is
//! not a field" precedent in `crates/openapp-style/tests/misc_4/spec_red_arch_s6_layout_2.rs`):
//! `scene_view.rs` must carry NO `preferred_size` field/seam. They go RED again
//! if the retracted intrinsic-sizing override is re-introduced. If a future
//! architecture genuinely adds a `preferred_size` seam, BOTH §6.3 and these
//! guards must be updated together.
//!
//! Mechanism: SOURCE-PRESENCE. `preferred_size` is ABSENT from the struct and
//! the `layout` body, so we read the owning source file and assert the
//! retracted expression stays absent.

use std::fs;

/// Reads the owning source file relative to this crate's manifest dir.
fn scene_view_src() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/scene_view.rs"))
        .expect("scene_view.rs must be readable from openapp-scene/src")
}

// ANTI-DRIFT: SceneView<N>::layout carries NO `preferred_size` seam — ARCH §6.3 (retracted)
//
// ARCHITECTURE.md §6.3 "Manual Layout" now documents that
// `SceneView<N: SceneNode>` bypasses Taffy with a layout body of
// `c.constrain(c.max)` and the explicit note "v0.1 ships no intrinsic-sizing
// override" (commit 83f486a30 retracted the earlier
// `self.preferred_size.unwrap_or(constraints.max)` sketch). The shipped code
// (crates/openapp-scene/src/scene_view.rs) hard-codes `c.constrain(c.max)` and
// has NO `preferred_size` mechanism — no field, no setter, no `unwrap_or` over a
// preferred size — and was ruled canonical. This guard pins that: a SceneView
// requests no intrinsic size; it always fills the parent's max. Adding a
// `preferred_size` seam must reconcile §6.3 + this guard together.
#[test]
fn scene_view_layout_has_no_preferred_size_per_arch_6_3() {
    let src = scene_view_src();
    assert!(
        !src.contains("preferred_size"),
        "ARCH §6.3 (reconciled by commit 83f486a30) rules `SceneView::layout` \
         returns `c.constrain(c.max)` with NO intrinsic-sizing override — \
         \"v0.1 ships no intrinsic-sizing override\". scene_view.rs must carry \
         no `preferred_size` field/seam (the retracted \
         `self.preferred_size.unwrap_or(constraints.max)` sketch is out of \
         scope, and not scheduled for v0.2). A re-introduced `preferred_size` \
         must reconcile §6.3 + this guard."
    );
}

// ANTI-DRIFT: no `preferred_size.unwrap_or(...)` drives the layout return — ARCH §6.3 (retracted)
//
// Belt-and-suspenders companion to the field-absence guard above: the retracted
// expression was specifically `self.preferred_size.unwrap_or(constraints.max)`.
// This pins that the `.unwrap_or(`-over-`preferred_size` shape stays absent, so
// re-adding the seam in either the field form OR only the return-expression form
// is caught.
#[test]
fn scene_view_layout_not_driven_by_preferred_size_unwrap_or_per_arch_6_3() {
    let src = scene_view_src();
    let normalized: String = src.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        !(normalized.contains("preferred_size.unwrap_or")
            || normalized.contains("preferred_size .unwrap_or")),
        "ARCH §6.3 (reconciled by commit 83f486a30) — the layout return is \
         `c.constrain(c.max)`, NOT `self.preferred_size.unwrap_or(constraints.max)` \
         (that intrinsic-sizing seam was retracted and is not scheduled for \
         v0.2). scene_view.rs must not drive its returned size via a \
         `preferred_size.unwrap_or(...)`."
    );
}
