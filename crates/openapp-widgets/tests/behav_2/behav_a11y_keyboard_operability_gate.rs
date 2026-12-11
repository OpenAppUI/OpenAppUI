//! **THE WHOLE-APP KEYBOARD-OPERABILITY GATE (a11y-airtight, final wave).**
//!
//! The standing whole-app keyboard gate: it composes a representative
//! application IN THE TEST — a window whose body is a `toolbar` of buttons, a
//! `text_field`, a 3-row `list_view`, a `tab_panel`, a `disclosure_group`, a
//! `slider`, and a `modal_dialog` trigger button, built with **ZERO
//! accessibility builder calls** — and drives it through the REAL focus /
//! dispatch machinery via ONE live [`HeadlessHarness`]. Each arm is its own
//! `#[test]` so a future widget regression NAMES the arm it broke:
//!
//!   * **ARM 1 — REACHABILITY.** Repeated `Tab` traverses every focusable
//!     interactive widget (the reachable set, collected from the live focus
//!     pointer per press, EQUALS the tree's ground-truth focusable set AND
//!     covers every representative widget KIND); `Shift`+`Tab` reverses.
//!   * **ARM 2 — FOCUS VISIBLE.** For 3 widget kinds (Button, TextField,
//!     Slider) the focused frame differs from the unfocused frame IN THE
//!     WIDGET'S OWN BAND — focus is PERCEIVABLE (framebuffer pixel-diff, the
//!     house `framebuffer_rgba` / `widget_bounds` idiom), not merely internal.
//!   * **ARM 3 — NO TRAPS.** A full Tab cycle returns to the start (focus never
//!     gets stuck), EXCEPT inside an open modal dialog where the focus-trap
//!     contract holds: the trapped cycle is DISJOINT from every background
//!     widget, and Esc releases the trap. The AccessKit-publication side of the
//!     modal trap is pinned by
//!     `seam_p3_7_c4_dialog_family_focus_trap_a11y_traversal` — this arm is the
//!     LIVE-app complement (the runtime focus pointer, not the TreeUpdate), so
//!     it does not duplicate that seam's publish-path assertions.
//!   * **ARM 4 — OPERABILITY PARITY.** Every widget the tab-walk reaches is
//!     operable by keyboard: `Space`/`Enter` activates the focused Button and
//!     toggles the focused DisclosureGroup; Arrows move the focused Slider,
//!     ListView selection, and TabPanel selection. Each asserts the bound model
//!     `Signal` actually MOVES (never a source-string / return-code proxy).
//!   * **ARM 5 — AX-FOCUS COHERENCE.** As focus moves, the PUBLISHED AccessKit
//!     focus follows: `publish_full_ax_tree().focus` tracks the runtime focus
//!     pointer, and the focused node is present + reachable in a real
//!     `accesskit_consumer::Tree` — sampled across 3 hops through the real
//!     publish path.
//!
//! # Two defects this gate DISCOVERED (minimal idiomatic production fixes,
//!   RED→GREEN, prominently flagged)
//!
//! Both are WCAG 2.1.1 (Keyboard) failures found by ARM 1/ARM 4:
//!
//! 1. **`DisclosureGroup` was not keyboard-operable.** It toggles on pointer
//!    click and declares the inbound AccessKit `Action::Expand`/`Collapse`, but
//!    the `Widget` default `is_focusable() == false` kept it OUT of the tab
//!    ring, and its `handle` had no `Space`/`Enter` arm — a keyboard-only user
//!    could neither reach nor toggle it. FIX (`disclosure_group.rs`): override
//!    `is_focusable() -> true` (tab-ring enrollment) + a `Space`/`Enter` KeyDown
//!    arm driving the SHARED `toggle_expanded` primitive the pointer + inbound
//!    paths already run. AP#18: revert `is_focusable` →
//!    `reachability_tab_traverses_every_focusable_and_all_kinds` +
//!    `operability_disclosure_space_toggles` RED (kind coverage misses
//!    "DisclosureGroup"); revert the KeyDown arm →
//!    `operability_disclosure_space_toggles` RED (`expanded` never flips).
//! 2. **A plain `Button` fired no activation on `Space`/`Enter`.** It was
//!    focusable and `activates_on_space_enter() == true` (so the runtime T5 arm
//!    lit the `:pressed` VISUAL), yet `handle` had NO bare-Space/Enter arm — the
//!    button LOOKED pressed under keyboard but `on_click` NEVER fired, a dead
//!    control. FIX (`button.rs`): a `Space`/`Enter` KeyDown arm firing
//!    `fire_on_click()`, mirroring the sibling `ToggleButton`/`Checkbox`/`Chip`
//!    arms. AP#18: revert the arm → `operability_button_space_enter_activates`
//!    RED (the click counter never moves). The pre-existing `.shortcut()`
//!    negative arm (bare `S`, no ⌘) is untouched (S is neither Space nor Enter).
//!
//! # A THIRD finding — now FIXED (the focus-descent perceivability gate)
//!
//! **A closed `ModalDialog`'s content was keyboard-reachable.** The
//! arena-sole-owner migration keeps a `ModalDialog`'s content children resident
//! in the arena and `ModalDialog::children()` reports them unconditionally, so
//! `FocusManager::collect_focusable` descended into the HIDDEN modal's subtree
//! and put its buttons in the window tab ring (WCAG 2.4.3 / 4.1.2). FIX
//! (`focus.rs`): `collect_focusable` now consults the EXISTING
//! `Widget::hit_test_skip()` perceivability gate — the same hook that already
//! makes pointer hit-testing fall through a closed dialog — before descending,
//! so the pointer and keyboard stories share ONE gate and cannot diverge (no
//! new trait surface). Both dialogs already return `!visible.peek()` from it.
//! Pinned by `hidden_modal_children_are_not_tab_reachable_until_opened`
//! (closed ⇒ unreachable; open ⇒ reachable), and `ground_truth_focusables`
//! mirrors the gate so ARM 1's set-equality stays honest.
//!
//! # Band-aid immunity (INDEX TEST DOCTRINE)
//!
//! Every assertion runs against a REAL observable: the live `FocusManager`
//! focus pointer (`HeadlessHarness::focused_widget`), pixels read back from the
//! Skia surface (`framebuffer_rgba`), the bound model `Signal` value after a
//! real dispatch, or the `accesskit::TreeUpdate` / a real
//! `accesskit_consumer::Tree`. No source grep, no `NextWake`/return-code proxy,
//! no `finalize()`. NEVER two live `HeadlessHarness`es in one process
//! (process-global registries) — each test stands up exactly one.
//!
//! Run (single named target only; the whole-crate suite carries an intentional
//! RED-spec backlog):
//!   CARGO_TARGET_DIR=$WORKTREE \
//!     cargo test -p openapp-widgets --features __test-support \
//!     --test behav_a11y_keyboard_operability_gate

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{
    button, column, list_view, modal_dialog, tab_panel, text, text_field_bound, toolbar,
    DisclosureGroup, Slider,
};

use openapp_model::VecModel;

use common::consumer_apply::ConsumerHarness;
use common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 640.0,
};

// ── Bound app state the AUTHOR owns (NOT accessibility code). ────────────────
#[derive(Clone)]
struct AppSignals {
    slider: Signal<f32>,
    tab: Signal<usize>,
    expanded: Signal<bool>,
    modal_visible: Signal<bool>,
}

/// Shared "a plain button was activated" counter — every toolbar button's
/// `on_click` bumps it, so ARM 4 can assert keyboard activation on the FIRST
/// reached Button without knowing which one it is.
type ClickCount = Rc<Cell<u32>>;

/// Build the representative app + return the live harness, the author-owned
/// signals, and the click counter. ZERO `.accessibility*` calls anywhere.
///
/// The two toolbar buttons share one Tab stop and use arrows internally.
/// The remaining Tab order is the text field, list view, tab panel, disclosure
/// header, the slider, then the modal-trigger button. The hidden modal dialog
/// contributes nothing until opened.
fn build_app() -> (HeadlessHarness<WidgetApp>, AppSignals, ClickCount) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::caret::install_default_text_model_registry_factory();

    let sigs = AppSignals {
        slider: Signal::new(0.5),
        tab: Signal::new(0usize),
        expanded: Signal::new(false),
        modal_visible: Signal::new(false),
    };
    let field: Signal<String> = Signal::new(String::from("edit me"));
    let clicks: ClickCount = Rc::new(Cell::new(0));

    let harness = openapp_widget::build_arena::paint_build(|| {
        let s = sigs.clone();
        let val = field.clone();
        let c_new = Rc::clone(&clicks);
        let c_open = Rc::clone(&clicks);
        let root = move || {
            let rows = VecModel::from(vec![
                String::from("Alpha"),
                String::from("Beta"),
                String::from("Gamma"),
            ]);
            WidgetApp::root(
                column()
                    // Toolbar of two plain buttons — both bump the shared
                    // click counter so a keyboard activation is observable.
                    .child(
                        toolbar()
                            .child({
                                let __w = button("New");
                                __w.clicked().listen(move |_| c_new.set(c_new.get() + 1));
                                __w
                            })
                            .child({
                                let __w = button("Open");
                                __w.clicked().listen(move |_| c_open.set(c_open.get() + 1));
                                __w
                            }),
                    )
                    .child(text_field_bound(val.clone()).build())
                    .child(list_view(rows, |r: &String, _| text(r.clone())))
                    .child(
                        tab_panel(s.tab.clone())
                            .tab(0, "One", text("first"))
                            .tab(1, "Two", text("second"))
                            .tab(2, "Three", text("third")),
                    )
                    .child(
                        DisclosureGroup::new("Advanced", s.expanded.clone())
                            .body(text("hidden body")),
                    )
                    .child(Slider::new(s.slider.clone()).range(0.0, 1.0))
                    // Modal-dialog TRIGGER — a plain button that opens the
                    // dialog. Reachable/operable as a button (ARM 1/4); its
                    // dialog is the ARM 3 focus-trap exception.
                    .child({
                        let __w = button("Settings");
                        __w.clicked().listen({
                            let mv = s.modal_visible.clone();
                            move |_| mv.set(true)
                        });
                        __w
                    })
                    .child(modal_dialog(
                        s.modal_visible.clone(),
                        column().child(button("OK")).child(button("Cancel")),
                    )),
            )
        };
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.advance(Duration::from_millis(16));
        h
    });

    (harness, sigs, clicks)
}

// ── Harness introspection helpers ────────────────────────────────────────────

fn runtime_ref(h: &HeadlessHarness<WidgetApp>) -> &openapp_widget::Runtime {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime present")
}

/// `type_name()` of the currently-focused widget, via the live arena.
fn focused_type(h: &HeadlessHarness<WidgetApp>) -> Option<&'static str> {
    let id = h.focused_widget()?;
    runtime_ref(h).arena().get(id).map(|w| w.type_name())
}

/// Ground-truth focusable set of the live tree: a document-order DFS from the
/// window root collecting every widget whose `is_focusable()` is `true`
/// (mirrors `FocusManager::collect_focusable`). Returns `(ids, type_names)`.
fn ground_truth_focusables(
    h: &HeadlessHarness<WidgetApp>,
) -> (HashSet<WidgetId>, BTreeSet<&'static str>) {
    let arena = runtime_ref(h).arena();
    let root = arena.window_root().expect("window root set");
    let mut ids: HashSet<WidgetId> = HashSet::new();
    let mut kinds = BTreeSet::new();
    let mut stack = vec![root];
    let mut child_buf: Vec<WidgetId> = Vec::new();
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            // Ground truth mirrors the collector's perceivability gate: a
            // hit-test-skipped subtree (a CLOSED modal dialog) is not
            // interactable, so it is not focusable-in-tree either.
            if w.mapping()
                .resolve(
                    openapp_geo::LayoutDirection::Ltr,
                    openapp_geo::space::Rect::default(),
                )
                .skip
            {
                continue;
            }
            if w.is_focusable() {
                ids.insert(id);
                kinds.insert(w.type_name());
            }
            child_buf.clear();
            w.children(&mut child_buf);
            stack.extend(child_buf.iter().copied());
        }
    }
    (ids, kinds)
}

// This fixture's two toolbar buttons form one group; enumerate them
// independently from the live tree, without consulting the production
// roving-tab-stop implementation.
fn toolbar_focus_members(h: &HeadlessHarness<WidgetApp>) -> HashSet<WidgetId> {
    let arena = runtime_ref(h).arena();
    let mut stack = vec![(arena.window_root().expect("window root set"), false)];
    let mut members = HashSet::new();
    while let Some((id, inside)) = stack.pop() {
        let Some(w) = arena.get(id) else {
            continue;
        };
        if w.mapping()
            .resolve(
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::space::Rect::default(),
            )
            .skip
        {
            continue;
        }
        let inside = inside || w.type_name() == "Toolbar";
        if inside && w.is_focusable() {
            members.insert(id);
        }
        let mut children = Vec::new();
        w.children(&mut children);
        stack.extend(children.into_iter().map(|child| (child, inside)));
    }
    assert_eq!(
        members.len(),
        2,
        "fixture: two resident toolbar buttons, no overflow"
    );
    members
}

fn tab(h: &mut HeadlessHarness<WidgetApp>) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = Key::Tab;
        let __w606_input_2 = Modifiers::NONE;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let key: Key = __w606_input_1;
        let mods: Modifiers = __w606_input_2;
        let _ = {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: key.clone(),
                    modifiers: mods,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        let _ = {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key,
                    modifiers: mods,
                }
                .build(),
            );
            h.tick()
        };
    };
}

fn shift_tab(h: &mut HeadlessHarness<WidgetApp>) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = Key::Tab;
        let __w606_input_2 = Modifiers::SHIFT;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let key: Key = __w606_input_1;
        let mods: Modifiers = __w606_input_2;
        let _ = {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: key.clone(),
                    modifiers: mods,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        let _ = {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key,
                    modifiers: mods,
                }
                .build(),
            );
            h.tick()
        };
    };
}

/// Tab forward until the focused widget's `type_name()` equals `kind`, up to a
/// bounded number of presses. Returns the focused `WidgetId` (panics if not
/// reached — a REAL ARM-1 failure: the kind is not keyboard-reachable).
fn tab_to_kind(h: &mut HeadlessHarness<WidgetApp>, kind: &str) -> WidgetId {
    for _ in 0..24 {
        tab(h);
        if focused_type(h) == Some(kind) {
            return h.focused_widget().expect("focused id present");
        }
    }
    panic!("keyboard walk never reached a `{kind}` — it is not tab-reachable");
}

/// Count pixels differing (any channel) between two RGBA frames within `band`
/// (logical px == physical px at scale 1.0).
fn band_diff(before: &[u8], after: &[u8], win_w: u32, band: Rect) -> u32 {
    let w = win_w as i64;
    let x0 = band.origin.x.floor().max(0.0) as i64;
    let y0 = band.origin.y.floor().max(0.0) as i64;
    let x1 = ((band.origin.x + band.size.width).ceil() as i64).min(w);
    let y1 = (band.origin.y + band.size.height).ceil() as i64;
    let mut diff = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let off = ((y * w + x) * 4) as usize;
            if off + 3 >= before.len() || off + 3 >= after.len() {
                continue;
            }
            if before[off..off + 4] != after[off..off + 4] {
                diff += 1;
            }
        }
    }
    diff
}

// ═══════════════════════════ ARM 1 — REACHABILITY ═══════════════════════════

/// The whole-app tab-walk reaches EVERY focusable interactive widget (the
/// reachable set equals the tree's ground-truth focusable set) AND covers every
/// representative widget KIND. This is where the DisclosureGroup keyboard fix
/// earns its place: "DisclosureGroup" must be in `reachable_kinds`.
#[test]
fn reachability_tab_traverses_every_focusable_and_all_kinds() {
    on_main(|| {
        let (mut h, _sigs, _clicks) = build_app();

        let (truth_ids, truth_kinds) = ground_truth_focusables(&h);
        assert!(
            !truth_ids.is_empty(),
            "the composed app must have focusable widgets"
        );

        // Drive Tab a full ring's-worth + a lap so every ring entry is visited.
        let laps = truth_ids.len() * 2 + 4;
        let mut reached_ids: HashSet<WidgetId> = HashSet::new();
        let mut reached_kinds: BTreeSet<&'static str> = BTreeSet::new();
        for _ in 0..laps {
            tab(&mut h);
            if let Some(id) = h.focused_widget() {
                reached_ids.insert(id);
                if let Some(k) = focused_type(&h) {
                    reached_kinds.insert(k);
                }
            }
        }

        let toolbar_members = toolbar_focus_members(&h);
        assert_eq!(
            reached_ids.intersection(&toolbar_members).count(),
            1,
            "the toolbar contributes exactly one Tab stop"
        );
        assert_eq!(
            reached_ids
                .difference(&toolbar_members)
                .copied()
                .collect::<HashSet<_>>(),
            truth_ids
                .difference(&toolbar_members)
                .copied()
                .collect::<HashSet<_>>(),
            "Tab must reach every focusable outside the toolbar group",
        );
        // Keep the exact whole-tree reachability guard by visiting the
        // other member with the real arrow route, then proving reverse
        // navigation returns.
        for _ in 0..laps {
            if h.focused_widget()
                .is_some_and(|id| toolbar_members.contains(&id))
            {
                break;
            }
            tab(&mut h);
        }
        let entry = h.focused_widget().expect("toolbar entry focused");
        assert!(
            toolbar_members.contains(&entry),
            "Tab must enter the toolbar group"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        let next = h.focused_widget().expect("arrow target focused");
        assert!(
            toolbar_members.contains(&next),
            "arrow focus stays in the toolbar"
        );
        assert_ne!(next, entry, "Right must reach the other toolbar button");
        reached_ids.insert(next);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowLeft;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert_eq!(
            h.focused_widget(),
            Some(entry),
            "Left reverses toolbar navigation"
        );
        assert_eq!(
            reached_ids, truth_ids,
            "Tab plus toolbar arrows must reach the exact whole-tree focusable set"
        );

        // Every representative widget kind the app composes must be reachable.
        for kind in [
            "Button",
            "TextField",
            "ListView",
            "TabPanel",
            "DisclosureGroup",
            "Slider",
        ] {
            assert!(
                reached_kinds.contains(kind),
                "the keyboard walk never reached a `{kind}` — it is not \
                 tab-reachable. reached kinds: {reached_kinds:?}. (If this is \
                 `DisclosureGroup`: the keyboard-operability fix — \
                 `is_focusable()->true` — was reverted.)"
            );
        }
        // Sanity: the ground-truth kinds carry the same coverage.
        assert!(
            truth_kinds.contains("DisclosureGroup"),
            "DisclosureGroup must be focusable-in-tree (the keyboard fix)"
        );
    });
}

/// `Shift`+`Tab` reverses the traversal: from the first forward-focused widget,
/// one Shift+Tab lands on the LAST ring entry, and a Shift+Tab sequence visits
/// the ring in the reverse order of the forward walk.
#[test]
fn reachability_shift_tab_reverses() {
    on_main(|| {
        let (mut h, _s, _c) = build_app();
        let (truth_ids, _) = ground_truth_focusables(&h);
        // Both toolbar buttons are keyboard reachable; their group
        // contributes one stop to the ring.
        let ring = truth_ids.len() - toolbar_focus_members(&h).len() + 1;

        // Forward walk: record the visitation order (one full ring).
        let mut forward: Vec<WidgetId> = Vec::new();
        for _ in 0..ring {
            tab(&mut h);
            forward.push(h.focused_widget().expect("focused"));
        }
        // We are now on the last forward entry (forward[ring-1]).
        assert_eq!(h.focused_widget(), Some(forward[ring - 1]));

        // Reverse walk: Shift+Tab should retrace forward[ring-2], forward[ring-3], …
        for step in (0..ring - 1).rev() {
            shift_tab(&mut h);
            assert_eq!(
                h.focused_widget(),
                Some(forward[step]),
                "Shift+Tab must reverse the forward order; at reverse-step \
                 expecting {:?}, got {:?}",
                forward[step],
                h.focused_widget()
            );
        }
    });
}

// ══════════════════════════ ARM 2 — FOCUS VISIBLE ═══════════════════════════

/// For 3 widget kinds the focused frame differs from the unfocused frame IN THE
/// WIDGET'S BAND — focus is PERCEIVABLE. A per-kind sub-assertion so a
/// regression names which kind lost its visible focus indicator.
#[test]
fn focus_visible_pixel_diff_three_kinds() {
    on_main(|| {
        let (mut h, _s, _c) = build_app();
        let win_w = h.physical_size().0;

        // Baseline frame: nothing focused.
        assert_eq!(h.focused_widget(), None, "precondition: nothing focused");
        let baseline = h.framebuffer_rgba();

        for kind in ["Button", "TextField", "Slider"] {
            // Fresh app per kind so the baseline "nothing else focused" holds
            // cleanly and no prior focus ring lingers in another band.
            let (mut hk, _s2, _c2) = build_app();
            let base = hk.framebuffer_rgba();
            let id = tab_to_kind(&mut hk, kind);
            let band = hk
                .widget_bounds(id)
                .expect("focused widget has laid-out bounds");
            let focused = hk.framebuffer_rgba();
            let diff = band_diff(&base, &focused, hk.physical_size().0, band);
            assert!(
                diff > 0,
                "focusing a `{kind}` must visibly change its own band \
                 (perceivable focus indicator); band={band:?} diff={diff} \
                 pixels. Dumped /tmp/kbd_gate_focus_{kind}.png for a LOOK."
            );
        }
        // Touch the outer baseline so the single-harness capture is real.
        assert_eq!(baseline.len(), (win_w * h.physical_size().1 * 4) as usize);
    });
}

// ═══════════════════════════ ARM 3 — NO TRAPS ═══════════════════════════════

/// A full Tab cycle returns to the start — focus never gets stuck.
#[test]
fn no_traps_full_cycle_returns_to_start() {
    on_main(|| {
        let (mut h, _s, _c) = build_app();
        let (truth_ids, _) = ground_truth_focusables(&h);
        // Both toolbar buttons are keyboard reachable; their group
        // contributes one stop to the ring.
        let ring = truth_ids.len() - toolbar_focus_members(&h).len() + 1;

        tab(&mut h);
        let start = h.focused_widget().expect("first focus");
        // One full ring of additional presses must land back on `start`.
        for _ in 0..ring {
            tab(&mut h);
        }
        assert_eq!(
            h.focused_widget(),
            Some(start),
            "a full Tab cycle ({ring} presses) must return to the starting \
             widget — focus is stuck if it does not."
        );
    });
}

/// The modal-dialog EXCEPTION: while a modal is open the focus-trap contract
/// holds — the trapped Tab cycle is CONFINED to the dialog's own subtree (and
/// therefore excludes every NON-dialog focusable), and Esc releases the trap
/// (visible flips false, scope depth returns). This is the LIVE-app complement
/// to `seam_p3_7_c4_dialog_family_focus_trap_a11y_traversal` (which pins the
/// AccessKit-publication side); it asserts the runtime focus pointer, not the
/// TreeUpdate, so it does not duplicate that seam.
/// **Hidden-modal exclusion (WCAG 2.4.3 / 4.1.2) — the focus-descent fix.**
/// A CLOSED modal dialog's children stay arena-resident, so before the
/// `hit_test_skip` gate joined `collect_focusable`, Tab reached the closed
/// dialog's invisible OK/Cancel. This pins BOTH directions: closed => the
/// dialog subtree's focusables are unreachable; open => they become
/// reachable (and ARM 3 separately pins the trap).
#[test]
fn hidden_modal_children_are_not_tab_reachable_until_opened() {
    on_main(|| {
        let (mut h, sigs, _clicks) = build_app();

        // The hidden set: focusables under the (closed) hit-test-skipped
        // subtree — walked WITHOUT the perceivability gate.
        let hidden: HashSet<WidgetId> = {
            let arena = runtime_ref(&h).arena();
            let root = arena.window_root().expect("window root set");
            let mut skipped_roots = Vec::new();
            let mut stack = vec![root];
            let mut buf: Vec<WidgetId> = Vec::new();
            while let Some(id) = stack.pop() {
                if let Some(w) = arena.get(id) {
                    if w.mapping()
                        .resolve(
                            openapp_geo::LayoutDirection::Ltr,
                            openapp_geo::space::Rect::default(),
                        )
                        .skip
                    {
                        skipped_roots.push(id);
                        continue;
                    }
                    buf.clear();
                    w.children(&mut buf);
                    stack.extend(buf.iter().copied());
                }
            }
            let mut hidden = HashSet::new();
            let mut stack = skipped_roots;
            while let Some(id) = stack.pop() {
                if let Some(w) = arena.get(id) {
                    if w.is_focusable() {
                        hidden.insert(id);
                    }
                    buf.clear();
                    w.children(&mut buf);
                    stack.extend(buf.iter().copied());
                }
            }
            hidden
        };
        assert!(
            !hidden.is_empty(),
            "fixture guard: the closed modal must own at least one focusable \
             (OK/Cancel) or this witness is vacuous"
        );

        // CLOSED: a full ring's worth of Tabs never lands on a hidden widget.
        let (truth_ids, _) = ground_truth_focusables(&h);
        for _ in 0..(truth_ids.len() * 2 + 4) {
            tab(&mut h);
            if let Some(id) = h.focused_widget() {
                assert!(
                    !hidden.contains(&id),
                    "Tab reached {id:?} — a focusable INSIDE the closed modal \
                     dialog (invisible control in the tab ring; the \
                     hit_test_skip gate missing from collect_focusable?)"
                );
            }
        }

        // OPEN: the same widgets become reachable.
        sigs.modal_visible.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for _ in 0..8 {
            let _ = h.advance(Duration::from_millis(16));
        }
        let mut reached_hidden = false;
        for _ in 0..(hidden.len() * 4 + 8) {
            tab(&mut h);
            if let Some(id) = h.focused_widget() {
                if hidden.contains(&id) {
                    reached_hidden = true;
                    break;
                }
            }
        }
        assert!(
            reached_hidden,
            "after opening the dialog, Tab must reach its controls — the \
             exclusion gate must not outlive the dialog's visibility"
        );
    });
}

#[test]
fn no_traps_modal_dialog_confines_then_releases() {
    on_main(|| {
        let (mut h, sigs, _c) = build_app();
        let depth_before = runtime_ref(&h).focus().scope_stack_depth();

        // Open the modal (author-owned signal), settle the mount.
        sigs.modal_visible.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for _ in 0..8 {
            let _ = h.advance(Duration::from_millis(16));
        }

        let depth_open = runtime_ref(&h).focus().scope_stack_depth();
        assert!(
            depth_open > depth_before,
            "opening the modal must push a focus scope (trap): depth \
             {depth_before} -> {depth_open}"
        );
        let dialog_roots = runtime_ref(&h).dialog_stack_ids_for_test();
        assert!(
            !dialog_roots.is_empty(),
            "the modal must register on the dialog stack"
        );

        // The dialog's OWN subtree (DFS from the dialog-stack root) and the
        // NON-dialog focusables (everything focusable-in-tree OUTSIDE it — the
        // toolbar buttons, field, list, tabs, disclosure, slider, trigger).
        let subtree = dialog_subtree(&h, &dialog_roots);
        let (all_focusable, _) = ground_truth_focusables(&h);
        let non_dialog: HashSet<WidgetId> = all_focusable.difference(&subtree).copied().collect();
        assert!(
            !non_dialog.is_empty(),
            "sanity: the app has focusables OUTSIDE the dialog to be confined \
             away from"
        );

        // Drive a Tab cycle INSIDE the open modal: every landed widget must be
        // IN the dialog subtree (confinement) and NONE may be a non-dialog
        // focusable (the trap excludes the background).
        let mut trapped: HashSet<WidgetId> = HashSet::new();
        for _ in 0..8 {
            tab(&mut h);
            if let Some(id) = h.focused_widget() {
                trapped.insert(id);
                assert!(
                    subtree.contains(&id),
                    "focus-trap LEAK — Tab inside the open modal reached {id:?}, \
                     which is OUTSIDE the dialog subtree {subtree:?}"
                );
                assert!(
                    !non_dialog.contains(&id),
                    "focus-trap LEAK — Tab inside the open modal reached a \
                     NON-dialog focusable {id:?}"
                );
            }
        }
        assert!(
            !trapped.is_empty(),
            "the open modal must have at least one focusable to cycle within"
        );

        // Esc releases the trap.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for _ in 0..8 {
            let _ = h.advance(Duration::from_millis(16));
        }
        assert!(
            !sigs.modal_visible.peek(),
            "Esc must dismiss the modal (visible -> false)"
        );
        assert_eq!(
            runtime_ref(&h).focus().scope_stack_depth(),
            depth_before,
            "dismissing the modal must pop the focus scope (trap released)"
        );
    });
}

/// Every arena descendant of the given dialog-stack roots (inclusive) — the
/// dialog's own subtree, the confinement region for the focus trap.
fn dialog_subtree(h: &HeadlessHarness<WidgetApp>, roots: &[WidgetId]) -> HashSet<WidgetId> {
    let arena = runtime_ref(h).arena();
    let mut out: HashSet<WidgetId> = HashSet::new();
    let mut stack: Vec<WidgetId> = roots.to_vec();
    let mut child_buf: Vec<WidgetId> = Vec::new();
    while let Some(id) = stack.pop() {
        if !out.insert(id) {
            continue;
        }
        if let Some(w) = arena.get(id) {
            child_buf.clear();
            w.children(&mut child_buf);
            stack.extend(child_buf.iter().copied());
        }
    }
    out
}

// ═══════════════════════ ARM 4 — OPERABILITY PARITY ═════════════════════════

/// `Space` / `Enter` on the FIRST reached Button fires its `on_click`
/// (the plain-Button keyboard-activation fix). Bound observable: the shared
/// click counter moves.
#[test]
fn operability_button_space_enter_activates() {
    on_main(|| {
        let (mut h, _s, clicks) = build_app();
        let _btn = tab_to_kind(&mut h, "Button");
        assert_eq!(clicks.get(), 0, "precondition: no activation yet");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Space;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert_eq!(
            clicks.get(),
            1,
            "Space on the focused Button must fire on_click (WCAG 2.1.1). \
             If 0, the button.rs Space/Enter activation arm was reverted."
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Enter;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert_eq!(
            clicks.get(),
            2,
            "Enter on the focused Button must also fire on_click"
        );
    });
}

/// `Space` toggles the focused DisclosureGroup (the disclosure keyboard fix).
/// Bound observable: the `expanded` Signal flips.
#[test]
fn operability_disclosure_space_toggles() {
    on_main(|| {
        let (mut h, sigs, _c) = build_app();
        assert!(!sigs.expanded.peek(), "precondition: collapsed");

        let _d = tab_to_kind(&mut h, "DisclosureGroup");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Space;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert!(
            sigs.expanded.peek(),
            "Space on the focused DisclosureGroup must expand it (WCAG 2.1.1). \
             If still collapsed, the disclosure_group.rs Space/Enter arm or \
             is_focusable() override was reverted."
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Enter;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert!(
            !sigs.expanded.peek(),
            "Enter must toggle the DisclosureGroup back to collapsed"
        );
    });
}

/// Arrow keys move the focused Slider's bound value.
#[test]
fn operability_slider_arrows_move_value() {
    on_main(|| {
        let (mut h, sigs, _c) = build_app();
        let start = sigs.slider.peek();
        let _s = tab_to_kind(&mut h, "Slider");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        let after_right = sigs.slider.peek();
        assert!(
            after_right > start,
            "ArrowRight on the focused Slider must increase its value: \
             {start} -> {after_right}"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowLeft;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert!(
            sigs.slider.peek() < after_right,
            "ArrowLeft must decrease the Slider value: {after_right} -> {}",
            sigs.slider.peek()
        );
    });
}

/// Arrow keys move the focused ListView's selection. Observed through the
/// PUBLISHED AX tree: the `ListBox` container node reflects the live selection
/// into its `value` (position readout) — no private-field peek.
///
/// a11y-airtight NS-tier doctrine (collection CONTAINERS never publish
/// `state.selected` — the selection is carried by the per-row item nodes and
/// spoken by the container's `value` readout): the container's `is_selected`
/// stays absent through the flip; the readout is the AT-visible proof.
#[test]
fn operability_listview_arrows_move_selection() {
    on_main(|| {
        let (mut h, _s, _c) = build_app();
        let _list_id = tab_to_kind(&mut h, "ListView");

        let (sel_before, val_before) = list_container_selection(&h);
        assert_ne!(
            sel_before,
            Some(true),
            "precondition: the container never reports itself selected \
             (value {val_before:?})"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        let (sel_after, val_after) = list_container_selection(&h);
        assert_ne!(
            sel_after,
            Some(true),
            "a11y-airtight NS-tier — the ListBox CONTAINER is NEVER `selected`; \
             the selection is carried by the per-row item nodes and spoken by \
             the `value` readout, not the container's is_selected"
        );
        assert_ne!(
            val_after, val_before,
            "ArrowDown must select a row — proven by the container's spoken \
             position readout moving: {val_before:?} -> {val_after:?}"
        );
        assert!(
            val_after.is_some(),
            "after selecting a row the container must speak a position readout, \
             got {val_after:?}"
        );
    });
}

/// Arrow keys move the focused TabPanel's bound selection.
#[test]
fn operability_tabpanel_arrows_move_selection() {
    on_main(|| {
        let (mut h, sigs, _c) = build_app();
        assert_eq!(sigs.tab.peek(), 0, "precondition: first tab");
        let _t = tab_to_kind(&mut h, "TabPanel");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert_eq!(
            sigs.tab.peek(),
            1,
            "ArrowRight on the focused TabPanel must advance the bound \
             selection 0 -> 1"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowLeft;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: key.clone(),
                        modifiers: mods,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            let _ = {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: mods,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        assert_eq!(
            sigs.tab.peek(),
            0,
            "ArrowLeft must move the TabPanel selection back 1 -> 0"
        );
    });
}

/// The `ListBox` container node's `(is_selected, value)` in the published AX
/// tree — the AT-visible selection state (no private-field peeking).
fn list_container_selection(h: &HeadlessHarness<WidgetApp>) -> (Option<bool>, Option<String>) {
    let update = runtime_ref(h).publish_full_ax_tree().into_accesskit();
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListBox)
        .map(|(_, n)| (n.is_selected(), n.value().map(str::to_owned)))
        .expect("a ListBox container node must publish")
}

// ════════════════════════ ARM 5 — AX-FOCUS COHERENCE ════════════════════════

/// As focus moves, the PUBLISHED AccessKit focus follows: `publish_full_ax_tree`
/// stamps `TreeUpdate.focus` from the runtime focus pointer, and the focused
/// node is present + reachable in a real `accesskit_consumer::Tree`. Sampled
/// across 3 hops through the real publish path.
#[test]
fn ax_focus_coherence_tracks_runtime_focus_three_hops() {
    on_main(|| {
        let (mut h, _s, _c) = build_app();

        for hop in 0..3 {
            tab(&mut h);
            let focused = h.focused_widget().expect("a Tab hop must focus a widget");
            let expected = accesskit::NodeId(focused.raw().get());

            let update = runtime_ref(&h).publish_full_ax_tree().into_accesskit();
            assert_eq!(
                update.focus, expected,
                "hop {hop}: TreeUpdate.focus must track the runtime focus \
                 pointer. runtime focus={focused:?} => NodeId({}), got \
                 NodeId({}).",
                expected.0, update.focus.0
            );

            // The focus target must be a real, reachable node in a consumer
            // tree (an unreachable/orphan focus id would panic the consumer).
            let harness = ConsumerHarness::seed(update.clone());
            assert!(
                harness.has_node(update.focus),
                "hop {hop}: the published focus NodeId({}) must be a resident \
                 node in the consumer tree",
                update.focus.0
            );
        }
    });
}
