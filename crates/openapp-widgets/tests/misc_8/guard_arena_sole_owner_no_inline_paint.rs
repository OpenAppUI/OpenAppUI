//! **COVERAGE SEAM (GREEN) — the AP#11 arena-sole-owner static guard-detector.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS (phase7.3-arena-ownership, entry T2-4, card `p7-3-04c`)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Entry 1 severance is "a widget owns its body by value and inline-paints it
//! via a bare `self.<field>.paint(ctx, rect)` (a 2-arg `Widget::paint`) with NO
//! `WidgetArena::insert_dyn` registration path" — so none of the arena-keyed
//! hooks fire for the body (see `behav_*_arena_severance.rs`). T2-4 lands an
//! **AP#11-style static guard**: a source-scan that FLAGS exactly that gesture,
//! so a future 8th severer fails CI.
//!
//! This file is the **detector's coverage seam**. It authors the guard-detector
//! algorithm in-test (`flags_inline_paint_severer`) — the reference logic card
//! `p7-3-04c` promotes into the production build/CI guard — and proves it against
//! REAL source-shape fixtures:
//!
//!   - a **severer** shape (mirrors `dialog.rs:386`
//!     `self.content.paint(ctx, inner_rect)`)                         → FLAGGED
//!   - the sanctioned **detached seam** (`ctx.paint_detached(&row)`,
//!     the ADR's ONE legal unregistered-paint, migrated G10 consumers) → NOT flagged
//!   - the known **false positive** (`rich_text_area.rs:2730`
//!     `self.block_renderer.paint(block, ctx, bounds)` — a 3-arg
//!     `BlockRenderer::paint`, NOT a 2-arg `Widget::paint`)            → NOT flagged
//!   - a **correctly-registered** wrapper (inline `self.x.paint(ctx)`
//!     but drained through `arena.insert_dyn` in `register_children`)  → NOT flagged
//!
//! Band-aid-immune: it exercises the detector against real severer / whitelist
//! **source strings**, not a boolean flag. The discriminators are load-bearing —
//! `ctx`-first-arg separates the 2-arg `Widget::paint` from the 3-arg
//! `block_renderer.paint(block, …)`; `insert_dyn` / `paint_detached` presence is
//! the principled whitelist that replaces ad-hoc per-file waivers.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  MUTATION VEHICLE (why this seam is mutation-resistant)
//!
//! The seeded `SEVERER_SRC` fixture INSIDE this file is the mutation vehicle. Any
//! weakening of `flags_inline_paint_severer` that lets the severer gesture slip
//! through — dropping the `.paint(ctx` rule, requiring a second token, inverting
//! the whitelist, or whitelisting on a bare `paint` substring — makes
//! `severer_shape_is_flagged` fail (the fixture is no longer FLAGGED) → RED.
//! Symmetrically, a detector that over-flags (loses the `ctx`-first-arg
//! discriminator, or forgets the `insert_dyn` / `paint_detached` whitelist) makes
//! one of the NOT-flagged asserts fail. The detector cannot be band-aided green
//! without actually distinguishing a real severer from the three real
//! non-severer shapes.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  STATUS: GREEN today + STAYS GREEN. This is a coverage seam, not a RED gate.
//!  It is `is_red=false` by design (WORKFLOW_PLANNING_GUIDE "Coverage allowance").
//!  Registry: docs/build/phase7.3-arena-ownership/INDEX.md
//!  DO NOT delete / weaken — it is the executable spec for the T2-4 guard.

#![forbid(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────────────
// THE DETECTOR — the reference AP#11 static-guard algorithm.
//
// Scans a source string and returns every line that inline-paints an owned
// field's body through a 2-arg `Widget::paint` (`self.<field>.paint(ctx, …)`)
// with NO sanctioned registration/detach path in the same source. This is the
// logic card `p7-3-04c` re-homes into the production guard; here it is exercised
// against fixtures instead of the live tree (the live tree still contains the
// pre-fix severers, so scanning it would not be a stable GREEN seam).
// ─────────────────────────────────────────────────────────────────────────────

/// Strip `//` line comments so a mention of `insert_dyn` / `paint_detached` /
/// `.paint(ctx` inside a comment can neither dodge the flag nor spuriously
/// whitelist (a real static guard tokenizes; the seam approximates that by
/// cutting each line at its first `//`). The fixtures carry no `//` inside a
/// string literal, so a naive cut is sufficient here.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Recognize delegation to framework child storage, requiring both a declared
/// owner field and that same field's realization call in register_children.
fn realizes_shared_owner(code: &str) -> bool {
    let Some(start) = code.find("fn register_children(") else {
        return false;
    };
    let Some(open) = code[start..].find('{').map(|offset| start + offset) else {
        return false;
    };
    let mut depth = 1usize;
    let mut end = open + 1;
    for byte in code[open + 1..].bytes() {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
        end += 1;
    }
    let body: String = code[open + 1..end]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    code.lines().any(|line| {
        let Some((field, ty)) = line.trim().split_once(':') else {
            return false;
        };
        let ty = ty.trim();
        let owner = ty.starts_with("ChildSlot")
            || ty.starts_with("ChildList")
            || ty.starts_with("openapp_widget::ChildSlot")
            || ty.starts_with("openapp_widget::ChildList");
        owner && body.contains(&format!("self.{}.realize(arena)", field.trim()))
    })
}

/// Parse the first complete argument list after `.paint(`. The Rust parser
/// handles nested expressions, struct literals, strings and trailing commas;
/// an unparseable call remains fail-closed in the caller.
fn paint_argument_count(tail: &str) -> Option<usize> {
    use syn::parse::Parser;
    for (end, ch) in tail.char_indices() {
        if ch != ')' {
            continue;
        }
        if let Ok(args) = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
            .parse_str(&tail[..end])
        {
            return Some(args.len());
        }
    }
    None
}

/// Return every flagged line (a 2-arg `Widget::paint` on an owned field, in a
/// source with no `insert_dyn` registration and no `paint_detached` seam).
fn flags_inline_paint_severer(src: &str) -> Vec<String> {
    let code = strip_line_comments(src);
    // File-level whitelist (the AP#11 static-guard style): a source that funnels
    // its children through `insert_dyn`, or paints them through the sanctioned
    // `ctx.paint_detached(&widget)` seam, is NOT a severer. Read off the
    // comment-stripped code so a comment mention cannot whitelist a severer.
    let registered_via_insert_dyn = code.contains("insert_dyn") || realizes_shared_owner(&code);
    let uses_detached_seam = code.contains("paint_detached");

    let mut flagged = Vec::new();
    for (idx, _) in code.match_indices(".paint(") {
        let line_start = code[..idx].rfind('\n').map_or(0, |at| at + 1);
        let line_end = code[idx..].find('\n').map_or(code.len(), |at| idx + at);
        let line = code[line_start..line_end].trim();
        let receiver = &code[line_start..idx];
        let arguments = &code[idx + ".paint(".len()..];
        let first_arg = arguments.trim_start();
        // SurfaceChrome::paint(ctx, bounds, defaults) paints a value part,
        // not an owned Widget child. Enforce the documented two-argument rule.
        if paint_argument_count(arguments).is_some_and(|count| count != 2) {
            continue;
        }

        let receiver_is_owned_field = receiver.contains("self.");
        let first_arg_is_ctx = first_arg.starts_with("ctx")
            && !first_arg.starts_with("ctx_") // don't match an identifier that merely starts with `ctx`
            && first_arg
                .as_bytes()
                .get(3)
                .map(|b| matches!(b, b',' | b')' | b' '))
                .unwrap_or(true);

        if receiver_is_owned_field && first_arg_is_ctx {
            if registered_via_insert_dyn || uses_detached_seam {
                continue; // whitelisted: registered, or via the sanctioned seam
            }
            flagged.push(line.to_string());
        }
    }
    flagged
}

// ─────────────────────────────────────────────────────────────────────────────
// FIXTURES — real source shapes (re-derived on the post-fold tree).
// ─────────────────────────────────────────────────────────────────────────────

/// A SEVERER: owns its body by value, inline-paints it via a 2-arg
/// `Widget::paint`, and never registers it (default no-op `register_children`).
/// Mirrors `crates/openapp-widgets/src/dialog.rs:386`
/// (`self.content.paint(ctx, inner_rect)`).
const SEVERER_SRC: &str = r#"
impl Renderable for Dialog {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        paint_card_chrome_around(ctx, bounds);
        let inner_rect = inner_content_rect(bounds);
        // SEVERANCE: the body is painted inline, never handed to insert_dyn.
        self.content.paint(ctx, inner_rect);
    }
}
"#;

/// The sanctioned DETACHED SEAM: a migrated G10 consumer paints a transient
/// composite `item_template` row through `ctx.paint_detached(&row_widget)` — the
/// ADR's ONE legal way to paint an unregistered widget. Mirrors the post-T2-4
/// `VirtualList` / `ListView` / `TableView` / `CommandPalette` item path.
const PAINT_DETACHED_SRC: &str = r#"
impl VirtualList {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        for row in self.visible_rows(bounds) {
            let row_widget = (self.item_template)(&row.value);
            // SANCTIONED: the one legal unregistered-paint seam.
            ctx.paint_detached(&row_widget);
        }
    }
}
"#;

/// The known FALSE POSITIVE: a 3-arg `BlockRenderer::paint(block, ctx, bounds)`,
/// NOT a 2-arg `Widget::paint`. Mirrors
/// `crates/openapp-widgets/src/rich_text_area.rs:2730`. Must NOT be flagged —
/// the `ctx`-first-arg discriminator excludes it (its first arg is `block`).
const BLOCK_RENDERER_SRC: &str = r#"
impl RichTextArea {
    fn paint_block(&self, block: &B::Block, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        self.block_renderer.paint(block, ctx, bounds);
    }
}
"#;

/// A CORRECTLY-REGISTERED wrapper: it owns `self.content` but funnels it through
/// `arena.insert_dyn` in `register_children` (the `InlineChildSlot` convention),
/// so even an inline `self.content.paint(ctx, …)` in the source is whitelisted —
/// registration means the body IS an arena child, not a severed value. Exercises
/// the `insert_dyn` whitelist arm so it is load-bearing (not dead) logic.
const REGISTERED_WRAPPER_SRC: &str = r#"
impl Widget for Card {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn register_children(&self, arena: &mut WidgetArena) {
        if let Some(child) = self.slot.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id.set(Some(id));
        }
    }
}
impl Renderable for Card {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        self.content.paint(ctx, bounds);
    }
}
"#;

// ─────────────────────────────────────────────────────────────────────────────
// TESTS
// ─────────────────────────────────────────────────────────────────────────────

/// The detector FLAGS a severer shape — the load-bearing assert. `SEVERER_SRC`
/// is the mutation vehicle: any relaxation of `flags_inline_paint_severer` that
/// stops flagging it fails HERE.
#[test]
fn severer_shape_is_flagged() {
    let flagged = flags_inline_paint_severer(SEVERER_SRC);
    assert!(
        flagged.iter().any(|l| l.contains("self.content.paint(ctx")),
        "GUARD: the AP#11 detector MUST flag a 2-arg `Widget::paint` on an owned \
         field with no registration path (mirrors dialog.rs:386 \
         `self.content.paint(ctx, inner_rect)`). Flagged lines = {flagged:?}. If \
         empty, the detector was weakened so a future 8th severer would pass CI."
    );
}

/// The detector does NOT flag the sanctioned `ctx.paint_detached(&widget)` seam —
/// the ADR's principled whitelist for painting an unregistered composite row.
#[test]
fn sanctioned_detached_seam_is_not_flagged() {
    let flagged = flags_inline_paint_severer(PAINT_DETACHED_SRC);
    assert!(
        flagged.is_empty(),
        "GUARD: the sanctioned `ctx.paint_detached(&row_widget)` seam MUST NOT be \
         flagged — it is the ONE legal way to paint an unregistered widget (the \
         G10 virtualization consumers). Flagged = {flagged:?}."
    );
}

/// The detector does NOT flag the 3-arg `block_renderer.paint(block, ctx, bounds)`
/// false positive — the `ctx`-first-arg discriminator excludes it.
#[test]
fn block_renderer_three_arg_is_not_flagged() {
    let flagged = flags_inline_paint_severer(BLOCK_RENDERER_SRC);
    assert!(
        flagged.is_empty(),
        "GUARD: the 3-arg `BlockRenderer::paint(block, ctx, bounds)` \
         (rich_text_area.rs:2730) is NOT a `Widget::paint` and MUST NOT be flagged \
         — its first arg is `block`, not `ctx`. Flagged = {flagged:?}. A detector \
         that flags it would produce a permanent false-positive CI failure."
    );
}

/// The detector does NOT flag an inline `self.content.paint(ctx, …)` when the
/// source funnels the body through `arena.insert_dyn` — registration means the
/// body is a real arena child, not a severed value. Exercises the `insert_dyn`
/// whitelist arm.
#[test]
fn registered_wrapper_is_not_flagged() {
    let flagged = flags_inline_paint_severer(REGISTERED_WRAPPER_SRC);
    assert!(
        flagged.is_empty(),
        "GUARD: a wrapper that drains its child through `arena.insert_dyn` in \
         `register_children` is NOT a severer even if it inline-paints — the body \
         IS an arena child. Flagged = {flagged:?}. If non-empty, the detector lost \
         its `insert_dyn` whitelist and would false-positive every correctly \
         registered wrapper."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  LIVE-TREE GUARD (card p7-3-04c) — the promotion.
//
//  The four fixture tests above are the executable spec + mutation vehicle (kept
//  BYTE-IDENTICAL). This section applies the SAME `flags_inline_paint_severer`
//  detector to the LIVE `openapp-widget` + `openapp-widgets` src trees and asserts
//  no UNSANCTIONED inline-paint severer survives the Wave-1..4 migrations + the
//  `04a` `ctx.paint_detached` seam. A future 8th severer added to either crate
//  fails CI here — the "structurally impossible to reintroduce" end state.
//
//  THREE sanctioned non-severer shapes are NOT flagged:
//    1. `insert_dyn`-drained wrappers   — file-level whitelist (in the detector)
//    2. the `ctx.paint_detached` G10 seam — file-level whitelist (in the detector)
//    3. TRANSPARENT FORWARDING WRAPPERS  — this section's audited allow-list
//
//  Shape 3 is a wrapper that inline-paints `self.<field>` but FORWARDS
//  `register_children` to that same field (so the field's subtree IS registered in
//  the arena — the body is not severed) and whose own node is `insert_dyn`'d by
//  the runtime / a parent. The detector's file-level `insert_dyn` / `paint_detached`
//  token check does not cover these three (those tokens live in `runtime.rs` / the
//  inner widget), so they are exonerated here EXPLICITLY — never silently: each
//  entry carries a justification AND is re-validated (it MUST still be flagged, and
//  MUST still forward its child registration; if a listed wrapper stops forwarding
//  it may have silently become a real severer → RED). Any inline-painter in ANY
//  OTHER file is a residual severer and fails the guard.
// ═════════════════════════════════════════════════════════════════════════════

use std::path::{Path, PathBuf};

/// The two widget `src` roots the live-tree guard scans (workspace-relative).
const SRC_ROOTS: &[&str] = &["crates/openapp-widget/src", "crates/openapp-widgets/src"];

/// The audited allow-list of sanctioned TRANSPARENT FORWARDING WRAPPERS: files
/// that inline-paint `self.<field>` yet are NOT severers because they forward
/// `register_children` to that field (its subtree is registered) and their own
/// node is `insert_dyn`'d by the runtime / a parent. `(path suffix, justification)`.
///
/// NOT a silent whitelist: every entry is justified and re-validated by the guard
/// (must still be flagged + must still forward). A new inline-painter added to any
/// OTHER file is a residual severer and fails the guard.
/// How a sanctioned wrapper proves it is a TRANSPARENT wrapper (not a distinct
/// severed body) — validated per-entry by check (3) below.
#[derive(Clone, Copy)]
enum WrapperKind {
    /// The wrapper inline-paints `self.<field>` but FORWARDS `register_children`
    /// to that field, so the field's arena subtree IS registered (not severed).
    ForwardsRegistration,
    /// The wrapper inline-paints a SHARED (`Rc`) view whose own
    /// `register_children` drains nothing, and FORWARDS `children` to it, so
    /// every child the view mounts stays reachable through the wrapper.
    ForwardsSharedViewChildren,
}

const SANCTIONED_FORWARDING_WRAPPERS: &[(&str, WrapperKind, &str)] = &[
    (
        "openapp-widgets/src/canvas_editor.rs",
        WrapperKind::ForwardsSharedViewChildren,
        "EditorCanvas is the editors' canvas-only SceneView under a key-handling \
         adapter: the view is shared with the editor handle, registers no \
         children of its own, and the adapter forwards paint, geometry, mount, \
         children, events and accessibility to it",
    ),
    // phase7.3-popup-arena-migration — the `openapp-widget/src/popup.rs` entry
    // is REMOVED: `Popup` no longer inline-paints its content. Post-migration
    // it is a non-generic id-storing struct whose `register_children` drains the
    // content through `WidgetArena::insert_dyn` (a first-class arena node), and
    // whose `paint` is a LOCAL-BINDING pre-drain fallback (`content.paint`, not
    // `self.content.paint`) — so the detector no longer flags the file, and a
    // stale allow-list entry would fail the STALE-entry assertion below.
    (
        "openapp-widgets/src/diff_view.rs",
        WrapperKind::ForwardsRegistration,
        "DiffView is its body Column under another type name: paint, children, \
         register_children, forget_child and layout all forward to `self.body`",
    ),
    (
        "openapp-widgets/src/print_preview/view.rs",
        WrapperKind::ForwardsRegistration,
        "PrintPreview is its body Column under another type name: paint, children, \
         register_children, forget_child and layout all forward to `self.body`",
    ),
];

/// True if the source FORWARDS a child's `register_children` — a CALL (not the
/// trait-method definition) on a `self.<field>` receiver whose callee contains
/// `register_children(` (covers `overlay_register_children` too). A real severer
/// keeps the default no-op `register_children` and forwards nothing.
fn forwards_child_registration(src: &str) -> bool {
    strip_line_comments(src).lines().any(|l| {
        let t = l.trim();
        !t.starts_with("fn ") && t.contains("self.") && t.contains("register_children(")
    })
}

/// Recursively collect every `.rs` file under `dir`.
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Workspace root = two levels above this crate's manifest dir
/// (`<root>/crates/openapp-widgets`).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate manifest dir has a <root>/crates/<crate> shape")
        .to_path_buf()
}

/// **LIVE-TREE GUARD — lands GREEN on the clean post-migration tree.**
///
/// Runs the fixture-proven `flags_inline_paint_severer` over every `.rs` under the
/// two widget src roots and asserts NO unsanctioned inline-paint severer survives.
/// The three sanctioned transparent forwarding wrappers are exonerated by the
/// audited allow-list (each re-validated). A future 8th severer added anywhere else
/// fails CI here. AP#18: revert any Wave-1..4 wrapper migration (restore a bare
/// `self.<field>.paint(ctx, …)` in a file with no insert_dyn / paint_detached /
/// register_children-forward) → the guard flags it → RE-RED.
#[test]
fn live_tree_carries_no_unsanctioned_inline_paint_severer() {
    let root = workspace_root();

    // Gather (workspace-relative path, flagged lines) for every flagged file.
    let mut flagged_files: Vec<(String, Vec<String>)> = Vec::new();
    for rel_root in SRC_ROOTS {
        let abs_root = root.join(rel_root);
        assert!(
            abs_root.is_dir(),
            "GUARD: src root {rel_root} not found (expected at {}). The guard cannot \
             scan a missing tree — check the crate layout.",
            abs_root.display()
        );
        let mut files = Vec::new();
        collect_rs_files(&abs_root, &mut files);
        for path in files {
            let src = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("GUARD: cannot read {}: {e}", path.display()));
            let flagged = flags_inline_paint_severer(&src);
            if !flagged.is_empty() {
                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                flagged_files.push((rel, flagged));
            }
        }
    }

    // Partition flagged files into sanctioned forwarding wrappers vs residual severers.
    let mut residual: Vec<(String, Vec<String>)> = Vec::new();
    let mut seen_sanctioned: Vec<&str> = Vec::new();
    for (rel, lines) in &flagged_files {
        match SANCTIONED_FORWARDING_WRAPPERS
            .iter()
            .find(|entry| rel.ends_with(entry.0))
        {
            Some(entry) => seen_sanctioned.push(entry.0),
            None => residual.push((rel.clone(), lines.clone())),
        }
    }

    // (1) No residual severer — the load-bearing enforcement assert.
    assert!(
        residual.is_empty(),
        "GUARD (AP#11): the live openapp-widget/openapp-widgets src tree carries an \
         UNSANCTIONED inline-paint severer — a 2-arg `Widget::paint` on an owned \
         field with no insert_dyn / paint_detached / register_children-forwarding \
         path. Residual = {residual:?}. Migrate it (arena.insert_dyn its child); or, \
         if it is a genuine transparent forwarding wrapper, add it to \
         SANCTIONED_FORWARDING_WRAPPERS with a justification — do NOT weaken the \
         detector."
    );

    // (2) No STALE allow-list entry — an entry that no longer flags is dead and
    //     must be removed, so the audited list stays live (not a rubber stamp).
    for (suffix, _kind, _why) in SANCTIONED_FORWARDING_WRAPPERS {
        assert!(
            seen_sanctioned.contains(suffix),
            "GUARD: sanctioned-wrapper allow-list entry {suffix} was NOT flagged by \
             the detector — it is stale (the file changed shape). Remove the entry \
             so the allow-list stays a live audit."
        );
    }

    // (3) Each sanctioned wrapper MUST still prove its transparency per its
    //     declared `WrapperKind` — a `ForwardsRegistration` wrapper must still
    //     forward `register_children`. If a listed wrapper stops proving its
    //     shape it may have silently become a real severer → RED.
    for (suffix, kind, _why) in SANCTIONED_FORWARDING_WRAPPERS {
        let path = root.join("crates").join(suffix);
        let src = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "GUARD: cannot read sanctioned wrapper {}: {e}",
                path.display()
            )
        });
        match kind {
            WrapperKind::ForwardsRegistration => assert!(
                forwards_child_registration(&src),
                "GUARD: sanctioned wrapper {suffix} no longer FORWARDS register_children \
                 to its inline-painted field — the transparent-wrapper justification no \
                 longer holds; it may have become a real severer. Re-audit before \
                 keeping it on the allow-list."
            ),
            WrapperKind::ForwardsSharedViewChildren => assert!(
                strip_line_comments(&src)
                    .lines()
                    .any(|l| l.trim() == "self.view.children(out)"),
                "GUARD: sanctioned wrapper {suffix} no longer FORWARDS `children` to \
                 its shared inline-painted view — the view's mounted children would \
                 be unreachable through it. Re-audit before keeping it on the \
                 allow-list."
            ),
        }
    }
}

const SHARED_OWNER_WRAPPER: &str = r#"
struct Wrapper {
    content: ChildSlot,
}
impl Widget for Wrapper {
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.content.realize(arena);
    }
}
impl Renderable for Wrapper {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        self.decoration.paint(ctx, bounds);
    }
}
"#;

#[test]
fn shared_owner_realization_is_a_registration_path() {
    assert!(flags_inline_paint_severer(SHARED_OWNER_WRAPPER).is_empty());
}

#[test]
fn a_shared_owner_declaration_without_realization_still_flags_inline_paint() {
    let missing = SHARED_OWNER_WRAPPER.replace("self.content.realize(arena);", "");
    assert_eq!(flags_inline_paint_severer(&missing).len(), 1);
}

#[test]
fn a_commented_shared_owner_realization_does_not_satisfy_registration() {
    let commented = SHARED_OWNER_WRAPPER.replace(
        "self.content.realize(arena);",
        "// self.content.realize(arena);",
    );
    assert_eq!(flags_inline_paint_severer(&commented).len(), 1);
}

#[test]
fn forwarding_shape_control_is_not_an_exemption_for_the_actual_findbar_widget() {
    // Keep the generic classification validator exercised even when the live
    // sanctioned roster is empty. No production path is added to that roster.
    let kind = WrapperKind::ForwardsRegistration;
    match kind {
        WrapperKind::ForwardsRegistration => {
            assert!(forwards_child_registration("fn register_children(&mut self,arena:&mut A) {\n self.inner.overlay_register_children(arena);\n}"));
            assert!(!forwards_child_registration(
                "fn register_children(&mut self,arena:&mut A) {}"
            ));
        }
        WrapperKind::ForwardsSharedViewChildren => {
            unreachable!("the control above names the registration kind")
        }
    }
    let root = workspace_root();
    let source =
        std::fs::read_to_string(root.join("crates/openapp-widgets/src/find_bar.rs")).unwrap();
    assert!(
        flags_inline_paint_severer(&source).is_empty(),
        "actual FindBar cannot regain an inline-painted body field"
    );
}

#[test]
fn three_argument_surface_parts_are_not_widget_children() {
    let surface =
        "self.surface.paint(ctx, bounds, Style { background: Some(ink), ..Default::default() });";
    assert!(flags_inline_paint_severer(surface).is_empty());
    let nested = "self.surface.paint(\n ctx, bounds, defaults(\")\", (1, 2)),\n);";
    assert!(flags_inline_paint_severer(nested).is_empty());
}

#[test]
fn multiline_two_argument_children_still_require_registration() {
    let child =
        "self.content.paint(\n ctx, bounds.with_size(Size { width: 2.0, height: 3.0 }),\n);";
    assert_eq!(flags_inline_paint_severer(child).len(), 1);
    assert_eq!(
        flags_inline_paint_severer("self.content.paint(ctx, bounds);").len(),
        1
    );
}
