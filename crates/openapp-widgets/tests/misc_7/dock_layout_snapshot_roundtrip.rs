//! INTENTIONAL RED — source-presence witness for the Phase 6.4 `DockArea` /
//! `DockPanel` / `DockLayout` layout-persistence surface (entry **dock-area**,
//! the `LayoutSnapshot` `to_snapshot` / `restore` round-trip — persist card).
//!
//! EXPECTED TO FAIL until phase6.4-ProAppStructural p64-04 (persist card)
//! lands the `DockArea` widget + the serializable `LayoutSnapshot` value with a
//! `DockLayout::to_snapshot()` / `DockLayout::restore(&snapshot)` round-trip in
//! `crates/openapp-widgets/src/`, plus the two umbrella re-exports.
//!
//! ## The gap (file:line — re-derived on the current tree @ origin/main b6253acc)
//!
//! `docs/WIDGETS.md:2425` (Appendix A, "Dock / panel system") mandates the v0.1
//! ship: **`DockArea` + `DockPanel`** with "drag-to-tabify, drag-to-float,
//! drag-to-dock, layout persistence to a serializable `LayoutSnapshot` value".
//! `docs/PLAN.md:918` repeats it ("`DockArea` + `DockPanel` — ... layout
//! persistence to serializable `LayoutSnapshot`") and `docs/PLAN.md:1703` pins
//! the acceptance test by name ("`LayoutSnapshot` round-trip preserves all panel
//! positions ... → `tests/phase8_dockarea_snapshot_roundtrip.rs`").
//!
//! As of HEAD the entire surface is ABSENT — a comment-stripped grep over
//! `crates/openapp-widgets/src` and `crates/openapp/src` for
//! `DockArea\|DockPanel\|DockLayout\|LayoutSnapshot\|to_snapshot\|fn restore`
//! is EMPTY. The nearest shipped siblings are the 2-pane `SplitView`
//! (`pub use sidebar::{split_view, ..., SplitView};` lib.rs:356) and the N-pane
//! `Splitter` (`pub use splitter::{splitter, Splitter};` lib.rs:363); NEITHER
//! tabifies panels NOR serializes a restorable layout. There is no `DockArea`,
//! no `DockPanel`, no `DockLayout`, and no `LayoutSnapshot`.
//!
//! ## The band-aid-immune BEHAVIORAL observable (the eventual GREEN form)
//!
//! The acceptance the persist card must satisfy is a **resolved-geometry
//! round-trip**, NOT a byte-equality of the snapshot:
//!
//!   1. Build `DockArea` **A** with a NON-TRIVIAL layout — a split with a
//!      tabified slot and NON-UNIFORM weights (e.g. a horizontal split at
//!      weights `[0.7, 0.3]`, the right slot tabifying two panels with tab #1
//!      active).
//!   2. Capture `let snap = a.layout().to_snapshot();`.
//!   3. Build a FRESH `DockArea` **B** with the same panels but a DEFAULT
//!      (different) arrangement; `DockLayout::restore(&snap)` into B.
//!   4. Mount BOTH as `Runtime` roots, `runtime.layout(VIEWPORT)`, and read each
//!      panel's RESOLVED arena rect via `Runtime::bounds_for_test_support()`
//!      (the real `WidgetBounds` sidecar — the same accessor the P4.13 layout
//!      probes use, runtime.rs ~:8383 — NOT a computed return value).
//!   5. ASSERT every per-panel rect in B matches A's within `EPS` (the snapshot
//!      genuinely RECONSTRUCTED the arrangement — axis, weights, tab order, and
//!      the active tab).
//!
//! Anti-cheat (why it is band-aid-immune): a stub `to_snapshot` / `restore` that
//! DROPS the weights produces an even (50/50) split in B → the rects diverge by
//! the `0.7 vs 0.5` weight delta (» `EPS`) → RED. A stub that DROPS the
//! tab-active index activates tab #0 in B → the visible (non-collapsed) panel's
//! rect changes → RED. The witness reads RESOLVED rects, NOT the snapshot bytes,
//! so re-serializing the same bytes a different way cannot false-GREEN it.
//!
//! ## Why a SOURCE-PRESENCE witness *now* (greenfield — the type cannot be named)
//!
//! `DockArea`, `DockPanel`, `DockLayout`, and `LayoutSnapshot` DO NOT EXIST yet,
//! so the behavioral round-trip above cannot COMPILE — it would fail at
//! link/compile (no symbol to name), NOT at a genuine downstream assertion.
//! Per the GREENFIELD spec_red idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! § "RED tests on `main` are the point"; direct same-crate precedent
//! `tests/spec_red_p6_rich_text_widgets.rs`, `tests/spec_red_p5_3_table_view_api.rs`),
//! this witness instead reads the live `openapp-widgets` + `openapp` SOURCE at
//! runtime, STRIPS comments, and asserts the FULL spec'd surface
//! (`DockArea` / `DockPanel` / `DockLayout` / `LayoutSnapshot` /
//! `to_snapshot` / `restore`) + BOTH umbrella re-exports are present in live
//! (comment-stripped) code. It references NO crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and fails
//! STRUCTURALLY at the presence assertion — never a compile error, never a
//! missing-file `unwrap` panic dressed up as the assertion (an absent file reads
//! as `""`, so each guard lands at its genuine source-presence claim).
//!
//! The BEHAVIORAL resolved-geometry round-trip described above is authored by
//! the EXECUTION maker once the symbols exist (the named acceptance test
//! `tests/phase8_dockarea_snapshot_roundtrip.rs` per `docs/PLAN.md:1703`). This
//! guard pins the SHAPE so a band-aid behavioral pass cannot ship without the
//! spec'd persist surface + re-exports, and so the surface cannot drift.
//!
//! ## Self-managing, NOT a reactive subtree-swap (react-gap P0)
//!
//! DockArea's active-tab / active-panel rendering MUST be SELF-MANAGING — the
//! widget reads its own active-slot state in its `layout`/`paint` (the
//! RadioGroup / DisclosureGroup idiom), NEVER a `dynamic()` / `show` reactive
//! node. The reactive subtree-swap mechanism (`finalize(queue)`) is DEAD on the
//! real production mount path, so a witness that greened only via test-harness
//! `finalize()` would FALSE-GREEN a prod-dead path. The resolved-geometry
//! round-trip above reads rects after a plain `Runtime::layout`, with no
//! `finalize()` — it exercises the self-managing path exclusively.
//!
//! ## Band-aid immunity (of THIS source-presence form)
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment, a `//!` module-doc mention, or a commented-out stub cannot
//! false-GREEN it. Each spec'd item is pinned individually (the type defs, the
//! `to_snapshot` / `restore` methods, AND each re-export), not as a loose
//! file-wide substring. The umbrella PRELUDE guard extracts the
//! `pub mod prelude { ... }` BODY and matches ONLY inside it — so a top-level
//! `pub use openapp_widgets::{...}` add (outside the prelude) CANNOT false-GREEN
//! the prelude guard, and vice-versa; BOTH surfaces are pinned distinctly.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because the symbols are GENUINELY ABSENT (the presence assertions
//! fail). GREEN on the SAME commit the `DockArea` / `DockPanel` / `DockLayout` /
//! `LayoutSnapshot` surface (with `to_snapshot` / `restore`) + its two umbrella
//! re-exports land.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the landed `pub struct DockArea`, `pub struct DockPanel`,
//! `pub struct DockLayout`, the serializable `LayoutSnapshot`, EITHER round-trip
//! method (`to_snapshot` / `restore`), OR either umbrella re-export
//! (`openapp-widgets/src/lib.rs` or the top-level `openapp/src/lib.rs` PRELUDE)
//! must RE-RED this witness. In the eventual behavioral form, reverting
//! `restore` to drop the weights/active re-REDs the rect-match assertion.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It STAYS RED until the execution card
//! wires the production surface (per `docs/build/WORKFLOW_PLANNING_GUIDE.md`:
//! a RED witness on `main` is the executable acceptance gate, not a CI failure
//! to "fix").
//!
//! ## Registry
//! docs/build/phase6.4-ProAppStructural/INDEX.md (RED-test registry; entry
//! dock-area, persist card).

#![forbid(unsafe_code)]

/// Read a crate-relative source file, returning `None` if it does not exist
/// (absent file => a clear RED setup message, NOT an `unwrap` panic).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip Rust line (`//`) AND block (`/* */`, nesting-aware) comments so a
/// doc-comment occurrence can not false-GREEN a source-presence guard (AP#15).
fn strip_comments(src: &str) -> String {
    xtask::walk::lex(src)
        .expect("source is lexable")
        .code()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the dock
/// surface in one `dock.rs` module or split it (`dock_area.rs` /
/// `dock_layout.rs`); concatenating the whole `src/` tree pins the TYPE
/// DEFINITIONS + methods without false-REDing on a filename choice. (The
/// umbrella RE-EXPORT guards below DO pin the exact `lib.rs` files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![std::path::PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

/// True iff `item` appears as a WHOLE re-export token inside SOME
/// `pub use <prefix> ... { ... };` brace-list block within `norm`. Word-boundary
/// safe — `DockArea` does not satisfy `DockLayout`'s check, and a method name
/// does not satisfy a type's check.
fn reexported_in_brace_block(norm: &str, prefix: &str, item: &str) -> bool {
    norm.split(prefix).skip(1).any(|seg| {
        let block = seg.split("};").next().unwrap_or(seg);
        match block.find('{') {
            Some(open) => block[open + 1..]
                .split([',', ' ', '{', '}', ':'])
                .any(|tok| tok.trim() == item),
            None => false,
        }
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `DockArea` widget + `DockPanel` panel type land in
//           crates/openapp-widgets/src/ (the v0.1 ship: WIDGETS.md:2425).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dock_area_and_panel_types_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md)"
    );

    assert!(
        norm.contains("pub struct DockArea"),
        "phase6.4 dock-area: crates/openapp-widgets/src/ must declare the \
         `pub struct DockArea` container widget (the v0.1 ship per WIDGETS.md:2425 / \
         PLAN.md:918: tabify + float + dock + layout persistence), but it is absent in \
         live (comment-stripped) code. (gap: docs/WIDGETS.md:2425)"
    );
    assert!(
        norm.contains("pub struct DockPanel"),
        "phase6.4 dock-area: crates/openapp-widgets/src/ must declare the \
         `pub struct DockPanel` (a single dockable/tearable panel held by DockArea, \
         WIDGETS.md:2425 \"DockArea + DockPanel\"), but it is absent in live \
         (comment-stripped) code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the `DockLayout` arrangement type + the `to_snapshot()` /
//           `restore(&snapshot)` ROUND-TRIP methods land (the persist card's
//           load-bearing surface — what the resolved-geometry round-trip drives).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dock_layout_snapshot_roundtrip_methods_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md)"
    );

    // The arrangement value (axis / weights / tab-order / active-tab) that the
    // DockArea resolves its panel rects from, and the type `to_snapshot` /
    // `restore` operate on.
    assert!(
        norm.contains("pub enum DockLayout") || norm.contains("pub struct DockLayout"),
        "phase6.4 dock-area: crates/openapp-widgets/src/ must declare the \
         `DockLayout` arrangement value (`pub enum DockLayout` or \
         `pub struct DockLayout`) — split axis + NON-UNIFORM weights + tabified-slot \
         order + active-tab index, the shape the DockArea resolves panel rects from \
         and that `to_snapshot` / `restore` operate on (p64-01 ships it as a \
         `#[non_exhaustive]` enum; the sibling `dock_layout_tree_regions` guard accepts \
         the same either-shape). Absent in live (comment-stripped) code."
    );

    // The serializable snapshot VALUE the app preferences store consumes
    // (WIDGETS.md:2425 \"a serializable `LayoutSnapshot` value\"; the persisted_signal
    // / Preferences home of p61-07/08 stores its bytes).
    assert!(
        norm.contains("LayoutSnapshot"),
        "phase6.4 dock-area: crates/openapp-widgets/src/ must declare the serializable \
         `LayoutSnapshot` value (WIDGETS.md:2425 \"layout persistence to a serializable \
         `LayoutSnapshot` value\") — the persistable form of a DockLayout. Absent in live \
         (comment-stripped) code."
    );

    // The ROUND-TRIP methods. `to_snapshot` captures A's arrangement; `restore`
    // reconstructs it into a fresh DockArea B. Pinned individually so a stub that
    // ships only one half cannot pass.
    assert!(
        norm.contains("fn to_snapshot"),
        "phase6.4 dock-area: `DockLayout` must expose `fn to_snapshot(&self) -> \
         LayoutSnapshot` — captures the resolved arrangement (axis + weights + tab order \
         + active tab) so app prefs can persist it. Absent in live (comment-stripped) code. \
         (This is the A-side of the round-trip the persist card's resolved-geometry witness \
         drives.)"
    );
    assert!(
        norm.contains("fn restore"),
        "phase6.4 dock-area: `DockLayout` must expose `fn restore(snapshot: &LayoutSnapshot) \
         -> ...` (or `&mut self` variant) — reconstructs the FULL arrangement (axis, \
         weights, tab order, AND active tab) into a fresh DockArea, so the resolved panel \
         rects match the captured layout. Absent in live (comment-stripped) code. \
         (AP#18: reverting `restore` to drop weights/active re-REDs the rect-match \
         assertion of the eventual behavioral form.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — the dock surface is re-exported from the openapp-widgets crate
//           umbrella (crates/openapp-widgets/src/lib.rs) — the same-crate idiom
//           of the p5_3 / p6 exemplars.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dock_surface_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Each dock symbol must appear as a whole item in SOME `pub use <mod>::{ ... };`
    // brace-list block. The maker may group them in one `pub use dock::{...};` line
    // or split across modules; we scan every `pub use` re-export block.
    for item in ["DockArea", "DockPanel", "DockLayout", "LayoutSnapshot"] {
        assert!(
            reexported_in_brace_block(&norm, "pub use ", item),
            "phase6.4 dock-area: the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use <mod>::{{ ... {item} ... }};` block (mirroring \
             `pub use splitter::{{splitter, Splitter}};` lib.rs:363), but it is absent in \
             live (comment-stripped) code. (AP#18: deleting this re-export must re-RED \
             this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — the dock surface reaches the TOP-LEVEL `openapp` umbrella PRELUDE
//           (the `pub mod prelude { ... }` BODY in crates/openapp/src/lib.rs).
//           This is DISTINCT from the top-level `pub use openapp_widgets::{...}`
//           re-export blocks (Guard 5) — the brief: extract the prelude body so a
//           top-level-only add can NOT false-GREEN the prelude guard.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dock_surface_reachable_in_openapp_prelude_block_body() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, \
             sibling of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // EXTRACT the `pub mod prelude { ... }` BODY (brace-matched) so we match ONLY
    // inside the prelude module — a top-level `pub use openapp_widgets::{...}` add
    // OUTSIDE the prelude cannot false-GREEN this guard.
    let prelude_body = extract_prelude_body(&norm).unwrap_or_else(|| {
        panic!(
            "RED (setup): could not locate the `pub mod prelude {{ ... }}` block in \
             crates/openapp/src/lib.rs (expected near lib.rs:1390). Re-anchor this witness \
             if the prelude moved. (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md)"
        )
    });

    // Each dock symbol must appear as a whole re-exported item inside SOME
    // `pub use ... { ... };` brace-list block WITHIN the prelude body. App code
    // reaches widgets via `use openapp::prelude::*;` alone (the surface where
    // `text_field` / `button` / `Splitter` reach app code today).
    for item in ["DockArea", "DockPanel", "DockLayout", "LayoutSnapshot"] {
        assert!(
            reexported_in_brace_block(&prelude_body, "pub use ", item),
            "phase6.4 dock-area: the top-level `openapp` umbrella PRELUDE \
             (the `pub mod prelude {{ ... }}` BODY in crates/openapp/src/lib.rs, ~:1390) \
             must re-export `{item}` (inside a `pub use ... {{ ... {item} ... }};` block) \
             so app code reaches it via `use openapp::prelude::*;` alone. Absent inside the \
             prelude body in live (comment-stripped) code. (AP#18: deleting this prelude \
             re-export must re-RED this guard. A top-level-only `pub use \
             openapp_widgets::{{...}}` add OUTSIDE the prelude does NOT satisfy this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — the dock surface also reaches the TOP-LEVEL `openapp` crate-root
//           `pub use openapp_widgets::{ ... };` re-export (DISTINCT from the
//           prelude body — Guard 4). Pinning BOTH sites means a prelude-only add
//           or a top-level-only add each leaves the OTHER guard RED.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dock_surface_reexported_from_openapp_top_level() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (sibling of openapp-widgets) — \
             re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The umbrella surfaces widgets via `pub use openapp_widgets::{ ... };`
    // (lib.rs:565/701+). Require each dock symbol as a whole item inside SOME
    // `pub use openapp_widgets::{ ... };` block. (This block is the crate-root
    // re-export, NOT the prelude body — Guard 4 pins the prelude distinctly: the
    // prelude block re-forwards through `pub use crate::{ ... }`, never
    // `pub use openapp_widgets::`, so this prefix matches ONLY the crate-root tier.)
    //
    // The prefix is `pub use openapp_widgets::` WITHOUT the opening brace —
    // `reexported_in_brace_block` locates the brace-list's own `{` itself (a
    // prefix ending in `{` would double-consume it and the helper's `find('{')`
    // would never match a flat single-line `pub use openapp_widgets::{ a, b };`
    // block).
    for item in ["DockArea", "DockPanel", "DockLayout", "LayoutSnapshot"] {
        assert!(
            reexported_in_brace_block(&norm, "pub use openapp_widgets::", item),
            "phase6.4 dock-area: the top-level `openapp` crate root \
             (crates/openapp/src/lib.rs) must re-export `{item}` via \
             `pub use openapp_widgets::{{ ... {item} ... }};` (mirroring \
             `pub use openapp_widgets::{{command_palette, CommandPalette, ...}};` \
             lib.rs:565), but it is absent in live (comment-stripped) code. (AP#18: \
             deleting this re-export must re-RED this guard.)"
        );
    }
}

/// Extract the brace-matched BODY of the `pub mod prelude { ... }` block from
/// the (comment-stripped, ws-normalized) umbrella source. Returns the body text
/// BETWEEN the module's outer `{` and its matching `}` (nesting-aware), so a
/// `pub use ...` outside the prelude module is excluded. `None` if the module is
/// not found or its braces don't balance.
fn extract_prelude_body(norm: &str) -> Option<String> {
    let marker = "pub mod prelude {";
    let start = norm.find(marker)?;
    let body_start = start + marker.len();
    let bytes = norm.as_bytes();
    let mut depth = 1usize; // we are already inside the opening `{`
    let mut i = body_start;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(norm[body_start..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}
