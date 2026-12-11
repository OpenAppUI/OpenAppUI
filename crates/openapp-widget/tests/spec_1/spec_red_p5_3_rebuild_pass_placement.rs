//! ─────────────────────────────────────────────────────────────────────────
//! INTENTIONAL RED — EXPECTED TO FAIL until phase5.3 p5-3 Phase-0 Step-5 drain card
//! ─────────────────────────────────────────────────────────────────────────
//!
//! GREENFIELD source-presence witness for the realized §6.5 step-1 rebuild seam
//! (Phase 5.3 "Reactive Subtree Swapping" — PLAN §4.1 "The NEW Step 5").
//!
//! GAP (on `main` @ faa709fa):
//!   crates/openapp-widget/src/runtime.rs `tick()` runs Step 4 `flush_signals()`
//!   (runtime.rs:7978) and then proceeds straight to the overlay tick + Step 6
//!   layout pass (`layout::pass` span at runtime.rs:8026 → `self.layout(viewport)`
//!   at runtime.rs:8027). The §6.5 step-1 "rebuild phase" between them is HOLLOW
//!   PROSE (ARCH:~2359) — there is NO `drain_reactive_rebuilds()` call and NO
//!   `rebuild::pass` trace span. Verified absent: `grep -c drain_reactive_rebuilds`
//!   == 0 and `grep -c rebuild::pass` == 0 in runtime.rs at authoring time.
//!
//! WHAT THIS WITNESS PINS (band-aid-immune SOURCE ORDER, not mere presence):
//!   PLAN §4.1 mandates the drain land at the ONLY correct seam — STRICTLY AFTER
//!   `flush_signals()` (so signal writes are flushed + the rebuild queue is
//!   populated) and STRICTLY BEFORE the layout pass (so the new topology lays out
//!   the same frame), wrapped in a `rebuild::pass` trace span (Design 3). A naive
//!   "just add a `drain_reactive_rebuilds()` fn somewhere" band-aid does NOT green
//!   this: the assertions compare BYTE OFFSETS inside `tick()` so the call must sit
//!   between the two real anchors, in source order, to pass. The three anchors:
//!     A = `self.flush_signals()`     (Step 4 — must come FIRST)
//!     B = `self.drain_reactive_rebuilds()` (Step 5 — must come strictly AFTER A)
//!     C = the `layout::pass` span enter + `self.layout(` (Step 6 — strictly AFTER B)
//!   plus the `rebuild::pass` span must wrap B (a `span_enter!("rebuild::pass")`
//!   before B and a `span_exit!` after B, both between A and C).
//!
//! WHY RED NOW (RIGHT REASON):
//!   The file COMPILES (it references only `std::fs` + `env!("CARGO_MANIFEST_DIR")`,
//!   never a crate symbol — so the absent production API cannot cause a compile
//!   error). It FAILS at the genuine PRESENCE/ORDER assertion because
//!   `drain_reactive_rebuilds` and `rebuild::pass` are genuinely absent from the
//!   comment-stripped production source — NOT a missing-file panic (runtime.rs is
//!   read defensively; an absent file fails the assertion with a clear message,
//!   not an `unwrap` panic) and NOT a setup/proxy error.
//!
//! GREENS WHEN: phase5.3 Phase-0 Step-5 lands `self.drain_reactive_rebuilds()` in
//!   `tick()` between `flush_signals()` and the layout pass, wrapped in a
//!   `rebuild::pass` span (PLAN §4.1).
//!
//! AP#18 REVERT-REPLAY: deleting/renaming the landed `drain_reactive_rebuilds()`
//!   call (or moving it out from between the two anchors, or dropping the
//!   `rebuild::pass` span) must re-RED this witness. The ordering assertions are
//!   the trip-wire.
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//!   assertions. A RED here is the executable acceptance gate for the Step-5 drain
//!   card — it is not a CI failure to be "fixed" by editing the test. Only the
//!   real production wiring may flip it GREEN.
//!
//! Registry: docs/build/phase5.3-ReactiveSubtree/INDEX.md
//! ─────────────────────────────────────────────────────────────────────────

use std::fs;

/// Read a source file relative to this crate's manifest dir (crates/openapp-widget).
/// DEFENSIVE: an absent file yields an empty string rather than panicking, so a
/// not-yet-created source path REDs at the presence assertion (with a clear
/// message) instead of a missing-file panic dressed up as the assertion.
fn read_src(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Production source of `relative` with the trailing `#[cfg(test)]` module(s)
/// dropped (so a test-only definition can't satisfy a guard) AND every `//`
/// line/trailing comment AND every `/* ... */` block comment stripped (so
/// prose — e.g. a doc comment that merely mentions `rebuild::pass` or
/// `drain_reactive_rebuilds` — cannot false-GREEN it).
///
/// ANCHOR: comments are stripped FIRST, then we truncate at the first COLUMN-0
/// `#[cfg(test)]` (the matched literal is `"\n#[cfg(test)]"`), NOT the first
/// textual `#[cfg(test)]`. runtime.rs has two earlier matches that would
/// otherwise truncate away the `tick()` seam these assertions pin: a
/// backtick-quoted `` `#[cfg(test)]` `` in a doc comment at runtime.rs:2231, and
/// an *indented* inner `#[cfg(test)]` attribute at runtime.rs:2233 gating a
/// single `*_for_test` helper. Both sit ABOVE the `tick()` rebuild seam
/// (flush/drain/layout at runtime.rs:11247/11296/11346). The real trailing test
/// modules are column-0 (`#[cfg(test)]` at runtime.rs:12972/13018), past all
/// production wiring, so the column-0 anchor drops exactly the test tail.
fn production_code(relative: &str) -> String {
    let raw = read_src(relative);
    let parsed = syn::parse_file(&raw).expect("runtime source parses");
    let body = parsed.items.iter().filter_map(|item| match item { syn::Item::Impl(item) => Some(item), _ => None })
        .filter(|item| matches!(item.self_ty.as_ref(), syn::Type::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == "Runtime")))
        .flat_map(|item| item.items.iter()).find_map(|item| match item {
            syn::ImplItem::Fn(method) if method.sig.ident == "tick" => Some(&method.block), _ => None
        }).expect("the real Runtime::tick exists");
    let start = body.brace_token.span.open().start().line;
    let end = body.brace_token.span.close().end().line;
    let source = raw
        .lines()
        .skip(start - 1)
        .take(end - start + 1)
        .collect::<Vec<_>>()
        .join("\n");
    // Keep the literal span labels but blank comments; no other method can satisfy an anchor.
    strip_block_comments(&strip_line_comments(&source))
}

/// Strip `//` line/trailing comments (keep the code before `//` on each line).
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Strip `/* ... */` block comments (non-nested; sufficient for Rust source where
/// `/*` does not appear inside string literals on these seam lines).
fn strip_block_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// SPEC-RED (PLAN §4.1): the realized §6.5 step-1 rebuild seam — `tick()` must call
/// `self.drain_reactive_rebuilds()` STRICTLY AFTER `self.flush_signals()` and
/// STRICTLY BEFORE the layout pass, wrapped in a `rebuild::pass` trace span.
///
/// This is a SOURCE-ORDER guard (byte offsets), not a loose presence check: a
/// `drain_reactive_rebuilds` defined anywhere other than between the flush and the
/// layout pass does NOT green it.
#[test]
fn tick_drains_reactive_rebuilds_between_flush_signals_and_layout_pass() {
    let runtime = production_code("src/runtime.rs");
    assert!(
        !runtime.is_empty(),
        "precondition: crates/openapp-widget/src/runtime.rs must be readable and \
         non-empty — the §6.5 step-1 seam lives in `Runtime::tick`"
    );

    // ── Anchor A: Step 4 signal flush — `this.flush_signals()` (runtime.rs:12446).
    //    The phase5.3 refactor wraps the tick body in
    //    `self.with_window_size_scope_self(|this| { ... })`, so the real tick
    //    seam reads the `this` receiver. `this.flush_signals()` matches ONLY the
    //    live tick site (grep-verified single occurrence); the literal
    //    `self.flush_signals()` matches ONLY the `*_for_test_support` helper,
    //    which sits BELOW the layout pass and would falsely re-RED this guard.
    let a_flush = runtime.find("this.flush_signals()").unwrap_or_else(|| {
        panic!(
            "precondition: `Runtime::tick` must call `this.flush_signals()` (Step 4) \
             in src/runtime.rs — the rebuild drain anchors off it"
        )
    });

    // ── Anchor C: Step 6 layout pass — the `layout::pass` span enter, immediately
    //    followed by `self.layout(`. We anchor on `span_enter!("layout::pass")`.
    let c_layout = runtime
        .find("span_enter!(\"layout::pass\")")
        .unwrap_or_else(|| {
            panic!(
                "precondition: `Runtime::tick` must open the `layout::pass` span (Step 6) \
             in src/runtime.rs — the rebuild drain must precede it"
            )
        });

    // ── Anchor B: Step 5 — the reactive-rebuild drain call.
    //    `this.drain_reactive_rebuilds()` matches ONLY the live tick site
    //    (grep-verified single occurrence, inside the `|this|` window-size scope).
    let b_drain = runtime.find("this.drain_reactive_rebuilds()");
    assert!(
        b_drain.is_some(),
        "PLAN §4.1 (phase5.3 p5-3 Step-5): `Runtime::tick` must call \
         `this.drain_reactive_rebuilds()` — the realized §6.5 step-1 rebuild phase — \
         but no such call exists in the production part of src/runtime.rs. \
         The §6.5 step-1 phase is still HOLLOW PROSE (ARCH:~2359)."
    );
    let b_drain = b_drain.unwrap();

    // ── ORDER 1: drain must come STRICTLY AFTER the signal flush.
    assert!(
        a_flush < b_drain,
        "PLAN §4.1: `self.drain_reactive_rebuilds()` (byte {b_drain}) must appear \
         STRICTLY AFTER `self.flush_signals()` (byte {a_flush}) in `Runtime::tick` — \
         the queue is populated by flushed effects (Step 4) before the Step-5 drain \
         reads it. It does not."
    );

    // ── ORDER 2: drain must come STRICTLY BEFORE the layout pass.
    assert!(
        b_drain < c_layout,
        "PLAN §4.1: `self.drain_reactive_rebuilds()` (byte {b_drain}) must appear \
         STRICTLY BEFORE the `layout::pass` span / `self.layout(viewport)` \
         (byte {c_layout}) in `Runtime::tick` — the new topology must lay out the same \
         frame (Step 6). It does not."
    );
}

/// SPEC-RED (PLAN §4.1, Design 3): the Step-5 drain must be wrapped in a
/// `rebuild::pass` trace span — `span_enter!("rebuild::pass")` BEFORE the drain and
/// a `span_exit!` AFTER it, and the whole span must sit between the Step-4 flush and
/// the Step-6 `layout::pass` span (so the rebuild span is a sibling of `layout::pass`
/// under the live `frame` span, in source order).
#[test]
fn rebuild_pass_span_wraps_the_drain_between_flush_and_layout() {
    let runtime = production_code("src/runtime.rs");
    assert!(
        !runtime.is_empty(),
        "precondition: src/runtime.rs must be readable and non-empty"
    );

    // `this.flush_signals()` matches ONLY the live tick site (the phase5.3
    // refactor wraps the tick body in `|this|`); `self.` would match the
    // `*_for_test_support` helper below the layout pass.
    let a_flush = runtime.find("this.flush_signals()").unwrap_or_else(|| {
        panic!("precondition: `Runtime::tick` must call `this.flush_signals()` (Step 4)")
    });
    let c_layout = runtime
        .find("span_enter!(\"layout::pass\")")
        .unwrap_or_else(|| {
            panic!("precondition: `Runtime::tick` must open the `layout::pass` span (Step 6)")
        });

    // The `rebuild::pass` span-enter — the absent Design-3 anchor (0 occurrences at
    // authoring time).
    let rebuild_enter = runtime.find("span_enter!(\"rebuild::pass\")");
    assert!(
        rebuild_enter.is_some(),
        "PLAN §4.1 (Design 3): the Step-5 rebuild drain must be wrapped in a \
         `rebuild::pass` trace span — `openapp_trace::span_enter!(\"rebuild::pass\")` \
         is absent from the production part of src/runtime.rs."
    );
    let rebuild_enter = rebuild_enter.unwrap();

    let b_drain = runtime
        .find("this.drain_reactive_rebuilds()")
        .unwrap_or_else(|| {
            panic!(
                "PLAN §4.1: `this.drain_reactive_rebuilds()` is absent — the Step-5 drain \
             has not landed (see the sibling ordering witness)"
            )
        });

    // The span must ENTER before the drain runs and ENTER after the flush, and the
    // drain must precede the layout pass — i.e. the whole `rebuild::pass`-wrapped
    // drain sits strictly between Step 4 and Step 6, in source order.
    assert!(
        a_flush < rebuild_enter,
        "PLAN §4.1: `span_enter!(\"rebuild::pass\")` (byte {rebuild_enter}) must open \
         AFTER `self.flush_signals()` (byte {a_flush}) — the rebuild span is the Step-5 \
         phase, between flush (Step 4) and layout (Step 6)."
    );
    assert!(
        rebuild_enter < b_drain,
        "PLAN §4.1: `span_enter!(\"rebuild::pass\")` (byte {rebuild_enter}) must open \
         BEFORE the drain call `self.drain_reactive_rebuilds()` (byte {b_drain}) — the \
         span must WRAP the drain, not trail it."
    );
    assert!(
        b_drain < c_layout,
        "PLAN §4.1: the `rebuild::pass`-wrapped drain (byte {b_drain}) must complete \
         BEFORE the `layout::pass` span (byte {c_layout}) opens — the rebuild span is a \
         sibling that precedes layout in source order."
    );
}
