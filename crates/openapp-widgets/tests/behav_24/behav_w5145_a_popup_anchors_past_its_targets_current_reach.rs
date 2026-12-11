//! **w5-145 — an open popup anchors past its target's CURRENT reach, in the
//! frame that reach changes.**
//!
//! Measured on `ce773ba0d`: a popup resolves its anchor in
//! `prepare_overlay_geometry` against `target.paint_overflow()`, BEFORE the
//! frame's paint; the target's outline reach is written BY that paint
//! (`SurfacePaintState::paint_outline`), from the theme's ring width, which
//! increase-contrast floors 2 → 3. The value is an untracked `Cell`, so
//! nothing re-anchors on it:
//! - MenuButton / SplitButton: a later geometry pass of the same tick moves
//!   the bounds, the pixels follow one frame late (1520 px, both directions);
//! - Dropdown / Combobox: nothing moves them again — the popup stays one flip
//!   behind the reach, covering 1 px of the target's ring under contrast and
//!   leaving a 1 px gap after it (the w3-37 invariant broken in both).
//!
//! Every popup row of the overlay roster (`behav_w5139…::rows`, the popup
//! stack rows), both directions (increase-contrast on, then off). In the woken
//! frame and the next one: the popup's rect IS the anchor resolved past the
//! target's box grown by its current reach (no covered ring, no gap), and the
//! two frames' pixels are equal. `every_popup_mounter_names_its_anchor_reach`
//! closes the anchor targets against the widgets that build popups.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widget::WidgetInternals;
use std::path::PathBuf;

use openapp_geo::{Insets, LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App as _, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{resolve_anchor, PopupAnchor, WidgetApp};

use super::behav_w5139_an_overlay_is_never_composited_over_itself::{
    differing, mount, rows, setup, Opener,
};
use crate::common::on_main;

/// The target's box grown by its reach on the anchor's axis (w3-37: no popup
/// covers its trigger's ring) — the rect the anchor resolves against.
fn past_reach(anchor: PopupAnchor, target: Rect, reach: Insets) -> Rect {
    let (top, right, bottom, left) = (
        reach.top.max(0.0),
        reach.right.max(0.0),
        reach.bottom.max(0.0),
        reach.left.max(0.0),
    );
    match anchor {
        PopupAnchor::Below { .. } | PopupAnchor::Above { .. } => Rect {
            origin: Point::new(target.origin.x, target.origin.y - top),
            size: Size {
                width: target.size.width,
                height: target.size.height + top + bottom,
            },
        },
        PopupAnchor::Left { .. } | PopupAnchor::Right { .. } => Rect {
            origin: Point::new(target.origin.x - left, target.origin.y),
            size: Size {
                width: target.size.width + left + right,
                height: target.size.height,
            },
        },
        _ => target,
    }
}

/// `None` when the popup sits where its anchor resolves past its target's
/// current reach; otherwise what is wrong. `Err` when the row's popup has no
/// anchor target (an AtPoint popup: not this leg's subject).
fn anchor_failure(h: &HeadlessHarness<WidgetApp>) -> Result<Option<String>, &'static str> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let popup = rt
        .popup_stack_topmost_id()
        .ok_or("no popup open")?
        .widget_id();
    let arena = rt.arena();
    let widget = arena.get(popup).ok_or("popup not in the arena")?;
    let target = widget
        .popup_anchor_target_for_overlay_paint()
        .ok_or("the popup has no anchor target")?;
    let anchor = widget
        .popup_anchor_for_overlay_paint()
        .ok_or("the popup has no anchor")?;
    // The target's reach as the frame's paint left it: the ring (and shadow)
    // it is armed with under the frame's theme.
    let reach = arena
        .get(target)
        .map_or(Insets::ZERO, |w| w.paint_overflow());
    let target_box = h.widget_bounds(target).ok_or("the target has no bounds")?;
    let viewport = rt
        .root()
        .and_then(|r| h.widget_bounds(r))
        .ok_or("no root bounds")?;
    let actual = h.widget_bounds(popup).ok_or("the popup has no bounds")?;
    let expected = resolve_anchor(
        LayoutDirection::Ltr,
        anchor,
        past_reach(anchor, target_box, reach),
        actual.size,
        viewport,
    );
    let target_type = arena.get(target).map_or("?", |w| w.type_name());
    let off = (actual.origin.x - expected.origin.x)
        .abs()
        .max((actual.origin.y - expected.origin.y).abs());
    Ok((off > 0.01).then(|| {
        format!(
            "popup at ({:.1},{:.1}), its anchor past the target's ({target_type}) reach ({:.1} below) resolves to ({:.1},{:.1})",
            actual.origin.x, actual.origin.y, reach.bottom, expected.origin.x, expected.origin.y
        )
    }))
}

/// Popup rows whose popup has no anchor target (measured): not this leg's subject.
const NO_ANCHOR_TARGET: &[(&str, &str)] = &[
    ("TextField", "measured: its row opens the context menu, a popup placed at the pointer (no anchor target)"),
    ("TextArea", "measured: its row opens the context menu, a popup placed at the pointer (no anchor target)"),
    ("FindBar (Cmd+F over a TextArea)", "measured: the find bar is placed by the runtime's bar rect, not past a target"),
];

// SEAM-TEST-TAXONOMY: cell=POPUP × L8; kind=finding; mechanism=for every popup row of the overlay roster, an increase-contrast flip (on, then off) widens / narrows the target's ring: in the woken frame and the next, the popup's rect is the anchor resolved past the target's box grown by its CURRENT reach (no covered ring, no gap — w3-37) and the two frames' pixels are equal; RED before w5-145 — MenuButton / SplitButton one frame late, Dropdown / Combobox one flip behind (the anchor read a reach the frame's paint records); closed by `Widget::anchor_reach` prepared at geometry time
#[test]
fn a_popup_anchors_past_its_targets_current_reach() {
    on_main(|| {
        setup();
        let prefs = AccessibilityPreferences::signal();
        let off = prefs.peek();
        let mut on = off;
        on.increase_contrast = true;
        let _g = force_system_theme_for_test(Theme::light());
        let mut failures = Vec::new();
        let mut rows_run = 0;
        for r in rows()
            .into_iter()
            .filter(|r| r.mounted_popup && matches!(r.open, Opener::Trigger(_)))
        {
            for (label, from, to) in [("on", off, on), ("off", on, off)] {
                // The popup opens under the `from` preference, so it starts anchored right.
                AccessibilityPreferences::set_system_for_test(from);
                let mut h = mount(&r, None);
                match anchor_failure(&h) {
                    Err(why) => {
                        if !NO_ANCHOR_TARGET.iter().any(|(name, _)| *name == r.name) {
                            failures.push(format!(
                                "{} (contrast {label}): precondition — {why}",
                                r.name
                            ));
                        }
                        continue;
                    }
                    Ok(Some(wrong)) => {
                        failures.push(format!(
                            "{} (contrast {label}): precondition — before the flip the {wrong}",
                            r.name
                        ));
                        continue;
                    }
                    Ok(None) => {}
                }
                rows_run += 1;
                AccessibilityPreferences::set_system_for_test(to);
                let _ = h.app_mut().about_to_wait();
                let _ = h.tick();
                let woken = h.framebuffer_rgba();
                if let Ok(Some(wrong)) = anchor_failure(&h) {
                    failures.push(format!(
                        "{} (contrast {label}), woken frame: {wrong}",
                        r.name
                    ));
                }
                let _ = h.tick();
                let next = h.framebuffer_rgba();
                if let Ok(Some(wrong)) = anchor_failure(&h) {
                    failures.push(format!(
                        "{} (contrast {label}), next frame: {wrong}",
                        r.name
                    ));
                }
                let n = differing(&woken, &next);
                if n != 0 {
                    failures.push(format!(
                        "{} (contrast {label}): the woken frame differs from the next by {n} px",
                        r.name
                    ));
                }
            }
        }
        AccessibilityPreferences::set_system_for_test(off);
        assert!(rows_run > 0, "precondition: at least one popup row ran");
        assert!(
            failures.is_empty(),
            "[w5-145] an open popup does not anchor past its target's current reach:\n{}",
            failures.join("\n")
        );
    });
}

/// Widgets source files that build a popup yet provide no anchor reach
/// (measured, with the reason).
const NO_ANCHOR_REACH: &[(&str, &str)] = &[
    ("breadcrumb.rs", "its crumbs' ring is drawn INSIDE the chip; its reach is the theme-free widget default (no ring outside the box a theme widens)"),
    ("command_palette.rs", "its popup is window-centered (no anchor target, no reach to clear)"),
    ("menu_widget.rs", "every popup it builds is placed at a point (a context menu at the pointer): no anchor target"),
    ("popover.rs", "its popup anchors to the trigger it wraps (the app's own widget, which answers its own reach); the popover node is a transparent wrapper that paints nothing"),
];

// SEAM-TEST-TAXONOMY: cell=POPUP × L8; kind=census; mechanism=every widgets source file that builds a popup (`Popup::new(` / `popup_when(`) implements `fn anchor_reach(` — the reach its popup anchors past, prepared under the frame's theme — or is listed with its reason; RED before w5-145: no widget named an anchor reach
#[test]
fn every_popup_mounter_names_its_anchor_reach() {
    let workspace_root =
        xtask::walk::workspace_root(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
            .expect("source audit workspace");
    let workspace = xtask::roster::load(&workspace_root).expect("actual non-test Cargo targets");
    let test_only: std::collections::BTreeSet<_> =
        xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
            .expect("compiler-declared source ownership")
            .into_iter()
            .collect();
    let production = workspace_root
        .join("crates/openapp-widgets/src/rich_doc_area/page_content.rs")
        .canonicalize()
        .expect("production page view");
    let fixture = workspace_root
        .join("crates/openapp-widgets/src/rich_doc_area/cowriter_gap_checks.rs")
        .canonicalize()
        .expect("test fixture module");
    assert!(
        !test_only.contains(&production),
        "the new production widget remains audited"
    );
    assert!(
        test_only.contains(&fixture),
        "only a provably test-only external module is excluded"
    );
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)
            .expect("read src")
            .filter_map(Result::ok)
        {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut missing = Vec::new();
    let mut stale = Vec::new();
    for f in files {
        if test_only.contains(&f.canonicalize().expect("audited source")) {
            continue;
        }
        let lexed = xtask::walk::lex(&std::fs::read_to_string(&f).expect("read"))
            .expect("source-presence input must lex");
        let src: String = lexed
            .without_comments()
            .lines()
            .collect::<Vec<_>>()
            .join("\n");
        let name = f.strip_prefix(&dir).unwrap_or(&f).display().to_string();
        let mounts = src.contains("Popup::new(") || src.contains("popup_when(");
        let names = src.contains("fn anchor_reach(");
        let listed = NO_ANCHOR_REACH.iter().any(|(file, _)| *file == name);
        if mounts && !names && !listed {
            missing.push(name.clone());
        }
        if listed && (names || !mounts) {
            stale.push(name);
        }
    }
    assert!(
        missing.is_empty() && stale.is_empty(),
        "[w5-145] popup mounters and their anchor reach differ:\n  build a popup, name no anchor_reach, not listed: {missing:?}\n  listed but stale: {stale:?}"
    );
}
