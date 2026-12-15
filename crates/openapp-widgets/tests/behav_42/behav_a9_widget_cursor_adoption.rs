//! Cursor declarations on every existing Styled adopter reach the runtime.
//!
//! Widget::style_properties borrows the widget's StyleProps storage. Its cursor
//! field is None when unset and Some(MaybeSignal) when explicitly declared;
//! borrowing storage does not itself resolve the declaration.
//!
//! Unit checks cover access to declarations and retained intrinsic cursors.
//! Runtime checks cover all 13 adopters, including mounted text-builder outputs,
//! and verify that an explicit declaration overrides a widget's built-in cursor.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::ImageSource;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, Modifiers};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{code_area, code_area_shared, rich_doc_area, ImageWidget, Styled};

// ── UNIT: the `cursor` property is reachable + surfaces via style_properties ──

fn magenta_png() -> Vec<u8> {
    // These tests never depend on a DECODED image: the unit cases only exercise
    // builders + `style_properties`, and the harness case resolves the cursor
    // from layout + hit-test (driven by `intrinsic_width`/`height`), not pixels.
    // An empty source decodes to nothing (the documented no-op surface) — which
    // is all we need.
    Vec::new()
}

#[test]
fn image_adopts_cursor_property() {
    // The builder chain compiles ⇒ ImageWidget implements `Styled` (opacity /
    // corner_radius / cursor are the trait defaults, no inherent shadow).
    let bare = ImageWidget::new(ImageSource::Bytes(magenta_png().into()))
        .opacity(0.5)
        .corner_radius(4.0);
    assert_eq!(
        Widget::style_properties(&bare)
            .and_then(|props| props.cursor.as_ref())
            .map(|cursor| cursor.get()),
        None,
        "an ImageWidget with no cursor property surfaces None (ImageWidget has no built-in \
         cursor either — its only channel is the property)"
    );

    let grabby =
        ImageWidget::new(ImageSource::Bytes(magenta_png().into())).cursor(CursorIcon::Grabbing);
    assert_eq!(
        Widget::style_properties(&grabby)
            .and_then(|props| props.cursor.as_ref())
            .map(|cursor| cursor.get()),
        Some(CursorIcon::Grabbing),
        "CARD A9: an ImageWidget's `.cursor(Grabbing)` surfaces through style_properties"
    );
}

#[test]
fn code_area_adopts_cursor_property_over_builtin_ibeam() {
    let bare = code_area(openapp_text::GapBuffer::from("fn main() {}"));
    assert_eq!(
        Widget::style_properties(&bare)
            .and_then(|props| props.cursor.as_ref())
            .map(|cursor| cursor.get()),
        None,
        "no cursor property → borrowed props.cursor is None (falls through to the IBeam \
         built-in)"
    );
    // The built-in is still IBeam — no regression.
    assert_eq!(
        Widget::cursor_icon(
            &bare,
            openapp_geo::space::Point::<openapp_geo::space::Local>::new(1.0, 1.0)
        ),
        Some(CursorIcon::IBeam),
        "CodeArea keeps its built-in IBeam cursor_icon"
    );

    let grabby =
        code_area(openapp_text::GapBuffer::from("fn main() {}")).cursor(CursorIcon::Grabbing);
    assert_eq!(
        Widget::style_properties(&grabby)
            .and_then(|props| props.cursor.as_ref())
            .map(|cursor| cursor.get()),
        Some(CursorIcon::Grabbing),
        "CARD A9/G87: CodeArea's `.cursor(Grabbing)` surfaces through \
         style_properties — which the §5.4 walk consults BEFORE the IBeam \
         built-in, so the property wins"
    );
    // font_family / font_size builders still reachable (the trait vocabulary):
    let _ = code_area(openapp_text::GapBuffer::from("x"))
        .font_family("Courier")
        .font_size(15.0);
}

#[test]
fn rich_doc_area_adopts_cursor_property_over_builtin() {
    let bare = rich_doc_area();
    assert_eq!(
        Widget::style_properties(&bare)
            .and_then(|props| props.cursor.as_ref())
            .map(|cursor| cursor.get()),
        None,
        "no cursor property → borrowed props.cursor is None (falls through to the region \
         built-ins — IBeam / table-border EwResize / NsResize)"
    );

    let grabby = rich_doc_area().cursor(CursorIcon::Grabbing).font_size(20.0);
    assert_eq!(
        Widget::style_properties(&grabby)
            .and_then(|props| props.cursor.as_ref())
            .map(|cursor| cursor.get()),
        Some(CursorIcon::Grabbing),
        "CARD A9/G87: RichDocArea's `.cursor(Grabbing)` surfaces through \
         style_properties"
    );
}

// ── HARNESS: the full App → Runtime → HeadlessHarness accessor path ──

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn code_area_harness(with_cursor: Option<CursorIcon>) -> HeadlessHarness<WidgetApp> {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "fn main() {}\nlet x = 1;",
    ));
    let app = WidgetApp::new(move || {
        let mut ca = code_area_shared(model.clone());
        if let Some(c) = with_cursor {
            ca = ca.cursor(c);
        }
        WidgetApp::root(ca)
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
    h
}

/// The harness accessor is seeded to the platform default before any MouseMove.
#[test]
fn harness_resolved_cursor_seeded_default() {
    let h = code_area_harness(None);
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Default,
        "CARD A9: last_resolved_cursor() is the platform default before the \
         first MouseMove"
    );
}

/// A real editor with NO cursor property: a MouseMove resolves the built-in
/// IBeam, read straight off the harness accessor.
#[test]
fn harness_editor_no_property_resolves_ibeam() {
    let mut h = code_area_harness(None);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(60.0, 40.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::IBeam,
        "a real CodeArea with no cursor property resolves its built-in IBeam"
    );
}

/// The SAME real editor with `.cursor(Grabbing)`: the property BEATS the
/// built-in IBeam through the whole App → Runtime → accessor path (G87).
#[test]
fn harness_editor_property_beats_builtin_ibeam() {
    let mut h = code_area_harness(Some(CursorIcon::Grabbing));
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(60.0, 40.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Grabbing,
        "CARD A9/G87: a real CodeArea with `.cursor(Grabbing)` resolves Grabbing \
         — the property beats the built-in IBeam, observed through the harness \
         accessor with no recording closure"
    );
}

/// A real ImageWidget with `.cursor(Grabbing)` reaches the runtime resolution (the
/// affordance's own property channel), read off the harness accessor.
#[test]
fn harness_image_cursor_property_reaches_runtime() {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            ImageWidget::new(ImageSource::Bytes(magenta_png().into()))
                .width(120.0)
                .height(80.0)
                .cursor(CursorIcon::Grabbing),
        )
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
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(30.0, 30.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Grabbing,
        "CARD A9/G87: an ImageWidget affordance's `.cursor(Grabbing)` reaches the \
         runtime resolution and is reported by the harness accessor"
    );
}

/// Every existing Styled adopter exposes its declaration on the mounted
/// Widget, including builders that transfer properties during build().
#[test]
fn all_styled_adopters_resolve_their_cursor_through_runtime() {
    use openapp_text::{RichStyle, StyledString};
    use openapp_widgets::{
        column, container, group_box, rich_text_area, rich_text_field, row, text, text_area,
        text_field, toolbar,
    };
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let rich = || StyledString::with_text("cursor", RichStyle::plain());
            let widgets: Vec<(&str, Box<dyn Widget>)> = vec![
                (
                    "Image",
                    Box::new(
                        ImageWidget::new(ImageSource::Bytes(Vec::<u8>::new().into()))
                            .cursor(CursorIcon::Wait),
                    ),
                ),
                ("Container", Box::new(container().cursor(CursorIcon::Wait))),
                ("Row", Box::new(row().cursor(CursorIcon::Wait))),
                ("Column", Box::new(column().cursor(CursorIcon::Wait))),
                (
                    "GroupBox",
                    Box::new(group_box("cursor").cursor(CursorIcon::Wait)),
                ),
                ("Toolbar", Box::new(toolbar().cursor(CursorIcon::Wait))),
                ("Text", Box::new(text("cursor").cursor(CursorIcon::Wait))),
                (
                    "CodeArea",
                    Box::new(
                        code_area(openapp_text::GapBuffer::from("cursor")).cursor(CursorIcon::Wait),
                    ),
                ),
                (
                    "RichDocArea",
                    Box::new(rich_doc_area().cursor(CursorIcon::Wait)),
                ),
                (
                    "TextField",
                    Box::new(
                        text_field(openapp_text::GapBuffer::from("cursor"))
                            .cursor(CursorIcon::Wait)
                            .build(),
                    ),
                ),
                (
                    "TextArea",
                    Box::new(
                        text_area(openapp_text::GapBuffer::from("cursor"))
                            .cursor(CursorIcon::Wait)
                            .build(),
                    ),
                ),
                (
                    "RichTextField",
                    Box::new(rich_text_field(rich()).cursor(CursorIcon::Wait).build()),
                ),
                (
                    "RichTextArea",
                    Box::new(rich_text_area(rich()).cursor(CursorIcon::Wait).build()),
                ),
            ];
            for (index, (name, widget)) in widgets.into_iter().enumerate() {
                let mut runtime =
                    openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
                        std::num::NonZeroU64::new(920 + index as u64).unwrap(),
                    ));
                let (root, _handle) = runtime.insert_dyn_scoped(widget);
                runtime.set_root(root);
                runtime.layout(WIN);
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(1.0, 1.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Wait, "{name}");
            }
        });
    });
}

use openapp_widget::Sizable as _;
