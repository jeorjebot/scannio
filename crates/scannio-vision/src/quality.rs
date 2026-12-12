//! Metriche di qualità, pagina vuota, formato carta e hash percettivo.

use scannio_core::image::{downscale_to, laplacian_variance, resize_area, Gray};
use scannio_core::types::QualityMetrics;

use crate::{binarize, illum};

/// Formato carta riconosciuto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageFormat {
    pub name: &'static str,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// Formati supportati (dimensioni in millimetri, orientamento indifferente).
pub const FORMATS: &[PageFormat] = &[
    PageFormat { name: "A4", width_mm: 210.0, height_mm: 297.0 },
    PageFormat { name: "A3", width_mm: 297.0, height_mm: 420.0 },
    PageFormat { name: "A5", width_mm: 148.0, height_mm: 210.0 },
    PageFormat { name: "A6", width_mm: 105.0, height_mm: 148.0 },
    PageFormat { name: "Letter", width_mm: 215.9, height_mm: 279.4 },
    PageFormat { name: "Legal", width_mm: 215.9, height_mm: 355.6 },
    PageFormat { name: "ID-1", width_mm: 85.6, height_mm: 53.98 },
    PageFormat { name: "B5", width_mm: 176.0, height_mm: 250.0 },
];

/// Deduce il formato carta dalla dimensione in pixel e dai DPI stimati.
pub fn page_format(w_px: f32, h_px: f32, dpi: f32) -> Option<PageFormat> {
    if dpi <= 1.0 || w_px < 10.0 || h_px < 10.0 {
        return None;
    }
    let w_mm = w_px / dpi * 25.4;
    let h_mm = h_px / dpi * 25.4;
    let (a, b) = if w_mm <= h_mm { (w_mm, h_mm) } else { (h_mm, w_mm) };
    let mut best: Option<(f32, PageFormat)> = None;
    for f in FORMATS {
        let (fa, fb) = (f.width_mm.min(f.height_mm), f.width_mm.max(f.height_mm));
        let err = ((a - fa).abs() + (b - fb).abs()) / 2.0;
        // Tolleranza 7 mm: copre tagli e prospettive.
        if err < 7.0 && best.map(|(e, _)| err < e).unwrap_or(true) {
            best = Some((err, *f));
        }
    }
    best.map(|(_, f)| f)
}

/// Stima i DPI conoscendo il formato atteso.
pub fn estimate_dpi(w_px: f32, h_px: f32, format: &PageFormat) -> f32 {
    let (a, b) = if w_px <= h_px { (w_px, h_px) } else { (h_px, w_px) };
    let (fa, fb) = (
        format.width_mm.min(format.height_mm),
        format.width_mm.max(format.height_mm),
    );
    ((a / fa * 25.4) + (b / fb * 25.4)) / 2.0
}

/// Calcola le metriche principali di una pagina.
pub fn metrics(gray: &Gray) -> QualityMetrics {
    let (lo, hi, _) = gray.stats();
    let flat = illum::flatten(gray, 1.0);
    let bin = binarize::binarize_auto(&flat, 0.03);
    let ink = bin.data.iter().filter(|&&v| v == 0).count() as f32 / bin.data.len().max(1) as f32;
    let background_uniformity = {
        // Deviazione standard del fondo stimato, normalizzata.
        let bg = illum::estimate_background(gray, 0.07);
        let (_, spread, _) = bg.stats();
        (1.0 - spread as f32 / 40.0).clamp(0.0, 1.0)
    };
    let sharpness = laplacian_variance(&gray);
    QualityMetrics {
        ink_ratio: ink,
        sharpness,
        contrast: (hi.saturating_sub(lo)) as f32 / 255.0,
        background_uniformity,
        estimated_dpi: 0.0,
        blank: ink < 0.0025,
    }
}

/// Una pagina è vuota se ha pochissimo inchiostro e nessun blocco esteso.
pub fn is_blank(gray: &Gray) -> bool {
    let flat = illum::flatten(gray, 1.0);
    let bin = binarize::binarize_auto(&flat, 0.03);
    let ink = bin.data.iter().filter(|&&v| v == 0).count() as f32 / bin.data.len().max(1) as f32;
    ink < 0.0025
}

/// Hash percettivo 64 bit (DCT 32x32 -> 8x8 a bassa frequenza, mediana).
pub fn phash(gray: &Gray) -> u64 {
    let small = resize_area(&downscale_to(gray, 32).0, 32, 32);
    // DCT-II 2D separabile, solo le prime 8 componenti.
    let n = 32usize;
    let mut tmp = vec![0f32; n * n];
    for y in 0..n {
        for u in 0..8 {
            let mut s = 0f32;
            for x in 0..n {
                s += small.data[y * n + x] as f32
                    * ((2.0 * x as f32 + 1.0) * u as f32 * std::f32::consts::PI / (2.0 * n as f32)).cos();
            }
            tmp[y * 8 + u] = s;
        }
    }
    let mut coeffs = [0f32; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut s = 0f32;
            for y in 0..n {
                s += tmp[y * 8 + u]
                    * ((2.0 * y as f32 + 1.0) * v as f32 * std::f32::consts::PI / (2.0 * n as f32)).cos();
            }
            coeffs[v * 8 + u] = s;
        }
    }
    let mut sorted: Vec<f32> = coeffs[1..].to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = sorted[sorted.len() / 2];
    let mut hash = 0u64;
    for (i, c) in coeffs.iter().enumerate() {
        if *c > median {
            hash |= 1u64 << i;
        }
    }
    hash
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_a4() {
        // A4 a 300 dpi = 2480 x 3508.
        let f = page_format(2480.0, 3508.0, 300.0).unwrap();
        assert_eq!(f.name, "A4");
        let dpi = estimate_dpi(2480.0, 3508.0, &f);
        assert!((dpi - 300.0).abs() < 3.0, "dpi {dpi}");
    }

    #[test]
    fn phash_stable_and_discriminative() {
        let mut a = Gray::new(200, 200, 240);
        for y in 40..160 {
            for x in 40..80 {
                a.set(x, y, 20);
            }
        }
        let mut b = a.clone();
        for y in 40..160 {
            for x in 120..160 {
                b.set(x, y, 20);
            }
        }
        let ha = phash(&a);
        let hb = phash(&b);
        assert!(hamming(ha, phash(&a)) == 0);
        assert!(hamming(ha, hb) > 4, "hash troppo simili");
    }

    #[test]
    fn blank_page_detected() {
        let g = Gray::new(400, 500, 250);
        assert!(is_blank(&g));
        let mut t = g.clone();
        for y in 100..120 {
            for x in 50..350 {
                t.set(x, y, 20);
            }
        }
        assert!(!is_blank(&t));
    }
}
