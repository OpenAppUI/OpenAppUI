//! **Adversarial-conformance card X — Toolbar overflow recompute
//! mid-interaction (C2 mid-interaction model mutation + C4
//! environment-churn during interaction).**
//!
//! Census cell: `Toolbar × C2 + C4 — overflow recompute while an
//! overflow popup is open or during a resize`.
//!
//! Witness idiom (per the card): *change children / resize while an
//! overflow popup is open; assert the overflow set recomputes without
//! dropping the open popup incoherently.*
//!
//! # What is band-aid-immune here
//!
//! The load-bearing observables are:
//!
//! - `Toolbar::overflow_snapshot()` → `(visible, overflowed,
//!   show_indicator)` — the EXACT tuple `Renderable::layout` /
//!   `__lay_out_children` recompute every layout pass, and the EXACT
//!   `overflowed` index list `Toolbar::open_overflow_popup` iterates
//!   to build the popup `Column`. Reading it back off the arena
//!   (`&dyn Widget` → `&dyn Any` → `&Toolbar`) after a re-layout proves
//!   the overflow membership actually recomputed — not merely that the
//!   process did not crash.
//! - `Runtime::popup_stack_depth()` — proves the open overflow popup is
//!   not dropped / corrupted by the mid-interaction re-layout.
//! - Arena Button census (`type_name() == "Button"`, id > toolbar id) —
//!   proves the mounted popup's real content count equals the snapshot
//!   membership at open time (the popup keys on the recomputed set).
//!
//! # Verdicts (recorded per-cell in the STATUS banner below)
//!
//! The DOCUMENTED oracle (`toolbar.rs` module rustdoc "Overflow
//! algorithm" + `decide_overflow` rustdoc) specifies the recompute
//! ("Every layout pass: measure children + spacings; if `sum > available`
//! pull excess into the overflow popup"). It says NOTHING about the fate
//! of an ALREADY-OPEN `AtPoint`-anchored overflow popup when a later
//! re-layout dissolves or grows the overflow set. Those cells are
//! therefore NO_SPEC — the witness asserts the most defensible coherent
//! behavior and records a doctrine characterization.

#![forbid(unsafe_code)]
// `Signal<T>` is `Copy`; explicit `.clone()` on the capture handles keeps
// the move-into-closure semantics visually obvious (mirrors the sibling
// `v23_p4_13_fix2_*` toolbar witness).
#![allow(clippy::clone_on_copy)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::Runtime;
use openapp_widgets::{button, toolbar, ButtonVariant, CollapsePriority, Toolbar};

use std::num::NonZeroU64;
use std::sync::{Mutex, OnceLock};

// ─────────────────────────────────────────────────────────────────────
// Fixtures / helpers
// ─────────────────────────────────────────────────────────────────────

/// Per-test fresh WindowId counter — mirrors the
/// `v23_p4_13_fix2_*` / `toolbar_overflow.rs::ap11_3_*` shape so each
/// test's per-window Runtime is independent under nextest's parallel run.
fn fresh_window_id() -> WindowId {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let m = COUNTER.get_or_init(|| Mutex::new(9100));
    let mut g = m.lock().expect("counter mutex poisoned");
    let v = *g;
    *g = v.wrapping_add(1);
    WindowId::from_raw(NonZeroU64::new(v.max(1)).expect("non-zero id"))
}

/// Read the toolbar back off the arena and return its live overflow
/// snapshot `(visible, overflowed, show_indicator)`. The `&dyn Widget`
/// → `&dyn Any` upcast (Rust 1.86 `Widget: Any` supertrait) → downcast
/// to the concrete `Toolbar` is the ONLY plumbing required (see
/// `widget.rs::as_any_upcast_tests`). Returns owned Vecs so the arena
/// `Ref` guard drops before the caller mutates the runtime again.
fn overflow_snapshot(runtime: &Runtime, toolbar_id: WidgetId) -> (Vec<usize>, Vec<usize>, bool) {
    let arena = runtime.arena();
    let w = arena
        .get(toolbar_id)
        .expect("toolbar must be present in arena");
    let any = w as &dyn std::any::Any;
    let tb = any
        .downcast_ref::<Toolbar>()
        .expect("arena widget at toolbar_id must downcast to Toolbar");
    tb.overflow_snapshot()
}

/// Count arena widgets whose `type_name()` is `"Button"` AND whose raw
/// id is strictly greater than the toolbar root's id. Because
/// `insert_dyn` inserts a container's children BEFORE the container, the
/// toolbar's INLINE buttons were assigned ids strictly below the toolbar
/// root at build time; the popup's REPLICA buttons are inserted at
/// mount time and therefore get strictly higher ids. So this census is
/// exactly the count of mounted popup-content buttons.
fn popup_content_button_count(runtime: &Runtime, toolbar_id: WidgetId) -> usize {
    let arena = runtime.arena();
    let toolbar_raw = toolbar_id.raw().get();
    // The popup cluster ids sit just above the toolbar cluster; a
    // generous upper bound covers the Column + its Button children.
    let mut count = 0usize;
    for raw in (toolbar_raw + 1)..(toolbar_raw + 256) {
        let id = WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero raw"));
        if let Some(w) = arena.get(id) {
            if w.type_name() == "Button" {
                count += 1;
            }
        }
    }
    count
}

/// Framedump: paint the current runtime tree into a Skia raster surface
/// and write it to the card-X framedump dir. Evidence for the human
/// review — NEVER a substitute for the programmatic assertions above.
fn framedump(runtime: &mut Runtime, w: i32, h: i32, name: &str) {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_paint::{Color, Paint, Painter};

    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("framedump surface allocation");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: w as f32,
                height: h as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    runtime.paint(&mut painter);
    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let snap = surface.image_snapshot();
    let data = snap
        .encode(
            None::<&mut skia_safe::gpu::DirectContext>,
            skia_safe::EncodedImageFormat::PNG,
            None,
        )
        .expect("PNG encode");
    let dir = openapp_platform::headless::dump_dir("adversarial_framedumps/X");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join(name), data.as_bytes()).expect("write framedump png");
}

/// Build + insert a 7-single-char-button toolbar, set it as root.
/// Returns the toolbar root id. Each child is registered via
/// `child_with_popup_builder` so an overflowed child yields a REAL
/// replica Button in the popup `Column` (the content-count observable).
/// Mirrors the `ap11_3_*` fixture geometry: single-char buttons resolve
/// to ~33-35px shaped width under the connected Taffy solve.
fn build_toolbar_with_popup_replicas(runtime: &mut Runtime) -> WidgetId {
    let tb = openapp_widget::build_arena::paint_build(|| {
        let mut t = toolbar().collapse_priority(CollapsePriority::RightToLeft);
        for label in ["A", "B", "C", "D", "E", "F", "G"] {
            let owned = label.to_string();
            t = t.child_with_popup_builder(
                button(label).variant(ButtonVariant::Toolbar),
                move || -> Box<dyn openapp_widget::Widget> {
                    Box::new(button(owned.clone()).variant(ButtonVariant::Toolbar))
                },
            );
        }
        t
    });
    let toolbar_box: Box<dyn openapp_widget::Widget> = Box::new(tb);
    let (toolbar_id, _) = runtime.insert_dyn_scoped(toolbar_box);
    runtime.set_root(toolbar_id);
    toolbar_id
}

// ═════════════════════════════════════════════════════════════════════
// CELL 1 — C4: resize WIDER while the overflow popup is open dissolves
// the overflow set. The recompute must be coherent (all children
// visible, no indicator, empty overflowed) AND the open popup must not
// be dropped incoherently (no panic; popup stack stays well-formed).
// ═════════════════════════════════════════════════════════════════════
#[test]
fn c4_resize_wider_dissolves_overflow_while_popup_open() {
    on_main(|| {
        let mut runtime = Runtime::new(fresh_window_id());
        let toolbar_id = build_toolbar_with_popup_replicas(&mut runtime);

        // ── Phase A: narrow layout forces overflow. ──
        let narrow = 120.0_f32;
        runtime.layout(Size {
            width: narrow,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let (_vis0, over0, ind0) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            ind0 && !over0.is_empty(),
            "[X.C4-wider Phase A] narrow (120px) layout must overflow: \
             indicator={ind0}, overflowed={over0:?}"
        );

        // ── Phase B: open the overflow popup. ──
        let res = {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = narrow;
            let runtime: &mut Runtime = __w606_input_0;
            let bar_width: f32 = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(
                        bar_width - 16.0,
                        Toolbar::stock_bar_height_for_test() * 0.5,
                    ),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            )
        };
        assert_eq!(
            res,
            openapp_widget::EventResult::Handled,
            "[X.C4-wider Phase B] chevron MouseDown must be Handled while overflow is shown"
        );
        runtime.layout(Size {
            width: narrow,
            height: Toolbar::stock_bar_height_for_test(),
        });
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[X.C4-wider Phase B] overflow popup must be mounted (depth 1) before the resize"
        );
        // Re-layout at the narrow width so the popup content lays out,
        // then framedump the BEFORE state (indicator visible + popup).
        runtime.layout(Size {
            width: narrow,
            height: Toolbar::stock_bar_height_for_test(),
        });
        framedump(
            &mut runtime,
            narrow as i32,
            160,
            "cell1_before_narrow_popup_open.png",
        );

        // ── Phase C: THE ADVERSITY — resize WIDER while the popup is
        // open, wide enough that every child fits inline (no overflow). ──
        let wide = 480.0_f32;
        runtime.layout(Size {
            width: wide,
            height: Toolbar::stock_bar_height_for_test(),
        });

        // Oracle 1 (documented recompute): the overflow set recomputes
        // to "everything visible, nothing overflowed, no indicator".
        let (vis1, over1, ind1) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            !ind1 && over1.is_empty(),
            "[X.C4-wider Oracle 1] widening to 480px MUST dissolve overflow: \
             indicator={ind1}, overflowed={over1:?} (documented 'Every layout pass' recompute)"
        );
        assert_eq!(
            vis1.len(),
            7,
            "[X.C4-wider Oracle 1] all 7 children must be visible inline at 480px; got {vis1:?}"
        );

        // The current directional drawer is guarded by the actual trigger's
        // liveness. When widening removes that trigger, the same binding ends.
        let depth_after = runtime.popup_stack_depth();
        assert_eq!(
            depth_after, 0,
            "widening ends the ineligible overflow binding coherently"
        );

        // Framedump the AFTER state: all items inline, with no orphan drawer.
        framedump(
            &mut runtime,
            wide as i32,
            160,
            "cell1_after_wide_overflow_dissolved.png",
        );

        // Oracle 3 (idempotent recompute): re-laying-out AGAIN at the
        // wide width yields the identical no-overflow snapshot — the
        // recompute is a pure function of the current width, not a
        // path-dependent accumulation from the prior narrow pass.
        runtime.layout(Size {
            width: wide,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let (_v2, over2, ind2) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            !ind2 && over2.is_empty(),
            "[X.C4-wider Oracle 3] the widened recompute must be idempotent: indicator={ind2}, \
             overflowed={over2:?}"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
// CELL 2 — C4: resize NARROWER while the overflow popup is open GROWS
// the overflow set. The recompute must remain coherent (indicator still
// on, strictly more children overflowed, visible ⊎ overflowed partition
// still exhaustive) and the open popup must persist.
// ═════════════════════════════════════════════════════════════════════
#[test]
fn c4_resize_narrower_grows_overflow_while_popup_open() {
    on_main(|| {
        let mut runtime = Runtime::new(fresh_window_id());
        let toolbar_id = build_toolbar_with_popup_replicas(&mut runtime);

        // ── Phase A: a MODERATE width overflows only the trailing few. ──
        let moderate = 200.0_f32;
        runtime.layout(Size {
            width: moderate,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let (vis_a, over_a, ind_a) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            ind_a && !over_a.is_empty(),
            "[X.C4-narrower Phase A] moderate (200px) layout must overflow: \
             indicator={ind_a}, overflowed={over_a:?}"
        );
        // Partition sanity: visible ∪ overflowed covers every regular
        // child index exactly once (no index lost or double-counted).
        assert_eq!(
            vis_a.len() + over_a.len(),
            7,
            "[X.C4-narrower Phase A] visible⊎overflowed must partition all 7 children; \
             visible={vis_a:?} overflowed={over_a:?}"
        );

        // ── Phase B: open the popup. ──
        assert_eq!(
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = moderate;
                let runtime: &mut Runtime = __w606_input_0;
                let bar_width: f32 = __w606_input_1;

                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(
                            bar_width - 16.0,
                            Toolbar::stock_bar_height_for_test() * 0.5,
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                )
            },
            openapp_widget::EventResult::Handled,
            "[X.C4-narrower Phase B] chevron MouseDown must be Handled"
        );
        runtime.layout(Size {
            width: moderate,
            height: Toolbar::stock_bar_height_for_test(),
        });
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[X.C4-narrower Phase B] popup must be mounted before the resize"
        );

        // ── Phase C: THE ADVERSITY — resize NARROWER while open. ──
        let tight = 96.0_f32;
        runtime.layout(Size {
            width: tight,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let (vis_c, over_c, ind_c) = overflow_snapshot(&runtime, toolbar_id);

        // Oracle 1: the set GREW — strictly more children overflow at the
        // tighter width (monotone in width per the documented algorithm).
        assert!(
            ind_c,
            "[X.C4-narrower Oracle 1] indicator must stay on at 96px; indicator={ind_c}"
        );
        assert!(
            over_c.len() > over_a.len(),
            "[X.C4-narrower Oracle 1] narrowing must grow the overflow set: \
             was {} ({over_a:?}), now {} ({over_c:?})",
            over_a.len(),
            over_c.len()
        );
        // Oracle 2: partition still exhaustive after the recompute.
        assert_eq!(
            vis_c.len() + over_c.len(),
            7,
            "[X.C4-narrower Oracle 2] visible⊎overflowed must still partition all 7 children \
             after the mid-open recompute; visible={vis_c:?} overflowed={over_c:?}"
        );
        // Oracle 3 (coherence / NO_SPEC): the open popup is not dropped.
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[X.C4-narrower Oracle 3 / NO_SPEC] the mid-open narrowing recompute must not \
             corrupt the popup stack — depth stays 1"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
// CELL 3 — C2: the overflow MEMBERSHIP is the model the popup keys on.
// Prove (a) the mounted popup's real content count equals the snapshot
// `overflowed` membership at open time, and (b) a mid-open resize
// recomputes that membership — i.e. the index list the popup iterates is
// a LIVE recompute, never a frozen/stale set that would mis-key replicas.
// ═════════════════════════════════════════════════════════════════════
#[test]
fn c2_popup_content_matches_recomputed_overflow_membership() {
    on_main(|| {
        let mut runtime = Runtime::new(fresh_window_id());
        let toolbar_id = build_toolbar_with_popup_replicas(&mut runtime);

        // ── Phase A: narrow layout → overflow membership S1. ──
        let narrow = 120.0_f32;
        runtime.layout(Size {
            width: narrow,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let (_v, over1, ind1) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            ind1 && !over1.is_empty(),
            "[X.C2 Phase A] narrow layout must overflow ≥1 child: indicator={ind1}, {over1:?}"
        );

        // ── Phase B: open the popup; its real content must have exactly
        // one replica Button per overflowed (builder-bearing) index. ──
        assert_eq!(
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = narrow;
                let runtime: &mut Runtime = __w606_input_0;
                let bar_width: f32 = __w606_input_1;

                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(
                            bar_width - 16.0,
                            Toolbar::stock_bar_height_for_test() * 0.5,
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                )
            },
            openapp_widget::EventResult::Handled,
            "[X.C2 Phase B] chevron MouseDown must be Handled"
        );
        runtime.layout(Size {
            width: narrow,
            height: Toolbar::stock_bar_height_for_test(),
        });
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[X.C2 Phase B] popup must mount"
        );
        // Lay out so the popup content widgets are realized in the arena.
        runtime.layout(Size {
            width: narrow,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let content_buttons = popup_content_button_count(&runtime, toolbar_id);

        // Oracle 1 (the popup keys on the snapshot membership): every
        // child was registered via `child_with_popup_builder`, so the
        // popup Column carries exactly one replica Button per overflowed
        // index — the content count MUST equal `over1.len()`.
        assert_eq!(
            content_buttons,
            over1.len(),
            "[X.C2 Oracle 1] mounted popup content Button count ({content_buttons}) must equal \
             the overflow snapshot membership |over1|={} it was built from ({over1:?}) — the \
             popup keys on the recomputed `overflowed` index list, not a stale set",
            over1.len()
        );

        // ── Phase C: THE ADVERSITY — resize NARROWER while the popup is
        // open. The membership the popup iterates recomputes live. ──
        let tighter = 96.0_f32;
        runtime.layout(Size {
            width: tighter,
            height: Toolbar::stock_bar_height_for_test(),
        });
        let (_v2, over2, ind2) = overflow_snapshot(&runtime, toolbar_id);

        // Oracle 2 (live recompute, no frozen model): the membership the
        // toolbar would hand a FRESH popup grew — proving the overflow
        // "model" is not frozen at first-open. (The already-mounted popup
        // is an independent snapshot; a re-open would reflect `over2`.)
        assert!(
            ind2 && over2.len() > over1.len(),
            "[X.C2 Oracle 2] mid-open narrowing must recompute a strictly larger membership: \
             was {} ({over1:?}), now {} ({over2:?})",
            over1.len(),
            over2.len()
        );
        // Oracle 3 (no stale-index corruption): every index in the
        // recomputed overflow set is a valid child index [0,7) — a torn
        // recompute could emit an out-of-range or duplicated index.
        let mut seen = std::collections::BTreeSet::new();
        for &idx in &over2 {
            assert!(
                idx < 7,
                "[X.C2 Oracle 3] recomputed overflow index {idx} out of range [0,7): {over2:?}"
            );
            assert!(
                seen.insert(idx),
                "[X.C2 Oracle 3] recomputed overflow set has a duplicate index {idx}: {over2:?}"
            );
        }
        // Oracle 4 (coherence): the open popup persists across the churn.
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[X.C2 Oracle 4 / NO_SPEC] the open popup must persist coherently across the \
             mid-open membership recompute — depth stays 1"
        );
    });
}
