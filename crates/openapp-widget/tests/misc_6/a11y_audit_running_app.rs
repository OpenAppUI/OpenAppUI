//! The unnamed-control audit sees every focusable control, published or not,
//! and a running app in a debug build reports each one on stderr exactly once.
//!
//! - `a11y_audit` lists a focusable widget that publishes NO node (an icon-only
//!   button whose glyph opts out) next to one that publishes an unnamed node; a
//!   named control is not listed.
//! - The running-app arm: two frames of a window holding both unnamed controls
//!   write exactly one stderr line per control.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_test_worker::on_main;
use openapp_widget::{
    a11y_audit, AccessibilityNode, AxRole, PaintCtx, Renderable, Widget, WidgetApp, WidgetArena,
};

use crate::child_stderr::{child_stderr, in_child};

/// A focusable control with a fixed accessibility answer.
struct Control(Option<AccessibilityNode>);
impl Renderable for Control {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Control {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.0.clone()
    }
}

struct Parent {
    pending: Vec<Box<dyn Widget>>,
    kids: Vec<WidgetId>,
}
impl Renderable for Parent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Parent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for w in self.pending.drain(..) {
            self.kids.push(arena.insert_dyn(w).0);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.kids.iter().copied());
    }
}

/// Children: [unpublished focusable, unnamed Button, named Button].
fn app() -> WidgetApp {
    WidgetApp::new(|| {
        WidgetApp::root(Parent {
            pending: vec![
                Box::new(Control(None)),
                Box::new(Control(Some(AccessibilityNode::new(AxRole::Button)))),
                Box::new(Control(Some(
                    AccessibilityNode::new(AxRole::Button).with_name(Some("Save".into())),
                ))),
            ],
            kids: Vec::new(),
        })
    })
}

fn kids(app: &WidgetApp) -> Vec<WidgetId> {
    let rt = app.runtime(WindowId::MAIN).expect("the main runtime");
    let root = rt.root().expect("a mounted root");
    let mut out = Vec::new();
    rt.arena().structural_children(root, &mut out);
    out
}

#[test]
fn the_audit_lists_unpublished_focusable_controls() {
    on_main(|| {
        let app = app();
        let kids = kids(&app);
        assert_eq!(kids.len(), 3);
        let flagged: Vec<WidgetId> = a11y_audit(app.runtime(WindowId::MAIN).unwrap())
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert!(
            flagged.contains(&kids[0]),
            "a focusable control that publishes no node is an unnamed control: {flagged:?}"
        );
        assert!(flagged.contains(&kids[1]), "the unnamed Button is listed");
        assert!(
            !flagged.contains(&kids[2]),
            "the named Button is not listed"
        );
        assert_eq!(flagged.len(), 2, "{flagged:?}");
    });
}

const MARKER: &str = "has no accessible name";

#[cfg(debug_assertions)]
#[test]
fn a_running_window_reports_each_unnamed_control_once_on_stderr() {
    if in_child() {
        on_main(|| {
            let mut h = openapp_widget::test_support::MountSpec::new(Size {
                width: 320.0,
                height: 240.0,
            })
            .unpainted()
            .install(app());
            let _ = h.tick();
            let _ = h.tick();
        });
        return;
    }
    let stderr = child_stderr(
        "a11y_audit_running_app::a_running_window_reports_each_unnamed_control_once_on_stderr",
    );
    let lines: Vec<&str> = stderr.lines().filter(|l| l.contains(MARKER)).collect();
    assert_eq!(
        lines.len(),
        2,
        "two unnamed focusable controls over two frames: exactly one stderr line each\n{stderr}"
    );
    assert!(
        lines.iter().all(|l| l.starts_with("[openapp] ")),
        "{lines:?}"
    );
}
