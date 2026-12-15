//! U4-10: collapsed breadcrumb display order is logical index order.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Size};
use openapp_signals::Signal;
use openapp_widget::{Accessible as _, Sizable as _, WidgetApp};
use openapp_widgets::breadcrumb;
use openapp_widgets_testkit::{on_main, MountSpec};

// SEAM-TEST-TAXONOMY: cell=KEYBOARD × L6; kind=behavioural-matrix; mechanism=the mounted collapsed breadcrumb publishes root/ellipsis/parent/current in index order, with increasing physical centres in LTR and decreasing centres in RTL, so shared horizontal-key mirroring preserves on-screen stepping
#[test]
fn collapsed_indices_match_the_directional_visual_order() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let path = Signal::new(vec!["root", "one", "two", "three", "parent", "current"]);
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    breadcrumb(path, |value| (*value).to_owned())
                        .collapse_threshold(3)
                        .accessibility_label("Crumbs")
                        .width(500.0)
                        .height(35.0),
                )
            });
            let mut h = MountSpec::new(Size {
                width: 500.0,
                height: 35.0,
            })
            .unpainted()
            .install(app);
            let window = h.window_id();
            h.app_mut().set_layout_direction(window, direction);
            for _ in 0..3 {
                h.tick();
            }
            let hits = h.ax_hits();
            let centres: Vec<_> = ["root", "…", "parent", "current"]
                .into_iter()
                .map(|label| {
                    let bounds = hits
                        .iter()
                        .find(|hit| hit.announced_label.as_deref() == Some(label))
                        .and_then(|hit| hit.bounds)
                        .unwrap_or_else(|| panic!("missing collapsed chip {label}"));
                    bounds.origin.x + bounds.size.width / 2.0
                })
                .collect();
            assert!(
                centres.windows(2).all(|pair| if direction.is_rtl() {
                    pair[0] > pair[1]
                } else {
                    pair[0] < pair[1]
                }),
                "{direction:?}: collapsed chip indices are not visual order: {centres:?}"
            );
            for hidden in ["one", "two", "three"] {
                assert!(
                    !hits
                        .iter()
                        .any(|hit| hit.announced_label.as_deref() == Some(hidden)),
                    "collapsed interior chip {hidden} still publishes"
                );
            }
        }
    });
}
