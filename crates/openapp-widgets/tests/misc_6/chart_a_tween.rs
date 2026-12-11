//! Chart heat, lane A — the paint follows lane C's tween: mid-tween a line
//! strokes the BLENDED vertices (the line path cache never freezes the first
//! frame of a tween), and the settled frame strokes the target. (A reading
//! scale change, which is no data change, shows at once: w704's roster arm.)

use std::time::Duration;

use openapp_signals::Signal;
use openapp_widgets::chart_model::{ChartModel, MarkShape};
use openapp_widgets::line_chart;
use openapp_widgets::XValue;

use super::chart_a_common::{differs, mount};

fn vertex(model: &ChartModel, x: &str) -> (f32, f32) {
    let mark = model
        .marks
        .marks
        .iter()
        .find(|m| m.key.x == XValue::from(x))
        .unwrap_or_else(|| panic!("a vertex at {x}"));
    match mark.shape {
        MarkShape::Vertex(p) => (p.x, p.y),
        other => panic!("a line mark is a vertex, got {other:?}"),
    }
}

#[test]
fn chart_a_a_line_mid_tween_strokes_the_blended_vertices() {
    super::common::on_main(|| {
        let data = Signal::new(vec![("a", 40.0), ("b", 10.0), ("c", 10.0), ("d", 40.0)]);
        let d2 = data.clone();
        let mut rig = mount(move || line_chart(d2), false, false);
        let ground = rig.ground();
        let from = vertex(&rig.model(), "b");

        data.set(vec![("a", 40.0), ("b", 40.0), ("c", 10.0), ("d", 40.0)]);
        rig.tick(1);
        let to = vertex(&rig.model(), "b");
        // Halfway through lane C's `standard` (200 ms) tween.
        rig.h.advance(Duration::from_millis(100));
        let shown = rig.with_chart(|c| c.displayed_for_test());
        let mid = vertex(&shown, "b");
        assert!(
            (mid.1 - from.1).abs() > 6.0 && (mid.1 - to.1).abs() > 6.0,
            "mid-tween: b at {mid:?} is between {from:?} and {to:?}"
        );
        let px = rig.px(mid.0, mid.1);
        assert!(differs(px, ground, 24), "mid-tween the line strokes the blended vertex b {mid:?} (pixel {px:?} = ground {ground:?})");

        rig.h.settle(Duration::from_millis(16), 120);
        let px = rig.px(to.0, to.1);
        assert!(differs(px, ground, 24), "settled, the line strokes the target vertex b {to:?} (pixel {px:?} = ground {ground:?})");
    });
}
