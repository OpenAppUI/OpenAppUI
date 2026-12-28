//! ════════════════════════════════════════════════════════════════════════
//! LANDED — acceptance witness for the Phase 7.7 (Grid
//! Substrate) grid-engine SPAN-AWARE LAYOUT surface (GR2).
//! ════════════════════════════════════════════════════════════════════════
//!
//! **GREENED by phase7.7 p7-7-15 (GR2 — span-aware layout resolution in
//! `engine/window.rs` consulting GR1 merge records).** (Card-id normalized: the
//! original banner carried the pre-INDEX alias `p7-7-14`; per the INDEX card-id
//! alias table, banner `p7-7-14` → canonical `p7-7-15`.) This file lands on the
//! phase branch `phase7.7-grid-plan` UN-`#[ignore]`'d. It was authored RED (a
//! falsifiable, executable acceptance gate proving the documented-but-absent
//! span-aware resolution surface genuinely did not exist yet) and is KEPT as a
//! LANDED regression: the source-presence guards below pin the spec'd public
//! signatures, and the BEHAVIORAL section at the bottom drives the real
//! production path. DO NOT add `#[ignore]`, delete this file, comment it out, or
//! weaken/invert its assertions.
//!
//! ── Why SOURCE-PRESENCE (not behavioral) at planning time ──
//! You cannot call a nonexistent symbol in compiling code; naming the absent
//! `resolve_span` / `span_rect` (or the `Cell` they range over) is a COMPILE
//! error, and a compile error is the WRONG-reason RED (it never runs to assert
//! a downstream observable). Per the house AP#15 source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests are the point"; memory
//! `feedback_ap15_red_witness_idiom`; sibling witnesses
//! `spec_red_gr2_grid_window_2d.rs` / `spec_red_gr2_axis_metrics_prefix_sum.rs`),
//! this witness instead reads the `openapp-grid` SOURCE at runtime via
//! `std::fs`, STRIPS `//` and `/* */` comments first (so a doc-comment MENTION
//! of the spec cannot false-GREEN it), normalizes whitespace (so rustfmt
//! line-wrapping cannot break the match), and asserts the FULL spec'd
//! signatures are present. It references NO `openapp-grid` symbol (only
//! `std::fs` + `env!`), so it COMPILES and RUNS today, and FAILS today at the
//! genuine presence assertion because the engine tier is genuinely absent —
//! NOT a compile error, NOT a missing-file panic (an absent `src/` tree yields
//! an empty corpus so the assertion fails with a clear message).
//!
//! ── The BEHAVIORAL target the EXECUTION card additionally proves ──
//! Once the types can compile, GR2's companion behavioral witness drives the
//! REAL production path and asserts REAL `Cell` / `Rect` observables
//! (band-aid-immune — not a return-flag proxy). Given a merge anchored at
//! `(2, 2)` spanning to `(3, 3)` (from GR1's merge records) over a 20px-uniform
//! grid (both axes `default_extent = 20.0`):
//!
//!   resolve_span(CellAddr::new(3, 3)) == CellAddr::new(2, 2)
//!       // any interior coordinate of the merge maps to its ANCHOR cell —
//!       // the hit-resolution + focus-routing observable.
//!   resolve_span(CellAddr::new(2, 2)) == CellAddr::new(2, 2)
//!       // the anchor resolves to itself (idempotent).
//!   span_rect(CellAddr::new(2, 2))
//!       == openapp_geo::space::Rect::new(40.0, 40.0, 40.0, 40.0)
//!       // the UNION rect covering (2,2)..=(3,3): origin (2*20, 2*20)=(40,40),
//!       // size 2 tracks × 2 tracks = 40×40 — the merged paint/selection-fill
//!       // rectangle, NOT a single 20×20 cell. `cell_rect` on any member of the
//!       // merge returns this same merged union.
//!
//! That behavioral witness CANNOT be authored here (the types do not compile
//! yet); THIS file pins ONLY the public API-surface shape the behavioral test
//! needs to exist before it can be written.
//!
//! ── Dependency (deferred-authoring honesty) ──
//! Span-aware resolution CONSULTS GR1's span/merge-record surface (per-merge
//! anchor + extent records on `GridModel`). The BEHAVIORAL witness above must
//! be authored against the post-GR1 tree once that surface lands. THIS
//! source-presence witness is dependency-free: it reads source strings only, so
//! it legitimately compiles + runs + stays RED today regardless of GR1's
//! landing order — it pins the `engine/window.rs` span-resolution signatures
//! p7-7-15 must land.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (ground-truth RE-DERIVED on this tree against HEAD)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Target home (absent today): `crates/openapp-grid/src/engine/window.rs`. The
//! `openapp-grid` crate exists ONLY as a scaffold: `src/lib.rs` is a doc-only
//! stub with no `engine` module, and `src/engine/` does not exist. A recursive
//! scan of `openapp-grid/src/` for `fn resolve_span` / `fn span_rect` returns
//! nothing. There is NO span-aware layout resolution anywhere in the tree today
//! — TableView (`crates/openapp-widgets/src/table_view.rs`) and VirtualList
//! (`crates/openapp-widgets/src/virtual_list/widget.rs`) have no cell-merge
//! concept at all. (Re-derived 2026-07-23.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay (the band-aid-immune part)
//! ────────────────────────────────────────────────────────────────────────
//!
//! When p7-7-15 lands `resolve_span` + `span_rect` (with their spec'd `Cell`
//! parameter / `Cell` + `Rect` return types), these assertions flip GREEN.
//! Reverting that production code — removing either fn or narrowing its spec'd
//! signature — must RE-RED this witness. That is the falsifiable acceptance
//! gate: the assertions track genuine API-presence in source, not a
//! return-value / trace / `NextWake` proxy. Comment-stripping ensures a
//! doc-comment mention of the future API alone cannot green it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. This witness has GREENED (p7-7-15 landed the real production
//! wiring) and is KEPT as a LANDED regression guard — reverting or narrowing
//! `resolve_span` / `span_rect` (structural) or breaking the interior→anchor
//! resolution / union-rect geometry (behavioral) must RE-RED it. It is NOT a CI
//! failure to be "fixed" by editing the test.
//!
//! ── Registry ──
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR2 (p7-7-15).
//! ════════════════════════════════════════════════════════════════════════

use std::path::Path;

/// Recursively collect the `.rs` source of the `openapp-grid` crate (relative
/// to this crate's manifest dir), so the span-resolution API is seen whether
/// the maker homes it in `src/engine/window.rs` (the spec'd path) or an
/// adjacent `src/engine/span.rs` / `mod.rs`. An ABSENT `src/` tree yields an
/// EMPTY string (NOT a panic) so the presence assertions fail at the assertion
/// with a clear message rather than an `unwrap` panic — right-reason RED
/// discipline: fail at the downstream assertion, never at setup.
fn collect_grid_src(dir: &Path, out: &mut String) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_grid_src(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(contents) = std::fs::read_to_string(&path) {
                    out.push_str(&contents);
                    out.push('\n');
                }
            }
        }
    }
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of the span surface cannot false-GREEN the
/// presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd signatures contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to rustfmt line-wrapping / multi-line generic bounds in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of the whole `openapp-grid`
/// `src/` tree.
fn grid_src_norm() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut combined = String::new();
    collect_grid_src(Path::new(&src_dir), &mut combined);
    normalize_ws(&strip_comments(&combined))
}

/// The normalized signature window from `needle` (an `fn <name>` head) up to
/// the method body's opening `{` — or 200 chars if no brace follows. An absent
/// `needle` yields an EMPTY window so `.contains(...)` fails at the assertion.
/// Tolerant of a `&self` / `&mut self` receiver prefix (the spec notation omits
/// the receiver) while still pinning the spec'd param + return type.
fn sig_window<'a>(norm: &'a str, needle: &str) -> &'a str {
    match norm.find(needle) {
        Some(start) => {
            let rest = &norm[start..];
            let end = rest.find('{').unwrap_or_else(|| rest.len().min(200));
            &rest[..end]
        }
        None => "",
    }
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-15): span-aware layout resolution — `resolve_span`
// maps ANY cell in a merged region to the merge's ANCHOR cell (the
// hit-resolution + focus-routing observable). Consulting GR1's merge records,
// an interior coord of the (2,2)..=(3,3) merge resolves to `Cell { 2, 2 }`.
// On HEAD `openapp-grid` is a scaffold: no `resolve_span` anywhere in `src/`.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn resolve_span_maps_interior_cell_to_anchor_present() {
    let norm = grid_src_norm();

    let sig = sig_window(&norm, "fn resolve_span");
    assert!(
        !sig.is_empty(),
        "phase7.7 p7-7-15 (GR2): span-aware layout resolution \
         `resolve_span(cell: Cell) -> Cell` is ABSENT — no `fn resolve_span` in \
         `openapp-grid/src/`. It must live in \
         `crates/openapp-grid/src/engine/window.rs` and consult GR1's merge \
         records to map any interior cell of a merged region to that merge's \
         ANCHOR cell (the hit-resolution + focus-routing observable). The engine \
         tier does not exist yet — land p7-7-15."
    );
    // Pin the spec'd `Cell` PARAMETER and the `-> Cell` RETURN so a stub taking
    // `(usize, usize)` or returning a bare bool cannot false-GREEN it.
    assert!(
        sig.contains("cell: Cell") && sig.contains("-> Cell"),
        "phase7.7 p7-7-15 (GR2): `resolve_span` must take a `cell: Cell` and \
         return `-> Cell` (the merge's anchor), so `resolve_span(Cell {{ row: \
         3, col: 3 }})` yields `Cell {{ row: 2, col: 2 }}` for the (2,2)..=(3,3) \
         merge. Got fn-resolve_span window: `{sig}`. Land p7-7-15."
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-15): `span_rect` returns the merged UNION rectangle
// for a merge's anchor — the paint + selection-fill geometry. For the
// (2,2)..=(3,3) merge on a 20px-uniform grid this is openapp_geo::space::Rect::new(40,40,40,40),
// NOT a single 20×20 cell. On HEAD: absent.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn span_rect_returns_union_rect_for_anchor_present() {
    let norm = grid_src_norm();

    let sig = sig_window(&norm, "fn span_rect");
    assert!(
        !sig.is_empty(),
        "phase7.7 p7-7-15 (GR2): span-aware layout resolution \
         `span_rect(anchor: Cell) -> Rect` is ABSENT — no `fn span_rect` in \
         `openapp-grid/src/`. It must live in \
         `crates/openapp-grid/src/engine/window.rs` and return the merged UNION \
         rectangle covering the whole merged region (the paint + selection-fill \
         + merged `cell_rect` observable). The engine tier does not exist yet — \
         land p7-7-15."
    );
    // Pin the `Cell` anchor and content-space return so a stub
    // returning a bare tuple or a single-cell size cannot false-GREEN it.
    assert!(
        typed_span_signature(sig),
        "phase7.7 p7-7-15 (GR2): `span_rect` must take an `anchor: Cell` and \
         return `-> SpaceRect<Content>` (the union covering the merged region), so \
         `span_rect(Cell {{ row: 2, col: 2 }})` yields the 40×40 rect at \
         (40,40) for the (2,2)..=(3,3) merge — NOT a single 20×20 cell. Got \
         fn-span_rect window: `{sig}`. Land p7-7-15."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL(phase7.7 p7-7-15) — the band-aid-immune acceptance the execution
// card ADDITIONALLY proves once `resolve_span` / `span_rect` compile. These
// drive the REAL production path against GR1's merge records and assert
// COMPUTED `Cell` + `Rect` values (not a signature/return-flag proxy), so a stub
// that merely declares the signatures cannot green them. AP#18 revert-replay
// (each arm re-REDs when its production line is reverted):
//   • replacing `resolve_span`'s `Some(span) => span.anchor` arm with
//     `Some(_) => cell` (echo the query) re-REDs
//     `resolve_span_maps_interior_to_anchor`;
//   • making `span_rect` return `cell_rect(anchor)` (a single 20×20 cell)
//     instead of summing the span extent re-REDs `span_rect_is_merged_union`.
// ════════════════════════════════════════════════════════════════════════════
use openapp_grid::engine::{AxisMetrics, GridWindow};
use openapp_model::CellAddr;
use openapp_model::{CellRect as ModelCellRect, SparseGridModel};

/// The canonical oracle pinned in the witness banner: a merge anchored at
/// `(2, 2)` spanning to `(3, 3)`. Any interior coordinate resolves to the
/// merge's top-left ANCHOR (the hit-resolution + focus-routing observable); the
/// anchor resolves to itself (idempotent). A `Some(_) => cell` echo stub —
/// returning the query unchanged — FAILS the interior arm.
#[test]
fn resolve_span_maps_interior_to_anchor() {
    let model: SparseGridModel = SparseGridModel::new();
    model
        .merge(ModelCellRect {
            r0: 2,
            c0: 2,
            r1: Some(3),
            c1: Some(3),
        })
        .unwrap();

    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 20.0);
    let win = GridWindow::from_axes(&rows, &cols);

    // Interior coordinate → the merge's ANCHOR.
    assert_eq!(
        win.resolve_span(&model, CellAddr::new(3, 3)),
        CellAddr::new(2, 2)
    );
    // The anchor resolves to itself (idempotent).
    assert_eq!(
        win.resolve_span(&model, CellAddr::new(2, 2)),
        CellAddr::new(2, 2)
    );
    // A non-merged cell resolves to itself (identity).
    assert_eq!(
        win.resolve_span(&model, CellAddr::new(9, 9)),
        CellAddr::new(9, 9)
    );
}

/// `span_rect` returns the merged UNION rectangle covering the whole spanned
/// region — 2 tracks × 2 tracks at `(40, 40)` for the `(2,2)..=(3,3)` merge on a
/// 20px-uniform grid — NOT the single 20×20 `cell_rect(2, 2)`. A stub returning
/// `cell_rect(anchor)` (`openapp_geo::space::Rect::new(40, 40, 20, 20)`) FAILS this arm. A
/// non-merged anchor degenerates to its single-cell rect.
#[test]
fn span_rect_is_merged_union() {
    let model: SparseGridModel = SparseGridModel::new();
    model
        .merge(ModelCellRect {
            r0: 2,
            c0: 2,
            r1: Some(3),
            c1: Some(3),
        })
        .unwrap();

    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 20.0);
    let win = GridWindow::from_axes(&rows, &cols);

    // The 2×2-track UNION rect at (40, 40) — divergent from a 20×20 cell.
    assert_eq!(
        win.span_rect(&model, CellAddr::new(2, 2)),
        openapp_geo::space::Rect::new(40.0, 40.0, 40.0, 40.0)
    );
    assert_ne!(
        win.span_rect(&model, CellAddr::new(2, 2)),
        win.cell_rect(2, 2)
    );
    // Any covered member cell yields the SAME union rect as the anchor.
    assert_eq!(
        win.span_rect(&model, CellAddr::new(3, 3)),
        openapp_geo::space::Rect::new(40.0, 40.0, 40.0, 40.0)
    );
    // A non-merged anchor degenerates to its single-cell rect.
    assert_eq!(
        win.span_rect(&model, CellAddr::new(9, 9)),
        win.cell_rect(9, 9)
    );
}

// The merged region is unscrolled content geometry, never a positioned Window rect.
fn typed_span_signature(sig: &str) -> bool {
    sig.trim() == "fn span_rect<C>(&self, model: &SparseGridModel<C>, anchor: CellAddr) -> SpaceRect<Content>"
}

#[test]
fn typed_span_signature_rejects_wrong_space_removed_anchor_and_comment_only() {
    let good = "fn span_rect<C>(&self, model: &SparseGridModel<C>, anchor: CellAddr) -> SpaceRect<Content> {}";
    let sees = |source: &str| {
        let norm = normalize_ws(&strip_comments(source));
        typed_span_signature(sig_window(&norm, "fn span_rect"))
    };
    assert!(sees(good));
    for bad in [
        good.replace("SpaceRect<Content>", "SpaceRect<Window>"),
        good.replace("SpaceRect<Content>", "Rect"),
        good.replace(", anchor: CellAddr", ""),
        good.replace("fn span_rect", "fn removed_span_rect"),
        format!("// {good}"),
        format!("/* {good} */"),
    ] {
        assert!(!sees(&bad), "invalid span signature admitted: {bad}");
    }
}
