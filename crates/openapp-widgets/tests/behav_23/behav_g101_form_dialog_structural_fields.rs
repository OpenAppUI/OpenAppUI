//! ════════════════════════════════════════════════════════════════════════
//! G101 — `FormField::row` + `FormFieldKind::Section` structural escape hatch.
//! ════════════════════════════════════════════════════════════════════════
//!
//! # What this pins (consumer brief G101)
//!
//! CoWriter's Page Setup dialog is a **2×2 grid** of four margin fields —
//! two fields on one line. The pre-G101 form tier was a hard-coded single
//! column with a fixed `[label, input, (help?), error]` stride per field and
//! no `.child()` / `.section()`, so any structured form had to abandon the
//! tier for a hand-built `ModalDialog` — losing the auto `labelled_by` /
//! `error` wiring the tier exists for.
//!
//! G101 adds two `#[non_exhaustive]` variants reached through smart
//! constructors:
//!
//! - [`FormField::row`]`(Vec<FormField>)` — fields share one line, each as
//!   its own `[label, input, (help?), error]` cell, KEEPING its per-field
//!   label / error / `labelled_by` wiring; and
//! - [`FormField::section`]`(heading)` — a standalone heading row.
//!
//! # Arms (all through the PRODUCTION build path
//! `FormDialog::new` → `insert_dyn` → `register_children` → real layout)
//!
//!   (a) `two_fields_in_a_row_measure_side_by_side` — a `row([Top, Bottom])`
//!       lays its two inputs on ONE line (distinct x, shared y band), each
//!       with its label ABOVE it — the tier's label convention, preserved
//!       inside a cell.
//!   (b) `error_text_renders_under_the_right_field` — a validation error on
//!       the RIGHT field renders its message under the RIGHT input (x-aligned
//!       with it, below it), and the AX `error_message` edge targets the
//!       right cell's error `Text` — not the left's.
//!   (c) `tab_order_is_left_to_right_then_down` — `[row([Top, Bottom]),
//!       Preset]` tab-cycles Top → Bottom → Preset (left-to-right across the
//!       row, THEN down to the next field).
//!   (d) `ax_labelled_by_edges_intact_for_both_row_fields` — BOTH row inputs
//!       carry their `labelled_by` edge to their own cell's label `Text`.
//!   (e) `a_row_of_one_field_is_identical_to_a_plain_field` —
//!       `FormField::row(vec![f])` NORMALIZES to `f`: the built wrapper is
//!       byte-identical to a plain-`f` form (no `Row` container child).
//!
//! # Why RED pre-G101
//!
//! `FormField::row` / `FormField::section` / `FormFieldKind::{Row, Section}`
//! do not exist — the fixtures below do not COMPILE against the pre-G101
//! surface (source-presence RED, AP#15). Post-fix, reverting the build-loop
//! `Row`/`Section` dispatch (or the `wire_label_edges` descent) re-REDs the
//! geometry / edge arms while the plain-field lock (e) stays green.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::{Mutex, Once, OnceLock};

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ─── Fixtures ──────────────────────────────────────────────────────────────

/// A margins-style form: a `Section` heading, a two-field `row`, and a plain
/// field below (so tab order can be observed row-then-down).
struct MarginsForm {
    top: Signal<String>,
    bottom: Signal<String>,
    preset: Signal<String>,
}

impl FormFields for MarginsForm {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::section("Margins"),
            FormField::row(vec![
                FormField::new("Top", FormFieldKind::text(self.top.clone()), false),
                FormField::new("Bottom", FormFieldKind::text(self.bottom.clone()), false),
            ]),
            FormField::new("Preset", FormFieldKind::text(self.preset.clone()), false),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// A one-field form used two ways — as a plain field, and wrapped in a
/// single-element `FormField::row` — to pin the normalization contract.
struct OneField {
    only: Signal<String>,
    wrap_in_row: bool,
}

impl FormFields for OneField {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        let field = FormField::new("Solo", FormFieldKind::text(self.only.clone()), false);
        if self.wrap_in_row {
            vec![FormField::row(vec![field])]
        } else {
            vec![field]
        }
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

// ─── Harness plumbing (mirrors behav_form_dialog_title.rs) ──────────────────

const VIEWPORT: Size = Size {
    width: 900.0,
    height: 700.0,
};

fn fresh_runtime() -> Runtime {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(9100));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

/// Mount `fields` as a `FormDialog` root; return `(runtime, dialog_id)`,
/// laid out at [`VIEWPORT`].
fn mount<F: FormFields + 'static>(runtime: &mut Runtime, fields: F) -> WidgetId {
    let dialog = runtime.scope_run(|| FormDialog::new(Signal::new(true), fields));
    let (dialog_id, _h) = runtime.insert_dyn_scoped(Box::new(dialog));
    runtime.set_root(dialog_id);
    tick(runtime);
    dialog_id
}

fn child_ids(runtime: &Runtime, parent: WidgetId) -> Vec<WidgetId> {
    let arena = runtime.arena();
    let mut ids = Vec::new();
    if let Some(w) = arena.get(parent) {
        w.children(&mut ids);
    }
    ids
}

fn type_name_of(runtime: &Runtime, id: WidgetId) -> String {
    runtime
        .arena()
        .get(id)
        .map(|w| w.type_name().to_string())
        .unwrap_or_default()
}

fn rect_of(
    runtime: &Runtime,
    id: WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("widget {id:?} has no laid-out bounds"))
}

/// The dialog's field-stack wrapper (its sole child — the fixtures are
/// untitled, so there is no title header).
fn wrapper_of(runtime: &Runtime, dialog_id: WidgetId) -> WidgetId {
    let kids = child_ids(runtime, dialog_id);
    assert_eq!(
        kids.len(),
        1,
        "untitled FormDialog exposes only its wrapper"
    );
    kids[0]
}

// ─── (a) side-by-side geometry ─────────────────────────────────────────────

#[test]
fn two_fields_in_a_row_measure_side_by_side() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let dialog = mount(
            &mut rt,
            MarginsForm {
                top: Signal::new(String::new()),
                bottom: Signal::new(String::new()),
                preset: Signal::new(String::new()),
            },
        );
        let wrapper_kids = child_ids(&rt, wrapper_of(&rt, dialog));
        // [0] Section heading, [1] Row container, [2..] Preset + form-wide err + actions.
        assert_eq!(
            type_name_of(&rt, wrapper_kids[0]),
            "Text",
            "the Section heading renders as a standalone Text row"
        );
        let row_id = wrapper_kids[1];
        assert_eq!(
            type_name_of(&rt, row_id),
            "Row",
            "the two-field group renders as a horizontal Row container"
        );
        let cells = child_ids(&rt, row_id);
        assert_eq!(cells.len(), 2, "the row holds one cell per field");
        // Each cell is a [label Text, TextField input, error Text] column.
        let cell0 = child_ids(&rt, cells[0]);
        let cell1 = child_ids(&rt, cells[1]);
        assert_eq!(type_name_of(&rt, cell0[0]), "Text", "cell0 label");
        assert_eq!(type_name_of(&rt, cell0[1]), "TextField", "cell0 input");
        assert_eq!(type_name_of(&rt, cell1[1]), "TextField", "cell1 input");

        let in0 = rect_of(&rt, cell0[1]);
        let in1 = rect_of(&rt, cell1[1]);
        // Side by side: the right input starts to the RIGHT of the left one.
        assert!(
            in1.origin.x > in0.origin.x + in0.size.width - 1.0,
            "the two row inputs must sit side by side (left input right edge \
             {:.1} < right input left edge {:.1})",
            in0.origin.x + in0.size.width,
            in1.origin.x
        );
        // ON ONE LINE: their vertical bands overlap (share a row).
        assert!(
            (in0.origin.y - in1.origin.y).abs() <= 1.0,
            "the two row inputs must share one line (in0.y {:.1} vs in1.y {:.1})",
            in0.origin.y,
            in1.origin.y
        );
        // Label ABOVE its own input (the tier's convention, per cell).
        let lbl0 = rect_of(&rt, cell0[0]);
        assert!(
            lbl0.origin.y + lbl0.size.height <= in0.origin.y + 1.0,
            "the cell label sits ABOVE its input (label bottom {:.1} <= input \
             top {:.1})",
            lbl0.origin.y + lbl0.size.height,
            in0.origin.y
        );
    });
}

// ─── (b) error under the right field ───────────────────────────────────────

#[test]
fn error_text_renders_under_the_right_field() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let fields = MarginsForm {
            top: Signal::new(String::new()),
            bottom: Signal::new(String::new()),
            preset: Signal::new(String::new()),
        };
        let dialog = rt.scope_run(|| FormDialog::new(Signal::new(true), fields));
        // A validation error on the RIGHT field ("Bottom"), seeded before the
        // mount (card w7-18a: `last_error` goes out read-only).
        dialog.set_last_error_for_test(Some(FormError::row_field(1, 1, "must be positive")));
        let (dialog_id, _h) = rt.insert_dyn_scoped(Box::new(dialog));
        rt.set_root(dialog_id);
        tick(&mut rt);
        tick(&mut rt);
        tick(&mut rt);

        let wrapper_kids = child_ids(&rt, wrapper_of(&rt, dialog_id));
        let cells = child_ids(&rt, wrapper_kids[1]);
        let cell1 = child_ids(&rt, cells[1]); // [label, input, error]
        let right_input = cell1[1];
        let right_error = cell1[2];
        assert_eq!(type_name_of(&rt, right_error), "Text", "right cell error");

        // The AX error edge targets the RIGHT cell's error Text.
        assert_eq!(
            rt.arena().accessibility_error_message_of(right_input),
            Some(right_error),
            "the right field's error edge must target its own cell's error Text"
        );

        // Geometry: the error renders UNDER the right input (below it, and
        // x-aligned with the right field — not the left).
        let in_rect = rect_of(&rt, right_input);
        let err_rect = rect_of(&rt, right_error);
        assert!(
            err_rect.origin.y >= in_rect.origin.y + in_rect.size.height - 1.0,
            "the error text must sit BELOW the right input (err.y {:.1} >= \
             input bottom {:.1})",
            err_rect.origin.y,
            in_rect.origin.y + in_rect.size.height
        );
        assert!(
            (err_rect.origin.x - in_rect.origin.x).abs() <= 1.0,
            "the error text must be x-aligned UNDER the right field (err.x \
             {:.1} vs right input.x {:.1}), not the left",
            err_rect.origin.x,
            in_rect.origin.x
        );
    });
}

// ─── (c) tab order left-to-right then down ─────────────────────────────────

#[test]
fn tab_order_is_left_to_right_then_down() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let dialog = mount(
            &mut rt,
            MarginsForm {
                top: Signal::new(String::new()),
                bottom: Signal::new(String::new()),
                preset: Signal::new(String::new()),
            },
        );
        let wrapper_kids = child_ids(&rt, wrapper_of(&rt, dialog));
        let cells = child_ids(&rt, wrapper_kids[1]);
        let top_input = child_ids(&rt, cells[0])[1];
        let bottom_input = child_ids(&rt, cells[1])[1];
        // Preset is the flat field below the row: [label, input, error] at
        // wrapper indices [2, 3, 4].
        let preset_input = wrapper_kids[3];
        assert_eq!(type_name_of(&rt, preset_input), "TextField", "preset input");

        let order = rt.tab_order();
        let idx = |id: WidgetId| {
            order
                .iter()
                .position(|w| *w == id)
                .unwrap_or_else(|| panic!("id {id:?} absent from tab ring {order:?}"))
        };
        let (i_top, i_bottom, i_preset) = (idx(top_input), idx(bottom_input), idx(preset_input));
        assert!(
            i_top < i_bottom,
            "Tab must cross the row LEFT→RIGHT (Top #{i_top} before Bottom #{i_bottom})"
        );
        assert!(
            i_bottom < i_preset,
            "Tab must go DOWN after the row (Bottom #{i_bottom} before Preset #{i_preset})"
        );
    });
}

// ─── (d) labelled_by edges intact for both row fields ──────────────────────

#[test]
fn ax_labelled_by_edges_intact_for_both_row_fields() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let dialog = mount(
            &mut rt,
            MarginsForm {
                top: Signal::new(String::new()),
                bottom: Signal::new(String::new()),
                preset: Signal::new(String::new()),
            },
        );
        let wrapper_kids = child_ids(&rt, wrapper_of(&rt, dialog));
        let cells = child_ids(&rt, wrapper_kids[1]);
        let cell0 = child_ids(&rt, cells[0]);
        let cell1 = child_ids(&rt, cells[1]);
        let arena = rt.arena();

        assert_eq!(
            arena.accessibility_labelled_by_of(cell0[1]),
            Some(cell0[0]),
            "the LEFT row input must be labelled_by its own cell's label Text"
        );
        assert_eq!(
            arena.accessibility_labelled_by_of(cell1[1]),
            Some(cell1[0]),
            "the RIGHT row input must be labelled_by its own cell's label Text"
        );
        assert_eq!(
            arena
                .get(cell0[0])
                .unwrap()
                .accessibility()
                .and_then(|n| n.name)
                .as_deref(),
            Some("Top"),
            "the left cell's label announces 'Top'"
        );
        assert_eq!(
            arena
                .get(cell1[0])
                .unwrap()
                .accessibility()
                .and_then(|n| n.name)
                .as_deref(),
            Some("Bottom"),
            "the right cell's label announces 'Bottom'"
        );
    });
}

// ─── (e) a row of one field is identical to a plain field ──────────────────

#[test]
fn a_row_of_one_field_is_identical_to_a_plain_field() {
    on_main(|| {
        let mut rt_plain = fresh_runtime();
        let plain = mount(
            &mut rt_plain,
            OneField {
                only: Signal::new(String::new()),
                wrap_in_row: false,
            },
        );
        let plain_shape: Vec<String> = child_ids(&rt_plain, wrapper_of(&rt_plain, plain))
            .into_iter()
            .map(|id| type_name_of(&rt_plain, id))
            .collect();

        let mut rt_row = fresh_runtime();
        let row1 = mount(
            &mut rt_row,
            OneField {
                only: Signal::new(String::new()),
                wrap_in_row: true,
            },
        );
        let row_shape: Vec<String> = child_ids(&rt_row, wrapper_of(&rt_row, row1))
            .into_iter()
            .map(|id| type_name_of(&rt_row, id))
            .collect();

        // The FIELD region is everything before the trailing action Row (the
        // Cancel/Apply pair, a `row()` present in EVERY form). Normalization
        // means the single field lays out FLAT there — no field-row `Row`.
        assert!(
            !row_shape[..row_shape.len().saturating_sub(1)]
                .iter()
                .any(|t| t == "Row"),
            "FormField::row(vec![f]) must NORMALIZE to the plain field — no \
             field-row Row container (got field region {:?})",
            &row_shape[..row_shape.len().saturating_sub(1)]
        );
        assert_eq!(
            row_shape, plain_shape,
            "a row of one field must build a byte-identical wrapper to a plain \
             field (row {row_shape:?} vs plain {plain_shape:?})"
        );
    });
}
