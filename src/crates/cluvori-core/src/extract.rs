//! Text out of documents (spec 6; issue #11): plain text, HTML, docx, xlsx, pptx (zip + xml) and
//! the PDF text layer (lopdf, picked over pdf-extract on 20 real PDFs: same quality, 2.2x faster).
//! Takes bytes, so it is tested without files. Never panics: a broken file gives None.

use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::{Cursor, Read};

/// At most this much text is kept per file (spec 6).
pub const MAX_TEXT: usize = 5 * 1024 * 1024;

/// Extensions read for text.
pub const TEXT_EXTS: &[&str] = &[
    "txt", "md", "csv", "json", "log", "xml", "html", "htm", "docx", "xlsx", "pptx", "pdf",
];

pub fn readable(ext: &str) -> bool {
    TEXT_EXTS.contains(&ext)
}

/// How many bytes of a file to read. Plain text is cut to MAX_TEXT anyway, so a 300 MB log
/// is not read whole; zipped and PDF files need every byte.
pub fn read_limit(ext: &str) -> u64 {
    match ext {
        "txt" | "md" | "csv" | "json" | "log" | "xml" | "html" | "htm" => 8 * 1024 * 1024,
        _ => u64::MAX,
    }
}

/// The text of a file of this extension, or None (unknown type, broken, encrypted, no text).
pub fn extract(ext: &str, bytes: &[u8]) -> Option<String> {
    let text = std::panic::catch_unwind(|| match ext {
        "txt" | "md" | "csv" | "json" | "log" | "xml" => Some(plain(bytes)),
        "html" | "htm" => Some(strip_tags(&plain(bytes))),
        "docx" => office(
            bytes,
            |n| {
                n == "word/document.xml"
                    || n.starts_with("word/header")
                    || n.starts_with("word/footer")
            },
            "p",
        ),
        "pptx" => office(
            bytes,
            |n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"),
            "p",
        ),
        "xlsx" => office(
            bytes,
            |n| {
                n == "xl/sharedStrings.xml"
                    || (n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
            },
            "si",
        ),
        "pdf" => pdf(bytes),
        _ => None,
    })
    .ok()
    .flatten()?;
    let text = squash(&text);
    (!text.is_empty()).then(|| cut(text))
}

/// UTF-8, or UTF-16 with a byte order mark.
fn plain(bytes: &[u8]) -> String {
    let utf16 = |le: bool| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(true),
        [0xFE, 0xFF, ..] => utf16(false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let lower = html.to_ascii_lowercase();
    let mut skip_until: Option<&str> = None;
    let mut i = 0;
    let b = html.as_bytes();
    while i < b.len() {
        if let Some(end) = skip_until {
            match lower[i..].find(end) {
                Some(j) => {
                    i += j + end.len();
                    skip_until = None;
                }
                None => break,
            }
            continue;
        }
        let c = b[i];
        if c == b'<' {
            if lower[i..].starts_with("<script") {
                skip_until = Some("</script>");
                continue;
            }
            if lower[i..].starts_with("<style") {
                skip_until = Some("</style>");
                continue;
            }
            in_tag = true;
            out.push(' ');
        } else if c == b'>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            // Copy the whole UTF-8 character.
            let ch_len = html[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&html[i..i + ch_len]);
            i += ch_len;
            continue;
        }
        i += 1;
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Text nodes of the zip members `want` picks, a line break after each `para` element.
fn office(bytes: &[u8], want: impl Fn(&str) -> bool, para: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|c| c.into_owned()))
        .filter(|n| want(n))
        .collect();
    // slide2 before slide10
    names.sort_by_key(|n| {
        let digits: String = n.chars().filter(char::is_ascii_digit).collect();
        (
            n.chars()
                .filter(|c| !c.is_ascii_digit())
                .collect::<String>(),
            digits.parse::<u32>().unwrap_or(0),
        )
    });
    let mut out = String::new();
    for name in names {
        let mut xml = String::new();
        let mut f = zip.by_name(&name).ok()?;
        // Guard against zip bombs: never read more than 64 MB of one member.
        f.by_ref()
            .take(64 * 1024 * 1024)
            .read_to_string(&mut xml)
            .ok()?;
        xml_text(&xml, para, &mut out);
        if out.len() > MAX_TEXT {
            break;
        }
    }
    Some(out)
}

fn xml_text(xml: &str, para: &str, out: &mut String) {
    let mut r = Reader::from_str(xml);
    loop {
        match r.read_event() {
            Ok(Event::Text(t)) => out.push_str(&t.xml_content(quick_xml::XmlVersion::Implicit1_0)),
            Ok(Event::CData(t)) => out.push_str(t.as_ref()),
            Ok(Event::GeneralRef(e)) => match e.resolve_char_ref() {
                Ok(Some(c)) => out.push(c),
                _ => match &*e {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" => out.push('\''),
                    _ => {}
                },
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == para => out.push('\n'),
            // Cells and tabs separate words too.
            Ok(Event::End(e)) if matches!(e.local_name().as_ref(), "c" | "t" | "tc") => {
                out.push(' ')
            }
            Ok(Event::Empty(e)) if matches!(e.local_name().as_ref(), "tab" | "br") => out.push(' '),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

fn pdf(bytes: &[u8]) -> Option<String> {
    let doc = lopdf::Document::load_mem(bytes).ok()?;
    if doc.is_encrypted() {
        return None;
    }
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    let mut out = String::new();
    for p in pages {
        if let Ok(t) = doc.extract_text(&[p]) {
            out.push_str(&t);
            out.push('\n');
        }
        if out.len() > MAX_TEXT {
            break;
        }
    }
    Some(out)
}

/// Runs of spaces become one; empty lines go.
fn squash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        let mut first = true;
        for w in line.split_whitespace() {
            if !first {
                out.push(' ');
            }
            out.push_str(w);
            first = false;
        }
        if !first {
            out.push('\n');
        }
    }
    out
}

fn cut(mut s: String) -> String {
    if s.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            for (name, body) in files {
                z.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn plain_text_and_utf16() {
        assert_eq!(
            extract("txt", "héllo  world\r\n\r\nbye".as_bytes()).unwrap(),
            "héllo world\nbye\n"
        );
        let mut u16le = vec![0xFF, 0xFE];
        for u in "فاتورة".encode_utf16() {
            u16le.extend(u.to_le_bytes());
        }
        assert_eq!(extract("txt", &u16le).unwrap().trim(), "فاتورة");
        assert!(extract("txt", b"   ").is_none());
    }

    #[test]
    fn html_without_tags_scripts_styles() {
        let t = extract("html", b"<html><style>p{}</style><script>var x=1</script><p>30 day&nbsp;notice &amp; more</p></html>").unwrap();
        assert_eq!(t.trim(), "30 day notice & more");
    }

    #[test]
    fn docx_paragraphs_headers_entities() {
        let doc = r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>The contract with the</w:t></w:r><w:r><w:t xml:space="preserve"> 30 day notice</w:t></w:r></w:p><w:p><w:r><w:t>A &amp; B</w:t></w:r></w:p></w:body></w:document>"#;
        let hdr = r#"<w:hdr xmlns:w="w"><w:p><w:r><w:t>Header text</w:t></w:r></w:p></w:hdr>"#;
        let t = extract(
            "docx",
            &zip_of(&[
                ("word/document.xml", doc),
                ("word/header1.xml", hdr),
                ("word/styles.xml", "<x>stylesonly</x>"),
            ]),
        )
        .unwrap();
        assert!(t.contains("The contract with the 30 day notice\n"), "{t}");
        assert!(
            t.contains("A & B") && t.contains("Header text") && !t.contains("stylesonly"),
            "{t}"
        );
    }

    #[test]
    fn xlsx_shared_and_inline_strings() {
        let shared = r#"<sst><si><t>Orange invoice</t></si><si><t>Total</t></si></sst>"#;
        let sheet = r#"<worksheet><sheetData><row><c t="inlineStr"><is><t>inline cell</t></is></c><c><v>42</v></c></row></sheetData></worksheet>"#;
        let t = extract(
            "xlsx",
            &zip_of(&[
                ("xl/sharedStrings.xml", shared),
                ("xl/worksheets/sheet1.xml", sheet),
            ]),
        )
        .unwrap();
        assert!(
            t.contains("Orange invoice") && t.contains("Total") && t.contains("inline cell"),
            "{t}"
        );
    }

    #[test]
    fn pptx_slides_in_order() {
        let s = |x: &str| {
            format!(
                r#"<p:sld xmlns:a="a" xmlns:p="p"><a:p><a:r><a:t>{x}</a:t></a:r></a:p></p:sld>"#
            )
        };
        let (s1, s2, s10) = (s("first"), s("second"), s("tenth"));
        let t = extract(
            "pptx",
            &zip_of(&[
                ("ppt/slides/slide10.xml", &s10),
                ("ppt/slides/slide2.xml", &s2),
                ("ppt/slides/slide1.xml", &s1),
            ]),
        )
        .unwrap();
        assert_eq!(t, "first\nsecond\ntenth\n");
    }

    #[test]
    fn pdf_text_layer() {
        use lopdf::dictionary;
        // A minimal one-page PDF with "Hello Cluvori" in its text layer.
        let mut doc = lopdf::Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(
            dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"},
        );
        let resources_id = doc.add_object(dictionary! {"Font" => dictionary! {"F1" => font_id}});
        let content = lopdf::content::Content {
            operations: vec![
                lopdf::content::Operation::new("BT", vec![]),
                lopdf::content::Operation::new("Tf", vec!["F1".into(), 24.into()]),
                lopdf::content::Operation::new("Td", vec![100.into(), 600.into()]),
                lopdf::content::Operation::new(
                    "Tj",
                    vec![lopdf::Object::string_literal("Hello Cluvori")],
                ),
                lopdf::content::Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(lopdf::Stream::new(
            dictionary! {},
            content.encode().unwrap(),
        ));
        let page_id = doc.add_object(
            dictionary! {"Type" => "Page", "Parent" => pages_id, "Contents" => content_id},
        );
        doc.objects.insert(pages_id, lopdf::Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1, "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        }));
        let catalog_id = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
        doc.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        assert!(extract("pdf", &bytes).unwrap().contains("Hello Cluvori"));
    }

    #[test]
    fn broken_and_unknown_files_are_none_never_panic() {
        for ext in ["docx", "xlsx", "pptx", "pdf"] {
            assert!(extract(ext, b"not really a file").is_none(), "{ext}");
            assert!(extract(ext, &[]).is_none(), "{ext}");
        }
        assert!(extract("exe", b"MZ").is_none());
    }

    #[test]
    fn text_is_capped() {
        let big = "word ".repeat(MAX_TEXT / 4);
        assert!(extract("txt", big.as_bytes()).unwrap().len() <= MAX_TEXT);
        // Reading only the head of a plain file still fills the text cap.
        assert!(read_limit("log") as usize > MAX_TEXT);
        assert_eq!(read_limit("pdf"), u64::MAX);
    }
}
