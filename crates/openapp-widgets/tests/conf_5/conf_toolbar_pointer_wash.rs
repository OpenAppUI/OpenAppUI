//! ===========================================================================
//! **A toolbar washes only what is under the pointer** (family 4, C8).
//! ===========================================================================
//!
//! A toolbar is a BAR, not a control: its buttons take their own pointer
//! states, and the one surface it paints itself that reacts to the pointer is
//! the overflow pill. The P4.22 bar washed its WHOLE band whenever the node's
//! hover bit was set — hovering the pill, or the bare band between two
//! buttons, tinted the entire bar.
//!
//! Real runtime, real input: an overflowing toolbar fills the window.
//! * pointer on the PILL → the frame changes, and every changed pixel lies
//!   inside the pill (found from the resting pixels, not from placement
//!   constants);
//! * pointer on the BARE band (a point inside the bar that no child button
//!   covers, from the AX tree, where the bar itself holds the HOVER bit — so
//!   the leg cannot pass vacuously) → the frame is byte-identical to rest.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::WidgetId;
use openapp_geo::{Point, Size};
// Pixel probes below use identity root fixtures: no ancestor scroll or transform.
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{pseudo, WidgetApp};
use openapp_widgets::{button, toolbar, ButtonVariant};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 80.0,
};

fn mount(theme: Theme) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            toolbar()
                .child(button("New").variant(ButtonVariant::Toolbar))
                .child(button("Open").variant(ButtonVariant::Toolbar))
                .child(button("Save").variant(ButtonVariant::Toolbar))
                .separator()
                .child(button("Cut").variant(ButtonVariant::Toolbar))
                .child(button("Copy").variant(ButtonVariant::Toolbar))
                .child(button("Paste").variant(ButtonVariant::Toolbar))
                .child(button("Find").variant(ButtonVariant::Toolbar)),
        )
    })
    .theme(Signal::new(theme));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

/// The toolbar's node and box, from the arena (its type name).
fn toolbar_node(
    h: &HeadlessHarness<WidgetApp>,
) -> (
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<_, _> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    rt.descendants(rt.root().expect("root"))
        .into_iter()
        .chain(rt.root())
        .find(|id| {
            arena.get(*id).is_some_and(|w| {
                let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
                short.split('<').next() == Some("Toolbar")
            })
        })
        .and_then(|id| bounds.get(&id).map(|b| (id, *b)))
        .expect("Toolbar laid out")
}

/// Whether the bar node itself holds the HOVER bit right now.
fn bar_hovered(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.arena().pseudo_state_bits(id) & pseudo::HOVER != 0
}

/// A frame in LOGICAL pixels (one sample per logical pixel centre).
struct Frame {
    scale: f32,
    width: u32,
    rgba: Vec<u8>,
}

impl Frame {
    fn grab(h: &mut HeadlessHarness<WidgetApp>) -> Self {
        let (w, _) = h.physical_size();
        Self {
            scale: w as f32 / WIN.width,
            width: w,
            rgba: h.framebuffer_rgba(),
        }
    }

    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let (px, py) = (
            ((x as f32 + 0.5) * self.scale) as u32,
            ((y as f32 + 0.5) * self.scale) as u32,
        );
        let o = (py * self.width + px) as usize * 4;
        [
            self.rgba[o],
            self.rgba[o + 1],
            self.rgba[o + 2],
            self.rgba[o + 3],
        ]
    }
}

/// The overflow pill, from the RESTING pixels: on the bar's centre row, the
/// run of non-fill pixels that ends at the trailing-most one; its vertical
/// extent is the run through that run's centre column.
fn pill_from_pixels(rest: &Frame, bar: Rect, fill: [u8; 4]) -> Rect {
    let cy = (bar.origin.y + bar.size.height / 2.0) as u32;
    let (left, right) = (bar.origin.x as u32, (bar.origin.x + bar.size.width) as u32);
    let x1 = (left..right)
        .rev()
        .find(|x| rest.at(*x, cy) != fill)
        .expect("the overflowing toolbar shows no overflow pill");
    let x0 = (left..=x1)
        .rev()
        .take_while(|x| rest.at(*x, cy) != fill)
        .last()
        .unwrap_or(x1);
    let cx = (x0 + x1) / 2;
    // The pill's own top and bottom rows at its centre column (a dot or a
    // glyph is inside it, not above or below).
    let (top, bottom) = (
        bar.origin.y as u32,
        (bar.origin.y + bar.size.height) as u32 - 2,
    );
    let y1 = (cy..bottom)
        .take_while(|y| rest.at(cx, *y) != fill)
        .last()
        .unwrap_or(cy);
    let y0 = (top..=cy)
        .rev()
        .take_while(|y| rest.at(cx, *y) != fill)
        .last()
        .unwrap_or(cy);
    openapp_geo::space::Rect::new(
        x0 as f32,
        y0 as f32,
        (x1 - x0 + 1) as f32,
        (y1 - y0 + 1) as f32,
    )
}

/// Logical pixels whose value differs between two frames, inside `area`.
fn changed(a: &Frame, b: &Frame, area: Rect) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in area.origin.y as u32..(area.origin.y + area.size.height) as u32 {
        for x in area.origin.x as u32..(area.origin.x + area.size.width) as u32 {
            if a.at(x, y) != b.at(x, y) {
                out.push((x, y));
            }
        }
    }
    out
}

fn inside(r: Rect, (x, y): (u32, u32)) -> bool {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    x >= r.origin.x
        && y >= r.origin.y
        && x <= r.origin.x + r.size.width
        && y <= r.origin.y + r.size.height
}

#[test]
fn a_toolbar_washes_only_the_overflow_pill_under_the_pointer() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            let fill = {
                let c = theme.background;
                [c.r(), c.g(), c.b(), 0xFF]
            };
            let mut h = mount(theme);
            let (bar_id, bar) = toolbar_node(&h);
            let whole = openapp_geo::space::Rect::new(0.0, 0.0, WIN.width, WIN.height);
            let rest = Frame::grab(&mut h);
            let pill = pill_from_pixels(&rest, bar, fill);
            let centre_y = pill.origin.y + pill.size.height / 2.0;

            // Pointer on the pill.
            h.mouse_move(openapp_geo::space::Point::new(
                pill.origin.x + pill.size.width / 2.0,
                centre_y,
            ));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let on_pill = Frame::grab(&mut h);
            let moved = changed(&rest, &on_pill, whole);
            let outside = moved.iter().filter(|p| !inside(pill, **p)).count();
            if moved.is_empty() {
                out.push(format!(
                    "{mode}: a pointer on the overflow pill changes no pixel — the pill has no hover feedback"
                ));
            } else if outside > 0 {
                out.push(format!(
                    "{mode}: a pointer on the overflow pill changes {outside} px OUTSIDE the pill {pill:?} \
                     — the bar washes its whole band, not the pill"
                ));
            }

            // Pointer on the bare band: inside the bar, left of the pill, on no
            // child button (the AX tree's button boxes).
            let buttons: Vec<openapp_geo::Rect> = h
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.node.role == openapp_a11y::AxRole::Button)
                .filter_map(|hit| hit.bounds)
                .collect();
            let candidates: Vec<Point> = (bar.origin.x as u32..pill.origin.x as u32 - 2)
                .rev()
                .map(|x| openapp_geo::space::Point::new(x as f32 + 0.5, centre_y))
                .filter(|p| !buttons.iter().any(|b| b.contains(*p)))
                .collect();
            let mut bare = None;
            for p in candidates {
                h.mouse_move(p);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if bar_hovered(&h, bar_id) {
                    bare = Some(p);
                    break;
                }
            }
            let Some(bare) = bare else {
                out.push(format!(
                    "{mode}: no point of the bare band gives the bar itself the HOVER bit — \
                     the band leg cannot be measured"
                ));
                continue;
            };
            let on_band = Frame::grab(&mut h);
            let moved = changed(&rest, &on_band, whole);
            if !moved.is_empty() {
                out.push(format!(
                    "{mode}: a pointer on the bare band at {bare:?} changes {} px — a bar is not a control \
                     and paints no pointer wash of its own",
                    moved.len()
                ));
            }
        }
        out
    });
    assert!(
        findings.is_empty(),
        "the toolbar's pointer feedback is not scoped to what is under the pointer:\n  {}",
        findings.join("\n  ")
    );
}
