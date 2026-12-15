use openapp_geo::space::{Content, Point};
use openapp_geo::Size;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_text::{
    compare_lines, DiffError, DiffOptions, DiffWhitespace, GapBuffer, LineIndex, LineProjection,
    SharedTextModel,
};
use openapp_widgets::{code_area_shared, DiffPresentation, DiffState, DiffView};
type ScrollPoint = Point<Content>;
use crate::composed_editor_runtime as fixture;
use fixture::mounted;

fn bytes<'a>(text: &'a str, index: &LineIndex, line: usize) -> &'a str {
    let start = index.line_start(line);
    let end = if line + 1 < index.line_count() {
        index.line_start(line + 1)
    } else {
        text.len()
    };
    &text[start..end]
}
#[test]
fn exact_diff_covers_every_source_line_and_matches_independent_lcs_oracle() {
    let mut values = vec![String::new()];
    for n in 1..=4 {
        for bits in 0..1usize << n {
            values.push(
                (0..n)
                    .map(|i| if bits & (1 << i) == 0 { "a" } else { "b" })
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
    }
    for a in &values {
        for b in &values {
            let result = compare_lines(a, b, &DiffOptions::default(), &|| false).unwrap();
            let ai = LineIndex::from_text(a);
            let bi = LineIndex::from_text(b);
            assert_eq!(
                result
                    .rows
                    .iter()
                    .filter_map(|r| r.original)
                    .collect::<Vec<_>>(),
                (0..ai.line_count()).collect::<Vec<_>>()
            );
            assert_eq!(
                result
                    .rows
                    .iter()
                    .filter_map(|r| r.modified)
                    .collect::<Vec<_>>(),
                (0..bi.line_count()).collect::<Vec<_>>()
            );
            let mut dp = vec![vec![0; bi.line_count() + 1]; ai.line_count() + 1];
            for i in 0..ai.line_count() {
                for j in 0..bi.line_count() {
                    dp[i + 1][j + 1] = if bytes(a, &ai, i) == bytes(b, &bi, j) {
                        dp[i][j] + 1
                    } else {
                        dp[i + 1][j].max(dp[i][j + 1])
                    };
                }
            }
            assert_eq!(
                result.rows.iter().filter(|r| r.equal).count(),
                dp[ai.line_count()][bi.line_count()],
                "{a:?} -> {b:?}"
            );
            for row in result.rows.iter().filter(|r| r.equal) {
                assert_eq!(
                    bytes(a, &ai, row.original.unwrap()),
                    bytes(b, &bi, row.modified.unwrap())
                );
            }
            for h in &result.hunks {
                assert!(
                    a.is_char_boundary(h.original_bytes.start)
                        && a.is_char_boundary(h.original_bytes.end)
                );
                assert!(
                    b.is_char_boundary(h.modified_bytes.start)
                        && b.is_char_boundary(h.modified_bytes.end)
                );
                assert!(result.unified[h.unified_bytes.clone()].starts_with("@@"));
            }
        }
    }
}
#[test]
fn unicode_crlf_final_newline_and_whitespace_are_explicit() {
    for (a, b) in [
        ("", ""),
        ("a\n", "a"),
        ("α\r\n🙂\n", "α\n🙂\n"),
        ("a\na\na", "a\nb\na"),
        ("", "新\n"),
    ] {
        let r = compare_lines(a, b, &DiffOptions::default(), &|| false).unwrap();
        assert_eq!(r.hunks.is_empty(), a == b);
    }
    let mut options = DiffOptions::default().whitespace(DiffWhitespace::IgnoreTrailing);
    assert!(compare_lines("a \n", "a\n", &options, &|| false)
        .unwrap()
        .hunks
        .is_empty());
    assert!(!compare_lines("a\n", "a", &options, &|| false)
        .unwrap()
        .hunks
        .is_empty());
    options.ignore_line_endings = true;
    assert!(compare_lines("a\r\n", "a\n", &options, &|| false)
        .unwrap()
        .hunks
        .is_empty());
    assert!(
        compare_lines("a", "b\n", &DiffOptions::default(), &|| false)
            .unwrap()
            .unified
            .contains("No newline at end of file")
    );
}
#[test]
fn resource_limits_and_cancellation_return_errors_not_approximate_diffs() {
    let mut o = DiffOptions::default().max_bytes(1);
    assert_eq!(
        compare_lines("aa", "b", &o, &|| false),
        Err(DiffError::InputTooLarge)
    );
    o = DiffOptions::default();
    o.max_work = 2;
    assert_eq!(
        compare_lines("a\nb\nc", "x\ny\nz", &o, &|| false),
        Err(DiffError::WorkLimit)
    );
    assert_eq!(
        compare_lines("a", "b", &DiffOptions::default(), &|| true),
        Err(DiffError::Cancelled)
    );
}
#[test]
fn one_hundred_thousand_lines_with_a_small_change_remains_bounded() {
    let a = (0..100_000)
        .map(|i| format!("line {i}\n"))
        .collect::<String>();
    let b = a.replacen("line 50000\n", "replacement\n", 1);
    let r = compare_lines(&a, &b, &DiffOptions::default(), &|| false).unwrap();
    assert_eq!(r.hunks.len(), 1);
    assert_eq!(r.hunks[0].original, 50000..50001);
}
#[test]
fn line_projection_inverse_culling_and_stale_count_fallback_are_shared() {
    let p = LineProjection::new(vec![None, Some(0), None, None, Some(1), Some(2), None]).unwrap();
    assert_eq!(p.row_for_line(1, 3), 4);
    assert_eq!(p.line_at_row(2, 3), None);
    assert_eq!(p.nearest_line(3, 3), 1);
    assert_eq!(p.visible_lines(20., 10., 10., 3), 1..1);
    assert_eq!(p.lines_in_rows(1..5, 3), 0..2);
    assert_eq!(p.row_count(4), 4);
    assert_eq!(p.row_for_line(2, 4), 2);
    assert!(LineProjection::new(vec![Some(1)]).is_err());
    assert!(LineProjection::new(vec![Some(0), Some(0)]).is_err());
}
#[test]
fn both_presentations_mount_navigation_and_sources_stay_authoritative() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let left = SharedTextModel::new(GapBuffer::from("first\nlast"));
            let right = SharedTextModel::new(GapBuffer::from("first\nadded\nlast"));
            let mut handle = None;
            let mut rt = mounted(|| {
                // The free constructor is the same widget.
                let view = openapp_widgets::diff_view(left.clone(), right.clone());
                handle = Some(view.handle());
                view
            });
            let h = handle.unwrap();
            assert!(matches!(h.state_signal().peek(), DiffState::Ready(_)));
            // No change is selected until the reader steps to one.
            let active = h.active_hunk_signal();
            assert_eq!(active.peek(), None);
            let a = rt
                .native_allocation_for_test(h.original_editor().widget_id().unwrap())
                .unwrap();
            let b = rt
                .native_allocation_for_test(h.modified_editor().widget_id().unwrap())
                .unwrap();
            assert!(
                a.size.width > 100. && b.size.width > 100. && a.size.height > 100.,
                "editor allocations: {a:?}, {b:?}"
            );
            assert!(a.origin.x + a.size.width <= b.origin.x + 0.1);
            assert!(h.next_hunk());
            // A handle's signals are projections: they settle at the flush.
            SignalRuntime::flush();
            assert_eq!(active.peek(), Some(0), "the first change is the active one");
            assert_eq!(
                h.original_editor().text().with(str::to_owned),
                "first\nlast"
            );
            assert_eq!(
                h.modified_editor().text().with(str::to_owned),
                "first\nadded\nlast"
            );
            assert_eq!(h.modified_editor().selection(), Some(6..12));
            rt.set_focus(h.original_editor().widget_id());
            rt.dispatch_event(
                &openapp_platform::input_recipe::TextInput::new("forbidden".into()).build(),
            );
            assert_eq!(left.text_view().with(str::to_owned), "first\nlast");
            let ax = rt
                .arena()
                .get(rt.root().unwrap())
                .unwrap()
                .accessibility()
                .unwrap();
            assert!(ax.name.unwrap().contains("original"));
            h.set_presentation(DiffPresentation::Unified);
            rt.flush_signals();
            rt.layout(Size {
                width: 900.,
                height: 500.,
            });
            h.set_presentation(DiffPresentation::SideBySide);
            rt.flush_signals();
            rt.layout(Size {
                width: 900.,
                height: 500.,
            });
            assert!(h.previous_hunk());
            right.replace_model(GapBuffer::from("first\nlast"));
            assert!(!h.select_hunk(0), "stale navigation rejected before flush");
            rt.flush_signals();
            assert!(matches!(h.state_signal().peek(),DiffState::Ready(c)if c.hunks.is_empty()));
            assert!(!h.next_hunk());
        });
    });
}
#[test]
fn vertical_link_uses_existing_clamping_and_preserves_horizontal_positions() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = openapp_widget::ScrollController::new();
            let b = openapp_widget::ScrollController::new();
            for c in [&a, &b] {
                c.set_content_size_for_test(Size {
                    width: 200.,
                    height: 1000.,
                });
                c.set_viewport_size_for_test(Size {
                    width: 100.,
                    height: 100.,
                });
            }
            a.scroll_to(ScrollPoint::new(10., 0.));
            b.scroll_to(ScrollPoint::new(30., 0.));
            let link = a.link_vertical(&b);
            a.scroll_to(ScrollPoint::new(10., 200.));
            a.note_user_scroll();
            SignalRuntime::flush();
            assert_eq!(b.offset_signal().peek(), ScrollPoint::new(30., 200.));
            b.scroll_to(ScrollPoint::new(30., 450.));
            b.note_user_scroll();
            SignalRuntime::flush();
            assert_eq!(a.offset_signal().peek(), ScrollPoint::new(10., 450.));
            b.set_content_size_for_test(Size {
                width: 200.,
                height: 300.,
            });
            SignalRuntime::flush();
            assert_eq!(b.offset_signal().peek().y, 200.);
            assert_eq!(
                a.offset_signal().peek().y,
                450.,
                "target clamping does not move the source"
            );
            b.set_content_size_for_test(Size {
                width: 200.,
                height: 1000.,
            });
            SignalRuntime::flush();
            assert_eq!(
                b.offset_signal().peek().y,
                450.,
                "growing the target restores the linked position"
            );
            drop(link);
            b.scroll_to(ScrollPoint::new(30., 600.));
            b.note_user_scroll();
            SignalRuntime::flush();
            assert_eq!(a.offset_signal().peek().y, 450.);
        });
    });
}
#[test]
fn aligned_editor_extent_uses_projected_rows_without_changing_selection() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let owner = SharedTextModel::new(GapBuffer::from("a\nb\nc"));
            let projection = Signal::new(
                LineProjection::new(vec![Some(0), None, None, Some(1), Some(2)]).unwrap(),
            );
            let mut handle = None;
            let mut rt = mounted(|| {
                let editor = code_area_shared(owner.clone()).line_projection(projection.clone());
                handle = Some(editor.handle());
                editor
            });
            let h = handle.unwrap();
            let first = h.controller().content_size_signal().peek().height;
            projection.set(LineProjection::identity());
            rt.flush_signals();
            rt.layout(Size {
                width: 900.,
                height: 500.,
            });
            let second = h.controller().content_size_signal().peek().height;
            assert!(first > second);
            assert!((first / second - 5. / 3.).abs() < 0.01);
            h.select(0..5);
            assert_eq!(h.selection(), Some(0..5));
            assert_eq!(owner.text_view().with(str::to_owned), "a\nb\nc");
        });
    });
}
#[test]
fn headless_large_comparison_reports_executor_requirement_without_panicking() {
    openapp_test_worker::on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        assert!(!openapp_async::local_tasks_supported());
        let scope = SignalScope::new();
        scope.run(|| {
            let source = "same\n".repeat(15_000);
            let mut h = None;
            let rt = mounted(|| {
                let view = DiffView::new(
                    SharedTextModel::new(GapBuffer::from(source.clone())),
                    SharedTextModel::new(GapBuffer::from(source)),
                );
                h = Some(view.handle());
                view
            });
            assert!(matches!(
                h.unwrap().state_signal().peek(),
                DiffState::ExecutorRequired
            ));
            drop(rt);
        });
    });
}
fn drain_until(mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !done() {
        openapp_async::drain_main_thread_queue();
        SignalRuntime::flush();
        assert!(
            std::time::Instant::now() < deadline,
            "async comparison did not settle"
        );
        std::thread::yield_now();
    }
}
#[test]
fn asynchronous_completion_rejects_replaced_sources_and_cancellation() {
    openapp_test_worker::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        assert!(openapp_async::local_tasks_supported());
        let scope = SignalScope::new();
        scope.run(|| {
            let input = "context\n".repeat(12_000);
            let a = SharedTextModel::new(GapBuffer::from(input.clone()));
            let b = SharedTextModel::new(GapBuffer::from(input.clone()));
            let mut handle = None;
            let mut rt = mounted(|| {
                let view = DiffView::new(a.clone(), b.clone());
                handle = Some(view.handle());
                view
            });
            let h = handle.unwrap();
            assert!(matches!(h.state_signal().peek(), DiffState::Pending));
            drain_until(|| matches!(h.state_signal().peek(), DiffState::Ready(_)));
            assert!(matches!(h.state_signal().peek(),DiffState::Ready(c)if c.hunks.is_empty()));
            h.refresh();
            rt.flush_signals();
            openapp_async::drain_main_thread_queue();
            a.replace_model(GapBuffer::from("latest"));
            b.replace_model(GapBuffer::from("latest"));
            rt.flush_signals();
            assert!(matches!(h.state_signal().peek(),DiffState::Ready(c)if c.hunks.is_empty()));
            for _ in 0..20 {
                openapp_async::drain_main_thread_queue();
                SignalRuntime::flush();
                std::thread::yield_now();
            }
            assert!(
                matches!(h.state_signal().peek(),DiffState::Ready(c)if c.unified.contains("latest"))
            );
            a.replace_model(GapBuffer::from(input.clone()));
            b.replace_model(GapBuffer::from(input));
            rt.flush_signals();
            h.cancel();
            for _ in 0..20 {
                openapp_async::drain_main_thread_queue();
                SignalRuntime::flush();
                std::thread::yield_now();
            }
            assert!(matches!(h.state_signal().peek(), DiffState::Cancelled));
            drop(rt);
        });
        openapp_async::install_spawner(openapp_async::noop_spawner());
    });
}
#[test]
fn projected_pointer_hits_preserve_source_accessibility_indices() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = SharedTextModel::new(GapBuffer::from("a\nb\nc"));
            let mut handle = None;
            let mut rt = mounted(|| {
                let editor = code_area_shared(source.clone()).line_projection(
                    LineProjection::new(vec![Some(0), None, None, Some(1), Some(2)]).unwrap(),
                );
                handle = Some(editor.handle());
                editor
            });
            let h = handle.unwrap();
            let pitch = h.controller().content_size_signal().peek().height / 5.;
            let event = openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::<openapp_geo::space::Window>::new(
                    200.,
                    pitch * 3.2,
                ),
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build();
            rt.dispatch_event(&event);
            // The native shaper hits the trailing edge of "b" at this x;
            // the portable shaper has zero-width glyphs. Both must map to
            // the same source line and expose that exact source caret in AX.
            assert_eq!(LineIndex::from_text("a\nb\nc").line_of_byte(h.caret()), 1);
            let content = rt
                .arena()
                .get(h.widget_id().unwrap())
                .unwrap()
                .accessibility_text()
                .unwrap();
            assert_eq!(
                content
                    .runs
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<String>(),
                "a\nb\nc"
            );
            let (_, focus) = content.selection.unwrap();
            assert_eq!((focus.run, focus.character), (1, h.caret() - 2));
            assert_eq!(source.text_view().with(str::to_owned), "a\nb\nc");
        });
    });
}
#[test]
fn view_teardown_releases_observers_links_and_source_owners() {
    openapp_test_worker::on_main(|| {
        // This process-lifetime singleton can initialize on the first native
        // editor mount. Exclude its cold start from view-owned teardown counts.
        let _preferences = openapp_style::AccessibilityPreferences::signal();
        SignalRuntime::flush();
        let before = SignalRuntime::signal_count();
        {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut retained = None;
                let rt = mounted(|| {
                    let view = DiffView::new(
                        SharedTextModel::new(GapBuffer::from("a")),
                        SharedTextModel::new(GapBuffer::from("b")),
                    );
                    retained = Some(view.handle());
                    view
                });
                drop(rt);
                drop(retained);
            });
        }
        SignalRuntime::flush();
        assert_eq!(SignalRuntime::signal_count(), before);
    });
}

// Real glyph bounds require the native shaper, rather than the portable stub.
#[cfg(feature = "skia")]
#[test]
fn native_accessibility_bounds_follow_projected_rows() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut handle = None;
            let rt = mounted(|| {
                let editor = code_area_shared(SharedTextModel::new(GapBuffer::from("a\nb\nc")))
                    .line_projection(
                        LineProjection::new(vec![Some(0), None, None, Some(1), Some(2)]).unwrap(),
                    );
                handle = Some(editor.handle());
                editor
            });
            let h = handle.unwrap();
            let pitch = h.controller().content_size_signal().peek().height / 5.;
            let content = rt
                .arena()
                .get(h.widget_id().unwrap())
                .unwrap()
                .accessibility_text()
                .unwrap();
            let boxes: Vec<_> = content.runs.iter().filter_map(|r| r.bounds).collect();
            assert!(boxes.len() >= 3, "expected native AX glyph bounds");
            assert!((boxes[1][1] - boxes[0][1] - pitch * 3.).abs() < 0.1);
        });
    });
}

#[test]
fn a_tall_insertion_reveals_its_first_aligned_row_on_both_sides() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let prefix = (0..100)
                .map(|i| format!("before {i}\n"))
                .collect::<String>();
            let suffix = (0..100).map(|i| format!("after {i}\n")).collect::<String>();
            let a = format!("{prefix}{suffix}");
            let b = format!("{prefix}{}{suffix}", "inserted\n".repeat(300));
            let mut handle = None;
            let mut rt = mounted(|| {
                let view = DiffView::new(
                    SharedTextModel::new(GapBuffer::from(a)),
                    SharedTextModel::new(GapBuffer::from(b)),
                );
                handle = Some(view.handle());
                view
            });
            let h = handle.unwrap();
            let DiffState::Ready(c) = h.state_signal().peek() else {
                panic!("small comparison must complete")
            };
            assert_eq!(c.hunks.len(), 1);
            assert!(h.select_hunk(0));
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            for _ in 0..3 {
                rt.tick(
                    &[],
                    Size {
                        width: 900.,
                        height: 500.,
                    },
                    &mut painter,
                );
            }
            let left = h.original_editor().controller();
            let right = h.modified_editor().controller();
            let pitch = left.content_size_signal().peek().height / c.rows.len() as f32;
            let expected = c.hunks[0].rows.start as f32 * pitch;
            assert!(
                (left.offset_signal().peek().y - expected).abs() < 0.1,
                "left gap must start at hunk beginning: expected {expected}, actual {}",
                left.offset_signal().peek().y
            );
            assert!(
                (right.offset_signal().peek().y - expected).abs() < 0.1,
                "modified insertion must start at hunk beginning"
            );
        });
    });
}

#[test]
fn executor_capability_callbacks_release_the_existing_registry_borrow() {
    struct ReentrantProbe;
    impl openapp_async::Spawner for ReentrantProbe {
        fn supports_local_tasks(&self) -> bool {
            openapp_async::install_spawner(openapp_async::noop_spawner());
            false
        }
        fn spawn_local(&self, _future: openapp_async::LocalBoxFuture<'static, ()>) {
            panic!("probe cannot drive tasks")
        }
        fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
            work();
        }
    }
    openapp_test_worker::on_main(|| {
        openapp_async::install_spawner(std::sync::Arc::new(ReentrantProbe));
        assert!(!openapp_async::local_tasks_supported());
    });
}

#[cfg(feature = "skia")]
#[test]
fn native_presentations_render_source_text_with_the_skia_painter() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut handle = None;
            let mut rt = mounted(|| {
                let view = DiffView::new(
                    SharedTextModel::new(GapBuffer::from(
                        "fn main() {\n    print(\"before\");\n}\n",
                    )),
                    SharedTextModel::new(GapBuffer::from(
                        "fn main() {\n    // Added context: α🙂\n    print(\"after\");\n}\n",
                    )),
                );
                handle = Some(view.handle());
                view
            });
            let h = handle.unwrap();
            let mut captures = Vec::new();
            for (mode, name, panes) in [
                (DiffPresentation::SideBySide, "side-by-side", 2),
                (DiffPresentation::Unified, "unified", 1),
            ] {
                h.set_presentation(mode);
                let mut surface = skia_safe::surfaces::raster_n32_premul((900, 500)).unwrap();
                surface.canvas().clear(skia_safe::Color::WHITE);
                let mut painter = openapp_paint::test_support::build_test_painter(surface);
                for _ in 0..3 {
                    rt.tick(
                        &[],
                        Size {
                            width: 900.,
                            height: 500.,
                        },
                        &mut painter,
                    );
                }
                let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
                let info = skia_safe::ImageInfo::new(
                    (900, 500),
                    skia_safe::ColorType::RGBA8888,
                    skia_safe::AlphaType::Unpremul,
                    None,
                );
                let mut rgba = vec![0u8; 900 * 500 * 4];
                assert!(surface.read_pixels(&info, &mut rgba, 900 * 4, (0, 0)));
                let active: Vec<_> = rt
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .filter(|(id, _)| {
                        rt.arena().get(*id).is_some_and(|w| {
                            w.type_name()
                                == std::any::type_name::<openapp_widgets::CodeArea<GapBuffer>>()
                        })
                    })
                    .filter(|(id, _)| {
                        rt.arena().visibility(*id) == openapp_widget::Visibility::Shown
                    })
                    .filter_map(|(id, _)| rt.native_bounds_for_test(id))
                    .collect();
                assert_eq!(
                    active.len(),
                    panes,
                    "inactive tab editors must leave visible native geometry"
                );
                let pixel = |x: usize, y: usize| &rgba[(y * 900 + x) * 4..(y * 900 + x) * 4 + 4];
                for bounds in active {
                    let x = bounds.origin.x as usize;
                    let y = bounds.origin.y as usize;
                    let end = (bounds.origin.x + bounds.size.width) as usize;
                    let background = pixel(end - 24, y + 2);
                    // The unchanged first source line (or unified header) must
                    // contain real glyph ink beyond the line-number gutter.
                    let ink = (y..y + 16)
                        .flat_map(|row| (x + 40..end - 24).map(move |col| (col, row)))
                        .filter(|&(col, row)| pixel(col, row) != background)
                        .count();
                    assert!(ink > 20, "missing native text ink in {name}: {bounds:?}");
                }
                let png = surface
                    .image_snapshot()
                    .encode(None, skia_safe::EncodedImageFormat::PNG, None)
                    .unwrap();
                if let Some(directory) = std::env::var_os("OPENAPP_DIFF_CAPTURE_DIR") {
                    let directory = std::path::PathBuf::from(directory);
                    std::fs::create_dir_all(&directory).unwrap();
                    std::fs::write(directory.join(format!("{name}.png")), png.as_bytes()).unwrap();
                }
                captures.push(rgba);
            }
            assert_ne!(captures[0], captures[1]);
        });
    });
}
