//! The text of Hunspell dictionaries that are not written in UTF-8. Several
//! languages still come as ISO 8859 or KOI8 files, which name their characters
//! in the `SET` line, and some UTF-8 ones hold flags that are single bytes.

use std::borrow::Cow;

/// The characters of 0xA1 to 0xFF in the ISO sets, and of 0x80 to 0xFF in the
/// others. A byte without a visible character has the one [`flag`] gives it.
const SETS: [(&str, &str); 14] = [
    ("ISO8859-1", "¡¢£¤¥¦§¨©ª«¬ƭ®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"),
    ("ISO8859-2", "Ą˘Ł¤ĽŚ§¨ŠŞŤŹƭŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙"),
    ("ISO8859-3", "Ħ˘£¤ƥĤ§¨İŞĞĴƭƮŻ°ħ²³´µĥ·¸ışğĵ½ƾżÀÁÂǃÄĊĈÇÈÉÊËÌÍÎÏǐÑÒÓÔĠÖ×ĜÙÚÛÜŬŜßàáâǣäċĉçèéêëìíîïǰñòóôġö÷ĝùúûüŭŝ˙"),
    ("ISO8859-4", "ĄĸŖ¤ĨĻ§¨ŠĒĢŦƭŽ¯°ą˛ŗ´ĩļˇ¸šēģŧŊžŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎĪĐŅŌĶÔÕÖ×ØŲÚÛÜŨŪßāáâãäåæįčéęëėíîīđņōķôõö÷øųúûüũū˙"),
    ("ISO8859-5", "ЁЂЃЄЅІЇЈЉЊЋЌƭЎЏАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя№ёђѓєѕіїјљњћќ§ўџ"),
    ("ISO8859-7", "‘’£€₯¦§¨©ͺ«¬ƭƮ―°±²³΄΅Ά·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡǒΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώǿ"),
    ("ISO8859-9", "¡¢£¤¥¦§¨©ª«¬ƭ®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ"),
    ("ISO8859-10", "ĄĒĢĪĨĶ§ĻĐŠŦŽƭŪŊ°ąēģīĩķ·ļđšŧž―ūŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎÏÐŅŌÓÔÕÖŨØŲÚÛÜÝÞßāáâãäåæįčéęëėíîïðņōóôõöũøųúûüýþĸ"),
    ("ISO8859-13", "”¢£¤„¦§Ø©Ŗ«¬ƭ®Æ°±²³“µ¶·ø¹ŗ»¼½¾æĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž’"),
    ("ISO8859-14", "Ḃḃ£ĊċḊ§Ẁ©ẂḋỲƭ®ŸḞḟĠġṀṁ¶ṖẁṗẃṠỳẄẅṡÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏŴÑÒÓÔÕÖṪØÙÚÛÜÝŶßàáâãäåæçèéêëìíîïŵñòóôõöṫøùúûüýŷÿ"),
    ("ISO8859-15", "¡¢£€¥Š§š©ª«¬ƭ®¯°±²³Žµ¶·ž¹º»ŒœŸ¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"),
    ("KOI8-R", "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥ƚ⌡°²·÷═║╒ё╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡Ё╢╣╤╥╦╧╨╩╪╫╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"),
    ("KOI8-U", "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥ƚ⌡°²·÷═║╒ёє╔ії╗╘╙╚╛ґ╝╞╟╠╡ЁЄ╣ІЇ╦╧╨╩╪Ґ╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"),
    ("CP1251", "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—Ƙ™љ›њќћџƠЎўЈ¤Ґ¦§Ё©Є«¬ƭ®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя"),
];

/// The text of an `.aff` file and of its `.dic` file.
pub(super) fn read<'a>(aff: &'a [u8], dic: &'a [u8]) -> (Cow<'a, str>, Cow<'a, str>) {
    if let (Ok(aff), Ok(dic)) = (std::str::from_utf8(aff), std::str::from_utf8(dic)) {
        return (aff.into(), dic.into());
    }
    let mut own_flags = false;
    let mut set = None;
    for line in aff.split(|byte| *byte == b'\n') {
        let line = String::from_utf8_lossy(line);
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("SET") => set = words.next().and_then(letters_of),
            Some("FLAG") => own_flags = true,
            _ => {}
        }
    }
    let text = |bytes: &[u8]| match set {
        Some(set) => bytes.iter().map(|byte| letter(*byte, set)).collect(),
        None => mostly_utf8(bytes),
    };
    // A flag that is one byte is one character now, no longer one byte.
    let flags = if own_flags { "" } else { "FLAG UTF-8\n" };
    (format!("{flags}{}", text(aff)).into(), text(dic).into())
}

/// The characters above ASCII of the set `name`, `None` for UTF-8 and for one
/// that is not known.
fn letters_of(name: &str) -> Option<&'static str> {
    let plain = |name: &str| -> String {
        let name = name.to_ascii_uppercase();
        let name = name.trim_start_matches("MICROSOFT-");
        name.chars().filter(char::is_ascii_alphanumeric).collect()
    };
    let name = plain(name);
    let (_, letters) = SETS.iter().find(|(known, _)| plain(known) == name)?;
    Some(letters)
}

fn letter(byte: u8, letters: &str) -> char {
    if byte.is_ascii() {
        return byte.into();
    }
    let from_the_end = usize::from(u8::MAX - byte);
    letters
        .chars()
        .rev()
        .nth(from_the_end)
        .unwrap_or(flag(byte))
}

/// A byte that is no character of its own but can still be a flag: a letter
/// that no word has.
fn flag(byte: u8) -> char {
    char::from_u32(0x100 + u32::from(byte)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// UTF-8 with bytes in it that are flags. `AF` lines hold nothing else.
fn mostly_utf8(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    let one_by_one = |bytes: &[u8], text: &mut String| {
        text.extend(bytes.iter().map(|byte| match byte.is_ascii() {
            true => char::from(*byte),
            false => flag(*byte),
        }));
    };
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"AF ") {
            one_by_one(line, &mut text);
            continue;
        }
        for chunk in line.utf8_chunks() {
            text.push_str(chunk.valid());
            one_by_one(chunk.invalid(), &mut text);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_names_its_characters() {
        for (set, bytes, word) in [
            ("ISO8859-1", &b"\xe9t\xe9"[..], "été"),
            ("ISO8859-2", b"\xbf\xf3\xb3w", "żółw"),
            ("iso-8859-7", b"\xc1\xfe", "Αώ"),
            ("ISO8859-15", b"c\xbdur", "cœur"),
            ("KOI8-R", b"\xcd\xc9\xd2", "мир"),
            ("KOI8-U", b"\xa7\xd6\xc1\xcb", "їжак"),
            ("microsoft-cp1251", b"\xec\xe8\xf0\xff", "миря"),
        ] {
            let aff = [b"SET ", set.as_bytes(), b"\r\nTRY ", bytes, b"\r\n"].concat();
            let (aff, dic) = read(&aff, bytes);
            assert_eq!(dic, word, "{set}");
            assert_eq!(aff, format!("FLAG UTF-8\nSET {set}\r\nTRY {word}\r\n"));
        }
        for (name, letters) in SETS {
            let count = if name.starts_with("ISO") { 95 } else { 128 };
            assert_eq!(letters.chars().count(), count, "{name}");
        }
    }

    #[test]
    fn a_utf8_file_is_not_changed() {
        let (aff, dic) = read("SET UTF-8\nTRY é\n".as_bytes(), "1\né/a\n".as_bytes());
        assert!(matches!((aff, dic), (Cow::Borrowed(_), Cow::Borrowed(_))));
    }
}
