//! **P4.9.9 T6–T12 (tc-pixel-8) — through-runtime dark pins for the 7
//! unpinned widgets, via the T0 `HeadlessHarness` paint probe (D7).**
//!
//! # Why these pins exist
//!
//! The 13 `seam_p4_22_pseudo_state_mechanism_witness` cells (and the
//! `v22_p4_22_*` family) all paint via the `PaintCtx::new(...)` shortcut and
//! hand-build the dark theme as `Paint::Solid(Theme::dark().background)` — so
//! `0` of them drive the runtime paint walk and a cascade-flush regression
//! between `Runtime::paint` and the paint body is invisible (tc-pixel-8). The
//! FindBar / MenuBar / Scrollbar `seam_p4_2_0c_*` probes are the exemplary
//! through-runtime chrome pins; these 7 widgets — combobox / tree / toast /
//! badge / chip / breadcrumb / disclosure — had no through-runtime dark pin.
//!
//! Each pin mounts its widget through the [`RuntimeProbe`] (T0) under a forced
//! dark host, drives the dark-cascade branch each widget takes through
//! `is_dark_cascade` on the **runtime-painted** framebuffer, and asserts the
//! dark-branch pixel direction. The probe drives the real runtime theme
//! cascade flush the `PaintCtx::new` shortcut bypasses.
//!
//! # The dark-branch each widget takes through `is_dark_cascade`
//!
//! * combobox / disclosure / breadcrumb / chip / tree — under HOVER paint the
//!   `chrome_overlay(psr, is_dark)` wash: **white** (toward-white) in dark vs
//!   **black** (toward-black) in light. The sampled overlay pixel is LIGHTER
//!   than the dark backdrop under a dark host, and the SAME widget under a
//!   light host paints a DARKER overlay — the direction FLIPS with the
//!   cascade. A constant `is_dark_cascade` (the AP#18 mutation) makes both
//!   themes paint the same overlay direction → the flip assertion fires RED.
//! * badge — the default pill fills the host theme's `error` role
//!   (`resolved_fill_and_ink`; the host-derived badge fill under `on_error`
//!   ink). The pin contrasts the stock dark host with a BRANDED dark host; the
//!   opaque pill carries no composite rounding, so the per-channel match is
//!   cleanly catchable.
//! * toast — the Error-kind pill fills the host theme's `error` role; the pin
//!   (its own binary) samples the settled pill through the production overlay
//!   pass (`WidgetApp::with_overlay`).
//!
//! # AP#15 sequencing
//!
//! GREEN-on-landing (the dark branch is present). Load-bearing via AP#18.
//!
//! # AP#18 revert/mutation (load-bearing)
//!
//! For the overlay widgets the test ITSELF is the AP#18 proof: it renders the
//! widget under BOTH themes and asserts the overlay direction FLIPS — forcing
//! `is_dark_cascade(ctx.theme)` to a `false` literal (the
//! replace-with-`false`-literal mutation the card names) makes the dark host
//! paint the LIGHT (black-ward) overlay, collapsing the flip → RED. Because
//! the probe drives the runtime flush, a regression that only manifests
//! through the runtime is caught here and nowhere else. For badge / toast the
//! AP#18 mutation flips the pill fill from the dark red to the light red,
//! which the per-channel pin catches; the two-theme cross-check makes the
//! mutation observable as "both themes paint the same red".

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
#[allow(unused_imports)]
use openapp_widgets_testkit::runtime_probe;

use openapp_geo::Size;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widgets::{Badge, Breadcrumb, Chip, Combobox, DisclosureGroup, Tree};
use runtime_probe::{sample_luminance, within, RuntimeProbe};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// Predicate for an opaque, chromatically red pill fill. The host-derived
/// badge fill can have R below 200 (Windows stock is #BF0010): an absolute
/// R-floor would reject the interior and select its brighter antialiased edge.
/// Channel separation keeps neutral chrome, white/black glyphs and the
/// near-black backdrop out; the mode picks the uniform interior. Used by
/// the badge scan (its pill position is layout-dependent). (The toast scan has
/// its OWN copy in `p4_9_9_tc_pixel_8_through_runtime_dark_toast.rs`.)
fn is_saturated_red(px: [u8; 4]) -> bool {
    let [r, g, b, a] = px;
    a > 200 && r.saturating_sub(g) > 100 && r.saturating_sub(b) > 100
}

/// Minimum luminance shift the HOVER overlay must produce against the same
/// widget's IDLE pixel for the direction to count. The chrome overlay is
/// `rgba(_, _, _, 24)` (≈9%) over the backdrop; a white wash lifts luminance
/// and a black wash lowers it by well above readback noise.
const OVERLAY_MIN_SHIFT: f32 = 0.01;

/// The same margin for a ROW host's hover, whose wash is the fainter row step
/// (`defaults::row_hover_alpha` of the stock dark theme, the owner's "R1
/// lighter" pick — half the hover token; was the constant
/// `stock_literals::ROW_HOVER_ALPHA`) rather than the stock hover token the
/// margin above was sized for: scaled by the ratio of the two alphas, DERIVED
/// from the tokens, never a second literal. The direction legs are unchanged.
fn row_overlay_min_shift() -> f32 {
    OVERLAY_MIN_SHIFT
        * f32::from(openapp_style::defaults::row_hover_alpha(
            &openapp_style::Theme::dark(),
        ))
        / f32::from(openapp_style::WashScale::baseline().hover)
}

/// Render a widget through the runtime walk both IDLE and HOVER'd under
/// `theme`, then locate the pixel the HOVER overlay MOVED MOST (its chrome
/// position is layout-dependent, so we find it by diff rather than guess) and
/// return `(idle_luminance, hover_luminance)` at that pixel. `build` produces
/// a fresh widget instance per render so arena state does not leak between the
/// two probes. `pointer` is a REAL pointer position for an item host (card
/// `w6-05a`: its hover is its row's, which a stamped node bit cannot reach);
/// `None` stamps the node's HOVER bit.
fn idle_then_hover_luminance<W, F>(
    theme: Theme,
    build: &F,
    pointer: Option<openapp_geo::Point>,
) -> (f32, f32)
where
    W: openapp_widget::Widget + 'static,
    F: Fn() -> W,
{
    let idle_fb = {
        let mut probe = RuntimeProbe::mount(build(), VIEWPORT, theme.clone());
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        probe.framebuffer_rgba()
    };
    let hover_fb = {
        let mut probe = RuntimeProbe::mount(build(), VIEWPORT, theme);
        match pointer {
            Some(pos) => {
                {
                    let __w606_frame_h = &mut (probe.harness_mut());
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_frame_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_frame_h.tick();
                    }
                };
                let _ = probe.harness_mut().mouse_move(pos);
            }
            None => {
                // Commit geometry, then spend the second frame on the actual
                // pointer transition.
                {
                    let __w606_frame_h = &mut (probe.harness_mut());
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_frame_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_frame_h.tick();
                    }
                };
                let root = probe.root_id();
                let h = probe.harness_mut();
                let window = h.window_id();
                let is_breadcrumb = h
                    .app()
                    .runtime(window)
                    .unwrap()
                    .arena()
                    .get(root)
                    .unwrap()
                    .type_name()
                    == "Breadcrumb";
                if is_breadcrumb {
                    let bounds = h.widget_bounds(root).unwrap();
                    h.mouse_move(openapp_geo::Point::new(
                        bounds.origin.x + 6.0,
                        bounds.origin.y + 10.0,
                    ));
                    h.tick();
                } else {
                    openapp_widgets_testkit::drive::hover(h, root);
                }
            }
        }
        if pointer.is_some() {
            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
        }
        probe.framebuffer_rgba()
    };
    let (idle_px, hover_px) = runtime_probe::max_diff_pixel(&idle_fb, &hover_fb).expect(
        "HOVER overlay produced ZERO framebuffer change through the runtime — \
         the widget's `chrome_overlay(psr, is_dark)` branch did not paint. The \
         pseudo-state HOVER bit was set on the runtime arena root before the \
         paint tick; if no pixel moved the paint body did not read it.",
    );
    (sample_luminance(idle_px), sample_luminance(hover_px))
}

/// Drive the shared HOVER-overlay-direction pin for a hover-overlay widget,
/// through the runtime. The `chrome_overlay` `is_dark` branch is isolated by
/// comparing HOVER vs IDLE WITHIN each theme (holding the underlying
/// surface/backdrop constant):
///
/// * under a DARK host the overlay is WHITE → HOVER pixel is **lighter** than
///   IDLE;
/// * under a LIGHT host the overlay is BLACK → HOVER pixel is **darker** than
///   IDLE.
///
/// The within-theme direction FLIPS sign across the two themes. A constant
/// `is_dark_cascade` (the AP#18 `replace-with-false-literal` mutation) makes
/// the dark host paint the BLACK overlay → its HOVER pixel becomes darker
/// than idle → the dark-host direction assertion fires RED. This is load-
/// bearing through the runtime cascade flush a `PaintCtx::new` shortcut
/// cannot exercise.
fn assert_overlay_direction_per_theme<W, F>(widget_name: &str, build: F)
where
    W: openapp_widget::Widget + 'static,
    F: Fn() -> W + Send + 'static,
{
    assert_overlay_direction_per_theme_by(widget_name, OVERLAY_MIN_SHIFT, None, build);
}

/// [`assert_overlay_direction_per_theme`] with an explicit luminance margin
/// (a row host's hover is the fainter row step: [`row_overlay_min_shift`]).
fn assert_overlay_direction_per_theme_by<W, F>(
    widget_name: &str,
    min_shift: f32,
    pointer: Option<openapp_geo::Point>,
    build: F,
) where
    W: openapp_widget::Widget + 'static,
    F: Fn() -> W + Send + 'static,
{
    common::on_main({
        let widget_name = widget_name.to_string();
        move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let (dark_idle, dark_hover) =
                    idle_then_hover_luminance(Theme::dark(), &build, pointer);
                let (light_idle, light_hover) =
                    idle_then_hover_luminance(Theme::light(), &build, pointer);

                assert!(
                    dark_hover > dark_idle + min_shift,
                    "[P4.9.9 tc-pixel-8] {widget_name}: under a forced DARK host the \
                     HOVER chrome overlay sampled through the RUNTIME walk MUST lift \
                     luminance vs idle (white-ward wash) — dark idle={dark_idle:.4} \
                     hover={dark_hover:.4} (need hover > idle + {min_shift}). \
                     `chrome_overlay(psr, is_dark=true)` returns rgba(255,255,255,24). \
                     AP#18: forcing `is_dark_cascade(ctx.theme)` to the `false` \
                     literal makes the dark host paint rgba(0,0,0,24) → HOVER pixel \
                     becomes DARKER than idle → this fires RED. A `PaintCtx::new` \
                     shortcut cannot catch the cascade-flush regression; this probe \
                     does."
                );
                assert!(
                    light_hover < light_idle - min_shift,
                    "[P4.9.9 tc-pixel-8] {widget_name}: under a forced LIGHT host the \
                     HOVER chrome overlay MUST lower luminance vs idle (black-ward \
                     wash) — light idle={light_idle:.4} hover={light_hover:.4} (need \
                     hover < idle - {min_shift}). `chrome_overlay(psr, \
                     is_dark=false)` returns rgba(0,0,0,24). This is the LIGHT half \
                     of the direction flip; a constant `is_dark_cascade` collapses \
                     it."
                );
                // The flip itself: the within-theme overlay direction has
                // OPPOSITE sign across themes. A constant discriminator makes
                // both signs equal → this fires.
                let dark_dir = (dark_hover - dark_idle).signum();
                let light_dir = (light_hover - light_idle).signum();
                assert!(
                    dark_dir > 0.0 && light_dir < 0.0,
                    "[P4.9.9 tc-pixel-8] {widget_name}: the HOVER overlay direction \
                     MUST flip sign across themes (lighter in dark, darker in light) \
                     — dark_dir={dark_dir} light_dir={light_dir}. Equal signs mean \
                     `is_dark_cascade` returned a constant through the runtime (the \
                     AP#18 mutation)."
                );
            });
        }
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L4; mechanism=card w3-33 — the Combobox trigger IS an editable text field (a text-family box, no pointer rungs), so a HOVER bit through the runtime paint walk changes NO pixel in either theme (the NumberField shape)
/// **T6 — combobox through-runtime: no hover overlay in either theme.** Card
/// `w3-33` retired the trigger's hover wash (the trigger is a text-family
/// field); the direction pin has nothing to point at, so it pins the absence.
#[test]
fn tc_pixel_8_through_runtime_dark_combobox() {
    common::on_main(|| {
        let build = || {
            let text: Signal<String> = Signal::new(String::new());
            let options: Signal<Vec<&'static str>> = Signal::new(vec!["alpha", "beta"]);
            Combobox::new(text).options(options)
        };
        for (name, theme) in [("dark", Theme::dark()), ("light", Theme::light())] {
            let idle = {
                let mut probe = RuntimeProbe::mount(build(), VIEWPORT, theme.clone());
                {
                    let __w606_frame_h = &mut (probe.harness_mut());
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_frame_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_frame_h.tick();
                    }
                };
                probe.framebuffer_rgba()
            };
            let hover = {
                let mut probe = RuntimeProbe::mount(build(), VIEWPORT, theme.clone());
                {
                    let __w606_frame_h = &mut (probe.harness_mut());
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_frame_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_frame_h.tick();
                    }
                };
                let root = probe.root_id();
                let h = probe.harness_mut();
                let window = h.window_id();
                let is_breadcrumb = h
                    .app()
                    .runtime(window)
                    .unwrap()
                    .arena()
                    .get(root)
                    .unwrap()
                    .type_name()
                    == "Breadcrumb";
                if is_breadcrumb {
                    let bounds = h.widget_bounds(root).unwrap();
                    h.mouse_move(openapp_geo::Point::new(
                        bounds.origin.x + 6.0,
                        bounds.origin.y + 10.0,
                    ));
                    h.tick();
                } else {
                    openapp_widgets_testkit::drive::hover(h, root);
                }
                probe.framebuffer_rgba()
            };
            assert!(
                runtime_probe::max_diff_pixel(&idle, &hover).is_none(),
                "Combobox ({name}): a HOVER bit moved pixels — the text family's box has \
                 no pointer rung"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L4; mechanism=Tree dark-cascade chrome_overlay branch sampled through the runtime paint walk (T0 probe); SEAM-WITNESS-REVERT-ENV=replace-is_dark_cascade-with-false-literal
/// **T7 — tree through-runtime dark pin.**
#[test]
fn tc_pixel_8_through_runtime_dark_tree() {
    #[derive(Default)]
    struct M {
        notifier: openapp_model::TreeNotifier,
        root: NodeV,
    }
    #[derive(Clone, Default)]
    struct NodeV;
    impl NodeV {
        fn is_expandable(&self) -> bool {
            false
        }
        fn label(&self) -> &str {
            "Root"
        }
    }

    impl std::fmt::Display for NodeV {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.label())
        }
    }
    impl openapp_model::TreeNavigation for M {
        type NodeId = u64;
        fn root_untracked(&self) -> u64 {
            0
        }
        fn child_slots_untracked(
            &self,
            _p: Self::NodeId,
        ) -> openapp_model::TreeChildren<Self::NodeId> {
            openapp_model::TreeChildren::dense(Vec::new())
        }
    }

    impl openapp_model::ModelPublisher for M {
        type Change = openapp_model::TreeChange;

        fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
            self.notifier.clone()
        }
    }

    impl openapp_model::TreeModel for M {
        type Item = NodeV;

        fn parent_untracked(&self, _id: u64) -> Option<u64> {
            openapp_widgets_testkit::tree_parent_by_search(self, _id)
        }

        fn item_untracked(&self, _id: u64) -> Option<NodeV> {
            let node: &NodeV = { &self.root };
            Some(node.clone())
        }

        fn is_expandable_untracked(&self, _id: u64) -> bool {
            let node: &NodeV = { &self.root };
            node.is_expandable()
        }
    }

    // styleable-adoption family 4 RE-POINT (not a weakening): a Tree row's
    // hover is the fainter row step (the owner's "R1 lighter" pick), so its
    // margin is the token-derived row margin; both direction legs and the
    // flip leg stand as they were.
    //
    // Card `w6-05a` re-point: a Tree is an ITEM HOST — its hover is its ROW's,
    // written by the runtime under a real pointer over the one row (the root,
    // at the top).
    assert_overlay_direction_per_theme_by::<Tree<M>, _>(
        "Tree",
        row_overlay_min_shift(),
        Some(openapp_geo::Point::new(120.0, 8.0)),
        || openapp_widgets::tree(M::default(), openapp_widgets::TreeCell::display),
    );
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L4; mechanism=Chip dark-cascade chrome_overlay branch sampled through the runtime paint walk (T0 probe); SEAM-WITNESS-REVERT-ENV=replace-is_dark_cascade-with-false-literal
/// **T8 — chip through-runtime dark pin.**
#[test]
fn tc_pixel_8_through_runtime_dark_chip() {
    assert_overlay_direction_per_theme::<Chip, _>("Chip", || {
        openapp_widgets::chip(String::from("Tag"))
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L4; mechanism=Breadcrumb dark-cascade chrome_overlay branch sampled through the runtime paint walk (T0 probe); SEAM-WITNESS-REVERT-ENV=replace-is_dark_cascade-with-false-literal
/// **T9 — breadcrumb through-runtime dark pin.**
#[test]
fn tc_pixel_8_through_runtime_dark_breadcrumb() {
    assert_overlay_direction_per_theme_by::<Breadcrumb<&'static str>, _>(
        "Breadcrumb",
        OVERLAY_MIN_SHIFT,
        Some(openapp_geo::Point::new(16.0, 12.0)),
        || {
            let path: Signal<Vec<&'static str>> = Signal::new(vec!["Home", "Docs", "Page"]);
            Breadcrumb::new(path, |s: &&'static str| (*s).to_string())
        },
    );
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L4; mechanism=DisclosureGroup dark-cascade chrome_overlay branch sampled through the runtime paint walk (T0 probe); SEAM-WITNESS-REVERT-ENV=replace-is_dark_cascade-with-false-literal
/// **T10 — disclosure through-runtime dark pin.**
#[test]
fn tc_pixel_8_through_runtime_dark_disclosure() {
    assert_overlay_direction_per_theme::<DisclosureGroup, _>("DisclosureGroup", || {
        let expanded: Signal<bool> = Signal::new(false);
        DisclosureGroup::new("Section", expanded)
    });
}

/// The MOST FREQUENT pixel matching `pred` — the uniform pill interior. (A
/// max-score pick is unsafe under a black `on_error` glyph: its anti-aliased
/// edge pulls G/B down faster than R and can out-score the interior.)
fn mode_pixel(rgba: &[u8], pred: fn([u8; 4]) -> bool) -> Option<[u8; 4]> {
    let mut counts: std::collections::HashMap<[u8; 4], usize> = std::collections::HashMap::new();
    for px in rgba.chunks_exact(4) {
        let px = [px[0], px[1], px[2], px[3]];
        if pred(px) {
            *counts.entry(px).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(px, _)| px)
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L5; mechanism=Badge default pill fill resolves the host theme's error role through the runtime paint walk (T0 probe); SEAM-WITNESS-REVERT-ENV=replace-theme-error-with-a-literal
/// **T11 — badge through-runtime dark pin (default pill fill).**
#[test]
fn tc_pixel_8_through_runtime_dark_badge() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Badge is non-interactive: its theme read is the default pill
            // fill (`resolved_fill_and_ink`), not a hover overlay. The pill's
            // viewport position is layout-dependent (the runtime centers the
            // intrinsic-sized leaf), so SCAN the runtime framebuffer for the
            // saturated-red pill fill rather than guess its coordinates.
            let sample = |theme: Theme| -> [u8; 4] {
                let mut probe = RuntimeProbe::mount(Badge::count(5u32), VIEWPORT, theme);
                {
                    let __w606_frame_h = &mut (probe.harness_mut());
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_frame_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_frame_h.tick();
                    }
                };
                let rgba = probe.framebuffer_rgba();
                mode_pixel(&rgba, is_saturated_red).expect(
                    "Badge: a saturated-red pill fill (the `error` role) MUST be \
                         present in the runtime framebuffer under both hosts — if \
                         absent the badge did not paint its pill through the \
                         runtime walk",
                )
            };
            // owner-look: the pill is the `error` role's BADGE FILL
            // (`defaults::badge_fill` — darkened until its white glyph clears
            // the small-text bar). The branded host follows the same derivation:
            // Windows may strengthen #CC0000 at its count-5 nominal target.
            let mut branded = Theme::dark();
            branded.error = openapp_paint::Color::rgb(0xCC, 0x00, 0x00);
            let dark = sample(Theme::dark());
            // `force_system_theme_for_test` (inside `RuntimeProbe::mount`)
            // installs the FULL theme, so the branded host rides the same path.
            let brand = sample(branded.clone());

            // Opaque fills → no composite rounding → tolerance 6 cleanly
            // catches the pill interior. AP#18: a badge that ignores the host
            // theme (a hardcoded red, a build-time read) paints one red under
            // both hosts → one of the two pins fires RED.
            let tol = 6u8;
            for (host, got, want) in [
                (
                    "stock dark",
                    dark,
                    openapp_style::defaults::badge_fill(&Theme::dark()),
                ),
                (
                    "branded dark",
                    brand,
                    openapp_style::defaults::badge_fill(&branded),
                ),
            ] {
                assert!(
                    within(got[0], want.r(), tol)
                        && within(got[1], want.g(), tol)
                        && within(got[2], want.b(), tol),
                    "[P4.9.9 tc-pixel-8] Badge: under a forced {host} host the \
                     default pill MUST fill that theme's `error` badge fill {want:?} \
                     through the runtime walk. Got #{:02X}{:02X}{:02X} (tol {tol}).",
                    got[0],
                    got[1],
                    got[2]
                );
            }
        });
    });
}

// T12 (toast) is in its own binary `p4_9_9_tc_pixel_8_through_runtime_dark_toast.rs`
// — Toast is an overlay producer whose slide-in is an `Animated<f32>` signal;
// isolating it keeps the signal runtime pristine across the shared on_main
// worker (a prior test's Runtime teardown otherwise invalidates the toast's
// animated-signal slot).
