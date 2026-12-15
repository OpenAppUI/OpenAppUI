//! The real-pipeline harness of the style pixel lanes — mount a widget in a
//! definite frame over one fixed backdrop, drive input, take frames, and open
//! every overlay the sweeps audit. Moved out of
//! `conf_2::conf_style_state_overlay_pixel_sweep` (w3-00) so `conf_2` and
//! `conf_3` share ONE copy; the "how each overlay opens" notes stay on that
//! sweep's module docs.

use std::time::Duration;

use openapp_geo::{Alignment, Point, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::event::{Key, Modifiers, MouseButton, UiEvent};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{button, column, container, row, spacer_of, text_area};

use super::roster::{roster, Overlay, FRAME, INSET};

pub(crate) const WIN: Size = Size {
    width: 640.0,
    height: 520.0,
};

/// The one backdrop painted behind every widget under BOTH brands.
const BACKDROP: Color = Color::rgb(0x7E, 0x7E, 0x7E);

/// Outside the frame, inside the window — where the pointer is parked.
pub(crate) const PARK: Point = Point::new(620.0, 505.0);

/// A state's ring / scrim may overflow the bounds by a few pixels.
pub(crate) const HALO: f32 = 6.0;

// ─────────────────────────────────────────────────────────────────────────────
// MOUNT + INPUT
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) fn mount(theme: &Theme, build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    mount_with(theme, build, |app| app)
}

/// `mount`, with a hook to install app-level overlays (`with_overlay`) — the
/// tooltip bubble and the toast queue only exist on an app that installs them.
pub(crate) fn mount_with(
    theme: &Theme,
    build: fn() -> Box<dyn Widget>,
    customize: fn(WidgetApp) -> WidgetApp,
) -> HeadlessHarness<WidgetApp> {
    let theme = theme.clone();
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(INSET))
                .child(
                    row().child(spacer_of(INSET)).child(
                        // `Container` is the chrome primitive — it paints the
                        // fixed backdrop; the inner column gives the widget
                        // the same top-left start the mock lane uses.
                        container()
                            .width(FRAME.width)
                            .height(FRAME.height)
                            .background(Paint::Solid(BACKDROP))
                            .align(Alignment::TopLeft)
                            .body(
                                column()
                                    .width(FRAME.width)
                                    .height(FRAME.height)
                                    .child(build()),
                            ),
                    ),
                )
                .child(spacer_of(48.0)),
        )
    })
    .with_find_bar(openapp_widgets::find_bar_surface)
    .theme(Signal::new(theme));
    let mut h = HeadlessHarness::new(customize(app), WIN);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

pub(crate) fn short(type_name: &str) -> &str {
    // Strip generics FIRST: `a::B<c::D>` must yield `B`, not `D>`.
    let head = type_name.split('<').next().unwrap_or(type_name);
    head.rsplit("::").next().unwrap_or(head)
}

/// The widget's laid-out bounds, found by type name in the hit chain under a
/// few probe points inside the frame.
pub(crate) fn locate(h: &HeadlessHarness<WidgetApp>, case_type: &str) -> Option<Rect> {
    let probes = [
        (4.0, 4.0),
        (12.0, 12.0),
        (FRAME.width / 2.0, FRAME.height / 2.0),
        (FRAME.width / 2.0, 12.0),
        (12.0, FRAME.height / 2.0),
    ];
    for (dx, dy) in probes {
        let p = Point::new(INSET + dx, INSET + dy);
        if let Some(e) = h
            .hit_chain(p)
            .into_iter()
            .find(|e| short(e.type_name) == case_type)
        {
            return Some(e.bounds);
        }
    }
    None
}

pub(crate) fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// FRAMES
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) struct Shot {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Shot {
    pub(crate) fn take(h: &mut HeadlessHarness<WidgetApp>) -> Self {
        let (w, hgt) = h.physical_size();
        Self {
            w,
            h: hgt,
            rgba: h.framebuffer_rgba(),
        }
    }

    pub(crate) fn px(&self, x: u32, y: u32) -> [u8; 3] {
        let o = (y as usize * self.w as usize + x as usize) * 4;
        [self.rgba[o], self.rgba[o + 1], self.rgba[o + 2]]
    }
}

/// Pixel coordinates inside `r` (grown by `halo`), or the whole frame for
/// `None`, minus `hole` (grown by `halo`).
pub(crate) fn region(
    shot: &Shot,
    r: Option<Rect>,
    hole: Option<Rect>,
    halo: f32,
) -> Vec<(u32, u32)> {
    let clampx = |v: f32| v.max(0.0).min(shot.w as f32) as u32;
    let clampy = |v: f32| v.max(0.0).min(shot.h as f32) as u32;
    let (x0, y0, x1, y1) = match r {
        Some(r) => (
            clampx(r.origin.x - halo),
            clampy(r.origin.y - halo),
            clampx(r.origin.x + r.size.width + halo),
            clampy(r.origin.y + r.size.height + halo),
        ),
        None => (0, 0, shot.w, shot.h),
    };
    let in_hole = |x: u32, y: u32| match hole {
        Some(hl) => {
            (x as f32) >= hl.origin.x - halo
                && (x as f32) < hl.origin.x + hl.size.width + halo
                && (y as f32) >= hl.origin.y - halo
                && (y as f32) < hl.origin.y + hl.size.height + halo
        }
        None => false,
    };
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            if !in_hole(x, y) {
                out.push((x, y));
            }
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// OPEN OVERLAYS
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) struct OverlayCase {
    pub(crate) name: &'static str,
    pub(crate) type_name: &'static str,
    /// The ordinary presenter installed by this case, distinct from its trigger.
    /// The pixel lane requires this typed declaration in the live mounted tree.
    pub(crate) presenter_type: Option<fn() -> &'static str>,
    pub(crate) build: fn() -> Box<dyn Widget>,
    /// App-level setup the overlay needs (`with_detached(..)`), identity otherwise.
    pub(crate) customize: fn(WidgetApp) -> WidgetApp,
    pub(crate) open: fn(&mut HeadlessHarness<WidgetApp>, Rect),
    pub(crate) invariant_images: &'static [usize],
    pub(crate) invariant_marks: usize,
    pub(crate) content_caret: bool,
    pub(crate) mounted_popup: bool,
    pub(crate) announcement: Option<&'static str>,
}

pub(crate) fn open_click(h: &mut HeadlessHarness<WidgetApp>, r: Rect) {
    let c = center(r);
    {
        let __w606_receiver = &mut *(h);
        let __w606_position = c;
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = c;
        let __w606_button = MouseButton::Left;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = c;
        let __w606_button = MouseButton::Left;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn open_right_click(h: &mut HeadlessHarness<WidgetApp>, r: Rect) {
    let c = center(r);
    {
        let __w606_receiver = &mut *(h);
        let __w606_position = c;
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = c;
        let __w606_button = MouseButton::Right;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = c;
        let __w606_button = MouseButton::Right;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The tooltip dwell starts at `openapp_platform::clock::now()` when the
/// pointer settles on a target, and the bubble shows once the overlay is
/// ticked past the delay — so the dwell is driven on the harness clock
/// (`advance`), never by bare ticks (which advance no time). The app must have
/// a `TooltipOverlay` installed or `.tooltip(..)` has nowhere to render.
fn open_hover_dwell(h: &mut HeadlessHarness<WidgetApp>, r: Rect) {
    {
        let __w606_receiver = &mut *(h);
        let __w606_position = PARK;
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    {
        let __w606_receiver = &mut *(h);
        let __w606_position = center(r);
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    for _ in 0..6 {
        let _ = h.advance(Duration::from_millis(250));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The find bar is surfaced by the window's `FindBarController` (the Cmd+F
/// menu command's target), drained on the next focus event.
fn open_find_bar(h: &mut HeadlessHarness<WidgetApp>, r: Rect) {
    open_click(h, r);
    let handle = openapp_platform::window::empty_window_handle_for_test_support(
        openapp_platform::WindowId::MAIN,
    );
    handle.find_bar().show();
    let _ = h.dispatch_event(&UiEvent::FocusGained);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if !find_bar_is_up(h) {
        let _ = h.chord(Modifiers::CMD, Key::Character("f".to_string()));
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
}

/// Whether the MAIN runtime reports a surfaced find bar. The Cmd+F chord is
/// only a fallback: on an already-surfaced bar it would toggle it shut.
fn find_bar_is_up(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    h.app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .map(|rt| rt.find_bar_content_bounds_for_test().is_some())
        .unwrap_or(false)
}

/// A SplitButton's menu half is its inner disclosure `MenuButton` child: find
/// it by scanning the hit chain along the mid-line from the trailing edge.
fn open_click_trailing(h: &mut HeadlessHarness<WidgetApp>, r: Rect) {
    let y = r.origin.y + r.size.height / 2.0;
    let mut x = r.origin.x + r.size.width - 2.0;
    let mut target = None;
    while x > r.origin.x {
        let p = Point::new(x, y);
        if let Some(e) = h
            .hit_chain(p)
            .into_iter()
            .find(|e| short(e.type_name) == "MenuButton")
        {
            target = Some(center(e.bounds));
            break;
        }
        x -= 3.0;
    }
    let p = target.unwrap_or(Point::new(r.origin.x + r.size.width - 8.0, y));
    {
        let __w606_receiver = &mut *(h);
        let __w606_position = p;
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = p;
        let __w606_button = MouseButton::Left;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = p;
        let __w606_button = MouseButton::Left;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// A FontPicker opens from its published ComboBox node (the landed
/// `behav_g118_font_picker_families` idiom).
fn open_font_picker(h: &mut HeadlessHarness<WidgetApp>, r: Rect) {
    match h
        .find(openapp_platform::query::Query::role(
            openapp_a11y::AxRole::ComboBox,
            None,
        ))
        .unique_ax()
    {
        Some(cb) => {
            h.click_hit(&cb);
        }
        None => open_click(h, r),
    }
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The toast was pushed onto the installed queue before the mount; let its
/// slide-in run.
fn open_toast(h: &mut HeadlessHarness<WidgetApp>, _r: Rect) {
    for _ in 0..4 {
        let _ = h.advance(Duration::from_millis(200));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
}

pub(crate) fn overlay_cases() -> Vec<OverlayCase> {
    let mut v: Vec<OverlayCase> = roster()
        .into_iter()
        .filter_map(|c| {
            let open: fn(&mut HeadlessHarness<WidgetApp>, Rect) = match c.overlay? {
                Overlay::Click if c.name == "SplitButton" => open_click_trailing,
                Overlay::Click if c.name == "FontPicker" => open_font_picker,
                Overlay::Click => open_click,
                Overlay::RightClick => open_right_click,
                Overlay::HoverDwell => open_hover_dwell,
            };
            Some(OverlayCase {
                name: c.name,
                type_name: c.type_name,
                presenter_type: None,
                build: c.build,
                customize: |app| app,
                open,
                invariant_images: c.overlay_invariant_images,
                invariant_marks: c.overlay_invariant_marks,
                content_caret: c.overlay_content_caret,
                mounted_popup: true,
                announcement: None,
            })
        })
        .collect();
    v.push(OverlayCase {
        name: "Tooltip (Button::tooltip)",
        type_name: "Button",
        presenter_type: Some(std::any::type_name::<openapp_widgets::TooltipOverlay>),
        build: || Box::new(button("Tip").tooltip("a tooltip")),
        customize: |app| {
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                openapp_widgets::TooltipOverlay::new,
            )
        },
        open: open_hover_dwell,
        mounted_popup: false,
        announcement: Some("a tooltip"),
        invariant_images: &[],
        invariant_marks: 0,
        content_caret: false,
    });
    v.push(OverlayCase {
        name: "FindBar (Cmd+F over a TextArea)",
        type_name: "TextArea",
        presenter_type: None,
        build: || {
            Box::new(
                text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "find me in here".to_string(),
                )))
                .build(),
            )
        },
        customize: |app| app,
        open: open_find_bar,
        mounted_popup: true,
        announcement: None,
        invariant_images: &[0],
        invariant_marks: 0,
        content_caret: true,
    });
    v.push(OverlayCase {
        name: "Toast (toast(..))",
        type_name: "Button",
        presenter_type: Some(std::any::type_name::<openapp_widgets::ToastQueue>),
        build: || Box::new(button("host")),
        customize: |app| {
            let queue = openapp_widgets::ToastQueue::new();
            queue.push(openapp_widgets::Toast::info("style sweep toast"));
            {
                let detached_app = app;
                let receiving_window = detached_app.primary_window();
                detached_app.with_detached(
                    receiving_window,
                    openapp_widget::OverlayOrigin::Window,
                    move || queue,
                )
            }
        },
        open: open_toast,
        mounted_popup: false,
        announcement: Some("style sweep toast"),
        invariant_images: &[],
        invariant_marks: 0,
        content_caret: false,
    });
    v
}
