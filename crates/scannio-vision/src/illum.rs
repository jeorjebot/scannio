//! Normalizzazione dell'illuminazione e rimozione delle ombre.
//!
//! La videocamera di un desk scanner illumina il foglio in modo non uniforme:
//! il centro è più luminoso dei bordi e la mano/il supporto proiettano ombre.
//! Il fondo viene stimato con una chiusura morfologica su piramide (il testo
//! scuro "sparisce", resta la carta) e poi si divide l'immagine per il fondo.
//! Il risultato è carta bianca uniforme e testo con contrasto costante.

use scannio_core::image::{dilate, erode, gaussian_blur, resize_bilinear, Gray, Rgb};

/// Fondo/illuminazione a bassa risoluzione (~180 px), non ricampionato:
/// la pipeline lo campiona direttamente durante il render finale.
pub fn background_small(gray: &Gray, radius_frac: f32) -> Gray {
    let (small, _) = scannio_core::image::downscale_to(gray, 180);
    let r = ((small.w.min(small.h) as f32) * radius_frac).round().max(1.0) as usize;
    // Chiusura: la dilatazione elimina il testo scuro, l'erosione ripristina i bordi.
    let closed = erode(&dilate(&small, r), r);
    gaussian_blur(&closed, (r as f32 * 0.6).max(1.0))
}

/// Stima del fondo/illuminazione a bassa risoluzione, poi ricampionata.
pub fn estimate_background(gray: &Gray, radius_frac: f32) -> Gray {
    resize_bilinear(&background_small(gray, radius_frac), gray.w, gray.h)
}

/// Appiattisce l'illuminazione: `out = 255 * v / fondo`, con fusione `strength`.
pub fn flatten(gray: &Gray, strength: f32) -> Gray {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return gray.clone();
    }
    let bg = estimate_background(gray, 0.07);
    let mut out = Vec::with_capacity(gray.data.len());
    for (i, &v) in gray.data.iter().enumerate() {
        let b = bg.data[i].max(12) as f32;
        let norm = (v as f32 * 255.0 / b).clamp(0.0, 255.0);
        let mixed = v as f32 * (1.0 - s) + norm * s;
        out.push(mixed.round().clamp(0.0, 255.0) as u8);
    }
    Gray::from_vec(gray.w, gray.h, out)
}

/// Appiattisce un'immagine a colori mantenendo la tinta: il rapporto di
/// luminanza viene applicato a tutti i canali, così un fondo grigio diventa
/// bianco senza introdurre dominanti di colore.
pub fn flatten_rgb(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let gray = Gray::from_rgb(img);
    let bg = estimate_background(&gray, 0.07);
    let mut data = vec![255u8; img.data.len()];
    for i in 0..gray.w * gray.h {
        let b = bg.data[i].max(10) as f32;
        let gain = 255.0 / b;
        let lum = gray.data[i] as f32;
        let target_lum = (lum * gain).clamp(0.0, 255.0);
        let mixed_lum = lum * (1.0 - s) + target_lum * s;
        let ratio = if lum > 1.0 { mixed_lum / lum } else { 1.0 };
        for c in 0..3 {
            let v = img.data[i * 3 + c] as f32 * ratio;
            data[i * 3 + c] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

/// Bilanciamento del bianco "gray world" robusto ai percentili.
///
/// I canali vengono normalizzati sul 99° percentile (il bianco della carta)
/// invece che sulla media, così un documento con molto testo nero non diventa
/// giallastro.
pub fn white_balance(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let mut p99 = [64.0f32; 3];
    for c in 0..3 {
        let mut hist = [0u32; 256];
        for px in img.data.chunks_exact(3) {
            hist[px[c] as usize] += 1;
        }
        let total = (img.w * img.h) as f64;
        let target = total * 0.99;
        let mut acc = 0f64;
        let mut val = 255usize;
        for (i, &count) in hist.iter().enumerate() {
            acc += count as f64;
            if acc >= target {
                val = i;
                break;
            }
        }
        p99[c] = val.max(32) as f32;
    }
    let max = p99[0].max(p99[1]).max(p99[2]);
    let gains = [max / p99[0], max / p99[1], max / p99[2]];
    let mut data = vec![255u8; img.data.len()];
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        for c in 0..3 {
            let v = px[c] as f32 * (1.0 + (gains[c] - 1.0) * s);
            data[i * 3 + c] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

/// Bilanciamento del bianco basato sulla **carta**.
///
/// Le luci a LED di un desk scanner (o l'illuminazione della stanza) danno una
/// dominante che il "gray world" sottostima, perché il foglio occupa solo una
/// parte dell'inquadratura. Qui l'illuminante viene stimato dai pixel più
/// luminosi — cioè la carta — e i canali vengono riportati a un neutro.
pub fn paper_balance(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let n = img.w * img.h;
    let mut lum = Vec::with_capacity(n);
    for px in img.data.chunks_exact(3) {
        lum.push(0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32);
    }
    let mut sorted = lum.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Il 92° percentile della luminanza separa la carta dallo sfondo.
    let thr = sorted[(sorted.len() as f32 * 0.92) as usize];
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for (i, &l) in lum.iter().enumerate() {
        if l >= thr {
            for c in 0..3 {
                sum[c] += img.data[i * 3 + c] as f64;
            }
            count += 1.0;
        }
    }
    if count < 16.0 {
        return img.clone();
    }
    let mean = [sum[0] / count, sum[1] / count, sum[2] / count];
    let target = (mean[0] + mean[1] + mean[2]) / 3.0;
    let gains = [
        (target / mean[0].max(1.0)).clamp(0.55, 1.8),
        (target / mean[1].max(1.0)).clamp(0.55, 1.8),
        (target / mean[2].max(1.0)).clamp(0.55, 1.8),
    ];
    let mut data = vec![255u8; img.data.len()];
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        for c in 0..3 {
            let g = 1.0f32 + (gains[c] as f32 - 1.0) * s;
            data[i * 3 + c] = (px[c] as f32 * g).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

/// Normalizzazione del colore in **un solo passaggio**.
///
/// Fonde il bilanciamento sulla carta e l'appiattimento del fondo: il fondo
/// viene stimato una volta, i guadagni di neutralità dai pixel più luminosi, e
/// il tutto viene applicato con un solo ciclo sui pixel. È la versione veloce
/// di `paper_balance` + `white_balance` + `flatten_rgb`.
pub fn normalize_color(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let gray = Gray::from_rgb(img);
    let bg = estimate_background(&gray, 0.07);

    // Stima della carta: istogramma della luminanza (nessun sort).
    let mut hist = [0u32; 256];
    let step = 7;
    let mut sampled = 0u32;
    for v in gray.data.iter().step_by(step) {
        hist[*v as usize] += 1;
        sampled += 1;
    }
    let target = sampled as f32 * 0.92;
    let mut acc = 0f32;
    let mut threshold = 200u8;
    for (i, &count) in hist.iter().enumerate() {
        acc += count as f32;
        if acc >= target {
            threshold = i as u8;
            break;
        }
    }
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        if i % step != 0 {
            continue;
        }
        if gray.data[i] >= threshold {
            for c in 0..3 {
                sum[c] += px[c] as f64;
            }
            count += 1.0;
        }
    }
    let neutral = if count > 16.0 {
        let mean = [sum[0] / count, sum[1] / count, sum[2] / count];
        let target = (mean[0] + mean[1] + mean[2]) / 3.0;
        [
            (target / mean[0].max(1.0)).clamp(0.6, 1.7) as f32,
            (target / mean[1].max(1.0)).clamp(0.6, 1.7) as f32,
            (target / mean[2].max(1.0)).clamp(0.6, 1.7) as f32,
        ]
    } else {
        [1.0, 1.0, 1.0]
    };

    let mut data = vec![255u8; img.data.len()];
    for i in 0..gray.w * gray.h {
        let b = bg.data[i].max(10) as f32;
        let gain = 255.0 / b;
        let mixed = (1.0 - s) + s * gain;
        for c in 0..3 {
            let g = mixed * (1.0 + (neutral[c] - 1.0) * s);
            data[i * 3 + c] = (img.data[i * 3 + c] as f32 * g)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

/// Come [`paper_balance`] ma con istogramma: nessun ordinamento dei pixel.
pub fn paper_balance_fast(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let gray = Gray::from_rgb(img);
    let mut hist = [0u32; 256];
    let mut sampled = 0u32;
    for v in gray.data.iter().step_by(5) {
        hist[*v as usize] += 1;
        sampled += 1;
    }
    let target = sampled as f32 * 0.92;
    let mut acc = 0f32;
    let mut threshold = 200u8;
    for (i, &count) in hist.iter().enumerate() {
        acc += count as f32;
        if acc >= target {
            threshold = i as u8;
            break;
        }
    }
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        if i % 5 != 0 {
            continue;
        }
        if gray.data[i] >= threshold {
            for c in 0..3 {
                sum[c] += px[c] as f64;
            }
            count += 1.0;
        }
    }
    if count < 16.0 {
        return img.clone();
    }
    let mean = [sum[0] / count, sum[1] / count, sum[2] / count];
    let target = (mean[0] + mean[1] + mean[2]) / 3.0;
    let gains = [
        (target / mean[0].max(1.0)).clamp(0.55, 1.8) as f32,
        (target / mean[1].max(1.0)).clamp(0.55, 1.8) as f32,
        (target / mean[2].max(1.0)).clamp(0.55, 1.8) as f32,
    ];
    let mut data = vec![255u8; img.data.len()];
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        for c in 0..3 {
            let g = 1.0 + (gains[c] - 1.0) * s;
            data[i * 3 + c] = (px[c] as f32 * g).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

/// Stira il contrasto fra due percentili (evita di bruciare il bianco).
pub fn stretch_contrast(gray: &Gray, low_pct: f32, high_pct: f32) -> Gray {
    let lo = scannio_core::image::percentile(gray, low_pct) as f32;
    let hi = scannio_core::image::percentile(gray, high_pct) as f32;
    if hi - lo < 8.0 {
        return gray.clone();
    }
    let scale = 255.0 / (hi - lo);
    let data: Vec<u8> = gray
        .data
        .iter()
        .map(|&v| ((v as f32 - lo) * scale).round().clamp(0.0, 255.0) as u8)
        .collect();
    Gray::from_vec(gray.w, gray.h, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_equalizes_gradient() {
        // Fondo con gradiente orizzontale 120..250 e testo costante a 30.
        let (w, h) = (200, 100);
        let mut g = Gray::new(w, h, 0);
        for y in 0..h {
            for x in 0..w {
                let base = 120.0 + 130.0 * (x as f32 / w as f32);
                g.set(x, y, base as u8);
            }
        }
        // Tre righe di "caratteri": blocchi piccoli e separati, non una banda.
        for row in 0..3 {
            for x in (20..170).step_by(14) {
                for dx in 0..7 {
                    for dy in 0..4 {
                        g.set(x + dx, 25 + row * 22 + dy, 30);
                    }
                }
            }
        }
        let f = flatten(&g, 1.0);
        eprintln!("[dbg illum] lo={} hi={} mid={}", g.get(5, 5), g.get(190, 5), g.get(100, 5));
        let top = f.get(5, 5) as f32;
        let bottom = f.get(w - 5, 5) as f32;
        assert!((top - bottom).abs() < 40.0, "fondo non uniforme: {top} vs {bottom}");
        // Primo carattere della prima riga: x 20..27, y 25..29.
        assert!(f.get(22, 27) < 80, "testo non conservato: {}", f.get(22, 27));
    }
}
