//! TIFF multi-pagina RGB a 8 bit per canale.
//!
//! Il crate `image` (0.25) espone un encoder TIFF limitato a una sola immagine
//! e senza compressione JPEG; per non perdere la terza dimensione del documento
//! il contenitore viene quindi composto qui, con una catena di IFD (un IFD per
//! pagina) e una striscia per pagina.
//!
//! Modalità supportate:
//! - `quality == 0`: dati RGB non compressi (`Compression = 1`), leggibili da
//!   qualsiasi viewer e decodificabili anche da `image`;
//! - `quality > 0`: JPEG incorporato (`Compression = 7`, stile "old JPEG" con i
//!   tag 513/514 e fotometria YCbCr), più compatto ma non universalmente
//!   supportato: alcuni viewer leggono solo TIFF non compressi.
//!
//! Il file è little-endian (`II`), con una sola striscia per pagina e valori
//! `XResolution`/`YResolution` derivati dal DPI fornito.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{bail, Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;
use scannio_core::image::Rgb;

// Tag TIFF usati (TIFF 6.0, sezione 8 e note tecniche sul JPEG).
const TAG_IMAGE_WIDTH: u16 = 256;
const TAG_IMAGE_LENGTH: u16 = 257;
const TAG_BITS_PER_SAMPLE: u16 = 258;
const TAG_COMPRESSION: u16 = 259;
const TAG_PHOTOMETRIC: u16 = 262;
const TAG_STRIP_OFFSETS: u16 = 273;
const TAG_SAMPLES_PER_PIXEL: u16 = 277;
const TAG_ROWS_PER_STRIP: u16 = 278;
const TAG_STRIP_BYTE_COUNTS: u16 = 279;
const TAG_X_RESOLUTION: u16 = 282;
const TAG_Y_RESOLUTION: u16 = 283;
const TAG_PLANAR_CONFIGURATION: u16 = 284;
const TAG_RESOLUTION_UNIT: u16 = 296;
const TAG_SOFTWARE: u16 = 305;
const TAG_JPEG_INTERCHANGE_FORMAT: u16 = 513;
const TAG_JPEG_INTERCHANGE_FORMAT_LENGTH: u16 = 514;
const TAG_YCBCR_SUBSAMPLING: u16 = 530;

const TYPE_ASCII: u16 = 2;
const TYPE_SHORT: u16 = 3;
const TYPE_LONG: u16 = 4;
const TYPE_RATIONAL: u16 = 5;

const PHOTOMETRIC_RGB: u16 = 2;
const PHOTOMETRIC_YCBCR: u16 = 6;
const COMPRESSION_NONE: u16 = 1;
const COMPRESSION_JPEG: u16 = 7;

/// Intestazione TIFF: 8 byte.
const HEADER_SIZE: u64 = 8;
/// Blocco di valori fuori linea comune a ogni pagina:
/// 3 `BitsPerSample` (6 byte), `XResolution` (8), `YResolution` (8),
/// `Software` (8 byte, inclusa la terminazione NUL).
const PAGE_EXTRAS_SIZE: u64 = 30;
/// Offset del primo IFD: intestazione più il blocco di valori della prima pagina.
const FIRST_IFD_OFFSET: u32 = (HEADER_SIZE + PAGE_EXTRAS_SIZE) as u32;

/// Scrive un TIFF multi-pagina a partire da coppie `(immagine, dpi)`.
///
/// Con `quality == 0` i pixel restano non compressi; con `quality > 0` ogni
/// pagina diventa una striscia JPEG alla qualità indicata (1..=100).
/// Restituisce un errore se `pages` è vuoto, se un'immagine è incoerente o se
/// il file supererebbe i 4 GiB (limite degli offset TIFF a 32 bit).
pub fn save_tiff(path: &Path, pages: &[(Rgb, f32)], quality: u8) -> Result<()> {
    if pages.is_empty() {
        bail!("un TIFF deve contenere almeno una pagina");
    }
    for (image, dpi) in pages {
        validate_image(image)?;
        if !dpi.is_finite() || *dpi <= 0.0 {
            bail!("DPI non valido per il TIFF: {dpi}");
        }
    }

    let use_jpeg = quality > 0;
    let mut sink = Sink::create(path)?;

    // Intestazione: byte order little-endian, versione 42, primo IFD.
    sink.bytes(b"II")?;
    sink.u16(42)?;
    sink.u32(FIRST_IFD_OFFSET)?;

    for (index, (image, dpi)) in pages.iter().enumerate() {
        // Le strisce JPEG sono prodotte qui, una alla volta, per non tenere in
        // memoria tutte le pagine codificate.
        let strip = if use_jpeg {
            Strip::Owned(encode_jpeg(image, quality)?)
        } else {
            Strip::Borrowed(&image.data)
        };
        let strip_bytes = strip.bytes();
        let strip_len = strip_bytes.len();
        if strip_len > u32::MAX as usize {
            bail!("pagina troppo grande per il TIFF: {strip_len} byte di striscia");
        }

        // Ogni pagina inizia a un offset pari (i valori TIFF sono allineati a 2).
        sink.pad_even()?;
        let page_start = sink.pos;

        let extras = Extras::at(page_start);
        let entry_count = if use_jpeg { 17u64 } else { 14u64 };
        let ifd_offset = page_start + PAGE_EXTRAS_SIZE;
        let ifd_size = 2 + 12 * entry_count + 4;
        let strip_offset = ifd_offset + ifd_size;
        let strip_end = strip_offset + strip_len as u64;
        let next_page_start = if strip_end % 2 == 0 {
            strip_end
        } else {
            strip_end + 1
        };
        let next_ifd = if index + 1 < pages.len() {
            next_page_start + PAGE_EXTRAS_SIZE
        } else {
            0
        };

        let strip_offset_u32 = to_u32(strip_offset, "offset della striscia")?;
        let next_ifd_u32 = to_u32(next_ifd, "offset del prossimo IFD")?;

        // Valori fuori linea (fuori dall'IFD ma prima di esso).
        sink.u16(8)?; // BitsPerSample R
        sink.u16(8)?; // BitsPerSample G
        sink.u16(8)?; // BitsPerSample B
        let (numerator, denominator) = rational(*dpi);
        sink.u32(numerator)?;
        sink.u32(denominator)?;
        sink.u32(numerator)?;
        sink.u32(denominator)?;
        sink.bytes(b"scannio\0")?;
        debug_assert_eq!(sink.pos, ifd_offset, "layout del blocco extra errato");

        let mut entries = vec![
            IfdEntry::long(TAG_IMAGE_WIDTH, image.w as u32),
            IfdEntry::long(TAG_IMAGE_LENGTH, image.h as u32),
            IfdEntry::offset(
                TAG_BITS_PER_SAMPLE,
                TYPE_SHORT,
                3,
                extras.bits_per_sample as u32,
            ),
            IfdEntry::short(
                TAG_COMPRESSION,
                if use_jpeg {
                    COMPRESSION_JPEG
                } else {
                    COMPRESSION_NONE
                },
            ),
            IfdEntry::short(
                TAG_PHOTOMETRIC,
                if use_jpeg {
                    PHOTOMETRIC_YCBCR
                } else {
                    PHOTOMETRIC_RGB
                },
            ),
            IfdEntry::long(TAG_STRIP_OFFSETS, strip_offset_u32),
            IfdEntry::short(TAG_SAMPLES_PER_PIXEL, 3),
            IfdEntry::long(TAG_ROWS_PER_STRIP, image.h as u32),
            IfdEntry::long(TAG_STRIP_BYTE_COUNTS, strip_len as u32),
            IfdEntry::offset(
                TAG_X_RESOLUTION,
                TYPE_RATIONAL,
                1,
                extras.x_resolution as u32,
            ),
            IfdEntry::offset(
                TAG_Y_RESOLUTION,
                TYPE_RATIONAL,
                1,
                extras.y_resolution as u32,
            ),
            IfdEntry::short(TAG_PLANAR_CONFIGURATION, 1),
            IfdEntry::short(TAG_RESOLUTION_UNIT, 2), // pollici
            IfdEntry::offset(TAG_SOFTWARE, TYPE_ASCII, 8, extras.software as u32),
        ];
        if use_jpeg {
            entries.push(IfdEntry::long(
                TAG_JPEG_INTERCHANGE_FORMAT,
                strip_offset_u32,
            ));
            entries.push(IfdEntry::long(
                TAG_JPEG_INTERCHANGE_FORMAT_LENGTH,
                strip_len as u32,
            ));
            entries.push(IfdEntry::short_pair(TAG_YCBCR_SUBSAMPLING, 1, 1));
        }
        debug_assert_eq!(entries.len() as u64, entry_count);
        entries.sort_by_key(|entry| entry.tag);

        // IFD: conteggio, voci, offset dell'IFD successivo (0 sull'ultima pagina).
        sink.u16(entries.len() as u16)?;
        for entry in &entries {
            sink.u16(entry.tag)?;
            sink.u16(entry.field_type)?;
            sink.u32(entry.count)?;
            sink.bytes(&entry.value)?;
        }
        sink.u32(next_ifd_u32)?;
        debug_assert_eq!(sink.pos, strip_offset, "offset della striscia errato");

        sink.bytes(strip_bytes)?;
    }

    sink.flush()?;
    log::debug!(
        "TIFF scritto: {} pagine, JPEG: {use_jpeg}",
        pages.len()
    );
    Ok(())
}

/// Offset assoluti dei valori fuori linea di una pagina.
struct Extras {
    bits_per_sample: u64,
    x_resolution: u64,
    y_resolution: u64,
    software: u64,
}

impl Extras {
    fn at(page_start: u64) -> Self {
        Self {
            bits_per_sample: page_start,
            x_resolution: page_start + 6,
            y_resolution: page_start + 14,
            software: page_start + 22,
        }
    }
}

/// Striscia di una pagina, presa in prestito o codificata in JPEG.
enum Strip<'a> {
    Borrowed(&'a [u8]),
    Owned(Vec<u8>),
}

impl Strip<'_> {
    fn bytes(&self) -> &[u8] {
        match self {
            Strip::Borrowed(data) => data,
            Strip::Owned(data) => data,
        }
    }
}

/// Voce di un Image File Directory.
struct IfdEntry {
    tag: u16,
    field_type: u16,
    count: u32,
    /// Valore inline (4 byte) oppure offset del valore fuori linea.
    value: [u8; 4],
}

impl IfdEntry {
    fn short(tag: u16, value: u16) -> Self {
        let mut raw = [0u8; 4];
        raw[..2].copy_from_slice(&value.to_le_bytes());
        Self {
            tag,
            field_type: TYPE_SHORT,
            count: 1,
            value: raw,
        }
    }

    fn short_pair(tag: u16, first: u16, second: u16) -> Self {
        let mut raw = [0u8; 4];
        raw[..2].copy_from_slice(&first.to_le_bytes());
        raw[2..].copy_from_slice(&second.to_le_bytes());
        Self {
            tag,
            field_type: TYPE_SHORT,
            count: 2,
            value: raw,
        }
    }

    fn long(tag: u16, value: u32) -> Self {
        Self {
            tag,
            field_type: TYPE_LONG,
            count: 1,
            value: value.to_le_bytes(),
        }
    }

    fn offset(tag: u16, field_type: u16, count: u32, offset: u32) -> Self {
        Self {
            tag,
            field_type,
            count,
            value: offset.to_le_bytes(),
        }
    }
}

/// Scrittore sequenziale con posizione corrente.
struct Sink {
    out: BufWriter<File>,
    pos: u64,
}

impl Sink {
    fn create(path: &Path) -> Result<Self> {
        let file = File::create(path)
            .with_context(|| format!("impossibile creare il TIFF {}", path.display()))?;
        Ok(Self {
            out: BufWriter::new(file),
            pos: 0,
        })
    }

    fn bytes(&mut self, data: &[u8]) -> Result<()> {
        self.out
            .write_all(data)
            .context("scrittura del TIFF non riuscita")?;
        self.pos += data.len() as u64;
        Ok(())
    }

    fn u16(&mut self, value: u16) -> Result<()> {
        self.bytes(&value.to_le_bytes())
    }

    fn u32(&mut self, value: u32) -> Result<()> {
        self.bytes(&value.to_le_bytes())
    }

    /// Porta la posizione a un offset pari (richiesto dall'allineamento TIFF).
    fn pad_even(&mut self) -> Result<()> {
        if self.pos % 2 == 1 {
            self.bytes(&[0])?;
        }
        Ok(())
    }

    fn flush(mut self) -> Result<()> {
        self.out.flush().context("chiusura del TIFF non riuscita")
    }
}

fn validate_image(image: &Rgb) -> Result<()> {
    if image.w == 0 || image.h == 0 {
        bail!("pagina con dimensioni nulle ({}x{})", image.w, image.h);
    }
    let expected = image
        .w
        .checked_mul(image.h)
        .and_then(|pixels| pixels.checked_mul(3))
        .context("dimensioni della pagina fuori scala")?;
    if image.data.len() != expected {
        bail!(
            "buffer RGB incoerente: attesi {expected} byte, trovati {} ({}x{})",
            image.data.len(),
            image.w,
            image.h
        );
    }
    if image.w > u32::MAX as usize || image.h > u32::MAX as usize {
        bail!("pagina troppo grande per il TIFF ({}x{})", image.w, image.h);
    }
    Ok(())
}

fn encode_jpeg(image: &Rgb, quality: u8) -> Result<Vec<u8>> {
    if image.w > 65_535 || image.h > 65_535 {
        bail!(
            "pagina troppo grande per JPEG ({}x{}, massimo 65535)",
            image.w,
            image.h
        );
    }
    let mut buffer = Vec::new();
    JpegEncoder::new_with_quality(&mut buffer, quality.clamp(1, 100))
        .encode(
            &image.data,
            image.w as u32,
            image.h as u32,
            ExtendedColorType::Rgb8,
        )
        .context("codifica JPEG della pagina TIFF non riuscita")?;
    Ok(buffer)
}

/// Converte il DPI in una frazione `num/100` (i razionali TIFF sono interi).
fn rational(dpi: f32) -> (u32, u32) {
    let scaled = (f64::from(dpi) * 100.0).round();
    let numerator = scaled.clamp(1.0, f64::from(u32::MAX)) as u32;
    (numerator, 100)
}

fn to_u32(value: u64, what: &str) -> Result<u32> {
    u32::try_from(value).with_context(|| {
        format!("{what} oltre il limite di 4 GiB degli offset TIFF: {value}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::unique_file;
    use std::fs;

    fn sample_image(width: usize, height: usize, tint: [u8; 3]) -> Rgb {
        let mut image = Rgb::new(width, height, 240);
        for y in height / 4..height / 2 {
            for x in width / 6..width / 2 {
                image.set(x, y, tint);
            }
        }
        image
    }

    fn read_u16(data: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([data[offset], data[offset + 1]])
    }

    fn read_u32(data: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ])
    }

    /// Voce IFD: (tag, tipo, conteggio, valore/offset).
    fn read_entries(data: &[u8], ifd: usize) -> Vec<(u16, u16, u32, u32)> {
        let count = read_u16(data, ifd) as usize;
        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let base = ifd + 2 + index * 12;
            entries.push((
                read_u16(data, base),
                read_u16(data, base + 2),
                read_u32(data, base + 4),
                read_u32(data, base + 8),
            ));
        }
        entries
    }

    fn ifd_chain(data: &[u8]) -> Vec<usize> {
        let mut chain = Vec::new();
        let mut ifd = read_u32(data, 4) as usize;
        while ifd != 0 {
            chain.push(ifd);
            let entries = read_u16(data, ifd) as usize;
            ifd = read_u32(data, ifd + 2 + entries * 12) as usize;
        }
        chain
    }

    #[test]
    fn multi_page_tiff_has_one_ifd_per_page() {
        // Dimensioni diverse, comprese due pagine con numero dispari di byte:
        // esercitano l'allineamento a 2 byte fra una pagina e la successiva.
        let shapes = [(64, 48), (31, 21), (40, 60)];
        let colors = [[200, 30, 40], [20, 80, 200], [30, 160, 90]];
        let pages: Vec<(Rgb, f32)> = shapes
            .iter()
            .zip(colors)
            .map(|((width, height), tint)| (sample_image(*width, *height, tint), 300.0))
            .collect();

        let path = unique_file("pagine", "tif");
        save_tiff(&path, &pages, 0).expect("TIFF non compresso");
        let data = fs::read(&path).expect("lettura TIFF");
        fs::remove_file(&path).ok();

        assert_eq!(&data[..2], b"II", "byte order TIFF errato");
        assert_eq!(read_u16(&data, 2), 42, "magic TIFF errato");
        let chain = ifd_chain(&data);
        assert_eq!(chain.len(), pages.len(), "catena IFD incompleta");

        for (ifd, (width, height)) in chain.iter().zip(shapes) {
            let entries = read_entries(&data, *ifd);
            let tags: Vec<u16> = entries.iter().map(|entry| entry.0).collect();
            for required in [
                TAG_IMAGE_WIDTH,
                TAG_IMAGE_LENGTH,
                TAG_BITS_PER_SAMPLE,
                TAG_COMPRESSION,
                TAG_STRIP_OFFSETS,
                TAG_STRIP_BYTE_COUNTS,
                TAG_X_RESOLUTION,
                TAG_Y_RESOLUTION,
            ] {
                assert!(tags.contains(&required), "tag {required} assente");
            }
            assert!(tags.windows(2).all(|pair| pair[0] < pair[1]), "tag non ordinati");
            let value = |tag: u16| {
                entries
                    .iter()
                    .find(|entry| entry.0 == tag)
                    .map(|entry| entry.3)
                    .unwrap()
            };
            assert_eq!(value(TAG_IMAGE_WIDTH) as usize, width);
            assert_eq!(value(TAG_IMAGE_LENGTH) as usize, height);
            assert_eq!(value(TAG_COMPRESSION) as u16, COMPRESSION_NONE);
            // La striscia non compressa contiene esattamente i byte RGB.
            assert_eq!(
                value(TAG_STRIP_BYTE_COUNTS) as usize,
                width * height * 3,
                "dimensione della striscia errata"
            );
            let strip = value(TAG_STRIP_OFFSETS) as usize;
            assert!(
                strip + width * height * 3 <= data.len(),
                "striscia fuori dal file"
            );
        }
    }

    #[test]
    fn image_crate_reads_uncompressed_first_page() {
        let pages = vec![(sample_image(64, 48, [20, 90, 200]), 150.0)];
        let path = unique_file("decodifica", "tif");
        save_tiff(&path, &pages, 0).expect("TIFF non compresso");
        let data = fs::read(&path).expect("lettura TIFF");
        fs::remove_file(&path).ok();

        let decoded = image::load_from_memory_with_format(&data, image::ImageFormat::Tiff)
            .expect("decodifica TIFF")
            .to_rgb8();
        assert_eq!(decoded.dimensions(), (64, 48));
        assert_eq!(decoded.get_pixel(12, 12).0, [20, 90, 200]);
        assert_eq!(decoded.get_pixel(0, 0).0, [240, 240, 240]);
    }

    #[test]
    fn jpeg_tiff_exposes_legacy_jpeg_tags() {
        let pages = vec![
            (sample_image(64, 48, [200, 30, 40]), 200.0),
            (sample_image(31, 21, [20, 80, 200]), 200.0),
        ];
        let path = unique_file("jpeg", "tif");
        save_tiff(&path, &pages, 85).expect("TIFF JPEG");
        let data = fs::read(&path).expect("lettura TIFF");
        fs::remove_file(&path).ok();

        let chain = ifd_chain(&data);
        assert_eq!(chain.len(), 2);
        for ifd in chain {
            let entries = read_entries(&data, ifd);
            let get = |tag: u16| {
                entries
                    .iter()
                    .find(|entry| entry.0 == tag)
                    .map(|entry| entry.3)
            };
            assert_eq!(get(TAG_COMPRESSION).unwrap() as u16, COMPRESSION_JPEG);
            assert_eq!(get(TAG_PHOTOMETRIC).unwrap() as u16, PHOTOMETRIC_YCBCR);
            let offset = get(TAG_JPEG_INTERCHANGE_FORMAT).expect("tag 513 assente") as usize;
            let length =
                get(TAG_JPEG_INTERCHANGE_FORMAT_LENGTH).expect("tag 514 assente") as usize;
            assert_eq!(
                get(TAG_STRIP_OFFSETS).unwrap() as usize,
                offset,
                "striscia e JPEG devono coincidere"
            );
            assert_eq!(&data[offset..offset + 2], &[0xFF, 0xD8], "SOI JPEG assente");
            assert_eq!(
                get(TAG_STRIP_BYTE_COUNTS).unwrap() as usize, length,
                "lunghezza della striscia incoerente"
            );
            let subsampling = get(TAG_YCBCR_SUBSAMPLING).expect("tag 530 assente");
            assert_eq!(subsampling & 0xFFFF, 1);
            assert_eq!(subsampling >> 16, 1);
        }
    }

    #[test]
    fn empty_document_is_rejected() {
        let path = unique_file("vuoto", "tif");
        assert!(save_tiff(&path, &[], 80).is_err());
        assert!(!path.exists());
    }
}
