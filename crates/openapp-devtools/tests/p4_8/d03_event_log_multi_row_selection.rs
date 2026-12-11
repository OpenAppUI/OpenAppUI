//! D-03 — the Event Log selects rows the way a desktop list does.
//!
//! A plain click selects one row, Shift+click selects the range from the
//! anchor, Cmd (Ctrl off macOS) +click toggles one row; Copy and Export act
//! on the selected rows. Before, the log held at most one row and Shift /
//! Cmd were ignored. The modifier → selection verb mapping is the
//! framework's one click routine for row collections, so the log behaves like
//! every other list.

use openapp_platform::clipboard::{with_mock_backend, Clipboard};
use openapp_platform::{Modifiers, WindowId};

use crate::common::event_log_probe::Probe;
use crate::common::on_main;

/// The display rows (newest first) and the window-space centre of each
/// mounted row, top to bottom.
fn row_centres(probe: &Probe) -> Vec<openapp_geo::Point> {
    let runtime = probe.0.app().runtime(WindowId::MAIN).expect("runtime");
    let root = runtime.root().expect("root");
    let arena = runtime.arena();
    let mut rows: Vec<openapp_geo::Rect> = runtime
        .descendants(root)
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .is_some_and(|w| w.type_name() == "EventLogRowText")
        })
        .filter_map(|id| runtime.native_bounds_for_test(id))
        .filter(|r| r.size.height > 0.0)
        .collect();
    rows.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    rows.iter()
        .map(|r| openapp_geo::Point::new(r.origin.x + 40.0, r.origin.y + r.size.height * 0.5))
        .collect()
}

/// Cmd+C (the pane holds focus after a row click) — the clipboard's lines.
fn copied(probe: &mut Probe) -> Vec<String> {
    Clipboard::set_text("").expect("mock clipboard");
    let _ = probe.0.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::Character("c".into()),
            modifiers: Modifiers::ACCELERATOR
                | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            repeat: false,
        }
        .build(),
    );
    let _ = probe.0.tick();
    clipboard_lines()
}

fn clipboard_lines() -> Vec<String> {
    Clipboard::get_text()
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .filter(|l| !l.is_empty())
        .collect()
}

#[test]
fn click_shift_click_and_cmd_click_select_rows_like_a_desktop_list() {
    on_main(|| {
        with_mock_backend(|| {
            let mut probe = Probe::new();
            let rows = probe.rows();
            assert_eq!(rows.len(), 5, "precondition: five rows");
            let at = row_centres(&probe);
            assert!(
                at.len() >= 5,
                "precondition: the five rows are mounted, got {}",
                at.len()
            );
            let accelerator = Modifiers::ACCELERATOR
                | Modifiers::accelerator_concrete(openapp_geo::Platform::current());

            let _ = probe.0.click_with(at[0], Modifiers::NONE);
            assert_eq!(
                copied(&mut probe),
                vec![rows[0].clone()],
                "a plain click selects one row"
            );

            let _ = probe.0.click_with(at[3], Modifiers::SHIFT);
            assert_eq!(
                copied(&mut probe),
                rows[0..=3].to_vec(),
                "D-03: Shift+click selects the range from the anchor (row 0) to row 3"
            );

            let _ = probe.0.click_with(at[1], Modifiers::SHIFT);
            assert_eq!(
                copied(&mut probe),
                rows[0..=1].to_vec(),
                "D-03: a second Shift+click toward the anchor shrinks the range \
                 (anchor row 0 to row 1), as Finder / NSTableView do"
            );

            let _ = probe.0.click_with(at[3], Modifiers::SHIFT);
            assert_eq!(
                copied(&mut probe),
                rows[0..=3].to_vec(),
                "D-03: Shift+click re-ranges to row 3"
            );

            let _ = probe.0.click_with(at[1], accelerator);
            assert_eq!(
                copied(&mut probe),
                vec![rows[0].clone(), rows[2].clone(), rows[3].clone()],
                "D-03: Cmd+click toggles one row out of the selection"
            );

            let _ = probe.0.click_with(at[4], accelerator);
            assert_eq!(
                copied(&mut probe),
                vec![
                    rows[0].clone(),
                    rows[2].clone(),
                    rows[3].clone(),
                    rows[4].clone()
                ],
                "D-03: Cmd+click toggles a row into the selection"
            );

            Clipboard::set_text("").expect("mock clipboard");
            probe.0.click_label("Copy");
            let _ = probe.0.tick();
            assert_eq!(
                clipboard_lines(),
                vec![
                    rows[0].clone(),
                    rows[2].clone(),
                    rows[3].clone(),
                    rows[4].clone()
                ],
                "D-03: the Copy button copies the selected rows too"
            );

            let export = probe.with_pane(|p| p.export_json());
            for (i, row) in rows.iter().enumerate() {
                let exported = export.contains(row.as_str());
                assert_eq!(
                    exported,
                    i != 1,
                    "D-03: Export writes exactly the selected rows (row {i} `{row}`):\n{export}"
                );
            }

            let _ = probe.0.click_with(at[2], Modifiers::NONE);
            assert_eq!(
                copied(&mut probe),
                vec![rows[2].clone()],
                "a plain click replaces the selection"
            );
        })
    });
}

/// Verifier V2: the wide and narrow Input workspaces each built their own
/// Event Log, so a live resize across the breakpoint dropped the selected
/// rows. The selection survives the flip (Export, which writes the selected
/// rows, still writes just the one row).
#[test]
fn the_selection_survives_a_resize_across_the_breakpoint() {
    on_main(|| {
        use openapp_devtools::{DevToolsRoot, EventLogPane};
        use openapp_geo::Size;
        let mut ws = super::ax_workspace_fixture::AxWorkspace::new(
            openapp_widget::WidgetApp::new(|| {
                openapp_widget::WidgetApp::root(openapp_widgets::button("Save"))
            }),
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );
        ws.with_pane("DevToolsRoot", |r: &DevToolsRoot| r.set_active_group(2));
        for at in [
            openapp_geo::Point::new(12.0, 10.0),
            openapp_geo::Point::new(14.0, 12.0),
        ] {
            let _ = ws.hi.click_at(at);
        }
        for _ in 0..4 {
            let _ = ws.hi.tick();
            let _ = ws.hd.tick();
        }
        let rows = ws.with_pane("EventLogPane", |p: &EventLogPane| p.visible_rows());
        assert!(
            rows.len() >= 2,
            "precondition: the clicks logged rows: {rows:?}"
        );
        let centres: Vec<openapp_geo::Point> = {
            let runtime = ws
                .hd
                .app()
                .runtime(super::ax_workspace_fixture::devtools_window())
                .expect("runtime");
            let arena = runtime.arena();
            let mut bounds: Vec<openapp_geo::Rect> = runtime
                .find(openapp_platform::query::Query::type_name("EventLogRowText"))
                .into_iter()
                .filter(|id| arena.get(*id).is_some())
                .filter_map(|id| runtime.native_bounds_for_test(id))
                .filter(|r| r.size.height > 0.0)
                .collect();
            bounds.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
            bounds
                .iter()
                .map(|r| {
                    openapp_geo::Point::new(r.origin.x + 40.0, r.origin.y + r.size.height * 0.5)
                })
                .collect()
        };
        let _ = ws.hd.click_with(centres[1], Modifiers::NONE);
        // The exported records' summaries (the row text after its time).
        let summary = |row: &str| {
            row.split_once(" ms  ")
                .map_or(row, |(_, s)| s)
                .replace('"', "\\\"")
        };
        let exported = |ws: &super::ax_workspace_fixture::AxWorkspace| {
            let export = ws.with_pane("EventLogPane", |p: &EventLogPane| p.export_json());
            let records = export.matches("\"seq\":").count();
            (
                records,
                export.contains(&format!("\"summary\":\"{}\"", summary(&rows[1]))),
            )
        };
        assert_eq!(
            exported(&ws),
            (1, true),
            "precondition: one row selected (row 1 of {rows:?})"
        );
        for (size, tag) in [
            (
                Size {
                    width: 600.0,
                    height: 400.0,
                },
                "narrow",
            ),
            (
                Size {
                    width: 1000.0,
                    height: 650.0,
                },
                "wide again",
            ),
        ] {
            ws.hd.resize(size);
            for _ in 0..3 {
                let _ = ws.hd.tick();
            }
            assert_eq!(
                exported(&ws),
                (1, true),
                "D-03 ({tag}): the selected row survives a resize across the breakpoint (Export \
                 writes it alone, not every row)"
            );
        }
    });
}
