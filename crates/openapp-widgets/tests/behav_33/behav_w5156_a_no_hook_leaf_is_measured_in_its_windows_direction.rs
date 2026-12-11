//! **A no-hook leaf is measured in its window's direction** (card `w5-156`,
//! a framework finding).
//!
//! A custom leaf that declares no layout hook (no `taffy_style_contribution`,
//! no measure context) is measured by the runtime through its
//! `Renderable::layout` in a throw-away `LayoutCtx`. That context carried a
//! hard-coded `Ltr` whatever the window: the measure's SIZE does not depend on
//! the direction, but a leaf that records what it observed in `layout` — the
//! CommandPalette's wrapper records the viewport and direction its
//! window-centred popup anchor reads — saw left-to-right in a right-to-left
//! window, and whatever it anchored by its START mirrored to x 0.
//!
//! The probe leaf records the `LayoutCtx` direction it is measured with, in
//! both measure paths (a column's child, and a scroll area's content), in a
//! left-to-right and a right-to-left window: the recorded direction is the
//! window's.
//!
//! RED before the card: `Ltr` in the right-to-left window, both paths.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Size};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{column, scroll_area};

use crate::common::on_main;

/// A leaf that records the direction of every `MeasureCtx` it is measured
/// with. (Heat 3 / U5-1: was a no-hook leaf recording its `LayoutCtx`; the
/// fallback is gone, and the one door carries the window's direction.)
struct ProbeLeaf {
    seen: Rc<Cell<Option<LayoutDirection>>>,
}

impl Renderable for ProbeLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ProbeLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ProbeLeaf"
    }
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.seen.set(Some(ctx.direction()));
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}

/// The direction the probe was last measured with, mounted by `path` in a
/// window of `direction`.
fn measured(path: &'static str, direction: LayoutDirection) -> Option<LayoutDirection> {
    let seen = Rc::new(Cell::new(None));
    let probe_seen = seen.clone();
    let app = WidgetApp::new(move || {
        let leaf = ProbeLeaf {
            seen: probe_seen.clone(),
        };
        match path {
            "column" => WidgetApp::root(column().child(leaf)),
            _ => WidgetApp::root(scroll_area(leaf)),
        }
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 320.0,
            height: 200.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, direction);
    seen.set(None);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    seen.get()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L8; kind=finding; mechanism=a custom leaf with no layout hook records the LayoutCtx direction the runtime measures it with, as a column's child and as a scroll area's content, in a left-to-right and a right-to-left window: it is the window's direction; RED before w5-156 — the no-hook measure's throw-away context carried a hard-coded Ltr — closed by w5-156
#[test]
fn a_no_hook_leaf_is_measured_in_its_windows_direction() {
    on_main(|| {
        let mut failures = Vec::new();
        for path in ["column", "scroll area"] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let seen = measured(path, direction);
                if seen != Some(direction) {
                    failures.push(format!("as a {path}'s child in a {direction:?} window the leaf was measured with {seen:?}"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-156] a no-hook leaf is not measured in its window's direction\n{}",
            failures.join("\n")
        );
    });
}
