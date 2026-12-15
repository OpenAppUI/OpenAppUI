//! Border reservations must reach editor geometry before paint.
use openapp_geo::{Insets, Size};
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Border, BorderStyle, ComputedStyle};
use openapp_widget::{Runtime, Styled, Widget};
use openapp_widgets::{text_area, text_field};
use openapp_widgets_testkit::on_main;

fn border(width: f32) -> Border {
    Border::new(width, BorderStyle::Solid, Color::from_rgba_u32(0))
}

#[test]
fn field_natural_height_reserves_transparent_border() {
    on_main(move || {
        let theme = ComputedStyle::root_default();
        let a = text_field(openapp_text::GapBuffer::from("abc"))
            .border(border(0.0))
            .build();
        let b = text_field(openapp_text::GapBuffer::from("abc"))
            .border(border(5.0))
            .build();
        let a = a
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(Some(160.0), None))
        .size;
        let b = b
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(Some(160.0), None))
        .size;
        assert_eq!(b.width, a.width);
        assert_eq!(b.height, a.height + 10.0);
    });
}

#[test]
fn area_natural_size_reserves_border_and_padding() {
    on_main(move || {
        let theme = ComputedStyle::root_default();
        let a = text_area(openapp_text::GapBuffer::from("abc"))
            .padding(Insets::ZERO)
            .border(border(0.0))
            .build();
        let b = text_area(openapp_text::GapBuffer::from("abc"))
            .padding(Insets::uniform(3.0))
            .border(border(5.0))
            .build();
        let a = a
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        let b = b
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        assert_eq!(b.width, a.width + 16.0);
        assert_eq!(b.height, a.height + 16.0);
    });
}

fn live_caret(area: bool) {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let edge = Signal::new(border(0.0));
        let widget = rt.scope_run(|| -> Box<dyn Widget> {
            if area {
                Box::new(
                    text_area(openapp_text::GapBuffer::from("abc"))
                        .padding(Insets::uniform(4.0))
                        .border(edge.clone())
                        .build(),
                )
            } else {
                Box::new(
                    text_field(openapp_text::GapBuffer::from("abc"))
                        .padding(Insets::uniform(4.0))
                        .border(edge.clone())
                        .build(),
                )
            }
        });
        let (id, _) = rt.insert_dyn_scoped(widget);
        rt.set_root(id);
        rt.layout(Size {
            width: 180.0,
            height: 80.0,
        });
        rt.prepare_geometry();
        let before = rt
            .arena()
            .caret_view_for(id, |v| v.local_rect())
            .flatten()
            .unwrap();
        edge.set(border(6.0));
        SignalRuntime::flush();
        rt.prepare_geometry();
        let after = rt
            .arena()
            .caret_view_for(id, |v| v.local_rect())
            .flatten()
            .unwrap();
        assert_eq!(
            after.origin.x,
            before.origin.x + 6.0,
            "caret must follow transparent border without paint"
        );
    });
}

#[test]
fn field_live_border_reaches_caret_before_paint() {
    live_caret(false);
}
#[test]
fn area_live_border_reaches_caret_before_paint() {
    live_caret(true);
}

#[test]
fn focused_border_reaches_field_caret_without_hover_geometry() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        use openapp_widget::pseudo;
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            text_field(openapp_text::GapBuffer::from("abc"))
                .padding(Insets::uniform(4.0))
                .border(border(2.0))
                .focus_style(Style::default().with_border(border(7.0)))
                .build()
        });
        let (id, _) = rt.arena_mut().insert(Box::new(widget));
        rt.set_root(id);
        rt.layout(Size {
            width: 180.0,
            height: 80.0,
        });
        rt.prepare_geometry();
        let caret = |rt: &Runtime| {
            rt.arena()
                .caret_view_for(id, |v| v.local_rect())
                .flatten()
                .unwrap()
        };
        let rest = caret(&rt);
        // Editor hover is intentionally unsupported — and since the card
        // `style-one-storage` that is STRUCTURAL: the field's `PseudoStates`
        // hardcode `hover = false`, so `Styleable::supports` reports no hover
        // and declaring one is rejected at the builder rather than stored and
        // silently ignored (there is no hover geometry left to leak).
        let rejected = std::panic::catch_unwind(|| {
            let _ = text_field(openapp_text::GapBuffer::from("abc"))
                .hover_style(Style::default().with_border(border(20.0)));
        });
        assert!(
            rejected.is_err(),
            "a text field must REJECT `.hover_style(..)`: it never resolves hover"
        );
        // This raw Runtime subject pins geometry before paint, so dispatch
        // real input without adding a painted frame.
        let hover_bounds = rt
            .bounds_for_test_support()
            .get(id)
            .expect("hover target bounds");
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::Point::new(
                    hover_bounds.origin.x + hover_bounds.size.width * 0.5,
                    hover_bounds.origin.y + hover_bounds.size.height * 0.5,
                ),
                modifiers: openapp_platform::Modifiers::default(),
            }
            .build(),
        );
        assert_ne!(
            rt.arena().pseudo_state_bits(id) & pseudo::HOVER,
            0,
            "actual pointer dispatch must hover the measured owner"
        );
        rt.prepare_geometry();
        assert_eq!(
            caret(&rt),
            rest,
            "the live HOVER bit moves no editor geometry"
        );
        // Use the production focus transition.
        rt.set_focus(Some(id));
        rt.prepare_geometry();
        assert_eq!(caret(&rt).origin.x, rest.origin.x + 5.0);
    });
}

#[test]
fn disabled_border_reaches_area_caret_before_paint() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let disabled = Signal::new(false);
        let widget = rt.scope_run(|| {
            text_area(openapp_text::GapBuffer::from("abc"))
                .padding(Insets::uniform(4.0))
                .border(border(2.0))
                .disabled(disabled.clone())
                .disabled_style(Style::default().with_border(border(7.0)))
                .build()
        });
        let (id, _) = rt.arena_mut().insert(Box::new(widget));
        rt.set_root(id);
        rt.layout(Size {
            width: 180.0,
            height: 80.0,
        });
        rt.prepare_geometry();
        let before = rt
            .arena()
            .caret_view_for(id, |v| v.local_rect())
            .flatten()
            .unwrap();
        disabled.set(true);
        SignalRuntime::flush();
        // Card w3-05: the runtime produces the DISABLED bit in `layout`, which
        // prepares geometry at its end — the next frame's pass, still before
        // any paint.
        rt.layout(Size {
            width: 180.0,
            height: 80.0,
        });
        let after = rt
            .arena()
            .caret_view_for(id, |v| v.local_rect())
            .flatten()
            .unwrap();
        assert_eq!(after.origin.x, before.origin.x + 5.0);
        assert_eq!(after.origin.y, before.origin.y + 5.0);
    });
}

/// The LAID-OUT height of an editor inside a (reactively) disabled COLUMN,
/// before and after ONE `layout` pass that follows the disable. Card `w3-03`
/// item 4: the editor resolves its `disabled` rung — here a wider border — for
/// its LAYOUT geometry (`content_insets`, the natural size) from the
/// runtime-PRODUCED bit, so an inherited disable grows the box exactly like an
/// own disable, in the SAME pass (owner ruling D4: the producer also runs
/// before the solve). (The caret origin alone would not tell: the geometry
/// pass already reads the produced bit since w3-05; the layout's insets did
/// not.)
///
/// The editor sits at its NATURAL height — a direct child of the disabled
/// column, above a fixed spacer. (C1 wrapped it in a lone `container()`, which
/// stretched it to the window's height, so no inset could ever show there.)
fn laid_out_height_growth_under_an_inherited_disable(
    build: impl FnOnce() -> Box<dyn Widget>,
) -> f32 {
    let mut rt = Runtime::new(WindowId::MAIN);
    let disabled = Signal::new(false);
    let d = disabled.clone();
    let root = rt.scope_run(move || {
        Box::new(
            openapp_widgets::column().child(
                openapp_widgets::column()
                    .disabled(d)
                    .child(build())
                    .child(openapp_widgets::spacer_of(40.0)),
            ),
        ) as Box<dyn Widget>
    });
    let (root, _) = rt.insert_dyn_scoped(root);
    rt.set_root(root);
    let size = Size {
        width: 180.0,
        height: 200.0,
    };
    rt.layout(size);
    let child = |rt: &Runtime, id| {
        let mut kids = Vec::new();
        rt.arena().get(id).expect("node").children(&mut kids);
        kids[0]
    };
    let editor = child(&rt, child(&rt, root));
    let height = |rt: &Runtime| {
        rt.bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == editor)
            .map(|(_, r)| r.size.height)
            .expect("the editor's committed rect")
    };
    let before = height(&rt);
    disabled.set(true);
    SignalRuntime::flush();
    rt.layout(size);
    height(&rt) - before
}

#[test]
fn an_inherited_disable_reaches_the_area_insets() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        openapp_text::install_default_text_model_registry_factory();
        let growth = laid_out_height_growth_under_an_inherited_disable(|| {
            Box::new(
                text_area(openapp_text::GapBuffer::from("abc"))
                    .padding(Insets::uniform(4.0))
                    .border(border(2.0))
                    .disabled_style(Style::default().with_border(border(7.0)))
                    .build(),
            )
        });
        assert!(
            (growth - 10.0).abs() < 1e-3,
            "a TextArea inside a disabled column resolves its `disabled_style` \
             border (2 → 7, top + bottom) for LAYOUT from the runtime's bit, in the \
             same pass (own input is `false`); grew {growth}"
        );
    });
}

/// The compound control of card `w3-03` item 4: SplitButton's pill insets
/// read the union of its halves' PRODUCED bits (its `state_sources`), so an
/// inherited disable widens its `disabled_style` border in the same pass.
#[test]
fn an_inherited_disable_reaches_the_split_button_insets() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        let growth = laid_out_height_growth_under_an_inherited_disable(|| {
            Box::new(
                openapp_widgets::split_button(
                    Signal::new(false),
                    openapp_platform_services::MenuDef::new(
                        "File",
                        vec![openapp_platform_services::MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.surface_style.editor_box_integration.rs:323", openapp_signals::Event::new())],
                    ),
                )
                .border(border(2.0))
                .disabled_style(Style::default().with_border(border(7.0))),
            )
        });
        assert!(
            (growth - 10.0).abs() < 1e-3,
            "a SplitButton inside a disabled column resolves its `disabled_style` border \
             (2 → 7, top + bottom) for LAYOUT from the runtime's bits, in the same pass; \
             grew {growth}"
        );
    });
}

#[test]
fn an_inherited_disable_reaches_the_field_insets() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        openapp_text::install_default_text_model_registry_factory();
        let growth = laid_out_height_growth_under_an_inherited_disable(|| {
            Box::new(
                text_field(openapp_text::GapBuffer::from("abc"))
                    .padding(Insets::uniform(4.0))
                    .border(border(2.0))
                    .disabled_style(Style::default().with_border(border(7.0)))
                    .build(),
            )
        });
        assert!(
            (growth - 10.0).abs() < 1e-3,
            "a TextField inside a disabled column resolves its `disabled_style` \
             border (2 → 7, top + bottom) for LAYOUT from the runtime's bit, in the \
             same pass (own input is `false`); grew {growth}"
        );
    });
}

#[test]
fn area_row_constraints_include_the_same_bands_as_measurement() {
    on_main(|| {
        use openapp_style::Dimension;
        let area = text_area(openapp_text::GapBuffer::from("abc"))
            .min_rows(2)
            .max_rows(Some(2))
            .padding(Insets::uniform(3.0))
            .border(border(5.0))
            .build();
        let bare = text_area(openapp_text::GapBuffer::from("abc"))
            .min_rows(2)
            .max_rows(Some(2))
            .padding(Insets::ZERO)
            .border(border(0.0))
            .build();
        let a = area.layout_style();
        let b = bare.layout_style();
        match (a.min_height, b.min_height, a.max_height, b.max_height) {
            (
                Some(Dimension::Px(a)),
                Some(Dimension::Px(b)),
                Some(Dimension::Px(c)),
                Some(Dimension::Px(d)),
            ) => {
                assert_eq!(a, b + 16.0);
                assert_eq!(c, d + 16.0);
            }
            _ => panic!("row counts must produce definite outer constraints"),
        }
    });
}
