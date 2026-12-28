//! ══════════════════════════════════════════════════════════════════════════
//! ✅  LANDED GREEN — p7-7-30 (GR3-a). Kept as a regression witness.
//!      (commit_edit writes the GridModel THEN advances the cursor.)
//! ══════════════════════════════════════════════════════════════════════════
//!
//! This file was authored as an INTENTIONAL-RED source-presence + source-order
//! witness and GREENED by landing the `p7-7-30` GR3-a production wiring
//! (`crates/openapp-grid/src/engine/edit.rs`). The three source-presence /
//! source-order `#[test]`s below are UNCHANGED and stay as the AP#18 regression
//! guard; a fourth `#[test]`
//! (`commit_edit_writes_model_while_cursor_still_on_a_then_advances_runtime`) was
//! ADDED during execution as the WT4 RUNTIME behavioral form the header's
//! "Deferred authoring" note describes — a recording `CellWriter` spy observes the
//! durable `set_cell` write ORDERED against the `editing_cell` advance, so a
//! navigate-then-write regression fails at runtime as well as at the source-order
//! guard. DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT weaken/invert
//! its assertions — its GREEN status is the merge gate for GR3's
//! commit-before-navigate ordering on the `phase7.7-grid-plan` branch.
//!
//! GR3 — Cell-edit lifecycle. This is the **WT4 commit-before-navigate**
//! witness: the paired, band-aid-immune ORDERING pin that the GR3 *surface*
//! witness (`crates/openapp-widgets/tests/spec_3/spec_red_gr3_edit_controller_surface.rs`)
//! deliberately does NOT carry (a signature-only `commit_edit` stub greens the
//! surface pin — it CANNOT green THIS one). The spec'd contract
//! (`docs/build/phase7.7/ENTRIES.md` §GR3, owner pillar-2/GR4 sequencing):
//!
//!   `GridEditController::commit_edit` MUST write the committed value into the
//!   `GridModel` (the durable cell mutation) *BEFORE* it advances
//!   `editing_cell` to the next cell (the Tab/Enter navigation). The order is
//!   load-bearing: GR4's signal-recalc and GR4/tab-enter chained edits observe
//!   the committed value of cell A the instant the cursor lands on cell B — a
//!   navigate-then-write regression makes B's editor open over a still-stale A.
//!
//! ── The band-aid-immune BEHAVIORAL observable (the acceptance target) ────────
//! The genuine downstream observable — asserted by this witness's EXECUTION-
//! phase runtime form (see "Deferred authoring" below) — is a real model-write
//! LOG, never a flag or a return value:
//!
//!   • A recording `GridModel` spy pushes EACH `set_cell(addr, content)` write
//!     into a `Vec<Event>` (a live `Rc<RefCell<Vec<Event>>>` / equivalent), and
//!     the controller's `editing_cell` advance is recorded into the SAME log
//!     (e.g. an `Event::Advance(next)` pushed from an effect on `editing_cell`,
//!     or an explicit probe read after the call ordered against the writes).
//!   • Drive: `begin_edit(A)`; stage `committed_value`; `commit_edit(&mut spy,
//!     …, CellDirection::Right)`.
//!   • Assert on the LOG: `Event::SetCell(A, committed_value)` appears at an
//!     index STRICTLY BEFORE the `editing_cell` advance to `B`. A
//!     navigate-then-write regression reorders the two events and re-REDs it
//!     (AP#18). This asserts REAL ORDERING via a REAL model-write log — not a
//!     return-value / bool-flag / trace / `NextWake` proxy.
//!
//! ── Why SOURCE-PRESENCE + SOURCE-ORDER at planning time (deferred authoring) ─
//! `GridEditController`, `commit_edit`, `GridModel::set_cell`, `CellAddr` are all
//! ABSENT on the current tree (GR1 model tier + GR2/GR3 engine tier are unbuilt
//! — `crates/openapp-grid/src/` is a scaffold with an empty `lib.rs`). A runtime
//! behavioral test that CONSTRUCTS the spy and CALLS `commit_edit` cannot
//! compile — naming an absent symbol is a COMPILE error, i.e. a WRONG-reason RED
//! that never runs to its assertion. Per the house AP#15 source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests are the point"; memory
//! `feedback_ap15_red_witness_idiom`), the planning-time witness references NO
//! `openapp-grid` symbol (only `std::fs` + `env!`), so it ALWAYS COMPILES and
//! RUNS, and fails TODAY at a genuine downstream `assert!` because the production
//! source is absent.
//!
//! It is NOT a mere surface pin, though: beyond "the method exists" it asserts a
//! real **SOURCE-ORDER** guard — inside `commit_edit`'s body the model write
//! (`set_cell(`) must textually PRECEDE the `editing_cell` advance
//! (`editing_cell.set(`). Because those are sequential statements, their source
//! order IS their runtime order, so a `commit_edit` that advances the cursor
//! before writing the model (the exact regression WT4's runtime log catches)
//! FAILS this guard, and a signature-only `commit_edit(&self){todo!()}` stub —
//! which greens the surface witness — FAILS it too (empty body, no anchors).
//! This is the strongest band-aid-resistance available before the symbols
//! compile; the runtime spy-log form above is authored on top of it during
//! execution (it must call the real symbols this file only checks the shape of).
//!
//! The spec'd anchors this guard pins (the GR3-a card wires `commit_edit` to
//! match — a natural, un-contorted structure): the durable write is
//! `GridModel::set_cell(addr, content)` (the 2D `VecModel::update` sibling), and
//! the cursor advance mutates the `editing_cell` SSOT via `Signal::set` — i.e.
//! `self.editing_cell.set(Some(next))`. (A `editing_cell.get()` READ of the
//! current address before the write is fine and expected — the guard anchors the
//! advance ONLY on the `.set(` mutation, so a pre-write read does not false-RED
//! a correct impl.)
//!
//! ── Gap (file:line, re-derived on this tree 2026-07-23) ──────────────────────
//! GENUINE GREENFIELD. `crates/openapp-grid/src/` contains ONLY `lib.rs` (an
//! empty planning-time scaffold — no `engine` module, no edit controller). A
//! recursive scan of `openapp-grid/src/` for `GridEditController` / `commit_edit`
//! / `editing_cell` / `set_cell` returns nothing. The edit-lifecycle module
//! (`src/engine/edit.rs` or the layout GR3-a picks) is ABSENT; `GridModel` +
//! `CellAddr` (GR1) are likewise unbuilt (`crates/openapp-model/src/grid.rs` does
//! not exist). The in-cell editor GR3 MOUNTS (never rewrites) is the
//! TextField-tier editable-text stack, but no controller binds a committed edit
//! to a `GridModel` write ordered before a cursor advance today.
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! Every candidate source read resolves to the EMPTY string, so
//! `commit_edit`'s body window is empty, neither `set_cell(` nor
//! `editing_cell.set(` is found, and each `assert!` fails at its genuine
//! downstream ordering/presence assertion — NOT a compile / setup / read-error /
//! return-value proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once GR3-a lands `commit_edit` writing the model before advancing the cursor,
//! these assertions flip GREEN. Reverting that wiring — deleting the controller,
//! or reordering `commit_edit` to advance `editing_cell` before the `set_cell`
//! write — re-REDs the source-order guard here, and re-REDs the paired runtime
//! spy-log form. The RED is caused by, and only by, the absent/mis-ordered
//! production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR3's commit-before-navigate ordering on the
//! `phase7.7-grid-plan` branch — green it ONLY by landing the GR3-a production
//! wiring (the merge-to-`main` gate). (See docs/build/WORKFLOW_PLANNING_GUIDE.md
//! §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR3 (p7-7 GR3-a),
//! witness WT4 (commit-before-navigate). Paired surface pin:
//! crates/openapp-widgets/tests/spec_3/spec_red_gr3_edit_controller_surface.rs.
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence + source-order harness (references NO crate symbols) ──────
//
// Lives in `openapp-grid` (the grid-engine crate that hosts the edit
// controller) and READS this crate's own `src/` off disk via a path relative to
// `CARGO_MANIFEST_DIR` (= `crates/openapp-grid`). It links against NO
// `openapp-grid` symbol — it only reads `.rs` files — so it compiles today.

use std::path::Path;

/// Recursively collect the `.rs` source of the `openapp-grid` crate under
/// `src/`, so `commit_edit` is seen whichever module GR3-a homes it in
/// (`src/engine/edit.rs`, `src/engine/mod.rs`, a re-export in `lib.rs`, …). An
/// ABSENT `src/` tree yields the EMPTY string (NOT a panic), so the presence /
/// ordering assertions fail at the genuine downstream assertion with a clear
/// message rather than an `unwrap` panic — right-reason RED discipline (fail at
/// the assertion, never at setup).
fn collect_grid_src(dir: &Path, out: &mut String) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_grid_src(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(contents) = std::fs::read_to_string(&path) {
                    out.push_str(&contents);
                    out.push('\n');
                }
            }
        }
    }
}

/// Strip `//` line comments (incl. `///` / `//!`) AND `/* … */` block comments
/// so a doc-comment / comment MENTION of `commit_edit` / `set_cell` /
/// `editing_cell.set(` cannot false-green the presence or ordering assertions.
/// Two-state scanner — sufficient for signature/anchor matching (the anchors
/// below contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to single spaces so signature/anchor matching
/// is robust to rustfmt line-wrapping. Runs AFTER comment-stripping. Note: token
/// forms with NO internal whitespace (`self.editing_cell.set(`, `set_cell(`) are
/// preserved verbatim, which is exactly what the anchors below match on.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of the whole `openapp-grid`
/// `src/` tree.
fn grid_src_norm() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut combined = String::new();
    collect_grid_src(Path::new(&src_dir), &mut combined);
    normalize_ws(&strip_comments(&combined))
}

/// The `{ … }` BODY of the first `fn <needle…>` in `norm`, via brace-matching
/// from the first `{` after the signature. Returns `""` when the signature is
/// absent OR unbraced (`;`-terminated trait decl) — so an absent/only-declared
/// `commit_edit` yields an empty body and the ordering assertion fails at the
/// genuine downstream assertion (never a panic). Brace-matching (not "up to the
/// next `fn`") keeps a nested closure/`fn` inside the body from truncating it.
fn fn_body<'a>(norm: &'a str, needle: &str) -> &'a str {
    let Some(start) = norm.find(needle) else {
        return "";
    };
    let rest = &norm[start..];
    let Some(open) = rest.find('{') else {
        return "";
    };
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // body is the span strictly inside the outermost braces
                    return &rest[open + 1..i];
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Unbalanced (shouldn't happen for valid source) — return through end so the
    // ordering assertion still evaluates on what body we have.
    &rest[open + 1..]
}

// ════════════════════════════════════════════════════════════════════════════
// WT4 core — commit_edit takes a GridModel it can WRITE, and its `editing_cell`
// SSOT is a reactive Signal (NOT a flag/return). These reject the two shapes the
// observable explicitly forbids ("not a flag/return") and are preconditions for
// the ordering guard below. GREENS on p7-7 GR3-a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn commit_edit_receives_a_gridmodel_to_write() {
    let norm = grid_src_norm();
    let body_present = norm.contains("fn commit_edit(");
    let sig = fn_body_sig(&norm, "fn commit_edit(");
    assert!(
        body_present && (sig.contains("GridModel") || sig.contains("model:")),
        "GR3/GR3-a (WT4): `GridEditController::commit_edit(…)` must take the \
         `GridModel` to write into (e.g. `commit_edit(&self, model: &mut dyn \
         GridModel, …)`), so the recording spy passed at the call site records \
         each `set_cell` write. This is what lets WT4's runtime form observe the \
         write ORDERED against the cursor advance — a `commit_edit` with no model \
         to write cannot satisfy commit-before-navigate. Absent (or takes no \
         model). Got signature window: `{sig}`. Land p7-7 GR3-a."
    );
}

#[test]
fn editing_cell_ssot_is_a_signal_not_a_flag() {
    let norm = grid_src_norm();
    // The advance target is the reactive SSOT `Signal<Option<CellAddr>>`, NOT a
    // bare `Option<CellAddr>` / bool flag / return value — the observable
    // explicitly rejects a flag/return. The advance the ordering guard anchors on
    // (`editing_cell.set(`) is a `Signal::set`, which only exists if this holds.
    assert!(
        norm.contains("editing_cell: Signal<Option<CellAddr>>"),
        "GR3/GR3-a (WT4): the edit controller must hold `editing_cell: \
         Signal<Option<CellAddr>>` as the reactive single-source-of-truth the \
         cursor advance mutates via `Signal::set`. A bool flag / bare \
         `Option<CellAddr>` / return-value cannot be the ordered, observable \
         advance WT4 pins (the observable forbids a flag/return). Absent. Land \
         p7-7 GR3-a."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// WT4 — THE ORDERING GUARD (the band-aid-immune core). Inside `commit_edit`'s
// body, the durable model write (`set_cell(`) must textually PRECEDE the cursor
// advance (`editing_cell.set(`). Sequential statements → source order IS runtime
// order, so a navigate-then-write regression (advance before write) re-REDs this
// (AP#18), and a `{ todo!() }` stub (which greens the surface witness) fails it
// (no anchors). The runtime spy-log form is authored on top during execution.
// GREENS on p7-7 GR3-a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn commit_writes_model_before_advancing_editing_cell() {
    let norm = grid_src_norm();
    let body = fn_body(&norm, "fn commit_edit(");

    let write_at = body.find("set_cell(");
    let advance_at = body.find("editing_cell.set(");

    assert!(
        write_at.is_some(),
        "GR3/GR3-a (WT4): `commit_edit`'s body must WRITE the committed value \
         into the model via `GridModel::set_cell(addr, content)` before it \
         navigates. No `set_cell(` call found in the `commit_edit` body (the \
         controller does not exist yet, or does not perform the durable write \
         inline). commit_edit body window: `{body}`. Land p7-7 GR3-a."
    );
    assert!(
        advance_at.is_some(),
        "GR3/GR3-a (WT4): `commit_edit`'s body must ADVANCE the cursor by \
         mutating the `editing_cell` SSOT via `Signal::set` \
         (`self.editing_cell.set(Some(next))`). No `editing_cell.set(` found in \
         the `commit_edit` body. commit_edit body window: `{body}`. Land p7-7 \
         GR3-a."
    );

    let write_at = write_at.unwrap();
    let advance_at = advance_at.unwrap();
    assert!(
        write_at < advance_at,
        "GR3/GR3-a (WT4) — COMMIT-BEFORE-NAVIGATE VIOLATED: in `commit_edit` the \
         model write `set_cell(` (byte {write_at}) must come STRICTLY BEFORE the \
         cursor advance `editing_cell.set(` (byte {advance_at}), but it does not \
         — the cursor advances to the next cell before cell A's committed value \
         is written, so a chained Tab-edit / GR4 recalc observes stale A. Reorder \
         `commit_edit` to write the GridModel THEN advance `editing_cell`. \
         commit_edit body window: `{body}`."
    );
}

/// The normalized signature window from `needle` up to `commit_edit`'s opening
/// `{` (params + return type) — or the 220 chars after `needle` if no brace
/// follows. Empty when `needle` is absent, so a missing `commit_edit` fails the
/// param assertion at the genuine downstream assertion.
fn fn_body_sig<'a>(norm: &'a str, needle: &str) -> &'a str {
    match norm.find(needle) {
        Some(start) => {
            let rest = &norm[start..];
            let end = rest.find('{').unwrap_or_else(|| rest.len().min(220));
            &rest[..end]
        }
        None => "",
    }
}

// ════════════════════════════════════════════════════════════════════════════
// WT4 — THE RUNTIME behavioral form (added at execution, p7-7-30). Now the GR3-a
// symbols compile, this drives the REAL controller: a recording `CellWriter` spy
// captures the cursor position AT THE MOMENT of the durable `set_cell` write, so
// commit-before-navigate is observed as a genuine runtime ORDERING — not just the
// source-order guard above. A navigate-then-write regression records the write
// while `editing_cell` already points at B and re-REDs `editing_at_write ==
// Some(A)` (AP#18). No widget / arena / paint harness is involved — the whole
// chain is `commit_edit(&spy, content, dir)`.
// ════════════════════════════════════════════════════════════════════════════

use std::cell::RefCell;
use std::rc::Rc;

use openapp_grid::__private::{CellWriter, GridEditController};
use openapp_grid::engine::CellDirection;
use openapp_model::{CellAddr, CellContent, CellValue};

/// A durable model write observed at commit time, tagged with the cursor position
/// AT THE MOMENT OF THE WRITE. `editing_at_write == Some(A)` iff the write landed
/// while cell A was still live (commit-before-navigate); `Some(B)` would mean the
/// cursor had already advanced (the navigate-then-write regression).
#[derive(Debug, Clone, PartialEq)]
enum WriteEvent {
    SetCell {
        addr: CellAddr,
        content: CellContent,
        editing_at_write: Option<CellAddr>,
    },
}

/// A recording [`CellWriter`] spy: on each `set_cell` it pushes a [`WriteEvent`]
/// carrying the address + content AND the controller's `editing_cell` value read
/// synchronously at write time — the observable that orders the write against the
/// cursor advance.
struct RecordingSpy {
    editing_cell: openapp_signals::ReadSignal<Option<CellAddr>>,
    log: Rc<RefCell<Vec<WriteEvent>>>,
}

impl CellWriter for RecordingSpy {
    // This ordered-write spy has no history/publication; preserve its exact writes.
    fn transaction(&self, write: &mut dyn FnMut()) {
        write();
    }

    fn set_cell(&self, addr: CellAddr, content: CellContent) {
        let editing_at_write = self.editing_cell.get();
        self.log.borrow_mut().push(WriteEvent::SetCell {
            addr,
            content,
            editing_at_write,
        });
    }
}

#[test]
fn commit_edit_writes_model_while_cursor_still_on_a_then_advances_runtime() {
    openapp_test_worker::on_main(|| {
        let a = CellAddr::new(4, 2);
        let ctrl = GridEditController::default();
        ctrl.begin_edit(a);

        let log: Rc<RefCell<Vec<WriteEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let spy = RecordingSpy {
            editing_cell: ctrl.editing_cell(),
            log: Rc::clone(&log),
        };

        let committed = CellContent::Value(CellValue::from(42i64));
        ctrl.commit_edit(&spy, committed.clone(), CellDirection::Right);

        // Exactly one durable write, and it landed while the cursor STILL pointed at A
        // — commit strictly BEFORE navigate. A navigate-then-write regression would
        // record `editing_at_write == Some(B)` here (or, if it wrote after clearing,
        // a different value), failing this assertion.
        let events = log.borrow();
        assert_eq!(
            events.len(),
            1,
            "commit_edit must perform exactly one durable model write; got {events:?}"
        );
        assert_eq!(
            events[0],
            WriteEvent::SetCell {
                addr: a,
                content: committed,
                editing_at_write: Some(a),
            },
            "WT4 runtime: the durable `set_cell` write must land while `editing_cell` \
         still points at A (commit BEFORE navigate). A navigate-then-write \
         regression records `editing_at_write == Some(B)`."
        );

        // And the cursor advanced one step in CellDirection::Right, strictly AFTER the write.
        assert_eq!(
            ctrl.editing_cell().get(),
            Some(CellAddr::new(4, 3)),
            "commit_edit must advance the cursor one column right after the durable write"
        );
    });
}
