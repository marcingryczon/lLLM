//! Files attached to a user message.
//!
//! Images go to the model as OpenAI vision parts (`image_url` with a data URL);
//! documents (PDF, DOCX, PPTX, XLSX/XLS/ODS) and text files are turned into text
//! that is appended to the message. Everything here is pure (bytes in, result out).

use base64::Engine;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Largest file accepted at all.
pub const MAX_FILE_BYTES: usize = 50 * 1024 * 1024;
/// Largest image sent to the model (servers reject bigger payloads).
pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// Longest side of a picture sent to the model: vision models scale pictures down to about this
/// anyway, and small print stays readable.
pub const IMAGE_SIDE: u32 = 2048;
/// A picture up to this size (and side) is sent as it is; a heavier one is saved lighter.
pub const SMALL_IMAGE_BYTES: usize = 1024 * 1024;
const JPEG_QUALITY: u8 = 88;
/// Text taken from one file; the rest is cut with a note. What does not fit in the model's
/// context is searched instead of being sent whole (`knowledge.rs`).
pub const MAX_TEXT_CHARS: usize = 5_000_000;

/// A file picked in the composer, as the UI sends it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AttachmentInput {
    pub name: String,
    #[serde(default)]
    pub mime: String,
    pub data_base64: String,
}

/// What the composer shows for a checked file (before sending).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AttachmentCheck {
    /// `"image"` or `"text"`.
    pub kind: String,
    /// Characters of text given to the model (0 for images).
    pub chars: i64,
    pub truncated: bool,
    /// Too long to send whole: each message gets the parts that fit it.
    #[ts(as = "Option<bool>", optional)]
    pub excerpted: bool,
}

/// A stored attachment as listed with its message (no file content).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AttachmentInfo {
    pub id: i64,
    pub name: String,
    pub mime: String,
    /// `"image"` or `"text"`.
    pub kind: String,
    pub size: i64,
    pub chars: i64,
    pub truncated: bool,
    /// Too long to send whole: each message gets the parts that fit it.
    #[ts(as = "Option<bool>", optional)]
    pub excerpted: bool,
}

/// A file ready to store and to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub name: String,
    pub mime: String,
    pub kind: Kind,
    /// Extracted text (empty for images).
    pub text: String,
    /// Image bytes (empty for text).
    pub data: Vec<u8>,
    pub size: usize,
    pub truncated: bool,
    /// Too long to send whole (`knowledge::mark_long`).
    pub excerpted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Text,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Text => "text",
        }
    }
}

impl Prepared {
    pub fn check(&self) -> AttachmentCheck {
        AttachmentCheck {
            kind: self.kind.as_str().into(),
            chars: self.text.chars().count() as i64,
            truncated: self.truncated,
            excerpted: self.excerpted,
        }
    }

    /// `data:` URL for an image.
    pub fn data_url(&self) -> String {
        image_data_url(&self.mime, &self.data)
    }
}

pub fn image_data_url(mime: &str, data: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(data))
}

/// Decodes the UI payload and prepares the file.
pub fn prepare_input(input: &AttachmentInput) -> Result<Prepared, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(input.data_base64.trim())
        .map_err(|_| tr!("attachments.bad-data", name = input.name))?;
    prepare(&input.name, &bytes)
}

/// Recognises the file by content (images) or extension (documents) and extracts what the model gets.
pub fn prepare(name: &str, bytes: &[u8]) -> Result<Prepared, String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(tr!("attachments.too-large", name, mb = MAX_FILE_BYTES / 1024 / 1024));
    }
    if let Some(mime) = image_mime(bytes) {
        // Every message sends the pictures of the whole conversation again: a 12 MP photo would
        // be megabytes each time (and in the database).
        let lighter = std::panic::catch_unwind(|| lighter_image(mime, bytes)).ok().flatten();
        let (mime, data) = lighter.unwrap_or_else(|| (mime, bytes.to_vec()));
        if data.len() > MAX_IMAGE_BYTES {
            return Err(tr!("attachments.image-too-large", name, mb = MAX_IMAGE_BYTES / 1024 / 1024));
        }
        return Ok(Prepared {
            name: name.into(),
            mime: mime.into(),
            kind: Kind::Image,
            text: String::new(),
            data,
            size: bytes.len(),
            truncated: false,
            excerpted: false,
        });
    }
    let ext = extension(name);
    let (mime, text) = match ext.as_str() {
        "pdf" => ("application/pdf", guarded(name, || pdf_text(bytes))?),
        "docx" => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            guarded(name, || docx_text(bytes))?,
        ),
        "pptx" => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            guarded(name, || pptx_text(bytes))?,
        ),
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => ("application/vnd.ms-excel", guarded(name, || sheet_text(bytes))?),
        "doc" | "ppt" | "rtf" | "odt" | "odp" | "zip" | "rar" | "7z" | "exe" | "dll" | "bmp" | "tif" | "tiff"
        | "heic" | "mp3" | "mp4" | "wav" => {
            return Err(tr!("attachments.unsupported", name, ext));
        }
        _ => ("text/plain", plain_text(bytes).ok_or_else(|| tr!("attachments.not-text", name))?),
    };
    let (text, truncated) = cut_chars(&text, MAX_TEXT_CHARS);
    Ok(Prepared {
        name: name.into(),
        mime: mime.into(),
        kind: Kind::Text,
        text,
        data: Vec::new(),
        size: bytes.len(),
        truncated,
        excerpted: false,
    })
}

/// Documents whose text `prepare` extracts (PDF, Word, PowerPoint, spreadsheets) — by extension.
pub fn is_document(name: &str) -> bool {
    matches!(extension(name).as_str(), "pdf" | "docx" | "pptx" | "xlsx" | "xlsm" | "xls" | "xlsb" | "ods")
}

/// What stands in for a document too long to send whole.
pub fn long_block(name: &str, chars: usize) -> String {
    format!("<file name=\"{}\">\n[{}]\n</file>", name.replace('"', "'"), tr!("knowledge.long-file", chars))
}

/// How an extracted document is shown to the model, appended to the user's text.
pub fn text_block(name: &str, text: &str, truncated: bool) -> String {
    let note = if truncated { format!("\n[… {}]", tr!("attachments.cut")) } else { String::new() };
    format!("<file name=\"{}\">\n{}{note}\n</file>", name.replace('"', "'"), text.trim_end())
}

/// The picture made lighter: at most `IMAGE_SIDE` on its longest side, PNG when it has see-through
/// parts, else JPEG. `None` = send the file as it is (small already, a GIF that may move, not
/// readable, or not lighter after all).
fn lighter_image(mime: &'static str, bytes: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    if mime == "image/gif" {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let big = img.width().max(img.height()) > IMAGE_SIDE;
    if !big && bytes.len() <= SMALL_IMAGE_BYTES {
        return None;
    }
    let img = if big { img.resize(IMAGE_SIDE, IMAGE_SIDE, image::imageops::FilterType::CatmullRom) } else { img };
    let see_through = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut out = std::io::Cursor::new(Vec::new());
    let mime = if see_through {
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
        "image/png"
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(&img.to_rgb8()).ok()?;
        "image/jpeg"
    };
    let out = out.into_inner();
    (out.len() < bytes.len()).then_some((mime, out))
}

pub(crate) fn image_mime(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn extension(name: &str) -> String {
    std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Parsers of third-party formats may panic on odd files: report that as an error.
fn guarded(name: &str, f: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(text)) if text.trim().is_empty() => Err(tr!("attachments.no-text", name)),
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => Err(tr!("attachments.read-error", name, e)),
        Err(_) => Err(tr!("attachments.unreadable", name)),
    }
}

fn plain_text(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok().map(str::to_string)
}

fn cut_chars(text: &str, max: usize) -> (String, bool) {
    match text.char_indices().nth(max) {
        Some((i, _)) => (text[..i].to_string(), true),
        None => (text.to_string(), false),
    }
}

fn pdf_text(bytes: &[u8]) -> Result<String, String> {
    pdf_text_with(bytes, &crate::ocr::scan_text_cached)
}

/// The PDF's text layer; a scan (no text, only page pictures) goes to `scan` (OCR, `ocr.rs`).
fn pdf_text_with(bytes: &[u8], scan: &dyn Fn(&[u8]) -> Result<String, String>) -> Result<String, String> {
    match pdf_extract::extract_text_from_mem(bytes) {
        Ok(text) if !text.trim().is_empty() => Ok(text),
        Ok(_) => scan(bytes),
        // A PDF the text extractor cannot parse may still hold readable page pictures.
        Err(e) => scan(bytes).map_err(|_| e.to_string()),
    }
}

fn zip_entry(bytes: &[u8], path: &str) -> Result<String, String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut entry = archive.by_name(path).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    entry.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    Ok(xml)
}

/// Text of an Office XML part: `<…:t>` runs, paragraphs (`<…:p>`) as lines, tabs and breaks kept.
fn office_xml_text(xml: &str) -> Result<String, String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "p" => out.push('\n'),
                _ => {}
            },
            Event::Empty(e) => match e.local_name().as_ref() {
                "tab" => out.push('\t'),
                "br" | "cr" => out.push('\n'),
                _ => {}
            },
            Event::Text(t) if in_text => out.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if in_text => match r.resolve_char_ref().map_err(|e| e.to_string())? {
                Some(c) => out.push(c),
                None => out.push_str(match r.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                }),
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

fn docx_text(bytes: &[u8]) -> Result<String, String> {
    office_xml_text(&zip_entry(bytes, "word/document.xml")?)
}

fn pptx_text(bytes: &[u8]) -> Result<String, String> {
    let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut slides: Vec<(u32, String)> = archive
        .file_names()
        .filter_map(|n| {
            let n = n.ok()?;
            let num = n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?;
            Some((num, n.to_string()))
        })
        .collect();
    slides.sort();
    let mut out = String::new();
    for (num, path) in slides {
        out.push_str(&format!("--- slajd {num} ---\n"));
        out.push_str(office_xml_text(&zip_entry(bytes, &path)?)?.trim_end());
        out.push('\n');
    }
    Ok(out)
}

/// Every sheet as tab-separated rows under a `--- arkusz: name ---` header.
fn sheet_text(bytes: &[u8]) -> Result<String, String> {
    use calamine::Reader;
    let mut book = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for name in book.sheet_names() {
        let range = book.worksheet_range(&name).map_err(|e| e.to_string())?;
        out.push_str(&format!("--- arkusz: {name} ---\n"));
        for row in range.rows() {
            let cells: Vec<String> = row.iter().map(|c| c.to_string()).collect();
            out.push_str(cells.join("\t").trim_end());
            out.push('\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A photo-like picture of `w`×`h` (smooth colours with grain, which PNG cannot pack well).
    fn picture(w: u32, h: u32, alpha: bool, format: image::ImageFormat) -> Vec<u8> {
        let mut seed = 7u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let (a, b) = ((x * 200 / w) as u8, (y * 200 / h) as u8);
            image::Rgba([a + next() % 24, b + next() % 24, 90 + next() % 24, if alpha { next() } else { 255 }])
        });
        let img = if alpha {
            image::DynamicImage::ImageRgba8(img)
        } else {
            image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(img).to_rgb8())
        };
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn size_of(bytes: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(bytes).unwrap();
        (img.width(), img.height())
    }

    #[test]
    fn a_big_photo_goes_smaller_but_large_enough_to_read() {
        let photo = picture(4000, 1600, false, image::ImageFormat::Jpeg);
        let file = prepare("zdjecie.jpg", &photo).unwrap();
        assert_eq!(file.mime, "image/jpeg");
        assert_eq!(size_of(&file.data), (IMAGE_SIDE, IMAGE_SIDE * 1600 / 4000), "longest side capped, shape kept");
        assert!(file.data.len() < photo.len() / 2, "{} → {}", photo.len(), file.data.len());
        assert_eq!(file.size, photo.len(), "the card still shows the size of the file picked");
    }

    #[test]
    fn a_big_screenshot_stays_png_and_keeps_its_transparency() {
        let shot = picture(2600, 900, true, image::ImageFormat::Png);
        let file = prepare("zrzut.png", &shot).unwrap();
        assert_eq!(file.mime, "image/png");
        assert_eq!(size_of(&file.data).0, IMAGE_SIDE);
        assert!(image::load_from_memory(&file.data).unwrap().color().has_alpha());
    }

    #[test]
    fn a_heavy_picture_of_moderate_size_is_saved_lighter() {
        let png = picture(1500, 1500, false, image::ImageFormat::Png);
        assert!(png.len() > SMALL_IMAGE_BYTES);
        let file = prepare("skan.png", &png).unwrap();
        assert_eq!(size_of(&file.data), (1500, 1500), "not scaled: it fits");
        assert_eq!(file.mime, "image/jpeg", "no transparency: a photo format");
        assert!(file.data.len() < png.len() / 2);
    }

    #[test]
    fn small_pictures_and_animations_stay_as_they_were() {
        let file = prepare("a.png", PNG_1PX).unwrap();
        assert_eq!(file.data, PNG_1PX);
        let gif = picture(2600, 300, false, image::ImageFormat::Gif);
        assert_eq!(prepare("a.gif", &gif).unwrap().data, gif, "a GIF may move: left alone");
    }

    pub fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            for (path, body) in files {
                w.start_file(*path, zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    pub const PNG_1PX: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1,
        8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89,
    ];

    #[test]
    fn images_are_recognised_by_content_not_by_name() {
        let p = prepare("zdjęcie.dat", PNG_1PX).unwrap();
        assert_eq!(p.kind, Kind::Image);
        assert_eq!(p.mime, "image/png");
        assert!(p.data_url().starts_with("data:image/png;base64,iVBORw0KGgo"));
        assert_eq!(prepare("a.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2]).unwrap().mime, "image/jpeg");
        assert_eq!(prepare("a.webp", b"RIFF\0\0\0\0WEBPVP8 ").unwrap().mime, "image/webp");
    }

    #[test]
    fn text_files_keep_their_content_without_a_bom() {
        let p = prepare("notatki.md", "\u{FEFF}# Zażółć\nlinia 2".as_bytes()).unwrap();
        assert_eq!(p.kind, Kind::Text);
        assert_eq!(p.text, "# Zażółć\nlinia 2");
        assert_eq!(p.check(), AttachmentCheck { kind: "text".into(), chars: 16, truncated: false, excerpted: false });
    }

    #[test]
    fn binary_and_legacy_formats_are_rejected_with_a_reason() {
        assert!(prepare("dane.bin", &[0, 1, 2, 3]).unwrap_err().contains("nie jest plik tekstowy"));
        assert!(prepare("stary.doc", b"xx").unwrap_err().contains("nieobsługiwany format (.doc)"));
    }

    #[test]
    fn long_text_is_cut_at_the_limit() {
        let big = "ą".repeat(MAX_TEXT_CHARS + 10);
        let p = prepare("dlugi.txt", big.as_bytes()).unwrap();
        assert!(p.truncated);
        assert_eq!(p.text.chars().count(), MAX_TEXT_CHARS);
        assert!(text_block("dlugi.txt", "abc", true).contains("[… plik obcięty]"));
    }

    #[test]
    fn docx_paragraphs_become_lines() {
        let xml = r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>
            <w:p><w:r><w:t>Faktura</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve"> nr 7 &amp; więcej</w:t></w:r></w:p>
            <w:p><w:r><w:t>Druga linia</w:t></w:r></w:p></w:body></w:document>"#;
        let p = prepare("umowa.docx", &zip_of(&[("word/document.xml", xml)])).unwrap();
        assert_eq!(p.text.trim_end(), "Faktura\t nr 7 & więcej\nDruga linia");
    }

    #[test]
    fn pptx_slides_are_read_in_order() {
        let slide = |t: &str| format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>"#);
        let (s1, s2, s10) = (slide("pierwszy"), slide("drugi"), slide("dziesiąty"));
        let bytes =
            zip_of(&[("ppt/slides/slide10.xml", &s10), ("ppt/slides/slide2.xml", &s2), ("ppt/slides/slide1.xml", &s1)]);
        let text = prepare("deck.pptx", &bytes).unwrap().text;
        let (a, b, c) = (text.find("pierwszy").unwrap(), text.find("drugi").unwrap(), text.find("dziesiąty").unwrap());
        assert!(a < b && b < c, "{text}");
    }

    #[test]
    fn xlsx_sheets_become_tab_separated_rows() {
        let bytes = zip_of(&[
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Koszty" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Pozycja</t></is></c><c r="B1" t="inlineStr"><is><t>Kwota</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Prąd</t></is></c><c r="B2"><v>120.5</v></c></row></sheetData></worksheet>"#,
            ),
        ]);
        let text = prepare("koszty.xlsx", &bytes).unwrap().text;
        assert_eq!(text, "--- arkusz: Koszty ---\nPozycja\tKwota\nPrąd\t120.5\n");
    }

    /// A one-page PDF with `text` (Helvetica), for tests here and in `tools`.
    pub fn pdf_with(text: &str) -> Vec<u8> {
        use lopdf::content::{Content, Operation};
        use lopdf::{dictionary, Document, Object, Stream};
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
        let resources_id = doc.add_object(dictionary! {"Font" => dictionary! {"F1" => font_id}});
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 24.into()]),
                Operation::new("Td", vec![100.into(), 600.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {"Type" => "Page", "Parent" => pages_id, "Contents" => content_id});
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
                "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog_id = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
        doc.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn pdf_text_is_extracted() {
        let bytes = pdf_with("Raport kwartalny");
        let p = prepare("raport.pdf", &bytes).unwrap();
        assert!(p.text.contains("Raport kwartalny"), "{:?}", p.text);
    }

    #[test]
    fn a_scanned_pdf_is_read_by_ocr() {
        let page = crate::ocr::Gray { width: 16, height: 16, pixels: vec![255; 256] };
        let pdf = crate::ocr::tests::scanned_pdf(&[page]);
        let ocr = |b: &[u8]| crate::ocr::scan_text(b, &|p| Ok(vec!["Umowa kredytu".into(); p.len()]));
        let text = pdf_text_with(&pdf, &ocr).unwrap();
        assert_eq!(
            text,
            "[strona 1]
Umowa kredytu"
        );
        // A PDF with a text layer never goes to OCR.
        let typed = pdf_text_with(&pdf_with("Raport"), &|_| panic!("OCR not needed")).unwrap();
        assert!(typed.contains("Raport"));
    }

    #[test]
    fn a_broken_document_is_an_error_not_a_crash() {
        let err = prepare("zepsuty.pdf", b"%PDF-1.4 garbage").unwrap_err();
        assert!(err.starts_with("zepsuty.pdf: "), "{err}");
        assert!(prepare("zepsuty.docx", b"not a zip").is_err());
    }

    #[test]
    fn the_ui_payload_is_base64() {
        let input: AttachmentInput = serde_json::from_value(
            serde_json::json!({"name": "a.txt", "mime": "text/plain", "dataBase64": "emHFvMOzxYLEhw=="}),
        )
        .unwrap();
        assert_eq!(prepare_input(&input).unwrap().text, "zażółć");
        let bad = AttachmentInput { data_base64: "%%%".into(), ..input };
        assert!(prepare_input(&bad).is_err());
    }
}
