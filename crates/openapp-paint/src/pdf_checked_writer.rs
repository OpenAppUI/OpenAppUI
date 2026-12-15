//! Outside PDF transport proposal. Not registered or executed.
//! skia-safe0.97.2 discards flush errors and returns no status from close.
//! The document/stream must be dropped before consuming this writer's result.
#![forbid(unsafe_code)]
use std::io::{self, ErrorKind, Write};

/// Captures the first actual transport failure even when a native callback
/// reduces it to a boolean or ignores it. Does not catch writer panics: the
/// selected SDK aborts the process when its RustWStream callback panics.
/// Output is potentially partial on failure; this is not atomic publication.
pub(crate) struct PdfCheckedWriter<W> {
    inner: W,
    first_error: Option<io::Error>,
}
impl<W: Write> PdfCheckedWriter<W> {
    pub(crate) fn new(inner: W) -> Self {
        Self {
            inner,
            first_error: None,
        }
    }
    fn unavailable(&self) -> io::Error {
        io::Error::new(
            self.first_error
                .as_ref()
                .map_or(ErrorKind::BrokenPipe, io::Error::kind),
            "PDF writer has already failed; original error retained",
        )
    }
    fn fail(&mut self, error: io::Error) -> io::Error {
        if self.first_error.is_none() {
            self.first_error = Some(error);
        }
        self.unavailable()
    }
    /// Call only after Document::close/abort/drop has released RustWStream's
    /// mutable borrow. Flush explicitly: native close has no fallible result
    /// and need not propagate a Rust flush failure. Return the original error.
    pub(crate) fn finish(mut self) -> io::Result<()> {
        if self.first_error.is_none() {
            let _ = self.flush();
        }
        match self.first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}
impl<W: Write> Write for PdfCheckedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.first_error.is_some() {
            return Err(self.unavailable());
        }
        if bytes.is_empty() {
            return Ok(0);
        }
        loop {
            match self.inner.write(bytes) {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(self.fail(error)),
                Ok(0) => {
                    return Err(self.fail(io::Error::new(
                        ErrorKind::WriteZero,
                        "PDF writer stopped before accepting nonempty output",
                    )));
                }
                Ok(count) if count > bytes.len() => {
                    return Err(self.fail(io::Error::new(
                        ErrorKind::InvalidData,
                        "PDF writer reported more bytes than supplied",
                    )));
                }
                Ok(count) => return Ok(count),
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.first_error.is_some() {
            return Err(self.unavailable());
        }
        loop {
            match self.inner.flush() {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(self.fail(error)),
                Ok(()) => return Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    enum Step {
        Count(usize),
        Error(ErrorKind),
    }
    struct Sink {
        writes: VecDeque<Step>,
        flushes: VecDeque<Option<ErrorKind>>,
        accepted: Vec<u8>,
        write_calls: usize,
        flush_calls: usize,
    }
    impl Sink {
        fn new(writes: Vec<Step>, flushes: Vec<Option<ErrorKind>>) -> Self {
            Self {
                writes: writes.into(),
                flushes: flushes.into(),
                accepted: Vec::new(),
                write_calls: 0,
                flush_calls: 0,
            }
        }
    }
    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.write_calls += 1;
            match self.writes.pop_front().unwrap_or(Step::Count(bytes.len())) {
                Step::Error(kind) => Err(io::Error::new(kind, "original transport failure")),
                Step::Count(count) => {
                    self.accepted
                        .extend_from_slice(&bytes[..count.min(bytes.len())]);
                    Ok(count)
                }
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flush_calls += 1;
            match self.flushes.pop_front().flatten() {
                Some(kind) => Err(io::Error::new(kind, "original flush failure")),
                None => Ok(()),
            }
        }
    }
    #[test]
    fn interrupted_write_and_short_writes_preserve_complete_bytes() {
        let mut sink = Sink::new(
            vec![
                Step::Error(ErrorKind::Interrupted),
                Step::Count(1),
                Step::Count(2),
            ],
            vec![],
        );
        let mut checked = PdfCheckedWriter::new(&mut sink);
        checked.write_all(b"abcdef").unwrap();
        checked.finish().unwrap();
        assert_eq!(sink.accepted, b"abcdef");
        assert_eq!(sink.write_calls, 4);
        assert_eq!(sink.flush_calls, 1);
    }
    #[test]
    fn write_zero_is_latched_even_if_native_ignores_false() {
        let mut sink = Sink::new(vec![Step::Count(0)], vec![]);
        let mut checked = PdfCheckedWriter::new(&mut sink);
        assert_eq!(
            checked.write(b"x").unwrap_err().kind(),
            ErrorKind::WriteZero
        );
        assert_eq!(checked.finish().unwrap_err().kind(), ErrorKind::WriteZero);
        assert_eq!(sink.flush_calls, 0);
    }
    #[test]
    fn first_error_is_returned_with_its_original_message() {
        let mut sink = Sink::new(vec![Step::Error(ErrorKind::PermissionDenied)], vec![]);
        let mut checked = PdfCheckedWriter::new(&mut sink);
        let _ = checked.write(b"x");
        let _ = checked.write(b"again");
        let _ = checked.flush();
        let error = checked.finish().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert_eq!(error.to_string(), "original transport failure");
        assert_eq!(sink.write_calls, 1);
        assert_eq!(sink.flush_calls, 0);
    }
    #[test]
    fn invalid_writer_count_cannot_panic_the_native_slice_loop() {
        let mut sink = Sink::new(vec![Step::Count(9)], vec![]);
        let mut checked = PdfCheckedWriter::new(&mut sink);
        assert_eq!(
            checked.write(b"x").unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(checked.finish().unwrap_err().kind(), ErrorKind::InvalidData);
    }
    #[test]
    fn swallowed_native_flush_failure_remains_observable() {
        let mut sink = Sink::new(vec![], vec![Some(ErrorKind::BrokenPipe)]);
        let mut checked = PdfCheckedWriter::new(&mut sink);
        checked.write_all(b"complete body").unwrap();
        let _ignored_by_sdk = checked.flush();
        let error = checked.finish().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::BrokenPipe);
        assert_eq!(error.to_string(), "original flush failure");
        assert_eq!(sink.flush_calls, 1);
    }
    #[test]
    fn finish_detects_a_flush_failure_without_a_native_flush_callback() {
        let mut sink = Sink::new(vec![], vec![Some(ErrorKind::Other)]);
        let checked = PdfCheckedWriter::new(&mut sink);
        assert_eq!(
            checked.finish().unwrap_err().to_string(),
            "original flush failure"
        );
    }
    #[test]
    fn interrupted_flush_is_retried() {
        let mut sink = Sink::new(vec![], vec![Some(ErrorKind::Interrupted), None]);
        PdfCheckedWriter::new(&mut sink).finish().unwrap();
        assert_eq!(sink.flush_calls, 2);
    }
    #[test]
    fn empty_write_does_not_call_transport_or_create_a_false_failure() {
        let mut sink = Sink::new(vec![Step::Count(0)], vec![]);
        let mut checked = PdfCheckedWriter::new(&mut sink);
        assert_eq!(checked.write(b"").unwrap(), 0);
        checked.finish().unwrap();
        assert_eq!(sink.write_calls, 0);
    }
}
