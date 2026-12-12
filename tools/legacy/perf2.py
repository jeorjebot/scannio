"""Seconda tornata di ottimizzazioni: paper quad a bassa risoluzione, OCR più
leggero, anteprima a 480 px."""

import pathlib

V = pathlib.Path("crates/scannio-vision/src")
S = pathlib.Path("crates/scannio-scan/src/lib.rs")
C = pathlib.Path("crates/scannio-cli/src/main.rs")
G = pathlib.Path("crates/scannio-gui/src/main.rs")

# ---------------------------------------------------------- pipeline paper
p = V / "pipeline.rs"
t = p.read_text(encoding="utf-8")
old = """    // 6b. Ritaglio sulla regione "carta" (toglie la scrivania residua).
    if params.crop == CropMode::Auto {
        let g = Gray::from_rgb(&working);
        if let Some(q) = detect::paper_quad(&g) {
            let area = q.area() / (working.w * working.h) as f32;
            if (0.45..0.97).contains(&area) {
                let (qw, qh) = q.size_estimate();
                let (ow, oh) = capped_size(qw, qh, 6000);
                let rect = [
                    P::new(0.0, 0.0),
                    P::new(ow as f32, 0.0),
                    P::new(ow as f32, oh as f32),
                    P::new(0.0, oh as f32),
                ];
                if let Some(h) = H::from_quad_to_quad(&q.corners(), &rect) {
                    working = warp_rgb(&working, &h, ow, oh, 255);
                }
            }
        }
    }"""
new = """    // 6b. Ritaglio sulla regione "carta" (toglie la scrivania residua).
    if params.crop == CropMode::Auto {
        let (small, sc) = scannio_core::image::downscale_to(&Gray::from_rgb(&working), 700);
        if let Some(q) = detect::paper_quad(&small) {
            let area = q.area() / (small.w * small.h) as f32;
            if (0.45..0.97).contains(&area) {
                let back = |p: P| P::new(p.x / sc, p.y / sc);
                let qf = Quad::new(back(q.tl), back(q.tr), back(q.br), back(q.bl));
                let (qw, qh) = qf.size_estimate();
                let (ow, oh) = capped_size(qw, qh, 6000);
                let rect = [
                    P::new(0.0, 0.0),
                    P::new(ow as f32, 0.0),
                    P::new(ow as f32, oh as f32),
                    P::new(0.0, oh as f32),
                ];
                if let Some(h) = H::from_quad_to_quad(&qf.corners(), &rect) {
                    working = warp_rgb(&working, &h, ow, oh, 255);
                }
            }
        }
    }"""
assert old in t
t = t.replace(old, new, 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("pipeline: paper quad ridotto")

# ---------------------------------------------------------- detect max_side
p = V / "detect.rs"
t = p.read_text(encoding="utf-8")
t = t.replace("max_side: 900,", "max_side: 800,", 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("detect: max_side 800")

# ---------------------------------------------------------- scan: OCR 640
p = S
t = p.read_text(encoding="utf-8")
t = t.replace(
    "let (small, _) = downscale_to(&Gray::from_rgb(image), 1000);",
    "let (small, _) = downscale_to(&Gray::from_rgb(image), 640);",
    1,
)
# OCR finale su massimo 2400 px: più veloce e comunque sufficiente per il testo.
t = t.replace(
    """        let (text_words, text) = if self.options.ocr && self.ocr_available() {
            match scannio_ocr::recognize(&result.image, &self.options.ocr_config) {""",
    """        let (text_words, text) = if self.options.ocr && self.ocr_available() {
            let (ocr_input, ocr_scale) =
                downscale_to(&Gray::from_rgb(&result.image), 2400);
            let ocr_rgb = ocr_input.to_rgb();
            match scannio_ocr::recognize(&ocr_rgb, &self.options.ocr_config) {
                Ok(r) => {
                    let words = to_text_words_scaled(&r, self.options.dpi, ocr_scale);
                    (words, r.text)
                }
                Err(e) => {
                    log::warn!("OCR non riuscito: {e:#}");
                    (Vec::new(), String::new())
                }
            }
        } else {
            (Vec::new(), String::new())
        };
        #[allow(unreachable_code)]
        let _ = ();""",
    1,
)
# Rimuove il vecchio ramo rimasto (match + else) se presente.
old_tail = """                Ok(r) => {
                    let words = to_text_words(&r, self.options.dpi);
                    (words, r.text)
                }
                Err(e) => {
                    log::warn!("OCR non riuscito: {e:#}");
                    (Vec::new(), String::new())
                }
            }
        } else {
            (Vec::new(), String::new())
        };"""
if old_tail in t:
    t = t.replace(old_tail, "", 1)

t = t.replace(
    """fn to_text_words(result: &OcrResult, dpi: f32) -> Vec<TextWord> {
    let scale = 72.0 / dpi.max(1.0);""",
    """fn to_text_words_scaled(result: &OcrResult, dpi: f32, extra: f32) -> Vec<TextWord> {
    let scale = 72.0 / dpi.max(1.0) / extra.max(1e-6);""",
    1,
)
p.write_text(t, encoding="utf-8", newline="\n")
print("scan: OCR leggero")

# ---------------------------------------------------------- anteprima 480
for path in (C, G):
    t = path.read_text(encoding="utf-8")
    t = t.replace("downscale_to(&gray, 640)", "downscale_to(&gray, 480)", 1)
    t = t.replace("downscale_to(&Gray::from_rgb(&frame), 760)", "downscale_to(&Gray::from_rgb(&frame), 520)", 1)
    path.write_text(t, encoding="utf-8", newline="\n")
print("anteprima: 480/520 px")
