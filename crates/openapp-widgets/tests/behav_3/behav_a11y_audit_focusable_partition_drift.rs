//! Behavioral witness — **`openapp_widget::a11y_audit`'s interactive-role
//! partition must be the SAME closed set as `openapp-a11y`'s focusable set**, so
//! an unnamed `SpinButton` / `ColorWell` / `MultilineTextField` is caught, not
//! silently passed (audit A2-05 / Card W6).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS PINS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `a11y_audit::is_interactive_ax_role` was a hand-maintained `matches!`
//! wildcard that drifted from `openapp_a11y::role_is_focusable` (the exhaustive,
//! `#[non_exhaustive]`-safe closed set that decides which nodes an AT can focus).
//! Roles that landed after the wildcard was written — `SpinButton`, `ColorWell`,
//! `MultilineTextField`, `ListItem`, `ListBoxOption`, `TreeItem`, `Cell` — are
//! focusable (a VoiceOver user CAN land on them) yet were never flagged when
//! unnamed. An app using `a11y_audit` as a ship-gate got a false "clean" for an
//! unlabelled `number_field` / `color_picker` / text area.
//!
//! The fix DELEGATES `is_interactive_ax_role` to the single source
//! `openapp_a11y::role_is_focusable`, so the two partitions can never drift
//! again.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS ASSERTS (band-aid-immune: drives a REAL headless publish, keys on
//!  each control's distinctive published role, includes negative controls)
//!
//!  Tree (a column of five):
//!    1. `number_field(sig)`               — publishes `SpinButton`, name `None`
//!       ⇒ unnamed FOCUSABLE control → MUST be flagged (drifted role #1).
//!    2. `color_picker(color)`             — publishes `ColorWell`, name `None`
//!       ⇒ unnamed FOCUSABLE control → MUST be flagged (drifted role #2).
//!    3. `number_field(sig).accessibility_label("Quantity")` — `SpinButton`,
//!       name `Some("Quantity")` ⇒ NAMED → MUST NOT be flagged.
//!    4. `divider_horizontal().accessibility_role(Separator)` — unnamed
//!       STRUCTURAL ⇒ MUST NOT be flagged (the partition still excludes it).
//!
//!  At HEAD the audit's wildcard omits `SpinButton` + `ColorWell`, so (1) and (2)
//!  are NOT returned → assertions fail → RED for the right reason.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay: revert `is_interactive_ax_role` to the pre-fix wildcard
//!  (omitting SpinButton/ColorWell) → the two unnamed focusable controls drop out
//!  of the audit → assertions (1)/(2) + the count re-RED. DO NOT weaken /
//!  `#[ignore]`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{WidgetApp, WidgetId};
use openapp_widgets::{color_picker, column, divider_horizontal, number_field};

#[test]
fn a11y_audit_flags_unnamed_focusable_controls_beyond_the_stale_wildcard() {
    on_main(|| {
        let _theme_guard = force_system_theme_for_test(Theme::light());

        let mut app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    // (1) unnamed SpinButton — number_field publishes by default.
                    .child(number_field(Signal::new(Some(3_i32))))
                    // (2) unnamed ColorWell — color_picker always publishes.
                    .child(color_picker(Signal::new(Color::rgba(10, 20, 30, 255))))
                    // (3) NAMED SpinButton — must NOT be flagged.
                    .child(number_field(Signal::new(Some(7_i32))).accessibility_label("Quantity"))
                    // (4) unnamed STRUCTURAL Separator — must NOT be flagged.
                    .child(divider_horizontal().accessibility_role(AxRole::Separator)),
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-focusable-partition-drift-witness");
        app.window_created(WindowId::MAIN, &cfg, &handle);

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
        let root_id = runtime.root().expect("runtime root is set to the column");
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("column root is in the arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            4,
            "the column registered exactly its four declared children"
        );

        // Each child's node AS PUBLISHED (w5-160: a declared name is folded in
        // by the runtime — the audit below reads the same fold).
        let node_of = |id: WidgetId| crate::common::published_node(runtime, id);

        let mut unnamed_spin: Option<WidgetId> = None;
        let mut unnamed_colorwell: Option<WidgetId> = None;
        let mut named_spin: Option<WidgetId> = None;
        let mut separator_id: Option<WidgetId> = None;
        for &cid in &child_ids {
            match node_of(cid) {
                Some(n)
                    if n.role == AxRole::SpinButton
                        && n.name.as_deref().unwrap_or("").is_empty() =>
                {
                    unnamed_spin = Some(cid);
                }
                Some(n)
                    if n.role == AxRole::SpinButton && n.name.as_deref() == Some("Quantity") =>
                {
                    named_spin = Some(cid);
                }
                Some(n) if n.role == AxRole::ColorWell => {
                    unnamed_colorwell = Some(cid);
                }
                Some(n) if n.role == AxRole::Separator => {
                    separator_id = Some(cid);
                }
                other => panic!("child {cid:?} published an unexpected AX node: {other:?}"),
            }
        }
        let unnamed_spin =
            unnamed_spin.expect("number_field(..) must publish an unnamed SpinButton node");
        let unnamed_colorwell =
            unnamed_colorwell.expect("color_picker(..) must publish an unnamed ColorWell node");
        let named_spin =
            named_spin.expect("the labelled number_field must publish name \"Quantity\"");
        let separator_id =
            separator_id.expect("the divider must publish an unnamed Separator node");

        let audit: Vec<(WidgetId, AxRole)> = openapp_widget::a11y_audit(runtime);

        // (1) unnamed SpinButton IS flagged — the drifted role the wildcard omitted.
        assert!(
            audit
                .iter()
                .any(|&(id, role)| id == unnamed_spin && role == AxRole::SpinButton),
            "a11y_audit must flag the unnamed SpinButton (focusable per \
             openapp_a11y::role_is_focusable). audit = {audit:?}"
        );
        // (2) unnamed ColorWell IS flagged — the second drifted role.
        assert!(
            audit
                .iter()
                .any(|&(id, role)| id == unnamed_colorwell && role == AxRole::ColorWell),
            "a11y_audit must flag the unnamed ColorWell (focusable per \
             openapp_a11y::role_is_focusable). audit = {audit:?}"
        );
        // (3) a NAMED focusable control is NOT flagged.
        assert!(
            !audit.iter().any(|&(id, _)| id == named_spin),
            "a11y_audit must NOT flag a NAMED SpinButton. audit = {audit:?}"
        );
        // (4) an unnamed STRUCTURAL node is NOT flagged — the partition holds.
        assert!(
            !audit.iter().any(|&(id, _)| id == separator_id),
            "a11y_audit must NOT flag an unnamed Separator (structural). \
             audit = {audit:?}"
        );
        // (5) exactly the two unnamed focusable controls are returned — no
        // over-reporting of the named control or the separator.
        assert_eq!(
            audit.len(),
            2,
            "exactly two unnamed focusable controls exist here (SpinButton + \
             ColorWell); a11y_audit must return precisely them. audit = {audit:?}"
        );
    });
}
