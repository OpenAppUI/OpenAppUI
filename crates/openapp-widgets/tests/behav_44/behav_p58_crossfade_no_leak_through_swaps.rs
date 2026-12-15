//! INTENTIONAL RED — phase5.8-StyleCascade `crossfade`.
//!
//! ╔════════════════════════════════════════════════════════════════════╗
//! ║ EXPECTED TO FAIL until phase5.8-StyleCascade `crossfade`            ║
//! ╚════════════════════════════════════════════════════════════════════╝
//!
//! **Phase 5.8 — entry `crossfade` (NO-LEAK-THROUGH cross-fade swaps).**
//!
//! # What this pins (the band-aid-immune contract)
//!
//! Phase 5.8 specifies a NEW `CrossFade<K>` reactive node — a sibling of
//! `Dynamic<K>` in `crates/openapp-widget/src/reactive.rs` — that carries
//! TWO child subtrees alive *simultaneously* during a fade (outgoing
//! 1→0, incoming 0→1) and DEFERS teardown of the outgoing subtree until
//! the fade completes. The forecast acceptance is BEHAVIORAL: drive
//! N ≥ 100 key swaps through the `CrossFade` node, let each fade COMPLETE
//! (`advance_animations` past the fade duration so `is_animating()`
//! flips false) + drain between swaps, then assert that EVERY SA32
//! registry column has returned to the pre-swap baseline — the exact
//! `Columns` / `sample()` spy from
//! `crates/openapp-widget/tests/phase1_no_leak_through_dynamic.rs`:
//!
//!   - `arena.len()` · `widget_to_node_len_for_test()` ·
//!     `taffy_total_node_count_for_test()` ·
//!     `shadow_total_node_count_for_test()` — the four arena/layout
//!     registries (a leaked child widget / Taffy / shadow node moves
//!     these; the outgoing slot held alive during the fade leaks them if
//!     teardown is never deferred-then-issued).
//!   - `signal_count()` · `derived_count()` · **`effect_count()`** — the
//!     three reactive-CELL counts. `effect_count()` is **LOAD-BEARING**:
//!     an inert leaked effect cell is invisible to flush / EDGE-counting
//!     / widget-count witnesses — only this per-kind CELL count catches
//!     it. The outgoing subtree's own `SignalScope` drop on completion is
//!     what returns it to baseline.
//!   - the Q40 widget-subscription count on the node id (a leaked
//!     subscription edge moves it).
//!
//! # Why this is authored as a SOURCE-PRESENCE witness (NOT a runtime
//! behavioral driver) — the doctrine call, stated honestly.
//!
//! `CrossFade<K>` and its `crossfade` / `crossfade_from` builder facade
//! are an ABSENT-but-specified GREENFIELD API: a workspace grep for
//! `struct CrossFade` / `fn crossfade` over `crates/*/src` returns
//! NOTHING on `main` today. A behavioral RED that DRIVES the node — e.g.
//!
//! ```ignore
//! let node: CrossFade<u64> = crossfade_from(key, build_panel);
//! // ... N swaps, advance_animations, sample(&rt, node_id) ...
//! ```
//!
//! cannot COMPILE: there is no `CrossFade` type and no `crossfade_from`
//! fn to name, so `rustc` errors at name resolution. **A compile error
//! is NOT a right-reason RED** (`docs/build/WORKFLOW_PLANNING_GUIDE.md` —
//! "fails at the genuine downstream assertion, not a compile/setup/proxy
//! error"). The repo's established idiom for an absent-but-specified
//! reactive node is therefore a SOURCE-PRESENCE guard
//! (`crates/openapp-widget/tests/spec_red_p5_3_for_each_api.rs`,
//! `spec_red_p5_3_dynamic_api.rs`): read the owning crate source via
//! `std::fs::read_to_string`, STRIP comments first, and assert the FULL
//! spec'd surface + the load-bearing LEAK-IMMUNE MECHANISM is present in
//! live code. This file references NO crate symbols (only `std::fs` +
//! `concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget")`), so it COMPILES today and FAILS today at
//! the genuine presence assertion — NOT a compile error, NOT a
//! missing-file panic dressed as the assertion (the readers are
//! defensive: an absent file panics with a clear "module/symbol absent"
//! message, never an `unwrap` on `None`).
//!
//! **Band-aid immunity is what makes this behavioral-in-contract.** It is
//! NOT enough for an empty `struct CrossFade<K>;` stub to exist — that
//! would leak every column and the runtime no-leak suite (the EXECUTION-
//! phase acceptance, modelled on `phase1_no_leak_through_dynamic.rs`)
//! would fail. So this witness pins, in comment-stripped source, the
//! EXACT four constructs that make the SA32 columns return to baseline:
//!
//!   1. `struct CrossFade<K>` — the NEW node exists in `reactive.rs`.
//!   2. The dual-slot `children()` override returns BOTH the outgoing AND
//!      incoming ids while the fade is in flight (and ONLY incoming once
//!      complete) — `remove_widget_now` discovers descendants to tear
//!      down by walking `children()`
//!      (`crates/openapp-widget/src/runtime.rs:9015-9113`,
//!      `widget_ref.children(...)` at ~:9026), so keeping the outgoing id
//!      in `children()` until `queue_drop` is issued is what makes the
//!      deferred teardown reach every Taffy/AX/signal/shadow slot. This
//!      is the arena/taffy/shadow column lever.
//!   3. Per-subtree `SignalScope` — each child slot is minted under its
//!      OWN `SignalScope` (the `build_child` shape,
//!      `crates/openapp-widget/src/reactive.rs:369-375`) and the outgoing
//!      scope is DROPPED on completion (the `reactive.rs:550` idiom), so
//!      the outgoing build's signals + deriveds + (D1) effects are swept.
//!      This is the `effect_count()` load-bearing column lever.
//!   4. Completion poll + deferred teardown — `is_animating()` is polled
//!      each frame (no callback exists) and on flip the outgoing id is
//!      `queue_drop`'d (`crates/openapp-widget/src/paint.rs:340-344`),
//!      whose genuine teardown runs at next-tick top via the drain
//!      (`crates/openapp-widget/src/runtime.rs:8430-8433`). This is the
//!      DEFERRED-teardown observable: without it the outgoing slots never
//!      free and arena/taffy/shadow grow without bound.
//!
//! A `CrossFade` that re-implemented child lifecycle WITHOUT the
//! per-subtree scope drop, or that flipped atomically like `Dynamic`
//! (no coexistence window), or that never issued `queue_drop`, would fail
//! one of guards 2–4 here AND would fail the behavioral no-leak suite at
//! execution time — the two acceptance layers agree.
//!
//! # The gap (re-derived against HEAD `97a9d48d`)
//!
//! `crates/openapp-widget/src/reactive.rs` exists today and exposes
//! `Dynamic<K>` (`reactive.rs:282`) + `ForEach<K>` + the loadable/show/
//! suspend sugar — but NO `CrossFade`. `Dynamic::rebuild`
//! (`crates/openapp-widget/src/reactive.rs:480-565`) does an EAGER atomic
//! flip (step 3, `reactive.rs:503-504`: `std::mem::take` of `child_ids`
//! then install ONLY `new_id`) and immediately `remove_widget`s the
//! outgoing subtree (step 4, `reactive.rs:539-542`) the SAME frame the
//! key changes — there is NO coexistence window, so a plain `Dynamic`
//! cannot hold two subtrees alive across a fade. The `openapp-widget`
//! crate root (`crates/openapp-widget/src/lib.rs:365`) re-exports
//! `{dynamic, Dynamic}` and (`:373`) `{for_each, ForEach}`
//! but neither `crossfade` nor `CrossFade`. The umbrella prelude
//! (`crates/openapp/src/lib.rs` `pub mod prelude` at ~:1305) re-exports
//! `dynamic`/`for_each` but not the cross-fade
//! constructors. The node's mechanism primitives all already exist —
//! `Animated<f32>` (non-Clone, Drop-deregister,
//! `crates/openapp-widget/src/animation.rs:452-458` / `537-551`),
//! `animate_to` (`animation.rs:497`), `is_animating()` (`animation.rs`),
//! the reduce-motion gate (`animation.rs:498-501`,
//! `crates/openapp-widgets/src/disclosure_group.rs:368-381`), the
//! first-class-trait-read paint bracket precedent (`scroll_offset` at
//! `crates/openapp-widget/src/runtime.rs:9436-9466`), the `queue_drop`
//! drain (`runtime.rs:8430-8433`) — so the card WIRES, it does not invent
//! (INVESTIGATION.md §2.6 "no new mechanism is required").
//!
//! # Production mechanism it greens on
//!
//! The `crossfade` card adds `struct CrossFade<K>` to `reactive.rs`
//! (holding `incoming_id`/`outgoing_id` slots each under its own
//! `SignalScope`, a `prior_key` swap-detector, and two `RefCell<Option<
//! Animated<f32>>>` fade tracks), overrides `children()` to surface BOTH
//! ids during a fade, polls `is_animating()` to `queue_drop` the outgoing
//! id on completion, and adds the `crossfade` / `crossfade_from` builder
//! facade re-exported from the crate root + the umbrella prelude. Once
//! that lands, all four guards below flip GREEN, and the EXECUTION-phase
//! behavioral no-leak suite (the `Columns`/`sample` driver over N swaps,
//! modelled verbatim on `phase1_no_leak_through_dynamic.rs`) passes
//! because every column returns to baseline.
//!
//! # AP#18 revert-replay
//!
//! Once the wiring lands and these guards flip GREEN:
//!   - Revert the per-subtree `SignalScope` drop on completion → the
//!     outgoing build's effect cell leaks → `effect_count()` grows
//!     unbounded across the N swaps → the behavioral no-leak suite
//!     re-REDs (and Guard 3 here re-REDs: the scope-drop construct is
//!     gone from source).
//!   - Revert the deferred `remove_widget` / `queue_drop` on completion →
//!     arena/taffy/shadow grow → the behavioral no-leak suite re-REDs
//!     (and Guard 4 here re-REDs).
//!   - Revert the dual-slot `children()` override (flip atomically like
//!     `Dynamic`) → the outgoing slots are never discovered by
//!     `remove_widget_now`'s `children()` walk → they leak → re-RED
//!     (Guard 2 here re-REDs).
//! That falsifiability is the band-aid-immune part: each guard tracks a
//! load-bearing leak-immune construct, not a string the test happens to
//! match (comments are stripped before matching, so a doc-comment or
//! commented-out stub cannot false-GREEN any guard).
//!
//! ─────────────────────────────────────────────────────────────────────
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT comment it
//! out. DO NOT weaken or invert its assertions. It is a committed,
//! un-ignored AP#15 RED acceptance gate on `main` and is EXPECTED to fail
//! until the `crossfade` production wiring lands. Its RED status is the
//! entire mechanism (a falsifiable, executable acceptance gate tracking
//! the CrossFade leak-immune gap) — NOT a CI failure to be "fixed" by
//! editing the test. Flip it GREEN ONLY by landing that wiring. See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point".
//! ─────────────────────────────────────────────────────────────────────
//!
//! # Registry
//! `docs/build/phase5.8-StyleCascade/INDEX.md` (RED-test registry, entry
//! `crossfade`).

#![forbid(unsafe_code)]

// ── Source readers (no crate symbols referenced — compiles today) ─────────

/// Read a file relative to this crate's manifest dir
/// (crates/openapp-widget). Returns `None` if the file is absent, so an
/// absent NEW symbol surfaces as a clean presence-assertion failure
/// rather than an `unwrap` panic dressed up as the assertion.
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!(
        "{}/{}",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget"),
        relative_path
    );
    std::fs::read_to_string(&abs).ok()
}

/// Strip `//`-style line comments AND `/* */` block comments from `src`
/// BEFORE matching, so a doc-comment / commented-out mention of the
/// spec'd surface can never false-GREEN a guard. Supports nested block
/// comments (Rust block comments nest).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so matching is
/// robust to formatting / line-wrapping / rustfmt choices in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-widget
/// source file (relative to this crate's manifest dir). Panics with a
/// clear "module absent" message (right-reason RED) if the file does not
/// exist yet.
fn widget_src_norm(relative_path: &str) -> String {
    let src = try_read_relative(relative_path).unwrap_or_else(|| {
        panic!(
            "RED (right reason): crates/openapp-widget/{relative_path} is ABSENT — the phase5.8 \
             `crossfade` wiring has not landed. The `crossfade` card must add the `CrossFade<K>` \
             node + leak-immune lifecycle here. (INVESTIGATION.md §2.6; \
             docs/build/phase5.8-StyleCascade/INDEX.md)"
        )
    });
    normalize_ws(&strip_comments(&src))
}

/// Brace-balanced extraction of EVERY top-level item (`struct` / `impl` /
/// `fn` block) whose HEADER mentions `CrossFade` or `crossfade`,
/// concatenated and whitespace-normalized. This SCOPES the mechanism
/// guards (2/3/4) to the CrossFade wiring ONLY — so a token like
/// `SignalScope` / `build_child` / `is_animating` / `queue_drop` that
/// already lives in the SIBLING `Dynamic` / `ForEach` nodes of the same
/// `reactive.rs` file cannot false-GREEN a CrossFade mechanism guard. The
/// CrossFade region is empty today (the node is absent), so a guard that
/// matches inside it stays RED until the real node lands.
///
/// Algorithm: scan the comment-stripped source; whenever a line/segment
/// header (up to the first `{`) contains a CrossFade token, capture from
/// that header through its brace-balanced body, then collect all such
/// captures. `pub fn crossfade…` bodies and the `struct CrossFade<K> {…}`
/// declaration and every `impl … CrossFade<K> {…}` block are captured.
fn crossfade_region_norm(relative_path: &str) -> String {
    let src = try_read_relative(relative_path).unwrap_or_else(|| {
        panic!(
            "RED (right reason): crates/openapp-widget/{relative_path} is ABSENT — the phase5.8 \
             `crossfade` wiring has not landed. (INVESTIGATION.md §2.6; \
             docs/build/phase5.8-StyleCascade/INDEX.md)"
        )
    });
    let stripped = strip_comments(&src);
    let bytes = stripped.as_bytes();
    let mut captures = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        // Find the next `{` — the start of some item body. Everything from
        // the previous statement boundary up to here is the "header".
        if bytes[i] == b'{' {
            // Walk back to a plausible header start (previous `}`, `;`, or
            // BOF) so the header window is the current item's signature.
            let mut hs = i;
            while hs > 0 {
                let c = bytes[hs - 1];
                if c == b'}' || c == b';' {
                    break;
                }
                hs -= 1;
            }
            let header = &stripped[hs..i];
            if header.contains("CrossFade") || header.contains("crossfade") {
                // Capture the brace-balanced body starting at `i`.
                let start = hs;
                let mut depth = 0usize;
                let mut j = i;
                while j < bytes.len() {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                j += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                captures.push_str(&stripped[start..j.min(bytes.len())]);
                captures.push('\n');
                i = j;
                continue;
            }
        }
        i += 1;
    }
    normalize_ws(&captures)
}

/// Comment-stripped + whitespace-normalized view of the SIBLING umbrella
/// crate's `src/lib.rs` (crates/openapp), reached relative to this
/// crate's manifest dir.
fn umbrella_lib_norm() -> String {
    let src = try_read_relative("../openapp/src/lib.rs").unwrap_or_else(|| {
        panic!(
            "RED (setup): expected the umbrella crate at crates/openapp/src/lib.rs (sibling of \
             openapp-widget) — re-anchor this witness if the umbrella crate moved. \
             (docs/build/phase5.8-StyleCascade/INDEX.md)"
        )
    });
    normalize_ws(&strip_comments(&src))
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `CrossFade<K>` node TYPE exists in reactive.rs, and BOTH
//   public builder constructors (`crossfade` + the ergonomic `crossfade_from`
//   Signal overload) are present, mirroring the `dynamic`
//   surface (reactive.rs §1.1). An absent file panics with a clear message.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn crossfade_node_type_and_public_builders_present_in_reactive_module() {
    let norm = widget_src_norm("src/reactive.rs");

    // The NEW node type — generic over the key K (the change-guard), a
    // sibling of `Dynamic<K>` / `ForEach<K>`. A bare token would not be
    // enough; require the `struct CrossFade<K>` declaration head.
    assert!(
        norm.contains("struct CrossFade<K>"),
        "phase5.8 `crossfade`: crates/openapp-widget/src/reactive.rs must declare \
         `struct CrossFade<K>` (the NEW cross-fade reactive node, a sibling of `Dynamic<K>`). \
         Absent in live (comment-stripped) code. Green ONLY by landing the real node; a \
         doc-comment mention does not count. (INVESTIGATION.md §2.6)"
    );

    // The headline builder + the ergonomic Signal overload (the
    // `dynamic` surface shape — INVESTIGATION.md §2.6 "a thin
    // openapp-widgets builder facade"; here pinned at the widget-crate root
    // surface, mirroring how `dynamic` are exposed).
    assert!(
        norm.contains("pub fn crossfade"),
        "phase5.8 `crossfade`: src/reactive.rs must expose a public `pub fn crossfade` constructor \
         (the cross-fade analogue of `pub fn dynamic`). Absent in live code."
    );
    assert!(
        norm.contains("pub fn crossfade_from"),
        "phase5.8 `crossfade`: src/reactive.rs must expose the ergonomic `pub fn crossfade_from` \
         Signal overload (the analogue of `pub fn dynamic` — the headline `crossfade(signal)` \
         ask). Absent in live code."
    );

    // Returns the keyed node (generic over K), NOT an erased Box<dyn Widget>
    // — so the key change-guard stays typed (the `-> Dynamic<K>` precedent).
    assert!(
        norm.contains("-> CrossFade<K>"),
        "phase5.8 `crossfade`: the cross-fade constructors must return `CrossFade<K>` (the keyed \
         node, generic over the key type — matching the `dynamic` -> `Dynamic<K>` precedent), but \
         the spec'd return type is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the LEAK-IMMUNE `children()` lever: `CrossFade` must carry TWO
//   child slots (incoming + outgoing) so that, while a fade is in flight,
//   its `children()` returns BOTH ids. `remove_widget_now` discovers
//   descendants to tear down by walking `children()` (runtime.rs:9015-9113),
//   so the outgoing id MUST remain in `children()` until `queue_drop` is
//   issued, or its Taffy/AX/signal/shadow slots leak (the arena/taffy/shadow
//   columns of the behavioral no-leak suite). This is the construct that a
//   plain `Dynamic` (atomic flip — only ever one child) structurally lacks.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn crossfade_carries_two_coexisting_child_slots_for_deferred_teardown() {
    // Scoped to the CrossFade struct/impl region ONLY — so the SIBLING
    // `Dynamic`/`ForEach` nodes in the same `reactive.rs` cannot false-GREEN
    // this guard. Empty today (node absent) => RED.
    let norm = crossfade_region_norm("src/reactive.rs");

    // TWO named child slots — the coexistence window `Dynamic` lacks. The
    // exact field names are an implementation choice, so accept either the
    // brief's `incoming_id`/`outgoing_id` naming OR a two-element child-id
    // collection that the `children()` override extends from while fading.
    let has_named_slots = norm.contains("incoming_id") && norm.contains("outgoing_id");
    let has_children_override = norm.contains("fn children(");
    assert!(
        has_named_slots,
        "phase5.8 `crossfade`: `CrossFade<K>` must hold TWO child slots (e.g. `incoming_id` + \
         `outgoing_id`) so both subtrees coexist during a fade — the coexistence window a plain \
         `Dynamic` (atomic flip, reactive.rs:503-504) structurally lacks. Neither named slot is \
         present in live code. This is the arena/taffy/shadow no-leak lever (the outgoing slot must \
         stay discoverable by `remove_widget_now`'s `children()` walk, runtime.rs:9015-9113, until \
         `queue_drop`)."
    );
    assert!(
        has_children_override,
        "phase5.8 `crossfade`: `CrossFade<K>` must override `fn children(` to surface BOTH the \
         outgoing AND incoming ids while the fade is in flight (and ONLY the incoming id once \
         complete) — `remove_widget_now` walks `children()` to find descendants to tear down \
         (runtime.rs:9026). Without the override, the deferred teardown cannot reach the outgoing \
         subtree's slots and they leak. Absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — the `effect_count()` load-bearing lever: each child slot is
//   minted under its OWN `SignalScope` (the `build_child` shape) so dropping
//   the outgoing scope on completion sweeps the outgoing build's signals +
//   deriveds + (D1) effects. An inert leaked effect cell is invisible to
//   every other witness; only the per-subtree scope drop returns
//   `effect_count()` to baseline. This is exactly the
//   `phase1_no_leak_through_dynamic.rs` load-bearing column, carried into
//   the cross-fade node.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn crossfade_mints_each_subtree_under_its_own_signalscope() {
    // Scoped to the CrossFade region ONLY — `SignalScope` + `build_child`
    // ALREADY exist in this file for the sibling `Dynamic` node, so a
    // whole-file match would false-GREEN. The CrossFade region is empty
    // today (node absent) => RED.
    let norm = crossfade_region_norm("src/reactive.rs");

    // Per-subtree scope minting — the node must create a `SignalScope` for
    // each child build (the `build_child` shape at reactive.rs:369-375 does
    // `SignalScope::new()` then `scope.run(...)`). CrossFade reuses this
    // primitive rather than re-implementing child lifecycle.
    assert!(
        norm.contains("SignalScope"),
        "phase5.8 `crossfade`: `CrossFade<K>` must mint each child subtree under its OWN \
         `SignalScope` (the `build_child` shape, reactive.rs:369-375) so the outgoing build's \
         signals + deriveds + effects are owned by a droppable scope. No `SignalScope` use is \
         present in the CrossFade wiring. This is the `effect_count()` load-bearing column lever \
         (an inert leaked effect cell is invisible to every other witness)."
    );

    // The node must REUSE `build_child` (the Dynamic primitive) rather than
    // hand-roll child lifecycle — INVESTIGATION.md §2.6 "build CrossFade ON
    // dynamic()/Dynamic ... or every swap leaks signals".
    assert!(
        norm.contains("build_child"),
        "phase5.8 `crossfade`: `CrossFade<K>` must REUSE the `build_child` lifecycle primitive \
         (reactive.rs:369-375 — mint under a fresh scope, insert, return `(scope, id)`) rather than \
         re-implement child lifecycle. INVESTIGATION.md §2.6 is explicit: build CrossFade ON the \
         Dynamic primitives or every swap leaks signals. No `build_child` reuse is present in the \
         CrossFade wiring."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — w4-01 PIN re-point: the shared completion observer requests
// rebuild even when a zero-area host never paints. Rebuild retires outgoing
// resources before its key guard through Runtime's existing deferred queue.
// The historic test identity remains stable; this checks the new actual call
// path, not an unrelated reduce-motion remove_widget elsewhere in CrossFade.

fn expr_path(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Path(p) => Some(
            p.path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::"),
        ),
        syn::Expr::Field(f) => match &f.member {
            syn::Member::Named(name) => Some(format!("{}.{}", expr_path(&f.base)?, name)),
            _ => None,
        },
        syn::Expr::MethodCall(m) => Some(format!("{}.{}", expr_path(&m.receiver)?, m.method)),
        syn::Expr::Call(c) => expr_path(&c.func),
        syn::Expr::Reference(r) => expr_path(&r.expr),
        syn::Expr::Paren(p) => expr_path(&p.expr),
        _ => None,
    }
}
fn at(expr: &syn::Expr, path: &str) -> bool {
    expr_path(expr).as_deref() == Some(path)
}
fn statement_expr(stmt: &syn::Stmt) -> Option<&syn::Expr> {
    if let syn::Stmt::Expr(expr, _) = stmt {
        Some(expr)
    } else {
        None
    }
}
fn owner_method<'a>(file: &'a syn::File, owner: &str, method: &str) -> Option<&'a syn::Block> {
    let mut matches = file
        .items
        .iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            let syn::Type::Path(ty) = item.self_ty.as_ref() else {
                return None;
            };
            (ty.path.segments.last()?.ident == owner).then_some(item)
        })
        .flat_map(|item| item.items.iter())
        .filter_map(|item| match item {
            syn::ImplItem::Fn(f) if f.sig.ident == method => Some(&f.block),
            _ => None,
        });
    let one = matches.next()?;
    matches.next().is_none().then_some(one)
}
fn local_init<'a>(block: &'a syn::Block, name: &str) -> Option<&'a syn::Expr> {
    block.stmts.iter().find_map(|stmt| {
        let syn::Stmt::Local(local) = stmt else {
            return None;
        };
        let syn::Pat::Ident(pat) = &local.pat else {
            return None;
        };
        (pat.ident == name).then_some(local.init.as_ref()?.expr.as_ref())
    })
}
#[derive(Default)]
struct Calls<'a> {
    methods: Vec<&'a syn::ExprMethodCall>,
    blocks: Vec<&'a syn::Block>,
}
impl<'ast> syn::visit::Visit<'ast> for Calls<'ast> {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.blocks.push(block);
        syn::visit::visit_block(self, block);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.methods.push(call);
        syn::visit::visit_expr_method_call(self, call);
    }
}
fn calls(block: &syn::Block) -> Calls<'_> {
    let mut out = Calls::default();
    syn::visit::Visit::visit_block(&mut out, block);
    out
}
fn method_call(expr: &syn::Expr, receiver: &str, method: &str, arg: &str) -> bool {
    matches!(expr, syn::Expr::MethodCall(call) if at(&call.receiver, receiver)
        && call.method == method && call.args.len() == 1 && at(&call.args[0], arg))
}

// A deliberately bounded source contract: exact existing owners and data flow,
// parsed as Rust so string/comment decoys cannot count. Behavioral lifetime and
// wake witnesses remain the executable proof of the path's effects.
fn completion_path_present(reactive: &str, helper: &str, runtime: &str) -> bool {
    let (Ok(reactive), Ok(helper), Ok(runtime)) = (
        syn::parse_file(reactive),
        syn::parse_file(helper),
        syn::parse_file(runtime),
    ) else {
        return false;
    };
    let Some(rebuild) = owner_method(&reactive, "CrossFade", "rebuild") else {
        return false;
    };
    let Some(retire) = owner_method(&reactive, "CrossFade", "retire_completed_outgoing") else {
        return false;
    };
    // Cleanup must execute before every key-equality/animation early return.
    if !rebuild
        .stmts
        .first()
        .and_then(statement_expr)
        .is_some_and(|expr| method_call(expr, "self", "retire_completed_outgoing", "ctx"))
    {
        return false;
    }
    let Some(syn::Expr::If(guard)) = retire.stmts.first().and_then(statement_expr) else {
        return false;
    };
    if !at(&guard.cond, "self.is_animating")
        || guard.else_branch.is_some()
        || !matches!(guard.then_branch.stmts.as_slice(), [syn::Stmt::Expr(syn::Expr::Return(ret), _) ] if ret.expr.is_none())
    {
        return false;
    }
    if !local_init(retire, "outgoing")
        .is_some_and(|expr| at(expr, "self.outgoing_id.borrow_mut.take"))
    {
        return false;
    }
    // The removed id must be the taken outgoing slot, not the newly built id.
    let Some(outgoing_branch) = retire
        .stmts
        .iter()
        .filter_map(statement_expr)
        .find_map(|expr| {
            let syn::Expr::If(branch) = expr else {
                return None;
            };
            let syn::Expr::Let(binding) = branch.cond.as_ref() else {
                return None;
            };
            let syn::Pat::TupleStruct(pat) = binding.pat.as_ref() else {
                return None;
            };
            (pat.path.is_ident("Some")
                && pat.elems.len() == 1
                && matches!(&pat.elems[0], syn::Pat::Ident(id) if id.ident == "id")
                && at(&binding.expr, "outgoing"))
            .then_some(&branch.then_branch)
        })
    else {
        return false;
    };
    if !outgoing_branch
        .stmts
        .iter()
        .filter_map(statement_expr)
        .any(|expr| method_call(expr, "ctx.rt", "remove_widget", "id"))
    {
        return false;
    }
    // Follow the observer's actual outgoing-track binding inside rebuild.
    let observed = calls(rebuild).blocks.into_iter().any(|block| {
        if !local_init(block, "outgoing")
            .is_some_and(|e| at(e, "self.out_track.borrow.as_ref.cloned.expect"))
            || !local_init(block, "queue")
                .is_some_and(|e| at(e, "self.rebuild_queue.borrow.as_ref.cloned.expect"))
        {
            return false;
        }
        block.stmts.iter().filter_map(statement_expr).any(|expr| {
            let syn::Expr::Call(call) = expr else {
                return false;
            };
            if !at(
                &call.func,
                "crate::reactive_mount::install_key_change_trigger",
            ) || call.args.len() != 4
                || !at(&call.args[0], "self.completion_trigger")
                || !at(&call.args[3], "queue")
            {
                return false;
            }
            // The deferred reader gets the one publication's read-only
            // signal, evaluated at fire time.
            let syn::Expr::MethodCall(id) = &call.args[2] else {
                return false;
            };
            if id.method != "read_only" || !id.args.is_empty() || !at(&id.receiver, "self.self_id")
            {
                return false;
            }
            let syn::Expr::Closure(closure) = &call.args[1] else {
                return false;
            };
            let syn::Expr::Block(body) = closure.body.as_ref() else {
                return false;
            };
            let Some(syn::Expr::Unary(done)) = body.block.stmts.last().and_then(statement_expr)
            else {
                return false;
            };
            matches!(done.op, syn::UnOp::Not(_))
                && at(&done.expr, "outgoing.is_animating")
                && calls(&body.block)
                    .methods
                    .iter()
                    .any(|m| m.method == "get" && at(&m.receiver, "outgoing.value_signal"))
        })
    });
    if !observed {
        return false;
    }
    // The shared adapter must retain an effect which conditionally queues the
    // caller's self id. This rules out a same-spelled inert helper.
    let Some(adapter) = helper.items.iter().find_map(|item| match item {
        syn::Item::Fn(f) if f.sig.ident == "install_key_change_trigger" => Some(&f.block),
        _ => None,
    }) else {
        return false;
    };
    let Some(syn::Expr::Call(effect)) = local_init(adapter, "handle") else {
        return false;
    };
    if !at(&effect.func, "guarded_root_effect") || effect.args.len() != 1 {
        return false;
    }
    let syn::Expr::Closure(closure) = &effect.args[0] else {
        return false;
    };
    let syn::Expr::Block(body) = closure.body.as_ref() else {
        return false;
    };
    let Some(syn::Expr::If(changed)) = body.block.stmts.first().and_then(statement_expr) else {
        return false;
    };
    if !at(&changed.cond, "track_changed") || changed.else_branch.is_some() {
        return false;
    }
    let Some(syn::Expr::If(bound)) = changed.then_branch.stmts.first().and_then(statement_expr)
    else {
        return false;
    };
    let syn::Expr::Let(binding) = bound.cond.as_ref() else {
        return false;
    };
    let syn::Pat::TupleStruct(pat) = binding.pat.as_ref() else {
        return false;
    };
    if !pat.path.is_ident("Some")
        || pat.elems.len() != 1
        || !matches!(&pat.elems[0], syn::Pat::Ident(id) if id.ident == "id")
        || !at(&binding.expr, "self_id.peek")
        || bound.else_branch.is_some()
    {
        return false;
    }
    // The exact id obtained from the caller's mounted self-id is enqueued;
    // no local rebinding or unrelated id may stand in for it.
    if !matches!(bound.then_branch.stmts.as_slice(), [syn::Stmt::Expr(expr, _)]
        if method_call(expr, "queue.borrow_mut", "push", "id"))
    {
        return false;
    }
    let retained = adapter.stmts.iter().filter_map(statement_expr).any(|expr| {
        let syn::Expr::Assign(assign) = expr else {
            return false;
        };
        let syn::Expr::Unary(slot) = assign.left.as_ref() else {
            return false;
        };
        let syn::Expr::Call(value) = assign.right.as_ref() else {
            return false;
        };
        matches!(slot.op, syn::UnOp::Deref(_))
            && at(&slot.expr, "trigger.borrow_mut")
            && at(&value.func, "Some")
            && value.args.len() == 1
            && at(&value.args[0], "handle")
    });
    if !retained {
        return false;
    }
    // Runtime::remove_widget must still enqueue its argument, never remove it
    // immediately. The frame's ordinary drop drain remains unchanged.
    let Some(remove) = owner_method(&runtime, "Runtime", "remove_widget") else {
        return false;
    };
    let remove_calls = calls(remove);
    remove_calls.methods.iter().any(|m| {
        m.method == "enqueue_drop"
            && at(&m.receiver, "self.arena.borrow")
            && m.args.len() == 1
            && at(&m.args[0], "widget")
    }) && !remove_calls
        .methods
        .iter()
        .any(|m| m.method == "remove_widget_now")
}

#[test]
fn crossfade_polls_completion_and_defers_outgoing_teardown_via_queue_drop() {
    let reactive = try_read_relative("src/reactive.rs").expect("CrossFade source exists");
    let helper = try_read_relative("src/reactive_mount.rs").expect("shared trigger source exists");
    let runtime = try_read_relative("src/runtime.rs").expect("Runtime source exists");
    assert!(completion_path_present(&reactive, &helper, &runtime),
        "CrossFade completion must track outgoing.value_signal + !is_animating through its shared trigger, \
         retire before the key guard, and send the taken outgoing id to Runtime's deferred drop queue");
    let norm = crossfade_region_norm("src/reactive.rs");
    // The two animated fade tracks — the non-Clone `Animated<f32>` primitive
    // (animation.rs:452-458), driven by `animate_to` (animation.rs:497) and
    // ticked by `advance_animations` past the fade duration.
    assert!(
        norm.contains("Animated<f32>"),
        "phase5.8 `crossfade`: `CrossFade<K>` must hold two `Animated<f32>` fade tracks (outgoing \
         1->0, incoming 0->1 — the non-Clone primitive at animation.rs:452-458, ticked by \
         `advance_animations`). No `Animated<f32>` track is present in live code."
    );
    assert!(
        norm.contains("animate_to"),
        "phase5.8 `crossfade`: `CrossFade<K>` must drive its fade tracks via `animate_to` \
         (animation.rs:497) on a key swap (which also routes through the reduce-motion gate \
         internally, animation.rs:498-501). No `animate_to` call is present in the CrossFade wiring."
    );
}

#[test]
fn completion_path_detector_rejects_missing_or_late_retirement() {
    let reactive = r#"
        impl<K> CrossFade<K> {
            fn retire_completed_outgoing(&self, ctx: &mut RebuildCtx) {
                if self.is_animating() { return; }
                let outgoing = self.outgoing_id.borrow_mut().take();
                if let Some(id) = outgoing { ctx.rt().remove_widget(id); }
            }
        }
        impl<K> Rebuildable for CrossFade<K> {
            fn rebuild(&self, ctx: &mut RebuildCtx) {
                self.retire_completed_outgoing(ctx);
                if same_key { return; }
                if reduce_motion { ctx.rt().remove_widget(incoming); }
                else {
                    let outgoing = self.out_track.borrow().as_ref().cloned().expect("track");
                    let queue = self.rebuild_queue.borrow().as_ref().cloned().expect("queue");
                    crate::reactive_mount::install_key_change_trigger(
                        &self.completion_trigger,
                        move || { let _ = outgoing.value_signal().get(); !outgoing.is_animating() },
                        self.self_id.read_only(), queue,
                    );
                }
            }
        }
    "#;
    let helper = r#"
        fn install_key_change_trigger() {
            let handle = guarded_root_effect(move || {
                if track_changed() {
                    if let Some(id) = self_id.peek() { queue.borrow_mut().push(id); }
                }
            });
            *trigger.borrow_mut() = Some(handle);
        }
    "#;
    let runtime = r#"
        impl Runtime {
            fn remove_widget(&mut self, widget: WidgetId) {
                self.arena.borrow().enqueue_drop(widget);
            }
        }
    "#;
    assert!(
        completion_path_present(reactive, helper, runtime),
        "positive mechanism control"
    );
    let no_observer = reactive.replace(
        "crate::reactive_mount::install_key_change_trigger(",
        "unrelated(",
    );
    assert!(
        !completion_path_present(&no_observer, helper, runtime),
        "missing observer fails despite reduce-motion removal"
    );
    let no_retirement = reactive.replacen("self.retire_completed_outgoing(ctx);", "", 1);
    assert!(
        !completion_path_present(&no_retirement, helper, runtime),
        "an unused retirement method is not a path"
    );
    let late_retirement = no_retirement.replace(
        "if same_key { return; }",
        "if same_key { return; } self.retire_completed_outgoing(ctx);",
    );
    assert!(
        !completion_path_present(&late_retirement, helper, runtime),
        "equal keys cannot bypass cleanup"
    );
    let wrong_slot = reactive.replace(
        "ctx.rt().remove_widget(id)",
        "ctx.rt().remove_widget(incoming)",
    );
    assert!(
        !completion_path_present(&wrong_slot, helper, runtime),
        "removal must name the taken outgoing id"
    );
    let no_tracked_read = reactive.replace("let _ = outgoing.value_signal().get();", "");
    assert!(
        !completion_path_present(&no_tracked_read, helper, runtime),
        "a completion peek alone cannot subscribe"
    );
    let no_enqueue = helper.replace("queue.borrow_mut().push(id)", "unrelated(id)");
    assert!(
        !completion_path_present(reactive, &no_enqueue, runtime),
        "an inert shared adapter cannot count"
    );
    let discarded_effect = helper.replace("*trigger.borrow_mut() = Some(handle);", "drop(handle);");
    assert!(
        !completion_path_present(reactive, &discarded_effect, runtime),
        "the mounted trigger must retain its effect handle"
    );
    let wrong_id = helper.replace(
        "queue.borrow_mut().push(id)",
        "queue.borrow_mut().push(unrelated_id)",
    );
    assert!(
        !completion_path_present(reactive, &wrong_id, runtime),
        "the queued id must come from the mounted self_id binding"
    );
    let immediate = runtime.replace(
        "self.arena.borrow().enqueue_drop(widget)",
        "self.remove_widget_now(widget)",
    );
    assert!(
        !completion_path_present(reactive, helper, &immediate),
        "actual teardown must remain deferred"
    );
    assert!(
        !completion_path_present(
            &format!("// {reactive:?}\nconst DECOY: &str = {reactive:?};"),
            helper,
            runtime
        ),
        "comment and string mentions are not an owner path"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — the public builder facade is re-exported from the umbrella
//   prelude so an app reaches the cross-fade constructors via
//   `use openapp::prelude::*;` alone — the umbrella-only-import discipline
//   the `dynamic`/`for_each` prelude additions all follow.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn umbrella_prelude_reexports_crossfade_constructors() {
    let norm = umbrella_lib_norm();

    // Precondition: the prelude module itself must still exist (re-anchor,
    // do not silently pass).
    assert!(
        norm.contains("pub mod prelude {"),
        "precondition: crates/openapp/src/lib.rs must still declare `pub mod prelude {{` — if it \
         was renamed/restructured, re-anchor this witness; do NOT delete it."
    );

    // The re-export: `crossfade` must be brought into the prelude via a
    // `pub use crate::{ ... }` line (the `dynamic`/`for_each` prelude idiom).
    // Match `crossfade` as a whole item (comma/space/brace bounded), not a
    // substring of `crossfade_from`.
    let prelude_reexports_crossfade = norm.contains("pub use crate::{")
        && norm.split("pub use crate::{").skip(1).any(|seg| {
            let list = seg.split("};").next().unwrap_or(seg);
            list.split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == "crossfade")
        });
    assert!(
        prelude_reexports_crossfade,
        "phase5.8 `crossfade`: the umbrella prelude (crates/openapp/src/lib.rs `pub mod prelude`) \
         must re-export `crossfade` via a `pub use crate::{{ ... crossfade ... }};` line so app code \
         reaches it through `use openapp::prelude::*;` alone (the `dynamic`/`for_each` prelude \
         idiom). Not re-exported in live (comment-stripped) code. AP#18: deleting this re-export \
         must re-RED this guard."
    );

    // The ergonomic Signal overload must ALSO be re-exported.
    assert!(
        norm.contains("crossfade_from"),
        "phase5.8 `crossfade`: the umbrella prelude must ALSO re-export `crossfade_from` (the \
         ergonomic Signal overload). Absent in live code. Green ONLY by adding the real prelude \
         re-export; deleting or #[ignore]-ing this witness is a band-aid (AP#18), not a fix."
    );
}
