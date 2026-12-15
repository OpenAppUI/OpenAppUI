//! **A disable is one state, wherever it comes from** (card `w3-05`).
//!
//! The runtime produces `pseudo::DISABLED` for a node from its own
//! `.disabled(..)` input OR a disabled ancestor. Every consumer reads that one
//! bit, so for every disable-capable roster widget:
//!
//! - **look** — `container().disabled(true).child(w)` paints EXACTLY the frame
//!   `container().child(w.disabled(true))` paints. The source arm
//!   `no_paint_pass_reads_its_own_disabled_input` only sees `paint` bodies; a
//!   paint HELPER that still read the widget's own input would pass it and
//!   fail here.
//! - **accessibility** — every published node's `state.disabled` equals the
//!   bit of the widget behind it (a synthetic item: its owner's), own disable
//!   and inherited alike, and nothing reads disabled in an enabled mount.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::app::AxTarget;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget, WidgetApp};
use openapp_widgets::container;

use crate::common::on_main;
use crate::style_support::roster::{roster, Case};

const WIN: Size = Size {
    width: 360.0,
    height: 240.0,
};

/// The disable-capable roster cases — every case carrying `build_disabled`.
fn disable_capable() -> Vec<Case> {
    roster()
        .into_iter()
        .filter(|c| c.build_disabled.is_some())
        .collect()
}

fn harness(root: impl Fn() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(container().body(root())))
        .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
}

/// The widget under test wrapped in a disabled container.
fn inherited(case: &Case) -> HeadlessHarness<WidgetApp> {
    let build = case.build;
    let app = WidgetApp::new(move || {
        WidgetApp::root(container().body(container().disabled(true).body(build())))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
}

/// The widget under test disabled by its own builder, in the same two
/// containers (so the two frames share one layout).
fn own(case: &Case) -> HeadlessHarness<WidgetApp> {
    let build = case.build_disabled.expect("a disable-capable case");
    harness(move || Box::new(container().body(build())))
}

fn enabled(case: &Case) -> HeadlessHarness<WidgetApp> {
    let build = case.build;
    harness(move || Box::new(container().body(build())))
}

fn differing_pixels(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(x, y)| x != y)
        .count()
}

#[test]
fn an_inherited_disable_looks_exactly_like_an_own_disable() {
    let (offenders, blind) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        let mut blind = Vec::new();
        for case in disable_capable() {
            let own_px = own(&case).framebuffer_rgba();
            let inherited_px = inherited(&case).framebuffer_rgba();
            let enabled_px = enabled(&case).framebuffer_rgba();
            if differing_pixels(&own_px, &enabled_px) == 0 {
                // This fixture's own disable paints nothing different, so the
                // comparison below could not tell the two sources apart.
                blind.push(case.name);
            }
            let diff = differing_pixels(&own_px, &inherited_px);
            if diff != 0 {
                offenders.push(format!(
                    "{}: {diff} pixel(s) differ between an inherited and an own disable",
                    case.name
                ));
            }
        }
        (offenders, blind)
    });
    assert!(
        blind.is_empty(),
        "control: every disable-capable fixture must paint its disabled state \
         differently from its enabled one, or this arm is blind for it: {blind:?}"
    );
    assert!(
        offenders.is_empty(),
        "{} widget(s) look different when disabled by a container than when \
         disabled by their own `.disabled(true)` — a paint path still reads the \
         widget's OWN input instead of the runtime's DISABLED bit:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Every published AX node's `state.disabled` against the arena bit of the
/// widget behind it (for a synthetic item, its owner). Returns the mismatches
/// and how many nodes reported disabled.
fn ax_disagreements(h: &HeadlessHarness<WidgetApp>) -> (Vec<String>, usize) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let mut mismatches = Vec::new();
    let mut disabled_nodes = 0;
    for hit in h.ax_hits() {
        let (id, what) = match hit.target {
            AxTarget::Widget(id) => (id, "node"),
            AxTarget::Item { owner, .. } => (owner, "item"),
        };
        let bit = rt.arena().pseudo_state_bits(id) & pseudo::DISABLED != 0;
        if hit.node.state.disabled {
            disabled_nodes += 1;
        }
        if hit.node.state.disabled != bit {
            mismatches.push(format!(
                "{what} {:?} ({:?}): AX disabled = {}, DISABLED bit = {bit}",
                hit.announced_label, hit.node.role, hit.node.state.disabled
            ));
        }
    }
    (mismatches, disabled_nodes)
}

#[test]
fn accessibility_reports_the_disabled_bit_own_and_inherited() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in disable_capable() {
            for (source, h) in [("own", own(&case)), ("inherited", inherited(&case))] {
                let (mismatches, disabled_nodes) = ax_disagreements(&h);
                if disabled_nodes == 0 {
                    offenders.push(format!(
                        "{} ({source}): no published node reports disabled",
                        case.name
                    ));
                }
                offenders.extend(
                    mismatches
                        .into_iter()
                        .map(|m| format!("{} ({source}): {m}", case.name)),
                );
            }
            let (mismatches, disabled_nodes) = ax_disagreements(&enabled(&case));
            if disabled_nodes != 0 {
                offenders.push(format!(
                    "{} (enabled): {disabled_nodes} node(s) report disabled",
                    case.name
                ));
            }
            offenders.extend(
                mismatches
                    .into_iter()
                    .map(|m| format!("{} (enabled): {m}", case.name)),
            );
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} accessibility disagreement(s) with the runtime's DISABLED bit:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Pixels of a subtree painted enabled (`on`) and inside a disabled container
/// (`off`), both over the window background `bg`: the per-channel factor
/// `(off - bg) / (on - bg)` of every pixel the subtree inks strongly enough to
/// measure (|on - bg| ≥ 48 in that channel).
fn dim_factors(on: &[u8], off: &[u8], bg: [u8; 3]) -> Vec<f32> {
    let mut factors = Vec::new();
    for (e, d) in on.chunks_exact(4).zip(off.chunks_exact(4)) {
        for c in 0..3 {
            let span = e[c] as f32 - bg[c] as f32;
            if span.abs() >= 48.0 {
                factors.push((d[c] as f32 - bg[c] as f32) / span);
            }
        }
    }
    factors
}

/// **Owner: card `w3-03` (RED until it lands).** Everything inside a disabled
/// container dims by EXACTLY ONE factor — plain `Text` included, and no
/// control compounding its own dim on top: the look is one opacity on the
/// disabled subtree ROOT (`DISABLED && !DISABLED_INHERITED`), so every inked
/// pixel satisfies `off - bg = f · (on - bg)` for one `f < 1`.
///
/// Today it is RED on purpose: plain Text does not dim at all (f = 1) while
/// each control applies its own 0.4 / 0.5 — several factors in one subtree.
#[test]
fn everything_inside_a_disabled_container_dims_by_exactly_one_factor() {
    let (min, max, n) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let frame = |disabled: bool| {
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    container().body(
                        container().disabled(disabled).body(
                            openapp_widgets::column()
                                .child(openapp_widgets::text("Plain caption"))
                                .child(openapp_widgets::button("OK"))
                                .child(openapp_widgets::checkbox("Remember", Signal::new(true))),
                        ),
                    ),
                )
            })
            .theme(Signal::new(Theme::light()));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = WIN;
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
        };
        let bg = Theme::light().background;
        let factors = dim_factors(&frame(false), &frame(true), [bg.r(), bg.g(), bg.b()]);
        let min = factors.iter().copied().fold(f32::INFINITY, f32::min);
        let max = factors.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        (min, max, factors.len())
    });
    assert!(
        n > 100,
        "control: the subtree inks enough pixels to measure ({n})"
    );
    assert!(
        max < 0.95 && max - min <= 0.06,
        "a disabled container's subtree must dim by ONE factor: measured factors \
         span [{min:.3}, {max:.3}] over {n} channel samples (plain Text at 1.0 = \
         not dimmed; a spread = per-control dims)"
    );
}

/// Build `root` inside a raw runtime's build scope, mount it as the ONLY tree
/// and run one `layout` (the producer's pass). Returns the runtime and the
/// root id.
fn live(
    root: impl FnOnce() -> Box<dyn Widget>,
) -> (openapp_widget::Runtime, openapp_geo::WidgetId) {
    let mut rt = openapp_widget::Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(root);
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt.layout(WIN);
    (rt, id)
}

/// The DISABLED seed the detached fixture gives the widget `build` makes.
fn fixture_seed(build: impl FnOnce() -> Box<dyn Widget>) -> openapp_widget::PseudoBits {
    openapp_widget::build_arena::detached_build(|| {
        crate::common::produced_pseudo_state(build().as_ref())
    })
}

/// **The detached paint fixture cannot drift from the runtime.** The testkit's
/// `paint_prepared_fixture` seeds `produced_pseudo_state(widget)` because a
/// detached paint has no runtime; that seed must be EXACTLY what the live
/// producer writes:
///
/// - own: for every disable-capable roster case, enabled and `.disabled(true)`,
///   the fixture's DISABLED bit equals the live producer's bit on the same
///   widget mounted as a lone root;
/// - inherited: a detached paint of a disabled subtree carries its ROOT's
///   seed (a detached fixture has no ancestors of its own) — that seed equals
///   the bit the live producer gives EVERY node of the mounted subtree.
#[test]
fn the_fixture_seeds_the_disabled_bit_the_runtime_produces() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in disable_capable() {
            let own = case.build_disabled.expect("a disable-capable case");
            for (label, build) in [("enabled", case.build), ("own", own)] {
                let fixture = fixture_seed(build);
                let (rt, id) = live(build);
                let runtime = rt.arena().pseudo_state_bits(id) & pseudo::DISABLED;
                if fixture != runtime {
                    offenders.push(format!(
                        "{} ({label}): fixture seeds {fixture:#04x}, the runtime produces {runtime:#04x}",
                        case.name
                    ));
                }
            }

            let subtree =
                || -> Box<dyn Widget> { Box::new(container().disabled(true).body((case.build)())) };
            let seed = fixture_seed(subtree);
            let (rt, root) = live(subtree);
            for node in rt.descendants(root) {
                let runtime = rt.arena().pseudo_state_bits(node) & pseudo::DISABLED;
                if runtime != seed {
                    offenders.push(format!(
                        "{} (inherited): the disabled subtree's fixture seed is {seed:#04x}, \
                         the runtime gives `{}` {runtime:#04x}",
                        case.name,
                        rt.arena().get(node).map_or("?", |w| w.type_name())
                    ));
                }
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} disagreement(s) between the detached fixture's DISABLED seed and the \
         live producer:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
