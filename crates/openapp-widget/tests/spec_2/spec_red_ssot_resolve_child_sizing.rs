//! REGRESSION PIN (GREENED by **sizing-ssot-40**) — SOURCE-PRESENCE witness
//! for the sizing-model SSOT consolidation, entry **S4** ("The resolver SSOT:
//! one `resolve_child_sizing`, defaults as data, square vocabulary") of
//! `docs/openapp-sizing-ssot-deficiency.md`.
//!
//! Authored INTENTIONALLY RED at planning time; **sizing-ssot-40 (card S4)**
//! landed the three-part consolidation that flipped all three legs GREEN:
//! (1) DEFAULTS-AS-DATA — the one `FamilySizingDefaults` table + `fn
//! family_sizing_defaults`; (2) ONE COMPOSITION POINT — `fn
//! resolve_child_sizing`, seeded on `compose_flex_grow_shrink`, that the arena
//! callsites route through; (3) the detached path in `openapp-widgets` consumes
//! the SAME table (its local `family_default_flex` mirror is DELETED). This
//! witness now stands as the PERMANENT structural pin: any regression back to
//! scattered stamps / a re-inlined mirror re-REDs the corresponding leg.
//!
//! ## Gap (HISTORICAL — the pre-40 tree this witness was authored against)
//! Before sizing-ssot-40 the final `(grow, shrink, align_self)` for a flex
//! child was decided across ~5 disjoint places (deficiency doc S4, verified at
//! source at authoring time):
//! * `crates/openapp-widget/src/shadow.rs:7180` — `pub fn
//!   compose_flex_grow_shrink` (the existing CARD-B dual-path grow/shrink SSOT
//!   the resolver is to be seeded on) — exists, but composes ONLY grow/shrink,
//!   NOT `align_self`, and is not the single composition point.
//! * `crates/openapp-widget/src/shadow.rs:2328-2370` — the W1b LAYOUT-STYLE
//!   OVERLAY STAMP block: it stamps `size`/`min`/`max` then calls
//!   `apply_declared_flex_overrides` + `suppress_flex_on_declared_main_axis`
//!   (shadow.rs:2368-2369) as TWO separate calls — there is NO
//!   `resolve_child_sizing` here today.
//! * `crates/openapp-widget/src/shadow.rs:4011-4159` — the `C::ScrollViewport`
//!   reconciler arm: it stamps its own grow-fill default then likewise calls
//!   `apply_declared_flex_overrides` + `suppress_flex_on_declared_main_axis`
//!   (shadow.rs:4155-4156) — again NO `resolve_child_sizing`.
//! * `crates/openapp-widgets/src/flex_helper.rs:458-471` — `fn
//!   family_default_flex`, a LOCAL COPY of the per-`TaffyStyleContribution`
//!   `(grow, shrink, align_self)` family table that DUPLICATES the arena
//!   reconciler's literal stamps (`shadow.rs` FillContainer/ScrollViewport/…
//!   arms). Two hand-kept mirrors of the same table = the SSOT deficiency.
//!   Confirmed at HEAD: `grep -n 'fn resolve_child_sizing\|fn
//!   family_sizing_defaults' shadow.rs` → NONE; `grep -n 'fn
//!   family_default_flex' flex_helper.rs` → present (:458).
//!
//! ## Why a SOURCE-PRESENCE witness (and band-aid-immune)
//! S4 is a REFACTOR-to-SSOT card: it does NOT (by itself) change any committed
//! taffy child bound or painted child rect — the whole point is that both paths
//! keep solving to the SAME geometry while their `(grow, shrink, align_self)`
//! decision collapses to ONE table + ONE resolver. A behavioral test therefore
//! cannot distinguish "before" from "after" (that is exactly what the existing
//! collection-family PARITY MATRIX already locks — the behavioral guard that
//! REDs on any drift during the rewiring). So, per the sanctioned AP#15
//! SOURCE-PRESENCE idiom (same harness shape as
//! `tests/spec_red_p66_scrollviewport_size_stamp.rs`), this witness reads the
//! crate SOURCE TEXT with line-comments STRIPPED and asserts the consolidation's
//! STRUCTURE is present:
//!   (a) `openapp-widget` defines `fn resolve_child_sizing` AND `fn
//!       family_sizing_defaults` (the resolver + the defaults-as-data table).
//!   (b) BOTH the W1b overlay STAMP block AND the `C::ScrollViewport` arm ROUTE
//!       through `resolve_child_sizing` (the two arena callsites the observable
//!       names — proving the resolver is actually WIRED, not a dead fn).
//!   (c) `openapp-widgets/src/flex_helper.rs` NO LONGER defines the local `fn
//!       family_default_flex` mirror, AND references the shared
//!       `family_sizing_defaults` (proving the duplicate table was deleted in
//!       favor of the SSOT, not re-inlined under a new name).
//! Band-aid-immunity comes from the PAIRING: a dead `fn resolve_child_sizing`
//! greens (a) but NOT (b); deleting `family_default_flex` and re-inlining the
//! literal table greens the negative half of (c) but NOT its
//! `family_sizing_defaults` positive half; and any geometry drift during the
//! rewiring REDs the pre-existing collection-family parity matrix. Comments are
//! stripped before every check, so writing any of these in a COMMENT cannot
//! green it; the W1b / ScrollViewport regions are SLICED so a `resolve_child_sizing`
//! call smuggled into an UNRELATED arm cannot false-green (b).
//!
//! ## Greened by
//! sizing-ssot-40 (card S4), which landed exactly the spec'd mechanism:
//! `struct FamilySizingDefaults` + `fn family_sizing_defaults` (THE one table,
//! incl. the two named None-leaf entries pinned by
//! `unit_ssot_family_sizing_defaults_table.rs`) + `fn resolve_child_sizing`
//! (seeded on `compose_flex_grow_shrink`, absorbing the Some-gated
//! `align_self` composition + the retired `suppress_flex_on_declared_main_axis`
//! as `Csz1Policy` data) in `openapp-widget`; the W1b overlay block, the
//! `C::StructuralContainer` arm, and the `C::ScrollViewport` arm route through
//! `resolve_child_sizing`; `flex_helper.rs::family_default_flex` is DELETED,
//! with `EphemeralChild::of` / `constrain_child_ephemeral` consuming the shared
//! `family_sizing_defaults` / `resolve_child_sizing` instead.
//!
//! ## AP#18 revert-replay (verified at the sizing-ssot-40 landing)
//! Reverting ANY leg re-REDs its assertion, and the legs are independent:
//! dropping the resolver/table definitions re-REDs (a); restoring the two
//! separate `apply_declared_flex_overrides` +
//! `suppress_flex_on_declared_main_axis` callsites (removing the
//! `resolve_child_sizing` call) re-REDs (b); restoring the local
//! `family_default_flex` mirror re-REDs (c). A dead-fn band-aid (define
//! `resolve_child_sizing` but never wire it) leaves (b) RED, so the witness
//! cannot be false-greened without the real routing.
//!
//! ## DO NOT delete / DO NOT #[ignore]
//! This is now a STANDING regression pin for the SSOT structure. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions —
//! a leg going RED means the consolidation regressed (scattered stamps, an
//! un-routed callsite, or a re-inlined detached mirror). If the W1b /
//! `C::ScrollViewport` / `C::IntrinsicLeaf` anchors move, RE-ANCHOR the
//! slices; do not delete.
//!
//! Registry → docs/build/sizing-ssot/INDEX.md (RED-test registry, entry S4).
//!
//! House convention: dependency-free (std-only), ungated, always runs — the
//! same shape as `tests/spec_red_p66_scrollviewport_size_stamp.rs`.

use std::fs;
use std::path::PathBuf;

/// Path to this crate's manifest dir (`crates/openapp-widget`).
fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Read a file under this (`openapp-widget`) crate's `src/` directory. Panics
/// with a re-anchoring hint if the file moved.
fn widget_src_file(rel: &str) -> String {
    let path = manifest_dir().join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Read a file under the SIBLING `openapp-widgets` crate's `src/` directory
/// (the detached-path consumer). Panics with a re-anchoring hint if it moved.
fn widgets_src_file(rel: &str) -> String {
    let path = manifest_dir()
        .join("..")
        .join("openapp-widgets")
        .join("src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "sibling openapp-widgets/src/{rel} must be readable at {}: {e} — if \
             the detached-path helper moved, RE-ANCHOR this witness; do NOT \
             delete it.",
            path.display()
        )
    })
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune:
/// writing the required definition/call/deletion in a COMMENT cannot green
/// these tests, and a stale doc-comment mention of `family_default_flex` cannot
/// false-RED the deletion check.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so the assertions are
/// insensitive to line-wrapping / indentation (e.g. a `pub fn` head or a call
/// that rustfmt wrapped across lines).
fn squash_ws(src: &str) -> String {
    src.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `strip_comment_lines` + `squash_ws` in one step — the canonical normalized
/// form every assertion checks against.
fn normalize(src: &str) -> String {
    squash_ws(&strip_comment_lines(src))
}

/// Slice `src` from the first occurrence of `start_marker` up to (not
/// including) the next occurrence of `end_marker`; to end-of-input if the end
/// marker never appears. Panics with a re-anchoring hint if the start marker is
/// gone — pin TODAY's anchors; a rename must re-anchor, not delete.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in {file} — the region \
             this SPEC-RED sizing-ssot resolve_child_sizing witness pins was \
             renamed or moved. Re-anchor the witness to the new shape; do NOT \
             delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// The COMBINED normalized source in which the resolver + table definitions may
/// land. The plan places them "in shadow.rs (or a new sizing.rs module)", so we
/// search BOTH `shadow.rs` and (if present) `sizing.rs` — the definitions live
/// in the `openapp-widget` crate either way, and the witness must be greenable
/// by the sanctioned mechanism regardless of the module-placement choice.
fn widget_defs_source() -> String {
    let mut combined = widget_src_file("shadow.rs");
    let sizing_path = manifest_dir().join("src").join("sizing.rs");
    if let Ok(sizing) = fs::read_to_string(&sizing_path) {
        combined.push('\n');
        combined.push_str(&sizing);
    }
    normalize(&combined)
}

/// Slice the W1b LAYOUT-STYLE OVERLAY STAMP block (normalized): from its comment
/// banner `W1b — LAYOUT-STYLE OVERLAY STAMP` up to the next region banner
/// `(4b-proxy) PIN A SPLIT BOUNDARY` (the Phase 7.1 T4-b block that immediately
/// follows). Pre-40 this block ended with the TWO separate calls
/// `apply_declared_flex_overrides(&mut style, &ls)` +
/// `suppress_flex_on_declared_main_axis(&mut style, &ls, parent_main_axis)`;
/// sizing-ssot-40 collapsed them into the `resolve_child_sizing` route this
/// pin now guards.
fn w1b_overlay_block() -> String {
    let shadow_rs = widget_src_file("shadow.rs");
    let block = slice_between(
        &shadow_rs,
        "shadow.rs",
        "W1b — LAYOUT-STYLE OVERLAY STAMP",
        "(4b-proxy) PIN A SPLIT BOUNDARY",
    );
    normalize(block)
}

/// Slice the `C::ScrollViewport` match arm (normalized): from the arm head
/// `C::ScrollViewport {` up to the next arm head `C::IntrinsicFill =>`.
/// Pinning the ARM (not the whole file) makes assertion (b) band-aid-immune to a
/// `resolve_child_sizing` call smuggled into an UNRELATED arm.
fn scrollviewport_arm() -> String {
    let shadow_rs = widget_src_file("shadow.rs");
    let arm = slice_between(
        &shadow_rs,
        "shadow.rs",
        "C::ScrollViewport {",
        "C::IntrinsicFill =>",
    );
    normalize(arm)
}

// ─────────────────────────────────────────────────────────────────────────
// (a) DEFAULTS-AS-DATA + ONE COMPOSITION POINT: the resolver and the
//     family-defaults table are DEFINED in openapp-widget.
// ─────────────────────────────────────────────────────────────────────────

// GUARD(S4, resolver + table definitions): `openapp-widget` must define BOTH
// `fn resolve_child_sizing` (the single `(grow, shrink, align_self)` composition
// point, seeded on `compose_flex_grow_shrink`) AND `fn family_sizing_defaults`
// (the one defaults-as-data table returning `FamilySizingDefaults`). Was RED
// pre-40 (neither existed — the decision was scattered across the W1b overlay,
// the arm literals, and `flex_helper::family_default_flex`); GREEN since
// sizing-ssot-40 landed the resolver + table, and re-REDs if they are dropped.
#[test]
fn openapp_widget_defines_resolver_and_family_defaults_table() {
    let src = widget_defs_source();

    // SANITY: the seed the resolver is built on must exist so this cannot
    // vacuous-pass against a gutted file.
    assert!(
        src.contains("fn compose_flex_grow_shrink"),
        "SANITY: `fn compose_flex_grow_shrink` (the CARD-B grow/shrink SSOT the \
         resolver is seeded on) is not present in openapp-widget src — the file \
         was gutted or the anchor moved. Re-anchor this witness; do NOT let it \
         vacuous-green."
    );

    let defines_resolver = src.contains("fn resolve_child_sizing");
    let defines_table = src.contains("fn family_sizing_defaults");

    assert!(
        defines_resolver && defines_table,
        "CONTRACT (sizing-ssot-40 / S4, gap shadow.rs:7180 + scattered family \
         literals): `openapp-widget` must define the SSOT pair — `fn \
         resolve_child_sizing` (the ONE composition point for `(grow, shrink, \
         align_self)`, seeded on `compose_flex_grow_shrink`) AND `fn \
         family_sizing_defaults` (the ONE defaults-as-data table, returning \
         `FamilySizingDefaults`). Searched shadow.rs (+ sizing.rs if present), \
         comments stripped. CURRENT STATE: defines resolve_child_sizing = {r}; \
         defines family_sizing_defaults = {t}. Both are greenfield today — the \
         sizing decision is scattered across the W1b overlay, the reconciler-arm \
         literals, and `flex_helper::family_default_flex`.",
        r = defines_resolver,
        t = defines_table,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (b) ONE COMPOSITION POINT, WIRED: the two arena callsites the observable
//     names ROUTE THROUGH `resolve_child_sizing`.
// ─────────────────────────────────────────────────────────────────────────

// GUARD(S4, callsites routed): the W1b overlay STAMP block AND the
// `C::ScrollViewport` arm must each ROUTE the child's `(grow, shrink,
// align_self)` decision through `resolve_child_sizing` — the sizing-ssot-40
// replacement for the pre-40 two separate `apply_declared_flex_overrides` +
// `suppress_flex_on_declared_main_axis` calls. This is the band-aid-immunity
// half of (a): a dead `fn resolve_child_sizing` greens (a) but leaves BOTH
// these regions un-routed. Was RED pre-40; GREEN since the routing landed, and
// re-REDs if either region is un-routed.
#[test]
fn w1b_overlay_and_scrollviewport_arm_route_through_resolve_child_sizing() {
    let w1b = w1b_overlay_block();
    let arm = scrollviewport_arm();

    // SANITY: confirm we sliced the real regions (stable tokens that survive the
    // S4 rewiring) so an anchor move cannot vacuous-pass.
    assert!(
        w1b.contains("layout_overlay_applies"),
        "SANITY: the sliced W1b overlay block does not contain its \
         `layout_overlay_applies` gate — the region was refactored or the anchor \
         moved. Re-anchor this witness; do NOT let it vacuous-green. Sliced W1b \
         block = {w1b:?}"
    );
    assert!(
        arm.contains("viewport"),
        "SANITY: the sliced `C::ScrollViewport` arm does not contain its \
         viewport clip-box size selection — the arm was refactored or the anchor \
         moved. Re-anchor this witness; do NOT let it vacuous-green. Sliced arm \
         = {arm:?}"
    );

    let w1b_routes = w1b.contains("resolve_child_sizing");
    let arm_routes = arm.contains("resolve_child_sizing");

    assert!(
        w1b_routes && arm_routes,
        "CONTRACT (sizing-ssot-40 / S4, gap shadow.rs:2368-2369 + 4155-4156): the \
         W1b LAYOUT-STYLE OVERLAY STAMP block AND the `C::ScrollViewport` \
         reconciler arm must each ROUTE the child's `(grow, shrink, align_self)` \
         decision through the SSOT `resolve_child_sizing` — retiring the two \
         separate `apply_declared_flex_overrides` + \
         `suppress_flex_on_declared_main_axis` calls into the resolver. A dead \
         `fn resolve_child_sizing` that no callsite invokes does NOT satisfy this. \
         CURRENT STATE: W1b block routes = {w}; ScrollViewport arm routes = {a}. \
         (Comments stripped, whitespace squashed, each region sliced; only a \
         `resolve_child_sizing` reference WITHIN the region counts.)",
        w = w1b_routes,
        a = arm_routes,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (c) flex_helper keeps no local family mirror and no detached resolver: the
// connected solve's arena table routes (pinned above) are the only sizing path.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn flex_helper_deletes_local_mirror_and_consumes_shared_table() {
    let source = widgets_src_file("flex_helper.rs");
    let ast = syn::parse_file(&source).unwrap();
    assert!(
        !ast.items
            .iter()
            .any(|item| matches!(item, syn::Item::Fn(f) if f.sig.ident == "family_default_flex")),
        "local family mirror must stay retired"
    );
    // Heat 3 / U5-1 c — the detached flex glue (its pure constraint resolver
    // `constrain_child_ephemeral` and the `lay_out_flex*` drivers) went with
    // `Renderable::layout`; the connected solve composes child sizing through
    // `resolve_child_sizing` itself.
    assert!(!ast.items.iter().any(|item| matches!(item, syn::Item::Fn(f)
        if ["constrain_child_ephemeral", "constrain_child_for_flex", "lay_out_flex", "lay_out_flex_with_rects"].iter().any(|n| f.sig.ident == n))),
        "the detached flex resolver / drivers must stay retired");
    assert!(!ast.items.iter().any(|item| match item {
        syn::Item::Impl(item) if matches!(&*item.self_ty, syn::Type::Path(p) if p.path.is_ident("EphemeralChild")) =>
            item.items.iter().any(|member| matches!(member,syn::ImplItem::Fn(f) if f.sig.ident == "of")), _ => false,
    }), "the retired pending-widget placement producer must not return");
}
