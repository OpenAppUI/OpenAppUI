//! ===========================================================================
//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB4** (`find_target_id` clobber guard)
//! ===========================================================================
//!
//! EXPECTED TO FAIL until phase6.7-findbar **FB4** (per-`TextField`
//! "do-NOT-register-as-Findable" opt-out, wired so the find bar's internal
//! search + replace `TextField`s are invisible to the `find_target_id`
//! tracker).
//!
//! ## Band-aid-immune observable
//! After the genuine production focus path runs twice —
//!   1. real `dispatch_event(MouseDown)` on the EXTERNAL document field, then
//!      `tick(&[], …)` so the focus-event drain
//!      (`crates/openapp-widget/src/runtime.rs:10527-10534`) sees `FocusGained`
//!      on a Findable widget and sets `find_target_id = external_id`;
//!   2. real `dispatch_event(MouseDown)` on the bar's INTERNAL search field,
//!      then `tick(&[], …)` so the SAME drain runs again —
//! the witness reads the REAL per-window `find_target_id` `Cell` via
//! `Runtime::find_target_id_for_test()` and the REAL match count via
//! `Runtime::find_bar_view().match_count_for_test()`:
//!   * `find_target_id_for_test() == external_id` (NOT the search-box id), AND
//!   * surfacing ⌘F + querying "hello" reports **2** matches (the EXTERNAL
//!     field holds "hello world hello"; the empty search box would report 0).
//!
//! This is band-aid-immune because it drives the *production* MouseDown →
//! `FocusGained` → tick-drain → `is_widget_findable` gate
//! (`runtime.rs:10533` ⇒ `FindableRegistry::is_widget_findable`,
//! `crates/openapp-widget/src/findable_registry.rs:176-178`) and reads the real
//! `find_target_id` `Cell` (`runtime.rs:627`) + the real match count against
//! the live target — never a return-value / trace / `NextWake` proxy. A stub
//! that "remembers the external id" elsewhere cannot satisfy it: the drain
//! UNCONDITIONALLY overwrites `find_target_id` on every `FocusGained` whose
//! widget `is_widget_findable()`. The ONLY way to preserve the external target
//! is to make the search box genuinely non-Findable so that gate returns false.
//!
//! ## Why RED today (the gap)
//! `TextField` is UNCONDITIONALLY `Findable`: its `Widget::register_findable`
//! override (`crates/openapp-widgets/src/text_field.rs:2872-2880`) ALWAYS calls
//! `register_text_field_findable::<M>(registry, my_id)` and returns
//! `Some(FindableId)`. The arena fires that override at insert time
//! (`crates/openapp-widget/src/arena.rs:1305-1311`). So the bar's internal
//! search `TextField` registers itself, and the moment focus lands on it the
//! focus-event drain at `runtime.rs:10527-10534` (byte-identical twin at
//! `runtime.rs:10234-10241`) CLOBBERS `find_target_id` to the search-box id —
//! and ⌘F then searches the empty search box (0 matches) instead of the
//! external document. There is **no opt-out today** (`exclude_from_find`
//! does not exist on `TextFieldBuilder`), so the second focus drain overwrites
//! the external target → the `find_target_id_for_test() == external_id`
//! assertion fails at the genuine downstream check.
//!
//! NOTE on RED shape: FB4 is the mandatory correctness guard that must land
//! *with / before* FB2 (embed the real `TextField` search input). On `main`
//! today the bar self-paints its query (no arena `TextField` child), so the
//! clobber is not yet *live in the bar* — but it becomes live the instant FB2
//! mounts a real search `TextField`. This witness pins the guard directly: it
//! constructs the bar's internal search field via the FB4 opt-out
//! (`.exclude_from_find()`) and proves the drain skips it. Until the opt-out
//! builder + the `register_findable` short-circuit land, this file does not
//! compile/run green — the opt-out *is* the gap. Once FB4 lands, the assertion
//! is a true downstream behavioral check (the search box is non-Findable, so
//! the drain preserves the external `find_target_id`).
//!
//! ## Production mechanism it greens on
//! FB4 adds a `register_as_findable: bool` (default `true`) to
//! `TextFieldBuilder<M>` (`text_field.rs:436-492`) + the built `TextField<M>`,
//! seeded `true` in `text_field()` (`text_field.rs:504+`), with a builder
//! method `exclude_from_find()` (`text_field.rs:561+`) that sets it `false`.
//! The `Widget::register_findable` override (`text_field.rs:2872-2880`) branches
//! on it FIRST: `if !self.register_as_findable { return None; }` BEFORE calling
//! `register_text_field_findable`. Returning `None` means the arena registers
//! nothing → `findable_id_for(search_box)` is `None` →
//! `is_widget_findable(search_box) == false` → the focus drain at
//! `runtime.rs:10533` SKIPS the search box → `find_target_id` is preserved on
//! the external target. The same `is_widget_findable` gate the runtime already
//! uses to set `find_target_id` is fed directly by the override's return value,
//! so NO `runtime.rs` change is needed.
//!
//! ## AP#18 revert-replay
//! After FB4 greens this, reverting the `register_findable` short-circuit (so
//! the override unconditionally re-registers the search `TextField`) re-registers
//! the search box → `is_widget_findable(search_box) == true` → the second focus
//! drain CLOBBERS `find_target_id` to the search-box id → both assertions go RED
//! again (`find_target_id != external_id`; the query targets the empty search
//! box and reports 0 matches, not 2).
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//! This witness lands un-`#[ignore]`'d and STAYS RED until FB4 greens it. It is
//! the MANDATORY correctness guard for the Phase 6.7 mandate (per MANDATE.md
//! §"MANDATORY correctness guard"): an embedded search field must NOT clobber
//! `find_target_id` and make the bar target its own search box. Deleting /
//! ignoring it removes the only behavioral proof that ⌘F keeps targeting the
//! external document once a real `TextField` search input exists.
//!
//! ## Registry
//! docs/build/phase6.7-findbar/INDEX.md (gap FB4).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{column, text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the sibling
/// `find_bar_live_target_search.rs` / `behav_fb1_*` harnesses).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Build a `Runtime` whose root is a `Column` stacking the EXTERNAL document
/// field (top) over the bar's INTERNAL search field (bottom). The external
/// field is an ordinary Findable `TextField`; the search field is built with
/// the FB4 opt-out so it is invisible to the `find_target_id` tracker.
///
/// Returns `(runtime, external_id, search_box_id)` — the two child ids are
/// read back out of the mounted `Column` (declaration order) after
/// `register_children` mints them on insert.
fn make_runtime(window_id: WindowId) -> (Runtime, WidgetId, WidgetId) {
    install_defaults();
    // Install an en-US translator so the "No matches" / match-counter labels
    // resolve to their English source (mirrors the sibling find_bar harness).
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));

    // EXTERNAL document field — ordinary Findable TextField, "hello world hello"
    // ⇒ exactly two "hello" matches when the bar targets it.
    let external: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
        openapp_text::GapBuffer::from("hello world hello".to_string()),
    ))
    .build();

    // The bar's INTERNAL search field — built with the FB4 opt-out so it must
    // NOT register as Findable. Empty content (a freshly surfaced search box)
    // ⇒ if the drain wrongly retargets the bar to THIS field, a "hello" query
    // reports 0 matches.
    let search_box: TextField<EditHistory<openapp_text::GapBuffer>> =
        text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .exclude_from_find()
            .build();

    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let root = runtime.scope_run(|| column().child(external).child(search_box));

    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    // Tall + wide so the two stacked fields occupy clearly disjoint vertical
    // bands and each is hit-testable by a MouseDown.
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });

    // Read the two child ids back from the mounted Column (declaration order:
    // external first, search box second).
    let mut child_ids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root Column present in arena")
        .children(&mut child_ids);
    assert_eq!(
        child_ids.len(),
        2,
        "the root Column must have mounted exactly two TextField children"
    );
    // Warm-up tick so the connected layout pass populates the children's
    // bounds in the hit-test map — the two fields stack at the top (each
    // ~27.6px tall: external ⊂ y∈[0,27.6], search box ⊂ y∈[27.6,55.2]), so
    // the per-band click coordinates below land on the right field.
    let mut painter = MockPainter::default();
    runtime.tick(&[], VIEWPORT, &mut painter);
    (runtime, child_ids[0], child_ids[1])
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// FB4 — the bar's internal search field must NOT clobber `find_target_id`.
/// After clicking the external field (drain sets `find_target_id = external`)
/// then clicking the bar's search field (drain MUST skip it), the real
/// `find_target_id` `Cell` still holds the external id, and a ⌘F "hello"
/// query reports 2 matches against the EXTERNAL field — not 0 against the
/// empty search box.
#[test]
fn search_field_does_not_clobber_find_target_id() {
    on_main(|| {
        let (mut runtime, external_id, search_box_id) = make_runtime(wid(401));
        assert_ne!(
            external_id, search_box_id,
            "the two fields must have distinct ids"
        );

        // 1) Click the EXTERNAL field (top band, y∈[0,27.6]) + drain. The
        //    genuine focus drain at runtime.rs:10512-10534 sets
        //    find_target_id = external_id because the external TextField IS
        //    Findable.
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 13.0;
            let runtime: &mut Runtime = __w606_input_0;
            let y: f32 = __w606_input_1;

            let mut painter = MockPainter::default();
            runtime.tick(
                &[{
                    let __w606_input_0 = 400.0;
                    let __w606_input_1 = y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                }],
                VIEWPORT,
                &mut painter,
            );
        };
        assert_eq!(
            runtime.find_target_id_for_test(),
            Some(external_id),
            "after clicking the external Findable field, the focus drain must \
             set find_target_id to the external field id"
        );

        // 2) Click the bar's INTERNAL search field (next band, y∈[27.6,55.2])
        //    + drain. With the FB4 opt-out, register_findable returned None for
        //    this field, so is_widget_findable(search_box) == false and the
        //    drain SKIPS it — find_target_id is PRESERVED on the external
        //    target. On main (no opt-out) the search box IS Findable → the
        //    drain CLOBBERS find_target_id to search_box_id → RED here.
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 40.0;
            let runtime: &mut Runtime = __w606_input_0;
            let y: f32 = __w606_input_1;

            let mut painter = MockPainter::default();
            runtime.tick(
                &[{
                    let __w606_input_0 = 400.0;
                    let __w606_input_1 = y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                }],
                VIEWPORT,
                &mut painter,
            );
        };

        // Observable A (band-aid-immune): the real find_target_id Cell still
        // points at the external document, NOT the search box.
        assert_eq!(
            runtime.find_target_id_for_test(),
            Some(external_id),
            "the bar's internal search field must NOT clobber find_target_id — \
             it must stay on the external document (got search_box_id={:?})",
            search_box_id
        );
        assert_ne!(
            runtime.find_target_id_for_test(),
            Some(search_box_id),
            "find_target_id must never resolve to the bar's own search box"
        );

        // Observable B (band-aid-immune): ⌘F + a "hello" query targets the
        // EXTERNAL field's live model ("hello world hello" ⇒ 2) — proving the
        // preserved find_target_id really drives the search, not a stale id.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        view.set_search_query("hello");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "⌘F must search the EXTERNAL field (two 'hello' in 'hello world \
             hello') — a clobbered target would search the empty search box \
             and report 0"
        );
    });
}
