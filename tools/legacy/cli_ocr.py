"""Integra OCR e rilevamento duplicati nella CLI."""

import pathlib

p = pathlib.Path("crates/scannio-cli/src/main.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:100]
    t = t.replace(old, new, 1)


rep(
    "use scannio_core::image::{downscale_to, Gray, Rgb};",
    "use scannio_core::image::{downscale_to, rotate90_rgb, Gray, Rgb};",
)
rep(
    "use scannio_export::{save_jpeg, save_png, write_pdf, PdfOptions, PdfPage};",
    """use scannio_export::{save_jpeg, save_png, write_pdf, PdfOptions, PdfPage, TextWord};
use scannio_ocr::{OcrConfig, OcrResult};""",
)

# 1. Nuovo gruppo di opzioni OCR, dopo il gruppo Quality.
rep(
    """#[derive(Args)]
struct CaptureArgs {""",
    """#[derive(Args, Clone)]
struct OcrArgs {
    /// Esegue l'OCR, aggiunge il livello testo al PDF e salva il testo.
    #[arg(long)]
    ocr: bool,
    /// Lingue Tesseract (es. "ita+eng").
    #[arg(long, default_value = "ita+eng")]
    ocr_lang: String,
    /// Confidenza minima per parola.
    #[arg(long, default_value_t = 30.0)]
    ocr_min_conf: f32,
    /// Percorso di tesseract.exe.
    #[arg(long)]
    tesseract: Option<PathBuf>,
    /// Salta le pagine identiche alla precedente (hash percettivo).
    #[arg(long)]
    skip_duplicates: bool,
}

impl OcrArgs {
    fn config(&self) -> OcrConfig {
        OcrConfig {
            language: self.ocr_lang.clone(),
            min_confidence: self.ocr_min_conf,
            executable: self.tesseract.clone(),
            ..Default::default()
        }
    }
}

#[derive(Args)]
struct CaptureArgs {""",
)

# 2. Campo OCR nei tre comandi.
rep(
    """    #[command(flatten)]
    quality: Quality,
    #[arg(long)]
    ffmpeg: Option<PathBuf>,
}""",
    """    #[command(flatten)]
    quality: Quality,
    #[command(flatten)]
    ocr: OcrArgs,
    #[arg(long)]
    ffmpeg: Option<PathBuf>,
}""",
)
rep(
    """    #[arg(long, default_value = "jpg")]
    image_format: String,
    #[command(flatten)]
    quality: Quality,
}""",
    """    #[arg(long, default_value = "jpg")]
    image_format: String,
    #[command(flatten)]
    quality: Quality,
    #[command(flatten)]
    ocr: OcrArgs,
}""",
)
rep(
    """    #[arg(long, default_value = "")]
    title: String,
}""",
    """    #[arg(long, default_value = "")]
    title: String,
    #[command(flatten)]
    ocr: OcrArgs,
}""",
)

# 3. Helper: orientamento assistito dall'OCR + parole PDF.
rep(
    """// ---------------------------------------------------------------------------
// Cattura
// ---------------------------------------------------------------------------""",
    """// ---------------------------------------------------------------------------
// OCR e rifinitura della pagina
// ---------------------------------------------------------------------------

/// Sceglie l'orientamento in base al testo riconosciuto.
///
/// È il metodo più affidabile per distinguere 0° da 180° (e da 90°/270°) quando
/// l'analisi geometrica è ambigua: si prova ogni rotazione e vince quella che
/// produce più testo con confidenza alta.
fn refine_with_ocr(image: &Rgb, ocr: &OcrArgs) -> (Rgb, Option<OcrResult>) {
    let cfg = ocr.config();
    if !ocr.ocr || !scannio_ocr::is_available(&cfg) {
        return (image.clone(), None);
    }
    let (small, _) = downscale_to(&Gray::from_rgb(image), 1100);
    let small_rgb = small.to_rgb();
    let mut best_q = 0u8;
    let mut best_score = f32::MIN;
    for q in 0..4u8 {
        let rot = rotate90_rgb(&small_rgb, q);
        if let Ok(r) = scannio_ocr::recognize(&rot, &cfg) {
            let score: f32 = r
                .words
                .iter()
                .map(|w| w.confidence * (w.text.chars().count() as f32 + 1.0))
                .sum();
            log::debug!("ocr orient q={q} parole={} score={score:.1}", r.words.len());
            if score > best_score {
                best_score = score;
                best_q = q;
            }
        }
    }
    let rotated = rotate90_rgb(image, best_q);
    let text = scannio_ocr::recognize(&rotated, &cfg).ok();
    (rotated, text)
}

/// Converte le parole OCR in parole PDF (punti tipografici, origine in alto).
fn to_text_words(result: &OcrResult, dpi: f32) -> Vec<TextWord> {
    let scale = 72.0 / dpi.max(1.0);
    result
        .words
        .iter()
        .map(|w| TextWord {
            text: w.text.clone(),
            x: w.x * scale,
            y: w.y * scale,
            size: (w.height * scale).clamp(4.0, 72.0),
        })
        .collect()
}

/// Pagine già viste, per non salvare due volte lo stesso foglio.
#[derive(Default)]
struct Duplicates {
    hashes: Vec<u64>,
}

impl Duplicates {
    fn seen(&mut self, hash: u64) -> bool {
        let duplicate = self.hashes.iter().any(|h| scannio_vision::quality::hamming(*h, hash) <= 4);
        if !duplicate {
            self.hashes.push(hash);
        }
        duplicate
    }
}

// ---------------------------------------------------------------------------
// Cattura
// ---------------------------------------------------------------------------""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("ocr cli patch ok")
