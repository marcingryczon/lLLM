//! Text of scanned PDFs (pages that are only images): the page images are decoded here
//! (CCITT fax — the usual scanner output —, JPEG, raw gray/RGB) and read by the Windows OCR
//! engine (`Windows.Media.Ocr`, local, languages of the user's profile). Used by
//! `attachments::prepare` when a PDF has no text layer.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::sync::LockExt;

/// Scans with more pages are read only up to this page (the text would not fit the context anyway).
pub const MAX_PAGES: usize = 60;
/// Longer side of the picture given to the OCR engine (a 600 dpi A4 scan ≈ 300 dpi after scaling).
pub const OCR_SIDE: u32 = 3500;
/// Recognised scans kept in memory (the same file is checked when attached and read again when sent).
const CACHE_SIZE: usize = 4;

/// 8-bit gray picture, rows top to bottom, 0 = black.
#[derive(Debug, Clone, PartialEq)]
pub struct Gray {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Turns one picture into text (the Windows engine in the app, a fake one in tests).
pub type Recognizer<'a> = &'a dyn Fn(&Gray) -> Result<String, String>;

/// Text of every page of a scanned PDF, pages marked `[strona n]`; pages without a readable
/// picture are skipped. Error = no picture could be read at all.
pub fn scan_text(bytes: &[u8], recognize: Recognizer) -> Result<String, String> {
    let doc = lopdf::Document::load_mem(bytes).map_err(|e| e.to_string())?;
    let mut out = String::new();
    let mut seen = 0;
    for (n, page) in doc.get_pages().into_iter().take(MAX_PAGES) {
        let Ok(images) = doc.get_page_images(page) else { continue };
        let mut page_text = Vec::new();
        for image in images {
            let Some(gray) = decode(&image) else { continue };
            seen += 1;
            let text = recognize(&fit(&gray, OCR_SIDE))?;
            if !text.trim().is_empty() {
                page_text.push(text.trim().to_string());
            }
        }
        if !page_text.is_empty() {
            out.push_str(&format!("[strona {n}]\n{}\n\n", page_text.join("\n")));
        }
    }
    if seen == 0 {
        return Err("brak tekstu i obrazów stron do rozpoznania".into());
    }
    Ok(out.trim_end().to_string())
}

/// `scan_text` with the Windows OCR engine; the result of the same file is remembered.
pub fn scan_text_cached(bytes: &[u8]) -> Result<String, String> {
    static CACHE: OnceLock<Mutex<HashMap<u64, String>>> = OnceLock::new();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut h);
        h.finish()
    };
    let cache = CACHE.get_or_init(Default::default);
    if let Some(text) = cache.lock_ok().get(&key) {
        return Ok(text.clone());
    }
    let text = scan_text(bytes, &recognize_windows)?;
    let mut map = cache.lock_ok();
    if map.len() >= CACHE_SIZE {
        map.clear();
    }
    map.insert(key, text.clone());
    Ok(text)
}

/// Picture of a PDF image object, or `None` for formats not handled (JPEG 2000, JBIG2, masks…).
pub fn decode(image: &lopdf::xobject::PdfImage) -> Option<Gray> {
    let width = u32::try_from(image.width).ok().filter(|w| *w > 0)?;
    let height = u32::try_from(image.height).ok().filter(|h| *h > 0)?;
    let filters = image.filters.clone().unwrap_or_default();
    let params = image.origin_dict.get(b"DecodeParms").ok().and_then(|p| match p {
        lopdf::Object::Dictionary(d) => Some(d.clone()),
        lopdf::Object::Array(a) => a.iter().find_map(|o| o.as_dict().ok().cloned()),
        _ => None,
    });
    let int = |key: &[u8], default: i64| params.as_ref().and_then(|d| d.get(key).ok()?.as_i64().ok()).unwrap_or(default);
    let flag = |key: &[u8]| params.as_ref().and_then(|d| d.get(key).ok()?.as_bool().ok()).unwrap_or(false);
    match filters.last().map(String::as_str) {
        Some("CCITTFaxDecode") if filters.len() == 1 => {
            // `/Decode [1 0]` inverts the picture once more.
            let inverted = image.origin_dict.get(b"Decode").ok().and_then(|d| d.as_array().ok()?.first()?.as_float().ok()) == Some(1.0);
            let fax = Fax {
                k: int(b"K", 0),
                width,
                height,
                black_is_1: flag(b"BlackIs1") != inverted,
                byte_align: flag(b"EncodedByteAlign"),
            };
            ccitt(image.content, &fax)
        }
        Some("DCTDecode") if filters.len() == 1 => jpeg(image.content),
        Some("FlateDecode") | None if filters.len() <= 1 => {
            let data = if filters.is_empty() { image.content.to_vec() } else { inflate(image.content)? };
            raw(&data, width, height, image.bits_per_component.unwrap_or(8), image.color_space.as_deref())
        }
        _ => None,
    }
}

/// How a CCITT picture is coded (`/DecodeParms` of the image).
#[derive(Debug, Clone, Copy, Default)]
pub struct Fax {
    /// < 0 = Group 4, 0 = Group 3 one-dimensional (Modified Huffman), > 0 = mixed (not handled).
    pub k: i64,
    pub width: u32,
    pub height: u32,
    /// The picture's black is stored as 1 bits (shown as white by DeviceGray).
    pub black_is_1: bool,
    /// Every row starts on a byte boundary (`EncodedByteAlign`).
    pub byte_align: bool,
}

/// Decodes CCITT fax data. Rows that cannot be decoded (a damaged end) stay white.
pub fn ccitt(data: &[u8], fax: &Fax) -> Option<Gray> {
    let w = u16::try_from(fax.width).ok()?;
    let total = (fax.width as usize).checked_mul(fax.height as usize)?;
    let mut pixels = Vec::with_capacity(total);
    let mut push = |line: &[u16]| {
        for c in fax::decoder::pels(line, w) {
            let black = (c == fax::Color::Black) != fax.black_is_1;
            pixels.push(if black { 0 } else { 255 });
        }
    };
    let rows = if fax.k < 0 {
        let reader = data.iter().map(|b| Ok::<u8, std::convert::Infallible>(*b));
        let mut decoder = fax::decoder::Group4Decoder::new(reader, w).ok()?;
        let mut rows = 0;
        while rows < fax.height {
            match decoder.advance() {
                Ok(fax::decoder::DecodeStatus::Incomplete) => push(decoder.transition()),
                _ => break,
            }
            rows += 1;
        }
        rows
    } else if fax.k == 0 {
        modified_huffman(data, fax, &mut push)
    } else {
        return None;
    };
    if rows == 0 {
        return None;
    }
    pixels.resize(total, if fax.black_is_1 { 0 } else { 255 });
    Some(Gray { width: fax.width, height: fax.height, pixels })
}

/// Group 3 one-dimensional rows (with or without EOL codes); returns the rows decoded.
fn modified_huffman(data: &[u8], fax: &Fax, push: &mut impl FnMut(&[u16])) -> u32 {
    let mut bits = SliceBits { data, pos: 0 };
    let mut line = Vec::new();
    let mut rows = 0;
    while rows < fax.height && bits.left() > 0 {
        if fax.byte_align {
            bits.pos = bits.pos.div_ceil(8) * 8;
        }
        // Optional EOL (fill zeros + 000000000001) before a row.
        while bits.peek_bits(12) == Some(1) || (bits.peek_bits(9) == Some(0) && bits.left() >= 12) {
            if bits.peek_bits(12) == Some(1) {
                bits.pos += 12;
            } else {
                bits.pos += 1;
            }
        }
        line.clear();
        let (mut a0, mut white) = (0u32, true);
        while a0 < fax.width {
            let run = run_length(&mut bits, white);
            let Some(run) = run else { return rows };
            a0 = (a0 + run as u32).min(fax.width);
            line.push(a0 as u16);
            white = !white;
        }
        push(&line);
        rows += 1;
    }
    rows
}

/// One run: make-up codes (multiples of 64) followed by a terminating code (< 64).
fn run_length(bits: &mut SliceBits, white: bool) -> Option<u16> {
    let mut sum = 0u16;
    loop {
        let n = if white { fax::maps::white::decode(bits)? } else { fax::maps::black::decode(bits)? };
        sum = sum.checked_add(n)?;
        if n < 64 {
            return Some(sum);
        }
    }
}

/// Bits of a byte slice, most significant first; past the end reads as zeros.
struct SliceBits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl SliceBits<'_> {
    fn left(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.pos)
    }

    fn peek_bits(&self, n: u8) -> Option<u16> {
        if self.left() < n as usize {
            return None;
        }
        let mut v = 0u16;
        for i in 0..n as usize {
            let p = self.pos + i;
            v = v << 1 | (self.data[p / 8] >> (7 - p % 8) & 1) as u16;
        }
        Some(v)
    }
}

impl fax::BitReader for SliceBits<'_> {
    type Error = ();

    fn peek(&self, bits: u8) -> Option<u16> {
        if self.left() == 0 {
            return None;
        }
        // Codes near the end may be shorter than the bits asked for: pad with zeros.
        let mut v = 0u16;
        for i in 0..bits as usize {
            let p = self.pos + i;
            let bit = self.data.get(p / 8).map_or(0, |b| b >> (7 - p % 8) & 1);
            v = v << 1 | bit as u16;
        }
        Some(v)
    }

    fn consume(&mut self, bits: u8) -> Result<(), ()> {
        if self.left() < bits as usize {
            return Err(());
        }
        self.pos += bits as usize;
        Ok(())
    }

    fn bits_to_byte_boundary(&self) -> u8 {
        ((8 - self.pos % 8) % 8) as u8
    }
}

fn jpeg(data: &[u8]) -> Option<Gray> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (width, height) = (info.width as u32, info.height as u32);
    (pixels.len() == (width * height) as usize).then_some(Gray { width, height, pixels })
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let stream = lopdf::Stream::new(lopdf::dictionary! {"Filter" => "FlateDecode"}, data.to_vec());
    stream.decompressed_content().ok()
}

/// Uncompressed samples: 1-bit (0 = black) or 8-bit gray / RGB / CMYK.
fn raw(data: &[u8], width: u32, height: u32, bits: i64, space: Option<&str>) -> Option<Gray> {
    let (w, h) = (width as usize, height as usize);
    let pixels: Vec<u8> = match (bits, space.unwrap_or("DeviceGray")) {
        (1, _) => {
            let row = w.div_ceil(8);
            (0..h)
                .flat_map(|y| (0..w).map(move |x| (y, x)))
                .map(|(y, x)| data.get(y * row + x / 8).map(|b| if b >> (7 - x % 8) & 1 == 1 { 255 } else { 0 }))
                .collect::<Option<_>>()?
        }
        (8, "DeviceGray") => data.get(..w * h)?.to_vec(),
        (8, "DeviceRGB") => data.get(..w * h * 3)?.chunks(3).map(|p| luma(p[0], p[1], p[2])).collect(),
        (8, "DeviceCMYK") => data
            .get(..w * h * 4)?
            .chunks(4)
            .map(|p| {
                let k = 255 - p[3] as u16;
                let ch = |c: u8| ((255 - c as u16) * k / 255) as u8;
                luma(ch(p[0]), ch(p[1]), ch(p[2]))
            })
            .collect(),
        _ => return None,
    };
    Some(Gray { width, height, pixels })
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000) as u8
}

/// Shrinks the picture (box filter, whole factors) so its longer side is at most `side`;
/// smaller pictures are returned as they are.
pub fn fit(img: &Gray, side: u32) -> Gray {
    let longer = img.width.max(img.height);
    if longer <= side {
        return img.clone();
    }
    let f = longer.div_ceil(side);
    let (w, h) = (img.width / f, img.height / f);
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0u32;
            for dy in 0..f {
                let row = ((y * f + dy) * img.width) as usize;
                for dx in 0..f {
                    sum += img.pixels[row + (x * f + dx) as usize] as u32;
                }
            }
            pixels.push((sum / (f * f)) as u8);
        }
    }
    Gray { width: w, height: h, pixels }
}

/// Windows OCR (languages of the user's profile, e.g. Polish).
#[cfg(windows)]
pub fn recognize_windows(img: &Gray) -> Result<String, String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Security::Cryptography::CryptographicBuffer;
    let e = |e: windows::core::Error| format!("OCR: {}", e.message());
    let max = OcrEngine::MaxImageDimension().map_err(e)?;
    let img = if img.width.max(img.height) > max { fit(img, max) } else { img.clone() };
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "brak języka rozpoznawania tekstu w systemie Windows (Ustawienia → Czas i język)".to_string())?;
    let buffer = CryptographicBuffer::CreateFromByteArray(&img.pixels).map_err(e)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Gray8, img.width as i32, img.height as i32)
        .map_err(e)?;
    let result = engine.RecognizeAsync(&bitmap).map_err(e)?.join().map_err(e)?;
    let mut lines = Vec::new();
    for line in result.Lines().map_err(e)? {
        lines.push(line.Text().map_err(e)?.to_string());
    }
    Ok(lines.join("\n"))
}

#[cfg(not(windows))]
pub fn recognize_windows(_: &Gray) -> Result<String, String> {
    Err("rozpoznawanie tekstu jest dostępne tylko w systemie Windows".into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A picture with a black square in the middle.
    fn square(width: u32, height: u32) -> Gray {
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| if x >= width / 4 && x < width * 3 / 4 && y >= height / 4 && y < height * 3 / 4 { 0 } else { 255 })
            .collect();
        Gray { width, height, pixels }
    }

    pub fn g4(img: &Gray) -> Vec<u8> {
        let mut enc = fax::encoder::Encoder::new(fax::VecWriter::new());
        for row in img.pixels.chunks(img.width as usize) {
            let pels = row.iter().map(|p| if *p < 128 { fax::Color::Black } else { fax::Color::White });
            enc.encode_line(pels, img.width as u16).unwrap();
        }
        enc.finish().unwrap().finish()
    }

    /// A PDF whose pages are only pictures (CCITT G4), like a scanner makes.
    pub fn scanned_pdf(pages: &[Gray]) -> Vec<u8> {
        use lopdf::content::{Content, Operation};
        use lopdf::{dictionary, Document, Object, Stream};
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::new();
        for img in pages {
            let image = Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => img.width as i64, "Height" => img.height as i64,
                    "ColorSpace" => "DeviceGray", "BitsPerComponent" => 1, "Filter" => "CCITTFaxDecode",
                    "DecodeParms" => dictionary! {"K" => -1, "Columns" => img.width as i64, "Rows" => img.height as i64},
                },
                g4(img),
            );
            let image_id = doc.add_object(image);
            let content = Content {
                operations: vec![
                    Operation::new("q", vec![]),
                    Operation::new("cm", vec![595.into(), 0.into(), 0.into(), 842.into(), 0.into(), 0.into()]),
                    Operation::new("Do", vec!["Im0".into()]),
                    Operation::new("Q", vec![]),
                ],
            };
            let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let resources = dictionary! {"XObject" => dictionary! {"Im0" => image_id}};
            kids.push(Object::from(doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages_id, "Contents" => content_id, "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            })));
        }
        let count = kids.len() as i64;
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => kids, "Count" => count}));
        let catalog_id = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
        doc.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    }

    fn fax(k: i64, img: &Gray) -> Fax {
        Fax { k, width: img.width, height: img.height, ..Fax::default() }
    }

    /// Group 3 one-dimensional coding of `img` (`eol`: EOL before each row, `align`: rows on bytes).
    fn mh(img: &Gray, eol: bool, align: bool) -> Vec<u8> {
        let mut bits: Vec<bool> = Vec::new();
        let put = |b: fax::Bits, bits: &mut Vec<bool>| (0..b.len).rev().for_each(|i| bits.push(b.data >> i & 1 == 1));
        for row in img.pixels.chunks(img.width as usize) {
            if align {
                while bits.len() % 8 != 0 {
                    bits.push(false);
                }
            }
            if eol {
                put(fax::Bits { data: 1, len: 12 }, &mut bits);
            }
            let mut white = true;
            let mut i = 0;
            while i < row.len() {
                let n = row[i..].iter().take_while(|p| (**p > 127) == white).count();
                let enc = |v: u16| if white { fax::maps::white::encode(v) } else { fax::maps::black::encode(v) };
                let mut left = n as u16;
                while left >= 64 {
                    let m = (left / 64 * 64).min(1728);
                    put(enc(m).unwrap(), &mut bits);
                    left -= m;
                }
                put(enc(left).unwrap(), &mut bits);
                i += n;
                white = !white;
            }
        }
        bits.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |b, (i, v)| b | (*v as u8) << (7 - i))).collect()
    }

    #[test]
    fn group_4_fax_data_is_decoded_black_on_white() {
        let img = square(40, 24);
        assert_eq!(ccitt(&g4(&img), &fax(-1, &img)).unwrap(), img);
    }

    #[test]
    fn group_3_rows_without_eol_codes_are_decoded() {
        // What scanners put into PDFs as `/K 0`: Modified Huffman rows one after another.
        let img = square(200, 30);
        assert_eq!(ccitt(&mh(&img, false, false), &fax(0, &img)).unwrap(), img);
        assert_eq!(ccitt(&mh(&img, true, false), &fax(0, &img)).unwrap(), img, "with EOL codes");
        let aligned = Fax { byte_align: true, ..fax(0, &img) };
        assert_eq!(ccitt(&mh(&img, false, true), &aligned).unwrap(), img, "rows on byte boundaries");
    }

    #[test]
    fn a_damaged_end_leaves_the_rest_white() {
        let img = square(40, 24);
        let mut data = g4(&img);
        data.truncate(data.len() / 2);
        let out = ccitt(&data, &fax(-1, &img)).unwrap();
        assert_eq!(out.pixels.len(), img.pixels.len());
        assert_eq!(out.pixels[..40 * 6], img.pixels[..40 * 6]);
    }

    #[test]
    fn black_is_1_inverts_the_picture() {
        let img = square(16, 8);
        let inverted = ccitt(&g4(&img), &Fax { black_is_1: true, ..fax(-1, &img) }).unwrap();
        assert!(inverted.pixels.iter().zip(&img.pixels).all(|(a, b)| *a == 255 - *b));
    }

    #[test]
    fn large_pictures_are_scaled_down_to_the_side_limit() {
        let img = square(100, 60);
        let small = fit(&img, 50);
        assert_eq!((small.width, small.height), (50, 30));
        assert_eq!(small.pixels[15 * 50 + 25], 0, "the square stays black");
        assert_eq!(small.pixels[0], 255);
        assert_eq!(fit(&img, 200), img, "small pictures stay as they are");
    }

    #[test]
    fn raw_rgb_and_one_bit_samples_become_gray() {
        let rgb = raw(&[255, 255, 255, 0, 0, 0], 2, 1, 8, Some("DeviceRGB")).unwrap();
        assert_eq!(rgb.pixels, vec![255, 0]);
        let bits = raw(&[0b1000_0000], 2, 1, 1, Some("DeviceGray")).unwrap();
        assert_eq!(bits.pixels, vec![255, 0]);
        assert!(raw(&[1], 2, 2, 8, None).is_none(), "too little data");
    }

    #[test]
    fn every_page_picture_goes_to_the_recognizer_in_order() {
        let pdf = scanned_pdf(&[square(64, 80), square(32, 40)]);
        let seen = std::cell::RefCell::new(Vec::new());
        let recognize = |g: &Gray| {
            seen.borrow_mut().push((g.width, g.height));
            Ok(format!("tekst {}", g.width))
        };
        let text = scan_text(&pdf, &recognize).unwrap();
        assert_eq!(*seen.borrow(), vec![(64, 80), (32, 40)]);
        assert_eq!(text, "[strona 1]\ntekst 64\n\n[strona 2]\ntekst 32");
    }

    #[test]
    fn a_pdf_without_pictures_is_an_error() {
        let pdf = crate::attachments::tests::pdf_with("");
        assert!(scan_text(&pdf, &|_| Ok("x".into())).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_ocr_reads_a_blank_page_as_no_text() {
        // Needs a recognition language (any Windows with a display language has one).
        match recognize_windows(&Gray { width: 200, height: 100, pixels: vec![255; 20_000] }) {
            Ok(text) => assert_eq!(text.trim(), ""),
            Err(e) => assert!(e.contains("języka"), "{e}"),
        }
    }
}
