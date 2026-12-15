//! Byte-range repair shared by contiguous and gap-buffer composition storage.
use std::ops::Range;

fn floor(mut byte: usize, boundary: &impl Fn(usize) -> bool) -> usize {
    while byte > 0 && !boundary(byte) {
        byte -= 1;
    }
    byte
}

pub(crate) fn replacement(
    marked: Option<Range<usize>>,
    requested: Range<usize>,
    len: usize,
    boundary: impl Fn(usize) -> bool,
) -> Range<usize> {
    let range = marked.unwrap_or(requested);
    if range.start <= range.end && range.end <= len && boundary(range.start) && boundary(range.end)
    {
        range
    } else {
        let start = floor(range.start.min(len), &boundary);
        start..start
    }
}

pub(crate) fn clamp(
    range: Range<usize>,
    len: usize,
    boundary: impl Fn(usize) -> bool,
) -> Range<usize> {
    let end = floor(range.end.min(len), &boundary);
    let start = floor(range.start.min(end), &boundary);
    start..end
}

#[cfg(test)]
mod tests {
    use crate::{BytePos, GapBuffer, RichStyle, StyledString, TextModel};
    #[test]
    fn both_storages_repair_composition_ranges_and_preserve_marked_precedence() {
        // Exercise a reversed range as invalid composition input.
        let reversed = std::ops::Range { start: 9, end: 2 };
        for requested in [0..0, 1..5, 2..4, reversed, usize::MAX..usize::MAX] {
            let mut plain = GapBuffer::from("é🙂Z");
            let mut styled = StyledString::with_text("é🙂Z", RichStyle::plain());
            plain.set_composition(requested.clone(), "漢");
            styled.set_composition(requested, "漢");
            assert_eq!(plain.full_text(), styled.full_text());
            assert_eq!(plain.composition_range(), styled.composition_range());
            plain.set_composition(0..0, "x");
            styled.set_composition(0..0, "x");
            assert_eq!(plain.full_text(), styled.full_text());
            assert_eq!(plain.composition_range(), styled.composition_range());
            plain.replace(BytePos(0)..plain.len(), "a").unwrap();
            styled.replace(BytePos(0)..styled.len(), "a").unwrap();
            assert_eq!(plain.composition_range(), styled.composition_range());
        }
    }
}
