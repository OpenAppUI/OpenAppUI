//! Actual scrollbar-aware narrow damage assertions for CodeArea fixtures.
use openapp_geo::Rect;
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::WidgetApp;
pub(super) struct Before {
    pixels: Vec<u8>,
    tracks: Vec<Rect>,
    thumbs: Vec<Rect>,
    reach: openapp_geo::Insets,
}
fn bars(h: &HeadlessHarness<WidgetApp>) -> (Vec<Rect>, Vec<Rect>) {
    let rt = h.app().runtime(h.window_id()).unwrap();
    let id = rt.root().unwrap();
    let bounds = rt
        .bounds_for_test_support()
        .get(id)
        .expect("actual committed CodeArea allocation");
    let (shown, bars) = rt
        .scroll_viewport_bars_for_test(id, bounds)
        .expect("actual declared CodeArea scrollbar");
    assert!(
        shown,
        "fixture tests a genuinely visible scrollbar, not a hidden timeout"
    );
    let mut tracks = Vec::new();
    let mut thumbs = Vec::new();
    for (track, thumb) in bars.into_iter().flatten() {
        tracks.push(rt.committed_rect_to_window_for_test(id, track).unwrap());
        thumbs.push(rt.committed_rect_to_window_for_test(id, thumb).unwrap());
    }
    assert!(!tracks.is_empty());
    (tracks, thumbs)
}
fn assert_capture_contract(h: &HeadlessHarness<WidgetApp>) {
    assert_eq!(
        h.physical_size(),
        (900, 600),
        "literal fixture pixel dimensions"
    );
    assert_eq!(
        h.app().runtime(h.window_id()).unwrap().scale_factor(),
        1.0,
        "logical/native pixel correspondence"
    );
}
pub(super) fn before(h: &mut HeadlessHarness<WidgetApp>) -> Before {
    assert_capture_contract(h);
    let (tracks, thumbs) = bars(h);
    let pixels = h.framebuffer_rgba();
    assert_eq!(pixels.len(), 900 * 600 * 4, "RGBA8888 fixture frame");
    let rt = h.app().runtime(h.window_id()).unwrap();
    let reach = rt.arena().get(rt.root().unwrap()).unwrap().paint_overflow();
    Before {
        pixels,
        tracks,
        thumbs,
        reach,
    }
}
fn inside_allowed(p: openapp_geo::Point, top: f32, strips: &[Rect]) -> bool {
    p.y >= top || strips.iter().any(|r| r.contains(p))
}
fn precise_union(rects: &[Rect], top: f32, strips: &[Rect]) -> bool {
    // Grid cells induced by all rectangle edges prove continuous containment,
    // independently of production's rectangle-difference implementation.
    let mut xs = vec![0.0, 900.0];
    let mut ys = vec![0.0, 600.0, top];
    for r in rects.iter().chain(strips) {
        xs.extend([r.origin.x, r.origin.x + r.size.width]);
        ys.extend([r.origin.y, r.origin.y + r.size.height]);
    }
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    xs.dedup();
    ys.dedup();
    xs.windows(2).all(|x| {
        ys.windows(2).all(|y| {
            let p = openapp_geo::Point::new((x[0] + x[1]) * 0.5, (y[0] + y[1]) * 0.5);
            !rects.iter().any(|r| r.contains(p)) || inside_allowed(p, top, strips)
        })
    })
}
pub(super) fn verify(h: &mut HeadlessHarness<WidgetApp>, before: Before, rects: &[Rect], top: f32) {
    assert_capture_contract(h);
    assert_eq!(before.pixels.len(), 900 * 600 * 4, "prior RGBA8888 frame");
    let (tracks, thumbs) = bars(h);
    assert_ne!(
        thumbs, before.thumbs,
        "real thumb geometry must change with content extent"
    );
    let rt = h.app().runtime(h.window_id()).unwrap();
    let current_reach = rt.arena().get(rt.root().unwrap()).unwrap().paint_overflow();
    let reach = openapp_widget::union_overflow(before.reach, current_reach);
    // Actual root parts declare their effect reach; final1px is the existing
    // native content-damage AA inflation, distinct from SurfaceChrome's reach.
    let strips: Vec<_> = before
        .tracks
        .into_iter()
        .chain(tracks)
        .map(|r| {
            Rect::new(
                r.origin.x - reach.left - 1.0,
                r.origin.y - reach.top - 1.0,
                r.size.width + reach.left + reach.right + 2.0,
                r.size.height + reach.top + reach.bottom + 2.0,
            )
        })
        .collect();
    assert!(
        precise_union(rects, top, &strips),
        "damage escapes exact text band plus actual scrollbar strips: {rects:?}"
    );
    assert!(
        !rects
            .iter()
            .any(|r| r.size.width >= 898.0 && r.size.height >= 598.0),
        "no whole-window damage allowance"
    );
    let partial = h.framebuffer_rgba();
    assert_eq!(partial.len(), 900 * 600 * 4, "current RGBA8888 frame");
    let mut changed_thumb_pixels = 0;
    for y in 0..600 {
        for x in 0..900 {
            let i = (y * 900 + x) * 4;
            let p = openapp_geo::Point::new(x as f32 + 0.5, y as f32 + 0.5);
            let changed = partial[i..i + 4] != before.pixels[i..i + 4];
            if !inside_allowed(p, top, &strips) {
                assert!(!changed, "unrelated pixel changed at{x},{y}");
            }
            if changed && before.thumbs.iter().chain(&thumbs).any(|r| r.contains(p)) {
                changed_thumb_pixels += 1;
            }
        }
    }
    assert!(
        changed_thumb_pixels > 0,
        "changed extent must repaint actual thumb pixels"
    );
    let window = h.window_id();
    let work = h.app().runtime(window).unwrap().root_solve_work_for_test();
    assert_eq!(
        openapp_widget::Runtime::queued_node_requests_for_test(),
        0,
        "geometry-phase strip requests drained in this frame"
    );
    let prior_frame = h.frame_index();
    h.tick();
    assert_eq!(
        h.frame_index(),
        prior_frame + 1,
        "observe a fresh actual idle tick"
    );
    // A text edit's post-paint IME publisher deliberately arms one caret-only
    // repair after the edit frame. It cannot excuse a second scrollbar paint.
    let idle = h.last_frame().expect("actual idle report");
    if idle.paint_ops != 0 {
        let caret = h
            .app()
            .runtime(window)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .expect("a non-editor bar fixture must stay completely idle");
        assert!(
            caret_only_damage(&idle.damage, caret),
            "only the actual caret plus native AA may repair: {:?}",
            idle.damage
        );
        assert!(
            idle.damage
                .iter()
                .all(|damage| strips.iter().all(|strip| !(damage.origin.x
                    < strip.origin.x + strip.size.width
                    && damage.origin.x + damage.size.width > strip.origin.x
                    && damage.origin.y < strip.origin.y + strip.size.height
                    && damage.origin.y + damage.size.height > strip.origin.y))),
            "the caret repair must not repaint scrollbar strips"
        );
        assert_eq!(
            h.framebuffer_rgba(),
            partial,
            "caret-only follow-up changes no pixels at frozen time"
        );
    }
    assert_eq!(
        h.app().runtime(window).unwrap().root_solve_work_for_test(),
        work,
        "caret repair cannot measure or solve layout"
    );
    assert_eq!(idle.layout_solved, 0);
    assert_eq!(openapp_widget::Runtime::queued_node_requests_for_test(), 0);
    let repair_frame = h.frame_index();
    h.tick();
    assert_eq!(h.frame_index(), repair_frame + 1);
    assert_eq!(
        h.last_frame().expect("second actual idle report").paint_ops,
        0,
        "the one caret repair must quiesce; no deferred scrollbar work remains"
    );
    assert!(h
        .app()
        .runtime(window)
        .unwrap()
        .mark_root_paint_dirty_window_scoped());
    h.tick();
    assert_eq!(
        h.framebuffer_rgba(),
        partial,
        "retained partial result equals independent full redraw at same state"
    );
    assert_eq!(
        h.app().runtime(window).unwrap().root_solve_work_for_test(),
        work,
        "full paint reference adds no layout work"
    );
    let full_reference_frame = h.frame_index();
    h.tick();
    assert_eq!(
        h.frame_index(),
        full_reference_frame + 1,
        "observe a fresh actual idle tick"
    );
    assert_eq!(
        h.last_frame().expect("actual idle report").paint_ops,
        0,
        "served extent publication must not schedule a second strip repaint"
    );
}
#[test]
fn strip_allowance_cannot_hide_full_window_or_unrelated_content_damage() {
    let strips = [Rect::new(888.0, 0.0, 12.0, 600.0)];
    assert!(precise_union(
        &[
            Rect::new(888.0, 0.0, 12.0, 350.0),
            Rect::new(0.0, 350.0, 900.0, 250.0)
        ],
        350.0,
        &strips
    ));
    assert!(!precise_union(
        &[Rect::new(0.0, 0.0, 900.0, 600.0)],
        350.0,
        &strips
    ));
    assert!(!precise_union(
        &[Rect::new(200.0, 20.0, 4.0, 4.0)],
        350.0,
        &strips
    ));
}

#[test]
fn custom_scrollbar_shadow_extent_change_matches_full_redraw() {
    shadow_extent_change(false);
}

#[test]
fn direct_mounted_controller_extent_write_updates_shadow_with_partial_full_parity() {
    shadow_extent_change(true);
}

fn shadow_extent_change(direct: bool) {
    openapp_widgets_testkit::on_main(move || {
        use openapp_geo::Size;
        use openapp_signals::Signal;
        use openapp_widget::{
            GeometryBounds, GeometryMount, MountCtx, PaintCtx, Renderable, ScrollAxes,
            ScrollController, ScrollViewport, ScrollbarKind, ScrollbarMode, SurfaceChrome,
            SurfaceStyle, Widget,
        };
        type CommittedRect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
        struct ShadowViewport {
            height: Signal<f32>,
            direct: bool,
            controller: ScrollController,
            geometry: GeometryBounds,
            track: SurfaceChrome,
            thumb: SurfaceChrome,
        }
        impl Renderable for ShadowViewport {
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: CommittedRect) {
                ctx.painter.fill_rect(
                    bounds,
                    &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(255, 255, 255)),
                );
            }
        }
        impl Widget for ShadowViewport {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn geometry(&self) -> Option<GeometryMount> {
                Some(GeometryMount::bounds(&self.geometry))
            }
            fn owns_content_damage(&self) -> bool {
                true
            }
            fn mount(&self, mount: &MountCtx<'_>) {
                let declaration = ScrollViewport::new(
                    &self.controller,
                    ScrollAxes::Vertical,
                    openapp_widget::EdgePolicy::Contain,
                )
                .viewport(|_: &Self, _, bounds| {
                    CommittedRect::new(
                        bounds.origin.x + 100.0,
                        bounds.origin.y + 40.0,
                        500.0,
                        500.0,
                    )
                })
                .scrollbar(ScrollbarKind::Interactive, ScrollbarMode::Always)
                .track_part(|owner: &Self| &owner.track)
                .thumb_part(|owner: &Self| &owner.thumb);
                mount.scroll_viewport(if self.direct {
                    declaration
                } else {
                    declaration.extent(|owner: &Self, _, _| Size {
                        width: 500.0,
                        height: owner.height.get(),
                    })
                });
            }
            fn paint_overflow(&self) -> openapp_geo::Insets {
                openapp_widget::union_overflow(
                    self.track.overflow(openapp_style::ShadowStyle::NONE),
                    self.thumb.overflow(openapp_style::ShadowStyle::NONE),
                )
            }
        }
        let height = Signal::new(1000.0);
        let input = height.clone();
        let shadow = openapp_paint::Shadow::new(
            openapp_geo::Point::new(-12.0, 3.0),
            8.0,
            openapp_paint::Color::rgba(15, 30, 80, 180),
        )
        .with_spread(2.0);
        let controller = ScrollController::new();
        controller.set_content_size_for_test(Size {
            width: 500.0,
            height: 1000.0,
        });
        let mounted_controller = controller.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(ShadowViewport {
                height: input,
                direct,
                controller: mounted_controller,
                geometry: GeometryBounds::default(),
                track: SurfaceChrome::new(SurfaceStyle::default().shadow(shadow)),
                thumb: SurfaceChrome::new(SurfaceStyle::default().shadow(shadow)),
            })
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 900.0,
                height: 600.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let old = before(&mut h);
        assert!(
            old.reach.left > 2.0,
            "real custom shadow exceeds the default strip AA"
        );
        if direct {
            controller.set_content_size_for_test(Size {
                width: 500.0,
                height: 1600.0,
            });
        } else {
            height.set(1600.0);
        }
        h.tick();
        let rects = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .last_damage_rects_for_test();
        assert!(!rects.is_empty());
        let current = h.framebuffer_rgba();
        assert_eq!(current.len(), old.pixels.len());
        let changed_outside_raw_track = (0..600).any(|y| {
            (0..900).any(|x| {
                let point = openapp_geo::Point::new(x as f32 + 0.5, y as f32 + 0.5);
                let index = (y * 900 + x) * 4;
                !old.tracks.iter().any(|track| track.contains(point))
                    && old.pixels[index..index + 4] != current[index..index + 4]
            })
        });
        assert!(
            changed_outside_raw_track,
            "actual shadow ink outside raw tracks must update"
        );
        // No text edit: ALL damage/pixel changes must stay within actual
        // old/new bar effect reach; missing shadow erasure fails full parity.
        verify(&mut h, old, &rects, 600.0);
    });
}

fn caret_only_damage(rects: &[Rect], caret: Rect) -> bool {
    // Compare covered native pixel cells at the asserted scale1. Union
    // arithmetic may round a fractional width differently; no epsilon or
    // additional pixel beyond the independently expanded caret is allowed.
    let left = (caret.origin.x - 1.0).floor();
    let top = (caret.origin.y - 1.0).floor();
    let right = (caret.origin.x + caret.size.width + 1.0).ceil();
    let bottom = (caret.origin.y + caret.size.height + 1.0).ceil();
    !rects.is_empty()
        && rects.iter().all(|rect| {
            rect.size.width > 0.0
                && rect.size.height > 0.0
                && rect.origin.x.floor() >= left
                && rect.origin.y.floor() >= top
                && (rect.origin.x + rect.size.width).ceil() <= right
                && (rect.origin.y + rect.size.height).ceil() <= bottom
        })
}

#[test]
fn caret_idle_allowance_rejects_window_bar_and_unrelated_damage() {
    let caret = Rect::new(80.0, 390.0, 1.0, 19.5);
    assert!(caret_only_damage(
        &[Rect::new(79.0, 389.0, 3.0, 21.5)],
        caret
    ));
    assert!(caret_only_damage(
        &[Rect::new(62.13, 389.0, 4.000004, 21.5)],
        Rect::new(63.13, 390.0, 2.0, 19.5)
    ));
    assert!(!caret_only_damage(&[], caret));
    assert!(!caret_only_damage(
        &[Rect::new(0.0, 0.0, 900.0, 600.0)],
        caret
    ));
    assert!(!caret_only_damage(
        &[Rect::new(888.0, 0.0, 12.0, 600.0)],
        caret
    ));
    assert!(!caret_only_damage(
        &[
            Rect::new(79.0, 389.0, 3.0, 21.5),
            Rect::new(0.0, 390.0, 10.0, 1.0)
        ],
        caret
    ));
    assert!(!caret_only_damage(
        &[Rect::new(79.0, 389.0, f32::NAN, 21.5)],
        caret
    ));
}

/// Handle-bearing variant only for the independently isolated keyboard-damage
/// probes; the original mount helper and other fixtures remain unchanged.
pub(super) fn harness_with_handle(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    viewport: openapp_geo::Size,
) -> (
    HeadlessHarness<WidgetApp>,
    openapp_widgets::CodeAreaHandle<openapp_text::GapBuffer>,
) {
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = viewport;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle)
}
#[path = "keyboard_damage_setup.rs"]
mod keyboard_damage_setup;
pub(super) fn isolate_keyboard_damage(
    h: &mut HeadlessHarness<WidgetApp>,
    handle: &openapp_widgets::CodeAreaHandle<openapp_text::GapBuffer>,
) {
    keyboard_damage_setup::isolate(h, || (handle.text(), handle.caret(), handle.selection()));
}
