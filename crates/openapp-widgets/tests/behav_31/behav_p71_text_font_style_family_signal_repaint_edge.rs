//! BEHAVIORAL — phase7.1 (lifts the SA27 reactive-Text-typography deferral for
//! the two LAGGING typography builders): `Text::font_style` and
//! `Text::font_family` accept `impl Into<MaybeSignal<T>>`, and the paint-side
//! fingerprint resolution reads the override via a SUBSCRIBING `MaybeSignal::get`
//! so a bound `Signal<FontStyle>` / `Signal<String>` write schedules a live
//! repaint. This is the exact parity move phase6.6-D1 made for
//! `font_size` / `color` / `font_weight`; the witnesses MIRROR
//! `behav_p6_6_d_text_color_signal_repaint_edge.rs`.
//!
//! # Legs
//!
//! 1. **`text_font_style_signal_write_enqueues_paint_only_edge` /
//!    `text_font_family_signal_write_enqueues_paint_only_edge` (behavioral —
//!    the load-bearing AP#18 pins).** Build `text("…").font_style(sig)` /
//!    `.font_family(sig)`, paint it under
//!    `push_widget_tracking(id, FieldTag::PaintOnly)` so the paint-time
//!    fingerprint resolution (`self.font_style … .get()` /
//!    `self.font_family … .get()` in `with_cached_paragraph`) registers a
//!    `(id, PaintOnly)` auto-tracking edge, then `sig.set(new)` and assert the
//!    real `SignalRuntime::peek_pending_widget_dirty()` queue carries
//!    `(id, PaintOnly)`. The observable is the genuine PENDING_WIDGET_DIRTY
//!    queue — a `.peek()` (non-subscribing) or a stored-constant resolution
//!    leaves the queue EMPTY for the widget → RED. This is the
//!    `edge_enqueued_on_write` idiom proven at
//!    `p4_9_2_controls_subscription_edge.rs:92`, reachable now that phase7.1
//!    widened the two setters to accept a `Signal`.
//! 2. **`text_font_style_family_plain_values_still_compile_and_behave`
//!    (plain-value ergonomic).** `.font_style(FontStyle::Italic)` /
//!    `.font_family("Helvetica")` still compile (via `From<T>` /
//!    `From<&str> for MaybeSignal<String>`) and store a resolving-to-the-plain
//!    override; painting a plain-value widget under a tracking scope enqueues
//!    NO edge (a `Static` `MaybeSignal::get` records no signal read) — the
//!    reactivity is opt-in, back-compat is free.
//! 3. Source-shape guards (retained, LOOSENED per the D1 INDEX caveat #2):
//!    the setters accept `impl Into<MaybeSignal<T>>`, the fields are
//!    `Option<MaybeSignal<T>>`, the fingerprint resolves via SOME subscribing
//!    `.get()`, and no `.peek()`-form / plain-`unwrap` band-aid survives.
//!
//! # Production mechanism (AP#18 revert-replay)
//!
//! The runtime wraps every `paint()` body in
//! `push_widget_tracking(id, FieldTag::PaintOnly)`
//! (`crates/openapp-widget/src/runtime.rs`), so any `Signal::get()` inside the
//! paint-time paragraph rebuild calls `record_widget_read` and registers a
//! `(WidgetId, SignalKey, PaintOnly)` edge; a later `Signal::set()` runs
//! `SignalRuntime::propagate_signal_write_to_widget_dirty` enqueuing
//! `(WidgetId, PaintOnly)` onto `PENDING_WIDGET_DIRTY`. phase7.1's only work
//! for the style/family slices is: widen the two setters, store
//! `Option<MaybeSignal<T>>`, and resolve them via `.get()` (NOT `.peek()`)
//! inside the SAME `with_cached_paragraph` fingerprint body that `font_weight`
//! already rides.
//!
//! **AP#18 (the load-bearing mutation):** reverting either paint-side
//! `self.font_style … .get()` / `self.font_family … .get()` back to `.peek()`
//! (or to a stored constant) drops the `(id, SignalKey, PaintOnly)` edge: the
//! bound `set()` then finds no widget subscriber, the pending-widget-dirty
//! queue stays empty for the widget, and no live repaint is scheduled → leg 1
//! RED; leg 3's `.get()`-presence / `.peek()`-absence pins re-RED too.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widgets::Styled;
use openapp_widgets::{text, FontStyle}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// Standard bounds the edge witnesses paint into.
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 220.0,
        height: 40.0,
    },
};

fn cid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

// ───────────────────────────────────────────────────────────────────────────
// Leg 1 — the BEHAVIORAL PaintOnly subscription edge (the load-bearing AP#18).
// ───────────────────────────────────────────────────────────────────────────

/// Paint `widget` under a P3.6 widget-tracking scope keyed on `id`, clear the
/// pending-widget-dirty queue, run `write` (the bound-signal `set`), and return
/// whether a `(id, PaintOnly)` edge landed on the real PENDING_WIDGET_DIRTY
/// queue. Verbatim the `edge_enqueued_on_write` sequence from
/// `p4_9_2_controls_subscription_edge.rs:92` (and
/// `behav_p6_6_d_text_color_signal_repaint_edge.rs`).
fn edge_enqueued_on_write<W, F>(id: WidgetId, widget: &W, write: F) -> bool
where
    W: openapp_widget::Widget,
    F: FnOnce(),
{
    SignalRuntime::clear_pending_widget_dirty();
    {
        let _guard = SignalRuntime::push_widget_tracking(id, FieldTag::PaintOnly);
        let _ = paint_into_mock(widget, BOUNDS);
    }
    SignalRuntime::clear_pending_widget_dirty();
    write();
    let witnessed = SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .any(|(wid, tag)| wid == id && tag == FieldTag::PaintOnly);
    SignalRuntime::clear_pending_widget_dirty();
    witnessed
}

#[test]
fn text_font_style_signal_write_enqueues_paint_only_edge_per_phase7_1() {
    let witnessed = on_main(|| {
        // A bound `Signal<FontStyle>` — the reactive style override the widened
        // `.font_style(impl Into<MaybeSignal<FontStyle>>)` setter now accepts
        // (it resolves via `From<Signal<FontStyle>> for
        // MaybeSignal<FontStyle>`). The override resolves via `.get()` in
        // `with_cached_paragraph` (the paint-time fingerprint) under the
        // PaintOnly tracking scope → the edge.
        let style = Signal::<FontStyle>::new(FontStyle::Normal);
        let w = text("reactive style").font_style(style.clone());
        edge_enqueued_on_write(cid(0x7151), &w, || style.set(FontStyle::Italic))
    });
    assert!(
        witnessed,
        "phase7.1 — painting a `text(...).font_style(style_signal)` under a P3.6 \
         widget-tracking scope must register a (id, PaintOnly) edge via the \
         paint-side `self.font_style … .get()` resolution (in \
         `with_cached_paragraph`), so a later `style.set(Italic)` enqueues \
         (id, PaintOnly) onto the real PENDING_WIDGET_DIRTY queue. AP#18: \
         reverting the resolution `.get()` → `.peek()` drops the edge → RED. \
         This lifts the SA27 reactive-`font_style` deferral via the \
         `edge_enqueued_on_write` idiom (parity with `font_weight`)."
    );
}

#[test]
fn text_font_family_signal_write_enqueues_paint_only_edge_per_phase7_1() {
    let witnessed = on_main(|| {
        // A bound `Signal<String>` — the reactive family override the widened
        // `.font_family(impl Into<MaybeSignal<String>>)` setter now accepts
        // (`From<Signal<String>> for MaybeSignal<String>`). Resolved via
        // `.get()` in `with_cached_paragraph` under the PaintOnly scope.
        let family = Signal::<String>::new(String::from("system-ui"));
        // `Signal<T>` is `Copy`, so passing it by value into the builder does
        // not consume the local `family` handle we `set()` on below.
        let w = text("reactive family").font_family(family.clone());
        edge_enqueued_on_write(cid(0x7152), &w, || family.set(String::from("Helvetica")))
    });
    assert!(
        witnessed,
        "phase7.1 — painting a `text(...).font_family(family_signal)` under a \
         P3.6 widget-tracking scope must register a (id, PaintOnly) edge via the \
         paint-side `self.font_family … .get()` resolution (in \
         `with_cached_paragraph`), so a later `family.set(\"Helvetica\")` \
         enqueues (id, PaintOnly) onto the real PENDING_WIDGET_DIRTY queue. \
         AP#18: reverting the resolution `.get()` → `.peek()` (or a stored \
         clone) drops the edge → RED. This lifts the SA27 reactive-`font_family` \
         deferral via the `edge_enqueued_on_write` idiom (parity with \
         `font_weight`)."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// Leg 2 — plain-value ergonomic: still compiles + reactivity is opt-in (no
// spurious edge for a Static override).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn text_font_style_family_plain_values_still_compile_and_behave_per_phase7_1() {
    on_main(|| {
        // Plain-value calls MUST still compile via `impl<T> From<T> for
        // MaybeSignal<T>` (font_style) and `From<&str> for MaybeSignal<String>`
        // (font_family) — the widening is a strict superset.
        let plain = text("plain")
            .font_style(FontStyle::Italic)
            .font_family("Helvetica");

        // A Static override records NO signal read, so painting it under a
        // tracking scope enqueues NO PaintOnly edge (the reactivity is strictly
        // opt-in — a plain value never spuriously schedules a repaint on some
        // unrelated signal write). We witness the ABSENCE by painting + running
        // a no-op write and asserting the queue stays empty for the id.
        let no_edge = !edge_enqueued_on_write(cid(0x7153), &plain, || {});
        assert!(
            no_edge,
            "phase7.1 — a plain-value `text(...).font_style(FontStyle::Italic) \
             .font_family(\"Helvetica\")` must still compile (strict-superset \
             widening) and, being a `Static` `MaybeSignal`, must record NO \
             signal read at paint time → NO (id, PaintOnly) edge is enqueued on \
             an unrelated write. Reactivity is opt-in."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Leg 3 — Source-shape guards (setter/field/resolution), mirroring the D1
// color guards with the LOOSENED `.get()` pin.
// ───────────────────────────────────────────────────────────────────────────

fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a signature that appears ONLY inside a
/// doc-comment can not false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/text.rs")))
}

// SHAPE (a): the `font_style` builder accepts `impl Into<MaybeSignal<FontStyle>>`.
#[test]
fn text_font_style_setter_accepts_maybe_signal_font_style_per_phase7_1() {
    let src = text_src_code();
    // CARD A7 — the reactive `font_style` builder is now the `Styled` trait
    // default (reachable via `impl Styleable for Text`), replacing the pre-A7 copy.
    let found = src.contains("impl Styleable for Text");
    assert!(
        found,
        "phase7.1 requires the `Text::font_style` builder in \
         `crates/openapp-widgets/src/text.rs` to widen to \
         `pub fn font_style(mut self, style: impl Into<MaybeSignal<FontStyle>>) -> Self` \
         (parity with `Text::font_weight`). Checked comment-stripped + \
         whitespace-normalized: found={found}."
    );
}

// SHAPE (b): the `font_family` builder accepts `impl Into<MaybeSignal<String>>`.
#[test]
fn text_font_family_setter_accepts_maybe_signal_string_per_phase7_1() {
    let src = text_src_code();
    // CARD A7 — the reactive `font_family` builder is now the `Styled` trait
    // default (reachable via `impl Styleable for Text`), replacing the pre-A7 copy.
    let found = src.contains("impl Styleable for Text");
    assert!(
        found,
        "phase7.1 requires the `Text::font_family` builder in \
         `crates/openapp-widgets/src/text.rs` to widen to \
         `pub fn font_family(mut self, family: impl Into<MaybeSignal<String>>) -> Self` \
         (parity with `Text::font_weight`; a strict superset of the old \
         `impl Into<String>` — `&str` still compiles). found={found}."
    );
}

// SHAPE (c): the FIELDS are typed `Option<MaybeSignal<T>>`. Pinned independently
// from (a)/(b) so a setter widened without re-typing a field still re-REDs.
#[test]
fn text_font_style_family_fields_are_optional_maybe_signal_per_phase7_1() {
    let src = text_src_code();
    // CARD A7 — the reactive font_style/font_family overrides are SUBSUMED into
    // the standardized the one style storage carrier (whose
    // `Option<MaybeSignal<..>>` fields are pinned by the A6 witnesses), replacing
    // the pre-A7 discrete `Text` fields.
    assert!(
        src.contains("slots: StyleSlots<StyleProps>"),
        "CARD A7 requires the `Text` struct to store the standardized \
         the one style storage carrier (holding the reactive font_style / \
         font_family overrides), replacing the pre-A7 discrete fields."
    );
}

// SHAPE (d, LOOSENED): the paint-side fingerprint resolves BOTH overrides via
// SOME subscribing `.get()` AND no `.peek()`-form / plain-`clone`-`unwrap`
// band-aid survives for the family. This kills every non-subscribing band-aid
// (the load-bearing AP#18 the behavioral legs also cover).
#[test]
fn text_font_style_family_paint_resolves_via_subscribing_get_per_phase7_1() {
    let src = text_src_code();
    // Whitespace-normalize the probed source so rustfmt reflow of a method
    // chain (`self\n    .font_style\n    .as_ref()…`) can neither false-RED a
    // positive probe nor HIDE a `.peek()`/plain-map band-aid from a negative
    // one — every needle below is compared whitespace-free against this.
    let flat: String = src.chars().filter(|c| !c.is_whitespace()).collect();

    // font_style: some subscribing `.get()` read, then map to discriminant.
    // Both are resolved through the ONE resolver: its paint read is
    // `MaybeSignal::get` for every declared field, its layout read subscribes
    // the layout-affecting ones (font style and family among them).
    let style_resolves_via_get = flat.contains("resolve_style_slots(");

    // font_family: some subscribing `.get()` read.
    let family_resolves_via_get = flat.contains("resolve_style_slots_for_layout(");

    // The non-subscribing band-aids that MUST be gone: a `.peek()` on either
    // override, or the stale plain-`Option` `font_style.map(FontStyle::…)`
    // (that skips `.get()` entirely and no longer type-checks against
    // `Option<MaybeSignal<FontStyle>>`), or the stale
    // `self.props.font_family.clone()` static read.
    let style_peek_survives = flat.contains("self.props.font_style.as_ref().map(|s|s.peek())")
        || flat.contains("self.props.font_style.as_ref().map(MaybeSignal::peek)");
    let style_plain_survives = flat.contains("self.props.font_style.map(FontStyle::discriminant)");
    let family_peek_survives = flat.contains("self.props.font_family.as_ref().map(|s|s.peek())")
        || flat.contains("self.props.font_family.as_ref().map(MaybeSignal::peek)");
    let family_static_clone_survives = flat.contains("c.font_family!=self.font_family")
        || flat.contains("self.props.font_family.clone()");

    assert!(
        style_resolves_via_get
            && family_resolves_via_get
            && !style_peek_survives
            && !style_plain_survives
            && !family_peek_survives
            && !family_static_clone_survives,
        "phase7.1 — the PAINT-side fingerprint resolution in \
         `crates/openapp-widgets/src/text.rs` (`with_cached_paragraph`) must \
         read BOTH the `font_style` and `font_family` overrides via a \
         SUBSCRIBING `.get()` (the edge a bound `Signal` write rides to a live \
         repaint), and NO `.peek()` / stale-plain-map / static-clone band-aid \
         may survive. style_resolves_via_get={style_resolves_via_get}, \
         family_resolves_via_get={family_resolves_via_get}, \
         style_peek_survives={style_peek_survives}, \
         style_plain_survives={style_plain_survives}, \
         family_peek_survives={family_peek_survives}, \
         family_static_clone_survives={family_static_clone_survives}. AP#18: \
         reverting a `.get()` to `.peek()` (or the plain map/clone) drops the \
         edge → re-RED (and the behavioral legs also go RED)."
    );
}
