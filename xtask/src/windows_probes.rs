//! Windows WIN-XTASK-SMOKE: owned real HWND, successful softbuffer present and teardown.
//!
//! Each native run is a fresh bounded child because winit permits one event
//! loop per process. This smoke changes no input source, clipboard, foreground
//! ownership or global settings, and never posts keyboard/mouse input.
//!
//! # SAFETY
//!
//! Winit creates the sole HWND on this child's event-loop thread. SDK calls
//! only query that owned handle's process/thread identity or whether its numeric
//! identifier still names a window. Surface/context/window owners are released
//! on that same thread, and pumping continues through matching Destroyed plus
//! IsWindow=false before loop exit. No raw-handle mutation or foreign window
//! operation is issued; the deadline parent can terminate only its owned child.

use std::num::NonZeroU32;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

const CHILD_TIMEOUT: Duration = Duration::from_secs(12);
const PUMP_TIMEOUT: Duration = Duration::from_millis(10);
const PUMP_TICKS: u32 = 500;

/// Dispatch the existing `test-real-winit` command on Windows.
pub fn run(args: &[String]) -> i32 {
    if args == ["--windows-probe", "open_present_close"] {
        return match smoke() {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("sanity::open_present_close FAILED: {error}");
                1
            }
        };
    }
    if !args.is_empty() {
        eprintln!("usage: cargo xtask test-real-winit [--windows-probe open_present_close]");
        return 2;
    }
    let result = (|| -> Result<(), String> {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let mut child = Command::new(executable)
            .args(["test-real-winit", "--windows-probe", "open_present_close"])
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| format!("owned smoke child failed to start: {error}"))?;
        let deadline = Instant::now() + CHILD_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => return Err(format!("owned smoke child exited {status}")),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                outcome => {
                    // Only this newly spawned child is terminated. A deadline
                    // or wait error is always failure, never a smoke pass.
                    let kill = child.kill();
                    let reap = child.wait();
                    return Err(format!(
                        "owned smoke child timed out/wait failed: {outcome:?}; kill={kill:?}; reap={reap:?}"
                    ));
                }
            }
        }
    })();
    match result {
        Ok(()) => {
            println!("sanity::open_present_close PASSED");
            0
        }
        Err(error) => {
            eprintln!("sanity::open_present_close FAILED: {error}");
            1
        }
    }
}

#[derive(Default)]
struct Smoke {
    window: Option<Rc<Window>>,
    context: Option<softbuffer::Context<Rc<Window>>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    hwnd: Option<HWND>,
    window_id: Option<WindowId>,
    presented: bool,
    closing: bool,
    destroyed: bool,
    cleanup_complete: bool,
    failure: Option<String>,
}

impl Smoke {
    fn close_owned_window(&mut self) {
        // Every softbuffer owner can retain the window. Its final Rc drop
        // POSTS winit's destruction message; keep pumping until delivery.
        self.closing = true;
        self.surface.take();
        self.context.take();
        self.window.take();
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: String) {
        self.failure.get_or_insert(error);
        self.close_owned_window();
        if self.window_id.is_none() {
            // No owned window was created on this startup error path.
            event_loop.exit();
        }
    }

    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let window = Rc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("OpenApp owned Windows real-winit smoke")
                        .with_inner_size(winit::dpi::LogicalSize::new(320.0, 200.0))
                        .with_active(false)
                        .with_visible(true),
                )
                .map_err(|error| error.to_string())?,
        );
        self.window_id = Some(window.id());
        self.window = Some(window.clone());
        let raw = window
            .window_handle()
            .map_err(|error| error.to_string())?
            .as_raw();
        let RawWindowHandle::Win32(raw) = raw else {
            return Err("real winit window did not expose Win32 HWND".into());
        };
        let hwnd = HWND(raw.hwnd.get() as *mut core::ffi::c_void);
        // Retain before any fallible checks, including the original HWND for
        // post-run read-only destruction verification.
        self.hwnd = Some(hwnd);
        let mut process = 0;
        // SAFETY: read-only identity queries on the HWND just minted by this
        // owner-thread winit callback, and current process/thread identifiers;
        // the process output points to an owned u32.
        let (owner_thread, live, current_process, current_thread) = unsafe {
            (
                GetWindowThreadProcessId(hwnd, Some(&mut process)),
                IsWindow(Some(hwnd)).as_bool(),
                GetCurrentProcessId(),
                GetCurrentThreadId(),
            )
        };
        if !live || process != current_process || owner_thread != current_thread {
            return Err("HWND is not a live window of this process/owner thread".into());
        }
        let context =
            softbuffer::Context::new(window.clone()).map_err(|error| error.to_string())?;
        let surface = softbuffer::Surface::new(&context, window.clone())
            .map_err(|error| error.to_string())?;
        self.context = Some(context);
        self.surface = Some(surface);
        window.request_redraw();
        Ok(())
    }

    fn present(&mut self) -> Result<bool, String> {
        let window = self.window.as_ref().ok_or("owned window absent")?;
        let size = window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(false);
        };
        let surface = self.surface.as_mut().ok_or("owned surface absent")?;
        surface
            .resize(width, height)
            .map_err(|error| error.to_string())?;
        let mut buffer = surface.buffer_mut().map_err(|error| error.to_string())?;
        buffer.fill(0x00155f9e);
        buffer.present().map_err(|error| error.to_string())?;
        self.presented = true;
        Ok(true)
    }
}

impl ApplicationHandler for Smoke {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window_id.is_none() && self.failure.is_none() {
            if let Err(error) = self.create(event_loop) {
                self.fail(event_loop, error);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // Retain the original id independently of the released Window Rc:
        // otherwise the matching Destroyed event would be discarded.
        if self.window_id != Some(id) {
            return;
        }
        match event {
            WindowEvent::RedrawRequested if !self.closing => match self.present() {
                Ok(true) => {
                    self.close_owned_window();
                }
                Ok(false) => {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                Err(error) => self.fail(event_loop, error),
            },
            WindowEvent::CloseRequested if !self.closing => {
                self.fail(event_loop, "closed before successful present".into())
            }
            WindowEvent::Destroyed => self.destroyed = true,
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Destroyed is produced inside WM_DESTROY; the HWND may still exist
        // until its WndProc unwinds. Query only at this later pump boundary.
        if self.closing && self.destroyed {
            // SAFETY: read-only query of our retained numeric HWND; no native
            // operation is issued against it after owners have been released.
            let gone = self
                .hwnd
                .is_none_or(|hwnd| !unsafe { IsWindow(Some(hwnd)) }.as_bool());
            if gone {
                self.cleanup_complete = true;
                event_loop.exit();
            }
        }
    }
}

fn smoke() -> Result<(), String> {
    // The executable entry point owns this thread; no off-main opt-in or
    // global input state is needed for a fresh winit loop.
    let mut event_loop = EventLoop::new().map_err(|error| error.to_string())?;
    let mut app = Smoke::default();
    let mut exited = false;
    for _ in 0..PUMP_TICKS {
        if let PumpStatus::Exit(_) = event_loop.pump_app_events(Some(PUMP_TIMEOUT), &mut app) {
            exited = true;
            break;
        }
    }
    if !exited {
        app.failure
            .get_or_insert_with(|| "bounded smoke pump exhausted".into());
        app.close_owned_window();
        // A failing probe still pumps its queued destruction before returning.
        // The parent owns the final deadline if a native callback itself stalls.
        for _ in 0..100 {
            if let PumpStatus::Exit(_) = event_loop.pump_app_events(Some(PUMP_TIMEOUT), &mut app) {
                exited = true;
                break;
            }
        }
    }
    if let Some(hwnd) = app.hwnd {
        // SAFETY: read-only query of the retained numeric identifier after
        // releasing all owned window/surface/context references.
        if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err("owned HWND survived cleanup".into());
        }
    }
    if let Some(error) = app.failure {
        return Err(error);
    }
    if !exited || !app.presented || app.hwnd.is_none() || !app.destroyed || !app.cleanup_complete {
        return Err(format!(
            "smoke incomplete: loop_exit={exited}, present={}, hwnd={}, destroyed={}, cleanup={}",
            app.presented,
            app.hwnd.is_some(),
            app.destroyed,
            app.cleanup_complete
        ));
    }
    println!(
        "[windows-smoke] owned HWND created; softbuffer present succeeded; matching Destroyed observed; HWND destroyed before loop exit"
    );
    Ok(())
}
