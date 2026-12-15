//! Behavioral acceptance — phase6.5-devtools-scroll p6-5-02 (cap toggle).
//!
//! The companion source-presence guard (`behav_p65_cap_toggle_event_log.rs`)
//! pins the SHAPE of the net-new cap-toggle surface (`row_model` / `cap` /
//! `set_cap` + the `openapp-model` dep). THIS file is the BEHAVIORAL acceptance
//! the card documents for the p6-5-02 maker: it drives the real production
//! `EventLogPane::push_row` / `row_model` / `set_cap` and asserts the
//! band-aid-immune observable — the backing `VecModel::len()` against the dev
//! `cap` Signal (the REAL bound, never a painted-row-count proxy: once the pane
//! virtualizes, the painted count is the ~visible window, not the full N):
//!
//!   (A) DEFAULT UNCAPPED — cap left at its default `None`, feed 500 rows,
//!       assert `row_model().len() == 500` (> any historical 200 paint cap):
//!       the WHOLE set is modeled, proving there is no default cap.
//!   (B) TOGGLED — `set_cap(Some(50))`, assert `row_model().len() == 50`
//!       (bounded) and the OLDEST were dropped via the `remove(0)` FIFO
//!       (newest-at-index-0 ⇒ the newest survive).
//!
//! AP#18 revert-replay: reverting the cap bound (`enforce_cap`'s `remove` loop)
//! while keeping the symbols re-REDs arm (B) — `row_model().len()` no longer
//! honors `set_cap`.
//!
//! Run (single named target; the devtools features are required):
//! ```text
//! cargo test -p openapp-devtools --features devtools,widget-body \
//!   --test behav_p65_cap_toggle_event_log_behavior
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::EventLogPane;
use openapp_model::ListModel;
use openapp_signals::SignalScope;
use openapp_widgets::ScrollController;

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=behavioral-acceptance;
//   mechanism=EventLogPane's dev cap toggle bounds the backing VecModel —
//   uncapped (default None) models the whole set; set_cap(Some(n)) bounds it to
//   n via the remove(0) oldest-first FIFO. Observable = row_model().len() vs the
//   cap Signal (the real bound, not a painted-row proxy).
#[test]
fn cap_toggle_bounds_the_row_model_default_uncapped() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            // Park at the newest edge so the follow-tail re-pin keeps offset.y
            // at 0 (irrelevant to the cap, but keeps the controller coherent).
            let controller = ScrollController::new();
            let mut pane =
                openapp_widget::build_arena::paint_build(|| EventLogPane::with_scroll(controller));

            // The default cap is None (uncapped).
            assert_eq!(
                pane.cap().get(),
                None,
                "[cap (A)] the dev cap defaults to None (uncapped) — LOCKED \
                 decision 3."
            );

            let seed = pane.row_model().len();

            // ── (A) DEFAULT UNCAPPED — feed 500 rows, model holds all 500. ──
            for i in 0..500 {
                pane.push_row(format!("evt-{i}"));
            }
            assert_eq!(
                pane.row_model().len(),
                seed + 500,
                "[cap (A)] with the default uncapped cap (None), feeding 500 rows \
                 must model ALL of them (> any historical 200 paint cap) — the \
                 whole projection is modeled, proving there is NO default cap. \
                 Got {}.",
                pane.row_model().len(),
            );

            // ── (B) TOGGLED — set_cap(Some(50)) bounds the model to 50. ──
            pane.set_cap(Some(50));
            assert_eq!(
                pane.cap().get(),
                Some(50),
                "[cap (B)] set_cap(Some(50)) must update the cap Signal."
            );
            assert_eq!(
                pane.row_model().len(),
                50,
                "[cap (B)] toggling the cap to Some(50) must bound the row model \
                 to exactly 50 rows via the remove(0) oldest-first FIFO. Got {}. \
                 AP#18: reverting the cap bound re-REDs this.",
                pane.row_model().len(),
            );

            // The NEWEST 50 survived (newest-at-index-0): index 0 is the last
            // pushed row `evt-499`, and dropping the oldest leaves the newest.
            assert_eq!(
                pane.row_model().item(0),
                Some("evt-499".to_string()),
                "[cap (B)] the cap drops the OLDEST rows (tail, newest-at-index-0), \
                 so the NEWEST row `evt-499` must remain at index 0. Got {:?}.",
                pane.row_model().item(0),
            );

            // Pushing MORE rows under the active cap keeps the model bounded.
            pane.push_row("evt-after-cap".to_string());
            assert_eq!(
                pane.row_model().len(),
                50,
                "[cap (B)] a push under an active Some(50) cap keeps the model \
                 bounded at 50 (the FIFO drops one oldest per insert). Got {}.",
                pane.row_model().len(),
            );
            assert_eq!(
                pane.row_model().item(0),
                Some("evt-after-cap".to_string()),
                "[cap (B)] the just-pushed row is the new newest (index 0)."
            );
        });
    });
}
