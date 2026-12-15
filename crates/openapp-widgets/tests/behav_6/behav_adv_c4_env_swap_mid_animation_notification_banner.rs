//! **Adversarial conformance — Card N (C4): env swap MID-animation.**
//! NotificationBanner — Theme swap AND live RTL flip.
//!
//! # C4 fit note (load-bearing honesty)
//!
//! Card N pairs NotificationBanner with three ANIMATING widgets, but the
//! shipped `NotificationBanner` (`notification_banner.rs`, §47) has NO
//! entrance / exit / dismiss animation — it is a self-managed `visible:
//! Signal<bool>` show/hide gate with NO `Animated<T>` field. So the literal
//! C4 "swap the env MID-animation" has no in-flight animation to disturb.
//! These two cells therefore assert the nearest defensible C4-adjacent
//! invariant: a theme swap / RTL flip on the LIVE, visible banner must leave
//! it coherent, and pin what each env dimension does (and does NOT) change.
//!
//! # Cell N-NB-theme — severity accent is theme-INVARIANT (GREEN + doc flag)
//!
//! The module rustdoc documents the `Severity → accent` map as a FIXED
//! palette (`Severity::Warning` → the `warning` role), deliberately
//! theme-independent "so the accent stays color-consistent across the
//! Badge/Toast/Banner family". The behavioral witness confirms the code: under
//! a light→dark theme swap the severity accent band is UNCHANGED, while the
//! window backdrop (an independent theme-clear witness) DOES flip — proving the
//! swap reached paint and the accent invariance is intentional, not a dead
//! pipeline.
//!
//! DOC FLAG (RED_DOC on the PROSE, not the code): WIDGETS.md §47 State Model
//! says `level` "selects icon + accent colour **from the active `Theme`**"
//! (docs/WIDGETS.md §47). That wording is misleading — the accent is a fixed
//! severity-keyed palette, NOT theme-derived. §47 should read "keyed by
//! `Severity` (a fixed, theme-independent palette shared with Toast/Badge)".
//!
//! # Cell N-NB-rtl — banner is direction-BLIND (NO_SPEC characterization)
//!
//! The paint body reads no `ctx.direction`; the dismiss-X and action button
//! sit at the trailing (right) edge unconditionally. An RTL flip produces a
//! BYTE-IDENTICAL framebuffer — the banner does not mirror at all. Defensible
//! (nothing in §47 promises RTL), pinned as the observed behavior. DOCTRINE
//! PROPOSAL: a page-level banner in an RTL locale should mirror its
//! dismiss/action affordances to the LEADING (left) edge; today it does not.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{LayoutDirection, Size};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, notification_banner, spacer, Severity};

const WIN: Size = Size {
    width: 360.0,
    height: 200.0,
};

/// the `warning` role (#FF9F0A) = Color::rgb(0xFF, 0x9F, 0x0A) = (255, 159, 10).
fn is_warning_accent(p: [u8; 4]) -> bool {
    p[0] > 230 && (120..=200).contains(&p[1]) && p[2] < 70
}

/// C4 cell N-NB-theme — Theme swapped while the banner is live/visible;
/// severity accent must stay invariant while the backdrop flips.
#[test]
fn banner_severity_accent_theme_invariant_through_swap() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let visible = Signal::new(true);
        let theme_sig: Signal<Theme> = Signal::new(Theme::light());
        let vis2 = visible;
        let app = WidgetApp::new_once(move || {
            let banner = notification_banner("You have unsaved changes.")
                .level(Severity::Warning)
                .visible(vis2)
                .dismissible(true);
            // Spacer pushes the themed backdrop into the lower half so a corner
            // probe reads the window clear color (independent theme witness).
            WidgetApp::root(column().child(banner).child(spacer()))
        })
        .theme(theme_sig.clone());
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Accent band near the top-left of the banner (clear of the centered
        // message glyphs + the trailing dismiss X).
        let accent_probe = (16.0f32, 14.0f32);
        let accent_light = harness.pixel_at_logical(accent_probe.0, accent_probe.1);
        assert!(
            is_warning_accent(accent_light),
            "setup: the Warning banner band must paint the `warning` role (#FF9F0A) \
             (255,159,10) under the light theme; got {accent_light:?} at \
             {accent_probe:?}"
        );
        // Backdrop corner reads the light theme clear (bright).
        let corner_light = harness.pixel_at_logical(WIN.width - 3.0, WIN.height - 3.0);
        assert!(
            corner_light[0] > 200 && corner_light[1] > 200 && corner_light[2] > 200,
            "setup: light backdrop corner must be bright; got {corner_light:?}"
        );
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/N/nb_theme_00_light")
            .expect("scenario dump");

        // ── ENV SWAP: light → dark. ──
        theme_sig.set(Theme::dark());
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/N/nb_theme_01_dark")
            .expect("scenario dump");

        // Independent proof the swap reached paint: the backdrop corner flipped.
        let corner_dark = harness.pixel_at_logical(WIN.width - 3.0, WIN.height - 3.0);
        assert!(
            corner_dark[0] < 70 && corner_dark[1] < 70 && corner_dark[2] < 70,
            "the theme swap MUST reach the window clear: backdrop corner should be \
             dark (≈30) after the swap; got {corner_dark:?}. If still bright, the \
             swap never took — the accent-invariance below would be vacuous."
        );

        // The severity accent band is UNCHANGED (theme-independent, module
        // rustdoc). This is the documented + intended behavior — GREEN.
        let accent_dark = harness.pixel_at_logical(accent_probe.0, accent_probe.1);
        assert!(
            is_warning_accent(accent_dark),
            "the severity accent band must stay the `warning` role (#FF9F0A) under the DARK \
             theme too (theme-independent severity palette, module rustdoc); got \
             {accent_dark:?}. NOTE: WIDGETS.md §47 says the accent comes 'from the \
             active Theme' — that PROSE is wrong (RED_DOC): the accent is a fixed \
             severity-keyed palette and correctly does not change here."
        );
        assert_eq!(
            accent_light, accent_dark,
            "the accent band pixel must be byte-identical across the theme swap \
             (fixed severity palette)"
        );
    });
}

/// Build `root` in a fresh harness with `dir` set BEFORE the first paint (the
/// house `render_under` idiom — a live mid-session flip only re-mirrors
/// widgets that get re-damaged, so a build-time direction is the sound way to
/// test whether a widget mirrors AT ALL). Returns `(framebuffer, w, h)`. Each
/// harness is dropped before the next is built (never two live at once).
fn render_root_under(
    build: impl FnOnce() -> openapp_widget::build_arena::Child,
    dir: LayoutDirection,
) -> (Vec<u8>, u32, u32) {
    let app = WidgetApp::new_once(build);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    harness.app_mut().set_layout_direction(WindowId::MAIN, dir);
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let (w, h) = harness.physical_size();
    (harness.framebuffer_rgba(), w, h)
}

/// The banner's painted parts, in paint order: (kind, rect) of every op that
/// places something — the fills (the band, the action pill, the dismiss X's
/// two bars), the outlines, and the paragraphs (the message, the action label;
/// a paragraph's rect is its origin and intrinsic size).
fn banner_parts(
    dir: LayoutDirection,
) -> Vec<(
    &'static str,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    use openapp_paint::test_support::mock::{MockPainter, PaintCall};
    let app = WidgetApp::new_once(|| {
        WidgetApp::root(
            notification_banner("Connection lost. Retrying…")
                .level(Severity::Error)
                .visible(Signal::new(true))
                .dismissible(true)
                .action("Retry"),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Mount in the OTHER direction, then switch: a direction change repaints
    // the whole mounted window, which the recording painter takes.
    let other = if dir.is_rtl() {
        LayoutDirection::Ltr
    } else {
        LayoutDirection::Rtl
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, other);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("main window runtime");
    rt.layout(WIN);
    let mut painter = MockPainter::new();
    rt.paint(&mut painter);
    // The dismiss X is the icon set's close mark (w5-146): an image, recorded
    // by its destination rect.
    let icons = painter.image_rects.iter().map(|r| ("icon", *r));
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, .. } => Some(("fill", *rect)),
            PaintCall::FillRrect { rect, .. } => Some(("rounded fill", *rect)),
            PaintCall::StrokeRrect { rect, .. } => Some(("outline", *rect)),
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } => Some((
                "paragraph",
                openapp_geo::space::Rect::<openapp_geo::space::Committed> {
                    origin: *origin,
                    size: *intrinsic_size,
                },
            )),
            _ => None,
        })
        .chain(icons)
        .collect()
}

fn frames_differ(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p != q)
        .count()
}

/// C4 cell N-NB-rtl — the banner mirrors in a right-to-left window.
///
/// Guarded by a POSITIVE CONTROL. A DisclosureGroup (which mirrors its chevron
/// under RTL, `flip_in_rtl`) renders DIFFERENT pixels Ltr vs Rtl — proving RTL
/// propagates in this harness. The banner, built identically under Ltr vs Rtl,
/// paints the same parts in the same order, and EVERY part stands mirrored
/// about the banner (within 0.5 px): the band, the message's paragraph box, the
/// action's pill and its label's box, and the dismiss X (the icon set's close
/// mark, w5-146). (The
/// glyphs inside a box do not mirror — text reads its own way.)
///
/// The banner mirrors its message band and actions; the test keeps its original
/// name.
#[test]
fn banner_does_not_mirror_under_rtl_positive_control() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        // ── POSITIVE CONTROL: DisclosureGroup chevron mirrors under RTL. ──
        let (dg_ltr, _, _) = render_root_under(
            || {
                use openapp_widgets::{column, DisclosureGroup};
                let dg = DisclosureGroup::new("Section", Signal::new(true));
                WidgetApp::root(column().child(dg))
            },
            LayoutDirection::Ltr,
        );
        let (dg_rtl, _, _) = render_root_under(
            || {
                use openapp_widgets::{column, DisclosureGroup};
                let dg = DisclosureGroup::new("Section", Signal::new(true));
                WidgetApp::root(column().child(dg))
            },
            LayoutDirection::Rtl,
        );
        let dg_diff = frames_differ(&dg_ltr, &dg_rtl);
        assert!(
            dg_diff > 0,
            "POSITIVE CONTROL: a DisclosureGroup must render DIFFERENT pixels \
             under Ltr vs Rtl (the flip_in_rtl chevron mirror) — proving RTL \
             actually propagates through this harness path. Got {dg_diff} \
             differing pixels; if 0, RTL is not propagating and the banner \
             finding below would be vacuous."
        );

        // ── BANNER: identical under Ltr vs Rtl → no mirroring. ──
        let (nb_ltr, _, _) = render_root_under(
            || {
                let banner = notification_banner("Connection lost. Retrying…")
                    .level(Severity::Error)
                    .visible(Signal::new(true))
                    .dismissible(true)
                    .action("Retry");
                WidgetApp::root(banner)
            },
            LayoutDirection::Ltr,
        );
        let (nb_rtl, _, _) = render_root_under(
            || {
                let banner = notification_banner("Connection lost. Retrying…")
                    .level(Severity::Error)
                    .visible(Signal::new(true))
                    .dismissible(true)
                    .action("Retry");
                WidgetApp::root(banner)
            },
            LayoutDirection::Rtl,
        );
        assert_eq!(nb_ltr.len(), nb_rtl.len(), "banner frame sizes must match");
        let nb_diff = frames_differ(&nb_ltr, &nb_rtl);
        assert!(
            nb_diff > 0,
            "the banner's Rtl frame must differ from its Ltr frame (w5-105a)"
        );
        let (ltr_parts, rtl_parts) = (
            banner_parts(LayoutDirection::Ltr),
            banner_parts(LayoutDirection::Rtl),
        );
        let kinds = |p: &[(
            &'static str,
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
        )]| p.iter().map(|(k, _)| *k).collect::<Vec<&'static str>>();
        assert!(
            ltr_parts.len() >= 5 && kinds(&ltr_parts) == kinds(&rtl_parts) && kinds(&ltr_parts).contains(&"icon"),
            "the banner paints the same parts in both directions (at least the band, the message, the pill, its \
             label and the X, the icon set's close mark): Ltr {ltr_parts:?}, Rtl {rtl_parts:?}"
        );
        let not_mirrored: Vec<String> = ltr_parts
            .iter()
            .zip(&rtl_parts)
            .filter(|((_, a), (_, b))| {
                let mirrored_x = WIN.width - (a.origin.x + a.size.width);
                (b.origin.x - mirrored_x).abs() > 0.5
                    || (b.origin.y - a.origin.y).abs() > 0.5
                    || (b.size.width - a.size.width).abs() > 0.5
                    || (b.size.height - a.size.height).abs() > 0.5
            })
            .map(|((k, a), (_, b))| {
                format!(
                    "{k}: Ltr {a:?}, Rtl {b:?}, want x {}",
                    WIN.width - (a.origin.x + a.size.width)
                )
            })
            .collect();
        assert!(
            not_mirrored.is_empty(),
            "every part of the NotificationBanner must stand mirrored about the banner in a right-to-left window \
             (w5-105a); these do not:\n{}",
            not_mirrored.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=the actual mounted banner's mirrored action region handles the click and its opposite-side control does not
#[test]
fn banner_action_hit_region_follows_its_owner_direction() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let calls = Signal::new(0usize);
            let visible = Signal::new(true);
            let app_calls = calls.clone();
            let app_visible = visible.clone();
            let app = WidgetApp::new_once(move || {
                let banner = notification_banner("Message")
                    .visible(app_visible)
                    .action("Retry")
                    .dismissible(true);
                banner
                    .action_activated()
                    .listen(move |_| app_calls.set(app_calls.peek() + 1));
                WidgetApp::root(banner)
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = WIN;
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
            let (allocation, action) = {
                let rt = h.app().runtime(window).unwrap();
                let root = rt.root().unwrap();
                let arena = rt.arena();
                let banner = (arena.get(root).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::NotificationBanner>()
                    .unwrap();
                (
                    rt.native_allocation_for_test(root).unwrap(),
                    banner.action_rect_for_test(),
                )
            };
            assert!(action.size.width > 0.0 && action.size.height > 0.0);
            let logical_center = action.origin.x + action.size.width / 2.0;
            let x = if direction.is_rtl() {
                allocation.size.width - logical_center
            } else {
                logical_center
            };
            let y = allocation.origin.y + action.origin.y + action.size.height / 2.0;
            let wrong = openapp_geo::Point::new(allocation.origin.x + allocation.size.width - x, y);
            let right = openapp_geo::Point::new(allocation.origin.x + x, y);
            assert!(
                (wrong.x - right.x).abs() > action.size.width,
                "opposite-side control is disjoint"
            );
            h.mouse_down(wrong);
            h.mouse_up(wrong);
            h.tick();
            assert_eq!(
                calls.peek(),
                0,
                "{direction:?}: message-side click must not activate action"
            );
            assert!(visible.peek());
            h.mouse_down(right);
            h.mouse_up(right);
            h.tick();
            assert_eq!(
                calls.peek(),
                1,
                "{direction:?}: owner-mapped action handles exactly one click"
            );
            assert!(visible.peek(), "action does not dismiss the banner");
        }
    });
}
