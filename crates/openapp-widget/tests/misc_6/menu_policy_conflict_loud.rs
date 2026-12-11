//! A refused menu-bar presentation is loud: when the process already committed
//! the other menu policy, `WidgetApp::menu_bar_presentation` writes a stderr
//! line in a debug build naming the requested and the committed policy (a trace
//! event alone is invisible to an app without DevTools).

#![forbid(unsafe_code)]

use openapp_test_worker::on_main;
use openapp_widget::{MenuBarPresentation, PaintCtx, Renderable, Widget, WidgetApp};

use crate::child_stderr::{child_stderr, in_child};

struct InertBody;
impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[cfg(debug_assertions)]
#[test]
fn a_conflicting_presentation_writes_a_stderr_line() {
    if in_child() {
        on_main(|| {
            let _app = WidgetApp::new(|| WidgetApp::root(InertBody))
                .menu_bar_presentation(MenuBarPresentation::Native)
                .menu_bar_presentation(MenuBarPresentation::Drawn);
        });
        return;
    }
    let stderr =
        child_stderr("menu_policy_conflict_loud::a_conflicting_presentation_writes_a_stderr_line");
    let line = stderr
        .lines()
        .find(|l| l.starts_with("[openapp] menu bar: "))
        .unwrap_or_else(|| panic!("no menu-policy conflict line on stderr:\n{stderr}"));
    assert!(
        line.contains("Drawn") && line.contains("Native"),
        "the line names the requested and the committed policy: {line}"
    );
}
