//! Chart heat, lane A — the empty / loading / error states: a source with no
//! points is `Empty`, the app's `.state(..)` says `Loading` or `Error`; each
//! paints its catalog text (no plot, no marks) centred in the chart, and a
//! switch back to `Ready` paints the data again.

use openapp_signals::Signal;
use openapp_widgets::ChartState;
use openapp_widgets::{line_chart, sparkline};

use super::chart_a_common::{differs, mount, Rig, WIN};

/// Ink pixels in the centre band of the window (where a state's text sits).
fn centre_ink(rig: &mut Rig) -> usize {
    let ground = rig.ground();
    let mut n = 0;
    let mut y = WIN.height * 0.5 - 12.0;
    while y < WIN.height * 0.5 + 12.0 {
        let mut x = WIN.width * 0.25;
        while x < WIN.width * 0.75 {
            n += usize::from(differs(rig.px(x, y), ground, 40));
            x += 1.0;
        }
        y += 1.0;
    }
    n
}

#[test]
fn chart_a_an_empty_source_paints_the_empty_state() {
    super::common::on_main(|| {
        let mut rig = mount(|| line_chart(Vec::<f64>::new()), false, false);
        let model = rig.model();
        assert_eq!(
            model.state,
            ChartState::Empty,
            "no points is the empty state"
        );
        assert!(model.marks.marks.is_empty(), "an empty chart has no marks");
        assert!(centre_ink(&mut rig) > 30, "the empty state paints its text");
        rig.dump("state_empty_light");
        let mut spark = mount(|| sparkline(Vec::<f64>::new()), true, false);
        assert_eq!(spark.model().state, ChartState::Empty);
        spark.dump("state_empty_sparkline_dark");
    });
}

#[test]
fn chart_a_the_app_state_wins_and_ready_paints_the_data_again() {
    super::common::on_main(|| {
        let state = Signal::new(ChartState::Loading);
        let s2 = state.clone();
        let mut rig = mount(
            move || line_chart(vec![1.0, 4.0, 2.0]).state(s2),
            false,
            false,
        );
        assert_eq!(rig.model().state, ChartState::Loading);
        assert!(
            rig.model().marks.marks.is_empty(),
            "a loading chart draws no marks"
        );
        assert!(
            centre_ink(&mut rig) > 30,
            "the loading state paints its text"
        );
        rig.dump("state_loading_light");

        state.set(ChartState::Error("timeout".into()));
        rig.tick(2);
        assert_eq!(rig.model().state, ChartState::Error("timeout".into()));
        assert!(centre_ink(&mut rig) > 30, "the error state paints its text");
        rig.dump("state_error_light");

        state.set(ChartState::Ready);
        rig.tick(2);
        let model = rig.model();
        assert_eq!(model.state, ChartState::Ready);
        assert_eq!(model.marks.marks.len(), 3, "Ready paints the data again");
    });
}
