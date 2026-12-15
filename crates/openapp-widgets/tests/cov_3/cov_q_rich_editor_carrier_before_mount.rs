//! **A boxed rich editor wrapped in a context-menu carrier before any instance
//! of its type has mounted shares the editor's native binding** (api Q; API
//! heat 3 lane W, ruling 4).
//!
//! The carrier (`ContextMenuWrapper::new`) reads the child's
//! `WidgetInternals::context_menu_binding` at construction. A boxed editor
//! answers it only once its concrete type registered its `WidgetProbes` on the
//! thread. `RichTextArea` / `RichTextField` used to register at mount only, so
//! a carrier built first minted a second binding: the carrier's policy never
//! reached the editor, which kept presenting its own default menu.
//!
//! Each editor here is instantiated over a model type no other test mounts
//! (`Fresh`, a delegating newtype local to this file), so the probe registry
//! holds no entry for its type when the carrier is built, whatever ran earlier
//! on the shared main thread.
use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::ContextMenuPolicy;
use openapp_text::{
    BoundaryInsertionStyle, BytePos, RichStyle, StyledString, StyledTextModel, TextError, TextModel,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_text_area, rich_text_field, WidgetContextMenu};
use openapp_widgets_testkit::{on_main, MountSpec};

/// A styled model type of this file alone: a `StyledString` behind a newtype.
struct Fresh(StyledString);
impl TextModel for Fresh {
    fn len(&self) -> BytePos {
        self.0.len()
    }
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        self.0.text_slice(range)
    }
    fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError> {
        self.0.replace(range, with)
    }
    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        self.0.set_composition(range, text)
    }
    fn commit_composition(&mut self) {
        self.0.commit_composition()
    }
    fn composition_range(&self) -> Option<Range<usize>> {
        self.0.composition_range()
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        self.0.prev_boundary(pos)
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        self.0.next_boundary(pos)
    }
    fn version(&self) -> u64 {
        self.0.version()
    }
}
impl StyledTextModel for Fresh {
    type Style = RichStyle;
    fn runs_in(
        &self,
        range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &RichStyle)> + '_> {
        self.0.runs_in(range)
    }
    fn replace_styled(&mut self, range: Range<BytePos>, text: &str, style: RichStyle) -> BytePos {
        self.0.replace_styled(range, text, style)
    }
    fn set_style(&mut self, range: Range<BytePos>, style: RichStyle) {
        self.0.set_style(range, style)
    }
    fn style_at(&self, pos: BytePos) -> &RichStyle {
        self.0.style_at(pos)
    }
    fn boundary_insertion_style(&self, pos: BytePos, mode: BoundaryInsertionStyle) -> RichStyle {
        self.0.boundary_insertion_style(pos, mode)
    }
}

struct Restore(openapp_test_worker::reset_registry::Registry);
impl Drop for Restore {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
    }
}

fn model() -> Fresh {
    Fresh(StyledString::with_text("rich words", RichStyle::plain()))
}

/// Mount `editor()` boxed and wrapped in a carrier whose policy counts its
/// evaluations, right-click the editor, and return the count.
fn carrier_policy_runs(editor: impl Fn() -> Box<dyn Widget> + 'static) -> usize {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )
    .unwrap();
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .unwrap();
    openapp_platform_services::set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
    let _restore = Restore(registry);
    openapp_text::install_default_text_model_registry_factory();
    let runs = Rc::new(Cell::new(0usize));
    let count = runs.clone();
    let app = WidgetApp::new(move || {
        let count = count.clone();
        // Built, boxed and wrapped before the harness mounts anything.
        WidgetApp::root(editor().context_menu(move |_request, _defaults| {
            count.set(count.get() + 1);
            None
        }))
    });
    let mut harness = MountSpec::new(Size {
        width: 400.0,
        height: 140.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        harness.tick();
    }
    harness.right_click_at(Point::new(24.0, 14.0));
    harness.tick();
    harness.tick();
    runs.get()
}

// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=a boxed RichTextArea / RichTextField wrapped in a context-menu carrier before any mount of its type shares its native binding: the carrier's policy runs on the editor's right-click
#[test]
fn a_boxed_rich_editor_wrapped_before_mount_shares_its_native_binding() {
    on_main(|| {
        let area = carrier_policy_runs(|| rich_text_area(model()).build().into_boxed_widget());
        let field = carrier_policy_runs(|| rich_text_field(model()).build().into_boxed_widget());
        assert_eq!((area, field), (1, 1),
            "the carrier's policy must run on the rich editor's right-click (RichTextArea, RichTextField): \
             a carrier built before the editor type mounted minted a second binding");
    });
}
