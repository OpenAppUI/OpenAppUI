//! Windows PDF printing: native print settings, Windows' PDF decoder, GDI spooler.
//!
//! The panel is standalone, like the macOS backend: the service tier has no
//! `WindowId` → native window registry. A private owner lives through its nested
//! modal loop. The call returns after cancellation or spool submission; Completed
//! means EndDoc accepted the job, not that a physical printer finished it.
//! PDF decoding and bounded, one-page-at-a-time rasterization run on a dedicated
//! MTA thread. Signals and the print panel stay on the calling UI thread.
//!
//! # Safety
//!
//! Printer DCs have one owner and move to the worker only after the dialog has
//! finished; they are never accessed concurrently. Dialog memory and its private
//! HWND stay on their creating thread. Bitmap pointers borrow bounded, matching
//! BGRA buffers only for the synchronous GDI call. Every successful COM/WinRT
//! initialization is balanced on the same thread after its objects are released.

use crate::{PrintFailure, PrintOutcome, PrintService, ServiceBackendKind};
use openapp_platform::WindowId;
use openapp_signals::{ReadSignal, Signal};
use std::sync::mpsc;
use windows::core::{w, PCWSTR};
use windows::Data::Pdf::{PdfDocument, PdfPage, PdfPageRenderOptions};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{GlobalFree, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Windows system print dialog and PDF-to-printer backend.
#[derive(Default)]
pub struct WindowsPrintService;

impl WindowsPrintService {
    /// Construct the service without opening a dialog or contacting a printer.
    pub fn new() -> Self {
        Self
    }
}

impl crate::service_sealed::Sealed for WindowsPrintService {}
impl PrintService for WindowsPrintService {
    fn print_pdf(&self, pdf: &[u8], _window: Option<WindowId>) -> ReadSignal<PrintOutcome> {
        let signal = Signal::new(PrintOutcome::Pending);
        signal.set(print_with(pdf, choose_printer));
        signal.read_only()
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::WindowsPrint
    }
}

fn backend(error: impl ToString) -> PrintFailure {
    PrintFailure::Backend(error.to_string())
}

// Stored as an address so ownership can move to the spool worker. Only printer
// DCs from PrintDlgEx/CreateDC enter this type, never a thread-affine GetDC DC.
struct PrinterDc(usize);
impl PrinterDc {
    fn raw(&self) -> HDC {
        HDC(self.0 as *mut _)
    }
}
impl Drop for PrinterDc {
    fn drop(&mut self) {
        // SAFETY: unique owned printer DC; the worker has finished using it.
        unsafe {
            let _ = DeleteDC(self.raw());
        }
    }
}

struct Target {
    dc: PrinterDc,
    pages: Vec<u32>,
    // FILE: requests the spooler's file prompt; the live test supplies a private path.
    output: Option<Vec<u16>>,
}

fn load_pdf(pdf: &[u8]) -> Result<PdfDocument, PrintFailure> {
    crate::print::admit_pdf(pdf)?;
    let load = || -> windows::core::Result<PdfDocument> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(pdf)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        PdfDocument::LoadFromStreamAsync(&stream)?.join()
    };
    let document = load().map_err(|_| PrintFailure::InvalidPdf)?;
    if document.PageCount().map_err(backend)? == 0 {
        return Err(PrintFailure::InvalidPdf);
    }
    Ok(document)
}

fn print_with(
    pdf: &[u8],
    choose: impl FnOnce(u32) -> Result<Option<Target>, PrintFailure>,
) -> PrintOutcome {
    if let Err(error) = crate::print::admit_pdf(pdf) {
        return PrintOutcome::Failed(error);
    }
    let bytes = pdf.to_vec();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (target_tx, target_rx) = mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("openapp-print".into())
        .spawn(move || {
            // SAFETY: new dedicated thread, balanced by the guard after all WinRT objects drop.
            if let Err(error) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
                let _ = ready_tx.send(Err(backend(error)));
                return PrintOutcome::Cancelled;
            }
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    // SAFETY: balances the successful RoInitialize on this thread.
                    unsafe {
                        RoUninitialize();
                    }
                }
            }
            let _apartment = Apartment;
            let document = match load_pdf(&bytes) {
                Ok(document) => document,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return PrintOutcome::Cancelled;
                }
            };
            let count = document.PageCount().map_err(backend);
            if ready_tx.send(count).is_err() {
                return PrintOutcome::Cancelled;
            }
            match target_rx.recv() {
                Ok(target) => match spool(&document, target) {
                    Ok(()) => PrintOutcome::Completed,
                    Err(error) => PrintOutcome::Failed(error),
                },
                Err(_) => PrintOutcome::Cancelled,
            }
        });
    let worker = match worker {
        Ok(worker) => worker,
        Err(error) => return PrintOutcome::Failed(backend(error)),
    };
    let selection = match ready_rx.recv() {
        Ok(Ok(count)) => choose(count),
        Ok(Err(error)) => Err(error),
        Err(error) => Err(backend(error)),
    };
    let outcome = match selection {
        Ok(Some(target)) => target_tx.send(target).map_err(backend),
        Ok(None) => Ok(()),
        Err(error) => Err(error),
    };
    drop(target_tx); // cancellation also releases the worker and its decoded PDF.
    let joined = worker
        .join()
        .unwrap_or_else(|_| PrintOutcome::Failed(backend("print worker panicked")));
    outcome.map_or_else(PrintOutcome::Failed, |()| joined)
}

struct Dialog(PRINTDLGEXW);
impl Drop for Dialog {
    fn drop(&mut self) {
        // SAFETY: PrintDlgEx transfers these allocations and the DC to the caller.
        // A selected DC is taken out before drop; cancellation/error also cleans up.
        unsafe {
            if !self.0.hDC.is_invalid() {
                let _ = DeleteDC(self.0.hDC);
            }
            if !self.0.hDevMode.is_invalid() {
                let _ = GlobalFree(Some(self.0.hDevMode));
            }
            if !self.0.hDevNames.is_invalid() {
                let _ = GlobalFree(Some(self.0.hDevNames));
            }
        }
    }
}

fn choose_printer(count: u32) -> Result<Option<Target>, PrintFailure> {
    // SAFETY: initialize COM for the modal panel; changed-apartment errors are reported.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(backend)?;
    struct Owner(HWND);
    impl Drop for Owner {
        fn drop(&mut self) {
            // SAFETY: private window created on this thread, after the modal loop ends.
            unsafe {
                let _ = DestroyWindow(self.0);
                CoUninitialize();
            }
        }
    }
    // SAFETY: predefined STATIC class, no application pointers or callbacks.
    let owner = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("OpenApp printing"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    };
    let owner = match owner {
        Ok(hwnd) => Owner(hwnd),
        Err(error) => {
            // SAFETY: balances the successful CoInitializeEx when window creation fails.
            unsafe {
                CoUninitialize();
            }
            return Err(backend(error));
        }
    };
    let mut ranges = [PRINTPAGERANGE::default(); 64];
    let mut dialog = Dialog(PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner.0,
        Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION | PD_NOCURRENTPAGE,
        nMinPage: 1,
        nMaxPage: count,
        nCopies: 1,
        nMaxPageRanges: ranges.len() as u32,
        lpPageRanges: ranges.as_mut_ptr(),
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    });
    // SAFETY: valid private owner and live writable ranges; no Rust borrow crosses callbacks.
    unsafe { PrintDlgExW(&mut dialog.0) }.map_err(backend)?;
    if dialog.0.dwResultAction != PD_RESULT_PRINT {
        return Ok(None);
    }
    if dialog.0.hDC.is_invalid() {
        return Err(backend("print dialog returned no printer DC"));
    }
    let pages = selected_pages(
        count,
        dialog.0.Flags.contains(PD_PAGENUMS),
        &ranges[..(dialog.0.nPageRanges as usize).min(ranges.len())],
    )?;
    let dc = PrinterDc(dialog.0.hDC.0 as usize);
    dialog.0.hDC = HDC::default();
    Ok(Some(Target {
        dc,
        pages,
        output: dialog
            .0
            .Flags
            .contains(PD_PRINTTOFILE)
            .then(|| "FILE:".encode_utf16().chain(Some(0)).collect()),
    }))
}

fn selected_pages(
    count: u32,
    ranged: bool,
    ranges: &[PRINTPAGERANGE],
) -> Result<Vec<u32>, PrintFailure> {
    if !ranged {
        return Ok((0..count).collect());
    }
    let mut pages = std::collections::BTreeSet::new();
    for range in ranges {
        if range.nFromPage == 0 || range.nFromPage > range.nToPage || range.nToPage > count {
            return Err(backend("invalid print page range"));
        }
        pages.extend(range.nFromPage - 1..range.nToPage);
    }
    if pages.is_empty() {
        return Err(backend("empty print page range"));
    }
    Ok(pages.into_iter().collect())
}

struct Raster {
    width: u32,
    height: u32,
    pixels: windows::core::Array<u8>,
}

fn raster(page: &PdfPage) -> Result<Raster, PrintFailure> {
    let render = || -> windows::core::Result<Raster> {
        let size = page.Size()?;
        if !size.Width.is_finite()
            || !size.Height.is_finite()
            || size.Width <= 0.0
            || size.Height <= 0.0
        {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x80070057u32 as i32),
                "invalid PDF page size",
            ));
        }
        // 300 dpi, capped at 16 million pixels (64 MiB), one page resident at a time.
        let width = f64::from(size.Width) * 300.0 / 96.0;
        let height = f64::from(size.Height) * 300.0 / 96.0;
        let scale = (16_000_000.0 / (width * height)).sqrt().min(1.0);
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth((width * scale).clamp(1.0, 16384.0) as u32)?;
        options.SetDestinationHeight((height * scale).clamp(1.0, 16384.0) as u32)?;
        options.SetBackgroundColor(windows::UI::Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        })?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)?
            .join()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &BitmapTransform::new()?,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?
            .DetachPixelData()?;
        Ok(Raster {
            width: decoder.PixelWidth()?,
            height: decoder.PixelHeight()?,
            pixels,
        })
    };
    render().map_err(backend)
}

fn spool(document: &PdfDocument, target: Target) -> Result<(), PrintFailure> {
    let dc = target.dc.raw();
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: w!("OpenApp document"),
        lpszOutput: target
            .output
            .as_ref()
            .map_or(PCWSTR::null(), |path| PCWSTR(path.as_ptr())),
        ..Default::default()
    };
    // SAFETY: unique printer DC and NUL-terminated strings live through StartDocW.
    if unsafe { StartDocW(dc, &info) } <= 0 {
        return Err(backend(windows::core::Error::from_thread()));
    }
    struct Job(HDC);
    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: an unfinished started job must be aborted on every failure path.
            unsafe {
                AbortDoc(self.0);
            }
        }
    }
    let job = Job(dc);
    for index in target.pages {
        let page = document.GetPage(index).map_err(backend)?;
        let result = (|| {
            let bitmap = raster(&page)?;
            let size = page.Size().map_err(backend)?;
            // SAFETY: the owned printer DC is live and not used concurrently.
            let (width, height, dpi_x, dpi_y) = unsafe {
                (
                    GetDeviceCaps(Some(dc), HORZRES),
                    GetDeviceCaps(Some(dc), VERTRES),
                    GetDeviceCaps(Some(dc), LOGPIXELSX),
                    GetDeviceCaps(Some(dc), LOGPIXELSY),
                )
            };
            if width <= 0 || height <= 0 || dpi_x <= 0 || dpi_y <= 0 {
                return Err(backend("invalid printer page dimensions"));
            }
            let scale = (width as f64 / (size.Width as f64 * dpi_x as f64))
                .min(height as f64 / (size.Height as f64 * dpi_y as f64));
            let dw = (size.Width as f64 * dpi_x as f64 * scale).round().max(1.0) as i32;
            let dh = (size.Height as f64 * dpi_y as f64 * scale).round().max(1.0) as i32;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: bitmap.width as i32,
                    biHeight: -(bitmap.height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            if bitmap.pixels.len() != bitmap.width as usize * bitmap.height as usize * 4 {
                return Err(backend("PDF renderer returned an invalid pixel buffer"));
            }
            // SAFETY: valid DC, bounded BGRA pixels with matching top-down bitmap header.
            unsafe {
                if StartPage(dc) <= 0 {
                    return Err(backend("StartPage failed"));
                }
                let copied = StretchDIBits(
                    dc,
                    (width - dw) / 2,
                    (height - dh) / 2,
                    dw,
                    dh,
                    0,
                    0,
                    bitmap.width as i32,
                    bitmap.height as i32,
                    Some(bitmap.pixels.as_ptr().cast()),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                if copied == 0 || copied == GDI_ERROR {
                    return Err(backend("StretchDIBits failed"));
                }
                if EndPage(dc) <= 0 {
                    return Err(backend("EndPage failed"));
                }
            }
            Ok(())
        })();
        let closed = page.Close().map_err(backend);
        result?;
        closed?;
    }
    // SAFETY: all selected pages have ended; report success only on accepted submission.
    if unsafe { EndDoc(dc) } <= 0 {
        return Err(backend("EndDoc failed"));
    }
    std::mem::forget(job); // committed: do not abort the submitted job.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A real two-page PDF with differently shaped red and blue pages. Offsets
    // are calculated so the Windows parser must traverse a valid cross-reference.
    fn document_bytes() -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 144 72] /Resources <<>> /Contents 4 0 R >>".to_string(),
            stream("1 0 0 rg 0 0 144 72 re f"),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 144] /Resources <<>> /Contents 6 0 R >>".to_string(),
            stream("0 0 1 rg 0 0 72 144 re f"),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 7\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.push_str(&format!("{offset:010} 00000 n \n"));
        }
        pdf.push_str(&format!(
            "trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        ));
        pdf.into_bytes()
    }

    fn stream(commands: &str) -> String {
        format!(
            "<< /Length {} >>\nstream\n{commands}\nendstream",
            commands.len()
        )
    }

    #[test]
    fn native_identity_and_invalid_input_are_observable_without_a_dialog() {
        openapp_test_worker::on_main(|| {
            let service = crate::PlatformPrintService::new();
            assert!(service.is_available());
            assert_eq!(service.backend_kind(), ServiceBackendKind::WindowsPrint);
            for bytes in [b"".as_slice(), b"not pdf", b"%PDF-1.7\ncorrupt"] {
                assert_eq!(
                    service.print_pdf(bytes, None).get(),
                    PrintOutcome::Failed(PrintFailure::InvalidPdf)
                );
            }
        });
    }

    #[test]
    fn decoded_document_can_be_cancelled_without_creating_a_spool_job() {
        let result = print_with(&document_bytes(), |count| {
            assert_eq!(count, 2);
            Ok(None)
        });
        assert_eq!(result, PrintOutcome::Cancelled);
    }

    #[test]
    fn decoder_rejects_corrupt_pdf_before_requesting_a_printer() {
        assert_eq!(
            print_with(b"%PDF-1.4\ncorrupt", |_| panic!(
                "invalid PDF opened a panel"
            )),
            PrintOutcome::Failed(PrintFailure::InvalidPdf)
        );
    }

    #[test]
    fn ranges_are_one_based_validated_and_deduplicated() {
        let range = |from, to| PRINTPAGERANGE {
            nFromPage: from,
            nToPage: to,
        };
        assert_eq!(selected_pages(4, false, &[]).unwrap(), vec![0, 1, 2, 3]);
        assert_eq!(
            selected_pages(4, true, &[range(2, 3), range(3, 4)]).unwrap(),
            vec![1, 2, 3]
        );
        for ranges in [
            vec![],
            vec![range(0, 1)],
            vec![range(3, 2)],
            vec![range(1, 5)],
        ] {
            assert!(selected_pages(4, true, &ranges).is_err());
        }
    }

    #[test]
    fn windows_renderer_preserves_each_pages_color_and_aspect() {
        std::thread::spawn(|| {
            // SAFETY: isolated test thread; balanced after every WinRT value is dropped.
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.unwrap();
            {
                let document = load_pdf(&document_bytes()).unwrap();
                for (index, wide, expected) in [(0, true, [0, 0, 255]), (1, false, [255, 0, 0])] {
                    let page = document.GetPage(index).unwrap();
                    let rendered = raster(&page).unwrap();
                    assert_eq!(rendered.width > rendered.height, wide);
                    assert!(rendered.pixels.len() <= 64_000_000);
                    let center =
                        ((rendered.height / 2 * rendered.width + rendered.width / 2) * 4) as usize;
                    assert_eq!(&rendered.pixels[center..center + 3], &expected);
                    page.Close().unwrap();
                }
            }
            // SAFETY: balances this thread's successful RoInitialize.
            unsafe {
                RoUninitialize();
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn printer_failure_is_never_reported_as_completed() {
        assert!(
            matches!(print_with(&document_bytes(), |_| Err(backend("printer unavailable"))),
            PrintOutcome::Failed(PrintFailure::Backend(message)) if message == "printer unavailable")
        );
    }

    #[test]
    #[ignore = "interactive desktop: dismiss the system print panel with Cancel or Escape"]
    fn native_panel_cancellation_reaches_the_services_outcome_signal() {
        openapp_test_worker::on_main(|| {
            let outcome = crate::PlatformPrintService::new()
                .print_pdf(&document_bytes(), None)
                .get();
            assert_eq!(outcome, PrintOutcome::Cancelled);
        });
    }

    // This explicit live check targets only the virtual Microsoft PDF driver.
    // Run with --ignored; it never selects or submits to a physical printer.
    #[test]
    #[ignore = "requires the Windows Microsoft Print to PDF virtual printer"]
    fn native_virtual_printer_submits_selected_page_to_private_file() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("printed.pdf");
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let result = print_with(&document_bytes(), |count| {
            assert_eq!(count, 2);
            // SAFETY: static driver/device names and default driver settings.
            let dc = unsafe { CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), None, None) };
            assert!(
                !dc.is_invalid(),
                "Microsoft Print to PDF must be installed for this live check"
            );
            Ok(Some(Target {
                dc: PrinterDc(dc.0 as usize),
                pages: vec![1],
                output: Some(wide),
            }))
        });
        assert_eq!(result, PrintOutcome::Completed);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let bytes = loop {
            if let Ok(bytes) = std::fs::read(&path) {
                if bytes.ends_with(b"%%EOF\r\n") || bytes.ends_with(b"%%EOF\n") {
                    break bytes;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "spooler did not finish the output PDF"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        // Re-open the driver's actual output with the real Windows decoder and
        // verify that only the selected blue page was printed.
        std::thread::spawn(move || {
            // SAFETY: isolated test thread, balanced after the WinRT values drop.
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.unwrap();
            {
                let document = load_pdf(&bytes).unwrap();
                assert_eq!(document.PageCount().unwrap(), 1);
                let page = document.GetPage(0).unwrap();
                let image = raster(&page).unwrap();
                let center = ((image.height / 2 * image.width + image.width / 2) * 4) as usize;
                let pixel = &image.pixels[center..center + 3];
                assert!(
                    pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40,
                    "selected blue page was not preserved by the spooler: {pixel:?}"
                );
                page.Close().unwrap();
            }
            // SAFETY: balances this test thread's successful RoInitialize.
            unsafe {
                RoUninitialize();
            }
        })
        .join()
        .unwrap();
    }

    use std::os::windows::ffi::OsStrExt;
}
