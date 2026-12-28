//! Rust source without its function bodies, for scans that read items only.
use crate::walk::Lexed;

/// The source with every function body left empty.
///
/// A scan of modules, types, `impl` headers and method names never looks into a
/// body, and parsing the bodies is nearly all of its time. Macro calls and
/// `macro_rules!` definitions stay whole: their tokens may produce items.
pub fn without_function_bodies(source: &Lexed) -> String {
    let (text, code) = (source.original(), source.code());
    let mut out = String::with_capacity(text.len() / 4);
    // The end of the text already copied, and the start of the current header.
    let (mut copied, mut header) = (0, 0);
    // Open braces of the body or macro call being passed over.
    let mut depth = 0_usize;
    // Open parentheses and brackets of the current header.
    let mut nested = 0_usize;
    let mut body = false;
    for (at, byte) in code.bytes().enumerate() {
        match byte {
            b'{' if depth > 0 => depth += 1,
            b'}' if depth > 1 => depth -= 1,
            b'}' if depth == 1 => {
                if body {
                    copied = at;
                }
                depth = 0;
                header = at + 1;
            }
            _ if depth > 0 => {}
            b'(' | b'[' => nested += 1,
            b')' | b']' => nested = nested.saturating_sub(1),
            _ if nested > 0 => {}
            b'{' if calls_macro(&code[header..at]) => (depth, body) = (1, false),
            b'{' if crate::walk::has_word(&code[header..at], "fn") => {
                out.push_str(&text[copied..=at]);
                (depth, body) = (1, true);
            }
            b'{' | b'}' | b';' => header = at + 1,
            _ => {}
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Whether a header holds a `!` that does not open an inner attribute. One that is
/// not a macro's, as in `-> !`, only keeps a body that could have been left out.
fn calls_macro(header: &str) -> bool {
    header
        .match_indices('!')
        .any(|(at, _)| !header[..at].trim_end().ends_with('#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_function_bodies_are_left_out() {
        for (text, expected) in [
            ("fn f() { if a { b } }\nmod x;", "fn f() {}\nmod x;"),
            (
                "impl<T> A for B { type C = D; fn e(&self) -> u8 { 1 } }",
                "impl<T> A for B { type C = D; fn e(&self) -> u8 {} }",
            ),
            (
                "mod a { pub use b::{c, d}; struct E { f: fn() } fn g() { '{' } }",
                "mod a { pub use b::{c, d}; struct E { f: fn() } fn g() {} }",
            ),
            (
                "make! { fn f() { 1 } } fn g() { \"}\" }",
                "make! { fn f() { 1 } } fn g() {}",
            ),
            (
                "make!(impl Widget for A { fn f() { 1 } }); fn g() { 1 }",
                "make!(impl Widget for A { fn f() { 1 } }); fn g() {}",
            ),
            (
                "macro_rules! m { () => { fn f() { 1 } } } fn g() { 1 }",
                "macro_rules! m { () => { fn f() { 1 } } } fn g() {}",
            ),
            (
                "#![allow(dead_code)] fn f(a: [u8; { 2 }]) { a } mod x;",
                "#![allow(dead_code)] fn f(a: [u8; { 2 }]) {} mod x;",
            ),
            (
                "fn f() -> ! { loop {} } mod x;",
                "fn f() -> ! { loop {} } mod x;",
            ),
        ] {
            let source = crate::walk::lex(text).unwrap();
            assert_eq!(without_function_bodies(&source), expected);
        }
    }
}
