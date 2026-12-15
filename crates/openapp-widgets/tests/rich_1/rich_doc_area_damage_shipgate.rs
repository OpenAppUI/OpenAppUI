//! Seam #4 — **block-granular damage** gate for `RichDocArea`
//! (`opus_codearea_damage.rs`'s idiom one tier up).
//!
//! Paint subscribes ONLY `full_damage` + scroll; the event tails raise
//! `EventCtx::damage_rect` block bands (typing, caret motion) or bump
//! `full_damage` (undo restore, paste, cut, selection edits). Observable:
//! `Runtime::last_damage_rects_for_test()` — the exact clip rects the
//! last paint ran under.
//!
//! Helpers copied from the donor shipgate (test files cannot import
//! each other).

use openapp_widget::Styled as _;
use openapp_widgets_testkit::RichDocProbe as _;

use openapp_geo::Locale;
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::{RichDocModel, RichStyle, SpellCheckProvider, WordVerdict};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;

fn seeded_model(paragraphs: &[&str]) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    for p in paragraphs {
        m.push_paragraph(p, RichStyle::plain());
    }
    openapp_text::SharedRichDocModel::new(m)
}

#[path = "../support/keyboard_damage_setup.rs"]
mod keyboard_damage_setup;
fn harness_with_handle(
    model: openapp_text::SharedRichDocModel,
) -> (
    HeadlessHarness<WidgetApp>,
    openapp_widgets::RichDocAreaHandle,
) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    (h, handle)
}

fn harness_over(model: openapp_text::SharedRichDocModel) -> HeadlessHarness<WidgetApp> {
    harness_with(model, None)
}

/// Mount `model`, optionally installing a spell-check provider. Spell-check is
/// left at its DEFAULT (on): a landed pass must respect this gate's contract
/// like every other content change — it damages the bands whose squiggles moved
/// and nothing else. (Before the partial-repaint seam it wrote a
/// paint-subscribed `Signal`, which contributed the editor's WHOLE bounds and
/// made this gate unpassable with spell-check live.)
fn harness_with(
    model: openapp_text::SharedRichDocModel,
    provider: Option<FlagProvider>,
) -> HeadlessHarness<WidgetApp> {
    let area = rich_doc_area_shared(model).font_size(16.0);
    if let Some(p) = provider {
        area.install_spell_provider(p);
    }
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    h
}

/// Flags exactly [`FLAGGED`] — a deterministic stand-in for the system
/// dictionary, so the gate measures the framework's damage, not the host's word
/// list.
#[derive(Clone, Copy)]
struct FlagProvider;

/// The one misspelling in the seeded document (block 5's tail).
const FLAGGED: &str = "zzqwx";

impl SpellCheckProvider for FlagProvider {
    fn check_word(&self, w: &str, _l: &Locale) -> WordVerdict {
        if w == FLAGGED {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _w: &str, _l: &Locale, _m: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _l: &Locale) -> bool {
        true
    }
}

/// The last paint's damage rects (window-LOGICAL) — the seam-#4
/// observable.
fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}

/// The RichDocArea IS the root and fills the window: whole-widget damage
/// is one rect ≈ the window.
fn has_full_widget_rect(rects: &[Rect]) -> bool {
    rects
        .iter()
        .any(|r| r.size.width >= WIN.width - 2.0 && r.size.height >= WIN.height - 2.0)
}

/// Deepest window-y any damage rect reaches (0.0 for none).
fn deepest_edge(rects: &[Rect]) -> f32 {
    rects
        .iter()
        .map(|r| r.origin.y + r.size.height)
        .fold(0.0f32, f32::max)
}

/// ~24px single-line block rows at font 16 + 8px gap: block n's top.
/// (Bands are asserted LOOSELY against this — ±a row — so the gate
/// pins granularity, not the exact line metrics.)
const ROW: f32 = 32.0;

#[test]
fn mid_document_typing_stays_a_block_band() {
    // 12 single-line paragraphs; type into block 5 (mid-viewport).
    let paras: Vec<String> = (0..12).map(|i| format!("paragraph {i}")).collect();
    let refs: Vec<&str> = paras.iter().map(|s| s.as_str()).collect();
    let model = seeded_model(&refs);
    let mut h = harness_over(model.clone());

    let block5_y = PAD + 5.0 * ROW;
    h.click_at(Point::new(PAD + 1.0, block5_y + 8.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // let the focus/click frame settle

    for ch in ["a", "b", "c"] {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: ch.into() }.build(),
            );
            h.tick()
        };
        let rects = damage_rects(&h);
        assert!(
            !rects.is_empty(),
            "keystroke '{ch}' must damage the edited band"
        );
        assert!(
            !has_full_widget_rect(&rects),
            "keystroke '{ch}' regressed to whole-widget damage: {rects:?}"
        );
        for r in &rects {
            assert!(
                r.size.height <= 3.5 * ROW,
                "keystroke '{ch}': rect {r:?} too tall for a block band"
            );
            assert!(
                r.origin.y >= block5_y - 1.5 * ROW
                    && r.origin.y + r.size.height <= block5_y + 2.5 * ROW,
                "keystroke '{ch}': rect {r:?} escaped the block-5 band"
            );
        }
    }
    assert!(
        model.borrow().full_text().contains("abc"),
        "the burst landed"
    );
}

#[test]
fn enter_split_damages_to_the_bottom_from_the_block() {
    let paras: Vec<String> = (0..12).map(|i| format!("paragraph {i}")).collect();
    let refs: Vec<&str> = paras.iter().map(|s| s.as_str()).collect();
    let model = seeded_model(&refs);
    let (mut h, handle) = harness_with_handle(model.clone());

    let block5_y = PAD + 5.0 * ROW;
    h.click_at(Point::new(PAD + 40.0, block5_y + 8.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    keyboard_damage_setup::isolate(&mut h, || {
        (
            model.revision(),
            model.borrow().full_text(),
            handle.caret(),
            handle.selection(),
        )
    });

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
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
    let rects = damage_rects(&h);
    assert!(!rects.is_empty(), "a split must damage");
    assert!(
        deepest_edge(&rects) >= WIN.height - 2.0,
        "a split shifts everything below — the band must reach the widget bottom, got {rects:?}"
    );
    // But it must NOT re-damage the untouched blocks ABOVE.
    let shallowest_top = rects
        .iter()
        .map(|r| r.origin.y)
        .fold(f32::INFINITY, f32::min);
    assert!(
        shallowest_top >= block5_y - 1.5 * ROW,
        "the split band must start at block 5, not above (top {shallowest_top})"
    );
}

#[test]
fn arrow_caret_move_damages_only_the_touched_blocks() {
    let paras: Vec<String> = (0..12).map(|i| format!("paragraph {i}")).collect();
    let refs: Vec<&str> = paras.iter().map(|s| s.as_str()).collect();
    let model = seeded_model(&refs);
    let (mut h, handle) = harness_with_handle(model.clone());

    let block5_y = PAD + 5.0 * ROW;
    h.click_at(Point::new(PAD + 1.0, block5_y + 8.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    keyboard_damage_setup::isolate(&mut h, || {
        (
            model.revision(),
            model.borrow().full_text(),
            handle.caret(),
            handle.selection(),
        )
    });

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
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
    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "a caret move must damage the affected bands"
    );
    assert!(
        !has_full_widget_rect(&rects),
        "an arrow move regressed to whole-widget damage: {rects:?}"
    );
    for r in &rects {
        assert!(
            r.origin.y >= block5_y - 1.5 * ROW
                && r.origin.y + r.size.height <= block5_y + 4.0 * ROW,
            "arrow-move rect {r:?} escaped the two-block band"
        );
    }
}

#[test]
fn undo_restore_raises_whole_widget_damage() {
    let model = seeded_model(&["alpha", "beta"]);
    let mut h = harness_over(model.clone());

    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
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
    let rects = damage_rects(&h);
    assert!(
        has_full_widget_rect(&rects),
        "an undo restore re-stamps every block — damage must be whole-widget, got {rects:?}"
    );
    assert_eq!(model.borrow().full_text(), "alpha\nbeta");
}

// ── slice 17: paint-walk damage culling ─────────────────────────────

#[test]
fn typing_walks_only_the_damaged_block_band() {
    // The culling observable (CodeArea's debug_painted_lines mirror):
    // a single-block typing band must walk ~1 block, not all of them;
    // a full_damage mutation walks every visible block again.
    let probe = openapp_signals::Signal::new(0usize);
    let model = seeded_model(&["aaaa", "bbbb", "cccc", "dddd", "eeee"]);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .probe_painted_blocks(probe.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    assert_eq!(probe.peek(), 5, "the mount frame walks every block");

    // Type in block 0: the edit band covers ONE block row — the walk
    // must cull the other four (caret-sliver unions keep it ≤ 2).
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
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
    let walked = probe.peek();
    assert!(
        (1..=2).contains(&walked),
        "a one-block edit band must walk 1-2 blocks, walked {walked}"
    );
    assert!(model.borrow().full_text().contains('x'), "the edit landed");

    // A whole-widget mutation (⌘A ⌘X path bumps full_damage): every
    // block walks again.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "a";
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
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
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
    assert_eq!(
        probe.peek(),
        1,
        "after select-all delete one (merged) block remains and walks"
    );
}

#[test]
fn a_landed_spell_pass_damages_only_the_squiggled_block_band() {
    // Block 5 carries the only misspelling; every other paragraph is clean.
    let paras: Vec<String> = (0..12)
        .map(|i| {
            if i == 5 {
                format!("paragraph {i} {FLAGGED}")
            } else {
                format!("paragraph {i}")
            }
        })
        .collect();
    let refs: Vec<&str> = paras.iter().map(|s| s.as_str()).collect();
    // Mount FIRST, provider second: installing on the builder would land the
    // spans before the widget is mounted (nothing painted, nothing to damage)
    // and the pass below would then be a no-op change.
    let mut h = harness_with(seeded_model(&refs), None);

    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    {
        let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::RichDocArea>()
            .expect("root is a RichDocArea");
        // Installing on the MOUNTED widget scans immediately (synchronously —
        // no spawner is installed in this harness), so the spans land and the
        // runner damages the band it squiggled.
        area.install_spell_provider(FlagProvider);
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "a landed pass that adds a squiggle must damage the band it squiggled"
    );
    assert!(
        !has_full_widget_rect(&rects),
        "a landed spell-check pass must NOT repaint the whole editor — that is \
         what a paint-subscribed `Signal` write does, and why the runner uses \
         the partial-repaint seam instead; got {rects:?}"
    );
    let block5_y = PAD + 5.0 * ROW;
    for r in &rects {
        assert!(
            r.origin.y >= block5_y - 1.5 * ROW
                && r.origin.y + r.size.height <= block5_y + 2.5 * ROW,
            "pass-damage rect {r:?} escaped the squiggled block-5 band"
        );
    }
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
