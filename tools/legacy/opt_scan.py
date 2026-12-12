"""Scanner: orientamento dopo la rettifica, OCR minimo, JPEG veloce."""
import pathlib

root = pathlib.Path(__file__).resolve().parent.parent / "crates"
p = root / "scannio-scan" / "src" / "lib.rs"
t = p.read_text(encoding="utf-8")
a = t.index("    /// Elabora un fotogramma. `Ok(None)` se la pagina è un duplicato.")
b = t.index("    /// Scrive il PDF con livello testo")
t = t[:a] + '''    /// Elabora un fotogramma. `Ok(None)` se la pagina è un duplicato.
    pub fn scan(&mut self, frame: &Rgb) -> Result<Option<ScannedPage>> {
        // Con lo sfondo calibrato il quadrilatero si ricava per differenza:
        // nessuna euristica sul colore, nessun ritaglio che cambia tra frame.
        let known_quad = self
            .options
            .background
            .as_ref()
            .and_then(|bg| scannio_vision::detect_with_background(&Gray::from_rgb(frame), bg))
            .map(|d| {
                log::debug!(
                    "sfondo: conf={:.2} area={:.3}",
                    d.confidence,
                    d.area_frac(frame.w, frame.h)
                );
                d.quad
            });

        // L'orientamento si decide sulla pagina già rettificata (niente
        // scrivania nel campo): prima la geometria, l'OCR solo se serve.
        let params = ProcessParams {
            crop: scannio_core::types::CropMode::Auto,
            deskew: true,
            dewarp: true,
            auto_rotate: self.options.smart_rotate,
            effect: self.options.effect,
            dpi: self.options.dpi,
            page_size: self.options.page_format.clone(),
            force: false,
        };
        let mut result = scannio_vision::process_page_with_quad(frame, &params, known_quad);
        let mut quarters = result.analysis.rotate_quarters;
        let ocr_on = self.options.ocr && self.ocr_available();

        // OCR sulla pagina finale (ridotta a 2400 px): coordinate già corrette.
        let ocr_page = |image: &Rgb| -> Option<(OcrResult, f32)> {
            let (small, scale) = downscale_to(&Gray::from_rgb(image), 2400);
            match scannio_ocr::recognize(&small.to_rgb(), &self.options.ocr_config) {
                Ok(r) => Some((r, scale)),
                Err(e) => {
                    log::warn!("OCR non riuscito: {e:#}");
                    None
                }
            }
        };
        let mut ocr = if ocr_on { ocr_page(&result.image) } else { None };

        // 0° e 180° hanno lo stesso profilo di righe: se la geometria è
        // incerta decide il testo riconosciuto (2 letture invece di 4).
        if self.options.smart_rotate && result.analysis.orient_confidence < 0.5 && self.ocr_available() {
            let flipped_preview = rotate90_gray(&result.preview, 2);
            let quick = |g: &Gray| {
                scannio_ocr::recognize(&g.to_rgb(), &self.options.ocr_config)
                    .map(|r| ocr_score(&r))
                    .unwrap_or(0.0)
            };
            let here = match &ocr {
                Some((r, _)) => ocr_score(r),
                None => quick(&result.preview),
            };
            if quick(&flipped_preview) > here * 1.3 {
                log::debug!("orientamento corretto dall'OCR: +180°");
                result.image = rotate90_rgb(&result.image, 2);
                result.preview = flipped_preview;
                quarters = (quarters + 2) % 4;
                if ocr_on {
                    ocr = ocr_page(&result.image);
                }
            }
        }

        // Formato carta standard, se richiesto.
        if let Some(name) = &self.options.page_format {
            if let Some(fmt) = quality::FORMATS.iter().find(|f| f.name.eq_ignore_ascii_case(name))
            {
                result.image = scannio_vision::pipeline::normalize_page_size(
                    &result.image,
                    self.options.dpi,
                    fmt,
                );
                // Le coordinate OCR non corrispondono più: si rilegge.
                if ocr_on {
                    ocr = ocr_page(&result.image);
                }
            }
        }

        // Duplicati sull'hash percettivo (sull'anteprima: stessa pagina).
        let hash = quality::phash(&result.preview);
        if self.options.skip_duplicates
            && self
                .hashes
                .iter()
                .any(|h| quality::hamming(*h, hash) <= 4)
        {
            return Ok(None);
        }
        self.hashes.push(hash);

        // Codifica JPEG una sola volta.
        let jpeg = scannio_export::encode_jpeg(&result.image, self.options.jpeg_quality)?;

        let (text_words, text) = match ocr {
            Some((r, scale)) => (to_text_words_scaled(&r, self.options.dpi, scale), r.text),
            None => (Vec::new(), String::new()),
        };

        Ok(Some(ScannedPage {
            image: result.image,
            jpeg,
            text_words,
            text,
            analysis: result.analysis,
            hash,
            rotate_quarters: quarters,
        }))
    }

''' + t[b:]
t = t.replace('''use scannio_vision::{quality, PageResult};''', '''use scannio_vision::quality;''')
t = t.replace('''use scannio_core::image::{downscale_to, rotate90_rgb, Gray, Rgb};''',
              '''use scannio_core::image::{downscale_to, rotate90_gray, rotate90_rgb, Gray, Rgb};''')
t = t.replace('''fn to_text_words_scaled(''', '''/// Quanto testo credibile ha riconosciuto l'OCR.
fn ocr_score(r: &OcrResult) -> f32 {
    r.words
        .iter()
        .map(|w| w.confidence * (w.text.chars().count() as f32 + 1.0))
        .sum()
}

fn to_text_words_scaled(''')
p.write_text(t, encoding="utf-8")

# JPEG: encoder con SIMD AVX2.
r = root / "scannio-export" / "src" / "raster.rs"
t = r.read_text(encoding="utf-8")
old = t[t.index("pub fn encode_jpeg(img: &Rgb, quality: u8)"):]
old = old[:old.index("\n}\n") + 3]
t = t.replace(old, '''pub fn encode_jpeg(img: &Rgb, quality: u8) -> anyhow::Result<Vec<u8>> {
    // `jpeg-encoder` con SIMD AVX2: diverse volte più veloce del codificatore
    // di `image`, stessa qualità (4:4:4, nessun sottocampionamento).
    let (width, height) = validate(img)?;
    if width > 65_535 || height > 65_535 {
        anyhow::bail!("immagine troppo grande per JPEG ({width}x{height})");
    }
    let mut buffer = Vec::with_capacity(img.data.len() / 8);
    let mut enc = jpeg_encoder::Encoder::new(&mut buffer, quality.clamp(1, 100));
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_4_4);
    enc.encode(&img.data, width as u16, height as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| anyhow::anyhow!("codifica JPEG: {e}"))?;
    Ok(buffer)
}
''')
r.write_text(t, encoding="utf-8")
c = root / "scannio-export" / "Cargo.toml"
t = c.read_text(encoding="utf-8")
t = t.replace('log = { workspace = true }', 'log = { workspace = true }\njpeg-encoder = { version = "0.7", features = ["simd"] }', 1)
c.write_text(t, encoding="utf-8")
print("ok")
