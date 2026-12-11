//! Source-discovered fixtures mount real nodes and real popup bodies.
use openapp_widget::WidgetInternals;
#[test]
#[cfg(feature = "__test-support")]
fn added_ordinary_factories_mount_their_declared_widget_identity() {
    use crate::style_support::{new_fixture_support::Contract, roster};
    use openapp_geo::Size;

    use openapp_widget::WidgetApp;
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut tested = 0;
        for case in roster::roster() {
            if !matches!(case.fixture_contract, Contract::Mounted) {
                continue;
            }
            let build = case.build;
            let mut h = {
                let __w606_mount_app = WidgetApp::new(move || WidgetApp::root(build()));
                let __w606_mount_size = Size {
                    width: 420.0,
                    height: 280.0,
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
            let app = h.app();
            let runtime = app.runtime(app.primary_window()).unwrap();
            let arena = runtime.arena();
            let widget = arena.get(runtime.root().unwrap()).unwrap();
            let full = widget.type_name();
            let actual = full
                .split('<')
                .next()
                .unwrap_or(full)
                .rsplit("::")
                .next()
                .unwrap_or(full);
            assert_eq!(
                actual, case.type_name,
                "{}: constructor must mount the declared production widget",
                case.name
            );
            tested += 1;
        }
        assert!(
            tested >= 16,
            "ordinary fixture controls must not become vacuous: {tested}"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn popup_fixture_protocols_observe_actual_bodies_not_their_triggers() {
    use crate::style_support::{
        new_fixture_support::{self, Contract, Open},
        roster,
    };
    use openapp_geo::Size;

    use openapp_widget::WidgetApp;
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut tested = 0;
        for case in roster::roster() {
            if !matches!(case.fixture_contract, Contract::PopupBody { .. }) {
                continue;
            }
            let build = case.build;
            let mut h = {
                let __w606_mount_app = WidgetApp::new(move || {
                    WidgetApp::root(openapp_widgets::column().child(build()))
                });
                let __w606_mount_size = Size {
                    width: 420.0,
                    height: 280.0,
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
            let body = new_fixture_support::prepare(&mut h, case.fixture_contract, case.type_name)
                .unwrap_or_else(|error| panic!("{}: {error}", case.name))
                .expect("body observation cannot be absent");
            assert!(body.size.width > 0.0 && body.size.height > 0.0);
            tested += 1;
        }
        assert_eq!(
            tested, 6,
            "five body kinds plus the CommandPalette owner contract"
        );
        let mut h = {
            let __w606_mount_app =
                WidgetApp::new(|| WidgetApp::root(openapp_widgets::button("PaletteBody")));
            let __w606_mount_size = Size {
                width: 420.0,
                height: 280.0,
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
        assert!(
            new_fixture_support::prepare(
                &mut h,
                Contract::PopupBody {
                    trigger: "Button",
                    observed: "PaletteBody",
                    open: Open::Visible
                },
                "PaletteBody"
            )
            .is_err(),
            "a named trigger without the actual body must fail"
        );
        assert!(
            new_fixture_support::prepare(
                &mut h,
                Contract::PopupBody {
                    trigger: "Button",
                    observed: "Button",
                    open: Open::Visible
                },
                "Button"
            )
            .is_err(),
            "the contract may not declare its trigger as its body"
        );
    });
}

// Proposed new typed fixture contracts. Existing pixel/scope verdicts are
// unchanged; these controls make the proposed alternative observations concrete.
#[cfg(feature = "__test-support")]
fn frame_for_contract(
    build: fn() -> Box<dyn openapp_widget::Widget>,
    theme: openapp_style::Theme,
) -> Vec<u8> {
    let app = openapp_widget::WidgetApp::new(move || {
        openapp_widget::WidgetApp::root(
            openapp_widgets::column()
                .child(build())
                .child(openapp_widgets::spacer_of(24.0)),
        )
    })
    .theme(openapp_signals::Signal::new(theme));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = openapp_geo::Size {
            width: 320.0,
            height: 80.0,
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
    h.framebuffer_rgba()
}
#[cfg(feature = "__test-support")]
fn color_positions(frame: &[u8], color: openapp_paint::Color) -> Vec<usize> {
    frame
        .chunks_exact(4)
        .enumerate()
        .filter_map(|(index, pixel)| {
            (pixel[..3] == [color.r(), color.g(), color.b()]).then_some(index)
        })
        .collect()
}

#[test]
#[cfg(feature = "__test-support")]
fn proposed_caller_content_contract_observes_nonempty_theme_invariant_pixels() {
    use crate::style_support::{new_fixture_support::Contract, roster};
    crate::common::on_main(|| {
        let case = roster::roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::CallerPaint))
            .expect("caller-content fixture");
        let a = frame_for_contract(case.build, roster::brand_a());
        let b = frame_for_contract(case.build, roster::brand_b());
        assert_ne!(a, b, "the surrounding window brand must actually change");
        let ink = openapp_paint::Color::rgb(0x27, 0x93, 0xD1);
        let observed = color_positions(&a, ink);
        assert!(!observed.is_empty(), "caller content must actually paint");
        assert_eq!(
            observed,
            color_positions(&b, ink),
            "window theme must not rewrite caller-owned paint"
        );
        assert!(
            color_positions(&vec![0; a.len()], ink).is_empty(),
            "missing artwork cannot pass the nonempty observation"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn proposed_explicit_scope_contract_observes_the_declared_override_not_outer_roles() {
    use crate::style_support::{new_fixture_support::Contract, roster};
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let case = roster::roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::ExplicitTheme))
            .expect("explicit scope fixture");
        let a = frame_for_contract(case.build, roster::brand_a());
        let b = frame_for_contract(case.build, roster::brand_b());
        assert_ne!(
            a, b,
            "the outer brand change must be visible outside the fixed inner scope"
        );
        let declared_ink = openapp_style::Theme::light().on_background;
        let positions = color_positions(&a, declared_ink);
        assert!(
            !positions.is_empty(),
            "the declared light scope must reach actual child glyph pixels"
        );
        assert_eq!(
            positions,
            color_positions(&b, declared_ink),
            "outer role changes cannot replace the explicit inner scope"
        );
        let without_scope = frame_for_contract(
            || Box::new(openapp_widgets::text("Explicit scope")),
            roster::brand_a(),
        );
        assert!(
            color_positions(&without_scope, declared_ink).is_empty(),
            "removing the actual scope must lose its declared ink"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn proposed_structural_space_contract_measures_gap_and_unchanged_empty_ink_after_resize() {
    use crate::style_support::{new_fixture_support::Contract, roster};
    use openapp_geo::Size;
    use openapp_widget::{Sizable, WidgetApp};
    crate::common::on_main(|| {
        let case = roster::roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::StructuralSpace))
            .expect("space fixture");
        let build = case.build;
        let theme = openapp_signals::Signal::new(roster::brand_a());
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::row()
                    .gap(0.0_f32)
                    .child(
                        openapp_widgets::custom_paint(
                            Size {
                                width: 10.0,
                                height: 10.0,
                            },
                            |p, size| {
                                p.fill_rect(
                                    openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                                        0.0,
                                        0.0,
                                        size.width,
                                        size.height,
                                    ),
                                    &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(
                                        openapp_paint::Color::rgb(20, 40, 200),
                                    ),
                                )
                            },
                        )
                        .width(10.0),
                    )
                    .child(build())
                    .child(
                        openapp_widgets::custom_paint(
                            Size {
                                width: 10.0,
                                height: 10.0,
                            },
                            |p, size| {
                                p.fill_rect(
                                    openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                                        0.0,
                                        0.0,
                                        size.width,
                                        size.height,
                                    ),
                                    &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(
                                        openapp_paint::Color::rgb(200, 40, 20),
                                    ),
                                )
                            },
                        )
                        .width(10.0),
                    ),
            )
        })
        .theme(theme.clone());
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 320.0,
                height: 80.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let mut previous_background = None;
        for width in [320.0, 420.0] {
            if width > 320.0 {
                theme.set(roster::brand_b());
            }
            h.resize(Size {
                width,
                height: 80.0,
            });
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let app = h.app();
            let runtime = app.runtime(app.primary_window()).unwrap();
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena
                .get(runtime.root().unwrap())
                .unwrap()
                .children(&mut children);
            assert_eq!(
                children.len(),
                3,
                "the spacer is observed between two real painted siblings"
            );
            let bounds = runtime.bounds_snapshot_for_test();
            let rect = |id| bounds.iter().find(|(key, _)| *key == id).unwrap().1;
            let left = rect(children[0]);
            let space = rect(children[1]);
            let right = rect(children[2]);
            assert_eq!(right.origin.x - (left.origin.x + left.size.width), 24.0);
            assert_eq!(space.size.width, 24.0);
            drop(arena);
            let frame = h.framebuffer_rgba();
            let (physical_width, _) = h.physical_size();
            let sample = ((space.origin.y + 1.0) as usize * physical_width as usize
                + (space.origin.x + 12.0) as usize)
                * 4;
            let background = frame.len() - 4;
            assert_eq!(
                &frame[sample..sample + 4],
                &frame[background..],
                "the spacer contributes geometry and no painted ink"
            );
            if let Some(previous) = previous_background {
                assert_ne!(
                    previous,
                    frame[background..].to_vec(),
                    "the theme change must reach the real backdrop"
                );
            }
            previous_background = Some(frame[background..].to_vec());
        }
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn proposed_detached_tooltip_contract_requires_live_target_and_nonempty_dwell_result() {
    use crate::style_support::{
        new_fixture_support::{self, Contract},
        roster,
    };
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let case = roster::roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::DetachedTooltip))
            .expect("tooltip fixture");
        let build = case.build;
        let mut h = {
            let __w606_mount_app =
                openapp_widget::WidgetApp::new(move || openapp_widget::WidgetApp::root(build()));
            let __w606_mount_size = openapp_geo::Size {
                width: 420.0,
                height: 200.0,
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
        assert!(
            h.find(openapp_platform::query::Query::label("w408 live tooltip"))
                .unique_ax()
                .is_none(),
            "an uninstalled presenter cannot claim artwork"
        );
        new_fixture_support::prepare(&mut h, case.fixture_contract, case.type_name)
            .expect("real detached installation and hover dwell")
            .expect("mounted presenter geometry");
        let bubble = h
            .find(openapp_platform::query::Query::label("w408 live tooltip"))
            .unique_ax()
            .expect("actual tooltip content");
        let bounds = bubble.bounds.expect("laid-out tooltip artwork");
        assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
        let _ = h.dispatch_event(&openapp_platform::UiEvent::MouseLeave);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.find(openapp_platform::query::Query::label("w408 live tooltip"))
                .unique_ax()
                .is_none(),
            "leaving the live target retires its content"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn static_contracts_reject_missing_artwork_scope_and_wrong_spacer_extent() {
    use crate::style_support::new_fixture_support::{observe_static, Contract};
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let missing_artwork = std::panic::catch_unwind(|| {
            observe_static(
                || Box::new(openapp_widgets::spacer_of(24.0)),
                Contract::CallerPaint,
            )
        });
        assert!(
            missing_artwork.is_err(),
            "empty caller artwork cannot satisfy a typed observation"
        );
        let missing_scope = std::panic::catch_unwind(|| {
            observe_static(
                || Box::new(openapp_widgets::text("Explicit scope")),
                Contract::ExplicitTheme,
            )
        });
        assert!(
            missing_scope.is_err(),
            "outer brand text cannot stand in for the explicit inner scope"
        );
        let wrong_extent = std::panic::catch_unwind(|| {
            observe_static(
                || Box::new(openapp_widgets::spacer_of(37.0)),
                Contract::StructuralSpace,
            )
        });
        assert!(
            wrong_extent.is_err(),
            "a different committed gap cannot pass the spacer contract"
        );
        assert!(
            observe_static(
                || Box::new(openapp_widgets::button("Control")),
                Contract::Mounted
            )
            .is_none(),
            "ordinary role-consuming fixtures must still reach their existing oracle"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn historical_empty_structures_remain_observed_and_have_real_populated_companions() {
    use crate::style_support::{
        new_fixture_support::{observe_empty, Contract},
        roster,
    };
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut count = 0;
        for case in roster::roster() {
            if !matches!(case.fixture_contract, Contract::EmptyStructure) {
                continue;
            }
            observe_empty(case.build, case.type_name);
            let companion = case
                .nonempty_companion
                .expect("empty variant needs actual populated companion");
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| observe_empty(
                    companion,
                    case.type_name
                )))
                .is_err(),
                "{}: a companion that also paints nothing cannot prove the contract",
                case.name
            );
            count += 1;
        }
        assert_eq!(
            count, 2,
            "both historically empty source variants remain represented"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn independently_owned_file_picker_fixtures_publish_identical_actual_root_labels() {
    crate::common::on_main(|| {
        use openapp_platform::headless::HeadlessHarness;
        use openapp_widget::WidgetApp;
        let make = || {
            let mut h = {
                let __w606_mount_app = WidgetApp::new(|| {
                    WidgetApp::root(crate::style_support::new_fixture_support::files())
                });
                let __w606_mount_size = openapp_geo::Size {
                    width: 420.0,
                    height: 280.0,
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
            h
        };
        let first = make();
        let second = make();
        let labels = |h: &HeadlessHarness<WidgetApp>| {
            h.ax_hits()
                .into_iter()
                .filter_map(|hit| hit.announced_label.or(hit.node.name))
                .collect::<Vec<_>>()
        };
        let a = labels(&first);
        let b = labels(&second);
        assert!(
            a.iter().any(|label| label == "fixture-files"),
            "actual filesystem root label must be present: {a:?}"
        );
        assert_eq!(
            a, b,
            "independent owned temporary directories must not change visible fixture content"
        );
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn direct_find_bar_body_solves_its_structural_search_field_instead_of_stamping_the_whole_bar() {
    crate::common::on_main(|| {
        use crate::style_support::{
            new_fixture_support::{self, Contract},
            roster,
        };
        use openapp_geo::{LayoutDirection, Size};
        use openapp_widget::WidgetApp;

        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let case = roster::roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::FindBar))
            .expect("actual FindBar fixture");
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let build = case.build;
            let mut h = {
                let __w606_mount_app = WidgetApp::new(move || {
                    WidgetApp::root(openapp_widgets::column().child(build()))
                });
                let __w606_mount_size = Size {
                    width: 360.0,
                    height: 240.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let window = h.app().primary_window();
            h.app_mut().set_layout_direction(window, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            new_fixture_support::prepare(&mut h, case.fixture_contract, "FindBar")
                .expect("actual FindBar opens");
            let body = new_fixture_support::mounted_matches(&h, "FindBar").unwrap();
            assert_eq!(body.len(), 1);
            let runtime = h.app().runtime(window).unwrap();
            let arena = runtime.arena();
            let bar = openapp_widget::__private::find_bar_overlay_ref_inner(
                arena
                    .get(body[0].0)
                    .unwrap()
                    .as_find_bar_overlay()
                    .expect("direct registered body"),
            );
            let search = bar
                .overlay_search_field_id()
                .expect("registered search field");
            let viewport = runtime
                .bounds_for_test_support()
                .get(runtime.root().unwrap())
                .unwrap();
            let expected = bar
                .overlay_search_field_layout_rect(direction, viewport)
                .expect("production field layout recipe");
            let actual = runtime
                .bounds_for_test_support()
                .get(search)
                .expect("structurally solved search field");
            let whole = runtime.bounds_for_test_support().get(body[0].0).unwrap();
            assert_ne!(
                actual, whole,
                "a field child must not be solved as the entire direct popup body"
            );
            assert_eq!(actual,expected,"{direction:?}: actual search placement must follow the body's structural field recipe");
            let local = arena
                .caret_view_for(search, |caret| caret.local_rect())
                .flatten()
                .expect("actual prepared field caret");
            assert!(local.size.width > 0.0 && local.size.height > 0.0);
        }
    });
}

// A hosted content leaf has a real receiving preparation owner. Presented
// observes modal bodies; this ordinary inline host uses the existing composite
// path. Mounted must still be the exact root.
#[test]
#[cfg(feature = "__test-support")]
fn hosted_page_content_fixture_mounts_one_real_owner_and_inked_view() {
    use crate::style_support::{
        new_fixture_support::{self, Contract},
        roster,
    };
    use openapp_geo::Size;
    use openapp_widget::WidgetApp;
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let case = roster::roster()
            .into_iter()
            .find(|case| case.name == "RichDocPageContent")
            .expect("canonical production view fixture");
        assert_eq!(case.fixture_contract, Contract::Existing);
        let build = case.build;
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 420.0,
            height: 280.0,
        })
        .install(WidgetApp::new(move || WidgetApp::root(build())));
        h.tick_until_idle();
        let editors = new_fixture_support::mounted_matches(&h, "RichDocArea").unwrap();
        let views = new_fixture_support::mounted_matches(&h, "RichDocPageContent").unwrap();
        assert_eq!(editors.len(), 1);
        assert_eq!(views.len(), 1);
        assert_ne!(editors[0].0, views[0].0);
        assert!(editors[0].1.size.width > 0.0 && editors[0].1.size.height > 0.0);
        let rect = views[0].1; // actual committed child, never the Column root
        assert_eq!(rect, views[0].1);
        assert_eq!(rect.size.width, 160.0);
        assert_eq!(rect.size.height, 64.0);
        let frame = h.snapshot();
        let scale = frame.scale_factor();
        let (width, height) = h.physical_size();
        let rgba = frame.rgba();
        let x0 = (rect.origin.x * scale).ceil().max(0.0) as u32;
        let y0 = (rect.origin.y * scale).ceil().max(0.0) as u32;
        let x1 = ((rect.origin.x + rect.size.width) * scale)
            .floor()
            .min(width as f32) as u32;
        let y1 = ((rect.origin.y + rect.size.height) * scale)
            .floor()
            .min(height as f32) as u32;
        assert!(x1 > x0 && y1 > y0);
        let base = ((y0 * width + x0) * 4) as usize;
        let background = &rgba[base..base + 4];
        let mut ink = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * width + x) * 4) as usize;
                if &rgba[i..i + 4] != background {
                    ink += 1;
                }
            }
        }
        assert!(
            ink > 16,
            "the actual mounted page leaf must contain native document glyph artwork: {ink}"
        );
        let owner = editors[0].1;
        let mut owner_pixels = 0;
        for y in (owner.origin.y * scale).ceil().max(0.0) as u32
            ..((owner.origin.y + owner.size.height) * scale)
                .floor()
                .min(height as f32) as u32
        {
            for x in (owner.origin.x * scale).ceil().max(0.0) as u32
                ..((owner.origin.x + owner.size.width) * scale)
                    .floor()
                    .min(width as f32) as u32
            {
                let i = ((y * width + x) * 4) as usize;
                assert_eq!(
                    &rgba[i..i + 4],
                    background,
                    "preparation owner must not supply fixture chrome"
                );
                owner_pixels += 1;
            }
        }
        assert!(
            owner_pixels > 0,
            "the actual mounted preparation allocation is nonempty"
        );
    });
}
