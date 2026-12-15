//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB5** (forwarding-seam witness).
//!
//! EXPECTED TO FAIL until phase6.7-findbar **card FB5** (the `find_bar_view()` /
//! `find_bar_mut()` re-point: from the `Option<Box<dyn FindBarOverlay>>` slot to
//! a lookup of the mounted `Popup<FindBarBody>` in the arena, forwarding the
//! resolving ops with the real arena). The companion regression-constraint card
//! re-derived on base `c1cdfc0b4`.
//!
//! ## Gap (file:line, re-derived on c1cdfc0b4)
//! - `find_bar` field is `Option<Box<dyn FindBarOverlay>>` —
//!   `crates/openapp-widget/src/runtime.rs:633` (Stage-2 mandate: becomes
//!   `Option<PopupId>`).
//! - `find_bar_view()` split-borrows `self.arena` + `self.find_bar` and forwards
//!   into the **Box slot** — `crates/openapp-widget/src/runtime.rs:9334`
//!   (returns `FindBarView` at `runtime.rs:13386`). It must instead look up the
//!   mounted `Popup<FindBarBody>` (find_bar `PopupId` → `arena.get(widget_id)` →
//!   downcast to the body) and forward the identical method surface with the
//!   real arena.
//! - `find_bar_mut()` — `crates/openapp-widget/src/runtime.rs:9317` (same
//!   re-point need).
//! - The Cmd+F surface today is a Runtime-owned overlay (NOT a popup): it never
//!   calls `push_popup`, so `popup_stack_depth()` stays `0`
//!   (`crates/openapp-widget/src/runtime.rs:2534` `push_popup` /
//!   `runtime.rs:9160` the `surface_find_bar` constructor path).
//!
//! ## Why this is RED at HEAD (genuine downstream assertion — not setup/proxy)
//! After Cmd+F the bar is stored in the `Box<dyn FindBarOverlay>` slot and is
//! NOT mounted into the arena as a popup. So:
//! - `runtime.popup_stack_depth() == 0` (no `push_popup` on the find-bar path);
//! - `runtime.popup_stack_topmost_id() == None`;
//! - `find_bar_view()` therefore cannot be resolving into a mounted-popup body
//!   (there is no popup body in the arena to resolve into).
//! The witness fails at the `popup_stack_depth() >= 1` / topmost-id-in-arena
//! assertion — a REAL observable of the mount, driven through the production
//! Cmd+F dispatcher path. The band-aid-immune live-model assertion (below) is
//! ALSO checked so a future shim that mounts an *empty* popup while still
//! forwarding to a dropped Box slot cannot green this: the live external
//! TextField's `find_highlight` must be written through the re-pointed accessor,
//! and the query must read back from the mounted body via the same accessor.
//!
//! ## Band-aid immunity (AP#15)
//! Drives the PRODUCTION Cmd+F path (`dispatch_event(cmd_f)`), then asserts:
//!  1. the LIVE *external* target's model mutation — `find_highlight_for_test()
//!     == Some(6..11)` on the focused TextField — written *through* the
//!     re-pointed `find_bar_view().set_search_query(...)` accessor (a shim that
//!     forwards to a stale/empty body cannot move the live cell);
//!  2. the bar's own query state read back from the **mounted-popup body** via
//!     `find_bar_view().current_search_query() == "world"` (the body holds the
//!     state, not a dropped Box slot);
//!  3. the genuine MOUNT: `popup_stack_depth() >= 1` and
//!     `popup_stack_topmost_id()` resolves to a widget present in `arena`.
//! No return-value / trace / NextWake proxy is used — every assertion is a real
//! model cell, a real query readback, or a real popup-stack entry.
//!
//! ## AP#18 revert-replay
//! Revert the FB5 accessor re-point (restore the Box-slot forward + drop the
//! `push_popup` on the find-bar path) and this witness goes RED again at the
//! `popup_stack_depth() >= 1` assertion. The live-model + query-readback
//! assertions guard against a band-aid that mounts an empty popup: reverting
//! the *forwarding* alone (while keeping the mount) flips assertion (1)/(2) RED.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//! This witness lands UN-`#[ignore]`'d and STAYS RED until card FB5 greens it.
//! Weakening, deleting, or ignoring it is an AP#18 violation.
//!
//! ## Registry
//! docs/build/phase6.7-findbar/INDEX.md (gap FB5).

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the sibling
/// `find_bar_live_target_search.rs` harness — the live-search path needs BOTH
/// the text-model registry and the findable registry installed).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`] as the
/// root. Returns the runtime + the field's arena id. Installs an en-US
/// translator over this crate's i18n catalog (matches the sibling harness so
/// label resolution is deterministic).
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
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    (runtime, id)
}

/// Borrow the live external TextField back from the arena by downcasting the
/// `&dyn Widget` through the `Any` supertrait (the same upcast path the
/// FindableBridge uses; mirrors the sibling harness's `live_text_field`).
fn live_text_field(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    // p7-3-01b: the arena lives behind `Rc<RefCell<…>>` — project the
    // shared guard onto the concrete widget (`Ref::map`); method-call
    // shapes at the call sites are unchanged via auto-deref.
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("external target present in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded external TextField")
    })
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB5: `find_bar_view()` resolves into the **mounted-popup `FindBarBody`** —
/// not the dropped `Box<dyn FindBarOverlay>` slot.
///
/// Three observables, all real:
///   (1) the LIVE *external* TextField's `find_highlight` is written via the
///       re-pointed accessor (`Some(6..11)` for query "world" in "hello world");
///   (2) the query reads back from the mounted body
///       (`current_search_query() == "world"`);
///   (3) a popup is genuinely mounted (`popup_stack_depth() >= 1` and the
///       topmost popup widget id is present in the arena).
///
/// RED at HEAD: the bar is a `Box<dyn FindBarOverlay>` overlay that never calls
/// `push_popup`, so (3) fails (`popup_stack_depth() == 0`).
#[test]
fn find_bar_view_resolves_into_mounted_popup_body() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(671), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Production surface path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // The accessor must resolve a view (whether over the Box slot today or
        // the mounted body after the fix).
        {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a find bar");
            view.set_search_query("world");

            // (2) The body holds the query state, read back via the SAME
            //     re-pointed accessor (band-aid immunity: a dropped Box slot
            //     cannot be the source).
            assert_eq!(
                view.current_search_query(),
                "world",
                "the query must read back from the mounted-popup FindBarBody \
                 through find_bar_view(), not a dropped Box slot"
            );
        }

        // (1) The LIVE external target's find_highlight was written THROUGH the
        //     re-pointed accessor — proves the resolving op forwarded into a
        //     live target, not a stale/empty body.
        assert_eq!(
            live_text_field(&runtime, id).find_highlight_for_test(),
            Some(6..11),
            "set_search_query through find_bar_view() must write the LIVE \
             external TextField's find_highlight (match 'world' = 6..11)"
        );

        // (3) The genuine MOUNT: the find bar is an arena-mounted popup, not a
        //     Runtime-owned Box overlay. RED at HEAD (no push_popup on the
        //     find-bar path -> depth 0).
        assert!(
            runtime.popup_stack_depth() >= 1,
            "the find bar must be a real arena-mounted Popup<FindBarBody> \
             (push_popup) — popup_stack_depth() was 0 (still the Box-slot overlay)"
        );
        let topmost = runtime
            .popup_stack_topmost_id()
            .expect("a mounted find-bar popup must be the topmost popup")
            .widget_id();
        assert!(
            runtime.arena().get(topmost).is_some(),
            "the mounted find-bar popup body widget must be present in the arena \
             (find_bar_view() forwards into THIS body, not the Box slot)"
        );
    });
}

/// FB5 companion: `find_bar_mut()` (the lower-level accessor that 6 of the 8
/// landed witnesses lean on) must ALSO resolve while a real popup is mounted —
/// guards against re-pointing only `find_bar_view()` and leaving `find_bar_mut`
/// pointing at a stale Box slot.
///
/// RED at HEAD for the same reason as the primary witness: the find bar is not
/// a mounted popup (`popup_stack_depth() == 0`).
#[test]
fn find_bar_mut_present_while_popup_mounted() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(672), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // The mut accessor resolves (over the Box slot today; over the mounted
        // body after the fix).
        assert!(
            runtime.find_bar_mut().is_some(),
            "Cmd+F must surface a bar reachable via find_bar_mut()"
        );

        // The genuine MOUNT, asserted independently of the accessor shape.
        assert!(
            runtime.popup_stack_depth() >= 1,
            "find_bar_mut() must resolve into a mounted Popup<FindBarBody> — \
             popup_stack_depth() was 0 (still the Box-slot overlay)"
        );
        let topmost = runtime
            .popup_stack_topmost_id()
            .expect("a mounted find-bar popup must be the topmost popup")
            .widget_id();
        assert!(
            runtime.arena().get(topmost).is_some(),
            "the mounted find-bar popup body widget must be present in the arena"
        );
    });
}
