//! LANDED — Phase 7.7 GR3 cell-edit-lifecycle witness (exactly-one live editor:
//! `editing_cell` Signal set tears down the prior cell's editor). The
//! SOURCE-PRESENCE + single-`Option`-slot STRUCTURAL anchors below are GREEN as
//! of `p7-7-30` (GR3-a) and kept as the regression guard; DO NOT delete, weaken,
//! or `#[ignore]` them. The full teardown-spy BEHAVIORAL form (live count==1, A's
//! teardown fired exactly once) is now ALSO proven here, GREEN as of `p7-7-31`
//! (see the `── BEHAVIORAL (p7-7-31): teardown-spy mount/eviction ──` section at
//! the foot of this file): a real [`openapp_grid::CellEditorMount`] keyed off
//! `editing_cell` mounts a spy editor per live cell, and `begin_edit(A)` then
//! `begin_edit(B)` leaves exactly one live editor — B's — with A's teardown
//! (`Drop`) fired exactly once, observed via real `AtomicUsize`/`HashMap` spy
//! state (never a getter). `p7-7-30` landed the structural half (the single
//! `Option` slot + `editing_cell.set(Some(addr))` routing that makes the eviction
//! structural); `p7-7-31` adds the reactive mount driver that turns that
//! transition into a real mounted-then-evicted editor.
//!
//! Historical (pre-landing) context — the RED-authoring rationale, retained:
//! GR3-a — the cell-edit lifecycle:
//! a `GridEditController` in the grid-engine crate holding
//! `editing_cell: Signal<Option<CellAddr>>` as the SINGLE SOURCE OF TRUTH for
//! which cell hosts the live editor; `begin_edit` sets it, and because the
//! slot is a single `Option`, setting it to a NEW cell STRUCTURALLY evicts the
//! prior editor through the arena — exactly one live editor at any instant).
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via a spy editor whose teardown is
//! recorded in an `AtomicUsize` — in the EXECUTION-PHASE GREEN test. It CANNOT be
//! authored as compiling code at planning time: `GridEditController`,
//! `editing_cell`, `begin_edit`, and `CellAddr` do not exist yet (GR1 lands
//! `CellAddr`/`GridModel`; GR2 lands the engine tier; GR3 adds the edit
//! controller). A behavioral witness naming those absent symbols would be a
//! COMPILE error — a NON-right-reason RED, forbidden. Per the crate's greenfield
//! idiom (memory: feedback_ap15_red_witness_idiom; siblings
//! `spec_red_gr2_grid_window_2d.rs`, `grid_content_stable_identity.rs`), this
//! file references NO `openapp-grid` symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS COMPILES; each `#[test]` reads
//! this crate's source and FAILS at a genuine runtime `assert!` because the
//! edit-lifecycle mechanism the behavioral observable depends on is absent.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7-12a cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts REAL teardown state — never a return
//! value, trace, or NextWake proxy:
//!
//!   Mount a SPY editor whose teardown (Drop / unmount hook) increments a shared
//!   `AtomicUsize` teardown counter, keyed through the arena by the controller's
//!   `editing_cell` value. Then:
//!     let ctrl = GridEditController::new(/* model, cursor */);
//!     ctrl.begin_edit(A);                 // A's spy editor mounts (live)
//!     ctrl.begin_edit(B);                 // B replaces A in the single slot
//!   ASSERT, observed via the REAL mount/teardown spy (not a getter):
//!     • the LIVE-editor count == 1   (exactly one editor is mounted — B's;
//!       A was structurally evicted because `editing_cell` is one `Option` slot,
//!       NOT a set/Vec that could hold two), AND
//!     • A's teardown hook fired EXACTLY ONCE (`teardown_count.load() == 1` —
//!       not 0 = A leaked/double-mounted, not 2 = A torn down twice).
//!   This asserts the arena's real teardown state. A band-aid that returns a
//!   "current cell" value while leaving A's editor mounted CANNOT pass it.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The edit-lifecycle tier does not exist anywhere in the tree. It must be built
//! new as `crates/openapp-grid/src/engine/edit.rs` and re-exported from
//! `crates/openapp-grid/src/lib.rs` (whose engine module is a planning-time
//! scaffold — an empty lib; verified at authoring time: no `GridEditController`
//! / `editing_cell` / `begin_edit` / `commit_edit` symbol under `crates/`).
//! GR3 mounts the EXISTING TextField-tier editor in-cell — it does NOT rewrite
//! text editing — so the controller owns only the WHICH-cell-is-live state
//! (`editing_cell`) + commit/cancel/navigate lifecycle; the single-`Option`
//! shape of `editing_cell` is what makes "exactly one live editor" STRUCTURAL
//! rather than enforced by imperative teardown bookkeeping.
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! `src/engine/edit.rs` is absent, so `GridEditController`, the
//! `editing_cell: Signal<Option<CellAddr>>` field, `begin_edit`, and
//! `commit_edit` — with the signatures asserted below — are not present in
//! source. `read_crate_source_or_empty` resolves the missing file to the EMPTY
//! string, and each `assert!(...contains(sig))` fails at the genuine downstream
//! signature-presence assertion ("… must be present, but it is absent"), NOT a
//! compile, setup, or proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7-12a greens this, reverting that wiring — deleting
//! `src/engine/edit.rs`, or widening `editing_cell` from a single
//! `Signal<Option<CellAddr>>` to a multi-slot container, or dropping the
//! `begin_edit`/`commit_edit` surface — MUST re-RED every test here. The
//! behavioral execution test (teardown_count == 1, live == 1) must likewise
//! re-RED if the single-live-editor eviction is reverted to a leak-the-prior
//! stub.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR3-a on the phase7.7 branch — green it ONLY by landing
//! the p7-7-12a production wiring. (See docs/build/WORKFLOW_PLANNING_GUIDE.md
//! §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR3 (p7-7-12a).

use std::path::Path;

/// Reads a source file relative to this crate's manifest dir
/// (`crates/openapp-grid`). Returns the EMPTY string when the file is absent —
/// so a missing edit module is reported by the genuine downstream
/// signature-presence assertion (`… must be present, but it is absent`), NOT by
/// a panic on a read error (which would be a setup-error proxy, forbidden).
fn read_crate_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing crate source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//` line comments
/// first, so a signature match is (a) robust to formatting/line-wrapping and
/// (b) cannot false-green on the literal signature appearing inside a doc- or
/// line-comment (the "comment-match" critique). Block comments are not stripped;
/// the asserted signatures below are distinctive param lists unlikely to recur
/// verbatim in prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const EDIT_RS: &str = "src/engine/edit.rs";
const LIB_RS: &str = "src/lib.rs";

// ════════════════════════════════════════════════════════════════════════════
// GridEditController — the edit-lifecycle owner in the (painting-free) engine.
// Holds the single source of truth for which cell is live. GREENS on p7-7-12a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grid_edit_controller_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(EDIT_RS));
    assert!(
        norm.contains("struct GridEditController"),
        "GR3/p7-7-12a: `GridEditController` must be declared in {EDIT_RS} (the \
         cell-edit-lifecycle owner), but no `struct GridEditController` is \
         present. (Behavioral acceptance: begin_edit(A) then begin_edit(B) => \
         exactly ONE live editor, A's teardown fired exactly once.)"
    );
}

#[test]
fn editing_cell_is_single_option_slot_signal() {
    let norm = normalize_code(&read_crate_source_or_empty(EDIT_RS));
    // The load-bearing shape: ONE `Option<CellAddr>` slot — NOT a Vec/HashSet
    // that could hold two live cells at once. A single Option is what makes
    // "exactly one live editor" STRUCTURAL: begin_edit(B) overwrites A, and the
    // arena mount keyed by this value tears A's editor down. A widened
    // multi-slot container would let two editors coexist and re-RED the
    // behavioral acceptance — so this exact type is the band-aid-immune anchor.
    assert!(
        norm.contains("editing_cell: Signal<Option<CellAddr>>"),
        "GR3/p7-7-12a: `GridEditController` must hold \
         `editing_cell: Signal<Option<CellAddr>>` in {EDIT_RS} — the SINGLE \
         SOURCE OF TRUTH for which cell hosts the live editor. The single \
         `Option` slot (not a Vec/set) is what makes exactly-one-live-editor \
         structural. Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// begin_edit — sets `editing_cell`, structurally evicting the prior editor.
// GREENS on p7-7-12a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn begin_edit_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(EDIT_RS));
    assert!(
        norm.contains("fn begin_edit(&self, addr: CellAddr)"),
        "GR3/p7-7-12a: `GridEditController::begin_edit(&self, addr: CellAddr)` \
         must exist in {EDIT_RS} — the entry point that makes `addr` the live \
         cell. Absent. (Behavioral acceptance: begin_edit(A) then begin_edit(B) \
         leaves exactly one live editor; A's teardown fired exactly once.)"
    );
}

#[test]
fn begin_edit_routes_through_the_single_editing_cell_signal() {
    let norm = normalize_code(&read_crate_source_or_empty(EDIT_RS));
    // begin_edit must set editing_cell to Some(addr) — the ONLY path by which a
    // cell becomes live. Routing exclusively through the single Option slot is
    // what tears the prior editor down (no second live-editor register exists to
    // leak A). If begin_edit stashed the live cell somewhere ELSE and left
    // editing_cell stale, the arena would keep A mounted and the behavioral
    // teardown_count would read 0 (A leaked) — the failure this pins against.
    assert!(
        norm.contains("editing_cell.set(Some(addr))"),
        "GR3/p7-7-12a: `begin_edit` must set the live cell via \
         `self.editing_cell.set(Some(addr))` in {EDIT_RS} — routing EXCLUSIVELY \
         through the single-Option SSOT is what structurally evicts the prior \
         cell's editor through the arena. No such `editing_cell.set(Some(addr))` \
         is present. (Behavioral: without this, A's editor leaks — teardown \
         count 0, live count 2.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// commit_edit — writes GridModel THEN advances the cursor (commit-before-
// navigate; the ordering GR4's derived-cell recalc depends on). GREENS on
// p7-7-12a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn commit_edit_signature_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(EDIT_RS));
    assert!(
        norm.contains("fn commit_edit(&self"),
        "GR3/p7-7-12a: `GridEditController::commit_edit(&self, …)` must exist in \
         {EDIT_RS} — it writes the GridModel THEN advances the cursor \
         (commit-before-navigate, the ordering GR4's recalc rides). Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Public surface — the edit-lifecycle tier must be reachable from consumers
// (GR5 DocTable / GR6 SheetView + the host widget mount). GREENS on p7-7-12a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grid_edit_controller_is_reexported_from_lib() {
    let norm = normalize_code(&read_crate_source_or_empty(LIB_RS));
    assert!(
        norm.contains("GridEditController"),
        "GR3/p7-7-12a: `GridEditController` must be re-exported from {LIB_RS} \
         (the edit-lifecycle tier is public surface the host widget + GR5/GR6 \
         consumers mount against). No `GridEditController` name is present on \
         the crate's public surface. Greens when p7-7-12a wires \
         `pub use engine::edit::…`."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (p7-7-31): teardown-spy mount/eviction — the WT3 upgrade from the
// source-presence pin above to a REAL mount/teardown assertion.
//
// Drives the production reactive mount seam (`CellEditorMount` keyed off the
// controller's single-`Option` `editing_cell`) with a SPY editor whose `Drop`
// records a per-cell teardown + decrements a live-editor count. The observables
// are the spy's own `AtomicUsize`/`HashMap` state (never a getter): after
// `begin_edit(A)` then `begin_edit(B)` there is EXACTLY ONE live editor (B's) and
// A's teardown fired EXACTLY ONCE (not 0 = A leaked / double-mounted, not 2 = A
// torn down twice). A band-aid that returns a "current cell" value while leaving
// A's editor mounted CANNOT pass — the live count would read 2 and A's teardown 0.
//
// AP#18 revert-replay (recorded at execution): reverting `CellEditorMount`'s
// single-`Option` keying so the prior editor is NOT evicted (a leak / second
// register) re-REDs this — `live == 2`, A's teardown `== 0`. Restored → GREEN.
//
// Run under nextest (process-per-test) for a fresh thread-local signal runtime;
// each `begin_edit`/`cancel_edit` reconciles the mount on the next flush (the
// frame boundary), matching the reactive-effect contract the GR4 witnesses use.
// ════════════════════════════════════════════════════════════════════════════

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openapp_grid::__private::{CellEditorMount, GridEditController};
use openapp_model::CellAddr;
use openapp_signals::SignalRuntime;

/// A spy editor whose `Drop` is the REAL mount teardown observable: it records a
/// per-cell teardown count and decrements the shared live-editor count. The
/// `CellEditorMount` owns one of these per live cell; evicting/unmounting it (the
/// single-`Option` transition) runs this `Drop` exactly once.
struct SpyEditor {
    addr: CellAddr,
    live: Arc<AtomicUsize>,
    teardowns: Arc<Mutex<HashMap<CellAddr, usize>>>,
}

impl Drop for SpyEditor {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
        *self.teardowns.lock().unwrap().entry(self.addr).or_insert(0) += 1;
    }
}

fn teardown_count(teardowns: &Arc<Mutex<HashMap<CellAddr, usize>>>, addr: CellAddr) -> usize {
    *teardowns.lock().unwrap().get(&addr).unwrap_or(&0)
}

#[test]
fn begin_edit_b_evicts_a_exactly_one_live_editor_and_a_torn_down_once() {
    openapp_test_worker::on_main(|| {
        let a = CellAddr::new(1, 1);
        let b = CellAddr::new(2, 4);

        // REAL mount/teardown observables — not getters.
        let live = Arc::new(AtomicUsize::new(0));
        let teardowns: Arc<Mutex<HashMap<CellAddr, usize>>> = Arc::new(Mutex::new(HashMap::new()));

        let ctrl = GridEditController::default();

        // The reactive mount driver, keyed off the controller's single-`Option`
        // `editing_cell`. `mount_editor` is a VIEW BUILDER (not an event callback):
        // each newly-live cell mints a spy editor; mounting bumps `live`.
        let live_f = Arc::clone(&live);
        let td_f = Arc::clone(&teardowns);
        let mount = CellEditorMount::driven_by(ctrl.editing_cell(), move |addr| {
            live_f.fetch_add(1, Ordering::SeqCst);
            SpyEditor {
                addr,
                live: Arc::clone(&live_f),
                teardowns: Arc::clone(&td_f),
            }
        });

        // No cell live before any edit begins → no editor mounted.
        SignalRuntime::flush();
        assert_eq!(
            live.load(Ordering::SeqCst),
            0,
            "no editor is mounted before begin_edit"
        );

        // begin_edit(A): A's spy editor mounts (live == 1, A not yet torn down).
        ctrl.begin_edit(a);
        SignalRuntime::flush();
        assert_eq!(
            live.load(Ordering::SeqCst),
            1,
            "begin_edit(A) mounts exactly A's editor"
        );
        assert_eq!(
            teardown_count(&teardowns, a),
            0,
            "A's editor is live — its teardown has NOT fired"
        );

        // begin_edit(B): writing the single `Option` slot to Some(B) STRUCTURALLY
        // evicts A and mounts B — the WT3 core.
        ctrl.begin_edit(b);
        SignalRuntime::flush();

        // EXACTLY ONE live editor — B's (via the real spy live count, not a getter).
        assert_eq!(
            live.load(Ordering::SeqCst),
            1,
            "after begin_edit(A) then begin_edit(B) exactly ONE editor is live (B's) — \
         a second live-editor register would read 2 (A leaked)"
        );
        // A's teardown fired EXACTLY ONCE — not 0 (leaked), not 2 (double torn down).
        assert_eq!(
            teardown_count(&teardowns, a),
            1,
            "A's editor was torn down EXACTLY ONCE by the single-`Option` eviction"
        );
        // B is the surviving editor — NOT torn down.
        assert_eq!(
            teardown_count(&teardowns, b),
            0,
            "B's editor is the live one — its teardown has not fired"
        );

        // Dropping the driver tears the last (B's) editor down exactly once — no leak.
        drop(mount);
        assert_eq!(
            live.load(Ordering::SeqCst),
            0,
            "dropping the mount driver tears the last editor down (no leak)"
        );
        assert_eq!(
            teardown_count(&teardowns, b),
            1,
            "B torn down exactly once on driver drop"
        );
    });
}

#[test]
fn cancel_edit_unmounts_the_live_editor_exactly_once() {
    openapp_test_worker::on_main(|| {
        let a = CellAddr::new(3, 7);

        let live = Arc::new(AtomicUsize::new(0));
        let teardowns: Arc<Mutex<HashMap<CellAddr, usize>>> = Arc::new(Mutex::new(HashMap::new()));

        let ctrl = GridEditController::default();

        let live_f = Arc::clone(&live);
        let td_f = Arc::clone(&teardowns);
        let mount = CellEditorMount::driven_by(ctrl.editing_cell(), move |addr| {
            live_f.fetch_add(1, Ordering::SeqCst);
            SpyEditor {
                addr,
                live: Arc::clone(&live_f),
                teardowns: Arc::clone(&td_f),
            }
        });

        ctrl.begin_edit(a);
        SignalRuntime::flush();
        assert_eq!(live.load(Ordering::SeqCst), 1, "A mounted");

        // cancel_edit sets `editing_cell` to None → the single-`Option` slot empties,
        // so the driver unmounts A's editor (teardown fires exactly once).
        ctrl.cancel_edit();
        SignalRuntime::flush();
        assert_eq!(
            live.load(Ordering::SeqCst),
            0,
            "cancel_edit unmounts the live editor"
        );
        assert_eq!(
            teardown_count(&teardowns, a),
            1,
            "A's editor torn down exactly once on cancel"
        );

        drop(mount);
        // No editor was live at drop → no further teardown.
        assert_eq!(
            teardown_count(&teardowns, a),
            1,
            "no double teardown on drop"
        );
    });
}
