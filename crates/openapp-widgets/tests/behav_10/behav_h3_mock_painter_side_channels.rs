//! Heat 3 lane D — U5-13: MockPainter's additive side channels, by its own
//! convention (no new `PaintCall` variant; every recorded call still pushes
//! its `PaintCall::Other` marker onto `calls`):
//!
//! - `ops`: save / restore / translate / scale / rotate / clip_rect /
//!   clip_rrect, each with the index of its `Other` marker in `calls`;
//! - `damage_clips`: one entry per `clip_to_damage_rects` call, keeping the
//!   call's rect grouping;
//! - `clears`: one colour per `clear_active_clip`;
//! - `retains_content(bool)`: the `target_retains_content` answer (default
//!   `true`, the trait's default).
//!
//! The runtime leg pins the card's done-when #2: a partial frame painted
//! into a MockPainter records exactly the runtime's damage set, and a
//! non-retaining target records none (the runtime full-walks it).
//!
//! COMPILE-GATED: registered in `main.rs` by the U5-13 implementation commit
//! (the channels do not exist at base).

#[allow(unused_imports)]
use crate::common;
use common::{mount, on_main};
use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall, PaintOp};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Styled};
use openapp_widgets::{column, container};

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

#[test]
fn the_side_channels_record_ops_damage_clips_and_clears_beside_the_call_stream() {
    let mut p = MockPainter::default();
    let clip = Rect::new(1.0, 2.0, 30.0, 40.0);
    p.save();
    p.translate(3.0, 4.0);
    p.clip_rect(clip);
    p.restore();
    let a = openapp_geo::Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = openapp_geo::Rect::new(50.0, 0.0, 5.0, 5.0);
    p.clip_to_damage_rects(&[a, b]);
    p.clear_active_clip(Color::rgba(9, 8, 7, 255));

    let ops: Vec<&PaintOp> = p.ops.iter().map(|r| &r.op).collect();
    assert_eq!(
        ops,
        [
            &PaintOp::Save,
            &PaintOp::Translate(3.0, 4.0),
            &PaintOp::ClipRect(clip),
            &PaintOp::Restore
        ]
    );
    for record in &p.ops {
        assert!(
            matches!(p.calls.get(record.call_index), Some(PaintCall::Other)),
            "each op names its Other marker in `calls`: {record:?}"
        );
    }
    assert_eq!(
        p.damage_clips,
        vec![vec![a, b]],
        "one entry per damage-clip call, grouping kept"
    );
    assert_eq!(p.clears, vec![Color::rgba(9, 8, 7, 255)]);
    assert!(
        p.target_retains_content(),
        "default: retains, like the trait default"
    );
    assert!(!MockPainter::default()
        .retains_content(false)
        .target_retains_content());
}

/// A two-swatch window; only the first swatch's background is reactive.
fn swatches(fill: Signal<Paint>) -> impl FnOnce() -> openapp_widgets::Column {
    move || {
        column()
            .child(container().width(40.0).height(40.0).background(fill))
            .child(
                container()
                    .width(40.0)
                    .height(40.0)
                    .background(Paint::Solid(Color::rgba(0, 0, 255, 255))),
            )
    }
}

fn partial_frame(retains: bool) -> (MockPainter, Vec<openapp_geo::Rect>) {
    let fill = Signal::new(Paint::Solid(Color::rgba(255, 0, 0, 255)));
    let mut h = mount(
        Size {
            width: 120.0,
            height: 120.0,
        },
        swatches(fill.clone()),
    );
    for _ in 0..3 {
        let _ = h.tick();
    }
    fill.set(Paint::Solid(Color::rgba(0, 160, 0, 255)));
    let window = h.window_id();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("the mounted runtime");
    let mut painter = MockPainter::default().retains_content(retains);
    runtime.paint(&mut painter);
    let damage = runtime.last_damage_rects_for_test();
    (painter, damage)
}

#[test]
fn a_partial_frame_records_the_runtime_damage_set() {
    on_main(|| {
        let (painter, damage) = partial_frame(true);
        assert!(
            !damage.is_empty(),
            "fixture: changing one swatch damages part of the window"
        );
        assert_eq!(
            painter.damage_clips,
            vec![damage],
            "the partial frame's damage clip is the runtime's damage set, as one grouped call"
        );
    });
}

#[test]
fn a_non_retaining_target_records_no_damage_clip() {
    on_main(|| {
        let (painter, _) = partial_frame(false);
        assert!(
            painter.damage_clips.is_empty(),
            "a target that retains nothing is full-walked: no damage clip, got {:?}",
            painter.damage_clips
        );
    });
}
