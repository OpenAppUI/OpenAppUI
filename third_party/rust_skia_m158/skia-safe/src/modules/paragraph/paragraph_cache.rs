use crate::prelude::*;
use skia_bindings::{self as sb, skia_textlayout_ParagraphCache};
use std::fmt;

pub type ParagraphCache = Handle<skia_textlayout_ParagraphCache>;

impl NativeDrop for skia_textlayout_ParagraphCache {
    fn drop(&mut self) {
        unsafe { sb::C_ParagraphCache_destruct(self) }
    }
}

impl fmt::Debug for ParagraphCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParagraphCache").finish()
    }
}

impl ParagraphCache {
    pub fn new() -> ParagraphCache {
        ParagraphCache::from_native_c(unsafe { skia_textlayout_ParagraphCache::new() })
    }

    pub fn abandon(&mut self) {
        unsafe { self.native_mut().abandon() }
    }

    pub fn reset(&mut self) {
        unsafe { self.native_mut().reset() }
    }

    pub fn print_statistics(&mut self) {
        unsafe { self.native_mut().printStatistics() }
    }

    pub fn turn_on(&mut self, value: bool) {
        unsafe { sb::C_ParagraphCache_turnOn(self.native_mut(), value) }
    }

    pub fn count(&mut self) -> i32 {
        unsafe { sb::C_ParagraphCache_count(self.native_mut()) }
    }
}

unsafe extern "C" {
    fn C_ParagraphCache_setTotalByteLimit(
        cache: *mut skia_textlayout_ParagraphCache,
        limit: usize,
    ) -> usize;
    fn C_ParagraphCache_getTotalByteLimit(cache: *const skia_textlayout_ParagraphCache) -> usize;
    fn C_ParagraphCache_getTotalBytesUsed(cache: *const skia_textlayout_ParagraphCache) -> usize;
}

/// OpenApp: the byte limit from Skia patch 0012.
impl ParagraphCache {
    /// Limit the bytes the cached paragraphs hold; the least recently used
    /// ones are dropped to stay under it. Zero, the default, means no byte
    /// limit. A paragraph larger than the limit on its own is not cached.
    /// Returns the previous limit.
    pub fn set_total_byte_limit(&mut self, limit: usize) -> usize {
        unsafe { C_ParagraphCache_setTotalByteLimit(self.native_mut(), limit) }
    }

    /// The byte limit, zero when there is none.
    pub fn total_byte_limit(&self) -> usize {
        unsafe { C_ParagraphCache_getTotalByteLimit(self.native()) }
    }

    /// An estimate of the bytes the cached paragraphs hold.
    pub fn total_bytes_used(&self) -> usize {
        unsafe { C_ParagraphCache_getTotalBytesUsed(self.native()) }
    }
}
