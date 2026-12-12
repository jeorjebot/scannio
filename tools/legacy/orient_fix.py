"""Orientamento: 4 rotazioni a 1000 px (OSD solo se affidabile)."""

import pathlib

S = pathlib.Path("crates/scannio-scan/src/lib.rs")
t = S.read_text(encoding="utf-8")

old = """        if self.ocr_available() {
            let cfg = &self.options.ocr_config;
            // 1. OSD: un solo passaggio, pensato per l'orientamento.
            if let Some(q) = scannio_ocr::detect_orientation(&small_rgb, cfg) {
                log::debug!("orientamento OSD: {q} quarti");
                return q;
            }
            // 2. Ripiego: quattro rotazioni con OCR completo."""
new = """        if self.ocr_available() {
            let cfg = &self.options.ocr_config;
            // Il modulo OSD di Tesseract è veloce ma su pagine stampate con
            // margini ampi dà spesso confidenza bassa e script sbagliato: qui
            // non è affidabile, quindi si usa il confronto a quattro rotazioni."""
assert old in t
t = t.replace(old, new, 1)
t = t.replace(
    "let (small, _) = downscale_to(&Gray::from_rgb(image), 900);",
    "let (small, _) = downscale_to(&Gray::from_rgb(image), 1000);",
    1,
)
S.write_text(t, encoding="utf-8", newline="\n")
print("scan: 4 rotazioni")

# Test sintetico per la sottrazione dello sfondo.
D = pathlib.Path("crates/scannio-vision/src/detect.rs")
t = D.read_text(encoding="utf-8")
t += '''
#[cfg(test)]
mod background_tests {
    use super::*;
    use scannio_core::image::{warp_gray, Fill};

    /// Piano con gradiente e rumore; sopra, un foglio prospettico con testo.
    #[test]
    fn background_subtraction_finds_page() {
        let (w, h) = (900usize, 700usize);
        let mut bg = Gray::new(w, h, 0);
        for y in 0..h {
            for x in 0..w {
                let v = 90.0 + 60.0 * (x as f32 / w as f32) + 8.0 * ((y as f32) / 40.0).sin();
                bg.set(x, y, v as u8);
            }
        }
        let truth = Quad::new(
            P::new(170.0, 90.0),
            P::new(760.0, 130.0),
            P::new(740.0, 610.0),
            P::new(150.0, 570.0),
        );
        let mut page = Gray::new(600, 800, 240);
        for line in 0..28 {
            let y = 60 + line * 26;
            for yy in y..y + 9 {
                for x in 50..520 {
                    page.set(x, yy, 30);
                }
            }
        }
        let hmat = scannio_core::geom::H::from_quad_to_quad(
            &[
                P::new(0.0, 0.0),
                P::new(600.0, 0.0),
                P::new(600.0, 800.0),
                P::new(0.0, 800.0),
            ],
            &truth.corners(),
        )
        .unwrap();
        let frame = warp_gray(&page, &hmat, w, h, Fill::Repeat);
        // Fuori dal foglio resta lo sfondo originale.
        let mut composited = bg.clone();
        for y in 0..h {
            for x in 0..w {
                if point_in_poly(&truth.poly(), P::new(x as f32, y as f32)) {
                    composited.set(x, y, frame.get(x, y));
                }
            }
        }

        let det = detect_with_background(&composited, &bg).expect("foglio non rilevato");
        let mut worst = 0.0f32;
        for (a, b) in det.quad.corners().iter().zip(truth.corners().iter()) {
            worst = worst.max(a.dist(*b));
        }
        assert!(worst < 25.0, "errore massimo {worst} px");
        assert!(det.confidence > 0.7);
    }
}
'''
D.write_text(t, encoding="utf-8", newline="\n")
print("detect: test sfondo")
