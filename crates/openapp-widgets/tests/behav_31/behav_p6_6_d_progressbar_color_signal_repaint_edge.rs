//! **progress-parts (2026-09-19) — CONTRACT RE-POINT.** `ProgressBar::color`
//! is deleted: the fill color is the `fill_style(SurfaceStyle)` PART, whose
//! `background` resolves through the shared, subscribing
//! `SurfaceStyle::resolve_background` (card `w3-03` retired the washed variant:
//! the disabled dim is the runtime's layer). The behavioral arm now binds a
//! `Signal<Paint>` as the fill part's background (the SAME `(id, PaintOnly)`
//! edge); the source backstop now pins that the bar resolves its fill through
//! the part kind (the deleted `fill_color` helper no longer exists). The
//! history below describes the pre-parts D2 shape.
//!
//! # Phase 6.6 stream **D — Reactive text styling** (card D2) — UPGRADED to the
//! behavioral `edge_enqueued_on_write` idiom (the D2 exec land).
//!
//! D2 wires `ProgressBar::fill_color` to read its `.color()` override via a
//! SUBSCRIBING `MaybeSignal::get()` inside the paint path. This file pins that
//! mechanism in TWO complementary ways:
//!
//! 1. **The behavioral edge (the band-aid-immune gate).**
//!    `progress_bar_color_signal_write_enqueues_paint_only_edge` paints a
//!    `ProgressBar::new(p).color(color_sig)` under a P3.6 widget-tracking scope
//!    (`push_widget_tracking(id, FieldTag::PaintOnly)`), clears the
//!    pending-widget-dirty queue, runs `color_sig.set(other)`, and asserts
//!    `SignalRuntime::peek_pending_widget_dirty()` contains `(id, PaintOnly)` —
//!    the SAME `edge_enqueued_on_write` mechanism the shipped
//!    `progress_bar_bound_signal_write_enqueues_paint_only_edge`
//!    (`p4_9_2_controls_subscription_edge.rs:233`) drives for `self.progress`.
//!    A `.peek()` half-implementation registers NO edge, so the write reaches no
//!    widget subscriber and the dirty set stays empty → RED. This is the genuine
//!    downstream observable; it is reachable now that D2 widened the setter so
//!    `.color(color_sig)` COMPILES (it did not on `main`, where the source-presence
//!    stand-in below was the only valid RED — `E0308: expected Color, found
//!    Signal<Color>`).
//! 2. **The source-presence backstop (loosened per the D2 § Coverage allowance).**
//!    `progress_bar_fill_color_reads_override_via_subscribing_get` now asserts
//!    `fill_color` resolves the override via SOME `.get()` AND that the static
//!    `self.color.unwrap_or(computed.color)` read is GONE — rather than pinning one
//!    literal `.get()` spelling. The behavioral arm above is the mutation-resistant
//!    layer; this keeps the frozen surface from drifting back to the stored constant.
//!
//! ## What this pins (and how it is DISJOINT from the sibling)
//!
//! The sibling `tests/spec_red_p6_6_d_reactive_text_setters.rs::progress_bar_color_setter_accepts_maybe_signal_color`
//! already pins the D2 *signature* widening (`ProgressBar::color` accepts
//! `impl Into<MaybeSignal<Color>>`). That guard greens the moment the param type
//! changes — even for a HALF implementation that widens + stores
//! `Option<MaybeSignal<Color>>` but then resolves the override with a
//! NON-subscribing `.peek()` (or ignores the signal in `paint`). Such a
//! half-change would compile, satisfy the sibling, AND PASS the existing
//! fresh-read differential — yet NEVER repaint live on a color write, because no
//! `(WidgetId, PaintOnly)` subscription edge is ever registered. This witness
//! closes exactly that gap: it pins that `fill_color` reads the override via the
//! SUBSCRIBING `.get()` (the auto-tracking read), inside the body that runs
//! under the runtime paint tracking scope — the load-bearing `.get()`-vs-`.peek()`
//! distinction the shipped `progress.get()` PaintOnly edge already establishes
//! (`p4_9_2_controls_subscription_edge.rs::progress_bar_bound_signal_write_enqueues_paint_only_edge`).
//!
//! ## Why this is a SOURCE-PRESENCE witness (not the behavioral edge idiom)
//!
//! The genuine end-state observable is the `(WidgetId, PaintOnly)` dirty edge,
//! BUT it is not reachable through existing API today: on `main` `pub fn color`
//! accepts only a plain `Color` (progress.rs:282), so a behavioral witness that
//! wrote `ProgressBar::new(p).color(color_signal)` fails to **compile**
//! (`E0308: expected Color, found Signal<Color>` — confirmed empirically before
//! authoring this file), which is an INVALID RED per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("a behavioral test that references
//! absent API won't COMPILE"). The correct idiom for this NEW-API mechanism is
//! therefore source-presence: read the crate SOURCE TEXT (comment-stripped,
//! token-normalized) and assert `fill_color` resolves the override via a
//! subscribing `.get()`. The behavioral PaintOnly-edge arm becomes drivable once
//! D2 lands, at which point the execution phase adds the symmetric color arm to
//! the p4_9_2 subscription-edge suite (which already witnesses the progress
//! edge).
//!
//! ## The gap (file:line on `main`, re-derived comment-stripped @ HEAD c6f915ba9)
//!
//! - `crates/openapp-widgets/src/progress.rs:219` — `color: Option<Color>` (a
//!   stored constant — no signal, no subscription).
//! - `crates/openapp-widgets/src/progress.rs:299-301` — `fill_color` resolves
//!   the override as `self.color.unwrap_or(computed.color)`: a stored
//!   `Option<Color>` read with NO `.get()`. `record_widget_read` never fires for
//!   the override, so no `(id, PaintOnly)` edge is registered and a color write
//!   reaches no widget subscriber.
//! - `paint()` calls `self.fill_color(&computed)` at `progress.rs:404`, INSIDE
//!   the runtime per-widget paint tracking scope
//!   (`push_widget_tracking(id, FieldTag::PaintOnly)`,
//!   `crates/openapp-widget/src/runtime.rs:11509`).
//!
//! ## What greens it (planned wiring — D2)
//!
//! Store `color: Option<MaybeSignal<Color>>` and resolve it in `fill_color` via a
//! SUBSCRIBING `.get()` — e.g. `self.color.as_ref().map(MaybeSignal::get)
//! .unwrap_or(computed.color)`. Because `fill_color` runs inside `paint()` under
//! the PaintOnly tracking scope, the `.get()` calls `record_widget_read`,
//! registering the `(id, PaintOnly)` edge; a later `color_signal.set()` enqueues
//! `(id, PaintOnly)` via `SignalRuntime::propagate_signal_write_to_widget_dirty`
//! (`crates/openapp-signals/src/runtime.rs:639`), drained by
//! `apply_pending_signal_dirty` (`runtime.rs:2988/3023`) → repaint. Reuses the
//! EXISTING paint tracking scope verbatim — ZERO new runtime-dispatched Widget
//! hooks (the binding Phase-6.6 cross-cutting constraint).
//!
//! ## Band-aid-immunity / AP#18 revert-replay (the literal mutation that re-REDs)
//!
//! The assertion matches the SUBSCRIBING `.get()` resolution of the override
//! (`map(MaybeSignal::get)` / `map(|c| c.get())`), NOT the mere presence of a
//! `MaybeSignal` field or a widened signature. After D2 lands, narrowing the
//! read back to a NON-subscribing `.peek()` (`map(MaybeSignal::peek)`), or back
//! to the stored-constant `self.color.unwrap_or(..)`, deletes the matched
//! substring → this witness fails RED again. A widened signature alone (the
//! sibling's surface), a `.peek()` resolution, or a rustdoc MENTION of `.get()`
//! (stripped before matching) cannot satisfy it. That is the proof this pins the
//! SUBSCRIPTION mechanism, not a value re-read.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken or invert.
//!
//! D2 acceptance gate. The behavioral `edge_enqueued_on_write` arm + the loosened
//! source-presence backstop together pin the SUBSCRIPTION mechanism; reverting the
//! `.get()` resolution to `.peek()` (or back to the stored constant) re-REDs them
//! (AP#18). Read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point". Registry: `docs/build/phase6.6/INDEX.md` (stream D — Reactive text
//! styling, card D2).

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widget::SurfaceStyle;
use openapp_widgets::ProgressBar;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning `""` if it does not exist (a missing file IS the absence the gap
/// asserts — never `.expect()`/`panic!`, so a failure lands at the genuine
/// source-presence claim, not a setup panic).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of `.get()` /
/// `MaybeSignal` (e.g. the verbatim Public-API comment block at
/// `progress.rs:237-249`, or a `///` rustdoc example) can NOT false-green this
/// guard (AP#15 idiom — mirrors the sibling `spec_red_p6_6_d_reactive_text_setters.rs`).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize Rust punctuation + whitespace so the matcher is robust to
/// HOWEVER rustfmt writes the tokens. Pads `:` `<` `>` `(` `)` `,` `.` `|` and
/// the `::` path sep with spaces, then collapses whitespace runs — yielding one
/// canonical spelling regardless of source spacing. (Same shape as the sibling's
/// `normalize_ws`, plus `.` and `|` so method-chain / closure forms canonicalize.)
fn normalize_ws(s: &str) -> String {
    let padded = s
        .replace("::", " :: ")
        .replace(':', " : ")
        .replace('<', " < ")
        .replace('>', " > ")
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace(',', " , ")
        .replace('.', " . ")
        .replace('|', " | ");
    let joined = padded.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.replace(": :", "::")
}

/// Comment-stripped + token-normalized `src/progress.rs` CODE.
fn progress_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/progress.rs")))
}

// ─────────────────────────────────────────────────────────────────────────
// D2 (BEHAVIORAL edge — the band-aid-immune gate) — painting a
// `ProgressBar::new(p).color(color_sig)` under a P3.6 widget-tracking scope must
// register a `(id, PaintOnly)` auto-tracking edge via `fill_color`'s subscribing
// `MaybeSignal::get()`, so a later `color_sig.set(other)` enqueues
// `(id, PaintOnly)` onto the pending-widget-dirty queue → the bar repaints LIVE.
// This is the EXACT `edge_enqueued_on_write` mechanism the shipped
// `progress_bar_bound_signal_write_enqueues_paint_only_edge`
// (`p4_9_2_controls_subscription_edge.rs:233`) drives for `self.progress`. A
// `.peek()` half-implementation registers NO edge → empty dirty set → RED.
// ─────────────────────────────────────────────────────────────────────────

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 220.0,
        height: 40.0,
    },
};

/// Paint `widget` under a P3.6 widget-tracking scope keyed on `control_id`, clear
/// the pending-widget-dirty queue, then return whether the `write` closure (the
/// bound-signal `set`) enqueues a `(control_id, PaintOnly)` edge. The EXACT
/// Container-exemplar sequence reused verbatim by
/// `p4_9_2_controls_subscription_edge.rs::edge_enqueued_on_write`:
///   1. `clear_pending_widget_dirty()` — start clean.
///   2. paint under `push_widget_tracking(control_id, PaintOnly)` — the
///      subscribing `fill_color().get()` registers the auto-tracking edge.
///   3. `clear_pending_widget_dirty()` — drop the paint-time edge so only the
///      post-write edge is observed.
///   4. run `write` (the bound `color_sig.set(...)`).
///   5. read `peek_pending_widget_dirty()` for `(control_id, PaintOnly)`.
fn edge_enqueued_on_write<W, F>(control_id: WidgetId, widget: &W, write: F) -> bool
where
    W: openapp_widget::Widget,
    F: FnOnce(),
{
    SignalRuntime::clear_pending_widget_dirty();
    {
        let _guard = SignalRuntime::push_widget_tracking(control_id, FieldTag::PaintOnly);
        let _ = paint_into_mock(widget, BOUNDS);
    }
    SignalRuntime::clear_pending_widget_dirty();
    write();
    let witnessed = SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .any(|(wid, tag)| wid == control_id && tag == FieldTag::PaintOnly);
    SignalRuntime::clear_pending_widget_dirty();
    witnessed
}

fn cid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

// SEAM-TEST-TAXONOMY: cell=P6.6-D2×ProgressBar-color-subscribe; kind=mechanism-witness; mechanism=ProgressBar::paint reads its .color() override via a SUBSCRIBING MaybeSignal::get() in fill_color (progress.rs:299, called at progress.rs:404) under push_widget_tracking(id, PaintOnly) → registers (id, PaintOnly) edge → color_sig.set() enqueues (id, PaintOnly) onto pending-widget-dirty. AP#18: fill_color .get()→.peek() (or →stored constant) drops the edge → empty dirty set → RED. Symmetric to progress_bar_bound_signal_write_enqueues_paint_only_edge (which drives self.progress); DISJOINT from spec_red_p6_6_d_reactive_text_setters.rs (signature only).
#[test]
fn progress_bar_color_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        // The bar's determinate fraction is a SEPARATE signal; the color
        // override is its OWN reactive signal. Painting under the tracking
        // scope subscribes BOTH; we drive ONLY the color signal and witness the
        // color-driven edge.
        let progress = Signal::<f32>::new(0.25);
        let color_sig = Signal::<Paint>::new(Paint::Solid(Color::rgb(0x2E, 0x7D, 0x32)));
        let bar = ProgressBar::new(progress)
            .fill_style(SurfaceStyle::new().background(color_sig.clone()));
        edge_enqueued_on_write(cid(0x6618), &bar, || {
            color_sig.set(Paint::Solid(Color::rgb(0xC6, 0x28, 0x28)))
        })
    });
    assert!(
        witnessed,
        "P6.6 D2 — painting a `ProgressBar::new(p).color(color_sig)` under a P3.6 \
         widget-tracking scope must register a (control_id, PaintOnly) auto-tracking \
         edge via `fill_color`'s SUBSCRIBING `MaybeSignal::get()` (progress.rs:299, \
         called from paint() at progress.rs:404), so a subsequent \
         `color_sig.set(other)` enqueues (control_id, PaintOnly) onto the \
         pending-widget-dirty queue and the bar repaints LIVE. This is the genuine \
         downstream observable the signature-only sibling \
         `spec_red_p6_6_d_reactive_text_setters.rs` CANNOT see: a HALF \
         implementation that widens the setter + stores `Option<MaybeSignal<Color>>` \
         but resolves the override via a NON-subscribing `.peek()` (or ignores the \
         signal in paint) registers NO edge, the set() finds no widget subscriber, \
         and the dirty set stays empty — so this arm fails RED. The AP#18 \
         `fill_color` `.get()`→`.peek()` (or →stored-constant) mutation re-REDs it, \
         proving it pins the SUBSCRIPTION, not a value re-read."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// D2 (source-presence backstop — LOOSENED per the § Coverage allowance) —
// `fill_color` resolves the `.color()` override via SOME `.get()` AND the static
// `self.color.unwrap_or(computed.color)` read is GONE. The behavioral arm above is
// the mutation-resistant layer; this keeps the frozen surface from drifting back
// to the stored constant without over-constraining one literal `.get()` spelling.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P6.6-D2×ProgressBar-fill_color-subscribe-backstop; kind=source-presence(loosened mechanism backstop); mechanism=ProgressBar::fill_color resolves the .color() override via SOME .get() (path or closure form) AND the static self.color.unwrap_or(computed.color) read is GONE (progress.rs:299). AP#18: reverting .get()→.peek() (deletes the .get()) OR back to the stored constant (re-introduces the unwrap_or read) re-REDs it. DISJOINT from spec_red_p6_6_d_reactive_text_setters.rs (which pins only the setter signature).
#[test]
fn progress_bar_fill_color_reads_override_via_subscribing_get() {
    // progress-parts: the fill resolves through the FILL part's shared,
    // subscribing resolver (`SurfaceStyle::resolve_background` → a
    // `MaybeSignal::get()`; card `w3-03` retired the washed variant — the
    // disabled dim is the runtime's layer), over the `primary`
    // accent (owner-look), against the theme that PAINTS the bar
    // (role-valued-colors: a part background may name a role, and a role
    // resolves to the reading theme, never a captured one).
    let code = progress_code();
    let resolve = normalize_ws(".fill .resolve_background(Paint::Solid(accent), ctx.app_theme())");
    assert!(
        code.contains(&resolve),
        "progress-parts — `ProgressBar::paint` must resolve its fill through the \
         FILL part's subscribing resolver (`{resolve}`), so a bound background \
         signal repaints the bar"
    );
    assert!(
        !code.contains(&normalize_ws("fn fill_color")),
        "progress-parts — the per-widget `fill_color` override helper is gone"
    );
}
