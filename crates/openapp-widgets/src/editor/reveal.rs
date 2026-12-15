//! Caret reveal policy; all movement is performed by the one viewport engine.
use openapp_geo::space::{Content, Local, Rect};
use openapp_signals::Signal;
use openapp_widget::{MountedNode, ScrollController};
/// **What an area's reveal is keyed on**: the caret's PLACEMENT
/// (its model byte and affinity — an affinity-only move to the row above at a
/// soft wrap is a move to reveal) and the find match's start, if any.
pub(crate) type RevealKey<P = usize> = (Option<(P, openapp_text::Affinity)>, Option<usize>);
/// A changed content band reveals its own viewport and every ancestor. A
/// growing editor without a viewport presents the same band in its local frame.
pub(crate) fn reveal_caret(
    node: Option<MountedNode>,
    last: &Signal<Option<Rect<Content>>>,
    rect: Option<Rect<Content>>,
    own: bool,
) {
    if last.peek() == rect {
        return;
    }
    last.set(rect);
    if let (Some(node), Some(rect)) = (node, rect) {
        // Own targets are consumed by the declared engine follow after it
        // commits fresh extents; an eager queue could clamp a paste to yesterday's
        // height. Growing editors present their local band to the same up-walk.
        if !own {
            node.reveal(Rect::<Local>::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ));
        }
    }
}
/// The target re-prepares its viewport without promoting caret-only damage to a full field.
pub(crate) fn field_target(
    ctx: &openapp_widget::GeometryCtx<'_>,
    target: &Signal<Option<Rect<Content>>>,
) -> Option<Rect<Content>> {
    let _tracking = openapp_signals::SignalRuntime::push_widget_tracking(
        ctx.widget_id(),
        openapp_signals::FieldTag::ContentScoped,
    );
    target.get()
}
/// Field policy over a one-axis engine viewport. The caret's width contributes
/// to both the content extent and reveal target; fitting lines retain alignment.
pub(crate) struct FieldViewport {
    pub(crate) ink: f32,
    pub(crate) width: f32,
    pub(crate) caret_width: f32,
    pub(crate) height: f32,
    pub(crate) reveal: bool,
}
pub(crate) fn field_offset(
    node: Option<MountedNode>,
    controller: &ScrollController,
    last: &Signal<Option<Rect<Content>>>,
    caret_x: Option<f32>,
    viewport: FieldViewport,
) -> f32 {
    let FieldViewport {
        ink,
        width,
        caret_width,
        height,
        reveal,
    } = viewport;
    let rect = caret_x.map(|x| Rect::new(x, 0.0, caret_width, height));
    if reveal {
        reveal_caret(node, last, rect, true);
    } else {
        last.set_if_changed(None);
    }
    // Explicit detached fixtures have no runtime extent commit. Production
    // mounted geometry always consumes the engine's committed extent/offset.
    #[cfg(any(test, feature = "__test-support"))]
    if node.is_none() {
        controller.configure_editor_fixture(
            openapp_geo::Size {
                width: ink + caret_width,
                height,
            },
            openapp_geo::Size { width, height },
            rect,
        );
    }
    #[cfg(not(any(test, feature = "__test-support")))]
    let _ = (ink, width);
    controller.offset_signal().get().x
}
pub(crate) fn predicts_field_offset(
    previous: f32,
    caret_x: f32,
    ink: f32,
    width: f32,
    caret_width: f32,
) -> f32 {
    openapp_widget::editor_reveal_offset(previous, width, ink + caret_width, caret_x, caret_width)
}

/// Area reveal bookkeeping, shared across the hosts' distinct coordinate frames.
pub(crate) struct AreaReveal<'a> {
    pub(crate) key: &'a std::cell::Cell<Option<RevealKey>>,
    pub(crate) pressed: &'a std::cell::Cell<Option<usize>>,
    pub(crate) follow: &'a Signal<Option<Rect<Content>>>,
    pub(crate) extent: &'a Signal<openapp_geo::Size>,
    pub(crate) controller: &'a ScrollController,
    pub(crate) node: Option<MountedNode>,
    pub(crate) own: bool,
}
pub(crate) fn area_offset(
    state: AreaReveal<'_>,
    key: RevealKey,
    extent: openapp_geo::Size,
    viewport: openapp_geo::Size,
    rect: impl FnOnce() -> Option<Rect<Content>>,
) -> f32 {
    state.extent.set_if_changed(extent);
    if state.key.replace(Some(key)) != Some(key) {
        let pressed = state.pressed.take();
        if key.1.is_none() && pressed.is_some() && pressed == key.0.map(|(byte, _)| byte) {
            state.follow.set_if_changed(None);
        } else if let Some(rect) = rect() {
            reveal_caret(state.node, state.follow, Some(rect), state.own);
        }
    }
    state
        .controller
        .offset_signal()
        .peek()
        .y
        .clamp(0.0, (extent.height - viewport.height).max(0.0))
}

/// Predict the text-band damage before the runtime commits a horizontal reveal.
pub(crate) fn field_navigation_damage<M: openapp_text::TextModel + 'static>(
    core: &impl super::EditorCore<M>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    insets: openapp_geo::ContentInsets,
    caret_width: f32,
    previous: f32,
) -> Option<Rect<Local>> {
    use openapp_paint::Paragraph as _;
    let cache = core.editor_cache();
    let para = cache.peek()?;
    if cache.display_map(core.editor_model()).display().is_empty() {
        return None;
    }
    let caret_x = core.caret_glyph_x(&para)?;
    let predicted = predicts_field_offset(
        previous,
        caret_x,
        para.intrinsic_size().width,
        insets.deflate(bounds.size).width,
        caret_width,
    );
    (predicted != previous).then(|| Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height))
}

#[cfg(test)]
mod area_policy_tests {
    use super::*;
    #[test]
    fn clicks_suppress_follow_wheels_keep_position_and_affinity_or_find_reveal() {
        crate::test_worker::on_main(|| {
            let key = std::cell::Cell::new(None);
            let pressed = std::cell::Cell::new(Some(4));
            let follow = Signal::new(None);
            let extent = Signal::new(openapp_geo::Size::default());
            let controller = ScrollController::new();
            let content = openapp_geo::Size {
                width: 120.0,
                height: 500.0,
            };
            let viewport = openapp_geo::Size {
                width: 120.0,
                height: 80.0,
            };
            let state = || AreaReveal {
                key: &key,
                pressed: &pressed,
                follow: &follow,
                extent: &extent,
                controller: &controller,
                node: None,
                own: true,
            };
            let downstream = (Some((4, openapp_text::Affinity::Downstream)), None);
            area_offset(state(), downstream, content, viewport, || {
                panic!("click must disarm follow")
            });
            assert_eq!(follow.peek(), None);
            assert_eq!(extent.peek(), content);
            let upstream = (Some((4, openapp_text::Affinity::Upstream)), None);
            let band = Rect::new(3.0, 100.0, 2.0, 16.0);
            area_offset(state(), upstream, content, viewport, || Some(band));
            assert_eq!(
                follow.peek(),
                Some(band),
                "affinity-only motion reveals its actual row"
            );
            controller.configure_editor_fixture(
                content,
                viewport,
                Some(Rect::new(0.0, 250.0, 1.0, 16.0)),
            );
            let wheel = controller.offset_signal().peek().y;
            assert!(wheel > 0.0);
            assert_eq!(
                area_offset(state(), upstream, content, viewport, || panic!(
                    "unchanged caret must preserve wheel scroll"
                )),
                wheel
            );
            pressed.set(Some(4));
            let find = Rect::new(0.0, 450.0, 2.0, 16.0);
            area_offset(state(), (upstream.0, Some(70)), content, viewport, || {
                Some(find)
            });
            assert_eq!(
                follow.peek(),
                Some(find),
                "find reveal wins over click suppression"
            );
            assert_eq!(
                area_offset(
                    state(),
                    (upstream.0, Some(70)),
                    openapp_geo::Size {
                        height: 20.0,
                        ..content
                    },
                    viewport,
                    || None
                ),
                0.0,
                "shrinking content clamps the observed offset"
            );
        });
    }
}
