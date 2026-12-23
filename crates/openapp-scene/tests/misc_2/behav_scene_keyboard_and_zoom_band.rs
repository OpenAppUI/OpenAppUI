//! A `SceneView` is one Tab stop, so the keyboard reaches the canvas itself:
//! arrow keys pan (Shift+arrow when the scene publishes navigable objects,
//! whose plain arrows move between objects), `+`/`=` and `-` zoom about the
//! view centre inside the view's band, `0` shows actual size (Shift+`0` in
//! device pixels), the same on every platform and with or without the viewing
//! keys, which only add keys. The canvas announces itself with a name and a
//! zoom readout, and the view's zoom band is the one rule for every zoom: a
//! programmatic `set_viewport` is clamped into it like a gesture.
use openapp_geo::{
    space::{Committed, Local, Rect},
    Affine,
};
use openapp_platform::{input_recipe, EventResult, Key, Modifiers, UiEvent};
use openapp_scene::{
    SceneNode, SceneNodeId, SceneNodeSemantics, SceneView, ViewportGestures, ZoomBounds,
};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};
use std::rc::Rc;

/// A scene object; `semantic` makes it a navigable, announced object.
struct Node {
    id: u64,
    semantic: bool,
}
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for Node {
    fn scene_hit_test(&self, _: openapp_geo::space::Point<Local>) -> bool {
        false
    }
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(20.0 * self.id as f32, 20.0, 10.0, 10.0)
    }
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        self.semantic
            .then(|| SceneNodeSemantics::new(SceneNodeId(self.id), format!("Node {}", self.id)))
    }
}

fn run(test: impl FnOnce(&SignalScope) + Send + 'static) {
    openapp_test_worker::on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_i18n::install_translator(Rc::new(
                openapp_i18n::FluentTranslator::from_static_roots(&[
                    openapp_scene::BUNDLED_SCENE_CATALOGS,
                ]),
            ));
            test(&scope);
        });
    });
}

fn key(key: Key) -> UiEvent<Committed> {
    input_recipe::KeyDown::new(key).build()
}

fn char_key(c: &str) -> UiEvent<Committed> {
    key(Key::Character(c.to_owned()))
}

fn plain_view() -> SceneView<Node> {
    SceneView::with_nodes(vec![Node {
        id: 1,
        semantic: false,
    }])
}

#[test]
fn arrows_pan_and_plus_minus_zero_zoom_a_canvas_without_objects() {
    run(|scope| {
        let view = plain_view();
        let bounds = Signal::new(Some(Rect::new(0.0, 0.0, 200.0, 100.0)));
        let _binding = view.geometry().unwrap().bind(bounds.read_only());
        let mut stack = openapp_widget::InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut stack, &mut effects);
        view.handle(&mut ctx, &UiEvent::FocusGained);

        let start = view.viewport_peek().pan();
        assert_eq!(
            view.handle(&mut ctx, &key(Key::ArrowRight)),
            EventResult::Handled,
            "ArrowRight is the canvas's own key"
        );
        let after_right = view.viewport_peek().pan();
        assert!(
            after_right.x != start.x && after_right.y == start.y,
            "ArrowRight pans horizontally: {start:?} -> {after_right:?}"
        );
        view.handle(&mut ctx, &key(Key::ArrowDown));
        let after_down = view.viewport_peek().pan();
        assert!(after_down.y != after_right.y && after_down.x == after_right.x);
        let step = (after_right.x - start.x).abs();
        view.handle(
            &mut ctx,
            &input_recipe::KeyDown {
                modifiers: Modifiers::NONE.with_shift(true),
                ..input_recipe::KeyDown::new(Key::ArrowLeft)
            }
            .build(),
        );
        let after_big = view.viewport_peek().pan();
        assert!(
            (after_big.x - after_down.x).abs() > step,
            "Shift+arrow pans by a larger step than a plain arrow"
        );

        let one = view.viewport_peek().zoom().get();
        assert_eq!(view.handle(&mut ctx, &char_key("+")), EventResult::Handled);
        let up = view.viewport_peek().zoom().get();
        assert!(up > one, "`+` zooms in: {one} -> {up}");
        view.handle(&mut ctx, &char_key("="));
        let up2 = view.viewport_peek().zoom().get();
        assert!(
            up2 > up,
            "`=` (the unshifted plus key) zooms in: {up} -> {up2}"
        );
        view.handle(&mut ctx, &char_key("-"));
        let down = view.viewport_peek().zoom().get();
        assert!(down < up2, "`-` zooms out: {up2} -> {down}");
        assert_eq!(view.handle(&mut ctx, &char_key("0")), EventResult::Handled);
        assert_eq!(
            view.viewport_peek().zoom().get(),
            1.0,
            "`0` shows the content at actual size (logical pixels)"
        );
        assert_eq!(
            view.view_handle().view_mode_signal().peek(),
            openapp_scene::SceneViewMode::ActualSize(openapp_scene::ScenePixelUnit::Logical),
            "`0` is the actual-size command, the same with or without the viewing keys"
        );

        assert_eq!(
            view.handle(&mut ctx, &key(Key::Tab)),
            EventResult::Ignored,
            "Tab still leaves the canvas"
        );
    });
}

/// `Shift+0` shows the content at its size in device pixels, as the key arrives
/// from a keyboard: a US layout types `)` for it, not a shifted `0`.
#[test]
fn shift_zero_is_actual_size_in_device_pixels() {
    for typed in [")", "0"] {
        run(move |scope| {
            let view = plain_view();
            let mut stack = openapp_widget::InterceptionStack::new();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(scope, &mut stack, &mut effects);
            view.handle(&mut ctx, &char_key("+"));
            let event = input_recipe::KeyDown {
                modifiers: Modifiers::NONE.with_shift(true),
                ..input_recipe::KeyDown::new(Key::Character(typed.to_owned()))
            }
            .build();
            assert_eq!(
                view.handle(&mut ctx, &event),
                EventResult::Handled,
                "Shift+0 typed as {typed:?}"
            );
            assert_eq!(
                view.view_handle().view_mode_signal().peek(),
                openapp_scene::SceneViewMode::ActualSize(openapp_scene::ScenePixelUnit::Device),
                "Shift+0 typed as {typed:?}"
            );
        });
    }
}

/// Turning `viewing_keys` on adds keys and never changes what a canvas key
/// does: every canvas key leaves an opted-in view exactly where it leaves a
/// plain one.
#[test]
fn viewing_keys_add_keys_and_never_change_a_canvas_key() {
    run(|scope| {
        let shifted = |k: Key| {
            input_recipe::KeyDown {
                modifiers: Modifiers::NONE.with_shift(true),
                ..input_recipe::KeyDown::new(k)
            }
            .build()
        };
        let canvas_keys = [
            key(Key::ArrowRight),
            key(Key::ArrowDown),
            shifted(Key::ArrowLeft),
            shifted(Key::ArrowUp),
            char_key("+"),
            char_key("="),
            char_key("-"),
            char_key("+"),
            char_key("0"),
            char_key("+"),
            shifted(Key::Character("0".to_owned())),
        ];
        let plain = plain_view();
        let viewing = plain_view().viewing_keys(true);
        let bounds = Signal::new(Some(Rect::new(0.0, 0.0, 200.0, 100.0)));
        let _plain_binding = plain.geometry().unwrap().bind(bounds.read_only());
        let _viewing_binding = viewing.geometry().unwrap().bind(bounds.read_only());
        let mut stack = openapp_widget::InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut stack, &mut effects);
        plain.handle(&mut ctx, &UiEvent::FocusGained);
        viewing.handle(&mut ctx, &UiEvent::FocusGained);
        for event in &canvas_keys {
            let a = plain.handle(&mut ctx, event);
            let b = viewing.handle(&mut ctx, event);
            assert_eq!(a, EventResult::Handled, "{event:?} is a canvas key");
            assert_eq!(b, a, "{event:?} is handled the same with viewing keys on");
            assert_eq!(
                viewing.viewport_peek(),
                plain.viewport_peek(),
                "{event:?} moves an opted-in view exactly as a plain one"
            );
        }
    });
}

#[test]
fn keyboard_zoom_stays_inside_the_views_band() {
    run(|scope| {
        let view = plain_view()
            .gestures(ViewportGestures::default().zoom_bounds(ZoomBounds::new(0.5, 2.0)));
        let mut stack = openapp_widget::InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut stack, &mut effects);
        for _ in 0..50 {
            view.handle(&mut ctx, &char_key("+"));
        }
        assert_eq!(view.viewport_peek().zoom().get(), 2.0);
        for _ in 0..50 {
            view.handle(&mut ctx, &char_key("-"));
        }
        assert_eq!(view.viewport_peek().zoom().get(), 0.5);
    });
}

#[test]
fn shift_arrows_pan_a_scene_whose_plain_arrows_navigate_objects() {
    run(|scope| {
        let view = SceneView::with_nodes(vec![
            Node {
                id: 1,
                semantic: true,
            },
            Node {
                id: 2,
                semantic: true,
            },
        ]);
        let bounds = Signal::new(Some(Rect::new(0.0, 0.0, 400.0, 100.0)));
        let _binding = view.geometry().unwrap().bind(bounds.read_only());
        let mut stack = openapp_widget::InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut stack, &mut effects);
        view.handle(&mut ctx, &UiEvent::FocusGained);
        let focused = view.focused_node();
        let pan = view.viewport_peek().pan();
        assert_eq!(
            view.handle(
                &mut ctx,
                &input_recipe::KeyDown {
                    modifiers: Modifiers::NONE.with_shift(true),
                    ..input_recipe::KeyDown::new(Key::ArrowRight)
                }
                .build()
            ),
            EventResult::Handled
        );
        assert_ne!(view.viewport_peek().pan(), pan, "Shift+arrow pans");
        assert_eq!(
            view.focused_node(),
            focused,
            "Shift+arrow does not move between objects"
        );
        view.handle(&mut ctx, &char_key("+"));
        assert!(
            view.viewport_peek().zoom().get() > 1.0,
            "`+` zooms a navigable scene too"
        );
    });
}

#[test]
fn a_canvas_without_objects_announces_a_name_and_its_zoom() {
    run(|_| {
        let view = plain_view();
        let node = view
            .accessibility()
            .expect("the focusable canvas publishes a node, so its Tab stop is announced");
        assert_eq!(node.role, openapp_a11y::AxRole::Group);
        assert!(node.name.as_deref().is_some_and(|n| !n.is_empty()));
        let value = node.value.clone().unwrap_or_default();
        assert!(
            value.contains("100"),
            "the value states the zoom percentage: {value:?}"
        );
        view.zoom_at(openapp_geo::space::Point::new(0.0, 0.0), 2.0);
        let value = view.accessibility().unwrap().value.unwrap_or_default();
        assert!(
            value.contains("200"),
            "the readout follows the zoom: {value:?}"
        );
    });
}

#[test]
fn scene_view_takes_the_shared_accessibility_declaration() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/scene_view.rs"),
    )
    .unwrap();
    assert!(
        source.contains("Accessible for SceneView<N>"),
        "SceneView implements the shared `Accessible` builder (label / role / hidden)"
    );
}

#[test]
fn set_viewport_clamps_into_the_views_band() {
    run(|_| {
        // A wide-band view produces a zoom far outside a narrower view's band.
        let wide = plain_view()
            .gestures(ViewportGestures::default().zoom_bounds(ZoomBounds::new(0.01, 100.0)));
        wide.zoom_at(openapp_geo::space::Point::new(0.0, 0.0), 50.0);
        let fifty = wide.viewport_peek();
        assert_eq!(fifty.zoom().get(), 50.0);

        let narrow = plain_view()
            .gestures(ViewportGestures::default().zoom_bounds(ZoomBounds::new(0.01, 40.0)));
        narrow.set_viewport(fifty);
        assert_eq!(
            narrow.viewport_peek().zoom().get(),
            40.0,
            "set_viewport clamps into the view's band, as a gesture does"
        );
    });
}

#[test]
fn a_wide_band_zoom_is_expressible_through_with_zoom() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/viewport.rs"),
    )
    .unwrap();
    assert!(
        source.contains("pub fn with_zoom(mut self, zoom: Zoom) -> Self"),
        "`Viewport::with_zoom` takes a `Zoom` (built by `Zoom::new` or `Zoom::clamped`), so \
         a band other than the stock one can be seeded"
    );
}

#[test]
fn absolute_zoom_setters_take_a_zoom_and_relative_ones_a_factor() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/viewport.rs"),
    )
    .unwrap();
    for absolute in [
        "pub fn with_axis_zoom(mut self, horizontal: Zoom, vertical: Zoom) -> Self",
        "pub fn zoomed_to(self, focal: Point<Local>, zoom: Zoom) -> Self",
    ] {
        assert!(
            source.contains(absolute),
            "an absolute zoom setter takes a `Zoom`, like `with_zoom`: `{absolute}`"
        );
    }
    assert!(
        source.contains("pub fn zoomed_at(self, focal: Point<Local>, factor: f32) -> Self"),
        "a relative zoom takes a plain factor, which is not a zoom"
    );
}

#[test]
fn hit_testing_names_the_window_point_it_takes() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/scene_view.rs"),
    )
    .unwrap();
    assert!(
        !source.contains("hit_test_screen_point"),
        "the old screen-point name is gone"
    );
    let at = source
        .find("pub fn hit_test_window_point(")
        .expect("`SceneView::hit_test_window_point` present");
    let sig: String = source[at..]
        .split_once(") -> ")
        .unwrap()
        .0
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        sig.contains("Point<openapp_geo::space::Committed>"),
        "it takes a committed (window) point: {sig}"
    );
}
