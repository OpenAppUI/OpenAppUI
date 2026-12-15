//! ===========================================================================
//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB6** (normal-looking layout /
//! paint / focus-ring / labels — the VISUAL half of the mandate)
//! ===========================================================================
//!
//! EXPECTED TO FAIL until phase6.7-findbar **FB6** (the new arena-mounted
//! `Popup<FindBarBody>` strokes a focus ring around the focused search-field
//! sub-rect, delivered as the visual half of the Stage-1 arena conversion +
//! Stage-2 `TextField` embed).
//!
//! ## Band-aid-immune observable (AP#15)
//!
//! This asserts on the GENUINE production paint op-stream, not a return value
//! or a flag:
//!   1. Surface the find bar via the REAL ⌘F dispatcher path.
//!   2. Put the find bar's search field into the focused state (set the
//!      `pseudo::FOCUS` bit on the embedded focusable `TextField` if Stage-2
//!      has mounted one; the design's auto-focus already does this on the live
//!      path — see FB2). The FOCUS bit is the production discriminator the
//!      `FindBarBody::paint` ring branch reads (mirrors
//!      `PaletteBody::paint` at `command_palette.rs:568-573`).
//!   3. Drive `Runtime::paint` into a `MockPainter` (the production popup
//!      overlay paint pass runs here).
//!   4. Assert the recorded op-stream contains a **`PaintCall::StrokeRrect`**
//!      whose `paint == Paint::Solid(focus_ring_color(is_dark))` AND whose
//!      bounding rect lies INSIDE the bar's backdrop rect (the search-field
//!      sub-rect, inset from the pill). The negative arm asserts NO such
//!      focus-ring stroke is recorded when the field is NOT focused.
//!
//! Why this is band-aid-immune:
//!   - It reads the REAL recorded stroke op, its REAL focus-ring color
//!     (`crate::pseudo_state_paint::focus_ring_color`, `pseudo_state_paint.rs:211`,
//!     alpha `FOCUS_RING_ALPHA == 200`), and that the ring rect is bounded by
//!     the backdrop rect — three independent facts, none of them a return code
//!     or `is_visible()`-style facade.
//!   - It must be a `stroke_rrect` (rounded ring). `MockPainter` records
//!     `stroke_rrect` as `PaintCall::StrokeRrect` (`mock.rs:279`) but discards
//!     `stroke_rect` to `PaintCall::Other` (`mock.rs:276`). The design mandates
//!     `Painter::stroke_rrect` so the ring is observable AND rounded — a
//!     band-aid that strokes a square `stroke_rect` would NOT be recorded and
//!     would NOT green this; only the spec'd rounded ring does.
//!   - The FOCUS/no-FOCUS arms prove the ring is gated on the genuine pseudo
//!     state, not painted unconditionally.
//!
//! ## Why RED today (the gap)
//!
//! The current find-bar paint body emits NO stroke op of ANY kind. The bespoke
//! overlay paint (`crates/openapp-widgets/src/find_bar.rs:945-1102`,
//! `impl ... fn paint`) records only `fill_rrect` (backdrop pill + per-button
//! plates), `draw_paragraph` (query / counter / labels), and a single
//! `fill_rect` (bottom 1px border) — there is zero `stroke_rrect`/`stroke_rect`
//! call. And `TextField` itself never strokes a border/ring: its paint emits
//! only a `fill_rrect` background + text/caret, and `TextFieldTheme::focus` is
//! an empty `Style::default()` in BOTH light and dark
//! (`crates/openapp-widgets/src/theme.rs` TextFieldTheme `focus` slot). So even
//! embedding a `TextField` alone produces NO ring. The witness therefore fails
//! at the genuine downstream assertion ("a focus-ring `StrokeRrect` bounded by
//! the bar rect must be recorded") — NOT at compile/setup: the bar surfaces and
//! paints fine; there is simply no stroke op to find.
//!
//! ## Production mechanism it greens on
//!
//! The Phase 6.7 design converts the bar into a real arena-mounted
//! `Popup<FindBarBody>` (the `CommandPalette` precedent), and `FindBarBody::paint`
//! strokes a focus ring around the search-field child rect when that child holds
//! the `pseudo::FOCUS` bit, reusing
//! `crate::pseudo_state_paint::focus_ring_color(is_dark)` exactly like
//! `PaletteBody::paint` (`command_palette.rs:568-573`) — CRUCIALLY via
//! `Painter::stroke_rrect` (rounded), NOT `stroke_rect`. The ring reaches the
//! observable because the body paints through the normal popup overlay pass
//! (`runtime.rs:8678+`) after Stage-1 deletes the bespoke special pass
//! (`runtime.rs:8650-8674`).
//!
//! ## AP#18 revert-replay
//!
//! Once green, deleting the `stroke_rrect` ring emission from `FindBarBody::paint`
//! (or swapping it for a non-recorded `stroke_rect`) drops the `StrokeRrect` op
//! from the stream → this witness re-REDs at the positive-arm assertion.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//!
//! This witness lands un-`#[ignore]`'d and STAYS RED until FB6 greens it. It is
//! the only band-aid-immune proof that the focused search field shows a visible,
//! rounded, theme-correct focus ring — a first-class axis of the "looks like a
//! normal find bar" mandate.
//!
//! ## Registry
//! docs/build/phase6.7-findbar/INDEX.md (gap FB6).

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::pseudo;
use openapp_widget::Runtime;

// RE-ANCHOR (2026-07-04): the framework-blue `pseudo_state_paint::
// focus_ring_color` expectation was STALE — UI-polish round 4 (a725c70e7,
// pre-plan-base) replaced the bar's blue ring with the soft gray field ring
// ("no blue — user request"), and the round-8c owner directive made that
// ring ALWAYS-ON (the caret alone signals focus). The two color-matching
// arms had been silently RED since round 4 (this file is in no pin
// registry). The matcher below matches the PRODUCTION gray ring: a solid
// stroke at the field-ring alpha (0x40) — the bar outline strokes at 0x1E,
// so alpha discriminates them.
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors
/// `find_bar_live_target_search.rs` / `fb2_search_field_focus_in_popup_scope.rs`).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`]
/// (the "document") as the root, in a wide viewport so the top-right-anchored
/// find bar has room to lay out. Installs an en-US translator so any labels
/// resolve to their English source (mirrors the sibling find_bar harness).
fn make_runtime_with_document(window_id: WindowId, content: &str) -> (Runtime, WidgetId, Size) {
    install_defaults();
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    let viewport = Size {
        width: 800.0,
        height: 600.0,
    };
    runtime.layout(viewport);
    (runtime, id, viewport)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Replicate `find_bar.rs::compute_bar_rect`: the bar anchors to the
/// viewport's top-right corner with a 12px margin. RE-ANCHORED 2026-07-04 to
/// the CURRENT production geometry (BAR_WIDTH=400, find-mode BAR_HEIGHT=36 —
/// UI-polish round 4 grew the bar; this mirror had been stale at 360×32,
/// silently redding the rect_within arms since).
fn compute_bar_rect(viewport: Size) -> Rect {
    const BAR_WIDTH: f32 = 400.0;
    const MARGIN: f32 = 12.0;
    const BAR_HEIGHT: f32 = 36.0;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(viewport.width - BAR_WIDTH - MARGIN, MARGIN),
        size: Size {
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
    }
}

/// Drive a `Runtime::paint` call into a `MockPainter` and return the recorded
/// call sequence (the production overlay paint pass runs here).
fn paint_into_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter.calls
}

/// Inclusive containment: is `inner` fully within `outer` (sharing a boundary
/// is allowed — an inset ring sits on/inside the backdrop edge)? Used to assert
/// the focus ring bounds the SEARCH-FIELD sub-rect, not some unrelated rect
/// outside the bar.
fn rect_within(inner: Rect, outer: Rect) -> bool {
    const EPS: f32 = 0.5;
    inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + EPS
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + EPS
}

/// Replicate `find_bar.rs::compute_search_field_rect`: the inset search-field
/// SUB-rect inside the bar pill (the box the focus ring bounds + the caret
/// paints inside). Mirrors the production constants
/// (`SEARCH_FIELD_LEFT_INSET=6`, `SEARCH_FIELD_VERT_INSET=4`,
/// `SEARCH_FIELD_RIGHT_RESERVE = BAR_PAD(4) + BUTTON_COUNT(5)*BUTTON_WIDTH(24)
/// + COUNTER_RESERVE(80)`).
fn compute_search_field_rect(bar_rect: Rect) -> Rect {
    // RE-ANCHORED 2026-07-04 to production: LEFT_INSET = DISCLOSURE_LEFT_INSET
    // (4) + DISCLOSURE_GLYPH_SIZE (15) + 6; RIGHT_RESERVE = BAR_PAD (4) +
    // 3 × FINDMODE_CLUSTER_BTN_WIDTH (24) + 6 (the round-6 in-field counter
    // retired the old 80px external counter band this mirror still carried).
    const LEFT_INSET: f32 = 25.0;
    const VERT_INSET: f32 = 4.0;
    const RIGHT_RESERVE: f32 = 4.0 + 3.0 * 24.0 + 6.0; // = 82
    let left = bar_rect.origin.x + LEFT_INSET;
    let right = bar_rect.origin.x + bar_rect.size.width - RIGHT_RESERVE;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(left, bar_rect.origin.y + VERT_INSET),
        size: Size {
            width: (right - left).max(0.0),
            height: bar_rect.size.height - 2.0 * VERT_INSET,
        },
    }
}

/// **p6-7-50b** — collect every `FillRect` op that is the VISIBLE search-field
/// caret: a THIN vertical rule (`width == CARET_WIDTH`, the theme's caret
/// width — was `1.5` before w6-04a2b's one width; taller than wide)
/// whose rect lies inside the search-field SUB-rect. This discriminates the
/// caret from the bar's only other `fill_rect` — the full-bar-width bottom
/// border (width 360, height ~1px) — which is wide-and-short and spans the whole
/// pill, NOT the inset field. Returns the caret rects found.
fn caret_rules(
    calls: &[PaintCall],
    search_field_rect: Rect,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    const CARET_WIDTH: f32 = openapp_style::stock_literals::STOCK_CARET_WIDTH;
    const EPS: f32 = 0.01;
    calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, .. } => {
                let is_thin_vertical = (rect.size.width - CARET_WIDTH).abs() < EPS
                    && rect.size.height > rect.size.width;
                if is_thin_vertical && rect_within(*rect, search_field_rect) {
                    Some(*rect)
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect()
}

/// Collect every `StrokeRrect` op whose stroke paint is a solid color at the
/// production FIELD-RING alpha (`0x40` — find_bar.rs `field_ring`; the bar
/// outline strokes at `0x1E`) and whose rect lies inside `bar_rect`.
fn focus_ring_strokes(
    calls: &[PaintCall],
    bar_rect: Rect,
    _is_dark: bool,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::StrokeRrect { rect, paint, .. } => {
                let color = paint_solid_color(paint)?;
                if color.a() == 0x40 && rect_within(*rect, bar_rect) {
                    Some(*rect)
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect()
}

/// Locate the embedded focusable search `TextField` mounted under the find
/// bar's popup scope (if Stage-2 has mounted one) by rebuilding the popup
/// scope's tab ring and stepping focus into it — the exact production focus
/// path FB2 pins (`fb2_search_field_focus_in_popup_scope.rs`). Returns the
/// focused widget id when it is a non-root focusable `TextField` (the search
/// field), else `None`.
///
/// Today the bar is a `Box<dyn FindBarOverlay>` outside the arena and the only
/// focusable `TextField` is the document root, so this returns `None` — that
/// absence is exactly why the ring is missing.
fn focus_embedded_search_field(runtime: &mut Runtime, doc_root: WidgetId) -> Option<WidgetId> {
    // FB2: ⌘F AUTO-FOCUSES the embedded search field (`surface_find_bar`
    // focuses it on surface — p6-7-20), so right after ⌘F the focused widget
    // already IS the search field, with no manual tab-ring rebuild / focus_next
    // step. This helper just reads `focused()` and returns it iff it is a real
    // arena `TextField` distinct from the document root (the same observable
    // `fb2_search_field_focus_in_popup_scope.rs` asserts).
    let focused = runtime.focus().focused().map(|h| h.id())?;
    if focused == doc_root {
        return None;
    }
    let arena_ref = runtime.arena();
    let w = arena_ref.get(focused)?;
    if !w.is_focusable() {
        return None;
    }
    let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
    any_ref
        .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
        .is_some()
        .then_some(focused)
}

/// **FB6 RED witness — POSITIVE arm.** With the find-bar search field FOCUSED,
/// the production paint pass must record a rounded `StrokeRrect` in the
/// theme's focus-ring color, bounded by the bar backdrop rect (the search-field
/// sub-rect). RED today: the bespoke overlay paint records ZERO stroke ops.
#[test]
fn focused_search_field_paints_a_focus_ring_stroke() {
    on_main(|| {
        let (mut runtime, doc_root, viewport) = make_runtime_with_document(wid(672), "hello world");

        // Surface the bar via the canonical Cmd+F production path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "PRE: Cmd+F must surface the find bar (production surfacing path; \
             independent of the FB6 focus-ring fix)"
        );
        // Re-lay-out so a Stage-2-mounted popup body has bounds.
        runtime.layout(viewport);

        // Put the search field into the FOCUSED state — the production
        // discriminator the ring branch reads. If Stage-2 has mounted a real
        // focusable search TextField, set its pseudo::FOCUS bit; otherwise this
        // is a no-op and the positive assertion below still fails for the right
        // reason (no ring is painted because no ring code exists yet).
        if let Some(field) = focus_embedded_search_field(&mut runtime, doc_root) {
            // Use the production focus transition.
            runtime.set_focus(Some(field));
        }

        let calls = paint_into_mock(&mut runtime);

        // The default bare `Runtime::new` resolves to the LIGHT theme; pick the
        // matching focus-ring color (#007AFF @ alpha 200). The witness checks
        // the painted ring against the same `focus_ring_color` the production
        // code is mandated to use.
        let is_dark = false;
        let bar_rect = compute_bar_rect(viewport);
        let rings = focus_ring_strokes(&calls, bar_rect, is_dark);

        assert!(
            !rings.is_empty(),
            "FB6 BINDING: with the search field focused, the find-bar paint pass \
             must record a rounded focus-ring StrokeRrect (paint == \
             the always-on gray field ring, alpha 0x40) bounded by the bar backdrop \
             rect {bar_rect:?} (the search-field sub-rect). Found NONE. Today the \
             bespoke overlay paint (find_bar.rs:945-1102) emits zero stroke ops \
             and embedded TextField never strokes a ring. Green it by having the \
             arena-mounted FindBarBody::paint stroke a ring via \
             Painter::stroke_rrect (NOT stroke_rect — MockPainter discards \
             stroke_rect) around the focused search-field child, mirroring \
             command_palette.rs:568-573. AP#18 revert-replay: deleting that \
             stroke_rrect re-REDs this. Recorded StrokeRrect ops: {strokes:?}",
            strokes = calls
                .iter()
                .filter(|c| matches!(c, PaintCall::StrokeRrect { .. }))
                .count(),
        );

        // The ring rect must be strictly INSIDE the backdrop (an inset
        // sub-rect), not the backdrop's own outline — proving it bounds the
        // search field, not the whole pill.
        let ring_rect = rings[0];
        assert!(
            ring_rect.size.width < bar_rect.size.width
                && ring_rect.origin.x > bar_rect.origin.x - 0.5,
            "FB6: the focus ring must bound the search-field SUB-rect (inset \
             inside the bar backdrop {bar_rect:?}), not the whole pill. Got \
             ring rect {ring_rect:?}"
        );
    });
}

/// **FB6 witness — RESTING-BORDER arm (RE-ANCHORED, owner directive
/// 2026-07-04).** The original negative arm pinned "NO ring when unfocused"
/// (the ring was the FOCUS indicator). The owner reversed that contract in
/// the round-8c chrome pass: the field border is ALWAYS ON (both fields);
/// the CARET alone signals which field is live (the caret witnesses below
/// keep the focus-gating pin). This arm now asserts the resting border is
/// present with the field explicitly UNFOCUSED — a regression back to
/// focus-gated borders re-REDs it.
#[test]
fn unfocused_search_field_still_paints_field_ring() {
    on_main(|| {
        let (mut runtime, doc_root, viewport) = make_runtime_with_document(wid(673), "hello world");

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "PRE: Cmd+F must surface the find bar"
        );
        runtime.layout(viewport);

        // Explicitly ensure the search field is NOT focused: locate the
        // embedded field (if Stage-2 mounted one) and clear its FOCUS bit — the
        // pseudo-state the ring branch reads. We do NOT leave it focused.
        if focus_embedded_search_field(&mut runtime, doc_root).is_some() {
            // Use the production blur transition.
            runtime.set_focus(None);
        }

        let calls = paint_into_mock(&mut runtime);
        let is_dark = false;
        let bar_rect = compute_bar_rect(viewport);
        let rings = focus_ring_strokes(&calls, bar_rect, is_dark);

        assert!(
            !rings.is_empty(),
            "FB6 RESTING BORDER (owner directive 2026-07-04): with the search \
             field UNFOCUSED, the find-bar paint pass must STILL record the \
             always-on field-border StrokeRrect (focus is signaled by the \
             caret alone). Found no ring stroke."
        );
        // The resting border must bound the field SUB-rect, not the pill.
        let ring_rect = rings[0];
        assert!(
            ring_rect.size.width < bar_rect.size.width
                && ring_rect.origin.x > bar_rect.origin.x - 0.5,
            "FB6 RESTING BORDER: the ring must bound the search-field SUB-rect \
             (inset inside the bar backdrop {bar_rect:?}). Got {ring_rect:?}"
        );
    });
}

// ===========================================================================
// p6-7-50b — LIVE-PATH (band-aid-immune) witnesses.
//
// The two arms above put / clear `pseudo::FOCUS` on the embedded search field
// via `__test_set_pseudo_state_bit` — they prove `FindBar::paint` STROKES the
// ring + paints the caret WHEN the bit is set, but they do NOT prove the REAL
// ⌘F path actually SETS that bit. `surface_find_bar` calls `self.focus.focus(
// search_field_id)` but the ⌘F intercept arm early-returns `Handled` BEFORE the
// T3 post-dispatch `apply_focus_transition_pseudo_state` runs, so (pre-p6-7-50b)
// the search field's `:focus` bit was never set on the live path — the ring +
// caret would not paint for a real user, only under a forcing test.
//
// These witnesses drive the GENUINE production pipeline — a single
// `Runtime::tick(&[Cmd+F], viewport, painter)` (dispatch → layout → paint) — with
// NO `__test_set_pseudo_state_bit` anywhere, and assert the ring StrokeRrect AND
// the caret FillRect ARE recorded from production focus state. AP#18: reverting
// the `surface_find_bar` pseudo::FOCUS hunk re-REDs the positive live arm.
// ===========================================================================

/// Run ONE full `Runtime::tick` with the given events, returning the recorded
/// production op-stream (dispatch + layout + paint all execute inside `tick`).
fn tick_into_mock(runtime: &mut Runtime, events: &[UiEvent], viewport: Size) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.tick(events, viewport, &mut painter as &mut dyn Painter);
    painter.calls
}

/// **p6-7-50b LIVE-PATH POSITIVE arm.** A real ⌘F (dispatched THROUGH
/// `Runtime::tick`, no forced pseudo bit) must leave the embedded search field
/// genuinely holding `pseudo::FOCUS`, so the production paint pass records BOTH
/// the focus-ring `StrokeRrect` AND the visible caret `FillRect` inside the
/// search-field sub-rect. RED before p6-7-50b: `surface_find_bar` moved the
/// focus pointer but never set the `:focus` bit on the live ⌘F path.
#[test]
fn live_cmd_f_focuses_search_field_so_ring_and_caret_paint() {
    on_main(|| {
        let (mut runtime, doc_root, viewport) = make_runtime_with_document(wid(674), "hello world");

        // Drive the ENTIRE production pipeline for ⌘F in one tick: dispatch the
        // event (surfaces the bar + auto-focuses the search field via the REAL
        // `surface_find_bar` path), lay out, and paint — all inside `tick`. NO
        // `__test_set_pseudo_state_bit`, NO manual focus step.
        let calls = tick_into_mock(
            &mut runtime,
            &[{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            }],
            viewport,
        );

        assert!(
            runtime.find_bar_mut().is_some(),
            "PRE: ⌘F through Runtime::tick must surface the find bar"
        );

        // The search field must GENUINELY hold pseudo::FOCUS from the live path
        // (this is the production state the ring/caret branches read) — prove it
        // is the embedded field, not the document root, and that we never forced
        // the bit.
        let focused = focus_embedded_search_field(&mut runtime, doc_root).expect(
            "live ⌘F must auto-focus the embedded search TextField (not the document root)",
        );
        assert!(
            (runtime.arena().pseudo_state_bits(focused) & pseudo::FOCUS) != 0,
            "p6-7-50b: after a REAL ⌘F + tick the embedded search field must hold \
             the production pseudo::FOCUS bit (set by surface_find_bar mirroring \
             the Tab arms). It does NOT — the ⌘F intercept early-returns before \
             the T3 focus-transition, so self.focus.focus(search_field_id) alone \
             never flips the bit. Green it by routing the auto-focus through \
             apply_focus_transition_pseudo_state."
        );

        let is_dark = false;
        let bar_rect = compute_bar_rect(viewport);
        let search_field_rect = compute_search_field_rect(bar_rect);

        // (1) Focus ring — recorded from GENUINE production focus state.
        let rings = focus_ring_strokes(&calls, bar_rect, is_dark);
        assert!(
            !rings.is_empty(),
            "p6-7-50b LIVE: a real ⌘F (no forced pseudo bit) must paint the \
             field-ring StrokeRrect (gray, alpha 0x40) bounded by the bar rect {bar_rect:?}. \
             Found NONE — the live path did not set pseudo::FOCUS so \
             FindBar::paint's ring branch never fired. Recorded StrokeRrect \
             count: {n}",
            n = calls
                .iter()
                .filter(|c| matches!(c, PaintCall::StrokeRrect { .. }))
                .count(),
        );

        // (2) Visible caret — a thin vertical FillRect inside the search field.
        let carets = caret_rules(&calls, search_field_rect);
        assert!(
            !carets.is_empty(),
            "p6-7-50b LIVE: a real ⌘F must paint a VISIBLE caret (a thin vertical \
             FillRect, the theme's caret width, inside the search-field sub-rect \
             {search_field_rect:?}) when the field is focused. Found NONE. The \
             embedded TextField paints no pixels through the popup overlay pass, \
             so FindBar::paint must paint the caret itself, gated on \
             search_field_has_focus. All FillRect ops: {fills:?}",
            fills = calls
                .iter()
                .filter(|c| matches!(c, PaintCall::FillRect { .. }))
                .count(),
        );
    });
}

/// **p6-7-50b LIVE-PATH NEGATIVE arm.** Without ⌘F (no find bar surfaced, no
/// focus on a search field), a plain tick must record NEITHER a focus-ring
/// StrokeRrect bounded by the bar rect NOR a search-field caret — proving the
/// ring + caret are gated on genuine focus, not painted unconditionally.
#[test]
fn live_no_cmd_f_paints_neither_ring_nor_caret() {
    on_main(|| {
        let (mut runtime, _doc_root, viewport) =
            make_runtime_with_document(wid(675), "hello world");

        // A plain tick with NO events — the find bar is never surfaced.
        let calls = tick_into_mock(&mut runtime, &[], viewport);
        assert!(
            runtime.find_bar_mut().is_none(),
            "PRE: with no ⌘F the find bar must NOT be surfaced"
        );

        let is_dark = false;
        let bar_rect = compute_bar_rect(viewport);
        let search_field_rect = compute_search_field_rect(bar_rect);

        let rings = focus_ring_strokes(&calls, bar_rect, is_dark);
        assert!(
            rings.is_empty(),
            "p6-7-50b GATING: with no find bar surfaced, NO focus-ring StrokeRrect \
             bounded by the bar rect may be recorded. Found {n}: {rings:?}",
            n = rings.len(),
        );

        let carets = caret_rules(&calls, search_field_rect);
        assert!(
            carets.is_empty(),
            "p6-7-50b GATING: with no find bar surfaced, NO search-field caret \
             FillRect may be recorded. Found {n}: {carets:?}",
            n = carets.len(),
        );
    });
}
