//! Focus reveal keeps actual composite chrome and focused ink inside the viewport.
//! The wheel and nested controls preserve user placement and original leaf reveal.
//! Natural Runtime::new has no adapter; no HeadlessHarness or App installer seam.
//! Geometry checks use the actual owner ink recorded by production paint, not
//! armed damage reach or an assumed focus-ring pixel width. MockPainter exercises
//! production chrome painting; these are geometry/paint-state, not raster proofs.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, ScrollPhase, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Accessible, Runtime, Sizable, Styled};
use openapp_widgets::{
    column, combobox, container, group_box, scroll_area, spacer_of, text_field_bound,
    ScrollController,
};

use crate::common::on_main;

const WINDOW: Size = Size {
    width: 320.0,
    height: 220.0,
};
const EPS: f32 = 0.001;

fn tick(runtime: &mut Runtime, painter: &mut MockPainter) {
    assert!(
        !runtime.has_adapter_handle(),
        "natural Runtime must stay NoAdapter"
    );
    runtime.tick(&[], WINDOW, painter);
    assert!(
        !runtime.has_adapter_handle(),
        "paint must not install an adapter"
    );
}

fn mounted(name: &str, runtime: &Runtime, root: WidgetId) -> WidgetId {
    let found = runtime.find(
        openapp_platform::query::Query::type_name(name)
            .mounted()
            .in_subtree(root),
    );
    assert_eq!(found.len(), 1, "fixture needs one actual {name}");
    found[0]
}

fn allocation(runtime: &Runtime, id: WidgetId) -> Rect {
    runtime
        .native_allocation_for_test(id)
        .expect("actual full live allocation")
}

fn owner_ink(runtime: &Runtime, id: WidgetId) -> Rect {
    let bounds = allocation(runtime, id);
    let ink = runtime.arena().get(id).expect("live owner").ink_overflow();
    Rect::new(
        bounds.origin.x - ink.left,
        bounds.origin.y - ink.top,
        bounds.size.width + ink.left + ink.right,
        bounds.size.height + ink.top + ink.bottom,
    )
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.size.width > 0.0
        && inner.size.height > 0.0
        && inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + EPS
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + EPS
}

struct ComboFixture {
    runtime: Runtime,
    painter: MockPainter,
    controller: ScrollController,
    area: WidgetId,
    owner: WidgetId,
    leaf: WidgetId,
    resting_ink: Insets,
}

fn combo_fixture(hidden: bool) -> ComboFixture {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::caret::install_default_text_model_registry_factory();
    let controller = ScrollController::new();
    let c = controller.clone();
    let mut runtime = Runtime::new(WindowId::MAIN);
    let root = runtime.scope_run(move || {
        let combo = combobox::<String>(Signal::new(String::new()));
        let combo = if hidden {
            combo.accessibility_hidden()
        } else {
            combo
        };
        let combo = combo.width(240.0);
        scroll_area(
            container().padding(Insets::uniform(16.0)).body(
                column()
                    .child(spacer_of(800.0))
                    .child(combo)
                    .child(spacer_of(800.0)),
            ),
        )
        .with_controller(c)
    });
    let (root, _handle) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root);
    let mut painter = MockPainter::new();
    for _ in 0..3 {
        tick(&mut runtime, &mut painter);
    }
    let owner = mounted("Combobox", &runtime, root);
    let leaf = mounted("TextField", &runtime, root);
    assert!(
        runtime.arena().is_ax_suppressed(leaf),
        "production Combobox suppresses its actual field"
    );
    assert_eq!(runtime.arena().is_ax_suppressed(owner), hidden);
    assert!(
        !contains(allocation(&runtime, root), allocation(&runtime, leaf)),
        "field starts below fold"
    );
    let resting_ink = runtime.arena().get(owner).unwrap().ink_overflow();
    ComboFixture {
        runtime,
        painter,
        controller,
        area: root,
        owner,
        leaf,
        resting_ink,
    }
}

#[test]
fn suppressed_combo_field_reveals_actual_painted_owner_ink_without_an_adapter() {
    on_main(|| {
        for hidden in [false, true] {
            let mut f = combo_fixture(hidden);
            // This public entry stamps focus/focus-within pseudo state. Direct
            // focus_mut().focus would bypass it and never exercise the ring.
            f.runtime.set_focus(Some(f.leaf));
            tick(&mut f.runtime, &mut f.painter); // initial offscreen reveal
            assert!(f.controller.offset_signal().peek().y > 0.0);
            tick(&mut f.runtime, &mut f.painter); // visible focus chrome paints
            tick(&mut f.runtime, &mut f.painter); // refinement placement is painted
            let viewport = allocation(&f.runtime, f.area);
            let field = allocation(&f.runtime, f.leaf);
            let host = allocation(&f.runtime, f.owner);
            let ink = owner_ink(&f.runtime, f.owner);
            let focused_ink = f.runtime.arena().get(f.owner).unwrap().ink_overflow();
            assert!(
                focused_ink.bottom > f.resting_ink.bottom,
                "precondition: real focused surface paint recorded additional ring ink"
            );
            assert!(
                contains(viewport, field),
                "actual leaf fits, hidden={hidden}: {field:?}"
            );
            // Original production reveals only the suppressed field. Its field
            // fits while the surrounding host/ring extends past the viewport.
            assert!(
                contains(viewport, host),
                "composite chrome allocation clipped: {host:?} in {viewport:?}"
            );
            assert!(
                contains(viewport, ink),
                "actual focused owner ink clipped: {ink:?} in {viewport:?}"
            );
            assert_eq!(f.runtime.focus().focused().map(|h| h.id()), Some(f.leaf));
            assert_eq!(f.runtime.arena().is_ax_suppressed(f.owner), hidden);
        }
    });
}

#[test]
fn user_wheel_between_initial_reveal_and_paint_refinement_preserves_user_placement() {
    on_main(|| {
        let mut f = combo_fixture(false);
        f.runtime.set_focus(Some(f.leaf));
        tick(&mut f.runtime, &mut f.painter); // pending refinement can exist now
        let revealed = f.controller.offset_signal().peek();
        let generation = f.controller.user_scroll_signal().peek();
        let _ = f.runtime.dispatch_event(&UiEvent::Scroll {
            phase: ScrollPhase::Moved,
            pos: Point::new(100.0, 100.0),
            delta_x: 0.0,
            delta_y: -10_000.0,
            modifiers: Modifiers::NONE,
        });
        let user = f.controller.offset_signal().peek();
        assert_ne!(
            user, revealed,
            "actual user wheel moves the receiving viewport"
        );
        assert_ne!(
            f.controller.user_scroll_signal().peek(),
            generation,
            "user generation must advance"
        );
        for _ in 0..6 {
            tick(&mut f.runtime, &mut f.painter);
        }
        assert_eq!(
            f.controller.offset_signal().peek(),
            user,
            "refinement must not fight user wheel"
        );
        assert_eq!(f.runtime.focus().focused().map(|h| h.id()), Some(f.leaf));
    });
}

#[test]
fn owner_above_inner_viewport_keeps_leaf_reveal_and_does_not_move_a_sibling() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::caret::install_default_text_model_registry_factory();
        let outer = ScrollController::new();
        let inner = ScrollController::new();
        let sibling = ScrollController::new();
        let (oc, ic, sc) = (outer.clone(), inner.clone(), sibling.clone());
        let mut runtime = Runtime::new(WindowId::MAIN);
        let root = runtime.scope_run(move || {
            let field = text_field_bound(Signal::new(String::new()))
                .accessibility_hidden()
                .spellcheck(false)
                .build()
                .width(200.0);
            let inside = scroll_area(
                column()
                    .child(spacer_of(900.0))
                    .child(field)
                    .child(spacer_of(100.0)),
            )
            .with_controller(ic)
            .height(140.0)
            .width(220.0);
            let chrome = group_box("Declared control")
                .accessibility_role(openapp_a11y::AxRole::ComboBox)
                .padding(Insets::ZERO)
                .height(170.0)
                .width(240.0)
                .body(inside);
            let other = scroll_area(column().child(spacer_of(700.0)))
                .with_controller(sc)
                .height(120.0);
            scroll_area(
                container()
                    .padding(Insets {
                        left: 32.0,
                        right: 32.0,
                        top: 16.0,
                        bottom: 16.0,
                    })
                    .body(
                        column()
                            .child(spacer_of(800.0))
                            .child(chrome)
                            .child(other)
                            .child(spacer_of(200.0)),
                    ),
            )
            .with_controller(oc)
        });
        let (root, _handle) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root);
        let mut painter = MockPainter::new();
        for _ in 0..3 {
            tick(&mut runtime, &mut painter);
        }
        let leaf = mounted("TextField", &runtime, root);
        let owner = mounted("GroupBox", &runtime, root);
        // Use the existing __test-support path reader, with no new observer/API.
        let inner_area = runtime
            .focus_path(leaf)
            .into_iter()
            .rev()
            .find(|id| {
                runtime
                    .arena()
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "ScrollArea")
            })
            .expect("field's inner ScrollArea");
        assert_eq!(
            runtime.arena().get(inner_area).unwrap().type_name(),
            "ScrollArea"
        );
        let initial_viewport = allocation(&runtime, root);
        let initial_chrome = owner_ink(&runtime, owner);
        assert!(
            initial_chrome.origin.x >= initial_viewport.origin.x
                && initial_chrome.origin.x + initial_chrome.size.width
                    <= initial_viewport.origin.x + initial_viewport.size.width,
            "precondition: owner shadow fits horizontally before focus; this pins vertical reveal"
        );
        runtime.set_focus(Some(leaf));
        for _ in 0..3 {
            tick(&mut runtime, &mut painter);
        }
        assert!(
            inner.offset_signal().peek().y > 0.0,
            "original actual-leaf reveal retained"
        );
        assert!(
            outer.offset_signal().peek().y > 0.0,
            "outer viewport brings owner into view"
        );
        assert_eq!(
            sibling.offset_signal().peek().y,
            0.0,
            "unrelated sibling untouched"
        );
        assert!(
            contains(allocation(&runtime, inner_area), allocation(&runtime, leaf)),
            "actual leaf fits its inner viewport"
        );
        let outer_box = allocation(&runtime, root);
        let chrome_ink = owner_ink(&runtime, owner);
        assert!(contains(outer_box, chrome_ink),
            "owner's own ink fits outer viewport: ink={chrome_ink:?}, viewport={outer_box:?}, inner={:?}, leaf={:?}, owner_role={:?}",
            allocation(&runtime, inner_area), allocation(&runtime, leaf), runtime.arena().declared_ax_role(owner));
    });
}

use openapp_widget::{Widget, WidgetHandle};

#[test]
fn ended_focus_acquisition_cancels_refinement_even_when_identity_returns_before_paint() {
    on_main(|| {
        for direct_manager in [false, true] {
            let door = if direct_manager {
                "FocusManager direct"
            } else {
                "Runtime public"
            };
            let mut f = combo_fixture(false);
            f.runtime.set_focus(Some(f.leaf));
            tick(&mut f.runtime, &mut f.painter); // initial offscreen reveal only
            let initial_offset = f.controller.offset_signal().peek();
            let initial_generation = f.controller.user_scroll_signal().peek();
            assert!(
                initial_offset.y > 0.0,
                "{door}: real initial reveal moved the viewport"
            );
            assert_eq!(f.runtime.focus().focused().map(|h| h.id()), Some(f.leaf));

            // End the acquisition and reacquire the SAME actual leaf before
            // its ensuing paint. No frame/event/wheel occurs between these.
            if direct_manager {
                f.runtime.focus_mut().blur();
                assert!(
                    f.runtime.focus().focused().is_none(),
                    "{door}: actual intervening blur"
                );
                f.runtime
                    .focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(f.leaf));
            } else {
                f.runtime.blur();
                assert!(
                    f.runtime.focus().focused().is_none(),
                    "{door}: actual intervening blur"
                );
                f.runtime.set_focus(Some(f.leaf));
            }
            assert_eq!(
                f.runtime.focus().focused().map(|h| h.id()),
                Some(f.leaf),
                "{door}: final identity really matches the former holder"
            );
            // A model positions this viewport after the acquisition ended.
            // No user-scroll epoch changes: only the ended acquisition can
            // invalidate the old debt. That debt must not undo the model.
            f.controller.scroll_to_top();
            let model_offset = f.controller.offset_signal().peek();
            assert_ne!(
                model_offset, initial_offset,
                "actual model placement moved the viewport"
            );

            for frame in 1..=3 {
                tick(&mut f.runtime, &mut f.painter);
                assert_eq!(
                    f.controller.user_scroll_signal().peek(),
                    initial_generation,
                    "{door}: cancellation is from ended acquisition, with no user scroll"
                );
                assert_eq!(f.runtime.focus().focused().map(|h| h.id()), Some(f.leaf));
                assert_eq!(f.controller.offset_signal().peek(), model_offset,
                    "{door}, frame {frame}: ended acquisition's refinement must not undo later model placement");
            }
        }
    });
}
