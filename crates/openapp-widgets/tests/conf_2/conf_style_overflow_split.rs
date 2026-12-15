//! **focus-outline — `paint_overflow` vs `ink_overflow`, one rule for all
//! out-of-bounds ink.**
//!
//! `Widget::paint_overflow` is the damage CONTRIBUTION of a DIRTY widget (it
//! must cover ink that may appear or disappear this frame — an armed focus
//! ring, a shadow about to change); `Widget::ink_overflow` is the ink outside
//! the bounds RIGHT NOW, read only to decide whether a CLEAN widget can be
//! skipped. Invariant: `ink_overflow ⊆ paint_overflow`, per edge.
//!
//! * source arm — a type whose `paint_overflow` FORWARDS (delegates to another
//!   widget's) must forward `ink_overflow` too (and `anchor_reach`, w5-145), or it silently binds the
//!   default (the forwarder silent-failure class); and a `paint_overflow` that
//!   reads an ARMED / prepared reach (`outline_reach()`, a chrome's
//!   `.overflow(..)`, `shadow_reach(..)`) must pair it with an `ink_overflow`
//!   that reads the painted reach, or its skip side keeps the armed band (the
//!   `phase1_counter_e2e` regression);
//! * roster arm — over every roster case, at rest AND keyboard-focused, every
//!   node of the case's subtree keeps `ink ⊆ paint`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use openapp_geo::{Insets, WidgetId};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_style::Theme;
use openapp_widget::WidgetApp;

use crate::common::on_main;
use crate::style_support::overlay::{center, locate, mount, short};
use crate::style_support::roster::roster;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The text of the `{ .. }` block that opens at or after `from`.
fn block(src: &str, from: usize) -> (usize, usize) {
    let open = from + src[from..].find('{').expect("block opens");
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return (open, open + i + 1);
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced block")
}

#[test]
fn overflow_forwarders_and_armed_readers_split_ink() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    let mut forwarders = 0;
    let mut armed = 0;
    for root in [manifest.join("src"), manifest.join("../openapp-widget/src")] {
        let mut files = Vec::new();
        walk(&root, &mut files);
        for file in files {
            let src = fs::read_to_string(&file).expect("read source");
            let prod = src.split("\n#[cfg(test)]").next().unwrap_or(&src);
            let name = file.display().to_string();
            let mut at = 0;
            while let Some(off) = prod[at..].find("fn paint_overflow(&self)") {
                let pos = at + off;
                at = pos + 1;
                let (b0, b1) = block(prod, pos);
                let body = &prod[b0..b1];
                let delegates = body.contains("paint_overflow(");
                let reads_armed = body.contains("outline_reach()")
                    || body.contains(".overflow(")
                    || body.contains("shadow_reach(");
                if !(delegates || reads_armed) {
                    continue;
                }
                // The enclosing `impl .. {` block.
                let impl_at = prod[..pos].rfind("\nimpl").expect("inside an impl") + 1;
                let (i0, i1) = block(prod, impl_at);
                let has_ink = prod[i0..i1].contains("fn ink_overflow(&self)");
                let line = prod[..pos].lines().count() + 1;
                if delegates {
                    forwarders += 1;
                    if !has_ink {
                        offenders.push(format!(
                            "{name}:{line}: forwards paint_overflow but not ink_overflow"
                        ));
                    }
                    // w5-145 — a forwarder to another widget's reach forwards
                    // the anchor reach too, or a popup anchored to the wrapper
                    // reads the inner widget's DAMAGE union (a frame late).
                    if body.contains(".paint_overflow()")
                        && !prod[i0..i1].contains("fn anchor_reach(&self)")
                    {
                        offenders.push(format!(
                            "{name}:{line}: forwards paint_overflow but not anchor_reach"
                        ));
                    }
                } else {
                    armed += 1;
                    if !has_ink {
                        offenders.push(format!(
                            "{name}:{line}: paint_overflow reads an ARMED reach but there is \
                             no ink_overflow reading the painted one"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        forwarders >= 2 && armed >= 20,
        "harness control: found {forwarders} forwarders / {armed} armed readers"
    );
    assert!(
        offenders.is_empty(),
        "{} overflow split violation(s):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

fn within(ink: Insets, paint: Insets) -> bool {
    let le = |a: f32, b: f32| a.is_nan() || a <= b.max(0.0) + f32::EPSILON;
    le(ink.top, paint.top)
        && le(ink.right, paint.right)
        && le(ink.bottom, paint.bottom)
        && le(ink.left, paint.left)
}

fn check_subtree(
    h: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    label: &str,
    out: &mut Vec<String>,
) {
    let runtime = h.app_mut().runtime(WindowId::MAIN).expect("main runtime");
    let arena = runtime.arena();
    let mut stack = vec![root];
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(w) = arena.get(id) else { continue };
        let (ink, paint) = (w.ink_overflow(), w.paint_overflow());
        if !within(ink, paint) {
            out.push(format!(
                "{label}: {} ink {ink:?} ⊄ paint {paint:?}",
                w.type_name()
            ));
        }
        w.children(&mut stack);
    }
}

#[test]
fn ink_overflow_is_within_paint_overflow_over_the_roster() {
    let failures = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        let mut checked = 0;
        for case in roster() {
            let mut h = mount(&Theme::light(), case.build);
            let Some(bounds) = locate(&h, case.type_name) else {
                continue;
            };
            let Some(id) = h
                .hit_chain(center(bounds))
                .into_iter()
                .find(|e| short(e.type_name) == case.type_name)
                .map(|e| e.widget)
            else {
                continue;
            };
            check_subtree(&mut h, id, &format!("{} at rest", case.name), &mut failures);
            let _ = h.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            check_subtree(&mut h, id, &format!("{} focused", case.name), &mut failures);
            checked += 1;
        }
        assert!(
            checked > 40,
            "harness control: only {checked} roster cases located"
        );
        failures
    });
    assert!(
        failures.is_empty(),
        "{} ink ⊄ paint violation(s):\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}
