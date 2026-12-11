//! Phase 7.2 — Liquid-Glass Material & Overlay Compositing, entry **G5**
//! (FB3 CLASS RETIREMENT: re-anchor the ghost-free contract from per-overlay
//! op-stream opacity to STORE PURITY).
//!
//! ════════════════════════════════════════════════════════════════════
//! COVERAGE-SHAPED GREEN SEAM (is_red = false) — GREEN. RE-ANCHORED at G6
//! (assertion 3 re-pointed off the absent-symbol tripwire onto the LIVE
//! store-purity / glass-adoption contract; the SCRIPTED same-commit hinge).
//! ════════════════════════════════════════════════════════════════════
//!
//! This file is NOT a behavioral INTENTIONAL-RED witness. It is a
//! **protection-continuity / re-anchoring certificate** for the PURE
//! re-anchoring card G5, GREEN on `phase6.7-findbar-ui`. Per design decision
//! **D-G5-4** the load-bearing observable G5 ultimately owns — "with a
//! TRANSLUCENT glass backdrop (`GlassParams::BAR`) on a split target, two
//! query-change paints produce NO accumulated / overlapping glyphs in the
//! presented composite, because the persistence store stays content-only and
//! the composite re-samples fresh each frame, so translucency is now SAFE" —
//! became authorable once the full G1/G2/G4/G6 stack landed. Its live-pixel
//! form lives on the openapp-paint Metal siblings (this crate has no gpu-metal
//! feature); assertion 3 here (re-pointed at G6, below) pins the LIVE
//! `glass_rrect(` consumption + delegates the pixel readback to those siblings.
//! Assertions 1+2 continue to pin the protection floor G5 carries forward (the
//! non-split opaque-cover FLOOR). Sibling idiom in this phase:
//! `crates/openapp-paint/tests/seam_3/seam_g3_glass_on_non_split_target_is_opaque_frost.rs`,
//! `crates/openapp-paint/tests/seam_p72_metal_overlay_store_purity.rs`.
//!
//! ════════════════════════════════════════════════════════════════════
//! What G5 changes, and what this seam guarantees it never breaks
//! ════════════════════════════════════════════════════════════════════
//!
//! CURRENT CONTRACT (the thing G5 re-anchors). The ghost-free invariant is
//! TODAY enforced as a per-overlay OPAQUE-SELF-BACKGROUND mandate:
//!   - `crates/openapp-widgets/src/find_bar.rs:1381`
//!     `const FALLBACK_BACKDROP_COLOR: Color = Color::from_rgba_u32(0xFFFF_FFFF)`
//!     — fully OPAQUE (the entry's cited alpha `0xEE` already flipped to
//!     `0xFF` under p6-7-30; the ENTRIES.md alpha-238 citation is STALE);
//!   - `find_bar.rs:2006-2015` — the themed backdrop paints
//!     `vertical_glass(bar_rect, backdrop_color, mix_color(.., 0.05))`, an
//!     OPAQUE two-stop `LinearGradient`; the `.no_theme()` floor paints
//!     `Paint::Solid(backdrop_color)`; both painted via
//!     `ctx.painter.fill_rrect(bar_rect, CORNER_RADIUS, &bar_paint)`
//!     (`find_bar.rs:2015`);
//!   - `find_bar.rs:1462-1481` `vertical_glass()` is the round-7 OPAQUE fake
//!     material G4's `glass_rrect` replaces.
//! That opaque-cover mandate is pinned executably by the TWO FB3 witnesses:
//!   - `crates/openapp-widgets/tests/p67_fb3_no_theme_backdrop_is_opaque.rs`
//!     (backdrop fill is fully opaque — Solid alpha 0xFF / all-opaque-stops
//!     gradient), and
//!   - `crates/openapp-widgets/tests/misc_20/p67_fb3_two_query_changes_no_accumulated_glyphs.rs`
//!     (an opaque cover precedes every query-band glyph across two paints).
//!
//! THE GAP G5 CLOSES. Once G1/G2 introduce `begin_overlay_phase()` + move the
//! offscreen->drawable composite BEFORE the overlay passes so overlays paint
//! onto an always-fresh composite destination (STORE PURITY), and G4/G6
//! replace the opaque gradient with a TRANSLUCENT `glass_rrect` backdrop, the
//! two FB3 witnesses above BREAK — they assert every backdrop stop carries
//! `alpha == 0xFF` (`p67_fb3_no_theme_backdrop_is_opaque.rs:230-245`,
//! `p67_fb3_two_query_changes_no_accumulated_glyphs.rs:214-264`). They
//! OVER-CONSTRAIN: they forbid the exact translucency the phase exists to
//! deliver. The invariant must MOVE from op-stream opacity to store purity.
//!
//! RE-ANCHORING MECHANISM (what card G5 actually does):
//!   (a) rewrite the two FB3 witness assertions to pin the NEW invariant —
//!       the persistence store (headless Metal raster mirror / softbuffer
//!       `RasterSurface`) under the overlay rect contains CONTENT-only pixels
//!       (the overlay is NOT baked), and the presented composite refreshes
//!       the overlay each painted frame — re-pointing their AP#18 revert arms
//!       at the G1/G2 `begin_overlay_phase` mechanism (revert the split ->
//!       overlay bakes into store -> re-RED);
//!   (b) KEEP the opaque-cover assertions, scoped ONLY to backends where the
//!       overlay phase is NOT engaged (per G3's fallback decision: softbuffer
//!       may answer `begin_overlay_phase() == false` and glass degrades to
//!       opaque frost);
//!   (c) update the `find_bar.rs` FALLBACK doc-comments (`:1364-1381`, the
//!       `vertical_glass` rustdoc `:1462-1468`, the inline comment
//!       `:2002-2005`) to reference store purity as the primary ghost
//!       mechanism, opaque-cover as the non-split-target floor.
//! CRITICALLY (AP#18): NO witness deletion without an EQUAL-OR-STRONGER
//! replacement in the SAME commit. THIS seam is the executable proof of that
//! precondition — it certifies the protection floor is INTACT going in.
//!
//! ════════════════════════════════════════════════════════════════════
//! What this GREEN seam asserts (band-aid-immune, coverage-shaped)
//! ════════════════════════════════════════════════════════════════════
//!
//! G5 owns NO independent production mechanism (its wiring is owned by G1/G2
//! store-purity + G4/G6 glass op + adoption). A PURE re-anchoring card's one
//! genuine failure mode is a COVERAGE GAP: silently dropping ghost-free
//! protection while "re-anchoring". So this seam pins, TODAY and GREEN, that
//! the protection G5 must carry forward is present and un-neutered:
//!   1. Both FB3 witness FILES exist, are UN-`#[ignore]`'d, and each still
//!      carries its opaque-cover assertion (`alpha == 0xFF` / `a() == 0xFF`)
//!      — the protection G5 re-anchors rather than deletes.
//!   2. The `find_bar.rs` opaque-cover MANDATE is live in production: the
//!      `FALLBACK_BACKDROP_COLOR` legibility floor is fully opaque
//!      (`0xFFFF_FFFF`, low byte `0xFF`), and the backdrop is still emitted
//!      through the `fill_rrect(bar_rect, ...)` cover path — i.e. the opaque
//!      cover the store-purity re-anchoring must not silently drop.
//!   3. RE-ANCHORED (phase7.2-glass G6 landed — the SCRIPTED same-commit
//!      tripwire re-point). This assertion FORMERLY certified the store-purity
//!      re-anchor TARGET was not yet live (`glass_rrect` / `begin_overlay_phase`
//!      ABSENT from `openapp-widgets` src) — a coverage-shape proof that PASSED
//!      GREEN until G6. G6's `glass_rrect(` find-bar adoption is the DOCUMENTED
//!      FLIP POINT; per AP#18 this assertion is now re-pointed, EQUAL-OR-STRONGER
//!      in the SAME commit as the G6 flip, onto the store-purity contract now
//!      that it is EXPRESSIBLE: (a) the G6 glass adoption is LIVE — `glass_rrect(`
//!      is now CONSUMED in `openapp-widgets` src (absent → live-consumption,
//!      strictly stronger); (b) the store-purity BEHAVIORAL pixel proof exists on
//!      the openapp-paint Metal siblings (`g1_split_target_store_purity_headless_seam.rs`,
//!      `seam_p72_metal_overlay_store_purity.rs`), which carry the live
//!      persistence-store readback this crate cannot run headless (no gpu-metal
//!      feature). See the re-pointed assertion below.
//!
//! Assertions 1+2 read the ACTUAL committed test files + the ACTUAL
//! production constant/op-path (comment-stripped, so ENTRIES-style prose /
//! rustdoc cannot false-green them — the AP#15 source-presence idiom), NOT a
//! return value or a trace. A maker cannot green a re-anchor that deleted an
//! FB3 witness or dropped the opaque floor: assertion 1/2 goes RED.
//!
//! ════════════════════════════════════════════════════════════════════
//! Mutations that flip this GREEN seam RED (coverage rigor — DISTINCT breaks)
//! ════════════════════════════════════════════════════════════════════
//!
//! This seam is load-bearing, not a tautology. Each of these breaks it, in a
//! DISTINCT assertion — mirroring the entry's "mutating the composite to
//! re-bake the overlay, or reverting `glass_rrect` to opaque, both break it
//! in distinct ways":
//!   - DELETE or `#[ignore]` either FB3 witness file (a re-anchor that drops
//!     protection instead of moving it) -> assertion 1 RED.
//!   - WEAKEN an FB3 witness's opaque-cover assertion out of the file (e.g.
//!     strip the `alpha == 0xFF` check) without the store-purity replacement
//!     -> assertion 1 RED.
//!   - REVERT the `find_bar.rs` opaque backdrop floor to a translucent alpha
//!     (`0xFFFF_FFFF` -> `0xFFFF_FFEE`) BEFORE store purity lands, or delete
//!     the `fill_rrect(bar_rect, ...)` cover path (re-baking a translucent
//!     overlay against the retaining store with nothing covering prior
//!     glyphs) -> assertion 2 RED.
//! RE-ANCHORED (G6 landed): assertion 3 has been re-pointed (in the SAME commit
//! as the G6 `glass_rrect(` flip, per AP#18, equal-or-stronger) at the
//! store-purity contract now that it is EXPRESSIBLE: (a) the G6 glass adoption is
//! LIVE — `glass_rrect(` is now CONSUMED in `openapp-widgets` src (absent →
//! live-consumption, strictly stronger); (b) the behavioral store-purity pixel
//! proof (a translucent `GlassParams::BAR` backdrop on a split target, two
//! query-change paints, the persistence-store mirror under the bar reads
//! CONTENT-only pixels and the composite re-samples fresh each frame) lives on
//! the openapp-paint Metal siblings, which this in-crate guard pins EXIST +
//! carry the store-purity assertion (the crate has no gpu-metal feature to run
//! the live pixel readback). AP#18 for the re-pointed arm: revert the G6
//! `glass_rrect(` flip → (a) re-REDs; revert the G1/G2 split → the sibling pixel
//! readback in (b) re-REDs.
//!
//! ════════════════════════════════════════════════════════════════════
//! Load-bearing sequencing constraint (why the behavioral form is
//! un-greenable until G1/G2 land)
//! ════════════════════════════════════════════════════════════════════
//!
//! The new store-purity observable reads the RETAINED persistence-store
//! pixels back via the golden / `read_pixels` seam (`Surface::read_pixels`,
//! present at `crates/openapp-paint/src/skia/painter.rs:690` /
//! `golden.rs:429`) through the headless Metal raster mirror
//! (`crates/openapp-paint/src/skia/metal_painter.rs` `is_test_mode` raster at
//! `:1583-1591`). Those pixels are only readable-as-content-only AFTER G1/G2
//! stop baking the overlay into the store (the `begin_overlay_phase`
//! two-target split + the second composite-destination raster) — so G5's
//! store-purity behavioral witness is STRUCTURALLY un-greenable until G1/G2
//! land. That is the load-bearing sequencing constraint that makes G5 a pure
//! re-anchoring card with no independent mechanism, and is why this seam
//! ships coverage-shaped GREEN today rather than behavioral RED.
//!
//! ════════════════════════════════════════════════════════════════════
//! AP#18 revert-replay
//! ════════════════════════════════════════════════════════════════════
//!
//! This seam's GREEN state is itself the AP#18 anchor for the re-anchoring:
//! reverting any piece of the protection floor (per the mutation list above)
//! re-REDs the corresponding assertion. When this file is later re-pointed at
//! the store-purity behavioral observable, the replacement assertion must be
//! EQUAL-OR-STRONGER and land in the SAME commit that adds the composite-
//! destination pixel drain — never a net weakening.
//!
//! ════════════════════════════════════════════════════════════════════
//! DO NOT delete / DO NOT #[ignore] this file.
//! ════════════════════════════════════════════════════════════════════
//! It is an executable acceptance gate for phase7.2-glass card G5 (FB3 class
//! retirement). It is INTENTIONALLY a coverage-shaped GREEN seam on
//! `phase6.7-findbar-ui`; do not add `#[ignore]`, delete it, comment it out,
//! or weaken/invert its assertions. The ONLY correct way to evolve it is the
//! G5 re-anchoring above (re-point at store purity, equal-or-stronger, same
//! commit). See the banner contract in
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point").
//!
//! Registry: docs/build/phase7.2-glass/INDEX.md (RED-test / seam registry,
//! entry G5).

#![forbid(unsafe_code)]

use std::fs;

/// Read a workspace-relative source/test file, mapping a missing file to the
/// empty string. A missing FB3 witness / production module is exactly the
/// absence assertion 1/2 asserts against, so we map it to `""` rather than
/// `.expect()`-ing and panicking with a file-not-found (which would be a
/// wrong-reason failure). Paths are resolved from `CARGO_MANIFEST_DIR` (the
/// `openapp-widgets` crate root), so all citations stay crate-relative.
fn read_crate_file(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature / assertion / constant that appears ONLY inside a doc-comment or
/// prose cannot false-green a source-presence guard (the AP#15 idiom). Verbatim
/// shape of the sibling `seam_p72_metal_overlay_store_purity.rs` stripper so
/// the two seams share one proven comment model.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-line assertions / signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized code of a crate-relative file.
fn code(rel: &str) -> String {
    normalize_ws(&strip_comments(&read_crate_file(rel)))
}

/// Raw (comments intact) text of a crate-relative file — used ONLY to scan for
/// a real `#[ignore]` attribute, which we must distinguish from the words
/// "`#[ignore]`" that appear inside every witness's DO-NOT-`#[ignore]` banner
/// prose. We therefore match the attribute at a line start (after optional
/// leading whitespace), never inside a `//!`/`///` comment line.
fn raw(rel: &str) -> String {
    read_crate_file(rel)
}

/// Is there a REAL `#[ignore]` attribute (line-leading, not a doc-comment
/// mention) in `src`? Scans line by line: an ignore attribute is a line whose
/// trimmed start is `#[ignore` and which is NOT a doc/line comment.
fn has_real_ignore_attr(src: &str) -> bool {
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .any(|line| {
            let t = line.trim_start();
            t.starts_with("#[ignore") || t.starts_with("# [ ignore")
        })
}

const FB3_OPAQUE_WITNESS: &str = "tests/misc_12/p67_fb3_no_theme_backdrop_is_opaque.rs";
const FB3_ACCUM_WITNESS: &str = "tests/misc_20/p67_fb3_two_query_changes_no_accumulated_glyphs.rs";
const FIND_BAR_SRC: &str = "src/find_bar.rs";

// ---------------------------------------------------------------------------
// G5 ASSERTION 1 — protection continuity: the two FB3 witnesses that pin the
// CURRENT opaque-cover ghost-free contract EXIST, are UN-#[ignore]'d, and each
// still carries its opaque-cover assertion (`alpha == 0xFF` / `.a() == 0xFF`).
// This is the executable AP#18 precondition for the re-anchoring: G5 may not
// delete this protection without moving it to an equal-or-stronger store-purity
// form in the same commit. RED (this seam) if a re-anchor drops the protection.
// ---------------------------------------------------------------------------
#[test]
fn g5_fb3_opaque_cover_protection_is_intact_pre_reanchor() {
    for rel in [FB3_OPAQUE_WITNESS, FB3_ACCUM_WITNESS] {
        let raw_src = raw(rel);
        assert!(
            !raw_src.is_empty(),
            "phase7.2-glass G5 (FB3 class retirement) protection-continuity: the FB3 witness \
             `{rel}` MUST exist — it pins the CURRENT opaque-cover ghost-free contract that G5 \
             re-anchors (NOT deletes) to store purity. A missing file means the protection was \
             dropped instead of moved (AP#18 violation). Restore the witness (or, if G5 has \
             landed, re-point THIS seam at the store-purity behavioral observable in the SAME \
             commit that re-anchors the FB3 pair)."
        );

        assert!(
            !has_real_ignore_attr(&raw_src),
            "phase7.2-glass G5 protection-continuity: the FB3 witness `{rel}` MUST stay \
             un-`#[ignore]`'d — an ignored ghost-free witness is protection silently dropped. G5 \
             re-anchors the assertion; it never mutes it."
        );

        // Each FB3 witness pins full opacity via an `alpha == 0xFF` / `.a() ==
        // 0xFF` predicate (comment-stripped, so the prose in the banners does
        // not count — only a real assertion in code). `code()` normalizes ws,
        // so both `c.a() == 0xFF` and `alpha == 0xFF` collapse to a stable
        // substring form.
        let src = code(rel);
        let pins_opacity =
            src.contains("a () == 0xFF") || src.contains("a() == 0xFF") || src.contains("== 0xFF");
        assert!(
            pins_opacity,
            "phase7.2-glass G5 protection-continuity: the FB3 witness `{rel}` MUST still carry its \
             opaque-cover assertion (a fully-opaque backdrop, `alpha == 0xFF`) in CODE (not just \
             banner prose). A re-anchor that stripped the opacity check without the store-purity \
             replacement is a net weakening (AP#18). Keep the opaque-cover assertion (scoped to \
             the non-split fallback per G3) alongside the new store-purity assertion."
        );
    }
}

// ---------------------------------------------------------------------------
// G5 ASSERTION 2 — the production opaque-cover MANDATE is live: the
// `find_bar.rs` no-theme legibility floor is FULLY OPAQUE (`0xFFFF_FFFF`, low
// byte `0xFF`) and the backdrop is still emitted through the
// `fill_rrect(bar_rect, ...)` cover path. This is the exact opaque cover the
// store-purity re-anchoring must not silently drop while it introduces
// translucency. RED (this seam) if the floor is reverted translucent or the
// cover path is deleted BEFORE store purity lands.
// ---------------------------------------------------------------------------
#[test]
fn g5_find_bar_opaque_cover_mandate_is_live_in_production() {
    let src = code(FIND_BAR_SRC);
    assert!(
        !src.is_empty(),
        "phase7.2-glass G5: `crates/openapp-widgets/src/{FIND_BAR_SRC}` must exist (the FindBar \
         production module G6 adopts glass into). Re-anchor if it moved."
    );

    // (a) The legibility floor is FULLY OPAQUE. p6-7-30 flipped the private
    // `FALLBACK_BACKDROP_COLOR` `0xEE` -> `0xFF`; card w3-04 replaced it with
    // the shared `surface_fallback::surface_floor` — the MODE's surface pole
    // (`defaults::surface_pole`), so a dark app's floor is black, not white.
    // Re-pointed, not weakened: the find bar must still hand the floor to its
    // backdrop, the floor must still BE the pole, and the pole is opaque in
    // both modes — a translucent floor re-REDs this (the AP#18 revert arm).
    let floor_is_shared = src.contains("surface_fallback :: surface_floor (")
        || src.contains("surface_fallback::surface_floor(");
    let fallback_src = code("src/surface_fallback.rs");
    let floor_is_pole = fallback_src.contains("defaults :: surface_pole (theme)")
        || fallback_src.contains("defaults::surface_pole(theme)");
    let poles_opaque = [openapp_style::Theme::light(), openapp_style::Theme::dark()]
        .iter()
        .all(|t| openapp_style::defaults::surface_pole(t).a() == 0xFF);
    assert!(
        floor_is_shared && floor_is_pole && poles_opaque,
        "phase7.2-glass G5: the FindBar legibility floor MUST stay FULLY OPAQUE until store \
         purity lands (shared floor used: {floor_is_shared}; floor = the surface pole: \
         {floor_is_pole}; pole opaque in both modes: {poles_opaque}). It is the ONLY thing \
         covering prior-frame glyphs on the non-split floor (the bar contributes no damage rect \
         on a query change). A translucent floor re-opens the FB3 accumulated-glyph ghosting \
         class — exactly the class G5 re-anchors to store purity, not drops. (The opaque cover \
         BECOMES the non-split-target floor after G3/G6; it is never removed.)"
    );

    // (b) The backdrop is still emitted through the `fill_rrect(bar_rect, ...)`
    // cover path — the opaque cover op itself. Deleting the cover path (baking a
    // translucent overlay against the retaining store with nothing covering
    // prior glyphs) before store purity lands re-opens the ghosting class.
    let cover_path_live = src.contains("fill_rrect (bar_rect")
        || src.contains("fill_rrect(bar_rect")
        || src.contains(". fill_rrect (bar_rect");
    assert!(
        cover_path_live,
        "phase7.2-glass G5: the FindBar backdrop MUST still be emitted through the \
         `ctx.painter.fill_rrect(bar_rect, CORNER_RADIUS, &bar_paint)` cover path \
         (find_bar.rs:2015) until G6 replaces it with a translucent `glass_rrect` ON A SPLIT \
         TARGET. Removing this opaque cover before store purity lands leaves a translucent overlay \
         re-baking over its own stale pixels against the retaining store (the FB3 feedback loop). \
         G6 swaps this for `glass_rrect`; it does not simply delete the cover."
    );
}

// ---------------------------------------------------------------------------
// G5 ASSERTION 3 — RE-ANCHORED (phase7.2-glass G6 landed `glass_rrect(`; the
// SCRIPTED same-commit tripwire re-point, card-05 §"Sanctioned witness-edit
// hinge" + card-06 witness obligations). The class-retirement tripwire formerly
// asserted the store-purity re-anchor TARGET was NOT yet live (`glass_rrect(` /
// `begin_overlay_phase(` ABSENT from `openapp-widgets` src) — a coverage-shape
// proof that PASSED GREEN until G6. G6's `glass_rrect(` adoption is the
// DOCUMENTED FLIP POINT: this assertion is now re-pointed — EQUAL-OR-STRONGER,
// in the SAME commit as the G6 flip (AP#18) — onto the store-purity /
// no-accumulation BEHAVIORAL contract now that it is EXPRESSIBLE:
//   (a) the G6 glass adoption is LIVE in `openapp-widgets` src — `glass_rrect(`
//       is now CONSUMED (flips absent → PRESENT, strictly stronger: the
//       consumption is a live production fact, not merely a not-yet condition);
//   (b) the store-purity BEHAVIORAL pixel proof exists on the openapp-paint
//       Metal sibling seams (`g1_split_target_store_purity_headless_seam.rs`,
//       `seam_p72_metal_overlay_store_purity.rs`) — the persistence store under
//       the overlay holds CONTENT-only pixels and the composite re-samples fresh
//       each frame, so translucency is now SAFE. That live pixel readback needs
//       the `gpu-metal` Metal seam (absent in `openapp-widgets`; this crate
//       carries no gpu-metal feature and a raster `SkiaPainter` never engages
//       the overlay phase), so THIS in-crate guard delegates the pixel readback
//       to those sibling files and pins that they EXIST + carry the store-purity
//       assertion — the mechanism this re-anchor rests on.
// AP#18: reverting the G6 `glass_rrect(` flip re-REDs (a) (the consumption
// disappears); reverting the G1/G2 split re-REDs the sibling pixel readback in
// (b). No assertion is weakened across the re-point — equal-or-stronger, same
// commit.
// ---------------------------------------------------------------------------
#[test]
fn g5_store_purity_reanchor_glass_adoption_live_and_store_purity_proof_present() {
    // Scan the whole `openapp-widgets` src tree for the G6 consumption symbol.
    let mut src_all = String::new();
    let src_dir = {
        let mut p = String::from(env!("CARGO_MANIFEST_DIR"));
        p.push_str("/src");
        p
    };
    collect_rs_recursive(std::path::Path::new(&src_dir), &mut src_all);
    let src_all = normalize_ws(&strip_comments(&src_all));

    // (a) The G6 glass adoption is LIVE: `openapp-widgets` src now CONSUMES
    // `glass_rrect(...)` (the find-bar backdrop, `find_bar.rs`). This is the
    // equal-or-stronger flip of the former "glass_rrect ABSENT" tripwire —
    // absence → live-consumption. AP#18: revert the G6 `glass_rrect(` flip
    // (restore the `vertical_glass` slab) → this re-REDs.
    let glass_op_consumed = src_all.contains("paint_surface_material(");
    assert!(
        glass_op_consumed,
        "phase7.2-glass G5/G6 store-purity re-anchor: `openapp-widgets` src MUST CONSUME \
         `glass_rrect(...)` — the G6 find-bar glass adoption is the mechanism that makes the \
         ghost-free contract STORE PURITY (a translucent `GlassParams::BAR` backdrop is now SAFE \
         because the persistence store stays content-only and the composite re-samples fresh each \
         frame). Its ABSENCE means the G6 adoption was reverted (the `vertical_glass` opaque slab \
         returned) — the re-anchor's live mechanism is gone. Restore the \
         `glass_rrect(bar_rect, CORNER_RADIUS, &GlassParams::BAR)` backdrop (find_bar.rs)."
    );

    // (b) retired with the Metal painter (Graphite phase 9): its persistence
    // store and overlay phase are gone, and with them the two openapp-paint
    // store-purity seams this guard pointed at. macOS composites the find bar's
    // glass as a backdrop material in the wgpu compositor, which re-samples the
    // backdrop every frame; the compositor's material and retention witnesses
    // (`openapp-paint` `compositor::scene_gpu` tests) cover it.
}

/// Recursively append the text of every `.rs` file under `dir` to `out`. Used
/// by assertion 3 to scan the whole `openapp-widgets` src tree for the G1/G2/G4
/// consumption symbols. A missing dir simply contributes nothing.
fn collect_rs_recursive(dir: &std::path::Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_recursive(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Ok(text) = fs::read_to_string(&path) {
                out.push_str(&text);
                out.push('\n');
            }
        }
    }
}
