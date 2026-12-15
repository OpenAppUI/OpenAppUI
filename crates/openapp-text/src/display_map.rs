//! [`DisplayMap`] — the ONE model↔display byte-offset map of a text surface
//! that shows something other than its model: a case fold
//! (`Styled::text_transform`) or a password mask.
//!
//! A surface whose display differs from its model has two byte scales. Caret,
//! selection, hit-testing and the IME anchor are geometry, so they index the
//! DISPLAY (the shaped paragraph). Edits, copy, accessibility values and Find
//! are content, so they index the MODEL. Every crossing between the two goes
//! through one [`DisplayMap`], built in one pass with the display string it
//! indexes.
//!
//! The map only maps offsets. Policy stays with the widget: whether a masked
//! field copies, what its accessibility value is, where a click in it lands.

use std::fmt;

use openapp_style::TextTransform;

/// What a text surface shows in place of its model text.
///
/// `#[non_exhaustive]`: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayFold {
    /// The display is the model text verbatim.
    #[default]
    Identity,
    /// The display is the model under a case fold
    /// ([`TextTransformExt::apply`](crate::TextTransformExt::apply)).
    /// `Case(TextTransform::None)` is the identity.
    Case(TextTransform),
    /// The display is one `•` (U+2022 BULLET) per model grapheme cluster: a
    /// secure (password) field. A widget that masks shows the mask whatever
    /// its case fold is.
    Mask,
}

/// The display string of a model text under a [`DisplayFold`], and the byte
/// offset map between the two.
///
/// Built only by [`DisplayMap::new`], which produces the display string and the
/// offset table in the same pass, so a map can never index a display it did not
/// produce. It has no mutators; a changed model or fold is a new map.
///
/// Offsets snap toward zero: a model byte inside a grapheme cluster maps to the
/// display start of that cluster, and a display byte inside the glyphs one
/// cluster folded to (between the two `F`s `ﬀ` folds to) maps to the model
/// start of that cluster. So both directions always land on a boundary of the
/// other text, and the round trip of a cluster boundary is exact.
///
/// The map never exposes the model text: [`DisplayMap::display`] is the only
/// text it hands out, and its `Debug` output prints lengths, not text, so a
/// masked field's plaintext cannot leak through a log line.
///
/// ```
/// use openapp_style::TextTransform;
/// use openapp_text::{DisplayFold, DisplayMap};
///
/// let map = DisplayMap::new("straße", DisplayFold::Case(TextTransform::Uppercase));
/// assert_eq!(map.display(), "STRASSE");
/// assert_eq!(map.to_display(6), 6); // after the ß is after the SS
/// assert_eq!(map.to_model(5), 4); // between the two S is inside the ß: its start
///
/// let masked = DisplayMap::new("hunter👍🏽", DisplayFold::Mask);
/// assert_eq!(masked.display(), "•••••••"); // one bullet per cluster
/// assert!(!format!("{masked:?}").contains("hunter"));
/// ```
#[derive(Clone)]
pub struct DisplayMap {
    display: String,
    fold: DisplayFold,
    model_len: usize,
    /// Per model grapheme cluster, in order: `(model end, display end)`.
    /// Empty exactly when the display is the model text byte for byte, where
    /// every offset maps to itself.
    clusters: Vec<(usize, usize)>,
}

/// One mask glyph per model grapheme cluster.
const MASK: char = '\u{2022}';

impl DisplayMap {
    /// The display of `model` under `fold`, with its offset map.
    ///
    /// The identity (and any case fold that leaves `model` unchanged) keeps no
    /// offset table: the display string is the only allocation.
    pub fn new(model: &str, fold: DisplayFold) -> Self {
        use unicode_segmentation::UnicodeSegmentation;

        let (display, clusters) = match fold {
            DisplayFold::Mask => {
                let mut display = String::new();
                let clusters = model
                    .grapheme_indices(true)
                    .map(|(start, g)| {
                        display.push(MASK);
                        (start + g.len(), display.len())
                    })
                    .collect();
                (display, clusters)
            }
            DisplayFold::Case(transform) if transform != TextTransform::None => {
                let mut clusters = Vec::new();
                let display = crate::style::fold_case(model, transform, Some(&mut clusters));
                if display == model {
                    clusters = Vec::new();
                }
                (display, clusters)
            }
            _ => (model.to_owned(), Vec::new()),
        };
        Self {
            display,
            fold,
            model_len: model.len(),
            clusters,
        }
    }

    /// The display text: what the surface shapes and paints.
    pub fn display(&self) -> &str {
        &self.display
    }

    /// The fold this map was built with.
    pub fn fold(&self) -> DisplayFold {
        self.fold
    }

    /// `true` when the display is the model text byte for byte, so every
    /// offset maps to itself.
    pub fn is_identity(&self) -> bool {
        self.clusters.is_empty() && self.display.len() == self.model_len
    }

    /// The display byte of model byte `model_byte`: the display end of every
    /// model cluster that ends at or before it. Past the end clamps to the
    /// display length.
    pub fn to_display(&self, model_byte: usize) -> usize {
        if self.is_identity() {
            return model_byte.min(self.display.len());
        }
        let before = self
            .clusters
            .partition_point(|&(model, _)| model <= model_byte);
        before.checked_sub(1).map_or(0, |i| self.clusters[i].1)
    }

    /// The model byte of display byte `display_byte`: the model end of every
    /// cluster whose display glyphs end at or before it. Past the end clamps to
    /// the model length.
    pub fn to_model(&self, display_byte: usize) -> usize {
        if self.is_identity() {
            return display_byte.min(self.model_len);
        }
        let before = self
            .clusters
            .partition_point(|&(_, display)| display <= display_byte);
        before.checked_sub(1).map_or(0, |i| self.clusters[i].0)
    }
}

impl fmt::Debug for DisplayMap {
    /// Lengths only: neither the model text nor the display is printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DisplayMap")
            .field("fold", &self.fold)
            .field("model_len", &self.model_len)
            .field("display_len", &self.display.len())
            .field("clusters", &self.clusters.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextTransformExt;

    const FOLDS: [TextTransform; 3] = [
        TextTransform::Uppercase,
        TextTransform::Lowercase,
        TextTransform::Capitalize,
    ];

    /// Byte-length-changing folds both ways, context rules, clusters of several
    /// scalars, and a mid-word `ŉ` (which `Capitalize` must NOT split into `ʼN`).
    const CORPUS: [&str; 10] = [
        "",
        "hello world",
        "straße",
        "a\u{FB00}b",
        "\u{0149}x",
        "a\u{0149}x don't",
        "\u{0130}stanbul",
        "ΟΔΟΣ ΣΑΣ",
        "e\u{0301}clair \u{1F44D}\u{1F3FD}",
        "\u{1F1E9}\u{1F1EA} x\u{0308}yz",
    ];

    fn cluster_ends(s: &str) -> Vec<usize> {
        use unicode_segmentation::UnicodeSegmentation;
        s.grapheme_indices(true).map(|(i, g)| i + g.len()).collect()
    }

    #[test]
    fn case_display_is_the_apply_fold() {
        for model in CORPUS {
            for t in FOLDS {
                let map = DisplayMap::new(model, DisplayFold::Case(t));
                assert_eq!(map.display(), t.apply(model), "{t:?} over {model:?}");
                // `Uppercase` / `Lowercase` are exactly the std string folds.
                let std_fold =
                    openapp_style::__private::TextTransformTable::<Option<fn(&str) -> String>> {
                        none: None,
                        uppercase: Some(str::to_uppercase),
                        lowercase: Some(str::to_lowercase),
                        capitalize: None,
                    }
                    .pick(t);
                if let Some(std_fold) = std_fold {
                    assert_eq!(map.display(), std_fold(model));
                }
            }
        }
    }

    /// Every model cluster boundary maps onto a display char boundary, the
    /// display pieces between consecutive boundaries concatenate to the whole
    /// display, and each piece is exactly what the fold made of that cluster.
    #[test]
    fn cluster_boundaries_cut_the_display_the_fold_produced() {
        for model in CORPUS {
            for t in FOLDS {
                let map = DisplayMap::new(model, DisplayFold::Case(t));
                let display = map.display();
                let mut prev = (0, 0);
                let mut rebuilt = String::new();
                for end in cluster_ends(model) {
                    let d = map.to_display(end);
                    assert!(display.is_char_boundary(d), "{t:?} {model:?}: {d}");
                    assert!(d >= prev.1, "{t:?} {model:?}: offsets never run backwards");
                    assert_eq!(map.to_model(d), end, "{t:?} {model:?}: boundary round trip");
                    rebuilt.push_str(&display[prev.1..d]);
                    prev = (end, d);
                }
                assert_eq!(
                    prev.1,
                    display.len(),
                    "{t:?} {model:?}: the last cluster ends the display"
                );
                assert_eq!(rebuilt, display);
            }
        }
    }

    /// The context-dependent case: `Capitalize` over `aŉx` is `Aŉx` (3 bytes to
    /// the `x`), so after the `ŉ` is display 3, and display 3 is after the `ŉ`.
    /// Folding the `ŉ` alone gives `ʼN` (3 bytes), which put both one byte off.
    #[test]
    fn capitalize_maps_a_mid_word_cluster_in_context() {
        let map = DisplayMap::new("a\u{0149}x", DisplayFold::Case(TextTransform::Capitalize));
        assert_eq!(map.display(), "A\u{0149}x");
        assert_eq!(map.to_display(3), 3);
        assert_eq!(map.to_model(3), 3);
        assert_eq!(map.to_model(4), 4);
        // Alone, the ŉ starts its word and does split.
        let alone = DisplayMap::new("\u{0149}", DisplayFold::Case(TextTransform::Capitalize));
        assert_eq!(alone.display(), "\u{02BC}N");
    }

    #[test]
    fn inside_a_folded_cluster_snaps_toward_zero() {
        // ß → SS: display 5 sits between the two S, inside the ß cluster.
        let map = DisplayMap::new("straße", DisplayFold::Case(TextTransform::Uppercase));
        assert_eq!(map.to_model(5), 4);
        assert_eq!(map.to_model(6), 6);
        // A model byte inside a cluster (after the `e`, before its accent).
        let map = DisplayMap::new("e\u{0301}x", DisplayFold::Case(TextTransform::Uppercase));
        assert_eq!(map.to_display(1), 0);
        assert_eq!(map.to_display(3), 3);
        // Past the end clamps.
        assert_eq!(map.to_display(99), map.display().len());
        assert_eq!(map.to_model(99), "e\u{0301}x".len());
    }

    #[test]
    fn identity_and_unchanged_folds_keep_no_table() {
        for fold in [
            DisplayFold::Identity,
            DisplayFold::Case(TextTransform::None),
            DisplayFold::Case(TextTransform::Uppercase),
        ] {
            let map = DisplayMap::new("ABC 123", fold);
            assert!(map.is_identity(), "{fold:?}");
            assert_eq!(
                map.clusters.capacity(),
                0,
                "{fold:?}: no offset table allocated"
            );
            assert_eq!(map.to_display(4), 4);
            assert_eq!(map.to_model(4), 4);
        }
        assert!(!DisplayMap::new("abc", DisplayFold::Case(TextTransform::Uppercase)).is_identity());
    }

    #[test]
    fn mask_is_one_bullet_per_model_cluster() {
        let model = "ab\u{1F44D}\u{1F3FD}e\u{0301}";
        let map = DisplayMap::new(model, DisplayFold::Mask);
        assert_eq!(map.display(), "\u{2022}".repeat(4));
        assert!(!map.is_identity());
        let bullet = MASK.len_utf8();
        for (i, end) in cluster_ends(model).into_iter().enumerate() {
            assert_eq!(map.to_display(end), (i + 1) * bullet);
            assert_eq!(map.to_model((i + 1) * bullet), end);
            // Inside a bullet is inside the cluster: its model start.
            assert_eq!(map.to_model(i * bullet + 1), map.to_model(i * bullet));
        }
        assert!(DisplayMap::new("", DisplayFold::Mask).is_identity());
    }

    #[test]
    fn debug_never_prints_text() {
        let secret = "hunter2 Geheimnis";
        for fold in [
            DisplayFold::Mask,
            DisplayFold::Identity,
            DisplayFold::Case(TextTransform::Uppercase),
        ] {
            let map = DisplayMap::new(secret, fold);
            let debug = format!("{map:?} {map:#?}");
            for word in ["hunter2", "Geheimnis", "HUNTER2", "GEHEIMNIS", "\u{2022}"] {
                assert!(
                    !debug.contains(word),
                    "{fold:?}: Debug leaked {word:?}: {debug}"
                );
            }
            assert!(
                debug.contains(&secret.len().to_string()),
                "{fold:?}: lengths are printed"
            );
        }
    }
}
