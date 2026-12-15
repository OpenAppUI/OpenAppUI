//! **CLASS D / G120 — the popup-teardown damage seed covers the pixels the
//! panel INKED, not its geometric rect.**
//!
//! G99 (`seam_d_g99_*`) made every dismiss route seed the vacated region from
//! the ONE stack removal in [`openapp_widget::Runtime::dismiss_popup`]. The
//! interior came out clean; the panel's OUTSET did not. A popup panel's border
//! stroke and drop shadow ink OUTSIDE its committed bounds — that is the whole
//! reason [`openapp_widget::Widget::paint_overflow`] exists — and the seed read
//! that outset from the popup ENTRY's node.
//!
//! A MOUNTED [`openapp_widget::Popup`] is a TRANSPARENT wrapper that reports
//! [`Insets::ZERO`] on purpose: its content is a SEPARATE arena node, and while
//! the popup is up that node's OWN overflow inflates its OWN live damage
//! contribution. At TEARDOWN that mechanism is exactly what is gone — the
//! content node is torn down with the wrapper — so reading the wrapper seeded
//! the bare geometric rect. Damage rects are HALF-OPEN
//! ([`openapp_geo::Rect::contains`]), so the far border column and row fell
//! outside the repaint by one pixel and stayed on screen: measured downstream as
//! 219 px of border ink down one column and 239 px along one row, a clean ⌐
//! outline of a dismissed picker hanging in the workspace.
//!
//! # What these pin, and why this shape
//!
//! Each arm mounts a popup whose CONTENT declares a real outset ([`HALO`] px on
//! every edge — a 1 px stroke plus a blurred shadow, the menu/dialog panel
//! shape), dismisses it through one route, and asserts that the frame's
//! authoritative damage covers points in the HALO BAND: outside the committed
//! bounds, inside the declared outset — the pixels the panel actually inked.
//! The damage set is the runtime's own answer to "which pixels does this frame
//! repaint"; a band point outside every damage rect is a pixel the frame
//! provably does not repaint, i.e. ink left behind. (A true retained-surface
//! differential framedump is not expressible at this layer — the retained
//! surface lives on the platform present path, and this crate's tests paint
//! through a no-op painter — so the damage set is the strongest available
//! predicate, and it is the exact quantity the downstream measurement pinned.)
//!
//! Band-aid-immune:
//!
//! * the probe points are DERIVED at runtime from the committed bounds
//!   (`bounds_for_test_support`) and from the outset the content widget
//!   DECLARES — never literals, so re-sizing the fixture cannot green them and
//!   the invariant travels with `paint_overflow`;
//! * an [`interior_control`] arm re-pins the G99 interior on the same fixture,
//!   so a "fix" that inflated by a constant while losing the interior turns
//!   RED;
//! * three routes (in-layout `popup_when` commit, Esc, programmatic), so a fix
//!   that special-cased one dismiss path leaves the others RED.
//!
//! RED on the pre-G120 base: the `popup_when` commit and Esc arms both fail
//! every band point, because the seed read `Insets::ZERO` off the transparent
//! wrapper. The programmatic arm was already GREEN there and is kept as a
//! non-regression pin — see the note above it for why that route escaped the
//! defect.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Insets, Point, Rect, Size, WidgetId};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{
    popup_when, PaintCtx, Popup, PopupAnchor, Renderable, Runtime, Widget, WidgetArena,
};

// ── worker pin (signals are thread-affine; Runtime is !Send) ───────────────

use openapp_test_worker::on_main;

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// The outset [`PopupCard`] DECLARES and INKS on every edge: a 1 px border
/// stroke plus a blurred shadow, the menu / dialog panel shape. Large enough
/// that a band point sits unambiguously outside the committed bounds and
/// unambiguously inside the halo.
const HALO: f32 = 4.0;

/// A 120×60 popup panel that paints a fill INSIDE its bounds and a border +
/// shadow reaching [`HALO`] px OUTSIDE them, declaring that reach through
/// `paint_overflow` exactly as the real menu / dialog panels do.
struct PopupCard;
impl Renderable for PopupCard {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The halo the outset declares: a blurred shadow spilling past every
        // edge, then the border stroke ON the edge (a centred stroke inks half
        // a pixel outside), then the panel fill.
        let halo = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(bounds.origin.x - HALO, bounds.origin.y - HALO),
            size: Size {
                width: bounds.size.width + 2.0 * HALO,
                height: bounds.size.height + 2.0 * HALO,
            },
        };
        ctx.painter
            .fill_rect(halo, &Paint::Solid(Color::from_rgba_u32(0x0000_0033)));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(0x2060_c0ff)));
        ctx.painter.stroke_rect(
            bounds,
            &Paint::Solid(Color::from_rgba_u32(0xcbd1_d8ff)),
            &Stroke::default(),
        );
    }
}
impl Widget for PopupCard {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 60.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PopupCard"
    }
    fn paint_overflow(&self) -> Insets {
        Insets::uniform(HALO)
    }
}

/// Full-window paint-free structural root that adopts inline children (the
/// `popup_when` hosts) into the arena.
struct WindowRoot {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for WindowRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WindowRoot {
    // Heat 3 / U5-1 c — the zero door its b1-era default `layout` answered.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WindowRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
}

use openapp_paint::test_support::mock::MockPainter;
fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0x9912_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// Popup fixtures use Window origins with identity mapping; retain an independent committed-point oracle.
fn covered(rects: &[Rect], p: openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool {
    rects.iter().any(|r| {
        p.x >= r.origin.x
            && p.x < r.origin.x + r.size.width
            && p.y >= r.origin.y
            && p.y < r.origin.y + r.size.height
    })
}

fn center(
    b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    openapp_geo::space::Point::new(
        b.origin.x + b.size.width / 2.0,
        b.origin.y + b.size.height / 2.0,
    )
}

/// The eight probe points in the HALO BAND: outside the committed bounds
/// (which the G99 seed already covered), inside the declared outset — the
/// pixels the panel's border + shadow actually ink.
///
/// Each point sits `HALO / 2` past an edge, so it is strictly outside `bounds`
/// and strictly inside `bounds` inflated by `HALO`. That matters because damage
/// rects are HALF-OPEN: a probe ON the far edge would be reported uncovered
/// even by a correctly inflated rect, and would pin the rounding rather than the
/// invariant.
fn halo_band_points(
    b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<(
    &'static str,
    openapp_geo::space::Point<openapp_geo::space::Committed>,
)> {
    let out = HALO / 2.0;
    let (l, r) = (b.origin.x, b.origin.x + b.size.width);
    let (t, bot) = (b.origin.y, b.origin.y + b.size.height);
    let (cx, cy) = (center(b).x, center(b).y);
    vec![
        ("left band", openapp_geo::space::Point::new(l - out, cy)),
        ("right band", openapp_geo::space::Point::new(r + out, cy)),
        ("top band", openapp_geo::space::Point::new(cx, t - out)),
        ("bottom band", openapp_geo::space::Point::new(cx, bot + out)),
        (
            "top-left corner",
            openapp_geo::space::Point::new(l - out, t - out),
        ),
        (
            "top-right corner",
            openapp_geo::space::Point::new(r + out, t - out),
        ),
        (
            "bottom-left corner",
            openapp_geo::space::Point::new(l - out, bot + out),
        ),
        (
            "bottom-right corner",
            openapp_geo::space::Point::new(r + out, bot + out),
        ),
    ]
}

fn assert_halo_damaged(
    route: &str,
    damage: &[Rect],
    b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    for (edge, p) in halo_band_points(b) {
        assert!(
            covered(damage, p),
            "CLASS D / G120 ({route}): the dismissed popup's {edge} halo point \
             {p:?} — outside its committed bounds {b:?}, inside the {HALO} px \
             outset its content DECLARES via paint_overflow — is not covered by \
             this frame's damage ({damage:?}). The frame does not repaint there, \
             so the panel's border stroke / shadow stays on screen as a stale \
             outline. The teardown seed in Runtime::dismiss_popup must inflate \
             the vacated rect by the reach of the popup's PAINTED SUBTREE, not \
             by the transparent Popup wrapper's own (always-ZERO) overflow."
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════
// Route 1 — the in-layout `popup_when` commit dismiss (true → false).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn popup_when_commit_dismiss_damages_the_panels_paint_outset() {
    on_main(|| {
        let open = Signal::new(false);
        let mut runtime = fresh_runtime();
        let root = WindowRoot {
            inline: Some(vec![Box::new(
                popup_when(open.clone(), || PopupCard)
                    .anchor(PopupAnchor::at_point(Point::new(80.0, 80.0))),
            )]),
            ids: Vec::new(),
        };
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        open.set(true);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(runtime.popup_stack_depth(), 1, "the card mounted");
        let w = runtime.mounted_popup_ids()[0];
        let b = runtime
            .bounds_for_test_support()
            .get(w)
            .expect("committed popup bounds");
        // The fixture must leave room for the halo inside the window, or an
        // off-window band point would be uncoverable for reasons unrelated to
        // the seed.
        assert!(
            b.origin.x > HALO
                && b.origin.y > HALO
                && b.origin.x + b.size.width + HALO < SIZE.width
                && b.origin.y + b.size.height + HALO < SIZE.height,
            "test setup: the card {b:?} plus its {HALO} px halo must fit inside {SIZE:?}"
        );

        runtime.tick(&[], SIZE, &mut MockPainter::default());
        open.set(false);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(runtime.popup_stack_depth(), 0, "the card dismissed");

        let damage = runtime.last_damage_rects_for_test();
        assert_halo_damaged("popup_when commit", &damage, b);
    });
}

/// G99 INTERIOR CONTROL on the same fixture. A "fix" that grew the seed outward
/// while losing the interior — or that replaced the seed with a halo-only band —
/// turns this RED, so the G120 arms above cannot be greened by a band-aid that
/// regresses G99.
#[test]
fn interior_control_popup_when_commit_still_damages_the_vacated_interior() {
    on_main(|| {
        let open = Signal::new(false);
        let mut runtime = fresh_runtime();
        let root = WindowRoot {
            inline: Some(vec![Box::new(
                popup_when(open.clone(), || PopupCard)
                    .anchor(PopupAnchor::at_point(Point::new(80.0, 80.0))),
            )]),
            ids: Vec::new(),
        };
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        open.set(true);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        let w = runtime.mounted_popup_ids()[0];
        let b = runtime
            .bounds_for_test_support()
            .get(w)
            .expect("committed popup bounds");

        runtime.tick(&[], SIZE, &mut MockPainter::default());
        open.set(false);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        let damage = runtime.last_damage_rects_for_test();
        for p in [
            center(b),
            openapp_geo::space::Point::new(b.origin.x + 1.0, b.origin.y + 1.0),
            openapp_geo::space::Point::new(
                b.origin.x + b.size.width - 1.0,
                b.origin.y + b.size.height - 1.0,
            ),
        ] {
            assert!(
                covered(&damage, p),
                "CLASS D / G99 CONTROL: the vacated INTERIOR point {p:?} inside \
                 former bounds {b:?} must stay covered by the dismiss frame's \
                 damage ({damage:?}). The G120 outset fix must ADD the halo, not \
                 move the seed off the interior."
            );
        }
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Route 2 — Esc, dispatched INSIDE the tick (the frame that re-snapshots
// `bounds_prev`, the G99 timing).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn escape_dismiss_damages_the_panels_paint_outset() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(WindowRoot {
            inline: None,
            ids: Vec::new(),
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        let id = runtime.push_popup(
            Popup::new(PopupCard)
                .anchor(PopupAnchor::at_point(openapp_geo::space::Point::new(
                    80.0, 80.0,
                )))
                .dismiss_on_escape(true),
            openapp_widget::OverlayOrigin::Window,
        );
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        let b = runtime
            .bounds_for_test_support()
            .get(id.widget_id())
            .expect("committed popup bounds");

        runtime.tick(
            &[openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()],
            SIZE,
            &mut MockPainter::default(),
        );
        assert_eq!(runtime.popup_stack_depth(), 0, "Escape dismissed the card");

        let damage = runtime.last_damage_rects_for_test();
        assert_halo_damaged("Escape", &damage, b);
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Route 3 — the programmatic by-id teardown.
//
// HONEST STATUS: this arm was GREEN on the pre-G120 base, unlike the two
// above. The dismiss lands OUTSIDE a tick, so on the next frame the torn-down
// content node is still reachable through the removed-widget `bounds_prev`
// liveness path in `compute_damage_set` — which reads the CONTENT node's own
// `paint_overflow` and therefore already inflated the halo. That is exactly why
// the downstream symptom only ever showed on the reconcile / in-tick routes.
// It is kept as a NON-REGRESSION pin for the route that worked: a G120 fix that
// re-routed teardown damage through the seed alone must not lose the halo here.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn programmatic_dismiss_damages_the_panels_paint_outset() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(WindowRoot {
            inline: None,
            ids: Vec::new(),
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        let id = runtime.push_popup(
            Popup::new(PopupCard).anchor(PopupAnchor::at_point(openapp_geo::space::Point::new(
                80.0, 80.0,
            ))),
            openapp_widget::OverlayOrigin::Window,
        );
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        let b = runtime
            .bounds_for_test_support()
            .get(id.widget_id())
            .expect("committed popup bounds");

        assert!(
            runtime.dismiss_popup(id, openapp_widget::PopupDismissReason::Programmatic),
            "the programmatic by-id teardown removed the entry"
        );
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(runtime.popup_stack_depth(), 0, "the card dismissed");

        let damage = runtime.last_damage_rects_for_test();
        assert_halo_damaged("programmatic", &damage, b);
    });
}
