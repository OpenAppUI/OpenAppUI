//! WIDGETS.md §34 L1376 — NumberField TextField substrate: free-text
//! commit parses with locale; **on parse failure, reverts to the last
//! valid string**; out-of-range typed values clamp (with the shake).
//!
//! Two witness families:
//!
//! 1. **Commit-engine behavior** — drives the EXACT text-side commit
//!    path the embedded field's Enter `on_submit` closure and the
//!    blur watcher run (`commit_text_for_test` → `CommitEngine::
//!    commit_text`), asserting parse / clamp / canonical-reformat /
//!    `last_valid` retention / revert through runtime signal state.
//! 2. **Embed seam** — drives the REAL `Widget::register_children` /
//!    `children` / `taffy_style_contribution` / `structural_placement`
//!    hooks against a real-registry arena (child drained, mode flips
//!    to `StructuralContainer`, placement rect derived from the solved
//!    box) and against a noop-registry arena (leaf fallback — no
//!    child, the measured leaf retained, no panic — w3-34; was the
//!    `IntrinsicLeaf`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::{
    NoopTextModelRegistry, TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};
use openapp_widgets::{number_field, Locale};

use common::on_main;

// ─────────────────────────────────────────────────────────────────────
// Family 1 — commit-engine behavior (parse / clamp / revert)
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-text-commit-parses-and-writes-back
#[test]
fn text_commit_parses_and_writes_bound_value() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(1.0));
        let field = number_field(value.clone()).min(0.0).max(100.0).step(1.0);

        field.set_text_for_test("42.5".to_string());
        openapp_signals::SignalRuntime::flush();
        field.commit_text_for_test();
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            value.peek().unwrap(),
            42.5,
            "a parsable entry commits to the signal"
        );
        assert_eq!(
            field.text_signal_for_test().peek(),
            "42.5",
            "the committed text re-formats canonically"
        );
        assert_eq!(
            field.last_valid_for_test(),
            "42.5",
            "a successful commit refreshes the last-valid retention"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-parse-failure-reverts-to-last-valid
#[test]
fn parse_failure_reverts_to_last_valid_string() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(1.0));
        // Owner ruling #1: count the bound Signal's writes (there is no
        // `on_change`); flush after each commit so the effect observes it.
        let (changed, _watch) = common::count_changes(&value);
        let submitted: Signal<u32> = Signal::new(0);
        let field = number_field(value.clone()).min(0.0).max(100.0).step(1.0);
        let _sub_field_submitted = field.submitted().subscribe({
            let submitted = submitted.clone();
            move |_| submitted.set(submitted.peek() + 1)
        });

        // Establish a valid retained string first.
        field.set_text_for_test("12".to_string());
        openapp_signals::SignalRuntime::flush();
        field.commit_text_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(value.peek().unwrap(), 12.0);
        let (changes_after_valid, submits_after_valid) = (changed.get(), submitted.peek());

        // Now a garbage entry: §34 L1376 — revert, no value write, no
        // callbacks (the failed entry never existed as a number).
        field.set_text_for_test("abc".to_string());
        openapp_signals::SignalRuntime::flush();
        field.commit_text_for_test();
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            field.text_signal_for_test().peek(),
            "12",
            "parse failure must revert the text to the last valid string"
        );
        assert_eq!(
            value.peek().unwrap(),
            12.0,
            "parse failure must not move the bound value"
        );
        assert_eq!(
            changed.get(),
            changes_after_valid,
            "parse failure must not write the bound value Signal"
        );
        assert_eq!(
            submitted.peek(),
            submits_after_valid,
            "parse failure must not fire on_submit"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-typed-out-of-range-clamps-and-shakes
#[test]
fn typed_out_of_range_value_clamps_with_shake() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(5.0));
        let field = number_field(value.clone()).min(0.0).max(10.0).step(1.0);

        field.set_text_for_test("999".to_string());
        openapp_signals::SignalRuntime::flush();
        field.commit_text_for_test();
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            value.peek().unwrap(),
            10.0,
            "typed 999 must clamp to max 10 on commit"
        );
        assert_eq!(
            field.text_signal_for_test().peek(),
            "10",
            "the clamped value re-formats canonically into the text"
        );
        assert_eq!(field.last_valid_for_test(), "10");
        let (animating, _) = field
            .shake_state_for_test()
            .expect("the out-of-range typed commit must launch the shake");
        assert!(animating);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-locale-parse-on-text-commit
#[test]
fn text_commit_parses_with_configured_locale() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(0.0));
        let field = number_field(value.clone())
            .min(0.0)
            .max(100.0)
            .step(0.5)
            .locale(Locale::FR);

        // fr decimal separator is the comma.
        field.set_text_for_test("3,5".to_string());
        openapp_signals::SignalRuntime::flush();
        field.commit_text_for_test();
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            value.peek().unwrap(),
            3.5,
            "the fr-locale comma entry must parse via Number::parse(locale)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-disabled-field-ignores-text-commit
#[test]
fn disabled_field_ignores_text_commit() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(1.0));
        let field = number_field(value.clone())
            .min(0.0)
            .max(100.0)
            .step(1.0)
            .disabled(true);

        field.set_text_for_test("42".to_string());
        openapp_signals::SignalRuntime::flush();
        field.commit_text_for_test();
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            value.peek().unwrap(),
            1.0,
            "a disabled field's text commit is a no-op"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Family 2 — the embed seam (register_children / placement / fallback)
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-register-children-drains-textfield-into-arena
#[test]
fn register_children_embeds_textfield_with_real_registry() {
    // The child TextField's `register_text_model` needs the REAL
    // registry (the parity_text_field harness precedent).
    openapp_text::install_default_text_model_registry_factory();
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(2.5));
        let mut field = number_field(value.clone()).min(0.0).max(10.0).step(0.5);
        let mut arena = WidgetArena::new();

        // Pre-drain: leaf mode.
        let mut kids: Vec<WidgetId> = Vec::new();
        field.children(&mut kids);
        assert!(kids.is_empty(), "no child before register_children");
        // w3-34: the leaf fallback is a MEASURED leaf (no contribution, a
        // width→Size measure).
        assert!(field.taffy_style_contribution().is_none());
        assert!(field
            .measure_context(&openapp_widget::MeasureCtx::new(
                &openapp_style::ComputedStyle::root_default(),
                openapp_geo::LayoutDirection::Ltr,
                1.0
            ))
            .is_some());

        Widget::register_children(&mut field, &mut arena);

        // Post-drain: the substrate child is arena-resident + exposed.
        let mut kids: Vec<WidgetId> = Vec::new();
        field.children(&mut kids);
        assert_eq!(kids.len(), 1, "the embedded TextField id is exposed");
        assert_eq!(
            field.text_signal_for_test().peek(),
            "2.5",
            "the derived text signal seeds from the formatted bound value"
        );
        assert_eq!(field.last_valid_for_test(), "2.5");

        // Idempotent re-register (the FindBar drain contract).
        Widget::register_children(&mut field, &mut arena);
        let mut kids2: Vec<WidgetId> = Vec::new();
        field.children(&mut kids2);
        assert_eq!(kids2, kids, "re-registration must not mint a second child");

        // Mode flip: own-size-only StructuralContainer + a placement
        // rect derived from the solved box, clear of the stepper
        // cluster.
        // w3-34: the own box is the MEASURED band.
        assert!(matches!(
            field.taffy_style_contribution(),
            Some(TaffyStyleContribution::StructuralContainer {
                own_size: openapp_widget::OwnSize::Measured,
                ..
            })
        ));
        let solved = Size {
            width: 120.0,
            height: 28.0,
        };
        let placement = field
            .structural_placement(
                openapp_geo::LayoutDirection::Ltr,
                &openapp_style::ComputedStyle::root_default(),
                solved,
                &[],
            )
            .expect("embedded mode must supply a structural placement");
        // w3-34: no pin — the measured box never collapses.
        assert_eq!(placement.own_size, None, "a measured box is not pinned");
        assert_eq!(placement.children.len(), 1);
        let rect = placement.children[0].rect;
        assert_eq!(placement.children[0].id, kids[0]);
        assert!(rect.origin.x >= 0.0 && rect.size.width > 0.0);
        assert!(
            rect.origin.x + rect.size.width <= 120.0 - 18.0,
            "the child rect must stay clear of the 18px stepper reserve (got right edge {})",
            rect.origin.x + rect.size.width
        );
        assert!(rect.size.height > 0.0 && rect.size.height <= 28.0);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-noop-registry-keeps-leaf-fallback
#[test]
fn noop_registry_arena_keeps_leaf_fallback() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(2.5));
        let mut field = number_field(value.clone()).min(0.0).max(10.0).step(0.5);
        // Deterministically-noop registry regardless of what other
        // tests installed process-globally.
        let mut arena = WidgetArena::with_registry(Box::new(NoopTextModelRegistry));

        Widget::register_children(&mut field, &mut arena);

        let mut kids: Vec<WidgetId> = Vec::new();
        field.children(&mut kids);
        assert!(
            kids.is_empty(),
            "a noop-registry arena must skip the embed (leaf fallback, no panic)"
        );
        // w3-34: the leaf fallback is a MEASURED leaf (no contribution, a
        // width→Size measure).
        assert!(field.taffy_style_contribution().is_none());
        assert!(field
            .measure_context(&openapp_widget::MeasureCtx::new(
                &openapp_style::ComputedStyle::root_default(),
                openapp_geo::LayoutDirection::Ltr,
                1.0
            ))
            .is_some());
        assert!(
            field
                .structural_placement(
                    openapp_geo::LayoutDirection::Ltr,
                    &openapp_style::ComputedStyle::root_default(),
                    Size {
                        width: 120.0,
                        height: 28.0
                    },
                    &[]
                )
                .is_none(),
            "leaf mode supplies no structural placement"
        );
    });
}
