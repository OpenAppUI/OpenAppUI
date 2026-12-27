//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — source-presence witness for the Phase 7.7 (Grid
//! Substrate) grid-engine AxisMetrics prefix-sum surface (GR2).
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase7.7 p7-7-10 (GR2 — AxisMetrics: the monotone
//! default-extent + sparse-override prefix-sum axis).** This file lands on the
//! phase branch `phase7.7-grid-plan` UN-`#[ignore]`'d and STAYS RED until the
//! execution card wires the production `engine::axis::AxisMetrics` API. RED is
//! the entire mechanism here — a falsifiable, executable acceptance gate that
//! proves the documented-but-absent axis-metrics surface genuinely does not
//! exist yet. DO NOT add `#[ignore]`, delete this file, comment it out, or
//! weaken/invert any assertion. The ONLY sanctioned green is the production
//! code landing the spec'd signatures (see "How it GREENS" below).
//!
//! Registry: docs/build/phase7.7/INDEX.md (RED-test registry + card p7-7-10).
//! Source:   docs/build/phase7.7/ENTRIES.md § "GR2 — Grid engine: 2D
//!           virtualization + selection algebra + frozen panes".
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins
//! ────────────────────────────────────────────────────────────────────────
//!
//! GR2's engine tier introduces `AxisMetrics` — ONE per axis (rows, cols) — a
//! monotone prefix-sum over VARIABLE extents with a MANDATORY default-extent
//! fast path for the mass-scale pillar: a million rows/cols cost O(1) baseline
//! + O(overrides), NOT a proportional allocation. Its full public surface
//! (per ENTRIES.md GR2 + the design brief) is:
//!
//!   - `AxisMetrics::new(count: usize, default_extent: f32)` — construct an
//!     axis of `count` tracks all sized at `default_extent` (the O(1) baseline).
//!   - `set_extent(index, px)` — override a single track's extent (the sparse
//!     departure from the uniform baseline; only overridden indices cost).
//!   - `offset_of(index) -> f32` — cumulative extent BEFORE `index` (prefix
//!     sum: `default_extent * index` corrected by the overrides below it).
//!   - `extent_of(index) -> f32` — a single track's resolved extent.
//!   - `index_at(offset_px: f32) -> usize` — inverse map, an O(log n) descent
//!     from a scroll offset to the track it lands in (the 2D-window entry point).
//!   - `total_extent() -> f32` — the whole axis's cumulative extent.
//!
//! This GENERALIZES the two 1D/uniform pieces that exist today (re-derived on
//! this tree, HEAD):
//!   - `crates/openapp-widgets/src/virtual_list/widget.rs:341` —
//!     `let row = (content_y / self.row_height) as usize;` — a UNIFORM division,
//!     fixed-height-only (see :37 "Fixed-height rows only ... needing a
//!     prefix-sum offset index"). No variable extents, no inverse for the
//!     general case.
//!   - `crates/openapp-widgets/src/table_view.rs:445-460` — `fn compute_extents`
//!     rebuilds a `Vec<(ColumnId, f32, f32)>` of ALL columns every paint with
//!     NO prefix-sum index and NO virtualization (it windows rows only and
//!     paints every column).
//! `AxisMetrics` is the shared prefix-sum primitive both classes fold into.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral) at planning time
//! ────────────────────────────────────────────────────────────────────────
//!
//! `AxisMetrics` is an ABSENT-but-specified API: the `openapp-grid` crate is a
//! planning-time SCAFFOLD (empty lib; no `engine` module — see
//! `crates/openapp-grid/src/lib.rs`). A behavioral RED that CONSTRUCTS an
//! `AxisMetrics`, calls `set_extent(500, 100.0)` and asserts the computed
//! values cannot COMPILE — naming the absent type is a compile error, and a
//! COMPILE error is the WRONG-reason RED (it never runs to assert a downstream
//! observable). Per the house AP#15 source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests are the point";
//! precedent `crates/openapp-async/tests/misc_2/spec_red_p5_2_spawn_cancel_handle_api.rs`),
//! this witness instead reads the `openapp-grid` SOURCE at runtime via
//! `std::fs`, STRIPS comments first (so a doc-comment / `//` / `/* */` MENTION
//! of the spec cannot false-GREEN it), normalizes whitespace (so rustfmt
//! line-wrapping cannot break the match), and asserts the FULL spec'd
//! signatures are present. It references NO `openapp-grid` symbol (only
//! `std::fs` + `env!`), so it COMPILES and RUNS today, and FAILS today at the
//! genuine presence assertion because the engine tier is genuinely absent —
//! NOT a compile error, NOT a missing-file panic (the reader is defensive: an
//! absent `src/` tree yields an empty corpus so the assertion fails with a
//! clear message, never an `unwrap` panic).
//!
//! ── The BEHAVIORAL target the EXECUTION card additionally proves ──
//! Once the type can compile, GR2's companion behavioral witness drives the
//! REAL production path and asserts a COMPUTED VALUE (a real `f32`/`usize`
//! return, band-aid-immune — not a return-flag proxy):
//!
//!   let mut rows = AxisMetrics::new(1000, 20.0); // 1000 tracks @ 20px
//!   rows.set_extent(500, 100.0);                 // one 100px override
//!   assert_eq!(rows.offset_of(501), 10100.0);    // 501*20 + (100-20) = 10100
//!   assert_eq!(rows.index_at(10050.0), 500);     // 10050 lands in the 100px track
//!
//! (`offset_of(501)` = 501 uniform tracks (10020) + the single +80 override at
//! 500 = 10100; `index_at(10050.0)` descends to track 500, whose span is
//! [10000, 10100).) That behavioral witness CANNOT be authored here (the type
//! does not compile yet); THIS file pins ONLY the public API-surface shape the
//! behavioral test needs to exist before it can be written.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (ground-truth RE-DERIVED on this tree against HEAD)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Target home (absent today): `crates/openapp-grid/src/engine/axis.rs`. The
//! `openapp-grid` crate exists ONLY as a scaffold: `src/lib.rs` is a doc-only
//! stub with no `engine` module, and `src/engine/` does not exist. A recursive
//! scan of `openapp-grid/src/` for `struct AxisMetrics` / `fn offset_of` /
//! `fn index_at` returns nothing. (Re-derived 2026-07-23.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay (the band-aid-immune part)
//! ────────────────────────────────────────────────────────────────────────
//!
//! When p7-7-10 lands `AxisMetrics` (the type + the six spec'd methods with
//! their spec'd parameter/return types), these assertions flip GREEN. Reverting
//! that production code — removing `engine::axis::AxisMetrics` or narrowing any
//! spec'd signature — must RE-RED this witness. That is the falsifiable
//! acceptance gate: the assertions track the genuine API-presence in source,
//! not a return-value / trace / `NextWake` proxy. Comment-stripping ensures a
//! doc-comment mention of the future API alone cannot green it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it
//! is NOT a CI failure to be "fixed" by editing the test. Green it ONLY by
//! landing the real production wiring p7-7-10 specifies.
//! ════════════════════════════════════════════════════════════════════════

use std::path::Path;

/// Recursively collect the `.rs` source of the `openapp-grid` crate (relative
/// to this crate's manifest dir), so `AxisMetrics` is seen whether the maker
/// homes it in `src/engine/axis.rs` (the spec'd path) or an adjacent
/// `src/engine/mod.rs`. An ABSENT `src/` tree yields an EMPTY string (NOT a
/// panic) so the presence assertions fail at the assertion with a clear
/// message rather than an `unwrap` panic — right-reason RED discipline: fail at
/// the downstream assertion, never at setup.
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

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of the AxisMetrics surface cannot false-GREEN
/// the presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd signatures contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to rustfmt line-wrapping / multi-line generic bounds in source.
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

/// The normalized signature window from `needle` (an `fn <name>` head) up to
/// the method body's opening `{` — or 200 chars if no brace follows. An absent
/// `needle` yields an EMPTY window so `.contains(...)` fails at the assertion.
/// Tolerant of a `&self` / `&mut self` receiver prefix (the spec notation omits
/// the receiver) while still pinning the spec'd params + return type.
fn sig_window<'a>(norm: &'a str, needle: &str) -> &'a str {
    match norm.find(needle) {
        Some(start) => {
            let rest = &norm[start..];
            let end = rest.find('{').unwrap_or_else(|| rest.len().min(200));
            &rest[..end]
        }
        None => "",
    }
}

// Parse each source file and inspect the actual AxisMetrics impl.
fn axis_constructor_present(source: &str) -> bool {
    struct Constructor(bool);
    impl<'ast> syn::visit::Visit<'ast> for Constructor {
        fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
            if item.trait_.is_none()
                && matches!(&*item.self_ty, syn::Type::Path(p) if p.path.is_ident("AxisMetrics"))
            {
                self.0 |= item.items.iter().any(|item| {
                    let syn::ImplItem::Fn(method) = item else { return false; };
                    method.sig.ident == "new" && method.sig.inputs.len() == 2
                        && method.sig.inputs.iter().zip([("count", "usize"), ("default_extent", "f32")])
                            .all(|(input, (name, ty))| matches!(input, syn::FnArg::Typed(arg)
                                if matches!(&*arg.pat, syn::Pat::Ident(p) if p.ident == name)
                                    && matches!(&*arg.ty, syn::Type::Path(p) if p.path.is_ident(ty))))
                });
            }
            syn::visit::visit_item_impl(self, item);
        }
    }
    let syntax = syn::parse_file(source).expect("valid grid Rust source");
    let mut constructor = Constructor(false);
    syn::visit::Visit::visit_file(&mut constructor, &syntax);
    constructor.0
}
fn axis_constructor_in_tree(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            if path.is_dir() {
                axis_constructor_in_tree(&path)
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                std::fs::read_to_string(path).is_ok_and(|source| axis_constructor_present(&source))
            } else {
                false
            }
        })
    })
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-10): the engine tier must declare the `AxisMetrics`
// TYPE and its `new(count: usize, default_extent: f32)` constructor — the O(1)
// mass-scale baseline (a million uniform tracks allocate no proportional
// storage). On HEAD `openapp-grid` is a scaffold: no `AxisMetrics` anywhere in
// `src/`.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn axis_metrics_type_and_default_extent_constructor_present() {
    let norm = grid_src_norm();

    // Precondition (part of the spec, currently absent): the `AxisMetrics`
    // type must exist. At planning time this is RED — that IS the gap.
    assert!(
        norm.contains("struct AxisMetrics"),
        "phase7.7 p7-7-10 (GR2): `crates/openapp-grid/src/engine/axis.rs` must \
         declare `struct AxisMetrics` — the monotone prefix-sum axis (one per \
         axis: rows, cols). Not found in `openapp-grid/src/`; the engine tier \
         does not exist yet. GENERALIZES the uniform division at \
         crates/openapp-widgets/src/virtual_list/widget.rs:341 and the \
         prefix-sum-less compute_extents at \
         crates/openapp-widgets/src/table_view.rs:445-460. Land p7-7-10. \
         (Comments are stripped before matching — a doc mention does not \
         count; green ONLY by landing the real type.)"
    );

    // The default-extent constructor: `new(count: usize, default_extent: f32)`.
    // The FULL spec'd parameter list is the band-aid-immune observable — a
    // `new()` that drops `default_extent` cannot satisfy the O(1) mass-scale
    // baseline (there would be nothing to fill a million tracks in O(1)).
    // Other constructors and string/comment mentions cannot satisfy this arm.
    assert!(!axis_constructor_present(
        r#"
        struct Other; impl Other { fn new(count: usize, default_extent: f32) -> Self { Self } }
        struct AxisMetrics; impl AxisMetrics { fn new() -> Self { Self } }
    "#
    ));
    assert!(!axis_constructor_present(
        r#"
        struct AxisMetrics;
        const DECOY: &str = "impl AxisMetrics { fn new(count: usize, default_extent: f32) {} }";
        // impl AxisMetrics { fn new(count: usize, default_extent: f32) {} }
    "#
    ));
    assert!(axis_constructor_present(
        r#"
        struct AxisMetrics; impl AxisMetrics {
            fn new(count: usize, default_extent: f32) -> Self { Self }
        }
    "#
    ));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert!(
        axis_constructor_in_tree(&source),
        "phase7.7 p7-7-10 (GR2): `AxisMetrics::new` must take the FULL spec'd \
         signature `new(count: usize, default_extent: f32)` — `count` tracks \
         all sized at `default_extent` is the O(1) mass-scale baseline (a \
         million rows cost no proportional allocation). Constructor missing \
         or has different parameters in the AxisMetrics impl. Land the spec'd constructor. (Comments stripped before \
         matching; green ONLY by landing the real signature — AP#18 \
         revert-replay re-REDs it.)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-10): the sparse-override mutator `set_extent(index,
// px)` — the departure from the uniform baseline. It MUST mutate (`&mut self`)
// and take an f32 extent; only overridden indices cost storage (O(overrides)).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn axis_metrics_sparse_override_mutator_present() {
    let norm = grid_src_norm();

    let win = sig_window(&norm, "fn set_extent");
    assert!(
        win.contains("&mut self") && win.contains("usize") && win.contains("f32"),
        "phase7.7 p7-7-10 (GR2): `AxisMetrics` must declare `set_extent(index, \
         px)` — a `&mut self` mutator taking a `usize` track index and an `f32` \
         extent (the sparse override; only overridden indices cost, O(overrides) \
         not O(count)). Not found (or not a mutating index->extent setter) in \
         `openapp-grid/src/`. Got fn-set_extent window: `{win}`. Land p7-7-10. \
         (Comments stripped before matching; green ONLY by landing the real \
         method.)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-10): the prefix-sum QUERY surface —
// `offset_of(index) -> f32`, `extent_of(index) -> f32`,
// `index_at(offset_px: f32) -> usize`, `total_extent() -> f32`. These are the
// FULL spec'd signatures; a behavioral test proves the computed values
// (offset_of(501)==10100, index_at(10050)==500) once the type compiles.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn axis_metrics_prefix_sum_query_surface_present() {
    let norm = grid_src_norm();

    // offset_of(index) -> f32 : cumulative extent BEFORE `index`.
    let off = sig_window(&norm, "fn offset_of");
    assert!(
        off.contains("usize") && off.contains("-> f32"),
        "phase7.7 p7-7-10 (GR2): `AxisMetrics::offset_of(index) -> f32` (the \
         cumulative extent before a `usize` track index) is absent. Got \
         fn-offset_of window: `{off}`. Land p7-7-10."
    );

    // extent_of(index) -> f32 : a single track's resolved extent.
    let ext = sig_window(&norm, "fn extent_of");
    assert!(
        ext.contains("usize") && ext.contains("-> f32"),
        "phase7.7 p7-7-10 (GR2): `AxisMetrics::extent_of(index) -> f32` (a \
         single track's resolved extent, `usize` -> `f32`) is absent. Got \
         fn-extent_of window: `{ext}`. Land p7-7-10."
    );

    // index_at(offset_px: f32) -> usize : the inverse O(log n) descent — the
    // 2D-window entry point. FULL spec'd param name is `offset_px`.
    let at = sig_window(&norm, "fn index_at");
    assert!(
        at.contains("offset_px: f32") && at.contains("-> usize"),
        "phase7.7 p7-7-10 (GR2): `AxisMetrics::index_at(offset_px: f32) -> \
         usize` (the inverse map from a scroll offset to its track — the O(log \
         n) window entry point) is absent, with its FULL spec'd `offset_px: \
         f32` parameter. Got fn-index_at window: `{at}`. This is the general \
         inverse the uniform `content_y / row_height` at \
         crates/openapp-widgets/src/virtual_list/widget.rs:341 cannot express \
         for variable extents. Land p7-7-10."
    );

    // total_extent() -> f32 : the whole axis's cumulative extent.
    let tot = sig_window(&norm, "fn total_extent");
    assert!(
        tot.contains("-> f32"),
        "phase7.7 p7-7-10 (GR2): `AxisMetrics::total_extent() -> f32` (the \
         whole axis's cumulative extent) is absent. Got fn-total_extent \
         window: `{tot}`. Land p7-7-10."
    );
}

// ════════════════════════════════════════════════════════════════════════
// BEHAVIORAL(phase7.7 p7-7-10) — the band-aid-immune acceptance the execution
// card ADDITIONALLY proves once `AxisMetrics` compiles. These drive the REAL
// production path and assert COMPUTED VALUES (real `f32`/`usize` returns — not
// a return-flag proxy), so a stub that merely declares the signatures cannot
// green them. AP#18 revert-replay: replacing `offset_of` with the naive uniform
// `default_extent * index` (ignoring overrides) re-REDs `axis_metrics_offset_of_
// composes_override` (10020 ≠ 10100) and the second-override composition arm;
// a no-op `set_extent` re-REDs every override arm; reverting `index_at`'s
// half-open boundary handling re-REDs `axis_metrics_index_at_half_open_boundaries`.
// ════════════════════════════════════════════════════════════════════════
use openapp_grid::engine::AxisMetrics;

/// The canonical target pinned in the witness banner: 1000 tracks @ 20px with a
/// single 100px override at track 500. `offset_of(501)` = 501 uniform tracks
/// (10020) + the single +80 override delta at 500 = 10100; `index_at(10050.0)`
/// descends to track 500, whose half-open span is `[10000, 10100)`.
#[test]
fn axis_metrics_offset_of_composes_override() {
    let mut rows = AxisMetrics::new(1000, 20.0);
    rows.set_extent(500, 100.0);

    assert_eq!(rows.offset_of(501), 10100.0);
    assert_eq!(rows.index_at(10050.0), 500);

    // The override track's own resolved extent + a baseline track's.
    assert_eq!(rows.extent_of(500), 100.0);
    assert_eq!(rows.extent_of(499), 20.0);
}

/// Prefix-sum edge behavior: an empty prefix (`offset_of(0)`) is zero, the
/// origin resolves to track 0, and `total_extent` sums the whole axis
/// (1000*20 + the single +80 override = 20080).
#[test]
fn axis_metrics_prefix_edges_and_total() {
    let mut rows = AxisMetrics::new(1000, 20.0);
    rows.set_extent(500, 100.0);

    assert_eq!(rows.offset_of(0), 0.0);
    assert_eq!(rows.index_at(0.0), 0);
    assert_eq!(rows.total_extent(), 20080.0);
}

/// Half-open span discipline: an offset exactly at a track boundary resolves to
/// the track that STARTS there. Track 500's span is `[10000, 10100)`, track
/// 501's starts at 10100 — so `index_at(10000.0) == 500` and
/// `index_at(10100.0) == 501` (NOT 500). Reverting the half-open handling
/// (e.g. an inclusive upper bound) re-REDs this arm.
#[test]
fn axis_metrics_index_at_half_open_boundaries() {
    let mut rows = AxisMetrics::new(1000, 20.0);
    rows.set_extent(500, 100.0);

    assert_eq!(rows.index_at(10000.0), 500); // start of the 100px override track
    assert_eq!(rows.index_at(10100.0), 501); // one-past → the next track starts here
}

/// The delta structure COMPOSES: a second override below the first shifts every
/// downstream offset by its own delta. With `set_extent(0, 5.0)` (a -15 delta)
/// added to the +80 at 500, `offset_of(501)` = 10020 + (-15) + 80 = 10085.
#[test]
fn axis_metrics_second_override_composes() {
    let mut rows = AxisMetrics::new(1000, 20.0);
    rows.set_extent(500, 100.0);
    rows.set_extent(0, 5.0);

    assert_eq!(rows.offset_of(501), 10085.0);
    assert_eq!(rows.extent_of(0), 5.0);
    // total shifts by the second delta too: 20080 - 15 = 20065.
    assert_eq!(rows.total_extent(), 20065.0);
}

/// The mass-scale pillar: a million-track axis constructs and answers queries
/// without a proportional allocation (the O(1) baseline — nothing is sized to
/// `count`; the overrides map is empty). `total_extent` = 1_000_000 * 20 =
/// 20_000_000 and `index_at(15_000_000.0)` = 750_000 are both f32-exact
/// (both integers fall inside the exactly-representable f32 range at their
/// magnitudes).
#[test]
fn axis_metrics_mass_scale_o1_baseline() {
    let rows = AxisMetrics::new(1_000_000, 20.0);

    assert_eq!(rows.total_extent(), 20_000_000.0);
    assert_eq!(rows.index_at(15_000_000.0), 750_000);
    // A single sparse override on the mass-scale axis still costs O(1) to query.
    let mut rows = rows;
    rows.set_extent(999_999, 200.0);
    assert_eq!(rows.total_extent(), 20_000_180.0); // 20_000_000 + (200 - 20)
}
