//! Scrittura di PDF 1.7 con immagini JPEG e livello di testo invisibile.
//!
//! Il file viene composto direttamente, senza dipendenze esterne: catalogo,
//! albero delle pagine, un XObject immagine per pagina (filtro `DCTDecode`),
//! un content stream con il testo in modalità rendering 3 e una tabella xref
//! classica. Tutti gli offset sono calcolati mentre si scrive, quindi la
//! `startxref` finale punta esattamente alla tabella.
//!
//! Scelte di formato:
//! - una sola immagine per pagina, disegnata a tutta pagina con `cm`;
//! - font base `Helvetica` con codifica `WinAnsiEncoding`, così il testo è
//!   ricercabile e copiabile dai viewer più diffusi;
//! - le stringhe sono codificate byte per byte in WinAnsi e protette con
//!   escape ottali, quindi il content stream resta ASCII puro.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{bail, Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;
use scannio_core::image::{Gray, Rgb};

/// Parola riconosciuta su una pagina.
///
/// `x` e `y` sono espressi in punti PDF con origine nell'angolo in alto a
/// sinistra (come nelle coordinate immagine); la conversione verso il sistema
/// di riferimento PDF (origine in basso a sinistra) avviene in scrittura.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextWord {
    /// Testo della parola.
    pub text: String,
    /// Ascissa del punto di ancoraggio, in punti PDF.
    pub x: f32,
    /// Ordinata del punto di ancoraggio, in punti PDF (dall'alto).
    pub y: f32,
    /// Corpo del carattere in punti.
    pub size: f32,
}

/// Pagina a colori pronta per l'esportazione.
#[derive(Clone, Debug)]
pub struct PdfPage {
    /// Immagine RGB8 della pagina.
    pub image: Rgb,
    /// Risoluzione usata per convertire i pixel in punti (1 px = 72/dpi pt).
    pub dpi: f32,
    /// Testo da sovrapporre in modo invisibile.
    pub text: Vec<TextWord>,
}

/// Pagina in scala di grigi pronta per l'esportazione.
#[derive(Clone, Debug)]
pub struct GrayPage {
    /// Immagine a un canale della pagina.
    pub image: Gray,
    /// Risoluzione usata per convertire i pixel in punti.
    pub dpi: f32,
    /// Testo da sovrapporre in modo invisibile.
    pub text: Vec<TextWord>,
}

/// Metadati e qualità di compressione del PDF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfOptions {
    /// Titolo del documento (`/Title`).
    pub title: String,
    /// Autore (`/Author`).
    pub author: String,
    /// Oggetto (`/Subject`).
    pub subject: String,
    /// Qualità JPEG delle pagine, nell'intervallo 1..=100.
    pub jpeg_quality: u8,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            author: String::new(),
            subject: String::new(),
            // Compromesso qualità/dimensione ragionevole per scansioni a colori.
            jpeg_quality: 85,
        }
    }
}

/// Scrive un PDF 1.7 con una pagina per elemento di `pages`.
///
/// Restituisce un errore se `pages` è vuoto, se una pagina ha dimensioni nulle
/// o se la codifica JPEG fallisce. Il file viene creato ex novo (sovrascritto).
pub fn write_pdf(path: &Path, pages: &[PdfPage], opts: &PdfOptions) -> Result<()> {
    let refs: Vec<PageRef<'_>> = pages
        .iter()
        .map(|page| PageRef {
            pixels: Samples::Rgb(&page.image),
            dpi: page.dpi,
            text: page.text.as_slice(),
        })
        .collect();
    write_document(path, &refs, opts)
}

/// Scrive un PDF 1.7 in scala di grigi (immagini JPEG `DeviceGray`).
///
/// Rispetto a [`write_pdf`] usa un solo canale per pixel, quindi il file è più
/// piccolo a parità di risoluzione.
pub fn write_pdf_gray(path: &Path, pages: &[GrayPage], opts: &PdfOptions) -> Result<()> {
    let refs: Vec<PageRef<'_>> = pages
        .iter()
        .map(|page| PageRef {
            pixels: Samples::Gray(&page.image),
            dpi: page.dpi,
            text: page.text.as_slice(),
        })
        .collect();
    write_document(path, &refs, opts)
}

/// Scrive un PDF 1.7 incorporando JPEG già codificati (nessuna ricodifica).
pub fn write_pdf_jpeg(path: &Path, pages: &[JpegPage], opts: &PdfOptions) -> Result<()> {
    let refs: Vec<PageRef<'_>> = pages
        .iter()
        .map(|page| PageRef {
            pixels: Samples::Jpeg {
                bytes: page.jpeg.as_slice(),
                width: page.width,
                height: page.height,
            },
            dpi: page.dpi,
            text: page.text.as_slice(),
        })
        .collect();
    write_document(path, &refs, opts)
}

// ---------------------------------------------------------------------------
// Astrazione sulle sorgenti immagine
// ---------------------------------------------------------------------------

/// Immagine di pagina vista come RGB o scala di grigi.
enum Samples<'a> {
    Rgb(&'a Rgb),
    Gray(&'a Gray),
    Jpeg {
        bytes: &'a [u8],
        width: usize,
        height: usize,
    },
}

impl Samples<'_> {
    fn width(&self) -> usize {
        match self {
            Samples::Rgb(image) => image.w,
            Samples::Gray(image) => image.w,
            Samples::Jpeg { width, .. } => *width,
        }
    }

    fn height(&self) -> usize {
        match self {
            Samples::Rgb(image) => image.h,
            Samples::Gray(image) => image.h,
            Samples::Jpeg { height, .. } => *height,
        }
    }

    fn channels(&self) -> usize {
        match self {
            Samples::Rgb(_) => 3,
            Samples::Gray(_) => 1,
            Samples::Jpeg { .. } => 3,
        }
    }

    fn color_space(&self) -> &'static str {
        match self {
            Samples::Rgb(_) => "/DeviceRGB",
            Samples::Gray(_) => "/DeviceGray",
            Samples::Jpeg { .. } => "/DeviceRGB",
        }
    }

    /// Controlla che dimensioni e buffer siano coerenti prima di scrivere.
    fn validate(&self) -> Result<()> {
        let (width, height) = (self.width(), self.height());
        if width == 0 || height == 0 {
            bail!("pagina con dimensioni nulle ({width}x{height})");
        }
        // Il codificatore JPEG lavora su dimensioni a 16 bit.
        if width > 65_535 || height > 65_535 {
            bail!("pagina troppo grande per JPEG ({width}x{height}, massimo 65535)");
        }
        let expected = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(self.channels()))
            .context("dimensioni della pagina fuori scala")?;
        if let Samples::Jpeg { bytes, .. } = self {
            if bytes.is_empty() {
                bail!("pagina JPEG vuota");
            }
            return Ok(());
        }
        let actual = match self {
            Samples::Rgb(image) => image.data.len(),
            Samples::Gray(image) => image.data.len(),
            Samples::Jpeg { .. } => 0,
        };
        if expected != actual {
            bail!(
                "buffer della pagina incoerente: attesi {expected} byte, trovati {actual} \
                 ({width}x{height}, {} canali)",
                self.channels()
            );
        }
        Ok(())
    }

    /// Codifica la pagina in JPEG (4:4:4: il codificatore di `image` 0.25 usa
    /// fattori di campionamento 1x1, quindi nessun sottocampionamento chroma).
    fn encode_jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        if let Samples::Jpeg { bytes, .. } = self {
            return Ok(bytes.to_vec());
        }
        let quality = quality.clamp(1, 100);
        let mut buffer = Vec::new();
        let result = {
            let mut encoder = JpegEncoder::new_with_quality(&mut buffer, quality);
            let (width, height) = (self.width() as u32, self.height() as u32);
            match self {
                Samples::Rgb(image) => {
                    encoder.encode(&image.data, width, height, ExtendedColorType::Rgb8)
                }
                Samples::Gray(image) => {
                    encoder.encode(&image.data, width, height, ExtendedColorType::L8)
                }
                Samples::Jpeg { .. } => unreachable!(),
            }
        };
        result.context("codifica JPEG della pagina non riuscita")?;
        Ok(buffer)
    }
}

/// Pagina già codificata in JPEG.
///
/// Incorporare i byte JPEG così come sono evita una seconda codifica: si
/// preserva la qualità dell'immagine salvata su disco e il PDF resta più
/// piccolo (è quello che fa `img2pdf`).
pub struct JpegPage {
    pub jpeg: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub dpi: f32,
    pub text: Vec<TextWord>,
}

/// Vista interna di una pagina da scrivere.
struct PageRef<'a> {
    pixels: Samples<'a>,
    dpi: f32,
    text: &'a [TextWord],
}

// ---------------------------------------------------------------------------
// Scrittura del documento
// ---------------------------------------------------------------------------

/// Scrittore con conteggio dei byte, necessario per gli offset della xref.
struct DocWriter {
    out: BufWriter<File>,
    pos: u64,
    /// Offset del corpo di ogni oggetto, indicizzato per numero (1-based).
    offsets: Vec<u64>,
}

impl DocWriter {
    fn create(path: &Path, object_count: usize) -> Result<Self> {
        let file = File::create(path)
            .with_context(|| format!("impossibile creare il PDF {}", path.display()))?;
        Ok(Self {
            out: BufWriter::new(file),
            pos: 0,
            offsets: vec![0; object_count + 1],
        })
    }

    fn bytes(&mut self, data: &[u8]) -> Result<()> {
        self.out
            .write_all(data)
            .context("scrittura del PDF non riuscita")?;
        self.pos += data.len() as u64;
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<()> {
        self.bytes(text.as_bytes())
    }

    /// Registra l'offset corrente e apre `N 0 obj`.
    fn begin_object(&mut self, number: usize) -> Result<()> {
        self.offsets[number] = self.pos;
        let header = format!("{number} 0 obj\n");
        self.text(&header)
    }

    fn end_object(&mut self) -> Result<()> {
        self.text("endobj\n")
    }

    fn flush(mut self) -> Result<()> {
        self.out.flush().context("chiusura del PDF non riuscita")
    }
}

/// Corpo condiviso da [`write_pdf`] e [`write_pdf_gray`].
fn write_document(path: &Path, pages: &[PageRef<'_>], opts: &PdfOptions) -> Result<()> {
    if pages.is_empty() {
        bail!("un PDF deve contenere almeno una pagina");
    }
    for page in pages {
        page.pixels.validate()?;
    }

    let page_count = pages.len();
    // 1 catalogo, 2 albero pagine, 3 font, 4 info, poi 3 oggetti per pagina.
    let object_count = 4 + 3 * page_count;
    let mut doc = DocWriter::create(path, object_count)?;

    doc.bytes(b"%PDF-1.7\n")?;
    // Commento binario che segnala ai trasferimenti testuali che il file è binario.
    doc.bytes(b"%\xE2\xE3\xCF\xD3\n")?;

    // 1: catalogo.
    doc.begin_object(1)?;
    doc.text("<< /Type /Catalog /Pages 2 0 R >>\n")?;
    doc.end_object()?;

    // 2: albero delle pagine.
    let mut kids = String::from("[");
    for index in 0..page_count {
        if index > 0 {
            kids.push(' ');
        }
        let _ = write!(kids, "{} 0 R", 5 + index * 3);
    }
    kids.push(']');
    doc.begin_object(2)?;
    doc.text(&format!(
        "<< /Type /Pages /Kids {kids} /Count {page_count} >>\n"
    ))?;
    doc.end_object()?;

    // 3: font base con codifica WinAnsi (copre le lingue occidentali).
    doc.begin_object(3)?;
    doc.text("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\n")?;
    doc.end_object()?;

    // 4: dizionario delle informazioni.
    doc.begin_object(4)?;
    doc.text(&build_info(opts))?;
    doc.end_object()?;

    for (index, page) in pages.iter().enumerate() {
        let page_obj = 5 + index * 3;
        let content_obj = page_obj + 1;
        let image_obj = page_obj + 2;

        let (page_w, page_h) = page_size(page.pixels.width(), page.pixels.height(), page.dpi);
        let content = build_content(page_w, page_h, page.text);
        let jpeg = page.pixels.encode_jpeg(opts.jpeg_quality)?;

        // Pagina: immagine a tutta pagina e content stream associato.
        doc.begin_object(page_obj)?;
        doc.text(&format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] \
             /Resources << /XObject << /Im0 {image_obj} 0 R >> \
             /Font << /F1 3 0 R >> >> /Contents {content_obj} 0 R >>\n",
            fmt_num(page_w),
            fmt_num(page_h)
        ))?;
        doc.end_object()?;

        // Content stream: prima l'immagine, poi il testo invisibile.
        doc.begin_object(content_obj)?;
        doc.text(&format!("<< /Length {} >>\nstream\n", content.len()))?;
        doc.text(&content)?;
        doc.text("\nendstream\n")?;
        doc.end_object()?;

        // XObject immagine: JPEG incorporato così com'è.
        doc.begin_object(image_obj)?;
        doc.text(&format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} \
             /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            page.pixels.width(),
            page.pixels.height(),
            page.pixels.color_space(),
            jpeg.len()
        ))?;
        doc.bytes(&jpeg)?;
        doc.text("\nendstream\n")?;
        doc.end_object()?;
    }

    // Tabella xref: una voce libera più una voce per ogni oggetto.
    let xref_offset = doc.pos;
    doc.text(&format!("xref\n0 {}\n", object_count + 1))?;
    doc.text("0000000000 65535 f \n")?;
    for number in 1..=object_count {
        let offset = doc.offsets[number];
        doc.text(&format!("{offset:010} 00000 n \n"))?;
    }

    let id = document_id(opts, pages);
    doc.text(&format!(
        "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R /ID [<{id}> <{id}>] >>\n\
         startxref\n{xref_offset}\n%%EOF\n",
        object_count + 1
    ))?;

    doc.flush()?;
    log::debug!(
        "PDF scritto: {page_count} pagine, {object_count} oggetti, {xref_offset} byte prima della xref"
    );
    Ok(())
}

/// Dimensioni della pagina in punti PDF (1 pt = 1/72 di pollice).
///
/// Un DPI non valido viene trattato come 72, cioè 1 px = 1 pt; la dimensione
/// minima è 1 pt per non produrre un `MediaBox` degenere.
fn page_size(width_px: usize, height_px: usize, dpi: f32) -> (f32, f32) {
    let dpi = if dpi.is_finite() && dpi >= 1.0 { dpi } else { 72.0 };
    let width = (width_px as f32 * 72.0 / dpi).max(1.0);
    let height = (height_px as f32 * 72.0 / dpi).max(1.0);
    (width, height)
}

/// Costruisce il content stream: immagine a tutta pagina e parole invisibili.
fn build_content(page_w: f32, page_h: f32, text: &[TextWord]) -> String {
    let mut content = String::new();
    // `cm` scala l'unità immagine (1 px) sulle dimensioni della pagina.
    let _ = write!(
        content,
        "q\n{} 0 0 {} 0 0 cm\n/Im0 Do\nQ\n",
        fmt_num(page_w),
        fmt_num(page_h)
    );

    for word in text {
        let escaped = escape_pdf_string(&word.text);
        if escaped.is_empty() {
            continue;
        }
        let size = if word.size.is_finite() && word.size > 0.1 {
            word.size
        } else {
            10.0
        };
        let x = if word.x.is_finite() { word.x } else { 0.0 };
        let y = if word.y.is_finite() { word.y } else { 0.0 };
        // Le coordinate arrivano dall'alto: la baseline PDF è y_pdf = altezza - (y + corpo).
        let baseline = page_h - (y + size);
        let _ = write!(
            content,
            "BT\n/F1 {} Tf\n3 Tr\n{} {} Td\n({}) Tj\nET\n",
            fmt_num(size),
            fmt_num(x),
            fmt_num(baseline),
            escaped
        );
    }

    content
}

/// Dizionario `/Info` con i metadati non vuoti.
fn build_info(opts: &PdfOptions) -> String {
    let mut info = String::from("<< ");
    for (key, value) in [
        ("Title", &opts.title),
        ("Author", &opts.author),
        ("Subject", &opts.subject),
    ] {
        if !value.trim().is_empty() {
            let _ = write!(info, "/{key} ({}) ", escape_pdf_string(value));
        }
    }
    info.push_str("/Producer (scannio) /Creator (scannio) >>\n");
    info
}

/// Formatta un numero reale per la sintassi PDF, senza zeri superflui.
fn fmt_num(value: f32) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    // Tre decimali bastano per i punti PDF (1/1000 di punto).
    let rounded = (value * 1000.0).round() / 1000.0;
    let mut text = format!("{rounded:.3}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        text = String::from("0");
    }
    text
}

/// Converte un carattere nel byte WinAnsi corrispondente.
///
/// Restituisce `None` per i caratteri non rappresentabili; il chiamante li
/// sostituisce con `?`. I caratteri di controllo diventano spazi.
fn win_ansi_byte(ch: char) -> Option<u8> {
    match ch {
        '\n' | '\r' | '\t' => Some(b' '),
        ' '..='~' => Some(ch as u8),
        // Latin-1: i byte alti coincidono con i code point U+0080..=U+00FF.
        '\u{0080}'..='\u{00FF}' => Some(ch as u8),
        // Caratteri tipografici presenti nella tabella WinAnsi ma fuori da Latin-1.
        '\u{20AC}' => Some(0x80), // €
        '\u{201A}' => Some(0x82), // ‚
        '\u{0192}' => Some(0x83), // ƒ
        '\u{201E}' => Some(0x84), // „
        '\u{2026}' => Some(0x85), // …
        '\u{2020}' => Some(0x86), // †
        '\u{2021}' => Some(0x87), // ‡
        '\u{02C6}' => Some(0x88), // ˆ
        '\u{2030}' => Some(0x89), // ‰
        '\u{0160}' => Some(0x8A), // Š
        '\u{2039}' => Some(0x8B), // ‹
        '\u{0152}' => Some(0x8C), // Œ
        '\u{017D}' => Some(0x8E), // Ž
        '\u{2018}' => Some(0x91), // ‘
        '\u{2019}' => Some(0x92), // ’
        '\u{201C}' => Some(0x93), // “
        '\u{201D}' => Some(0x94), // ”
        '\u{2022}' => Some(0x95), // •
        '\u{2013}' => Some(0x96), // –
        '\u{2014}' => Some(0x97), // —
        '\u{02DC}' => Some(0x98), // ˜
        '\u{2122}' => Some(0x99), // ™
        '\u{0161}' => Some(0x9A), // š
        '\u{203A}' => Some(0x9B), // ›
        '\u{0153}' => Some(0x9C), // œ
        '\u{017E}' => Some(0x9E), // ž
        '\u{0178}' => Some(0x9F), // Ÿ
        _ => None,
    }
}

/// Codifica una stringa come letterale PDF `( ... )` con escape sicuri.
///
/// I byte fuori dall'intervallo stampabile ASCII diventano escape ottali a tre
/// cifre, quindi il content stream può essere trattato come testo ovunque.
fn escape_pdf_string(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        let byte = win_ansi_byte(ch).unwrap_or(b'?');
        match byte {
            b'(' => escaped.push_str("\\("),
            b')' => escaped.push_str("\\)"),
            b'\\' => escaped.push_str("\\\\"),
            0x20..=0x7E => escaped.push(byte as char),
            _ => {
                let _ = write!(escaped, "\\{byte:03o}");
            }
        }
    }
    escaped
}

/// Identificativo di documento deterministico (32 cifre esadecimali).
///
/// Non è un hash crittografico: serve solo a dare un `/ID` stabile e diverso
/// per contenuti diversi, così i viewer non considerano identici due PDF.
fn document_id(opts: &PdfOptions, pages: &[PageRef<'_>]) -> String {
    let mut high = 0xcbf2_9ce4_8422_2325u64;
    let mut low = 0x9e37_79b9_7f4a_7c15u64;
    let page_count = (pages.len() as u64).to_le_bytes();
    let metadata: [&[u8]; 4] = [
        opts.title.as_bytes(),
        opts.author.as_bytes(),
        opts.subject.as_bytes(),
        &page_count,
    ];
    for part in metadata {
        for &byte in part {
            high = fnv1a(high, byte);
            low = fnv1a(low, byte.rotate_left(3));
        }
        high = fnv1a(high, 0xFF);
        low = fnv1a(low, 0x01);
    }
    for page in pages {
        for value in [page.pixels.width() as u64, page.pixels.height() as u64] {
            for &byte in value.to_le_bytes().iter() {
                high = fnv1a(high, byte);
                low = fnv1a(low, byte);
            }
        }
        for &byte in page.dpi.to_bits().to_le_bytes().iter() {
            high = fnv1a(high, byte);
        }
        for &byte in (page.text.len() as u64).to_le_bytes().iter() {
            low = fnv1a(low, byte);
        }
    }
    format!("{high:016x}{low:016x}")
}

#[inline]
fn fnv1a(state: u64, byte: u8) -> u64 {
    (state ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{contains, rfind, unique_file};
    use std::fs;

    /// Pagina 300x400 con rettangolo colorato e una parola di testo.
    fn sample_page(rect: [u8; 3], word: &str) -> PdfPage {
        let mut image = Rgb::new(300, 400, 250);
        for y in 60..160 {
            for x in 40..200 {
                image.set(x, y, rect);
            }
        }
        PdfPage {
            image,
            dpi: 150.0,
            text: vec![TextWord {
                text: word.to_string(),
                x: 20.0,
                y: 30.0,
                size: 12.0,
            }],
        }
    }

    fn write_sample(tag: &str) -> Vec<u8> {
        let pages = vec![
            sample_page([200, 30, 40], "Ciao (mondo)"),
            sample_page([20, 80, 200], "seconda pagina"),
        ];
        let path = unique_file(tag, "pdf");
        let opts = PdfOptions {
            title: "Prova (titolo)".to_string(),
            author: "Scannio".to_string(),
            subject: "Esportazione".to_string(),
            jpeg_quality: 90,
        };
        write_pdf(&path, &pages, &opts).expect("scrittura PDF");
        let data = fs::read(&path).expect("lettura PDF");
        fs::remove_file(&path).ok();
        data
    }

    #[test]
    fn pdf_structure_is_valid() {
        let data = write_sample("struttura");

        assert!(data.starts_with(b"%PDF-1.7"), "intestazione PDF assente");
        assert!(contains(&data, b"/DCTDecode"), "filtro JPEG assente");
        assert!(
            data.len() > 1024,
            "PDF troppo piccolo: {} byte",
            data.len()
        );
        assert!(contains(&data, b"/Count 2"), "conteggio pagine errato");
        assert!(
            contains(&data, b"/Title (Prova \\(titolo\\))"),
            "titolo non codificato correttamente"
        );
        assert!(
            contains(&data, b"(Ciao \\(mondo\\)) Tj"),
            "testo della prima pagina assente"
        );
        assert!(
            contains(&data, b"3 Tr"),
            "modalità di rendering invisibile assente"
        );
        assert!(data.ends_with(b"%%EOF\n"), "marcatore EOF assente");
    }

    #[test]
    fn startxref_points_to_xref_table() {
        let data = write_sample("xref");
        let position = rfind(&data, b"startxref").expect("startxref assente");
        let tail = &data[position + b"startxref".len()..];
        let offset: usize = std::str::from_utf8(&tail[..tail.len().min(32)])
            .expect("startxref non UTF-8")
            .split_whitespace()
            .next()
            .expect("offset startxref assente")
            .parse()
            .expect("offset startxref non numerico");

        assert!(offset < data.len(), "offset startxref fuori dal file");
        let table = &data[offset..];
        assert!(
            table.starts_with(b"xref\n"),
            "startxref non punta alla tabella xref"
        );

        // Verifica ogni voce della sottosezione: deve puntare a "N 0 obj".
        let mut lines = table.split(|&byte| byte == b'\n');
        assert_eq!(lines.next(), Some(&b"xref"[..]));
        let header = std::str::from_utf8(lines.next().expect("intestazione xref"))
            .expect("intestazione xref non UTF-8");
        let mut parts = header.split_whitespace();
        let first: usize = parts.next().expect("primo indice").parse().unwrap();
        let count: usize = parts.next().expect("numero voci").parse().unwrap();
        assert_eq!(first, 0);
        // 4 oggetti fissi + 3 oggetti per ognuna delle 2 pagine, più la voce libera.
        assert_eq!(count, 1 + 4 + 3 * 2);
        assert_eq!(
            lines.next(),
            Some(&b"0000000000 65535 f "[..]),
            "voce libera malformata"
        );
        for number in 1..count {
            let entry = std::str::from_utf8(lines.next().expect("voce xref mancante"))
                .expect("voce xref non UTF-8");
            let object_offset: usize = entry[..10].parse().expect("offset xref non numerico");
            assert_eq!(&entry[10..], " 00000 n ", "formato voce xref errato");
            let expected = format!("{number} 0 obj");
            assert!(
                data[object_offset..].starts_with(expected.as_bytes()),
                "la voce {number} punta a {object_offset} invece che a \"{expected}\""
            );
        }
    }

    #[test]
    fn metadata_and_ids_are_stable() {
        let pages = vec![sample_page([10, 20, 30], "uno")];
        let opts = PdfOptions {
            title: "Titolo".to_string(),
            author: String::new(),
            subject: String::new(),
            jpeg_quality: 80,
        };
        let first = unique_file("id-1", "pdf");
        let second = unique_file("id-2", "pdf");
        write_pdf(&first, &pages, &opts).expect("prima scrittura");
        write_pdf(&second, &pages, &opts).expect("seconda scrittura");
        let a = fs::read(&first).expect("lettura primo PDF");
        let b = fs::read(&second).expect("lettura secondo PDF");
        fs::remove_file(&first).ok();
        fs::remove_file(&second).ok();

        assert_eq!(a, b, "lo stesso contenuto deve produrre lo stesso PDF");
        assert!(contains(&a, b"/Producer (scannio)"));
        assert!(!contains(&a, b"/Author"), "autore vuoto non deve comparire");
        assert!(contains(&a, b"/ID [<"));
    }

    #[test]
    fn text_escaping_matches_winansi() {
        assert_eq!(escape_pdf_string("a(b)c\\"), "a\\(b\\)c\\\\");
        assert_eq!(escape_pdf_string("perché"), "perch\\351");
        assert_eq!(escape_pdf_string("€ 100"), "\\200 100");
        assert_eq!(escape_pdf_string("“virgolette”"), "\\223virgolette\\224");
        // Un ideogramma non è rappresentabile in WinAnsi: sostituito da '?'.
        assert_eq!(escape_pdf_string("漢"), "?");
        assert_eq!(escape_pdf_string("riga\nnuova"), "riga nuova");
    }

    #[test]
    fn numbers_are_formatted_compactly() {
        assert_eq!(fmt_num(144.0), "144");
        assert_eq!(fmt_num(0.5), "0.5");
        assert_eq!(fmt_num(-12.25), "-12.25");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(f32::NAN), "0");
    }

    #[test]
    fn page_size_uses_dpi() {
        let (w, h) = page_size(300, 400, 150.0);
        assert!((w - 144.0).abs() < 1e-3);
        assert!((h - 192.0).abs() < 1e-3);
        // DPI non valido: 1 px = 1 pt.
        assert_eq!(page_size(10, 20, 0.0), (10.0, 20.0));
    }

    #[test]
    fn empty_document_is_rejected() {
        let path = unique_file("vuoto", "pdf");
        let error = write_pdf(&path, &[], &PdfOptions::default());
        assert!(error.is_err(), "un PDF senza pagine deve fallire");
        fs::remove_file(&path).ok();
    }

    #[test]
    fn gray_pdf_uses_device_gray() {
        let mut image = Gray::new(200, 100, 240);
        for y in 20..80 {
            for x in 10..90 {
                image.set(x, y, 20);
            }
        }
        let pages = vec![GrayPage {
            image,
            dpi: 200.0,
            text: vec![TextWord {
                text: "grigio".to_string(),
                x: 5.0,
                y: 5.0,
                size: 9.0,
            }],
        }];
        let path = unique_file("gray", "pdf");
        write_pdf_gray(&path, &pages, &PdfOptions::default()).expect("PDF grigio");
        let data = fs::read(&path).expect("lettura PDF grigio");
        fs::remove_file(&path).ok();
        assert!(data.starts_with(b"%PDF-1.7"));
        assert!(contains(&data, b"/DeviceGray"));
        assert!(contains(&data, b"/DCTDecode"));
        assert!(contains(&data, b"/Count 1"));
    }
}
