//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.6 (Umbrella
//! reachability, Tier 2), stream **A — Layout sizing** (the `Sizable` trait).
//!
//! **EXPECTED TO FAIL until phase6.6 A4 (Container/Row/Column retrofit) lands the
//! single-`sizing` retrofit** — each of `Container` / `Row` / `Column` carries ONE
//! `sizing: Sizing` (`openapp_widget::Sizing`) field, an `impl Sizable for <T>`
//! block, and a `layout_style` delegate that routes through
//! `Sizable::into_layout_style(self)`; AND the prior ad-hoc
//! `min_width: Option<Dimension>` / `min_height` / `max_width` / `max_height`
//! per-field declarations are GONE (SUBSUMED by the single sizing field, not
//! duplicated alongside it).
//!
//! # Gap (file:line — re-derived comment-stripped on the current tree @ HEAD
//! `c6f915ba98432874ad3292574fc32d63305cf9bf`)
//!
//! At this base ref the three structural widgets each carry the OLD ad-hoc
//! `Option<Dimension>` sizing fields and a hand-rolled `layout_style()` that
//! constructs a `LayoutStyle` literal — there is NO `sizing` field, NO `Sizable`
//! impl, NO `Sizing` alias anywhere in the workspace:
//!   - `crates/openapp-widgets/src/container.rs:232,236,240,244` declare
//!     `min_width: Option<Dimension>` / `min_height` / `max_width` / `max_height`
//!     as four loose struct fields; `container.rs:828-836` hand-builds a
//!     `LayoutStyle { margin, min_width, min_height, max_width, max_height }`;
//!   - `crates/openapp-widgets/src/row.rs:75,77,79,81` + `row.rs:367-375` — same
//!     loose fields + same hand-rolled `layout_style()`;
//!   - `crates/openapp-widgets/src/column.rs:89,91,93,95` + `column.rs:469-477` —
//!     ditto;
//!   - `trait Sizable` / `impl Sizable` / `pub type Sizing` / `sizing: Sizing`
//!     are ABSENT crate-wide (`grep -rn 'Sizable\|pub type Sizing' crates/` is
//!     EMPTY — verified greenfield); the new `crates/openapp-widget/src/sizable.rs`
//!     does not exist yet, and `openapp-widget/src/lib.rs:168` re-exports
//!     `LayoutStyle` but NOT `Sizable` / `Sizing`.
//! All citations re-derived comment-stripped (AP#15 idiom — a rustdoc MENTION of
//! `Sizable` / `sizing` must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield trait +
//! field retrofit with no symbol to link against yet (direct precedents in THIS
//! crate: `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`,
//! `tests/spec_red_p61_stack_api.rs`). Referencing `Sizable` / the `sizing` field
//! in test code today would be an E0432/E0609 *compile* error — a setup failure,
//! NOT a right-reason runtime RED. So this guard reads the three target source
//! files as TEXT via `std::fs`, STRIPS line + block comments (so a doc-comment
//! occurrence of `Sizable` / `sizing` cannot false-green), NORMALIZES whitespace
//! (robust to rustfmt wrapping), and asserts the EXACT spec'd shape is present at
//! each of the three files. A missing target file reads as `""` (NOT
//! `.expect()`-ed) so every failure lands at its OWN genuine source-presence
//! claim, never a panic/missing-file setup error. The file references only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it COMPILES today and FAILS today.
//!
//! ## The SUBSUMPTION pin (the false-green this kills)
//!
//! A naive "did they add a `sizing` field?" check would GREEN even if a maker
//! ADDED the new field while LEAVING the four old `min_width: Option<Dimension>`
//! / `max_*` fields in place — duplicated sizing state, two sources of truth, the
//! exact bug the retrofit exists to remove (per INDEX "Container/Row/Column
//! retrofit = net code REDUCTION — delete loose fields"). So each per-file test
//! asserts BOTH: (1) the NEW shape is present (one `sizing: Sizing` field + an
//! `impl Sizable for <T>` block + a `layout_style` delegate routing through
//! `Sizable::into_layout_style`), AND (2) the OLD `min_width: Option<Dimension>`
//! field DECLARATION is ABSENT — proving subsumption, not duplication. The
//! absence assertion targets the field-DECL form (`min_width : Option < Dimension
//! >`, ws-normalized), NOT the builder method `fn min_width(...)` (which the
//! INDEX keeps, re-pointed at `Sizable::min_width`), so a surviving public
//! `min_width(Dimension)` builder does not false-RED the absence claim.
//!
//! The genuine BEHAVIORAL observables for this stream (a `.width(Px)` definite
//! size is clamped by `.max_width`; a leaf widget's `layout_style` override
//! reaches the reconciler; the ScrollArea viewport-arm collapse; an unset sizing
//! is byte-identical to HEAD) are authored by the EXECUTION maker once the
//! `Sizable` symbols + the `LayoutStyle.width/height` fields exist (the
//! reachable-API precondition AP#15 requires) — see card A8. This witness guards
//! the structural SUBSUMPTION so the retrofit can't land as duplication or be
//! partially applied to only one of the three widgets.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **A4** (Container/Row/Column retrofit), atop A3 (the `Sizable` trait +
//! `pub type Sizing = LayoutStyle` alias in NEW `openapp-widget/src/sizable.rs`),
//! greens this by, for EACH of container.rs / row.rs / column.rs:
//!   - replacing the four `min_*/max_* : Option<Dimension>` struct fields with a
//!     SINGLE `sizing: Sizing` (`openapp_widget::Sizing`) field;
//!   - adding `impl Sizable for <T> { fn sizing(&self) -> &Sizing { &self.sizing }
//!     fn sizing_mut(&mut self) -> &mut Sizing { &mut self.sizing } }`;
//!   - reducing `layout_style()` to the one-line delegate
//!     `fn layout_style(&self) -> openapp_widget::LayoutStyle {
//!     openapp_widget::Sizable::into_layout_style(self) }` (re-using the EXISTING
//!     `Widget::layout_style` hook — ZERO new runtime-dispatched trait methods,
//!     the binding Phase-6.6 cross-cutting constraint).
//! Reverting the A4 retrofit on ANY of the three files (re-introducing the loose
//! `min_width: Option<Dimension>` decl, or dropping the `sizing` field / `Sizable`
//! impl / the `into_layout_style` delegate) re-REDs the corresponding assertion
//! below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card A4 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream A — Layout sizing,
//! card A4). Sibling shapes: `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning the empty string if it does not exist yet (a missing file IS an
/// absence the gap asserts; never `.expect()`/`panic!` — so a failure lands at a
/// genuine source-presence claim, not a setup panic).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of `Sizable` /
/// `sizing` / `min_width` can NOT false-green (or false-RED) a source-presence
/// guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize Rust punctuation + whitespace so the matchers below are robust to
/// HOWEVER rustfmt writes the tokens. `split_whitespace().join(" ")` alone only
/// collapses EXISTING whitespace — it does NOT pad punctuation, so
/// `Option<Dimension>` (tight) and `Option < Dimension >` (spaced) would NOT
/// compare equal. So we first surround `:` `<` `>` (and the `::` path sep) with
/// spaces, THEN collapse whitespace runs — yielding a single canonical spelling
/// (`Option < Dimension >`, `sizing : Sizing`, `Sizable :: into_layout_style`)
/// regardless of the source's spacing.
fn normalize_ws(s: &str) -> String {
    let padded = s
        .replace("::", " :: ")
        .replace(':', " : ") // turns the `::` placeholder back; re-padded below
        .replace('<', " < ")
        .replace('>', " > ");
    // The `:`-pad split the `::` markers we just made (`" :: "` -> `"  :  :  "`);
    // re-collapse to the canonical `::` by joining tokens then fixing `: :`.
    let joined = padded.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.replace(": :", "::")
}

/// Comment-stripped + token-normalized source for a widget-crate `src/<file>`.
fn widget_src(rel: &str) -> String {
    normalize_ws(&strip_comments(&read_rel(rel)))
}

/// True iff the comment-stripped, token-normalized `code` declares a single
/// `sizing: Sizing` struct field (accepts either the bare alias `sizing : Sizing`
/// or the path-qualified `sizing : openapp_widget :: Sizing`).
fn has_sizing_field(code: &str) -> bool {
    code.contains("sizing : LayoutStyle") || code.contains("sizing : openapp_widget :: LayoutStyle")
}

/// True iff `code` contains an `impl Sizable for <ty>` block (the trait may be
/// bare `Sizable` or path-qualified `openapp_widget :: Sizable`).
fn has_sizable_impl(code: &str, ty: &str) -> bool {
    code.contains(&format!("impl Sizable for {ty}"))
        || code.contains(&format!("impl openapp_widget :: Sizable for {ty}"))
}

/// True iff `code` routes `layout_style` through `Sizable::into_layout_style`
/// (the delegate form — bare or path-qualified call).
fn layout_style_delegates(code: &str) -> bool {
    code.contains("Sizable :: into_layout_style")
        || code.contains("openapp_widget :: Sizable :: into_layout_style")
}

/// True iff `code` STILL declares the OLD loose `min_width : Option<Dimension>`
/// STRUCT FIELD (the subsumed state). Targets the field-DECL form — NOT the
/// builder method `fn min_width(...)`, which the retrofit KEEPS (re-pointed at
/// `Sizable::min_width`). Accepts the bare `Option < Dimension >` and the
/// path-qualified `Option < openapp_style :: Dimension >` spellings.
fn has_old_min_width_field(code: &str) -> bool {
    code.contains("min_width : Option < Dimension >")
        || code.contains("min_width : Option < openapp_style :: Dimension >")
}

// ---------------------------------------------------------------------------
// Container — src/container.rs
// ---------------------------------------------------------------------------

#[test]
fn container_carries_single_sizing_field_and_sizable_impl() {
    let code = widget_src("src/container.rs");
    assert!(
        has_sizing_field(&code),
        "container.rs must carry a SINGLE `sizing: LayoutStyle` (`openapp_widget::LayoutStyle`) \
         struct field (card A4 retrofit). Today it carries four loose \
         `min_width/min_height/max_width/max_height: Option<Dimension>` fields \
         (container.rs:232,236,240,244) and NO `sizing` field — RED until A4 lands."
    );
    assert!(
        has_sizable_impl(&code, "Container"),
        "container.rs must add an `impl Sizable for Container` block exposing \
         `sizing()` / `sizing_mut()` (card A4, atop the A3 `Sizable` trait). Absent \
         today — RED until A4 lands."
    );
    assert!(
        layout_style_delegates(&code),
        "container.rs `layout_style()` must DELEGATE through \
         `Sizable::into_layout_style(self)` (card A4 — re-using the EXISTING \
         `Widget::layout_style` hook, zero new runtime trait methods). Today it \
         hand-builds a `LayoutStyle {{ margin, min_width, .. }}` literal \
         (container.rs:828-836) — RED until A4 lands."
    );
}

#[test]
fn container_old_loose_min_width_field_is_subsumed() {
    let code = widget_src("src/container.rs");
    assert!(
        !has_old_min_width_field(&code),
        "container.rs must DROP the old loose `min_width: Option<Dimension>` STRUCT \
         FIELD — the single `sizing: LayoutStyle` field SUBSUMES it (INDEX: \
         'Container/Row/Column retrofit = net code REDUCTION — delete loose \
         fields'). The decl is still present at container.rs:232, proving the \
         field is NOT yet subsumed. RED until A4 retrofits the field. (The PUBLIC \
         builder `fn min_width(Dimension)` is KEPT — re-pointed at \
         `Sizable::min_width` — and is deliberately NOT what this asserts absent.)"
    );
}

// ---------------------------------------------------------------------------
// Row — src/row.rs
// ---------------------------------------------------------------------------

#[test]
fn row_carries_single_sizing_field_and_sizable_impl() {
    let code = widget_src("src/row.rs");
    let shared = widget_src("src/flex_config.rs");
    assert!(code.contains("flex : crate :: flex_config :: FlexConfig"));
    assert!(
        !has_sizing_field(&code),
        "sizing must not be duplicated on the host"
    );
    assert!(code.contains("&self.flex.sizing") && code.contains("&mut self.flex.sizing"));
    assert!(
        has_sizing_field(&shared),
        "row.rs must carry a SINGLE `sizing: LayoutStyle` (`openapp_widget::LayoutStyle`) \
         struct field (card A4 retrofit). Today it carries four loose \
         `min_width/min_height/max_width/max_height: Option<Dimension>` fields \
         (row.rs:75,77,79,81) and NO `sizing` field — RED until A4 lands."
    );
    assert!(
        has_sizable_impl(&code, "Row"),
        "row.rs must add an `impl Sizable for Row` block exposing `sizing()` / \
         `sizing_mut()` (card A4, atop the A3 `Sizable` trait). Absent today — RED \
         until A4 lands."
    );
    assert!(
        layout_style_delegates(&code),
        "row.rs `layout_style()` must DELEGATE through \
         `Sizable::into_layout_style(self)` (card A4 — re-using the EXISTING \
         `Widget::layout_style` hook, zero new runtime trait methods). Today it \
         hand-builds a `LayoutStyle {{ margin, min_width, .. }}` literal \
         (row.rs:367-375) — RED until A4 lands."
    );
}

#[test]
fn row_old_loose_min_width_field_is_subsumed() {
    let code = widget_src("src/row.rs");
    assert!(
        !has_old_min_width_field(&code),
        "row.rs must DROP the old loose `min_width: Option<Dimension>` STRUCT FIELD \
         — the single `sizing: LayoutStyle` field SUBSUMES it (INDEX: net code \
         REDUCTION — delete loose fields). The decl is still present at row.rs:75, \
         proving the field is NOT yet subsumed. RED until A4 retrofits the field. \
         (The PUBLIC builder `fn min_width(Dimension)` is KEPT and is deliberately \
         NOT what this asserts absent.)"
    );
}

// ---------------------------------------------------------------------------
// Column — src/column.rs
// ---------------------------------------------------------------------------

#[test]
fn column_carries_single_sizing_field_and_sizable_impl() {
    let code = widget_src("src/column.rs");
    let shared = widget_src("src/flex_config.rs");
    assert!(code.contains("flex : crate :: flex_config :: FlexConfig"));
    assert!(
        !has_sizing_field(&code),
        "sizing must not be duplicated on the host"
    );
    assert!(code.contains("&self.flex.sizing") && code.contains("&mut self.flex.sizing"));
    assert!(
        has_sizing_field(&shared),
        "column.rs must carry a SINGLE `sizing: LayoutStyle` (`openapp_widget::LayoutStyle`) \
         struct field (card A4 retrofit). Today it carries four loose \
         `min_width/min_height/max_width/max_height: Option<Dimension>` fields \
         (column.rs:89,91,93,95) and NO `sizing` field — RED until A4 lands."
    );
    assert!(
        has_sizable_impl(&code, "Column"),
        "column.rs must add an `impl Sizable for Column` block exposing `sizing()` \
         / `sizing_mut()` (card A4, atop the A3 `Sizable` trait). Absent today — \
         RED until A4 lands."
    );
    assert!(
        layout_style_delegates(&code),
        "column.rs `layout_style()` must DELEGATE through \
         `Sizable::into_layout_style(self)` (card A4 — re-using the EXISTING \
         `Widget::layout_style` hook, zero new runtime trait methods). Today it \
         hand-builds a `LayoutStyle {{ margin, min_width, .. }}` literal \
         (column.rs:469-477) — RED until A4 lands."
    );
}

#[test]
fn column_old_loose_min_width_field_is_subsumed() {
    let code = widget_src("src/column.rs");
    assert!(
        !has_old_min_width_field(&code),
        "column.rs must DROP the old loose `min_width: Option<Dimension>` STRUCT \
         FIELD — the single `sizing: LayoutStyle` field SUBSUMES it (INDEX: net code \
         REDUCTION — delete loose fields). The decl is still present at \
         column.rs:89, proving the field is NOT yet subsumed. RED until A4 \
         retrofits the field. (The PUBLIC builder `fn min_width(Dimension)` is \
         KEPT and is deliberately NOT what this asserts absent.)"
    );
}
