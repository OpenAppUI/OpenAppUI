//! P2.7 — §8.3 #11 trace-shape integration test.
//!
//! **Load-bearing assertion:** typing 11 keystrokes into a focused
//! [`openapp_widgets::TextField`] produces a trace stream containing
//! **exactly 11** `event::dispatch`, **exactly 55** `signal::set`,
//! **exactly 11** `widget::paint`, and **exactly 0** `widget::layout`
//! events. (The `signal::set` count was 110 in the SA57/reactive-focus/C6
//! era; the signal-owned-caret lane — 79f65b4a7 — collapsed the four
//! per-keystroke caret mirror signals into one canonical `CursorState`
//! write whose `position`/`position_usv`/`cursors`/`primary_index`
//! projections are read-only deriveds that no longer emit `signal::set`,
//! and made `visible` change-guarded so it never toggles in a no-time
//! typing burst — see docs/selection-text-inventory.md "Removed
//! duplication" + "Units and invariants". The historical narrative below
//! is kept for provenance; the live counts are the assertions.)
//! The 0-`widget::layout` claim is the canonical Phase-2
//! paint-cache reachability claim — keystrokes that fit within the
//! current laid-out width must not cause the runtime to re-run
//! [`openapp_widget::Runtime::layout`] (the cache hot path covers
//! the paragraph re-shape; only [`openapp_widget::Runtime::paint`]
//! runs per signal write).
//!
//! Per AC #22 (P2.7 card): strict equality (NOT `>=`); the AC
//! mirrors P2.8 #14's atomicity AC #25 form.
//!
//! # signal::set fan-out (post-P1.8.4 + post-SA57)
//!
//! P1.8.4 ([SA43] root cause; commit 65f127a "Signal-backed
//! observability") added an `observation` signal bundle on
//! [`openapp_widgets::TextField`] — three observer-facing signals
//! (`text`, `length`, `caret_snapshot`) that publish snapshots
//! alongside the existing `version` bump. The keystroke path now
//! routes through `bump_version_and_publish`, which writes **four**
//! signals per keystroke (1 × `version` + 3 × `observation::*`).
//!
//! SA57 extended the keystroke path: post-mutation the caret advances
//! via `caret.set_position(...)`, which `mutate_primary` writes
//! through three reactive Signal cells (`cursors`, `primary_index`,
//! `position`) plus `bump_visible` writes through one
//! (`visible`) — four additional `signal::set` events per keystroke.
//!
//! Pre-P1.8.4 (P2.7 era) this test asserted 11 signal::set events
//! — one per keystroke matching the single `version.set` write.
//! Post-P1.8.4, the count was `11 keystrokes × 4 signals = 44`.
//! Post-SA57 the count was `11 keystrokes × 8 signals = 88`
//! (version + 3×observation::* + 4 caret-internal signals via
//! `caret.set_position`'s `mutate_primary` + `bump_visible`).
//! Post-reactive-focus the count was `11 × 9 = 99`: the
//! single-source-focus change exposes the caret position as a
//! reactive `position_usv: Signal<usize>` (the USV mirror written
//! change-guarded in `Caret`'s `set_primary_position` funnel,
//! self-registered into the arena caret-position registry by
//! `TextField::register_drop_targets`) — a 9th distinct signal.
//!
//! **Post-C6 (caret-anchored editing) the count is `110`.** The
//! TextField's `Widget::handle` TextInput arm now calls
//! `ctx.damage_caret()` on a real edit (C6); the runtime's
//! `drain_caret_damage` (the C3 wake-bridge) then sets the focused
//! caret SOLID via `CaretView.visible.set(true)` — so the caret does
//! not blink-away mid-keystroke (native parity). That is a SECOND
//! `visible` write per keystroke (the first is `bump_visible` inside
//! `set_position`). So `visible` fires 22× and the other 8 distinct
//! signals fire 11× each: `8 × 11 + 22 = 110`. The structural shape
//! check below (`distinct_signal_ids == 9`; exactly one — `visible` —
//! fires 22×, the rest 11×) is the durable assertion; the bare count
//! of 110 is a derived observable. SA39 is NOT in the keystroke path
//! (`Button::handle` never fires here — TextField uses
//! `Widget::handle`); SA39's `ctx.request_repaint()` is
//! irrelevant to this trace stream.
//!
//! # Substrate
//!
//! Constructs a per-window [`openapp_widget::Runtime`] directly,
//! inserts a single [`TextField`] as the root, then drives 11
//! synthetic [`UiEvent::TextInput`] events. Layout runs ONCE before
//! the assertion window opens (to populate bounds); the post-drain
//! trace stream is the assertion target.
//!
//! # Why TextInput, not KeyDown
//!
//! The runtime emits `event::dispatch` per `dispatch_event` call.
//! `UiEvent::TextInput { text: "h" }` is the canonical
//! "single-character entered" event TextField's Widget::handle
//! routes through its `handle_text_input` body — which mutates the
//! model and calls `bump_version_and_publish`, emitting four
//! `signal::set` events (`version`, `observation::text`,
//! `observation::length`, `observation::caret_snapshot`).

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_paint::test_support::build_test_painter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_text::EditHistory;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::text_field;
use skia_safe::{surfaces, ImageInfo};

/// Allocate a fresh Skia raster surface for the painter.
fn new_skia_surface(width: u32, height: u32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((width as i32, height as i32), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation")
}

/// PLAN §8.3 #11 — editing produces expected trace shape.
///
/// 11 `event::dispatch`, 110 `signal::set` (9 distinct signal_ids;
/// `visible` fires 22×, the other 8 fire 11× — see
/// `bump_version_and_publish` in `text_field.rs` for the 4
/// observation/version signals, plus `Caret::set_position` in
/// `caret.rs` for the 4 caret-internal signals (`cursors`,
/// `primary_index`, `position`, `visible`), plus the `position_usv`
/// caret-position mirror, plus the C6 `drain_caret_damage` SOLID-on-
/// edit `visible.set(true)` that doubles `visible`), 11 `widget::paint`,
/// **0** `widget::layout`. The 0-`widget::layout` claim is the
/// load-bearing perf claim — the runtime's `Runtime::paint` body must
/// NOT internally re-trigger layout for a TextField whose content fits
/// within current width.
///
/// SA43: 11 → 44 (P1.8.4 fan-out). SA57: 44 → 88 (caret-advance
/// fan-out). reactive-focus: 88 → 99 (the `position_usv` 9th signal).
/// **C6: 99 → 110** — the caret-anchored TextInput path calls
/// `ctx.damage_caret()`, whose `drain_caret_damage` sets the caret
/// SOLID (`visible.set(true)`), a SECOND `visible` write per keystroke
/// (caret-doesn't-blink-while-typing native parity). The
/// 9-distinct-signal_id structural shape check below (one fires 22×,
/// the rest 11×) is the durable assertion; the count of 110 is derived.
#[test]
fn editing_produces_expected_trace_shape() {
    on_main(|| {
        // SA49 — install the openapp-text registry factory so the
        // arena's `__register_text_model` pass receives a real
        // `TextModelRegistryImpl` (returns non-zero tokens) rather
        // than the `NoopTextModelRegistry` fallback (returns 0).
        // Post-SA49 the TextField's `__register_text_model` body
        // calls `TextModelId::from_token(token)` which panics on 0;
        // the factory install makes this test mirror production
        // wiring. Idempotent — first installer wins.
        openapp_text::install_default_text_model_registry_factory();

        // Construct the runtime + insert a single TextField as root.
        let mut runtime = Runtime::new(WindowId::MAIN);
        let widget = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
        let caret_follow_id =
            openapp_widgets_testkit::EditorProbe::of(&widget).caret_follow_source();
        let widget_box: Box<dyn Widget> = Box::new(widget);
        let (widget_id, _handle) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);

        // Focus the widget so non-spatial events (TextInput) reach it.
        runtime.set_focus(Some(widget_id));

        // Layout ONCE — populates `WidgetBounds` so the paint pass
        // can emit `widget::paint` per visible widget. We do this
        // BEFORE installing the trace subscriber, so the
        // `widget::layout` events from this initial layout are NOT
        // counted in the assertion window.
        let mut initial = build_test_painter(new_skia_surface(400, 40));
        runtime.tick(
            &[],
            Size {
                width: 400.0,
                height: 40.0,
            },
            &mut initial,
        );

        let caret_geometry_id = runtime
            .arena()
            .caret_view_for(widget_id, |view| {
                view.prepared_geometry_signal()
                    .expect("TextField publishes prepared caret geometry")
                    .id_for_test_support()
            })
            .expect("mounted TextField has a caret view");

        let caret_visibility_id = runtime
            .arena()
            .caret_view_for(widget_id, |view| {
                view.visible_signal().id_for_test_support()
            })
            .expect("canonical caret blink source");

        // Install the test subscriber AFTER initial layout so the
        // event stream we count starts at zero.
        let installed = TestSubscriber::install();

        // Drive 11 keystrokes. "hello world" = 11 ASCII chars.
        // Each keystroke:
        //   1. emits `event::dispatch` (1× — the Runtime's
        //      `dispatch_event` parent span around the three-phase
        //      walk).
        //   2. dispatches into the TextField's `handle_text_input`
        //      body which mutates the model and writes to the
        //      `version: Signal<u64>` cell, emitting `signal::set`
        //      (1×).
        //   3. After the dispatch, we manually call `runtime.paint`
        //      to drive the per-keystroke repaint that the
        //      production frame loop would have run on the next
        //      tick. `paint_subtree` emits `widget::paint` per
        //      visible widget (1× for the lone TextField root).
        //
        // We DO NOT call `runtime.layout` between keystrokes — that
        // is the load-bearing 0-`widget::layout` discipline. The
        // §8.3 #11 trace shape requires that typing into a
        // TextField does not retrigger layout.
        let mut follow_per_edit = Vec::new();
        for ch in "hello world".chars() {
            let before_trace = installed.subscriber().records().len();
            // Drain any pre-keystroke residue (focus events fired
            // by the focus.focus() call land on the first
            // dispatch_event; we drain BEFORE the keystroke proper
            // so each iteration's contribution is isolated).
            // Actually: drain ONCE before the loop is sufficient
            // since the focus events were dispatched at .focus()
            // time which preceded the subscriber install.
            let _ = ch;
            let event = openapp_platform::input_recipe::TextInput {
                text: ch.to_string(),
            }
            .build();
            let _ = runtime.dispatch_event(&event);
            // Flush queued signal writes — the version.set from the
            // dispatch enqueued a write; flush_signals drains it
            // before paint so the next paint sees the new value.
            // (signal::set was already emitted at .set() time, not
            // at flush time.)
            let _ = runtime.flush_signals();

            // Paint once. We use a fresh Skia surface per frame so
            // the painter doesn't accumulate state.
            let surface = new_skia_surface(400, 40);
            let mut painter = build_test_painter(surface);
            runtime.paint(&mut painter as &mut dyn Painter);
            let records = installed.subscriber().records();
            follow_per_edit.push(records[before_trace..].iter().filter(|record| {
                record.kind == openapp_trace::TraceKind::Event && record.name == "signal::set"
                    && record.fields.iter().any(|(name, value)| name == "signal" && matches!(value, OwnedFieldValue::U64(id) if *id == caret_follow_id))
            }).count());
        }

        // ── Strict equality assertions (per AC #22) ────────────────
        //
        // PLAN §8.3 #11: strict equality (NOT >=). The 0-
        // `widget::layout` discipline mirrors the §8.3 #14 atomicity
        // AC #25 form for P2.8. SA43: signal::set assertion is now
        // a structural shape check (4 distinct signal_ids × 11
        // firings each = 44) so that future fan-out changes in
        // `bump_version_and_publish` produce a directly diagnostic
        // failure rather than an opaque count mismatch. SA57: the
        // keystroke path now also calls `caret.set_position(...)`
        // which fans through 4 caret-internal signals, so the
        // structural shape was 8 distinct signal_ids × 11 firings
        // each = 88. reactive-focus: the single-source-focus change
        // exposes the caret position as a reactive `position_usv`
        // (`Signal<usize>`) self-registered into the arena caret-
        // position registry; it fires once per caret advance, a 9th
        // distinct signal, so the shape is now 9 × 11 = 99.
        let dispatch_count = installed.subscriber().count_named("event::dispatch");
        let signal_count = installed.subscriber().count_events_named("signal::set");
        let paint_count = installed.subscriber().count_spans_named("widget::paint");
        let layout_count = installed.subscriber().count_spans_named("widget::layout");

        assert_eq!(
            dispatch_count, 11,
            "expected exactly 11 event::dispatch events; got {dispatch_count}",
        );
        // Native focus activates both documented C6 SOLID writers (22 writes
        // on the actual visible source). The engine follow publishes its
        // first binding plus one per edit (12); the other six sources each
        // publish once per edit (66).
        assert_eq!(
            signal_count, 100,
            "expected the exact named-source shape: 66 + 22 + 12"
        );
        assert_eq!(
            follow_per_edit,
            [2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
            "first follow binding occurs once; subsequent edits publish once"
        );

        // Verify bounded fan-out, not only a total that could hide uneven writes.
        let mut sig_ids: Vec<u64> = Vec::new();
        for r in installed.subscriber().records() {
            if r.kind == openapp_trace::TraceKind::Event && r.name == "signal::set" {
                for (k, v) in &r.fields {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            sig_ids.push(*n);
                        }
                    }
                }
            }
        }
        let mut distinct = sig_ids.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 8,
            "expected eight distinct source identities including prepared caret geometry and follow target; got {distinct:?}");
        assert_eq!(
            sig_ids.iter().filter(|id| **id == caret_geometry_id).count(),
            11,
            "the additional source must be exactly one prepared caret rectangle publication per edit",
        );
        assert_eq!(
            sig_ids.iter().filter(|id| **id == caret_follow_id).count(),
            12,
            "the actual field follow target publishes its first binding plus eleven edits"
        );
        assert_eq!(
            sig_ids
                .iter()
                .filter(|id| **id == caret_visibility_id)
                .count(),
            22,
            "the canonical blink source owns both documented SOLID-on-edit writes"
        );
        // Every other source fires exactly once per keystroke; no hidden fan-out.
        for id in &distinct {
            let n = sig_ids.iter().filter(|s| **s == *id).count();
            assert_eq!(
                n,
                if *id == caret_visibility_id {
                    22
                } else if *id == caret_follow_id {
                    12
                } else {
                    11
                },
                "unexpected fan-out for named source {id}; got {n}",
            );
        }

        assert_eq!(
            paint_count, 11,
            "expected exactly 11 widget::paint spans; got {paint_count}",
        );
        // Load-bearing claim: typing within current width must NOT
        // retrigger layout. If this asserts > 0, either the runtime's
        // paint body is internally re-running layout, or the test
        // is calling `runtime.layout(...)` inside the loop (which
        // it must not).
        assert_eq!(
            layout_count, 0,
            "expected exactly 0 widget::layout spans during typing; got {layout_count}",
        );

        // Hold installed alive until the end so the global
        // subscriber slot doesn't restore mid-assertion.
        drop(installed);
    });
}

/// Mirror of common's helpers but used internally; the canonical
/// `count_named` from `TestSubscriber` discriminates events from
/// span enters via the `kind` field, so we use the scoped helpers
/// (`count_events_named` / `count_spans_named`) for shape clarity.
#[allow(dead_code)]
fn _unused() {}
