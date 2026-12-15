//! The widget layers' public surface carries no dead item and no signature an
//! app cannot name.
//!
//! The rendered public-API baseline `api/openapp.txt`
//! (`cargo xtask api-baseline --write`) is the one record of what `openapp::`
//! resolves. An app depends on `openapp` alone, so:
//!
//! - a type no public signature produces or consumes is dead surface: it
//!   freezes in the first public tag with nothing an app can do with it;
//! - a method whose parameter or return type has no `openapp::` path can be
//!   called only by inference (the baseline prints the hidden or private path);
//! - a test observer or a framework plumbing door on a user-facing type is not
//!   app API.
//!
//! Each test names one finding class; the failure text lists every offending
//! baseline line, so one run names everything still present. The doors that
//! were wired instead of removed also have behavioural witnesses in
//! `crates/openapp/tests/misc` (find-bar styles, accessibility audit, undo
//! depth).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn baseline() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The baseline lines that are `item` itself or one of its members: the
/// crate-root path and its prelude re-export.
fn lines_of<'a>(api: &'a str, item: &str) -> Vec<&'a str> {
    let roots = [
        format!("openapp::{item}"),
        format!("openapp::prelude::{item}"),
    ];
    api.lines()
        .filter(|line| {
            roots.iter().any(|root| {
                line.strip_prefix(root.as_str())
                    .is_some_and(|rest| rest.starts_with(':') || rest.starts_with('<'))
            })
        })
        .collect()
}

/// Every baseline line naming `item` (an item path, or a word inside a
/// signature).
fn mentions<'a>(api: &'a str, word: &str) -> Vec<&'a str> {
    api.lines()
        .filter(|line| {
            line.match_indices(word).any(|(at, _)| {
                let before = line[..at].chars().next_back();
                let after = line[at + word.len()..].chars().next();
                !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        })
        .collect()
}

fn absent(findings: &mut Vec<String>, api: &str, items: &[&str]) {
    for item in items {
        let lines = lines_of(api, item);
        if !lines.is_empty() {
            findings.push(format!(
                "`openapp::{item}` is still on the surface: {lines:#?}"
            ));
        }
    }
}

fn require(findings: &mut Vec<String>, api: &str, item: &str, contains: &str) {
    let prefix = format!("openapp::{item}: ");
    if !api
        .lines()
        .any(|line| line.starts_with(&prefix) && line.contains(contains))
    {
        findings.push(format!("no baseline line `openapp::{item}: …{contains}…`"));
    }
}

fn assert_clean(findings: Vec<String>) {
    assert!(
        findings.is_empty(),
        "widget surface findings:\n  {}",
        findings.join("\n  ")
    );
}

/// A user-built interception stack is never consulted (only the runtime's own
/// is), and its RAII guard pops that unconsulted stack. The working door is
/// `EventCtx::push_interceptor`.
#[test]
fn the_standalone_interception_stack_is_off_the_umbrella() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(
        &mut findings,
        &api,
        &["InterceptionStack", "InterceptorGuard"],
    );
    require(
        &mut findings,
        &api,
        "EventCtx::push_interceptor",
        "openapp::InterceptorHandle",
    );
    assert_clean(findings);
}

/// `EventResult::Propagate` was documented as identical to `Ignored` and
/// "reserved"; the dispatcher treated it as `Ignored`. A closed enum would
/// freeze the second spelling in the first tag.
#[test]
fn event_result_has_one_spelling_per_outcome() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(&mut findings, &api, &["EventResult::Propagate"]);
    for variant in ["Handled", "Ignored"] {
        require(
            &mut findings,
            &api,
            &format!("EventResult::{variant}"),
            "variant",
        );
    }
    assert_clean(findings);
}

/// `Rebuildable` was documented user-implementable, yet `RebuildCtx` has no
/// public constructor or method: an app impl could do nothing. Both are the
/// reactive nodes' internal seam; no baseline line may name them (an impl
/// line on `Dynamic` would name the trait too).
#[test]
fn the_reactive_rebuild_seam_is_not_app_api() {
    let api = baseline();
    let mut findings = Vec::new();
    for word in ["Rebuildable", "RebuildCtx"] {
        let lines = mentions(&api, word);
        if !lines.is_empty() {
            findings.push(format!("`{word}` is named on the surface: {lines:#?}"));
        }
    }
    assert_clean(findings);
}

/// The reactive nodes' `finalize(queue)` takes the runtime's private rebuild
/// queue; no app has one to pass.
#[test]
fn reactive_nodes_expose_no_runtime_plumbing() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(
        &mut findings,
        &api,
        &[
            "Dynamic::finalize",
            "CrossFade::finalize",
            "ForEach::finalize",
        ],
    );
    assert_clean(findings);
}

/// `Widget::ime_document_edit` ran only for nodes with a registered document
/// IME adapter, which app code cannot register, so the hook (and the two
/// types only it named) was dead for app widgets.
#[test]
fn the_document_ime_hook_is_not_on_the_widget_contract() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(
        &mut findings,
        &api,
        &[
            "Widget::ime_document_edit",
            "ImeDocumentEdit",
            "ImeEditOutcome",
        ],
    );
    assert_clean(findings);
}

/// Types with no public producer or consumer: nothing an app can call takes
/// or returns them.
#[test]
fn no_type_without_a_public_producer_or_consumer() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(
        &mut findings,
        &api,
        &[
            // input / focus / hit testing
            "FocusScopeId",
            "DragEvent",
            "ContextMenuEvent",
            "WidgetBounds",
            "DispatchEffects",
            // overlays, grid and find
            "DialogDismissReason",
            "DialogId",
            "PopupId",
            "OverlayDismissPolicy",
            "GridListener",
            "VisibleGrid",
            "FindableId",
            "FindBarOverlayMut",
            "FindBarOverlayRef",
            // widgets
            "DropdownBody",
            "ComboboxBody",
            "EllipsisSegmentList",
            "PopupPanel",
            "DockPosition",
            "IntoChartSource",
            "ChartSource",
        ],
    );
    assert_clean(findings);
}

/// `OverflowMode` had one variant and `Toolbar::overflow_handling` was a
/// no-choice builder.
#[test]
fn toolbar_overflow_has_no_single_choice_knob() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(
        &mut findings,
        &api,
        &["OverflowMode", "Toolbar::overflow_handling"],
    );
    assert_clean(findings);
}

/// Test observers and widget internals are not app API.
/// (`MenuButton::highlighted_row_anchor_signal` is not one: it is the
/// documented door an app opens a side menu beside a hot row with.)
#[test]
fn widgets_expose_no_test_observers() {
    let api = baseline();
    let mut findings = Vec::new();
    absent(
        &mut findings,
        &api,
        &[
            "SegmentedControl::indicator_is_animating",
            "Badge::intrinsic_size",
            "Badge::position_value",
            "Avatar::computed_initials",
            "Avatar::computed_background_color",
            "Splitter::compute_split_rects",
            "FormDialog::text_field_handles",
        ],
    );
    assert_clean(findings);
}

/// A signature that names a type with no `openapp::` path prints the hidden or
/// private path: `TextModelToken` / `PseudoBits` bare, or an
/// `openapp_widget::…` alias path.
#[test]
fn every_widget_signature_names_umbrella_types() {
    let api = baseline();
    let mut findings = Vec::new();
    for word in ["TextModelToken", "PseudoBits"] {
        let lines = mentions(&api, word);
        if !lines.is_empty() {
            findings.push(format!(
                "`{word}` (no app path) is named on the surface: {lines:#?}"
            ));
        }
    }
    for path in [
        "openapp_widget::find_bar_overlay::FindBarFactory",
        "openapp_widget::widget::InitialFocus",
    ] {
        // A line's `(canonical …)` suffix records where an item is defined; it
        // is not a signature.
        let lines: Vec<&str> = api
            .lines()
            .filter(|line| {
                line.split(" (canonical ")
                    .next()
                    .is_some_and(|signature| signature.contains(path))
            })
            .collect();
        if !lines.is_empty() {
            findings.push(format!("`{path}` has no umbrella path: {lines:#?}"));
        }
    }
    require(
        &mut findings,
        &api,
        "WidgetApp::with_find_bar",
        "openapp::FindBarFactory",
    );
    require(
        &mut findings,
        &api,
        "ModalControl::initial_focus",
        "openapp::InitialFocus",
    );
    assert_clean(findings);
}

/// The doors wired instead of removed: the find-bar parts reach every window
/// from the app, the accessibility audit reaches app code, and the
/// rich-document editor takes an undo depth.
#[test]
fn the_wired_doors_are_on_the_umbrella() {
    let api = baseline();
    let mut findings = Vec::new();
    require(
        &mut findings,
        &api,
        "WidgetApp::find_bar_styles",
        "openapp::FindBarStyles",
    );
    require(
        &mut findings,
        &api,
        "WidgetApp::a11y_audit",
        "openapp::AxRole",
    );
    require(&mut findings, &api, "RichDocArea::undo_limit", "usize");
    assert_clean(findings);
}

/// The bundled widget catalogs ship no key the framework never reads: the
/// find bar's previous / next / close buttons paint glyphs, not these
/// single-letter labels.
#[test]
fn bundled_widget_catalogs_carry_no_unread_find_bar_keys() {
    let mut findings = Vec::new();
    for (locale, catalog) in openapp::BUNDLED_WIDGET_CATALOGS {
        for key in ["find-bar-prev", "find-bar-next", "find-bar-close"] {
            if catalog
                .lines()
                .any(|line| line.split('=').next().is_some_and(|k| k.trim() == key))
            {
                findings.push(format!("{locale}: `{key}` is defined but never read"));
            }
        }
    }
    assert!(
        !openapp::BUNDLED_WIDGET_CATALOGS.is_empty(),
        "control: the bundled catalogs are listed"
    );
    assert_clean(findings);
}
