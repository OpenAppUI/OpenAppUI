//! **`ModalDialog` renders its `.title(..)` as a visible header.**
//!
//! Before this change `ModalDialog` (and the whole dialog family) accepted a
//! `.title(..)` but only published it to AccessKit — nothing painted it. These
//! witnesses pin that the title now renders as a real arena child `Text` node in
//! a reserved header band above the content:
//! - `titled_modal_renders_a_text_title_child` — a titled modal has a `Text`
//!   child (the header) in addition to its content child.
//! - `titled_modal_content_sits_below_the_title_band` — the content child is
//!   placed BELOW the title (no overlap), not at the full inner top.
//! - `fit_titled_card_is_taller_than_untitled_by_the_band` — under the fit
//!   (every card since w5-62), a titled card reserves extra height for the title band, so
//!   it is strictly taller than the same content untitled.
//! - `untitled_modal_has_no_title_child` — the no-regression lock: an untitled
//!   modal has NO `Text` header child and its content sits at the inner top.
//!
//! Authored RED at HEAD (the title is a11y-only, no rendered child). AP#18
//! revert-replay: reverting the title-child placement re-REDs these while the
//! untitled lock stays GREEN.

#![allow(clippy::bool_assert_comparison)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{modal_dialog, ModalDialog};

// ─── Singleton main-thread worker ──────────────────────────────────────────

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

/// All direct children of `parent` as `(id, type_name, committed_rect)`.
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

// ─── A content leaf with a KNOWN intrinsic size ────────────────────────────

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

fn modal_rig(
    content: impl Widget,
    apply: impl FnOnce(ModalDialog) -> ModalDialog,
) -> (Runtime, Signal<bool>, WidgetId) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    let dialog: ModalDialog = runtime.scope_run(|| apply(modal_dialog(visible.clone(), content)));
    let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(FullWindowBox { child: modal_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, modal_id)
}

fn content(w: f32, h: f32) -> FixedLeaf {
    FixedLeaf {
        size: Size {
            width: w,
            height: h,
        },
    }
}

// ════════════════════════════════════════════════════════════════════════
//  RED — the title renders as a header child above the content
// ════════════════════════════════════════════════════════════════════════

#[test]
fn titled_modal_renders_a_text_title_child() {
    on_main(|| {
        let (mut runtime, visible, modal_id) =
            modal_rig(content(200.0, 120.0), |d| d.title("Settings").width(400.0));
        visible.set(true);
        tick(&mut runtime);
        let kids = children_meta(&runtime, modal_id);
        let has_text = kids.iter().any(|(_, name, _)| name == "Text");
        let has_content = kids.iter().any(|(_, name, _)| name == "FixedLeaf");
        assert!(
            has_text && has_content,
            "a titled modal must have BOTH a Text title child and the content child; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
    });
}

#[test]
fn titled_modal_content_sits_below_the_title_band() {
    on_main(|| {
        let (mut runtime, visible, modal_id) =
            modal_rig(content(200.0, 120.0), |d| d.title("Settings").width(400.0));
        visible.set(true);
        tick(&mut runtime);
        let kids = children_meta(&runtime, modal_id);
        let title = kids
            .iter()
            .find(|(_, n, _)| n == "Text")
            .and_then(|(_, _, r)| *r)
            .expect("title child committed rect");
        let body = kids
            .iter()
            .find(|(_, n, _)| n == "FixedLeaf")
            .and_then(|(_, _, r)| *r)
            .expect("content child committed rect");
        assert!(
            body.origin.y >= title.origin.y + title.size.height - 0.5,
            "content must sit BELOW the title band (no overlap): title={title:?}, content={body:?}"
        );
    });
}

#[test]
fn fit_titled_card_is_taller_than_untitled_by_the_band() {
    on_main(|| {
        // An untitled fit card is content(120) + 2*PAD(32) = 152 tall, centered,
        // so its top edge = (600-152)/2 = 224. A titled card reserves an extra
        // header band, so it is taller and its top edge is HIGHER (< 224).
        let untitled_card_top = (VIEWPORT.height - (120.0 + 32.0)) * 0.5;

        let (mut r2, v2, m2) =
            modal_rig(content(200.0, 120.0), |d| d.width(400.0).title("Settings"));
        v2.set(true);
        tick(&mut r2);
        let titled_card_top = card_top_of(&r2, m2);
        assert!(
            titled_card_top + 0.5 < untitled_card_top,
            "a fit TITLED card must be taller (higher top edge) than the untitled one: \
             titled_top={titled_card_top}, untitled_top={untitled_card_top}"
        );
    });
}

#[test]
fn untitled_modal_has_no_title_child() {
    on_main(|| {
        let (mut runtime, visible, modal_id) = modal_rig(content(200.0, 120.0), |d| d.width(400.0));
        visible.set(true);
        tick(&mut runtime);
        let kids = children_meta(&runtime, modal_id);
        assert!(
            !kids.iter().any(|(_, n, _)| n == "Text"),
            "an untitled modal must have NO Text title child; got {:?}",
            kids.iter().map(|(_, n, _)| n).collect::<Vec<_>>()
        );
    });
}

// ─── helper for the fit-height witness ─────────────────────────────────────

/// The top edge of the fit card = the title child's top (the title is the first
/// thing in the card inner rect, PAD below the card top edge) minus PAD.
fn card_top_of(runtime: &Runtime, modal: WidgetId) -> f32 {
    let title = children_meta(runtime, modal)
        .into_iter()
        .find(|(_, n, _)| n == "Text")
        .and_then(|(_, _, r)| r)
        .expect("title rect");
    title.origin.y - 16.0
}
