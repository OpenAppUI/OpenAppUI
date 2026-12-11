//! Chart heat, lane A — the RTL mirror arm: in a right-to-left window the x
//! axis runs right→left (the first category / the earliest date / the first
//! index at the RIGHT) and the y axis, with its labels, sits at the trailing
//! (right) edge; the left-to-right frame is the exact mirror. Model and pixels.

use openapp_civil::CalendarDate;
use openapp_widgets::chart_model::ChartModel;
use openapp_widgets::{bar_chart, line_chart, Chart};

use super::chart_a_common::{centre, differs, mount, WIN};

fn first_last_x(model: &ChartModel) -> (f32, f32) {
    let marks = &model.marks.marks;
    (centre(&marks[0]).0, centre(&marks[marks.len() - 1]).0)
}

/// Columns of ink beside the plot: (left gutter, right gutter).
fn gutter_ink(rig: &mut super::chart_a_common::Rig, model: &ChartModel) -> (usize, usize) {
    let ground = rig.ground();
    let plot = model.plot;
    let mut left = 0;
    let mut right = 0;
    let mut y = plot.origin.y;
    while y < plot.origin.y + plot.size.height {
        let mut x = 1.0;
        while x < plot.origin.x - 1.0 {
            left += usize::from(differs(rig.px(x, y), ground, 40));
            x += 1.0;
        }
        let mut x = plot.origin.x + plot.size.width + 1.0;
        while x < WIN.width - 1.0 {
            right += usize::from(differs(rig.px(x, y), ground, 40));
            x += 1.0;
        }
        y += 1.0;
    }
    (left, right)
}

#[test]
fn chart_a_rtl_mirrors_the_x_axis_and_moves_the_y_axis_to_the_trailing_edge() {
    super::common::on_main(|| {
        let d = |m| CalendarDate::from_ymd(2026, m, 1);
        type Build = (&'static str, Box<dyn Fn() -> Chart>);
        let builds: Vec<Build> = vec![
            (
                "index line",
                Box::new(|| line_chart(vec![1.0, 30.0, 12.0, 48.0, 25.0]).into()),
            ),
            (
                "time line",
                Box::new(move || line_chart(vec![(d(1), 4.0), (d(3), 9.0), (d(6), 2.0)]).into()),
            ),
            (
                "category bar",
                Box::new(|| bar_chart([("Mon", 3.0), ("Tue", 5.0), ("Wed", 4.0)]).into()),
            ),
        ];
        for (what, build) in builds {
            let build = std::rc::Rc::new(build);
            let (b1, b2) = (build.clone(), build.clone());
            let mut ltr = mount(move || b1(), false, false);
            let mut rtl = mount(move || b2(), false, true);
            let (lm, rm) = (ltr.model(), rtl.model());
            assert!(!lm.rtl && rm.rtl, "{what}: the model records its direction");
            let (l_first, l_last) = first_last_x(&lm);
            let (r_first, r_last) = first_last_x(&rm);
            assert!(
                l_first < l_last,
                "{what}: LTR x runs left→right ({l_first} .. {l_last})"
            );
            assert!(
                r_first > r_last,
                "{what}: RTL x runs right→left ({r_first} .. {r_last})"
            );
            // The mirror: each RTL mark sits where the LTR mark sits, reflected in the window.
            for (a, b) in lm.marks.marks.iter().zip(rm.marks.marks.iter()) {
                let (ax, ay) = centre(a);
                let (bx, by) = centre(b);
                assert!(
                    (ax + bx - WIN.width).abs() <= 1.0,
                    "{what}: {:?} mirrors ({ax} vs {bx})",
                    a.key
                );
                assert!(
                    (ay - by).abs() <= 0.5,
                    "{what}: {:?} keeps its height ({ay} vs {by})",
                    a.key
                );
            }
            // The y axis gutter (with its labels) is leading in LTR, trailing in RTL.
            assert!(
                lm.plot.origin.x > WIN.width - (lm.plot.origin.x + lm.plot.size.width),
                "{what}: LTR gutter at the left: {:?}",
                lm.plot
            );
            assert!(
                rm.plot.origin.x < WIN.width - (rm.plot.origin.x + rm.plot.size.width),
                "{what}: RTL gutter at the right: {:?}",
                rm.plot
            );
            let (ll, lr) = gutter_ink(&mut ltr, &lm);
            let (rl, rr) = gutter_ink(&mut rtl, &rm);
            assert!(
                ll > 20 && ll > lr * 4,
                "{what}: LTR y labels ink the left gutter (left {ll}, right {lr})"
            );
            assert!(
                rr > 20 && rr > rl * 4,
                "{what}: RTL y labels ink the right gutter (left {rl}, right {rr})"
            );
            rtl.dump(&format!("rtl_{}", what.replace(' ', "_")));
        }
    });
}
