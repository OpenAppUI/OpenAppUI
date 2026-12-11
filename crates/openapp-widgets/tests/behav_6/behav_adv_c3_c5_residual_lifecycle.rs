//! **Adversarial-conformance card AB — residual lifecycle top-ups
//! (Tooltip / TooltipOverlay / SelectableRow / SplitButton), conditions
//! C3 (lifecycle hostility) + C5 (rapid re-toggle).**
//!
//! These four widgets already carry pinned no-leak / lifecycle coverage
//! (`harden_p64_tooltip_overlay_no_leak_no_stale`, `xwin_tooltip_per_window`,
//! the `seam_p3_7_7_selectable_row_*` matrix, `behav_split_button_widget`).
//! This card adds the residual ADVERSARIAL cells the matrix left open:
//!
//! 1. **TooltipOverlay × C3** — `show(false)` removes the actual hovered
//!    widget mid-dwell. The pending bubble must be cancelled without a
//!    MouseLeave event, with no stale arena target or accessibility node.
//!
//! 2. **TooltipOverlay × C2/C3** — a new sibling widget mounts mid-dwell.
//!    The runtime-selected owner keeps its identity and the eventual bubble
//!    stays anchored to its original bounds.
//!
//! 3. **SelectableRow × C3/C1** — the row's `selected: Signal<bool>` is
//!    written FROM A HANDLER (its child button's `on_click`). The write must
//!    land as a single coherent settle: the paint overlay
//!    (`selection_fill()` fill) AND the a11y node's `state.selected`
//!    (sourced from `selected.peek()`, `selectable_row.rs:529`) BOTH reflect
//!    the new value in the same post-click frame — no torn read where paint
//!    shows selected but a11y still peeks stale.
//!
//! 4. **SplitButton × C5** — the primary latch is re-toggled RAPIDLY, faster
//!    than a settle. The primary is a controlled `ToggleButton` (no spring —
//!    the latch is instantaneous `Signal<bool>` last-write-wins), so the C5
//!    axis degenerates to convergence: after N alternating primary clicks the
//!    bound `state` lands on the last-requested value, `on_toggle` fires once
//!    per click with the correct post-toggle value, the primary's a11y
//!    `checked` reflects the final latch, and the click-split holds — a run of
//!    rapid PRIMARY clicks never leaks into the disclosure MENU (popup stack
//!    stays empty).
//!
//! # Oracle (documented behavior, NOT no-crash)
//!
//! - Tooltip §24 (WIDGETS.md:1794) + `tooltip.rs` dwell semantics: the bubble
//!   shows iff a hovered target's dwell elapsed `>= delay`; owner removal
//!   cancels the pending presentation.
//! - SelectableRow §-P3.7.7 (`selectable_row.rs`): paint reads `selected.get()`
//!   (subscribes), a11y reads `selected.peek()`; both are the SAME signal.
//! - SplitButton §68 (WIDGETS.md:4104): "state is the latch (flip it, or read
//!   it, from anywhere)"; "`on_toggle` fires with the post-toggle value on each
//!   primary activation"; the two halves are INDEPENDENT hit targets.
//!
//! Tooltip cells use the ordinary runtime timer with an injected clock and
//! real `show` child mount/removal. Their recorded paint is the first visible
//! bubble paint, with no retired target-registration or overlay adapter.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
#[path = "../support/mounted_tooltip_fixture.rs"]
mod tooltip_fixture;
use openapp_widgets::Accessible as _;
use tooltip_fixture::MountedTooltipFixture;

use crate::common;

use std::time::{Duration, Instant};

use openapp_a11y::AxRole;
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, selectable_row, split_button, ButtonVariant, SelectableRow};

use common::{on_main, paint_into_mock};

// ═══════════════════════════════ shared plumbing ═══════════════════════════

const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 800.0,
};
const DELAY: Duration = Duration::from_millis(500);
const PARTIAL: Duration = Duration::from_millis(120); // < DELAY
const PAST_DELAY: Duration = Duration::from_millis(900); // > DELAY

fn centre(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// Tooltip fixture targets are installed directly at the identity native root.
fn tooltip_native_centre(r: openapp_geo::space::Rect<openapp_geo::space::Local>) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Record actual ordinary runtime paint; blank scene targets emit no text.
fn tooltip_paragraph_origins(
    fixture: &mut MountedTooltipFixture,
) -> Vec<openapp_geo::space::Point<openapp_geo::space::Window>> {
    fixture.native_paragraph_origins()
}

// ══════════════════════════════════════════════════════════════════════════
// CELL 1 — TooltipOverlay × C3: teardown mid-dwell CANCELS the pending bubble.
// ══════════════════════════════════════════════════════════════════════════

/// A dwell in flight when `show(false)` removes the actual hovered widget
/// must be cancelled without a MouseLeave event or a manual target reset.
#[test]
fn tooltip_teardown_mid_dwell_cancels_pending_bubble() {
    on_main(|| {
        let target = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(100.0, 100.0),
            size: Size {
                width: 120.0,
                height: 28.0,
            },
        };
        let mut overlay = MountedTooltipFixture::with_presence(
            VIEWPORT,
            DELAY,
            vec![(target, "Save changes", true)],
        );
        let owner = overlay.target_ids()[0];

        // Hover begins; dwell anchors at t0.
        let t0 = Instant::now();
        overlay.advance(t0);
        overlay.hover(Some(tooltip_native_centre(target)));
        // Advance PART of the way toward the delay (bubble not yet shown).
        overlay.advance(t0 + PARTIAL);
        assert_eq!(
            tooltip_paragraph_origins(&mut overlay).len(),
            0,
            "pre-delay: the bubble must not have appeared yet",
        );

        // ── TEARDOWN mid-dwell: remove the actual target without a
        // pointer event or any manually supplied Tooltip target. ──
        overlay.set_target_present(0, false);
        // Wall-time marches PAST the delay — a naive elapsed-time gate would
        // now fire the bubble.
        overlay.advance(t0 + PAST_DELAY);

        let origins = tooltip_paragraph_origins(&mut overlay);
        assert_eq!(
            origins.len(),
            0,
            "a target torn down mid-dwell must CANCEL the pending tooltip — no \
             late phantom bubble past the delay; got {} paragraph op(s) at {:?}",
            origins.len(),
            origins,
        );

        // Rebuild atomically removes the old subtree from live children/AX
        // in this frame, but queues its physical arena drop for the NEXT
        // tick's step 1 (Runtime's documented G2 deferred-teardown contract).
        // Keep these immediate visibility assertions BEFORE that next frame.
        assert!(
            overlay.target_ids().is_empty(),
            "no retained target widget may survive teardown"
        );
        assert!(
            overlay.nodes().is_empty(),
            "no stale ordinary AX node may survive teardown"
        );
        overlay.runtime().tick(
            &[],
            VIEWPORT,
            &mut openapp_paint::test_support::mock::MockPainter::new(),
        );
        assert!(
            overlay.runtime().arena().get(owner).is_none(),
            "the original target must leave the real arena"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// CELL 2 — TooltipOverlay × C2/C3: target-set grows mid-dwell; the pending
// bubble stays anchored at the ORIGINALLY-hovered target.
// ══════════════════════════════════════════════════════════════════════════

/// Mounting a real new sibling mid-dwell must preserve the currently hovered
/// owner and its anchor; the input path alone selects the Tooltip target.
#[test]
fn tooltip_sibling_registered_mid_dwell_keeps_anchor() {
    on_main(|| {
        let a = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(50.0, 50.0),
            size: Size {
                width: 80.0,
                height: 24.0,
            },
        };
        // The HOVERED target — well clear of `a` and the later `c`, big
        // viewport → no clamp, so the bubble anchor is a clean function of
        // this rect.
        let b = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(300.0, 400.0),
            size: Size {
                width: 90.0,
                height: 26.0,
            },
        };
        let c = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(700.0, 650.0),
            size: Size {
                width: 70.0,
                height: 22.0,
            },
        };
        let mut overlay = MountedTooltipFixture::with_presence(
            VIEWPORT,
            DELAY,
            vec![
                (a, "Alpha", true),
                (b, "Bravo", true),
                (c, "Charlie", false),
            ],
        );
        let before = overlay.target_ids();
        assert_eq!(
            before.len(),
            2,
            "only the original targets are mounted before the append"
        );

        // Hover B; dwell anchors at t0 on B's slot.
        let t0 = Instant::now();
        overlay.advance(t0);
        overlay.hover(Some(tooltip_native_centre(b)));

        // ── Mid-dwell: a NEW sibling target C is registered (append). ──
        overlay.set_target_present(2, true);
        let after = overlay.target_ids();
        assert_eq!(after.len(), 3, "a real new sibling must mount mid-dwell");
        assert!(
            before.iter().all(|id| after.contains(id)),
            "the original owners must retain their arena identity"
        );

        // Elapse past the delay; the bubble now appears.
        overlay.advance(t0 + PAST_DELAY);
        let origins = tooltip_paragraph_origins(&mut overlay);
        assert_eq!(
            origins.len(),
            1,
            "exactly one bubble paragraph must appear for the single hovered \
             target",
        );
        let o = origins[0];

        // The bubble is anchored just below B (origin.y = b.bottom + gap + pad).
        // Assert it lands in B's vertical band and NOT A's or C's, proving the
        // mid-dwell append did not shift the anchor. (Anchor y ≈ b.y + b.h +
        // GAP(4) + PAD_Y(4) = 400 + 26 + 8 = 434; A → ~82, C → ~684.)
        let b_anchor_y = b.origin.y + b.size.height + 8.0;
        assert!(
            (o.y - b_anchor_y).abs() < 2.0,
            "the pending bubble must stay anchored at the ORIGINALLY-hovered \
             target B (expected paragraph y≈{b_anchor_y}, got {}); a mid-dwell \
             sibling registration must not misdirect it",
            o.y,
        );
        // Anchor x tracks B's left edge (+ PAD_X 8), likewise distinct from A/C.
        let b_anchor_x = b.origin.x + 8.0;
        assert!(
            (o.x - b_anchor_x).abs() < 2.0,
            "bubble x must anchor at B's left edge (expected≈{b_anchor_x}, got \
             {})",
            o.x,
        );
    });
}

/// Read the live arena `SelectableRow`'s a11y `state.selected` (the `.peek()`
/// path, `selectable_row.rs:529`).
fn selrow_a11y_selected(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    rt.arena()
        .get(id)
        .unwrap()
        .accessibility()
        .expect("SelectableRow publishes an a11y node by default")
        .state
        .selected
}

/// Paint the LIVE arena `SelectableRow` into a `MockPainter` and count the
/// `selection_fill()` fills (the band-aid-immune overlay observable —
/// the exact `seam_p3_7_7_selectable_row_signal_repaint` fill op).
fn selrow_overlay_fills(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> usize {
    selrow_fills_of(h, id, bounds, selection_fill())
}

/// The row's box fills painted in `colour` (the selection overlay, or the
/// row-hover wash).
fn selrow_fills_of(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    colour: openapp_paint::Color,
) -> usize {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    let w = arena.get(id).unwrap();
    let row = (w as &dyn std::any::Any)
        .downcast_ref::<SelectableRow>()
        .expect("downcast the live SelectableRow");
    let mock = paint_into_mock(row, bounds);
    mock.calls
        .iter()
        .filter(|c| {
            matches!(
                c,
                // styleable-adoption family 4 RE-POINT: the row's resolved box
                // is a radius-0 rounded rect; the overlay is its fill colour.
                PaintCall::FillRect { paint: Paint::Solid(col), .. }
                    | PaintCall::FillRrect { paint: Paint::Solid(col), .. }
                    if *col == colour
            )
        })
        .count()
}

#[test]
fn selectable_row_selected_write_from_handler_settles_coherently() {
    on_main(|| {
        let win = Size {
            width: 240.0,
            height: 120.0,
        };
        // The bound signal is shared between the row's `.selected(..)` and the
        // child button's on_click handler — the handler writes the very signal
        // that drives the row's overlay + a11y.
        let sel = Signal::new(false);
        let sel_for_handler = sel.clone();
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto that SAME cell, so `sel.peek()` below reads what the
        // handler wrote.
        let sel_for_row = sel.clone();

        let app = WidgetApp::new_once(move || {
            // A chromeless (transparent-base) child so the translucent grey
            // selection overlay is VISIBLE behind the label in the framedump
            // (an opaque-filled child would occlude the overlay — the row's own
            // chrome is what this cell observes).
            let row = selectable_row({
                let __w = button("Inbox").variant(ButtonVariant::Toolbar);
                __w.clicked().listen(move |_| sel_for_handler.set(true));
                __w
            })
            .selected(sel_for_row.clone())
            .accessibility_role(AxRole::ListItem)
            .accessibility_label("Inbox");
            WidgetApp::root(column().child(row))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = win;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (row_id, btn_id) = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            (
                {
                    (rt).find(openapp_platform::query::Query::type_name("SelectableRow"))
                        .first()
                        .copied()
                        .expect("find_widget_id: declared query target is present")
                },
                {
                    (rt).find(openapp_platform::query::Query::type_name("Button"))
                        .first()
                        .copied()
                        .expect("find_widget_id: declared query target is present")
                },
            )
        };
        let row_bounds = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .bounds_for_test_support()
            .get(row_id)
            .expect("row committed bounds");

        // ── BEFORE: unselected — no overlay fill, a11y peeks false. ──
        assert_eq!(
            selrow_overlay_fills(&h, row_id, row_bounds),
            0,
            "unselected row paints no selection overlay",
        );
        assert!(
            !selrow_a11y_selected(&h, row_id),
            "unselected row's a11y state.selected must be false",
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/AB/selrow_1_before_unselected_no_overlay",
        )
        .expect("scenario dump");

        // ── The handler writes `selected` from the child button's on_click. ──
        let btn_bounds = h.widget_bounds(btn_id).expect("button committed bounds");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = centre(btn_bounds);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // ── AFTER: a SINGLE coherent settle — overlay fill AND a11y peek BOTH
        // reflect the handler write in the same post-click frame. ──
        let fills = selrow_overlay_fills(&h, row_id, row_bounds);
        // styleable-adoption family 4 (C2b) RE-POINT (not a weakening): the
        // pointer that clicked the child button rests INSIDE the row, and the
        // row's `hover` rung (hover-within) lays the row-hover wash over its
        // box. Since the owner's "R1 lighter" pick (C8b) that wash is the
        // FAINTER row step (`defaults::row_hover_slot`), so the two fills are
        // told apart by colour: the selection overlay is painted EXACTLY once,
        // and the wash once while the pointer is inside the row.
        let washes = selrow_fills_of(&h, row_id, row_bounds, row_hover_fill());
        // w5-56: the hover fact is the runtime's bits (the row itself, or its
        // content under the pointer).
        let hovered = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .arena()
            .pseudo_state_bits(row_id)
            & (openapp_widget::pseudo::HOVER | openapp_widget::pseudo::HOVER_WITHIN)
            != 0;
        assert_eq!(
            fills, 1,
            "after the handler write, the row paints EXACTLY ONE selection \
             overlay fill (coherent settle, not doubled); got {fills}",
        );
        assert_eq!(
            washes,
            usize::from(hovered),
            "the row-hover wash is painted once while the pointer is inside the \
             row (hovered = {hovered}); got {washes}",
        );
        assert!(
            selrow_a11y_selected(&h, row_id),
            "after the handler write, the a11y node's state.selected (peek) must \
             ALSO be true in the same frame — no torn read between paint and a11y",
        );
        assert!(
            sel.peek(),
            "the bound signal itself lands true (last-write-wins from the handler)",
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/AB/selrow_2_after_handler_write_overlay_visible",
        )
        .expect("scenario dump");
    });
}

// ══════════════════════════════════════════════════════════════════════════
// CELL 4 — SplitButton × C5: rapid latched re-toggle converges; the click-
// split holds (primary clicks never leak into the disclosure menu).
// ══════════════════════════════════════════════════════════════════════════

fn dump_split(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(
        h,
        &format!(
            "adversarial_framedumps/AB/{}",
            name.trim_end_matches(".png")
        ),
    )
    .expect("scenario dump");
}

#[test]
fn split_button_rapid_latched_retoggle_converges_and_split_holds() {
    on_main(|| {
        let win = Size {
            width: 320.0,
            height: 120.0,
        };
        let state = Signal::new(false);
        // Records every post-toggle value on_toggle observes.
        // Owner ruling #1: the toggle state IS the bound Signal — observe it
        // with the house effect spy (one entry per tick in which it flipped).
        let (observed, _watch) = common::watch_changes(&state);

        // A visible latched overlay so the ON state reads distinctly in the
        // framedump (the primary is chromeless otherwise).
        let primary_selected =
            openapp_widget::InkStateStyle::new().background(Color::rgba(0x33, 0x88, 0xFF, 0x66));
        let menu = MenuDef::new(
            "List style",
            vec![
                MenuItem::item("Bulleted", None, "u48.fixture.crates.openapp-widgets.tests.behav_6.behav_adv_c3_c5_residual_lifecycle.rs:463", openapp_signals::Event::new()),
                MenuItem::item("Numbered", None, "u48.fixture.crates.openapp-widgets.tests.behav_6.behav_adv_c3_c5_residual_lifecycle.rs:464", openapp_signals::Event::new()),
            ],
        );

        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let state_build = state.clone();
        let app = WidgetApp::new_once(move || {
            let sb = split_button(state_build.clone(), menu)
                .primary_selected_style(primary_selected)
                .accessibility_label("List");
            WidgetApp::root(column().child(sb))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = win;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The primary is the chromeless ToggleButton child; the disclosure is a
        // MenuButton. Click the PRIMARY half only.
        let primary_id = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            (rt).find(openapp_platform::query::Query::type_name("ToggleButton"))
                .first()
                .copied()
                .expect("find_widget_id: declared query target is present")
        };
        let primary_bounds = h.widget_bounds(primary_id).expect("primary bounds");
        let hit = centre(primary_bounds);

        assert!(!state.peek(), "precondition: latch starts OFF");
        dump_split(&mut h, "split_1_before_off.png");

        // One click → ON (mid-churn framedump).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = hit;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            state.peek(),
            "after the first primary click the latch is ON"
        );
        assert_eq!(
            h.open_popup_count(),
            0,
            "a PRIMARY click must never open the disclosure menu",
        );
        dump_split(&mut h, "split_2_mid_on_latched.png");

        // ── RAPID re-toggle: drive the primary many more times, faster than any
        // settle, alternating the latch each click. ──
        const EXTRA: usize = 8; // total clicks = 1 + 8 = 9 (odd ⇒ ends ON)
        for _ in 0..EXTRA {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = hit;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            // Deliberately NO settle window between clicks (the C5 adversary):
            // a single tick to commit the dispatch, then the next click.
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                h.open_popup_count(),
                0,
                "the click-split must hold under rapid alternation — a run of \
                 rapid PRIMARY clicks never leaks into the disclosure menu",
            );
        }

        let total_clicks = 1 + EXTRA; // 9
                                      // last-write-wins: 9 toggles from OFF ⇒ ON.
        assert!(
            state.peek(),
            "after {total_clicks} rapid primary clicks the latch converges to \
             the last-requested value (ON); no stuck-on-stale",
        );

        // on_toggle fired ONCE per click, with the correct alternating post-
        // toggle value each time (true, false, true, …).
        let seq = observed.borrow().clone();
        assert_eq!(
            seq.len(),
            total_clicks,
            "on_toggle fires exactly once per primary activation (no re-entrant \
             double-fire, no dropped fire under rapid clicks); got {seq:?}",
        );
        let expected: Vec<bool> = (0..total_clicks).map(|i| i % 2 == 0).collect();
        assert_eq!(
            seq, expected,
            "on_toggle must fire with the POST-toggle value each click \
             (alternating from ON)",
        );

        // The primary's a11y `checked` reflects the FINAL latch (peek).
        let checked = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            rt.arena()
                .get(primary_id)
                .unwrap()
                .accessibility()
                .expect("the primary publishes an a11y node")
                .state
                .checked
        };
        assert_eq!(
            checked,
            Some(openapp_widget::AxToggle::On),
            "the primary's a11y checked must reflect the converged final latch",
        );

        // The disclosure menu was never opened over the whole rapid run.
        assert_eq!(
            h.open_popup_count(),
            0,
            "no popup is open after a pure rapid-primary-click run",
        );
        dump_split(&mut h, "split_3_after_converged_on.png");
    });
}

/// Card `w3-03`: the stock SELECTED-row fill in this fixture — the quiet
/// inactive selection (`Theme::derived_selection_inactive`: `on_background` at
/// the owner's 0x18, translucent), since the fixture paints under
/// `Theme::light()` without focusing the view. (The retired
/// `SELECTION_OVERLAY_COLOR` grey was theme-blind.)
fn selection_fill() -> openapp_paint::Color {
    let t = openapp_style::Theme::light();
    t.derived_selection_inactive().resolve(&t)
}

/// The row-hover wash a SelectableRow lays over its box — THE row step
/// (`defaults::row_hover_slot`) on its quiet selection's ground.
fn row_hover_fill() -> openapp_paint::Color {
    let t = openapp_style::Theme::light();
    openapp_style::defaults::row_hover_slot(&t, openapp_style::defaults::selection_ground(false))
        .wash
        .expect("the row hover rung is a wash")
        .resolve(&t)
}
