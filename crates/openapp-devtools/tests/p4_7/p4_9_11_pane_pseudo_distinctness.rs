//! **P4.9.11 / dt-pseudo-5 — per-state DISTINCTNESS (every state by its production door) +
//! the DevTools-root chrome through-runtime probe (C2).**
//!
//! # Two angles, two dispositions
//!
//! **C1 — per-state distinctness, every state through its production door**
//! (card `w5-68` (b)). The 7 pane pseudo-state golden suites (`v23_p4_27{b,c}`)
//! pin ONLY the light-vs-dark divergence; they have no per-state distinctness,
//! so "a regression collapsing all states to one rendering passes as long as
//! light ≠ dark". This file drives each pane through the production runtime
//! into each state the way a user reaches it — HOVER by a pointer move over
//! the pane, FOCUS by `set_focus` on a
//! focus stop, DISABLED by the disabled input of the container it sits in
//! (the runtime's `produce_disabled_bits` is that bit's one writer, w3-05) —
//! and reads the composited surface back per state. The panes paint every
//! state through the one channel (`chrome_fallback::paint_pane_surface` reads
//! `arena.pseudo_state_bits`). No bit is poked: a poked bit would prove the
//! painter reads bits, not that the pane reaches the state. Focus sits only on
//! a focus stop; the panes that take no focus are pinned by name.
//!
//! **C2 — fixed Graphite chrome through the production runtime.** dr-03
//! re-points the old inherited-theme luminance test to du-03's deliberate
//! theme-independent `devtools_palette::BG`, sampled exactly under both host
//! appearances.

#![forbid(unsafe_code)]

use openapp_devtools::{
    install_devtools_with, DevToolsConfig, DevToolsRoot, DirtyDiffPaneWidget, EventLogPane,
    HitTestPaneWidget, HitTestReplayPaneWidget, RepaintChainPaneWidget, SignalBacktracePane,
    SignalGraphPaneWidget,
};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Modifiers, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::{force_system_theme_for_test, ForceSystemThemeGuard};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget, WidgetApp};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// **The shared through-runtime probe (cites P4.9.9's `RuntimeProbe` pattern,
/// D7).** Mounts `widget` as the MAIN-runtime arena root under a forced host
/// appearance and drives the production `App::draw → Runtime::layout →
/// Runtime::paint` path. The probe lives locally in this test (the P4.9.9
/// probe is in `openapp-widgets/tests/common`, not cross-crate importable);
/// it reproduces the same mount-root + force-theme + tick + sample shape.
struct DevToolsRuntimeProbe {
    harness: HeadlessHarness<WidgetApp>,
    /// The pane itself — the mounted root's one child.
    pane_id: openapp_widget::WidgetId,
    /// The disabled input of the stack the pane sits in: the production
    /// door to DISABLED (the runtime's producer is its one writer, card w3-05).
    disabled: Signal<bool>,
    #[allow(dead_code)]
    theme_guard: ForceSystemThemeGuard,
}

impl DevToolsRuntimeProbe {
    /// Mount `widget` inside a stack whose disabled input the probe holds (the
    /// pane probe).
    fn mount<W: Widget + 'static>(widget: W, theme: Theme) -> Self {
        let disabled = Signal::new(false);
        let input = disabled.clone();
        Self::mount_root(
            // A stack gives its child the full content box (the pane's
            // definite frame, as its workspace slot does) and carries the
            // disabled input the runtime's producer reads.
            move || openapp_widgets::stack().disabled(input).child(widget),
            theme,
            disabled,
        )
    }

    /// Mount what `build` builds (inside the app's build session) as the
    /// arena root itself (the root-chrome probe: the runtime paints the ground
    /// of the widget it holds as root).
    fn mount_root<W: Widget + 'static>(
        build: impl FnOnce() -> W + 'static,
        theme: Theme,
        disabled: Signal<bool>,
    ) -> Self {
        let theme_guard = force_system_theme_for_test(theme);
        let mut app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(move || {
            WidgetApp::root(build())
        }));
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-9-11-devtools-runtime-probe");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);
        let pane_id = {
            let runtime = app
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime exists after WidgetApp::new");
            let root = runtime.root().expect("MAIN runtime has a root");
            let mut children = Vec::new();
            runtime
                .arena()
                .get(root)
                .expect("root in the arena")
                .children(&mut children);
            // The pane probe's pane is the stack's one child; the
            // root-chrome probe samples the root itself.
            children.first().copied().unwrap_or(root)
        };
        let harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        Self {
            harness,
            pane_id,
            disabled,
            theme_guard,
        }
    }

    fn pane_bits(&self) -> openapp_widget::PseudoBits {
        let runtime = self
            .harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime");
        runtime.arena().pseudo_state_bits(self.pane_id)
    }

    fn pane_is_focusable(&self) -> bool {
        let runtime = self
            .harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime");
        let arena = runtime.arena();
        arena.get(self.pane_id).is_some_and(|w| w.is_focusable())
    }

    /// Put the pane into `state` through its PRODUCTION door (family 3's
    /// "every declared state under REAL INPUT"): HOVER by a pointer move over
    /// the pane, FOCUS by `set_focus` on
    /// the pane (a focus stop), DISABLED by the disabled input of the stack
    /// it sits in. No bit is poked: the runtime produces each one.
    ///
    /// The pointer goes to the pane's centre — or, for a pane whose content is
    /// a non-empty list of items (the Event Log's rows, card `w6-05a`), onto
    /// its first row: a list's pointer state is its ROW's, and the log's rows
    /// need not reach the pane's centre.
    fn enter_state(&mut self, state: openapp_widget::PseudoBits) {
        let bounds = self
            .harness
            .widget_bounds(self.pane_id)
            .expect("the pane is laid out");
        let pos = match self.first_row_of_a_list() {
            Some(pos) => pos,
            None => openapp_geo::Point::new(
                bounds.origin.x + bounds.size.width * 0.5,
                bounds.origin.y + bounds.size.height * 0.5,
            ),
        };
        if state == pseudo::HOVER {
            let _ = self.harness.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        } else if state == pseudo::FOCUS {
            let pane = self.pane_id;
            self.harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime")
                .set_focus(Some(pane));
        } else if state == pseudo::DISABLED {
            self.disabled.set(true);
        } else {
            panic!("no production door for pseudo state {state:#b}");
        }
    }

    // w6-06b5: the counted-frame wrapper is retired; use the owned harness directly.

    /// A point inside the first row of a non-empty `VirtualList` in the pane
    /// (its committed rect's top edge, a few pixels down), if the pane has one.
    fn first_row_of_a_list(&self) -> Option<openapp_geo::Point> {
        let runtime = self
            .harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime");
        let list = runtime.descendants(self.pane_id).into_iter().find(|id| {
            runtime
                .arena()
                .get(*id)
                .is_some_and(|w| w.type_name().contains("::VirtualList<"))
        })?;
        let rect = self
            .harness
            .widget_bounds(list)
            .filter(|r| r.size.height > 8.0)?;
        Some(openapp_geo::Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + 4.0,
        ))
    }

    fn framebuffer(&mut self) -> Vec<u8> {
        self.harness.framebuffer_rgba()
    }

    fn pixel_at(&mut self, x: u32, y: u32) -> [u8; 4] {
        self.harness.pixel_at(x, y)
    }
}

/// Count the pixels that differ (per-channel sum-of-abs > `floor`) between two
/// same-size RGBA buffers.
fn differing_pixels(a: &[u8], b: &[u8], floor: u32) -> u32 {
    debug_assert_eq!(a.len(), b.len());
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| {
            let d: u32 = p
                .iter()
                .zip(q.iter())
                .map(|(x, y)| x.abs_diff(*y) as u32)
                .sum();
            d > floor
        })
        .count() as u32
}

/// The pseudo-attributable pixel change for `pane` under pseudo `bit`,
/// measured from ONE probe so the data-drift confound cancels deterministically.
///
/// **Data-drift isolation (within ONE probe — deterministic).** The DevTools
/// panes read the live process-global ring; EventLog / SignalGraph render the
/// `frame` event rows that grow by one per tick. A NAIVE idle-vs-stateful
/// compare across SEPARATE harnesses confounds pseudo-state with ROW drift
/// (and the drift differs run-to-run because the global ring keeps growing).
/// So we measure BOTH the one-tick drift AND the bit's effect from the SAME
/// probe, one tick apart:
///
/// 1. settle (tick 2), capture A (idle);
/// 2. tick once with NO bit, capture A2 → `drift = diff(A, A2)` is exactly one
///    tick of row drift;
/// 3. apply the bit, tick once, capture B → `total = diff(A2, B)` is one MORE
///    tick of row drift PLUS the bit's pixel effect.
///
/// Within one probe the per-tick row-drift magnitude is stable, so
/// `total - drift` ISOLATES the bit's effect. A pane that does not read
/// pseudo-state yields `total ≈ drift` → excess ≈ 0 (RED), regardless of
/// how much its rows drift.
fn pseudo_excess<W: Widget + 'static>(
    pane: W,
    bit: openapp_widget::PseudoBits,
) -> Option<(u32, openapp_widget::PseudoBits)> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // Match real inspector isolation: state paint must not depend on new
    // self-trace rows incidentally waking this MAIN-mounted fixture.
    let _observer = openapp_trace::DevToolsScopeGuard::new();
    let mut probe = DevToolsRuntimeProbe::mount(pane, Theme::dark());
    if bit == pseudo::FOCUS && !probe.pane_is_focusable() {
        // Focus sits only on focus stops; the non-focusable panes are pinned
        // by name in `the_focus_leg_covers_every_focus_stop`.
        return None;
    }
    // 1) settle + idle capture (the P4.9.9 exemplar 2-tick shape).
    {
        let __w606_frame_h = &mut (probe.harness);
        let __w606_frame_count: u64 = 2;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };
    // Establish genuinely unfocused idle before comparing the focus state;
    // focus-manager reconciliation can otherwise override a synthetic bit.
    probe
        .harness
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_focus(None);
    {
        let __w606_frame_h = &mut (probe.harness);
        let __w606_frame_count: u64 = 1;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };
    let a = probe.framebuffer();
    // 2) one tick of pure row drift, no bit.
    {
        let __w606_frame_h = &mut (probe.harness);
        let __w606_frame_count: u64 = 1;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };
    let a2 = probe.framebuffer();
    let drift = differing_pixels(&a, &a2, 8);
    // 3) apply the bit, one more tick, capture.
    probe.enter_state(bit);
    {
        let __w606_frame_h = &mut (probe.harness);
        let __w606_frame_count: u64 = 1;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };
    let b = probe.framebuffer();
    let total = differing_pixels(&a2, &b, 8);
    Some((total.saturating_sub(drift), probe.pane_bits()))
}

/// The per-state-distinctness floor — the minimum number of differing pixels
/// (ABOVE the one-tick data-drift baseline) that constitutes a genuine
/// per-state visual change (set well above the AA-jitter floor the 0.05 MAE
/// goldens already tolerate). A pane that paints hover identically to idle
/// produces ~0 EXCESS differing pixels and fails this.
const DISTINCTNESS_FLOOR: u32 = 50;

// ════════════════════════════════════════════════════════════════════════
//  C1 — per-state distinctness, every state through its production door
// ════════════════════════════════════════════════════════════════════════

macro_rules! pseudo_distinctness_test {
    ($fn_name:ident, $pane_ctor:expr, $pane_label:literal) => {
        // SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=each DevTools pane driven through the production runtime into hover (pointer move) / pressed (held mouse-down) / focus (set_focus on a focus stop) / disabled (a disabled container) must differ from its idle render by >DISTINCTNESS_FLOOR pixels above the one-tick drift (dt-pseudo-5, w5-68 (b))
        #[test]
        fn $fn_name() {
            on_main(|| {
                let mut out = Vec::new();
                // D-06 — a pane is a surface, not a control: a held press
                // leaves its card as it was (pinned by
                // `p4_8::d06_pressing_does_not_wash_the_pane`).
                for (bit, state) in [
                    (pseudo::HOVER, "hover"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    let Some((excess, bits)) = pseudo_excess($pane_ctor, bit) else {
                        continue;
                    };
                    // w6-05a — re-pointed from its PIN (closer w5-72, superseded
                    // into w6-05a): the pointer over the Event Log lands on its
                    // windowed VirtualList, whose rows are items the runtime
                    // gives a pointer state (`openapp_widget::items`); the
                    // hovered and the pressed row render like every pane's
                    // state, through the same distinctness floor.
                    if excess <= DISTINCTNESS_FLOOR {
                        out.push(format!(
                            "{state}: pseudo_excess={excess} (the pane holds bits {bits:#010b}; \
                             the state's bit {bit:#010b} {})",
                            if bits & bit != 0 {
                                "is set"
                            } else {
                                "never reached the pane"
                            }
                        ));
                    }
                }
                assert!(
                    out.is_empty(),
                    "[dt-pseudo-5] {pane}: every state reached through its production door must \
                     render DISTINCTLY from idle through the runtime paint walk (>{floor} \
                     differing pixels above the one-tick data-drift baseline):\n  {}",
                    out.join("\n  "),
                    pane = $pane_label,
                    floor = DISTINCTNESS_FLOOR,
                );
            });
        }
    };
}

pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_event_log,
    // w6-05a — a log WITH rows: the pointer states are its rows' (an empty
    // log has no item to hover or press).
    openapp_widget::build_arena::paint_build(|| {
        let mut pane = EventLogPane::new();
        for i in 0..24 {
            pane.push_row(format!("event {i}"));
        }
        pane
    }),
    "EventLogPane"
);
pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_signal_backtrace,
    openapp_widget::build_arena::paint_build(SignalBacktracePane::new),
    "SignalBacktracePane"
);
pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_hit_test,
    HitTestPaneWidget::new(),
    "HitTestPaneWidget"
);
pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_hit_test_replay,
    HitTestReplayPaneWidget::new(),
    "HitTestReplayPaneWidget"
);
pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_signal_graph,
    SignalGraphPaneWidget::new(openapp_platform::WindowId::MAIN, true),
    "SignalGraphPaneWidget"
);
pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_dirty_diff,
    DirtyDiffPaneWidget::new(),
    "DirtyDiffPaneWidget"
);
pseudo_distinctness_test!(
    pane_pseudo_states_render_distinctly_repaint_chain,
    RepaintChainPaneWidget::new(),
    "RepaintChainPaneWidget"
);

/// **The focus leg covers every focus stop** (card `w5-68` (b)). Focus sits
/// only on a focus stop, so the focus leg above skips a pane that takes no
/// focus. That set is pinned BY NAME here — the three display panes with no
/// key handling and no scrolling — and at least four panes must run the leg,
/// so it can never go vacuous; a pane that becomes a focus stop joins the leg
/// by itself.
#[test]
fn the_focus_leg_covers_every_focus_stop() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let panes: Vec<(&str, Box<dyn Widget>)> = vec![
            (
                "EventLogPane",
                Box::new(openapp_widget::build_arena::paint_build(EventLogPane::new)),
            ),
            (
                "SignalBacktracePane",
                Box::new(openapp_widget::build_arena::paint_build(
                    SignalBacktracePane::new,
                )),
            ),
            ("HitTestPaneWidget", Box::new(HitTestPaneWidget::new())),
            (
                "HitTestReplayPaneWidget",
                Box::new(HitTestReplayPaneWidget::new()),
            ),
            (
                "SignalGraphPaneWidget",
                Box::new(SignalGraphPaneWidget::new(
                    openapp_platform::WindowId::MAIN,
                    true,
                )),
            ),
            ("DirtyDiffPaneWidget", Box::new(DirtyDiffPaneWidget::new())),
            (
                "RepaintChainPaneWidget",
                Box::new(RepaintChainPaneWidget::new()),
            ),
        ];
        let (stops, others): (Vec<_>, Vec<_>) =
            panes.iter().partition(|(_, pane)| pane.is_focusable());
        let others: Vec<&str> = others.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            others,
            [
                "HitTestReplayPaneWidget",
                "DirtyDiffPaneWidget",
                "RepaintChainPaneWidget"
            ],
            "the panes that take no focus (skipped by the focus leg)"
        );
        assert!(
            stops.len() >= 4,
            "the focus leg must run on at least four focus stops, runs on {}",
            stops.len()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  C2 — DevTools-root chrome through-runtime probe (LOAD-BEARING, GREEN)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=runtime-painted DevTools chrome keeps the exact du-03 Graphite ground under light and dark host appearances
#[test]
fn devtools_root_chrome_through_runtime_dark() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        // du-03 superseded inherited chrome with a fixed inspector palette.
        // Keep the original production-runtime pixel seam and pin the exact
        // replacement color, rather than merely comparing framebuffers.
        for theme in [Theme::dark(), Theme::light()] {
            let mut probe = DevToolsRuntimeProbe::mount_root(
                || {
                    openapp_widget::build_arena::paint_build(|| {
                        DevToolsRoot::new_for_test(
                            openapp_platform::WindowId::MAIN,
                            openapp_platform::WindowId::MAIN,
                        )
                    })
                },
                theme,
                Signal::new(false),
            );
            {
                let __w606_frame_h = &mut (probe.harness);
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
            let dp = openapp_devtools::devtools_palette::BG;
            assert_eq!(probe.pixel_at(2, 2), [dp.r(), dp.g(), dp.b(), dp.a()],
                "the runtime-painted root ground must be the fixed Graphite BG under either host theme");
        }
    });
}
