//! ══════════════════════════════════════════════════════════════════════════
//! GR3 — force-pin the editing cell (GR3-c). GREEN gate (landed).
//! ══════════════════════════════════════════════════════════════════════════
//!
//! ── STATUS (V02-B2R re-bind, sheetview-v02) ──────────────────────────────────
//! GR3-c has LANDED: the engine force-pin surface (`compute_with_edit_pin` /
//! `VisibleGrid::pinned` / `contains`) ships in `openapp-grid`, and the host
//! mount + anchor + focus ship in `SheetView` (`src/sheet_view.rs`), the child
//! editor (`src/grid_cell_editor.rs`), and the runtime seam
//! (`../openapp-widget/src/runtime.rs`). The `HOST_CELL_EDITOR_CANDIDATES` list
//! below was RE-BOUND (see its banner) off the rejected fork's now-deleted
//! strings and onto the SHIPPED files. The two host-overlay assertions pin
//! EDITOR-EXCLUSIVE substrings — the shipped anchor function
//! `editing_cell_screen_rect` and the child field's `.auto_focus(true)` — NOT
//! the ubiquitous `cell_rect` / `.focus(` (which saturate the shipped files for
//! unrelated reasons and left the earlier form unfalsifiable). This gate is
//! GREEN; AP#18 (revert the shipped anchor or focus wiring genuinely re-REDs) is
//! documented per-assertion below.
//!
//! GR3 — Cell-edit lifecycle + cells-host-widgets. This witness pins the
//! **force-pin-the-editing-cell** mechanism (GR3-c, `docs/build/phase7.7/
//! ENTRIES.md` §GR3 — "cells scroll out while editing — settle the policy"):
//! with a live editor open in a cell, scrolling that cell BEYOND the virtual
//! window must NOT unmount the editor. The engine FORCE-PINS the editing cell
//! into the mounted set, and the host widget anchors/clips the in-cell editor
//! overlay to the (now off-window) cell rect while keeping it focused — so an
//! in-flight edit is never torn down by scroll.
//!
//! This is the band-aid-immune companion to the two OTHER GR3 witnesses (it does
//! NOT duplicate them):
//!   • `spec_red_gr3_edit_controller_surface.rs` (GR3-a) — the controller PUBLIC
//!     SURFACE (begin/commit/cancel + `editing_cell` SSOT); deliberately not
//!     band-aid-immune.
//!   • `../openapp-grid/tests/behav_gr3_single_live_editor.rs` (WT3) — EXACTLY
//!     ONE live editor (`editing_cell.set` structurally evicts the prior cell).
//! Neither pins the force-pin-into-the-mounted-set behavior; that is THIS file.
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via a spy editor whose Drop flips an
//! `AtomicBool` + a live `FocusManager::focused()` read — in the EXECUTION-PHASE
//! GREEN test. It CANNOT be authored as compiling code at planning time:
//! `VisibleGrid`, `AxisMetrics`, `GridWindow`, `CellAddr`, and the host cell-
//! editor widget do not exist yet (GR1 lands `CellAddr`; GR2 lands the engine
//! window tier; GR3-c adds the force-pin + the host overlay). A behavioral
//! witness naming those absent symbols would be a COMPILE error — a NON-right-
//! reason RED, forbidden. Per the crate's greenfield idiom (memory:
//! feedback_ap15_red_witness_idiom; siblings `spec_red_gr3_edit_controller_
//! surface.rs`, `../openapp-grid/tests/spec_red_gr2_grid_window_2d.rs`), this
//! file references NO crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_
//! DIR")`), so it ALWAYS COMPILES; each `#[test]` reads the sibling crates'
//! source and FAILS at a genuine runtime `assert!` because the force-pin
//! mechanism the behavioral observable depends on is absent.
//!
//! This witness lives in `openapp-widgets` (the host-widget tier that mounts the
//! in-cell editor and owns the `FocusManager`/`AtomicBool`-Drop observable) but
//! READS the sibling grid-engine crate's source via a path relative to THIS
//! crate's manifest dir (`crates/openapp-widgets`): the engine crate is
//! `../openapp-grid`. It links against neither — it only reads their `.rs` files
//! off disk — so it compiles today.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7 GR3-c cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts REAL mount + focus state — never a return
//! value, trace, or NextWake proxy:
//!
//!   Mount a SPY editor in cell A whose Drop flips a shared `AtomicBool dropped`.
//!   Open the editor (begin_edit(A)); the runtime `FocusManager` now focuses the
//!   editor's `WidgetHandle`. Then SCROLL so cell A is windowed OUT — its (row,
//!   col) leaves the `VisibleGrid { rows, cols }` ranges entirely. Re-run the
//!   engine window with the editing cell force-pinned, and re-lay the host.
//!   ASSERT, observed via the REAL Drop spy + the REAL focus state (not getters):
//!     • `dropped.load(Ordering::SeqCst) == false`
//!         — the mounted editor widget was NOT dropped: the editing cell is held
//!           in the mounted set by the force-pin even though it is outside the
//!           windowed row×col ranges, so its arena node (and the spy editor it
//!           owns) survives the scroll, AND
//!     • `runtime.focus().focused() == Some(editor_handle.erase())`
//!         — focus still resolves to the SAME editor handle: the editor was not
//!           unmounted-and-refocused-elsewhere; the in-flight edit keeps its
//!           caret/IME/selection because the widget instance is identical.
//!   A band-aid that unmounts A's editor when its cell scrolls out (Drop fires,
//!   `dropped == true`) and/or lets focus fall back to the grid body (`focused()
//!   != Some(editor_handle)`) CANNOT pass it. Force-pin is the ONLY green.
//!
//! ── The mechanism this pins (the spec'd force-pin surface) ───────────────────
//! In the grid-engine crate (`openapp-grid`, the GR2 window tier extended by
//! GR3-c):
//!   • `VisibleGrid` gains `pinned: Option<CellAddr>` — the FORCE-PINNED editing
//!     cell that stays in the mounted set even when it scrolls beyond `rows`×
//!     `cols`. A `VisibleGrid` carrying ONLY `rows`/`cols` (the GR2 shape) cannot
//!     express "keep this one out-of-window cell mounted"; the `pinned` slot is
//!     the representation.
//!   • `GridWindow::compute_with_edit_pin(rows, cols, viewport, offset, editing)
//!     -> VisibleGrid` — the entry the host calls WHILE editing: it windows in 2D
//!     exactly as `compute`, then sets `pinned = editing` so the result's mounted
//!     set includes the editing cell regardless of scroll.
//!   • `VisibleGrid::contains(&self, addr) -> bool` — the mounted-set membership
//!     the host consults per candidate cell to decide mount vs unmount. Its body
//!     MUST include the pinned cell (`|| self.pinned == Some(addr)`) — THAT is
//!     the load-bearing, band-aid-immune fragment: a `contains` that tests only
//!     `rows`×`cols` and ignores `pinned` re-REDs the behavioral observable
//!     (the editor's cell reports NOT-mounted when scrolled out → unmount → Drop
//!     fires → `dropped == true`).
//! And, in the host-widget tier (`openapp-widgets`, GR3-c): the in-cell editor
//! is mounted as a viewport OVERLAY anchored to the engine's `cell_rect(row,
//! col)` and FOCUSED via the runtime `FocusManager` (`.focus(handle)`) — the
//! surface that produces the `focused()`-resolves-to-editor half of the
//! observable and clips the overlay to the off-window cell.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GENUINE GREENFIELD. No `pinned: Option<CellAddr>` / `compute_with_edit_pin` /
//! `fn contains(&self, addr: CellAddr)` force-pin surface exists anywhere under
//! `crates/` (verified at authoring time — a tree-wide grep is empty):
//!   • `crates/openapp-grid/src/` is a planning-time scaffold (`lib.rs` only, an
//!     empty library); `src/engine/window.rs` — where GR2's `GridWindow` /
//!     `VisibleGrid` land and GR3-c's force-pin extends them — is ABSENT.
//!   • `crates/openapp-widgets/src/` has NO data-grid cell-editor host widget
//!     (`src/grid.rs` is the unrelated CSS-grid *layout container*, Entry 14 —
//!     it has zero `CellAddr`/`cell_rect`/`.focus(` and is NOT a candidate here).
//! GR3-c MOUNTS the EXISTING TextField-tier editor in-cell (it does NOT rewrite
//! text editing) — the pieces it composes exist today: `FocusManager::focus` /
//! `FocusManager::focused` (`crates/openapp-widget/src/focus.rs:467,508`) and the
//! `accepts_text_input` Widget hook (`crates/openapp-widgets/src/text_field.rs:
//! 5031`) — but nothing force-pins an editing cell's mounted node across a scroll
//! today; that is what GR3-c builds.
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! The engine window source file and the host cell-editor widget are absent, so
//! every candidate read resolves to the EMPTY string and each
//! `assert!(normalized.contains(sig))` fails at the genuine downstream
//! signature-presence assertion ("… must be present, but it is absent"), NOT a
//! compile / setup / read-error / return-value proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7 GR3-c greens this, reverting that wiring — deleting the `pinned`
//! slot, dropping `compute_with_edit_pin`, or narrowing `VisibleGrid::contains`
//! back to a `rows`×`cols`-only test that ignores `self.pinned` — MUST re-RED the
//! assertions here. The behavioral execution test (`dropped == false`,
//! `focused() == Some(editor_handle)`) must LIKEWISE re-RED if the force-pin is
//! reverted so the editing cell unmounts on scroll-out. The RED is caused by, and
//! only by, the absent/reverted production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for the GR3-c force-pin on the `phase7.7-grid-plan` branch —
//! green it ONLY by landing the p7-7 GR3-c production wiring (the merge-to-`main`
//! gate). (See docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR3 (p7-7 GR3-c).
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence harness (references NO crate symbols → always COMPILES) ──

use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream signature-presence assertion, NOT by a
/// panic on a read error (a setup-error proxy, forbidden). A genuine read error
/// on a file that DOES exist still panics loudly (a real setup fault, not the RED
/// being measured).
fn read_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Read + concatenate every candidate file that exists, so the greening GR3-c
/// card keeps FILE-LAYOUT freedom (submodule vs single file vs re-export): the
/// surface only has to be present in SOME candidate. Returns the concatenation
/// already comment-stripped + whitespace-normalized.
fn read_candidates_normalized(candidates: &[&str]) -> String {
    let joined = candidates
        .iter()
        .map(|rel| read_source_or_empty(rel))
        .collect::<Vec<_>>()
        .join("\n");
    normalize_code(&joined)
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (which includes `///` and `//!` doc comments) FIRST, so a signature
/// match is (a) robust to formatting/line-wrapping and (b) cannot false-green on
/// the literal signature appearing inside a doc- or line-comment (the
/// "comment-match" critique). Block comments (`/* … */`) are not stripped; the
/// asserted signatures below are distinctive `fn`/param forms unlikely to recur
/// verbatim in block-comment prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Candidate homes for GR2's `GridWindow`/`VisibleGrid` window tier that GR3-c
// extends with the force-pin (GR2 homes the engine under `src/engine/…`; GR3-c
// may add a sibling `pin.rs` or re-export from `lib.rs` — all covered).
const ENGINE_WINDOW_CANDIDATES: &[&str] = &[
    "../openapp-grid/src/engine/window.rs",
    "../openapp-grid/src/engine/pin.rs",
    "../openapp-grid/src/engine/mount.rs",
    "../openapp-grid/src/engine/mod.rs",
    "../openapp-grid/src/lib.rs",
];

// Candidate homes for the GR3-c host cell-editor + its anchor/focus wiring.
//
// ── RE-BIND (V02-B2R, sheetview-v02) ─────────────────────────────────────────
// The shipped in-cell editor is the GENUINE mount: `SheetView` (`src/sheet_view.rs`)
// declares a `GridEditControl` whose editor is a `GridCellEditor` host
// (`src/grid_cell_editor.rs`) wrapping a REAL `TextField`; the runtime seam
// (`../openapp-widget/src/runtime.rs`, `mount_grid_editor` + `anchor_grid_editors`
// + the grid-editor overlay pass) mounts + anchors it. The prior (rejected) fork
// hand-rolled a headless editor whose `anchor_and_focus` used `window.cell_rect(...)`
// + `focus.focus(handle)` INSIDE `grid_cell_editor.rs`, so the earlier form of this
// gate matched the bare substrings `cell_rect` + `.focus(`. That fork is torn out.
//
// ── AP#18-INTEGRITY FIX (V02-B2R fix pass) ───────────────────────────────────
// The first re-bind re-pointed the candidate list at the shipped files but KEPT
// the bare `cell_rect` / `.focus(` substrings — and those strings SATURATE the
// shipped files for reasons unrelated to the editor: `cell_rect` recurs ~20× in
// `sheet_view.rs`'s grid-substrate paint, and `.focus(` recurs ~30× in
// `runtime.rs`'s FocusManager usage. So reverting the editor's OWN anchor/focus
// wiring left the gate GREEN (the ubiquitous substrings survived) — the AP#18
// revert-replay did NOT re-RED, an unfalsifiable pin, the exact weakening the card
// forbids. The two host-overlay assertions below are therefore re-targeted onto
// EDITOR-EXCLUSIVE substrings whose ONLY real-code home is the editor mechanism:
//   • anchor  → `editing_cell_screen_rect` — the shipped in-cell anchor function
//     (`SheetView::editing_cell_screen_rect`, `src/sheet_view.rs`), which computes
//     the editing cell's on-screen rect via `window.cell_rect(row, col)`; it is
//     the SOLE editor-anchor site (0 occurrences in `runtime.rs` /
//     `grid_cell_editor.rs`; the ~20 unrelated `cell_rect` grid-paint uses do NOT
//     match it). AP#18: removing/renaming the shipped anchor function re-REDs.
//   • focus   → `.auto_focus(true)` — the child `TextField`'s initial-focus
//     request (`build_cell_field`, `src/grid_cell_editor.rs`), which the verifier
//     proved is the ACTUAL behavioral focus path (the mount-side `.focus(handle)`
//     on the `is_focusable=false` host is redundant/dead). Exactly ONE real-code
//     occurrence across all candidates. AP#18: removing `.auto_focus(true)` both
//     re-REDs this gate AND stops the mounted editor ever receiving focus.
// This is the sanctioned source-presence re-anchoring (pin the SAME mechanism in
// the file where the shipped, load-bearing code actually lives) — now genuinely
// falsifiable, unlike the ubiquitous-substring form it replaces.
//
// The data-grid host is DISTINCT from the CSS-grid layout container `src/grid.rs`
// (Entry 14), which is deliberately NOT listed.
const HOST_CELL_EDITOR_CANDIDATES: &[&str] = &[
    "src/grid_cell_editor.rs",
    "src/sheet_view.rs",
    "../openapp-widget/src/runtime.rs",
    "src/grid_edit_overlay.rs",
    "src/data_grid/cell_editor.rs",
    "src/data_grid/edit_overlay.rs",
    "src/data_grid/host.rs",
    "src/data_grid/mod.rs",
    "src/grid_view/cell_editor.rs",
    "src/grid_view/mod.rs",
    "src/grid_view.rs",
    "src/cell_editor.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// FORCE-PIN #1 — `VisibleGrid` carries the pinned editing cell. The GR2 shape is
// `VisibleGrid { rows, cols }` (`spec_red_gr2_grid_window_2d.rs`); GR3-c ADDS the
// `pinned: Option<CellAddr>` slot that holds the editing cell in the mounted set
// even when it scrolls beyond those ranges. Without this slot there is nowhere to
// record "keep this out-of-window cell mounted". GREENS on p7-7 GR3-c.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn visible_grid_carries_force_pinned_editing_cell() {
    let norm = read_candidates_normalized(ENGINE_WINDOW_CANDIDATES);
    assert!(
        norm.contains("pinned: Option<CellAddr>"),
        "GR3/GR3-c: `VisibleGrid` must carry `pinned: Option<CellAddr>` (in \
         `crates/openapp-grid/src/engine/window.rs` or the layout GR3-c picks) — \
         the FORCE-PINNED editing cell held in the mounted set even when its \
         (row, col) scrolls beyond the windowed `rows`×`cols` ranges. The GR2 \
         `VisibleGrid {{ rows, cols }}` shape cannot express this; the `pinned` \
         slot is the representation. Absent. (Behavioral acceptance: the mounted \
         editor's Drop spy stays `false` across a scroll-out ONLY because its \
         cell stays pinned in the mounted set.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// FORCE-PIN #2 — the window entry the host calls WHILE editing. It windows in 2D
// exactly like GR2's `compute`, then records the editing cell as `pinned`. The
// `editing: Option<CellAddr>` param + `-> VisibleGrid` return are the band-aid-
// immune shape: a `compute` that drops the editing arg cannot force-pin.
// GREENS on p7-7 GR3-c.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn compute_with_edit_pin_entry_present() {
    let norm = read_candidates_normalized(ENGINE_WINDOW_CANDIDATES);
    assert!(
        norm.contains(
            "fn compute_with_edit_pin<S>(rows: &AxisMetrics, cols: &AxisMetrics, \
             viewport: SpaceRect<S>, offset: Point, editing: Option<CellAddr>) -> VisibleGrid"
        ),
        "GR3/GR3-c: `GridWindow::compute_with_edit_pin(rows: &AxisMetrics, cols: \
         &AxisMetrics, viewport: SpaceRect<S>, offset: Point, editing: Option<CellAddr>) \
         -> VisibleGrid` must exist (in `crates/openapp-grid/src/engine/window.rs`) \
         — the window entry the host calls WHILE editing: it windows in 2D like \
         `compute`, then sets `pinned = editing` so the mounted set includes the \
         editing cell regardless of scroll. A `compute` that drops the `editing` \
         arg cannot force-pin. Absent. (Comments stripped before matching; green \
         ONLY by landing the real signature — AP#18 revert-replay re-REDs it.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// FORCE-PIN #3 (the LOAD-BEARING, band-aid-immune core) — the mounted-set
// membership the host consults per candidate cell, whose body MUST include the
// pinned cell. `fn contains(&self, addr: CellAddr) -> bool` is the surface; the
// `|| self.pinned == Some(addr)` fragment is the mechanism. A `contains` that
// tests only `rows`×`cols` and IGNORES `self.pinned` compiles, satisfies the
// signature, yet re-REDs the behavioral observable (the editing cell reports
// NOT-mounted when scrolled out → unmount → Drop fires → `dropped == true`). So
// this asserts BOTH the signature AND the pinned-membership body fragment.
// GREENS on p7-7 GR3-c.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn mounted_set_membership_force_pins_the_editing_cell() {
    let norm = read_candidates_normalized(ENGINE_WINDOW_CANDIDATES);

    assert!(
        norm.contains("fn contains(&self, addr: CellAddr) -> bool"),
        "GR3/GR3-c: `VisibleGrid::contains(&self, addr: CellAddr) -> bool` must \
         exist (in `crates/openapp-grid/src/engine/window.rs`) — the mounted-set \
         membership the host consults per candidate cell to decide mount vs \
         unmount. Absent."
    );

    // The band-aid-immune anchor: the body force-pins by including the pinned
    // cell. Accept either operand ordering. Reverting the force-pin (dropping
    // this fragment) re-REDs — and correspondingly re-REDs the behavioral
    // `dropped == false` observable.
    let includes_pinned =
        norm.contains("self.pinned == Some(addr)") || norm.contains("Some(addr) == self.pinned");
    assert!(
        includes_pinned,
        "GR3/GR3-c: `VisibleGrid::contains` must FORCE-PIN the editing cell — its \
         body must include the pinned cell (`… || self.pinned == Some(addr)`), so \
         the editing cell is a mounted-set member EVEN when its (row, col) is \
         outside `rows`×`cols`. A membership that tests only `rows`×`cols` \
         compiles + matches the signature yet leaves the editing cell reporting \
         NOT-mounted on scroll-out — the editor unmounts, its Drop spy flips \
         `dropped == true`, and focus is lost. This exact fragment is the \
         load-bearing force-pin; it is absent. (Green ONLY by landing the real \
         pinned membership — AP#18 revert-replay re-REDs both this and the \
         behavioral `dropped == false` / `focused() == Some(editor_handle)`.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOST OVERLAY — the "anchors/clips the overlay" + focus-retention half of
// GR3-c (`docs/build/phase7.7/ENTRIES.md` §GR3). The in-cell editor is mounted as
// a viewport overlay anchored to the editing cell's rect (the sheet's grid
// geometry, card `w6-05b3a`; was `editing_cell_screen_rect`) and FOCUSED via the child
// `TextField`'s `.auto_focus(true)` initial-focus request — the surface that
// produces the `focused()`-resolves-to-editor half of the observable and clips the
// overlay to the off-window cell.
//
// ── AP#18-INTEGRITY (V02-B2R fix pass) ──────────────────────────────────────
// These two asserts pin EDITOR-EXCLUSIVE substrings, NOT the ubiquitous `cell_rect`
// / `.focus(` (see the `HOST_CELL_EDITOR_CANDIDATES` re-bind banner for why the
// bare forms were unfalsifiable). Each genuinely re-REDs when its named shipped
// wiring is reverted — proven by revert-replay in the fix pass. GREEN on the
// shipped V02-B2R mount.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn host_mounts_focused_overlay_anchored_to_cell_rect() {
    let norm = read_candidates_normalized(HOST_CELL_EDITOR_CANDIDATES);

    // ANCHOR — pin the editor's OWN anchor site, not the ubiquitous
    // `cell_rect` grid-paint substring. Card `w6-05b3a` (ruling F6): the
    // editing cell's rect comes from the sheet's ONE grid geometry —
    // `prepared_editing_cell_rect` reads `logical_cell_rect(addr.row, addr.col)`
    // (frozen-aware, force-pinned so a scroll-out still yields a rect); the
    // `addr`-named call is editor-EXCLUSIVE (the fill grip reads its range's
    // corner). AP#18:
    // re-anchoring the editor on another cell re-REDs this assertion and
    // behav_14 `the_editor_lies_on_its_cell`.
    assert!(
        norm.contains("fn prepared_editing_cell_rect")
            && norm.contains(".logical_cell_rect(addr.row as usize, addr.col as usize)"),
        "GR3/GR3-c: the host must anchor the in-cell editor overlay to the editing \
         cell's rect through the sheet's grid geometry \
         (`SheetView::prepared_editing_cell_rect` → `logical_cell_rect(addr.row, \
         addr.col)`, `crates/openapp-widgets/src/sheet_view.rs`) — so the overlay \
         tracks (and clips to) the editing cell's rectangle, including when the \
         cell is force-pinned off-window. This editor-EXCLUSIVE anchor is absent. \
         (AP#18: re-anchoring the shipped editor re-REDs; the ubiquitous \
         `cell_rect` grid-paint substring is deliberately NOT what is pinned here.)"
    );

    // FOCUS — pin the child `TextField`'s `.auto_focus(true)` (the field's
    // initial-focus request in `build_cell_field`, `grid_cell_editor.rs`), which
    // the verifier proved is the ACTUAL behavioral focus path — the mount-side
    // `focus.focus(handle)` on the `is_focusable=false` host is redundant/dead, and
    // `.focus(` recurs ~30× in `runtime.rs` for unrelated FocusManager usage, so it
    // is unfalsifiable. `.auto_focus(true)` has exactly ONE real-code occurrence
    // across all candidates. AP#18: removing it re-REDs this assertion AND stops
    // the mounted editor ever receiving focus.
    assert!(
        norm.contains(".auto_focus(true)"),
        "GR3/GR3-c: the host cell-editor's child `TextField` must request initial \
         focus via `.auto_focus(true)` (`build_cell_field`, \
         `crates/openapp-widgets/src/grid_cell_editor.rs`) — the shipped, \
         behaviorally load-bearing focus path, so once the editor mounts \
         `FocusManager::focused()` resolves to it. This editor-EXCLUSIVE focus \
         request is absent. (Behavioral acceptance: after the editing cell scrolls \
         out, `runtime.focus().focused() == Some(editor_handle)` — the SAME handle \
         — because the force-pinned editor was never unmounted-and-refocused. \
         AP#18: removing `.auto_focus(true)` re-REDs this AND drops the editor's \
         focus. The ubiquitous FocusManager `.focus(` substring is deliberately \
         NOT what is pinned here.)"
    );
}

#[test]
fn typed_edit_pin_signature_rejects_missing_pin_wrong_viewport_and_comment_only() {
    let signature = "fn compute_with_edit_pin<S>(rows: &AxisMetrics, cols: &AxisMetrics, viewport: SpaceRect<S>, offset: Point, editing: Option<CellAddr>) -> VisibleGrid";
    assert!(normalize_code(signature).contains(signature));
    for bad in [
        signature.replace("editing: Option<CellAddr>", ""),
        signature.replace("SpaceRect<S>", "SpaceRect<Window>"),
        signature.replace("cols: &AxisMetrics, ", ""),
        format!("// {signature}"),
        String::new(),
    ] {
        assert!(!normalize_code(&bad).contains(signature));
    }
}
