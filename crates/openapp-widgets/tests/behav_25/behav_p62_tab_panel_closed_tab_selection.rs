//! REGRESSION (RED→GREEN) — Phase 6.2 `TabPanel` closed-tab selection hardening.
//!
//! Pins the three airtight bug fixes in `crates/openapp-widgets/src/tab_panel.rs`
//! (ledger `tab_panel-1` / `tab_panel-2` / `tab_panel-4`), one coherent defect
//! class: **a selection path can land on a CLOSED tab's value, which is
//! non-displayable (`active_body_id` filters it → `Widget::children()` returns
//! nothing → the content pane goes BLANK and the bound `Signal` is desynced to a
//! dead value).** A closed tab's value lives in `self.closed`, populated by the
//! production `MouseUp{Left}` close-affordance arm; `self.tabs` retains the entry
//! (the v0.1 caller-owned-model fence), so the closed value stays reachable by
//! every selection path until the fixes filter it out.
//!
//! # The band-aid-immune observable
//!
//! The load-bearing downstream observable is the active DISPLAYABLE tab index —
//! `active_tab_index_for_test()`, the closed-set-filtered index that feeds the
//! SINGLE production content-switch gate (`active_body_id` → `Widget::children()`
//! → the runtime paint walk / shadow solve / a11y walk). `None` here is exactly
//! the "blank content pane" symptom (the selected value resolves to no body),
//! `Some(idx)` pins the exact live tab whose body is walked. It is computed by
//! the SAME closed-filter `active_body_id` uses (minus the arena `body_ids`
//! lookup), so a unit test asserts "content is NOT blank, and points at the
//! right tab" without standing up a full `Runtime` mount. Each witness drives a
//! REAL close + a REAL nav/click through the production paths and asserts:
//!   - `active_tab_index_for_test()` is `Some(<a live tab>)` (content NOT blank),
//!   - the bound `Signal<T>` holds a LIVE (non-closed) value (no dead-value
//!     desync).
//! Never a return code / trace / `NextWake` proxy. The close itself goes through
//! the production `Widget::handle` `MouseUp` close-affordance arm (driven at
//! the "×" glyph origin captured from the `MockPainter` op-stream after a real
//! paint), so `self.closed` is populated by the SAME mechanism a user click
//! would. NO `finalize()` / reactive-swap.
//!
//! # AP#18 revert-replay (verified by the maker via scratch reverts)
//!   - tab_panel-1: revert the header hit-test closed-index filter (back to
//!     `position(|r| r.contains(*pos))`) → the gap click selects the closed
//!     value → `children()` empties → `click_closed_header_gap_keeps_live_body`
//!     re-REDs.
//!   - tab_panel-2: revert `move_selection`'s skip-closed loop (back to a raw
//!     `rem_euclid` step) → ArrowRight lands on the closed middle tab →
//!     `arrow_skips_closed_middle_tab` re-REDs; revert `last_live_index` in the
//!     `End` arm → `end_skips_closed_trailing_tab` re-REDs.
//!   - tab_panel-4: revert the Space/Enter `None`→`first_live_index` fallback
//!     (back to `select(0)`) → Space with a closed tab 0 + no current selection
//!     lands on the dead tab 0 → `space_no_selection_picks_first_live_tab`
//!     re-REDs.
//!   - the `select` closed-guard: reverting the `is_closed_index` early-return in
//!     `select` re-REDs `select_for_test_on_closed_is_noop`.
//!
//! Run (single named target only — never the whole-crate suite):
//!   CARGO_TARGET_DIR=/tmp/p62-target cargo test -p openapp-widgets \
//!     --features __test-support --test behav_p62_tab_panel_closed_tab_selection

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {
    use std::cell::RefCell;
    use std::rc::Rc;

    use openapp_geo::Size;
    use openapp_platform::{Key, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
    // Synthetic events here enter recipient Widget::handle directly.
    type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
    use openapp_signals::{EffectHandle, Signal, SignalScope};
    use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
    use openapp_widgets::{container, tab_panel, TabPanel, TabPosition};
    use proptest::prelude::*;

    use crate::common::{on_main, paint_into_mock};

    /// The panel bounds the witnesses paint into. Wide enough that several
    /// `Top`-bar headers lay out side-by-side along the x axis.
    const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 200.0,
            },
        };

    /// Dispatch a synthetic event into a widget's `Widget::handle` via a
    /// bare `EventCtx` (the established crate idiom, `behav_p62_tab_panel_keyboard_nav.rs`).
    fn dispatch<W: Widget>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
        let mut interception = InterceptionStack::default();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        w.handle(&mut ctx, e)
    }

    fn key_down(key: Key) -> UiEvent {
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build()
    }

    /// Build a closable 3-tab `Top` panel bound to `selected`, recording every
    /// `on_change` value into `spy`. Values are `usize` tab indices 0/1/2.
    fn three_tab_closable(
        selected: Signal<usize>,
        spy: Rc<RefCell<Vec<usize>>>,
    ) -> (TabPanel<usize>, EffectHandle) {
        let watch = watch_into(&selected, spy.clone());
        let tp = openapp_widget::build_arena::paint_build(|| {
            tab_panel(selected)
                .position(TabPosition::Top)
                .closable(true)
                .tab(0usize, "Alpha", container())
                .tab(1usize, "Bravo", container())
                .tab(2usize, "Charlie", container())
        });
        (tp, watch)
    }

    /// Owner ruling #1: the selection is STATE — record every write of the
    /// bound Signal into `spy` with an effect (registration run skipped),
    /// exactly where the old `on_change` spy recorded values. The handle is
    /// returned next to the panel so the caller keeps the spy alive.
    fn watch_into(selected: &Signal<usize>, spy: Rc<RefCell<Vec<usize>>>) -> EffectHandle {
        let sig = selected.clone();
        let first = std::cell::Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let v = sig.get();
            if first.replace(false) {
                return;
            }
            spy.borrow_mut().push(v);
        })
    }

    /// Paint the panel once (populating its internal `header_rects` /
    /// `close_rects` / `cached_bounds`), then dispatch a real `MouseUp{Left}` on
    /// the close-affordance "×" of the tab whose label paragraph is `which`
    /// (0-based among the LIVE close glyphs in paint order). Returns the
    /// `EventResult` from the close dispatch.
    ///
    /// The close glyph is the 12×12 icon draw (a template icon since card
    /// glyph-icons) filling the close rect; we click its centre so the click
    /// lands inside the `CLOSE_GLYPH_SIZE×CLOSE_GLYPH_SIZE` close rect.
    fn close_live_tab<T: Clone + Eq + Send + 'static>(
        scope: &SignalScope,
        tp: &TabPanel<T>,
        which: usize,
    ) -> EventResult {
        let mock = paint_into_mock(tp, BOUNDS);
        // Close glyphs: the 12×12 icon draws, one per live tab in paint order.
        let close_glyphs: Vec<openapp_geo::space::Point<openapp_geo::space::Committed>> = mock
            .image_rects
            .iter()
            .filter(|r| (r.size.height - 12.0).abs() < 0.5)
            .map(|r| r.origin)
            .collect();
        let origin = close_glyphs
            .get(which)
            .copied()
            .expect("close glyph for the requested live tab must have painted");
        // Centre of the 12×12 close rect.
        let hit = openapp_geo::space::Point::new(origin.x + 6.0, origin.y + 6.0);
        dispatch(scope, tp, &{
            let __w606_input_0 = hit;
            let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                button: MouseButton::Left,
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        })
    }

    /// The active DISPLAYABLE tab index — the closed-set-filtered observable that
    /// feeds the production content-switch gate (`active_body_id` →
    /// `Widget::children()`). `None` == blank content (the selected value resolves
    /// to no body); `Some(idx)` == the live tab whose body is walked.
    fn active_idx<T: Clone + Eq + Send + 'static>(tp: &TabPanel<T>) -> Option<usize> {
        tp.active_tab_index_for_test()
    }

    // ─────────────────────────────────────────────────────────────────────
    // tab_panel-1 — clicking a CLOSED tab's former header gap must NOT select
    //   the closed value (which would blank content).
    // ─────────────────────────────────────────────────────────────────────

    /// Close the non-selected tab 0, then click in the bar region where tab 0's
    /// header used to be. The bound `Signal` must stay on the live tab (1) and
    /// `children()` must keep returning the live body — NOT blank.
    #[test]
    fn click_closed_header_gap_keeps_live_body() {
        on_main(|| {
            let scope = SignalScope::new();
            // Start on tab 1 so closing tab 0 (non-selected) and clicking its
            // gap is a value CHANGE (the no-op gate would otherwise mask it).
            let selected: Signal<usize> = Signal::new(1usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab_closable(selected.clone(), spy.clone())
            });
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            // Before any close, a live selection resolves to a body.
            let _ = paint_into_mock(&tp, BOUNDS);
            assert_eq!(
                active_idx(&tp),
                Some(1),
                "precondition: a live selection (tab 1) resolves to a displayable \
                 body (active tab index 1)."
            );

            // Close tab 0 via its real "×" close affordance.
            let r = close_live_tab(&scope, &tp, 0);
            assert_eq!(r, EventResult::Handled, "the close click must be Handled.");

            // Re-paint so the closed tab now reserves a degenerate header slot
            // (no visible gap); then click roughly where tab 0's header was —
            // the leftmost portion of the bar, x≈8 (inside the old tab-0 band).
            let _ = paint_into_mock(&tp, BOUNDS);
            let gap_click = dispatch(&scope, &tp, &{
                let __w606_input_0 = openapp_geo::space::Point::new(8.0, 8.0);
                let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    button: MouseButton::Left,
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            // tab_panel-1: the gap click must NOT select the closed tab 0.
            assert_ne!(
                selected.peek(),
                0,
                "tab_panel-1: clicking a closed tab's former header band must NOT \
                 write the bound Signal to the closed value 0 (a closed value is \
                 non-displayable → blank content). Got selected==0."
            );
            assert_eq!(
                selected.peek(),
                1,
                "tab_panel-1: the selection must stay on the live tab 1 after the \
                 gap click."
            );
            assert_eq!(
                active_idx(&tp),
                Some(1),
                "tab_panel-1: the active displayable tab must stay 1 (the content \
                 pane is NOT blank) after the closed-gap click. `None` here == the \
                 blank-content regression."
            );
            // The gap click selected nothing live → either Ignored (degenerate
            // closed rect) or it never wrote a new value; the spy recorded no
            // change to a closed value.
            openapp_signals::SignalRuntime::flush();
            assert!(
                !spy.borrow().contains(&0usize),
                "tab_panel-1: on_change must never fire with the closed value 0."
            );
            let _ = gap_click;
        });
    }

    // ─────────────────────────────────────────────────────────────────────
    // tab_panel-2 — keyboard roving nav (arrows / End) must SKIP closed tabs.
    // ─────────────────────────────────────────────────────────────────────

    /// Close the MIDDLE tab (1). From `selected==0`, ArrowRight must skip the
    /// closed tab 1 and land on the live tab 2 — never the dead tab 1.
    #[test]
    fn arrow_skips_closed_middle_tab() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab_closable(selected.clone(), spy.clone())
            });
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            // Close the middle tab (tab 1 is the 2nd live close glyph, index 1).
            let r = close_live_tab(&scope, &tp, 1);
            assert_eq!(r, EventResult::Handled, "the close click must be Handled.");

            // ArrowRight on a Top (horizontal) bar = next; must skip tab 1.
            dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();

            assert_eq!(
                selected.peek(),
                2,
                "tab_panel-2: ArrowRight from tab 0 must SKIP the closed middle \
                 tab 1 and land on the live tab 2. Landing on 1 (closed) blanks \
                 the content."
            );
            assert_eq!(
                active_idx(&tp),
                Some(2),
                "tab_panel-2: the active displayable tab must be the live tab 2 \
                 after the arrow nav (content NOT blank)."
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                !spy.borrow().contains(&1usize),
                "tab_panel-2: on_change must never fire with the closed value 1."
            );
        });
    }

    /// Close the TRAILING tab (2). `End` must resolve to the last LIVE tab (1),
    /// not the closed literal `tab_count-1 == 2`.
    #[test]
    fn end_skips_closed_trailing_tab() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab_closable(selected.clone(), spy.clone());
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            // Close the trailing tab (tab 2 is the 3rd live close glyph, index 2).
            let r = close_live_tab(&scope, &tp, 2);
            assert_eq!(r, EventResult::Handled, "the close click must be Handled.");

            dispatch(&scope, &tp, &key_down(Key::End));
            openapp_signals::SignalRuntime::flush();

            assert_eq!(
                selected.peek(),
                1,
                "tab_panel-2: End with the trailing tab 2 closed must land on the \
                 last LIVE tab (1), not the closed tab 2."
            );
            assert_eq!(
                active_idx(&tp),
                Some(1),
                "tab_panel-2: the active displayable tab must be the live tab 1 \
                 after End (content NOT blank)."
            );
        });
    }

    /// `arrow_move_for_test(1)` (the production `move_selection` accessor) also
    /// skips a closed middle tab — the __test-support path the keyboard arm routes
    /// through.
    #[test]
    fn arrow_move_for_test_skips_closed() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab_closable(selected.clone(), spy.clone());
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            close_live_tab(&scope, &tp, 1); // close middle tab 1

            tp.arrow_move_for_test(1);

            assert_eq!(
                selected.peek(),
                2,
                "tab_panel-2: arrow_move_for_test(1) must skip the closed tab 1 \
                 and land on the live tab 2 (the production move_selection path)."
            );
        });
    }

    // ─────────────────────────────────────────────────────────────────────
    // tab_panel-4 — Space/Enter (and the first arrow) with NO current
    //   selection must target the first NON-closed tab, not the literal 0.
    // ─────────────────────────────────────────────────────────────────────

    /// Bound value names no tab (99); close tab 0. Space must land on the first
    /// LIVE tab (1), never the closed tab 0.
    #[test]
    fn space_no_selection_picks_first_live_tab() {
        on_main(|| {
            let scope = SignalScope::new();
            // 99 names no tab → selected_index() is None.
            let selected: Signal<usize> = Signal::new(99usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab_closable(selected.clone(), spy.clone());
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            // Close the FIRST live tab (tab 0).
            let r = close_live_tab(&scope, &tp, 0);
            assert_eq!(r, EventResult::Handled, "the close click must be Handled.");

            dispatch(&scope, &tp, &key_down(Key::Space));
            openapp_signals::SignalRuntime::flush();

            assert_eq!(
                selected.peek(),
                1,
                "tab_panel-4: Space with no current selection + a closed tab 0 must \
                 land on the first NON-closed tab (1), not the dead tab 0."
            );
            assert_eq!(
                active_idx(&tp),
                Some(1),
                "tab_panel-4: the active displayable tab must be the live tab 1 \
                 after Space (content NOT blank)."
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                !spy.borrow().contains(&0usize),
                "tab_panel-4: on_change must never fire with the closed value 0."
            );
        });
    }

    /// The first ArrowRight with no current selection + a closed tab 0 also lands
    /// on the first live tab (1) — `move_selection`'s start falls back to
    /// `first_live_index`.
    #[test]
    fn first_arrow_no_selection_picks_first_live_tab() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(99usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab_closable(selected.clone(), spy.clone());
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            close_live_tab(&scope, &tp, 0); // close first live tab (tab 0)

            // First ArrowRight: start resolves to first_live_index()==1, step +1
            // → 2 (the next live tab). The key invariant is it is NEVER 0 (closed)
            // and content is live.
            dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();

            assert_ne!(
                selected.peek(),
                0,
                "tab_panel-4: the first arrow with no selection must NOT land on \
                 the closed tab 0."
            );
            assert!(
                active_idx(&tp).is_some(),
                "tab_panel-4: the active displayable tab must be Some (a live body) \
                 after the first arrow (content NOT blank)."
            );
            assert_ne!(
                active_idx(&tp),
                Some(0),
                "tab_panel-4: the active displayable tab must not be the closed tab 0."
            );
        });
    }

    // ─────────────────────────────────────────────────────────────────────
    // The `select` closed-guard — every direct selection of a closed tab no-ops.
    // ─────────────────────────────────────────────────────────────────────

    /// `select_for_test` (the production `select` accessor) on a CLOSED tab is a
    /// no-op: the bound Signal is unchanged and on_change does not fire.
    #[test]
    fn select_for_test_on_closed_is_noop() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(1usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab_closable(selected.clone(), spy.clone());
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            close_live_tab(&scope, &tp, 0); // close tab 0

            // Directly try to select the closed tab 0.
            tp.select_for_test(0);

            assert_eq!(
                selected.peek(),
                1,
                "select() must short-circuit on a closed tab (the is_closed_index \
                 guard) — the bound Signal stays on the live tab 1."
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                !spy.borrow().contains(&0usize),
                "select() on a closed tab must not fire on_change with 0."
            );
            assert_eq!(
                active_idx(&tp),
                Some(1),
                "the active displayable tab stays the live tab 1."
            );
        });
    }

    // ─────────────────────────────────────────────────────────────────────
    // Cross-check — the FIXES do not regress the all-live path: nav across a
    //   panel with NO closed tabs is unchanged (full wrap, every tab reachable).
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn nav_unchanged_when_nothing_closed() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab_closable(selected.clone(), spy.clone());
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            // No close. ArrowRight 0→1→2, then wrap 2→0.
            dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 1, "0→1 with nothing closed.");
            dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 2, "1→2 with nothing closed.");
            dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                2,
                "approved TabList rule: stay at 2 with nothing closed."
            );

            // End → last (2); Home → first (0).
            dispatch(&scope, &tp, &key_down(Key::End));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 2, "End → last (2) with nothing closed.");
            dispatch(&scope, &tp, &key_down(Key::Home));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 0, "Home → first (0) with nothing closed.");
            assert_eq!(
                active_idx(&tp),
                Some(0),
                "the active displayable tab resolves (Some) when nothing is closed."
            );
        });
    }

    // ─────────────────────────────────────────────────────────────────────
    // Degenerate — every tab closed: nav no-ops, content blank is unavoidable
    //   but NO panic / no dead-loop (the skip-closed loop terminates).
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn all_tabs_closed_nav_terminates_without_panic() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab_closable(selected, spy.clone())
            });
            let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

            // Close all three tabs (close glyph index 0 each time — after each
            // close the next live tab's glyph shifts to index 0).
            close_live_tab(&scope, &tp, 0);
            close_live_tab(&scope, &tp, 0);
            close_live_tab(&scope, &tp, 0);

            // first_live_index()/last_live_index() are now None; nav must no-op
            // (the skip-closed loop exhausts `count` steps and select() no-ops on
            // the closed fixpoint) — crucially WITHOUT hanging or panicking.
            dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            dispatch(&scope, &tp, &key_down(Key::End));
            openapp_signals::SignalRuntime::flush();
            dispatch(&scope, &tp, &key_down(Key::Home));
            openapp_signals::SignalRuntime::flush();
            dispatch(&scope, &tp, &key_down(Key::Space));
            openapp_signals::SignalRuntime::flush();
            tp.arrow_move_for_test(1);
            tp.arrow_move_for_test(-1);

            assert_eq!(
                active_idx(&tp),
                None,
                "with every tab closed there is no live body — the active \
                 displayable tab is None (the unavoidable all-closed state, \
                 reached without panic)."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════
    // PROPERTY FUZZ — `move_selection` over arbitrary tab counts, closed
    //   subsets, starting selections, and deltas: every move either lands on a
    //   LIVE (non-closed) tab or no-ops (all tabs closed). It NEVER lands the
    //   bound `Signal` on a closed value, and NEVER hangs (the test returning is
    //   the termination proof — the skip-closed loop is `count`-bounded).
    // ═════════════════════════════════════════════════════════════════════

    /// Build an `n`-tab `Top` panel bound to `selected` with `usize` values
    /// `0..n` (value == index). No `on_change` spy (the fuzz asserts state, not
    /// the callback log).
    fn n_tab_closable(selected: Signal<usize>, n: usize) -> TabPanel<usize> {
        openapp_widget::build_arena::paint_build(|| {
            let mut tp = tab_panel(selected)
                .position(TabPosition::Top)
                .closable(true);
            for i in 0..n {
                tp = tp.tab(i, format!("Tab{i}"), container());
            }
            tp
        })
    }

    /// Close the LEADING `k` tabs (values `0..k`) by repeatedly clicking the
    /// current first live close glyph (which, after each close, is the next
    /// not-yet-closed leading tab). After this the live tab values are exactly
    /// `k..n`. `k` is clamped to `n` by the caller.
    fn close_leading(scope: &SignalScope, tp: &TabPanel<usize>, k: usize) {
        for _ in 0..k {
            // The first live close glyph is always the lowest-valued still-open
            // tab; closing it advances the leading-closed prefix by one.
            let _ = close_live_tab(scope, tp, 0);
        }
    }

    proptest! {
        // Each case paints + dispatches a real panel; keep the count modest.
        #![proptest_config(ProptestConfig { cases: 64, max_shrink_iters: 48, ..ProptestConfig::default() })]

        /// `move_selection` over arbitrary (count, leading-closed-prefix, start,
        /// delta sequence) NEVER desyncs the bound `Signal` to a closed value and
        /// ALWAYS terminates (the test returning is the no-hang proof — the
        /// skip-closed loop is `count`-bounded). With the leading `k` tabs closed,
        /// the live values are exactly `k..n`; after ANY sequence of arrow moves
        /// the bound value must be a LIVE value (`>= k`) and the active
        /// displayable index must resolve to `Some(that value)` — never a closed
        /// (dead) landing. When every tab is closed (`k == n`) the selection
        /// no-ops and the active index is `None` (the unavoidable all-closed
        /// state), which is also accepted.
        #[test]
        fn move_selection_never_lands_on_closed_and_terminates(
            n in 1usize..6,
            close_count in 0usize..6,
            start in 0usize..6,
            deltas in proptest::collection::vec(prop_oneof![Just(1isize), Just(-1isize)], 0..8),
        ) {
            let deltas_for_closure = deltas.clone();
            let ok = on_main(move || {
                let scope = SignalScope::new();
                let k = close_count.min(n);
                // Seed on a LIVE tab when one exists (values k..n), else value 0.
                let live_count = n - k;
                let seed = if live_count > 0 { k + (start % live_count) } else { 0 };
                let selected: Signal<usize> = Signal::new(seed);
                let mut tp = n_tab_closable(selected.clone(), n);
                let _tp_geo = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);

                close_leading(&scope, &tp, k);

                for d in &deltas_for_closure {
                    tp.arrow_move_for_test(*d);
                    let cur = selected.peek();
                    let resolved = tp.active_tab_index_for_test();
                    if live_count > 0 {
                        // The current value must be LIVE (>= k, < n) and resolve.
                        if !(cur >= k && cur < n && resolved == Some(cur)) {
                            return false;
                        }
                    } else {
                        // Every tab closed: no live landing exists; the active
                        // index must be None (no spurious live resolution).
                        if resolved.is_some() {
                            return false;
                        }
                    }
                }
                true
            });
            prop_assert!(
                ok,
                "move_selection desynced the bound Signal to a CLOSED/dead tab \
                 (or spuriously resolved one) for n={n} close_count={close_count} \
                 start={start} deltas={deltas:?}"
            );
        }
    }
}
