//! Explicit documentation queries never claim production code presence.
pub fn documentation_contains(source: &str, needle: &str) -> bool {
    // The one lexer's actual comments (`xtask::walk`), delimiters included.
    let lexed = xtask::walk::lex(source).expect("source-presence input must lex");
    let comments = lexed
        .comments()
        .map(|comment| &source[comment.range])
        .collect::<Vec<_>>()
        .join(" ");
    comments
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .contains(needle)
}
