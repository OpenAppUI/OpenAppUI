//! **STICKY-ON-SCROLL (v1) behavioral witnesses — a widget declaring
//! `Widget::sticky_edge() == Some(StickyEdge::Top)` inside a scroll viewport
//! scrolls with content until its top reaches the viewport top, then PINS
//! there (constrained to its parent's bounds) while content scrolls under.**
//!
//! # House RED-witness idiom (AP#15)
//!
//! Authored RED-FIRST against the inert `sticky_edge()` hook (trait method +
//! `StickyEdge` enum present; runtime mechanism absent). The pin/z-order/
//! clamp/hit-test/nearest-viewport arms FAIL until `paint_subtree` defers +
//! pins sticky subtrees and `hit_test.rs` mirrors the `−pin_y` point map.
//! The unpinned-byte-identical and no-viewport-no-op arms are anti-drift
//! fences (green before AND after — they pin the mechanism's no-op edges).
//!
//! # Fixtures (stub widgets, no ScrollArea — that is card 2)
//!
//! `Placer` mirrors the proven `ScrollViewport`/`Root` structural-placement
//! stubs from `damage_scroll_offset_partial_repaint_matches_full_repaint_
//! inprocess.rs`: committed child bounds ACCUMULATE parent-relative rects,
//! and a `Some(offset)` from the first-class `scroll_offset()` reader makes
//! it a scroll viewport (content committed OFFSET-FREE, painted under
//! `translate(−off)` — the `shadow.rs::absolute_rects` contract). `Leaf`
//! paints a solid color and opts into stickiness via a flag.
//!
//! # Shared geometry (window 400×200)
//!
//! Root(0,0,400×200) → viewport rel(20,20) 160×80 (window band y 20..100)
//! → content rel(0,0) 160×200 (window y 20..220, offset-free) →
//!   A rel(0,0)  160×40  (window y  20..60)
//!   S rel(0,40) 160×30  (window y  60..90)  ← sticky
//!   B rel(0,70) 160×130 (window y  90..220)
//!
//! At `off.y = 60`: `pin_y = 60 − (60−20) = 20` → S inks at screen y 20..50
//! (pinned at the viewport top) while B inks at 30..100 — the 30..50 band is
//! the S-over-B overlap the z-order + hit-test arms probe.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::{App, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    EventCtx, LayoutStyle, PaintCtx, Renderable, Runtime, StickyEdge, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetApp, WidgetArena,
};

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A leaf that paints a solid color across its bounds; sticky by flag.
struct Leaf {
    color: Color,
    size: Size,
    sticky: bool,
}
impl Leaf {
    fn new(color: Color, w: f32, h: f32, sticky: bool) -> Self {
        Self {
            color,
            size: Size {
                width: w,
                height: h,
            },
            sticky,
        }
    }
}
impl Renderable for Leaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().sticky({
            let input_sticky = self.sticky;
            openapp_widget::MappingValue::computed(move |_bounds| {
                input_sticky.then_some(StickyEdge::Top)
            })
        })
    }
}

/// Structural container placing children at explicit PARENT-RELATIVE rects
/// (placement rects accumulate from the root — the `absolute_rects`
/// anchoring). `scroll: Some(off)` makes it a scroll viewport whose content
/// is committed offset-free and painted under `translate(−off)`.
struct Placer {
    sizing: LayoutStyle,
    scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
    child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Placer {
    fn new(
        w: f32,
        h: f32,
        scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
        children: Vec<(
            openapp_geo::space::Rect<openapp_geo::space::Local>,
            Box<dyn Widget>,
        )>,
    ) -> Self {
        let (child_rects, inline) = children.into_iter().unzip();
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(w))
                .with_height(Dimension::Px(h)),
            scroll,
            child_rects,
            inline,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Placer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Placer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Placer"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(offset) = self.scroll {
            declare_scroll::<Self>(mount, offset);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.child_rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

// ── Geometry + colors ─────────────────────────────────────────────────

const WINDOW: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

fn rel(x: f32, y: f32, w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

const A_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF); // green
const S_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // blue (sticky)
const B_COLOR: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // red
const C_COLOR: Color = Color::rgba(0xE0, 0xC0, 0x10, 0xFF); // yellow
const E_COLOR: Color = Color::rgba(0xE0, 0x60, 0xC0, 0xFF); // magenta

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

fn rgb(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), 0xFF]
}

fn first_diff(a: &[u8], b: &[u8]) -> Option<(usize, [u8; 4], [u8; 4])> {
    debug_assert_eq!(a.len(), b.len());
    for i in 0..a.len() {
        if a[i] != b[i] {
            let s = (i / 4) * 4;
            return Some((
                i,
                [a[s], a[s + 1], a[s + 2], a[s + 3]],
                [b[s], b[s + 1], b[s + 2], b[s + 3]],
            ));
        }
    }
    None
}

/// Read back a full RGBA snapshot from the painter (consumes it).
fn snapshot_final(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed");
    rgba
}

/// One engaged all-dirty frame of `root` on a fresh runtime + raster
/// surface; returns the framebuffer.
fn render(root: Placer) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        runtime.layout(WINDOW);
        runtime.paint(&mut painter);
        snapshot_final(painter)
    })
}

/// The shared A/S/B tree: viewport (160×80 at (20,20)) over a 160×200
/// content column. `off` = the viewport's fixed scroll offset; `sticky`
/// toggles S's `sticky_edge()` (the control arm).
fn build_asb_tree(
    off: openapp_geo::space::Point<openapp_geo::space::Content>,
    sticky: bool,
) -> Placer {
    let content = Placer::new(
        160.0,
        200.0,
        None,
        vec![
            (
                rel(0.0, 0.0, 160.0, 40.0),
                Box::new(Leaf::new(A_COLOR, 160.0, 40.0, false)) as Box<dyn Widget>,
            ),
            (
                rel(0.0, 40.0, 160.0, 30.0),
                Box::new(Leaf::new(S_COLOR, 160.0, 30.0, sticky)),
            ),
            (
                rel(0.0, 70.0, 160.0, 130.0),
                Box::new(Leaf::new(B_COLOR, 160.0, 130.0, false)),
            ),
        ],
    );
    let viewport = Placer::new(
        160.0,
        80.0,
        Some(off),
        vec![(
            rel(0.0, 0.0, 160.0, 200.0),
            Box::new(content) as Box<dyn Widget>,
        )],
    );
    Placer::new(
        WINDOW.width,
        WINDOW.height,
        None,
        vec![(
            rel(20.0, 20.0, 160.0, 80.0),
            Box::new(viewport) as Box<dyn Widget>,
        )],
    )
}

// ── Arm 1 + 2: pin-paint + z-order ────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=sticky-top-pins-at-viewport-top-and-paints-over-scrolled-content
/// Scrolled past the sticky child (`off.y = 60` > S's content offset 40):
/// S must paint PINNED at the viewport top (screen y 20..50) and ABOVE the
/// content (B) that scrolled under it, while content below the pinned band
/// still scrolls normally.
#[test]
fn sticky_pinned_paints_at_viewport_top_and_over_scrolled_content() {
    on_main(|| {
        let off = openapp_geo::space::Point::new(0.0, 60.0);
        let f = render(build_asb_tree(off, true));

        // Non-vacuity via the no-sticky CONTROL: without the sticky
        // declaration the overlap band (screen y 30..50) shows B — proving B
        // genuinely inks there and the z-order assert below has teeth.
        let control = render(build_asb_tree(off, false));
        let ctrl_overlap = px(&control, 100, 45);
        assert!(
            rgb_within(ctrl_overlap, rgb(B_COLOR), 3),
            "CONTROL non-vacuity: without sticky, the overlap band (100,45) must show B \
             (content scrolled up); got {ctrl_overlap:?} (B={:?})",
            rgb(B_COLOR)
        );

        // THE PIN: the band at the viewport top shows S. At HEAD S's
        // unpinned ink (committed y 60..90 − off 60 = 0..30, clipped to the
        // viewport top 20) covers only 20..30, so (100,45) shows B → RED.
        let pinned = px(&f, 100, 45);
        assert!(
            rgb_within(pinned, rgb(S_COLOR), 3),
            "STICKY PIN (the bug): with off.y=60 the sticky child S (content offset 40, h 30) \
             must pin at the viewport top and ink screen y 20..50 — probe (100,45) must show S. \
             Got {pinned:?} (S={:?}, B={:?}). paint_subtree must DEFER the sticky subtree and \
             repaint it under translate(0, pin_y) inside the viewport scope.",
            rgb(S_COLOR),
            rgb(B_COLOR)
        );
        let leading = px(&f, 100, 25);
        assert!(
            rgb_within(leading, rgb(S_COLOR), 3),
            "STICKY PIN: the leading pinned band (100,25) must show S; got {leading:?}"
        );

        // Content BELOW the pinned band scrolls normally (B at screen 50..100).
        let below = px(&f, 100, 55);
        assert!(
            rgb_within(below, rgb(B_COLOR), 3),
            "SCROLL-UNDER: content below the pinned band (100,55) must show B (scrolling \
             normally under the pin); got {below:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=anti-drift-fence; mechanism=sticky-unpinned-is-byte-identical-to-in-flow-paint
/// Before the scroll reaches the sticky child (`off = 0` → `pin_y = 0`) the
/// sticky declaration must be paint-INVISIBLE: the framebuffer is
/// byte-identical to a no-sticky control of the same tree.
#[test]
fn sticky_unpinned_paint_matches_no_sticky_control_byte_identical() {
    on_main(|| {
        let off = openapp_geo::space::Point::new(0.0, 0.0);
        let f_sticky = render(build_asb_tree(off, true));
        let f_control = render(build_asb_tree(off, false));

        // Non-vacuity: S is visible in-flow (committed y 60..90, inside the
        // viewport band 20..100).
        let s_inflow = px(&f_control, 100, 75);
        assert!(
            rgb_within(s_inflow, rgb(S_COLOR), 3),
            "non-vacuity: unscrolled S must be visible in-flow at (100,75); got {s_inflow:?}"
        );

        if let Some((byte_idx, sticky_px, control_px)) = first_diff(&f_sticky, &f_control) {
            let pixel_idx = byte_idx / 4;
            let x = pixel_idx % (W as usize);
            let y = pixel_idx / (W as usize);
            panic!(
                "UNPINNED NO-OP VIOLATED: with off=0 (pin_y=0) the sticky tree must render \
                 byte-identically to the no-sticky control — first diff at pixel ({x},{y}): \
                 sticky={sticky_px:?} control={control_px:?}"
            );
        }
    });
}

// ── Arm 3: parent clamp / push-out ────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=sticky-pin-clamps-to-parent-bottom-push-out
/// A sticky child inside a SHORT parent section: the pin stops at
/// `parent.bottom − height` — the arriving next section pushes the pinned
/// widget out through the viewport top instead of it pinning forever.
///
/// Tree: viewport(20,20,160×80, off.y=90) → content(160×200) →
///   Section rel(0,40) 160×60 (window y 60..120) → S rel(0,0) 160×30
///   C rel(0,100) 160×100 (window y 120..220)
/// Unclamped pin would be `90−40 = 50` (S fully pinned at screen 20..50);
/// the parent clamp caps it at `120−30−60 = 30` → S inks 0..30, visible
/// remainder (after the viewport clip) screen 20..30, and C occupies 30..130.
#[test]
fn sticky_pin_clamps_to_parent_bottom_push_out() {
    on_main(|| {
        let section = Placer::new(
            160.0,
            60.0,
            None,
            vec![(
                rel(0.0, 0.0, 160.0, 30.0),
                Box::new(Leaf::new(S_COLOR, 160.0, 30.0, true)) as Box<dyn Widget>,
            )],
        );
        let content = Placer::new(
            160.0,
            200.0,
            None,
            vec![
                (
                    rel(0.0, 40.0, 160.0, 60.0),
                    Box::new(section) as Box<dyn Widget>,
                ),
                (
                    rel(0.0, 100.0, 160.0, 100.0),
                    Box::new(Leaf::new(C_COLOR, 160.0, 100.0, false)),
                ),
            ],
        );
        let viewport = Placer::new(
            160.0,
            80.0,
            Some(openapp_geo::space::Point::new(0.0, 90.0)),
            vec![(
                rel(0.0, 0.0, 160.0, 200.0),
                Box::new(content) as Box<dyn Widget>,
            )],
        );
        let root = Placer::new(
            WINDOW.width,
            WINDOW.height,
            None,
            vec![(
                rel(20.0, 20.0, 160.0, 80.0),
                Box::new(viewport) as Box<dyn Widget>,
            )],
        );
        let f = render(root);

        // The push-out remainder: S's clamped ink (0..30, clipped to the
        // viewport top 20) is visible at 20..30. At HEAD S's unpinned ink
        // (60−90 = −30..0) is fully clipped out → clear color → RED.
        let remainder = px(&f, 100, 25);
        assert!(
            rgb_within(remainder, rgb(S_COLOR), 3),
            "PUSH-OUT REMAINDER: the clamped pin (parent.bottom − h) must leave S's tail \
             visible at (100,25); got {remainder:?} (S={:?})",
            rgb(S_COLOR)
        );

        // THE CLAMP TEETH: an UNCLAMPED pin (50) would ink S at 20..50 and
        // (100,35)/(100,45) would show S. The containing-block clamp (30)
        // pushes S out with its section, so C (ink 30..130) shows instead.
        for probe_y in [35u32, 45u32] {
            let below = px(&f, 100, probe_y);
            assert!(
                rgb_within(below, rgb(C_COLOR), 3),
                "PARENT CLAMP: at (100,{probe_y}) the NEXT section's content C must show — an \
                 unclamped pin would leave S pinned there. Got {below:?} (C={:?}, S={:?})",
                rgb(C_COLOR),
                rgb(S_COLOR)
            );
        }
    });
}

// ── Arm 4: hit-test lockstep (production dispatch path) ──────────────

/// Interactive recorder leaf — logs its name on MouseDown; captures its
/// canonical WidgetId at insert time (the `widget_id_sink` idiom from
/// `seam_input_scroll_then_click_resolves_to_visible_child.rs`).
struct Recorder {
    name: &'static str,
    size: Size,
    sticky: bool,
    id: openapp_widget::IdPublication,
    click_log: Rc<RefCell<Vec<&'static str>>>,
}
impl Renderable for Recorder {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Recorder {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            self.click_log.borrow_mut().push(self.name);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "Recorder"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().sticky({
            let input_sticky = self.sticky;
            openapp_widget::MappingValue::computed(move |_bounds| {
                input_sticky.then_some(StickyEdge::Top)
            })
        })
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }
}

use openapp_paint::test_support::mock::MockPainter;
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=sticky-hit-test-maps-minus-pin-and-wins-over-occluded-content
/// Hit-test lockstep with arm 1's geometry, through the REAL dispatch path
/// (`WidgetApp::on_event`): a click at the PINNED position resolves to the
/// sticky subtree (not the content occluded under it); a click below the
/// pinned band resolves to the content.
#[test]
fn sticky_click_resolves_pinned_subtree_and_content_below() {
    on_main(|| {
        let click_log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let s_id: openapp_widget::IdPublication = openapp_widget::IdPublication::new();
        let b_id: openapp_widget::IdPublication = openapp_widget::IdPublication::new();

        let s = Recorder {
            name: "S",
            size: Size {
                width: 160.0,
                height: 30.0,
            },
            sticky: true,
            id: s_id.clone(),
            click_log: Rc::clone(&click_log),
        };
        let b = Recorder {
            name: "B",
            size: Size {
                width: 160.0,
                height: 130.0,
            },
            sticky: false,
            id: b_id.clone(),
            click_log: Rc::clone(&click_log),
        };
        let content = Placer::new(
            160.0,
            200.0,
            None,
            vec![
                (
                    rel(0.0, 0.0, 160.0, 40.0),
                    Box::new(Leaf::new(A_COLOR, 160.0, 40.0, false)) as Box<dyn Widget>,
                ),
                (rel(0.0, 40.0, 160.0, 30.0), Box::new(s)),
                (rel(0.0, 70.0, 160.0, 130.0), Box::new(b)),
            ],
        );
        let off = openapp_geo::space::Point::new(0.0, 60.0);
        let viewport = Placer::new(
            160.0,
            80.0,
            Some(off),
            vec![(
                rel(0.0, 0.0, 160.0, 200.0),
                Box::new(content) as Box<dyn Widget>,
            )],
        );
        let root = || {
            WidgetApp::root(Placer::new(
                WINDOW.width,
                WINDOW.height,
                None,
                vec![(
                    rel(20.0, 20.0, 160.0, 80.0),
                    Box::new(viewport) as Box<dyn Widget>,
                )],
            ))
        };

        let mut app = WidgetApp::new_once(root);
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, WINDOW);

        // Committed OFFSET-FREE bounds (the rects the hit-test consults).
        let s_widget_id = s_id
            .read_only()
            .peek()
            .expect("S must have a WidgetId after insert");
        let b_widget_id = b_id
            .read_only()
            .peek()
            .expect("B must have a WidgetId after insert");
        let (s_rect, b_rect) = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let bounds = runtime.bounds_for_test_support();
            (
                bounds.get(s_widget_id).expect("S committed bounds"),
                bounds.get(b_widget_id).expect("B committed bounds"),
            )
        };
        assert_eq!(
            (s_rect.origin.y, s_rect.size.height),
            (60.0, 30.0),
            "GEOMETRY: S committed offset-free at window y 60..90; got {s_rect:?}"
        );
        assert_eq!(
            (b_rect.origin.y, b_rect.size.height),
            (90.0, 130.0),
            "GEOMETRY: B committed offset-free at window y 90..220; got {b_rect:?}"
        );

        // Pinned-band click: S pins at screen 20..50 (pin_y = 20); B's
        // painted band is 30..100. (100,45) is visually S-over-B.
        let pinned_click = openapp_geo::space::Point::new(100.0, 45.0);
        // VALIDITY: the AMBIGUITY that makes this a real lockstep test —
        // the offset-mapped point (click + off) falls inside B's committed
        // bounds, so a pin-blind hit-test resolves B.
        let off_mapped = openapp_geo::space::Point::new(pinned_click.x, pinned_click.y + off.y);
        assert!(
            b_rect.contains(off_mapped),
            "VALIDITY: the offset-mapped click {off_mapped:?} must fall inside B's committed \
             bounds {b_rect:?} — that ambiguity is what the −pin_y map must resolve"
        );

        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: pinned_click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let fired = click_log.borrow().clone();
        assert_eq!(
            fired,
            vec!["S"],
            "PINNED-BAND CLICK (the bug): a click at {pinned_click:?} — visually inside the \
             PINNED sticky band (screen 20..50) — must dispatch to S, the widget painted there. \
             Got {fired:?}: the hit-test maps the point by +off only and resolves B's \
             offset-free bounds; it must test the sticky subtree FIRST with the point mapped \
             by −pin_y (the inverse of paint's +pin_y translate)."
        );

        // Below the pinned band: content resolves normally (no over-capture:
        // the −pin_y map must NOT make S swallow clicks outside its pinned
        // band).
        click_log.borrow_mut().clear();
        let below_click = openapp_geo::space::Point::new(100.0, 60.0);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: below_click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let fired_below = click_log.borrow().clone();
        assert_eq!(
            fired_below,
            vec!["B"],
            "BELOW-PIN CLICK: a click at {below_click:?} (below the pinned band, inside B's \
             painted band 50..100) must dispatch to B; got {fired_below:?}"
        );
    });
}

// ── Arm 5: no-viewport no-op ──────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=anti-drift-fence; mechanism=sticky-without-viewport-ancestor-is-a-no-op
/// `sticky_edge() == Some` with NO scroll-viewport ancestor must paint
/// byte-identically to a plain widget (CSS sticky outside a scroll container
/// degrades to static) — and a click resolves to it at its in-flow position.
#[test]
fn sticky_without_viewport_is_a_no_op() {
    on_main(|| {
        let build = |sticky: bool| {
            let content = Placer::new(
                160.0,
                200.0,
                None,
                vec![
                    (
                        rel(0.0, 0.0, 160.0, 40.0),
                        Box::new(Leaf::new(A_COLOR, 160.0, 40.0, false)) as Box<dyn Widget>,
                    ),
                    (
                        rel(0.0, 40.0, 160.0, 30.0),
                        Box::new(Leaf::new(S_COLOR, 160.0, 30.0, sticky)),
                    ),
                    (
                        rel(0.0, 70.0, 160.0, 130.0),
                        Box::new(Leaf::new(B_COLOR, 160.0, 130.0, false)),
                    ),
                ],
            );
            Placer::new(
                WINDOW.width,
                WINDOW.height,
                None,
                // NO scroll viewport anywhere on the ancestor chain.
                vec![(
                    rel(20.0, 20.0, 160.0, 200.0),
                    Box::new(content) as Box<dyn Widget>,
                )],
            )
        };
        let f_sticky = render(build(true));
        let f_control = render(build(false));

        // Non-vacuity: S paints in-flow at window y 60..90.
        let s_inflow = px(&f_control, 100, 75);
        assert!(
            rgb_within(s_inflow, rgb(S_COLOR), 3),
            "non-vacuity: in-flow S must be visible at (100,75); got {s_inflow:?}"
        );

        if let Some((byte_idx, sticky_px, control_px)) = first_diff(&f_sticky, &f_control) {
            let pixel_idx = byte_idx / 4;
            let x = pixel_idx % (W as usize);
            let y = pixel_idx / (W as usize);
            panic!(
                "NO-VIEWPORT NO-OP VIOLATED: sticky_edge with no scroll-viewport ancestor must \
                 be paint-invisible — first diff at pixel ({x},{y}): sticky={sticky_px:?} \
                 control={control_px:?}"
            );
        }
    });
}

// ── Arm 6: nested viewports — binds to NEAREST only ───────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=sticky-binds-to-nearest-enclosing-viewport-own-offset
/// A sticky child under NESTED scroll viewports pins to the INNER
/// (nearest) viewport's screen top using the inner viewport's OWN offset —
/// not the outer's, and not the accumulated sum.
///
/// Outer viewport (window 20..140, off.y=10) → outer content (160×300) →
/// inner viewport rel(0,20) 160×60 (window 40..100; SCREEN 30..90 after the
/// outer −10) → inner content (160×150) →
///   D rel(0,0) 160×30, S rel(0,30) 160×20 (sticky), E rel(0,50) 160×100.
/// Inner off.y=50 → pin = 50 − (70−40) = 20 → S inks 70−10−50+20 = 30..50 =
/// the inner viewport's SCREEN top. Binding to the outer viewport (pin 0) or
/// using the accumulated offset (pin 30 → ink 40..60) both leave (100,35)
/// showing E.
#[test]
fn sticky_binds_to_nearest_viewport_only() {
    on_main(|| {
        let build = |sticky: bool| {
            let inner_content = Placer::new(
                160.0,
                150.0,
                None,
                vec![
                    (
                        rel(0.0, 0.0, 160.0, 30.0),
                        Box::new(Leaf::new(A_COLOR, 160.0, 30.0, false)) as Box<dyn Widget>,
                    ),
                    (
                        rel(0.0, 30.0, 160.0, 20.0),
                        Box::new(Leaf::new(S_COLOR, 160.0, 20.0, sticky)),
                    ),
                    (
                        rel(0.0, 50.0, 160.0, 100.0),
                        Box::new(Leaf::new(E_COLOR, 160.0, 100.0, false)),
                    ),
                ],
            );
            let inner_viewport = Placer::new(
                160.0,
                60.0,
                Some(openapp_geo::space::Point::new(0.0, 50.0)),
                vec![(
                    rel(0.0, 0.0, 160.0, 150.0),
                    Box::new(inner_content) as Box<dyn Widget>,
                )],
            );
            let outer_content = Placer::new(
                160.0,
                300.0,
                None,
                vec![(
                    rel(0.0, 20.0, 160.0, 60.0),
                    Box::new(inner_viewport) as Box<dyn Widget>,
                )],
            );
            let outer_viewport = Placer::new(
                160.0,
                120.0,
                Some(openapp_geo::space::Point::new(0.0, 10.0)),
                vec![(
                    rel(0.0, 0.0, 160.0, 300.0),
                    Box::new(outer_content) as Box<dyn Widget>,
                )],
            );
            Placer::new(
                WINDOW.width,
                WINDOW.height,
                None,
                vec![(
                    rel(20.0, 20.0, 160.0, 120.0),
                    Box::new(outer_viewport) as Box<dyn Widget>,
                )],
            )
        };
        let f = render(build(true));

        // Non-vacuity via the control: without sticky, (100,35) shows E
        // (inner content scrolled up under the inner viewport top).
        let control = render(build(false));
        let ctrl = px(&control, 100, 35);
        assert!(
            rgb_within(ctrl, rgb(E_COLOR), 3),
            "CONTROL non-vacuity: without sticky (100,35) must show E; got {ctrl:?}"
        );

        // THE NEAREST-VIEWPORT PIN: S pinned at the INNER viewport's screen
        // top (30..50). Wrong binding (outer viewport → pin 0 → ink 10..30,
        // clipped away; accumulated offset → pin 30 → ink 40..60) leaves
        // (100,35) showing E.
        let pinned = px(&f, 100, 35);
        assert!(
            rgb_within(pinned, rgb(S_COLOR), 3),
            "NEAREST-VIEWPORT BINDING: S must pin to the INNER viewport's screen top using the \
             inner viewport's OWN offset — probe (100,35) must show S (ink 30..50). Got \
             {pinned:?} (S={:?}, E={:?}).",
            rgb(S_COLOR),
            rgb(E_COLOR)
        );
        // And the pin uses the inner viewport's OWN offset, not the
        // accumulated 60: accumulated would shift S's ink to 40..60, leaving
        // (100,55) as S; correct binding leaves E there (E inks 30..130 under
        // S's 30..50 band).
        let below = px(&f, 100, 55);
        assert!(
            rgb_within(below, rgb(E_COLOR), 3),
            "OWN-OFFSET (not accumulated): below the pinned band (100,55) must show E; an \
             accumulated-offset pin (30) would park S there. Got {below:?}"
        );
    });
}

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
