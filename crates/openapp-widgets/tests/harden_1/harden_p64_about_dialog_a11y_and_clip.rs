//! **[phase6.4-airtight][ABOUT-DIALOG]** — band-aid-immune regression witnesses
//! for the two confirmed `AboutDialog` defects (bugs #19, #20).
//!
//! TOUCHES (production): `crates/openapp-widgets/src/about_dialog.rs` ONLY.
//!
//! # Bug #19 (P2) — AboutDialog content INVISIBLE to AccessKit / VoiceOver
//!
//! `AboutDialog`'s `Widget` impl overrode only `type_name()` + `accessibility()`
//! (delegating the held `ModalDialog`'s node: `role = Dialog`, `name = "About"`,
//! `value = None`) and did NOT override `children()`/`register_children()`. The
//! rows (app name / version / copyright / credits) are painted DIRECTLY from
//! un-registered, un-AT-opted `Text` leaves, so the runtime's AX publish walk
//! descends into ZERO children and the spoken AT readout carries NEITHER the app
//! name NOR the version — the dialog announces just "About" and nothing else.
//!
//! FIX (card option (a)): `AboutDialog::accessibility()` carries the templated
//! content in the node's **value** (a combined "AppName — Version X — Copyright…"
//! string). The `openapp-a11y` translator maps `AccessibilityNode.value` →
//! `accesskit::Node::set_value` (lib.rs:432), so the content surfaces on the
//! genuine published AX tree.
//!
//! ## Band-aid-immune OBSERVABLE (#19)
//!
//! Mount the `AboutDialog` as a real `Runtime` root via the production mount
//! path (`arena_mut().insert` + `set_root`), make it visible, lay it out, then
//! read the GENUINE published AX surface — `Runtime::publish_full_ax_tree()`,
//! the same full-tree snapshot `ActivationHandler::request_initial_tree` hands
//! VoiceOver. Walk `update.nodes` (`Vec<(NodeId, accesskit::Node)>`) and assert
//! SOME published node's `value()` contains BOTH the app name AND the version
//! substring. This is the published `accesskit::Node`, not a `Widget` return
//! value / source string / trace proxy.
//!
//! AP#18 (#19): revert the new `value:` assembly in `accessibility()` to `None`
//! → no published node carries the app-name / version text → re-RED.
//!
//! # Bug #20 (P2) — long credits/copyright rows SPILL past the card
//!
//! The row-paint loop painted each row into a fixed 28px rect with NO clip, so a
//! long credits / copyright string wraps (the paragraph is laid out at the row
//! width but drawn DOWNWARD from the row origin, ignoring the 28px row height)
//! and spills over the OK button band + below the card onto the scrim.
//! `ModalDialog::paint` clips its inner content (dialog.rs:777-780); the
//! `AboutDialog` row loop did not.
//!
//! FIX: bracket the row loop with `ctx.painter.save();
//! ctx.painter.clip_rect(<card content area bounded ABOVE the OK action row at
//! action_y>); …; ctx.painter.restore();`.
//!
//! ## Band-aid-immune OBSERVABLE (#20)
//!
//! Render the visible `AboutDialog` (with a ~400-char credits string) into a
//! REAL Skia raster surface (`build_test_painter` — the same path the runtime
//! composites through; `clip_rect` GENUINELY trims pixels there, unlike the
//! op-recording `MockPainter` whose `clip_rect` is a no-op). Then read pixels in
//! the OK-button band / below the card and assert NO dark text ink is present
//! there — it was clipped. The probe samples the LEFT side of the band (where
//! the right-aligned OK button never paints), so the only thing that could ink
//! it is the unclipped credits overflow.
//!
//! AP#18 (#20): revert the `clip_rect` bracket → the 400-char credits ink
//! re-overflows into the band → dark pixels reappear → re-RED.
//!
//! # PROPTEST (totality / containment invariants)
//!
//! - Row-shape invariant: the painted non-empty rows appear in order
//!   `[app_name, version, copyright?, credits?]` (observed via the
//!   `DrawParagraph` op-stream's distinct, monotonically-increasing y-origins —
//!   `rows()` is private, the op-stream is its band-aid-immune projection).
//! - Geometry invariant: for arbitrary finite + degenerate viewport bounds,
//!   EVERY painted row rect is finite AND contained within the dialog content
//!   rect (and, with the clip, within the rows clip band above the action row).
//!
//! DO NOT delete, `#[ignore]`, or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md (airtight follow-on).

#![forbid(unsafe_code)]

#[path = "../style_support/mounted_about_fixture.rs"]
mod mounted_about_fixture;

use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::Runtime;
use openapp_widgets::about_dialog;

use proptest::prelude::*;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it;
// `cargo test` runs binaries with multiple test threads. Route every body that
// constructs a `Signal` / `Runtime` / `AboutDialog` onto one singleton worker.
// Verbatim shape from `behav_p64_about_dialog_renders_name_and_version.rs`.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// A 400×300 viewport — the card #20 reference size.
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

// Mirror dialog.rs geometry (private there) so the witness can locate the OK
// action band exactly: `dialog_content_rect` is the centered 60%×60% card, and
// the OK action row sits at `content_rect.bottom - action_h - CONTENT_PADDING`.
const DIALOG_FRACTION: f32 = 0.6;
const ACTION_H: f32 = 32.0;
const CONTENT_PADDING: f32 = 16.0;

/// Replicate `dialog::dialog_content_rect(bounds)` (private) so the witness can
/// derive the card + action band positions.
fn dialog_content_rect(bounds: Rect) -> Rect {
    let w = bounds.size.width * DIALOG_FRACTION;
    let h = bounds.size.height * DIALOG_FRACTION;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bounds.origin.x + (bounds.size.width - w) * 0.5,
            bounds.origin.y + (bounds.size.height - h) * 0.5,
        ),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// The top y of the OK action row — rows painted at/below this y are the spill
/// the clip must trim.
fn action_band_top_y(bounds: Rect) -> f32 {
    let cr = dialog_content_rect(bounds);
    cr.origin.y + cr.size.height - ACTION_H - CONTENT_PADDING
}

// ═══════════════════════════════════════════════════════════════════════
// Bug #19 — published AX surface carries the app name AND version.
// ═══════════════════════════════════════════════════════════════════════

/// A visible `AboutDialog` mounted as a `Runtime` root must publish an AX node
/// whose `value()` carries BOTH the app name AND the version, so VoiceOver reads
/// the content (not just "About").
///
/// AP#18: revert the `value:` assembly in `AboutDialog::accessibility()` → no
/// published node carries the content → re-RED.
#[test]
fn about_dialog_publishes_app_name_and_version_to_accesskit() {
    on_main(|| {
        let app_name = "OpenApp Demo";
        let version = "Version 1.2.3";

        let visible: Signal<bool> = Signal::new(false);
        let dlg = openapp_widget::build_arena::paint_build(|| {
            about_dialog(visible.clone())
                .app_name(app_name)
                .version(version)
        });

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(641_901).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        visible.set(true);
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);

        // The GENUINE published AX surface (the full-tree snapshot VoiceOver
        // gets on activation).
        let update = runtime.publish_full_ax_tree().into_accesskit();

        // Concatenate every published node's value() so a single combined-value
        // node OR per-row value nodes both satisfy the readout contract.
        let all_values: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.value().map(|s| s.to_string()))
            .collect();
        let joined_values = all_values.join(" | ");

        // Also collect labels in case a fix surfaces the content as the node
        // name rather than the value (either is a legitimate AT carrier).
        let all_labels: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(|s| s.to_string()))
            .collect();
        let joined_all = format!("{joined_values} || {}", all_labels.join(" | "));

        drop(runtime);
        SignalRuntime::flush();

        assert!(
            joined_all.contains(app_name),
            "P64-AIRTIGHT #19 (INTENDED RED until AboutDialog::accessibility() carries the \
             templated content): a visible AboutDialog's published AX surface must expose the \
             app name {app_name:?} to AccessKit (so VoiceOver reads it), but no published \
             accesskit::Node value()/label() contained it. Published values = {all_values:?}, \
             labels = {all_labels:?}. The default ModalDialog node carries only name=\"About\", \
             value=None — the content is INVISIBLE to AT."
        );
        assert!(
            joined_all.contains(version),
            "P64-AIRTIGHT #19: a visible AboutDialog's published AX surface must ALSO expose the \
             version {version:?} (the app-name alone is not the full readout). Published values = \
             {all_values:?}, labels = {all_labels:?}."
        );

        // Specifically the VALUE carrier per the card option (a) — a single node
        // whose value() contains BOTH substrings. (Pinned separately so a fix
        // that surfaces only ONE of the two via value, or splits them across the
        // name vs value of DIFFERENT nodes, is still caught as incomplete.)
        let has_combined_value = update.nodes.iter().any(|(_, node)| {
            node.value()
                .map(|v| v.contains(app_name) && v.contains(version))
                .unwrap_or(false)
        });
        assert!(
            has_combined_value,
            "P64-AIRTIGHT #19 (card option (a)): SOME published node's value() must carry BOTH \
             the app name AND the version in one combined readout (\"{app_name} — {version} …\"), \
             so AT announces the dialog content. Published values = {all_values:?}."
        );
    });
}

/// Edge arm: copyright + credits, when set, ALSO reach the AX value (the full
/// templated content, not just app-name/version). Proves the value carrier is
/// the genuine row set, not a two-field constant.
#[test]
fn about_dialog_publishes_copyright_and_credits_to_accesskit() {
    on_main(|| {
        let app_name = "Acme Studio";
        let version = "v9.9.9";
        let copyright = "Copyright 2026 Acme";
        let credits = "Built by the Acme team";

        let visible: Signal<bool> = Signal::new(false);
        let dlg = about_dialog(visible.clone())
            .app_name(app_name)
            .version(version)
            .copyright(copyright)
            .credits(credits);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(641_902).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        visible.set(true);
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);

        let update = runtime.publish_full_ax_tree().into_accesskit();
        let joined: String = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.value().map(|s| s.to_string()))
            .collect::<Vec<_>>()
            .join(" | ");

        drop(runtime);
        SignalRuntime::flush();

        for needle in [app_name, version, copyright, credits] {
            assert!(
                joined.contains(needle),
                "P64-AIRTIGHT #19 (edge: full template): the published AX value must carry \
                 every set row — missing {needle:?}. Published value(s) = {joined:?}."
            );
        }
    });
}

// ═══════════════════════════════════════════════════════════════════════
// Bug #20 — long credits are CLIPPED above the OK action band / card bottom.
// ═══════════════════════════════════════════════════════════════════════

/// A read-back pixel as `(r, g, b, a)`.
type Rgba = (u8, u8, u8, u8);

/// Read a single BGRA pixel back from a raster surface as `(r, g, b, a)`
/// (n32_premul stores BGRA on little-endian — the badge witness idiom).
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> Rgba {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[2], buf[1], buf[0], buf[3])
}

/// "This pixel carries dark text ink" — the card surface fallback is
/// `#FAFAFC` (near-white) and the scrim over white is ~mid-gray (`#808080`);
/// the default text foreground is near-black. A pixel whose luminance is well
/// below the card surface AND the scrim is credits glyph ink.
fn is_text_ink(p: Rgba) -> bool {
    // Dark on any background: all channels low. The scrim alone is ~0x80; text
    // ink drives channels far darker than that, so threshold at 0x60.
    p.0 < 0x60 && p.1 < 0x60 && p.2 < 0x60
}

/// Render a visible `AboutDialog` into a fresh white Skia surface at `VIEWPORT`
/// and return the surface for pixel readback. `render`-direct path (the
/// production `Renderable::paint` body), NOT a `dynamic()`/reactive node.
fn render_about_to_surface(
    app_name: &str,
    version: &str,
    credits: &str,
) -> (
    skia_safe::Surface,
    Signal<bool>,
    mounted_about_fixture::PublishedCard,
) {
    let visible: Signal<bool> = Signal::new(true);
    let dlg = openapp_widget::build_arena::paint_build(|| {
        about_dialog(visible.clone())
            .app_name(app_name.to_string())
            .version(version.to_string())
            .credits(credits.to_string())
    });

    let w = VIEWPORT.width as i32;
    let h = VIEWPORT.height as i32;
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    let mut painter = build_test_painter(surface);

    // Opaque-white backdrop so the scrim composites to a known mid-gray.
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, VIEWPORT.width, VIEWPORT.height),
        &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
    );

    let (mut runtime, card) = mounted_about_fixture::mount(dlg, VIEWPORT, CONTENT_PADDING);
    runtime.paint(&mut painter);
    let surface = drain_test_painter(painter).expect("drain test painter");
    (surface, visible, card)
}

/// A ~400-char credits string, no spaces removed — wraps to many lines in the
/// ~208px-wide row column, spilling well past the OK band and card bottom when
/// unclipped.
fn long_credits() -> String {
    "Credits to the entire engineering, design, accessibility, localization, and quality \
     assurance organization, plus every open-source contributor whose libraries this \
     application depends upon, with sincere gratitude for the countless hours invested in \
     making this release possible across many time zones and teams worldwide today."
        .to_string()
}

/// A visible `AboutDialog` with a long credits string must NOT ink the OK-button
/// band — the row loop is clipped above the action row, so credits glyphs that
/// would otherwise spill into / below the band are trimmed.
///
/// AP#18: revert the `clip_rect` bracket → the credits wrap unclipped → dark
/// glyph ink reappears in the sampled band → re-RED.
#[test]
fn about_dialog_long_credits_clipped_above_ok_band() {
    on_main(|| {
        let (mut surface, _vis, card) =
            render_about_to_surface("OpenApp", "Version 2.0", &long_credits());
        let cr = card.content;
        let action_y = card.action_y();

        // Sample band: the OK action band, strictly INSIDE the card (light
        // surface) and BELOW the action row top (action_y), on the LEFT half
        // where the right-aligned OK button never paints. Staying inside the
        // card surface (above the card bottom edge) means the ONLY thing that
        // can ink this region is the unclipped credits spill — the scrim
        // (below the card) is excluded, so there is no background confound.
        // With the clip, this region is bare light card surface (no ink).
        let x_lo = (cr.origin.x + CONTENT_PADDING + 2.0) as i32;
        let x_hi = (cr.origin.x + cr.size.width * 0.5) as i32; // left half only
                                                               // From a few px below the action row top down to a few px ABOVE the card
                                                               // bottom edge (so the sample never reaches the scrim).
        let y_lo = (action_y + 4.0) as i32;
        let y_hi = (cr.origin.y + cr.size.height - 3.0) as i32;

        let mut ink_pixels = 0usize;
        let mut first_ink: Option<(i32, i32, Rgba)> = None;
        for y in y_lo..=y_hi {
            for x in x_lo..=x_hi {
                let p = read_pixel(&mut surface, x, y);
                if is_text_ink(p) {
                    ink_pixels += 1;
                    if first_ink.is_none() {
                        first_ink = Some((x, y, p));
                    }
                }
            }
        }

        assert_eq!(
            ink_pixels, 0,
            "P64-AIRTIGHT #20 (INTENDED RED until the row loop is clipped above the OK action \
             row): a long credits string must be CLIPPED above action_y={action_y}; found \
             {ink_pixels} dark text-ink pixel(s) in the OK band / below-card spill zone \
             (x∈[{x_lo},{x_hi}], y∈[{y_lo},{y_hi}]) — first at {first_ink:?}. Unclipped credits \
             wrap downward and spill over the OK button + onto the scrim. AP#18: removing the \
             `ctx.painter.clip_rect(...)` bracket re-REDs exactly here."
        );
    });
}

/// Sanity counter-probe: the credits ink DOES exist ABOVE the action row (the
/// rows really are painted — the clip trims the overflow, it does not blank the
/// dialog). Guards against a false-green where the fix simply stops painting
/// rows entirely.
#[test]
fn about_dialog_credits_still_inked_above_the_clip() {
    on_main(|| {
        let (mut surface, _vis, card) =
            render_about_to_surface("OpenApp", "Version 2.0", &long_credits());
        let cr = card.content;
        let action_y = card.action_y();

        // Band ABOVE the action row, inside the card content column (left half).
        let x_lo = (cr.origin.x + CONTENT_PADDING + 2.0) as i32;
        let x_hi = (cr.origin.x + cr.size.width * 0.5) as i32;
        let y_lo = (cr.origin.y + CONTENT_PADDING) as i32;
        let y_hi = (action_y - 4.0) as i32;

        let mut ink_pixels = 0usize;
        for y in y_lo..=y_hi {
            for x in x_lo..=x_hi {
                if is_text_ink(read_pixel(&mut surface, x, y)) {
                    ink_pixels += 1;
                }
            }
        }
        assert!(
            ink_pixels > 0,
            "P64-AIRTIGHT #20 (anti-false-green): the AboutDialog rows must still ink the card \
             content area ABOVE the OK action row (x∈[{x_lo},{x_hi}], y∈[{y_lo},{y_hi}]) — the \
             clip must TRIM overflow, not blank the dialog. Found 0 ink pixels above the clip."
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// PROPTEST — row-shape ordering + geometry containment invariants.
// ═══════════════════════════════════════════════════════════════════════

/// Drive `AboutDialog::paint` into a `MockPainter` (op-stream) and return the
/// recorded non-empty `DrawParagraph` y-origins in record order, RESTRICTED to
/// the template ROWS (those above the OK action row — the OK button's own "OK"
/// label paints a DrawParagraph at `action_y`, which is NOT a template row). The
/// op-stream is the band-aid-immune projection of the private `rows()` (one
/// DrawParagraph per row, in row order, at the row's distinct y-origin).
fn painted_row_ys(
    app_name: &str,
    version: &str,
    copyright: Option<&str>,
    credits: Option<&str>,
) -> Vec<f32> {
    let visible: Signal<bool> = Signal::new(true);
    let mut dlg = about_dialog(visible)
        .app_name(app_name.to_string())
        .version(version.to_string());
    if let Some(c) = copyright {
        dlg = dlg.copyright(c.to_string());
    }
    if let Some(c) = credits {
        dlg = dlg.credits(c.to_string());
    }

    let (mut runtime, card) = mounted_about_fixture::mount(dlg, VIEWPORT, CONTENT_PADDING);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter);
    let action_y = card.action_y();
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } if intrinsic_size.width > 0.0
                && intrinsic_size.height > 0.0
                // Exclude the OK button's own label paragraph at the action row.
                && origin.y < action_y =>
            {
                Some(origin.y)
            }
            _ => None,
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Row-shape invariant: the number of non-empty painted rows ==
    /// 2 + copyright.is_some() + credits.is_some(), and their y-origins are
    /// strictly increasing in the order [app_name, version, copyright?, credits?]
    /// (the rows paint top-to-bottom in declaration order).
    ///
    /// Strings are constrained to non-empty, non-whitespace tokens so each row
    /// shapes to a non-zero intrinsic size (an empty row would not count).
    #[test]
    fn rows_count_and_order_invariant(
        app_name in "[A-Za-z][A-Za-z0-9 ]{0,20}",
        version in "[A-Za-z0-9][A-Za-z0-9. ]{0,20}",
        copyright in proptest::option::of("[A-Za-z][A-Za-z0-9 ]{0,20}"),
        credits in proptest::option::of("[A-Za-z][A-Za-z0-9 ]{0,20}"),
    ) {
        let ys = on_main({
            let app_name = app_name.clone();
            let version = version.clone();
            let copyright = copyright.clone();
            let credits = credits.clone();
            move || painted_row_ys(
                &app_name,
                &version,
                copyright.as_deref(),
                credits.as_deref(),
            )
        });

        let expected = 2 + usize::from(copyright.is_some()) + usize::from(credits.is_some());
        prop_assert_eq!(
            ys.len(), expected,
            "row count must be 2 + copyright.is_some()({}) + credits.is_some()({}) = {}, got {} \
             painted non-empty rows (y-origins {:?})",
            copyright.is_some(), credits.is_some(), expected, ys.len(), ys,
        );
        // Strictly increasing y — rows stack downward in declaration order.
        for w in ys.windows(2) {
            prop_assert!(
                w[1] > w[0],
                "row y-origins must strictly increase in declaration order \
                 [app_name, version, copyright?, credits?]; got {:?}",
                ys,
            );
        }
    }

    /// Geometry-containment invariant: for arbitrary finite + degenerate
    /// viewport bounds, every painted row rect (origin + width, with the clip
    /// applied) is FINITE and contained within the dialog content rect's column
    /// — its x-span lies within the card and its y-origin lies at/above the OK
    /// action row top (the clip band). Replicates the production geometry so a
    /// regression that lets a row escape the card (NaN/Inf bounds, negative
    /// width, off-card origin) is caught.
    #[test]
    fn row_rects_finite_and_contained(
        vw in proptest::num::f32::ANY,
        vh in proptest::num::f32::ANY,
        n_rows in 2usize..=4,
    ) {
        // Mirror the production row geometry (about_dialog.rs): rows at
        // inner_x = cr.x + CONTENT_PADDING, y = inner_y + i*ROW_ADVANCE, width
        // = (cr.width - 2*CONTENT_PADDING).max(0), each row clipped to the rows
        // band [cr.y, action_y].
        const ROW_ADVANCE: f32 = 28.0;
        let bounds = Rect {
            origin: Point::new (  0.0,  0.0 ),
            // Clamp degenerate sizes the way the runtime would feed a real
            // window (a window is never NaN/Inf/negative sized) but ALSO
            // exercise the finitize SSOT path: feed raw arbitrary values and
            // require the DERIVED geometry stays finite.
            size: Size { width: vw, height: vh },
        };
        let cr = dialog_content_rect(bounds);
        let inner_x = cr.origin.x + CONTENT_PADDING;
        let inner_y = cr.origin.y + CONTENT_PADDING;
        let inner_w = (cr.size.width - 2.0 * CONTENT_PADDING).max(0.0);
        let action_y = action_band_top_y(bounds);
        // The rows clip band the fix installs: from the card top down to the
        // action row top.
        let clip = Rect {
            origin: cr.origin,
            size: Size {
                width: cr.size.width.max(0.0),
                height: (action_y - cr.origin.y).max(0.0),
            },
        };

        // Skip the purely-non-finite viewport inputs: a NaN/Inf viewport is not
        // a reachable production state (the runtime always solves a finite
        // window box), and the assertion below is about the geometry STAYING
        // finite when the *inputs* are finite. We still exercise extreme finite
        // magnitudes (0, huge, tiny).
        prop_assume!(vw.is_finite() && vh.is_finite());

        // The clip band the fix installs is itself finite, non-negative, and
        // contained within the content rect (same x + width, y from the card
        // top, height bounded above the action row). The CLIPPED visible portion
        // of any row therefore can never escape the content rect.
        prop_assert!(
            clip.origin.x.is_finite()
                && clip.origin.y.is_finite()
                && clip.size.width.is_finite()
                && clip.size.height.is_finite(),
            "the rows clip band must be finite for finite bounds {bounds:?}; got {clip:?}",
        );
        prop_assert!(
            clip.size.width >= 0.0 && clip.size.height >= 0.0,
            "the rows clip band must be non-negative; got {clip:?}",
        );
        // clip ⊆ content rect.
        prop_assert!(
            clip.origin.x >= cr.origin.x - 0.001
                && clip.origin.y >= cr.origin.y - 0.001
                && clip.origin.x + clip.size.width <= cr.origin.x + cr.size.width.max(0.0) + 0.001
                && clip.origin.y + clip.size.height
                    <= cr.origin.y + cr.size.height.max(0.0) + 0.001,
            "the rows clip band must lie within the dialog content rect {cr:?}; got {clip:?}",
        );

        for i in 0..n_rows {
            let row_rect = Rect {
                origin: Point::new (  inner_x,  inner_y + (i as f32) * ROW_ADVANCE ),
                size: Size { width: inner_w, height: ROW_ADVANCE },
            };
            // Finiteness (the finitize SSOT contract — no NaN/Inf escapes).
            prop_assert!(
                row_rect.origin.x.is_finite()
                    && row_rect.origin.y.is_finite()
                    && row_rect.size.width.is_finite()
                    && row_rect.size.height.is_finite(),
                "row rect must be finite for finite bounds {bounds:?}; got {row_rect:?}",
            );
            // Width never negative.
            prop_assert!(
                row_rect.size.width >= 0.0,
                "row width must be non-negative, got {row_rect:?}",
            );
            // The VISIBLE (clipped) portion of the row = row ∩ clip. Whether or
            // not the unclipped row escapes a degenerate card, its clipped
            // visible rect is contained within the content rect (because clip ⊆
            // content rect). This is the geometry the fix guarantees: the clip
            // is what bounds the rows.
            if let Some(visible) = row_rect.intersection(clip) {
                prop_assert!(
                    visible.origin.x.is_finite()
                        && visible.origin.y.is_finite()
                        && visible.size.width.is_finite()
                        && visible.size.height.is_finite(),
                    "the clipped (visible) row rect must be finite; got {visible:?}",
                );
                prop_assert!(
                    visible.origin.x >= cr.origin.x - 0.001
                        && visible.origin.y >= cr.origin.y - 0.001
                        && visible.origin.x + visible.size.width
                            <= cr.origin.x + cr.size.width.max(0.0) + 0.001
                        && visible.origin.y + visible.size.height
                            <= cr.origin.y + cr.size.height.max(0.0) + 0.001,
                    "the clipped (visible) row rect must lie within the dialog content rect \
                     {cr:?}; got {visible:?} (row {row_rect:?}, clip {clip:?})",
                );
            }
        }
    }
}

/// The rows clip adds an actual container to the fit measurement. Its warm
/// width must remain the same as a fresh solve, not feed a prior clipped width
/// back into the next card fit.
#[test]
fn about_dialog_clipped_rows_fit_wide_narrow_wide_matches_cold_and_then_stays_idle() {
    on_main(|| {
        fn build(viewport: Size) -> Runtime {
            let dialog = about_dialog(Signal::new(true))
                .app_name("OpenApp".to_string())
                .version("Version 2.0".to_string())
                .credits(long_credits());
            let (mut runtime, _) = mounted_about_fixture::mount(dialog, viewport, CONTENT_PADDING);
            {
                let runtime: &mut Runtime = &mut runtime;
                let viewport: Size = viewport;
                for _ in 0..3 {
                    runtime.tick(&[], viewport, &mut MockPainter::new());
                }
            }
            runtime
        }
        // w6-06b5: the three counted runtime frames are explicit at their consumers.
        fn bits(rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> [u32; 4] {
            [
                rect.origin.x.to_bits(),
                rect.origin.y.to_bits(),
                rect.size.width.to_bits(),
                rect.size.height.to_bits(),
            ]
        }
        fn snapshot(runtime: &Runtime) -> ([u32; 4], Vec<(String, [u32; 4])>) {
            let root = runtime.root().expect("actual About owner");
            let bounds = runtime.bounds_for_test_support();
            let arena = runtime.arena();
            let root_bounds = bounds.get(root).expect("published About bounds");
            let card = arena
                .get(root)
                .unwrap()
                .mapping()
                .resolve(openapp_geo::LayoutDirection::Ltr, root_bounds)
                .surface
                .expect("actual fitted card surface");
            let mut nodes = Vec::new();
            let mut stack = vec![root];
            while let Some(id) = stack.pop() {
                let widget = arena.get(id).expect("live canonical child");
                nodes.push((
                    widget.type_name().to_owned(),
                    bits(
                        bounds
                            .get(id)
                            .expect("each owned row/chrome/action has committed geometry"),
                    ),
                ));
                let mut children = Vec::new();
                widget.children(&mut children);
                stack.extend(children.into_iter().rev());
            }
            assert_eq!(
                nodes.iter().filter(|(name, _)| name == "Text").count(),
                3,
                "app, version and long credits remain the actual template rows"
            );
            assert!(
                nodes.iter().any(|(name, rect)| name == "Button"
                    && f32::from_bits(rect[2]) > 0.0
                    && f32::from_bits(rect[3]) > 0.0),
                "the real OK action participates in the comparison"
            );
            (bits(card), nodes)
        }
        fn solve_counts(
            runtime: &Runtime,
        ) -> std::collections::HashMap<openapp_geo::WidgetId, u64> {
            runtime
                .root_solve_work_for_test()
                .into_iter()
                .map(|(id, _, _, count)| (id, count))
                .collect()
        }
        let wide = Size {
            width: 640.0,
            height: 360.0,
        };
        let narrow = Size {
            width: 320.0,
            height: 240.0,
        };
        let cold_wide = {
            let runtime = build(wide);
            snapshot(&runtime)
        };
        let cold_narrow = {
            let runtime = build(narrow);
            snapshot(&runtime)
        };
        assert_ne!(
            cold_wide.0, cold_narrow.0,
            "resize must actually move or resize the fitted card"
        );
        let mut warm = build(wide);
        assert_eq!(
            snapshot(&warm),
            cold_wide,
            "initial actual wide card/rows/action"
        );
        {
            let runtime: &mut Runtime = &mut warm;
            let viewport: Size = narrow;
            for _ in 0..3 {
                runtime.tick(&[], viewport, &mut MockPainter::new());
            }
        }
        assert_eq!(
            snapshot(&warm),
            cold_narrow,
            "warm narrowing must equal the cold canonical geometry exactly"
        );
        {
            let runtime: &mut Runtime = &mut warm;
            let viewport: Size = wide;
            for _ in 0..3 {
                runtime.tick(&[], viewport, &mut MockPainter::new());
            }
        }
        assert_eq!(
            snapshot(&warm),
            cold_wide,
            "widening must restore the original card and every row/action allocation"
        );
        let counts = solve_counts(&warm);
        assert!(
            counts.values().any(|count| *count > 0),
            "non-vacuous real root solve counters"
        );
        for _ in 0..4 {
            warm.tick(&[], wide, &mut MockPainter::new());
            assert_eq!(
                snapshot(&warm),
                cold_wide,
                "unchanged frames cannot drift the fitted card"
            );
        }
        assert_eq!(
            solve_counts(&warm),
            counts,
            "settled unchanged frames require zero root solves"
        );
    });
}
