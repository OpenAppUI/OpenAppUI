//! Authored paragraph pagination and the terminating native-line split rule.

/// Constraints applied to actual shaped lines in each paginated destination.
/// Impossible constraints relax on an empty destination so source progress
/// never depends on the size of an authored keep chain or line count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParagraphPagination {
    /// Keep this paragraph's end with the following paragraph's beginning.
    pub keep_with_next: bool,
    /// Move a paragraph intact when it fits a fresh destination.
    pub keep_together: bool,
    /// Minimum lines before a split; zero normalizes to one.
    pub orphan_lines: u16,
    /// Minimum lines left after a split; zero normalizes to one.
    pub widow_lines: u16,
    /// Begin on a fresh physical page, without creating a blank leading page.
    pub page_break_before: bool,
}

impl ParagraphPagination {
    /// This value with [`Self::keep_with_next`] set to `keep_with_next`.
    #[must_use]
    pub fn with_keep_with_next(mut self, keep_with_next: bool) -> Self {
        self.keep_with_next = keep_with_next;
        self
    }

    /// This value with [`Self::keep_together`] set to `keep_together`.
    #[must_use]
    pub fn with_keep_together(mut self, keep_together: bool) -> Self {
        self.keep_together = keep_together;
        self
    }

    /// This value with [`Self::orphan_lines`] set to `orphan_lines`.
    #[must_use]
    pub fn with_orphan_lines(mut self, orphan_lines: u16) -> Self {
        self.orphan_lines = orphan_lines;
        self
    }

    /// This value with [`Self::widow_lines`] set to `widow_lines`.
    #[must_use]
    pub fn with_widow_lines(mut self, widow_lines: u16) -> Self {
        self.widow_lines = widow_lines;
        self
    }

    /// This value with [`Self::page_break_before`] set to `page_break_before`.
    #[must_use]
    pub fn with_page_break_before(mut self, page_break_before: bool) -> Self {
        self.page_break_before = page_break_before;
        self
    }
}
impl Default for ParagraphPagination {
    fn default() -> Self {
        Self {
            keep_with_next: false,
            keep_together: false,
            orphan_lines: 1,
            widow_lines: 1,
            page_break_before: false,
        }
    }
}
impl ParagraphPagination {
    /// Retain authored counts without imposing an arbitrary upper limit.
    pub fn normalized(mut self) -> Self {
        self.orphan_lines = self.orphan_lines.max(1);
        self.widow_lines = self.widow_lines.max(1);
        self
    }

    /// Select a prefix of the remaining ORIGINAL native lines. Zero requests
    /// a fresh destination. At a fresh destination an impossible pair of
    /// counts relaxes to the largest fitting prefix (or one oversized line).
    pub(crate) fn split(self, remaining: usize, fitting: usize, fresh: bool) -> usize {
        if remaining == 0 {
            return 0;
        }
        let fitting = fitting.min(remaining);
        if fitting == remaining {
            return remaining;
        }
        let policy = self.normalized();
        let legal = fitting.min(remaining.saturating_sub(usize::from(policy.widow_lines)));
        if legal >= usize::from(policy.orphan_lines) {
            legal
        } else if fresh {
            fitting.max(1)
        } else {
            0
        }
    }
}
openapp_geo::reflexive_eq!(ParagraphPagination);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_line_split_preserves_widows_and_defers_orphans() {
        let p = ParagraphPagination {
            orphan_lines: 2,
            widow_lines: 2,
            ..Default::default()
        };
        assert_eq!(p.split(5, 4, false), 3);
        assert_eq!(p.split(5, 1, false), 0);
        assert_eq!(p.split(5, 5, false), 5);
    }
    #[test]
    fn impossible_counts_and_oversized_lines_always_advance_on_fresh_destination() {
        for count in 1..20 {
            for fits in 0..=count {
                for orphan in [0, 1, 2, u16::MAX] {
                    for widow in [0, 1, 2, u16::MAX] {
                        let p = ParagraphPagination {
                            orphan_lines: orphan,
                            widow_lines: widow,
                            ..Default::default()
                        };
                        let take = p.split(count, fits, true);
                        assert!(take > 0 && take <= count);
                        assert!(take <= fits.max(1));
                    }
                }
            }
        }
    }
}
