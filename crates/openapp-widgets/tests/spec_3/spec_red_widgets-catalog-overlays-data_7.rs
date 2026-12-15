//! SPEC-RED guards for chunk `widgets-catalog-overlays-data#7`.
//!
//! Each test pins a DOCUMENTED-BUT-PARTIAL Phase 0-4 architecture feature
//! from `docs/WIDGETS.md` (the canonical widget-API spec referenced by
//! `docs/ARCHITECTURE.md`). Every test COMPILES today and FAILS today;
//! each turns GREEN when the corresponding feature is implemented per spec.
//!
//! Two mechanisms are used:
//!
//! * BEHAVIORAL — when the partial behavior is observable through an
//!   existing public API. The real API is called and the architecture-
//!   specified value/behavior is asserted (C71 Toast Error live-region,
//!   C94 Badge text auto-contrast).
//! * SOURCE-PRESENCE — when the divergence is a private constant, a private
//!   type bound, a not-yet-named type (`TreeNodeId`, `MatchScore`,
//!   `TreeNode`), or behavior with no public entry point to drive. The
//!   owning source file is read via `CARGO_MANIFEST_DIR` and the spec'd
//!   substring is asserted present (C70, C139, C149, C156, C157, C183,
//!   C189).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::palette;
use openapp_widget::{Renderable, Styled as _, WidgetArena};
use openapp_widgets::{Badge, Toast, ToastQueue};
use std::num::NonZeroU64;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;

/// Read a source file under this crate (`openapp-widgets`) by a path
/// relative to the crate root (`CARGO_MANIFEST_DIR`).
fn read_crate_source(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read crate source {path}: {e}"));
    xtask::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ─────────────────────────────────────────────────────────────────────
// C70 — action button fires `on_action` then dismisses the toast
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Toast action button fires on_action then dismisses — ARCH docs/WIDGETS.md §36 L1496
//
// Spec (Default behavior, L1496): "Action button fires `on_action` then
// dismisses the toast." Today `DismissAction { label, on_click }`
// (toast.rs:217-222) STORES the `on_click` closure, but it is never invoked:
// `ToastQueue`'s `Overlay` impl has only `tick / set_viewport_size /
// set_hover / paint / accessibility_nodes` — NO click / mouse-down arm that
// fires the stored `on_click` and then dismisses. Grep confirms `on_click`
// only ever appears as a field decl / `Box::new(...)` construction, never as
// an invocation call-site (`on_click)()`).
//
// There is no public entry point to drive an action-button click (the
// `Overlay` trait has no mouse-down method), so a behavioral test cannot be
// expressed; this is a source-presence guard for the FIRE the click-handler
// must contain. Owner ruling #1 (A6-15 / W4) retired the stored
// `DismissAction.on_click` closure: the press now fires the toast's
// `action_activated` Event (`active.toast.action_activated.fire(())`).
#[test]
fn c70_toast_action_button_invokes_on_click_closure() {
    let src = read_crate_source("src/toast.rs");
    assert!(
        src.contains("action_activated.fire("),
        "WIDGETS.md §36 L1496 documents that a Toast action button \"fires \
         `on_action` then dismisses the toast\", but toast.rs never INVOKES \
         the stored `DismissAction.on_click` closure (no `on_click)()` \
         call-site exists) — the closure is constructed and stored but \
         never fired, and the `Overlay` impl has no click handler to drive \
         action-then-dismiss."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C71 — Error toasts announce via AccessKit LiveRegion::Assertive
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Toast Error-level uses Assertive live region — ARCH docs/WIDGETS.md §36 L1497
//
// Spec (Default behavior, L1497): "Announces via AccessKit `LiveRegion::Polite`
// (or `Assertive` for `Error` level)." Today `ToastQueue::accessibility_nodes`
// (toast.rs:791-806) publishes `live_region: Some(AxLiveRegion::Polite)` for
// EVERY visible toast regardless of level — Error toasts are NOT Assertive.
//
// BEHAVIORAL: push an Error toast and read its published accessibility node;
// assert the live-region politeness is `Assertive`. Compiles (the API exists)
// and FAILS today (Error toasts are Polite). Greens when Error-level toasts
// publish `AxLiveRegion::Assertive`.
#[test]
fn c71_error_toast_publishes_assertive_live_region() {
    on_main(|| {
        let queue = ToastQueue::new();
        queue.push(Toast::error("Save failed"));

        let mounted = toast_fixture::ToastFixture::new(
            queue,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::ZERO,
                size: Size {
                    width: 640.0,
                    height: 480.0,
                },
            },
            &openapp_style::Theme::light(),
        );
        let nodes = mounted.nodes();
        assert_eq!(
            nodes.len(),
            1,
            "expected exactly one accessibility node for the single \
             visible Error toast; got {}",
            nodes.len()
        );

        let live = nodes[0].state.live_region;
        assert_eq!(
            live,
            Some(openapp_a11y::AxLiveRegion::Assertive),
            "WIDGETS.md §36 L1497 documents that `Error`-level toasts announce \
             via AccessKit `LiveRegion::Assertive` (Polite is reserved for the \
             non-Error levels), but the Error toast's accessibility node \
             carries live_region = {live:?} — Error toasts must be Assertive."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// C94 — Badge text auto-contrasts against the background color
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Badge text auto-contrasts vs background — ARCH docs/WIDGETS.md §38 L1596
//
// Spec (L1596): `pub fn color(self, color: Color) -> Self; // background; text
// auto-contrasts`. Today `Badge::color` exists (badge.rs:282) but the shared
// paint helper `paint_pill_with_text` (badge.rs:527-538) HARDCODES
// `text_color = palette::NEUTRAL_SURFACE_WHITE` — text is always white and
// does NOT auto-contrast against the chosen background. With a white badge
// background the white text is invisible (white-on-white).
//
// BEHAVIORAL: paint a `Badge::label(...).background(WHITE)` onto a white surface
// and scan the badge interior. If text auto-contrasts, the glyphs render dark
// → at least one interior pixel is clearly non-white. Today (hardcoded white
// text on white background) the entire interior is white → FAILS. Greens when
// the badge text auto-contrasts to a dark color against the light background.
#[test]
fn c94_badge_text_auto_contrasts_against_light_background() {
    on_main(|| {
        const SURFACE_W: i32 = 96;
        const SURFACE_H: i32 = 40;

        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let surface =
            skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
        let mut painter = build_test_painter(surface);

        // White background fill.
        painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
            &Paint::Solid(Color::rgba(255, 255, 255, 255)),
        );

        // A label badge whose BACKGROUND is set to white. Per the spec the
        // text must auto-contrast (→ dark) so it stays legible.
        // badge-chip-styled: the fill is `Styled::background` (the retired
        // `Badge::color` was the fill; `.color` is now the glyph ink).
        let badge = Badge::label("WWW").background(Paint::Solid(palette::NEUTRAL_SURFACE_WHITE));

        let theme = openapp_style::Theme::light();
        let arena = WidgetArena::new();
        let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());

        let badge_size = badge.intrinsic_size();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                ((SURFACE_W as f32) - badge_size.width) * 0.5,
                ((SURFACE_H as f32) - badge_size.height) * 0.5,
            ),
            size: badge_size,
        };

        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &theme,
                1.0,
                widget_id,
                &arena,
            );
            badge.paint(&mut ctx, bounds);
        }

        let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");

        // Scan the badge interior at its vertical center for any clearly
        // non-white pixel (i.e. dark, auto-contrasted glyph ink).
        let info1 = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
        let cy = (bounds.origin.y + bounds.size.height * 0.5).round() as i32;
        let x0 = bounds.origin.x.round() as i32;
        let x1 = (bounds.origin.x + bounds.size.width).round() as i32;

        let mut found_dark = false;
        for x in x0..x1 {
            if !(0..SURFACE_W).contains(&x) || !(0..SURFACE_H).contains(&cy) {
                continue;
            }
            let mut buf = [0u8; 4];
            if surface.read_pixels(&info1, &mut buf, 4, (x, cy)) {
                // n32 premul little-endian → BGRA.
                let (r, g, b) = (buf[2], buf[1], buf[0]);
                // "Clearly non-white" — at least one channel well below white.
                if r < 200 || g < 200 || b < 200 {
                    found_dark = true;
                    break;
                }
            }
        }

        assert!(
            found_dark,
            "WIDGETS.md §38 L1596 documents that Badge text auto-contrasts \
             against the `color(...)` background, but with a white badge \
             background the badge interior contains no dark (non-white) text \
             pixels — text is hardcoded `NEUTRAL_SURFACE_WHITE` \
             (white-on-white, invisible) instead of auto-contrasting to a \
             dark ink."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// C139 — ChipGroup<T: Clone + Eq + 'static> (Eq bound on the type)
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: ChipGroup<T> requires Eq bound — ARCH docs/WIDGETS.md §42 L1817
//
// Spec (L1817): `pub struct ChipGroup<T: Clone + Eq + 'static> { /* ... */ }`.
// Today the struct is declared `pub struct ChipGroup<T: Clone + 'static>`
// (chip/group.rs:62) — the documented `Eq` bound is MISSING. Source-presence
// guard for the spec'd bound (the bound lives in a private struct header, not
// reachable through a runtime API).
#[test]
fn c139_chip_group_struct_has_eq_bound() {
    let src = read_crate_source("src/chip/group.rs");
    assert!(
        src.contains("pub struct ChipGroup<T: Clone + Eq + 'static>"),
        "WIDGETS.md §42 L1817 documents `pub struct ChipGroup<T: Clone + Eq + \
         'static>`, but chip/group.rs declares `pub struct ChipGroup<T: Clone \
         + 'static>` — the `Eq` bound is missing."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C149 — TreeNode trait with `fn label(&self) -> &str`
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: TreeNode trait + label method — ARCH docs/WIDGETS.md §43 L1862-1868
//
// Spec (L1862-1868): `pub trait TreeNode: 'static { fn label(&self) -> &str;
// ... }` — `Tree<N: TreeNode>` is generic over a `TreeNode` trait whose first
// method is `label`. Today there is NO `TreeNode` trait: the per-row data
// surface is split across `BasicTreeModel` (root/children/node/move_node) and
// a separate `BasicTreeNodeView` trait that carries `fn label(&self) -> &str`
// (tree/model.rs:125). Source-presence guard for the documented `TreeNode`
// trait name (the `label` signature already exists, but on the wrong trait).
#[test]
fn c149_tree_node_trait_exists() {
    let src = read_crate_source("src/tree/model.rs");
    assert!(
        src.contains("trait TreeNode"),
        "WIDGETS.md §43 L1862-1868 documents a `pub trait TreeNode: 'static` \
         with `fn label(&self) -> &str`, but tree/model.rs defines no \
         `TreeNode` trait."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C156 — Tree::expanded(self, Signal<HashSet<TreeNodeId>>) -> Self
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Tree::expanded keyed on TreeNodeId — ARCH docs/WIDGETS.md §43 L1881
//
// Spec (L1881): `pub fn expanded(self, expanded: Signal<HashSet<TreeNodeId>>)
// -> Self;` — the expansion set is keyed on the framework's `TreeNodeId`
// newtype. Today the builder exists (tree/widget.rs:259) but is keyed on the
// model's associated type: `pub fn expanded(mut self, signal:
// Signal<HashSet<N::NodeId>>) -> Self`. The `TreeNodeId` type does not appear
// in tree/widget.rs at all. Source-presence guard for the spec'd
// `HashSet<TreeNodeId>` signature.
#[test]
fn c156_tree_expanded_keyed_on_tree_node_id() {
    let src = read_crate_source("src/tree/widget.rs");
    assert!(
        src.contains("Signal<HashSet<TreeNodeId>>"),
        "WIDGETS.md §43 L1881 documents `Tree::expanded(self, expanded: \
         Signal<HashSet<TreeNodeId>>) -> Self`, but tree/widget.rs keys the \
         builder on the model's associated type \
         (`Signal<HashSet<N::NodeId>>`); no `TreeNodeId` type is referenced."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C157 — Tree's real selection declaration, after w5-24.
// ─────────────────────────────────────────────────────────────────────
// The generic widget binds the collection family's `Selection<N::NodeId>`;
// read `selected_id`'s actual AST field type, never a spelling in
// commentary.
#[test]
fn c157_tree_selection_uses_the_collection_type_at_its_declaration() {
    let src = read_crate_source("src/tree/widget.rs");
    assert_eq!(
        super::source_declarations::field_type(&src, "Tree", "selected_id"),
        "openapp_signals::SignalBinding<openapp_model::Selection<N::NodeId>>",
        "Tree selection is the collection's typed Selection over the model's stable key"
    );
}

// ─────────────────────────────────────────────────────────────────────
// C183 — Combobox::matcher(self, impl Fn(&T,&str) -> Option<MatchScore>)
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Combobox::matcher returns Option<MatchScore> — ARCH docs/WIDGETS.md §41 L1744
//
// Spec (L1744): `pub fn matcher(self, f: impl Fn(&T, &str) ->
// Option<MatchScore> + 'static) -> Self;` — the matcher closure takes
// `(&T, &str)` and returns `Option<MatchScore>`. Today the builder exists
// (combobox.rs:613-619) but with a divergent signature: `impl Fn(&T, &str,
// &(dyn Fn(&T) -> String)) -> Option<i32>` — a third `label_fn` parameter and
// an `i32` score instead of a `MatchScore` type (which does not exist).
// Source-presence guard for the spec'd `Option<MatchScore>` matcher return.
#[test]
fn c183_combobox_matcher_returns_match_score() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("Option<MatchScore>"),
        "WIDGETS.md §41 L1744 documents `Combobox::matcher(self, f: impl \
         Fn(&T, &str) -> Option<MatchScore> + 'static) -> Self`, but \
         combobox.rs's matcher closure returns `Option<i32>` (and takes a \
         third `label_fn` param); no `MatchScore` type exists."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C189 — Combobox::max_results default is 50 (not 10)
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Combobox::max_results default 50 — ARCH docs/WIDGETS.md §41 L1752
//
// Spec (L1752): `pub fn max_results(self, n: usize) -> Self; // default 50`.
// Today `Combobox::max_results` exists (combobox.rs:630) but the default is
// `DEFAULT_MAX_RESULTS = 10` (combobox.rs:77, applied in `new()` at line 541)
// — NOT 50. The default constant + field are private and the visible-row cap
// only manifests inside the dropdown body's paint path (no public surface
// reads the active cap), so this is a source-presence guard for the documented
// default-50 value.
#[test]
fn c189_combobox_max_results_default_is_50() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("DEFAULT_MAX_RESULTS: usize = 50"),
        "WIDGETS.md §41 L1752 documents `Combobox::max_results` default 50, \
         but combobox.rs defines `const DEFAULT_MAX_RESULTS: usize = 10` — \
         the default is 10, not the spec'd 50."
    );
}
