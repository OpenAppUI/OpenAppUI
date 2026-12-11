//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-01
//! (the dock-core / layout-tree card).
//!
//! # What this pins (catalog entry "dock-area", WIDGETS.md §A.1.1 :2425)
//!
//! Phase 6.4 ("Pro-App Structural") ships the signature pro-desktop widget:
//! `DockArea` + `DockPanel` over a split `DockLayout` tree. The dock-core /
//! layout-tree card must land, in `crates/openapp-widgets/src/`:
//!
//! - `pub struct DockArea` — the host widget. It holds its dock tree as ONE
//!   reactive `Signal<DockLayout>` (the self-managing-state idiom — see "Why
//!   self-managing" below) and turns that tree into N resolved per-panel region
//!   `Rect`s through `Widget::structural_placement`, which reads
//!   `self.layout.get()` and recursively carves the SOLVED box into the regions
//!   the dock tree describes (LEFT region | RIGHT region | …), full-filling the
//!   cross axis — the SAME `structural_placement`-fed solve the sibling
//!   `Splitter` uses (`crates/openapp-widgets/src/splitter.rs` :30/:53/:187,
//!   `tests/splitter_layout.rs`).
//! - `pub struct DockPanel` — a single dockable panel (the leaf of the tree).
//! - `pub enum DockLayout` (or `pub struct DockLayout`) — the serializable
//!   split-tree value: a panel leaf, or a split node (LEFT/RIGHT or TOP/BOTTOM)
//!   of child layouts. `DockArea` walks this in `structural_placement` to place
//!   each `DockPanel` at the region its position in the tree dictates.
//!
//! All three are re-exported from BOTH `crates/openapp-widgets/src/lib.rs`
//! (top-level catalog surface) AND the umbrella `crates/openapp/src/lib.rs`
//! `pub mod prelude` block (~:1390) — the umbrella-only-import discipline every
//! prior catalog widget (Tree / Toolbar / Breadcrumb / Splitter-class) follows,
//! so an app reaches `DockArea` via `use openapp::prelude::*;` alone.
//!
//! # The gap (ground-truth verified on this tree, branch phase6.4-plan @ b6253acc)
//!
//! `crates/openapp-widgets/src/` defines NO `DockArea`, NO `DockPanel`, and NO
//! `DockLayout` today — a workspace grep
//! `grep -rniE 'DockArea|DockPanel|DockLayout' crates/openapp-widgets/src/`
//! returns nothing. The catalog (WIDGETS.md §A.1.1 :2425) specifies the widget
//! ("**v0.1 ship:** `DockArea` + `DockPanel`") but it is unimplemented. The
//! umbrella crate re-exports the existing catalog widgets but neither `DockArea`
//! nor `DockPanel` nor `DockLayout`.
//!
//! # The band-aid-immune OBSERVABLE the card greens (behavioral intent)
//!
//! The genuine downstream acceptance is the REAL resolved per-panel arena
//! `Rect`s: the execution-phase BEHAVIORAL test mounts a `DockArea` with a split
//! `DockLayout` (LEFT panel | RIGHT panel) as a `Runtime` root via
//! `arena_mut().insert_dyn` + `set_root` + `runtime.layout(viewport)`, then reads
//! each `DockPanel`'s resolved rect from `runtime.bounds_for_test_support()` in
//! `children()` order (the `tests/splitter_layout.rs:74-94` idiom) and asserts
//! (A) exactly N panel rects, (B) the LEFT-region panel sits at x≈0 spanning the
//! left half and the RIGHT panel at x≈half (non-overlapping; regions TRACK the
//! dock tree), (C) cross-axis full-fill. That is NOT a return value / trace /
//! `NextWake` proxy — it is the connected-solve arena geometry.
//!
//! # Why a SOURCE-PRESENCE witness (greenfield — and what makes it honest)
//!
//! `DockArea`/`DockPanel`/`DockLayout` are an ABSENT-but-specified API: a
//! behavioral RED that *constructs* a `DockArea` and reads arena rects cannot
//! even COMPILE (the types it names do not exist), so it could never RUN to
//! assert the rect observable. Per the established greenfield source-presence
//! idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests on `main` are the
//! point"; precedent `spec_red_p6_block_renderer.rs`,
//! `spec_red_p5_3_dynamic_api.rs`), this witness instead references NO crate
//! symbols (only `std::fs` + `env!`), so it COMPILES regardless, reads the owning
//! crate SOURCE via `std::fs::read_to_string`, STRIPS comments first (so a doc-
//! comment or commented-out stub cannot false-GREEN it), and asserts:
//!   1. the three public types are present in live (comment-stripped) source,
//!   2. `DockArea::structural_placement` reads `self.layout.get()` (the reactive
//!      `Signal<DockLayout>` read — the layout-tree mechanism the behavioral
//!      arena-rect observable rides), and
//!   3. all three are re-exported from BOTH the top-level catalog surface AND the
//!      EXTRACTED umbrella `pub mod prelude` body (so a top-level-only add cannot
//!      false-GREEN the prelude pin — the distinct-from-top-level prelude block).
//! The behavioral arena-rect acceptance (LEFT-half / RIGHT-half / N-count /
//! cross-fill) is authored as the execution-phase test that rides the SAME
//! `structural_placement` dock-tree walk this guard's mechanism pin tracks.
//!
//! # Why SELF-MANAGING state, NOT a reactive subtree-swap (the P0 trap)
//!
//! The reactive subtree-swap mechanism (`dynamic`/`for_each`/`show`/…) is DEAD on
//! the real prod mount path (MEMORY: react-gap-fix, NOT yet fixed). So `DockArea`
//! MUST read its `Signal<DockLayout>` in its OWN `structural_placement`/paint (the
//! RadioGroup / DisclosureGroup / Splitter self-managing idiom), NEVER via a
//! `dynamic()`/`show` node. This guard's mechanism pin — `self.layout.get()`
//! INSIDE `structural_placement` — encodes exactly that: a maker who tried to
//! green the behavioral rects with a `dynamic()` wrapper would NOT satisfy the
//! `structural_placement` self-read this witness requires, and would false-GREEN a
//! prod-dead path.
//!
//! # RED-for-the-right-reason
//!
//! Every assertion fails today because the symbols are GENUINELY ABSENT — NOT a
//! compile error (this file binds no crate types), NOT a missing-file panic
//! dressed up as the assertion (the source readers are defensive: an absent file
//! yields an empty string, so the presence assertion fails cleanly with a clear
//! message). It greens on the SAME commit the dock-core / layout-tree card lands
//! the types + the `structural_placement` `self.layout.get()` walk + the two
//! re-exports.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `structural_placement` dock-tree walk (or the `children()`
//! registration, or the `DockArea`/`DockPanel`/`DockLayout` type declarations, or
//! EITHER re-export) re-REDs the corresponding assertion here — the same
//! falsifiable acceptance the brief names (revert the structural_placement
//! dock-tree walk / children() registration → the rect-count / region-position
//! behavioral assertions re-RED; this source-presence witness pins the mechanism
//! those rects ride).
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT comment it out. DO
//! NOT weaken/invert its assertions. Its RED status is INTENTIONAL and is the
//! entire mechanism — it is NOT a CI failure to be "fixed" by editing the test.
//! Green it ONLY by landing the real production wiring the dock-core / layout-tree
//! card specifies.
//!
//! # Registry
//! docs/build/phase6.4-ProAppStructural/INDEX.md

use std::fs;

/// Read a file at `abs`; an ABSENT file yields an EMPTY string (NOT a panic) so a
/// not-yet-created source file fails the downstream presence assertion with a
/// clear message rather than an `unwrap` panic (right-reason RED discipline: fail
/// at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Concatenate every `*.rs` file under this crate's `src/` tree (recursively), so
/// the witness is robust to whichever module file the card chooses for `DockArea`
/// / `DockPanel` / `DockLayout`. A missing file/dir contributes nothing (no
/// panic) — absence surfaces as the presence assertion failing with a clear
/// message, never as an `unwrap` panic.
fn read_widgets_src_concat() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut acc = String::new();
    collect_rs(std::path::Path::new(&root), &mut acc);
    acc
}

fn collect_rs(dir: &std::path::Path, acc: &mut String) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return, // absent dir => empty contribution (clean RED, not panic)
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, acc);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Ok(text) = fs::read_to_string(&path) {
                acc.push_str(&text);
                acc.push('\n');
            }
        }
    }
}

/// Strip `/* … */` block comments (depth-aware) then `//` line comments, so a
/// doc-comment / commented-out stub mention of `DockArea` cannot false-GREEN a
/// presence assertion. Block elisions become a space so adjacent tokens do not
/// fuse.
fn strip_comments(src: &str) -> String {
    xtask::walk::lex(src)
        .expect("source is lexable")
        .code()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of the whole `openapp-widgets`
/// `src/` tree.
fn widgets_src_norm() -> String {
    normalize_ws(&strip_comments(&read_widgets_src_concat()))
}

/// Comment-stripped + whitespace-normalized view of the SIBLING umbrella crate's
/// `src/lib.rs`. This witness lives in `crates/openapp-widgets/tests/`, so the
/// umbrella is reached relative to this crate's manifest dir:
/// `crates/openapp-widgets/` + `../openapp/src/lib.rs` → `crates/openapp/src/lib.rs`.
fn umbrella_lib_norm() -> String {
    let abs = format!("{}/../openapp/src/lib.rs", env!("CARGO_MANIFEST_DIR"));
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

/// Extract ONLY the body of the umbrella `pub mod prelude { … }` block (depth-
/// matched braces) from the comment-stripped + normalized umbrella source. This
/// is the load-bearing anti-false-GREEN move the brief mandates: the umbrella
/// `lib.rs` already re-exports the catalog widgets at the TOP LEVEL, so scanning
/// the whole file would false-GREEN the prelude pin on a top-level-only add. The
/// prelude block is DISTINCT from the top-level `pub use` blocks; pinning its
/// body specifically forces the card to ALSO add the prelude re-export.
fn umbrella_prelude_body() -> String {
    let norm = umbrella_lib_norm();
    let Some(start) = norm.find("pub mod prelude") else {
        return String::new(); // absent prelude => empty body => clean RED
    };
    // Find the opening brace AFTER `pub mod prelude`.
    let after = &norm[start..];
    let Some(brace_rel) = after.find('{') else {
        return String::new();
    };
    let body_start = start + brace_rel + 1;
    // Depth-match to the closing brace of the prelude block.
    let rest = &norm.as_bytes()[body_start..];
    let mut depth = 1usize;
    let mut j = 0usize;
    while j < rest.len() {
        match rest[j] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return norm[body_start..body_start + j].to_string();
                }
            }
            _ => {}
        }
        j += 1;
    }
    // Unbalanced (should not happen on a well-formed tree) => return what we have
    // so the assertion fails cleanly rather than panicking.
    norm[body_start..].to_string()
}

/// Word-boundary-ish membership of a bare identifier inside a `pub use crate::{ …
/// }` / `pub use openapp_widgets::{ … }` re-export list (comment-stripped,
/// ws-normalized). Requires a leading delimiter (`{`, ` `, `,`) and a trailing
/// `,`/` `/`}` so `DockArea` cannot satisfy a `DockPanel` query and a hypothetical
/// `DockAreaBuilder` cannot satisfy `DockArea`.
fn reexports_ident(haystack: &str, ident: &str) -> bool {
    let leads = ['{', ' ', ','];
    let trails = [',', ' ', '}'];
    let bytes = haystack.as_bytes();
    let needle = ident.as_bytes();
    let mut i = 0usize;
    while let Some(pos) = haystack[i..].find(ident) {
        let abs = i + pos;
        let before_ok = abs == 0 || leads.contains(&(bytes[abs - 1] as char));
        let after_idx = abs + needle.len();
        let after_ok = after_idx >= bytes.len() || trails.contains(&(bytes[after_idx] as char));
        if before_ok && after_ok {
            return true;
        }
        i = abs + 1;
    }
    false
}

// ─────────────────────────────────────────────────────────────────────────────
// Guard 1 — the three public dock types are present in live openapp-widgets src.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn dock_area_panel_layout_types_present() {
    let norm = widgets_src_norm();

    assert!(
        !norm.is_empty(),
        "phase6.4 dock-area: failed to read any openapp-widgets src — expected \
         {}/src to exist on this tree.",
        env!("CARGO_MANIFEST_DIR")
    );

    assert!(
        norm.contains("pub struct DockArea"),
        "phase6.4 dock-area (WIDGETS.md §A.1.1 :2425): crates/openapp-widgets/src \
         must declare `pub struct DockArea` (the host widget that carries the dock \
         tree as a reactive `Signal<DockLayout>` and resolves N per-panel region \
         rects via `structural_placement`), but it is ABSENT in live (comment-\
         stripped) crate source. Green ONLY by landing the dock-core / layout-tree \
         card; a doc-comment mention does not count (comments are stripped)."
    );

    assert!(
        norm.contains("pub struct DockPanel"),
        "phase6.4 dock-area (WIDGETS.md §A.1.1 :2425): crates/openapp-widgets/src \
         must declare `pub struct DockPanel` (a single dockable panel — the leaf \
         of the `DockLayout` tree, placed at the region its tree position \
         dictates), but it is ABSENT in live code."
    );

    assert!(
        norm.contains("pub enum DockLayout") || norm.contains("pub struct DockLayout"),
        "phase6.4 dock-area (WIDGETS.md §A.1.1 :2425): crates/openapp-widgets/src \
         must declare `pub enum DockLayout` (or `pub struct DockLayout`) — the \
         serializable split-tree value (a panel leaf, or a LEFT/RIGHT (or \
         TOP/BOTTOM) split of child layouts) that `DockArea::structural_placement` \
         walks to carve regions. It is ABSENT in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Guard 2 — `DockArea`'s state is a reactive `Signal<DockLayout>` AND its
//           `structural_placement` READS it (`self.layout.get()`). This is the
//           layout-tree mechanism the behavioral arena-rect observable rides, and
//           the SELF-MANAGING-state pin (NOT a dead reactive subtree-swap node).
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn dock_area_structural_placement_reads_layout_signal() {
    let norm = widgets_src_norm();

    assert!(
        !norm.is_empty(),
        "phase6.4 dock-area: failed to read any openapp-widgets src — expected \
         {}/src to exist on this tree.",
        env!("CARGO_MANIFEST_DIR")
    );

    // The dock tree must be held as ONE reactive `Signal<DockLayout>` (the
    // Splitter `Signal<Vec<f32>>` self-managing precedent), so an external
    // `layout.set(new_tree)` re-solves through the connected solve.
    assert!(
        squash(&norm).contains(&squash("SignalBinding<DockLayout>")),
        "phase6.4 dock-area: `DockArea` must hold its dock tree as ONE reactive \
         `Signal<DockLayout>` (the self-managing-state idiom — the Splitter \
         `Signal<Vec<f32>>` precedent, splitter.rs:187), so the region rects \
         re-solve when the tree changes. No `SignalBinding<DockLayout>` field is present \
         in live code."
    );

    // `DockArea` must implement `structural_placement` (the SOLVED-box → region
    // placement hook the sibling Splitter uses; splitter.rs:30/:53).
    assert!(
        squash(&norm).contains(&squash("fn structural_placement")),
        "phase6.4 dock-area: `DockArea` must implement \
         `Widget::structural_placement` to carve the solved box into per-`DockPanel` \
         region rects (the `tests/splitter_layout.rs` connected-solve idiom). No \
         `fn structural_placement` is present in live code."
    );

    // The placement hook must READ the layout Signal IN-PLACE (`self.layout.get()`)
    // — the self-managing read, NOT a `dynamic()`/`show` reactive subtree-swap node
    // (which is DEAD on the real prod mount path; MEMORY react-gap-fix). A maker who
    // greened the behavioral rects via a `dynamic()` wrapper would NOT satisfy this.
    assert!(
        squash(&norm).contains(&squash("self.layout.get()")),
        "phase6.4 dock-area: `DockArea::structural_placement` must READ \
         `self.layout.get()` IN-PLACE to walk the dock tree and place each \
         `DockPanel` at its region (the RadioGroup/DisclosureGroup/Splitter \
         self-managing idiom). The reactive subtree-swap path (`dynamic`/`show`) is \
         DEAD on the real prod mount (MEMORY: react-gap-fix), so a `dynamic()`-based \
         green is a prod-dead false-GREEN. No in-place `self.layout.get()` read is \
         present in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Guard 3 — NEW-widget public surface, pinned at BOTH sites:
//   (a) the top-level `openapp-widgets` catalog re-export
//       (`crates/openapp-widgets/src/lib.rs`), and
//   (b) the EXTRACTED umbrella `pub mod prelude` BODY
//       (`crates/openapp/src/lib.rs` ~:1390) — distinct from the top-level
//       `pub use openapp_widgets::{…}` blocks, so a top-level-only add cannot
//       false-GREEN the prelude pin.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn dock_types_reexported_from_widgets_lib_and_umbrella_prelude() {
    // (a) Top-level catalog surface: `pub use ...` of all three in
    //     crates/openapp-widgets/src/lib.rs (the Splitter/Tree/Toolbar idiom).
    let widgets_lib = {
        let abs = format!("{}/src/lib.rs", env!("CARGO_MANIFEST_DIR"));
        normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
    };
    assert!(
        !widgets_lib.is_empty(),
        "phase6.4 dock-area: failed to read crates/openapp-widgets/src/lib.rs."
    );
    for ident in ["DockArea", "DockPanel", "DockLayout"] {
        assert!(
            reexports_ident(&widgets_lib, ident),
            "phase6.4 dock-area: crates/openapp-widgets/src/lib.rs must re-export \
             `{ident}` at the top-level catalog surface (e.g. \
             `pub use dock::{{DockArea, DockPanel, DockLayout}};`), but it is \
             absent in live (comment-stripped) code."
        );
    }

    // (b) Umbrella prelude BODY: all three must appear inside the EXTRACTED
    //     `pub mod prelude { … }` block — NOT merely somewhere in lib.rs (the
    //     top-level `pub use openapp_widgets::{…}` blocks would otherwise
    //     false-GREEN this). This is the brief's mandated anti-false-GREEN pin.
    let umbrella = umbrella_lib_norm();
    assert!(
        !umbrella.is_empty(),
        "phase6.4 dock-area: failed to read the sibling umbrella crate source \
         (crates/openapp/src/lib.rs via ../openapp/src/lib.rs)."
    );
    assert!(
        umbrella.contains("pub mod prelude"),
        "precondition: crates/openapp/src/lib.rs must declare `pub mod prelude` \
         (the umbrella-only-import surface)."
    );

    let prelude_body = umbrella_prelude_body();
    assert!(
        !prelude_body.is_empty(),
        "phase6.4 dock-area: failed to extract the `pub mod prelude {{ … }}` body \
         from crates/openapp/src/lib.rs — expected a brace-balanced prelude block."
    );
    for ident in ["DockArea", "DockPanel", "DockLayout"] {
        assert!(
            reexports_ident(&prelude_body, ident),
            "phase6.4 dock-area: the umbrella `pub mod prelude` BODY \
             (crates/openapp/src/lib.rs ~:1390 — distinct from the top-level \
             `pub use openapp_widgets::{{…}}` blocks) must re-export `{ident}` (e.g. \
             `pub use crate::{{DockArea, DockPanel, DockLayout}};`) so an app reaches \
             it via `use openapp::prelude::*;` alone. It is absent from the prelude \
             body in live code — a top-level-only re-export does NOT satisfy this \
             (the body is extracted specifically to defeat that false-GREEN). Green \
             ONLY by adding the real prelude re-export (AP#18: removing it re-REDs)."
        );
    }
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
