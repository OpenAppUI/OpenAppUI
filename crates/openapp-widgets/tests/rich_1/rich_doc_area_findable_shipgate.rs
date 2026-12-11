//! RichDocArea **Findable** subsystem gates (find / highlight /
//! scroll_to / replace / clear + the Replace-All one-undo bracket).
//!
//! Drives the REAL production path: every call reaches the
//! `impl Findable for RichDocArea` (findable_impls.rs) through the
//! arena's `as_findable()` bridge — the same funnel the ⌘F FindBar
//! uses — not a direct static method call. Match anchors are byte
//! ranges over the FLATTENED document (`RichDocModel::full_text`'s
//! `\n`-join convention: paragraphs contribute their text, atomic
//! blocks contribute only the join) so cross-block mapping is pinned
//! here: a match in paragraph 2 must highlight/replace paragraph 2.
//!
//! Test files cannot import each other, so the harness helpers below
//! are COPIED from the donor gates (`opus_codearea_findable.rs` +
//! `rich_doc_area_scaffold_shipgate.rs`).

use openapp_widget::Styled as _;
use std::cell::RefCell;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WidgetId, WindowId};
use openapp_text::{DocCaret, RichDocModel, RichStyle};
use openapp_widget::{FindOptions, Findable, WidgetApp};
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// Content padding (rich_doc_area::PAD).
const PAD: f32 = 16.0;

fn seeded_model(paragraphs: &[&str]) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    for p in paragraphs {
        m.push_paragraph(p, RichStyle::plain());
    }
    openapp_text::SharedRichDocModel::new(m)
}

/// Build a harness over the shared model, returning harness + root id
/// (the arena handle for `with_findable`).
fn build(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let cell = RefCell::new(Some(area));
            move || WidgetApp::root(cell.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
    (h, root)
}

/// Reach the RichDocArea's `&dyn Findable` view through the arena —
/// the exact funnel the FindBar uses.
fn with_findable<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&dyn Findable) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let w = arena.get(root).unwrap();
    let fnd = w.as_findable().expect("RichDocArea is findable");
    f(fnd)
}

/// Byte ranges of every match, in the order `find` returned them.
fn find_ranges(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    q: &str,
) -> Vec<core::ops::Range<usize>> {
    with_findable(h, root, |f| {
        f.find(q, FindOptions::default())
            .into_iter()
            .map(|m| m.byte_range().unwrap())
            .collect()
    })
}

#[test]
fn find_maps_matches_across_blocks_in_flattened_offsets() {
    // Flattened: "alpha target one\n" ++ "" (rule) ++ "\ntarget again"
    let model = seeded_model(&["alpha target one", "target again"]);
    model.borrow_mut().insert_rule_after(DocCaret {
        block: 0,
        pos: openapp_text::BytePos(0),
    });
    let (h, root) = build(model.clone());

    let flat = model.borrow().full_text();
    let ranges = find_ranges(&h, root, "target");
    assert_eq!(ranges.len(), 2, "one match per paragraph");
    for r in &ranges {
        assert_eq!(
            &flat[r.clone()],
            "target",
            "anchors index the flattened doc"
        );
    }
    // The second match sits AFTER the rule's join byte — cross-block
    // flattening must count the atomic block as join-only.
    assert!(ranges[1].start > flat.find('\n').unwrap());

    // Case-insensitive default (donor convention).
    let upper = find_ranges(&h, root, "TARGET");
    assert_eq!(upper, ranges, "default find is case-insensitive");
}

#[test]
fn findable_highlight_paints_and_clear_unpaints() {
    let model = seeded_model(&["alpha target one", "plain tail"]);
    let (mut h, root) = build(model);
    let before = frame_strip(&mut h);

    let matches = with_findable(&h, root, |f| f.find("target", FindOptions::default()));
    assert_eq!(matches.len(), 1);
    with_findable(&h, root, |f| f.highlight_match(matches[0].clone()));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let lit = frame_strip(&mut h);
    assert_ne!(
        before, lit,
        "the current-match band must change painted pixels"
    );

    with_findable(&h, root, |f| f.clear_find_highlights());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let cleared = frame_strip(&mut h);
    assert_eq!(
        before, cleared,
        "clearing restores the un-highlighted frame"
    );
}

/// Row of pixels across the first paragraph's band.
fn frame_strip(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let y = (PAD + 8.0) as u32;
    (0..(WIN.width as u32 - 14))
        .step_by(4)
        .map(|x| h.pixel_at(x, y))
        .collect()
}

#[test]
fn findable_replace_edits_the_matched_paragraph_one_undo_each() {
    let model = seeded_model(&["swap the token here", "token in paragraph two"]);
    let (mut h, root) = build(model.clone());

    // Replace the SECOND match (paragraph 2) — cross-block mapping.
    let matches = with_findable(&h, root, |f| f.find("token", FindOptions::default()));
    assert_eq!(matches.len(), 2);
    assert!(with_findable(&h, root, |f| f.replace(matches[1].clone(), "GEM")));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).text().as_str(),
        "GEM in paragraph two",
        "replace lands in the matched paragraph"
    );
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "swap the token here",
        "the other paragraph is untouched"
    );

    // One ⌘Z reverts the replace (the widget's own history).
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).text().as_str(),
        "token in paragraph two",
        "a single undo reverts a single findable replace"
    );
}

#[test]
fn findable_replace_all_bracket_is_one_undo_step() {
    let model = seeded_model(&["aaa bbb", "bbb ccc bbb"]);
    let (mut h, root) = build(model.clone());

    // The FindBar's Replace-All loop: bracket open, right-to-left
    // replaces, bracket commit.
    with_findable(&h, root, |f| {
        let txn = f.begin_replace_all_transaction();
        let mut ms = f.find("bbb", FindOptions::default());
        ms.reverse();
        for m in ms {
            assert!(f.replace(m, "X"));
        }
        f.commit_replace_all_transaction(txn);
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(0).text().as_str(), "aaa X");
    assert_eq!(model.borrow().paragraph(1).text().as_str(), "X ccc X");

    // ONE undo restores the whole batch.
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "aaa bbb",
        "Replace-All must be ONE undo step (paragraph 1)"
    );
    assert_eq!(
        model.borrow().paragraph(1).text().as_str(),
        "bbb ccc bbb",
        "Replace-All must be ONE undo step (paragraph 2)"
    );
}

#[test]
fn findable_scroll_to_brings_offscreen_match_into_view_without_moving_caret() {
    // Enough paragraphs that the last is far below the viewport.
    let paras: Vec<String> = (0..60).map(|i| format!("paragraph number {i}")).collect();
    let refs: Vec<&str> = paras.iter().map(String::as_str).collect();
    let model = seeded_model(&refs);
    let (mut h, root) = build(model.clone());

    // Caret at the document start.
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let type_probe = |h: &mut HeadlessHarness<WidgetApp>| {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "Q".into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    let matches = with_findable(&h, root, |f| f.find("number 59", FindOptions::default()));
    assert_eq!(matches.len(), 1);
    let before = frame_strip(&mut h);
    with_findable(&h, root, |f| f.scroll_to(matches[0].clone()));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = frame_strip(&mut h);
    assert_ne!(
        before, after,
        "scroll_to an offscreen match must move the view"
    );

    // The caret did NOT follow the scroll: typing still lands in
    // paragraph 0 (find navigation must not disturb the edit position).
    type_probe(&mut h);
    assert!(
        model.borrow().paragraph(0).text().as_str().contains('Q'),
        "caret stays at the edit position after scroll_to"
    );

    // An arrow keystroke afterwards must not panic (caret/scroll
    // desync guard) — and the view snaps back to the caret's block.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
