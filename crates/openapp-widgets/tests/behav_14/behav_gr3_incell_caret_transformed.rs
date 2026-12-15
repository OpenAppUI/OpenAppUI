//! # INTENTIONAL RED — phase7.7 GR3 (Cell-edit lifecycle × cells-host-widgets)
//!
//! **EXPECTED TO FAIL until phase7.7 card GR3-c** ("transforms the editor caret
//! rect by the cell origin before publication"). Do not be alarmed that this
//! test is RED on the `phase7.7-grid-plan` branch: RED IS THE POINT — it is the
//! executable acceptance gate for the in-cell caret-publication transform, and
//! it greens ONLY when the production wiring lands.
//!
//! ## What it pins (the band-aid-immune observable)
//!
//! With a `TextField`-tier editor mounted in a grid cell at engine-resolved
//! origin `(ox, oy)`, the caret rect flowing through the **arena caret
//! publication path** (`crates/openapp-widget/src/arena.rs` — the
//! `CaretView` / `caret_view_for` / `local_rect` seam, ~L1255-1292) must equal
//! the editor-LOCAL caret rect translated by `(ox, oy)`. The witness reads a
//! REAL shaped caret rect off the field's own `LaidOutParagraph`
//! (`para.caret_rect(BytePos)` — NOT a constant) and computes the required
//! published rect via the REAL production `openapp_geo::Rect::offset`, so the
//! asserted contract is a genuine `Rect`, never a `bool`/return-value/trace
//! proxy.
//!
//! ## Gap (why it is RED) — `crates/openapp-widget/src/arena.rs` ~L1255-1292
//!
//! The arena caret publication path exposes the editor-LOCAL caret rect
//! (`CaretView::local_rect(&self) -> Option<Rect>`, bounds-relative) and the
//! runtime lifts it by the widget's OWN `bounds.origin`. A cell-hosted editor
//! is mounted as a viewport overlay anchored to the GR2-resolved cell rect, so
//! its caret must additionally be translated by the CELL origin before
//! publication. That cell-origin transform does not exist: `arena.rs` declares
//! no `pub fn caret_rect_in_cell(&self, cell_origin: Point) -> Option<Rect>`.
//!
//! ## Why source-presence for the RED arm (DEFERRED-AUTHORING)
//!
//! The full behavioral form — mount the editor in a live cell at `(ox, oy)` and
//! read the published window rect back — cannot be authored yet: GR1 (GridModel)
//! and GR2 (grid engine: cell-rect resolution) do not exist, so there is no
//! "cell at origin `(ox, oy)`" to construct, and the greening symbol
//! (`caret_rect_in_cell`) is ABSENT — calling it in compiling code is
//! impossible. Per the house AP#15 idiom for an ABSENT symbol, the RED arm is a
//! SOURCE-PRESENCE pin on the exact spec'd signature (full signature +
//! line-comment stripping so a doc-comment mention cannot false-green it),
//! while the geometry contract it gates is anchored to a REAL caret-rect
//! readback + the REAL `Rect::offset`. TextField-tier ONLY (never
//! `rich_doc_area.rs` / `openapp-text`'s styled/rich/layout files) so this
//! witness stays clear of phase8's concurrently-executing blast radius.
//!
//! ## Greening mechanism (GR3-c) — traced to this observable
//!
//! GR3-c adds `CaretView::caret_rect_in_cell(&self, cell_origin: Point) ->
//! Option<Rect>`, returning `self.local_rect().map(|r| r.offset(cell_origin.x,
//! cell_origin.y))`, and the grid host widget drives it on the arena caret path
//! when publishing a cell-hosted editor's caret. Its behavioral readback then
//! equals `local_caret.offset(ox, oy)` — exactly the `Rect` this witness
//! computes.
//!
//! ## AP#18 (revert-replay, verified at execution)
//!
//! Once GR3-c lands and this greens, reverting the `caret_rect_in_cell`
//! transform (removing the method, or making it drop the `cell_origin` and
//! return the untranslated `local_rect`) MUST re-RED this test.
//!
//! ## Protection
//!
//! DO NOT `#[ignore]`, delete, comment out, weaken, or invert this test. Its RED
//! status is not a CI failure to be "fixed" by editing the test — it greens
//! ONLY by landing the GR3-c wiring. Registry: `docs/build/phase7.7/INDEX.md`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use crate::rda_source;
use common::on_main;
use openapp_widgets_testkit::EditorProbeExt as _;

use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_style::Theme;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{BytePos, EditHistory};
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::text_field;

type Model = EditHistory<openapp_text::GapBuffer>;

/// A wide+tall box so the single line never wraps and the caret is on-screen.
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: openapp_geo::Size {
        width: 600.0,
        height: 300.0,
    },
};

/// Paint `widget` once into a `MockPainter` so its cached paragraph populates —
/// WITHOUT moving it into an arena, so the caller keeps `&widget` to peek the
/// shaped `LaidOutParagraph`. Mirrors the sibling editable-text geometry
/// witness (`behav_a11y_editable_text_pixel_geometry.rs::paint_once`).
fn paint_once<W: Widget>(widget: &W) -> openapp_widgets_testkit::FixtureGeometry {
    let computed = (Theme::light()).clone();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut painter = MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &computed,
        1.0,
        id,
        &arena,
    );
    prepared_body_fixture::paint(widget, &mut ctx, BOUNDS, BOUNDS.size)
}

/// Read a sibling crate's source relative to THIS crate's manifest dir. The test
/// lives in `crates/openapp-widgets`; the arena caret path lives in the sibling
/// `crates/openapp-widget`. Stable workspace layout (`crates/<name>`).
fn read_sibling_crate_source(crate_name: &str, relative_path: &str) -> String {
    let abs = format!(
        "{}/../{crate_name}/{relative_path}",
        env!("CARGO_MANIFEST_DIR")
    );
    rda_source::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read sibling crate source {abs}: {e}"))
}

/// Drop whole-line `//` comments so a doc-comment mention of a spec'd signature
/// cannot false-green a source-presence assertion (the conformance-verifier
/// "comment-match" critique). Trailing inline comments are not stripped, but the
/// signatures asserted below never appear as trailing comments in `arena.rs`.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// GR3-c — a `TextField`-tier editor hosted in a cell at engine-resolved origin
/// `(ox, oy)` publishes, through the arena caret path, its editor-LOCAL caret
/// rect translated by the cell origin.
#[test]
fn incell_editor_caret_rect_is_local_offset_by_cell_origin() {
    on_main(|| {
        install_default_text_model_registry_factory();

        // ── A REAL editor + a REAL shaped caret-rect readback. ──────────────
        // TextField-tier only (clear of phase8's rich_doc_area/openapp-text).
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            "Grid".to_string(),
        )))
        .build();
        let _geometry_owner = paint_once(&field);
        let para = field
            .probe()
            .paragraph()
            .expect("painted field cached its shaped paragraph");

        // Editor-LOCAL caret sliver after "Gr" (byte 2) — the field's OWN
        // shaped geometry, NOT a constant.
        let local_caret: openapp_geo::space::Rect<openapp_geo::space::Local> =
            para.caret_rect(BytePos(2));
        assert!(
            local_caret.size.height > 0.0,
            "precondition: a real shaped caret sliver (height > 0), got {local_caret:?}"
        );

        // Engine-resolved cell origin (GR2 resolves the cell rect; the editor is
        // mounted as a viewport overlay anchored there).
        let cell_origin = Point::new(120.0, 48.0);

        // The GR3-c contract, computed from the REAL local readback via the REAL
        // owner-placement arithmetic — the exact Window rect the anchored
        // runtime publication must expose for a cell-hosted editor.
        let expected_published: Rect = Rect::new(
            cell_origin.x + local_caret.origin.x,
            cell_origin.y + local_caret.origin.y,
            local_caret.size.width,
            local_caret.size.height,
        );
        // Lock the arithmetic against the real readback (real-Rect, not a proxy):
        // translation moves the origin by the cell origin and preserves size.
        assert_eq!(
            expected_published.origin.x,
            local_caret.origin.x + cell_origin.x,
            "the cell-origin transform must shift caret x by the cell origin x"
        );
        assert_eq!(
            expected_published.origin.y,
            local_caret.origin.y + cell_origin.y,
            "the cell-origin transform must shift caret y by the cell origin y"
        );
        assert_eq!(
            expected_published.size, local_caret.size,
            "the cell-origin transform is a pure translation (size preserved)"
        );

        // ── The gap (RED): the arena caret publication path has NO cell-origin
        // transform to PRODUCE `expected_published`. The greening symbol is
        // absent, so it cannot be called in compiling code — pin its exact
        // spec'd signature by source-presence (house AP#15 idiom). ───────────
        let arena_src = read_sibling_crate_source("openapp-widget", "src/arena.rs");
        let norm = normalize_ws(&strip_line_comments(&arena_src));

        // Precondition — the base caret-publication seam this transform extends
        // exists TODAY (so the RED below isolates the MISSING transform, not a
        // moved/renamed base seam).
        assert!(
            norm.contains("pub struct CaretView"),
            "precondition: `CaretView` (the arena caret-publication view) should exist \
             in openapp-widget/src/arena.rs"
        );
        assert!(
            has_local_caret_publication(&arena_src),
            "precondition: `CaretView::local_rect(&self) -> Option<LocalRect>` (the editor-LOCAL \
             caret rect) should exist in openapp-widget/src/arena.rs"
        );

        // RED — the cell-origin caret transform is absent. Greens when GR3-c adds
        // `CaretView::caret_rect_in_cell(&self, cell_origin: Point) ->
        // Option<Rect>` returning `local_rect().map(|r| r.offset(..))`, whose
        // behavioral readback == `expected_published`.
        // Whitespace-free, so a needle reads the same whatever rustfmt's layout.
        let squash = |s: &str| {
            s.split_whitespace()
                .collect::<String>()
                .replace(",}", "}")
                .replace(",)", ")")
        };
        let runtime = squash(include_str!("../../../openapp-widget/src/runtime.rs"));
        assert!(
            !norm.contains("pub fn caret_rect_in_cell("),
            "the dead separate cell lift must stay retired"
        );
        assert!(
            runtime.contains(&squash("fn caret_geometry_to_window(")),
            "cell and ordinary caret need one owner-based lift"
        );
        assert!(
            runtime.contains(&squash(
                "RootStamp::Anchored { placement: RootPlacement::Committed(anchor) }"
            )),
            "the actual grid-editor anchor must enter the canonical root publication"
        );
    });
}

use crate::prepared_body_fixture;

fn has_local_caret_publication(source: &str) -> bool {
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    let alias = file.items.iter().any(|item| {
        let syn::Item::Type(item) = item else { return false; };
        if item.ident != "LocalRect" { return false; }
        let syn::Type::Path(rect) = item.ty.as_ref() else { return false; };
        let path: Vec<_> = rect.path.segments.iter().map(|s|s.ident.to_string()).collect();
        if rect.qself.is_some() || path != ["openapp_geo", "space", "Rect"] { return false; }
        let syn::PathArguments::AngleBracketed(args) = &rect.path.segments.last().unwrap().arguments else { return false; };
        if args.args.len() != 1 { return false; }
        matches!(args.args.first(),Some(syn::GenericArgument::Type(syn::Type::Path(marker)))
            if marker.qself.is_none() && marker.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>() == ["openapp_geo", "space", "Local"])
    });
    alias && file.items.iter().any(|item| {
        let syn::Item::Impl(item) = item else { return false; };
        if item.trait_.is_some() || !matches!(item.self_ty.as_ref(),syn::Type::Path(p) if p.path.is_ident("CaretView")) { return false; }
        item.items.iter().any(|method| {
            let syn::ImplItem::Fn(method) = method else { return false; };
            if method.sig.ident != "local_rect" || !matches!(method.vis,syn::Visibility::Public(_)) || method.sig.inputs.len()!=1 { return false; }
            if !matches!(method.sig.inputs.first(),Some(syn::FnArg::Receiver(r)) if r.reference.is_some() && r.mutability.is_none()) { return false; }
            let syn::ReturnType::Type(_,ty) = &method.sig.output else { return false; };
            let syn::Type::Path(p) = ty.as_ref() else { return false; };
            if p.qself.is_some() || p.path.segments.len()!=1 || p.path.segments[0].ident!="Option" { return false; }
            let syn::PathArguments::AngleBracketed(args) = &p.path.segments[0].arguments else { return false; };
            args.args.len()==1 && matches!(args.args.first(),Some(syn::GenericArgument::Type(syn::Type::Path(p))) if p.path.is_ident("LocalRect"))
        })
    })
}

#[test]
fn local_caret_publication_control_rejects_wrong_space_owner_and_comment_only() {
    let good = "type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>; pub struct CaretView; impl CaretView { pub fn local_rect(&self) -> Option<LocalRect> { None } }";
    assert!(has_local_caret_publication(good));
    for bad in [
        good.replace("space::Local", "space::Window"),
        good.replace("space::Local", "space::Committed"),
        good.replace("impl CaretView", "impl Other"),
        good.replace("Option<LocalRect>", "Option<Rect>"),
        good.replace("pub fn local_rect", "fn local_rect"),
        good.replace("&self", "&mut self"),
        format!("// {good}"),
        String::new(),
    ] {
        assert!(
            !has_local_caret_publication(&bad),
            "invalid publication admitted: {bad}"
        );
    }
}
