//! Asse del testo del foglio (orizzontale o verticale).
//!
//! La direzione del vicino più prossimo fra i caratteri dà l'asse. Il verso
//! (0° o 180°) non è ricavabile in modo affidabile dalla geometria: lo decide
//! l'OCR in `scannio-scan`.

use scannio_core::image::{downscale_to, rotate90_gray, Gray};

use crate::{binarize, illum};

#[derive(Clone, Copy, Debug, Default)]
pub struct OrientationEstimate {
    /// Rotazioni di 90° in senso orario da applicare per raddrizzare.
    pub quarters: u8,
    pub confidence: f32,
}

/// Stima l'orientamento del testo.
pub fn detect(gray: &Gray) -> OrientationEstimate {
    if gray.w < 80 || gray.h < 80 {
        return OrientationEstimate::default();
    }
    let (small, _) = downscale_to(gray, 1200);
    let flat = illum::flatten(&small, 0.9);

    // Soglia globale sull'immagine appiattita: più stabile di Sauvola, che su
    // carta molto chiara produce maschere rumorose.
    let white = scannio_core::image::percentile(&flat, 97.0) as f32;
    let thr = (white - 70.0).max(25.0);
    let mut bin = Gray::new(flat.w, flat.h, 255);
    for i in 0..flat.data.len() {
        if (flat.data[i] as f32) <= thr {
            bin.data[i] = 0;
        }
    }
    // Taglia il bordo: le ombre laterali sono strisce scure che falsano i profili.
    let bin = bin.crop(
        (bin.w as f32 * 0.05) as i32,
        (bin.h as f32 * 0.05) as i32,
        (bin.w as f32 * 0.90) as i32,
        (bin.h as f32 * 0.90) as i32,
    );

    // Solo componenti di taglia carattere: cunei di scrivania, ombre e
    // filetti lunghi falsano sia l'asse sia il baricentro.
    let (labels, comps) = binarize::label_components(&bin);
    let text_like: Vec<bool> = comps
        .iter()
        .map(|c| {
            let (cw, ch) = (c[2] - c[0] + 1, c[3] - c[1] + 1);
            c[4] >= 4 && ch <= bin.h / 20 && cw <= bin.w / 8
        })
        .collect();
    let mut clean = Gray::new(bin.w, bin.h, 255);
    for (i, &l) in labels.iter().enumerate() {
        if l != 0 && text_like[l as usize - 1] {
            clean.data[i] = 0;
        }
    }
    let bin = clean;

    // Asse del testo dalla direzione del vicino più prossimo: dentro una
    // parola (o fra parole) i caratteri sono affiancati, mentre le righe
    // distano di più. È molto più robusto dei profili con pagine sporche.
    let mut pts: Vec<(f32, f32)> = comps
        .iter()
        .zip(&text_like)
        .filter(|(_, &t)| t)
        .map(|(c, _)| ((c[0] + c[2]) as f32 / 2.0, (c[1] + c[3]) as f32 / 2.0))
        .collect();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let (mut hv, mut vv) = (0u32, 0u32);
    for i in 0..pts.len() {
        let (mut best, mut dir_h) = (f32::MAX, true);
        for j in (0..i).rev().chain(i + 1..pts.len()) {
            let dx = pts[j].0 - pts[i].0;
            if dx.abs() > best {
                if j < i {
                    continue;
                }
                break;
            }
            let dy = pts[j].1 - pts[i].1;
            let d = dx.abs().max(dy.abs());
            if d < best {
                best = d;
                dir_h = dx.abs() > dy.abs();
            }
        }
        if best < f32::MAX {
            if dir_h {
                hv += 1;
            } else {
                vv += 1;
            }
        }
    }
    let (horizontal, vertical) = if hv + vv >= 40 {
        (hv as f32, vv as f32)
    } else {
        let mut scores = [0f32; 4];
        for (q, slot) in scores.iter_mut().enumerate() {
            *slot = row_concentration(&rotate90_gray(&bin, q as u8));
        }
        (scores[0].max(scores[2]), scores[1].max(scores[3]))
    };
    let use_vertical = vertical > horizontal * 1.2;
    let axis_best: u8 = if use_vertical { 1 } else { 0 };

    // ponytail: 0/180 li decide l'OCR (Scanner): su 354 pagine reali di libro
    // baricentro e allineamento sbagliavano il 42% dei casi.
    let confidence = if use_vertical {
        (vertical / horizontal.max(1e-9) - 1.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let quarters = axis_best;

    log::debug!(
        "orient H={horizontal:.5} V={vertical:.5} quarters={quarters} conf={confidence:.2}"
    );

    OrientationEstimate {
        quarters,
        confidence,
    }
}

/// Concentrazione dell'istogramma delle righe (testo orizzontale = picchi netti).
fn row_concentration(bin: &Gray) -> f32 {
    let mut rows = vec![0u32; bin.h];
    let mut max = 0u32;
    for y in 0..bin.h {
        let mut c = 0u32;
        for x in 0..bin.w {
            if bin.data[y * bin.w + x] == 0 {
                c += 1;
            }
        }
        rows[y] = c;
        max = max.max(c);
    }
    if max == 0 {
        return 0.0;
    }
    // Frazione di righe quasi vuote: il testo orizzontale alterna righe piene e
    // spazi bianchi; ruotato di 90° ogni riga attraversa le righe di testo.
    let limit = (max as f32 * 0.05) as u32;
    let blank = rows.iter().filter(|&&v| v < limit).count();
    blank as f32 / rows.len().max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pagina con caratteri realistici: fondo allineato (linea di base) e
    /// altezze variabili (ascendenti).
    fn page() -> Gray {
        let (w, h) = (520, 720);
        let mut g = Gray::new(w, h, 245);
        for line in 0..22 {
            let baseline = 80 + line * 26;
            let start = 60 + (line * 7) % 23;
            let end = 470 - (line * 11) % 40;
            for (k, x) in (start..end).step_by(13).enumerate() {
                let tall = if k % 4 == 0 { 9 } else { 0 };
                let top = baseline - 6 - tall;
                for y in top..baseline {
                    for dx in 0..6 {
                        g.set(x + dx, y, 25);
                    }
                }
            }
        }
        g
    }

    #[test]
    fn detects_text_axis() {
        let base = page();
        for q in 0..4u8 {
            let rotated = rotate90_gray(&base, q);
            let est = detect(&rotated);
            // Il verso è compito dell'OCR: qui conta solo l'asse.
            let expected = q % 2;
            assert_eq!(
                est.quarters, expected,
                "rotazione {q}: stimato {}, atteso {}, conf {}",
                est.quarters, expected, est.confidence
            );
        }
    }
}
