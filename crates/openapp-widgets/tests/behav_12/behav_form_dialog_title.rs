//! **`FormDialog` renders its `.title(..)` as a header**, the
//! consistent expand of the ModalDialog title fix to the typed-form dialog.
//!
//! - `titled_form_renders_a_text_title_child` — a titled FormDialog has a `Text`
//!   header child in addition to its wrapper child.
//! - `titled_form_wrapper_sits_below_the_title_band` — the wrapper is placed
//!   BELOW the title (no overlap), not at the full inner top.
//! - `untitled_form_has_no_title_child` — no-regression: untitled → no header.
//!
//! Authored RED at HEAD (FormDialog's title is a11y-only). AP#18 revert-replay:
//! reverting the header adoption re-REDs these while the untitled lock stays GREEN.

#![allow(clippy::bool_assert_comparison)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

fn snapshot_of(
    runtime: &Runtime,
    id: WidgetId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
}

fn children_meta(
    runtime: &Runtime,
    parent: WidgetId,
) -> Vec<(
    WidgetId,
    String,
    Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
)> {
    let arena = runtime.arena();
    let mut ids = Vec::new();
    if let Some(w) = arena.get(parent) {
        w.children(&mut ids);
    }
    ids.into_iter()
        .map(|id| {
            let name = arena
                .get(id)
                .map(|w| w.type_name().to_string())
                .unwrap_or_default();
            (id, name, snapshot_of(runtime, id))
        })
        .collect()
}

struct FullWindowBox {
    child: WidgetId,
}
impl Renderable for FullWindowBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullWindowBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FullWindowBox"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.child);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(vec![
            openapp_widget::StructuralChildPlacement::new(
                self.child,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size: own_solved_size,
                },
            ),
        ]))
    }
}

struct TestFields {
    important: Signal<bool>,
}
impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Important",
            FormFieldKind::toggle(self.important.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn form_rig(
    apply: impl FnOnce(FormDialog<TestFields>) -> FormDialog<TestFields>,
) -> (Runtime, Signal<bool>, WidgetId) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    let dialog: FormDialog<TestFields> = runtime.scope_run(|| {
        apply(FormDialog::new(
            visible.clone(),
            TestFields {
                important: Signal::new(false),
            },
        ))
    });
    let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(FullWindowBox { child: form_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, form_id)
}

#[test]
fn titled_form_renders_a_text_title_child() {
    on_main(|| {
        let (mut runtime, visible, form_id) = form_rig(|d| d.title("Edit"));
        visible.set(true);
        tick(&mut runtime);
        let kids = children_meta(&runtime, form_id);
        assert!(
            kids.iter().any(|(_, n, _)| n == "Text"),
            "a titled FormDialog must have a Text title header child; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
        assert!(
            kids.len() >= 2,
            "a titled FormDialog must have BOTH a title header and the wrapper; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
    });
}

#[test]
fn titled_form_wrapper_sits_below_the_title_band() {
    on_main(|| {
        let (mut runtime, visible, form_id) = form_rig(|d| d.title("Edit"));
        visible.set(true);
        tick(&mut runtime);
        let kids = children_meta(&runtime, form_id);
        let title = kids
            .iter()
            .find(|(_, n, _)| n == "Text")
            .and_then(|(_, _, r)| *r)
            .expect("title header committed rect");
        // The wrapper is the non-Text child.
        let wrapper = kids
            .iter()
            .find(|(_, n, _)| n != "Text")
            .and_then(|(_, _, r)| *r)
            .expect("wrapper committed rect");
        assert!(
            wrapper.origin.y >= title.origin.y + title.size.height - 0.5,
            "the form wrapper must sit BELOW the title band: title={title:?}, wrapper={wrapper:?}"
        );
    });
}

#[test]
fn untitled_form_has_no_title_child() {
    on_main(|| {
        let (mut runtime, visible, form_id) = form_rig(|d| d);
        visible.set(true);
        tick(&mut runtime);
        let kids = children_meta(&runtime, form_id);
        assert!(
            !kids.iter().any(|(_, n, _)| n == "Text"),
            "an untitled FormDialog must have NO Text title child; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
    });
}
