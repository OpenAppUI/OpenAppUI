//! Real constructors and opening protocols for newly source-discovered widgets.
use openapp_geo::{Point, Rect};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, PlatformError, UiEvent};
use openapp_platform_services::{FileSystemService, FsEntry, FsWatch};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Contract {
    Existing,
    EmptyStructure,
    Presented {
        observed: &'static str,
    },
    Mounted,
    PopupBody {
        trigger: &'static str,
        observed: &'static str,
        open: Open,
    },
    StructuralSpace,
    /// A widget with no paint and no extent whose accessibility node is the
    /// whole widget (a live region): observed as zero committed space, no
    /// ink, and a published node.
    Nonvisual,
    CallerPaint,
    ExplicitTheme,
    DetachedTooltip,
    FindBar,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Open {
    Click,
    InputField,
    Ellipsis,
    Visible,
}

pub(crate) struct FormFields;
impl openapp_widgets::FormFields for FormFields {
    type Values = ();
    fn fields(&self) -> Vec<openapp_widgets::FormField> {
        vec![openapp_widgets::FormField::new(
            "Enabled",
            openapp_widgets::FormFieldKind::toggle(Signal::new(true)),
            false,
        )]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), openapp_widgets::FormError> {
        Ok(())
    }
}

/// Owned temporary directory, retained by the service until fixture teardown.
/// Reads are restricted to this created directory; no owner paths are inspected.
struct FixtureFs(tempfile::TempDir);
fn unsupported(operation: &'static str) -> PlatformError {
    PlatformError::FileSystem {
        operation,
        message: "unexpected operation in read-only census fixture".into(),
    }
}
impl openapp_platform_services::ServiceSealForTest for FixtureFs {}
impl FileSystemService for FixtureFs {
    fn watch(&self, _: &Path, _: bool) -> Result<FsWatch, PlatformError> {
        Err(unsupported("watch"))
    }
    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        assert_eq!(
            path,
            self.0.path().join("fixture-files"),
            "only the owned fixture content directory may be read"
        );
        openapp_platform_services::MockFileSystemService::new().read_dir(path)
    }
    fn read_file(&self, _: &Path) -> Result<Vec<u8>, PlatformError> {
        Err(unsupported("read_file"))
    }
    fn write_file(&self, _: &Path, _: &[u8]) -> Result<(), PlatformError> {
        Err(unsupported("write_file"))
    }
    fn move_to_trash(&self, _: &Path) -> Result<(), PlatformError> {
        Err(unsupported("move_to_trash"))
    }
    fn reveal_in_file_manager(&self, _: &Path) -> Result<(), PlatformError> {
        Err(unsupported("reveal"))
    }
    fn backend_kind(&self) -> openapp_platform_services::ServiceBackendKind {
        openapp_platform_services::ServiceBackendKind::Noop
    }
}
pub(crate) fn files() -> openapp_widgets::InlineFilePicker {
    let directory = tempfile::tempdir().expect("owned census fixture directory");
    // The unique temporary parent owns lifetime; its random basename is not
    // visible content. Paired captures must display the same actual root name.
    let content = directory.path().join("fixture-files");
    std::fs::create_dir(&content).expect("stable fixture content directory");
    std::fs::write(content.join("one.txt"), b"one").expect("fixture file one");
    std::fs::write(content.join("two.txt"), b"two").expect("fixture file two");
    let picker = openapp_widgets::inline_file_picker(content)
        .with_file_system(FixtureFs(directory))
        .live_watch(false);
    picker.expand_root();
    picker
}

#[cfg(feature = "__test-support")]
pub(crate) fn mounted_matches(
    h: &HeadlessHarness<WidgetApp>,
    wanted: &str,
) -> Result<Vec<(openapp_geo::WidgetId, Rect)>, String> {
    let app = h.app();
    let runtime = app
        .runtime(app.primary_window())
        .ok_or("missing receiving runtime")?;
    let arena = runtime.arena();
    let mut matches = Vec::new();
    for (id, _) in runtime.bounds_snapshot_for_test() {
        let Some(widget) = arena.get(id) else {
            continue;
        };
        let full = widget.type_name();
        let name = full
            .split('<')
            .next()
            .unwrap_or(full)
            .rsplit("::")
            .next()
            .unwrap_or(full);
        if name == wanted {
            matches.push((id, h.widget_bounds(id).ok_or("missing native bounds")?));
        }
    }
    Ok(matches)
}

#[cfg(not(feature = "__test-support"))]
pub(crate) fn mounted_matches(
    _: &HeadlessHarness<WidgetApp>,
    wanted: &str,
) -> Result<Vec<(openapp_geo::WidgetId, Rect)>, String> {
    Err(format!(
        "{wanted}: committed-node observation requires the __test-support verification world"
    ))
}

fn mounted_rect(h: &HeadlessHarness<WidgetApp>, wanted: &str) -> Result<Rect, String> {
    let matches = mounted_matches(h, wanted)?;
    if matches.len() != 1 {
        return Err(format!(
            "{wanted}: expected one actually mounted observation target, got {matches:?}"
        ));
    }
    let rect = matches[0].1;
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return Err(format!(
            "{wanted}: observation target has empty committed geometry: {rect:?}"
        ));
    }
    Ok(rect)
}

/// Select real painted input inside the actual opener allocation. A widget
/// may occupy a tall layout slot while only its leading trigger band opens
/// the popup; the allocation center is not an input oracle.
fn painted_opener_pixel(h: &mut HeadlessHarness<WidgetApp>, wanted: &str) -> Result<Rect, String> {
    let owners = mounted_matches(h, wanted)?;
    if owners.len() != 1 {
        return Err(format!(
            "{wanted}: expected one real opener, got {owners:?}"
        ));
    }
    let (id, bounds) = owners[0];
    let frame = h.snapshot();
    let scale = frame.scale_factor();
    let (width, height) = h.physical_size();
    let rgba = frame.rgba();
    let bg = &rgba[..3];
    // Logical bounds are scaled to physical coordinates before indexing
    // physical bytes.
    for y in (bounds.origin.y * scale).max(0.0).ceil() as u32
        ..((bounds.origin.y + bounds.size.height) * scale)
            .min(height as f32)
            .floor() as u32
    {
        for x in (bounds.origin.x * scale).max(0.0).ceil() as u32
            ..((bounds.origin.x + bounds.size.width) * scale)
                .min(width as f32)
                .floor() as u32
        {
            let i = ((y * width + x) * 4) as usize;
            let point = Point::new((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            if &rgba[i..i + 3] != bg && h.hit_chain(point).iter().any(|entry| entry.widget == id) {
                return Ok(Rect::new(
                    x as f32 / scale,
                    y as f32 / scale,
                    1.0 / scale,
                    1.0 / scale,
                ));
            }
        }
    }
    Err(format!(
        "{wanted}: no actual painted opener pixel reaches its owner"
    ))
}

/// Opens through real input and verifies the body itself. A trigger cannot
/// satisfy this return value; missing/empty/duplicate bodies are named errors.
pub(crate) fn prepare(
    h: &mut HeadlessHarness<WidgetApp>,
    contract: Contract,
    observed: &str,
) -> Result<Option<Rect>, String> {
    match contract {
        Contract::Presented { observed } => {
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            mounted_rect(h, observed).map(Some)
        }
        Contract::PopupBody {
            trigger,
            observed,
            open,
        } => {
            if trigger == observed {
                return Err(format!(
                    "{observed}: a trigger cannot stand in for its popup body"
                ));
            }
            let owners = mounted_matches(h, trigger)?;
            if owners.len() != 1 {
                return Err(format!(
                    "{trigger}: missing or ambiguous actual opener owner: {owners:?}"
                ));
            }
            match open {
                Open::Click => {
                    let pixel = painted_opener_pixel(h, trigger)?;
                    {
                        let __w606_input_0 = &mut *h;
                        let __w606_input_1 = pixel;
                        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                        let rect: Rect = __w606_input_1;

                        let pos = Point::new(
                            rect.origin.x + rect.size.width * 0.5,
                            rect.origin.y + rect.size.height * 0.5,
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        {
                            let __w606_frame_count: u64 = 4;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    };
                }
                Open::InputField => {
                    // Composite AX publication can merge the editable field
                    // into its ComboBox owner. Input still uses the actual
                    // mounted field's committed placement, not the owner's
                    // possibly stretched rectangle or a private height copy.
                    let rect = mounted_rect(h, "TextField")?;
                    {
                        let __w606_input_0 = &mut *h;
                        let __w606_input_1 = rect;
                        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                        let rect: Rect = __w606_input_1;

                        let pos = Point::new(
                            rect.origin.x + rect.size.width * 0.5,
                            rect.origin.y + rect.size.height * 0.5,
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        {
                            let __w606_frame_count: u64 = 4;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    };
                }
                Open::Ellipsis => {
                    let hit = h
                        .find(openapp_platform::query::Query::label("…"))
                        .unique_ax()
                        .ok_or("collapsed breadcrumb must publish its ellipsis item")?;
                    {
                        let __w606_input_0 = &mut *h;
                        let __w606_input_1 = hit
                            .bounds
                            .ok_or("ellipsis item must have committed geometry")?;
                        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                        let rect: Rect = __w606_input_1;

                        let pos = Point::new(
                            rect.origin.x + rect.size.width * 0.5,
                            rect.origin.y + rect.size.height * 0.5,
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        {
                            let __w606_frame_count: u64 = 4;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    };
                }
                Open::Visible => {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                }
            }
            mounted_rect(h, observed).map(Some)
        }
        Contract::FindBar => {
            // This explicit fixture contract configures only its actual window.
            let receiving_window = h.app().primary_window();
            h.app_mut()
                .runtime_mut(receiving_window)
                .ok_or("missing FindBar receiving runtime")?
                .set_find_bar(openapp_widgets::find_bar_surface);
            {
                let __w606_input_1 = mounted_rect(h, "TextArea")?;
                let __w606_input_0 = &mut *h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let rect: Rect = __w606_input_1;

                let pos = Point::new(
                    rect.origin.x + rect.size.width * 0.5,
                    rect.origin.y + rect.size.height * 0.5,
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let window = h.app().primary_window();
            let handle = openapp_platform::window::empty_window_handle_for_test_support(window);
            handle.find_bar().show();
            let _ = h.dispatch_event(&UiEvent::FocusGained);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The registry's actual FindBar Widget is the mounted owner.
            // The underlying document TextArea cannot satisfy this observation.
            mounted_rect(h, observed).map(Some)
        }
        Contract::DetachedTooltip => {
            begin_tooltip_hover(h)?;
            finish_tooltip_dwell(h, observed).map(Some)
        }
        _ => Ok(None),
    }
}

/// A successful static observation carries measured evidence, not a population
/// exemption. Only constructors below can create it, after all assertions.
#[derive(Debug)]
pub(crate) struct StaticEvidence {
    pub(crate) contract: Contract,
    pub(crate) invariant_pixels: usize,
    pub(crate) geometry_frames: usize,
}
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

/// Static content/space fixtures have product contracts different from a role
/// reader. The suite still observes each census identity; mismatched/empty
/// constructors panic at their concrete failed assertion.
#[cfg(feature = "__test-support")]
pub(crate) fn observe_static(
    build: fn() -> Box<dyn openapp_widget::Widget>,
    contract: Contract,
) -> Option<StaticEvidence> {
    use crate::style_support::roster;
    use openapp_geo::{Rect, Size};
    use openapp_widget::{Sizable, WidgetApp};
    match contract {
        Contract::Nonvisual => {
            // Between two painted siblings in a zero-gap row: the widget
            // takes no space, the frame is the frame without it, and the
            // published tree still carries its node.
            let marker = |rgb: (u8, u8, u8)| {
                openapp_widgets::custom_paint(
                    Size {
                        width: 10.0,
                        height: 10.0,
                    },
                    move |p, size| {
                        p.fill_rect(
                            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                                0.0,
                                0.0,
                                size.width,
                                size.height,
                            ),
                            &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(
                                openapp_paint::Color::rgb(rgb.0, rgb.1, rgb.2),
                            ),
                        )
                    },
                )
                .width(10.0)
            };
            let frame_of = |with: bool| {
                let app = WidgetApp::new(move || {
                    let row = openapp_widgets::row()
                        .gap(0.0_f32)
                        .child(marker((20, 40, 200)));
                    let row = if with { row.child(build()) } else { row };
                    WidgetApp::root(row.child(marker((200, 40, 20))))
                })
                .theme(openapp_signals::Signal::new(roster::brand_a()));
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 320.0,
                    height: 80.0,
                })
                .unpainted()
                .install(app);
                for _ in 0..3 {
                    let _ = h.tick();
                }
                h
            };
            let mut with = frame_of(true);
            let mut without = frame_of(false);
            let frame = with.framebuffer_rgba();
            assert_eq!(
                frame,
                without.framebuffer_rgba(),
                "a nonvisual widget contributes no ink and moves no sibling"
            );
            let app = with.app();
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
                "the nonvisual widget is observed between two real painted siblings"
            );
            let bounds = runtime.bounds_snapshot_for_test();
            let rect = |id| bounds.iter().find(|(key, _)| *key == id).unwrap().1;
            let (left, own, right) = (rect(children[0]), rect(children[1]), rect(children[2]));
            assert_eq!(right.origin.x, left.origin.x + left.size.width);
            assert_eq!((own.size.width, own.size.height), (0.0, 0.0));
            let own_id = children[1];
            drop(arena);
            assert!(
                with.ax_hits()
                    .into_iter()
                    .any(|hit| hit.widget_id() == Some(own_id)),
                "a nonvisual widget's accessibility node is the whole widget: it must be published"
            );
            Some(StaticEvidence {
                contract,
                invariant_pixels: frame.len() / 4,
                geometry_frames: 2,
            })
        }
        Contract::CallerPaint => {
            let a = frame_for_contract(build, roster::brand_a());
            let b = frame_for_contract(build, roster::brand_b());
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
            Some(StaticEvidence {
                contract,
                invariant_pixels: observed.len(),
                geometry_frames: 2,
            })
        }
        Contract::ExplicitTheme => {
            openapp_text::install_default_text_model_registry_factory();
            let a = frame_for_contract(build, roster::brand_a());
            let b = frame_for_contract(build, roster::brand_b());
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
            Some(StaticEvidence {
                contract,
                invariant_pixels: positions.len(),
                geometry_frames: 2,
            })
        }
        Contract::StructuralSpace => {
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
            Some(StaticEvidence {
                contract,
                invariant_pixels: 0,
                geometry_frames: 2,
            })
        }
        _ => None,
    }
}

#[cfg(not(feature = "__test-support"))]
pub(crate) fn observe_static(
    _: fn() -> Box<dyn openapp_widget::Widget>,
    contract: Contract,
) -> Option<StaticEvidence> {
    assert!(
        !matches!(
            contract,
            Contract::CallerPaint
                | Contract::ExplicitTheme
                | Contract::StructuralSpace
                | Contract::Nonvisual
        ),
        "{contract:?}: the static contract requires committed-node __test-support observations"
    );
    None
}

/// Preserve the original empty variant as a real mounted/no-paint observation.
/// Its populated companion is tested by the ordinary suite oracle separately.
#[cfg(feature = "__test-support")]
pub(crate) fn observe_empty(build: fn() -> Box<dyn openapp_widget::Widget>, type_segment: &str) {
    for theme in [
        crate::style_support::roster::brand_a(),
        crate::style_support::roster::brand_b(),
    ] {
        let app =
            WidgetApp::new(move || WidgetApp::root(build())).theme(Signal::new(theme.clone()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = openapp_geo::Size {
                width: 320.0,
                height: 160.0,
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
        let nodes = mounted_matches(&h, type_segment).expect("empty fixture identity observation");
        assert_eq!(
            nodes.len(),
            1,
            "{type_segment}: an empty widget must still really be mounted"
        );
        let frame = h.framebuffer_rgba();
        assert!(
            !frame.is_empty(),
            "{type_segment}: empty window is not an observation"
        );
        assert!(frame.chunks_exact(4).all(|pixel| pixel[..3] == [theme.background.r(), theme.background.g(), theme.background.b()]),
            "{type_segment}: original empty structure must contribute no ink under either live brand");
    }
}
#[cfg(not(feature = "__test-support"))]
pub(crate) fn observe_empty(_: fn() -> Box<dyn openapp_widget::Widget>, type_segment: &str) {
    panic!("{type_segment}: empty structure requires actual committed-node observation");
}

/// Install the real scoped presenter and settle hover before the dwell timer.
/// A paired pixel fixture captures its visible underlay after this phase.
pub(crate) fn begin_tooltip_hover(h: &mut HeadlessHarness<WidgetApp>) -> Result<(), String> {
    let window = h.app().primary_window();
    let origins = mounted_matches(h, "Button")?;
    if origins.len() != 1 {
        return Err(format!(
            "tooltip requires one actual scoped origin: {origins:?}"
        ));
    }
    h.app_mut().install_detached(
        window,
        openapp_widget::OverlayOrigin::Node(origins[0].0),
        openapp_widgets::TooltipOverlay::new,
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let target = mounted_rect(h, "Button")?;
    let pos = Point::new(
        target.origin.x + target.size.width * 0.5,
        target.origin.y + target.size.height * 0.5,
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    Ok(())
}
/// Advance the actual tooltip dwell clock and observe the resulting live body.
pub(crate) fn finish_tooltip_dwell(
    h: &mut HeadlessHarness<WidgetApp>,
    observed: &str,
) -> Result<Rect, String> {
    for _ in 0..6 {
        h.advance(std::time::Duration::from_millis(250));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let bubble = h
        .find(openapp_platform::query::Query::label("w408 live tooltip"))
        .unique_ax()
        .ok_or("tooltip dwell did not publish nonempty artwork/text")?;
    let rect = bubble
        .bounds
        .ok_or("tooltip content has no actual committed bounds")?;
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return Err("tooltip content geometry is empty".into());
    }
    // The detached presenter owner is real, but its full-window extent
    // is not the bubble's painted content geometry.
    let presenters = mounted_matches(h, observed)?;
    if presenters.len() != 1 {
        return Err(format!(
            "expected one live tooltip presenter, got {presenters:?}"
        ));
    }
    Ok(rect)
}
