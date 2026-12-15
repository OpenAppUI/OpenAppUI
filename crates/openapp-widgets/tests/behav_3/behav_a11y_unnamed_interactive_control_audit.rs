//! **GAPS G14 follow-on — the unnamed-interactive-control audit gate.**
//!
//! G14/G14d made in-house glyphs *name themselves*, and a raw user `<svg>`
//! *opt out* (an icon-only `button("").icon(raw_svg)` publishes NOTHING —
//! opaque, like the web). But nothing yet CATCHES the remaining hole: an
//! interactive control that publishes an AccessKit node *with an interactive
//! role but no accessible name* — the framework analogue of shipping
//! `<button><svg/></button>` with no `aria-label`. Such a control focuses on
//! VoiceOver as an anonymous "button" the user cannot identify. Today that
//! defect is silent; a developer only learns of it from a screen-reader pass.
//!
//! This gap has TWO deliverables (the MAKER implements both; this witness pins
//! deliverable **B**, which is also the single-source-of-truth deliverable
//! **A** reuses):
//!
//! ## (A) Debug-build dev warning at the publish boundary — warn-only default
//!
//! A `#[cfg(debug_assertions)]`-gated check at the best boundary
//! (`crates/openapp-widget/src/accessibility_publish.rs` publish walk /
//! `crates/openapp-widget/src/runtime.rs` `publish_ax` / `publish_full_ax_tree`)
//! that, for every *published* node whose role is INTERACTIVE and whose name is
//! `None`/empty, emits ONE dev warning through the crate's existing trace
//! primitive (`openapp_trace::event!`, level = warn — the same
//! `cfg(debug_assertions)` + `OPENAPP_*`-env idiom as the `OPENAPP_SHADOW_DUAL_WALK`
//! diagnostics in `shadow.rs`). An `OPENAPP_A11Y_STRICT=1` env var MAY escalate
//! the warning to a `panic!`, but the **default is warn-only** — this is NOT a
//! compile-time gate and NOT strict-panic-by-default. Zero cost in release
//! (compiled out under `not(debug_assertions)`). The check body is expected to
//! call the exact same partition logic as (B), so (B) is the load-bearing,
//! deterministically-testable surface; a trace-record assertion on (A) is
//! intentionally NOT part of this witness (the warning is a debug-only side
//! effect of the same helper).
//!
//! ## (B) Public test-time audit helper — the surface this witness pins
//!
//! A public free function, re-exported at the crate root, that walks the
//! COMMITTED arena tree of a headless `Runtime` and returns every published
//! INTERACTIVE control whose accessible name is missing/empty:
//!
//! ```text
//! pub fn openapp_widget::a11y_audit(runtime: &openapp_widget::Runtime)
//!     -> Vec<(openapp_widget::WidgetId, openapp_widget::AxRole)>
//! ```
//!
//! Semantics the MAKER must implement VERBATIM (this witness asserts each):
//!
//! * Walk the arena from `runtime.root()` (the same `arena.get(id)` +
//!   `Widget::accessibility()` + `Widget::children(&mut out)` walk the P4.4
//!   publish path uses — see `publish_ax` / `build_full_ax_tree_with_lookup`).
//!   Read the REAL `AccessibilityNode`; do not grep source, do not proxy.
//! * Include `(id, role)` IFF `Widget::accessibility()` returns `Some(node)`
//!   AND `node.role` is **INTERACTIVE** AND `node.name` is `None` or an empty
//!   string.
//! * **INTERACTIVE** (flag when unnamed): `Button`, `Checkbox`, `Switch`,
//!   `Slider`, `RadioButton`, `TextField`, `ComboBox`, `MenuItem`, `Tab`.
//! * **STRUCTURAL / decorative** (never flagged, even when unnamed — the
//!   partition this witness pins): `Generic`, `Separator`, `Paragraph`,
//!   `Heading`, `Decorative`, `ListBox`, `Navigation`, `Toolbar`, `TabList`,
//!   `Dialog` (and every other non-interactive `AxRole`).
//!
//! Return order is unspecified; this witness asserts by set membership + count.
//!
//! # Why RED at the current base (AP#15 source-presence idiom)
//!
//! `openapp_widget::a11y_audit` does not exist yet, so this file FAILS TO
//! COMPILE (`E0425` — cannot find function `a11y_audit` in crate
//! `openapp_widget`). That is the RED-for-the-right-reason signal: the API is
//! absent. Every OTHER symbol resolves, so the sole compile error is the
//! missing helper; once the MAKER lands the verbatim signature above, the file
//! compiles and the assertions run against the REAL published nodes.
//!
//! # AP#18 revert that re-REDs this
//!
//! Deleting the `a11y_audit` free function (or its re-export) re-REDs this via
//! the compile error above. Reverting only the helper's BODY to a stub re-REDs
//! it via the assertions:
//!   * a body that returns `vec![]` fails assertion (1) — the unnamed control
//!     is not flagged.
//!   * a body that returns every unnamed node (dropping the interactive-role
//!     gate) fails assertion (3) — the unnamed `Separator` is wrongly flagged.
//!   * a body that returns every interactive node (dropping the empty-name
//!     gate) fails assertion (2) — the NAMED control is wrongly flagged.
//!   * a body that only checks `name.is_none()` (missing the empty-string case)
//!     fails assertion (1) — the empty-label toggle publishes `name: Some("")`,
//!     the exact real-world "empty reactive label" defect.
//! The `len == 1` assertion (4) additionally rejects any over-reporting hack.
//!
//! DO NOT delete or `#[ignore]` this file. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widgets::Accessible as _;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{WidgetApp, WidgetId};
use openapp_widgets::{column, divider_horizontal, toggle_button};

/// Drive a REAL headless publish over a tree that mixes the three cases the
/// unnamed-control audit must partition, then assert `a11y_audit` returns
/// EXACTLY the unnamed interactive control:
///
///   1. `toggle_button("")`   — INTERACTIVE (`AxRole::Button`), name `Some("")`
///      (`ToggleButton` always publishes; an empty reactive label resolves to
///      the empty string). The unnamed interactive defect → MUST be flagged.
///   2. `toggle_button("Bold")` — INTERACTIVE (`AxRole::Button`), name
///      `Some("Bold")`. A named control → MUST NOT be flagged.
///   3. `divider_horizontal().accessibility_role(AxRole::Separator)` —
///      STRUCTURAL (`AxRole::Separator`), name `None`. Unnamed but structural →
///      MUST NOT be flagged (the interactive-vs-structural partition).
#[test]
fn a11y_audit_flags_only_the_unnamed_interactive_control() {
    on_main(|| {
        // Force a resolved host theme BEFORE `WidgetApp::new` so the
        // default-flip theme seam settles during the ticks below (mirrors the
        // shared `RuntimeProbe` mount shape). Held for the harness lifetime.
        let _theme_guard = force_system_theme_for_test(Theme::light());

        // A column of the three controls, constructed INSIDE the build closure
        // (phase7.3 a2 idiom) so each self-inserts into the runtime arena in
        // declaration order at `WidgetApp::new`.
        let mut app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    .child(toggle_button("", openapp_signals::Signal::new(false))) // (1) unnamed interactive
                    .child(toggle_button("Bold", openapp_signals::Signal::new(false))) // (2) named interactive
                    .child(divider_horizontal().accessibility_role(AxRole::Separator)), // (3) unnamed structural
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-unnamed-control-audit-witness");
        app.window_created(WindowId::MAIN, &cfg, &handle);

        // Drive a REAL headless publish: two ticks settle the theme-signal
        // effect flush + layout, then paint + `Runtime::publish_ax` (step 10).
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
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

        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime exists after window_created");

        // ── Ground truth: identify each child by its REAL published node ──
        // This is INDEPENDENT of the audit's filter — we key on each control's
        // distinctive published role+name (known from construction), so the
        // preconditions below prove the tree is non-vacuous (the named control
        // and the separator ARE published, so the audit had the chance to
        // wrongly flag them) without re-implementing the audit logic.
        let root_id = runtime.root().expect("runtime root is set to the column");
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("column root is in the arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            3,
            "the column registered exactly its three declared children"
        );

        let node_of = |id: WidgetId| runtime.arena().get(id).and_then(|w| w.accessibility());

        let mut unnamed_id: Option<WidgetId> = None;
        let mut named_id: Option<WidgetId> = None;
        let mut separator_id: Option<WidgetId> = None;
        for &cid in &child_ids {
            match node_of(cid) {
                Some(n)
                    if n.role == AxRole::Button && n.name.as_deref().unwrap_or("").is_empty() =>
                {
                    unnamed_id = Some(cid);
                }
                Some(n) if n.role == AxRole::Button && n.name.as_deref() == Some("Bold") => {
                    named_id = Some(cid);
                }
                Some(n) if n.role == AxRole::Separator => {
                    separator_id = Some(cid);
                }
                other => panic!("child {cid:?} published an unexpected AX node: {other:?}"),
            }
        }
        let unnamed_id =
            unnamed_id.expect("toggle_button(\"\") must publish an empty-named Button node");
        let named_id = named_id.expect("toggle_button(\"Bold\") must publish the name \"Bold\"");
        let separator_id =
            separator_id.expect("the divider must publish an unnamed Separator node");

        // ── The audit over the real committed/published tree ──
        let audit: Vec<(WidgetId, AxRole)> = openapp_widget::a11y_audit(runtime);

        // (1) the unnamed interactive control IS flagged, as a Button.
        assert!(
            audit
                .iter()
                .any(|&(id, role)| id == unnamed_id && role == AxRole::Button),
            "a11y_audit must flag the unnamed interactive control \
             (toggle_button(\"\") → Button with an empty name). audit = {audit:?}"
        );
        // (2) a NAMED interactive control is NOT flagged.
        assert!(
            !audit.iter().any(|&(id, _)| id == named_id),
            "a11y_audit must NOT flag a NAMED interactive control \
             (toggle_button(\"Bold\")). audit = {audit:?}"
        );
        // (3) an unnamed STRUCTURAL node is NOT flagged — the partition.
        assert!(
            !audit.iter().any(|&(id, _)| id == separator_id),
            "a11y_audit must NOT flag an unnamed STRUCTURAL node (Separator); only \
             INTERACTIVE roles with a missing name are unnamed-control defects. \
             audit = {audit:?}"
        );
        // (4) exactly one unnamed interactive control exists here — the audit
        // returns precisely it, with no over-reporting.
        assert_eq!(
            audit.len(),
            1,
            "exactly one unnamed interactive control is in this tree; a11y_audit \
             must return precisely it (not the named control, not the separator). \
             audit = {audit:?}"
        );
    });
}
