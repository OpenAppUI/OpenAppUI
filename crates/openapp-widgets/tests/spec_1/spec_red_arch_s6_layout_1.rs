//! HARD-RED architecture-conformance guard for the `arch-s6-layout#1`
//! audit chunk — the "Column, Row, and Grid are thin wrappers over
//! `LayoutCtx::flex()` / `LayoutCtx::grid()`, no privileged path"
//! invariant (ARCHITECTURE.md §6.1 L2001).
//!
//! SOURCE-PRESENCE checks: read the owning widget sources and assert the
//! documented structure. Compile today, FAIL today (Grid widget absent;
//! Container does manual padding math instead of delegating to the
//! LayoutCtx builders), green when the docs are honored.

use std::fs;

fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

// SPEC-RED: a built-in `Grid` container widget exists — ARCH §6.1 L2001
//
// ARCHITECTURE.md §6.1: "user-defined widgets ... compose flex and grid
// the same way `Column`, `Row`, and `Grid` do internally. The framework's
// built-in containers are thin wrappers over these same
// `LayoutCtx::flex()` / `LayoutCtx::grid()` builders." Column and Row
// ship as widgets, but there is NO `Grid` widget anywhere in
// openapp-widgets/src (only the `GridBuilder` / `GridTrack` builder API
// lives in openapp-layout). A `Grid` struct using `ctx.grid()` is the
// documented built-in container. Greens when the Grid widget is added.
#[test]
fn grid_container_widget_exists() {
    // Scan the whole widgets src tree for a `struct Grid` definition.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut found = false;
    let mut scanned = Vec::new();
    for entry in fs::read_dir(dir).expect("read src dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let body = fs::read_to_string(&path).expect("read rs file");
            scanned.push(path.file_name().unwrap().to_string_lossy().to_string());
            // Match `struct Grid` as a whole word (avoid `GridTrack`,
            // `GridBuilder`, `GridView`, etc.).
            if body.contains("struct Grid ")
                || body.contains("struct Grid<")
                || body.contains("struct Grid{")
                || body.contains("struct Grid;")
                || body.contains("struct Grid\n")
            {
                found = true;
                break;
            }
        }
    }
    assert!(
        found,
        "ARCH §6.1 L2001 lists `Grid` among the built-in container widgets \
         that thinly wrap `LayoutCtx::grid()`; no `struct Grid` exists in \
         openapp-widgets/src. Scanned: {scanned:?}"
    );
}

// CONFORMANCE: Container expresses layout DECLARATIVELY — ARCH §6.1 (L2718)
//
// The old form of this test grepped Container source for `ctx.flex(` /
// `ctx.grid(` on the premise that built-in containers are RUNTIME wrappers
// that call the LayoutCtx flex/grid builders themselves. That premise is
// STALE since Phase 4.15. ARCHITECTURE.md §6.1 (L2718) now says built-in
// containers "express their layout **declaratively**: `Column` / `Row` …
// emit a `TaffyStyleContribution::FlexContainer` … and the connected shadow
// Taffy tree positions their children (§6.5) — the containers no longer place
// children themselves." The `ctx.flex()` / `ctx.grid()` builders are the
// MANUAL escape hatch for CUSTOM widgets that opt out of the declarative
// path (§6.1 L2693–2716) — the built-in containers do NOT use it.
//
// Accordingly Container declares its layout via `taffy_style_contribution`,
// returning `TaffyStyleContribution::FillContainer { padding, align, … }`
// (container.rs:869–885); the reconciler resolves that contribution and the
// single Taffy solve places the child inside the padded content box. The
// "no privileged path" invariant still holds — user widgets and built-in
// widgets both feed the SAME shadow Taffy tree — but through the declarative
// contribution, not a per-container `ctx.flex(..)` call. Re-pointed to pin
// that declarative path. GREENS on the shipped design; FLIPS RED if Container
// stops contributing a `TaffyStyleContribution` (regressing to a privileged
// manual-layout path).
#[test]
fn container_delegates_to_layout_ctx_builders() {
    let src = read_src("src/container.rs");
    // Declarative path (Phase 4.15+): Container feeds the shadow Taffy tree a
    // `TaffyStyleContribution` via `taffy_style_contribution` instead of
    // placing children itself.
    let declares_contribution = src.contains("fn taffy_style_contribution(")
        && src.contains("TaffyStyleContribution::fill()");
    assert!(
        declares_contribution,
        "ARCH §6.1 (L2718): since Phase 4.15 built-in containers express layout \
         DECLARATIVELY — Container must emit a `TaffyStyleContribution` (here \
         `FillContainer`) from `taffy_style_contribution` so the connected \
         shadow Taffy tree positions its child, rather than placing children \
         itself. The `ctx.flex()`/`ctx.grid()` builders are the manual escape \
         hatch for CUSTOM widgets, which built-in containers do not use. \
         container.rs no longer declares a `TaffyStyleContribution`."
    );
}
