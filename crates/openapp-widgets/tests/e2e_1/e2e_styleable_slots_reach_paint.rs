//! ===========================================================================
//! **Styleable STATES axis — end-to-end under REAL input, pixel-verified.**
//! ===========================================================================
//!
//! `docs/WIDGETS.md` "Convention — Styling" promises one STATES surface for
//! every `Styleable` widget: `.style()` / `.hover_style()` / `.focus_style()`
//! / `.active_style()` / `.disabled_style()`, resolved by ONE shared
//! composition, "so `Button`'s precedence *is* `TextField`'s". The existing
//! pseudo-state witnesses set arena bits directly on a detached widget; this
//! module closes the remaining gap: does each slot reach the PIXELS when the
//! state is produced by the REAL runtime path —
//!
//! | slot       | produced by                                              |
//! |------------|----------------------------------------------------------|
//! | `base`     | a resting mount, pointer parked outside the widget       |
//! | `hover`    | `MouseMove` onto the widget's center                      |
//! | `active`   | `MouseDown` held on the center (released off-widget)      |
//! | `focus`    | `Tab` from a fresh mount with the pointer parked outside   |
//! | `disabled` | `.disabled(true)` at construction                         |
//!
//! Every `Styleable` widget is mounted through `WidgetApp` → `HeadlessHarness`
//! with SENTINEL backgrounds (colors no theme or palette carries) in every slot
//! it REPORTS it resolves (`Styleable::supports`), the state is driven, and the
//! framebuffer inside the widget's laid-out bounds is scanned for the sentinel.
//! Every `(widget, slot)` cell where the sentinel never reaches the pixels is a
//! documented-but-silent builder — the exact "limited public-API consistency"
//! class — and is one failure line naming the widget, the slot, and the input
//! that was delivered.
//!
//! The other direction is pinned too (card `style-one-storage`): a slot a
//! widget does NOT resolve must be REJECTED at the builder, loudly, rather than
//! stored and silently ignored — so `supports` cannot become the quiet escape
//! hatch from this sweep. A report-only arm prints the widget × rejected-slot
//! table for styleable-adoption to work from.
//!
//! A report-only arm prints the PER-SLOT FALLBACK observation ("overriding
//! only `.style()` keeps a scope-coherent hover"): with only `base` set, which
//! widgets keep the base fill on hover. Whether a pack should carry a hover
//! fill is a per-widget design choice, so nothing is asserted there.
//!
//! # Status
//!
//! RED on the branch until every documented slot is wired. No allow-list.
//!
//! # Discriminator controls
//!
//! * `unstyled_control_never_shows_a_sentinel` — a plain `Button` under the
//!   same drive shows ZERO sentinel pixels in every state, so a positive count
//!   can only come from the slot.
//! * The `base` cell itself is the harness control for the other four: a widget
//!   whose `base` sentinel does not show is reported as such, and its other
//!   cells are not read (a missing base would mask everything).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect};
use openapp_paint::Color;
use openapp_platform::event::{Key, Modifiers, MouseButton};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{StyleTarget, Theme};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, spacer_of};

use crate::common::on_main;

// ─────────────────────────────────────────────────────────────────────────────
// SENTINELS — saturated, never a theme role, never a palette constant.
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) use crate::style_support::slot_fixtures::{
    probe_opacity, Case, Cfg, Locator, StateScope, LABEL, OUTSIDE, STATES,
};
use crate::style_support::slot_fixtures::{
    slot_name, ACTIVE, BASE, DISABLED, FOCUS, HOVER, SENTINELS, WIN,
};

pub(crate) fn roster() -> Vec<Case> {
    crate::style_support::census::slots()
}

pub(crate) fn mount(build: fn(Cfg) -> Box<dyn Widget>, cfg: Cfg) -> HeadlessHarness<WidgetApp> {
    // Construction is SESSION-ONLY (phase 7.3): build the widget INSIDE the
    // app's build closure, never before it.
    // A trailing fixed spacer keeps the bottom band free even for a FILL
    // widget (TextArea), so the park point stays outside every roster widget.
    let app =
        WidgetApp::new(move || WidgetApp::root(column().child(build(cfg)).child(spacer_of(40.0))))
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

/// The bounds of the widget the case NAMES: the node of the case's type on
/// the hit chain through the labelled node. A composite may forward its label
/// to a part (SplitButton names its primary half), and the pixel cells
/// measure — and point at — the whole widget. For every widget that keeps its
/// own label the two are the same node. (The state-layer sweep reads the
/// labelled node itself: the runtime produces the bits on the interaction
/// node, and its composited alpha already carries every ancestor's layer.)
pub(crate) fn locate(h: &HeadlessHarness<WidgetApp>, case: &Case) -> Rect {
    let name = case.name;
    if matches!(
        case.locator,
        Locator::MountedType | Locator::MountedRootChild
    ) {
        return locate_hit(h, case).0;
    }
    let labelled = locate_hit(h, case).0;
    let chain = h.hit_chain(center(labelled));
    chain
        .iter()
        .find(|e| {
            let head = e.type_name.split('<').next().unwrap_or(e.type_name);
            head.rsplit("::").next().unwrap_or(head) == case.observed_type.unwrap_or(name)
        })
        .unwrap_or_else(|| {
            panic!(
                "{name}: no `{name}` node on the hit chain through the labelled node at \
                 {labelled:?} ({:?})",
                chain.iter().map(|e| e.type_name).collect::<Vec<_>>()
            )
        })
        .bounds
}

/// The probe widget's laid-out bounds and its arena id (card `w3-03`: the
/// state-layer sweep reads the node's bits and layer by id).
pub(crate) fn locate_hit(
    h: &HeadlessHarness<WidgetApp>,
    case: &Case,
) -> (Rect, Option<openapp_geo::WidgetId>) {
    let name = case.name;
    if matches!(case.locator, Locator::MountedRootChild) {
        let app = h.app();
        let runtime = app.runtime(app.primary_window()).expect("fixture runtime");
        let arena = runtime.arena();
        let root = runtime.root().expect("fixture mount root");
        let mut children = Vec::new();
        arena
            .get(root)
            .expect("live mount root")
            .children(&mut children);
        let id = *children
            .first()
            .expect("fixture is the mount root's first child");
        let full = arena.get(id).expect("live fixture node").type_name();
        let head = full.split('<').next().unwrap_or(full);
        assert_eq!(
            head.rsplit("::").next().unwrap_or(head),
            case.observed_type.unwrap_or(name),
            "{name}: root-child locator must resolve the actual declared fixture type"
        );
        let bounds = h.widget_bounds(id).expect("fixture committed bounds");
        assert!(
            bounds.size.width > 0.0 && bounds.size.height > 0.0,
            "{name}: empty fixture bounds {bounds:?}"
        );
        return (bounds, Some(id));
    }
    if matches!(case.locator, Locator::MountedType) {
        let app = h.app();
        let runtime = app
            .runtime(app.primary_window())
            .expect("mounted fixture runtime");
        let arena = runtime.arena();
        let mut pending = vec![runtime.root().expect("mounted fixture root")];
        let mut seen = std::collections::BTreeSet::new();
        let mut matches = Vec::new();
        while let Some(id) = pending.pop() {
            assert!(
                seen.insert(id.raw().get()),
                "{name}: duplicate node in mounted tree"
            );
            let widget = arena.get(id).expect("live mounted fixture node");
            let full = widget.type_name();
            let head = full.split('<').next().unwrap_or(full);
            if head.rsplit("::").next().unwrap_or(head) == case.observed_type.unwrap_or(name) {
                matches.push(id);
            }
            widget.children(&mut pending);
        }
        assert_eq!(
            matches.len(),
            1,
            "{name}: mounted-type locator needs exactly one node: {matches:?}"
        );
        let id = matches[0];
        let bounds = h
            .widget_bounds(id)
            .unwrap_or_else(|| panic!("{name}: mounted node has no committed bounds"));
        assert!(
            bounds.size.width > 0.0 && bounds.size.height > 0.0,
            "{name}: empty fixture bounds {bounds:?}"
        );
        return (bounds, Some(id));
    }
    let all = h
        .find(openapp_platform::query::Query::label(LABEL))
        .into_ax();
    let by_role = case.role.and_then(|r| {
        h.find(openapp_platform::query::Query::role(r, None))
            .unique_ax()
    });
    let hit = by_role
        .or_else(|| {
            h.find(openapp_platform::query::Query::label(LABEL))
                .unique_ax()
        })
        .unwrap_or_else(|| {
            panic!(
                "{name}: `{LABEL}` must be reachable through the AX tree ({} matches: {:?})",
                all.len(),
                all.iter()
                    .map(|x| (x.node.role, x.bounds))
                    .collect::<Vec<_>>()
            )
        });
    let bounds = hit
        .bounds
        .or_else(|| hit.widget_id().and_then(|id| h.widget_bounds(id)))
        .expect("the probe widget must be laid out");
    (bounds, hit.widget_id())
}

/// Locate an input band independently of the storage-owner pixel rectangle.
/// Typed roster data serves any painted collection; no widget-name branch.
fn input_point(h: &HeadlessHarness<WidgetApp>, case: &Case, owner: Rect) -> Point {
    use crate::style_support::slot_fixtures::PointerTarget;
    match case.pointer_target {
        PointerTarget::Center => center(owner),
        PointerTarget::AxItem { role, label } => {
            let all = h
                .find(openapp_platform::query::Query::label(label))
                .into_ax();
            let hits: Vec<_> = all.iter().filter(|hit| hit.node.role == role).collect();
            assert_eq!(
                hits.len(),
                1,
                "{}: pointer item {label:?}/{role:?} must be unique",
                case.name
            );
            let item = hits[0]
                .bounds
                .expect("pointer item must publish its actual band");
            assert!(
                item.size.width > 0.0 && item.size.height > 0.0,
                "{}: pointer item is empty",
                case.name
            );
            let point = center(item);
            assert!(
                owner.contains(point),
                "{}: pointer item lies outside its storage owner",
                case.name
            );
            point
        }
    }
}

pub(crate) fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Exact-match pixel count of `c` inside `r` (scale factor 1 — logical ==
/// physical). Solid fills rasterize exactly; only anti-aliased edges blend.
fn count_in(h: &mut HeadlessHarness<WidgetApp>, r: Rect, c: Color) -> usize {
    let (w, hgt) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let x0 = r.origin.x.max(0.0) as u32;
    let y0 = r.origin.y.max(0.0) as u32;
    let x1 = ((r.origin.x + r.size.width).ceil() as u32).min(w);
    let y1 = ((r.origin.y + r.size.height).ceil() as u32).min(hgt);
    let row = w as usize * 4;
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = y as usize * row + x as usize * 4;
            if rgba[o] == c.r() && rgba[o + 1] == c.g() && rgba[o + 2] == c.b() {
                n += 1;
            }
        }
    }
    n
}

#[derive(Debug, Default)]
struct Cells {
    /// slot name → sentinel pixel count inside the widget bounds.
    hits: Vec<(&'static str, usize)>,
    /// `base` never showed — the other cells were not read.
    base_missing: bool,
    /// With ONLY `base` set, hovering left the base sentinel in place.
    hover_fallback_silent: bool,
}

/// A declared font-size base must visibly resize nonempty ink. The NONE
/// controls and all 11 rejected targets are still checked; this does not turn
/// absence of supported state targets into success for a supported target.
fn font_raster_counts(case: &Case, build: fn(Cfg) -> Box<dyn Widget>) -> (usize, usize) {
    assert!(
        StyleTarget::all()
            .iter()
            .all(|&target| !(case.supports)(target)),
        "{}: a FontRaster adapter cannot conceal a supported slot",
        case.name
    );
    let mut small = mount(build, Cfg::Plain);
    let small_rect = locate(&small, case);
    {
        let __w606_receiver = &mut small;
        let __w606_position = OUTSIDE;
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
    let small_ink = count_in(&mut small, small_rect, Theme::light().on_background);
    let mut large = mount(build, Cfg::Full);
    let large_rect = locate(&large, case);
    {
        let __w606_receiver = &mut large;
        let __w606_position = OUTSIDE;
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
    let large_ink = count_in(&mut large, large_rect, Theme::light().on_background);
    (small_ink, large_ink)
}

fn drive(case: &Case) -> Cells {
    if let crate::style_support::slot_fixtures::BaseObservation::FontRaster(build) =
        case.base_observation
    {
        let (small, large) = font_raster_counts(case, build);
        let mut cells = Cells {
            base_missing: small == 0 || large <= small,
            ..Cells::default()
        };
        cells.hits.push(("base-font-small", small));
        cells.hits.push(("base-font-large", large));
        return cells;
    }

    let mut cells = Cells::default();

    // ── base / hover / active on one mount ──
    let mut h = mount(case.build, Cfg::Full);
    let r = locate(&h, case);
    assert!(
        !(OUTSIDE.x >= r.origin.x
            && OUTSIDE.x < r.origin.x + r.size.width
            && OUTSIDE.y >= r.origin.y
            && OUTSIDE.y < r.origin.y + r.size.height),
        "{}: the park point must lie outside the widget ({r:?})",
        case.name
    );
    {
        let __w606_receiver = &mut h;
        let __w606_position = OUTSIDE;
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
    let base = count_in(&mut h, r, BASE);
    cells.hits.push(("base", base));
    if base == 0 {
        cells.base_missing = true;
        return cells;
    }
    let point = input_point(&h, case, r);
    {
        let __w606_receiver = &mut h;
        let __w606_position = point;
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
    if (case.supports)(StyleTarget::Hover) {
        cells.hits.push(("hover", count_in(&mut h, r, HOVER)));
    }
    let point = input_point(&h, case, r);
    {
        let __w606_h = &mut h;
        let __w606_pos = point;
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
    if (case.supports)(StyleTarget::Active) {
        cells.hits.push(("active", count_in(&mut h, r, ACTIVE)));
    }
    // Release OFF the widget so no click / toggle / popup fires.
    {
        let __w606_receiver = &mut h;
        let __w606_position = OUTSIDE;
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
        let __w606_input_0 = &mut h;
        let __w606_input_1 = OUTSIDE;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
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
    };
    drop(h);

    // ── focus on a fresh mount: pointer parked, Tab lands on the widget ──
    let mut h = mount(case.build, Cfg::Full);
    let r = locate(&h, case);
    {
        let __w606_receiver = &mut h;
        let __w606_position = OUTSIDE;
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
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if (case.supports)(StyleTarget::Focus) {
        cells.hits.push(("focus", count_in(&mut h, r, FOCUS)));
    }
    drop(h);

    // ── disabled at construction ──
    if !case.no_disabled_builder && (case.supports)(StyleTarget::Disabled) {
        let mut h = mount(case.build, Cfg::FullDisabled);
        let r = locate(&h, case);
        {
            let __w606_receiver = &mut h;
            let __w606_position = OUTSIDE;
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
        cells.hits.push(("disabled", count_in(&mut h, r, DISABLED)));
        drop(h);
    }

    // ── per-slot fallback: base only, then hover ──
    let mut h = mount(case.build, Cfg::BaseOnly);
    let r = locate(&h, case);
    {
        let __w606_receiver = &mut h;
        let __w606_position = OUTSIDE;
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
    let before = count_in(&mut h, r, BASE);
    let point = input_point(&h, case, r);
    {
        let __w606_receiver = &mut h;
        let __w606_position = point;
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
    let after = count_in(&mut h, r, BASE);
    cells.hover_fallback_silent = before > 0 && after == before;
    cells
}

fn drive_all() -> Vec<(&'static str, Cells)> {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        roster().iter().map(|c| (c.name, drive(c))).collect()
    })
}

fn print_report(all: &[(&str, Cells)]) {
    eprintln!("\n── Styleable slots under real input (sentinel pixels inside bounds) ──");
    for (name, cells) in all {
        let row: Vec<String> = cells
            .hits
            .iter()
            .map(|(slot, n)| format!("{slot}={n}"))
            .collect();
        eprintln!(
            "{name:<18} {}{}{}",
            row.join("  "),
            if cells.base_missing {
                "  BASE-MISSING"
            } else {
                ""
            },
            if cells.hover_fallback_silent {
                "  hover-fallback-silent"
            } else {
                ""
            }
        );
    }
    eprintln!();
}

// ─────────────────────────────────────────────────────────────────────────────
// THE VERDICT — RED until every documented slot reaches the pixels.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn every_styleable_slot_reaches_the_pixels_under_real_input() {
    let all = drive_all();
    crate::style_support::census::assert_slots_observed(all.iter().map(|(name, _)| *name));
    print_report(&all);
    let mut offenders: Vec<String> = Vec::new();
    for (name, cells) in &all {
        if cells.base_missing {
            offenders.push(format!(
                "{name}: `.style(base)` never reached the pixels at rest — the \
                 other four slots were not read (a missing base masks them)"
            ));
            continue;
        }
        for (slot, n) in &cells.hits {
            if *n == 0 {
                let how = match *slot {
                    "hover" => "the pointer was moved onto the widget's center",
                    "active" => "the primary button was held down on the widget's center",
                    "focus" => "Tab was pressed from a fresh mount with the pointer parked outside",
                    "disabled" => "the widget was built with `.disabled(true)`",
                    _ => "the widget was at rest",
                };
                offenders.push(format!(
                    "{name}: `.{slot}_style(background)` never reached the pixels \
                     although {how} — the builder is a silent no-op on the real \
                     runtime path (the widget does not feed this pseudo-state into \
                     its `PseudoStates` / slot resolution)"
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} Styleable slot(s) do not reach the pixels (WIDGETS.md \"Convention — \
         Styling\": the five STATES builders are one shared surface on every \
         Styleable widget, resolved by one composition):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The OTHER direction: a slot a widget does not resolve must be REJECTED at
/// the builder. Without this, `Styleable::supports` would be a quiet escape
/// hatch from the sweep above — a widget could drop a slot out of the sweep by
/// reporting `false` and still accept the builder call silently.
#[test]
fn every_unsupported_slot_is_rejected_at_the_builder() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders: Vec<String> = Vec::new();
        for case in roster() {
            for target in STATES {
                if (case.supports)(target) {
                    continue;
                }
                let declare = case.declare;
                let accepted =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| declare(target)))
                        .is_ok();
                if accepted {
                    offenders.push(format!(
                        "{}: `.{}_style(..)` was ACCEPTED although the widget reports it \
                         does not resolve `{}` — a stored-and-ignored declaration",
                        case.name,
                        slot_name(target),
                        slot_name(target)
                    ));
                }
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} unsupported slot(s) accepted instead of rejected:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// REPORT-ONLY: the widget × rejected-slot table — which states each widget
/// does NOT resolve today. This is the styleable-adoption work list; nothing is
/// asserted (whether a widget SHOULD resolve a state is a per-widget design
/// choice).
#[test]
fn report_rejected_slots_per_widget() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        eprintln!("\n── slots each Styleable widget does NOT resolve (rejected at the builder) ──");
        for case in roster() {
            let rejected: Vec<&str> = STATES
                .into_iter()
                .filter(|t| !(case.supports)(*t))
                .map(slot_name)
                .collect();
            eprintln!(
                "{:<18} {}",
                case.name,
                if rejected.is_empty() {
                    "—".to_string()
                } else {
                    rejected.join("  ")
                }
            );
        }
        eprintln!();
    });
}

/// REPORT-ONLY: with only `.style(base)` set, which widgets keep the base
/// fill while hovered. Whether a default pack SHOULD carry a hover fill is a
/// design choice per widget (the text family has none by design), so this
/// arm prints the observation and asserts nothing.
#[test]
fn report_base_only_hover_fallback() {
    let all = drive_all();
    for (name, cells) in &all {
        if cells.hover_fallback_silent {
            eprintln!(
                "{name}: with only `.style(base)` set, hovering keeps the base fill \
                 (the default pack has no hover fill step for this widget)"
            );
        }
    }
}

/// Negative control: an unstyled widget under the identical drive shows no
/// sentinel in any state, so every positive count above is the slot's doing.
#[test]
fn unstyled_control_never_shows_a_sentinel() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let cases = roster();
        let case = cases
            .iter()
            .find(|case| case.name == "Button")
            .expect("Button negative control");
        assert_eq!(case.name, "Button");
        let mut h = mount(case.build, Cfg::Plain);
        let r = locate(&h, case);
        let mut seen = Vec::new();
        {
            let __w606_receiver = &mut h;
            let __w606_position = OUTSIDE;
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
        for (slot, c) in SENTINELS {
            seen.push((slot, "rest", count_in(&mut h, r, c)));
        }
        let point = input_point(&h, case, r);
        {
            let __w606_receiver = &mut h;
            let __w606_position = point;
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
        let point = input_point(&h, case, r);
        {
            let __w606_h = &mut h;
            let __w606_pos = point;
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
        for (slot, c) in SENTINELS {
            seen.push((slot, "pressed", count_in(&mut h, r, c)));
        }
        {
            let __w606_receiver = &mut h;
            let __w606_position = OUTSIDE;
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
            let __w606_input_0 = &mut h;
            let __w606_input_1 = OUTSIDE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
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
        };
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for (slot, c) in SENTINELS {
            seen.push((slot, "focused", count_in(&mut h, r, c)));
        }
        let leaks: Vec<_> = seen.iter().filter(|(_, _, n)| *n > 0).collect();
        assert!(
            leaks.is_empty(),
            "an UNSTYLED Button painted a sentinel color — the sentinels are not \
             unique to the slots: {leaks:?}"
        );
    });
}

#[test]
fn mounted_type_locator_control_requires_one_real_nonempty_node() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut case = roster()
            .into_iter()
            .find(|case| case.name == "Icon")
            .expect("visual-only fixture enrolled");
        assert!(matches!(case.locator, Locator::MountedType));
        let h = mount(case.build, Cfg::Plain);
        let (bounds, id) = locate_hit(&h, &case);
        assert!(id.is_some() && bounds.size.width > 0.0 && bounds.size.height > 0.0);
        let text_case = roster()
            .into_iter()
            .find(|case| case.name == "Text")
            .expect("text fixture enrolled");
        assert!(matches!(text_case.locator, Locator::MountedType));
        let column_case = roster()
            .into_iter()
            .find(|case| case.name == "Column")
            .expect("column fixture enrolled");
        assert!(matches!(column_case.locator, Locator::MountedRootChild));
        let text_h = mount(column_case.build, Cfg::Plain);
        assert!(
            text_h
                .find(openapp_platform::query::Query::label(LABEL))
                .into_ax()
                .len()
                > 1,
            "control retains the column/paragraph label ambiguity"
        );
        let (_, column_id) = locate_hit(&text_h, &column_case);
        let (_, text_id) = locate_hit(&text_h, &text_case);
        assert_ne!(
            column_id, text_id,
            "the style target and its paragraph are distinct nodes"
        );
        let app = text_h.app();
        let runtime = app.runtime(app.primary_window()).unwrap();
        assert_eq!(
            runtime.arena().get(text_id.unwrap()).unwrap().type_name(),
            "Text"
        );
        case.name = "MissingFixtureControl";
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| locate_hit(&h, &case)))
                .is_err()
        );
        case.name = "Icon";
        let duplicates = mount(
            |_| {
                Box::new(
                    column()
                        .child(openapp_widgets::icon(
                            crate::style_support::slot_fixtures::slot_glyph(),
                        ))
                        .child(openapp_widgets::icon(
                            crate::style_support::slot_fixtures::slot_glyph(),
                        )),
                )
            },
            Cfg::Plain,
        );
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| locate_hit(
                &duplicates,
                &case
            )))
            .is_err()
        );
    });
}

#[test]
fn slot_fixture_locators_distinguish_layout_wrapper_and_palette_storage_owner() {
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for name in ["Column", "CommandPalette"] {
            let case = roster().into_iter().find(|case| case.name == name).unwrap();
            let h = mount(case.build, Cfg::Plain);
            let (_, id) = locate_hit(&h, &case);
            let app = h.app();
            let runtime = app.runtime(app.primary_window()).unwrap();
            let arena = runtime.arena();
            let widget = arena.get(id.unwrap()).unwrap();
            let actual = widget
                .type_name()
                .split('<')
                .next()
                .unwrap()
                .rsplit("::")
                .next()
                .unwrap();
            assert_eq!(actual, case.observed_type.unwrap_or(case.name));
            assert_ne!(
                id,
                runtime.root(),
                "fixture location cannot accidentally select the harness root"
            );
        }
    });
}

#[test]
fn typography_fixture_controls_cannot_hide_supported_slots_or_ignore_the_declaration() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut cases = roster();
        let mut observed = 0;
        for case in &mut cases {
            let crate::style_support::slot_fixtures::BaseObservation::FontRaster(build) =
                case.base_observation
            else {
                continue;
            };
            let (small, large) = font_raster_counts(case, build);
            assert!(
                small > 0 && large > small,
                "{}: font declaration must enlarge real ink: {small}/{large}",
                case.name
            );
            // Identical declarations cannot satisfy the positive relation.
            let mut unchanged_a = mount(build, Cfg::Plain);
            let mut unchanged_b = mount(build, Cfg::Plain);
            let a = locate(&unchanged_a, case);
            let b = locate(&unchanged_b, case);
            assert_eq!(
                count_in(&mut unchanged_a, a, Theme::light().on_background),
                count_in(&mut unchanged_b, b, Theme::light().on_background)
            );
            let original = case.supports;
            case.supports = |_| true;
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| font_raster_counts(
                    case, build
                )))
                .is_err(),
                "a supported target must never enter the typography-only adapter"
            );
            case.supports = original;
            observed += 1;
        }
        assert_eq!(
            observed, 2,
            "both source-discovered editor fixtures must run"
        );
    });
}
