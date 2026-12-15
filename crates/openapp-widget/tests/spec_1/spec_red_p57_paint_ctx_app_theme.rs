//! GREEN — pins the `PaintCtx.app_theme` paint-side carrier (phase5.7 p57-04, RE-DERIVED
//! by `with_theme` C5 §B6 to the owned `Rc<Theme>` shape).
//!
//! # What this pins
//! Phase 5.7 (Color Wiring) decision **D4** (`docs/build/phase5.7-ColorWiring/DECISIONS.md`
//! §2 D4) specifies that the per-window `Runtime` threads the RESOLVED app `Theme` to
//! paint so control palettes (`buttons`/`text_field`/`dialog`) reach the widgets. The
//! paint-side seam is a `PaintCtx` field + accessor on `openapp-widget`'s `PaintCtx`.
//!
//! **`with_theme` C5 (§B6) flip.** The field was originally the p57-04
//! `Option<&'a Theme>` optional borrow; C5 flipped it to an OWNED `Rc<Theme>` so the C6
//! `with_theme` scope bracket can `std::mem::replace` `ctx.app_theme` per node (a `&'a`
//! borrow is E0597 against the invariant `'a`). The accessor signature is UNCHANGED:
//!
//! ```text
//! pub struct PaintCtx<'a> {
//!     ...
//!     pub app_theme: Rc<Theme>,   // owned; funnels seed Rc::new(Theme::light())
//!     ...
//! }
//! impl<'a> PaintCtx<'a> {
//!     pub fn app_theme(&self) -> &openapp_style::Theme { &self.app_theme }  // one-line borrow
//! }
//! ```
//!
//! The field MUST be `app_theme: Rc<Theme>` (owned, required — no `Option`; the
//! `PaintCtx::new` / `new_with_damage` funnels seed `Rc::new(Theme::light())`, a
//! fully-resolved default, so the ~230 existing call sites are UNCHANGED), and the
//! accessor MUST be `fn app_theme(&self) -> &openapp_style::Theme` (a plain field borrow
//! now the `LazyLock` default moved into the funnels — paint stays a single branch-free
//! read `ctx.app_theme().buttons.primary`). This is the paint-side anchor p57-05/06/07 read.
//!
//! # The gap (ground-truth verified on this tree, branch phase5.7 worktree)
//! `crates/openapp-widget/src/paint.rs:61` declares `pub struct PaintCtx<'a>` with fields
//! `painter` / `theme: &'a ComputedStyle` / `scale_factor` / `direction` / `damage_rect` /
//! `widget_id` / `arena` / `widget_bounds` / `window_id` / `drop_queue` — **and NO
//! `app_theme` field**. The `impl<'a> PaintCtx<'a>` block (`paint.rs:172`) exposes
//! `new` / `new_with_damage` / `with_window_id` / `widget_bounds(&self, …)` /
//! `iter_widget_bounds` / `queue_drop` / `window_id` — **and NO `app_theme(&self)`
//! accessor**. A grep for `app_theme` in `crates/openapp-widget/src/paint.rs` returns
//! ZERO hits. The full rich half of `Theme` (`buttons`/`primary`/`error`/sub-themes)
//! therefore has no paint-side carrier today (DECISIONS.md §1 "the entire rich half of
//! `Theme` is dead").
//!
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! `PaintCtx.app_theme` (field + accessor) is an ABSENT-but-specified API. A behavioral
//! RED that *reads* `ctx.app_theme()` cannot COMPILE (the symbol does not exist), so it
//! could never run to assert a downstream observable. Per the source-presence spec_red
//! idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests on `main` are the point";
//! precedent `crates/openapp-widgets/tests/spec_3/spec_red_p5_3_dynamic_api.rs` and
//! `spec_red_runtime_scale_factor.rs`) this witness reads the crate SOURCE at runtime via
//! `std::fs::read_to_string`, STRIPS `//` + `/* */` comments first (so a doc-comment or
//! comment MENTION of `app_theme` — there are several in THIS file's spec text and will be
//! in the production doc-comments — cannot false-GREEN it), and asserts the FULL spec'd
//! field + accessor signatures are present. It references no crate symbols (only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`) so it COMPILES today, and it FAILS today at
//! the genuine presence assertion because the API is genuinely absent — NOT a compile
//! error, NOT a missing-file panic (the source reader below is defensive: an absent file
//! yields an empty string so the assertion fails with a clear message, never an `unwrap`
//! panic).
//!
//! # AP#18 revert-replay
//! These assertions are GREEN against the landed `PaintCtx.app_theme: Rc<Theme>` field +
//! the `fn app_theme(&self) -> &openapp_style::Theme` accessor (plus the Runtime
//! `Rc<RefCell<Rc<Theme>>>` cell + `subscribe_theme` `Rc::new` write + `Runtime::paint`
//! `Rc::clone` snapshot). Reverting the C5 flip (restoring the field to
//! `Option<&'a Theme>`) or deleting the field/accessor from
//! `crates/openapp-widget/src/paint.rs` must RE-RED this witness — that is the falsifiable
//! acceptance gate, the band-aid-immune part: the assertion tracks the genuine API
//! presence + shape, not a proxy. Comment-stripping ensures it cannot be greened by a
//! doc-comment mention alone.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. It positively pins the load-bearing paint-side theme carrier's shape — it
//! is the falsifiable gate for the p57-04 wiring + the C5 owned-`Rc` flip.
//!
//! # Registry
//! docs/build/phase5.7-ColorWiring/INDEX.md

use std::fs;
use std::path::Path;

/// Read an `openapp-widget` source file (relative to this crate's `src/`). An ABSENT
/// file yields an EMPTY string (NOT a panic) so a refactor that moves `paint.rs` fails
/// the downstream presence assertion with a clear message rather than an `unwrap` panic
/// (right-reason RED discipline: fail at the assertion, never at setup).
fn src_or_empty(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of `app_theme` cannot false-GREEN the presence
/// assertions. Simple two-state scanner — sufficient for signature matching (it does not
/// need to be a full lexer; it only over-strips inside string literals, which these
/// signatures contain none of).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is robust
/// to formatting / line-wrapping / multi-line attribute placement in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of `crates/openapp-widget/src/paint.rs`.
fn paint_rs_norm() -> String {
    normalize_ws(&strip_comments(&src_or_empty("paint.rs")))
}

// ─────────────────────────────────────────────────────────────────────────
// SPEC-RED(phase5.7 p57-04, DECISIONS.md §2 D4): the `app_theme` FIELD
// ─────────────────────────────────────────────────────────────────────────

// `PaintCtx<'a>` must gain `pub app_theme: Option<&'a Theme>` — the optional borrow of
// the resolved app `Theme`, defaulted `None` in the constructors (mirroring
// `widget_bounds: Option<&'a WidgetBounds>` at paint.rs:128). Absent today; greens when
// the p57-04 card adds the field.
#[test]
fn paint_ctx_has_app_theme_field() {
    let norm = paint_rs_norm();

    // Right-reason guard: distinguish "file absent / moved" from a present-but-absent
    // field, so a setup gap reads as a clear message rather than a confusing miss.
    assert!(
        !norm.is_empty(),
        "phase5.7 p57-04: crates/openapp-widget/src/paint.rs is unreadable/empty — \
         the file declaring `pub struct PaintCtx<'a>` (paint.rs:61) was moved or renamed. \
         Re-anchor this witness to the new location; do NOT delete it."
    );

    // Precondition: pin the right struct (PaintCtx<'a> must still exist in this file).
    assert!(
        norm.contains("pub struct PaintCtx<'a>"),
        "precondition (phase5.7 p57-04): crates/openapp-widget/src/paint.rs must declare \
         `pub struct PaintCtx<'a>` (today at paint.rs:61). The struct this witness pins \
         the new `app_theme` field on was renamed/moved — re-anchor, do NOT delete."
    );

    // FULL spec'd field (comment-stripped, whitespace-normalized source).
    // **with_theme C5 (§B6) RE-DERIVATION** — the field was flipped from the p57-04
    // `Option<&'a Theme>` optional-borrow to an OWNED `Rc<Theme>`: the `with_theme` scope
    // bracket (C6) re-points `ctx.app_theme` per node via `std::mem::replace`, which a
    // `&'a` borrow cannot express (E0597 — `PaintCtx<'a>` is invariant in `'a`). This
    // witness now pins the NEW contract positively: `app_theme: Rc<Theme>` (owned,
    // required — no `Option`). Accept the bare-`Rc<Theme>` and fully-qualified
    // `Rc<openapp_style::Theme>` / `std::rc::Rc<…>` spellings; a bare `app_theme`
    // substring in a comment cannot satisfy this because comments are stripped first.
    let has_field = norm.contains("app_theme: Rc<Theme>")
        || norm.contains("app_theme: Rc<openapp_style::Theme>")
        || norm.contains("app_theme: std::rc::Rc<Theme>")
        || norm.contains("app_theme: std::rc::Rc<openapp_style::Theme>")
        // `#[doc(hidden)] pub app_theme: …` — the attribute may precede `pub` after
        // whitespace-normalization; the `pub `-prefixed forms below catch that too.
        || norm.contains("pub app_theme: Rc<Theme>")
        || norm.contains("pub app_theme: Rc<openapp_style::Theme>")
        || norm.contains("pub app_theme: std::rc::Rc<Theme>")
        || norm.contains("pub app_theme: std::rc::Rc<openapp_style::Theme>");
    assert!(
        has_field,
        "with_theme C5 (§B6), re-derived from phase5.7 p57-04 (DECISIONS.md §2 D4): \
         `pub struct PaintCtx<'a>` (crates/openapp-widget/src/paint.rs) must carry an \
         `app_theme: Rc<Theme>` field (private, read through `PaintCtx::app_theme()`) — the OWNED resolved-app-`Theme` `Rc` the \
         runtime snapshots into paint (was `Option<&'a Theme>`; flipped so the C6 \
         `with_theme` scope bracket can `std::mem::replace` it per node — a `&'a` borrow \
         is E0597 against the invariant `'a`). The `PaintCtx::new` / `new_with_damage` \
         funnels seed `Rc::new(Theme::light())` so the existing call sites stay churn-free. \
         The comment-stripped field is absent or divergent. AP#18: reverting the `Rc` flip \
         (restoring `Option<&'a Theme>`) or deleting the field re-REDs this witness."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// SPEC-RED(phase5.7 p57-04, DECISIONS.md §2 D4): the `app_theme()` ACCESSOR
// ─────────────────────────────────────────────────────────────────────────

// `impl<'a> PaintCtx<'a>` must gain `fn app_theme(&self) -> &openapp_style::Theme` — the
// branch-free single-read accessor that returns the `Some` borrow or falls back to a
// `LazyLock<Theme>` default (so paint reads `ctx.app_theme().buttons.primary` with no
// Option branch in the paint body — D1's "no dual paths"). Absent today; greens when the
// p57-04 card adds the accessor.
#[test]
fn paint_ctx_has_app_theme_accessor() {
    let norm = paint_rs_norm();

    assert!(
        !norm.is_empty(),
        "phase5.7 p57-04: crates/openapp-widget/src/paint.rs is unreadable/empty — \
         the file with `impl<'a> PaintCtx<'a>` (paint.rs:172) was moved or renamed. \
         Re-anchor this witness; do NOT delete it."
    );

    // Precondition: pin the right impl block.
    assert!(
        norm.contains("impl<'a> PaintCtx<'a>"),
        "precondition (phase5.7 p57-04): crates/openapp-widget/src/paint.rs must declare \
         `impl<'a> PaintCtx<'a>` (today at paint.rs:172). The impl block this witness \
         pins the new `app_theme()` accessor on was renamed/moved — re-anchor, do NOT \
         delete."
    );

    // FULL spec'd accessor signature (comment-stripped, whitespace-normalized). D4
    // specifies `fn app_theme(&self) -> &Theme` returning `&openapp_style::Theme`. Accept
    // the bare-`Theme` and fully-qualified `openapp_style::Theme` return spellings (both
    // name the same type — paint.rs already `use`s `openapp_style::ComputedStyle`, so a
    // `use openapp_style::Theme;` would make the bare form idiomatic), with the canonical
    // `pub fn` visibility. A `&self` receiver returning a shared `&Theme` is REQUIRED
    // (the D4 single-read shape; NOT `&mut self`, NOT an owned `-> Theme`).
    let has_accessor = norm.contains("pub fn app_theme(&self) -> &Theme")
        || norm.contains("pub fn app_theme(&self) -> &openapp_style::Theme")
        // Tolerate an explicit elided/named return lifetime on the borrow.
        || norm.contains("pub fn app_theme(&self) -> &'a Theme")
        || norm.contains("pub fn app_theme(&self) -> &'a openapp_style::Theme");
    assert!(
        has_accessor,
        "phase5.7 p57-04 (DECISIONS.md §2 D4): `impl<'a> PaintCtx<'a>` \
         (crates/openapp-widget/src/paint.rs:172) must gain a branch-free accessor \
         `pub fn app_theme(&self) -> &openapp_style::Theme` that returns the `Some` \
         `app_theme` borrow else a `LazyLock<Theme>` default — so a widget paint body \
         reads the resolved palette as a SINGLE branch-free read \
         (`ctx.app_theme().buttons.primary`), the `Option` hidden behind the accessor \
         (D1 'no dual paths'; the `None` arm is test-harness-only degradation to a real \
         resolved default, never a per-frame override branch). The comment-stripped \
         accessor signature is absent or divergent. Green ONLY by landing the real \
         accessor (the p57-04 card); a doc-comment mention does NOT count (comments are \
         stripped before matching). AP#18: deleting the accessor re-REDs this."
    );
}
