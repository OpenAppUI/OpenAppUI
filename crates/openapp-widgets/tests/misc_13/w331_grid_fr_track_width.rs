//! **An `Fr` grid track has a width** (card `w3-31`, found in `w3-16`).
//!
//! A `Grid` with columns `[Auto, Fr(1)]` — a label and a field, the shape
//! every `Form` builds — gave its Fr column NO width whenever the grid sized
//! itself (in a hugging parent, or in a container that does not stretch
//! it): the Fr cell carried neither a measure nor a content floor, so it
//! contributed nothing to the grid's max-content, and the field vanished
//! (bisected pre-existing: dd75afecd, before w3-12 and at the tip). A grid
//! STRETCHED to a box was always right, and stays the control.
//!
//! The invariants, each against the same text measured ALONE:
//!
//! * a hugging parent: the Fr cell is at least its content's max-content
//!   width, the grid is `label + gap + field` wide, and a point on the field
//!   hits it;
//! * a stretched grid in a definite box: the Fr column takes the box minus
//!   the Auto column minus the gap (control, green before the fix).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_layout::GridTrack;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, row, text, Grid};

use crate::common::on_main;

const LABEL: &str = "Name";
const FIELD: &str = "a long field value here";
const GAP: f32 = 8.0;

fn grid() -> Grid {
    Grid::new()
        .columns(vec![GridTrack::Auto, GridTrack::Fr(1.0)])
        .rows(vec![GridTrack::Auto])
        .gap(GAP)
        .child_at(0, 0, text(LABEL))
        .child_at(1, 0, text(FIELD))
}

fn mount(build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(column().child(build())))
        .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 600.0,
            height: 200.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Every laid-out node of type `short`, with its rect, in document order.
fn rects_of(
    h: &HeadlessHarness<WidgetApp>,
    short: &str,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut out = Vec::new();
    let mut stack = vec![rt.root().expect("root set")];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else {
            continue;
        };
        if w.type_name().rsplit("::").next() == Some(short) {
            if let Some(r) = bounds.get(&id) {
                out.push(*r);
            }
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids.into_iter().rev());
    }
    out
}

/// The width `s` lays out at on its own.
fn alone(s: &'static str) -> f32 {
    let build: fn() -> Box<dyn Widget> = match s {
        LABEL => || Box::new(row().child(text(LABEL))),
        _ => || Box::new(row().child(text(FIELD))),
    };
    let h = mount(build);
    rects_of(&h, "Text")
        .first()
        .expect("the text is laid out")
        .size
        .width
}

#[test]
fn an_fr_track_has_a_width() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let (label, field) = (alone(LABEL), alone(FIELD));
        assert!(
            label > 0.0 && field > label,
            "control: the texts measure alone ({label}, {field})"
        );
        let mut out = Vec::new();

        // Control: stretched to a definite 400 px box.
        let h = mount(|| Box::new(column().width(400.0).child(grid())));
        let cells = rects_of(&h, "Text");
        let want = 400.0 - cells[0].size.width - GAP;
        assert!(
            (cells[1].size.width - want).abs() <= 1.0,
            "control: a stretched grid gives its Fr column the rest of the box ({} for {want})",
            cells[1].size.width
        );

        // A hugging parent: the grid sizes itself.
        let h = mount(|| Box::new(row().child(column().child(grid()))));
        let g = rects_of(&h, "Grid")[0];
        let cells = rects_of(&h, "Text");
        if cells[1].size.width + 0.5 < field {
            out.push(format!(
                "hugging parent: the Fr cell is {} wide, its content is {field} alone",
                cells[1].size.width
            ));
        }
        if g.size.width + 0.5 < label + GAP + field {
            out.push(format!(
                "hugging parent: the grid is {} wide, its columns' max-content is {}",
                g.size.width,
                label + GAP + field
            ));
        }
        let centre = openapp_geo::space::Point::new(
            cells[1].origin.x + cells[1].size.width / 2.0,
            cells[1].origin.y + cells[1].size.height / 2.0,
        );
        let hit = h
            .hit_chain(centre)
            .into_iter()
            .any(|e| e.type_name.ends_with("Text") && e.bounds.origin.x > cells[0].origin.x + 1.0);
        if !hit {
            out.push(format!(
                "hugging parent: a point on the field ({centre:?}) does not hit it"
            ));
        }
        assert!(
            out.is_empty(),
            "an Fr grid track has no width:\n  {}",
            out.join("\n  ")
        );
    });
}
