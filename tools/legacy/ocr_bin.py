"""OCR su immagine binarizzata: molto più robusto del colore."""

import pathlib

S = pathlib.Path("crates/scannio-scan/src/lib.rs")
t = S.read_text(encoding="utf-8")

old = """        let (text_words, text) = if self.options.ocr && self.ocr_available() {
            let (ocr_input, ocr_scale) =
                downscale_to(&Gray::from_rgb(&result.image), 2400);
            let ocr_rgb = ocr_input.to_rgb();"""
new = """        let (text_words, text) = if self.options.ocr && self.ocr_available() {
            // Tesseract lavora meglio su testo nero su bianco: si binarizza una
            // copia (Sauvola), indipendente dall'effetto colore scelto.
            let gray = Gray::from_rgb(&result.image);
            let flat = scannio_vision::illum::flatten(&gray, 1.0);
            let window = (flat.w.min(flat.h) / 22).max(15) | 1;
            let bin = scannio_vision::binarize::binarize(
                &flat,
                &scannio_vision::binarize::BinarizeOptions {
                    method: scannio_vision::binarize::BinarizeMethod::Sauvola,
                    window,
                    k: 0.22,
                },
            );
            let (ocr_input, ocr_scale) = downscale_to(&bin, 2400);
            let ocr_rgb = ocr_input.to_rgb();"""
assert old in t
t = t.replace(old, new, 1)
S.write_text(t, encoding="utf-8", newline="\n")
print("scan: OCR su binarizzata")
