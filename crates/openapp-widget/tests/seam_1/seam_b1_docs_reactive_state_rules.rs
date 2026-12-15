//! Documentation checks for branch-owned versus retained state.
//! Behavioral coverage lives in the dynamic state and keyed-list suites.
//! These checks keep the public explanations consistent with those contracts.

#![forbid(unsafe_code)]

/// The raw text of `crates/openapp-widget/src/reactive.rs`.
///
/// Read at RUNTIME (not `include_str!`) so the witness reports a readable
/// failure rather than failing to compile if the module is ever moved.
fn reactive_src() -> String {
    let abs = format!("{}/src/reactive.rs", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&abs).unwrap_or_else(|e| {
        panic!("crates/openapp-widget/src/reactive.rs must be readable ({abs}): {e}")
    })
}

/// Collapse every ASCII-whitespace run to a single space so needle matching is
/// robust to rustdoc line-wrapping.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extract the `///` rustdoc block that immediately precedes the source line
/// starting with `anchor`, as one whitespace-normalized string.
///
/// The one lexer's `doc_before`: walks UP from the anchor line over the
/// attribute / plain-`//` comment / blank lines that may sit between a doc
/// block and its item, collects the item's `///` lines and STOPS at the first
/// code. That containment is the band-aid-immune part: a needle placed in a
/// plain comment, in another item's docs, or anywhere else in the file is not
/// in the returned block.
///
/// Returns `None` if the anchor is absent (so the caller can fail with a clear
/// message instead of panicking during setup — right-reason RED discipline).
fn rustdoc_block_before(src: &str, anchor: &str) -> Option<String> {
    // The doc block rustdoc attaches to the first line that starts with
    // `anchor`, read through the one lexer (`xtask::walk`): attributes, blank
    // lines and plain comments between the block and the item are passed over.
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let mut at = 0;
    let line_at = lexed
        .without_comments()
        .split_inclusive('\n')
        .find_map(|line| {
            let start = at;
            at += line.len();
            line.trim_start().starts_with(anchor).then_some(start)
        })?;
    let block = lexed.doc_before(line_at);
    if block.is_empty() {
        return None;
    }
    let body: String = block
        .iter()
        .map(|c| c.text.strip_prefix(' ').unwrap_or(c.text))
        .collect::<Vec<_>>()
        .join("\n");
    Some(normalize_ws(&body))
}

/// The whitespace-normalized rustdoc block of `pub fn for_each`.
fn for_each_doc() -> String {
    let src = reactive_src();
    rustdoc_block_before(&src, "pub fn for_each<T, I, K, W>(").unwrap_or_else(|| {
        panic!(
            "reactive.rs must declare `pub fn for_each<T, I, K, W>(` carrying a `///` rustdoc \
             block immediately above it — the block this witness pins"
        )
    })
}

/// The whitespace-normalized rustdoc block of `pub fn dynamic`.
fn dynamic_doc() -> String {
    let src = reactive_src();
    rustdoc_block_before(&src, "pub fn dynamic<K, S, W>(").unwrap_or_else(|| {
        panic!(
            "reactive.rs must declare `pub fn dynamic<K, S, W>(` carrying a `///` rustdoc block \
             immediately above it — the block this witness pins"
        )
    })
}

/// Assert `needle` is present in `doc`, naming what the claim is FOR on failure.
fn assert_doc_claim(doc: &str, needle: &str, what: &str, item: &str) {
    assert!(
        doc.contains(needle),
        "the `{item}` rustdoc must state {what}.\n  MISSING needle: {needle:?}\n\
         The documented state rules are load-bearing: a rule stronger than the truth is \
         itself a footgun (developers who find it false stop trusting it). Restore the \
         claim in the `{item}` rustdoc — do NOT weaken this assertion."
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// `for_each` — the sanctioned per-row mint (PRESERVE-by-key)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn for_each_doc_has_a_per_row_state_section() {
    let doc = for_each_doc();
    assert_doc_claim(
        &doc,
        "# Per-row state — minting inside `view` is SANCTIONED",
        "the per-row-state section that makes the sanctioned idiom findable",
        "for_each",
    );
}

#[test]
fn for_each_doc_states_view_is_never_rerun_for_a_surviving_row() {
    let doc = for_each_doc();
    // The MECHANISM — the whole sanction rests on it (`ForEach::rebuild` step 2
    // drops a surviving key's builder thunk unused).
    assert_doc_claim(
        &doc,
        "`view` is never re-run for a surviving row",
        "that PRESERVE-by-key never re-runs `view` for a surviving row",
        "for_each",
    );
    assert_doc_claim(
        &doc,
        "minted ONCE PER KEY, not once per rebuild",
        "that a per-row mint happens once per KEY rather than once per rebuild",
        "for_each",
    );
}

#[test]
fn for_each_doc_states_what_survives_alongside_the_row_state() {
    let doc = for_each_doc();
    // The row's scope + transient widget state survive too — otherwise "the
    // signal persists" would be an isolated and unusable fact.
    assert_doc_claim(
        &doc,
        "its child [`SignalScope`]",
        "that the surviving row keeps its child `SignalScope`",
        "for_each",
    );
    assert_doc_claim(
        &doc,
        "transient widget state",
        "that the surviving row keeps its transient widget state",
        "for_each",
    );
}

#[test]
fn for_each_doc_states_reclaim_is_handle_owned_and_needs_no_bookkeeping() {
    let doc = for_each_doc();
    assert_doc_claim(
        &doc,
        "Reclaim needs no bookkeeping",
        "that reclaim on key removal is handle-owned (no caller-side teardown)",
        "for_each",
    );
}

#[test]
fn for_each_doc_carries_the_key_reentry_caveat() {
    let doc = for_each_doc();
    // THE caveat. Without it the sanction over-promises: per-row state rides the
    // KEY's residency, not the item's lifetime.
    assert_doc_claim(
        &doc,
        "key EXIT then RE-ENTRY is a fresh row",
        "the one caveat — a filtered-out-and-back row is a FRESH row, state resets",
        "for_each",
    );
    assert_doc_claim(
        &doc,
        "belongs on the ITEM's data",
        "that state which must survive absence belongs on the item's data",
        "for_each",
    );
}

#[test]
fn for_each_doc_carries_the_eager_read_corollary() {
    let doc = for_each_doc();
    // The other side of "never re-run": a value read eagerly out of `&T` in
    // `view` is pinned at first build and a payload change never reaches it.
    assert_doc_claim(
        &doc,
        "frozen at build time",
        "the corollary that a value read eagerly out of `&T` in `view` is frozen at build time",
        "for_each",
    );
}

#[test]
fn for_each_doc_contrasts_with_dynamics_reset_default() {
    let doc = for_each_doc();
    assert_doc_claim(
        &doc,
        "the exact OPPOSITE of [`dynamic`]",
        "that this default is the OPPOSITE of `dynamic`'s reset-on-key-change",
        "for_each",
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// `dynamic` — the guardrail still points at the fix, and now scopes itself
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn dynamic_doc_distinguishes_retained_state_from_branch_state() {
    let doc = dynamic_doc();
    for claim in [
        "It survives key changes and is released with the node",
        "Signals created inside `build` belong to that branch and reset",
        "returning to an earlier key builds a new branch using the retained state",
        "unlike [`for_each`]",
    ] {
        assert_doc_claim(
            &doc,
            claim,
            "the explicit state-retention contract",
            "dynamic",
        );
    }
}

#[test]
fn dynamic_doc_keeps_the_remint_guardrail_scoped_away_from_for_each() {
    let doc = dynamic_doc();
    for (claim, what) in [
        (
            "# ⚠️ State minted INSIDE `build` is RE-MINTED (silently reset) every rebuild",
            "the re-mint guardrail at the footgun site",
        ),
        (
            "It is a `dynamic` rule, NOT a global one",
            "that the guardrail is `dynamic`-specific",
        ),
        (
            "`for_each` is PRESERVE-by-key and never re-runs `view` for a surviving row",
            "the `for_each` contrast, so the two rustdocs cannot contradict each other",
        ),
        (
            "pass it as `state`",
            "the pointer to the retained-state argument as the fix",
        ),
    ] {
        assert_doc_claim(&doc, claim, what, "dynamic");
    }
}

#[test]
fn dynamic_doc_carries_the_measured_seeding_freshness_boundary() {
    let doc = dynamic_doc();
    for (claim, what) in [
        (
            "# Seeding per key change — the sanctioned idiom",
            "the seeding section",
        ),
        (
            "## ⚠️ The freshness boundary: DIRECT reads are fresh, the GRAPH lags inside the rebuild",
            "the freshness boundary heading",
        ),
        (
            "| seeded `Signal` read directly | `50` ✅ fresh | `50` ✅ fresh | `50` |",
            "the direct-read row of the measured table",
        ),
        (
            "| node-lifetime `derived` over the seeded signal | `0` ⚠️ STALE | `0` ⚠️ STALE, then `100` before paint | `100` |",
            "the node-lifetime derived row of the measured table",
        ),
        (
            "| `derived` minted INSIDE `build` | `100` ✅ fresh | `100` ✅ fresh | `100` |",
            "the build-minted derived row of the measured table",
        ),
        (
            "`crates/openapp-widget/tests/behav_1/behav_b1_dynamic_with_state.rs` (arms 3 and 3b)",
            "the arms that measure the seeding contract and the table",
        ),
    ] {
        assert_doc_claim(&doc, claim, what, "dynamic");
    }
}

#[test]
fn dynamic_doc_warns_about_the_self_edge_rebuild_loop() {
    let doc = dynamic_doc();
    for (claim, what) in [
        (
            "seeding a signal that `source` itself READS",
            "the self-edge shape to avoid",
        ),
        (
            "builds for the key sequence `[0, 1, 2, 3]` before halting",
            "the measured cascade",
        ),
        (
            "Measured, not merely reasoned: arm 5",
            "the arm that measures it",
        ),
        (
            "Keep the keying signal and the seeded state disjoint.",
            "the rule that follows",
        ),
    ] {
        assert_doc_claim(&doc, claim, what, "dynamic");
    }
}

#[test]
fn dynamic_doc_has_a_lifetime_section() {
    let doc = dynamic_doc();
    for (claim, what) in [
        ("# Lifetime", "the lifetime section"),
        (
            "`state` drops when the node's build closure drops",
            "when retained state is released",
        ),
        (
            "moving state in does not leak it",
            "that retained state is reclaimed (arm 4)",
        ),
    ] {
        assert_doc_claim(&doc, claim, what, "dynamic");
    }
}

#[test]
fn for_each_doc_names_every_child_scope_node_once() {
    let doc = for_each_doc();
    assert_doc_claim(
        &doc,
        "per-build child scope: [`dynamic`], `crossfade`, `show`, `suspend`.",
        "the list of reactive nodes that build under a per-build child scope",
        "for_each",
    );
    assert!(
        !doc.contains("[`dynamic`], [`dynamic`]"),
        "the `for_each` rustdoc repeats [`dynamic`] in the child-scope node list — a botched \
         rename replacement; name each node once"
    );
}
