//! Folding text so a search matches the way people type (issue #7): lower case, no accents
//! ("resume" finds "résumé"), Arabic forms unified (hamza seats, alef maqsura, taa marbuta,
//! tashkeel, tatweel), and splitting names into words at `_`, `-`, `.`, spaces and case changes.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Lower case, accents and Arabic marks removed, Arabic letter variants unified.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfd() {
        if is_combining_mark(c) {
            continue;
        }
        match c {
            '\u{0640}' => {}                    // tatweel
            '\u{0671}' => out.push('\u{0627}'), // alef wasla -> alef
            '\u{0649}' => out.push('\u{064A}'), // alef maqsura -> yaa
            '\u{0629}' => out.push('\u{0647}'), // taa marbuta -> haa
            'ß' => out.push_str("ss"),
            'æ' | 'Æ' => out.push_str("ae"),
            'œ' | 'Œ' => out.push_str("oe"),
            'ø' | 'Ø' => out.push('o'),
            'đ' | 'Đ' => out.push('d'),
            'ł' | 'Ł' => out.push('l'),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Like `fold`, plus for each byte of the folded text the byte offset of the original character
/// it came from, so a match found in folded text can be shown in the original.
pub fn fold_map(s: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len());
    let mut buf = [0u8; 4];
    for (i, c) in s.char_indices() {
        let f = fold(c.encode_utf8(&mut buf));
        out.push_str(&f);
        map.extend(std::iter::repeat_n(i, f.len()));
    }
    (out, map)
}

/// Words of a folded text: runs of letters and digits.
pub fn words(folded: &str) -> impl Iterator<Item = &str> {
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// Words of a file name, also split where camelCase or letters and digits meet
/// (`ReportQ3Final` -> report, q, 3, final), folded.
pub fn name_words(name: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(name.len() + 8);
    let mut prev: Option<char> = None;
    for c in name.chars() {
        if let Some(p) = prev {
            let case_break = p.is_lowercase() && c.is_uppercase();
            let digit_break = p.is_alphabetic() != c.is_alphabetic()
                && p.is_alphanumeric()
                && c.is_alphanumeric();
            if case_break || digit_break {
                spaced.push(' ');
            }
        }
        spaced.push(c);
        prev = Some(c);
    }
    let folded = fold(&spaced);
    let mut out: Vec<String> = words(&folded).map(str::to_string).collect();
    // Also keep the plain words (`budget2025` as one word) so prefixes across a break still match.
    for w in words(&fold(name)) {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_case() {
        assert_eq!(fold("Résumé FINAL"), "resume final");
        assert_eq!(fold("Çà été naïve"), "ca ete naive");
        assert_eq!(fold("Straße"), "strasse");
    }

    #[test]
    fn arabic_forms() {
        // hamza seats, madda, tashkeel, taa marbuta, alef maqsura, tatweel
        assert_eq!(fold("أحمد"), fold("احمد"));
        assert_eq!(fold("إيمان"), "ايمان");
        assert_eq!(fold("آمنة"), "امنه");
        assert_eq!(fold("مُحَمَّد"), "محمد");
        assert_eq!(fold("فاتورة"), "فاتوره");
        assert_eq!(fold("مصطفى"), "مصطفي");
        assert_eq!(fold("كتـــاب"), "كتاب");
    }

    #[test]
    fn fold_map_points_back_to_the_original() {
        let raw = "Le Résumé Straße";
        let (f, map) = fold_map(raw);
        assert_eq!(f, "le resume strasse");
        let at = f.find("resume").unwrap();
        assert_eq!(&raw[map[at]..], "Résumé Straße");
        let ss = f.find("strasse").unwrap();
        assert_eq!(&raw[map[ss]..], "Straße");
    }

    #[test]
    fn name_words_split_everything() {
        assert_eq!(
            name_words("Budget_2025-final v3.xlsx"),
            vec!["budget", "2025", "final", "v", "3", "xlsx", "v3"]
        );
        let w = name_words("ReportQ3Final.pdf");
        for want in ["report", "q", "3", "final", "pdf", "reportq3final"] {
            assert!(w.contains(&want.to_string()), "{want} in {w:?}");
        }
    }
}
