"""Aggiunge il PDF con JPEG pre-codificato (embedding senza ricodifica)."""

import pathlib

P = pathlib.Path("crates/scannio-export/src/pdf.rs")
t = P.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


# 1. Nuovo tipo pagina con JPEG già codificato.
rep(
    """/// Vista interna di una pagina da scrivere.""",
    """/// Pagina già codificata in JPEG.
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

/// Vista interna di una pagina da scrivere.""",
)

# 2. Funzione pubblica.
rep(
    """// ---------------------------------------------------------------------------
// Astrazione sulle sorgenti immagine
// ---------------------------------------------------------------------------""",
    """/// Scrive un PDF 1.7 incorporando JPEG già codificati (nessuna ricodifica).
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
// ---------------------------------------------------------------------------""",
)

# 3. Variante nell'enum.
rep(
    """enum Samples<'a> {
    Rgb(&'a Rgb),
    Gray(&'a Gray),
}""",
    """enum Samples<'a> {
    Rgb(&'a Rgb),
    Gray(&'a Gray),
    Jpeg {
        bytes: &'a [u8],
        width: usize,
        height: usize,
    },
}""",
)

rep(
    """    fn width(&self) -> usize {
        match self {
            Samples::Rgb(image) => image.w,
            Samples::Gray(image) => image.w,
        }
    }""",
    """    fn width(&self) -> usize {
        match self {
            Samples::Rgb(image) => image.w,
            Samples::Gray(image) => image.w,
            Samples::Jpeg { width, .. } => *width,
        }
    }""",
)
rep(
    """    fn height(&self) -> usize {
        match self {
            Samples::Rgb(image) => image.h,
            Samples::Gray(image) => image.h,
        }
    }""",
    """    fn height(&self) -> usize {
        match self {
            Samples::Rgb(image) => image.h,
            Samples::Gray(image) => image.h,
            Samples::Jpeg { height, .. } => *height,
        }
    }""",
)
rep(
    """    fn channels(&self) -> usize {
        match self {
            Samples::Rgb(_) => 3,
            Samples::Gray(_) => 1,
        }
    }""",
    """    fn channels(&self) -> usize {
        match self {
            Samples::Rgb(_) => 3,
            Samples::Gray(_) => 1,
            Samples::Jpeg { .. } => 3,
        }
    }""",
)
rep(
    """    fn color_space(&self) -> &'static str {
        match self {
            Samples::Rgb(_) => "/DeviceRGB",
            Samples::Gray(_) => "/DeviceGray",
        }
    }""",
    """    fn color_space(&self) -> &'static str {
        match self {
            Samples::Rgb(_) => "/DeviceRGB",
            Samples::Gray(_) => "/DeviceGray",
            Samples::Jpeg { .. } => "/DeviceRGB",
        }
    }""",
)

# validate: il JPEG non ha un buffer di pixel da confrontare.
rep(
    """        let actual = match self {
            Samples::Rgb(image) => image.data.len(),
            Samples::Gray(image) => image.data.len(),
        };""",
    """        if let Samples::Jpeg { bytes, .. } = self {
            if bytes.is_empty() {
                bail!("pagina JPEG vuota");
            }
            return Ok(());
        }
        let actual = match self {
            Samples::Rgb(image) => image.data.len(),
            Samples::Gray(image) => image.data.len(),
            Samples::Jpeg { .. } => 0,
        };""",
)

# encode_jpeg: i byte sono già pronti.
rep(
    """    fn encode_jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        let quality = quality.clamp(1, 100);""",
    """    fn encode_jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        if let Samples::Jpeg { bytes, .. } = self {
            return Ok(bytes.to_vec());
        }
        let quality = quality.clamp(1, 100);""",
)
rep(
    """            match self {
                Samples::Rgb(image) => {
                    encoder.encode(&image.data, width, height, ExtendedColorType::Rgb8)
                }
                Samples::Gray(image) => {
                    encoder.encode(&image.data, width, height, ExtendedColorType::L8)
                }
            }""",
    """            match self {
                Samples::Rgb(image) => {
                    encoder.encode(&image.data, width, height, ExtendedColorType::Rgb8)
                }
                Samples::Gray(image) => {
                    encoder.encode(&image.data, width, height, ExtendedColorType::L8)
                }
                Samples::Jpeg { .. } => unreachable!(),
            }""",
)

P.write_text(t, encoding="utf-8", newline="\n")
print("pdf.rs: write_pdf_jpeg aggiunto")

# 4. Re-export nel lib.rs
L = pathlib.Path("crates/scannio-export/src/lib.rs")
lt = L.read_text(encoding="utf-8")
lt = lt.replace(
    "pub use pdf::{write_pdf, write_pdf_gray, GrayPage, PdfOptions, PdfPage, TextWord};",
    "pub use pdf::{write_pdf, write_pdf_gray, write_pdf_jpeg, GrayPage, JpegPage, PdfOptions, PdfPage, TextWord};",
    1,
)
L.write_text(lt, encoding="utf-8", newline="\n")
print("lib.rs: re-export")

# 5. Encoder JPEG in memoria.
R = pathlib.Path("crates/scannio-export/src/raster.rs")
rt = R.read_text(encoding="utf-8")
if "pub fn encode_jpeg" not in rt:
    rt += '''
/// Codifica un'immagine in JPEG in memoria (usato dal PDF senza ricodifica).
pub fn encode_jpeg(img: &Rgb, quality: u8) -> anyhow::Result<Vec<u8>> {
    let mut buffer = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, quality.clamp(1, 100));
    encoder
        .encode(&img.data, img.w as u32, img.h as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| anyhow::anyhow!("codifica JPEG: {e}"))?;
    Ok(buffer)
}
'''
    R.write_text(rt, encoding="utf-8", newline="\n")
    print("raster.rs: encode_jpeg")
