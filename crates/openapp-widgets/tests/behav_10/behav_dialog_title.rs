//! **Non-modal `Dialog` renders its `.title(..)` as a header**,
//! completing the dialog-family title expand (Dialog / ModalDialog / FormDialog).
//!
//! - `titled_dialog_renders_a_text_title_child` — a titled Dialog has a `Text`
//!   header child in addition to its content child.
//! - `titled_dialog_content_sits_below_the_title_band` — the content is placed
//!   BELOW the title (no overlap).
//! - `untitled_dialog_has_no_title_child` — no-regression: an untitled Dialog has
//!   NO header child (it keeps the byte-identical FillContainer layout).
//!
//! Authored RED at HEAD (Dialog's title is a11y-only). AP#18 revert-replay:
//! reverting the header adoption re-REDs these while the untitled lock stays GREEN.

#![allow(clippy::bool_assert_comparison)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{dialog, Dialog};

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

/// A content leaf with a known intrinsic size.
struct FixedLeaf {
    size: Size,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.size.into())
    }
}

/// A full-window structural parent placing the (embedded, non-modal) Dialog at
/// the window rect — Dialog is composable inside any layout.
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

fn dialog_rig(apply: impl FnOnce(Dialog) -> Dialog) -> (Runtime, WidgetId) {
    let mut runtime = fresh_runtime();
    let dlg: Dialog = runtime.scope_run(|| {
        apply(dialog(FixedLeaf {
            size: Size {
                width: 200.0,
                height: 120.0,
            },
        }))
    });
    let (dialog_id, _) = runtime.insert_dyn_scoped(Box::new(dlg) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(FullWindowBox { child: dialog_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, dialog_id)
}

#[test]
fn titled_dialog_renders_a_text_title_child() {
    on_main(|| {
        let (mut runtime, dialog_id) = dialog_rig(|d| d.title("Info"));
        tick(&mut runtime);
        let kids = children_meta(&runtime, dialog_id);
        assert!(
            kids.iter().any(|(_, n, _)| n == "Text")
                && kids.iter().any(|(_, n, _)| n == "FixedLeaf"),
            "a titled Dialog must have BOTH a Text title header and the content child; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
    });
}

#[test]
fn titled_dialog_content_sits_below_the_title_band() {
    on_main(|| {
        let (mut runtime, dialog_id) = dialog_rig(|d| d.title("Info"));
        tick(&mut runtime);
        let kids = children_meta(&runtime, dialog_id);
        let title = kids
            .iter()
            .find(|(_, n, _)| n == "Text")
            .and_then(|(_, _, r)| *r)
            .expect("title header committed rect");
        let content = kids
            .iter()
            .find(|(_, n, _)| n == "FixedLeaf")
            .and_then(|(_, _, r)| *r)
            .expect("content committed rect");
        assert!(
            content.origin.y >= title.origin.y + title.size.height - 0.5,
            "content must sit BELOW the title band: title={title:?}, content={content:?}"
        );
    });
}

#[test]
fn untitled_dialog_has_no_title_child() {
    on_main(|| {
        let (mut runtime, dialog_id) = dialog_rig(|d| d);
        tick(&mut runtime);
        let kids = children_meta(&runtime, dialog_id);
        assert!(
            !kids.iter().any(|(_, n, _)| n == "Text"),
            "an untitled Dialog must have NO Text title child; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
    });
}
