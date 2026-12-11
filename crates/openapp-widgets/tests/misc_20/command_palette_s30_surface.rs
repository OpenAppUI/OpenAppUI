//! WIDGETS.md §30 closure-model surface witnesses for
//! `CommandPalette<I>` (the 2026-07-07 reconciliation).
//!
//! Behavioral pins for the §30 upgrades the reconciliation landed:
//!
//! 1. **Reactive items** — `.items(Signal<Vec<I>>)` binds the CALLER's
//!    signal; a post-construction write re-ranks (the former
//!    construct-time snapshot is gone — this test FAILS on the
//!    pre-§30 body).
//! 2. **Custom `matcher`** — `Fn(&I, &str) -> Option<MatchScore>`
//!    drives both membership AND ordering (score DESC via `total_cmp`).
//! 3. **Custom `item_renderer`** — `Fn(&I, &MatchScore) -> Box<dyn
//!    Widget>` paints INTO the row rect (MockPainter op-stream pin) and
//!    receives the live `MatchScore`.
//! 4. **Default-renderer matched-char highlighting** — a fuzzy query
//!    paints per-run accent wash rects behind the matched glyphs
//!    (absent on an empty query).
//! 5. **`max_results` default 50** — ArrowDown walks the full
//!    navigable window (60 items → clamp at index 49).
//! 6. **`shortcut_palette`** — a matching chord TOGGLES visibility
//!    through the WRAPPER's handle (even while hidden); a wrong-chord
//!    KeyDown is ignored.
//! 7. **Click-select** — a left MouseUp on a painted row fires
//!    `on_select` BY VALUE through the same funnel as Enter.
//! 8. **Scrolling results viewport** — the body clamps at ~10 visible
//!    rows, the wheel advances the self-managed offset (clamped), and
//!    keyboard navigation pulls the highlight into view on paint.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Paint;
use openapp_platform::{Key, Modifiers, MouseButton, Shortcut};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{
    EventCtx, EventResult, InterceptionStack, IntrinsicSize, MeasureCtx, PaintCtx, Renderable,
    Widget,
};
use openapp_widgets::{command_palette, shortcut_palette, CommandPalette, MatchScore};

use crate::command_palette_s30_surface::common::{on_main, paint_into_mock, PaintCall};

/// Inert root so a runtime has a connected tree under the palette's popup.
struct InertRoot;
impl Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(&self, _: &MeasureCtx<'_>) -> Option<IntrinsicSize> {
        Some(IntrinsicSize::new(Size {
            width: 800.0,
            height: 600.0,
        }))
    }
    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

/// The stock Body row (the Body row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_body_row()
}

/// pads(8) + search(36) + gap(4) — the results-list top offset.
const ROWS_TOP: f32 = 48.0;

#[derive(Clone, Debug)]
struct It {
    name: String,
}
impl It {
    fn vec(n: usize) -> Vec<It> {
        (0..n)
            .map(|i| It {
                name: format!("Item {i:03}"),
            })
            .collect()
    }
}
impl std::fmt::Display for It {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// The palette body's size in the connected solve: `palette`'s popup mounted
/// over an inert root in an 800×600 window.
fn mounted_body_size(palette: CommandPalette<It>) -> Size {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
        std::num::NonZeroU64::new(92_031).unwrap(),
    ));
    let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
    rt.set_root(root);
    let _ = rt.push_popup(
        palette.__into_popup_for_test(),
        openapp_widget::OverlayOrigin::Window,
    );
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    rt.tick(
        &[],
        Size {
            width: 800.0,
            height: 600.0,
        },
        &mut painter as &mut dyn openapp_paint::Painter,
    );
    let body = rt.find(openapp_platform::query::Query::type_name("PaletteBody"));
    assert_eq!(body.len(), 1, "precondition: the palette's body is mounted");
    rt.bounds_for_test_support()
        .get(body[0])
        .expect("precondition: the body is laid out")
        .size
}

fn dispatch<W: Widget + ?Sized>(w: &W, scope: &SignalScope, event: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus);
    w.handle(&mut ctx, event)
}

// ─────────────────────────────────────────────────────────────────────
// 1. Reactive items — §30 ".items() — Re-evaluated on every query"
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 items reactivity — CommandPalette holds the CALLER's Signal<Vec<I>> directly; a post-construction write re-ranks (RED on the pre-§30 construct-time Rc snapshot)
#[test]
fn s30_items_are_reactive_after_construction() {
    on_main(|| {
        let items: Signal<Vec<It>> = Signal::new(It::vec(2));
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items.clone());
        assert_eq!(palette.filtered_for_test().len(), 2);

        // Grow the pool THROUGH THE CALLER'S HANDLE after construction.
        items.set(It::vec(5));
        assert_eq!(
            palette.filtered_for_test().len(),
            5,
            "§30 items reactivity: a post-construction write to the bound \
             Signal<Vec<I>> must be visible to the next recompute. The \
             pre-§30 body mirrored the items into a private \
             Signal<Vec<Rc<I>>> ONCE at construct time, so this read 2."
        );

        // Shrink reactively too (and the selection re-clamps).
        palette.set_selected_index_for_test(Some(4));
        items.set(It::vec(1));
        assert_eq!(palette.filtered_for_test().len(), 1);
        assert_eq!(
            palette.cursor_signal().peek(),
            Some(0),
            "selection re-clamps into the shrunk reactive pool"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// 2. Custom matcher — membership + score-driven ordering
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 matcher(Fn(&I,&str)->Option<MatchScore>) — None excludes; score orders DESC via total_cmp with original-index ASC tiebreak
#[test]
fn s30_matcher_override_filters_and_orders() {
    on_main(|| {
        let items: Signal<Vec<It>> = Signal::new(It::vec(4));
        let visible = Signal::new(true);
        // Custom matcher: exclude "Item 001"; score the rest by their
        // trailing index so the ORDER REVERSES (higher index = higher
        // score) — pins that the user's MatchScore drives ordering.
        let palette =
            CommandPalette::new(visible)
                .items(items)
                .matcher(|item: &It, _query: &str| {
                    let n: f32 = item.name.trim_start_matches("Item ").parse().unwrap();
                    if n == 1.0 {
                        None
                    } else {
                        Some(MatchScore::new(n))
                    }
                });
        // Any non-empty query routes through the matcher.
        palette.set_query_for_test(String::from("x"));
        let filtered = palette.filtered_for_test();
        assert_eq!(
            filtered,
            vec![3, 2, 0],
            "custom matcher: item 1 excluded (None); the rest ordered by \
             the closure's score DESC (3, 2, 0)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// 3. Custom item_renderer — paints into the row rect with the live score
// ─────────────────────────────────────────────────────────────────────

/// Marker row widget the custom renderer returns: fills its bounds with
/// a recognizable color so the MockPainter op-stream pins the render.
struct MarkerRow;
const MARKER: openapp_paint::Color = openapp_paint::Color::rgba(0x12, 0x34, 0x56, 0xFF);
impl Renderable for MarkerRow {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(MARKER));
    }
}
impl Widget for MarkerRow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn intrinsic_size(&self, _: &MeasureCtx<'_>) -> Option<IntrinsicSize> {
        Some(IntrinsicSize::new(Size::default()))
    }

    fn type_name(&self) -> &'static str {
        "MarkerRow"
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 item_renderer(Fn(&I,&MatchScore)->Box<dyn Widget>) — the returned widget paints INTO the row rect (MockPainter FillRect pin) and receives the ACTIVE matcher's MatchScore (matched_indices observed)
#[test]
fn s30_item_renderer_paints_custom_widget_with_live_score() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let seen_indices: Rc<RefCell<Vec<Vec<usize>>>> = Rc::new(RefCell::new(Vec::new()));
            let seen = seen_indices.clone();
            // w6-05b2-ii — the custom rows are MOUNTED nodes under the open
            // palette's results host: mount the palette in the production
            // runtime (built in the app's build session, as an app builds
            // it) and read the runtime's paint.
            let app = openapp_widget::WidgetApp::new(move || {
                let seen = seen.clone();
                let palette = CommandPalette::new(Signal::new(true)).items(Signal::new(It::vec(3))).item_renderer(
                    move |_item: &It, score: &MatchScore| {
                        seen.borrow_mut().push(score.matched_indices.clone());
                        Box::new(MarkerRow) as Box<dyn Widget>
                    },
                );
                // Fuzzy query so the default matcher produces real
                // matched_indices for the renderer to observe.
                palette.set_query_for_test(String::from("item"));
                openapp_widget::WidgetApp::root(openapp_widgets::column().child(palette))
            });
            let mut harness = openapp_widgets_testkit::MountSpec::new(Size { width: 800.0, height: 600.0 })
                .unpainted()
                .install(app);
            { let __w606_frame_count: u64 = 3; let _ = harness.now(); for _ in 0..__w606_frame_count { let _ = harness.tick(); } };
            let window = harness.window_id();
            let runtime = harness.app_mut().runtime_mut(window).expect("the app's runtime");
            runtime.mark_root_paint_dirty_window_scoped();
            let mut mock = common::MockPainter::new();
            runtime.paint(&mut mock);
            // The marker fill proves the custom widget painted in place
            // of the default text row.
            let marker_fills = mock
                .calls
                .iter()
                .filter(|c| {
                    matches!(c, PaintCall::FillRect { paint: Paint::Solid(col), .. } if *col == MARKER)
                })
                .count();
            assert_eq!(
                marker_fills, 3,
                "item_renderer's widget must paint once per visible row \
                 (3 rows) — found {marker_fills} marker fills (renderer ran {} times)",
                seen_indices.borrow().len()
            );
            // The renderer received the ACTIVE matcher's scores — the
            // default fuzzy matcher matched "item" into every label, so
            // every observed MatchScore carries 4 matched char indices.
            let seen = seen_indices.borrow();
            assert_eq!(seen.len(), 3, "renderer invoked once per row — at its mount, not per paint");
            for indices in seen.iter() {
                assert_eq!(
                    indices.len(),
                    4,
                    "each row's MatchScore.matched_indices carries one \
                     entry per query char (\"item\" = 4); got {indices:?}"
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// 4. Default renderer highlights matched chars
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 "Matched-character highlighting in default item renderer" — a fuzzy query paints narrow accent-wash FillRects inside the row band (absent on the empty query, whose MatchScore carries no matched_indices)
#[test]
fn s30_default_renderer_highlights_matched_chars() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<It>> = Signal::new(It::vec(2));
            let visible = Signal::new(true);
            let palette = CommandPalette::new(visible).items(items);
            let body = palette.body();

            // Count narrow fills inside the rows band — the matched-char
            // wash rects are glyph-run-sized (a fraction of the 576px row
            // width); the selection highlight and row chrome are
            // full-width, so a `< 100px` width discriminates.
            // The body's canvas: a twin palette's mounted size (the query
            // does not change it — both items match both queries).
            let size = mounted_body_size(
                CommandPalette::new(Signal::new(true)).items(Signal::new(It::vec(2))),
            );
            let narrow_row_fills = |query: &str| -> usize {
                palette.set_query_for_test(String::from(query));
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size,
                };
                let mock = paint_into_mock(body, bounds);
                mock.calls
                    .iter()
                    .filter(|c| {
                        matches!(c, PaintCall::FillRect { rect, .. }
                            if rect.origin.y >= ROWS_TOP
                                && rect.size.width < 100.0
                                && rect.size.height <= row_height())
                    })
                    .count()
            };

            let with_empty_query = narrow_row_fills("");
            let with_match = narrow_row_fills("item");
            assert!(
                with_match > with_empty_query,
                "a fuzzy query must paint matched-char accent wash rects \
                 behind the matched glyphs (narrow row-band fills: query \
                 \"item\" -> {with_match}, empty query -> \
                 {with_empty_query}). §30 default behavior: \
                 'Matched-character highlighting in default item renderer'."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// 5. max_results default 50
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 max_results default 50 — ArrowDown over 60 items clamps the selection at index 49 (min(60, 50) - 1)
#[test]
fn s30_max_results_defaults_to_50() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<It>> = Signal::new(It::vec(60));
            let visible = Signal::new(true);
            let palette = CommandPalette::new(visible).items(items);
            palette.filtered_for_test();
            let body = palette.body();
            for _ in 0..70 {
                dispatch(body, &scope, &{
                    let __w606_input_0 = Key::ArrowDown;
                    let __w606_input_1 = Modifiers::default();
                    let key: Key = __w606_input_0;
                    let modifiers: Modifiers = __w606_input_1;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers,
                        repeat: false,
                    }
                    .build()
                });
            }
            assert_eq!(
                palette.cursor_signal().peek(),
                Some(49),
                "§30 default max_results = 50: 70 ArrowDowns over 60 items \
                 must clamp at index 49 (min(60, 50) - 1). A default of 10 \
                 clamps at 9; a full-count clamp lands at 59."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// 6. shortcut_palette toggles on the chord
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 shortcut_palette — a matching KeyDown through the WRAPPER's handle toggles visible (open when hidden, close+reset when showing); a wrong-chord KeyDown is Ignored while hidden
#[test]
fn s30_shortcut_palette_toggles_visibility() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<It>> = Signal::new(It::vec(3));
            let visible = Signal::new(false);
            let palette = shortcut_palette(
                Shortcut::new(Modifiers::CMD, Key::Character("p".to_string())),
                command_palette(visible.clone()).items(items),
            );

            let cmd_p = {
                let __w606_input_0 = Key::Character("p".to_string());
                let __w606_input_1 = Modifiers::CMD;
                let key: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build()
            };
            // Hidden + matching chord -> opens.
            assert_eq!(dispatch(&palette, &scope, &cmd_p), EventResult::Handled);
            assert!(visible.peek(), "Cmd+P opens the hidden palette");

            // Open + matching chord -> closes (toggle) + resets query.
            palette.set_query_for_test(String::from("stale"));
            assert_eq!(dispatch(&palette, &scope, &cmd_p), EventResult::Handled);
            assert!(!visible.peek(), "Cmd+P toggles the open palette closed");
            assert!(
                palette.query_signal().peek().is_empty(),
                "toggle-close resets the query"
            );

            // Hidden + WRONG chord (bare 'p', no modifiers) -> ignored,
            // stays hidden (the body's own arms short-circuit on
            // !visible).
            let bare_p = {
                let __w606_input_0 = Key::Character("p".to_string());
                let __w606_input_1 = Modifiers::default();
                let key: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build()
            };
            assert_eq!(
                dispatch(&palette, &scope, &bare_p),
                EventResult::Ignored,
                "a bare 'p' (no modifiers) must not match the Cmd+P chord"
            );
            assert!(!visible.peek());

            // Auto-repeat fires must not strobe the palette.
            let repeat = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("p".to_string()),
                modifiers: Modifiers::CMD,
                repeat: true,
            }
            .build();
            assert_eq!(
                dispatch(&palette, &scope, &repeat),
                EventResult::Ignored,
                "auto-repeat chord fires are ignored"
            );
            assert!(!visible.peek());
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// 7. Click-select — §30 "Called when the user picks an item (Enter / click)"
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 click-select — a left MouseUp inside a painted row's recorded bounds fires on_select BY VALUE through the same select_visual funnel as Enter, then closes
#[test]
fn s30_click_selects_row_by_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<It>> = Signal::new(It::vec(3));
            let visible = Signal::new(true);
            let chosen: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
            let chosen_cb = chosen.clone();
            let palette = CommandPalette::new(visible.clone()).items(items);
            let _sub_palette_activated = palette.activated().subscribe(move |item: &It| {
                // Owner ruling #1: the subscriber borrows the fired payload.
                *chosen_cb.borrow_mut() = Some(item.name.clone());
            });
            palette.filtered_for_test();
            // Card `w6-05b1` RE-POINT (not a weakening): the palette's rows are
            // an ITEM HOST — the runtime resolves the row under the pointer, so
            // the click goes through a runtime holding the palette's real popup
            // (a pointer moves to the row, then presses and releases on it).
            openapp_text::install_default_text_model_registry_factory();
            let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
                std::num::NonZeroU64::new(92_030).unwrap(),
            ));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let _ = rt.push_popup(
                palette.__into_popup_for_test(),
                openapp_widget::OverlayOrigin::Window,
            );
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            rt.tick(
                &[],
                Size {
                    width: 800.0,
                    height: 600.0,
                },
                &mut painter as &mut dyn openapp_paint::Painter,
            );
            let body = rt.find(openapp_platform::query::Query::type_name("PaletteBody"));
            assert_eq!(body.len(), 1, "precondition: the palette's body is mounted");
            let bounds = rt
                .bounds_for_test_support()
                .get(body[0])
                .expect("precondition: the body is laid out");
            // Click the SECOND row (row band starts at ROWS_TOP).
            let at = openapp_geo::space::Point::new(
                bounds.origin.x + 300.0,
                bounds.origin.y + ROWS_TOP + row_height() + row_height() * 0.5,
            );
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let r = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(r, EventResult::Handled, "row click handled");
            SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                chosen.borrow().as_deref(),
                Some("Item 001"),
                "clicking the second row fires on_select with THAT item \
                 (by value)"
            );
            assert!(!visible.peek(), "click-select closes the palette");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// 8. Scrolling results viewport
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=§30 scrolling results — the body clamps at ~10 visible rows; the wheel advances the self-managed clamped offset; keyboard navigation pulls the highlight into view on the next paint
#[test]
fn s30_results_viewport_scrolls_and_follows_keyboard() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<It>> = Signal::new(It::vec(30));
            let visible = Signal::new(true);
            let palette = CommandPalette::new(visible).items(items);
            palette.filtered_for_test();
            let body = palette.body();

            // The connected solve clamps the body at the ~10-row viewport,
            // NOT the full 30-row extent (a mounted twin of this palette).
            let size = mounted_body_size(
                CommandPalette::new(Signal::new(true)).items(Signal::new(It::vec(30))),
            );
            let ten_row_height = ROWS_TOP + 10.0 * row_height() + 8.0;
            assert!(
                (size.height - ten_row_height).abs() < 0.5,
                "30 results clamp to the 10-row viewport ({ten_row_height}px), got {size:?}"
            );
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size,
            };
            // The runtime's preparation pass publishes the viewport + content
            // extents the wheel clamp and the highlight-into-view reveal read
            // (w3-01 item 1 moved them out of the paint body).
            common::refresh_widget_geometry(body, bounds);
            let _ = paint_into_mock(body, bounds);

            // Wheel scroll advances the clamped offset — through the real
            // runtime (w5-14a: the results list is a declared scroll viewport
            // the runtime drives), on a mounted, open palette.
            {
                // w7-18a: the selection goes out read-only; the fixture seeds
                // it after the mount through the detached test writer.
                type Slot = (
                    openapp_signals::ReadSignal<Option<usize>>,
                    Box<dyn Fn(Option<usize>)>,
                );
                let selected_slot: Rc<RefCell<Option<Slot>>> = Rc::default();
                let selected_sink = Rc::clone(&selected_slot);
                let mut h = common::mount(
                    Size {
                        width: 800.0,
                        height: 600.0,
                    },
                    move || {
                        let palette =
                            CommandPalette::new(Signal::new(true)).items(Signal::new(It::vec(30)));
                        *selected_sink.borrow_mut() = Some((
                            palette.cursor_signal(),
                            Box::new(palette.selected_index_writer_for_test()),
                        ));
                        openapp_widgets::column().child(palette)
                    },
                );
                let (_selected, set_selected) = selected_slot
                    .borrow_mut()
                    .take()
                    .expect("the palette was built");
                // The open palette's body is a fresh instance per open: read the
                // MOUNTED one.
                let (list_id, list) = {
                    let rt = h
                        .app()
                        .runtime(openapp_platform::WindowId::MAIN)
                        .expect("MAIN runtime");
                    rt.bounds_snapshot_for_test()
                        .into_iter()
                        .find(|(id, _)| {
                            rt.arena().get(*id).map(|w| w.type_name()) == Some("PaletteBody")
                        })
                        .expect("the palette body is open")
                };
                let offset = |h: &openapp_platform::headless::HeadlessHarness<
                    openapp_widget::WidgetApp,
                >| {
                    let rt = h
                        .app()
                        .runtime(openapp_platform::WindowId::MAIN)
                        .expect("MAIN runtime");
                    let arena = rt.arena();
                    rt.find(
                        openapp_platform::query::Query::of::<openapp_widgets::PaletteBody<It>>()
                            .in_subtree(list_id),
                    )
                    .first()
                    .and_then(|id| arena.get(*id))
                    .and_then(|widget| {
                        (widget as &dyn std::any::Any)
                            .downcast_ref::<openapp_widgets::PaletteBody<It>>()
                    })
                    .expect("the mounted palette body")
                    .scroll_offset_for_test()
                };
                let over = openapp_geo::Point::new(
                    list.origin.x + list.size.width * 0.5,
                    list.origin.y + list.size.height * 0.6,
                );
                assert_eq!(
                    common::wheel(&mut h, over, 0.0, 100.0),
                    EventResult::Handled
                );
                let after_wheel = offset(&h);
                assert!(
                    after_wheel > 0.0,
                    "wheel scroll must advance the results offset (got {after_wheel})"
                );
                // Over-scroll clamps at content - viewport = 30 rows - 10 rows
                // .
                let _ = common::wheel(&mut h, over, 0.0, 100_000.0);
                let clamped = offset(&h);
                let max = 20.0 * row_height();
                assert!(
                    (clamped - max).abs() < 0.5,
                    "offset clamps at content_h - viewport_h ({max}), got {clamped}"
                );

                // Keyboard navigation pulls the highlight into view in the key's
                // frame — the selected row is the declaration's `follow`, revealed
                // at the engine's commit (w7-15b; was a reveal effect at the next
                // flush, measured on a detached body). Walk down from the top
                // (sel 0 -> 14): row 14 lands inside the 10-row window.
                set_selected(Some(0));
                h.tick_until_idle();
                for _ in 0..14 {
                    let _ = h.press_key(Key::ArrowDown);
                }
                h.tick_until_idle();
                // Row 14 inside the 10-row window — [15 − 10, 14] rows.
                let down_view = offset(&h);
                let (lo, hi) = (5.0 * row_height(), 14.0 * row_height());
                assert!(
                    (lo..=hi).contains(&down_view),
                    "after walking the highlight to row 14, paint must scroll \
                     it into the viewport (offset in [{lo}, {hi}]), got {down_view}"
                );
                // And walking back to the top pulls the viewport back up.
                set_selected(Some(0));
                h.tick_until_idle();
                let after_into_view = offset(&h);
                assert!(
                    after_into_view < 1.0,
                    "highlight-into-view must scroll the viewport back to the \
                     selected top row (offset -> 0), got {after_into_view}"
                );
            }
        });
    });
}
