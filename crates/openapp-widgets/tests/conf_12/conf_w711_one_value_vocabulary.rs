//! Card `w7-11` (RED-first) — one value vocabulary: each value is spelled ONE
//! way.
//!
//! Leg 1 — tri-state. Checkbox stored its tri-state as two bools (`checked`
//! plus a separate `indeterminate` flag the widget never cleared, so an
//! indeterminate box could never be left); ProgressBar's `indeterminate` was a
//! static, one-way builder flag beside an ignored fraction. The ruled shape:
//! Checkbox holds ONE `TriState { Off, On, Indeterminate }` read (bound to a
//! two-state `Signal<bool>` or a `Signal<TriState>`), and ProgressBar ONE
//! `Progress { Indeterminate, Fraction(f32) }` read. The arm: neither widget
//! source declares an `indeterminate` bool field or an `indeterminate`
//! builder.
//!
//! Leg 2 — replace vs append. `.child()` APPENDED on Row / Column / Stack /
//! Grid / Toolbar but REPLACED on Container / GroupBox (and DisclosureGroup's
//! `body`), and the displaced, already-adopted child stayed in the arena with
//! no parent; Dialog / ModalDialog `actions(Vec)` replaced the same way. The
//! ruled shape: a single-child decorator has ONE typed slot, `body(w)`, which
//! replaces and DROPS the displaced child; it has no `.child()`. Dialog
//! actions are a list: `.action(w)` appends, `set_actions(..)` replaces and
//! drops. The arms: no `pub fn child(` on the decorators, no
//! `pub fn actions(` on the dialogs, and a replaced child leaves no node
//! behind once the next tick has run.
//!
//! Leg 4 — "no date" is a value. DatePicker spelled its empty state as a
//! construction-time `seed` date plus a `has_selection` bool (the placeholder
//! showed while the bound date still equalled the seed), so "no date" was a
//! real date the app could not tell apart. The ruled shape: the picker binds an
//! `Option<CalendarDate>`, its placeholder shows exactly when it is `None`, and
//! `seed` / `has_selection` are gone. The arm: date_picker.rs names neither.
//!
//! Leg 5 — one cell rectangle. openapp-model's `CellRect` (u32, bounded) and
//! openapp-grid's engine `CellRect` (usize, a `WHOLE_AXIS = usize::MAX` far
//! corner for "the whole row / column") were two types for one idea, and the
//! engine's open edge was a magic number every consumer had to know. The
//! ruled shape: ONE `CellRect { r0, c0: u32, r1, c1: Option<u32> }` in
//! openapp-model, `None` = the axis runs to its end. The arm: exactly one
//! `pub struct CellRect` across the workspace's crate sources, and no
//! `WHOLE_AXIS`.
//!
//! Each leg's arm is RED by file:line until its leg lands; green with no
//! allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn widgets_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// The non-comment lines of `file` (relative to widgets src) matching `hit`,
/// as `file:line`.
fn lines_matching(file: &str, hit: impl Fn(&str) -> bool) -> Vec<String> {
    let text = std::fs::read_to_string(widgets_src().join(file)).expect("readable widget source");
    xtask::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .filter(|(_, line)| hit(line))
        .map(|(n, _)| format!("{file}:{}", n + 1))
        .collect()
}

/// A field or builder that spells the tri-state as a separate bool.
fn spells_tri_state_as_a_bool(line: &str) -> bool {
    let t = line.trim_start();
    let field = t
        .strip_prefix("indeterminate")
        .map(str::trim_start)
        .is_some_and(|rest| {
            rest.strip_prefix(':')
                .map(str::trim_start)
                .is_some_and(|ty| ty.starts_with("bool") || ty.starts_with("MaybeSignal<bool>"))
        });
    field || t.starts_with("pub fn indeterminate(")
}

/// Leg 1 — **RED until w7-11 leg 1.** No tri-state bool on Checkbox or
/// ProgressBar.
#[test]
fn tri_state_is_one_value_not_a_second_bool() {
    let mut found = Vec::new();
    for file in ["checkbox.rs", "progress.rs"] {
        found.extend(lines_matching(file, spells_tri_state_as_a_bool));
    }
    assert!(
        found.is_empty(),
        "{} line(s) spell the tri-state as a separate bool — Checkbox holds ONE TriState, \
         ProgressBar ONE Progress (w7-11 leg 1):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

/// The leg-1 matcher's own rules.
#[test]
fn the_tri_state_matcher_sees_fields_and_builders_only() {
    assert!(spells_tri_state_as_a_bool(
        "    indeterminate: MaybeSignal<bool>,"
    ));
    assert!(spells_tri_state_as_a_bool("    indeterminate: bool,"));
    assert!(spells_tri_state_as_a_bool(
        "    pub fn indeterminate(self) -> Self {"
    ));
    assert!(!spells_tri_state_as_a_bool(
        "    state: MaybeSignal<TriState>,"
    ));
    assert!(!spells_tri_state_as_a_bool("        indeterminate: true,"));
    assert!(!spells_tri_state_as_a_bool(
        "    let indeterminate = matches!(state, TriState::Indeterminate);"
    ));
}

/// Leg 1 — the tri-state is TOTAL. A box bound to a `Signal<TriState>` that
/// reads Indeterminate is left by a click (→ On), toggles On → Off → On, and a
/// write returns it to Indeterminate — published as `checked: Some(Mixed)`
/// again (heat 1 / U6-2: mixed is said, never inferred from `None`).
/// (Before w7-11 the separate `indeterminate` flag was never cleared, so an
/// indeterminate box could not be left.)
#[test]
fn an_indeterminate_checkbox_is_left_by_a_click_and_returned_by_a_write() {
    use openapp_geo::Size;
    use openapp_signals::Signal;
    use openapp_widget::AxToggle;
    use openapp_widgets::{checkbox, TriState};

    crate::common::on_main(|| {
        let state = Signal::new(TriState::Indeterminate);
        let bound = state.clone();
        let mut h = crate::common::mount(
            Size {
                width: 320.0,
                height: 120.0,
            },
            move || checkbox("Agree", bound),
        );
        let checked =
            |h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>| {
                crate::common::published_root(h)
                    .expect("the checkbox publishes a node")
                    .state
                    .checked
            };
        assert_eq!(
            checked(&h),
            Some(AxToggle::Mixed),
            "an Indeterminate value publishes mixed (checked: Some(Mixed))"
        );

        let mut seen = Vec::new();
        for _ in 0..3 {
            h.click_label("Agree");
            h.tick_until_idle();
            seen.push((state.peek(), checked(&h)));
        }
        assert_eq!(
            seen,
            [
                (TriState::On, Some(AxToggle::On)),
                (TriState::Off, Some(AxToggle::Off)),
                (TriState::On, Some(AxToggle::On)),
            ],
            "clicks leave Indeterminate for On, then toggle On ↔ Off"
        );

        state.set(TriState::Indeterminate);
        h.tick_until_idle();
        assert_eq!(
            checked(&h),
            Some(AxToggle::Mixed),
            "a write returns the box to Indeterminate"
        );
    });
}

/// Leg 1 — a bar bound to a `Signal<Progress>` switches between the sweep and
/// a fraction LIVE (the old `.indeterminate()` builder was static and
/// one-way): Indeterminate publishes "busy" with no numeric value, a Fraction
/// publishes its percent and its value, and Indeterminate again is busy again.
#[test]
fn a_progress_bar_switches_between_indeterminate_and_a_fraction_live() {
    use openapp_geo::Size;
    use openapp_signals::Signal;
    use openapp_widgets::{progress_bar, Progress};

    crate::common::on_main(|| {
        let value = Signal::new(Progress::Indeterminate);
        let bound = value.clone();
        // The sweep never idles: a fixed number of frames, not settle-to-idle.
        let mut h = crate::common::MountSpec::new(Size {
            width: 320.0,
            height: 60.0,
        })
        .unpainted()
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(progress_bar(bound))
        }));
        let read =
            |h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>| {
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let node = crate::common::published_root(h).expect("the bar publishes a node");
                (node.value, node.state.numeric.and_then(|n| n.value))
            };
        assert_eq!(
            read(&mut h),
            (Some("busy".to_string()), None),
            "Indeterminate is busy"
        );

        value.set(Progress::Fraction(0.25));
        assert_eq!(
            read(&mut h),
            (Some("25%".to_string()), Some(0.25)),
            "a Fraction is determinate"
        );

        value.set(Progress::Indeterminate);
        assert_eq!(
            read(&mut h),
            (Some("busy".to_string()), None),
            "and back to busy"
        );
    });
}

/// Leg 2 — **RED until w7-11 leg 2.** A single-child decorator offers no
/// `.child()` (its one slot is `body(w)`), and a dialog has no replacing
/// `actions(Vec)` (`.action(w)` appends, `set_actions(..)` replaces).
#[test]
fn a_decorator_has_one_body_and_no_child_door() {
    let mut found = Vec::new();
    for file in ["container.rs", "group_box.rs", "disclosure_group.rs"] {
        found.extend(lines_matching(file, |l| {
            l.trim_start().starts_with("pub fn child(")
        }));
    }
    found.extend(lines_matching("dialog.rs", |l| {
        l.trim_start().starts_with("pub fn actions(")
    }));
    assert!(
        found.is_empty(),
        "{} replacing door(s) — a decorator's one slot is `body(w)`, dialog actions \
         append with `.action(w)` (w7-11 leg 2):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

/// The arena's live node count with `root` mounted and four frames run (a
/// queued drop drains at the top of the next tick). Fixed frames, not
/// settle-to-idle: a dialog's opening animation keeps the window busy.
fn settled_arena_len<W: openapp_widget::Widget + 'static>(
    root: impl FnOnce() -> W + 'static,
) -> usize {
    let mut h = crate::common::MountSpec::new(openapp_geo::Size {
        width: 480.0,
        height: 360.0,
    })
    .unpainted()
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(root())
    }));
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    crate::common::main_runtime(&h).arena().len()
}

/// Leg 2 — **RED until w7-11 leg 2.** The leak sentinel, as a lockstep
/// oracle: a widget whose slot was REPLACED during construction settles to
/// exactly the arena of the same widget built once with the final child. A
/// displaced child that was already adopted must be dropped, never left
/// parentless.
#[test]
fn a_replaced_child_leaves_no_node_behind() {
    use openapp_signals::Signal;
    use openapp_widgets::{
        button, container, dialog, disclosure_group, group_box, modal_dialog, text,
    };

    crate::common::on_main(|| {
        let cases: [(&str, usize, usize); 5] = [
            (
                "Container",
                settled_arena_len(|| container().body(text("first")).body(text("final"))),
                settled_arena_len(|| container().body(text("final"))),
            ),
            (
                "GroupBox",
                settled_arena_len(|| group_box("G").body(text("first")).body(text("final"))),
                settled_arena_len(|| group_box("G").body(text("final"))),
            ),
            (
                "DisclosureGroup",
                settled_arena_len(|| {
                    disclosure_group("D", Signal::new(true))
                        .body(text("first"))
                        .body(text("final"))
                }),
                settled_arena_len(|| disclosure_group("D", Signal::new(true)).body(text("final"))),
            ),
            (
                "Dialog",
                settled_arena_len(|| {
                    dialog(text("Body"))
                        .action(button("first"))
                        .set_actions([button("final")])
                }),
                settled_arena_len(|| dialog(text("Body")).action(button("final"))),
            ),
            (
                "ModalDialog",
                settled_arena_len(|| {
                    modal_dialog(Signal::new(true), text("Body"))
                        .action(button("first"))
                        .set_actions([button("final")])
                }),
                settled_arena_len(|| {
                    modal_dialog(Signal::new(true), text("Body")).action(button("final"))
                }),
            ),
        ];
        let leaks: Vec<String> = cases
            .iter()
            .filter(|(_, replaced, once)| replaced != once)
            .map(|(name, replaced, once)| {
                format!("{name}: {replaced} nodes after a replace, {once} built once")
            })
            .collect();
        assert!(
            leaks.is_empty(),
            "{} widget(s) keep a displaced child in the arena (w7-11 leg 2):\n  {}",
            leaks.len(),
            leaks.join("\n  ")
        );
    });
}

/// Whether `line` names `word` as a whole identifier.
fn names(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(at, _)| {
        let ident = |c: char| c.is_alphanumeric() || c == '_';
        let before = line[..at].chars().next_back().is_none_or(|c| !ident(c));
        let after = line[at + word.len()..]
            .chars()
            .next()
            .is_none_or(|c| !ident(c));
        before && after
    })
}

/// Leg 4 — **RED until w7-11 leg 4.** DatePicker's empty state is `None`, not
/// a seed date plus a `has_selection` flag.
#[test]
fn no_date_is_none_not_a_seed_and_a_flag() {
    let found = lines_matching("date_picker.rs", |l| {
        names(l, "seed") || names(l, "has_selection")
    });
    assert!(
        found.is_empty(),
        "{} line(s) spell DatePicker's empty state as a seed date + a has_selection flag — \
         it binds an Option<CalendarDate> (w7-11 leg 4):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

/// The leg-4 matcher's own rules: whole identifiers only.
#[test]
fn the_seed_matcher_sees_whole_identifiers_only() {
    assert!(names("    seed: CalendarDate,", "seed"));
    assert!(names("        let seed = selected.peek();", "seed"));
    assert!(names("    has_selection: Signal<bool>,", "has_selection"));
    assert!(!names("    seeded: bool,", "seed"));
    assert!(!names("    reseed();", "seed"));
    assert!(!names("    has_selection_style: u8,", "has_selection"));
}

/// Leg 4 — `None` is the empty state, and only `None`: a picker holding a
/// date shows it even with a placeholder set (the seed rule hid it), and a
/// picker cleared to `None` reads `None` and shows the placeholder.
#[test]
fn a_cleared_date_picker_reads_none_and_shows_its_placeholder() {
    use openapp_signals::Signal;
    use openapp_widgets::{date_picker, CalendarDate};

    crate::common::on_main(|| {
        let value = Signal::new(Some(CalendarDate::from_ymd(2026, 4, 1)));
        let picker = date_picker(value.clone()).placeholder("Pick a date");
        assert!(
            !picker.trigger_label_for_test().is_empty(),
            "a date is shown, placeholder or not"
        );

        value.set(None);
        assert_eq!(
            picker.selection_signal().peek(),
            None,
            "the cleared value reads None"
        );
        assert!(
            picker.trigger_label_for_test().is_empty(),
            "a None value shows the placeholder (the label is empty)"
        );

        value.set(Some(CalendarDate::from_ymd(2026, 4, 1)));
        assert!(
            !picker.trigger_label_for_test().is_empty(),
            "the same date set again is shown again"
        );
    });
}

/// Every `.rs` file under `dir`, recursively, sorted.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).expect("readable source dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Leg 5 — **RED until w7-11 leg 5.** One `pub struct CellRect` across every
/// crate's `src`, and no `WHOLE_AXIS` sentinel corner.
#[test]
fn a_cell_rectangle_is_one_type_with_open_edges_not_a_sentinel() {
    let crates = widgets_src().join("../..");
    let mut rects = Vec::new();
    let mut sentinels = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&crates)
        .expect("crates dir")
        .map(|e| e.expect("entry").path())
        .collect();
    entries.sort();
    for krate in entries {
        let src = krate.join("src");
        if !src.is_dir() {
            continue;
        }
        for file in rust_files(&src) {
            let text = std::fs::read_to_string(&file).expect("readable source");
            let rel = file
                .strip_prefix(&crates)
                .unwrap_or(&file)
                .display()
                .to_string();
            for (n, line) in xtask::walk::lex(&text)
                .expect("source-presence input must lex")
                .without_comments()
                .lines()
                .enumerate()
            {
                if line.trim_start().starts_with("pub struct CellRect") {
                    rects.push(format!("{rel}:{}", n + 1));
                }
                if names(line, "WHOLE_AXIS") {
                    sentinels.push(format!("{rel}:{}", n + 1));
                }
            }
        }
    }
    assert!(
        rects.len() == 1 && sentinels.is_empty(),
        "w7-11 leg 5: {} `pub struct CellRect` (want exactly 1):\n  {}\n\
         {} WHOLE_AXIS sentinel line(s) (want none — an open edge is `None`):\n  {}",
        rects.len(),
        rects.join("\n  "),
        sentinels.len(),
        sentinels.join("\n  ")
    );
}

/// Leg 5 — the one `CellRect` carries an open edge as `None`: a whole column
/// is open on rows and admits every row (to the last `u32` line, the one cell
/// address's edge — A36), a bounded rect stays exact, an empty selection has NO bound
/// , and a merge
/// refuses an open edge (a merge is a finite block).
#[test]
fn an_open_edge_is_none_and_a_merge_refuses_it() {
    use openapp_grid::engine::Selection2D;
    use openapp_model::CellAddr;
    use openapp_model::{CellRect, MergeError, SparseGridModel};

    let mut sel = Selection2D::default();
    assert_eq!(sel.bounding(), None, "an empty selection has no bound");

    sel.select_col(4);
    assert_eq!(
        sel.rects(),
        &[CellRect {
            r0: 0,
            c0: 4,
            r1: None,
            c1: Some(4)
        }]
    );
    assert!(
        sel.contains(CellAddr {
            row: 999_999,
            col: 4
        }),
        "an open edge admits every row"
    );
    assert!(
        sel.contains(CellAddr {
            row: u32::MAX,
            col: 4
        }),
        "an open edge admits the last u32 row too"
    );
    assert!(
        !sel.contains(CellAddr { row: 3, col: 5 }),
        "the bounded axis stays exact"
    );

    sel.click(CellAddr {
        row: u32::MAX,
        col: 0,
    });
    assert!(sel.contains(CellAddr {
        row: u32::MAX,
        col: 0
    }));
    assert!(
        !sel.contains(CellAddr {
            row: u32::MAX - 1,
            col: 0
        }),
        "a bounded rect at the last u32 line is exact (no wrap)"
    );

    let model: SparseGridModel = SparseGridModel::new();
    assert_eq!(
        model.merge(CellRect {
            r0: 0,
            c0: 0,
            r1: None,
            c1: Some(1)
        }),
        Err(MergeError::InvalidRect),
        "a merge refuses an open edge"
    );
    assert_eq!(
        model.merge(CellRect::new(0, 0, 1, 1)),
        Ok(()),
        "a bounded block merges"
    );
}
