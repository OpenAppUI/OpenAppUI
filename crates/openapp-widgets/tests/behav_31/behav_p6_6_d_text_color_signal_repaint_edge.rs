//! BEHAVIORAL (upgraded from source-presence at D1 exec) — Phase 6.6
//! (Umbrella reachability), stream **D — Reactive text styling**, card **D1**
//! (`Text::color` accepts `impl Into<MaybeSignal<Color>>` and the paint-side
//! color resolution reads the override via a SUBSCRIBING `MaybeSignal::get`,
//! so a bound `Signal<Color>` write schedules a live repaint).
//!
//! **GREEN once phase6.6 D1 lands the reactive `color` slice in
//! `crates/openapp-widgets/src/text.rs`:** the `color` builder widens to
//! `pub fn color(mut self, color: impl Into<MaybeSignal<Color>>) -> Self`,
//! the field re-types to `color: Option<MaybeSignal<Color>>` (`None` =
//! inherit the cascade, `Some` = override), and the paint-side resolution
//! reads the override via `.get()` (NOT `.peek()`, NOT a stored constant).
//!
//! # Two legs: behavioral PaintOnly edge + a loosened shape guard
//!
//! At planning time the brief's behavioral target was UN-REACHABLE: a test
//! that called `text("hi").color(color_signal)` did not type-check (the
//! setter took a plain `Color`), so it could only ship as a source-presence
//! guard. The D1 EXECUTION maker authors the band-aid-immune behavioral leg
//! now that `.color(impl Into<MaybeSignal<Color>>)` exists:
//!
//! 1. **`color_signal_write_enqueues_paint_only_edge` (behavioral — the
//!    load-bearing AP#18 pin).** Build `text("hi").color(color_signal)`,
//!    paint it under `push_widget_tracking(id, FieldTag::PaintOnly)` so the
//!    paint-body `self.color … .get()` registers a `(id, PaintOnly)`
//!    auto-tracking edge, then `color_signal.set(new)` and assert the real
//!    `SignalRuntime::peek_pending_widget_dirty()` queue carries
//!    `(id, PaintOnly)`. The observable is the genuine PENDING_WIDGET_DIRTY
//!    queue — not a return/trace proxy — so a `.peek()` (non-subscribing) or
//!    a stored-constant resolution leaves the queue EMPTY for the widget →
//!    RED. This is the `edge_enqueued_on_write` idiom proven reachable at
//!    `crates/openapp-widgets/tests/p4_9_2_controls_subscription_edge.rs:92`.
//! 2. **`text_color_paint_resolves_via_subscribing_get` (shape guard,
//!    loosened).** Asserts (some `.get()`-on-the-`color`-override resolution
//!    present) AND (the static `self.color.unwrap_or(theme.color)` read GONE)
//!    AND (no `.peek()`-form color resolution survives). This is the
//!    STRENGTHENED replacement for the brittle exact-spelling `.get()` pin
//!    the planning witness carried (INDEX caveat #2): it no longer over-
//!    constrains the resolution FORM (a `MaybeSignal::get` UFCS, a
//!    `|c| c.get()`, a `let`-binding all pass) but still kills every
//!    non-subscribing band-aid.
//!
//! The setter/field SHAPE asserts (a)/(b) are retained — they pin the public
//! surface independently so it cannot silently drift.
//!
//! # Production mechanism (AP#18 revert-replay)
//!
//! The reactive repaint-on-signal-change mechanism EXISTS end-to-end and is
//! exploited today by `Text`'s content (`MaybeSignal<String>`, read via
//! `self.content.get()` in `paint`) and `ProgressBar`'s progress. The runtime
//! wraps every `paint()` body in `push_widget_tracking(id, FieldTag::PaintOnly)`
//! (`crates/openapp-widget/src/runtime.rs`), so any `Signal::get()` inside
//! `paint` calls `record_widget_read` and registers a `(WidgetId, SignalKey,
//! PaintOnly)` edge; a later `Signal::set()` runs
//! `SignalRuntime::propagate_signal_write_to_widget_dirty`
//! (`crates/openapp-signals/src/runtime.rs`) enqueuing `(WidgetId, PaintOnly)`
//! onto `PENDING_WIDGET_DIRTY`. D1's only production work for the color slice
//! is: widen the `color` setter, store `Option<MaybeSignal<Color>>`, and
//! resolve it via `.get()` (NOT `.peek()`) inside the SAME paint body.
//!
//! **AP#18 (the load-bearing mutation):** reverting the paint-side
//! `self.color … .get()` back to `.peek()` (or to a stored constant /
//! `unwrap_or` of a plain value) drops the `(id, SignalKey, PaintOnly)` edge:
//! the bound-color `set()` then finds no widget subscriber, the
//! pending-widget-dirty queue stays empty for the widget, and no live repaint
//! is scheduled → leg 1 RED; leg 2's `.get()`-presence/`unwrap_or`-absence
//! pins re-RED too.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream D-reactive-text,
//! card D1). Behavioral idiom this rides:
//! `crates/openapp-widgets/tests/p4_9_2_controls_subscription_edge.rs:92`.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Color;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widgets::Styled;
use openapp_widgets::{text, FontWeight}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// Standard bounds the edge witness paints into.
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
/// pending-widget-dirty queue, run `write` (the bound-signal `set`), and
/// return whether a `(id, PaintOnly)` edge landed on the real
/// PENDING_WIDGET_DIRTY queue. Verbatim the `edge_enqueued_on_write` sequence
/// from `p4_9_2_controls_subscription_edge.rs:92`.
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
fn text_color_signal_write_enqueues_paint_only_edge_per_phase6_6_d1() {
    let witnessed = on_main(|| {
        // A bound `Signal<Color>` — the reactive color override the widened
        // `.color(impl Into<MaybeSignal<Color>>)` setter now accepts (it
        // resolves via `From<Signal<Color>> for MaybeSignal<Color>`).
        let color = Signal::<Color>::new(Color::rgb(10, 20, 30));
        let w = text("reactive color").color(color.clone());
        edge_enqueued_on_write(cid(0xD101), &w, || color.set(Color::rgb(200, 100, 50)))
    });
    assert!(
        witnessed,
        "phase6.6 D1 — painting a `text(...).color(color_signal)` under a P3.6 \
         widget-tracking scope must register a (id, PaintOnly) auto-tracking \
         edge via the paint-side `self.color … .get()` resolution, so a later \
         `color.set(new)` enqueues (id, PaintOnly) onto the real \
         PENDING_WIDGET_DIRTY queue (the live-repaint subscription). AP#18: \
         reverting the resolution `.get()` → `.peek()` (or a stored constant) \
         drops the edge → the set() finds no widget subscriber, the queue stays \
         empty for the widget, no repaint is scheduled → RED. This is the \
         `edge_enqueued_on_write` idiom \
         (p4_9_2_controls_subscription_edge.rs:92), now reachable because D1 \
         widened `Text::color` to accept a `Signal<Color>`."
    );
}

#[test]
fn text_font_weight_signal_write_enqueues_paint_only_edge_per_phase6_6_d1() {
    let witnessed = on_main(|| {
        // A bound `Signal<FontWeight>` — the reactive weight override the
        // widened `.font_weight(impl Into<MaybeSignal<FontWeight>>)` setter now
        // accepts (D1 lifts the SA27 deferral). The weight override resolves
        // via `.get()` in `with_cached_paragraph` (the paint-time fingerprint),
        // under the PaintOnly tracking scope → the edge.
        let weight = Signal::<FontWeight>::new(FontWeight::Regular);
        let w = text("reactive weight").font_weight(weight.clone());
        edge_enqueued_on_write(cid(0xD102), &w, || weight.set(FontWeight::Bold))
    });
    assert!(
        witnessed,
        "phase6.6 D1 — painting a `text(...).font_weight(weight_signal)` under a \
         P3.6 widget-tracking scope must register a (id, PaintOnly) edge via the \
         paint-side `self.font_weight … .get()` resolution (in \
         `with_cached_paragraph`), so a later `weight.set(Bold)` enqueues \
         (id, PaintOnly) onto the real PENDING_WIDGET_DIRTY queue. AP#18: \
         reverting the resolution `.get()` → `.peek()` drops the edge → RED. \
         This lifts the SA27 reactive-`font_weight` deferral via the \
         `edge_enqueued_on_write` idiom."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// Source-presence shape guards (retained; the `.get()` pin is LOOSENED).
// ───────────────────────────────────────────────────────────────────────────

/// Read a crate-relative source file, returning the empty string if it does
/// not exist (a missing target file IS the absence the gap asserts, so we map
/// it to `""` rather than `.expect()`-ing — every failure then lands at its
/// genuine source-presence claim, never a file-not-found panic).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-arg signatures and multi-line
/// field declarations.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized `src/text.rs`.
fn text_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/text.rs")))
}

// SHAPE (a): the `color` builder setter accepts `impl Into<MaybeSignal<Color>>`.
#[test]
fn text_color_setter_accepts_maybe_signal_color_per_phase6_6_d1() {
    let src = text_src_code();
    // CARD A7 / `style-one-storage` — the reactive `color` builder is the
    // `Styled` trait default, and `Styled` is a blanket over `Styleable`, so
    // what `Text` writes is the one style storage. The `impl
    // Into<MaybeSignal<Color>>` bound is preserved (proven behaviorally by
    // `behav_a7_text_family_styled_adoption`).
    let found = src.contains("impl Styleable for Text");
    assert!(
        found,
        "CARD A7 / `style-one-storage` — `Text` must carry the one style storage \
         (`impl Styleable for Text`), which is what gives it the reactive \
         `color(impl Into<MaybeSignal<Color>>)` builder through the blanket \
         `impl<T: Styleable> Styled for T` (observe-a-Signal per the \
         reactive-by-design rule). Found NO `impl Styleable for Text` in \
         text.rs: found={found}."
    );
}

// SHAPE (b): the `color` FIELD is typed `Option<MaybeSignal<Color>>`. Pinned
// independently from (a) so a setter widened without re-typing the field still
// re-REDs this.
#[test]
fn text_color_field_is_optional_maybe_signal_color_per_phase6_6_d1() {
    let src = text_src_code();
    assert!(
        src.contains("slots: StyleSlots<StyleProps>"),
        "CARD A7 / `style-one-storage` — the reactive `color` override is SUBSUMED \
         into the one style storage `slots: StyleSlots<StyleProps>`, whose \
         declarations hold `color: Option<MaybeSignal<Color>>` (pinned by the A6 \
         witnesses). Found NO `slots: StyleSlots<StyleProps>` in text.rs \
         (comment-stripped)."
    );
}

// SHAPE (c, LOOSENED — INDEX caveat #2): the paint-side color resolution reads
// the override via SOME subscribing `.get()` AND the static
// `self.color.unwrap_or(theme.color)` read is GONE AND no `.peek()`-form color
// resolution survives. This replaces the brittle exact-spelling pin the
// planning witness carried — it no longer over-constrains the resolution FORM
// but still kills every non-subscribing band-aid (the load-bearing AP#18 the
// behavioral leg above also covers).
#[test]
fn text_color_paint_resolves_via_subscribing_get_per_phase6_6_d1() {
    // CARD A7 — the color override now lives in the `props: StyleProps` carrier.
    // Whitespace-STRIP the probed source (not just collapse) so a rustfmt reflow
    // of the method chain (`self\n    .props\n    .color\n    .as_ref()…`) can
    // neither false-RED a positive probe nor HIDE a `.peek()` band-aid from a
    // negative one — mirrors the sibling phase7.1 font_style/family witness.
    let flat: String = text_src_code()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();

    // The PAINT resolution goes through the ONE resolver, whose paint read is
    // `MaybeSignal::get` for every declared field — so a bound `Signal<Color>`
    // write rides an edge to a live repaint. The measure resolution is the
    // sibling `_for_layout` (a colour there is peeked, so it never relayouts).
    let resolves_via_get = flat.contains("resolve_style_slots(");

    // The static read that MUST be gone (a bare-`Option` `unwrap_or` would skip
    // the signal entirely — no `.get()` edge).
    let has_static_unwrap_or = flat.contains("self.props.color.unwrap_or(theme.color)")
        || flat.contains("self.color.unwrap_or(theme.color)")
        || flat.contains("self.slots.base.as_ref().and_then(|b|b.color.as_ref())");

    // A `.peek()` band-aid on the PAINT resolution (non-subscribing → no edge):
    // the paint path must NOT resolve through the layout reader.
    let non_subscribing_survives = flat.contains("fnresolved(&self,theme:&ComputedStyle,app_theme:&Theme)->ComputedStyle{resolve_style_slots_for_layout(");

    assert!(
        resolves_via_get && !has_static_unwrap_or && !non_subscribing_survives,
        "phase6.6 D1 — the PAINT-side color resolution in \
         `crates/openapp-widgets/src/text.rs` must go through the one resolver's \
         SUBSCRIBING read `resolve_style_slots` (the edge a bound `Signal<Color>` \
         write rides to a live repaint), the static \
         `self.color.unwrap_or(theme.color)` read must be GONE, and the paint \
         path must not resolve through the layout (peeking) reader. resolves_via_get={resolves_via_get}, \
         has_static_unwrap_or={has_static_unwrap_or}, \
         non_subscribing_survives={non_subscribing_survives}. AP#18: reverting \
         the `.get()` to `.peek()` (or to a stored constant) drops the edge → \
         re-RED (and the behavioral leg above also goes RED)."
    );
}
