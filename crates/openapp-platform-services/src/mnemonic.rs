//! Shared menu-label ampersand escaping and Unicode mnemonic positions.
/// Display text and the first explicit mnemonic's character/UTF-8 byte offset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MnemonicLabel {
    /// Text with marker ampersands removed and escaped && restored.
    pub text: String,
    /// Lowercased mnemonic and its display byte offset.
    pub mnemonic: Option<(char, usize)>,
}
/// Parse &File, Save && Close and Unicode mnemonic characters.
pub fn parse(label: &str) -> MnemonicLabel {
    let mut text = String::new();
    let mut mnemonic = None;
    let mut chars = label.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '&' {
            match chars.peek().copied() {
                Some('&') => {
                    chars.next();
                    text.push('&');
                }
                Some(next) => {
                    if mnemonic.is_none() {
                        mnemonic = Some((next.to_lowercase().next().unwrap_or(next), text.len()));
                    }
                }
                None => text.push('&'),
            }
        } else {
            text.push(character);
        }
    }
    MnemonicLabel { text, mnemonic }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_and_escapes() {
        assert_eq!(
            parse("&File"),
            MnemonicLabel {
                text: "File".into(),
                mnemonic: Some(('f', 0))
            }
        );
        assert_eq!(parse("Save && &Close").text, "Save & Close");
        assert_eq!(parse("&Öffnen").mnemonic, Some(('ö', 0)));
        assert_eq!(parse("Trailing&").text, "Trailing&");
    }
}
