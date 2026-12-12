//! Stima e correzione dell'inclinazione residua (deskew).
//!
//! Metodo a profilo di proiezione con shear: per ogni angolo candidato le righe
//! vengono riallineate con uno spostamento orizzontale progressivo e si misura
//! la "concentrazione" dell'istogramma delle righe. Il testo allineato produce
//! picchi netti, quindi il massimo della concentrazione individua l'angolo.
//!
//! Rispetto al classico Hough sulle righe di testo, questo metodo è più veloce,
//! non richiede soglie di lunghezza minima e raggiunge precisione sub-grado con
//! l'interpolazione parabolica del picco.

use scannio_core::image::{downscale_to, rotate90_gray, Gray, Rgb};

use crate::{binarize, illum};

/// Risultato della stima.
#[derive(Clone, Copy, Debug, Default)]
pub struct SkewEstimate {
    /// Rotazione da applicare all'immagine, in gradi.
    pub angle_deg: f32,
    /// Affidabilità della stima (0..1).
    pub confidence: f32,
}

/// Stima l'inclinazione del testo. `max_angle_deg` limita la ricerca.
pub fn estimate_skew(gray: &Gray, max_angle_deg: f32) -> SkewEstimate {
    if gray.w < 40 || gray.h < 40 {
        return SkewEstimate::default();
    }
    let (small, _) = downscale_to(gray, 700);
    let flat = illum::flatten(&small, 0.9);
    let bin = binarize::binarize_auto(&flat, 0.04);
    let (_w, _h) = (bin.w, bin.h);

    // Punti di inchiostro una sola volta: il costo per angolo diventa O(ink).
    // Solo componenti di taglia "carattere": bordi di scrivania, ombre e
    // cunei scuri lasciati dalla rettifica hanno pendenze proprie e
    // dominerebbero il profilo.
    let (labels, comps) = binarize::label_components(&bin);
    let text_like: Vec<bool> = comps
        .iter()
        .map(|c| {
            let (cw, ch) = (c[2] - c[0] + 1, c[3] - c[1] + 1);
            c[4] >= 3 && ch <= bin.h / 15 && cw <= bin.w / 3
        })
        .collect();
    let mut ink: Vec<(i32, i32)> = Vec::new();
    for y in 0..bin.h {
        for x in 0..bin.w {
            let l = labels[y * bin.w + x];
            if l != 0 && text_like[l as usize - 1] {
                ink.push((x as i32, y as i32));
            }
        }
    }
    if ink.len() < 500 {
        return SkewEstimate::default();
    }

    let mut best_angle = 0.0f32;
    let mut best_score = f32::MIN;
    let mut scores: Vec<(f32, f32)> = Vec::new();
    let mut a = -max_angle_deg;
    while a <= max_angle_deg + 1e-6 {
        let s = profile_concentration(&ink, bin.h, a);
        scores.push((a, s));
        if s > best_score {
            best_score = s;
            best_angle = a;
        }
        a += 0.25;
    }
    // Rifinitura parabolica sui tre campioni attorno al massimo.
    let mut refined = best_angle;
    if let Some(i) = scores.iter().position(|(ang, _)| (*ang - best_angle).abs() < 1e-6) {
        if i > 0 && i + 1 < scores.len() {
            let (a0, s0) = scores[i - 1];
            let (a1, s1) = scores[i];
            let (a2, s2) = scores[i + 1];
            let denom = s0 - 2.0 * s1 + s2;
            if denom.abs() > 1e-9 {
                let delta = 0.5 * (s0 - s2) / denom;
                let step = a2 - a1;
                refined = a1 + delta * step;
                let _ = a0;
            }
        }
    }

    // Confidenza: quanto il picco emerge dalla distribuzione degli score.
    let mean: f32 = scores.iter().map(|(_, s)| *s).sum::<f32>() / scores.len() as f32;
    let var: f32 = scores
        .iter()
        .map(|(_, s)| (s - mean) * (s - mean))
        .sum::<f32>()
        / scores.len() as f32;
    let std = var.sqrt().max(1e-9);
    let confidence = ((best_score - mean) / (3.0 * std)).clamp(0.0, 1.0);

    // Il profilo misura la pendenza delle righe: per raddrizzare si ruota
    // nel verso opposto.
    SkewEstimate {
        angle_deg: -refined,
        confidence,
    }
}

/// Concentrazione dell'istogramma delle righe per un dato angolo di shear.
fn profile_concentration(ink: &[(i32, i32)], h: usize, angle_deg: f32) -> f32 {
    let t = angle_deg.to_radians().tan();
    let mut hist = vec![0u32; h + 2];
    for &(x, y) in ink {
        let shift = (t * x as f32).round() as i32;
        let r = y - shift + 1;
        if r >= 0 && (r as usize) < hist.len() {
            hist[r as usize] += 1;
        }
    }
    let total: f64 = hist.iter().map(|&v| v as f64).sum();
    if total < 1.0 {
        return 0.0;
    }
    let sum_sq: f64 = hist.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (sum_sq / (total * total)) as f32
}

/// Applica la rotazione di deskew (riempimento bianco, tela espansa).
pub fn apply_gray(gray: &Gray, angle_deg: f32) -> Gray {
    if angle_deg.abs() < 0.01 {
        return gray.clone();
    }
    scannio_core::image::rotate_gray(gray, angle_deg, 255)
}

pub fn apply_rgb(img: &Rgb, angle_deg: f32) -> Rgb {
    if angle_deg.abs() < 0.01 {
        return img.clone();
    }
    scannio_core::image::rotate_rgb(img, angle_deg, 255)
}

/// Ruota di quarti di giro esatti (0..4), usato dal rilevamento orientamento.
pub fn apply_quarters_gray(gray: &Gray, quarters: u8) -> Gray {
    rotate90_gray(gray, quarters % 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scannio_core::image::rotate_gray;

    fn text_page() -> Gray {
        let (w, h) = (600, 800);
        let mut g = Gray::new(w, h, 245);
        for line in 0..30 {
            let y = 60 + line * 24;
            for yy in y..y + 10 {
                for x in 60..(60 + 400 + (line * 13) % 120) {
                    g.set(x, yy, 30);
                }
            }
        }
        g
    }

    #[test]
    fn estimates_and_corrects_rotation() {
        let base = text_page();
        for applied in [-4.0f32, -1.5, 2.0, 5.5] {
            let rotated = rotate_gray(&base, applied, 255);
            let est = estimate_skew(&rotated, 10.0);
            let corrected = apply_gray(&rotated, est.angle_deg);
            let residual = estimate_skew(&corrected, 10.0);
            assert!(
                residual.angle_deg.abs() < 0.35,
                "rotazione applicata {applied}, stimata {}, residuo {}",
                est.angle_deg,
                residual.angle_deg
            );
        }
    }

    #[test]
    fn flat_page_has_no_skew() {
        let est = estimate_skew(&text_page(), 10.0);
        assert!(est.angle_deg.abs() < 0.25, "angolo {}", est.angle_deg);
    }
}
