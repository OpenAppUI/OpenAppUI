use crate::composed_editor_runtime as fixture;
use openapp_geo::space::{Local, Point, Window};
use openapp_scene::{Viewport, Zoom, ZoomBounds};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widgets::*;
fn sample() -> TimelineDocument {
    TimelineDocument::new(
        TimelineTimebase::new(1000),
        vec![
            TimelineTrack::new(TimelineTrackId::new(1), "Video"),
            TimelineTrack::new(TimelineTrackId::new(2), "Audio"),
        ],
        vec![
            TimelineClip::new(
                TimelineClipId::new(10),
                TimelineTrackId::new(1),
                "Opening",
                1000,
                3000,
            ),
            TimelineClip::new(
                TimelineClipId::new(11),
                TimelineTrackId::new(2),
                "Music",
                0,
                5000,
            ),
        ],
    )
    .markers(vec![TimelineMarker::new(
        TimelineMarkerId::new(20),
        "Cue",
        4000,
    )])
    .revision(1)
}
#[test]
fn integer_time_and_interval_validation_are_exact() {
    let mut d = sample();
    assert!(validate_timeline(&d).is_ok());
    assert_eq!(d.timebase.ticks_for_frames(30, 30, 1).unwrap(), 1000);
    assert!(d.timebase.ticks_for_frames(1, 29, 1).is_err());
    assert_eq!(d.clips_in(TimelineTrackId::new(1), 3000..4000).len(), 0);
    assert_eq!(d.clips_in(TimelineTrackId::new(1), 2999..4000).len(), 1);
    d.clips[0].end = d.clips[0].start;
    assert!(validate_timeline(&d).is_err());
    d = sample();
    d.clips[0].id = TimelineClipId::new(1);
    assert!(validate_timeline(&d).is_err());
    d = sample();
    d.clips[0].start = i64::MIN;
    d.clips[0].end = i64::MAX;
    assert!(validate_timeline(&d).is_err());
}
#[test]
fn independent_axis_zoom_preserves_focal_and_uniform_contracts() {
    for rotation in [0., 0.3, -1.2] {
        let v = Viewport::new()
            .with_axis_zoom(Zoom::new(2.), Zoom::new(3.))
            .with_rotation(rotation)
            .with_pan(Point::new(12., -30.));
        let focal = Point::new(217., 93.);
        let world = v.screen_to_scene(focal);
        let changed = v.zoomed_axes_at(focal, 1.7, 1., ZoomBounds::default());
        let after = changed.screen_to_scene(focal);
        assert!((world.x - after.x).abs() < 0.001 && (world.y - after.y).abs() < 0.001);
        assert_eq!(changed.vertical_zoom().get(), 3.);
        let p = changed.to_affine().transform_point(world);
        assert!((p.x - focal.x).abs() < 0.001 && (p.y - focal.y).abs() < 0.001);
    }
    let v = Viewport::new().with_zoom(openapp_scene::Zoom::new(2.));
    assert_eq!(v.zoom().get(), v.vertical_zoom().get());
}
#[test]
fn axis_zoom_clamps_into_the_given_bounds() {
    let band = ZoomBounds::new(0.5, 2.0);
    let v = Viewport::new().with_axis_zoom(Zoom::new(1.), Zoom::new(1.5));
    let focal = Point::new(40., 20.);
    let out = v.zoomed_axes_at(focal, 100., 100., band);
    assert_eq!((out.zoom().get(), out.vertical_zoom().get()), (2.0, 2.0));
    let low = v.zoomed_axes_at(focal, 1e-6, 1., band);
    assert_eq!((low.zoom().get(), low.vertical_zoom().get()), (0.5, 1.5));
}
#[test]
fn time_zoom_clamps_into_the_view_configured_zoom_bounds() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut handle = None;
            let mut rt = fixture::mounted(|| {
                let v = TimelineView::new(source.clone())
                    .unwrap()
                    .zoom_bounds(ZoomBounds::new(0.5, 2.0));
                handle = Some(v.handle());
                v
            });
            let h = handle.unwrap();
            let vertical = h
                .view_handle()
                .viewport_signal()
                .peek()
                .vertical_zoom()
                .get();
            let focal = Point::<Local>::new(120., 40.);
            h.zoom_time_at(focal, 1_000.);
            assert_eq!(
                h.view_handle().viewport_signal().peek().zoom().get(),
                2.0,
                "zoom_at must clamp into the view's configured band, not the stock one"
            );
            h.zoom_time_at(focal, 1e-6);
            assert_eq!(h.view_handle().viewport_signal().peek().zoom().get(), 0.5);
            assert_eq!(
                h.view_handle()
                    .viewport_signal()
                    .peek()
                    .vertical_zoom()
                    .get(),
                vertical
            );
            // The pinch arm clamps into the same band.
            let b = fixture::canvas_bounds(&rt, "Timeline");
            rt.dispatch_event(&openapp_platform::UiEvent::Magnify {
                pos: Point::<Window>::new(b.origin.x + 200., b.origin.y + 60.),
                delta: 20.,
                modifiers: openapp_platform::Modifiers::NONE,
            });
            rt.flush_signals();
            assert_eq!(
                h.view_handle().viewport_signal().peek().zoom().get(),
                2.0,
                "a pinch must clamp into the view's configured band"
            );
        });
    });
}
#[test]
fn transaction_previews_cancel_commit_once_and_reject_stale_sources() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut handle = None;
            let mut rt = fixture::mounted(|| {
                let v = TimelineView::new(source.clone()).unwrap();
                handle = Some(v.handle());
                v
            });
            let h = handle.unwrap();
            assert!(h.select(TimelineObject::Clip(TimelineClipId::new(10))));
            h.begin_clip_edit(TimelineClipId::new(10), TimelineDragMode::Move)
                .unwrap();
            for start in [1100, 1200, 1300] {
                h.preview(TimelineEdit::MoveClip {
                    id: TimelineClipId::new(10),
                    track: TimelineTrackId::new(2),
                    start,
                })
                .unwrap();
            }
            assert_eq!(source.peek().clips[0].start, 1000);
            assert!(h.commit().unwrap());
            assert_eq!(source.peek().revision, 2);
            assert_eq!(
                (
                    source.peek().clips[0].track.get(),
                    source.peek().clips[0].start
                ),
                (2, 1300)
            );
            h.begin_clip_edit(TimelineClipId::new(10), TimelineDragMode::TrimEnd)
                .unwrap();
            h.preview(TimelineEdit::TrimClip {
                id: TimelineClipId::new(10),
                start: 1300,
                end: 4000,
            })
            .unwrap();
            h.cancel();
            assert_eq!(source.peek().clips[0].end, 3300);
            h.begin_clip_edit(TimelineClipId::new(10), TimelineDragMode::Move)
                .unwrap();
            h.preview(TimelineEdit::MoveClip {
                id: TimelineClipId::new(10),
                track: TimelineTrackId::new(1),
                start: 2000,
            })
            .unwrap();
            source.update(|d| {
                d.revision += 1;
                d.clips[0].label = "external".into();
            });
            rt.flush_signals();
            assert!(!h.commit().unwrap());
            assert_eq!(source.peek().clips[0].label, "external");
            assert!(h.error_signal().peek().is_some());
        });
    });
}
#[test]
fn invalid_locked_read_only_and_noop_commands_do_not_publish() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut handle = None;
            let rt = fixture::mounted(|| {
                let v = TimelineView::new(source.clone()).unwrap();
                handle = Some(v.handle());
                v
            });
            let h = handle.unwrap();
            assert!(!h
                .edit(TimelineEdit::MoveClip {
                    id: TimelineClipId::new(10),
                    track: TimelineTrackId::new(1),
                    start: 1000
                })
                .unwrap());
            assert_eq!(source.peek().revision, 1);
            assert!(h
                .edit(TimelineEdit::TrimClip {
                    id: TimelineClipId::new(10),
                    start: 5000,
                    end: 100
                })
                .is_err());
            assert_eq!(source.peek(), sample());
            source.update(|d| {
                d.revision += 1;
                d.tracks[0].locked = true;
            });
            SignalRuntime::flush();
            assert!(h
                .edit(TimelineEdit::RemoveClip(TimelineClipId::new(10)))
                .is_err());
            drop(rt);
            let source = Signal::new(sample());
            let p = Property::bound("readonly", "Timeline", source.clone()).read_only(true);
            let mut handle = None;
            let _rt = fixture::mounted(|| {
                let v = TimelineView::from_property(p).unwrap();
                handle = Some(v.handle());
                v
            });
            assert!(handle
                .unwrap()
                .edit(TimelineEdit::RemoveClip(TimelineClipId::new(10)))
                .is_err());
            assert_eq!(source.peek(), sample());
        });
    });
}
#[test]
fn host_rejection_rolls_back_preview_and_keeps_accessible_error() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let reader = source.clone();
            let p = Property::new(
                "host",
                "Timeline",
                source.peek(),
                move || PropertyValueState::Value(reader.get()),
                |_, _| {
                    Err(PropertyError::new(
                        PropertyErrorKind::Rejected,
                        "Host policy refused overlap",
                    ))
                },
            );
            let mut handle = None;
            let _rt = fixture::mounted(|| {
                let v = TimelineView::from_property(p).unwrap();
                handle = Some(v.handle());
                v
            });
            let h = handle.unwrap();
            h.begin_clip_edit(TimelineClipId::new(10), TimelineDragMode::Move)
                .unwrap();
            h.preview(TimelineEdit::MoveClip {
                id: TimelineClipId::new(10),
                track: TimelineTrackId::new(1),
                start: 2000,
            })
            .unwrap();
            assert!(h.commit().is_err());
            assert_eq!(h.document().unwrap(), source.peek());
            assert!(h
                .error_signal()
                .peek()
                .unwrap()
                .to_string()
                .contains("Host policy"));
        });
    });
}
#[test]
fn zoom_pan_and_origin_do_not_edit_integer_times_and_removal_clears_selection() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut handle = None;
            let mut rt = fixture::mounted(|| {
                let v = TimelineView::new(source.clone()).unwrap();
                handle = Some(v.handle());
                v
            });
            let h = handle.unwrap();
            assert!(h.select(TimelineObject::Clip(TimelineClipId::new(10))));
            for _ in 0..20 {
                h.zoom_time_at(Point::<Local>::new(250., 100.), 1.25);
                h.view_handle().pan_by(-10., 5.);
            }
            assert_eq!(
                h.view_handle()
                    .viewport_signal()
                    .peek()
                    .vertical_zoom()
                    .get(),
                1.
            );
            h.set_origin(i64::MAX - 10);
            h.set_playhead(i64::MAX - 5);
            assert_eq!(source.peek(), sample());
            h.edit(TimelineEdit::RemoveClip(TimelineClipId::new(10)))
                .unwrap();
            rt.flush_signals();
            assert_eq!(h.selection_signal().peek(), None);
        });
    });
}
#[test]
fn projected_scene_capture_moves_then_escape_restores_the_document() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut handle = None;
            let mut rt = fixture::mounted(|| {
                let v = TimelineView::new(source.clone()).unwrap();
                handle = Some(v.handle());
                v
            });
            let h = handle.unwrap();
            let scene = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena().get(*id).is_some_and(|w| {
                        w.accessibility()
                            .is_some_and(|a| a.name.as_deref() == Some("Timeline"))
                    })
                })
                .unwrap()
                .1;
            let pos = Point::<Window>::new(scene.origin.x + 260., scene.origin.y + 45.);
            let down = openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build();
            rt.dispatch_event(&down);
            assert_eq!(
                h.selection_signal().peek(),
                Some(TimelineObject::Clip(TimelineClipId::new(10)))
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Escape)
                    .build(),
            );
            assert_eq!(source.peek(), sample());
        });
    });
}

#[test]
fn captured_marker_and_playhead_and_stationary_edge_scroll() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = TimelineView::new(source.clone()).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            let b = fixture::canvas_bounds(&rt, "Timeline");
            let down = |x, y| {
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::<Window>::new(b.origin.x + x, b.origin.y + y),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            };
            let mv = |x, y| {
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::<Window>::new(b.origin.x + x, b.origin.y + y),
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build()
            };
            let up = |x, y| {
                openapp_platform::input_recipe::MouseUp {
                    pos: Point::<Window>::new(b.origin.x + x, b.origin.y + y),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build()
            };
            rt.dispatch_event(&down(440., 90.));
            rt.dispatch_event(&mv(480., 90.));
            rt.dispatch_event(&up(480., 90.));
            assert_eq!(source.peek().markers[0].tick, 4500);
            assert_eq!(source.peek().revision, 2);
            rt.dispatch_event(&down(200., 10.));
            rt.dispatch_event(&mv(280., 10.));
            rt.dispatch_event(&up(280., 10.));
            assert_eq!(h.playhead_signal().peek(), 2000);
            rt.dispatch_event(&down(260., 45.));
            rt.dispatch_event(&mv(b.size.width + 30., 45.));
            let before = h.view_handle().viewport_signal().peek();
            let now = std::time::Instant::now();
            rt.advance_intervals_at(now + std::time::Duration::from_millis(32));
            SignalRuntime::flush();
            assert_ne!(
                h.view_handle().viewport_signal().peek(),
                before,
                "stationary drag must pan on timer frames"
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Escape)
                    .build(),
            );
            let stopped = h.view_handle().viewport_signal().peek();
            rt.advance_intervals_at(now + std::time::Duration::from_millis(100));
            SignalRuntime::flush();
            assert_eq!(h.view_handle().viewport_signal().peek(), stopped);
            assert_eq!(source.peek().clips[0], sample().clips[0]);
            drop(rt);
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn native_timeline_renders_labels_selection_and_marker_inspector() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = TimelineView::new(Signal::new(sample())).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            h.select(TimelineObject::Clip(TimelineClipId::new(10)));
            rt.flush_signals();
            let a = fixture::capture(&mut rt, "timeline-clip");
            let b = fixture::canvas_bounds(&rt, "Timeline");
            // Compare a clip's label strip with its empty lower interior: real native glyphs.
            let at = |x: usize, y: usize| &a[(y * 900 + x) * 4..(y * 900 + x) * 4 + 4];
            let x = (b.origin.x + 210.) as usize;
            let y = (b.origin.y + 44.) as usize;
            let bg = at(x, y + 19);
            let ink = (y..y + 14)
                .flat_map(|row| (x..x + 70).map(move |col| (col, row)))
                .filter(|&(col, row)| at(col, row) != bg)
                .count();
            assert!(ink > 30, "native label ink missing");
            h.select(TimelineObject::Marker(TimelineMarkerId::new(20)));
            rt.flush_signals();
            let c = fixture::capture(&mut rt, "timeline-marker");
            assert_ne!(a, c);
        });
    });
}
#[test]
fn removing_an_armed_canvas_cancels_preview_and_reclaims_its_timer() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut rt = fixture::mounted(|| TimelineView::new(source.clone()).unwrap());
            let (owner, b) = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena().get(*id).is_some_and(|w| {
                        w.accessibility()
                            .is_some_and(|n| n.name.as_deref() == Some("Timeline"))
                    })
                })
                .unwrap();
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::<Window>::new(b.origin.x + 260., b.origin.y + 45.),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            // Settle inspector-owned timers before measuring the canvas timer.
            let mut painter = openapp_paint::test_support::MockPainter::default();
            rt.tick(
                &[],
                openapp_geo::Size {
                    width: 900.,
                    height: 500.,
                },
                &mut painter,
            );
            let baseline = rt.interval_registry_len_for_test();
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::<Window>::new(b.origin.x + b.size.width + 50., b.origin.y + 45.),
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
            assert!(rt.interval_registry_len_for_test() > baseline);
            rt.remove_widget(owner);
            let mut painter = openapp_paint::test_support::MockPainter::default();
            rt.tick(
                &[],
                openapp_geo::Size {
                    width: 900.,
                    height: 500.,
                },
                &mut painter,
            );
            rt.advance_intervals_at(
                std::time::Instant::now() + std::time::Duration::from_millis(100),
            );
            SignalRuntime::flush();
            assert_eq!(source.peek(), sample());
            assert_eq!(rt.interval_registry_len_for_test(), baseline);
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn native_large_text_dark_rtl_expands_rows_without_changing_exact_times() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut rt = fixture::mounted(|| TimelineView::new(source.clone()).unwrap());
            let before = fixture::object_rect(&rt, "Timeline", 10);
            let _reset = fixture::PreferencesReset::large_text();
            rt.subscribe_theme(Signal::new(openapp_style::Theme::dark()));
            rt.set_direction_for_test(openapp_geo::LayoutDirection::Rtl);
            fixture::capture(&mut rt, "timeline-large-dark-rtl");
            let after = fixture::object_rect(&rt, "Timeline", 10);
            assert!(after[3] - after[1] > before[3] - before[1]);
            assert_eq!(source.peek(), sample());
        });
    });
}
