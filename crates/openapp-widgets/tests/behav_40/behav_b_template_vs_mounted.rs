//! **CLASS B — TEMPLATE vs MOUNTED (lifecycle sweep).**
//!
//! Builder-time configuration that a widget reads AFTER mount is a class-B
//! hazard when the *mounted* instance is a different object from the *template*
//! the app configured: a delegating wrapper drains its inner child into the
//! arena, the arena-resident child is what paints / is announced, and any
//! builder field the wrapper kept only on itself is lost the moment the drain
//! runs. The canonical instance is G25/G55 — `FontPicker::accessibility_label`
//! dropped once mounted (the arena combobox announced with no name).
//!
//! The existing G14h suite
//! (`behav_13::behav_g14h_b1_accessibility_label`) reads
//! `Widget::accessibility(&w)` on the UN-MOUNTED template — the PRE-drain path
//! that `font_picker.rs`'s own rustdoc says "holds only before the drain, i.e.
//! never in a real app." These witnesses instead MOUNT each delegating wrapper
//! through `HeadlessHarness` and read the label back off the PUBLISHED arena
//! node (`find_by_role` on the announced label), pinning the *mounted* path the
//! template test cannot see — the invariant, never derived geometry.
//!
//! Members pinned here:
//!   * `font_picker.rs` register_children drain (G25 fix at font_picker.rs:346-361)
//!     — GREEN control: RED if the drain-carry is reverted.
//!   * `inline_file_picker.rs` build-time carry (line 905-912 + the fluent
//!     `accessibility_label`) — GREEN control: the second delegate-post-drain
//!     wrapper.
//!   * `popup_when` host re-minted inside a reactive rebuild scope
//!     (reactive.rs:1111-1115 documented footgun) — RED: the per-instance
//!     `mounted: Rc<Cell<Option<PopupId>>>` tracking is lost across the
//!     re-mint, so a rebuild while `open == true` mounts a SECOND copy.
//!
//! RED for each `assert!` message is stated inline. DO NOT `#[ignore]`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::{dynamic, popup_when, WidgetApp};
use openapp_widgets::{column, font_picker, inline_file_picker, text};

const WINDOW: Size = Size {
    width: 800.0,
    height: 600.0,
};

// ─────────────────────────────────────────────────────────────────────────────
// FontPicker (G25/G55) — the a11y label MUST survive the arena drain.
// ─────────────────────────────────────────────────────────────────────────────

/// CLASS B — instance `font_picker.rs:346-361` (register_children drain).
///
/// RED means: the mounted FontPicker's arena-resident combobox is published
/// UNNAMED — the `.accessibility_label("Font family")` set on the wrapper was
/// dropped at the drain (the historical G25 defect). GREEN proves the drain
/// carries the wrapper's name onto the drained child so a real AT user hears
/// the field name, not just the value "Arial".
#[test]
fn font_picker_label_survives_the_arena_drain() {
    on_main(|| {
        let selected = Signal::new(String::from("Arial"));
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column().child(font_picker(selected.clone()).accessibility_label("Font family")),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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

        // Read the label back off the LIVE, published arena node — not the
        // un-mounted template's `Widget::accessibility`.
        let hit = harness
            .find(openapp_platform::query::Query::role(
                AxRole::ComboBox,
                Some("Font family"),
            ))
            .unique_ax();
        assert!(
            hit.is_some(),
            "MOUNTED FontPicker must publish an AxRole::ComboBox announced as \
             'Font family'; found none — the drain dropped the wrapper's \
             accessibility_label (class B: template kept the name, mounted \
             child did not). ax_hits() = {:?}",
            harness
                .find(openapp_platform::query::Query::role(AxRole::ComboBox, None))
                .into_ax()
                .iter()
                .map(|h| h.announced_label.clone())
                .collect::<Vec<_>>()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// InlineFilePicker — the second delegate-post-drain wrapper.
// ─────────────────────────────────────────────────────────────────────────────

/// CLASS B — instance `inline_file_picker.rs:1458-1465` (accessibility()
/// delegates to the inner Tree; "wrapper publishes nothing post-drain, mirrors
/// FontPicker").
///
/// RED means: the mounted picker's arena-resident Tree is published UNNAMED —
/// the same drop shape as G25. GREEN proves the picker carries its label onto
/// the Tree at build time (inline_file_picker.rs:905-912 and the fluent
/// `accessibility_label`), so the discipline holds for BOTH delegating
/// wrappers in the crate.
#[test]
fn inline_file_picker_label_survives_the_arena_drain() {
    on_main(|| {
        let root = std::env::temp_dir();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column().child(inline_file_picker(root.clone()).accessibility_label("Files")),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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

        let hit = harness
            .find(openapp_platform::query::Query::role(
                AxRole::Tree,
                Some("Files"),
            ))
            .unique_ax();
        assert!(
            hit.is_some(),
            "MOUNTED InlineFilePicker must publish an AxRole::Tree announced as \
             'Files'; found none — the drain dropped the wrapper's \
             accessibility_label (class B). tree labels = {:?}",
            harness
                .find(openapp_platform::query::Query::role(AxRole::Tree, None))
                .into_ax()
                .iter()
                .map(|h| h.announced_label.clone())
                .collect::<Vec<_>>()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// popup_when — the cascade re-mint member (reactive.rs:1111-1115).
// ─────────────────────────────────────────────────────────────────────────────

/// CLASS B — instance `reactive.rs:1111-1115` + `popup_when` constructor's
/// fresh `mounted: Rc::new(Cell::new(None))`.
///
/// A `popup_when` host carries its "is a popup already mounted" bookkeeping in
/// a per-INSTANCE `Rc<Cell<Option<PopupId>>>`. When the host is re-minted by an
/// enclosing reactive rebuild scope (`dynamic` here), the NEW instance
/// starts with fresh (None) tracking while `open` still reads `true`, so its
/// first reconcile mounts a SECOND copy of the already-open modal — the
/// template's mount-state is lost across the re-mint.
///
/// RED means: `open_popup_count() == 2` after a rebuild while open — the
/// documented double-mount. GREEN would mean the framework hardened the host so
/// mount-tracking survives (or is dismissed on) the re-mint. Observable is the
/// real runtime popup stack (`open_popup_count`), never `EventResult`.
#[test]
fn popup_when_host_reminted_under_dynamic_does_not_double_mount() {
    on_main(|| {
        let open = Signal::new(false);
        let rebuild = Signal::new(0_u32);

        let app = WidgetApp::new({
            let open = open.clone();
            let rebuild = rebuild.clone();
            move || {
                let open = open.clone();
                WidgetApp::root(column().child(dynamic(rebuild.clone(), (), move |_key, _| {
                    let open = open.clone();
                    popup_when(open.clone(), || text("cell grid"))
                })))
            }
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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
        assert_eq!(harness.open_popup_count(), 0, "closed: no popup mounted");

        // OPEN — one modal.
        open.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            1,
            "open.set(true) mounts exactly one popup"
        );

        // Re-mint the ENCLOSING scope while the modal is still open.
        rebuild.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            1,
            "a rebuild of the popup_when host's enclosing scope must NOT mount a \
             SECOND copy of the already-open modal — RED (== 2) is the class-B \
             defect: the re-minted host got fresh mount-tracking and re-opened \
             (reactive.rs:1111-1115). The mounted popup-stack state must not \
             live only on the discarded template instance."
        );
    });
}

/// CLASS B — L3 fix arm: host re-minted while CLOSED, then opened → exactly ONE
/// mount. The re-mint before any open must not seed a stale registry slot; the
/// first `open.set(true)` after the re-mint opens exactly one popup.
#[test]
fn popup_when_reminted_while_closed_then_opened_mounts_one() {
    on_main(|| {
        let open = Signal::new(false);
        let rebuild = Signal::new(0_u32);

        let app = WidgetApp::new({
            let open = open.clone();
            let rebuild = rebuild.clone();
            move || {
                let open = open.clone();
                WidgetApp::root(column().child(dynamic(rebuild.clone(), (), move |_key, _| {
                    let open = open.clone();
                    popup_when(open.clone(), || text("cell grid"))
                })))
            }
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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
        assert_eq!(harness.open_popup_count(), 0, "closed: no popup mounted");

        // Re-mint the enclosing scope while CLOSED.
        rebuild.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            0,
            "a re-mint while closed must not mount anything"
        );

        // Now open — exactly one.
        open.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            1,
            "opening after a closed re-mint mounts exactly one popup"
        );
    });
}

/// CLASS B — L3 fix arm: `open.set(false)` AFTER a re-mint dismisses the ONE
/// mounted copy. The re-minted host reads the shared (signal-keyed) registry
/// slot, so its reconcile knows about the popup the PRIOR instance mounted and
/// dismisses it — the binding, not the instance, owns the mount.
#[test]
fn popup_when_close_after_remint_dismisses_the_one_copy() {
    on_main(|| {
        let open = Signal::new(false);
        let rebuild = Signal::new(0_u32);

        let app = WidgetApp::new({
            let open = open.clone();
            let rebuild = rebuild.clone();
            move || {
                let open = open.clone();
                WidgetApp::root(column().child(dynamic(rebuild.clone(), (), move |_key, _| {
                    let open = open.clone();
                    popup_when(open.clone(), || text("cell grid"))
                })))
            }
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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

        open.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(harness.open_popup_count(), 1, "open mounts one");

        rebuild.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(harness.open_popup_count(), 1, "re-mint keeps exactly one");

        open.set(false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            0,
            "closing after a re-mint dismisses the ONE mounted copy — the \
             re-minted host reads the shared signal-keyed slot, not a fresh one"
        );
    });
}

/// CLASS B — L3 fix arm, pinning the BY-DESIGN survival: when the SOLE host is
/// removed while `open == true` (its enclosing branch drops the `popup_when`
/// entirely), the modal PERSISTS — the mount is bound to the `open` signal, not
/// to any host instance, and `open` still reads `true`. Dismissal is driven by
/// the signal (`open.set(false)`), never by tree shape. Pinned so a future
/// change to instance-scoped teardown is caught.
#[test]
fn popup_when_host_removed_while_open_survives_by_design() {
    on_main(|| {
        let open = Signal::new(false);
        let rebuild = Signal::new(0_u32);

        let app = WidgetApp::new({
            let open = open.clone();
            let rebuild = rebuild.clone();
            move || {
                let open = open.clone();
                WidgetApp::root(column().child(dynamic(rebuild.clone(), (), move |key, _| {
                    let open = open.clone();
                    let mut col = column();
                    if *key == 0 {
                        // The host exists only for key 0; key 1 removes it.
                        col = col.child(popup_when(open.clone(), || text("cell grid")));
                    }
                    col
                })))
            }
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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

        open.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(harness.open_popup_count(), 1, "open mounts one");

        // Remove the sole host while the modal is open.
        rebuild.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            1,
            "the modal survives its host's removal by design — it is bound to \
             the `open` signal (still true), not to the host instance"
        );

        // The signal remains the dismiss lever even with no host resident to
        // drive a reconcile: an outside/Esc dismiss still resets it; here we
        // pin that `open` is the source of truth by re-adding a host and closing.
        rebuild.set(0);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            1,
            "re-adding a host observes the surviving mount (no duplicate)"
        );
        open.set(false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.open_popup_count(),
            0,
            "setting the signal false dismisses the surviving modal"
        );
    });
}
