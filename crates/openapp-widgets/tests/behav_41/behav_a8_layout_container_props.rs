//! CARD A8 — `group_box` / `toolbar` / `column` / `row` adopt the
//! PROPERTIES-axis [`Styled`] trait (A6, proven on `Container` in A6). The
//! ad-hoc per-widget builders (`padding` on all four; `background` on toolbar +
//! group_box; `border` / `corner_radius` on group_box) are REPLACED by the
//! trait vocabulary — same names, same `impl Into<MaybeSignal<T>>` bound.
//!
//! What this file pins (band-aid-immune, contract-level):
//!
//!  1. **Vocabulary present / replaced.** A generic `fn needs_styled<T: Styled>`
//!     accepts all four widgets, and the migrated builders compile with BOTH a
//!     plain value (source-compat) AND a `Signal<_>` (the reactive capability
//!     the ad-hoc builders had — and, for the layout containers' `padding`, one
//!     the STATIC field lacked). A compile witness: if it builds, the contract
//!     holds.
//!
//!  2. **Pure-layout `padding` RE-MEASURES, not merely repaints (Column, Row).**
//!     The card's load-bearing claim. A bound `padding` signal, when written,
//!     enqueues a `(id, FieldTag::LayoutAffecting)` dirty edge — driven through
//!     the SAME production path the reconcile uses: the widget's
//!     `taffy_style_contribution()` read under
//!     `push_widget_tracking(id, LayoutAffecting)` (`shadow.rs:1734/1755`, the
//!     sole LayoutAffecting subscription site). That edge sets `layout_dirty`
//!     (a re-measure), the granularity a paint-only edge would NOT reach.
//!
//!  3. **GroupBox `padding` likewise re-measures** — its `FillContainer`
//!     contribution reads the resolved padding under the same guard.
//!
//!  4. **A STATIC padding registers NO edge** (non-vacuity + no
//!     over-subscription): an unrelated signal write never dirties a
//!     static-padding container, because `MaybeSignal::value(..).get()` does not
//!     `record_widget_read`.
//!
//! The observable is ALWAYS the genuine pending-widget-dirty queue
//! (`peek_pending_widget_dirty`) — never a source string or a return value. The
//! `behav_p66_cov_progressbar_color_no_layout_edge.rs` precedent is the template.
//!
//! Complementary coverage kept green through this migration (that IS the
//! byte-identical proof, so it is not duplicated here): the toolbar theme-fill
//! lineage (`behav_toolbar_theme_fill.rs`), GroupBox's default hairline frame +
//! title-band retirement (`behav_p62_group_box_*`), and GroupBox's reactive
//! `border` / `corner_radius` repaint edge (`behav_reactive_parity_sweep.rs`).
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Insets, WidgetId};
use openapp_paint::Paint;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_style::Border;
use openapp_widget::Widget;
use openapp_widgets::{column, group_box, row, toolbar, Column, GroupBox, Row, Styled, Toolbar};

use crate::common::on_main;

fn cid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

// ───────────────────────────────────────────────────────────────────────────
// 1. VOCABULARY — the four widgets implement `Styled`, and the migrated
//    builders compile with a plain value AND a `Signal<_>`.
// ───────────────────────────────────────────────────────────────────────────

/// Proves each widget implements the `Styled` trait (the vocabulary is present
/// via the trait, not an inherent copy). If the ad-hoc builders had merely been
/// kept, this bound would still hold ONLY if they wrote `impl Styled` — which is
/// the adoption. Compile witness.
fn needs_styled<T: Styled>(t: T) -> T {
    t
}

/// The old ad-hoc call-site spellings must compile UNCHANGED against the trait
/// (plain values, the pre-A8 args) AND newly accept a `Signal<_>` (reactive).
/// This is a compile witness — building it IS the "same names, same `Into`
/// bounds, no capability regression, padding gains reactivity" proof.
#[allow(dead_code)]
fn old_and_new_call_sites_compile() {
    let pad = Signal::new(Insets::uniform(4.0));
    let bg = Signal::new(Paint::TRANSPARENT);

    // Column / Row — pure layout: `padding`, plain and reactive.
    let _c: Column = needs_styled(column().padding(Insets::uniform(8.0)));
    let _c2: Column = column().padding(pad.clone());
    let _r: Row = needs_styled(row().padding(Insets::uniform(8.0)));
    let _r2: Row = row().padding(pad.clone());

    // Toolbar — `padding` + `background`, plain and reactive.
    let _t: Toolbar = needs_styled(
        toolbar()
            .padding(Insets::uniform(8.0))
            .background(Paint::TRANSPARENT),
    );
    let _t2: Toolbar = toolbar().padding(pad.clone()).background(bg.clone());

    // GroupBox — `padding` + `background` + `border` + `corner_radius`,
    // plain and reactive.
    let _g: GroupBox = needs_styled(
        group_box("Settings")
            .padding(Insets::uniform(8.0))
            .background(Paint::TRANSPARENT)
            .border(Border::NONE)
            .corner_radius(8.0),
    );
    let _g2: GroupBox = group_box("Settings")
        .padding(pad.clone())
        .border(Signal::new(Border::NONE))
        .corner_radius(Signal::new(2.0));
}

// ───────────────────────────────────────────────────────────────────────────
// Shared driver: read `widget.taffy_style_contribution()` under the reconcile's
// LayoutAffecting tracking scope (the sole production LayoutAffecting
// subscription site), write the padding signal, and report whether a
// `(id, LayoutAffecting)` dirty edge landed. Returns `true` iff a re-measure
// was scheduled.
// ───────────────────────────────────────────────────────────────────────────
fn padding_signal_enqueues_layout_edge<W: Widget>(
    id: WidgetId,
    widget: &W,
    write: impl Fn(),
) -> bool {
    // Subscribe under LayoutAffecting exactly as `shadow.rs` wraps the
    // per-widget `taffy_style_contribution()` read (shadow.rs:1734 guard →
    // :1755 read). A reactive `padding` resolved via a subscribing `.get()` in
    // that contribution registers a `(id, LayoutAffecting)` subscriber here.
    SignalRuntime::clear_pending_widget_dirty();
    {
        let _g = SignalRuntime::push_widget_tracking(id, FieldTag::LayoutAffecting);
        let _ = widget.taffy_style_contribution();
    }
    // Drop the construction/subscribe-time edges; observe ONLY the post-write.
    SignalRuntime::clear_pending_widget_dirty();
    write();
    let edges = SignalRuntime::peek_pending_widget_dirty();
    let seen = edges
        .iter()
        .any(|(wid, tag)| *wid == id && *tag == FieldTag::LayoutAffecting);
    SignalRuntime::clear_pending_widget_dirty();
    seen
}

// ───────────────────────────────────────────────────────────────────────────
// 2. Column — a bound `padding` write RE-MEASURES (LayoutAffecting edge).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn column_padding_signal_re_measures() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let pad = Signal::new(Insets::uniform(4.0));
            let col = column().padding(pad.clone());
            let id = cid(0xA801);
            let re_measured =
                padding_signal_enqueues_layout_edge(id, &col, || pad.set(Insets::uniform(16.0)));
            assert!(
                re_measured,
                "CARD A8 — a bound `Column::padding` write must enqueue a \
                 (id, LayoutAffecting) edge: padding is a layout-affecting RESET \
                 property read through `taffy_style_contribution()` under the \
                 reconcile's `push_widget_tracking(id, LayoutAffecting)` guard, so \
                 a `set()` must RE-MEASURE, not merely repaint. If this is absent, \
                 padding was made static or read only at paint time — the exact \
                 regression this card forbids."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// 3. Row — same re-measure contract.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn row_padding_signal_re_measures() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let pad = Signal::new(Insets::uniform(4.0));
            let r = row().padding(pad.clone());
            let id = cid(0xA802);
            let re_measured =
                padding_signal_enqueues_layout_edge(id, &r, || pad.set(Insets::uniform(16.0)));
            assert!(
                re_measured,
                "CARD A8 — a bound `Row::padding` write must enqueue a \
                 (id, LayoutAffecting) edge (re-measure). See `column_*` for the \
                 rationale."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// 4. GroupBox — a bound `padding` write RE-MEASURES (its `FillContainer`
//    contribution reads the resolved padding under the same guard).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn group_box_padding_signal_re_measures() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let pad = Signal::new(Insets::uniform(12.0));
            let gb = group_box("Frame").padding(pad.clone());
            let id = cid(0xA803);
            let re_measured =
                padding_signal_enqueues_layout_edge(id, &gb, || pad.set(Insets::uniform(24.0)));
            assert!(
                re_measured,
                "CARD A8 — a bound `GroupBox::padding` write must enqueue a \
                 (id, LayoutAffecting) edge: GroupBox's `FillContainer` \
                 `taffy_style_contribution` reads the resolved padding, so a \
                 padding `set()` RE-MEASURES the content-box inset."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// 5. NON-VACUITY / no over-subscription — a STATIC padding registers NO edge.
//    An unrelated signal write must never dirty a static-padding container:
//    `MaybeSignal::value(..).get()` clones the value and does not
//    `record_widget_read`. If this fired, the re-measure assertions above could
//    be vacuously satisfied by a widget that over-subscribes every signal.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn static_padding_registers_no_layout_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // STATIC padding — the `MaybeSignal::value` back-compat path.
            let col = column().padding(Insets::uniform(8.0));
            let id = cid(0xA804);
            // An UNRELATED signal the column is NOT bound to.
            let unrelated = Signal::new(Insets::uniform(1.0));
            let edged = padding_signal_enqueues_layout_edge(id, &col, || {
                unrelated.set(Insets::uniform(2.0))
            });
            assert!(
                !edged,
                "CARD A8 non-vacuity — a STATIC `Column::padding` must register NO \
                 padding subscriber, so writing an UNRELATED signal enqueues no \
                 (id, LayoutAffecting) edge. An edge here means the adoption \
                 over-subscribes the static back-compat path (and would make the \
                 re-measure assertions vacuous)."
            );
        });
    });
}
