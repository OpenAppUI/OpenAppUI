//! Additional true current AX bounds and native growth/history controls.
//! Outside/unregistered/uncompiled/unexecuted; child of current_native.
use super::*;

#[test]
fn visible_current_ax_character_bounds_share_the_later_fixed_native_destination() {
    on_main(|| {
        let mut scene = scene();
        seat(&mut scene, 0);
        let fixed = destinations(&scene);
        let before = committed(&scene);
        let version = scene.model.revision();
        let marked = "WWWW ".repeat(6);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        scene.h.tick_until_idle();
        let native = current(&scene);
        let first = fixed
            .iter()
            .find(|destination| destination.page == 1)
            .unwrap()
            .first;
        let range = native.line_range(first);
        assert!(range.end > range.start + 1);
        let byte = range.start + 1;
        scene.handle.scroll_to_page(1);
        scene.h.tick_until_idle();
        let expected = expected_current_caret(&scene, &native, byte, &fixed);
        let y = expected.1 - scene.controller.offset_signal().peek().y;
        assert!(
            y >= 0.0 && y + expected.2 <= 240.0,
            "actual target native line is visible in the second fixed destination"
        );
        let surface = text(&scene);
        assert_eq!(
            surface
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            marked.clone() + &scene.source
        );
        let mut rest = byte;
        let mut actual = None;
        for run in &surface.runs {
            assert!(run.character_lengths.iter().all(|length| *length == 1));
            if rest < run.text.len() {
                actual = run.bounds;
                break;
            }
            rest -= run.text.len();
        }
        openapp_widgets_testkit::dump(
            &mut scene.h,
            "f9c-current-visible-native-ax-bounds-original",
        )
        .unwrap();
        assert!(actual.is_some_and(|bounds|(bounds[1]-y).abs()<0.5),
            "visible current AX character bounds must use the same later fixed native destination; actual={actual:?},expected_y={y}");
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
    });
}

#[test]
fn native_cell_composition_growth_shrink_newline_and_commit_keep_one_undo() {
    on_main(|| {
        let mut scene = scene();
        seat(&mut scene, 0);
        let before = committed(&scene);
        let version = scene.model.revision();
        let parked = scene.handle.caret();
        let huge = "WWWWWW ".repeat(80);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: huge.clone(),
            cursor: Some((huge.len(), huge.len())),
        });
        scene.h.tick_until_idle();
        let large = current(&scene);
        let large_lines = large.line_count();
        assert_eq!(large.text_byte_len(), scene.source.len() + huge.len());
        let retired = Rc::downgrade(&large);
        drop(large);
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
        let marked = "WW\nZ";
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.into(),
            cursor: Some((marked.len(), marked.len())),
        });
        scene.h.tick_until_idle();
        let small = current(&scene);
        assert!(small.line_count() < large_lines);
        assert_eq!(small.text_byte_len(), scene.source.len() + marked.len());
        assert_eq!(
            scene
                .model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras
                .len(),
            1
        );
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
        assert_eq!(scene.handle.caret(), parked);
        assert!(
            !scene.handle.undo(),
            "native growth/shrink/newline composition has not edited model history"
        );
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(
            retired.upgrade().is_none(),
            "replaced provisional native shape has no hidden owner after the next accepted frame"
        );
        let final_native = Rc::downgrade(&small);
        drop(small);
        scene.h.dispatch_event(&UiEvent::ImeCommit {
            text: marked.into(),
        });
        scene.h.tick_until_idle();
        assert_eq!(
            scene
                .model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            marked.to_owned() + &scene.source
        );
        assert_eq!(scene.handle.caret(), parked);
        assert!(scene.model.revision() > version);
        assert!(scene.handle.undo());
        scene.h.tick_until_idle();
        assert!(!scene.handle.undo());
        assert_eq!(
            scene
                .model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            scene.source
        );
        assert_eq!(scene.handle.caret(), parked);
        assert_eq!(
            scene.handle.active_cell(),
            Some((scene.handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(
            final_native.upgrade().is_none(),
            "ordinary commit and Undo retire the provisional native cache entry"
        );
    });
}
