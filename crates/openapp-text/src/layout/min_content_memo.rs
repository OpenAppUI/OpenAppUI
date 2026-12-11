//! Remembered answers of the styled min-content probe.
//!
//! The probe shapes a paragraph's whole text at infinite width to find its
//! widest unbreakable unit. Its answer depends on the runs (text and resolved
//! style) and the base style, never on the wrap width — but a width change
//! (a window resize) used to re-run it for every paragraph of a document.
//! An engine's fonts are fixed for its lifetime, so an entry never goes
//! stale within one engine.

use super::StyledLayoutItem;
use crate::resolved_style::ResolvedRunStyle;
use crate::style::TextStyle;

/// Entries kept before the memo starts over.
const CAPACITY: usize = 2048;

struct Entry {
    runs: Vec<(String, ResolvedRunStyle)>,
    base: TextStyle,
    width: f32,
}

#[derive(Default)]
pub(super) struct MinContentMemo {
    by_text: std::collections::HashMap<u64, Vec<Entry>>,
    len: usize,
}

/// The runs the probe shapes: every non-empty text item, in order.
fn runs(items: &[StyledLayoutItem]) -> impl Iterator<Item = (&str, &ResolvedRunStyle)> {
    items.iter().filter_map(|item| match item {
        StyledLayoutItem::Text { text, style } if !text.is_empty() => Some((text.as_str(), style)),
        _ => None,
    })
}

/// A bucket index over the run texts and their boundaries. Equal run lists
/// agree on it; the entry comparison decides.
fn text_hash(items: &[StyledLayoutItem]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (text, _) in runs(items) {
        for byte in text.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(PRIME);
        }
        // A byte no UTF-8 text contains: the run boundary.
        hash = (hash ^ 0xff).wrapping_mul(PRIME);
    }
    hash
}

impl MinContentMemo {
    /// The remembered probe answer for exactly these runs under `base`.
    pub(super) fn get(&self, items: &[StyledLayoutItem], base: &TextStyle) -> Option<f32> {
        self.by_text
            .get(&text_hash(items))?
            .iter()
            .find(|entry| {
                entry.base == *base
                    && entry
                        .runs
                        .iter()
                        .map(|(text, style)| (text.as_str(), style))
                        .eq(runs(items))
            })
            .map(|entry| entry.width)
    }

    /// Remember the probe answer for these runs under `base`.
    pub(super) fn insert(&mut self, items: &[StyledLayoutItem], base: &TextStyle, width: f32) {
        if self.len >= CAPACITY {
            self.by_text.clear();
            self.len = 0;
        }
        self.by_text
            .entry(text_hash(items))
            .or_default()
            .push(Entry {
                runs: runs(items)
                    .map(|(text, style)| (text.to_string(), style.clone()))
                    .collect(),
                base: base.clone(),
                width,
            });
        self.len += 1;
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.len
    }
}
