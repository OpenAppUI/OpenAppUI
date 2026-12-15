//! ══════════════════════════════════════════════════════════════════════════
//! Card K4 — `RichDocArea` HONEST SIZING ship-gate (consumer gap G29 from the
//! CoWriter shadow app).
//!
//! The G29 report (filed against a main that PREDATES two landings) claimed the
//! document canvas: (1) "returns constraints.max, floods a Column, pushes the
//! footer off-screen", (2) "overflows any fixed-size box it is held in", (3)
//! "publishes AX bounds = the whole workspace", (4) "collapses to 0-area under a
//! hug ancestor", and (5) "displaces a fixed sibling pane in a flex row" — so the
//! consumer wrote six pin-slots + a clip + a `scroll_area` fuse to work around it.
//!
//! Two landings SINCE that report likely cure most of it, and this ship-gate is
//! the WITNESS that pins whichever arms are honest at HEAD:
//!   * the fill-leaf displacer land — `RichDocArea::taffy_style_contribution`
//!     is `IntrinsicFill` (grow 1 / shrink 1 / basis 0, ZERO min floor), so the
//!     canvas grows to fill but imposes no min-content floor that would displace
//!     fixed siblings; and
//!   * the P3 hug `measure_context` — the fill leaf feeds taffy a real preferred
//!     extent for HUG ancestors, so a bare `column()` wrapper is not 0-area.
//!
//! Every observable is a SOLVED absolute `Rect` pulled from the production
//! `App::widget_bounds` sidecar (the very sidecar paint / hit-test consume) — for
//! AX, the published bounds returned by `App::ax_hits` (the seam AT clients read)
//! — never a return value, trace, or source grep.
//!
//! Arms (each in BOTH continuous and paged mode where geometry differs — the P3
//! doctrine: a handle/sizing behavior must be identical in both, because the
//! taffy contribution + measure are presentation-independent):
//!   (a) G22 shape: `column[ rich_doc_area (fill), fixed footer ]` — the footer
//!       stays fully inside the window, the area takes the remainder.
//!   (b) held box: the area inside a fixed `width × height` container — the
//!       area's laid-out bounds == the held box (no overflow past it).
//!   (c) AX bounds: the widget's published accessibility bounds == its laid-out
//!       bounds == the held box (NOT the whole workspace).
//!   (d) hug ancestor: the area under a bare hug column renders a non-zero
//!       preferred extent (pins the `measure_context`).
//!   (e) flex row + fixed sibling pane: the pane keeps its width (no
//!       displacement — pins the `IntrinsicFill` contract).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//! ══════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::{Sizable, WidgetApp, WidgetArena};
use openapp_widgets::{column, container, rich_doc_area_shared, row};

/// A window comfortably larger than every declared box on both axes, so a
/// dropped extent (a box that reverts to viewport-fill, or a sibling shoved
/// past the edge) is unmistakable.
const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Floating-point tolerance (logical px). Fixtures are integral by
/// construction; every regression pinned here diverges by ≳ 40 px.
const EPS: f32 = 1.0;

const FOOTER_H: f32 = 44.0;
const FOOTER_W: f32 = 240.0;
const HELD_W: f32 = 320.0;
const HELD_H: f32 = 220.0;
const PANE_W: f32 = 180.0;
const PANE_H: f32 = 300.0;

// ── model + mount ───────────────────────────────────────────────────────────

/// A small multi-paragraph document — enough real content that a broken hug
/// measure (0-area) is distinguishable from an honest preferred extent.
fn doc() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(
        "The quick brown fox jumps over the lazy dog.",
        RichStyle::plain(),
    );
    m.push_paragraph("Sphinx of black quartz, judge my vow.", RichStyle::plain());
    m.push_paragraph(
        "Pack my box with five dozen liquor jugs.",
        RichStyle::plain(),
    );
    openapp_text::SharedRichDocModel::new(m)
}

/// Mount a root view built INSIDE the `WidgetApp` build session (phase7.3 makes
/// widget construction session-only), in a `WIN`-sized window; tick to a
/// laid-out + painted + AX-published steady state.
fn mount<W: openapp_widget::Widget + 'static>(
    build: impl FnOnce() -> W + 'static,
) -> HeadlessHarness<WidgetApp> {
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(build()));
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

// ── arena walk (find nodes by widget type name) ──────────────────────────────

fn preorder(arena: &WidgetArena, id: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(id);
    let mut kids: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(id) {
        w.children(&mut kids);
    }
    for k in kids {
        preorder(arena, k, out);
    }
}

/// The single reachable node whose `type_name()` ENDS WITH `suffix`. Panics
/// unless exactly one (a precondition failure — the rig, not the observable).
fn only_node<F: Fn(&str) -> bool>(h: &HeadlessHarness<WidgetApp>, pred: F, what: &str) -> WidgetId {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root set");
    let arena = rt.arena();
    let mut all = Vec::new();
    preorder(&arena, root, &mut all);
    let hits: Vec<WidgetId> = all
        .into_iter()
        .filter(|id| arena.get(*id).map(|w| pred(w.type_name())).unwrap_or(false))
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "sizing ship-gate rig: expected exactly one `{what}` node, found {n} (precondition failure)",
        n = hits.len(),
    );
    hits[0]
}

fn rda_id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    only_node(h, |t| t.ends_with("RichDocArea"), "RichDocArea")
}

fn testbox_id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    only_node(h, |t| t == "TestBox", "TestBox")
}

fn bounds(h: &HeadlessHarness<WidgetApp>, id: WidgetId, what: &str) -> Rect {
    h.widget_bounds(id).unwrap_or_else(|| {
        panic!(
            "sizing ship-gate: `{what}` (id {raw}) has no bounds after layout",
            raw = id.raw().get()
        )
    })
}

fn right(r: Rect) -> f32 {
    r.origin.x + r.size.width
}
fn bottom(r: Rect) -> f32 {
    r.origin.y + r.size.height
}

/// `inner` sits fully within `outer` (no overflow on any edge).
fn contained(inner: Rect, outer: Rect) -> bool {
    inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && right(inner) <= right(outer) + EPS
        && bottom(inner) <= bottom(outer) + EPS
}

// ─────────────────────────────────────────────────────────────────────────────
// (a) G22 shape — footer stays on-screen, the canvas takes the remainder.
// ─────────────────────────────────────────────────────────────────────────────

fn g22_shape(paged: bool) {
    let model = doc();
    let h = mount(move || {
        let area = rich_doc_area_shared(model).font_size(16.0).paged(paged);
        column()
            .align(AlignItems::Stretch)
            .child(area)
            .child(fixed_box(FOOTER_W, FOOTER_H))
    });

    let footer = bounds(&h, testbox_id(&h), "footer");
    let canvas = bounds(&h, rda_id(&h), "canvas");
    let win = Rect::new(0.0, 0.0, WIN.width, WIN.height);

    assert!(
        contained(footer, win),
        "G22 ({mode}): the fixed footer must sit fully inside the window, NOT be pushed \
         off-screen by a canvas that floods the column. footer={footer:?} win={win:?}",
        mode = mode(paged),
    );
    assert!(
        (footer.size.height - FOOTER_H).abs() <= EPS,
        "G22 ({mode}): the footer keeps its fixed height {FOOTER_H} (it is not squashed). footer={footer:?}",
        mode = mode(paged),
    );
    // The canvas takes the remaining height and sits ABOVE the footer.
    assert!(
        (canvas.size.height - (WIN.height - FOOTER_H)).abs() <= EPS,
        "G22 ({mode}): the canvas takes the column remainder (~{rem}), not the full window. canvas={canvas:?}",
        mode = mode(paged),
        rem = WIN.height - FOOTER_H,
    );
    assert!(
        bottom(canvas) <= footer.origin.y + EPS,
        "G22 ({mode}): the canvas sits above the footer. canvas={canvas:?} footer={footer:?}",
        mode = mode(paged),
    );
}

#[test]
fn g22_footer_stays_on_screen_continuous() {
    g22_shape(false);
}

#[test]
fn g22_footer_stays_on_screen_paged() {
    g22_shape(true);
}

// ─────────────────────────────────────────────────────────────────────────────
// (b) held box — the canvas fits its fixed container exactly, no overflow.
// ─────────────────────────────────────────────────────────────────────────────

fn held_box(paged: bool) {
    let model = doc();
    // A NON-root sized container (a Row child, align Start so the Row does not
    // stretch it) solves to its declared box (seam_p66 CSZ-1); the canvas inside
    // must not overflow it.
    let h = mount(move || {
        let area = rich_doc_area_shared(model).font_size(16.0).paged(paged);
        row()
            .align(AlignItems::Start)
            .child(container().width(HELD_W).height(HELD_H).body(area))
    });

    let held = bounds(
        &h,
        only_node(&h, |t| t.ends_with("Container"), "Container"),
        "held box",
    );
    let canvas = bounds(&h, rda_id(&h), "canvas");

    assert!(
        (held.size.width - HELD_W).abs() <= EPS && (held.size.height - HELD_H).abs() <= EPS,
        "held-box ({mode}) precondition: the container solved to its declared {HELD_W}×{HELD_H}. held={held:?}",
        mode = mode(paged),
    );
    assert!(
        contained(canvas, held),
        "held-box ({mode}): the canvas must NOT overflow the fixed container. canvas={canvas:?} held={held:?}",
        mode = mode(paged),
    );
    // A pure `IntrinsicFill` leaf fills the (padding-free) held box exactly.
    assert!(
        (canvas.size.width - HELD_W).abs() <= EPS && (canvas.size.height - HELD_H).abs() <= EPS,
        "held-box ({mode}): the canvas fills the held box exactly ({HELD_W}×{HELD_H}). canvas={canvas:?}",
        mode = mode(paged),
    );
}

#[test]
fn canvas_fits_held_box_continuous() {
    held_box(false);
}

#[test]
fn canvas_fits_held_box_paged() {
    held_box(true);
}

// ─────────────────────────────────────────────────────────────────────────────
// (c) AX bounds == laid-out bounds == held box (NOT the whole workspace).
// ─────────────────────────────────────────────────────────────────────────────

fn ax_bounds(paged: bool) {
    let model = doc();
    let h = mount(move || {
        let area = rich_doc_area_shared(model).font_size(16.0).paged(paged);
        row()
            .align(AlignItems::Start)
            .child(container().width(HELD_W).height(HELD_H).body(area))
    });

    let held = bounds(
        &h,
        only_node(&h, |t| t.ends_with("Container"), "Container"),
        "held box",
    );
    let hit = h
        .find(openapp_platform::query::Query::role(
            openapp_a11y::AxRole::MultilineTextField,
            None,
        ))
        .unique_ax()
        .expect("the canvas publishes a MultilineTextField AX node");
    let ax = hit
        .bounds
        .expect("the canvas AX node carries laid-out bounds");
    let laid = bounds(&h, hit.widget_id().expect("a real arena widget"), "canvas");

    assert!(
        (ax.origin.x - laid.origin.x).abs() <= EPS
            && (ax.origin.y - laid.origin.y).abs() <= EPS
            && (ax.size.width - laid.size.width).abs() <= EPS
            && (ax.size.height - laid.size.height).abs() <= EPS,
        "AX bounds ({mode}): the published accessibility bounds must equal the laid-out \
         bounds. ax={ax:?} laid={laid:?}",
        mode = mode(paged),
    );
    assert!(
        (ax.size.width - HELD_W).abs() <= EPS && (ax.size.height - HELD_H).abs() <= EPS,
        "AX bounds ({mode}): the published bounds equal the held box ({HELD_W}×{HELD_H}), NOT the \
         {ww}×{wh} workspace (the G29 'AX bounds = whole workspace' regression). ax={ax:?}",
        mode = mode(paged),
        ww = WIN.width,
        wh = WIN.height,
    );
    assert!(
        contained(ax, held),
        "AX bounds ({mode}): the published bounds sit within the held box. ax={ax:?} held={held:?}",
        mode = mode(paged),
    );
}

#[test]
fn ax_bounds_equal_laid_out_box_continuous() {
    ax_bounds(false);
}

#[test]
fn ax_bounds_equal_laid_out_box_paged() {
    ax_bounds(true);
}

// ─────────────────────────────────────────────────────────────────────────────
// (d) hug ancestor — a bare hug column renders a non-zero preferred extent.
// ─────────────────────────────────────────────────────────────────────────────

fn hug_ancestor(paged: bool) {
    let model = doc();
    // A Row (align Start on the cross axis) holding a bare hug column: the column
    // hugs the canvas on BOTH axes. A pure IntrinsicFill leaf with no
    // measure_context would collapse the column to 0-area; the P3 measure gives
    // it a real preferred extent.
    let h = mount(move || {
        let area = rich_doc_area_shared(model).font_size(16.0).paged(paged);
        row().align(AlignItems::Start).child(column().child(area))
    });

    let canvas = bounds(&h, rda_id(&h), "canvas");

    // Pre-fix (no measure_context) the hug chain collapses to 0-area. The P3
    // measure feeds ~4 line-boxes tall (16pt × 1.5 × 4 ≈ 96) and ~16 line-boxes
    // wide — well clear of zero on both axes.
    assert!(
        canvas.size.height > 24.0,
        "hug ({mode}): a bare hug column must render a non-zero-height canvas (the \
         measure_context preferred extent), not collapse to 0-area. canvas={canvas:?}",
        mode = mode(paged),
    );
    assert!(
        canvas.size.width > 24.0,
        "hug ({mode}): a bare hug column must render a non-zero-width canvas. canvas={canvas:?}",
        mode = mode(paged),
    );
}

#[test]
fn hug_column_renders_nonzero_canvas_continuous() {
    hug_ancestor(false);
}

#[test]
fn hug_column_renders_nonzero_canvas_paged() {
    hug_ancestor(true);
}

// ─────────────────────────────────────────────────────────────────────────────
// (e) flex row + fixed sibling pane — the pane keeps its width (no displacement).
// ─────────────────────────────────────────────────────────────────────────────

fn flex_sibling(paged: bool) {
    let model = doc();
    // A document canvas next to a fixed inspector/outline pane — the exact shape
    // the fill-leaf displacer land targets.
    let h = mount(move || {
        let area = rich_doc_area_shared(model).font_size(16.0).paged(paged);
        row()
            .align(AlignItems::Stretch)
            .child(area)
            .child(fixed_box(PANE_W, PANE_H))
    });

    let pane = bounds(&h, testbox_id(&h), "pane");
    let canvas = bounds(&h, rda_id(&h), "canvas");
    let win = Rect::new(0.0, 0.0, WIN.width, WIN.height);

    assert!(
        (pane.size.width - PANE_W).abs() <= EPS,
        "flex-sibling ({mode}): the fixed pane keeps its width {PANE_W} — the canvas must NOT \
         displace it via a min-content floor. pane={pane:?}",
        mode = mode(paged),
    );
    assert!(
        contained(pane, win),
        "flex-sibling ({mode}): the fixed pane stays fully inside the window (not shoved off \
         the edge). pane={pane:?} win={win:?}",
        mode = mode(paged),
    );
    assert!(
        (canvas.size.width - (WIN.width - PANE_W)).abs() <= EPS,
        "flex-sibling ({mode}): the canvas takes the row remainder (~{rem}), the pane keeps the rest. \
         canvas={canvas:?}",
        mode = mode(paged),
        rem = WIN.width - PANE_W,
    );
}

#[test]
fn fixed_sibling_pane_keeps_width_continuous() {
    flex_sibling(false);
}

#[test]
fn fixed_sibling_pane_keeps_width_paged() {
    flex_sibling(true);
}

// ── helpers ───────────────────────────────────────────────────────────────────

fn mode(paged: bool) -> &'static str {
    if paged {
        "paged"
    } else {
        "continuous"
    }
}

/// A fixed-size intrinsic leaf standing in for a real fixed pane / footer
/// (`Text`/`Button` shape): a definite size at any proposed width, `flex_grow 0`.
fn fixed_box(w: f32, h: f32) -> TestBox {
    TestBox { w, h }
}

struct TestBox {
    w: f32,
    h: f32,
}

impl openapp_widget::Renderable for TestBox {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for TestBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "TestBox"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}
