//! Toolbar cross-axis (vertical) centering — a plain `text(...)` child sits
//! vertically CENTERED in the band, exactly like a `Button` child, instead of
//! being top-anchored and clipped against the band's top edge.
//!
//! # The bug this pins
//!
//! Before the fix, the Toolbar re-stamped every child to a box of the FULL band
//! height at `y = padding.top`. A `Button` fills that box and centers its label
//! internally, so it LOOKED centered; a plain `Text` paints its glyphs at the
//! box's top-left (`bounds.origin`), so it sat flush against the band's top edge
//! and clipped. The cross-axis stretch (taffy's default `align_items: Stretch`
//! on the container) also erased each child's intrinsic height, so the Toolbar
//! could not tell a short label apart from a full-band button.
//!
//! The fix gives the Toolbar's node `align_items: Center`
//! ([`openapp_widget::Widget::structural_children_align`]) so each in-flow child
//! keeps its INTRINSIC height in the connected solve, then
//! `Toolbar::structural_placement` centers each Regular child by that height
//! within the band. A child that already solved to the band height (the tallest
//! button, which DRIVES the band height) centers to a zero offset — its box is
//! byte-identical, so button appearance is unchanged.
//!
//! # Witnesses
//!
//! Read the committed bounds through the production connected solve
//! (`HeadlessHarness` over the real `WidgetApp`), so the geometry is the same
//! the paint + hit-test walks consume:
//!
//! - the plain `Text` box's vertical CENTER equals the band's vertical center
//!   (and equals the `Button`'s center — "centered like the buttons do");
//! - the `Text` box keeps its INTRINSIC height (shorter than the band) and is
//!   centered (top inset ≈ half the vertical slack), NOT pinned to the top edge;
//! - the `Button` box is UNCHANGED (fills the band it drives);
//! - a painted-pixel guard: the band's top rows carry NO text ink in the label
//!   column (pre-fix they DID — the clip), while ink appears at the centered
//!   band rows.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{WidgetApp, WidgetId};
use openapp_widgets::{button, column, spacer, text, toolbar, ButtonVariant};

const WINDOW: Size = Size {
    width: 600.0,
    height: 300.0,
};
/// The Toolbar light backdrop (`palette::NEUTRAL_BACKDROP_LIGHT`, #F5F5F7) —
/// also the window clear, so "non-background" isolates the dark label ink.
const BACKDROP: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// The production seam: a `column()` holding a `toolbar()` (whose children are a
/// tall `Button` + a short plain `Text`) over a `spacer()`. The column does NOT
/// stretch its children cross-axis, so the band sizes to its content height (the
/// button) — the realistic in-app shape where a short label must center against
/// taller siblings.
fn build_app() -> WidgetApp {
    WidgetApp::new(|| {
        WidgetApp::root(
            column()
                .child(
                    toolbar()
                        .child(button("Add").variant(ButtonVariant::Toolbar))
                        .child(text("Feeds")),
                )
                .child(spacer()),
        )
    })
}

/// Declaration-order child ids of `id`, read off the concrete arena widget.
fn children_of(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Vec<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let mut out = Vec::new();
    rt.arena()
        .get(id)
        .expect("widget in arena")
        .children(&mut out);
    out
}

fn type_name(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> String {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    rt.arena()
        .get(id)
        .map(|w| w.type_name().to_string())
        .unwrap_or_default()
}

fn find_child(h: &HeadlessHarness<WidgetApp>, parent: WidgetId, ty: &str) -> WidgetId {
    children_of(h, parent)
        .into_iter()
        .find(|id| type_name(h, *id) == ty)
        .unwrap_or_else(|| panic!("no {ty} child of {parent:?}"))
}

fn vcenter(r: Rect) -> f32 {
    r.origin.y + r.size.height / 2.0
}

#[test]
fn toolbar_text_child_is_vertically_centered_like_button() {
    common::on_main(|| {
        let mut h = HeadlessHarness::new(build_app(), WINDOW);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.settle(std::time::Duration::from_millis(16), 40);

        // Resolve the toolbar band + its Text / Button children by walking the
        // real arena (root column → toolbar → children), so we assert the SAME
        // committed bounds the paint walk consumes.
        let root = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .root()
            .expect("root id");
        let toolbar_id = find_child(&h, root, "Toolbar");
        let text_id = find_child(&h, toolbar_id, "Text");
        let button_id = find_child(&h, toolbar_id, "Button");

        let band = h.widget_bounds(toolbar_id).expect("toolbar bounds");
        let tbox = h.widget_bounds(text_id).expect("text bounds");
        let bbox = h.widget_bounds(button_id).expect("button bounds");

        // Diagnostic PNG for review on failure.
        let png =
            openapp_platform::headless::dump_dir("behav_toolbar_text_child_vertically_centered")
                .join("toolbar_text_centered.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "behav_toolbar_text_child_vertically_centered/toolbar_text_centered",
        )
        .expect("scenario dump");

        let band_c = vcenter(band);
        let text_c = vcenter(tbox);
        let button_c = vcenter(bbox);
        let ctx = format!(
            "band={band:?} text={tbox:?} button={bbox:?} (png: {})",
            png.display()
        );

        // (A) The Text box's vertical center is within a few px of the BAND's
        // vertical center — the user-facing contract ("centered in the band").
        assert!(
            (text_c - band_c).abs() <= 2.0,
            "text vertical center {text_c} not within 2px of band center {band_c}; {ctx}"
        );

        // (B) ...and it matches the Button's center — "centered like the buttons do."
        assert!(
            (text_c - button_c).abs() <= 2.0,
            "text center {text_c} not aligned with button center {button_c}; {ctx}"
        );

        // (C) The Text box keeps its INTRINSIC height (well under the band) — the
        // fix stopped the cross-axis stretch that erased per-child height. A
        // stretched box (pre-fix) would equal the band height.
        assert!(
            tbox.size.height <= band.size.height - 4.0,
            "text box height {} should be its intrinsic height, well under the band {}; {ctx}",
            tbox.size.height,
            band.size.height
        );

        // (D) It is CENTERED, not top-anchored: the top inset is a real gap
        // (pre-fix it was 0 — the clip) and equals half the vertical slack.
        let top_inset = tbox.origin.y - band.origin.y;
        let slack = band.size.height - tbox.size.height;
        assert!(
            top_inset >= 2.0,
            "text box should sit off the band's top edge (top_inset={top_inset}); {ctx}"
        );
        assert!(
            (top_inset - slack / 2.0).abs() <= 1.0,
            "text box not vertically centered: top_inset={top_inset}, expected ≈ {}; {ctx}",
            slack / 2.0
        );

        // (E) The declared 44px band may exceed every child's intrinsic height.
        // The Button retains its intrinsic box and is centered by the same
        // placement rule as Text, rather than stretching to fill that band.
        let button_top = bbox.origin.y - band.origin.y;
        let button_slack = band.size.height - bbox.size.height;
        assert!(
            bbox.size.height > tbox.size.height && button_slack > 0.0,
            "button remains intrinsic inside the declared taller band; {ctx}"
        );
        assert!(
            (button_top - button_slack / 2.0).abs() <= 0.5 && (button_c - band_c).abs() <= 0.5,
            "button box should be vertically centered in the declared band; {ctx}"
        );

        // (F) Painted-pixel guard (the rendered clip the user reported). In the
        // Text label's own x-column, the band's TOP rows carry NO glyph ink
        // (pre-fix the glyphs painted here — clipped against the top edge),
        // while ink DOES appear at the centered band rows.
        let x0 = tbox.origin.x.round() as u32 + 1;
        let x1 = (tbox.origin.x + tbox.size.width).round() as u32;
        let top_ink = h.count_non_background_pixels(x0, 0, x1, 3, BACKDROP, 24);
        assert_eq!(
            top_ink, 0,
            "no text ink expected in the band's top 3 rows (the pre-fix clip); got {top_ink}; {ctx}"
        );
        let centered_ink = h.count_non_background_pixels(
            x0,
            top_inset.round() as u32,
            x1,
            (tbox.origin.y + tbox.size.height).round() as u32,
            BACKDROP,
            24,
        );
        assert!(
            centered_ink > 0,
            "expected the centered text to paint ink in its box rows; {ctx}"
        );
    });
}
