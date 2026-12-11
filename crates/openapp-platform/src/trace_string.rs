//! Quoted strings shared by the input and IME trace formats.

fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('u') => {
                if chars.next() != Some('{') {
                    return Err(format!("malformed \\u escape in {s:?}"));
                }
                let hex: String = chars.by_ref().take_while(|&c| c != '}').collect();
                let scalar = u32::from_str_radix(&hex, 16)
                    .map_err(|e| format!("bad \\u{{{hex}}} in {s:?}: {e}"))?;
                out.push(
                    char::from_u32(scalar).ok_or_else(|| format!("invalid scalar \\u{{{hex}}}"))?,
                );
            }
            other => return Err(format!("unknown escape \\{other:?} in {s:?}")),
        }
    }
    Ok(out)
}

/// Split a leading-quoted string off `tail`: `tail` must start with `"`; the
/// closing quote is the first `"` not preceded by an odd run of `\`. Returns
/// the unescaped text and the trimmed remainder.
pub(crate) fn split_quoted(tail: &str) -> Result<(String, &str), String> {
    let inner = tail
        .strip_prefix('"')
        .ok_or_else(|| format!("expected quoted text in {tail:?}"))?;
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let backslashes = inner[..i].bytes().rev().take_while(|&b| b == b'\\').count();
            if backslashes % 2 == 0 {
                return Ok((unescape(&inner[..i])?, inner[i + 1..].trim()));
            }
        }
        i += 1;
    }
    Err(format!("unterminated quote in {tail:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trace_debug_escapes_round_trip_with_a_trimmed_remainder() {
        for text in ["", "é日", "\0\n\r\t", "quote\"slash\\'", "\u{7}\u{200b}"] {
            let encoded = format!("\"{}\"  suffix ", text.escape_debug());
            assert_eq!(split_quoted(&encoded).unwrap(), (text.to_owned(), "suffix"));
        }
    }
    #[test]
    fn malformed_quotes_and_escapes_are_rejected() {
        for text in [
            "unquoted",
            "\"unterminated",
            r#""\q""#,
            r#""\u{110000}""#,
            r#""\u{}""#,
            "\"dangling\\",
        ] {
            assert!(split_quoted(text).is_err(), "{text:?}");
        }
    }
}
