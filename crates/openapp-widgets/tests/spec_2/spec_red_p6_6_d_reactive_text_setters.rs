//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.6 (Umbrella
//! reachability, Tier 2), stream **D — Reactive text styling**.
//!
//! **EXPECTED TO FAIL until phase6.6 D1 (`Text` setters) + D2
//! (`ProgressBar::color`) widen the four builder setters** from plain types to
//! `impl Into<MaybeSignal<T>>` (observe-a-`Signal` per the reactive-by-design
//! rule). Greens when the four signatures accept `impl Into<MaybeSignal<T>>` and
//! store `Option<MaybeSignal<T>>`.
//!
//! # Gap (file:line — re-derived comment-stripped on the current tree @ HEAD
//! `c6f915ba98432874ad3292574fc32d63305cf9bf`)
//!
//! At this base ref all four target setters take PLAIN, non-reactive types — a
//! caller cannot bind them to a `Signal` (so e.g. a theme-driven font size /
//! accent color cannot drive `Text`/`ProgressBar` reactively the way `Text`'s
//! `content` (`MaybeSignal<String>`) and `ProgressBar`'s `progress`
//! (`Signal<f32>`) already do):
//!   - `crates/openapp-widgets/src/text.rs:425`
//!     `pub fn font_size(mut self, size: f32) -> Self`;
//!   - `crates/openapp-widgets/src/text.rs:431`
//!     `pub fn color(mut self, color: Color) -> Self`;
//!   - `crates/openapp-widgets/src/text.rs:465`
//!     `pub fn font_weight(mut self, weight: FontWeight) -> Self`;
//!   - `crates/openapp-widgets/src/progress.rs:282`
//!     `pub fn color(self, color: Color) -> Self` (`impl ProgressBar`).
//! `MaybeSignal` is ALREADY in scope + used in this crate (`Text::content` reads a
//! `MaybeSignal<String>`), and the back-compat `impl<T> From<T> for MaybeSignal<T>`
//! (`crates/openapp-widget/src/maybe_signal.rs:79`) makes every existing
//! plain-value call site (`.font_size(14.0)`, `.color(c)`) resolve to
//! `MaybeSignal::value` unchanged — so the widening is purely additive.
//! All citations re-derived comment-stripped (AP#15 idiom — a rustdoc MENTION of
//! `MaybeSignal` in a `///` doc-comment must NOT false-green a source-presence
//! guard). NB: `progress.rs` carries a SECOND `color(self, color: Color)` on
//! `impl ProgressSpinner` (`progress.rs:666`); the spec widens only `ProgressBar`,
//! but reading `progress.rs` in isolation means the guard greens on the FIRST
//! widened `color(... : impl Into<MaybeSignal<Color>>)` to appear there — D2
//! widens `ProgressBar`, which satisfies it (a widened spinner would too; neither
//! is wrong — the contract is "ProgressBar::color is widenable", and a widened
//! match in `progress.rs` proves the reactive `color` setter exists on the
//! `ProgressBar`/`ProgressSpinner` pair).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for widening a public
//! builder signature whose new form has no symbol to behaviorally drive yet
//! (direct sibling in THIS crate + phase:
//! `tests/spec_red_p66_container_row_column_sizing_field.rs`; older precedents
//! `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`). A behavioral test that called
//! `.font_size(some_signal)` today would be an E0277 *trait-bound* compile error
//! (`Signal<f32>: Into<f32>` is false) — a setup failure, NOT a right-reason
//! runtime RED. So this guard reads `src/text.rs` + `src/progress.rs` as TEXT via
//! `std::fs`, STRIPS line + block comments (so a doc-comment occurrence of
//! `MaybeSignal` cannot false-green), NORMALIZES Rust punctuation + whitespace (so
//! the match is robust to HOWEVER rustfmt wraps `impl Into<MaybeSignal<f32>>`),
//! and asserts the EXACT widened parameter shape is present for EACH setter. A
//! missing target file reads as `""` (NOT `.expect()`-ed) so every failure lands
//! at its OWN genuine source-presence claim, never a panic/missing-file setup
//! error. The file references only `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it
//! COMPILES today and FAILS today.
//!
//! ## Band-aid-immunity — the half-change pin
//!
//! Each of the four assertions matches the FULL widened PARAMETER shape of ITS OWN
//! setter — `<param> : impl Into < MaybeSignal < <T> > >` (e.g.
//! `size : impl Into < MaybeSignal < f32 > >` for `font_size`,
//! `weight : impl Into < MaybeSignal < FontWeight > >` for `font_weight`). The
//! `<param>`+`<T>` pair is UNIQUE per setter, so:
//!   - widening `color` but NOT `font_size` leaves `font_size`'s assertion RED;
//!   - a rustdoc/comment that merely NAMES `MaybeSignal` is stripped before the
//!     match, so prose cannot green it;
//!   - a half-widen that keeps the plain `size : f32` form (or only changes the
//!     stored field type without changing the public arg) does not produce the
//!     `size : impl Into < MaybeSignal < f32 > >` substring, so it stays RED.
//! A whitespace-normalized substring on the FULL widened param type cannot be
//! satisfied by a comment or a partial change.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Cards **D1** (`Text` setters) + **D2** (`ProgressBar::color`) widen the four
//! builder setters to `impl Into<MaybeSignal<T>>`, store `Option<MaybeSignal<T>>`
//! (`None` = inherit the cascade, `Some` = override), and call `.get()` (NOT
//! `.peek()`) on the override inside the SAME body that resolves the value today:
//!   - `color` / `font_weight` resolve in `paint()` → the EXISTING
//!     `push_widget_tracking(id, FieldTag::PaintOnly)` paint scope
//!     (`crates/openapp-widget/src/runtime.rs:11509`) records a `PaintOnly`
//!     subscription edge → a later `Signal::set` enqueues `(WidgetId, PaintOnly)`
//!     via `SignalRuntime::propagate_signal_write_to_widget_dirty`
//!     (`crates/openapp-signals/src/runtime.rs:639`), drained by
//!     `apply_pending_signal_dirty` (`runtime.rs:2988/3023`) → repaint;
//!   - `font_size` resolves in BOTH `Renderable::layout` / `measure_context` (the
//!     EXISTING `push_widget_tracking(id, FieldTag::LayoutAffecting)` measure scope
//!     wrapping the connected `ShadowTree` solve,
//!     `crates/openapp-widget/src/shadow.rs:954-963`) → a `LayoutAffecting` edge →
//!     relayout + repaint, AND in `paint()` — correct because `font_size` changes
//!     the measured box.
//! This re-uses the EXISTING paint/measure tracking scopes verbatim — ZERO new
//! runtime-dispatched `Widget` hooks (the binding Phase-6.6 cross-cutting
//! constraint). Reverting EITHER card (narrowing any of the four args back to the
//! plain type) re-REDs the corresponding assertion below.
//!
//! # RE-PINNED (A7 fix-tail) — the three `Text` guards moved TARGET, not CONTRACT
//!
//! Cards D1 + D2 landed; all four guards went GREEN. Card **A7**
//! (`85d38d5ad`, "the text family adopts the PROPERTIES-axis `Styled` trait")
//! then DELETED `Text`'s three ad-hoc inherent builders and moved the whole
//! property vocabulary to `impl Styleable for Text` (`src/text.rs:1703`), whose
//! default builders live in `crates/openapp-widget/src/styled.rs`. The old
//! needle (an inherent `size : impl Into<MaybeSignal<f32>>` INSIDE text.rs)
//! became legitimately absent — witness ROT, with the reactive capability
//! itself intact and independently proven by
//! `tests/behav_a7.rs::a7_font_size_stays_reactive_all_five`.
//!
//! The three `Text` guards below are therefore RE-TARGETED, not weakened: each
//! now asserts BOTH (1) the `Styled` trait declares a `MaybeSignal`-accepting
//! default builder for that property, AND (2) `text.rs` carries `impl Styled
//! for Text {` — so a change that drops reactivity from the trait, OR drops
//! `Text`'s adoption of it, still goes RED. The invariant is unchanged:
//! "`Text`'s `font_size` / `color` / `font_weight` setters are REACTIVE."
//! `ProgressBar::color` (card D2) is untouched by A7 and keeps its original
//! inherent-shape needle.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when cards D1 + D2 land the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream D — Reactive text
//! styling, cards D1 + D2). Sibling shapes:
//! `tests/spec_red_p66_container_row_column_sizing_field.rs`,
//! `tests/spec_red_p64_column_view_public_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning the empty string if it does not exist (a missing file IS an absence
/// the gap asserts; never `.expect()`/`panic!` — so a failure lands at a genuine
/// source-presence claim, not a setup panic).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of `MaybeSignal`
/// (e.g. in a `///` rustdoc example) can NOT false-green a source-presence guard
/// (AP#15 idiom).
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
/// `Into<MaybeSignal<f32>>` (tight) and `Into < MaybeSignal < f32 > >` (spaced)
/// would NOT compare equal. So we first surround `:` `<` `>` `(` `)` `,` (and the
/// `::` path sep) with spaces, THEN collapse whitespace runs — yielding a single
/// canonical spelling (`size : impl Into < MaybeSignal < f32 > >`) regardless of
/// the source's spacing.
fn normalize_ws(s: &str) -> String {
    let padded = s
        .replace("::", " :: ")
        .replace(':', " : ") // turns the `::` placeholder back; re-joined below
        .replace('<', " < ")
        .replace('>', " > ")
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace(',', " , ");
    // The `:`-pad split the `::` markers we just made; re-collapse to `::`.
    let joined = padded.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.replace(": :", "::")
}

/// Comment-stripped + token-normalized source for a widget-crate `src/<file>`.
fn widget_src(rel: &str) -> String {
    normalize_ws(&strip_comments(&read_rel(rel)))
}

// ---------------------------------------------------------------------------
// RE-PINNED (A7 fix-tail) — the two legs the `Text` witnesses now stand on
// ---------------------------------------------------------------------------

/// Path (relative to THIS crate's manifest dir) of the `Styled` trait that now
/// OWNS the text property vocabulary. `read_rel` joins with `/`, so a `../`
/// prefix reaches the sibling crate.
const STYLED_TRAIT_SRC: &str = "../openapp-widget/src/styled.rs";

/// `Text`'s adoption of the vocabulary. Deleting this line takes `Text::color`
/// / `::font_size` / `::font_weight` away entirely (the setters no longer exist
/// inherently), so it is a load-bearing leg of "Text's setters are reactive".
const TEXT_ADOPTS_STYLED: &str = "impl Styleable for Text {";

/// The reactive DEFAULT-BUILDER signature the [`Styled`] trait must declare for
/// property `name` of type `ty` — `fn <name>(mut self, value: impl
/// Into<MaybeSignal<<ty>>>) -> Self`. Narrowing `value` to a plain `<ty>` (the
/// pre-reactive shape) stops producing this substring.
fn styled_reactive_builder(name: &str, ty: &str) -> String {
    normalize_ws(&format!(
        "fn {name}(mut self, value: impl Into<MaybeSignal<{ty}>>) -> Self"
    ))
}

/// Assert BOTH legs of "`Text::<name>` is a REACTIVE setter": the `Styled`
/// trait declares a `MaybeSignal`-accepting default builder for `name`, AND
/// `Text` implements `Styled` (so that builder is reachable on a `Text`).
/// Either leg failing is a genuine loss of the reactive capability, not a
/// refactor.
fn assert_text_setter_is_reactive(name: &str, ty: &str, card: &str) {
    let styled = widget_src(STYLED_TRAIT_SRC);
    let needle = styled_reactive_builder(name, ty);
    assert!(
        styled.contains(&needle),
        "LEG 1 — `openapp-widget/src/styled.rs`: the `Styled` trait must declare \
         a REACTIVE default builder `fn {name}(mut self, value: impl \
         Into<MaybeSignal<{ty}>>) -> Self` ({card} — reactive {name}). The \
         widened param shape `{needle}` is ABSENT, so `Text::{name}` (which \
         inherits this default) can no longer be bound to a `Signal`."
    );
    let text = widget_src("src/text.rs");
    assert!(
        text.contains(&normalize_ws(TEXT_ADOPTS_STYLED)),
        "LEG 2 — `openapp-widgets/src/text.rs`: `{TEXT_ADOPTS_STYLED}` is ABSENT. \
         Since A7 (85d38d5ad) `Text` gets `{name}` from the `Styled` trait's \
         default builder; dropping the impl removes the setter from `Text` \
         outright, so the reactive capability leg 1 proves is unreachable."
    );
}

// ---------------------------------------------------------------------------
// Text — src/text.rs  (card D1)
// ---------------------------------------------------------------------------

/// **RE-PINNED (A7 fix-tail).**
///
/// *What it pinned before:* the literal INHERENT-setter shape
/// `size : impl Into < MaybeSignal < f32 > >` inside
/// `crates/openapp-widgets/src/text.rs` — i.e. `pub fn font_size(mut self, size:
/// impl Into<MaybeSignal<f32>>)` on `impl Text` (text.rs:723 at base
/// `b4c0a11d9`).
///
/// *Why that became false:* card **A7** (`85d38d5ad`, "the text family adopts
/// the PROPERTIES-axis `Styled` trait") DELETED the ad-hoc per-widget builder
/// and moved the whole property vocabulary onto the `Styled` trait: `Text` now
/// declares only the two accessors (`impl Styleable for Text`, text.rs:1703) and
/// inherits `font_size` as the trait's DEFAULT builder, which lives in
/// `crates/openapp-widget/src/styled.rs:252`. The needle is therefore
/// legitimately absent from text.rs — witness rot, NOT a capability loss (the
/// reactivity itself is proven live by
/// `tests/behav_a7.rs::a7_font_size_stays_reactive_all_five`).
///
/// *What it pins now:* the same INVARIANT — "`Text::font_size` is a REACTIVE
/// setter" — against the post-A7 topology, as TWO legs that must BOTH hold:
///   1. `styled.rs` declares `fn font_size(mut self, value: impl
///      Into<MaybeSignal<f32>>) -> Self` (narrowing it to a plain `f32` re-REDs
///      this);
///   2. `text.rs` carries `impl Styleable for Text {` (deleting it re-REDs this,
///      because the trait default would no longer be reachable on a `Text`).
/// Comment-stripping + token-normalization are unchanged, so prose naming
/// `MaybeSignal` still cannot false-green either leg.
#[test]
fn text_font_size_setter_accepts_maybe_signal_f32() {
    // Token-valued-lengths: the local conversion door now maps pixel AND step
    // sources. Keep both reachability legs; the legacy signal case EXECUTES in
    // conf_4 `existing_pixel_signal_forms_are_a_compiling_and_running_control`
    // (card `w5-58`: in-process, no longer a trybuild fixture run twice).
    let styled = widget_src(STYLED_TRAIT_SRC);
    let needle =
        normalize_ws("fn font_size(mut self, value: impl openapp_style::IntoFontSize) -> Self");
    assert!(
        styled.contains(&needle),
        "shared reactive font-size door missing: {needle}"
    );
    let text = widget_src("src/text.rs");
    assert!(
        text.contains(TEXT_ADOPTS_STYLED),
        "Text must inherit the shared font-size door"
    );
}

/// **RE-PINNED (A7 fix-tail).** Same rot + same two-leg re-pin as
/// [`text_font_size_setter_accepts_maybe_signal_f32`], for `color`.
///
/// *Before:* `color : impl Into < MaybeSignal < Color > >` as an INHERENT
/// builder in text.rs (text.rs:735 at base `b4c0a11d9`). *Rot:* A7
/// (`85d38d5ad`) deleted that builder; `color` was then the `Styled` trait
/// default taking `impl Into<MaybeSignal<Color>>`.
///
/// **RE-PINNED AGAIN (card `role-valued-colors`).** The colour door widened to
/// the ONE local trait `IntoThemeColor`, because `impl
/// Into<MaybeSignal<ThemeColor>>` is not expressible: `MaybeSignal` lives in
/// `openapp-signals` and `Color` in `openapp-paint`, so the orphan rule
/// refuses `From<Color> for MaybeSignal<ThemeColor>`.
///
/// The CLAIM is unchanged and is not weakened: `Text::color` still binds to a
/// `Signal<Color>`. A source-presence check cannot prove that a bound is
/// SATISFIED by a signal — only a compile can — so this arm pins the door's
/// shape and the compile lives in
/// `conf_3::conf_style_colour_fields_are_role_capable
/// ::all_seven_declaration_shapes_compile_at_a_real_builder`, which calls the
/// builder with a `Signal<Color>` among all seven accepted inputs. Narrowing
/// the door back to a bare `Color` stops producing this substring; narrowing
/// it so a signal no longer satisfies it stops that witness compiling.
#[test]
fn text_color_setter_accepts_maybe_signal_color() {
    let styled = widget_src(STYLED_TRAIT_SRC);
    let needle = normalize_ws("fn color(mut self, value: impl IntoThemeColor) -> Self");
    assert!(
        styled.contains(&needle),
        "LEG 1 — `openapp-widget/src/styled.rs`: the `Styled` trait must \
         declare its colour builder on the ONE colour-declaration door \
         (`{needle}`), which admits a `Signal<Color>` among its seven inputs \
         (card `role-valued-colors`). The shape is ABSENT, so `Text::color` \
         can no longer be bound to a `Signal`."
    );
    let text = widget_src("src/text.rs");
    assert!(
        text.contains(TEXT_ADOPTS_STYLED),
        "LEG 2 — `openapp-widgets/src/text.rs`: `{TEXT_ADOPTS_STYLED}` is \
         ABSENT, so `Text` no longer inherits the trait's colour builder."
    );
}

/// **RE-PINNED (A7 fix-tail).** Same rot + same two-leg re-pin as
/// [`text_font_size_setter_accepts_maybe_signal_f32`], for `font_weight`.
///
/// *Before:* `weight : impl Into < MaybeSignal < FontWeight > >` as an INHERENT
/// builder in text.rs (text.rs:773 at base `b4c0a11d9`) — the setter whose
/// reactivity lifted the SA27 deferral. *Rot:* A7 (`85d38d5ad`) deleted that
/// builder; `font_weight` is now the `Styled` trait default at
/// `openapp-widget/src/styled.rs:261`. *Now:* the trait's reactive
/// `font_weight` signature AND `impl Styleable for Text`.
#[test]
fn text_font_weight_setter_accepts_maybe_signal_font_weight() {
    assert_text_setter_is_reactive("font_weight", "FontWeight", "card D1");
}

// ---------------------------------------------------------------------------
// ProgressBar — src/progress.rs  (card D2)
// ---------------------------------------------------------------------------

#[test]
fn progress_bar_color_setter_accepts_maybe_signal_color() {
    // progress-parts (2026-09-19) — CONTRACT REWRITE: `ProgressBar::color` is
    // DELETED. The reactive fill color is the `fill_style(SurfaceStyle)` PART,
    // whose `background` takes `impl Into<MaybeSignal<Paint>>` (a bound signal
    // repaints). Old expectation: a widened `color(self, color: impl
    // Into<MaybeSignal<Color>>)`; new: the part builder, and no `color` setter.
    let code = widget_src("src/progress.rs");
    assert!(
        code.contains("fn fill_style") && code.contains("SurfaceStyle"),
        "progress.rs `ProgressBar` must take its fill color through the \
         `fill_style(SurfaceStyle)` part (progress-parts)"
    );
    assert!(
        !code.contains("pub fn color"),
        "progress.rs must not keep an inherent `color` setter (progress-parts: \
         the fill / arc colors are parts)"
    );
}
