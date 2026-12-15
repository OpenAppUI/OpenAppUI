//! FRAMEDUMP harness (not an assertion test) — renders `reorderable_column`
//! v0.2 at three drag moments to PNGs for visual inspection: rest, mid-drag
//! (picked row lifted + gap open), post-drop settled. Run with:
//!   OPENAPP_DUMP_DIR=/some/dir cargo test -p openapp-widgets \
//!     --test framedump_reorderable_column_drag_anim -- --nocapture
//! (the PNGs land in `<dir>/reorder_framedump/`, the one dump policy).

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use openapp_widgets::Styled;
use std::path::PathBuf;
use std::time::Duration;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{container, reorderable_column};

use openapp_widgets_testkit::on_main;

const RH: f32 = 56.0;

fn out_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("reorder_framedump")
}

fn colors() -> Vec<Color> {
    vec![
        Color::from_rgba_u32(0xE1_4B_4B_FF), // red
        Color::from_rgba_u32(0xE0_8A_2E_FF), // orange
        Color::from_rgba_u32(0x3F_A9_5A_FF), // green
        Color::from_rgba_u32(0x3B_6F_C4_FF), // blue
        Color::from_rgba_u32(0x8A_53_C6_FF), // purple
    ]
}

fn origin(h: &HeadlessHarness<WidgetApp>) -> Point {
    let col = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .root()
        .expect("root");
    h.widget_bounds(col)
        .map(|b| b.origin)
        .unwrap_or(Point::new(0.0, 0.0))
}

// Not a `#[test]` gate in the usual sense — it always "passes"; its product is
// the three PNGs. Named `framedump_*` so it is easy to target.
#[test]
fn framedump_reorderable_column_drag_states() {
    let dir = out_dir();
    on_main(move || {
        let items = Signal::new((0..5).map(|i| format!("row-{i}")).collect::<Vec<_>>());
        // A light backdrop behind the rows so the lift shadow reads; the rows are
        // solid colour blocks (full width) at 56px each.
        let body = move || {
            let cols = colors();
            WidgetApp::root(
                container()
                    .background(Paint::Solid(Color::from_rgba_u32(0xF2_F2_F4_FF)))
                    .body(
                        reorderable_column(
                            items,
                            |s: &String| s.clone(),
                            move |s: &String| {
                                let idx: usize = s.trim_start_matches("row-").parse().unwrap_or(0);
                                container()
                                    .width(560.0)
                                    .background(Paint::Solid(cols[idx % cols.len()]))
                                    .corner_radius(10.0)
                            },
                        )
                        .row_height(RH),
                    ),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 640.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Column origin (the backdrop container fills the window; the column sits
        // inside it — walk to the column for its local origin).
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let root = rt.root().unwrap();
        let col = {
            // root(backdrop) -> child = column
            let mut kids: Vec<WidgetId> = Vec::new();
            if let Some(w) = rt.arena().get(root) {
                w.children(&mut kids);
            }
            kids.first().copied().unwrap_or(root)
        };
        let o = h
            .widget_bounds(col)
            .map(|b| b.origin)
            .unwrap_or_else(|| origin(&h));

        // (A) REST.
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(&mut h, "reorder_framedump/reorder_1_rest")
            .expect("scenario dump");

        // (B) MID-DRAG: pick up row 0 (red), drag down to row 3's band → red lifts
        // (shadow + on top) and rows 1..3 slide up to open the gap at index 3.
        let mid_x = 40.0;
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = o;
            let __w606_input_2 = mid_x;
            let __w606_input_3 = 0.5 * RH;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let o: Point = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(o.x + x, o.y + y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = o;
            let __w606_input_2 = mid_x;
            let __w606_input_3 = 3.5 * RH;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let o: Point = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(o.x + x, o.y + y),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.advance(Duration::from_millis(240));
        openapp_widgets_testkit::dump(
            &mut // settle the neighbor slides
        h,
            "reorder_framedump/reorder_2_mid_drag",
        )
        .expect("scenario dump");

        // (B2) OVERLAP: nudge the cursor OFF a band centre so the picked red row
        // straddles a neighbor — this is the frame that shows the lift shadow +
        // the z-elevation (red painting ON TOP of the row it overlaps).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = o;
            let __w606_input_2 = mid_x;
            let __w606_input_3 = 2.15 * RH;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let o: Point = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(o.x + x, o.y + y),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.advance(Duration::from_millis(240));
        openapp_widgets_testkit::dump(&mut h, "reorder_framedump/reorder_2b_overlap")
            .expect("scenario dump");

        // (C) SETTLED: release on row 3's band → reorder + settle glide completes.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = o;
            let __w606_input_2 = mid_x;
            let __w606_input_3 = 3.5 * RH;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let o: Point = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(o.x + x, o.y + y),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = o;
            let __w606_input_2 = mid_x;
            let __w606_input_3 = 3.5 * RH;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let o: Point = __w606_input_1;
            let x: f32 = __w606_input_2;
            let y: f32 = __w606_input_3;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(o.x + x, o.y + y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.advance(Duration::from_millis(1));
        h.advance(Duration::from_millis(300));
        openapp_widgets_testkit::dump(&mut h, "reorder_framedump/reorder_3_settled")
            .expect("scenario dump");

        eprintln!("FRAMEDUMP wrote PNGs to {}", dir.display());
    });
}
