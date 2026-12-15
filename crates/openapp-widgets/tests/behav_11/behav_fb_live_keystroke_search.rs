//! INTENTIONAL RED — the find bar must actually SEARCH as you type + be
//! CLICK-FOCUSABLE.
//!
//! EXPECTED TO FAIL at HEAD until the p6-7 "wire live keystroke → find
//! recompute + click-to-focus the search field" card greens it. This witness
//! pins the two binding-mandate observables a *working* find bar requires:
//!
//!   #2 (click-to-focus): a MouseDown inside the bar's search-field region must
//!      move focus to the EMBEDDED search field (so the user can click into the
//!      query). RED today: `FindBar::hit_test_click` (find_bar.rs:1594-1599)
//!      returns `true` for any in-bar non-button click with NO focus
//!      side-effect, and the find-bar-scoped popup MouseDown arm
//!      (runtime.rs:5000-5002) returns `EventResult::Handled`, consuming the
//!      click BEFORE the generic auto-focus fallback (runtime.rs:6322-6337)
//!      could run — so focus never moves to the search field.
//!
//!   #3 (live search on typing): typing into the focused search field must
//!      produce LIVE matches. RED today: `FindBar::recompute_matches`
//!      (find_bar.rs:704) is the ONLY writer of the `matches` Signal the
//!      counter reads, and it is called from exactly 4 sites
//!      (`set_search_query` / `replace_all` / `set_options_for_test` /
//!      `FindBarBuilder::build`) — NONE on the live keystroke path. A real
//!      keystroke flows TextInput → `FindBarBody::handle` Ignores it → generic
//!      3-phase walk → the focused embedded search `TextField`'s
//!      `insert_at_caret`, which mutates the field's own model (the query SSOT)
//!      — but NOTHING re-runs `recompute_matches`. So the typed query RENDERS
//!      (the paint body subscribes `text_signal()`) yet `match_count` stays 0.
//!
//! ## Band-aid-immune (AP#15)
//!
//! Every step drives the REAL production path (⌘F dispatcher, real MouseDown,
//! real TextInput) and asserts a REAL observable — never a trace / return-value
//! / NextWake proxy:
//!   - ASSERT A reads the live `FocusManager::focused()` id after a real
//!     MouseDown at the search field's CENTER (sourced from the bar's LIVE
//!     committed `content_bounds`, not a constant mirror).
//!   - ASSERT B reads the bar's live query string (`current_search_query()`)
//!     AND the document field's live `EditHistory<openapp_text::GapBuffer>` buffer
//!     (`ax_value_for_test()`) — so typing into the bar must NOT have leaked
//!     into the document (focus-scoping still holds).
//!   - ASSERT C reads `match_count_for_test()` — the count the production
//!     `recompute_matches` → `matches` Signal drives. A stub that merely
//!     renders the query without re-running the find engine leaves it 0.
//!
//! ## NO set_search_query anywhere
//!
//! The witness NEVER calls `set_search_query` (the 1-of-4 recompute site the
//! live keystroke path bypasses). The query is built ONLY by real `TextInput`
//! keystrokes "t","h","e", so a GREEN ASSERT C proves the KEYSTROKE path now
//! re-runs the find engine — the load-bearing #3 fix.
//!
//! ## AP#18 revert-replay
//!
//!   - Reverting the #2 click-to-focus injection (the search-rect MouseDown
//!     focus side-effect) re-REDs ASSERT A (focus stays on the document).
//!   - Reverting the #3 keystroke→recompute wiring re-REDs ASSERT C
//!     (`match_count` stays 0 even though the query rendered).
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! It lands un-`#[ignore]`'d RED and STAYS a permanent regression guard once
//! greened (it forbids the bar from silently regressing to "renders the query
//! but never searches" / "swallows the click but never focuses").
//!
//! Registry: docs/build/phase6.7-findbar/INDEX.md (find-bar live-keystroke +
//! click-to-focus card).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the sibling
/// `find_bar_focus_scoped_input.rs` / `find_bar_live_target_search.rs`
/// harnesses: the text-model factory backs the `TextField` caret + model
/// registration, the findable factory backs the live-search bridge).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Build a per-window [`Runtime`] whose root is a single document
/// [`TextField`] seeded with `content`, laid out at 800x600. Installs an en-US
/// translator so the find-bar labels resolve to their English source (mirrors
/// the sibling find_bar test harnesses). Returns the runtime + the field id.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    (runtime, id)
}

/// Synthesize a real `UiEvent::ImeComposition` (in-flight preedit) — the OS
/// "marked text" update during CJK / accented composition. Routed by the
/// runtime's IME pre-dispatch arm (`runtime.rs:5462`) into the focused widget's
/// bound text model via `ime_set_composition`.
fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.chars().count(), preedit.chars().count())),
    }
}

/// Synthesize a real `UiEvent::ImeCommit` (committed text replacing the
/// preedit). Routed by the runtime's IME pre-dispatch arm (`runtime.rs:5488`)
/// into the focused widget's bound text model via the
/// `ime_replace`/`ime_commit_composition` facade. THIS path early-returns
/// `Handled` at `runtime.rs:5490` BEFORE the dispatch tail's recompute block,
/// so an enumerated editing-key trigger never sees an IME-committed query.
fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

/// Borrow the live document [`TextField`] back from the arena by downcasting
/// the `&dyn Widget` through the `Any` supertrait (the same upcast path the
/// sibling harnesses use). `ax_value_for_test()` reads the field's bound
/// `EditHistory<openapp_text::GapBuffer>` model text — a REAL buffer, not a proxy.
fn live_text_field(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    // p7-3-01b: the arena lives behind `Rc<RefCell<…>>` — project the
    // shared guard onto the concrete widget (`Ref::map`); method-call
    // shapes at the call sites are unchanged via auto-deref.
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("widget present in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded document TextField")
    })
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// The find bar must SEARCH AS YOU TYPE and be CLICK-FOCUSABLE.
///
/// Drives the genuine path end to end: ⌘F surfaces the bar (auto-focusing its
/// embedded search field), focus is moved back to the document, a real
/// MouseDown in the search-field region must RE-FOCUS the search field
/// (ASSERT A / #2), and real keystrokes "t","h","e" must build the query in the
/// bar (not the document — ASSERT B) AND produce live matches (ASSERT C / #3).
#[test]
fn typing_into_search_field_runs_live_search_and_click_refocuses_it() {
    on_main(|| {
        // A document with TWO occurrences of "the": "the quick the".
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(673), "the quick the");
        // The document field is the live find target (the real ⌘F path resolves
        // the focused field; this models that), so the surfaced bar searches a
        // real live-search target exactly as production does.
        runtime.set_find_target_id_for_test(Some(doc_id));

        // (1) Surface the bar via the REAL ⌘F dispatcher path; read the embedded
        //     search field id off the mounted overlay; run one paint pass so the
        //     bar's committed content-bounds + chrome are materialized.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let search_id = runtime
            .find_bar_mut()
            .expect("⌘F must surface the find bar")
            .overlay_search_field_id()
            .expect("the surfaced bar must have drained + recorded its search field id");
        {
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
        }

        // (2) Move focus to the DOCUMENT (the user clicking back into the doc).
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(doc_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "pre-condition: focus is on the document field before the search-rect click"
        );

        // (3) Dispatch a REAL MouseDown at the CENTER of the search-field
        //     sub-rect. Source the geometry from the bar's LIVE committed
        //     content-bounds (NOT a constant mirror): the search field sits in
        //     the bar's left region, left of the match-counter / button cluster.
        //     `x = bar.x + bar.w*0.25` lands inside the inset search box and well
        //     clear of every right-side button; `y = bar center`.
        let bar = runtime
            .find_bar_content_bounds_for_test()
            .expect("surfaced find bar must have committed content-bounds");
        let click = Point::new(
            bar.origin.x + bar.size.width * 0.25,
            bar.origin.y + bar.size.height * 0.5,
        );
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = click.x;
            let __w606_input_1 = click.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        // ── ASSERT A (#2): the click moved focus back to the EMBEDDED search
        //    field. RED today: the in-bar click is consumed as `Handled` with no
        //    focus side-effect, so focus stays on the document.
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(search_id),
            "a click in the bar's search-field region must focus the embedded \
             search field — RED today: FindBar::hit_test_click returns true with \
             no focus side-effect and the find-bar MouseDown arm consumes the \
             click before the generic auto-focus fallback can run"
        );

        // (4) Type "t","h","e" as genuine platform TextInput events. With the
        //     search field focused, these reach it through the focus-scoped
        //     popup-body claim (NOT a set_search_query call anywhere).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "t";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "h";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "e";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        // ── ASSERT B: the bar query is "the" AND the document is UNCHANGED.
        let query = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .current_search_query();
        assert_eq!(
            query, "the",
            "the typed keystrokes must build the bar query (search field focused)"
        );
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "the quick the",
            "typing into the focused search field must NOT leak into the document \
             (focus-scoping holds — no global keystroke capture into the doc)"
        );

        // ── ASSERT C (#3, load-bearing): the typed keystrokes produced LIVE
        //    matches WITHOUT any set_search_query. "the" occurs twice in
        //    "the quick the". RED today: recompute_matches is never re-run on the
        //    keystroke path, so the count stays 0 even though the query rendered.
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .match_count_for_test(),
            2,
            "typing 'the' must produce 2 live matches against 'the quick the' — \
             RED today: the live keystroke path mutates the search field model \
             (query renders) but never re-runs FindBar::recompute_matches, so \
             match_count stays 0"
        );
    });
}

/// A real **Backspace** keystroke that SHRINKS the query must re-run the live
/// search — `match_count` tracks the NEW (smaller) query, not the stale one.
///
/// This is the editing-key path that the original `#3` match ALREADY covered
/// (`Key::Backspace` is in the arm). It pins that coverage as a permanent
/// regression guard alongside the new forward-Delete arm, and proves the
/// recompute fires on a model-SHRINKING edit (not only on growth via
/// TextInput).
///
/// Sequence (NO `set_search_query` anywhere — the query is built and shrunk
/// purely by real keystrokes on the auto-focused search field):
///   - type "t","h","e","x" → query "thex" (0 matches in "the quick the"), then
///   - a real `Backspace` KeyDown pops the trailing "x" → query "the"
///     (2 matches) — assert `match_count` is now 2, NOT stale at 0.
#[test]
fn backspace_keystroke_shrinks_query_and_reruns_live_search() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(674), "the quick the");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // Surface the bar (auto-focuses its embedded search field) + one paint
        // so the chrome materializes (mirrors the primary arm).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let search_id = runtime
            .find_bar_mut()
            .expect("⌘F must surface the find bar")
            .overlay_search_field_id()
            .expect("the surfaced bar must have recorded its search field id");
        {
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
        }
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(search_id),
            "pre-condition: the surfaced bar auto-focuses its embedded search field"
        );

        // Build a NON-matching query "thex" via real TextInput keystrokes.
        for ch in ["t", "h", "e", "x"] {
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = ch;
                let text: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: text.to_string(),
                }
                .build()
            });
        }
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .current_search_query(),
            "thex",
            "the typed keystrokes must build the bar query"
        );
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .match_count_for_test(),
            0,
            "'thex' has no occurrence in 'the quick the' — 0 live matches"
        );

        // ── A real Backspace pops the trailing "x" → "the" (2 matches). The
        //    recompute must fire on this SHRINKING edit (Backspace was already
        //    in the editing-key set — this pins it).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .current_search_query(),
            "the",
            "Backspace must pop the trailing 'x' from the search query"
        );
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "the quick the",
            "Backspace on the focused search field must NOT touch the document \
             (focus-scoping holds)"
        );
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .match_count_for_test(),
            2,
            "shrinking the query 'thex'→'the' via a real Backspace must re-run \
             the live search → 2 matches in 'the quick the' (NOT stale at 0)"
        );
    });
}

/// A real **forward-Delete** keystroke that changes the match set must re-run
/// the live search — `match_count` updates to the NEW value, NOT stale.
///
/// THIS is the council BLOCK gap: `Key::Delete` is neither `Key::Character(_)`
/// nor `Key::Backspace`, so the original `#3` `is_editing_key` match in
/// `Runtime::dispatch_event_inner` (runtime.rs ~6463) MISSED it. The search
/// field's own `delete_at_caret` (text_field.rs:1704-1713) DOES mutate the
/// query model (the query re-renders), but the recompute never fires, so the
/// match count is left STALE.
///
/// Sequence (NO `set_search_query` anywhere):
///   - type "x","t","h","e" → query "xthe" (0 matches in "the quick the"), then
///   - a real `Home` KeyDown moves the search field's caret to byte 0, then
///   - a real forward-`Delete` KeyDown removes the leading "x" → query "the"
///     (2 matches) — assert `match_count` is now 2.
///
/// RED at HEAD (before the `| Key::Delete` fix): the query correctly becomes
/// "the" (the field model mutated) but `match_count` stays 0 — the `#3` trigger
/// never fires for `Key::Delete`. AP#18: reverting `| Key::Delete` re-REDs this
/// arm for exactly that reason.
#[test]
fn forward_delete_keystroke_changes_match_set_and_reruns_live_search() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(675), "the quick the");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // Surface the bar (auto-focuses its embedded search field) + one paint.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let search_id = runtime
            .find_bar_mut()
            .expect("⌘F must surface the find bar")
            .overlay_search_field_id()
            .expect("the surfaced bar must have recorded its search field id");
        {
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
        }
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(search_id),
            "pre-condition: the surfaced bar auto-focuses its embedded search field"
        );

        // Build a NON-matching query "xthe" via real TextInput keystrokes. The
        // leading "x" makes it 0 matches; deleting it forward yields "the".
        for ch in ["x", "t", "h", "e"] {
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = ch;
                let text: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: text.to_string(),
                }
                .build()
            });
        }
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .current_search_query(),
            "xthe",
            "the typed keystrokes must build the bar query"
        );
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .match_count_for_test(),
            0,
            "'xthe' has no occurrence in 'the quick the' — 0 live matches"
        );

        // Move the search field's caret to byte 0 (Home), then forward-Delete
        // the leading "x". Home is a pure caret move (not an editing key), so it
        // does not itself trigger a recompute.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Delete,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // The query model DID mutate: "xthe" → "the". (At HEAD this assertion is
        // GREEN even pre-fix — the field's delete_at_caret runs; what is RED is
        // the STALE match count below.)
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .current_search_query(),
            "the",
            "forward-Delete at byte 0 must remove the leading 'x' → 'the'"
        );
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "the quick the",
            "forward-Delete on the focused search field must NOT touch the \
             document (focus-scoping holds)"
        );

        // ── LOAD-BEARING (the Key::Delete gap): the changed query "the" must
        //    produce 2 live matches. RED at HEAD: Key::Delete is not in the `#3`
        //    is_editing_key match, so recompute never fires and match_count stays
        //    STALE at 0 even though the query correctly re-rendered as "the".
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .match_count_for_test(),
            2,
            "a forward-Delete that changes the query 'xthe'→'the' must re-run the \
             live search → 2 matches in 'the quick the' — RED at HEAD: Key::Delete \
             is neither Character nor Backspace so the #3 recompute trigger never \
             fires and match_count stays STALE at 0"
        );
    });
}

/// A real **IME composition + commit** (CJK) into the focused search field must
/// re-run the live search — `match_count` tracks the IME-committed query, NOT
/// stale at 0.
///
/// THIS is the 4th, band-aid-immune arm. The IME path is structurally INVISIBLE
/// to ANY enumerated editing-key trigger: `UiEvent::ImeComposition` /
/// `UiEvent::ImeCommit` are handled in the runtime's IME PRE-dispatch arm
/// (`runtime.rs:5462-5491`), which early-returns `EventResult::Handled` at
/// `runtime.rs:5486`/`5490` BEFORE the dispatch tail's recompute block (the
/// former `is_editing_key` enumeration at `runtime.rs ~6466`) can run. So a
/// composed CJK / accented query mutates the focused search field's bound model
/// (the query SSOT — the IME facade writes it) and RENDERS, yet the match count
/// is left STALE — exactly the recurring defect's 3rd gap.
///
/// An OUTCOME-BASED trigger that fires on ANY search-query-model change
/// (per-frame compare of `current_search_query()` against the bar's
/// last-recomputed query) covers this by construction: it is independent of
/// WHICH dispatch arm handled the event, so IME's early-return no longer
/// matters.
///
/// Sequence (NO `set_search_query` anywhere — the query is built purely by real
/// IME events on the auto-focused search field):
///   - `ImeComposition("日本")` then `ImeComposition("日本語")` build an in-flight
///     preedit, then
///   - `ImeCommit("日本語")` commits it → query "日本語" (2 matches in the seeded
///     document "日本語 検索 日本語") — assert `match_count` is now 2, NOT stale at 0.
///
/// RED at HEAD 006fcf888 (the enumeration never sees the IME-committed query so
/// the recompute never fires). AP#18: reverting the outcome-based trigger
/// re-REDs this arm.
#[test]
fn ime_commit_into_search_field_reruns_live_search() {
    on_main(|| {
        // A document with TWO occurrences of the CJK token "日本語".
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(676), "日本語 検索 日本語");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // Surface the bar (auto-focuses its embedded search field) + one paint.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let search_id = runtime
            .find_bar_mut()
            .expect("⌘F must surface the find bar")
            .overlay_search_field_id()
            .expect("the surfaced bar must have recorded its search field id");
        {
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
        }
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(search_id),
            "pre-condition: the surfaced bar auto-focuses its embedded search field"
        );

        // Compose then commit the CJK query "日本語" via REAL IME events. No
        // TextInput, no set_search_query — purely the IME path. The
        // outcome-based recompute trigger lives in the dispatch tail of the OUTER
        // `dispatch_event` wrapper, reached after EVERY dispatched event
        // (including the IME pre-dispatch arm, which early-returns `Handled` from
        // `dispatch_event_inner`), so the recompute fires on the commit dispatch
        // below — no separate frame/tick is needed.
        let _ = runtime.dispatch_event(&ime_composition("日本"));
        let _ = runtime.dispatch_event(&ime_composition("日本語"));
        let _ = runtime.dispatch_event(&ime_commit("日本語"));

        // ── ASSERT B: the bar query is the committed CJK token AND the document
        //    is UNCHANGED (focus-scoping holds — the IME commit went to the
        //    search field, not the doc).
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .current_search_query(),
            "日本語",
            "the IME-committed text must build the bar query (search field focused)"
        );
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "日本語 検索 日本語",
            "an IME commit into the focused search field must NOT leak into the \
             document (focus-scoping holds)"
        );

        // ── LOAD-BEARING (the IME gap): the IME-committed query "日本語" must
        //    produce 2 live matches. RED at HEAD: the IME pre-dispatch arm
        //    early-returns Handled before the enumerated recompute block, so the
        //    recompute never fires and match_count stays STALE at 0 even though
        //    the query correctly rendered as "日本語".
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .match_count_for_test(),
            2,
            "an IME commit that sets the query to '日本語' must re-run the live \
             search → 2 matches in '日本語 検索 日本語' — RED at HEAD: the IME path \
             early-returns Handled before the enumerated recompute trigger so \
             match_count stays STALE at 0"
        );
    });
}
