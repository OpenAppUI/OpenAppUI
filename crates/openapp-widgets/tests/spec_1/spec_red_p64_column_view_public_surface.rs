//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.4 ProApp Structural,
//! entry **column-view** (the documented-but-unbuilt Miller-column `ColumnView`
//! widget + its 4-site public surface).
//!
//! **EXPECTED TO FAIL until phase6.4-ProAppStructural p64-05 (entry-id
//! `column-view`) lands the `ColumnView<M: TreeModel>` widget in NEW
//! `crates/openapp-widgets/src/column_view.rs` (the `column_view(model)` free
//! constructor + `ColumnView` struct) AND the 4 public-surface re-export edits:
//! the widgets `pub mod column_view;` + crate-root `pub use column_view::{...}`,
//! the umbrella `openapp` top-level re-export, and the umbrella `pub mod prelude`
//! entry.**
//!
//! # Gap (file:line — re-derived on the current tree @ origin/main b6253acc)
//!
//! `docs/WIDGETS.md:2439` specs the multi-column Miller-column browser as the
//! v0.1 ship — "Multi-column variant `ColumnView`" over `TreeModel` (see
//! `docs/MODEL_VIEW.md`) — and `docs/WIDGETS.md:2530` lists `ColumnView` among
//! the **+16 Qt-parity v0.1 widgets**. But at this base ref the widget is
//! ABSENT end-to-end:
//!   - `crates/openapp-widgets/src/column_view.rs` DOES NOT EXIST (the sibling
//!     view widgets are `list_view.rs` / `table_view.rs` / `tree.rs`; there is
//!     no `column_view.rs`);
//!   - no `pub struct ColumnView` / `pub fn column_view` anywhere under
//!     `crates/openapp-widgets/src/` (`grep -rn 'ColumnView\|column_view'
//!     crates/openapp-widgets/src/ crates/openapp/src/` is EMPTY — verified
//!     greenfield);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `column_view` module /
//!     `column_view` free-fn / `ColumnView` widget re-export. The closest
//!     siblings are the `TreeModel`-backed `og Tree` widget
//!     (`pub use tree::{tree as tree_widget, ..., Tree, ...};` at lib.rs:444)
//!     and `pub use table_view::{table_view, TableView};` (lib.rs:465);
//!   - the `openapp` umbrella crate re-exports it NOWHERE — neither at the
//!     crate-root top-level `pub use` blocks NOR in the `pub mod prelude { … }`
//!     block (`crates/openapp/src/lib.rs:1390`).
//! All citations re-derived comment-stripped (AP#15 idiom — a rustdoc MENTION
//! of `column_view` / `ColumnView` must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield
//! public-widget surface with no symbol to link against yet (direct precedents
//! in THIS crate: `tests/spec_red_p61_icon_widget_surface.rs`,
//! `tests/spec_red_p61_stack_api.rs`, `tests/spec_red_p5_4_splitter_api.rs`).
//! Referencing `ColumnView` in test code today would be an E0433 *compile*
//! error — a setup failure, NOT a right-reason runtime RED. So this guard reads
//! the three target source files as TEXT via `std::fs`, STRIPS comments + block
//! comments (so a rustdoc occurrence of `column_view` / `ColumnView` cannot
//! false-green), NORMALIZES whitespace (robust to rustfmt wrapping), and asserts
//! the EXACT spec'd public symbols are present at each of the 4 re-export sites.
//! A missing target file reads as `""` (NOT `.expect()`-ed) so every failure
//! lands at its OWN genuine source-presence claim, never a panic/missing-file
//! setup error. The file references only `std::fs` + `env!("CARGO_MANIFEST_DIR")`,
//! so it COMPILES today and FAILS today.
//!
//! ## Why BOTH umbrella sites are pinned SEPARATELY (the false-green this kills)
//!
//! The `openapp` umbrella has TWO DISTINCT re-export surfaces: the crate-root
//! top-level `pub use …` blocks, and the SEPARATE `pub mod prelude { … }` block
//! (the `use openapp::prelude::*;` glob target, `crates/openapp/src/lib.rs:1390`)
//! — see the PUBLIC-WIDGET idiom in `docs/build/WORKFLOW_PLANNING_GUIDE.md`. A
//! top-level-only add would let `openapp::ColumnView` resolve while
//! `use openapp::prelude::*;` STILL would not reach it. To stop a top-level-only
//! umbrella add from false-greening the prelude pin, this witness EXTRACTS the
//! `pub mod prelude { … }` block BODY by brace-balancing (the body contains
//! nested `pub use crate::{ … }` groups, so a naive first-`}` scan is wrong) and
//! asserts `column_view` + `ColumnView` appear INSIDE THE PRELUDE BODY, AND
//! (separately) that they appear in the umbrella source OUTSIDE that block (the
//! top-level re-export). Greening requires BOTH.
//!
//! The genuine BEHAVIORAL observable (a column-0 click grows the
//! `selection_path` `Signal<Vec<M::NodeId>>`, and the next paint emits
//! `DrawParagraph` ops at the column-1 x-band that were ZERO before the click —
//! the widget reads its own selection-path signal in `Renderable::layout`/`paint`
//! and walks `TreeModel::child` / `child_count` to populate column i+1 from
//! column-i's selected node; SELF-MANAGING, no reactive-swap node per the
//! REACTIVE-SWAP P0 doctrine) is authored by the EXECUTION maker once the
//! symbols exist — see the card. This witness guards the public SHAPE so the
//! 4-site surface can't drift or be partially landed.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Entry **column-view**'s `…-a-column-view-core` card greens this by landing:
//!   - NEW `crates/openapp-widgets/src/column_view.rs` with
//!     `pub fn column_view<M: TreeModel>(model: M) -> ColumnView<M>` (the free
//!     constructor, mirroring `pub fn table_view(...)`) and
//!     `pub struct ColumnView<M>` (the renderable holding the model + a
//!     `Signal<Vec<M::NodeId>>` selection path);
//!   - `crates/openapp-widgets/src/lib.rs`: `pub mod column_view;` + the
//!     crate-root `pub use column_view::{column_view, ColumnView};`;
//!   - `crates/openapp/src/lib.rs`: the umbrella top-level re-export of
//!     `column_view` + `ColumnView`, AND the matching `pub use crate::{…}` entry
//!     INSIDE the `pub mod prelude { … }` block.
//! Reverting ANY of the 4 re-export edits (or the module) re-REDs the
//! corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when entry `column-view`'s core card lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (RED-test registry; entry
//! `column-view`). Sibling shapes: `tests/spec_red_p61_icon_widget_surface.rs`,
//! `tests/spec_red_p61_stack_api.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning the empty string if it does not exist yet (the greenfield case — a
/// missing file IS the absence the gap asserts; never `.expect()`/`panic!`).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of `column_view`
/// / `ColumnView` can NOT false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + ws-normalized `crates/openapp-widgets/src/lib.rs`.
fn widgets_lib_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/lib.rs")))
}

/// Comment-stripped (NOT yet ws-normalized) full source of the `openapp` umbrella
/// crate's `lib.rs`. The umbrella crate is the sibling of THIS crate under
/// `crates/`, reached via the `../openapp/...` relative path from this manifest
/// dir. Comments are stripped BEFORE the prelude-block extraction so a commented
/// `pub mod prelude` mention can not mis-anchor the brace scan.
fn umbrella_lib_stripped() -> String {
    strip_comments(&read_rel("../openapp/src/lib.rs"))
}

/// Extract the BODY of the `pub mod prelude { … }` block from already-
/// comment-stripped umbrella source, by brace-balancing from the opening `{`
/// (the body contains nested `pub use crate::{ … }` groups, so a naive
/// first-`}` scan would truncate at the first group's close). Returns the
/// ws-normalized body text, or `""` if no `pub mod prelude` block is found.
fn prelude_body(stripped: &str) -> String {
    let Some(kw) = stripped.find("pub mod prelude") else {
        return String::new();
    };
    // Find the opening brace that starts the module body.
    let Some(open_rel) = stripped[kw..].find('{') else {
        return String::new();
    };
    let open = kw + open_rel;
    let bytes = stripped.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    let mut body_start = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                depth += 1;
                if depth == 1 {
                    body_start = i + 1;
                }
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // `i` is the matching close brace of `pub mod prelude`.
                    return normalize_ws(&stripped[body_start..i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Unbalanced (should never happen on real source) → empty so the
    // prelude-pin assertions fire honestly rather than reading the tail of file.
    String::new()
}

/// Comment-stripped + ws-normalized umbrella source with the `pub mod prelude`
/// block body REMOVED — this is the "top-level (outside the prelude)" surface,
/// so a prelude-only add can NOT false-green the top-level re-export pin and a
/// top-level-only add can NOT false-green the prelude pin (they are checked
/// against disjoint text). Returns `""` only if the prelude block is absent
/// (greenfield umbrella would still have the block — it pre-exists this entry).
fn umbrella_top_level_excluding_prelude(stripped: &str) -> String {
    let Some(kw) = stripped.find("pub mod prelude") else {
        // No prelude block at all → the whole file is "top level".
        return normalize_ws(stripped);
    };
    let Some(open_rel) = stripped[kw..].find('{') else {
        return normalize_ws(stripped);
    };
    let open = kw + open_rel;
    let bytes = stripped.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    let mut close = stripped.len();
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close = i + 1;
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Everything BEFORE `pub mod prelude` plus everything AFTER its close brace.
    let mut top = String::with_capacity(stripped.len());
    top.push_str(&stripped[..kw]);
    top.push(' ');
    top.push_str(&stripped[close..]);
    normalize_ws(&top)
}

// ── SITE 1: openapp-widgets crate-root `pub mod column_view;` ────────────────
#[test]
fn widgets_lib_declares_column_view_module() {
    let src = widgets_lib_code();
    assert!(
        src.contains("pub mod column_view") || src.contains("mod column_view"),
        "phase6.4 entry `column-view` requires `crates/openapp-widgets/src/lib.rs` to declare \
         the `column_view` module (`mod column_view;` or `pub mod column_view;`), homing the NEW \
         `src/column_view.rs`. No `column_view` module declaration found today (checked \
         comment-stripped). Land entry `column-view`'s core card. Gap: docs/WIDGETS.md:2439."
    );
}

// ── SITE 1: openapp-widgets crate-root re-export of BOTH `column_view` + `ColumnView`
#[test]
fn widgets_lib_reexports_column_view_free_fn_and_type() {
    let src = widgets_lib_code();
    let reexports_module = src.contains("pub use column_view::");
    let names_free_fn = src.contains("column_view");
    let names_type = src.contains("ColumnView");
    assert!(
        reexports_module && names_free_fn && names_type,
        "phase6.4 entry `column-view` requires `crates/openapp-widgets/src/lib.rs` to \
         `pub use column_view::{{column_view, ColumnView}};` at the crate root, mirroring \
         `pub use table_view::{{table_view, TableView}};` (lib.rs:465). Today: \
         pub-use-column_view-module={reexports_module}, names-`column_view`={names_free_fn}, \
         names-`ColumnView`={names_type} (checked comment-stripped). Land the core card."
    );
}

// ── SITE 2: the NEW `src/column_view.rs` actually defines the public symbols ──
#[test]
fn column_view_module_defines_public_widget_surface() {
    let src = normalize_ws(&strip_comments(&read_rel("src/column_view.rs")));
    let has_struct = src.contains("pub struct ColumnView");
    let has_free_fn = src.contains("pub fn column_view");
    assert!(
        has_struct && has_free_fn,
        "phase6.4 entry `column-view` requires NEW `crates/openapp-widgets/src/column_view.rs` to \
         define `pub struct ColumnView<…>` (the `TreeModel`-backed Miller-column renderable \
         holding the model + a `Signal<Vec<M::NodeId>>` selection path) AND the \
         `pub fn column_view<M: TreeModel>(model) -> ColumnView<M>` free constructor (mirroring \
         `pub fn table_view(...)`). Today: pub-struct-ColumnView={has_struct}, \
         pub-fn-column_view={has_free_fn} (checked comment-stripped). Land the core card. \
         Gap: docs/WIDGETS.md:2439 (`Multi-column variant ColumnView`)."
    );
}

// ── SITE 3: umbrella TOP-LEVEL re-export (outside the prelude block) ─────────
#[test]
fn umbrella_top_level_reexports_column_view_and_type() {
    let stripped = umbrella_lib_stripped();
    let top = umbrella_top_level_excluding_prelude(&stripped);
    let names_free_fn = top.contains("column_view");
    let names_type = top.contains("ColumnView");
    assert!(
        names_free_fn && names_type,
        "phase6.4 entry `column-view` requires the `openapp` umbrella crate \
         (`crates/openapp/src/lib.rs`) to re-export `column_view` + `ColumnView` at the \
         crate-root TOP LEVEL (so `openapp::ColumnView` / `openapp::column_view` resolve), \
         alongside the other widget re-exports. Checked the umbrella source with the \
         `pub mod prelude {{ … }}` block REMOVED (so a prelude-only add can't false-green this \
         top-level pin). Today: names-`column_view`={names_free_fn}, \
         names-`ColumnView`={names_type} (checked comment-stripped). Land the core card."
    );
}

// ── SITE 4: umbrella PRELUDE-BLOCK re-export (the `use openapp::prelude::*;` glob)
#[test]
fn umbrella_prelude_block_reexports_column_view_and_type() {
    let stripped = umbrella_lib_stripped();
    let body = prelude_body(&stripped);
    // Sanity: the prelude block pre-exists this entry; if extraction yields ""
    // the brace scan failed — surface that explicitly rather than silently
    // passing/failing on a misread.
    assert!(
        !body.is_empty(),
        "internal: failed to extract the `pub mod prelude {{ … }}` body from \
         `crates/openapp/src/lib.rs` — the brace-balancing scan found no block. The umbrella \
         prelude block pre-exists this entry (lib.rs:1390); a non-empty extraction is required \
         for this pin to mean anything."
    );
    let names_free_fn = body.contains("column_view");
    let names_type = body.contains("ColumnView");
    assert!(
        names_free_fn && names_type,
        "phase6.4 entry `column-view` requires the `openapp` umbrella PRELUDE block \
         (`pub mod prelude {{ … }}` at `crates/openapp/src/lib.rs:1390`) to re-export \
         `column_view` + `ColumnView` via a `pub use crate::{{…}};` entry, so \
         `use openapp::prelude::*;` ALONE reaches them (the PUBLIC-WIDGET idiom — distinct from \
         the top-level re-export checked separately). This pin reads ONLY the brace-balanced \
         prelude-block BODY, so a top-level-only umbrella add can NOT false-green it. Today: \
         names-`column_view`={names_free_fn}, names-`ColumnView`={names_type} (checked \
         comment-stripped, prelude-body-only). Land the core card."
    );
}
