//! Architecture-conformance guards for the `arch-s10-scene` audit chunk
//! (§10 Scene graph) of `openapp-scene`, per `docs/ARCHITECTURE.md` §10.3.
//!
//! Two flavors of guard live here:
//!  - SPEC-RED / SOURCE-PRESENCE: pins a documented-but-missing feature —
//!    reads the owning source file via `CARGO_MANIFEST_DIR` and asserts the
//!    documented symbol is PRESENT; RED until the feature lands.
//!  - ANTI-DRIFT / RETRACTION: pins a symbol the full §1–18 conformance
//!    audit RETRACTED from `ARCHITECTURE.md` (ruling the code's ABSENCE
//!    correct) — asserts the retracted symbol stays ABSENT, so it goes RED
//!    again if someone re-introduces it. The three `selection` guards below
//!    were flipped to this flavor after §10.3 (commit 457a26e9d) deleted the
//!    aspirational `SceneView.selection` field / `SceneSelection` type and
//!    ruled selection a consumer/app-model concern, permanently out of
//!    SceneView's scope (not scheduled in PLAN_V0_2.md / FUTURE_FEATURES.md).
//!    These are decoupled from the (still-stale, unswept) `docs/CRATES.md`
//!    Crate 8 listing — they pin the authoritative CODE side.
//!
//! (`CARGO_MANIFEST_DIR` for an integration test in
//! `crates/openapp-scene/tests/` is `crates/openapp-scene`, so the
//! relative paths below are crate-root-relative.)

use std::fs;

/// Read a crate-root-relative source file. The relative path is
/// resolved against `CARGO_MANIFEST_DIR` (= `crates/openapp-scene`).
/// Returns the file contents, or panics with a diagnostic. Callers here
/// only pass files that DO exist (`scene_view.rs`, `lib.rs`); the
/// retraction guards that assert a file is ABSENT (`selection.rs`) probe
/// existence directly and never call `read_src`, since a missing file is
/// the by-design state, not a failure.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("spec-red: cannot read documented source file {path}: {e}"))
}

/// Collapse all ASCII whitespace so substring matches are tolerant of
/// formatting (line breaks, indentation, spacing inside `< >`).
fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<String>()
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C9 — SceneView<N> has NO `selection` field (retracted)
// ───────────────────────────────────────────────────────────────────────────

// ANTI-DRIFT (retraction guard): the §10.3 conformance reconcile
// (commit 457a26e9d, "docs(arch): reconcile §9/§10 — conformance audit
// batch 4") DELETED the aspirational `selection: Signal<Vec<usize>>`
// field from the SceneView sketch, ruling: "no `selection` field —
// selection is a consumer/app-model concern (see the §10.4 node editor),
// not owned by SceneView." This is a PERMANENT architectural ruling
// (consumer-owned), not a v0.1 deferral — neither PLAN_V0_2.md nor
// FUTURE_FEATURES.md schedules a SceneView-owned selection. The code was
// therefore ruled CORRECT for never having had the field. This guard was
// authored (2026-05-31) as a SPEC-RED asserting the field PRESENT; it is
// now inverted into a CODE-SIDE absence guard so it goes RED again if
// someone re-introduces the retracted `selection` field on SceneView.
#[test]
fn sceneview_has_no_selection_field() {
    let src = squeeze(&read_src("src/scene_view.rs"));
    assert!(
        !src.contains("selection:Signal<Vec<usize>>"),
        "ARCH §10.3 (reconciled by commit 457a26e9d) rules SceneView owns \
         NO `selection` field — selection is a consumer/app-model concern, \
         not owned by SceneView. scene_view.rs must NOT declare a \
         `selection: Signal<Vec<usize>>` field (current fields: nodes, \
         node_ids, viewport, viewport_cell, z_sort_cache, gestures, \
         last_paint_bounds, own_id)."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C11 — SceneView<N>'s viewport is a typed `Signal<Viewport>`
// ───────────────────────────────────────────────────────────────────────────

// GREEN (post viewport-collapse): the §10.3 reconcile replaced the raw
// `viewport: Signal<Affine>` + folded-into-the-matrix zoom with a typed
// `viewport: Signal<Viewport>`, where `Viewport` is a conformal 2D
// similarity carrying a discrete `zoom: Zoom` field (its 4 DOF are pan.x,
// pan.y, zoom, rotation). This pins that zoom is a discrete typed field on
// the stored viewport — never folded into a raw `Affine`.
#[test]
fn sceneview_viewport_is_typed_signal() {
    let host = squeeze(&read_src("src/scene_view.rs"));
    let controller = squeeze(&read_src("src/scene_controls.rs"));
    // The view and retained handle share the same controller; the typed signal
    // remains canonical rather than a second camera or a raw affine store.
    assert!(host.contains("control:Rc<SceneController>,"));
    assert!(controller.contains("viewport:Signal<Viewport>,"));
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C17 — Scroll -> pan viewport; Cmd+Scroll -> zoom
// ───────────────────────────────────────────────────────────────────────────

// SPEC-RED: SceneView scroll-to-pan / Cmd+Scroll-to-zoom — ARCH §10.3 L4069,4082
// status=missing → source-presence. `Widget::handle`
// (scene_view.rs:404-424) only matches `MouseDown { button: Left, .. }`
// and a catch-all `_ => EventResult::Ignored`; there is NO `UiEvent::Scroll`
// arm, so scroll events never pan/zoom the viewport. The documented
// behavior (§10.3 L4069 "Scroll -> pan viewport. Cmd+Scroll -> zoom",
// §10.3 L4082 "Viewport / pan / zoom") requires the `handle` body to
// match the `Scroll` variant.
#[test]
fn sceneview_handle_maps_scroll_to_viewport() {
    let src = read_src("src/scene_view.rs");
    // Confine the search to the `Widget::handle` body so we don't
    // green on the unrelated doc-comment text elsewhere in the file.
    let handle_at = src
        .find("fn handle(")
        .expect("scene_view.rs must define `fn handle(` for SceneView's Widget impl");
    let handle_body = &src[handle_at..];
    assert!(
        handle_body.contains("UiEvent::Scroll"),
        "ARCHITECTURE.md §10.3 L4069 documents Scroll -> pan viewport \
         (Cmd+Scroll -> zoom), but SceneView::handle has no `UiEvent::Scroll` \
         arm (only MouseDown + a catch-all `_ => Ignored`)."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C20 — `Viewport` type in module viewport.rs (pan/zoom/scale)
// ───────────────────────────────────────────────────────────────────────────

// SPEC-RED: Viewport type module — CRATES.md L1647,1656
// status=missing → source-presence. CRATES.md Crate 8 module layout
// (L1647) lists `viewport.rs // Viewport: pan, zoom, scale` and the
// public API (L1656) re-exports `pub use viewport::Viewport;`. The crate
// currently has only lib.rs / scene_node.rs / scene_view.rs — no
// viewport.rs and no `Viewport` type. `read_src` panics on the missing
// file (RED); once `viewport.rs` exists with a `Viewport` type this
// greens.
#[test]
fn viewport_module_defines_viewport_type() {
    let src = squeeze(&read_src("src/viewport.rs"));
    let has_viewport_type = src.contains("structViewport")
        || src.contains("enumViewport")
        || src.contains("typeViewport");
    assert!(
        has_viewport_type,
        "CRATES.md L1647 documents `viewport.rs // Viewport: pan, zoom, scale`, \
         but src/viewport.rs defines no `Viewport` type."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C21 — NO `selection.rs` module / `SceneSelection` type (retracted)
// ───────────────────────────────────────────────────────────────────────────

// ANTI-DRIFT (retraction guard): CRATES.md Crate 8 (L1769/L1778) still
// lists a `selection.rs // SceneSelection<Id>` module + a
// `pub use selection::SceneSelection;` re-export, but this is STALE
// intra-doc drift — CRATES.md was NOT swept by the full §1–18 conformance
// audit. The AUTHORITATIVE doc `ARCHITECTURE.md` §10.3 (reconciled by
// commit 457a26e9d) rules selection is a consumer/app-model concern, NOT
// owned by SceneView. There is therefore no `selection.rs` module and no
// `SceneSelection` type by design (a permanent ruling — not scheduled in
// PLAN_V0_2.md / FUTURE_FEATURES.md). This guard is deliberately decoupled
// from the stale CRATES.md: it asserts the CODE side — no `selection.rs`
// exists — so it passes WITHOUT any CRATES.md change, and goes RED again
// if someone adds a `selection.rs` defining a `SceneSelection` type.
#[test]
fn no_scene_selection_module_exists() {
    // Do NOT call `read_src` here — it panics on a missing file, which is
    // exactly the by-design state we are asserting. Probe existence
    // directly instead.
    let path = format!("{}/src/selection.rs", env!("CARGO_MANIFEST_DIR"));
    let exists = std::path::Path::new(&path).exists();
    // If the file ever reappears, also fail on the retracted type symbol
    // so a reintroduction is caught even if the file were repurposed.
    let defines_scene_selection = if exists {
        let src = squeeze(&fs::read_to_string(&path).unwrap_or_default());
        src.contains("structSceneSelection")
            || src.contains("enumSceneSelection")
            || src.contains("typeSceneSelection")
    } else {
        false
    };
    assert!(
        !exists && !defines_scene_selection,
        "ARCH §10.3 (reconciled by commit 457a26e9d) rules SceneView owns no \
         selection — selection is a consumer/app-model concern. There must be \
         NO `src/selection.rs` module and no `SceneSelection` type in \
         openapp-scene. (CRATES.md L1769/L1778 still lists them, but that is \
         stale intra-doc drift the audit did not sweep — this guard pins the \
         authoritative CODE side.) Found selection.rs exists={exists}, \
         defines_scene_selection={defines_scene_selection}."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C8 — SceneView<N> field `nodes: Vec<N>`
// ───────────────────────────────────────────────────────────────────────────

// CONFORMANCE: SceneView<N> holds its scene nodes in a `Vec<N>` field —
// ARCH §10.3 (the SceneView Widget code SKETCH shows `nodes: Vec<N>`).
// The doc's struct body is an ILLUSTRATIVE sketch; the real field wraps
// the vec in `RefCell` (`nodes: RefCell<Vec<N>>`, scene_view.rs:81) for
// interior mutability — SceneView mutates its node buffer through `&self`
// (e.g. `set_nodes(&self, ...)` / `push(&self, ...)`), which a bare
// `Vec<N>` cannot support without `&mut self`. This is a PRIVATE
// field, not public API, so the `RefCell` wrapper is an implementation
// detail that conforms to the doc's intent (SceneView owns a `Vec<N>` of
// nodes). This guard pins that intent: the node buffer is a `Vec<N>`
// (behind RefCell, shared with keyed native-content adapters through Rc).
#[test]
fn sceneview_nodes_field_is_vec_n() {
    let src = read_src("src/scene_view.rs");
    // Scope to the `pub struct SceneView<...> { ... }` body so method
    // parameter signatures (`with_nodes(nodes: Vec<N>)`,
    // `set_nodes(&self, nodes: Vec<N>)`) do NOT count as the field.
    let struct_at = src
        .find("pub struct SceneView")
        .expect("scene_view.rs must define `pub struct SceneView`");
    let after = &src[struct_at..];
    let open = after.find('{').expect("SceneView struct must have a body");
    let close = after[open..]
        .find('}')
        .expect("SceneView struct body must close")
        + open;
    let struct_body = squeeze(&after[open..=close]);
    assert!(
        struct_body.contains("nodes:Rc<RefCell<Vec<Rc<N>>>>"),
        "ARCHITECTURE.md §10.3 documents `SceneView<N>` holding its nodes in a \
         `Vec<N>` field; the code stores it as `nodes: RefCell<Vec<N>>` \
         (scene_view.rs:81) — the `RefCell` gives interior mutability for \
         `&self` mutation (`set_nodes` / `push`). The `Vec<N>` \
         node buffer must be present (behind that wrapper), but the struct body \
         declares no `nodes: RefCell<Vec<N>>` field."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C13 — paint culls nodes whose bounds don't intersect viewport
// ───────────────────────────────────────────────────────────────────────────

// SPEC-RED: SceneView paint viewport culling — ARCH §10.3 L4045-4050; CRATES.md L1648
// status=partial. `Renderable::paint` (scene_view.rs:359-401) already
// sorts by z_index and applies the viewport transform, but step 3 of the
// documented paint algorithm — "Cull nodes whose bounds don't intersect
// viewport" (§10.3 L4048) — is absent: the paint loop walks EVERY node
// (`for &i in cache.iter()`) with no intersection test. Source-presence
// guard: the `fn paint(` body must reference an `intersect`-style
// viewport-cull predicate. FAILS today (no `intersect` in paint); greens
// when culling lands.
#[test]
fn sceneview_paint_culls_offscreen_nodes() {
    let src = read_src("src/scene_view.rs");
    let paint_at = src
        .find("fn paint(")
        .expect("scene_view.rs must define `fn paint(` for SceneView's Renderable impl");
    // Scope to the paint impl (from `fn paint(` to the end of the
    // Renderable block / start of the `impl<N: SceneNode> Widget` impl —
    // renamed from `Interactive` by CARD F1, commit c056f7942) so we don't
    // green on culling code elsewhere.
    let after_paint = &src[paint_at..];
    let paint_body_end = after_paint.find("impl<N: SceneNode> Widget").expect(
        "paint-body end delimiter not found — the impl header in \
             scene_view.rs (`impl<N: SceneNode> Widget for SceneView<N>`, the \
             first impl block after the Renderable `paint` body) was renamed; \
             update this delimiter. Do NOT let it silently widen the slice to \
             the whole file (that risks a false-GREEN once culling code lands \
             below the paint body).",
    );
    let paint_body = &after_paint[..paint_body_end];
    assert!(
        paint_body.contains("intersect"),
        "ARCHITECTURE.md §10.3 L4048 documents that `SceneView::paint` culls \
         nodes whose bounds don't intersect the viewport, but the paint loop \
         walks every node with no intersection/cull test."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C16 — hit-test picks topmost via descending z_index sort key
// ───────────────────────────────────────────────────────────────────────────

// CONFORMANCE: SceneView hit-test picks topmost via descending-z dispatch
// — ARCH §10.3 (the SceneView Widget code SKETCH). The doc's `impl
// Interactive` body is an ILLUSTRATIVE sketch (inline `// 1. 2. 3.`
// pseudo-comments + the prose "Find topmost node under cursor (highest
// z_index wins)"); its literal `sorted.sort_by_key(|n| -n.z_index())`
// expresses the BEHAVIOR "highest z_index wins / topmost dispatched
// first", it is not a normative pin on the literal negated-key string.
// The code realizes that exact behavior via a single shared z-sort cache
// sorted ASCENDING (`cache.sort_by_key(|&i| nodes[i].z_index())`,
// scene_view.rs:528) which hit-test walks in REVERSE (`cache.iter().rev()`,
// scene_view.rs:490 / :742) — topmost-first, same order the doc's
// descending sort produces. The behavior is proven by the passing unit
// test `higher_z_wins_overlap_hit_test` (scene_view.rs:1136). This guard
// pins the BEHAVIOR: hit-test walks the z-sort cache topmost-first
// (reverse of the ascending sort key) so the highest z_index wins.
#[test]
fn sceneview_hit_test_sorts_descending_by_z_index() {
    crate::common::on_main(|| {
        use crate::common::{RectNode, SceneFixture};
        use openapp_geo::space::{Point, Rect};
        use openapp_scene::SceneView;

        let view = SceneFixture::new(
            SceneView::with_nodes(vec![
                RectNode::rect(0., 0., 50., 50.).with_z(5),
                RectNode::rect(0., 0., 50., 50.).with_z(1),
                RectNode::rect(0., 0., 50., 50.).with_z(5),
                RectNode::rect(60., 60., 20., 20.).with_z(20),
            ]),
            Rect::new(0., 0., 100., 100.),
        );
        // Skip the non-covering highest-z node, then choose the last declared
        // of the covering nodes tied at the highest z.
        assert_eq!(view.hit_test_window_point(Point::new(25., 25.)), Some(2));
        assert_eq!(view.hit_test_window_point(Point::new(65., 65.)), Some(3));
        assert_eq!(view.hit_test_window_point(Point::new(90., 90.)), None);
    });
}

// ───────────────────────────────────────────────────────────────────────────
// arch-s10-scene:C22 — lib.rs re-exports Viewport; must NOT re-export SceneSelection
// ───────────────────────────────────────────────────────────────────────────

// CONFORMANCE + ANTI-DRIFT (retraction guard): originally this asserted
// lib.rs re-exports BOTH `Viewport` AND `SceneSelection` (CRATES.md
// L1653-1658). The `Viewport` re-export SHIPPED (lib.rs:
// `pub use viewport::{... Viewport ...}`) and remains a valid conformance
// pin. The `SceneSelection` re-export was RETRACTED: ARCH §10.3
// (reconciled by commit 457a26e9d) rules selection is a consumer/app-model
// concern, not owned by SceneView, so there is no `selection` module and
// no `SceneSelection` to re-export (permanent ruling — not scheduled in
// PLAN_V0_2.md / FUTURE_FEATURES.md). CRATES.md L1778 still lists the
// re-export, but that is stale intra-doc drift the audit did not sweep.
// This guard asserts the authoritative CODE side directly (independent of
// CRATES.md): lib.rs DOES re-export `Viewport` and does NOT re-export
// `SceneSelection`, so it goes RED again if the retracted re-export is
// re-added.
#[test]
fn lib_reexports_viewport_but_not_scene_selection() {
    let src = read_src("src/lib.rs");
    assert!(
        src.contains("Viewport"),
        "lib.rs must publicly re-export `Viewport` (shipped: \
         `pub use viewport::{{... Viewport ...}}`), but no `Viewport` \
         re-export is present."
    );
    assert!(
        !src.contains("SceneSelection"),
        "ARCH §10.3 (reconciled by commit 457a26e9d) rules SceneView owns no \
         selection (consumer/app-model concern), so lib.rs must NOT re-export \
         a `SceneSelection` type. (CRATES.md L1778 still lists \
         `pub use selection::SceneSelection;`, but that is stale intra-doc \
         drift the audit did not sweep — this guard pins the authoritative \
         CODE side.)"
    );
}
