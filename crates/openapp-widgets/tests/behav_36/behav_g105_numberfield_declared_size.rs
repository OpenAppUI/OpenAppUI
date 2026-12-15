//! **G105 — a `NumberField` takes the width (and height) its caller declares.**
//!
//! Consumer brief (CoWriterOA `tests/page_setup_shipgate.rs::
//! a_margin_field_takes_the_width_it_declares`): the Page Setup 2×2 margin grid
//! declared each margin box `.width(190.0)` to tile the card's content column;
//! every box framedumped at the fixed **120** placeholder intrinsic, with no
//! error — `.width(..)` compiled and did nothing.
//!
//! ─────────────────────────────────────────────────────────────────────────
//!  ROOT CAUSE — the `own_size` self-pin family (GAPS G22 / G59)
//!
//! Once its embedded `TextField` is mounted a `NumberField`'s
//! `taffy_style_contribution` is a `StructuralContainer { own_size:
//! Some(intrinsic 120×28) }`. `own_size: Some(..)` makes the reconciler's
//! SWEEP-01 declared-size overlay `own_pins`-SKIP the caller's declared
//! width/height (the W1b `layout_style()` overlay is suppressed for a
//! size-authoritative `StructuralContainer`), so the declared `Dimension`
//! never reaches the taffy node and the fixed intrinsic always wins.
//! `structural_placement` then re-pins the solve-derived box, so the
//! placeholder propagates to the committed rect.
//!
//! The fix composes `layout_style()`'s declared width/height OVER the
//! intrinsic per axis INTO the self-pin (`NumberField::declared_size`), the way
//! the `min_height` floor already composes — so a definite declaration rides
//! the pin and beats the placeholder.
//!
//! ─────────────────────────────────────────────────────────────────────────
//!  WHY EMBEDDED MODE, WHY `align(Start)`
//!
//! The bug lives ONLY in the embedded / `StructuralContainer` mode — the mode
//! the real Page Setup dialog runs in (its text-model registry is installed) —
//! so these arms `install_default_text_model_registry_factory()` to mount the
//! embedded field. In LEAF mode (no registry) the contribution is an
//! `IntrinsicLeaf`, which is NOT size-authoritative: the W1b overlay is applied
//! and already honors the declared width, so the leaf path was never red (the
//! `intrinsic_leaf_family_*` guard below pins that).
//!
//! The column is `align(AlignItems::Start)` so the field is measured at its OWN
//! pinned cross size, not cross-stretched by the parent's default
//! `align_items: Stretch` (an orthogonal, parent-chosen effect that is
//! identical before and after this fix). This isolates the invariant under
//! test: the field's self-pinned box == its declared box, intrinsic where
//! unset.
//!
//! ─────────────────────────────────────────────────────────────────────────
//!  RED EVIDENCE (captured at HEAD, exit read directly), embedded + Start:
//!    .width(190) → committed 120×28   (declared width ignored — RED)
//!    .height(60) → committed 120×28   (declared height ignored — RED)
//!    unset       → committed 120×28   (correct — the guard)
//!  After the fix:
//!    .width(190) → 190×28 ;  .height(60) → 120×60 ;  unset → 120×28.
//!  AP#18: reverting the `number/mod.rs` hunk re-REDs the width + height arms;
//!  re-applying greens them. DO NOT weaken / invert / `#[ignore]`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_text::install_default_text_model_registry_factory;
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{
    avatar, badge, column, number_field, progress_spinner, segmented_control, Avatar, Badge,
    NumberField, ProgressSpinner, SegmentedControl,
};

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Whole-pixel tolerance (taffy rounds to integer px); far below every signal
/// here (the 190-vs-120 width gap, the 60-vs-28 height gap).
const EPS: f32 = 1.0;

/// Committed bounds off the live arena sidecar — the same source the paint /
/// hit-test read, never derived geometry.
fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no committed bounds for id {}", id.raw().get()))
}

/// Which sizing declaration the embedded `NumberField` under test carries.
#[derive(Clone, Copy)]
enum Decl {
    None,
    Width190,
    Height60,
}

/// Mount `column().align(Start).child(number_field(..)<decl>)` in embedded mode
/// and return the field's committed size.
fn measure(decl: Decl) -> Size {
    on_main(move || {
        install_default_text_model_registry_factory();
        let value = Signal::new(Some(1.0_f64));
        let app = WidgetApp::new_once(move || {
            let mut nf = number_field(value.clone()).min(0.0).max(5.0).step(0.25);
            nf = match decl {
                Decl::None => nf,
                Decl::Width190 => nf.width(190.0),
                Decl::Height60 => nf.height(60.0),
            };
            WidgetApp::root(column().align(AlignItems::Start).child(nf))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // tick past the deferred embed (register_children mounts the TextField)
        // so the contribution is the StructuralContainer arm the bug lives in.
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = rt
            .find(openapp_platform::query::Query::of::<NumberField<f64>>())
            .first()
            .copied()
            .expect("NumberField in arena");
        bounds_of(rt, id).size
    })
}

#[test]
fn a_declared_width_beats_the_placeholder_intrinsic() {
    let s = measure(Decl::Width190);
    assert!(
        (s.width - 190.0).abs() <= EPS,
        "a declared .width(190.0) must beat the 120px placeholder intrinsic \
         (measured {:.1})",
        s.width
    );
}

#[test]
fn a_declared_height_wins() {
    let s = measure(Decl::Height60);
    assert!(
        (s.height - 60.0).abs() <= EPS,
        "a declared .height(60.0) must beat the 28px placeholder intrinsic \
         (measured {:.1})",
        s.height
    );
    // the unset axis still falls back to the intrinsic width
    assert!(
        (s.width - 120.0).abs() <= EPS,
        "the unset width axis keeps the intrinsic 120 (measured {:.1})",
        s.width
    );
}

#[test]
fn unset_keeps_the_intrinsic_box() {
    let s = measure(Decl::None);
    assert!(
        (s.width - 120.0).abs() <= EPS && (s.height - 28.0).abs() <= EPS,
        "an undeclared NumberField keeps its 120×28 intrinsic self-pin \
         (measured {:.1}×{:.1})",
        s.width,
        s.height
    );
}

// ══════════════════════════════════════════════════════════════════════════
//  SWEEP — the OTHER `IntrinsicLeaf { size: self.intrinsic_size() }` widgets
//  (avatar / badge / progress-spinner / segmented-control). These carry the
//  same self-pin SHAPE the card's grep matches, but — unlike NumberField's
//  embedded `StructuralContainer` — an `IntrinsicLeaf` contribution is NOT
//  size-authoritative, so the reconciler's W1b `layout_style()` overlay is
//  applied and is the LAST writer of `style.size`: a declared width already
//  wins for them. This arm is the sweep's verification: each honours a declared
//  width TODAY (so no code fix is warranted for them — a redundant composition
//  would be dead relative to the overlay), and if that overlay path ever
//  regresses these go red alongside the consumer.
// ══════════════════════════════════════════════════════════════════════════

/// Mount `column().align(Start).child(<leaf>.width(190))` and return the leaf's
/// committed width, located by concrete type.
fn leaf_declared_width<T, W>(build: impl FnOnce() -> W + Send + 'static) -> f32
where
    T: 'static,
    W: openapp_widget::Widget + 'static,
{
    on_main(move || {
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().align(AlignItems::Start).child(build()))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = rt
            .find(openapp_platform::query::Query::of::<T>())
            .first()
            .copied()
            .expect("leaf widget in arena");
        bounds_of(rt, id).size.width
    })
}

#[test]
fn intrinsic_leaf_family_honours_declared_width() {
    let av = leaf_declared_width::<Avatar, _>(|| avatar("Al").width(190.0));
    assert!(
        (av - 190.0).abs() <= EPS,
        "Avatar honours declared width (measured {:.1})",
        av
    );
    let bd = leaf_declared_width::<Badge, _>(|| badge(3_u32).width(190.0));
    assert!(
        (bd - 190.0).abs() <= EPS,
        "Badge honours declared width (measured {:.1})",
        bd
    );
    let sp = leaf_declared_width::<ProgressSpinner, _>(|| progress_spinner().width(190.0));
    assert!(
        (sp - 190.0).abs() <= EPS,
        "ProgressSpinner honours declared width (measured {:.1})",
        sp
    );
    let sc = leaf_declared_width::<SegmentedControl<u8>, _>(|| {
        let sel: Signal<u8> = Signal::new(0);
        segmented_control(sel)
            .segment(0_u8, "L")
            .segment(1_u8, "C")
            .width(190.0)
    });
    assert!(
        (sc - 190.0).abs() <= EPS,
        "SegmentedControl honours declared width (measured {:.1})",
        sc
    );
}
