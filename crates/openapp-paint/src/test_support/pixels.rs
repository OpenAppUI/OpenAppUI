//! Representation-specific pixel operations for downstream test fixtures.
//! No alpha conversion or native-byte-order reinterpretation occurs here.

/// Count numeric u32 words satisfying the predicate, with no byte-order or
/// alpha interpretation. An empty slice yields zero; each word is tested once.
pub fn count_words_matching(words: &[u32], predicate: impl Fn(u32) -> bool) -> usize {
    words.iter().filter(|word| predicate(**word)).count()
}
