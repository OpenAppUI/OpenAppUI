//! WITNESS BATTERY — arena-severance blast radius for **`DateTimePicker`**
//! (architectural_debt.md Entry 1).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE SEVERANCE, AND WHY DateTimePicker'S SHAPE NARROWS ITS BLAST RADIUS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `DateTimePicker` is a severer of the same class as `Dialog`: it keeps its two
//! halves INLINE (owned by value — `date_half: DatePicker`, `time_half:
//! TimePicker`), paints them by calling `self.date_half.paint(..)` /
//! `self.time_half.paint(..)` directly (`date_time_picker.rs:436-437`), and keeps
//! a deliberately EMPTY `children()` (`date_time_picker.rs:500-506`) with the
//! default no-op `register_children`. So NEITHER half is ever handed to
//! `WidgetArena::insert_dyn` — neither half enters the per-window arena, neither
//! half mints a canonical `WidgetId`, and every arena-keyed hook is severed for
//! them.
//!
//! BUT `DateTimePicker` is NOT a generic `Dialog<C: Widget>` — it takes NO
//! arbitrary user content. Its constructor is `DateTimePicker::new(Signal<DateTime>)`
//! and it hosts a FIXED, specialized payload (one `DatePicker` + one `TimePicker`).
//! That changes which recipe hooks even APPLY:
//!
//!   • RENDER baseline ....... APPLICABLE — witnessed GREEN (halves paint inline).
//!   • ARENA-REACHABILITY .... APPLICABLE — witnessed RED (halves never registered).
//!   • NESTED-POPUP-MOUNT .... APPLICABLE — the DatePicker half's calendar popup is
//!                             the concrete arena-keyed hook the recipe flags for
//!                             this composite. Witnessed GREEN — see below.
//!
//!   • REACTIVE-SWAP ......... INAPPLICABLE-by-shape → RUNNABLE N/A pin (HOOK 4,
//!     GREEN). There is NO arbitrary-Widget injection point, so a
//!     `dynamic()`/`for_each` can never become the body of a `DateTimePicker`. The
//!     composite is DELIBERATELY not a reactive node (`date_time_picker.rs:39-48`);
//!     its halves are self-managing over projected signals. The
//!     reactive-swap-through-a-severer failure mode (mint-in-register_children
//!     never fires → blank + never swaps) simply cannot arise — there is no
//!     `Dynamic` node to sever. Pinned by a LIVE arena walk (finds no `Dynamic`
//!     node) paired with a bare-`dynamic` positive control that DOES
//!     register + swap — an honest N/A, not a faked green.
//!   • SELF-REPAINT (own_id) . INAPPLICABLE-by-shape → RUNNABLE N/A pin (HOOK 5,
//!     GREEN). Neither `DatePicker` nor `TimePicker` overrides `widget_id_sink` —
//!     they repaint REACTIVELY (a half-edit writes its bound signal: `DatePicker`
//!     day-click `selected.set`, `TimePicker` `value.set`), and the composite
//!     subscribes to the combined value via `self.selected.get()` in its own
//!     `paint`. There is no `own_id` self-repaint id to bind, hence none to sever.
//!     Pinned by reading both halves' `widget_id_sink` (`None`) paired with a
//!     `RepaintProbe` positive control that DOES bind own_id at insert. (Contrast
//!     SceneView, which DOES use `own_id` and WAS severed by its non-registering
//!     wrapper.)
//!   • TEXT-MODEL ............ INAPPLICABLE-by-shape → RUNNABLE N/A pin (HOOK 6,
//!     GREEN). Neither half is a `TextField`/`TextArea`; neither registers a
//!     `TextModel`. No injection point for one either. Nothing to register →
//!     nothing to sever. Pinned by a LIVE `text_registry().count()` delta of ZERO
//!     for the composite, paired with a bare-`text_field` positive control that
//!     DOES grow it (so the registry read is live, not a no-op).
//!   • FINDABLE (Cmd+F) ...... INAPPLICABLE-by-shape → RUNNABLE N/A pin (HOOK 7,
//!     GREEN). Neither half is `Findable` (they are not text fields); no arbitrary
//!     content to make findable. Pinned by the composite root NOT being
//!     `is_widget_findable`, paired with a bare-`text_field` positive control that
//!     IS findable.
//!   • DROP-TARGET ........... INAPPLICABLE-by-shape → RUNNABLE N/A pin (HOOK 8,
//!     GREEN). Neither half is a `DropTarget`; no arbitrary content to accept a
//!     drop. Pinned by the composite root carrying no erased `DragPayload` target,
//!     paired with a `DropProbe` positive control that DOES register + routes an
//!     invoked erased drop to its `on_drop` handler (the behav_s43 idiom).
//!
//! NET: the composite hand-bridges the two arena services it actually needs —
//! PAINT (it paints both halves inline) and EVENTS (it hit-tests cached rects and
//! forwards `handle` to the half under the cursor) — so RENDER and even the date
//! half's calendar-popup mount SURVIVE the severance. The IRREDUCIBLE severance
//! that remains is that the halves have NO independent arena identity: they are
//! unreachable in the live `children()` walk (HOOK 2, RED), which in turn means
//! they contribute no independent accessibility nodes, are invisible to focus
//! traversal / Cmd+F / the drop registry, and would be invisible to any future
//! arena-keyed subsystem the composite does not manually bridge. That RED is the
//! acceptance gate for arena-migrating the halves.
//!
//! Every verdict below is read off the LIVE arena / real popup stack / real paint
//! ops (band-aid-immune), on the `common::on_main` single-worker serializer (the
//! signals runtime is main-thread-pinned via `assert_main_thread`). Each subject
//! is paired with a NON-VACUITY CONTROL that mounts the SAME child DIRECTLY as the
//! app root, so a RED in the subject is attributable to the wrapper, not harness
//! misuse. DO NOT `#[ignore]`, weaken, or invert the RED — it flips green when the
//! halves are arena-migrated (register_children drains them into the arena).

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::Cell;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{
    dynamic, Dynamic, EventCtx, EventResult, PaintCtx, Renderable, Runtime, Widget, WidgetApp,
    WidgetArena,
};
use openapp_widgets::{
    container, date_picker, date_time_picker, text, text_field, time_picker, CalendarDate,
    DateTime, DateTimePicker, DragPayload, TextField, Time,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// ── Shared seeds + geometry ─────────────────────────────────────────────────

/// A valid, in-range civil date (April 2026 — the month the sibling p63 picker
/// witnesses use), so the `DatePicker` trigger label formats cleanly.
fn seed_date() -> CalendarDate {
    CalendarDate::from_ymd(2026, 4, 15)
}
fn seed_time() -> Time {
    Time::from_hms(9, 30, 0)
}
fn seed_dt() -> DateTime {
    DateTime::new(seed_date(), seed_time())
}

/// Paint bounds wide enough that BOTH halves get a non-zero rect (the date half
/// clamps to [120, 220]; the time half takes the remainder + gap).
const RENDER_BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 400.0,
            height: 40.0,
        },
    };

/// A window comfortably hosting the composite + a dropped calendar popup.
const POPUP_WINDOW: Size = Size {
    width: 400.0,
    height: 320.0,
};

// ── Live-arena walk helper (generalized from the reference witness
//    `behav_dialog_reactive_content_severed.rs:99-129` `find_dynamic`). ────────
fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

// ── N/A-pin scaffolding (mirrors the FontPicker / InlineFilePicker batteries) ──

/// Distinct per-runtime window id for the `Runtime`-driven N/A pins.
fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Install the text-model + Findable registry factories once per binary so the
/// `register_text_model` / `register_findable` hooks resolve a REAL registry at
/// `insert_dyn` time (the `count()` / `is_widget_findable` observables read the
/// no-op registry otherwise). Runs on the singleton `common::on_main` worker.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// The `type_name()` of the `Dynamic` node's single child (the swapped leaf).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(rt.arena().get(child)?.type_name())
}
// ── Minimal probes: the POSITIVE CONTROLS for the capability N/A pins. Both are
//    real arena widgets (leaf defaults for children / register_children). ───────

/// A concrete `DropTarget<DragPayload>` leaf (positive control for the drop-target
/// N/A pin). The erased registration is inlined directly in `register_drop_targets`
/// (the canonical body per `widget.rs`), so no `impl DropTarget` block is needed.
/// The erased drop-target closure shapes `register_drop_target_erased` takes.
type CanAccept = Rc<dyn Fn(&dyn Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool>;
type OnEnter = Rc<dyn Fn(&dyn Any)>;

struct DropProbe {
    dropped: Rc<Cell<bool>>,
}

impl Renderable for DropProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DropProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "DropProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let flag = self.dropped.clone();
        let handler: Rc<dyn Fn(DragPayload, openapp_geo::space::Point<openapp_geo::space::Local>)> =
            Rc::new(move |_p, _pos| flag.set(true));
        let can_accept: CanAccept = Rc::new(|_a, _pos| true);
        let on_enter: OnEnter = Rc::new(|_a| {});
        let on_leave: Rc<dyn Fn()> = Rc::new(|| {});
        mount.drop_target({
            let handler = handler;
            let accept = can_accept;
            let enter = on_enter;
            let leave = on_leave;
            openapp_widget::DropDecl::new(move |value: DragPayload, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        });
    }
}

/// A leaf that DOES declare a `widget_id_sink` (positive control for the
/// self-repaint / own_id N/A pin). The arena writes the canonical id into the
/// shared cell at insert (`arena.rs:1519-1520`).
struct RepaintProbe {
    own_id: openapp_widget::IdPublication,
}

impl Renderable for RepaintProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RepaintProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "RepaintProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.own_id);
    }
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 1 — RENDER baseline · expected GREEN (severance is SPECIFIC, not total)
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (DateTimePicker works). **RECONCILED at phase7.3 `p7-3-13`
/// (the arena-sole-owner migration), per the INDEX Characterization-GREEN
/// obligations table:** re-homed from a DIRECT `paint_into_mock` (which
/// pre-migration exercised the inline severance shortcut) to a
/// RUNTIME-MOUNTED paint — `insert_dyn` + `set_root` + `runtime.layout` +
/// `runtime.paint(&mut MockPainter)` — so the halves paint UNDER THEIR OWN
/// ARENA IDS through the real `paint_subtree` walk at the `structural_placement`
/// date|time split. The ≥1-paragraph observable is unchanged, but it now holds
/// through the REAL mounted paint path: a mis-placed / zero-rect placement
/// re-REDs it. (AP#18 note: while the coexistence dual-mode fallback remains —
/// ADR §10.5, retired at `p7-3-04b`/`p7-3-06a` — a bare drain revert falls
/// back to the pre-drain INLINE paint branch, so THIS baseline alone stays
/// green on that revert; the HOOK 2 reachability red + the HOOK 6/7/8 re-pins
/// carry that revert's RED signal.)
#[test]
fn date_time_picker_halves_render_inline() {
    let paragraphs = on_main(|| {
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dtp =
            openapp_widget::build_arena::paint_build(|| date_time_picker(Signal::new(seed_dt())));
        let mut runtime = Runtime::new(wid(9501));
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(dtp));
        runtime.set_root(id);
        runtime.layout(RENDER_BOUNDS.size);
        let mut mock = openapp_paint::test_support::mock::MockPainter::new();
        runtime.paint(&mut mock);
        mock.paragraph_calls().count()
    });
    assert!(
        paragraphs >= 1,
        "RENDER baseline (runtime-mounted, phase7.3 p7-3-13): a MOUNTED \
         `DateTimePicker` must paint its two arena-resident halves through the \
         runtime paint-walk under their own ids (the DatePicker trigger label + \
         the TimePicker H/M segments emit `DrawParagraph`s). Got {paragraphs} \
         paragraph ops. Zero means the halves' registration or their \
         structural_placement split regressed."
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME child (a `DatePicker`) painted
/// DIRECTLY emits its trigger-label paragraph, proving the paint harness works.
#[test]
fn date_time_picker_control_bare_date_picker_renders() {
    let paragraphs = on_main(|| {
        let dp = date_picker(Signal::new(Some(seed_date())));
        let mock = paint_into_mock(&dp, RENDER_BOUNDS);
        mock.paragraph_calls().count()
    });
    assert!(
        paragraphs >= 1,
        "control: a bare `DatePicker` painted directly must emit its trigger-label \
         paragraph (harness sanity). Got {paragraphs}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 2 — ARENA-REACHABILITY · expected RED (the headline severance)
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severance bug). The two halves must be reachable in the live
/// arena `children()` walk from the composite root — a screen reader, focus
/// traversal, Cmd+F, and every other arena-keyed subsystem depend on it. They are
/// NOT: `DateTimePicker::children()` is empty and there is no `register_children`,
/// so neither `DatePicker` nor `TimePicker` ever entered the arena. RED here at
/// HEAD; flips green when the halves are arena-migrated. DO NOT weaken/`#[ignore]`.
#[test]
fn date_time_picker_halves_registered_in_arena() {
    let (root_is_dtp, date_found, time_found) = on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(date_time_picker(Signal::new(seed_dt()))));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root = rt.root().expect("root mounted");
        let root_is_dtp = rt.arena().get(root).map(|w| w.type_name()) == Some("DateTimePicker");
        let date_found = {
            // mounted: inspect registration reachability independently of layout and visibility.
            rt.find(
                openapp_platform::query::Query::type_name("DatePicker")
                    .in_subtree(root)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some();
        let time_found = {
            // mounted: inspect registration reachability independently of layout and visibility.
            rt.find(
                openapp_platform::query::Query::type_name("TimePicker")
                    .in_subtree(root)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some();
        (root_is_dtp, date_found, time_found)
    });

    // Attribution anchor: the composite ITSELF is the registered root, so a RED
    // below is specific to its SEVERED halves — not a mount failure.
    assert!(
        root_is_dtp,
        "sanity: the `DateTimePicker` composite itself IS the registered arena root"
    );
    assert!(
        date_found && time_found,
        "SEVERANCE BUG: the `DatePicker` (found={date_found}) and `TimePicker` \
         (found={time_found}) halves are not reachable in the live arena. \
         `DateTimePicker::children()` is empty and there is no `register_children`, \
         so neither half was handed to `WidgetArena::insert_dyn` — neither has a \
         canonical `WidgetId`, so they are invisible to the accessibility tree, \
         focus traversal, Cmd+F, and the drop registry. FIX: register the halves \
         into the arena (drain them in `register_children` + position them via a \
         Taffy contribution) instead of inline-painting them."
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME child (a `DatePicker`) mounted
/// DIRECTLY as the app root IS reachable in the arena, proving the walk + harness
/// work, so the RED above is attributable to the `DateTimePicker` wrapper.
#[test]
fn date_time_picker_control_bare_date_picker_in_arena() {
    let found = on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(date_picker(Signal::new(Some(seed_date())))));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root = rt.root().expect("root mounted");
        {
            // mounted: inspect registration reachability independently of layout and visibility.
            rt.find(
                openapp_platform::query::Query::type_name("DatePicker")
                    .in_subtree(root)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some()
    });
    assert!(
        found,
        "control: a bare `DatePicker` mounted as the app root MUST be reachable in \
         the arena (harness sanity)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 3 — NESTED-POPUP-MOUNT · expected GREEN (composite forwarding survives it)
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (DateTimePicker works — the composite compensates). The recipe
/// flags "nested popup mount" as the date half's arena-keyed hook. It is NOT
/// severed here: the composite paints the date half inline (priming its
/// `trigger_bounds`) and FORWARDS the `MouseDown` (with the live `EventCtx` that
/// carries the popup-mount queue) to `DatePicker::handle`, which calls
/// `ctx.mount_popup(..)`. So clicking the date half DOES mount its `CalendarView`
/// popup (`popup_stack_depth` 0 -> 1) despite the half being absent from the
/// arena. This documents that severance is PARTIAL for this composite: the
/// hand-bridged paint+event services keep popup-mount alive, like RENDER.
#[test]
fn date_time_picker_date_half_popup_mounts_on_click() {
    let (pre, date_rect, post) = on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(date_time_picker(Signal::new(seed_dt()))));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = POPUP_WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // layout + paint so the composite caches the half rects

        let pre = popup_depth(&harness);

        // Read the date half's cached hit rect the composite painted (the halves
        // are NOT in the arena, so `bounds_snapshot_for_test` would not carry it —
        // reach it through the composite's own `*_for_test` seam).
        let date_rect = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root = rt.root().expect("root mounted");
            let arena_ref = rt.arena();
            let dtp = (arena_ref.get(root).expect("root widget") as &dyn std::any::Any)
                .downcast_ref::<DateTimePicker>()
                .expect("root is a DateTimePicker");
            dtp.date_half_rect_for_test()
        };

        let pos = openapp_geo::space::Point::new(
            date_rect.origin.x + date_rect.size.width * 0.5,
            date_rect.origin.y + date_rect.size.height * 0.5,
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // drain the deferred mount queue through a paint pass

        (pre, date_rect, popup_depth(&harness))
    });

    assert_eq!(pre, 0, "pre: no popup before the click");
    assert!(
        date_rect.size.width > 1.0 && date_rect.size.height > 1.0,
        "sanity: the composite must have painted a non-zero date-half hit rect \
         (got {date_rect:?}) — a zero rect would route the click nowhere and make \
         the mount assertion vacuous"
    );
    assert_eq!(
        post, 1,
        "clicking the date half must mount its `CalendarView` popup \
         (popup_stack_depth 0 -> 1). The composite forwards the event to \
         `DatePicker::handle` with the live popup-mount queue, so this arena-keyed \
         hook SURVIVES the severance via manual forwarding."
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME child (a `DatePicker`) mounted
/// DIRECTLY as the app root mounts its calendar popup on a trigger click, proving
/// the popup-mount + dispatch harness works.
#[test]
fn date_time_picker_control_bare_date_picker_popup_mounts() {
    let (pre, post) = on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(date_picker(Signal::new(Some(seed_date())))));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = POPUP_WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let pre = popup_depth(&harness);

        // A `DatePicker`'s hit area is its full painted bounds (`date_picker.rs:379`),
        // so the root-bounds center lands in the trigger.
        let center = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root = rt.root().expect("root mounted");
            let r = rt
                .bounds_for_test_support()
                .get(root)
                .expect("root bounds present after layout");
            openapp_geo::space::Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            )
        };
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: center,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        (pre, popup_depth(&harness))
    });

    assert_eq!(pre, 0, "control pre: no popup before the click");
    assert_eq!(
        post, 1,
        "control: a bare `DatePicker`'s trigger click mounts its calendar popup \
         (popup_stack_depth 0 -> 1) — harness sanity for the mount path"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 4 — REACTIVE-SWAP (N/A by shape → no injected Dynamic node)  exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — N/A CHARACTERIZATION (runnable pin, not prose). The classic
/// reactive-swap severance (a `dynamic`/`for_each` body that never registers →
/// never mints → never swaps) has NO VICTIM here: `DateTimePicker` takes no
/// arbitrary content and injects no `Dynamic` node (its halves are self-managing
/// over projected signals, `date_time_picker.rs:39-48`). So the live arena walk
/// from the composite root finds NO `Dynamic` node that severance could have
/// stranded. The POSITIVE CONTROL below proves reactive-swap works in general, so
/// this `None` is by-shape, not a broken harness.
#[test]
fn date_time_picker_reactive_swap_not_applicable() {
    let has_dynamic = on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(date_time_picker(Signal::new(seed_dt()))));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root = rt.root().expect("root mounted");
        {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some()
    });
    assert!(
        !has_dynamic,
        "REACTIVE-SWAP N/A: `DateTimePicker` holds no `Dynamic` node (no \
         arbitrary content-injection point; its halves are self-managing over \
         projected signals), so there is no reactive subtree for the \
         arena-severance to strand. This hook manifests only for content-injecting \
         severers like Dialog."
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. A bare `dynamic` mounted DIRECTLY
/// registers into the arena AND swaps its child leaf type on a signal flip,
/// proving reactive-swap WORKS in general (so its absence in the picker is by
/// design, not harness failure).
#[test]
fn date_time_picker_control_bare_dynamic_swaps() {
    let (found, type_before, type_after) = on_main(|| {
        let key = Signal::new(0i32);
        let node = {
            let key = key.clone();
            move || {
                WidgetApp::root(dynamic(key.clone(), (), |k: &i32, _| -> Box<dyn Widget> {
                    match *k {
                        0 => Box::new(container()),
                        _ => Box::new(text("swapped")),
                    }
                }))
            }
        };
        let app = WidgetApp::new(node);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root = rt.root().expect("root mounted");
        let nid = {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root)
                    .mounted(),
            )
            .first()
            .copied()
        };
        let found = nid.is_some();
        let (tb, ta) = match nid {
            Some(nid) => {
                let tb = dynamic_child_type(rt, nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(rt, nid);
                (tb, ta)
            }
            None => (None, None),
        };
        (found, tb, ta)
    });
    assert!(
        found,
        "control: a bare dynamic must register into the arena"
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "control: initial arm (key=0)"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "control: a bare dynamic swaps Container -> Text on a signal flip — \
         reactive-swap works; the picker simply holds no reactive node."
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 5 — SELF-REPAINT (N/A by shape → own_id hook absent)         exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — N/A CHARACTERIZATION (runnable pin). The own_id self-repaint
/// hook (`widget_id_sink` → `own_id` bound at `arena.rs:1519-1520`, the SceneView
/// mechanism) is STRUCTURALLY ABSENT from both halves: neither `DatePicker` nor
/// `TimePicker` overrides `widget_id_sink` (both return the `None` default) —
/// they repaint REACTIVELY (a half-edit writes its bound signal). So there is no
/// own_id binding to sever. The POSITIVE CONTROL (a `RepaintProbe` that DOES
/// declare a `widget_id_sink`) proves the arena binding path is live, so the
/// halves' `None` is a genuine capability absence, not a dead binder.
#[test]
fn date_time_picker_self_repaint_own_id_hook_absent() {
    let (date_sink_none, time_sink_none) = on_main(|| {
        let dp = date_picker(Signal::new(Some(seed_date())));
        let tp = time_picker(Signal::new(seed_time()));
        (
            {
                let _ = dp;
                !declares_identity_publication(
                    include_str!("../../src/date_picker.rs"),
                    "DatePicker",
                )
            },
            {
                let _ = tp;
                !declares_identity_publication(
                    include_str!("../../src/time_picker.rs"),
                    "TimePicker",
                )
            },
        )
    });
    assert!(
        date_sink_none,
        "the `DatePicker` half declares no `widget_id_sink` — the own_id \
         self-repaint hook is structurally absent (nothing for the arena to bind, \
         so nothing severance can break here); its reactivity is signal-driven"
    );
    assert!(
        time_sink_none,
        "the `TimePicker` half declares no `widget_id_sink` either — its \
         reactivity is signal-driven (a half-edit writes its bound signal), not \
         own_id self-repaint, so severance costs it no self-repaint id"
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. A `RepaintProbe` that DOES declare a
/// `widget_id_sink`, mounted directly, has its `own_id` bound to its arena id at
/// insert (`arena.rs:1519-1520`) — proving the binding path is live, so the
/// halves' absent sink above is a genuine by-shape capability gap.
#[test]
fn date_time_picker_control_repaint_probe_binds_own_id() {
    let (bound, probe_id) = on_main(|| {
        let sink = openapp_widget::IdPublication::new();
        let probe = RepaintProbe {
            own_id: sink.clone(),
        };
        let mut runtime = Runtime::new(wid(9505));
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(probe));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        (sink.read_only().peek(), id)
    });
    assert_eq!(
        bound,
        Some(probe_id),
        "control: a widget that DOES declare a `widget_id_sink` must bind its \
         own_id to its arena id at insert (arena.rs:1519-1520) — proving the \
         binding path the halves never use is live"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 6 — TEXT-MODEL (N/A by shape → no editable field)            exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — N/A CHARACTERIZATION (runnable pin). The text-model hook
/// (`register_text_model` growing the window `TextModelRegistry`, `arena.rs:1465`)
/// is N/A: neither half is a `TextField`/`TextArea`, so inserting the composite
/// grows the registry by ZERO. The POSITIVE CONTROL (a real `text_field`) grows
/// it — proving the hook + installed factory are live, so the composite's
/// zero-delta is a genuine capability absence, not a dead registry. The severance
/// itself is subsumed by HOOK 2 (the halves are not arena-reachable), re-pinned
/// here.
#[test]
fn date_time_picker_text_model_not_applicable() {
    let (base, after_field, after_picker, date_reachable, time_reachable) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9506));
        let base = runtime.arena().text_registry().count();

        // Positive control: a real text_field registers a text-model.
        let tf: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
            openapp_text::GapBuffer::from("hi".to_string()),
        ))
        .build();
        let (_tf_id, _h1) = runtime.insert_dyn_scoped(Box::new(tf));
        let after_field = runtime.arena().text_registry().count();

        // Capability absence: the composite registers NO text-model.
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dtp =
            openapp_widget::build_arena::paint_build(|| date_time_picker(Signal::new(seed_dt())));
        let (dtp_id, _h2) = runtime.insert_dyn_scoped(Box::new(dtp));
        let after_picker = runtime.arena().text_registry().count();

        // Reachability re-pin (HOOK 2, RECONCILED at phase7.3 `p7-3-13`): the
        // halves ARE arena-reachable post-migration.
        let date_reachable = {
            // mounted: inspect registration reachability independently of layout and visibility.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("DatePicker")
                        .in_subtree(dtp_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some();
        let time_reachable = {
            // mounted: inspect registration reachability independently of layout and visibility.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("TimePicker")
                        .in_subtree(dtp_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some();

        (
            base,
            after_field,
            after_picker,
            date_reachable,
            time_reachable,
        )
    });

    assert!(
        after_field > base,
        "positive control: inserting a real text_field must grow the text-model \
         registry ({base} -> {after_field}) — proves the hook + factory are live"
    );
    assert_eq!(
        after_picker, after_field,
        "N/A-by-shape: neither half is a text-model widget, so inserting the \
         `DateTimePicker` adds nothing to the text registry (stayed {after_field}); \
         the composite carries no text-model to sever"
    );
    assert!(
        date_reachable && time_reachable,
        "reachability re-pin (HOOK 2, reconciled at phase7.3 p7-3-13): the \
         arena-migrated halves must BOTH be reachable via the live children() \
         walk (date={date_reachable} time={time_reachable}) — the capability \
         clause above stays N/A-by-shape (a reachable DatePicker/TimePicker \
         still carries no TextModel), but reachability itself is now wired"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 7 — FINDABLE (N/A by shape → composite is not Findable)      exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — N/A CHARACTERIZATION (runnable pin). The Cmd+F findable hook
/// (`register_findable` → `FindableRegistry`, `arena.rs:1490-1496`) is N/A:
/// `DateTimePicker` impls no `Findable` and neither half is a findable text
/// widget, so the composite root is not `is_widget_findable`. The POSITIVE CONTROL
/// (a real `text_field`) IS findable — proving the registry is live, so the
/// composite's `false` is a genuine capability absence. Severance is subsumed by
/// HOOK 2 (re-pinned via reachability).
#[test]
fn date_time_picker_findable_not_applicable() {
    let (field_findable, picker_findable, date_reachable, time_reachable) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9507));

        // Positive control: a real text_field IS findable.
        let tf: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
            openapp_text::GapBuffer::from("hello".to_string()),
        ))
        .build();
        let (tf_id, _h1) = runtime.insert_dyn_scoped(Box::new(tf));

        // Capability absence: the composite is NOT findable.
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dtp =
            openapp_widget::build_arena::paint_build(|| date_time_picker(Signal::new(seed_dt())));
        let (dtp_id, _h2) = runtime.insert_dyn_scoped(Box::new(dtp));

        let field_findable = runtime
            .arena()
            .findable_registry()
            .is_widget_findable(tf_id);
        let picker_findable = runtime
            .arena()
            .findable_registry()
            .is_widget_findable(dtp_id);
        let date_reachable = {
            // mounted: inspect registration reachability independently of layout and visibility.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("DatePicker")
                        .in_subtree(dtp_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some();
        let time_reachable = {
            // mounted: inspect registration reachability independently of layout and visibility.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("TimePicker")
                        .in_subtree(dtp_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some();
        (
            field_findable,
            picker_findable,
            date_reachable,
            time_reachable,
        )
    });

    assert!(
        field_findable,
        "positive control: a real text_field inserted via insert_dyn must register \
         as Findable — proves the Findable registry + factory are live"
    );
    assert!(
        !picker_findable,
        "N/A-by-shape: `DateTimePicker` impls no `Findable` and neither half is a \
         findable text widget, so the composite root is not findable — there is no \
         findable registration to sever"
    );
    assert!(
        date_reachable && time_reachable,
        "reachability re-pin (HOOK 2, reconciled at phase7.3 p7-3-13): the \
         arena-migrated halves must BOTH be reachable via the live children() \
         walk (date={date_reachable} time={time_reachable}) — the `!findable` \
         capability clause above stays N/A-by-shape, but reachability itself is \
         now wired"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 8 — DROP-TARGET (N/A by shape → no drop target)              exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — N/A CHARACTERIZATION (runnable pin). The drop-target hook
/// (`register_drop_targets` → erased drop registry, `arena.rs:1548-1554`) is N/A:
/// `DateTimePicker` overrides no `register_drop_targets` and neither half is a
/// `DropTarget`, so the composite root registers no `DragPayload` sidecar. The
/// POSITIVE CONTROL (a minimal `DropProbe` that DOES register + fires on an
/// invoked erased drop — the behav_s43 idiom) proves the erased-registry seam is
/// live, so the composite's absence is genuine. Severance is subsumed by HOOK 2
/// (re-pinned via reachability over the same bare `WidgetArena`).
#[test]
fn date_time_picker_drop_target_not_applicable() {
    let (probe_registered, probe_fired, picker_registered, date_reachable, time_reachable) =
        on_main(|| {
            let mut arena = WidgetArena::new();

            // Positive control: a real DropTarget<DragPayload> leaf registers + fires.
            let dropped = Rc::new(Cell::new(false));
            let probe = DropProbe {
                dropped: dropped.clone(),
            };
            let (probe_id, _h1) = arena.insert_dyn(Box::new(probe));
            let probe_registered = arena.has_drop_target::<DragPayload>(probe_id);
            let _ = arena.invoke_drop_target::<DragPayload>(
                probe_id,
                DragPayload::new(vec![PathBuf::from("notes.md")]),
                openapp_geo::space::Point::new(1.0, 1.0),
            );
            let probe_fired = dropped.get();

            // Capability absence: the composite registers NO drop target.
            // p7-3-06a: pending-mode session — preserves the value-box pending
            // construction these pins characterize (ADR §10.5 class).
            let dtp = openapp_widget::build_arena::paint_build(|| {
                date_time_picker(Signal::new(seed_dt()))
            });
            let (dtp_id, _h2) = arena.insert_dyn(Box::new(dtp));
            let picker_registered = arena.has_drop_target::<DragPayload>(dtp_id);

            // Reachability re-pin (HOOK 2, RECONCILED at phase7.3 `p7-3-13`):
            // the halves ARE arena-reachable post-migration (the drain fires
            // at insert_dyn even on a bare WidgetArena).
            let date_reachable = {
                // Constructor-only fixture: pin the declared owned child edge directly.
                let mut registered = Vec::new();
                arena.structural_children(dtp_id, &mut registered);
                registered.into_iter().find(|child| {
                    arena
                        .get(*child)
                        .is_some_and(|widget| widget.type_name() == "DatePicker")
                })
            }
            .is_some();
            let time_reachable = {
                // Constructor-only fixture: pin the declared owned child edge directly.
                let mut registered = Vec::new();
                arena.structural_children(dtp_id, &mut registered);
                registered.into_iter().find(|child| {
                    arena
                        .get(*child)
                        .is_some_and(|widget| widget.type_name() == "TimePicker")
                })
            }
            .is_some();

            (
                probe_registered,
                probe_fired,
                picker_registered,
                date_reachable,
                time_reachable,
            )
        });

    assert!(
        probe_registered && probe_fired,
        "positive control: a concrete DropTarget<DragPayload> leaf must register an \
         erased sidecar (registered={probe_registered}) and route an invoked drop \
         to its handler (fired={probe_fired}) — proves the drop-registry seam is live"
    );
    assert!(
        !picker_registered,
        "N/A-by-shape: `DateTimePicker` overrides no register_drop_targets and \
         neither half is a DropTarget, so the composite registers no DragPayload \
         drop target — there is none to sever"
    );
    assert!(
        date_reachable && time_reachable,
        "reachability re-pin (HOOK 2, reconciled at phase7.3 p7-3-13): the \
         arena-migrated halves must BOTH be reachable via the live children() \
         walk (date={date_reachable} time={time_reachable}) — the `!has_drop` \
         capability clause above stays N/A-by-shape, but reachability itself is \
         now wired"
    );
}

// No outside ID reader means no publication.
fn declares_identity_publication(source: &str, name: &str) -> bool {
    let file = syn::parse_file(source).unwrap();
    file.items.iter().any(|item| match item {
        syn::Item::Struct(widget) if widget.ident == name => widget.fields.iter().any(|field| {
            struct Types {
                found: bool,
            }
            impl<'a> syn::visit::Visit<'a> for Types {
                fn visit_path_segment(&mut self, segment: &'a syn::PathSegment) {
                    self.found |= segment.ident == "IdPublication";
                    syn::visit::visit_path_segment(self, segment);
                }
            }
            let mut types = Types { found: false };
            syn::visit::Visit::visit_type(&mut types, &field.ty);
            types.found
        }),
        _ => false,
    })
}
