//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.5 DevTools-pane
//! scroll via VirtualList, work-area "panes", card **p6-5-02** (the
//! ring→`VecModel` adapter + the dev cap-toggle).
//!
//! **EXPECTED TO FAIL until phase6.5-devtools-scroll p6-5-02 lands the per-pane
//! ring→`VecModel<String>` adapter and the dev cap-toggle on `EventLogPane`
//! (`crates/openapp-devtools/src/inner/panes_widget/event_log.rs`) and
//! `SignalBacktracePane`
//! (`crates/openapp-devtools/src/inner/panes_widget/signal_backtrace.rs`),
//! plus the `openapp-model` dependency + re-export that the adapter rides on.**
//!
//! # Why source-presence and not the prescribed behavioral form
//!
//! The band-aid-immune observable for the cap-toggle is the **pane's backing
//! `VecModel::len()`** — the REAL bound (asserting painted-row count is NOT
//! greenable, because once the pane composes a `VirtualList` the paint loop
//! windows to only the ~visible rows regardless of N, so the painted count is
//! the visible window, never the full 500/`N`). Reading that model requires a
//! NEW public accessor on the pane (`EventLogPane::row_model()` →
//! `&Rc<VecModel<String>>`) plus the NEW per-pane dev `cap: Signal<Option<usize>>`
//! with a public setter. **Neither symbol exists today** — there is no
//! `VecModel` in `openapp-devtools` at all (the crate does not even depend on
//! `openapp-model`; `grep -rn "openapp_model" crates/openapp-devtools/src`
//! returns nothing), the pane is a unit struct `pub struct EventLogPane;` whose
//! only method is `new()`, and the only row bound is the private
//! `const MAX_ROWS: usize = 200` (`event_log.rs:53`) that caps the PAINT loop's
//! `.take(MAX_ROWS)` (`event_log.rs:163`), NOT a toggleable model. So a
//! BEHAVIORAL witness that calls `pane.row_model().len()` CANNOT COMPILE today.
//!
//! This is therefore authored in the established house **source-presence**
//! shape for a greenfield public surface that has no symbol to link against yet
//! (direct precedents:
//! `crates/openapp-paint/tests/spec/spec_red_p61_icon_resource_surface.rs`,
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`).
//! It uses only `std::fs`, so it compiles today, names no new API symbol, and
//! pulls no new dependency. A missing target file is read as `""` (NOT
//! `.expect()`-ed) so each failure lands at its genuine source-presence claim
//! ("the spec'd symbol is absent"), never a file-not-found panic. Comments are
//! stripped before matching (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard).
//!
//! # The BEHAVIORAL contract this surface carries (authored by the p6-5-02
//! # execution maker once the symbols exist)
//!
//! (A) DEFAULT UNCAPPED — construct the real pane, leave the dev cap at its
//!     default `None`, feed >cap rows (e.g. 500 `Trace::Event`s through the
//!     shared ring the way `content_height_event_log.rs::seed_events` does),
//!     pump ≥2 frames, and assert `pane.row_model().len() == 500` (> any
//!     historical 200 cap) — the WHOLE set is modeled, proving there is no
//!     default cap. `EventLog::entries` is an UNCAPPED projection
//!     (`panes.rs:516` = `query(EventKindsOnly).collect()`), so the seeded
//!     count is the model length.
//! (B) TOGGLED — set the dev cap `Signal` to `Some(N)` (e.g. 50), feed >N rows,
//!     assert `pane.row_model().len() == N` (bounded) and the OLDEST were
//!     dropped (the adapter's `remove(0)` FIFO at `vec_model.rs:105` →
//!     `ListChange::Removed`).
//!
//! Band-aid-immune: the assertion is `row_model().len()` against the cap
//! `Signal`, i.e. the real bound, never a return-value / trace / `NextWake`
//! proxy. The execution maker replaces THIS source-presence guard's body with
//! that behavioral pair once `row_model()` + the cap setter exist (or keeps
//! this guard alongside it — either way the surface is frozen). See card
//! p6-5-02.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p6-5-02** greens this by landing, on each of the two §15.5 panes:
//!   - an `Rc<openapp_model::VecModel<String>>` row model (the formatted
//!     row-string is the row payload), seeded ONCE from the pane's filtered
//!     projection (`EventLog::entries` / `SignalBacktrace::entries`) and
//!     maintained INCREMENTALLY off `on_trace` (`push` per new matching record;
//!     `remove(0)` when the active cap is exceeded) — NOT rebuilt per frame;
//!   - a public `row_model(&self) -> &std::rc::Rc<openapp_model::VecModel<String>>`
//!     accessor (the band-aid-immune observable the behavioral pair reads);
//!   - a dev `cap: openapp_signals::Signal<Option<usize>>` defaulting to `None`
//!     (uncapped → the ring's own 10k FIFO is the only bound) with a public
//!     setter `set_cap(&self, cap: Option<usize>)` driving the adapter's
//!     `remove(0)` bound;
//! plus the `openapp-devtools` → `openapp-model` Cargo dependency and any
//! crate-root re-export the adapter needs. Reverting that wiring re-REDs every
//! assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN
//! ONLY when card p6-5-02 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.5-devtools-scroll/INDEX.md` (RED-test registry; work-area
//! "panes", card p6-5-02). Verified scope + locked decisions:
//! `docs/build/phase6.5-devtools-scroll/SCROLL_SCOPE.md` (§ Cost ledger "B2 —
//! ring→ListModel adapter"; LOCKED DECISION 3 "NO 1k cap by default … add a DEV
//! TOGGLE"). Sibling source-presence shape:
//! `crates/openapp-paint/tests/spec/spec_red_p61_icon_resource_surface.rs`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Absolute path to a source file under this crate, from the per-crate
/// `CARGO_MANIFEST_DIR` (so the guard is location-independent).
fn crate_src(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// Read a file, returning `""` (the EMPTY string) if it is absent — so a
/// missing file fails at the genuine source-presence assertion below, NOT at a
/// file-not-found panic. (A renamed/relocated module is a real RED — the spec'd
/// symbol is then absent from the path the card commits it to.)
fn read_or_empty(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Strip Rust comments so a signature mentioned ONLY in a doc-comment cannot
/// false-green a presence check (the AP#15 idiom). Removes `//`-to-EOL line
/// comments (covers `//`, `///`, `//!`) and `/* … */` block comments. Not a
/// full tokenizer — sufficient for these guards (no comment markers appear
/// inside string literals in the targeted source).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// True iff EVERY needle appears in the comment-stripped source.
fn all_present(src: &str, needles: &[&str]) -> bool {
    let code = strip_comments(src);
    needles.iter().all(|n| code.contains(n))
}

// ─── B2 / cap-toggle public surface — EventLog pane ─────────────────────────

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=source-presence-red-witness;
//   mechanism=EventLogPane gains the ring→VecModel<String> row model + the dev
//   cap-toggle that the cap-toggle behavioral observable (row_model().len()
//   against the cap Signal) rides on; RED at HEAD because the pane is a unit
//   struct with no model, no cap, and openapp-devtools has no openapp-model dep.
#[test]
fn event_log_pane_exposes_capped_row_model_surface() {
    let src = read_or_empty(&crate_src("src/inner/panes_widget/event_log.rs"));

    // The ring→VecModel adapter (B2): the pane retains an Rc<VecModel<String>>
    // row model — the formatted row string is the row payload.
    assert!(
        all_present(&src, &["VecModel", "row_model"]),
        "[phase6.5-devtools-scroll RED, p6-5-02] EventLogPane must retain a \
         ring→VecModel<String> row model and expose a `row_model(&self) -> \
         &Rc<VecModel<String>>` accessor (the band-aid-immune cap-toggle \
         observable: assert `row_model().len()`). RED at HEAD: \
         `event_log.rs` is a unit struct `pub struct EventLogPane;` with no \
         model — `grep VecModel|row_model` finds nothing. Card p6-5-02 lands \
         the adapter + accessor."
    );

    // The dev cap-toggle (LOCKED DECISION 3): a per-pane `cap:
    // Signal<Option<usize>>` defaulting to None, with a public setter, driving
    // the adapter's remove(0) bound. The model.len() reflects it. NB: the
    // `Signal` needle alone is too weak here (the type name `EventLogPane`
    // contains no "Signal", but the sibling `SignalBacktracePane` does, so we
    // require the FULL `cap` + `Signal` + `Option<usize>` triple to pin the
    // actual field, not an incidental substring).
    assert!(
        all_present(&src, &["cap", "Signal", "Option < usize >"])
            || all_present(&src, &["cap", "Signal", "Option<usize>"]),
        "[phase6.5-devtools-scroll RED, p6-5-02] EventLogPane must carry a dev \
         `cap: Signal<Option<usize>>` (default None = uncapped) that bounds the \
         row model via remove(0) when Some(n). RED at HEAD: the only row bound \
         is the private `const MAX_ROWS: usize = 200` capping the PAINT loop's \
         `.take(MAX_ROWS)`, NOT a toggleable model. Card p6-5-02 relocates \
         MAX_ROWS to the cap-toggle's default-off value."
    );

    assert!(
        all_present(&src, &["set_cap"]),
        "[phase6.5-devtools-scroll RED, p6-5-02] EventLogPane must expose a \
         public `set_cap(&self, cap: Option<usize>)` (or equivalent) so a dev \
         can toggle the cap and the behavioral witness can drive arm (B): set \
         Some(N), feed >N rows, assert `row_model().len() == N`. RED at HEAD: \
         no such setter exists."
    );
}

// ─── B2 / cap-toggle public surface — SignalBacktrace pane ──────────────────

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=source-presence-red-witness;
//   mechanism=SignalBacktracePane gains the SAME ring→VecModel<String> row
//   model + dev cap-toggle (the §15.5 sibling pane in scope); RED at HEAD for
//   the same reason.
#[test]
fn signal_backtrace_pane_exposes_capped_row_model_surface() {
    let src = read_or_empty(&crate_src("src/inner/panes_widget/signal_backtrace.rs"));

    assert!(
        all_present(&src, &["VecModel", "row_model"]),
        "[phase6.5-devtools-scroll RED, p6-5-02] SignalBacktracePane must retain \
         a ring→VecModel<String> row model and expose a `row_model(&self) -> \
         &Rc<VecModel<String>>` accessor. RED at HEAD: the pane has no model — \
         `grep VecModel|row_model` finds nothing. Card p6-5-02 lands the \
         adapter + accessor (seeded once from `SignalBacktrace::entries`, \
         maintained incrementally off on_trace)."
    );

    // Require the FULL `cap` + `Signal` + `Option<usize>` triple — the type
    // name `SignalBacktracePane` ALREADY contains the substring "Signal" in
    // code, so the `Signal` needle alone would false-green; pinning the `cap`
    // field + `Option<usize>` payload makes it band-aid-immune on greening.
    assert!(
        all_present(&src, &["cap", "Signal", "Option < usize >"])
            || all_present(&src, &["cap", "Signal", "Option<usize>"]),
        "[phase6.5-devtools-scroll RED, p6-5-02] SignalBacktracePane must carry \
         a dev `cap: Signal<Option<usize>>` (default None) bounding the row \
         model via remove(0). RED at HEAD: the only bound is the private \
         `const MAX_ROWS: usize = 100` (and the type name `SignalBacktracePane` \
         incidentally contains \"Signal\" — not a cap field). Card p6-5-02 \
         relocates MAX_ROWS to the cap-toggle's default-off value."
    );

    assert!(
        all_present(&src, &["set_cap"]),
        "[phase6.5-devtools-scroll RED, p6-5-02] SignalBacktracePane must expose \
         a public `set_cap(&self, cap: Option<usize>)` (or equivalent). RED at \
         HEAD: no such setter exists."
    );
}

// ─── openapp-model dependency the adapter rides on ──────────────────────────

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=source-presence-red-witness;
//   mechanism=openapp-devtools declares the openapp-model dependency the
//   ring→VecModel adapter needs; RED at HEAD because the crate has no
//   openapp-model dep at all.
#[test]
fn openapp_devtools_depends_on_openapp_model_for_the_adapter() {
    // The Cargo manifest is not Rust source — read it raw (TOML comments use
    // `#`, irrelevant to this substring check).
    let manifest = read_or_empty(&crate_src("Cargo.toml"));
    assert!(
        manifest.contains("openapp-model"),
        "[phase6.5-devtools-scroll RED, p6-5-02] `openapp-devtools/Cargo.toml` \
         must declare an `openapp-model` dependency — the ring→VecModel<String> \
         adapter (B2) needs `openapp_model::VecModel`. RED at HEAD: \
         `grep openapp-model crates/openapp-devtools/Cargo.toml` finds nothing \
         (the crate does not yet depend on openapp-model). Card p6-5-02 adds it."
    );
}
