//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 4.11 / Entry 13 (Interception §5.5 EventFilter)
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.11 card 13c** (expressive `EventFilter`;
//! card: `docs/build/phase4.11/p4-11-13c-expressive-event-filter.md`).
//! Card 13c generalizes the `EventFilter::matches()` predicate that card 13b
//! introduced (for the three coarse `All` / `MouseOnly` / `KeyboardOnly`
//! variants) to a SPECIFIC keyboard CHORD: `EventFilter::KeyChord { key,
//! modifiers, match_mode }` with `ModifierMatch::{Exact, Superset}`. This
//! witness pins the CHORD-DISCRIMINATION contract — exact-fire,
//! exact-near-miss-silent, superset-fire.
//!
//! This is an AP#15 behavioral RED witness. It drives the **production**
//! `dispatch::dispatch` path (via the `test_support::dispatch` shim — the same
//! `pub(crate) fn dispatch` the runtime calls at `runtime.rs:4154`) and
//! asserts the **genuine spec-mandated downstream effect** via a band-aid-
//! immune observable: an **ordered invocation log** (`Rc<RefCell<Vec<&'static
//! str>>>`) mutated from inside each widget's REAL `Widget::handle` body —
//! NOT a `matches()` return value, NOT a trace, NOT a `NextWake` proxy.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Authored at EXECUTION (not PLANNING)
//!
//! `EventFilter::KeyChord` does NOT exist on the HEAD-`c009a61` enum, so this
//! witness **cannot compile** against the pre-13c `EventFilter` (AP#15 binding
//! rule: a witness MUST COMPILE — failure is a RUNTIME assertion, never a
//! build/setup error). It is therefore authored in the SAME EXECUTION commit
//! that adds the `KeyChord` variant. The PLANNING-phase contract pin for
//! filter-discrimination is the already-authored, already-verified-RED
//! `seam_p4_11_red_interceptor_filter_discriminates` (it uses the
//! today-shipping `KeyboardOnly` / `MouseOnly` variants). This file is the
//! EXECUTION-time GENERALIZATION of that contract from coarse-family to
//! specific-chord discrimination.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Spec mandate (ARCH §5.5 / INV14)
//!
//! `docs/ARCHITECTURE.md` §5.5 (lines 1924-1951): "events matching the FILTER
//! run through this widget BEFORE normal dispatch." A coarse `KeyboardOnly` is
//! insufficient for a real global router (a spreadsheet's Cmd-Enter commit, a
//! rich-text Cmd-B): the filter must express a SPECIFIC chord without
//! intercepting every keystroke. `EventFilter::KeyChord` is that expressive
//! predicate; `ModifierMatch::Exact` (the default) means Cmd-Enter must NOT
//! fire on Cmd-Shift-Enter, while `Superset` supports "Cmd held plus anything"
//! power-router cases. This witness asserts the discrimination the predicate
//! must produce.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## On-disk gap (evidence re-derived on THIS tree, HEAD c009a61)
//!
//! * `crates/openapp-widget/src/interception.rs:38-51` — `EventFilter` has
//!   ONLY `All` / `MouseOnly` / `KeyboardOnly`; there is NO `KeyChord` arm in
//!   `matches()` and no `ModifierMatch` enum. A `KeyChord`-registered
//!   interceptor cannot even be EXPRESSED, so the spec-mandated chord
//!   discrimination is unreachable.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why RED before 13c
//!
//! Before 13c there is no `KeyChord` arm in `matches()`, so a chord-filtered
//! interceptor never gets first crack — the exact-fire sub-assertion FAILS
//! (`log[0] != "interceptor"`). Once 13c wires the genuine
//! `Exact`-equality / `Superset`-implication predicate, the chord interceptor
//! fires first on its exact chord, stays silent on a near-miss under `Exact`,
//! and fires on a superset under `Superset` — all three sub-assertions GREEN.
//!
//! ## Band-aid immunity
//!
//! Three opposing sub-assertions bracket the predicate:
//!   * an "always-match" band-aid (`matches()` → true) FAILS exact-near-miss
//!     (the interceptor wrongly fires on Cmd-Shift-Enter under `Exact`);
//!   * a "never-match" band-aid FAILS both fire sub-assertions;
//!   * a "key-only, ignore-modifiers" band-aid FAILS exact-near-miss;
//!   * a "Superset-for-Exact-too" band-aid FAILS exact-near-miss.
//!     Only the genuine `Exact`-equality / `Superset`-implication predicate greens
//!     all three.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay note
//!
//! Revert the card-13c `KeyChord` `matches()` arm (the predicate falls back to
//! a non-matching default, or the arm is compile-removed → the interceptor
//! never fires) and re-run: this witness MUST return to RED at the exact-fire
//! sub-assertion ("the chord interceptor never ran for its exact chord"). A
//! green-after-revert means the wiring was a band-aid.
//!
//! **DO NOT delete or `#[ignore]` this test.** Ship-gate for Entry 13 card
//! 13c. Registry pointer: `docs/build/phase4.11/INDEX.md` (Entry 13 row).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, EventFilter, InterceptionStack, ModifierMatch, PaintCtx,
    Renderable, Widget, WidgetArena,
};

// ─── singleton worker thread (signal-runtime thread-affinity) ───────────────

use openapp_test_worker::on_main;

type Log = Rc<RefCell<Vec<&'static str>>>;

struct LoggingWidget {
    name: &'static str,
    log: Log,
    on_event: Cell<EventResult>,
}

impl Renderable for LoggingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LoggingWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.log.borrow_mut().push(self.name);
        self.on_event.get()
    }
}

/// **Entry 13 / ARCH §5.5 / INV14 — EventFilter::KeyChord discrimination.**
///
/// A `KeyChord`-filtered interceptor must get first crack on its EXACT chord
/// (`Cmd-Enter` under `Exact`), stay silent on a near-miss (`Cmd-Shift-Enter`
/// under `Exact` — the spatial target wins), and fire on a SUPERSET
/// (`Cmd-Shift-Enter` under `Superset`). Drives the production
/// `dispatch::dispatch` shim; observable is an ordered handler-execution log.
#[test]
fn keychord_interceptor_fires_on_exact_chord_silent_on_near_miss() {
    on_main(|| {
        // Constructor-default sanity (Decision 3): a `KeyChord` built without
        // an explicit `match_mode` is `Exact` — `#[default] Exact`.
        assert_eq!(
            ModifierMatch::default(),
            ModifierMatch::Exact,
            "P4.11.13c Decision 3: ModifierMatch::default() MUST be Exact \
             (the safer, least-surprising mode — Cmd-F must NOT fire on \
             Cmd-Shift-F unless the registrant opts into Superset)."
        );

        // Three dispatch scenarios, each a fresh arena/log so the ordered
        // invocation log starts empty.

        // ── Scenario 1: EXACT-FIRE. Chord = Cmd-Enter under Exact; dispatch
        // exactly Cmd-Enter → the interceptor is log[0].
        let exact_fire = on_chord_dispatch(
            EventFilter::key_chord(
                Key::Enter,
                Modifiers::CMD,
                openapp_platform::ModifierMatch::Exact,
            ),
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            exact_fire.first().copied(),
            Some("interceptor"),
            "ARCH §5.5/INV14 exact-fire: a KeyChord {{ Enter, Cmd, Exact }} \
             interceptor MUST receive the EXACT Cmd-Enter chord FIRST (its \
             filter matches). First handler invoked was {:?}, not \
             \"interceptor\" — dispatch::dispatch did not consult \
             ctx.interception / the KeyChord arm of matches() is absent. \
             Observed: {exact_fire:?}",
            exact_fire.first().copied()
        );

        // ── Scenario 2: EXACT-NEAR-MISS-SILENT. SAME chord (Exact); dispatch
        // Cmd-Shift-Enter → the interceptor must STAY SILENT, the spatial
        // target must be log[0].
        let near_miss = on_chord_dispatch(
            EventFilter::key_chord(
                Key::Enter,
                Modifiers::CMD,
                openapp_platform::ModifierMatch::Exact,
            ),
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::CMD | Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );
        assert!(
            !near_miss.contains(&"interceptor"),
            "ARCH §5.5/INV14 exact-near-miss: a KeyChord {{ Enter, Cmd, Exact }} \
             interceptor MUST NOT fire on Cmd-Shift-Enter — under Exact the \
             event modifiers must EQUAL the chord modifiers (CMD|SHIFT != CMD). \
             The interceptor wrongly ran (always-match / Superset-for-Exact / \
             key-only band-aid). Observed: {near_miss:?}"
        );
        assert_eq!(
            near_miss.first().copied(),
            Some("target"),
            "ARCH §5.5/INV14 exact-near-miss: the near-miss Cmd-Shift-Enter \
             must fall through to the spatial target (the Exact chord does not \
             match it). First handler was {:?}. Observed: {near_miss:?}",
            near_miss.first().copied()
        );

        // ── Scenario 3: SUPERSET-FIRE. Chord = Cmd-Enter under Superset;
        // dispatch Cmd-Shift-Enter → the interceptor fires first (Cmd held +
        // anything).
        let superset_fire = on_chord_dispatch(
            EventFilter::key_chord(Key::Enter, Modifiers::CMD, ModifierMatch::Superset),
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::CMD | Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            superset_fire.first().copied(),
            Some("interceptor"),
            "ARCH §5.5/INV14 superset-fire: a KeyChord {{ Enter, Cmd, Superset }} \
             interceptor MUST fire FIRST on Cmd-Shift-Enter — under Superset the \
             event modifiers need only CONTAIN the chord's (Cmd held + anything). \
             First handler was {:?}, not \"interceptor\". Observed: \
             {superset_fire:?}",
            superset_fire.first().copied()
        );
    });
}

/// Drive ONE dispatch of `event` through the production `dispatch::dispatch`
/// shim with a single `filter`-gated interceptor registered above a spatial
/// `target`. Returns the ordered handler-execution log. The interceptor is
/// reachable ONLY via stack consultation (it is not on `target_path`).
fn on_chord_dispatch(filter: EventFilter, event: UiEvent) -> Vec<&'static str> {
    let mut arena = WidgetArena::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    let interceptor = LoggingWidget {
        name: "interceptor",
        log: log.clone(),
        on_event: Cell::new(EventResult::Handled),
    };
    let target = LoggingWidget {
        name: "target",
        log: log.clone(),
        on_event: Cell::new(EventResult::Ignored),
    };

    let (interceptor_id, _) = arena.insert(Box::new(interceptor));
    let (target_id, _) = arena.insert(Box::new(target));

    // Spatial / focused target path: just the `target` widget. The
    // interceptor is NOT on it — reachable only via stack consultation.
    let target_path: Vec<WidgetId> = vec![target_id];

    let scope = SignalScope::new();

    let mut interception = InterceptionStack::new();
    let _h = interception.push(interceptor_id, filter);
    assert_eq!(
        interception.len(),
        1,
        "precondition: one interceptor active"
    );

    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let _ = dispatch(&arena, &target_path, &event, &mut ctx);

    log.borrow().clone()
}
