//! INTENTIONAL RED — phase6.5-devtools-scroll · card p6-5-02 (follow-tail).
//!
//! EXPECTED TO FAIL until phase6.5-devtools-scroll p6-5-02 wires the EventLog
//! pane's **follow-tail** policy onto a controller-bearing pane + a per-pane
//! ring→`VecModel` adapter with an incremental push hook.
//!
//! ## Kind — source-presence (NOT a vacuous behavioral RED) and WHY
//!
//! The band-aid-immune follow-tail observable is the live shared
//! `ScrollController::offset_signal` Signal AFTER a real adapter push:
//!
//!   (A) AT-EDGE re-pin. With the view parked at the newest edge
//!       (`offset.y == 0`, newest-first ⇒ newest is the TOP), push a new event
//!       row through the pane's adapter and pump ≥1 frame: the newest row stays
//!       visible — the controller re-pins via `ScrollController::scroll_to_top()`
//!       so `offset.y` STAYS `0` (VirtualList window first-index 0 = newest) AND
//!       the adapter `VecModel::len()` incremented by 1.
//!   (B) AFTER-SCROLL-AWAY position-preservation. With the view scrolled OFF the
//!       newest edge (`offset.y > 0`), push a new event row and pump: the view
//!       must NOT yank back to newest — the OLD rows stay in the window because
//!       the offset is bumped by EXACTLY `+row_height` (the row prepended at
//!       index 0 shifts content down one row, preserving the user's position).
//!
//! That observable IRREDUCIBLY requires net-new *production symbols* — a
//! controller-bearing `EventLogPane` constructor, an adapter-push entrypoint,
//! and the `at_newest_edge` policy that reacts to the push. None exist at HEAD
//! (`EventLogPane` is a UNIT struct — `event_log.rs:81`). A behavioral witness
//! that drove those entrypoints would NOT COMPILE today (verified: 13 E0599/
//! E0425 "cannot find" errors against the absent seams), violating the
//! compile-today-fail-at-assertion contract. Per the planning doctrine's
//! coverage/source-presence fallback (WORKFLOW_PLANNING_GUIDE.md §"Binding
//! doctrine", and the sibling `spec_red_p6_5_virtual_list_parent_offset_api.rs`
//! precedent), this witness therefore PINS the net-new public follow-tail
//! surface by reading the comment-stripped pane source and asserting the spec'd
//! signatures: it COMPILES today (it only reads a file) and FAILS at the genuine
//! source-presence assertion (the spec'd signatures are absent), GREENING when
//! p6-5-02 lands the seams + policy. The card's GREEN behavioral acceptance —
//! the two offset legs above — is then driven by the maker (the constructor +
//! push hook MUST produce them) and re-pinned by the cross-cut B3 gate
//! (`p4_26n_b_red_cross_cut_scrollarea.rs`).
//!
//! ## Gap (file:line — re-derived against the current tree)
//!
//!   * `crates/openapp-devtools/src/inner/panes_widget/event_log.rs:81` —
//!     `pub struct EventLogPane;` is a UNIT struct: a leaf `Renderable` with NO
//!     adapter, NO `ScrollController`, NO `at_newest_edge` follow-tail state. Its
//!     `paint` (`event_log.rs:158-167`) re-scans the ring every frame
//!     (`.iter().rev().take(MAX_ROWS)`); `wants_continuous_repaint()->true`
//!     (`event_log.rs:226`).
//!   * The pane declares no controller-bearing constructor and no adapter-push
//!     entrypoint — the two net-new public seams that carry the follow-tail.
//!   * `crates/openapp-widgets/src/scroll.rs:142/148` —
//!     `ScrollController::scroll_to_top` / `scroll_to_bottom` are the primitives
//!     the follow-tail re-pin uses; the *policy* is the net-new pane logic.
//!
//! ## Spec'd net-new public surface this guard pins
//!
//!   1. `pub fn with_scroll(controller: openapp_widgets::ScrollController) -> Self`
//!      on `impl EventLogPane` — the controller-bearing constructor that gives
//!      the pane the shared `ScrollController` it derives `at_newest_edge` from
//!      (offset.y == 0 ⇒ at newest edge, newest-first). The follow-tail re-pin /
//!      +row_height bump policy keys off this exact `offset` Signal.
//!   2. `pub fn push_row(&mut self, row: String)` on `impl EventLogPane` — the
//!      incremental adapter-push entrypoint (one new formatted row → one
//!      `VecModel::push`), the seam the trace stream's `on_trace` drives so each
//!      NEW matching record pushes one row WITHOUT re-scanning the ring. The
//!      push hook is where the follow-tail policy (re-pin at edge / +row_height
//!      when scrolled away) runs.
//!
//! Both signatures are matched against the LIVE, comment-stripped pane source so
//! a doc-comment or commented-out stub cannot false-GREEN the guard.
//!
//! ## Greens on
//!
//! phase6.5-devtools-scroll p6-5-02 — follow-tail: `at_newest_edge` tracked off
//! the shared `controller.offset` Signal + `scroll_to_top()` re-pin on
//! push-while-at-edge + `offset += row_height` prepend-preservation on
//! push-while-scrolled-away, consuming the p6-5-01 single-translate composition
//! (mechanism iii: `VirtualList::parent_offset_windowing(true)` — the
//! `VirtualList` drops its own `- oy` self-translate and windows from the shared
//! `ScrollController` offset, while the wrapping `ScrollArea` applies the SINGLE
//! runtime translate; ZERO ScrollArea API change).
//!
//! ## AP#18 revert-replay
//!
//! Renaming or removing `with_scroll` / `push_row` (or changing their spec'd
//! signatures) must re-RED this guard. The follow-tail BEHAVIOR these seams
//! carry is independently re-pinned by the cross-cut gate
//! `crates/openapp-devtools/tests/p4_7/p4_26n_b_red_cross_cut_scrollarea.rs`
//! (`scroll_area::scroll` emission + `EventLogPaneWidget` paint span).
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions. It is a committed, un-`#[ignore]`'d acceptance gate that
//! STAYS RED until the production wiring lands. Its RED status is NOT a CI
//! failure to be "fixed" by editing the test — flip it GREEN only by landing the
//! follow-tail seams + policy the card specifies.
//!
//! ## Registry
//! docs/build/phase6.5-devtools-scroll/INDEX.md (follow-tail card p6-5-02).
//!
//! Run (single named target; the devtools features are required):
//! ```text
//! cargo test --manifest-path \
//!   $WORKTREE/Cargo.toml \
//!   -p openapp-devtools --test behav_p65_follow_tail_event_log \
//!   --features devtools,widget-body
//! ```

#![forbid(unsafe_code)]

/// Read a file relative to this crate's manifest dir (crates/openapp-devtools).
/// Returns `Some(text)` if present; `None` only if the file is genuinely
/// missing (re-anchor the witness if the crate layout moved).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments AND `//` line comments so a doc-comment or
/// commented-out stub of the signature cannot false-GREEN the guard.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Load + normalize the EventLog pane source once per guard.
fn event_log_src_normalized() -> String {
    let src = match try_read_relative("src/inner/panes_widget/event_log.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected \
             crates/openapp-devtools/src/inner/panes_widget/event_log.rs — re-anchor \
             this witness if the crate layout moved. (INDEX \
             docs/build/phase6.5-devtools-scroll/INDEX.md)"
        ),
    };
    normalize_ws(&strip_comments(&src))
}

/// True iff `norm` declares a `pub fn <name>(` whose signature HEAD (everything
/// up to the opening `{` of the body) contains every token in `must_contain`.
///
/// Robust to param-list wrapping / trailing commas (whitespace is already
/// collapsed by `normalize_ws`) so a maker who line-wraps the signature still
/// GREENs the guard — while a differently-RETURNING or wrong-typed signature
/// (missing a required token in the head) still RED-fails. Band-aid-immune: the
/// `pub fn` start anchors a real public method; comments are pre-stripped.
fn declares_pub_fn_with(norm: &str, name: &str, must_contain: &[&str]) -> bool {
    let needle = format!("pub fn {name}(");
    match norm.find(&needle) {
        Some(idx) => {
            let tail = &norm[idx..];
            let head_end = tail.find('{').unwrap_or(tail.len());
            let head = &tail[..head_end];
            must_contain.iter().all(|t| head.contains(t))
        }
        None => false,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the controller-bearing constructor
//   `pub fn with_scroll(controller: ScrollController) -> Self`
// lands on `impl EventLogPane` in event_log.rs. This is the seam that gives the
// pane the SHARED `ScrollController` it derives `at_newest_edge` from (offset.y
// == 0 ⇒ at newest edge, newest-first), so the follow-tail re-pin / +row_height
// policy can key off the real offset Signal.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn event_log_pane_declares_with_scroll_controller_constructor() {
    let norm = event_log_src_normalized();

    // Precondition: the pane type still exists (so this pins a *new seam on an
    // existing pane*, not a wholesale-missing widget).
    assert!(
        norm.contains("struct EventLogPane"),
        "precondition: event_log.rs should still declare `EventLogPane`."
    );

    // Accept the bare-type OR fully-qualified controller param spelling (the
    // maker may `use openapp_widgets::ScrollController;` or qualify it) AND any
    // param-list wrapping / trailing comma: the signature HEAD must mention a
    // `ScrollController` param and return `-> Self`.
    let declares_with_scroll =
        declares_pub_fn_with(&norm, "with_scroll", &["ScrollController", "-> Self"]);
    assert!(
        declares_with_scroll,
        "phase6.5-devtools-scroll p6-5-02: EventLogPane must declare the \
         controller-bearing follow-tail constructor \
         `pub fn with_scroll(controller: ScrollController) -> Self` on \
         `impl EventLogPane` (the seam that shares the ScrollController the pane \
         derives `at_newest_edge` from — newest-first ⇒ newest edge is offset.y \
         == 0). It is absent in live (comment-stripped) code: at HEAD \
         `EventLogPane` is a unit struct with no controller and no follow-tail \
         state. (AP#18: renaming/removing this constructor must re-RED this \
         guard; the follow-tail BEHAVIOR is re-pinned by the B3 cross-cut gate \
         p4_26n_b_red_cross_cut_scrollarea.rs.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the incremental adapter-push entrypoint
//   `pub fn push_row(&mut self, row: String)`
// lands on `impl EventLogPane`. This is the seam the trace stream's `on_trace`
// drives so each NEW matching record pushes ONE row into the per-pane VecModel
// adapter WITHOUT re-scanning the ring — and it is WHERE the follow-tail policy
// (re-pin at edge / +row_height when scrolled away) runs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn event_log_pane_declares_push_row_adapter_entrypoint() {
    let norm = event_log_src_normalized();

    assert!(
        norm.contains("struct EventLogPane"),
        "precondition: event_log.rs should still declare `EventLogPane`."
    );

    // The push entrypoint takes `&mut self` and a `String` row payload; tolerate
    // param wrapping (the head must mention both `&mut self` and `String`).
    let declares_push_row = declares_pub_fn_with(&norm, "push_row", &["&mut self", "String"]);
    assert!(
        declares_push_row,
        "phase6.5-devtools-scroll p6-5-02: EventLogPane must declare the \
         incremental adapter-push entrypoint \
         `pub fn push_row(&mut self, row: String)` on `impl EventLogPane` (one \
         new formatted row → one VecModel::push; the seam `on_trace` drives so \
         each NEW matching record pushes one row WITHOUT re-scanning the ring, \
         and the site WHERE the follow-tail policy runs — scroll_to_top() re-pin \
         when at the newest edge, offset += row_height prepend-preservation when \
         scrolled away). It is absent in live (comment-stripped) code: at HEAD \
         `EventLogPane` has no adapter and no push entrypoint. (AP#18: \
         renaming/removing this entrypoint must re-RED this guard.)"
    );
}
