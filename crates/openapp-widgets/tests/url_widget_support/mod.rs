//! Shared hermetic helpers for the phase7.4 C6 `Url`-image widget-integration
//! framedump witnesses (`Image` + Avatar × the C5 loader).
//!
//! All helpers are R4-hermetic — `file://` temp fixtures + an injected
//! [`openapp_net::HttpClient`] (zero sockets, no external host EVER). The pixel
//! readback reuses the live openapp-widgets painted-pixel idiom
//! (`v22_avatar_painted_pixel.rs` / `v22_image_widget_painted_pixel.rs`):
//! `build_test_painter` → `Renderable::paint` → `drain_test_painter` →
//! `Surface::read_pixels`. That is REAL rendered pixels off a Skia raster
//! surface (the framedump bar), not paint-call mocks.
//!
//! # Threading discipline
//!
//! Every witness body runs through [`on_main`] (a process-singleton worker
//! thread), the same P1.1 / P1.3 / P1.5 pattern C5's `loader_support` uses: the
//! `openapp-signals` runtime captures a process-global `ThreadId` at first
//! touch, the `url_image_loader` registry is a `thread_local!`, and
//! `install_spawner` records the caller thread — so the paint, the arrival
//! drain, and the `Signal` ops MUST all run on one consistent thread regardless

//! of how the test runner threads each `#[test]`.

use std::num::NonZeroU64;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_net::{HttpClient, NetError, Request, Response};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, WidgetArena};

// ─── Singleton worker thread (P1.1 / P1.3 / P1.5 pattern) ──────────────

/// Run `f` on the process-singleton worker thread and propagate panics back.
///
/// Every C6 witness body touches the `openapp-signals` runtime (through the
/// loader's `Signal::new_process_global` / `get` / `set`) and installs an
/// `openapp-async` spawner, so it MUST run here to keep the runtime `ThreadId`,
/// the loader `thread_local!` registry, and the spawner slot on one thread.
pub use openapp_widgets_testkit::on_main;

// ─── Injected HttpClient (no sockets) ──────────────────────────────────

type Responder = Box<dyn Fn(&Request) -> Result<Response, NetError> + Send + Sync>;

/// A test [`HttpClient`] that dispatches each request through a closure and
/// counts every `execute` through a shared `Arc<AtomicUsize>` — the
/// band-aid-immune per-frame-refetch observable (a real atomic on the injected
/// client, not a return value or a trace proxy).
pub struct FakeClient {
    responder: Responder,
    calls: Arc<AtomicUsize>,
}

impl FakeClient {
    pub fn new(
        calls: Arc<AtomicUsize>,
        responder: impl Fn(&Request) -> Result<Response, NetError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            responder: Box::new(responder),
            calls,
        }
    }
}

impl HttpClient for FakeClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        (self.responder)(request)
    }
}

/// Install a counting [`FakeClient`] driven by `responder`, returning the shared
/// execute-count so the witness can assert on it. Process-global,
/// first-install-wins (`install_http_client`) — call ONCE per test process.
pub fn install_fake_client(
    responder: impl Fn(&Request) -> Result<Response, NetError> + Send + Sync + 'static,
) -> Arc<AtomicUsize> {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = FakeClient::new(Arc::clone(&calls), responder);
    let _ = openapp_net::install_http_client(Arc::new(client));
    calls
}

/// A `200 OK` response carrying `body`.
pub fn ok_body(body: Vec<u8>) -> Result<Response, NetError> {
    Ok(Response::new(200, Vec::new(), body))
}

// ─── file:// temp fixtures ─────────────────────────────────────────────

/// A magenta pixel in the crate's n32-premul RGBA readback convention.
pub const MAGENTA: (u8, u8, u8, u8) = (255, 0, 255, 255);

/// Write a `w`×`h` solid-magenta PNG to `dir/name` and return its `file://`
/// URL. Magenta (`R=255, G=0, B=255`) is the deterministic sentinel the
/// painted-pixel witnesses assert on (it is never produced by the
/// deterministic-color-from-name Avatar background at S=60%/L=45%).
pub fn write_magenta_png(dir: &Path, name: &str, w: u32, h: u32) -> url::Url {
    let bytes = openapp_paint::test_support::fixtures::sample_png_bytes(w, h, [255, 0, 255, 255]);
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write temp magenta png");
    url::Url::from_file_path(&path).expect("temp png path is absolute")
}

// ─── Real-pixel render + readback (the v22 idiom) ──────────────────────

/// `true` iff `px` is the magenta fixture color (with an anti-alias slack on
/// the green channel — magenta is `G≈0`, and no Avatar background hue lands
/// there).
pub fn is_magenta(px: (u8, u8, u8, u8)) -> bool {
    px.0 == 255 && px.1 < 50 && px.2 == 255
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    // n32 premul is BGRA on Apple → return RGBA.
    (buf[2], buf[1], buf[0], buf[3])
}

fn paint_to_surface(
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
    surface_w: i32,
    surface_h: i32,
) -> skia_safe::Surface {
    // A detached frame still owes the runtime's signal-flush phase after the
    // caller drains async completions. Painting is deliberately read-only.
    openapp_signals::SignalRuntime::flush();
    // The reconciler's style resolve is where a URL source starts its fetch
    // (`ImageWidget::layout_style_resolved`); a detached frame runs it once
    // before painting.
    let _ = w.layout_style_resolved(&ComputedStyle::root_default());
    let info = skia_safe::ImageInfo::new_n32_premul((surface_w, surface_h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: surface_w as f32,
                height: surface_h as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    w.paint(&mut ctx, bounds);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Paint `w` into a fresh `surface_w`×`surface_h` Skia raster surface and read
/// the pixel at the center of `bounds`. REAL rendered pixels off the runtime
/// paint path — the framedump bar.
pub fn paint_and_read_center(
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
    surface_w: i32,
    surface_h: i32,
) -> (u8, u8, u8, u8) {
    let mut surface = paint_to_surface(w, bounds, surface_w, surface_h);
    let cx = (bounds.origin.x + bounds.size.width / 2.0) as i32;
    let cy = (bounds.origin.y + bounds.size.height / 2.0) as i32;
    read_pixel(&mut surface, cx, cy)
}

/// Paint `w` and read back the WHOLE surface as an RGBA byte buffer (BGRA on the
/// Skia n32 surface — returned raw; only used for byte-exact frame equality, so
/// the channel order is irrelevant). A `Send` value so it can cross back out of
/// [`on_main`].
pub fn paint_full_rgba(
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
    surface_w: i32,
    surface_h: i32,
) -> Vec<u8> {
    let mut surface = paint_to_surface(w, bounds, surface_w, surface_h);
    let info = skia_safe::ImageInfo::new_n32_premul((surface_w, surface_h), None);
    let row_bytes = (surface_w as usize) * 4;
    let mut buf = vec![0u8; row_bytes * (surface_h as usize)];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "full-surface read_pixels failed");
    buf
}

/// Framedump escape hatch for the mandated human LOOK
/// (`feedback_ui_verify_via_framedump`). When `OPENAPP_C6_FRAMEDUMP` names a
/// directory, paint `w` and write `<dir>/<name>.png` — a no-op otherwise so
/// normal CI runs write nothing.
pub fn maybe_dump(
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
    surface_w: i32,
    surface_h: i32,
    name: &str,
) {
    let Ok(dir) = std::env::var("OPENAPP_C6_FRAMEDUMP") else {
        return;
    };
    let mut surface = paint_to_surface(w, bounds, surface_w, surface_h);
    let snapshot = surface.image_snapshot();
    let data = snapshot
        .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
        .expect("encode framedump png");
    let path = Path::new(&dir).join(format!("{name}.png"));
    std::fs::write(&path, data.as_bytes()).expect("write framedump png");
}
