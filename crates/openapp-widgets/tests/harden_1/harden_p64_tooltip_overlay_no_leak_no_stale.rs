//! Real mounted hover sequences retain one resolved target and preserve dwell
//! only for one logical owner. Exact Rc metadata-release controls live beside
//! Tooltip's private state, where the actual source payload can be observed.
#[path = "../support/mounted_tooltip_fixture.rs"]
mod tooltip_fixture;
use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, WindowId};
use openapp_widget::{OverlayOrigin, WidgetApp};
use openapp_widgets::Button;
use openapp_widgets_testkit::on_main;
use std::time::{Duration, Instant};
use tooltip_fixture::MountedTooltipFixture;
const VIEW: Size = Size {
    width: 2000.,
    height: 800.,
};
fn target(x: f32, y: f32) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: 80.,
            height: 24.,
        },
    }
}
// Fixture root is the native origin; local target center is its native hover oracle.
fn center(rect: openapp_geo::space::Rect<openapp_geo::space::Local>) -> Point {
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}
#[test]
fn same_owner_distinct_bounds_keeps_one_slot() {
    on_main(|| {
        let mut fixture = MountedTooltipFixture::new(
            VIEW,
            Duration::from_millis(500),
            vec![(target(0., 20.), "tip")],
        );
        let owner = fixture.target_ids()[0];
        let base = Instant::now();
        fixture.advance(base);
        fixture.hover(Some(center(target(0., 20.))));
        for i in 0..1000 {
            fixture.advance(base + Duration::from_micros(i));
            fixture.move_target(0, openapp_geo::space::Point::new(i as f32, 20.));
            fixture.hover(Some(center(target(i as f32, 20.))));
            assert_eq!(
                fixture.target_ids(),
                [owner],
                "bounds changes must retain the actual mounted owner"
            );
        }
        fixture.advance(base + Duration::from_secs(1));
        assert_eq!(fixture.nodes().len(), 1);
    });
}
#[test]
fn distinct_owners_replace_instead_of_accumulating_targets() {
    on_main(|| {
        let labels: Vec<_> = (1..100).map(|owner| owner.to_string()).collect();
        let rects: Vec<_> = (0..99)
            .map(|n| target((n % 10) as f32 * 100., (n / 10) as f32 * 60.))
            .collect();
        let cases = rects
            .iter()
            .copied()
            .zip(labels.iter().map(String::as_str))
            .collect();
        let mut fixture = MountedTooltipFixture::new(VIEW, Duration::ZERO, cases);
        assert_eq!(
            fixture.target_ids().len(),
            99,
            "the different owners must actually be mounted"
        );
        for rect in rects {
            fixture.hover(Some(center(rect)));
        }
        let nodes = fixture.nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].name.as_deref(), Some("99"));
    });
}
// w4-07: superseded_target_text_is_released and
// departed_target_text_is_released_and_never_reappears are private Tooltip
// state tests. A fixture widget's text Rc is NOT the runtime's copied payload.
#[test]
fn window_close_unbinds_a_retained_presenter_before_ordinary_remount() {
    on_main(|| {
        let mut fixture =
            MountedTooltipFixture::new(VIEW, Duration::ZERO, vec![(target(0., 20.), "old")]);
        fixture.hover(Some(center(target(0., 20.))));
        assert_eq!(fixture.nodes()[0].name.as_deref(), Some("old"));
        let retained = fixture.handle.clone();
        assert!(fixture.app.on_window_close(WindowId::MAIN));
        assert!(fixture
            .app
            .ax_hits(WindowId::MAIN)
            .unwrap_or_default()
            .is_empty());
        let mut app = {
            let detached_app =
                WidgetApp::new(|| WidgetApp::root(Button::new("New").tooltip("new")));
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || retained)
        };
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        runtime.layout(VIEW);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(10., 10.),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.flush_signals();
        runtime.layout(VIEW);
        let labels: Vec<_> = runtime
            .ax_hits()
            .into_iter()
            .filter(|hit| hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite))
            .filter_map(|hit| hit.node.name)
            .collect();
        assert_eq!(
            labels,
            vec!["new".to_owned()],
            "remount must bind its receiving runtime rather than retain the closed source"
        );
    });
}
mod property {
    use super::*;
    use proptest::prelude::*;
    proptest! {
        #[test]
        fn publication_sequences_match_a_single_owner_dwell_model(ops in proptest::collection::vec((0u8..4,0u64..800),1..100)) {
            on_main(move || {
                let rects = [target(0., 20.), target(200., 20.), target(400., 20.)];
                let mut fixture = MountedTooltipFixture::new(VIEW, Duration::from_millis(500),
                    rects.into_iter().map(|rect| (rect, "tip")).collect());
                let base=Instant::now(); let mut elapsed=0u64;
                let mut owner=None; let mut since=0u64;
                for (next,delta) in ops {
                    elapsed+=delta; let now=base+Duration::from_millis(elapsed);
                    let next=if next==0 {None} else {Some(next as u64)};
                    if next!=owner { since=elapsed; }
                    owner=next;
                    fixture.advance(now);
                    fixture.hover(next.map(|id|center(rects[id as usize-1])));
                    let expected=usize::from(owner.is_some() && elapsed-since>=500);
                    assert_eq!(fixture.nodes().len(),expected);
                }
            });
        }
    }
}
