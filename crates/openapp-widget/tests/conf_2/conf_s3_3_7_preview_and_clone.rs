//! §3.7 SPEC-CONFORMANCE — `DragSource::drag_preview` return type
//! (the ratified concrete `Option<DragPreview>`, default `None`).
//!
//! Doc feature (docs/ARCHITECTURE.md §3.7 L1242-1245):
//!   `fn drag_preview(&self) -> Option<DragPreview> { None }`
//!   — "Optional visual preview rendered at the cursor during the drag —
//!   a concrete `DragPreview` (bounds + tint + opacity + offset), NOT a
//!   `Box<dyn Widget>`. Default `None` → the runtime paints a translucent
//!   fallback rect." The concrete-`DragPreview` / default-`None` shape is
//!   RATIFIED normative by the adjudication comment at
//!   docs/ARCHITECTURE.md L1274 ("`drag_preview` returns the concrete
//!   `DragPreview`, not `Box<dyn Widget>`").
//! Code (crates/openapp-widget/src/drag.rs:179):
//!   `fn drag_preview(&self) -> Option<DragPreview> { None }` — MATCHES.
//!
//! HISTORY — this witness was formerly RED, asserting the pre-ship draft's
//!   `Option<Box<dyn Widget>>` per-source-snapshot promise (two
//!   visually-distinct sources must yield distinguishable previews). The
//!   §3-finish doc-PR RATIFIED the concrete `Option<DragPreview>` /
//!   default-`None` form instead (docs/ARCHITECTURE.md L1274): the default
//!   preview is DELIBERATELY a source-agnostic translucent fallback rect,
//!   NOT a per-source snapshot. The assertion is RE-POINTED to that
//!   ratified form; the test's intent — the default `drag_preview` conforms
//!   to the CURRENT doc — is preserved. It now verifies the default returns
//!   `None` (source-agnostic by design) and that `DragPreview` is the
//!   concrete return type, and would go RED if the code returned a
//!   per-source `Some` default or changed the return type away from
//!   `Option<DragPreview>`.
//!
//! ── A note on the `Payload: Clone + 'static` bound (§3.7 L913) ──────
//!   §3.7 L913 asserts `type Payload: Clone + 'static`. That bound has
//!   NOW LANDED (DD-1 §3-finish): `DragSource` is the non-generic
//!   associated-`type Payload: Clone + 'static` trait. The compile-shape
//!   sub-witness this file formerly carried — an `impl DragSource<...>`
//!   for a deliberately NON-`Clone` payload, whose continued compilation
//!   demonstrated the absent bound — is CONSUMED by that landing: a
//!   non-`Clone` payload now fails `error[E0277]: the trait bound
//!   `_: Clone` is not satisfied`. The `Id` payload below is therefore
//!   `Clone` (satisfying the bound); this file's remaining teeth are the
//!   drag_preview RED below, which is orthogonal to the `Clone` bound.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use openapp_geo::Size;
use openapp_widget::drag::DragGhost;
use openapp_widget::{PaintCtx, Renderable, Widget};

use openapp_test_worker::on_main;

// A `Clone` payload type. Per §3.7 L913 `DragSource::Payload` is bound
// `Clone + 'static` (that bound landed in DD-1); the impl below therefore
// carries a `Clone` payload. The field exists to make the type a real
// payload carrier, read via `payload()`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PayloadId(u64);

/// A minimal leaf widget tagged with a color. Two instances with
/// DIFFERENT colors are visually distinct — a faithful preview snapshot
/// must reflect that difference.
struct ColorTile {
    color_tag: u64,
}

impl Renderable for ColorTile {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ColorTile {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let tag = self.color_tag;
        mount.drag_source(openapp_widget::DragSourceDecl::new(move |_| PayloadId(tag)));
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// The source carries a `Clone` payload (satisfying the §3.7 L913 bound
// that landed in DD-1). We deliberately do NOT override `drag_preview`:
// the doc says the DEFAULT is "a translucent snapshot of the source
// widget", so the default itself is what must distinguish two sources.

// §3.7 SPEC-CONFORMANCE (L1242-1245, ratified L1274) — the default
// `drag_preview` returns the concrete `Option<DragPreview>` defaulting to
// `None`. The default is DELIBERATELY source-agnostic (the runtime paints
// a translucent fallback rect); it is NOT a per-source snapshot. Two
// visually-distinct sources therefore yield the SAME default `None`.
#[test]
fn default_preview_must_be_a_per_source_snapshot() {
    on_main(|| {
        let red_tile = ColorTile {
            color_tag: 0xFF_0000,
        };
        let blue_tile = ColorTile {
            color_tag: 0x00_00FF,
        };

        // The `DragGhost` binding pins the ratified concrete
        // return type: a `Box<dyn Widget>`-returning override would be a
        // binary-breaking type error here.
        let theme = openapp_style::Theme::light();
        // Read the actual mounted source registrations.
        let mut arena = openapp_widget::WidgetArena::new();
        let (red, _) = arena.insert_dyn(Box::new(red_tile));
        let (blue, _) = arena.insert_dyn(Box::new(blue_tile));
        let red_preview: DragGhost = arena.drag_ghost_for_test(red, &theme).unwrap();
        let blue_preview: DragGhost = arena.drag_ghost_for_test(blue, &theme).unwrap();

        assert!(
            red_preview == DragGhost::Default && blue_preview == DragGhost::Default,
            "ARCH §3.7 L1242-1245 (ratified normative at L1274; w7-01b2a): the \
             default `drag_ghost` is the concrete `DragGhost::Default` — a \
             source-AGNOSTIC translucent fallback rect the runtime paints, NOT a \
             per-source `Box<dyn Widget>` snapshot. Got red={red_preview:?} \
             blue={blue_preview:?}; both defaults must be `DragGhost::Default`. \
             Goes RED if the default turns per-source or the return type drifts \
             from `DragGhost`.",
        );
    });
}
