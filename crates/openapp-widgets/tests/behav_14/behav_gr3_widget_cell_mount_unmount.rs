//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 p7-7 GR3-d
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR3 — Cell-edit lifecycle + cells-host-widgets. This witness pins the
//! **GR3-d mechanism**: `CellContent::Widget` cells mount/unmount **keyed by
//! `CellAddr` through the arena** as the 2D virtual window diffs, with **per-item
//! reactive state owned on the cell DATA** (never minted in the host's view
//! closure). Pillar 1 of the phase (`docs/build/phase7.7/ENTRIES.md` §GR3): a
//! grid cell can host an arbitrary widget, and doing so must obey real arena
//! mount/unmount discipline + the reactive-view per-item-state rule.
//!
//! ── What the GREEN (post-GR3-d) behavioral body asserts (band-aid-immune) ────
//! The load-bearing observable is a REAL mount/unmount pair of spy counters plus
//! a no-panic guarantee — never a return value, trace, or `NextWake` proxy:
//!
//!   1. A `CellContent::Widget` cell whose builder increments a shared
//!      `static MOUNTS: AtomicUsize` on BUILD and whose leaf widget's `Drop`
//!      increments a shared `static UNMOUNTS: AtomicUsize`.
//!   2. Place the cell INSIDE the 2D virtual window (a `GridModel` + GR2 engine
//!      window over a viewport), paint → `MOUNTS == 1`, `UNMOUNTS == 0` (the
//!      cell widget is live in the arena).
//!   3. Scroll the engine window so the cell leaves BOTH the row-range and the
//!      col-range (falls out of the 2D window), paint → assert
//!      `UNMOUNTS.load() == MOUNTS.load()` (REAL arena teardown: the cell widget
//!      was structurally dropped, not merely hidden — a paint-skip / visibility
//!      band-aid leaves `UNMOUNTS < MOUNTS` and FAILS here).
//!   4. Per-item state lives on the cell DATA: mint the cell's reactive state as
//!      a `Signal` OWNED BY the `CellContent`/cell-data payload (identity keyed
//!      by `CellAddr` via `ContentId`), NOT `Signal::new(..)` inside the host's
//!      per-cell view closure. Force a FULL window rebuild (invalidate the model
//!      version so the host tears down + rebuilds every mounted cell subtree),
//!      then peek the surviving cell state during the next paint/a11y pass —
//!      assert it does NOT panic with the torn-down-scope message
//!      `"openapp-signals: Signal::peek touched a signal whose owning reactive
//!      scope was already torn down."` (`crates/openapp-signals/src/graph.rs`).
//!      A host that minted the per-cell signal in its view closure (the
//!      reactive-view footgun) frees the backing cell on the rebuild diff and
//!      panics at the later peek — the assertion catches exactly that.
//!
//! This is `docs/WIDGETS.md` §"Reactive views — per-item state must live OUTSIDE
//! the view closure" (WIDGETS.md:3197) applied to grid cells: the grid host is a
//! reactive-view family member (each visible cell subtree is built under a
//! transient per-item `SignalScope` disposed on window diff / rebuild), so cell
//! reactive state MUST be owned on the cell data and merely READ by the host.
//!
//! ── Why SOURCE-PRESENCE at planning time (is_red=true, right-reason RED) ──────
//! The whole grid tier is GENUINE GREENFIELD (verified at authoring time):
//!   • `crates/openapp-grid/src/` is an empty scaffold (`lib.rs` only — no
//!     `model` / `engine` modules), so `GridModel`, the GR2 window engine, and
//!     `CellAddr` do not exist.
//!   • `crates/openapp-model/src/grid.rs` DOES NOT EXIST, so `CellContent` /
//!     `CellContent::Widget` / `ContentId` do not exist.
//!   • `crates/openapp-widgets/src/` has NO grid-host widget that mounts cell
//!     widgets through the arena.
//! A behavioral body calling those symbols would be a COMPILE error (a
//! NON-right-reason RED), not a runtime assertion failure. Per the house AP#15
//! idiom for a documented-but-absent tier (see the paired
//! `spec_red_gr3_edit_controller_surface.rs` and MEMORY
//! `feedback_ap15_red_witness_idiom`), the planning-time witness references NO
//! crate symbols — it reads the sibling crates' source off disk and asserts the
//! GR3-d MECHANISM markers are present — so it ALWAYS COMPILES and each `#[test]`
//! FAILS today at a genuine downstream `assert!` (the markers are absent), NOT a
//! compile / setup / read-error / return-value proxy.
//!
//! ── DEFERRED-AUTHORING (post-GR1+GR2+GR3-a, greened by GR3-d) ─────────────────
//! The BAND-AID-IMMUNE behavioral body specified above (the `AtomicUsize`
//! mount/unmount spy + scroll-out `UNMOUNTS == MOUNTS` + window-rebuild no-panic
//! peek) is authored by the GR3-d execution card AGAINST THE POST-GR1+GR2+GR3-a
//! TREE — it must call the real `GridModel` / GR2-engine window / grid-host
//! symbols this planning-time witness only checks the presence of. Authoring the
//! behavioral body now is IMPOSSIBLE without the absent symbols (it would not
//! compile). GR3-d REPLACES the source-presence bodies below with the behavioral
//! bodies, keeping this file un-`#[ignore]`'d and RED until the mount/unmount
//! wiring lands. The exact files GR3-d needs (and this witness pins the presence
//! of): the grid-host widget in `crates/openapp-widgets/src/` (candidate homes
//! below) + `crates/openapp-model/src/grid.rs` (`CellContent::Widget(ContentId)`)
//! + `crates/openapp-grid/src/engine/` (the 2D window the host diffs against).
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GENUINE GREENFIELD. No grid-host widget, `CellContent::Widget` arm, or
//! `CellAddr`-keyed arena mount/unmount reconcile exists under `crates/`:
//!   • `crates/openapp-widgets/src/` — no grid/cell-host module (verified: no
//!     source references `CellContent`).
//!   • `crates/openapp-model/src/grid.rs` — absent (the GR1 model tier + the
//!     pillar-1 `CellContent::Widget(ContentId)` arm the host mounts on).
//!   • `crates/openapp-grid/src/engine/` — absent (the GR2 2D window the host
//!     diffs to decide which cells mount/unmount).
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! Every candidate read resolves to the EMPTY string (the files are absent), so
//! each `assert!(normalized.contains(marker))` fails at the genuine downstream
//! marker-presence assertion (`… must be present, but it is absent`), NOT a
//! compile / setup / proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once GR3-d greens this (the source-presence bodies are swapped for the
//! behavioral `AtomicUsize` mount/unmount + no-panic-peek bodies), reverting the
//! GR3-d wiring — deleting the grid-host's `CellAddr`-keyed arena mount/unmount
//! reconcile, or the `CellContent::Widget` arm, or reverting per-item state back
//! onto a view-closure-minted signal — MUST re-RED it: the scroll-out assertion
//! goes `UNMOUNTS < MOUNTS` (paint-skip band-aid) and/or the rebuild peek panics
//! with the torn-down-scope message. The RED is caused by, and only by, the
//! absent/reverted production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR3-d (cells-host-widgets keyed arena mount/unmount +
//! per-item-state-on-data) on the `phase7.7-grid-plan` branch — green it ONLY by
//! landing the GR3-d production wiring (the merge-to-`main` gate). See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests are the point".
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR3 (p7-7 GR3-d).
//! ══════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

// ── source-presence harness (references NO crate symbols → always COMPILES) ──
//
// This witness lives in `openapp-widgets` (the tier that mounts the cell host
// widget) but READS the sibling crates' source via paths relative to THIS
// crate's manifest dir (`crates/openapp-widgets`): the grid-engine crate is
// `../openapp-grid`, the model tier is `../openapp-model`, and the widgets tier
// is `.` (this crate). It links against none of the grid symbols — it only reads
// their `.rs` files off disk — so it compiles today. The DEFERRED-AUTHORING
// GR3-d card REPLACES these bodies with the behavioral `AtomicUsize`
// mount/unmount + no-panic-peek bodies (which DO call the real symbols).

use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream marker-presence assertion, NOT by a panic
/// on a read error (a setup-error proxy, forbidden). A genuine read error on a
/// file that DOES exist still panics loudly (a real setup fault, not the RED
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

/// Read + concatenate every candidate file that exists, so the greening GR3-d
/// card keeps FILE-LAYOUT freedom (submodule vs single file vs re-export in
/// `lib.rs`): the marker only has to be present in SOME candidate. Returns the
/// concatenation already comment-stripped + whitespace-normalized.
fn read_candidates_normalized(candidates: &[&str]) -> String {
    let joined = candidates
        .iter()
        .map(|rel| read_source_or_empty(rel))
        .collect::<Vec<_>>()
        .join("\n");
    normalize_code(&joined)
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (which includes `///` and `//!` doc comments) FIRST, so a marker
/// match is (a) robust to formatting/line-wrapping and (b) cannot false-green on
/// the literal marker appearing inside a doc- or line-comment (the
/// "comment-match" critique). Block comments (`/* … */`) are not stripped; the
/// asserted markers below are distinctive `fn`/type/keying forms unlikely to
/// recur verbatim in block-comment prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Candidate homes for the GR3-d grid-HOST widget in the widgets tier. The host
// mounts `CellContent::Widget` cells, keyed by `CellAddr`, as the GR2 2D window
// moves. Card `w6-05b3b`: the host is `SheetView` (`widget_cells`, a two-axis
// `ItemRows` band per frozen quadrant).
const GRID_HOST_CANDIDATES: &[&str] = &[
    "src/grid/mod.rs",
    "src/grid/view.rs",
    "src/grid/host.rs",
    "src/grid/cell_host.rs",
    "src/cell_host.rs",
    "src/doc_table.rs",
    "src/sheet_view.rs",
    "src/lib.rs",
];

// Candidate homes for the GR1 model tier carrying `CellContent` + `ContentId`
// (the per-item-state-on-data payload identity the host keys cell state by).
const MODEL_GRID_CANDIDATES: &[&str] = &[
    "../openapp-model/src/grid.rs",
    "../openapp-model/src/grid/mod.rs",
    "../openapp-model/src/grid/content.rs",
    "../openapp-model/src/grid/model.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// GR3-d marker 1 — the widgets tier hosts `CellContent::Widget` cells.
//
// GREEN behavioral form (post-GR3-d): the mount-spy `AtomicUsize MOUNTS`
// increments to 1 when the cell is inside the 2D window and painted.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grid_host_mounts_cell_content_widget_cells() {
    let norm = read_candidates_normalized(GRID_HOST_CANDIDATES);
    // The widgets tier must CONSUME the pillar-1 escape hatch: a grid-host widget
    // that references `CellContent::Widget` to decide which cells mount a hosted
    // widget subtree. Today `crates/openapp-widgets/src/` has no such module.
    assert!(
        norm.contains("CellContent::Widget"),
        "GR3-d: the widgets-tier grid host (`SheetView::widget_cells`, \
         `crates/openapp-widgets/src/sheet_view.rs`) must consume the pillar-1 `CellContent::Widget` \
         escape hatch — mounting a hosted widget subtree through the arena for \
         widget-hosting cells. No `CellContent::Widget` reference exists in the \
         widgets tier. (GREEN behavioral form: a `CellContent::Widget` builder bumps \
         a `static MOUNTS: AtomicUsize` and the cell widget's `Drop` bumps a `static \
         UNMOUNTS: AtomicUsize`; inside the 2D window, paint drives MOUNTS == 1.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR3-d marker 2 — cell mount/unmount is KEYED BY `CellAddr` through the arena
// as the 2D window diffs (real teardown when a cell leaves the window).
//
// GREEN behavioral form (post-GR3-d): scrolling the engine window so the cell
// leaves both the row-range and col-range drives `UNMOUNTS == MOUNTS` (the cell
// widget is structurally dropped from the arena, not merely paint-skipped).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grid_host_mount_unmount_keyed_by_cell_addr() {
    let norm = read_candidates_normalized(GRID_HOST_CANDIDATES);
    // The host must reconcile its mounted cell subtrees against the 2D window
    // KEYED BY `CellAddr` — so a cell that leaves the window is structurally
    // unmounted (arena teardown), not merely hidden. The distinctive marker is
    // the widgets tier naming `CellAddr` as the arena-mount key (a
    // `CellAddr`-keyed map / reconcile of mounted cell children).
    assert!(
        norm.contains("CellAddr"),
        "GR3-d: the widgets-tier grid host must key its arena mount/unmount of \
         widget-hosting cells by `CellAddr`, so a cell leaving the 2D window is \
         STRUCTURALLY torn down (real arena teardown), not paint-skipped. No \
         `CellAddr`-keyed reconcile exists in the widgets tier. (GREEN behavioral \
         form: scrolling the cell out of BOTH the row-range and col-range drives \
         `UNMOUNTS.load() == MOUNTS.load()`; a visibility band-aid leaves \
         `UNMOUNTS < MOUNTS` and FAILS.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR3-d marker 3 — per-item reactive state is owned on the cell DATA
// (`CellContent` / `ContentId` payload identity), NOT minted in the host's view
// closure. This is the reactive-view footgun (WIDGETS.md:3197) applied to cells.
//
// GREEN behavioral form (post-GR3-d): a FULL window rebuild (model-version bump)
// tears down + rebuilds every cell subtree, and a later peek of the surviving
// cell state does NOT panic with the torn-down-scope message — because the state
// lived on the cell data, not the transient per-cell `SignalScope`.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_content_carries_per_item_state_identity_on_data() {
    let norm = read_candidates_normalized(MODEL_GRID_CANDIDATES);
    // The pillar-1 `CellContent::Widget` arm must carry payload IDENTITY on the
    // cell DATA (a `ContentId`), so per-item reactive state is owned by the cell
    // data (keyed by that identity) and merely READ by the host — surviving a
    // window rebuild. A `CellContent::Widget` arm with no data-owned identity
    // forces per-cell signals to be minted in the host view closure (the
    // reactive-view footgun), which the rebuild-peek behavioral body panics on.
    assert!(
        norm.contains("enum CellContent") && norm.contains("Widget(ContentId)"),
        "GR3-d precondition (GR1): the model tier (`crates/openapp-model/src/grid.rs`) \
         must declare `enum CellContent` with a `Widget(ContentId)` arm — payload \
         IDENTITY on the cell DATA so per-item reactive state is owned by the cell \
         data (keyed by `ContentId`) and survives a full window rebuild, per the \
         reactive-view per-item-state rule (docs/WIDGETS.md §\"Reactive views — \
         per-item state must live OUTSIDE the view closure\", WIDGETS.md:3197). \
         Absent (src/grid.rs does not exist). (GREEN behavioral form: after a \
         model-version rebuild tears down + rebuilds every cell subtree, peeking \
         the surviving cell state does NOT panic with \"Signal::peek touched a \
         signal whose owning reactive scope was already torn down\".)"
    );
}
