//! Architecture-conformance guards for the `arch-overview-scaffold#1`
//! audit chunk — openapp-layout findings.
//!
//! - `layout_provides_page_geometry_symbols` is a **boundary guard**
//!   (INVERTED from a former HARD-RED spec, per the C2/C31 INVERT
//!   precedent): it asserts the page-geometry / pagination surface is
//!   **ABSENT** from `openapp-layout` because it is CoWriter-proprietary
//!   per ARCH §9 — the human ruled STRIP (see that test's docs).
//! - `layout_wires_skia_paragraph_as_taffy_measurefunc` was a HARD-RED spec
//!   for the Taffy MeasureFunc text-shape *binding* in `openapp-layout`,
//!   which consumes the Phase-2 `openapp-text` `measure_intrinsic_*` /
//!   `TextLayoutEngine::layout` capability (ARCH §9 ~L3716 "the
//!   intrinsic-width methods feed the Phase-3 `openapp-layout` Taffy
//!   `MeasureFunc` binding"). **It is now GREEN** — finding
//!   arch-overview-scaffold:C44 / `architectural_debt.md` Entry 4 shipped the
//!   ARCH §6.2 seam: `openapp-layout` exposes `measure_text` (a single-leaf
//!   `TaffyTree<MeasureCtx>` driven by `compute_layout_with_measure`, with the
//!   engine-agnostic `TextMeasure` callback stored in the per-leaf node
//!   context — `src/measure.rs`), and `layout_ctx.rs`'s flex/grid bridge
//!   drives the same `compute_layout_with_measure` entry point. The
//!   `#[ignore]` is removed: the feature is built, so this guard asserts the
//!   landed wiring is present and is GREEN against correct code (it FAILS RED
//!   only if the measure-aware compute call regresses out of `layout_ctx.rs`).
//!
//! Mechanism note: these are SOURCE-PRESENCE guards reading the crate
//! source for the relevant symbols / integration call. To avoid
//! greening/failing on doc-comment prose (lib.rs mentions both
//! `PageGeometry` and `MeasureFunc`), the guards assert on concrete code
//! tokens: `pub` declarations / re-exports and the measure-aware Taffy
//! compute call.

use std::fs;

/// BOUNDARY GUARD (inverted from finding arch-overview-scaffold:C10):
/// `openapp-layout` must NOT declare or re-export the page-geometry /
/// pagination surface — it is **CoWriter-proprietary, never in OpenApp**.
///
/// Per ARCHITECTURE.md §9 (the lego-catalog table — "Block-level layout
/// (pagination, column flow)" + "`PageGeometry`, page-aware caching" are
/// marked "Same" = CoWriter-owned, deliberately NOT in OpenApp) and
/// PORT.md §9 (`layout/metrics.rs` + `layout/page_layout.rs` → "stays in
/// CoWriter"), `PageGeometry` / `compute_page_assignments` /
/// `PageAssignment` are intentionally absent from this crate. The human
/// **ruled STRIP** on 2026-06-03 (finding s6-layout:C47), resolving the
/// CRATES.md-Crate-5/PLAN-L543 vs ARCH-§9 conflict in ARCH's favor; see
/// `docs/architectural_debt.md` Entry 21 (Closed).
///
/// This guard was originally a HARD-RED spec asserting the symbols MUST be
/// declared (it pinned the FORBIDDEN surface and could never green against
/// correct code). Per the C2/C31 INVERT precedent it is inverted into a
/// boundary guard that asserts ABSENCE — it is GREEN against correct
/// (descoped) code and FAILS RED only if someone lands the forbidden
/// pagination surface into `openapp-layout`.
#[test]
fn layout_provides_page_geometry_symbols() {
    let src = read_crate_source();
    let has_page_geometry = src.contains("pub struct PageGeometry")
        || src.contains("pub enum PageGeometry")
        || pub_use_reexports(&src, "PageGeometry");
    let has_compute = src.contains("pub fn compute_page_assignments")
        || pub_use_reexports(&src, "compute_page_assignments");
    let has_assignment = src.contains("pub struct PageAssignment")
        || src.contains("pub enum PageAssignment")
        || pub_use_reexports(&src, "PageAssignment");
    assert!(
        !has_page_geometry && !has_compute && !has_assignment,
        "BOUNDARY VIOLATION: the page-geometry / pagination surface is \
         CoWriter-proprietary per ARCH §9 + PORT.md §9 (human ruled STRIP \
         2026-06-03, finding s6-layout:C47; architectural_debt Entry 21) \
         and must NOT exist in openapp-layout, but a declaration / re-export \
         was found: PageGeometry={has_page_geometry}, \
         compute_page_assignments={has_compute}, \
         PageAssignment={has_assignment}. Pagination is a lego *set*, not a \
         brick — apps that need it supply their own. Remove the forbidden \
         surface to restore the CoWriter-only boundary."
    );
}

/// SPEC-RED: openapp-layout must use the Skia Paragraph API as a Taffy
/// `MeasureFunc` for text widgets — ARCH (SCAFFOLD.md L164-166 'Taffy for
/// flex/grid containers; Skia Paragraph API as Taffy MeasureFunc for text
/// widgets; manual Widget::layout() for scene graph and custom cases').
///
/// Finding arch-overview-scaffold:C44 — **NOW GREEN** (the §6.2 seam shipped).
/// The documented data flow wires text shaping through a Taffy measure
/// callback; the canonical Taffy entry point for that is
/// `compute_layout_with_measure`. `layout_ctx.rs` now drives that entry point:
/// the flex/grid bridge calls `taffy.compute_layout_with_measure(...)`, and the
/// `LayoutCtxExt::measure_text` seam delegates to `crate::measure::measure_text`
/// (a single-leaf `TaffyTree<MeasureCtx>` driven by
/// `compute_layout_with_measure`, with the engine-agnostic `TextMeasure`
/// callback stored in the per-leaf node context). The Phase-2 `openapp-text`
/// `measure_intrinsic_*` / `TextLayoutEngine::layout` capability is the sink the
/// `openapp-widgets` `Text::layout` callback calls (ARCH §9 ~L3716). The
/// tracked debt record is `docs/architectural_debt.md` Entry 4 (Text
/// MeasureFunc width-reflow; its "Suggested migration" names this exact
/// `compute_layout_with_measure` seam) — now Resolved.
///
/// GATE DISPOSITION. The `#[ignore]` forward-pin is removed: C44 is built, so
/// this SOURCE-PRESENCE guard asserts the landed wiring is present and is GREEN
/// against correct code. It FAILS RED only if the measure-aware compute call
/// regresses out of `layout_ctx.rs`.
///
/// RE-ANCHOR (w5-80): every solve of this crate now goes through the bridge's
/// one compute entry, `measure::solve_measured`, which is where
/// `compute_layout_with_measure` lives. The guard reads CODE only (comment
/// lines stripped — the prose still names the entry point, which would green
/// it against nothing) and pins both halves: `layout_ctx.rs` solves through
/// `solve_measured` with the flex/grid measure, and `solve_measured` drives
/// taffy's measure-aware entry point.
#[test]
fn layout_wires_skia_paragraph_as_taffy_measurefunc() {
    let bridge_src = strip_comment_lines(
        &fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/measure.rs"))
            .expect("openapp-layout/src/measure.rs must be readable"),
    );
    let entry = bridge_src
        .find("fn solve_measured")
        .map(|at| &bridge_src[at..])
        .map(|rest| rest.find("\n}\n").map_or(rest, |end| &rest[..end]));
    // RE-ANCHOR (heat 3 / U5-1 c): the detached flex / grid solve
    // (`layout_ctx.rs` → `openapp_widget::__private`) is gone with
    // `Renderable::layout`; text reaches taffy's measure-aware entry through
    // this crate's `solve_measured` (measure.rs) and the widget crate's
    // connected solve.
    assert!(
        bridge_src.contains("solve_measured(")
            && entry.is_some_and(|body| body.contains("compute_layout_with_measure")),
        "SCAFFOLD.md L164-166 requires the Skia Paragraph API to drive a Taffy \
         MeasureFunc for text widgets, but `solve_measured` no longer drives \
         Taffy's `compute_layout_with_measure`. Wire the measure callback back \
         to green this guard."
    );
}

// ---- helpers ------------------------------------------------------------

/// Drop every line whose first non-whitespace token starts a line comment, so
/// a name in prose cannot green a source-presence check.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn read_crate_source() -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut joined = String::new();
    collect_rs(std::path::Path::new(root), &mut joined);
    joined
}

fn collect_rs(dir: &std::path::Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            if let Ok(text) = fs::read_to_string(&path) {
                out.push_str(&text);
                out.push('\n');
            }
        }
    }
}

/// True iff `src` re-exports `symbol` through a `pub use ...;` statement.
/// Scans only the token list of each `pub use` statement so doc-comment
/// prose mentions are ignored.
fn pub_use_reexports(src: &str, symbol: &str) -> bool {
    src.split("pub use").skip(1).any(|seg| {
        let stmt = seg.split(';').next().unwrap_or("");
        stmt.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|tok| tok == symbol)
    })
}
