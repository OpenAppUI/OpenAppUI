//! BEHAVIORAL witness — openapp-paint airtight FIX wave, card C-icon: the
//! `Icon` SVG walker is CORRECT at three previously-broken points, plus the
//! coverage tail of the walker (group opacity / group transform / stroke /
//! gradient re-emission). Every assertion reads a REAL pixel buffer back from
//! the production cached-rasterize path
//! ([`openapp_paint::Icon::rasterize_to_rgba_for_test`]) or the documented
//! [`openapp_paint::IconError`] contract — NEVER a source-string grep — so a
//! band-aid cannot green them.
//!
//! # The three fixed bugs (each RED on the pre-fix walker)
//!
//!   * **icon-render-1 (visibility gate).** usvg keeps a
//!     `visibility="hidden"`/`"collapse"` path in the tree WITH its fill/stroke
//!     (`path.is_visible() == false`, `path.fill().is_some()`). The pre-fix
//!     `draw_path` filled every reached path → a hidden-but-filled rect still
//!     painted device pixels. FIX: gate the draw on `path.is_visible()`.
//!     Pinned by [`hidden_path_paints_nothing`] +
//!     [`hidden_group_child_paints_nothing`] (the inherited-visibility case —
//!     usvg flattens `<g visibility="hidden">` down to a normal group whose
//!     child paths each carry `is_visible() == false`).
//!
//!   * **icon-render-2 (clip-path / mask ARE applied).** The walker reads
//!     `Group::clip_path()` / `Group::mask()` and honors them: clipped geometry
//!     is confined to the clip region and masked geometry is multiplied by the
//!     mask's luminance/alpha. The behavioral pin is
//!     [`group_clip_path_clips_child_geometry`]: a group `clip-path` that clips
//!     away the right half leaves that right-half pixel transparent. (Fuller
//!     clip/mask + gradient/pattern pixel witnesses live in
//!     `behav_paint_icon_clip_mask_gradient.rs`.)
//!
//!   * **icon-render-3 (empty-geometry walk).** `from_tree` rejected only a
//!     literally-childless root, so `<svg><g></g></svg>` (a bare empty group),
//!     nested empty groups, and an Image/Text-only tree all passed the shallow
//!     check yet rasterize fully transparent — contradicting the
//!     `IconError::Empty` rustdoc ("parsed but nothing to draw"). FIX: a
//!     recursive "has any renderable Path geometry" walk. Pinned by
//!     [`empty_geometry_trees_are_rejected`].
//!
//! # Coverage tail (icon.rs was ~75%): the walker branches the p61-11 witness
//! never exercised — group opacity (`save_layer_alpha_f`), group transform,
//! stroke rendering, and the gradient fill path.
//!
//! # AP#18 revert-replay (verified by a scratch revert + rerun, then restored)
//!
//!   (a) Revert the `path.is_visible()` gate (draw every reached path) →
//!       [`hidden_path_paints_nothing`] + [`hidden_group_child_paints_nothing`]
//!       re-RED (the hidden fill paints pixels again).
//!   (b) Revert the recursive empty-geometry walk to the shallow
//!       `children().is_empty()` check → [`empty_geometry_trees_are_rejected`]
//!       re-REDs (the bare/nested-empty/image-only trees parse to `Ok`).
//!
//! Runs with `--features __test-support` (pins skia + exposes the
//! `rasterize_to_rgba_for_test` readback).

#![forbid(unsafe_code)]

use openapp_paint::{Color, Icon, IconError};

/// Count pixels whose alpha channel is non-zero (canonical RGBA8 readback:
/// `[R, G, B, A]` per pixel, Unpremul). The surface is cleared transparent, so
/// a non-zero alpha is exactly a pixel the icon actually covered.
fn non_transparent_count(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4).filter(|px| px[3] != 0).count()
}

/// A baseline visible green-filled rect (the control: it MUST paint).
const VISIBLE_RECT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

// ─────────────────────────────────────────────────────────────────────────
// icon-render-1: visibility gate
// ─────────────────────────────────────────────────────────────────────────

/// A `visibility="hidden"` filled rect must paint ZERO pixels. usvg retains the
/// path WITH its fill but reports `is_visible() == false`; the pre-fix walker
/// ignored that and filled it. RED pre-fix (count > 0).
#[test]
fn hidden_path_paints_nothing() {
    // Control: the SAME shape WITHOUT the hidden attribute paints real pixels,
    // so a zero count below cannot be a degenerate "nothing renders at all".
    let visible = Icon::template(VISIBLE_RECT).expect("parse visible control");
    let (_, _, vis_rgba) = visible
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize visible control");
    assert!(
        non_transparent_count(&vis_rgba) > 0,
        "control: a visible filled rect must paint pixels"
    );

    let hidden_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <rect x="10" y="10" width="80" height="80" fill="#00C800" visibility="hidden"/>
    </svg>"##;
    let hidden = Icon::template(hidden_svg).expect("parse hidden-rect SVG");
    let (_, _, h_rgba) = hidden
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize hidden-rect SVG");
    assert_eq!(
        non_transparent_count(&h_rgba),
        0,
        "a visibility=hidden filled rect must paint ZERO pixels (the walker must \
         consult path.is_visible())"
    );

    // `visibility="collapse"` is the same render-disabling state in usvg.
    let collapse_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <rect x="10" y="10" width="80" height="80" fill="#00C800" visibility="collapse"/>
    </svg>"##;
    let collapsed = Icon::template(collapse_svg).expect("parse collapse-rect SVG");
    let (_, _, c_rgba) = collapsed
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize collapse-rect SVG");
    assert_eq!(
        non_transparent_count(&c_rgba),
        0,
        "a visibility=collapse filled rect must paint ZERO pixels"
    );
}

/// `<g visibility="hidden">` over a filled rect: usvg propagates the hidden
/// visibility down (the group becomes a normal group; the child path reports
/// `is_visible() == false`). The path-level gate must catch this too. RED
/// pre-fix.
#[test]
fn hidden_group_child_paints_nothing() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <g visibility="hidden">
        <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
      </g>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse hidden-group SVG");
    let (_, _, rgba) = icon
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize hidden-group SVG");
    assert_eq!(
        non_transparent_count(&rgba),
        0,
        "a filled rect inside <g visibility=hidden> must paint ZERO pixels"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// icon-render-2: clip/mask are documented v0.1 DEFERRALS
// ─────────────────────────────────────────────────────────────────────────

/// A group `clip-path` is HONORED: geometry outside the clip region is removed.
/// The clipPath keeps only the left half; the right-half pixel the clip removes
/// must be transparent, while the left-half pixel inside both the rect and the
/// clip stays painted. Pinned via the real pixel buffer (not a source grep).
#[test]
fn group_clip_path_clips_child_geometry() {
    // clipPath keeps only x in [0,50] of the 100-unit viewBox (the LEFT half);
    // the rect spans x in [10,90]. With the clip honored, the right portion
    // (x > 50) is clipped away (transparent) and the left portion still paints.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <defs><clipPath id="c"><rect x="0" y="0" width="50" height="100"/></clipPath></defs>
      <g clip-path="url(#c)">
        <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
      </g>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse clip-path SVG");
    let (w, h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize clip-path SVG");
    assert_eq!((w, h), (100, 100), "device buffer 100x100 @1.0");

    // Sample a pixel deep in the RIGHT half (x ~ 70, well past the clip's x=50
    // boundary and inside the rect's [10,90] span) and a control in the LEFT
    // half (x ~ 30). With the clip honored the left stays opaque, the right is
    // clipped to transparent.
    let sample = |x: u32, y: u32| -> u8 {
        let i = ((y * w + x) as usize) * 4;
        rgba[i + 3]
    };
    assert!(
        sample(30, 50) != 0,
        "left-half pixel must be painted (inside the rect and the clip region)"
    );
    assert_eq!(
        sample(70, 50),
        0,
        "clip-path must be honored: the right-half pixel outside the clipPath \
         region must be clipped to transparent"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// icon-render-3: empty-geometry walk
// ─────────────────────────────────────────────────────────────────────────

/// Trees with no renderable Path geometry must be `Err(IconError::Empty)`, and
/// a tree with a real Path must be `Ok`. The bare-empty-group / nested-empty /
/// Image-only cases are RED pre-fix (they pass the shallow
/// `children().is_empty()` check yet rasterize fully transparent).
#[test]
fn empty_geometry_trees_are_rejected() {
    fn assert_empty(svg: &str, label: &str) {
        match Icon::template(svg) {
            Err(IconError::Empty) => {}
            Err(other) => panic!("{label}: expected IconError::Empty, got Err({other:?})"),
            Ok(_) => {
                panic!("{label}: expected Err(IconError::Empty), got Ok (no geometry to draw)")
            }
        }
    }

    // <svg></svg> — still Empty (already handled; the regression guard).
    assert_empty(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"></svg>"##,
        "empty <svg>",
    );
    // Bare empty group — the headline pre-fix gap (root has a child group).
    assert_empty(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><g></g></svg>"##,
        "bare <g></g>",
    );
    // Nested empty groups — the recursion must descend.
    assert_empty(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><g><g></g></g></svg>"##,
        "nested empty groups",
    );
    // Image-only tree — no Path geometry (Image is out of the icon scope).
    assert_empty(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><image x="0" y="0" width="10" height="10" href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="/></svg>"##,
        "image-only tree",
    );

    // A real filled rect MUST still be Ok (the recursion finds the Path).
    let real = Icon::template(VISIBLE_RECT);
    assert!(
        real.is_ok(),
        "a tree with a real filled Path must be Ok, got {:?}",
        real.err()
    );

    // A Path nested several groups deep MUST be Ok (the recursion must descend
    // to find it — a non-recursive deep check would wrongly reject this).
    let deep = Icon::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><g><g><rect x="10" y="10" width="80" height="80" fill="#00C800"/></g></g></svg>"##,
    );
    assert!(
        deep.is_ok(),
        "a Path nested two groups deep must be Ok, got {:?}",
        deep.err()
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Coverage tail: walker branches the p61-11 witness never exercised.
// ─────────────────────────────────────────────────────────────────────────

/// Group opacity (`save_layer_alpha_f` branch): `<g opacity="0.5">` over an
/// opaque fill must produce semi-transparent covered pixels (alpha well below
/// the fully-opaque control), proving the layer-alpha composite ran.
#[test]
fn group_opacity_halves_coverage_alpha() {
    let opaque = Icon::template(VISIBLE_RECT).expect("parse opaque control");
    let (ow, oh, o_rgba) = opaque
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize opaque");
    let oc = (((oh / 2) * ow + ow / 2) as usize) * 4;
    let opaque_a = o_rgba[oc + 3];
    assert!(
        opaque_a > 200,
        "control centre must be ~opaque (a={opaque_a})"
    );

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <g opacity="0.5">
        <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
      </g>
    </svg>"##;
    let faded = Icon::template(svg).expect("parse faded-group SVG");
    let (fw, fh, f_rgba) = faded
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize faded-group");
    let fc = (((fh / 2) * fw + fw / 2) as usize) * 4;
    let faded_a = f_rgba[fc + 3];

    assert!(faded_a > 0, "faded centre must still be partly covered");
    assert!(
        faded_a < opaque_a,
        "group opacity 0.5 must reduce centre alpha below the opaque control \
         (opaque a={opaque_a}, faded a={faded_a})"
    );
    // ~half (generous band for premul/round-trip): clearly between fully
    // transparent and fully opaque, centred on ~127.
    assert!(
        (90..=180).contains(&faded_a),
        "group opacity 0.5 centre alpha must be ~half (got {faded_a})"
    );
}

/// Group transform (`apply_transform` branch): `<g transform="translate(...)">`
/// must MOVE the painted geometry. The covered bounding box of a translated
/// rect must shift versus the untranslated control.
#[test]
fn group_transform_translates_geometry() {
    fn left_edge(rgba: &[u8], w: u32, h: u32) -> Option<u32> {
        for x in 0..w {
            for y in 0..h {
                if rgba[((y * w + x) as usize) * 4 + 3] != 0 {
                    return Some(x);
                }
            }
        }
        None
    }

    let base = Icon::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><rect x="0" y="0" width="20" height="20" fill="#00C800"/></svg>"##,
    )
    .expect("parse base");
    let (bw, bh, b_rgba) = base
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize base");
    let base_left = left_edge(&b_rgba, bw, bh).expect("base has coverage");

    let moved = Icon::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><g transform="translate(40,0)"><rect x="0" y="0" width="20" height="20" fill="#00C800"/></g></svg>"##,
    )
    .expect("parse moved");
    let (mw, mh, m_rgba) = moved
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize moved");
    let moved_left = left_edge(&m_rgba, mw, mh).expect("moved has coverage");

    assert!(
        moved_left >= base_left + 30,
        "group transform translate(40,0) must shift the left edge right \
         (base_left={base_left}, moved_left={moved_left})"
    );
}

/// Stroke rendering (the `path.stroke()` branch of `draw_path`): an unfilled,
/// stroked path must paint pixels (the stroke), proving the stroke arm runs.
#[test]
fn stroked_path_paints_the_stroke() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <rect x="20" y="20" width="60" height="60" fill="none" stroke="#0000FF" stroke-width="8"/>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse stroked SVG");
    let (w, h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize stroked");
    let n = non_transparent_count(&rgba);
    assert!(
        n > 0,
        "a stroked (unfilled) rect must paint its stroke (got {n})"
    );

    // The CENTRE must be transparent (fill=none) but the BORDER opaque — proves
    // it is the stroke, not a fill, that painted.
    let centre = (((h / 2) * w + w / 2) as usize) * 4;
    assert_eq!(
        rgba[centre + 3],
        0,
        "fill=none: the centre of the stroked rect must be transparent"
    );
    // A pixel on the top border (y ~ 20) must be opaque-ish blue.
    let border = ((20u32 * w + w / 2) as usize) * 4;
    assert!(
        rgba[border + 3] != 0 && rgba[border + 2] > 120,
        "the stroke border must be painted in the authored blue \
         (rgba=({},{},{},{}))",
        rgba[border],
        rgba[border + 1],
        rgba[border + 2],
        rgba[border + 3],
    );
}

/// An UNTINTED gradient fill is re-emitted as a real gradient shader (covered
/// pixels whose colour VARIES across the ramp), not dropped. The SAME gradient
/// rect WITH a tint renders as the flat tint mask (the mask path collapses ALL
/// paints, including the gradient, to the tint colour). This exercises both the
/// gradient re-emission and the tint-wins branch.
#[test]
fn untinted_gradient_fill_renders_tinted_masks() {
    let gradient_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <defs>
        <linearGradient id="g"><stop offset="0" stop-color="#FF0000"/><stop offset="1" stop-color="#0000FF"/></linearGradient>
      </defs>
      <rect x="10" y="10" width="80" height="80" fill="url(#g)"/>
    </svg>"##;

    // Untinted: the gradient paints, and the colour actually varies red→blue
    // across the (objectBoundingBox, horizontal) ramp. The rect spans device
    // x in [10,90] @ 100px; sample a left and a right column inside it.
    let untinted = Icon::original(gradient_svg).expect("parse gradient (untinted)");
    let (uw, _uh, u_rgba) = untinted
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize gradient untinted");
    assert!(
        non_transparent_count(&u_rgba) > 0,
        "an untinted gradient fill must be re-emitted → it must paint pixels"
    );
    let at = |x: u32, y: u32| -> (u8, u8, u8, u8) {
        let i = ((y * uw + x) as usize) * 4;
        (u_rgba[i], u_rgba[i + 1], u_rgba[i + 2], u_rgba[i + 3])
    };
    let (lr, _lg, lb, la) = at(15, 50); // red end
    let (rr, _rg, rb, ra) = at(85, 50); // blue end
    assert!(la != 0 && ra != 0, "both gradient ends must be covered");
    assert!(
        lr > rr && rb > lb,
        "gradient must VARY across the ramp: red falls & blue rises left→right \
         — left=({lr},_,{lb}), right=({rr},_,{rb})"
    );

    // Tinted: the mask path takes ALL paints (gradient included) → flat tint.
    let tinted = Icon::original(gradient_svg)
        .expect("parse gradient (tinted)")
        .tint(Color::rgb(0xFF, 0x00, 0x00));
    let (tw, th, t_rgba) = tinted
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize gradient tinted");
    let tc = (((th / 2) * tw + tw / 2) as usize) * 4;
    assert!(
        t_rgba[tc + 3] != 0 && t_rgba[tc] > 200,
        "a TINTED gradient rect must render as the tint mask (the mask path takes \
         all paints) — centre rgba=({},{},{},{})",
        t_rgba[tc],
        t_rgba[tc + 1],
        t_rgba[tc + 2],
        t_rgba[tc + 3],
    );
}
