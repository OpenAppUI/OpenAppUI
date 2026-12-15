//! **GOLDEN / BEHAVIORAL — the IME candidate-window anchor
//! ([`Runtime::publish_ime_cursor_area`], step 7) lands exactly on the caret
//! glyph across three adversarial geometries.**
//!
//! The IME dispatcher publishes a per-window "cursor area" rect (the OS docks
//! its candidate/composition window against it) via the production
//! `WidgetApp::set_ime_cursor_area_request` slot — the exact closure
//! `WindowHandle::set_ime_cursor_area` hangs off in production. If that rect
//! drifts from the on-screen caret, the candidate window floats away from where
//! the user is typing. These three goldens pin that the published rect equals
//! the caret glyph across the geometries an earlier hunt confirmed render
//! correctly:
//!
//!   1. **Multi-line `TextArea`** — caret parked on line 3 of 5; the anchor
//!      tracks the caret DOWN the lines at the shaped per-line advance.
//!   2. **Transformed `TextField`** — the field sits under a non-identity
//!      `Widget::transform()` (`Affine::translate`); the anchor folds that
//!      ancestor transform (via `map_content_rect_to_window`).
//!   3. **Adversarial text** — an astral ZWJ family sequence + a
//!      regional-indicator flag; the anchor lands at the grapheme-cluster
//!      boundary after the flag, not mid-cluster.
//!
//! ## Band-aid immunity (three independent observables per scene)
//!
//! - **Anchor == caret glyph geometry.** The published rect (captured off the
//!   production per-window IME slot) is asserted equal to
//!   `Runtime::focused_caret_window_rect_for_test()` — a SEPARATE accessor
//!   documented as "the EXACT geometry the painter draws the caret into". A
//!   drift in either producer (stale local rect, dropped scroll/transform fold,
//!   spurious offset) breaks the equality.
//! - **Real rendered caret ink.** A blink ON/OFF framebuffer flip proves actual
//!   caret pixels toggle INSIDE the published rect's band — the anchor sits on
//!   real ink, not just an agreeing helper (the shared-helper blind spot).
//! - **Structural deltas.** Per scene: the per-line advance is constant and
//!   line 3 is two advances down (multi-line); the anchor shifts by EXACTLY the
//!   known translate (transform); the caret x advances past the complex
//!   clusters (adversarial). Each delta is derived from a known input or the
//!   paragraph layout, never from the publisher under test.
//!
//! No source strings / trace proxies are asserted anywhere.
//!
//! macOS-gated: the caret-ink flip needs the real Skia raster path (the
//! `HeadlessHarness` framebuffer), matching `behav_caret_frames_its_line_pixel`.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widget --test behav_ime_candidate_anchor_goldens
//! ```

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{Affine, Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{
    PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
    Widget, WidgetApp, WidgetArena,
};
use openapp_widgets::{text_area, text_field, TextAreaHandle, TextFieldHandle};

// ── on_main singleton-worker serializer (verbatim house idiom). ────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// Rect near-equality (tight — the two producers were byte-identical in the
/// probe; the slack only absorbs `f32` size rounding).
fn rect_matches(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.05
        && (a.origin.y - b.origin.y).abs() < 0.05
        && (a.size.width - b.size.width).abs() < 0.05
        && (a.size.height - b.size.height).abs() < 0.05
}

/// The focused caret's window-logical draw rect — the SSOT geometry the painter
/// inks the caret into (a producer independent of the IME publisher).
fn oracle(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .focused_caret_window_rect_for_test()
        .expect("a caret-bearing widget is focused + laid out")
}

fn caret_visible(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .focused_caret_visible_for_test()
        .expect("a caret-bearing widget is focused")
}

fn advance_to_visible(h: &mut HeadlessHarness<WidgetApp>, want: bool) {
    for _ in 0..8 {
        if caret_visible(h) == want {
            return;
        }
        let _ = h.advance(Duration::from_millis(600));
    }
    assert_eq!(caret_visible(h), want, "caret never reached visible={want}");
}

/// Count pixels in a physical band whose max per-channel delta between two
/// framebuffers exceeds `min_delta` (the isolated caret ink) — verbatim the
/// `behav_caret_frames_its_line_pixel` idiom.
#[allow(clippy::too_many_arguments)]
fn flipped_in_band(
    fb_a: &[u8],
    fb_b: &[u8],
    pw: u32,
    px0: u32,
    px1: u32,
    py0: u32,
    py1: u32,
    min_delta: i32,
) -> u32 {
    let row = (pw as usize) * 4;
    let mut n = 0u32;
    for y in py0..py1 {
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let d = (0..3)
                .map(|c| (fb_a[o + c] as i32 - fb_b[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > min_delta {
                n += 1;
            }
        }
    }
    n
}

/// Blink the focused caret ON→OFF and assert real caret ink flips INSIDE the
/// published rect's band — the anchor sits on rendered glyph ink, not merely an
/// agreeing accessor.
fn assert_caret_ink_flips_in(h: &mut HeadlessHarness<WidgetApp>, published: Rect, scene: &str) {
    let scale = h.physical_size().0 as f32 / WIN.width;
    let pw = h.physical_size().0;
    let ph = h.physical_size().1;

    let band_half = published.size.width.max(1.0) + 2.0;
    let px0 = (((published.origin.x - band_half) * scale).floor().max(0.0)) as u32;
    let px1 =
        ((((published.origin.x + published.size.width + band_half) * scale).ceil()) as u32).min(pw);
    let py0 = (((published.origin.y) * scale).floor().max(0.0)) as u32;
    let py1 = ((((published.origin.y + published.size.height) * scale).ceil()) as u32).min(ph);

    advance_to_visible(h, true);
    let fb_on = h.framebuffer_rgba();
    if scene == "adversarial end" {
        openapp_widgets_testkit::dump::dump_with_traces(
            h,
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/style-axes-evidence/u4-b22/u4-b22-ime-on"),
            None,
        )
        .expect("captured caret-on frame evidence");
    }
    advance_to_visible(h, false);
    let fb_off = h.framebuffer_rgba();
    if scene == "adversarial end" {
        openapp_widgets_testkit::dump::dump_with_traces(
            h,
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/style-axes-evidence/u4-b22/u4-b22-ime-off"),
            None,
        )
        .expect("captured caret-off frame evidence");
    }

    let flipped = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, py0, py1, 60);
    assert!(
        flipped > 0,
        "[{scene}] no caret ink flipped inside the published IME cursor area \
         band (physical x∈[{px0},{px1}), y∈[{py0},{py1})) — the published anchor \
         {published:?} does not sit on the rendered caret glyph.",
    );
}

/// Install the production IME cursor-area capture on the MAIN window's slot.
fn install_capture(h: &mut HeadlessHarness<WidgetApp>) -> Rc<RefCell<Vec<Rect>>> {
    let published: Rc<RefCell<Vec<Rect>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = published.clone();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("registered window")
        .bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                    Rc::new(move |rect: Rect| sink.borrow_mut().push(rect));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
    published
}

/// Park the caret at `target` via a GENUINE move (first to `alt` so `target`
/// is a real caret-position edge that pokes `ime_caret_dirty`), settle, and
/// return the LAST rect the step-7 publisher pushed through the production slot.
fn move_and_capture(
    h: &mut HeadlessHarness<WidgetApp>,
    published: &Rc<RefCell<Vec<Rect>>>,
    set_pos: &dyn Fn(usize),
    alt: usize,
    target: usize,
) -> Rect {
    assert_ne!(
        alt, target,
        "fixture: alt must differ from target to force an edge"
    );
    set_pos(alt);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    published.borrow_mut().clear();
    set_pos(target);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    *published.borrow().last().unwrap_or_else(|| {
        panic!(
            "fixture/vacuity: the caret move to {target} must publish an IME \
             cursor area through the production slot (captured: {:?})",
            published.borrow()
        )
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// SCENE 1 — multi-line TextArea: the anchor tracks the caret to line 3 of 5.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn multiline_textarea_anchor_tracks_caret_to_line_three_of_five() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        install_default_text_model_registry_factory();

        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle: TextAreaHandle<EditHistory<openapp_text::GapBuffer>> = builder.handle();
        let area = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(area));
        let mut h = {
            let __w606_mount_app = app;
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

        // Click-focus (arms the blink) near the area's top-left, then seed the
        // 5-line body.
        let id = handle.widget_id().expect("area laid out");
        let ab = h.widget_bounds(id).expect("area bounds");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(ab.origin.x + 10.0, ab.origin.y + 6.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();

        let lines = [
            "line one",
            "line two",
            "line three",
            "line four",
            "line five",
        ];
        handle.set_text(&lines.join("\n"));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let total = lines.join("\n").chars().count();

        let published = install_capture(&mut h);

        // ASCII → byte offset == USV offset. Line-start USV offsets.
        let mut starts = vec![0usize];
        let mut acc = 0usize;
        for l in &lines[..lines.len() - 1] {
            acc += l.chars().count() + 1; // + '\n'
            starts.push(acc);
        }

        let cap_handle = handle.clone();
        let set_pos = move |p: usize| {
            cap_handle
                .caret()
                .expect("focused area has a caret")
                .set_position(CaretPos(p));
        };

        // Capture the published anchor at each of the 5 line starts; assert it
        // equals the caret glyph geometry every time.
        let mut anchors = Vec::new();
        for (i, &s) in starts.iter().enumerate() {
            let alt = if s == 0 { total } else { 0 };
            let rect = move_and_capture(&mut h, &published, &set_pos, alt, s);
            assert!(
                rect_matches(rect, oracle(&h)),
                "line {} (start {s}): published IME anchor {rect:?} must equal the \
                 caret glyph rect {:?}",
                i + 1,
                oracle(&h),
            );
            anchors.push(rect);
        }

        // Constant per-line advance (derived from the paragraph layout, not the
        // publisher): every gap equal, and line 3 is exactly two advances down.
        let adv = anchors[1].origin.y - anchors[0].origin.y;
        assert!(
            adv > 1.0,
            "fixture: the per-line advance must be positive (got {adv:.2})"
        );
        for w in anchors.windows(2) {
            assert!(
                (w[1].origin.y - w[0].origin.y - adv).abs() < 0.5,
                "the anchor must step by a CONSTANT per-line advance {adv:.2}; \
                 saw a {:.2} gap ({:?} → {:?})",
                w[1].origin.y - w[0].origin.y,
                w[0],
                w[1],
            );
        }
        assert!(
            (anchors[2].origin.y - anchors[0].origin.y - 2.0 * adv).abs() < 0.5,
            "the line-3 anchor must sit exactly TWO advances below line 1 \
             (line1 y={:.2}, line3 y={:.2}, advance={adv:.2})",
            anchors[0].origin.y,
            anchors[2].origin.y,
        );

        // Re-park on line 3 and prove real caret ink flips at the published
        // line-3 anchor.
        let alt = if starts[2] == 0 { total } else { 0 };
        let line3 = move_and_capture(&mut h, &published, &set_pos, alt, starts[2]);
        assert_caret_ink_flips_in(&mut h, line3, "multiline line 3");
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// SCENE 2 — transformed TextField: the anchor folds the ancestor translate.
// ═══════════════════════════════════════════════════════════════════════════

/// A structural wrapper that declares a non-identity `Widget::transform()`
/// (translate) and places its single real `TextField` child at `child_rect`.
/// The in-test analog of a production widget that folds a transform over an
/// editable child — the shape `map_content_rect_to_window` walks.
struct XformField {
    xform: Affine,
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
}

impl Renderable for XformField {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for XformField {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "XformField"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_xform = self.xform;
            openapp_widget::MappingValue::computed(move |_bounds| input_xform)
        })
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own: Size,
        _kids: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let mut children = Vec::new();
        if let Some(id) = self.child_id {
            children.push(StructuralChildPlacement::new(id, self.child_rect));
        }
        Some(StructuralPlacement::new(children))
    }
}

/// Build the wrapper→field tree under `translate(dx, dy)`, click-focus at the
/// field's ON-SCREEN (translated) position, park the caret at end of "hello",
/// and return the published anchor (asserted == the caret glyph). `dx == dy ==
/// 0` yields the identity control.
fn transformed_field_anchor(dx: f32, dy: f32) -> Rect {
    set_reduce_motion_for_test(false);
    install_default_text_model_registry_factory();

    let child_rect = openapp_geo::space::Rect::new(20.0, 30.0, 200.0, 24.0);
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        "hello".to_string(),
    )));
    let handle: TextFieldHandle<EditHistory<openapp_text::GapBuffer>> = builder.handle();
    let field = builder.build();
    let wrapper = XformField {
        xform: Affine::translate(dx, dy),
        child: Some(Box::new(field) as Box<dyn Widget>),
        child_id: None,
        child_rect,
    };
    let app = WidgetApp::new_once(move || WidgetApp::root(wrapper));
    let mut h = {
        let __w606_mount_app = app;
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

    // The committed store is offset-free; the harness's native bound already
    // folds the ancestor transform. Verify both before clicking native input.
    let id = handle.widget_id().expect("field laid out");
    let committed = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(id)
        .expect("field committed bounds");
    assert_eq!(committed.origin.x, child_rect.origin.x);
    assert_eq!(committed.origin.y, child_rect.origin.y);
    let cb = h.widget_bounds(id).expect("field native bounds");
    assert_eq!(cb.origin.x, committed.origin.x + dx);
    assert_eq!(cb.origin.y, committed.origin.y + dy);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Point::new(cb.origin.x + 5.0, cb.origin.y + cb.size.height / 2.0);
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let p: Point = __w606_input_1;

        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let published = install_capture(&mut h);
    let cap_handle = handle.clone();
    let set_pos = move |p: usize| {
        cap_handle
            .caret()
            .expect("focused field has a caret")
            .set_position(CaretPos(p));
    };
    // "hello" = 5 USV; park at end via a genuine 0→5 move.
    let rect = move_and_capture(&mut h, &published, &set_pos, 0, 5);
    assert!(
        rect_matches(rect, oracle(&h)),
        "transformed field: published IME anchor {rect:?} must equal the caret \
         glyph rect {:?}",
        oracle(&h),
    );
    assert_caret_ink_flips_in(&mut h, rect, "transformed field");
    rect
}

#[test]
fn transformed_textfield_anchor_folds_ancestor_translate() {
    on_main(|| {
        let dx = 80.0_f32;
        let dy = 50.0_f32;

        let base = transformed_field_anchor(0.0, 0.0);
        let shifted = transformed_field_anchor(dx, dy);

        // The publisher folded the ancestor translate: the anchor moved by
        // EXACTLY (dx, dy) and nothing else (same size, same glyph).
        assert!(
            (shifted.origin.x - base.origin.x - dx).abs() < 0.5
                && (shifted.origin.y - base.origin.y - dy).abs() < 0.5,
            "the transformed-field anchor must shift by exactly the ancestor \
             translate ({dx}, {dy}): identity anchor {base:?}, translated \
             anchor {shifted:?} (delta = ({:.2}, {:.2}))",
            shifted.origin.x - base.origin.x,
            shifted.origin.y - base.origin.y,
        );
        assert!(
            (shifted.size.width - base.size.width).abs() < 0.05
                && (shifted.size.height - base.size.height).abs() < 0.05,
            "the translate must not resize the caret glyph: {base:?} vs {shifted:?}",
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// SCENE 3 — adversarial text: astral ZWJ family + regional-indicator flag.
// The anchor lands at the grapheme-cluster boundary after the flag.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn adversarial_zwj_family_and_flag_anchor_at_cluster_boundary() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        install_default_text_model_registry_factory();

        // 👨‍👩‍👧 = man ZWJ woman ZWJ girl (astral + ZWJ); 🇯🇵 = JP regional-
        // indicator flag. 7 USVs that render as 2 grapheme clusters.
        let text = "👨\u{200D}👩\u{200D}👧🇯🇵";
        let usv = text.chars().count();
        assert_eq!(
            usv, 7,
            "fixture: the adversarial payload must be 7 USVs (astral ZWJ family \
             + regional-indicator flag); got {usv}",
        );

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            text.to_string(),
        )));
        let handle: TextFieldHandle<EditHistory<openapp_text::GapBuffer>> = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut h = {
            let __w606_mount_app = app;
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

        // Click-focus (arms the blink) near the field's left edge.
        let id = handle.widget_id().expect("field laid out");
        let fb = h.widget_bounds(id).expect("field bounds");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(fb.origin.x + 5.0, fb.origin.y + fb.size.height / 2.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let published = install_capture(&mut h);
        let cap_handle = handle.clone();
        let set_pos = move |p: usize| {
            cap_handle
                .caret()
                .expect("focused field has a caret")
                .set_position(CaretPos(p));
        };

        // Anchor at the start (before the family) and at the end (after the
        // flag). Both must equal the caret glyph rect.
        let start = move_and_capture(&mut h, &published, &set_pos, usv, 0);
        assert!(
            rect_matches(start, oracle(&h)),
            "start anchor {start:?} must equal caret glyph {:?}",
            oracle(&h),
        );
        let end = move_and_capture(&mut h, &published, &set_pos, 0, usv);
        assert!(
            rect_matches(end, oracle(&h)),
            "end anchor {end:?} must equal caret glyph {:?}",
            oracle(&h),
        );

        // The caret advanced RIGHTWARD past the two complex clusters — the
        // anchor sits at the post-flag cluster boundary, not collapsed at the
        // start (a mid-cluster / zero-width mismeasure would not advance).
        assert!(
            end.origin.x - start.origin.x > 20.0,
            "the end anchor must sit well to the right of the start anchor after \
             the ZWJ family + flag clusters (start x={:.2}, end x={:.2})",
            start.origin.x,
            end.origin.x,
        );

        // Real caret ink flips at the published end anchor (after the flag).
        assert_caret_ink_flips_in(&mut h, end, "adversarial end");
    });
}

#[test]
fn window_sink_rebinding_publishes_to_a_prepared_editor_without_input() {
    on_main(|| {
        use openapp_widgets_testkit::{RecordingWindowSink, WindowSinkEvent};
        set_reduce_motion_for_test(false);
        install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("prepared")))
            .auto_focus(true);
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut harness = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
        for _ in 0..3 {
            let _ = harness.tick();
        }
        let expected = oracle(&harness);
        let replacement = Rc::new(RecordingWindowSink::default());
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .bind_window_sink(replacement.clone());
        let _ = harness.tick();
        let events = replacement.events();
        assert!(
            events.contains(&WindowSinkEvent::ImeAllowed(true)),
            "replacement receives current editability at the next real frame"
        );
        assert!(
            events.contains(&WindowSinkEvent::ImePurpose(false)),
            "replacement receives current native purpose"
        );
        assert!(events.iter().any(|event| matches!(event, WindowSinkEvent::ImeCursorArea(rect) if rect_matches(*rect, expected))), "unchanged caret reaches the new bridge without a focus, model or input edge: {events:?}");
    });
}
