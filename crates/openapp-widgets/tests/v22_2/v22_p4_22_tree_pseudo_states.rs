//! P4.22-fix1 — V-22 PNG goldens for Tree pseudo-states.
//!
//! Per §3.15: Tree — all 4 states AP#11 (spec silent on row paint).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};

#[allow(unused_imports)]
use crate::common;
use common::{b1_content_bounds, on_main, paint_into_mock, painted_own_content};

const SURFACE_W: u32 = 240;
const SURFACE_H: u32 = 120;

#[derive(Default)]
struct SimpleTreeModel {
    notifier: openapp_model::TreeNotifier,
    root_node: SimpleNode,
}

#[derive(Clone, Default)]
struct SimpleNode;

impl SimpleNode {
    fn is_expandable(&self) -> bool {
        false
    }
    fn label(&self) -> &str {
        "Root"
    }
}

impl std::fmt::Display for SimpleNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

impl openapp_model::TreeNavigation for SimpleTreeModel {
    type NodeId = u64;
    fn root_untracked(&self) -> Self::NodeId {
        0
    }
    fn child_slots_untracked(
        &self,
        _parent: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(Vec::new())
    }
}

impl openapp_model::ModelPublisher for SimpleTreeModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for SimpleTreeModel {
    type Item = SimpleNode;

    fn parent_untracked(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: Self::NodeId) -> Option<SimpleNode> {
        let node: &SimpleNode = { &self.root_node };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: Self::NodeId) -> bool {
        let node: &SimpleNode = { &self.root_node };
        node.is_expandable()
    }
}

fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: &W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) where
    W: Widget + 'static,
{
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    let fixture = openapp_widgets_testkit::PaintFixture::new(app_theme).pseudo_state(bit);
    openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), painter);
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_tree_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-11: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted chrome/ring mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                let build = || {
                    openapp_widgets::tree(
                        SimpleTreeModel::default(),
                        openapp_widgets::TreeCell::display,
                    )
                };

                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/tree/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W, SURFACE_H),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, &build(), 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                // All AP#11 per §3.10 — the node states the tree paints.
                //
                // A Tree is an ITEM HOST: its pointer states are its ROWS',
                // written by the runtime; a stamped node HOVER / PRESSED bit has
                // no row under it, so those frames would be byte-equal to idle
                // (a vacuous pin). The rows' hover and held press are witnessed
                // under real input by `behav_6::behav_w605a_item_pointer_state`
                // (the Tree is in its roster, light and dark).
                for (bit, state) in [(pseudo::FOCUS, "focus"), (pseudo::DISABLED, "disabled")] {
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/tree/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W, SURFACE_H),
                        GoldenMode::LocalChange,
                        |p| paint_into(p, &build(), bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}

// P4.9.1 pg-2 (B1) — real paint-content witness for the bare `tree` cell.
// SEAM-TEST-TAXONOMY: mechanism-witness
//
// Today this suite carries ZERO behavioral assertion beyond the (now
// enforced) golden — `grep "assert_ap15_differential|d > 0|region_contrast
// |assert_ne"` returns 0. B1 adds the independent witness that the paint
// body actually emitted the widget's OWN content (label glyphs + interior
// rows), captured through MockPainter vector capture — not a
// `read_pixels().ok()` smoke. Verified non-vacuous: Tree::paint records a
// FillRect backdrop + a DrawParagraph label (the "Root" glyph).
//
// AP#18 revert-replay: revert `Tree::paint` to a no-op (early `return`
// before any draw) → `mock.calls` is empty → `painted_own_content` is
// false → this witness goes RED. The enforced golden (A1) catches a blank
// paint only if the committed PNG is non-blank; B1 is the independent
// content witness that does not depend on the baseline being correct.
#[test]
fn widget_paints_own_content_tree() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = b1_content_bounds();
            let mock = paint_into_mock(
                &openapp_widgets::tree(
                    SimpleTreeModel::default(),
                    openapp_widgets::TreeCell::display,
                ),
                bounds,
            );
            assert!(
                painted_own_content(&mock, bounds),
                "P4.9.1 B1 — Tree::paint must emit its own content (label glyph \
                 paragraph and/or an interior fill strictly inside the widget \
                 bounds), not just a full-bounds backdrop. Recorded {} call(s). \
                 If empty, the paint body was reverted to a no-op (AP#18).",
                mock.calls.len()
            );
        });
    });
}
