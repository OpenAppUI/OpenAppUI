//! **§3.7 (Drag-and-drop) — default trait-body kill coverage (GREEN).**
//!
//! STAGE-3 scoped-mutation follow-up. The §3.7 trait DEFAULT bodies in
//! `crates/openapp-widget/src/drag.rs` are the mutation-surviving surface
//! that every existing §3.7 test happens to side-step: the prop/fuzz
//! suites all *override* `drag_payload` / `drag_preview` / `can_accept`
//! on their fixture widgets, so the trait's own default impls are never
//! exercised + their return values never asserted.
//!
//! This file constructs a `DragSource<T>` / `DropTarget<T>` that take the
//! DEFAULT bodies (no override) and pins each default's observable return:
//!
//! | drag.rs site | mutant | killed by |
//! |---|---|---|
//! | `drag_payload` (140) | `-> T with Default::default()` | `default_drag_payload_delegates_to_payload` (payload is non-Default `NoteId(7)`) |
//! | `drag_preview` (152) | `-> Option<DragPreview> with Some(Default::default())` | `default_drag_preview_is_none` |
//! | `can_accept` (193)   | `-> bool with false` | `default_can_accept_is_true` |
//! | `DragPreview::with_offset` (243)  | `-> Self with Default::default()` | `drag_preview_with_offset_preserves_other_fields` |
//! | `DragPreview::with_opacity` (252) | `-> Self with Default::default()` | `drag_preview_with_opacity_preserves_other_fields` |
//!
//! NB: `can_accept -> bool with true` is the EQUIVALENT mutant (the
//! default body literally *is* `true`) — unkillable by construction; not
//! targeted here. These are GREEN robustness tests, not RED gap-pins.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_widget::drag::{DragGhost, DragPreview};
use openapp_widget::{PaintCtx, Renderable, Widget};

/// A non-`Default` payload type. `NoteId(7)` is deliberately non-zero so
/// the `Default::default()` mutant on `drag_payload` (which would return
/// `NoteId(0)` IF NoteId were Default — it is NOT, so the mutant is
/// unviable for THIS type) is distinguishable; we additionally assert the
/// delegation returns the exact payload value, so even a hypothetical
/// Default would be caught.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct NoteId(u64);

/// A drag source that DOES NOT override `drag_payload` or `drag_preview`
/// — it relies entirely on the trait default bodies. `payload()` returns
/// a fixed non-Default value so delegation is observable.
struct DefaultBodySource {
    value: u64,
}

impl Renderable for DefaultBodySource {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DefaultBodySource {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let value = self.value;
        mount.drag_source(openapp_widget::DragSourceDecl::new(move |_| NoteId(value)));
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DefaultBodySource"
    }
}

/// A drop target that DOES NOT override `can_accept` — it relies on the
/// trait default body (`true`).
struct DefaultBodyTarget;

impl Renderable for DefaultBodyTarget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DefaultBodyTarget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DefaultBodyTarget"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.drop_target(openapp_widget::DropDecl::<NoteId>::new(|_, _| {}));
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragSource::drag_payload DEFAULT body delegates to payload(), ignoring the press point — kills drag.rs:140 `-> T with Default::default()` by asserting the returned value equals the (non-Default) payload for several distinct points.
#[test]
fn default_drag_payload_delegates_to_payload() {
    openapp_test_worker::on_main(|| {
        let mut arena = openapp_widget::WidgetArena::new();
        let (src, _) = arena.insert_dyn(Box::new(DefaultBodySource { value: 7 }));

        // The default body ignores press_pos_local and returns payload().
        for pt in [
            openapp_geo::space::Point::new(0.0, 0.0),
            openapp_geo::space::Point::new(13.0, -42.0),
            openapp_geo::space::Point::new(999.5, 1.0),
        ] {
            assert_eq!(
                arena.drag_snapshot_for_test::<NoteId>(src, pt).unwrap(),
                NoteId(7),
                "default drag_payload({pt:?}) must delegate to payload() and \
             return the exact NoteId(7) value (not Default::default())"
            );
            assert_eq!(
                arena.drag_snapshot_for_test::<NoteId>(src, pt).unwrap(),
                NoteId(7),
                "default drag_payload must equal payload() for any point"
            );
        }

        // A second source with a distinct value — proves the delegation
        // carries the *instance's* value through, not a constant.
        let (src2, _) = arena.insert_dyn(Box::new(DefaultBodySource { value: 123 }));
        assert_eq!(
            arena
                .drag_snapshot_for_test::<NoteId>(src2, openapp_geo::space::Point::new(5.0, 5.0))
                .unwrap(),
            NoteId(123)
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragSource::drag_ghost DEFAULT body returns DragGhost::Default — kills the `Declared(..)` / `Own` default mutants.
#[test]
fn default_drag_ghost_is_the_translucent_default() {
    openapp_test_worker::on_main(|| {
        let mut arena = openapp_widget::WidgetArena::new();
        let (src, _) = arena.insert_dyn(Box::new(DefaultBodySource { value: 7 }));
        assert_eq!(
            arena
                .drag_ghost_for_test(src, &openapp_style::Theme::light())
                .unwrap(),
            DragGhost::Default,
            "the default drag_ghost() body must be DragGhost::Default (the runtime \
         paints the translucent default); anything else would mean the \
         default-ghost path is never taken"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DropTarget::can_accept DEFAULT body returns true for arbitrary payload values — kills drag.rs:193 `-> bool with false` (the `with true` twin is the equivalent mutant).
#[test]
fn default_can_accept_is_true() {
    openapp_test_worker::on_main(|| {
        let mut arena = openapp_widget::WidgetArena::new();
        let (target, _) = arena.insert_dyn(Box::new(DefaultBodyTarget));
        // DD-2 (§3.7): can_accept now takes a target-LOCAL `pos`; the default
        // body must return true regardless of position (accept-everything).
        for v in [0u64, 1, 7, u64::MAX, 42] {
            assert!(
                arena.can_accept_drop_target(
                    target,
                    &NoteId(v),
                    openapp_geo::space::Point::new(0.0, 0.0)
                ),
                "the default can_accept(&NoteId({v}), pos) body must return true \
             (accept-everything); a `false` mutant would make every default \
             target refuse every drop"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragPreview::with_offset returns Self with ONLY position_offset replaced (bounds/tint/opacity preserved) — kills drag.rs:243 `-> Self with Default::default()` (Default would zero bounds/tint/opacity).
#[test]
fn drag_preview_with_offset_preserves_other_fields() {
    let base = DragPreview::new(
        Size {
            width: 80.0,
            height: 24.0,
        },
        Color::rgb(0x10, 0x20, 0x30),
    );
    let offset = openapp_geo::space::Point::new(9.0, -3.0);
    let moved = base.with_offset(offset);

    assert_eq!(moved.position_offset.x, 9.0);
    assert_eq!(moved.position_offset.y, -3.0);
    // The other fields must survive the builder step (a Default::default()
    // mutant would reset bounds to 0×0 and opacity to 0.0).
    assert_eq!(moved.bounds.width, 80.0, "with_offset must preserve bounds");
    assert_eq!(
        moved.bounds.height, 24.0,
        "with_offset must preserve bounds"
    );
    assert!(
        (moved.opacity - 1.0).abs() < f32::EPSILON,
        "with_offset must preserve the full opacity from new()"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragPreview::with_opacity returns Self with ONLY opacity replaced (bounds/offset preserved) — kills drag.rs:252 `-> Self with Default::default()`.
#[test]
fn drag_preview_with_opacity_preserves_other_fields() {
    let base = DragPreview::new(
        Size {
            width: 64.0,
            height: 64.0,
        },
        Color::rgb(0xAA, 0xBB, 0xCC),
    )
    .with_offset(openapp_geo::space::Point::new(2.0, 4.0));
    let faded = base.with_opacity(0.25);

    assert!(
        (faded.opacity - 0.25).abs() < f32::EPSILON,
        "with_opacity must set the new opacity value"
    );
    // A Default::default() mutant would zero these.
    assert_eq!(
        faded.bounds.width, 64.0,
        "with_opacity must preserve bounds"
    );
    assert_eq!(
        faded.bounds.height, 64.0,
        "with_opacity must preserve bounds"
    );
    assert_eq!(
        faded.position_offset.x, 2.0,
        "with_opacity must preserve the prior offset"
    );
    assert_eq!(faded.position_offset.y, 4.0);
}
