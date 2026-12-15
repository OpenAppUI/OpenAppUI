//! ANTI-REGRESSION GUARD — the two-gate single-source contract (CHARACTERIZATION / GREEN at HEAD).
//!
//! ## What this pins
//!
//! The partial-repaint feature has TWO production gate sites that MUST agree on
//! the same boolean every frame, or the on-screen window renders BLACK:
//!
//!   * the PAINTER gate — `SkiaPainter::begin_frame_into` suppresses the
//!     whole-canvas clear when partial repaint is engaged
//!     (`crates/openapp-paint/src/skia/painter.rs`, ~L898), and
//!   * the RUNTIME gate — `Runtime::paint` decides whole-tree-paint-vs-partial-
//!     clip + the deferred per-damage-clip clear
//!     (`crates/openapp-widget/src/runtime.rs`, ~L6057).
//!
//! Both MUST derive their engagement decision from the ONE source of truth,
//! `openapp_paint::partial_repaint_engaged()` (`crates/openapp-paint/src/damage.rs`
//! L84-88, env-read only), with NO extra boolean veto ANDed/ORed into that read.
//! If the two ever disagree — e.g. the runtime takes the whole-tree paint path
//! while the painter takes the partial path — the persistent Skia surface is
//! never fully cleared and the off-damage region presents as opaque black
//! (`blit::surface_to_u32_slice` drops alpha, so a never-written transparent-
//! black (0,0,0,0) surface pixel becomes the u32 `0x000000` = opaque black under
//! softbuffer's XRGB present). Opaque widget fills + debug-overlay outlines paint
//! real pixels and survive; the background and antialiased text go black.
//!
//! ## The exact regression this nets (the `7c1fff5b` devtools-veto family)
//!
//! Commit `7c1fff5b` ("fix(devtools): revert one-sided partial-repaint veto
//! (black-frame bug)") reverted EXACTLY this shape at the runtime site:
//!
//! ```ignore
//! // BUGGY (one-sided veto — net by this guard):
//! let partial_repaint_engaged =
//!     openapp_paint::partial_repaint_engaged() && !layout_bounds_overlay_enabled();
//! // CORRECT (single source, no veto — at HEAD):
//! let partial_repaint_engaged = openapp_paint::partial_repaint_engaged();
//! ```
//!
//! The Cmd+Shift+B bounds overlay's `&& !layout_bounds_overlay_enabled()` veto
//! flipped the RUNTIME side only; the painter read the env independently and took
//! the partial path → the canvas was never fully cleared → black frame. The
//! offscreen dump masked it because the dump path set `PARTIAL_REPAINT=0` so BOTH
//! sides agreed. Note the veto sat on a CONTINUATION LINE — so this guard parses
//! the whole `let ... = ...;` STATEMENT (joining continuation lines), not a single
//! physical line, and would have caught that two-line form.
//!
//! ## RED/GREEN at HEAD
//!
//! GREEN at HEAD (`4a0dcb2a`). This is a CHARACTERIZATION / anti-regression net,
//! NOT the current-bug witness. The on-screen black reproduced by the user is
//! caused by the surface-never-fully-cleared + alpha-drop-at-present mechanism
//! (pinned by the surface/present-contract tests), and at THIS HEAD the two gates
//! already agree (the disagreement was already reverted in `7c1fff5b`). This guard
//! exists so that re-introducing ANY one-sided veto term into either gate read —
//! the disagreement CLASS that produced the black frame — turns it RED.
//!
//! ## Why source-presence (not behavioral)?
//!
//! The two gates are wired into `begin_frame_into` / `Runtime::paint` which need a
//! live `WindowPainterState` + arena + a present closure to exercise behaviorally;
//! a behavioral test would only observe AGREEMENT for the env value it set, never
//! the *structural* possibility that one site grew an independent veto term. The
//! defect is a SOURCE-STRUCTURE divergence (one site ANDs a term the other does
//! not), so the band-aid-immune witness is a source-structure assertion. Fully
//! headless; reads the two owning source files via `CARGO_MANIFEST_DIR`.

use std::fs;
use std::path::PathBuf;

/// The canonical single-source read, as it appears in THIS crate (`openapp-paint`).
const SELF_READ: &str = "crate::damage::partial_repaint_engaged()";
/// The canonical single-source read, as it appears in a DOWNSTREAM crate
/// (`openapp-widget` imports it as `openapp_paint::partial_repaint_engaged`).
const CROSS_CRATE_READ: &str = "openapp_paint::partial_repaint_engaged()";

/// Absolute path to the PAINTER gate source (this crate).
fn painter_src_path() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("src/skia/painter.rs");
    p
}

/// Absolute path to the RUNTIME gate source (sibling `openapp-widget` crate).
fn runtime_src_path() -> PathBuf {
    // CARGO_MANIFEST_DIR == <workspace>/crates/openapp-paint
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("../openapp-widget/src/runtime.rs");
    p
}

fn read(path: &PathBuf) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Strip `//`-line-comments from a single source line, respecting that `//`
/// inside a string/char literal is NOT a comment. Conservative: tracks `"` and
/// `'` literal state with backslash escaping. Block comments (`/* */`) are not
/// used on the gate lines and would only ever make us strip MORE (never hide a
/// veto), so they are not modeled. The point is to remove documentation prose so
/// a `&&` *mentioned in a comment* cannot false-trip the guard — while a real
/// `&&` in CODE is preserved and caught.
fn strip_line_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut in_char = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        match c {
            '\\' if in_str || in_char => escaped = true,
            '"' if !in_char => in_str = !in_str,
            '\'' if !in_str => in_char = !in_char,
            '/' if !in_str && !in_char && i + 1 < bytes.len() && bytes[i + 1] as char == '/' => {
                return line[..i].to_string();
            }
            _ => {}
        }
        i += 1;
    }
    line.to_string()
}

/// Find the single `let ... = <read> ... ;` STATEMENT that derives the partial-
/// repaint engagement from `read`, returning the COMMENT-STRIPPED text of the
/// full statement (continuation lines joined with a single space). Panics with a
/// diagnostic if the binding is missing or appears more than once (a future
/// refactor that splits/duplicates the read should be a visible failure, not a
/// silent pass). `read` is e.g. `crate::damage::partial_repaint_engaged()`.
fn engagement_binding_statement(src: &str, read: &str, file_label: &str) -> String {
    let stripped: Vec<String> = src.lines().map(strip_line_comment).collect();

    // Candidate START lines: a `let` binding whose RHS begins the canonical read.
    // We require BOTH `let` and the read on the starting line so we anchor on the
    // engagement binding specifically (not, e.g., the `Some(set) if
    // partial_repaint_engaged && ...` MATCH-GUARD on runtime.rs:6059, which
    // legitimately ANDs damage-set STATE — that line has no `let` and no `()`
    // call, it reads the already-bound local).
    let mut starts: Vec<usize> = Vec::new();
    for (i, l) in stripped.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("let ") && l.contains(read) {
            starts.push(i);
        }
    }

    assert_eq!(
        starts.len(),
        1,
        "expected EXACTLY ONE `let` binding deriving partial-repaint engagement from \
         `{read}` in {file_label}, found {}. The two-gate single-source contract \
         (architectural_debt Entry 19) requires each gate to read the engagement \
         ONCE from `openapp_paint::partial_repaint_engaged()`. A 0-count means the \
         site moved/renamed (re-point this guard); a >1 count means the read was \
         duplicated (re-converge it).",
        starts.len(),
    );

    // Collect the statement from the start line until the first line whose
    // stripped text contains the terminating `;`.
    let start = starts[0];
    let mut stmt = String::new();
    for l in &stripped[start..] {
        if !stmt.is_empty() {
            stmt.push(' ');
        }
        stmt.push_str(l.trim());
        if l.contains(';') {
            break;
        }
    }
    stmt
}

/// The RHS of the binding (everything after the first `=`, up to and including
/// the `;`). This is the expression we forbid boolean conjunction in.
fn binding_rhs(stmt: &str) -> &str {
    let eq = stmt
        .find('=')
        .unwrap_or_else(|| panic!("binding statement has no `=`: {stmt:?}"));
    stmt[eq + 1..].trim()
}

// ---------------------------------------------------------------------------
// The guards.
// ---------------------------------------------------------------------------

/// PAINTER gate: `begin_frame_into`'s clear-suppression decision must read the
/// single source with NO boolean veto term conjoined into it.
#[test]
fn painter_gate_reads_single_source_with_no_veto_term() {
    let src = read(&painter_src_path());
    let stmt = engagement_binding_statement(&src, SELF_READ, "openapp-paint/src/skia/painter.rs");
    let rhs = binding_rhs(&stmt);

    // The RHS must be EXACTLY the canonical read followed by the statement
    // terminator — no `&&`, no `||`, no `if`, no trailing predicate.
    assert!(
        !rhs.contains("&&") && !rhs.contains("||"),
        "PAINTER gate (painter.rs) reintroduced a boolean veto into the partial-repaint \
         read. The clear-suppression decision MUST be exactly \
         `{SELF_READ}` with no `&&`/`||` term — otherwise it can disagree with the \
         runtime gate, leaving the persistent surface never fully cleared (black frame, \
         the `7c1fff5b` devtools-veto class). Found RHS: {rhs:?}",
    );
    // Pin the canonical read is the SOLE expression (catches `= some_other_flag &
    // ...` rewrites that drop the canonical call entirely while sneaking a
    // different predicate in — the `contains` above already requires the read be
    // present, but assert the RHS does not also fold in a non-read predicate via
    // a single `&`/comparison).
    let rhs_no_term = rhs.trim_end_matches(';').trim();
    assert_eq!(
        rhs_no_term, SELF_READ,
        "PAINTER gate (painter.rs) RHS is not the bare single-source read. Expected \
         exactly `{SELF_READ}` (no extra term, no wrapper). Found: {rhs_no_term:?}. \
         If the read was legitimately renamed/re-pathed, update SELF_READ in this guard.",
    );
}

/// RUNTIME gate: `Runtime::paint`'s engagement binding must read the single
/// source with NO boolean veto term conjoined into it. This is the EXACT site
/// `7c1fff5b` repaired (`... () && !layout_bounds_overlay_enabled()`).
#[test]
fn runtime_gate_reads_single_source_with_no_veto_term() {
    let src = read(&runtime_src_path());
    let stmt =
        engagement_binding_statement(&src, CROSS_CRATE_READ, "openapp-widget/src/runtime.rs");
    let rhs = binding_rhs(&stmt);

    assert!(
        !rhs.contains("&&") && !rhs.contains("||"),
        "RUNTIME gate (runtime.rs) reintroduced a boolean veto into the partial-repaint \
         engagement binding — this is the EXACT `7c1fff5b` black-frame regression \
         (`{CROSS_CRATE_READ} && !<veto>()`). The binding MUST be the bare single-source \
         read so the runtime cannot take whole-tree paint while the painter takes the \
         partial path (which leaves the surface never fully cleared → opaque-black \
         off-damage region under the alpha-dropping present). Found RHS: {rhs:?}",
    );
    let rhs_no_term = rhs.trim_end_matches(';').trim();
    assert_eq!(
        rhs_no_term, CROSS_CRATE_READ,
        "RUNTIME gate (runtime.rs) engagement binding RHS is not the bare single-source \
         read. Expected exactly `{CROSS_CRATE_READ}` (no veto, no wrapper). Found: \
         {rhs_no_term:?}. If the read was legitimately renamed/re-pathed, update \
         CROSS_CRATE_READ in this guard.",
    );
}

/// Cross-check: both gates resolve to the SAME single-source symbol. This is the
/// invariant the whole feature rests on — if either site stops routing through
/// `partial_repaint_engaged()` (e.g. someone re-inlines `std::env::var(...)` at
/// one site), the "structurally impossible to diverge" property
/// (architectural_debt Entry 19) is broken even without an explicit `&&`.
#[test]
fn both_gates_route_through_the_one_partial_repaint_engaged_function() {
    let painter = read(&painter_src_path());
    let runtime = read(&runtime_src_path());

    // Neither gate site may read the env var directly (the single-source rule:
    // ONLY damage.rs::partial_repaint_engaged is allowed to touch the env).
    // We check the comment-stripped source so the env-var name appearing in a
    // doc-comment (it does, extensively) does not false-trip the assertion.
    for (label, src) in [
        ("openapp-paint/src/skia/painter.rs", &painter),
        ("openapp-widget/src/runtime.rs", &runtime),
    ] {
        let code: String = src
            .lines()
            .map(strip_line_comment)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !code.contains("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT"),
            "{label} reads the OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT env var directly in CODE. \
             The single source of truth (architectural_debt Entry 19) is \
             `openapp_paint::partial_repaint_engaged()` (damage.rs) — ONLY that function may \
             read the env. A direct read at a gate site re-opens the divergence the contract \
             forbids.",
        );
    }

    // And the canonical reads are present at their respective sites.
    assert!(
        painter.contains(SELF_READ),
        "openapp-paint/src/skia/painter.rs no longer calls `{SELF_READ}` — the painter gate \
         lost its single-source read.",
    );
    assert!(
        runtime.contains(CROSS_CRATE_READ),
        "openapp-widget/src/runtime.rs no longer calls `{CROSS_CRATE_READ}` — the runtime gate \
         lost its single-source read.",
    );
}
