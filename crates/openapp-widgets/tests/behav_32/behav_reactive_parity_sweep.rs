//! **Reactive-by-design parity sweep — mechanism witnesses.**
//!
//! ============================================================================
//! SEAM-TEST-TAXONOMY: behavioral / mechanism (paint-read subscription + arena
//! registry state). Band-aid-immune per AP#15/AP#18: every reactive arm drives
//! MULTIPLE signal flips across frames (a one-shot cache passes frame-1 but
//! fails frame-3) AND pins the SUBSCRIPTION edge (`.get()` NOT `.peek()`): under
//! a P3.6 widget-tracking scope, painting must register a `(id, PaintOnly)` edge
//! so a subsequent `set()` enqueues onto the pending-widget-dirty queue. Under a
//! non-subscribing read the queue stays empty and the edge witness fails.
//! ============================================================================
//!
//! This pins the reactive-by-design PARITY closure: pure-paint visual props that
//! shipped as static `T` are promoted to `impl Into<MaybeSignal<T>>` with a
//! subscribing paint-time `.get()`, exactly matching
//! `Container::border`/`corner_radius`/`shadow` and `ProgressBar::color`:
//!
//!   * `GroupBox::border` + `GroupBox::corner_radius`
//!   * `Divider` rule color (`rule_style` part; hairline-parts made every part field reactive)
//!   * `Badge::color`
//!   * `ImageWidget::opacity`   + `ImageWidget::corner_radius`
//!   * `ProgressSpinner::color`
//!   * `labeled(label, ..)` — label widened to `impl Into<MaybeSignal<String>>`
//!     and passed straight through to `text(..)` so a rename renames the label.
//!
//! Plus the `exclude_from_find()` parity for `TextArea`/`RichTextArea` (they
//! previously registered as Findable UNCONDITIONALLY; now they mirror
//! `TextField`'s opt-out — the excluded editor registers NOTHING).
//!
//! Each arm ALSO constructs the widget with a STATIC value, proving the
//! `From<T> for MaybeSignal<T>` source-compat (both forms in one test).
//!
//! ## AP#18 revert-replay
//!
//! Reverting any promoted field back to static `T` (dropping the subscribing
//! `.get()`) re-REDs that family's edge arm (the queue stays empty); reverting a
//! `find_participation`/`register_findable` gate re-REDs the exclude arm.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::{Arc, Once};

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, ImageSource, Paint};
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_style::Border;
use openapp_text::{RichStyle, StyledString};
use openapp_widget::Runtime;
use openapp_widgets::{
    container,
    divider,
    group_box,

    labeled,
    rich_text_area,
    text_area,
    Badge,
    ImageWidget,
    ProgressSpinner,
    // CARD A8 — `GroupBox::border` / `corner_radius` are now `Styled` builders.
    Styled,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

fn solid_border(color: Color, width: f32) -> Border {
    Border::solid(width, color)
}

/// Paint `w` under a P3.6 widget-tracking scope keyed on `id_raw`, then run
/// `mutate` (a `signal.set(..)`), and report whether a `(id, PaintOnly)` edge
/// was enqueued — i.e. whether the paint body did a SUBSCRIBING `.get()`.
fn subscription_edge_seen<W: openapp_widget::Widget>(
    w: &W,
    id_raw: u64,
    mutate: impl FnOnce(),
) -> bool {
    let id = WidgetId::from_raw(NonZeroU64::new(id_raw).unwrap());
    SignalRuntime::clear_pending_widget_dirty();
    {
        let _guard = SignalRuntime::push_widget_tracking(id, FieldTag::PaintOnly);
        let _ = paint_into_mock(w, BOUNDS);
    }
    SignalRuntime::clear_pending_widget_dirty();
    mutate();
    let seen = SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .any(|(wid, tag)| wid == id && tag == FieldTag::PaintOnly);
    SignalRuntime::clear_pending_widget_dirty();
    seen
}

fn first_stroke_rrect(p: &MockPainter) -> (Color, f32) {
    for call in &p.calls {
        if let PaintCall::StrokeRrect {
            paint: Paint::Solid(c),
            radius,
            ..
        } = call
        {
            return (*c, *radius);
        }
    }
    panic!("expected a StrokeRrect(Solid); got {:?}", p.calls);
}

fn first_fill_rect_color(p: &MockPainter) -> Color {
    for call in &p.calls {
        if let PaintCall::FillRect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!("expected a FillRect(Solid); got {:?}", p.calls);
}

fn first_fill_rrect_color(p: &MockPainter) -> Color {
    for call in &p.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!("expected a FillRrect(Solid); got {:?}", p.calls);
}

fn first_push_layer_opacity(p: &MockPainter) -> f32 {
    for call in &p.calls {
        if let PaintCall::PushLayer { opacity } = call {
            return *opacity;
        }
    }
    panic!("expected a PushLayer; got {:?}", p.calls);
}

/// The stroke color of the LAST `StrokePath` (the spinner's full-strength head
/// arc — the track precedes it at reduced alpha; with an opaque accent the head
/// carries the accent color verbatim).
fn last_stroke_path_color(p: &MockPainter) -> Color {
    let mut found = None;
    for call in &p.calls {
        if let PaintCall::StrokePath {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            found = Some(*c);
        }
    }
    found.unwrap_or_else(|| panic!("expected a StrokePath(Solid); got {:?}", p.calls))
}

fn a_source() -> ImageSource {
    // Invalid bytes decode to Err (v0.1 no-op "broken image") — the paint body
    // still issues the reactive `opacity`/`corner_radius` reads + the clip/layer
    // brackets, which is all these witnesses observe.
    ImageSource::Bytes(Arc::from(&[0u8, 1, 2, 3][..]))
}

// ─────────────────────────────────────────────────────────────────────────
// GroupBox::border + GroupBox::corner_radius
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn group_box_border_and_corner_radius_are_reactive() {
    let (colors, radii, border_edge, radius_edge) = on_main(|| {
        // STATIC form still compiles (From<T> source-compat).
        let _static = group_box("t")
            .border(solid_border(Color::rgb(0x11, 0x22, 0x33), 1.0))
            .corner_radius(4.0);

        let border: Signal<Border> = Signal::new(solid_border(Color::rgb(0xFF, 0x00, 0x00), 1.0));
        let radius: Signal<f32> = Signal::new(4.0);
        let gb = group_box("Frame")
            .border(border.clone())
            .corner_radius(radius.clone());

        let mut colors = Vec::new();
        let mut radii = Vec::new();
        for (col, rad) in [
            (Color::rgb(0xFF, 0x00, 0x00), 4.0_f32),
            (Color::rgb(0x00, 0xFF, 0x00), 8.0),
            (Color::rgb(0x00, 0x00, 0xFF), 0.0),
            (Color::rgb(0x12, 0x34, 0x56), 16.5),
        ] {
            border.set(solid_border(col, 1.0));
            radius.set(rad);
            let (c, r) = first_stroke_rrect(&paint_into_mock(&gb, BOUNDS));
            colors.push(c);
            radii.push(r);
        }

        let border_edge = subscription_edge_seen(&gb, 0x6B_01, || {
            border.set(solid_border(Color::rgb(0x77, 0x88, 0x99), 2.0))
        });
        let radius_edge = subscription_edge_seen(&gb, 0x6B_02, || radius.set(3.0));
        (colors, radii, border_edge, radius_edge)
    });

    assert_eq!(
        colors,
        vec![
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
            Color::rgb(0x12, 0x34, 0x56),
        ],
        "GroupBox::border re-reads the signal on every paint (frame stroke color)"
    );
    assert_eq!(
        radii,
        vec![3.5, 7.5, 0.0, 16.0],
        "GroupBox::corner_radius re-reads the signal on every paint (frame stroke radius)"
    );
    assert!(
        border_edge,
        "GroupBox::border must subscribe (.get() not .peek())"
    );
    assert!(
        radius_edge,
        "GroupBox::corner_radius must subscribe (.get() not .peek())"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Divider rule color — `rule_style(HairlineStyle::new().color(sig))`
// (hairline-parts: every field of the part is reactive, thickness included;
// its relayout edge is pinned in `p4_1::hairline_parts_widgets`)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn divider_color_is_reactive() {
    let (colors, edge) = on_main(|| {
        let _static = divider().rule_style(
            openapp_widget::HairlineStyle::new()
                .color(Color::rgb(0x11, 0x22, 0x33))
                .thickness(2.0),
        );

        let color: Signal<Color> = Signal::new(Color::rgb(0xFF, 0x00, 0x00));
        let d = divider().rule_style(openapp_widget::HairlineStyle::new().color(color.clone()));

        let mut colors = Vec::new();
        for c in [
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ] {
            color.set(c);
            colors.push(first_fill_rect_color(&paint_into_mock(&d, BOUNDS)));
        }

        let edge = subscription_edge_seen(&d, 0xD1_01, || color.set(Color::rgb(0x77, 0x88, 0x99)));
        (colors, edge)
    });

    assert_eq!(
        colors,
        vec![
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ],
        "the Divider rule-part color re-reads the signal on every paint (fill line color)"
    );
    assert!(
        edge,
        "the Divider rule-part color must subscribe (.get() not .peek())"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Badge — `Styled` `.background` (the fill) and `.color` (the glyph ink)
// (badge-chip-styled: the retired inherent `Badge::color` WAS the fill)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn badge_background_is_reactive() {
    let (colors, edge) = on_main(|| {
        let _static =
            Badge::label("X".to_string()).background(Paint::Solid(Color::rgb(0x11, 0x22, 0x33)));

        let color: Signal<Color> = Signal::new(Color::rgb(0xFF, 0x00, 0x00));
        let fill = color.clone();
        let b = Badge::label("NEW".to_string()).background(openapp_widget::MaybeSignal::computed(
            move || Paint::Solid(fill.get()),
        ));

        let mut colors = Vec::new();
        for c in [
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ] {
            color.set(c);
            colors.push(first_fill_rrect_color(&paint_into_mock(&b, BOUNDS)));
        }

        let edge = subscription_edge_seen(&b, 0xBA_01, || color.set(Color::rgb(0x77, 0x88, 0x99)));
        (colors, edge)
    });

    assert_eq!(
        colors,
        vec![
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ],
        "Badge `.background` re-reads the signal on every paint (pill fill color)"
    );
    assert!(
        edge,
        "Badge `.background` must subscribe (.get() not .peek())"
    );
}

#[test]
fn badge_color_is_reactive() {
    let (inks, edge) = on_main(|| {
        let color: Signal<Color> = Signal::new(Color::rgb(0xFF, 0x00, 0x00));
        let b = Badge::label("NEW".to_string()).color(color.clone());

        let glyph_ink = |p: &MockPainter| {
            p.paragraph_records
                .iter()
                .find_map(|r| r.cache_key.as_ref())
                .map(|k| k.paragraph_inputs_for_test().3)
        };
        let mut inks = Vec::new();
        for c in [
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ] {
            color.set(c);
            inks.push(glyph_ink(&paint_into_mock(&b, BOUNDS)));
        }

        let edge = subscription_edge_seen(&b, 0xBA_02, || color.set(Color::rgb(0x77, 0x88, 0x99)));
        (inks, edge)
    });

    assert_eq!(
        inks,
        vec![Some(0xFF00_00FF), Some(0x00FF_00FF), Some(0x0000_FFFF)],
        "Badge `.color` re-reads the signal on every paint (glyph ink)"
    );
    assert!(edge, "Badge `.color` must subscribe (.get() not .peek())");
}

// ─────────────────────────────────────────────────────────────────────────
// ImageWidget::opacity + ImageWidget::corner_radius
// ─────────────────────────────────────────────────────────────────────────

// Re-pointed by card `container-opacity`: ImageWidget no longer composites its own
// opacity inside its paint body. Like every `Styled` widget's, `.opacity(..)` is
// the node's GROUP opacity, read by the runtime (`paint_subtree`, inside the
// node's paint-tracking scope) — so the reactivity is observed on a MOUNTED
// runtime: the recorded layer alpha follows the signal, and a write dirties the
// node for paint.
#[test]
fn image_opacity_is_reactive() {
    let (opacities, edge) = on_main(|| {
        let _static = ImageWidget::new(a_source()).opacity(0.5).corner_radius(6.0);

        let opacity: Signal<f32> = Signal::new(0.5);
        let mut runtime = Runtime::new(wid(9731));
        let root = runtime.scope_run(|| ImageWidget::new(a_source()).opacity(opacity.clone()));
        let (img_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(img_id);

        let mut opacities = Vec::new();
        for o in [0.5_f32, 0.25, 0.75] {
            opacity.set(o);
            let _ = runtime.flush_signals();
            let mut p = MockPainter::default();
            runtime.tick(&[], BOUNDS.size, &mut p);
            opacities.push(first_push_layer_opacity(&p));
        }

        opacity.set(0.1);
        let _ = runtime.flush_signals();
        let edge = runtime
            .arena()
            .dirty_bits_for(img_id)
            .is_some_and(|b| b.paint_dirty());
        (opacities, edge)
    });

    assert_eq!(
        opacities,
        vec![0.5, 0.25, 0.75],
        "Image::opacity re-reads the signal on every paint (push_layer opacity)"
    );
    assert!(edge, "Image::opacity must subscribe (.get() not .peek())");
}

#[test]
fn image_corner_radius_is_reactive() {
    // corner_radius drives a rounded-clip bracket (save + clip_rrect + restore =
    // +3 painter calls) when radius > 0. Toggling the signal 0 → 8 → 0 flips the
    // call count by exactly 3 on every frame, proving the paint body re-reads
    // the signal (not a one-shot cache). Opacity stays default (1.0, static) so
    // no push_layer perturbs the count.
    let (len0a, len8, len0b, edge) = on_main(|| {
        let radius: Signal<f32> = Signal::new(0.0);
        let img = ImageWidget::new(a_source()).corner_radius(radius.clone());

        radius.set(0.0);
        let len0a = paint_into_mock(&img, BOUNDS).calls.len();
        radius.set(8.0);
        let len8 = paint_into_mock(&img, BOUNDS).calls.len();
        radius.set(0.0);
        let len0b = paint_into_mock(&img, BOUNDS).calls.len();

        let edge = subscription_edge_seen(&img, 0x1A_02, || radius.set(12.0));
        (len0a, len8, len0b, edge)
    });

    assert_eq!(
        len8,
        len0a + 3,
        "radius > 0 must add the save + clip_rrect + restore bracket (+3 calls)"
    );
    assert_eq!(
        len0b, len0a,
        "flipping the radius back to 0 must drop the clip bracket again (re-read, not cached)"
    );
    assert!(
        edge,
        "Image::corner_radius must subscribe (.get() not .peek())"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ProgressSpinner::color
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn progress_spinner_color_is_reactive() {
    let (colors, edge) = on_main(|| {
        let _static = ProgressSpinner::new()
            .arc_style(openapp_widget::RingStyle::new().color(Color::rgb(0x11, 0x22, 0x33)));

        // Opaque accents so the head arc carries the accent color verbatim.
        let color: Signal<Color> = Signal::new(Color::rgb(0xFF, 0x00, 0x00));
        let s =
            ProgressSpinner::new().arc_style(openapp_widget::RingStyle::new().color(color.clone()));

        let mut colors = Vec::new();
        for c in [
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ] {
            color.set(c);
            colors.push(last_stroke_path_color(&paint_into_mock(&s, BOUNDS)));
        }

        let edge = subscription_edge_seen(&s, 0x59_01, || color.set(Color::rgb(0x77, 0x88, 0x99)));
        (colors, edge)
    });

    assert_eq!(
        colors,
        vec![
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x00, 0xFF, 0x00),
            Color::rgb(0x00, 0x00, 0xFF),
        ],
        "ProgressSpinner::color re-reads the signal on every paint (head arc color)"
    );
    assert!(
        edge,
        "ProgressSpinner::color must subscribe (.get() not .peek())"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// labeled(..) — reactive label rename
// ─────────────────────────────────────────────────────────────────────────

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

#[test]
fn labeled_label_renames_reactively() {
    on_main(|| {
        let name: Signal<String> = Signal::new("Email".to_string());
        let mut runtime = Runtime::new(wid(9701));
        // STATIC &str form still compiles (From<&str> source-compat).
        let root = runtime.scope_run(|| {
            let _static = labeled("Static", container());
            labeled(name.clone(), container())
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);

        let arena = runtime.arena();
        let mut kids = Vec::new();
        arena.get(root_id).expect("labeled row").children(&mut kids);
        assert_eq!(kids.len(), 2, "labeled row: [label Text, control]");
        let label_id = kids[0];

        let name_now = |a: &openapp_widget::WidgetArena| {
            a.get(label_id)
                .expect("label in arena")
                .accessibility()
                .and_then(|n| n.name)
        };
        assert_eq!(
            name_now(&arena).as_deref(),
            Some("Email"),
            "labeled label publishes its initial caption"
        );
        drop(arena);

        name.set("Correo".to_string());
        let arena = runtime.arena();
        assert_eq!(
            name_now(&arena).as_deref(),
            Some("Correo"),
            "a signal write must rename the labeled(..) label — the label is \
             passed STRAIGHT THROUGH to text(..) as a MaybeSignal, not .into()'d \
             to a static String"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// TextArea / RichTextArea exclude_from_find parity
// ─────────────────────────────────────────────────────────────────────────

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

#[test]
fn excluded_text_area_is_absent_from_findable_registry() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9711));

        let default_area = text_area(openapp_text::GapBuffer::from("hello")).build();
        let (default_id, _h1) = runtime.insert_dyn_scoped(Box::new(default_area));

        let excluded_area = text_area(openapp_text::GapBuffer::from("world"))
            .exclude_from_find()
            .build();
        let (excluded_id, _h2) = runtime.insert_dyn_scoped(Box::new(excluded_area));

        let arena = runtime.arena();
        let registry = arena.findable_registry();

        assert!(
            registry.is_widget_findable(default_id),
            "a DEFAULT TextArea must register as Findable (per-field opt-out)"
        );
        assert!(
            !registry.is_widget_findable(excluded_id),
            "a TextArea built with .exclude_from_find() must NOT register as Findable"
        );
        assert_eq!(
            registry.findable_id_for(excluded_id),
            None,
            "an excluded TextArea must have NO FindableId (register_findable returns None)"
        );
    });
}

#[test]
fn excluded_rich_text_area_is_absent_from_findable_registry() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9712));

        let default_area =
            rich_text_area(StyledString::with_text("hello", RichStyle::default())).build();
        let (default_id, _h1) = runtime.insert_dyn_scoped(Box::new(default_area));

        let excluded_area = rich_text_area(StyledString::with_text("world", RichStyle::default()))
            .exclude_from_find()
            .build();
        let (excluded_id, _h2) = runtime.insert_dyn_scoped(Box::new(excluded_area));

        let arena = runtime.arena();
        let registry = arena.findable_registry();

        assert!(
            registry.is_widget_findable(default_id),
            "a DEFAULT RichTextArea must register as Findable (per-field opt-out)"
        );
        assert!(
            !registry.is_widget_findable(excluded_id),
            "a RichTextArea built with .exclude_from_find() must NOT register as Findable"
        );
        assert_eq!(
            registry.findable_id_for(excluded_id),
            None,
            "an excluded RichTextArea must have NO FindableId (register_findable returns None)"
        );
    });
}
