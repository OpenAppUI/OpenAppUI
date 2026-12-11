//! **w7-01b2a — a drag's preview is painted at the cursor** (card `w7-01`,
//! stage b2a).
//!
//! `DragSource::drag_preview()` was declared, documented ("the runtime falls
//! back to a translucent default preview") and implemented (Tree, the
//! drag-drop smoke example) — and NOTHING read it: the runtime never painted a
//! ghost. Ruled: the preview reaches the runtime through the drag-source
//! registration (the one door), is read ONCE at drag start into the active
//! drag, and the overlay paints it every frame at the cursor + its offset
//! (the offset mirrored under a right-to-left window) × its opacity, above
//! popups, taking no hit; a source with no preview gets the documented
//! translucent default, theme-valued and sized like the source.
//!
//! Ruled with the finding (Reorderable's lifted row already IS its in-flight
//! feedback): the door carries the typed tri-state [`DragGhost`] —
//! `Default`, `Declared(preview)`, `Own` (the source paints its own; the
//! runtime paints nothing) — through `drag_ghost()`. "No ghost" is spelled `Own` and nothing else.
//!
//! Real runtime, real input, real paint. The three paint arms are RED with
//! the exact reason on the base; the `Own` arm and the source arm arrive with
//! the ruling's API (nothing on the base to be red against) and are
//! sabotage-checked instead.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::{LayoutDirection, Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{DragGhost, DragPreview, PaintCtx, Renderable, Widget, WidgetApp};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const SOURCE: Size = Size {
    width: 120.0,
    height: 40.0,
};
/// Where the drag ends up (held, not released): an empty stretch of window.
const CURSOR: Point = Point::new(200.0, 200.0);
const TINT: Color = Color::rgb(200, 30, 40);

/// A minimal drag source: a fixed 120 × 40 leaf at the window's top start,
/// carrying `ghost`.
struct Source {
    ghost: DragGhost,
}

impl Renderable for Source {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Source {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W701b2aSource"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let size = { SOURCE };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let ghost = self.ghost;
        mount.drag_source(
            openapp_widget::DragSourceDecl::<u32>::new(|_| 7)
                .ghost(move |_: &openapp_style::Theme| ghost),
        );
    }
}

/// A window holding `source` at its top start, in `direction`, with a drag
/// from the source's middle held at [`CURSOR`].
fn dragging(ghost: DragGhost, direction: LayoutDirection) -> HeadlessHarness<WidgetApp> {
    dragging_scoped(ghost, None, direction)
}

/// [`dragging`], the source optionally under a `with_theme` scope whose
/// `selection` is `scope_selection`.
fn dragging_scoped(
    ghost: DragGhost,
    scope_selection: Option<Color>,
    direction: LayoutDirection,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        // Start-aligned, so the source keeps its 120 × 40 (a stretched column
        // child would span the window's width).
        let column = openapp_widgets::column().align(openapp_layout::AlignItems::Start);
        WidgetApp::root(match scope_selection {
            Some(selection) => column.child(openapp_widgets::with_theme(
                openapp_style::ThemeSpec::light().with_selection(selection),
                Source { ghost },
            )),
            None => column.child(Source { ghost }),
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let start = if direction == LayoutDirection::Rtl {
        Point::new(VIEW.width - SOURCE.width * 0.5, SOURCE.height * 0.5)
    } else {
        Point::new(SOURCE.width * 0.5, SOURCE.height * 0.5)
    };
    let _ = h.mouse_down(start);
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        let _ = h.mouse_move(Point::new(
            start.x + (CURSOR.x - start.x) * t,
            start.y + (CURSOR.y - start.y) * t,
        ));
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn pixel(h: &mut HeadlessHarness<WidgetApp>, at: Point) -> [u8; 3] {
    let rgba = h.framebuffer_rgba();
    let scale = ((rgba.len() / 4) as f32 / (VIEW.width * VIEW.height)).sqrt();
    let w = (VIEW.width * scale) as usize;
    let i = (((at.y * scale) as usize) * w + (at.x * scale) as usize) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

fn close(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| x.abs_diff(*y) <= tolerance)
}

/// `tint` at `alpha` over `ground`, per channel.
fn over(tint: Color, ground: [u8; 3], alpha: f32) -> [u8; 3] {
    let c = |t: u8, g: u8| (f32::from(g) + (f32::from(t) - f32::from(g)) * alpha).round() as u8;
    [
        c(tint.r(), ground[0]),
        c(tint.g(), ground[1]),
        c(tint.b(), ground[2]),
    ]
}

#[test]
fn a_declared_preview_is_painted_at_the_cursor_plus_its_offset() {
    on_main(|| {
        let mut findings = Vec::new();
        let preview = DragPreview::new(
            Size {
                width: 60.0,
                height: 24.0,
            },
            TINT,
        )
        .with_offset(Point::new(40.0, 0.0))
        .with_opacity(0.5);
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = dragging(DragGhost::Declared(preview), direction);
            let ground = pixel(&mut h, Point::new(10.0, VIEW.height - 10.0));
            // The offset is LOGICAL: mirrored under a right-to-left window.
            let dx = if direction == LayoutDirection::Rtl {
                -40.0
            } else {
                40.0
            };
            let centre = Point::new(CURSOR.x + dx, CURSOR.y);
            let mirrored = Point::new(CURSOR.x - dx, CURSOR.y);
            let want = over(TINT, ground, 0.5);
            let got = pixel(&mut h, centre);
            if !close(got, want, 8) {
                findings.push(format!(
                    "{direction:?}: the preview's centre {centre:?} paints {got:?}, \
                    want {want:?} (its tint × 0.5 over the window {ground:?})"
                ));
            }
            let away = pixel(&mut h, mirrored);
            if close(away, want, 8) {
                findings.push(format!(
                    "{direction:?}: the preview also paints at the unmirrored offset {mirrored:?}"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "a drag's declared preview is painted at the cursor + its offset:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[test]
fn a_source_without_a_preview_gets_the_translucent_default_sized_like_it() {
    on_main(|| {
        let mut h = dragging(DragGhost::Default, LayoutDirection::Ltr);
        let ground = pixel(&mut h, Point::new(10.0, VIEW.height - 10.0));
        let at = pixel(&mut h, CURSOR);
        assert!(!close(at, ground, 3),
            "a source with no preview still shows a drag in flight: the documented translucent default \
             at the cursor (the window paints {at:?} there, its ground {ground:?})");
        // Sized like the source: the default spans the source's width and
        // height around the cursor, and nothing beyond.
        let inside = [
            Point::new(CURSOR.x - SOURCE.width * 0.5 + 3.0, CURSOR.y),
            Point::new(CURSOR.x + SOURCE.width * 0.5 - 3.0, CURSOR.y),
            Point::new(CURSOR.x, CURSOR.y - SOURCE.height * 0.5 + 3.0),
            Point::new(CURSOR.x, CURSOR.y + SOURCE.height * 0.5 - 3.0),
        ];
        let outside = [
            Point::new(CURSOR.x - SOURCE.width * 0.5 - 3.0, CURSOR.y),
            Point::new(CURSOR.x + SOURCE.width * 0.5 + 3.0, CURSOR.y),
            Point::new(CURSOR.x, CURSOR.y - SOURCE.height * 0.5 - 3.0),
            Point::new(CURSOR.x, CURSOR.y + SOURCE.height * 0.5 + 3.0),
        ];
        let mut findings = Vec::new();
        for p in inside {
            if close(pixel(&mut h, p), ground, 3) {
                findings.push(format!(
                    "{p:?} (inside the source's extent around the cursor) is unpainted"
                ));
            }
        }
        for p in outside {
            if !close(pixel(&mut h, p), ground, 3) {
                findings.push(format!("{p:?} (outside the source's extent) is painted"));
            }
        }
        assert!(
            findings.is_empty(),
            "the default preview is the source's size:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[test]
fn the_preview_leaves_with_the_drop() {
    on_main(|| {
        let preview = DragPreview::new(
            Size {
                width: 60.0,
                height: 24.0,
            },
            TINT,
        )
        .with_opacity(0.5);
        let mut h = dragging(DragGhost::Declared(preview), LayoutDirection::Ltr);
        let ground = pixel(&mut h, Point::new(10.0, VIEW.height - 10.0));
        let during = pixel(&mut h, CURSOR);
        let _ = h.mouse_up(CURSOR);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = pixel(&mut h, CURSOR);
        assert!(!close(during, ground, 3) && close(after, ground, 3),
            "the preview is shown while the drag is in flight ({during:?}) and gone after the drop \
             ({after:?}; the window's ground {ground:?})");
    });
}

#[test]
fn a_source_that_paints_its_own_feedback_gets_no_ghost() {
    on_main(|| {
        let mut h = dragging(DragGhost::Own, LayoutDirection::Ltr);
        let ground = pixel(&mut h, Point::new(10.0, VIEW.height - 10.0));
        let mut findings = Vec::new();
        for p in [
            CURSOR,
            Point::new(CURSOR.x - SOURCE.width * 0.5 + 3.0, CURSOR.y),
            Point::new(CURSOR.x + SOURCE.width * 0.5 - 3.0, CURSOR.y),
        ] {
            let at = pixel(&mut h, p);
            if !close(at, ground, 3) {
                findings.push(format!(
                    "{p:?} paints {at:?} (the window's ground {ground:?})"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "a `DragGhost::Own` source paints its own in-flight feedback: the runtime \
            paints no ghost over it:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// Every `.rs` file under `dir`, recursively (no `target`).
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The text of the call opening at `open` (a `(`) through its matching `)`.
fn call_text(src: &str, open: usize) -> &str {
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open..open + i + 1];
                }
            }
            _ => {}
        }
    }
    &src[open..]
}

/// "No ghost" has ONE spelling, `DragGhost::Own`: no source in the workspace
/// builds a zero-size or zero-opacity `DragPreview` to mean it.
#[test]
fn no_source_spells_no_ghost_as_an_empty_preview() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for top in ["crates", "examples"] {
        let Ok(entries) = std::fs::read_dir(root.join(top)) else {
            continue;
        };
        for entry in entries.flatten() {
            rust_files(&entry.path().join("src"), &mut files);
        }
    }
    let squash = |t: &str| t.split_whitespace().collect::<String>();
    let mut findings = Vec::new();
    let mut seen = 0;
    for file in &files {
        let Ok(src) = std::fs::read_to_string(file) else {
            continue;
        };
        for (at, _) in src.match_indices("DragPreview::new(") {
            seen += 1;
            let open = at + "DragPreview::new".len();
            let args = squash(call_text(&src, open));
            // The builder chain that follows the constructor.
            let mut rest = open + call_text(&src, open).len();
            let mut chain = String::new();
            while let Some(next) = src[rest..].trim_start().strip_prefix('.') {
                let skipped = src.len() - next.len();
                let Some(paren) = next.find('(') else { break };
                let call = call_text(&src, skipped + paren);
                chain.push('.');
                chain.push_str(&squash(&next[..paren]));
                chain.push_str(&squash(call));
                rest = skipped + paren + call.len();
            }
            let line = src[..at].lines().count();
            let zero_size = [
                "Size::ZERO",
                "Size::default()",
                "width:0.0",
                "height:0.0",
                "width:0.",
                "height:0.",
            ]
            .iter()
            .any(|z| args.contains(z));
            let zero_opacity = [
                "with_opacity(0.0)",
                "with_opacity(0.)",
                "with_opacity(0f32)",
                "with_opacity(0.0_f32)",
            ]
            .iter()
            .any(|z| chain.contains(z));
            if zero_size || zero_opacity {
                let shown = file.strip_prefix(&root).unwrap_or(file);
                findings.push(format!(
                    "{}:{line}: `DragPreview::new{args}{chain}` — an empty preview; spell \
                    \"no ghost\" `DragGhost::Own`",
                    shown.display()
                ));
            }
        }
    }
    assert!(seen >= 3, "the scan found {seen} `DragPreview::new(` sites (Tree, the smoke example and the runtime's \
        default at least) — it is not looking at the workspace");
    assert!(
        findings.is_empty(),
        "\"no ghost\" has one spelling, `DragGhost::Own`:\n  {}",
        findings.join("\n  ")
    );
}

/// A scope's `selection`, far from the window's.
const SCOPE_SELECTION: Color = Color::rgb(20, 160, 60);

#[test]
fn a_scoped_source_gets_the_default_ghost_in_its_scopes_selection() {
    on_main(|| {
        let mut h = dragging_scoped(
            DragGhost::Default,
            Some(SCOPE_SELECTION),
            LayoutDirection::Ltr,
        );
        let ground = pixel(&mut h, Point::new(10.0, VIEW.height - 10.0));
        let want = over(
            SCOPE_SELECTION,
            ground,
            openapp_widget::drag::DEFAULT_DRAG_PREVIEW_OPACITY,
        );
        let got = pixel(&mut h, CURSOR);
        assert!(close(got, want, 8),
            "a source under a `with_theme` scope drags the default ghost in the SCOPE's selection, like every \
             other ink of the source: the ghost paints {got:?} at the cursor, want {want:?} (the scope's \
             selection {SCOPE_SELECTION:?} × the default opacity over the window {ground:?})");
    });
}
