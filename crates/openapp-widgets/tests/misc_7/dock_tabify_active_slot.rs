//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-02.
//!
//! SOURCE-PRESENCE guard pinning the NEW `DockArea` / `DockPanel` widget's
//! **self-managing tabified-active-slot** contract — the arena-residency
//! behavior the brief names: in a `Tabbed` slot of 2+ `DockPanel`s with
//! `active: Signal<usize>`, ONLY the active panel gets a real (non-zero,
//! slot-filling) region rect, and an EXTERNAL `active.set(i)` re-layout SWITCHES
//! which panel is visible — because `DockArea::structural_placement` reads
//! `active.get()` under the per-widget layout-tracking guard (the
//! RadioGroup / DisclosureGroup / Splitter self-managing idiom), NOT a dead
//! `dynamic()` / `show()` reactive node.
//!
//! # The gap this witness drives (file:line)
//! `crates/openapp-widgets/src/dock.rs` DOES NOT EXIST at HEAD
//! (`phase6.4-plan @ origin/main b6253acc`). There is no `DockArea` type, no
//! `DockPanel` type, no `Tabbed` slot, no re-export from
//! `crates/openapp-widgets/src/lib.rs`, and no umbrella prelude entry in
//! `crates/openapp/src/lib.rs` (`pub mod prelude` ~line 1390). The widget is
//! specced only as prose: `docs/WIDGETS.md:2421-2425` (A.1.1 Dock Widgets &
//! MDI — "v0.1 ship: `DockArea` + `DockPanel`. Drag-to-tabify, …"),
//! `docs/SCAFFOLD.md:258`, `docs/SECURITY.md:383` (`LayoutSnapshot`
//! persistence). Verified ABSENT during authoring:
//! `grep -rnE '\bDockArea\b|\bDockPanel\b' crates/openapp-widgets/src/` is empty.
//!
//! # Why SOURCE-PRESENCE, not BEHAVIORAL (the honest form for an ABSENT type)
//! The brief's IDEAL observable is the genuine REAL arena-residency behavioral
//! gate: mount a `DockArea` whose layout has a `Tabbed` slot of 2+ `DockPanel`s
//! with `active: Signal<usize> = 0`; after `Runtime::layout`, assert the ACTIVE
//! panel has a non-zero, slot-filling region rect and the INACTIVE panel(s)
//! have zero-size / off-slot rects (read from `bounds_for_test_support`); then
//! EXTERNAL `active.set(1)` + (paint(MockPainter) to ARM the nothing-dirty skip
//! gate, per `splitter_layout.rs:358`) + re-layout, and assert the visible
//! (non-zero-rect) panel SWITCHED. That behavioral witness is the EXECUTION
//! author's job — authored AT EXECUTION once `DockArea` exists. It CANNOT be
//! authored here: `DockArea` / `DockPanel` / `Tabbed` are un-nameable today, so
//! a behavioral body referencing `DockArea::new(..)` would be a COMPILE error
//! (E0433 unresolved import), NOT a right-reason runtime RED. Per the
//! ABSENT-API witness idiom (precedent:
//! `crates/openapp-widgets/tests/spec_red_p5_4_splitter_api.rs`,
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`),
//! this guard reads the target source as TEXT via `std::fs`, strips comments
//! (so rustdoc MENTIONS of `active` / `Tabbed` / `DockPanel` cannot
//! false-green), strips ALL whitespace (robust to rustfmt's no-space-around-
//! punctuation), and asserts the EXACT load-bearing spec is present. The file
//! references no crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`),
//! so it COMPILES today and FAILS today (`dock.rs` cannot be read).
//!
//! # Why this is band-aid-/react-gap-IMMUNE (the load-bearing pin)
//! The REACTIVE-SUBTREE-SWAP mechanism (`dynamic` / `for_each` / `show` /
//! `crossfade` via `finalize(queue)`) is DEAD on the real prod mount path
//! (`MEMORY.md` react-gap P0; `architectural_debt.md` reactive-swap entry). So
//! a tabified active slot that swapped panels via a `dynamic()` / `show()`
//! reactive node would FALSE-GREEN in a test harness that calls `finalize(..)`
//! and be DEAD in a real app. This guard therefore pins the SELF-MANAGING
//! contract instead: `DockArea` must read `self.active.get()` (or
//! `active.get()`) INSIDE `structural_placement` (and/or
//! `taffy_style_contribution` / `Renderable::layout`) so the per-widget
//! `push_widget_tracking(id, LayoutAffecting)` guard records the
//! `(DockArea, active-signal)` edge — and it must NOT route the active panel
//! through `dynamic(` / `show(`. That is exactly the
//! `Splitter`/`RadioGroup`/`DisclosureGroup` idiom that works on the real mount
//! path.
//!
//! # Greens on
//! The phase6.4-ProAppStructural p64-02 card building `dock.rs` to spec:
//! `pub struct DockArea` + `pub struct DockPanel`, a `Tabbed` slot whose ACTIVE
//! index is an `active: Signal<usize>` builder, `structural_placement` reading
//! `active.get()` under the layout-tracking guard to give only the active
//! panel a slot-filling rect (others zero-size), and the re-export
//! `pub use dock::{..DockArea, DockPanel..};` added to
//! `crates/openapp-widgets/src/lib.rs` AND to the `pub mod prelude` block in
//! `crates/openapp/src/lib.rs`. The genuine BEHAVIORAL acceptance gate
//! (arena-residency active-slot switch through the connected solve + paint-armed
//! skip gate) is the EXECUTION author's witness.
//!
//! # AP#18 revert-replay (the `architectural_debt.md:1919` failure class)
//! Reverting the `active.get()` read to `active.peek()` makes `active.set(i)`
//! mark nothing `layout_dirty`; the paint-armed nothing-dirty skip gate
//! re-publishes the STALE rects, and the EXECUTION behavioral witness's "the
//! visible panel SWITCHED" assertion RE-REDs — the exact
//! `architectural_debt.md:1919` skip-gate failure. For THIS source-presence
//! guard: reverting the dock-area wiring (deleting `dock.rs` / its re-exports /
//! the `active.get()` read) MUST re-RED it — the read fails / the symbols
//! disappear.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken / invert
//! the assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (card `dock-area`).

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Read the Phase 6.4 dock MODULE source as one concatenated string, DOCK-SCOPED
/// (never the whole `src/` tree). The p64-01 dock-core card ships the dock module
/// as a DIRECTORY (`crates/openapp-widgets/src/dock/` = `mod.rs` + `layout_tree.rs`
/// + …), NOT a single `dock.rs`, so this guard must be directory-aware. Resolution
/// rule (preserving the workspace/crate-root location logic):
///   1. if `crates/openapp-widgets/src/dock/` is a DIRECTORY → recursively read +
///      concatenate every `*.rs` file under it, in DETERMINISTIC (path-sorted)
///      order;
///   2. else if `crates/openapp-widgets/src/dock.rs` exists → read that one file;
///   3. else → return an EMPTY string.
///
/// CRITICAL: this NEVER panics on absence. An empty source makes the downstream
/// presence assertions (`pub struct DockArea` / `Tabbed` / `Signal<usize>` /
/// `active.get()`) fail as GENUINE presence assertions — RED-for-the-RIGHT-reason
/// (a missing dock module) rather than a file-read crash (RED-for-the-WRONG-reason).
/// It is DOCK-SCOPED on purpose: reading the whole `src/` tree would pull in
/// `lib.rs`/`toast.rs` (which contain `dynamic(` / `show(`), false-REDing the
/// negative anti-cheat assertion, and could false-GREEN a presence check from a
/// symbol that lives in a non-dock module.
fn dock_src() -> String {
    let src_root = workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src");
    let dock_dir = src_root.join("dock");
    if dock_dir.is_dir() {
        let mut files: Vec<PathBuf> = Vec::new();
        collect_rs_files(&dock_dir, &mut files);
        files.sort(); // deterministic concatenation order
        let mut acc = String::new();
        for path in files {
            if let Ok(text) = std::fs::read_to_string(&path) {
                acc.push_str(&text);
                acc.push('\n');
            }
        }
        return acc;
    }
    let dock_file = src_root.join("dock.rs");
    std::fs::read_to_string(&dock_file).unwrap_or_default()
}

/// Recursively collect every `*.rs` file path under `dir` into `out`. A missing
/// dir contributes nothing (no panic) — absence surfaces as an empty dock source,
/// i.e. the presence assertions failing cleanly. Mirrors the recursive read_dir
/// idiom of the sibling dock witnesses (`dock_layout_tree_regions.rs:140`,
/// `dock_layout_snapshot_roundtrip.rs:183`), but SCOPED to the dock module only.
fn collect_rs_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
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

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the crate-root
/// re-export site).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` (the umbrella crate hosting the
/// `pub mod prelude` block ~line 1390).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so that
/// rustdoc/comment MENTIONS of `DockArea` / `active` / `Tabbed` etc. cannot
/// false-green a presence assertion. Deliberately simple — sufficient for
/// signature/symbol presence. Mirrors the stripper in
/// `spec_red_p5_4_splitter_api.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for matching: strip ALL ASCII whitespace, then drop a trailing
/// comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt line-wrapping
/// AND to rustfmt's multiline trailing commas. Applied to BOTH the source
/// haystack and every needle. Mirrors the matcher idiom in
/// `spec_red_p5_4_splitter_api.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read the dock MODULE source as comment-stripped, fully-canonicalized text (see
/// `canon`). DOCK-SCOPED + directory-aware via `dock_src()`; an ABSENT dock module
/// yields an EMPTY string, so the presence assertions fail as GENUINE presence
/// assertions (the right-reason RED) rather than a file-read panic. The canon +
/// comment-strip transforms are UNCHANGED — only the SOURCE that feeds them moved
/// from a single `dock.rs` to the concatenated dock module.
fn dock_canon() -> String {
    canon(&strip_comments(&dock_src()))
}

/// Read the dock MODULE source WITHOUT canonicalization (comment-stripped only) —
/// used for the negative `dynamic(` / `show(` anti-cheat assertions, which scan
/// the raw call-shape, not the whitespace-collapsed form. DOCK-SCOPED via
/// `dock_src()` so a `dynamic(` / `show(` in a NON-dock module (`lib.rs`,
/// `toast.rs`) can never false-RED the anti-cheat. An absent dock module yields an
/// empty string (the negative assertion then trivially holds — fine; the positive
/// `active.get()` pin still RED-fails for the right reason). Comment-strip transform
/// is UNCHANGED — only the SOURCE moved to the concatenated dock module.
fn dock_comment_stripped() -> String {
    strip_comments(&dock_src())
}

/// Extract ONLY the body of the `pub mod prelude { … }` block from the umbrella
/// `crates/openapp/src/lib.rs`, so a top-level-only re-export add CANNOT
/// false-green the prelude-reachability assertion (the NEW-WIDGET public-surface
/// idiom: a new widget must be reachable via `use openapp::prelude::*;` alone,
/// not just `openapp::DockArea`). Brace-balanced from the `pub mod prelude {`
/// marker. Comment-stripped first so a commented-out / doc mention of
/// `DockArea` inside or outside the block cannot false-green.
fn umbrella_prelude_body_canon() -> String {
    let path = umbrella_lib_path();
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let stripped = strip_comments(&raw);
    let marker = "pub mod prelude";
    let start = stripped.find(marker).unwrap_or_else(|| {
        panic!(
            "phase6.4-ProAppStructural p64-02: `pub mod prelude` block not found in {} — the \
             umbrella prelude moved; update this guard's extraction marker",
            path.display()
        )
    });
    // Find the first `{` at/after the marker, then walk braces to its match.
    let after_marker = &stripped[start..];
    let open_rel = after_marker.find('{').expect("prelude `{` after marker");
    let body_bytes = after_marker.as_bytes();
    let mut depth = 0usize;
    let mut i = open_rel;
    let mut body_start = open_rel + 1;
    let mut body_end = body_bytes.len();
    while i < body_bytes.len() {
        match body_bytes[i] {
            b'{' => {
                depth += 1;
                if depth == 1 {
                    body_start = i + 1;
                }
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    body_end = i;
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    canon(&after_marker[body_start..body_end])
}

/// SPEC-RED (1/3): `dock.rs` declares the `DockArea` + `DockPanel` types and the
/// `Tabbed` slot, with an `active: Signal<usize>` index builder/field.
///
/// Pins (after comment-strip + ws-canon):
/// - `pub struct DockArea`              (the host)
/// - `pub struct DockPanel`             (the dockable leaf)
/// - `Tabbed`                           (the tabified slot variant — the slot
///                                       whose active index selects ONE panel)
/// - `Signal<usize>`                    (the active-index sizing model — `active`)
///
/// The `Signal<usize>` pin is load-bearing: a `Tabbed` slot whose active index
/// is a plain `usize` (non-reactive) could NOT switch on an external `set`, so
/// the active index MUST be a `Signal<usize>` for the self-managing
/// re-layout-on-`set` contract to hold.
#[test]
fn dock_area_tabbed_active_slot_surface_present() {
    let code = dock_canon();

    assert!(
        code.contains(&canon("pub struct DockArea")),
        "phase6.4-ProAppStructural p64-02: dock.rs must declare `pub struct DockArea` \
         (WIDGETS.md:2425 A.1.1; gap: crates/openapp-widgets/src/dock.rs absent at HEAD)"
    );

    assert!(
        code.contains(&canon("pub struct DockPanel")),
        "phase6.4-ProAppStructural p64-02: dock.rs must declare `pub struct DockPanel` \
         (the dockable leaf — WIDGETS.md:2425 A.1.1)"
    );

    // The tabified slot variant: the slot whose ACTIVE index selects exactly one
    // visible panel (drag-to-tabify groups 2+ DockPanels into a Tabbed slot).
    assert!(
        code.contains("Tabbed"),
        "phase6.4-ProAppStructural p64-02: dock.rs must name a `Tabbed` slot (the tabified \
         group of 2+ DockPanels whose `active` index selects ONE visible panel — \
         WIDGETS.md:2423-2425 drag-to-tabify)"
    );

    // The active index must be a reactive Signal<usize> (NOT a plain usize) so an
    // external `active.set(i)` can re-layout and switch the visible panel.
    assert!(
        code.contains(&canon("SignalBinding<usize>")),
        "phase6.4-ProAppStructural p64-02: the Tabbed slot's ACTIVE index must be a \
         `SignalBinding<usize>` (e.g. `active: SignalBinding<usize>`) so an external `active.set(i)` \
         re-layout SWITCHES the visible panel — a plain `usize` could not (self-managing \
         active-slot contract)"
    );
}

/// SPEC-RED (2/3): the SELF-MANAGING, react-gap-IMMUNE mechanism — `DockArea`
/// reads `active.get()` under the per-widget layout-tracking guard inside its
/// `structural_placement` (and/or `taffy_style_contribution` /
/// `Renderable::layout`), and does NOT route the active panel through a dead
/// `dynamic(` / `show(` reactive node.
///
/// This is the load-bearing, band-aid-immune pin: the reactive-subtree-swap
/// mechanism is DEAD on the real prod mount path (MEMORY.md react-gap P0), so a
/// `dynamic()`-driven active slot would false-green a `finalize()`-harness test
/// and be dead in a real app. The `active.get()`-under-tracking idiom is exactly
/// what makes `Splitter` / `RadioGroup` / `DisclosureGroup` self-managing.
#[test]
fn dock_area_active_slot_is_self_managing_not_reactive_node() {
    let code = dock_canon();

    // (a) DockArea must HAVE a structural_placement hook (the arena-residency
    // entry point where it stamps only the active panel a real rect).
    assert!(
        code.contains(&canon("fn structural_placement(")),
        "phase6.4-ProAppStructural p64-02: DockArea must implement \
         `fn structural_placement(..)` — the arena-residency hook that gives ONLY the \
         Tabbed-active panel a slot-filling rect (the Splitter idiom, splitter.rs:1083)"
    );

    // (b) It must READ `active.get()` (subscribing under the per-widget
    // `push_widget_tracking(id, LayoutAffecting)` guard) — NOT `active.peek()`.
    // The `.get()` read is what makes `active.set(i)` re-flip a `layout_dirty`
    // bit so the nothing-dirty skip gate re-solves (AP#18 / arch_debt:1919).
    assert!(
        code.contains(&canon("active.get()")) || code.contains(&canon(".active.get()")),
        "phase6.4-ProAppStructural p64-02: DockArea must READ `active.get()` (under the \
         per-widget LayoutAffecting tracking guard) so an external `active.set(i)` marks the \
         layout dirty and the active slot re-solves — reverting to `active.peek()` re-REDs the \
         switch (architectural_debt.md:1919 skip-gate failure). The RadioGroup/Splitter \
         self-managing idiom; NOT a dead dynamic()/show() reactive node."
    );

    // (c) ANTI-CHEAT — the active panel must NOT be routed through a `dynamic(`
    // or `show(` reactive-subtree-swap node (DEAD on the real prod mount path —
    // MEMORY.md react-gap P0). A maker who wires the active slot as a
    // `dynamic()`/`show()` node FAILS this. (Comment-stripped raw scan: a doc
    // MENTION of dynamic/show cannot trip it.)
    let raw_stripped = dock_comment_stripped();
    assert!(
        !raw_stripped.contains("dynamic(") && !raw_stripped.contains("show("),
        "phase6.4-ProAppStructural p64-02: the Tabbed active slot must be SELF-MANAGING \
         (read `active.get()` in layout), NOT routed through a `dynamic(` / `show(` reactive \
         node — that mechanism is DEAD on the real prod mount path (react-gap P0) and would \
         FALSE-GREEN a finalize()-harness test while being dead in a real app"
    );
}

/// SPEC-RED (3/3): the NEW-WIDGET public surface is reachable at BOTH sites —
/// the crate-root re-export in `crates/openapp-widgets/src/lib.rs` AND the
/// umbrella `pub mod prelude` block in `crates/openapp/src/lib.rs` (so a user
/// reaches `DockArea` via `use openapp::prelude::*;` alone). The prelude body is
/// extracted brace-balanced so a top-level-only add CANNOT false-green this.
#[test]
fn dock_area_reexported_from_widgets_lib_and_umbrella_prelude() {
    // (a) Crate-root re-export in openapp-widgets/src/lib.rs.
    let lib_path = widgets_lib_path();
    let lib_raw = std::fs::read_to_string(&lib_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", lib_path.display()));
    let lib_code = canon(&strip_comments(&lib_raw));
    assert!(
        lib_code.contains(&canon("pub use dock::")) && lib_code.contains("DockArea"),
        "phase6.4-ProAppStructural p64-02: crates/openapp-widgets/src/lib.rs must re-export \
         the Dock surface, e.g. `pub use dock::{{dock_area, DockArea, DockPanel}};` (mirrors \
         `pub use splitter::{{splitter, Splitter}};` at lib.rs)"
    );
    assert!(
        lib_code.contains("DockPanel"),
        "phase6.4-ProAppStructural p64-02: crates/openapp-widgets/src/lib.rs must also \
         re-export `DockPanel` (the dockable leaf is part of the public surface)"
    );

    // (b) Umbrella prelude reachability — extracted prelude BODY only, so a
    // top-level `pub use ... DockArea` on the umbrella root (outside the prelude)
    // cannot false-green this. The widget MUST be reachable via
    // `use openapp::prelude::*;` alone (the Tree / Toast / Breadcrumb NEW-WIDGET
    // precedent).
    let prelude_body = umbrella_prelude_body_canon();
    assert!(
        prelude_body.contains("DockArea") && prelude_body.contains("DockPanel"),
        "phase6.4-ProAppStructural p64-02: the `pub mod prelude` block in \
         crates/openapp/src/lib.rs (~line 1390) must re-export `DockArea` + `DockPanel` so an \
         app reaches them via `use openapp::prelude::*;` alone (NEW-WIDGET prelude idiom — \
         Tree/Toast/Breadcrumb precedent). A top-level-only umbrella re-export does NOT \
         satisfy this — the prelude BODY is extracted brace-balanced."
    );
}
