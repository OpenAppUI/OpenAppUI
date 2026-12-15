//! **The unnamed-interactive-control audit.**
//!
//! In-house glyphs *name themselves* and a raw user `<svg>` can
//! *opt out* (an icon-only `button("").icon(raw_svg)` publishes NOTHING —
//! opaque, like the web). This audit CATCHES the remaining hole: an
//! interactive control that publishes an AccessKit node with an **interactive
//! role but no accessible name** — the framework analogue of shipping
//! `<button><svg/></button>` with no `aria-label`. Such a control focuses on
//! VoiceOver as an anonymous "button" the user cannot identify.
//!
//! This module is the single source of truth for that partition and hosts the
//! gap's two deliverables:
//!
//! * **(A)** `#[cfg(debug_assertions)]`-gated dev warnings, compiled out
//!   entirely in release:
//!   - at the AccessKit publish boundary ([`debug_warn_unnamed_interactive`],
//!     called from
//!     [`crate::accessibility_publish::publish_ax_incremental_with_lookup`] for
//!     every node it emits): ONE `openapp_trace::event!` (level = warn) per
//!     published unnamed interactive control; `OPENAPP_A11Y_STRICT=1` MAY
//!     escalate the warning to a `panic!`, but the **default is warn-only**;
//!   - the running app's audit ([`debug_report_unnamed_controls`], run by the
//!     app after each window frame whose widget population changed): ONE
//!     stderr line per unnamed control, deduplicated per window, so a running
//!     app in a debug build reports its unnamed controls without a trace
//!     subscriber.
//!
//! * **(B)** an audit helper ([`a11y_audit`]) that walks the committed arena
//!   of a [`Runtime`] and returns every focusable or interactive control whose
//!   accessible name is missing/empty, including a focusable control that
//!   publishes no node at all. Apps reach it per window through
//!   `openapp::WidgetApp::a11y_audit`.
//!
//! Both deliverables share the [`is_interactive_ax_role`] +
//! [`ax_name_is_missing`] SSOT predicates, so the debug warning and the
//! test-time audit can never drift out of agreement.

use std::collections::HashSet;

use openapp_a11y::AxRole;

use crate::{Runtime, WidgetId};

/// SSOT partition — is this AX role an **INTERACTIVE** control whose missing
/// accessible name is a real defect?
///
/// `true` for every role an AT can FOCUS — a node the user can land on but
/// cannot identify by name is the unnamed-interactive-control hole; `false` for
/// the structural / decorative / container roles (`Generic`, `Separator`,
/// `Heading`, `ListBox`, `Navigation`, `Toolbar`, `TabList`, `Dialog`, …) which
/// legitimately carry no name.
///
/// **Delegates to the single source [`openapp_a11y::role_is_focusable`].** A
/// separate `matches!` wildcard here would drift from the focusable set as new
/// roles land — an unnamed
/// `SpinButton` / `ColorWell` / `MultilineTextField` / `ListItem` /
/// `ListBoxOption` / `TreeItem` / `Cell` passed both the debug warning and the
/// test-time audit. Deriving from the one exhaustive
/// (`#[non_exhaustive]`-safe) predicate makes that drift impossible.
pub(crate) fn is_interactive_ax_role(role: AxRole) -> bool {
    openapp_a11y::role_is_focusable(role)
}

/// SSOT — an interactive control's accessible name is "missing" when it is
/// `None` **or** an empty string.
///
/// The empty-string case is load-bearing: a control with an empty *reactive*
/// label (e.g. `toggle_button("")`) resolves its name to `Some("")` and always
/// publishes, so a `name.is_none()`-only check would miss the exact real-world
/// "empty label" defect.
pub(crate) fn ax_name_is_missing(name: Option<&str>) -> bool {
    name.unwrap_or("").is_empty()
}

/// **Deliverable (B) — the public test-time unnamed-interactive-control audit.**
///
/// Walks the committed arena of `runtime` from [`Runtime::root`] and returns
/// `(WidgetId, AxRole)` for every widget whose [`crate::Widget::accessibility`]
/// publishes a node with an **INTERACTIVE** role
/// ([`is_interactive_ax_role`]) and a **missing/empty** name
/// ([`ax_name_is_missing`]), and for every FOCUSABLE widget
/// ([`crate::Widget::is_focusable`], the answer the tab ring is built from)
/// that publishes no node at all — a Tab stop a screen reader cannot
/// identify. An unpublished control is reported with [`AxRole::Generic`].
/// Named interactive controls and unnamed structural nodes (Separator, Group,
/// …) are NOT returned — the interactive-vs-structural partition. A control
/// part suppressed in favour of its control's single node (the field inside a
/// number field) is not reported.
///
/// The walk reads the REAL [`crate::AccessibilityNode`] via the same
/// `arena.get(id)` + `Widget::accessibility()` + `Widget::children()` surface
/// the runtime's incremental and full-tree publication paths use; it does
/// not grep source or proxy. Children are descended UNFILTERED so the audit
/// reaches interactive leaves nested under transparent wrapper widgets that
/// publish no node of their own.
///
/// Return order is unspecified; callers assert by set membership + count.
pub fn a11y_audit(runtime: &Runtime) -> Vec<(WidgetId, AxRole)> {
    audit_walk(runtime, false)
}

/// The walk behind [`a11y_audit`]. With `focusable_only` it reads the
/// accessibility answer of FOCUSABLE widgets only (the running app's cheap
/// audit, which must not make every text leaf compute its node each time the
/// window's population changes).
fn audit_walk(runtime: &Runtime, focusable_only: bool) -> Vec<(WidgetId, AxRole)> {
    let arena = runtime.arena();
    let mut flagged: Vec<(WidgetId, AxRole)> = Vec::new();
    // Defensive de-dup: the arena is a tree, but `children()` impls are
    // widget-authored, so guard against a re-visit / cycle (mirrors the
    // `visited` guard in `build_full_ax_tree_with_lookup`).
    let mut visited: HashSet<WidgetId> = HashSet::new();
    let mut stack: Vec<WidgetId> = runtime.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(widget) = arena.get(id) else {
            continue;
        };
        if focusable_only && !widget.is_focusable() {
            arena.structural_children(id, &mut stack);
            continue;
        }
        // Card `w3-33` — the publish path's UNIVERSAL OPT-OUT, mirrored: a
        // suppressed widget publishes NO node (a control made of parts
        // suppresses the part that holds focus — NumberField's and Combobox's
        // embedded field — and publishes one node for the whole control), so
        // it can be no unnamed control. Its children are still walked, exactly
        // as the publish path floats them up.
        // Card `w5-160`: the node as PUBLISHED — the declared name / role
        // folded in (`node_accessibility`), so a control named through
        // `Accessible::accessibility_label` is not flagged.
        let node = if arena.is_ax_suppressed(id) {
            None
        } else {
            crate::runtime::node_accessibility(&arena, widget, id)
        };
        if let Some(node) = node {
            // a11y-default-names Card B — a control named via a LABEL
            // ASSOCIATION (the arena's labelled_by sidecar, card `w5-08` →
            // AccessKit `labelled_by` relation) is NOT unnamed: the consumer
            // computes its announced name from the label node. Mirror the
            // publish path's dangling gate exactly — the edge only counts when
            // the label widget currently publishes.
            let named_via_relation = arena
                .resolved_labelled_by(id)
                .and_then(|lid| arena.get(lid))
                .is_some_and(|lw| lw.accessibility().is_some());
            if is_interactive_ax_role(node.role)
                && ax_name_is_missing(node.name.as_deref())
                && !named_via_relation
            {
                flagged.push((id, node.role));
            }
        } else if !arena.is_ax_suppressed(id) && widget.is_focusable() {
            // A Tab stop that publishes nothing: focus lands on it and a
            // screen reader announces nothing it can name.
            flagged.push((id, AxRole::Generic));
        }
        // Descend through ALL arena children (transparent wrappers included) so
        // an interactive leaf beneath a non-publishing container is still
        // reached — the "only publishers become nodes" rule is applied by the
        // `accessibility()` check above, NOT by pruning the walk.
        arena.structural_children(id, &mut stack);
    }
    flagged
}

/// **Deliverable (A) — the debug-only dev warning for one published node.**
///
/// Called from [`crate::accessibility_publish::publish_ax_incremental_with_lookup`]
/// for every node the publish walk emits. Reuses the same
/// [`is_interactive_ax_role`] + [`ax_name_is_missing`] SSOT predicates as the
/// [`a11y_audit`] helper, so the live warning and the test-time audit can never
/// disagree about what counts as an unnamed interactive control.
///
/// When the node is an unnamed interactive control it emits ONE
/// `openapp_trace::event!` at level `warn` (a near-no-op when no trace
/// subscriber is installed — the `event!` macro short-circuits on
/// `openapp_trace::is_active()`). Setting `OPENAPP_A11Y_STRICT=1` in the
/// environment escalates the warning to a `panic!` so CI / strict local runs
/// can treat the defect as fatal; the DEFAULT is warn-only. The whole function
/// is `#[cfg(debug_assertions)]`, so it is compiled out in release (zero cost).
#[cfg(debug_assertions)]
pub(crate) fn debug_warn_unnamed_interactive(
    widget_id: WidgetId,
    node: &crate::AccessibilityNode,
    named_via_relation: bool,
) {
    // a11y-default-names Card B — a control named via a labelled_by
    // relation is not unnamed (the publish site passes the same
    // resolves-and-publishes predicate `a11y_audit` uses).
    if named_via_relation {
        return;
    }
    if !(is_interactive_ax_role(node.role) && ax_name_is_missing(node.name.as_deref())) {
        return;
    }
    openapp_trace::event!(
        "a11y::unnamed_interactive_control",
        "level" => "warn",
        "widget_id" => widget_id.raw().get(),
        "role" => &node.role as &dyn std::fmt::Debug,
    );
    if openapp_env::env_flag("OPENAPP_A11Y_STRICT", openapp_env::Default::Off) {
        panic!(
            "OPENAPP_A11Y_STRICT: interactive control {widget_id:?} ({:?}) published with no \
             accessible name. An icon-only control needs an explicit `.accessibility_label(..)` \
             (or an in-house glyph that names itself via `OpenIcon`).",
            node.role
        );
    }
}

thread_local! {
    /// Per window: the widget count at the last audit and the controls already
    /// reported, so each unnamed control is reported once per window.
    #[cfg(debug_assertions)]
    static REPORTED: std::cell::RefCell<
        std::collections::HashMap<openapp_platform::WindowId, (usize, HashSet<WidgetId>)>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// **Deliverable (A), running app — the debug-build stderr audit.**
///
/// Run by the app after each frame of `window`. When the window's widget
/// population changed since the last audit (and on its first frame), it runs
/// the [`a11y_audit`] walk over the window's FOCUSABLE widgets and writes ONE
/// stderr line for every unnamed one not yet reported in this window.
/// Compiled out in release.
#[cfg(debug_assertions)]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn debug_report_unnamed_controls(window: openapp_platform::WindowId, runtime: &Runtime) {
    let population = runtime.arena().len();
    let due = REPORTED.with(|reported| {
        let mut reported = reported.borrow_mut();
        let entry = reported
            .entry(window)
            .or_insert_with(|| (usize::MAX, HashSet::new()));
        let due = entry.0 != population;
        entry.0 = population;
        due
    });
    if !due {
        return;
    }
    // The walk reads each control's published node like the AX publish does,
    // so it runs under this window's subscription owner: a read it makes is
    // attributed to the window, never to the unattributed bucket every window
    // would then apply.
    let flagged = {
        let _owner = openapp_signals::SignalRuntime::push_subscription_owner(window.raw().get());
        audit_walk(runtime, true)
    };
    REPORTED.with(|reported| {
        let mut reported = reported.borrow_mut();
        let Some((_, seen)) = reported.get_mut(&window) else {
            return;
        };
        for (id, role) in flagged {
            if seen.insert(id) {
                eprintln!(
                    "[openapp] accessibility: focusable control {} ({role:?}) has no accessible \
                     name; give it `.accessibility_label(..)` (an icon-only control needs one)",
                    id.raw().get()
                );
            }
        }
    });
}

/// Drop the running-app audit's record of a closed window.
#[cfg(debug_assertions)]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn debug_forget_window(window: openapp_platform::WindowId) {
    REPORTED.with(|reported| {
        reported.borrow_mut().remove(&window);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The SSOT interactive-vs-structural partition — pinned per role so a
    /// future edit to `is_interactive_ax_role` that drops (or adds) a variant
    /// is caught here, independent of the end-to-end publish witness (which
    /// exercises only `Button` / `Separator`). Deliverables A and B both key on
    /// this predicate, so it is the load-bearing surface.
    ///
    /// **The partition is the FOCUSABLE set**
    /// ([`openapp_a11y::role_is_focusable`]): every role an AT can focus is an
    /// unnamed-control defect when it has no name. `SpinButton` / `ColorWell` /
    /// `ListItem` / `ListBoxOption` / `TreeItem` are focusable, so they are
    /// flagged, not structural.
    #[test]
    fn interactive_roles_partition_exactly() {
        // Flagged-when-unnamed: every FOCUSABLE role (the AT-focus set).
        for role in [
            AxRole::Button,
            AxRole::Checkbox,
            AxRole::Switch,
            AxRole::Slider,
            AxRole::RadioButton,
            AxRole::TextField,
            AxRole::ComboBox,
            AxRole::MenuItem,
            AxRole::Tab,
            AxRole::SpinButton,
            AxRole::ColorWell,
            AxRole::MultilineTextField,
            AxRole::ListItem,
            AxRole::ListBoxOption,
            AxRole::TreeItem,
            AxRole::Cell,
            AxRole::ColumnHeader,
            AxRole::Splitter,
            AxRole::SearchField,
            AxRole::Link,
        ] {
            assert!(
                is_interactive_ax_role(role),
                "{role:?} is focusable and must be flagged when unnamed"
            );
        }
        // Never flagged: structural / decorative / container / landmark roles
        // (the non-focusable set).
        for role in [
            AxRole::Generic,
            AxRole::Separator,
            AxRole::Paragraph,
            AxRole::Heading,
            AxRole::Decorative,
            AxRole::ListBox,
            AxRole::Navigation,
            AxRole::Toolbar,
            AxRole::TabList,
            AxRole::Dialog,
            AxRole::Menu,
            AxRole::Tree,
            AxRole::Alert,
            AxRole::ProgressIndicator,
            AxRole::RadioGroup,
            AxRole::Grid,
            AxRole::Row,
            AxRole::Image,
            AxRole::AlertDialog,
        ] {
            assert!(
                !is_interactive_ax_role(role),
                "{role:?} is structural/decorative and must never be flagged"
            );
        }
    }

    /// An accessible name is "missing" for `None` AND the empty string; a
    /// non-empty name is present. The empty-string arm is the load-bearing one
    /// (an empty reactive label publishes `Some("")`, not `None`).
    #[test]
    fn name_missing_covers_none_and_empty_string() {
        assert!(ax_name_is_missing(None), "None is a missing name");
        assert!(
            ax_name_is_missing(Some("")),
            "empty string is a missing name"
        );
        assert!(
            !ax_name_is_missing(Some("Bold")),
            "a non-empty name is present"
        );
    }
}
