//! Tipi di configurazione e descrittori condivisi dalla pipeline.

use serde::{Deserialize, Serialize};

use crate::geom::Quad;

/// Effetto finale applicato alla pagina (equivalente delle "modalità" IRIScan).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Colore naturale con bilanciamento del bianco ed equalizzazione locale.
    #[default]
    Color,
    /// Scala di grigi pulita con correzione dell'illuminazione.
    Grayscale,
    /// Documento in bianco e nero (binarizzazione adattiva).
    BlackAndWhite,
    /// Fotografia: nessun taglio automatico né binarizzazione.
    Photo,
}

impl Effect {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "color" | "colour" => Effect::Color,
            "gray" | "grey" | "grayscale" | "greyscale" => Effect::Grayscale,
            "bw" | "blackandwhite" | "blackwhite" | "binary" | "document" => {
                Effect::BlackAndWhite
            }
            "photo" | "image" => Effect::Photo,
            _ => return None,
        })
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Effect::Color => "color",
            Effect::Grayscale => "grayscale",
            Effect::BlackAndWhite => "black_and_white",
            Effect::Photo => "photo",
        }
    }
}

/// Modalità di ritaglio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CropMode {
    /// Rilevamento automatico del foglio con prospettiva.
    #[default]
    Auto,
    /// Nessun ritaglio (solo deskew leggero).
    None,
    /// Ritaglio sul bordo del contenuto (margini bianchi rimossi).
    Content,
}

/// Parametri di elaborazione di una pagina.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcessParams {
    pub crop: CropMode,
    pub deskew: bool,
    pub dewarp: bool,
    pub auto_rotate: bool,
    pub effect: Effect,
    /// DPI di scansione usati per dedurre il formato pagina.
    pub dpi: f32,
    /// Forza il formato carta (es. "A4"); `None` = dedotto.
    pub page_size: Option<String>,
    /// Raddrizza l'immagine anche se il quadrilatero non è stato trovato.
    pub force: bool,
    /// Orientamento imposto (quarti in senso orario) invece di stimarlo:
    /// pagina già acquisita e ruotata a mano.
    #[serde(default)]
    pub force_quarters: Option<u8>,
    /// Regolazioni di tono applicate dopo il render.
    #[serde(default)]
    pub tone: Tone,
}

/// Luminosità, contrasto e gamma di una pagina (neutri = 0, 1, 1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tone {
    /// -1..1, spostamento in frazione della scala.
    pub brightness: f32,
    /// 0..3, pendenza attorno al grigio medio.
    pub contrast: f32,
    /// 0,2..5; > 1 schiarisce i mezzitoni.
    pub gamma: f32,
}

impl Default for Tone {
    fn default() -> Self {
        Self { brightness: 0.0, contrast: 1.0, gamma: 1.0 }
    }
}

impl Tone {
    pub fn is_neutral(&self) -> bool {
        *self == Tone::default()
    }

    /// Applica il tono a byte di pixel (qualsiasi numero di canali) con
    /// una tabella di 256 valori.
    pub fn apply(&self, data: &mut [u8]) {
        if self.is_neutral() {
            return;
        }
        let g = 1.0 / self.gamma.clamp(0.2, 5.0);
        let lut: Vec<u8> = (0..256)
            .map(|v| {
                let x = (v as f32 / 255.0).powf(g);
                let x = (x - 0.5) * self.contrast.max(0.0) + 0.5 + self.brightness;
                (x * 255.0).round().clamp(0.0, 255.0) as u8
            })
            .collect();
        for v in data.iter_mut() {
            *v = lut[*v as usize];
        }
    }
}

impl Default for ProcessParams {
    fn default() -> Self {
        Self {
            crop: CropMode::Auto,
            deskew: true,
            dewarp: true,
            auto_rotate: true,
            effect: Effect::Color,
            dpi: 300.0,
            page_size: None,
            force: false,
            force_quarters: None,
            tone: Tone::default(),
        }
    }
}

/// Informazioni estratte da una pagina durante l'analisi.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageAnalysis {
    /// Quadrilatero del foglio nell'immagine originale.
    pub quad: Option<Quad>,
    /// Angolo residuo in gradi (positivo = antiorario).
    pub skew_deg: f32,
    /// Rotazione di 90° da applicare (0..4).
    pub rotate_quarters: u8,
    /// Punteggio di confidenza del rilevamento (0..1).
    pub confidence: f32,
    /// Pagina di uno spread di libro: 0 = foglio singolo, 1 = sinistra, 2 = destra.
    #[serde(default)]
    pub book_page: u8,
    /// Dita rimosse dai margini (solo libri).
    #[serde(default)]
    pub fingers_removed: bool,
    /// Confidenza dell'orientamento geometrico (0..1).
    #[serde(default)]
    pub orient_confidence: f32,
    /// Curvatura stimata (0 = pagina piatta).
    pub curvature: f32,
    /// Frazione di pixel "inchiostro" (0..1).
    pub ink_ratio: f32,
    /// Varianza del laplaciano: stima di nitidezza.
    pub sharpness: f32,
    /// `true` se la pagina sembra vuota.
    pub blank: bool,
    /// Formato dedotto (es. "A4").
    pub page_format: Option<String>,
}

/// Misurazioni di qualità utili per la reportistica e i test.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QualityMetrics {
    pub ink_ratio: f32,
    pub sharpness: f32,
    pub contrast: f32,
    pub background_uniformity: f32,
    pub estimated_dpi: f32,
    pub blank: bool,
}
