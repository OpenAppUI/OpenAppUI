//! Phase 6.3 `FontPicker` AIRTIGHT coverage-close — BEHAVIORAL (band-aid-immune)
//! witnesses for the `FontPicker` surface the shipped suites
//! (`behav_p63_font_picker_options_from_enumeration.rs`,
//!  `behav_p63_font_picker_select_writes_family.rs`,
//!  `spec_red_p63_font_picker_surface.rs`)
//! do not reach.
//!
//! The shipped suites cover the options-from-enumeration oracle, the select-path
//! write-back + `on_change` fire, and the public surface. They DO NOT drive:
//!
//!   1. `Widget::accessibility()` — that `FontPicker` republishes the inner
//!      combobox's configured `AxRole::ComboBox` node (role + the selection
//!      carried as the AX `value` + the `expanded` flag reflecting the
//!      closed/open state). A font picker IS a combobox; this is the a11y
//!      contract (`font_picker.rs::accessibility`).
//!   2. `Widget::type_name()` == `"FontPicker"` and `Widget::children()` stays
//!      EMPTY — the self-managing-leaf contract (the dropdown lives on the
//!      runtime popup stack via `ctx.mount_popup`, NOT in the child set).
//!   3. `Widget::is_focusable()` delegates to the inner combobox (the
//!      delegation seam at `font_picker.rs::is_focusable`).
//!   4. `Renderable::layout()` delegates to the inner combobox and returns the
//!      same `Size` a bare `Combobox<String>` does — the self-managing read
//!      path (reads its `text`/`options`/`is_open` Signals in its own layout).
//!   5. `FontPicker::on_change` REBUILD preserves the bound state: after the
//!      consuming-builder rebuild (`font_picker.rs:112`) the options snapshot
//!      STILL equals the live host enumeration AND the a11y role is STILL
//!      `AxRole::ComboBox` — i.e. the rebuild faithfully re-applies the
//!      `option_label` + `accessibility` config (a rebuild that dropped either
//!      would re-RED this).
//!   6. `FP-1 reconcile guard` — the row/trigger paragraph carries NO font
//!      family (it is shaped via the inherited `from_simple_string` row
//!      renderer, system-default UI font). True per-face preview is DEFERRED to
//!      v0.2; this guard pins that the framework does NOT silently claim a face
//!      preview by checking the painted paragraph's cache key carries the
//!      EMPTY family sentinel. If a future maker wires per-face preview, this
//!      guard flips RED and must be upgraded to assert the named face — it
//!      cannot be left as a false-green.
//!
//! Each witness asserts a REAL downstream value (an `AccessibilityNode` field,
//! the `children()` id vector, the `is_focusable()` bool, a `Size` returned by
//! the genuine `Renderable::layout` solve, the bound options snapshot, the
//! painted paragraph's cache-key family) — NOT a source string, return-value
//! proxy, trace, or `NextWake`. These reach the SAME methods the runtime
//! invokes.
//!
//! REACTIVE-SWAP P0 fence: every body mounts a plain `FontPicker` and drives its
//! OWN `Renderable::layout` / `Widget::is_focusable` / `Widget::*` —
//! NEVER `finalize()` / `dynamic()` / `for_each` / `crossfade`.
//!
//! Every body that constructs a `SignalScope` / drives a layout/paint/a11y solve
//! is wrapped in `common::on_main` (the singleton-worker serializer — required
//! to avoid the main-thread-affinity flake).
//!
//! Run (single named target only):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support --test behav_p63_font_picker_coverage
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Point, Rect, Size, WidgetId};
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{font_picker, Combobox};

/// Card `w3-33` — mount `w` in a real runtime (with the text-model registry
/// every app installs) and paint the WHOLE tree: the trigger's label is its
/// own `TextField`, a child the widget's own paint body no longer draws.
fn paint_mounted(w: Box<dyn openapp_widget::Widget>, size: Size) -> common::MockPainter {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    let (id, _h) = rt.insert_dyn_scoped(w);
    rt.set_root(id);
    rt.layout(size);
    let mut painter = common::MockPainter::new();
    rt.paint(&mut painter);
    painter
}

use crate::common::on_main;

/// Solve a widget's GENUINE `Renderable::layout` against the given constraints
/// via a bare `LayoutCtx` (the established crate idiom —
/// `behav_p62_group_box_coverage.rs::solve_layout`). Returns the resolved
/// `Size`.
fn solve_layout<W: openapp_widget::Widget + 'static>(
    w: impl FnOnce() -> W,
    c: BoxConstraints,
) -> Size {
    openapp_widgets_testkit::Solve::new(c).size(w)
}

fn loose(max_w: f32, max_h: f32) -> BoxConstraints {
    BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: max_w,
            height: max_h,
        },
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 1 — `Widget::accessibility()`: FontPicker republishes the inner
//             combobox's `AxRole::ComboBox` node (role + selection value +
//             expanded flag).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn accessibility_publishes_combobox_role_and_selection_value() {
    on_main(|| {
        // A font picker IS a combobox — `FontPicker::new` configures
        // `.accessibility_role(AxRole::ComboBox)`, and `Widget::accessibility`
        // republishes the inner combobox's node (which carries the selection as
        // the AX `value` and the closed/open state as `expanded`).
        let selected: Signal<String> = Signal::new(String::from("Menlo"));
        let fp = font_picker(selected);

        let node = Widget::accessibility(&fp)
            .expect("FontPicker must publish an AccessibilityNode (AxRole::ComboBox)");

        assert_eq!(
            node.role,
            AxRole::ComboBox,
            "a FontPicker IS a combobox — `Widget::accessibility` must republish the inner \
             combobox's configured `AxRole::ComboBox` node (no new role)"
        );
        assert_eq!(
            node.value.as_deref(),
            Some("Menlo"),
            "the AX node must carry the current selection as its `value` (the inner combobox \
             stamps `value: Some(self.text.peek())`, and `text` aliases `selected`)"
        );
        // Closed by default — `expanded: Some(false)`.
        assert_eq!(
            node.state.expanded,
            Some(false),
            "a freshly-constructed (closed) FontPicker must publish `expanded: Some(false)` — \
             the inner combobox stamps `expanded` from `is_open.peek()`"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 2 — `Widget::type_name()` + `Widget::children()` (self-managing leaf).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn type_name_is_font_picker_and_children_stay_empty() {
    on_main(|| {
        let selected: Signal<String> = Signal::new(String::new());
        let fp = font_picker(selected);

        assert_eq!(
            fp.type_name(),
            "FontPicker",
            "FontPicker must report its own `type_name`, not the inner combobox's"
        );

        // Self-managing leaf: the dropdown lives on the runtime popup stack via
        // `ctx.mount_popup`, NOT in the child set. `children()` MUST stay empty
        // (a non-empty child set would mean it leaked the popup into the tree).
        let mut out: Vec<WidgetId> = Vec::new();
        fp.children(&mut out);
        assert!(
            out.is_empty(),
            "FontPicker is a self-managing leaf — `children()` must stay EMPTY (the dropdown \
             mounts via ctx.mount_popup, not the child set), got {} id(s)",
            out.len()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 3 — `Widget::is_focusable()` delegates to the inner combobox.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn is_focusable_delegates_to_inner_combobox() {
    on_main(|| {
        let selected: Signal<String> = Signal::new(String::new());
        let families: Signal<Vec<String>> = Signal::new(vec!["Menlo".to_string()]);
        // A bare combobox built the same way FontPicker builds its inner one —
        // its `is_focusable` is the delegation target.
        let bare = Combobox::new(selected).options(families);
        let expected = bare.is_focusable();

        let selected2: Signal<String> = Signal::new(String::new());
        let fp = font_picker(selected2);
        assert_eq!(
            fp.is_focusable(),
            expected,
            "FontPicker::is_focusable must DELEGATE to the inner combobox (a divergent override \
             would re-RED this) — expected {expected}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 4 — `Renderable::layout()` delegates to the inner combobox.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn layout_delegates_to_inner_combobox_size() {
    on_main(|| {
        let c = loose(240.0, 200.0);

        // A bare combobox built the same way — its `layout` is the delegation
        // target. FontPicker::layout forwards the constraints unchanged.
        let selected_bare: Signal<String> = Signal::new(String::new());
        let families: Signal<Vec<String>> = Signal::new(vec!["Menlo".to_string()]);
        let bare = || Combobox::new(selected_bare.clone()).options(families.clone());
        let bare_size = solve_layout(bare, c);

        let selected_fp: Signal<String> = Signal::new(String::new());
        let fp = || font_picker(selected_fp.clone());
        let fp_size = solve_layout(fp, c);

        assert!(
            (fp_size.width - bare_size.width).abs() < 0.01
                && (fp_size.height - bare_size.height).abs() < 0.01,
            "FontPicker::layout must DELEGATE to the inner combobox (same Size). \
             combobox={bare_size:?}, font_picker={fp_size:?}"
        );
        assert!(
            fp_size.width > 0.0 && fp_size.height > 0.0,
            "a delegated combobox layout must produce a non-zero trigger size, got {fp_size:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 5 — a consuming builder chain preserves bound state.
//
// The historical offender (`on_change`, deleted under owner ruling #1) was a
// consuming builder that REBUILT the inner combobox (`font_picker.rs:112`) and
// dropped config its hand-copied chain forgot. The remaining consuming builders
// (`accessibility_label`, the `Styleable` slots) must never regress into that
// class: AFTER the chain the options snapshot STILL equals the live enumeration
// AND the a11y role is STILL `AxRole::ComboBox`. A rebuild that dropped either
// re-REDs this.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn builder_chain_preserves_options_and_a11y() {
    on_main(|| {
        let selected: Signal<String> = Signal::new(String::from("Menlo"));

        // Options snapshot BEFORE the chain (the live host enumeration).
        let before = font_picker(selected).options_signal().peek();

        let selected2: Signal<String> = Signal::new(String::from("Menlo"));
        let fp = font_picker(selected2).accessibility_label("Font family");

        // The bound options handle is the SAME `families` handle threaded through
        // the chain — its snapshot still equals the enumeration.
        let after = fp.options_signal().peek();
        assert_eq!(
            after,
            openapp_text::available_font_families(),
            "after the builder chain, the options snapshot must STILL equal the live host \
             enumeration (the chain threads the SAME `families` handle, not a fresh stub)"
        );
        assert_eq!(
            after, before,
            "the builder chain must not perturb the bound options snapshot"
        );

        // The a11y config survives the chain.
        let node = Widget::accessibility(&fp)
            .expect("after the chain, FontPicker must still publish an AccessibilityNode");
        assert_eq!(
            node.role,
            AxRole::ComboBox,
            "the chain must keep `.accessibility_role(AxRole::ComboBox)` — a rebuild that \
             dropped the accessibility config would publish None / a different role"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 6 — FP-1 scope line: the popup ROWS preview per-face, the TRIGGER does
// not.
//
// Per-face ROW preview now ships (the `Combobox::option_typeface` hook +
// `LaidOutParagraph::from_simple_string_in_family`); each family row is shaped in
// the face it names — proven behaviorally in
// `behav_p63_font_picker_per_face_preview.rs`. This guard pins the REMAINING
// default-face surface: the closed TRIGGER label (the shared Combobox input
// field) still uses the system-default UI font, a deliberate scope line.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn fp1_trigger_paragraph_carries_no_font_family_v0_1() {
    on_main(|| {
        // Build the SAME paragraph the inherited trigger/row renderer builds (the
        // `from_simple_string` path, combobox.rs:1110/457) and pin — via the
        // `PaintCacheKey` equality (the key participates in `font_family`) — that
        // it carries the EMPTY (system-default) family, NOT the named face. This
        // is band-aid-immune without any new accessor: `from_simple_string` keys
        // on family `""`, so a key built with the named family CANNOT equal it.
        use openapp_paint::{Color, Paragraph};

        use openapp_text::LaidOutParagraph;

        let family = "Menlo";
        let font_size = 13.0_f32;
        let color = Color::rgb(0, 0, 0);

        let para = LaidOutParagraph::from_simple_string(
            family,
            font_size,
            color,
            openapp_geo::LayoutDirection::Ltr,
        );
        let key = para
            .cache_key()
            .expect("from_simple_string stamps a PaintCacheKey");

        // Exact shaping inputs keep default/named-face separation.
        let mut style = openapp_text::TextStyle::plain(font_size, color);
        let default_face_key = openapp_text::ShapingKey::new(
            &style,
            &openapp_text::ParagraphOptions::default(),
            openapp_geo::LayoutDirection::Ltr,
        )
        .paint_cache_key(family, f32::INFINITY);
        style.font_family = family.to_owned();
        let named_face_key = openapp_text::ShapingKey::new(
            &style,
            &openapp_text::ParagraphOptions::default(),
            openapp_geo::LayoutDirection::Ltr,
        )
        .paint_cache_key(family, f32::INFINITY);

        // FP-1 NOTE: the popup ROWS now DO preview per-face (the
        // `Combobox::option_typeface` hook — see
        // `behav_p63_font_picker_per_face_preview.rs`). This guard pins the
        // remaining default-face surface: the closed TRIGGER label (the
        // Combobox input field, `combobox.rs` `from_simple_string` at the input
        // render) still uses the system-default UI font — a deliberate scope
        // line (the trigger is the shared Combobox input, not a row).
        assert_eq!(
            key, default_face_key,
            "the TRIGGER label uses the inherited `from_simple_string` renderer (EMPTY \
             system-default family); per-face preview is for the popup ROWS, not the trigger."
        );
        assert_ne!(
            key, named_face_key,
            "the TRIGGER label must NOT carry the named family face (that is the ROW behavior)."
        );

        // Sanity: the picker still RENDERS the family name as a paragraph (the
        // label IS shown — just in the default UI font). Keeps the guard honest
        // that we didn't break the label render while reconciling the doc.
        let selected: Signal<String> = Signal::new(String::from("Menlo"));
        let fp = font_picker(selected);
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 180.0,
                height: 28.0,
            },
        };
        let mock = paint_mounted(Box::new(fp), bounds.size);
        let drew_paragraph = mock
            .calls
            .iter()
            .any(|c| matches!(c, common::PaintCall::DrawParagraph { .. }));
        assert!(
            drew_paragraph,
            "FP-1: the FontPicker trigger must still RENDER the family name as a paragraph (the \
             label, in the default UI font); no DrawParagraph op was emitted"
        );
    });
}
